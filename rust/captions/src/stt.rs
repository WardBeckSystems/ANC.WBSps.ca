// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The recognizer: OpenAI's Whisper on candle (Hugging Face), all in Rust, on the CPU.
//!
//! - One thread takes each phrase and writes its text. It thinks in a pool of its own, at most half the cores (four at
//!   the most) and at a low priority. Why: the audio of the Tap goes first; a caption can be a bit late.
//! - What Whisper makes out of noise is dropped: a text that it is not sure of, or one that repeats itself.
//! - The model is loaded when the captioner comes on and let go when it goes off.
//!
//! Used by: lib.rs `start`.

use crate::cut::{Phrase, RATE};
use crate::model::Model;
use crate::{send, st, types::State, GEN};
use candle_core::{Device, IndexOp, Tensor};
use candle_nn::VarBuilder;
use candle_transformers::models::whisper::{self as whisper, audio, model::Whisper, Config};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;
use tokenizers::Tokenizer;
use wbs_rackio::lock;

/// The mel filters of Whisper (80 bands, 201 bins), as candle gives them.
const MEL: &[u8] = include_bytes!("../assets/mel80.bytes");
/// The least audio that Whisper looks at, seconds. Why: with less it repeats short phrases.
const LEAST_S: f64 = 10.0;

/// A loaded model.
pub struct Ear {
    net: Whisper,
    cfg: Config,
    tok: Tokenizer,
    mel: Vec<f32>,
    start: Vec<u32>,
    end: u32,
    none: Option<u32>,
}

/// Puts an error of any kind into words.
fn s(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl Ear {
    /// Loads the model in `dir` for `lang` ("en", "fr").
    pub fn load(dir: &std::path::Path, lang: &str) -> Result<Ear, String> {
        let cfg: Config = serde_json::from_str(&std::fs::read_to_string(dir.join("config.json")).map_err(s)?).map_err(s)?;
        let tok = Tokenizer::from_file(dir.join("tokenizer.json")).map_err(s)?;
        // SAFETY: the file is the Tap's own copy; nothing writes it after its download was checked (model.rs).
        let vb = unsafe { VarBuilder::from_mmaped_safetensors(&[dir.join("model.safetensors")], whisper::DTYPE, &Device::Cpu).map_err(s)? };
        let net = Whisper::load(&vb, cfg.clone()).map_err(s)?;
        let id = |t: &str| tok.token_to_id(t).ok_or_else(|| format!("the tokenizer has no {t}"));
        let mut start = vec![id("<|startoftranscript|>")?];
        // The English models take no language.
        if !dir.to_string_lossy().ends_with(".en") {
            start.push(id(&format!("<|{lang}|>"))?);
            start.push(id("<|transcribe|>")?);
        }
        start.push(id("<|notimestamps|>")?);
        let end = id("<|endoftext|>")?;
        let none = ["<|nospeech|>", "<|nocaptions|>"].iter().find_map(|t| tok.token_to_id(t));
        let mel = MEL.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        Ok(Ear { net, cfg, tok, mel, start, end, none })
    }

    /// Writes down what is said in `pcm` (16 kHz mono). Gives "" when it is not speech.
    pub fn hear(&mut self, pcm: &[f32]) -> Result<String, String> {
        let secs = pcm.len() as f64 / RATE as f64;
        let mel = audio::pcm_to_mel(&self.cfg, pcm, &self.mel);
        let len = mel.len() / self.cfg.num_mel_bins;
        let mel = Tensor::from_vec(mel, (1, self.cfg.num_mel_bins, len), &Device::Cpu).map_err(s)?;
        // Look at the phrase and a bit of silence, not at the whole 30 s: four times faster. An even count of frames.
        let want = (((secs + 2.0).max(LEAST_S) * 100.0) as usize).min(len) & !1;
        let enc = self.net.encoder.forward(&mel.narrow(2, 0, want).map_err(s)?, true).map_err(s)?;
        let mut toks = self.start.clone();
        let (mut sure, mut none) = (0.0f64, 0.0f32);
        // Speech has at most some eight tokens a second: more is Whisper talking to itself.
        for i in 0..(secs * 8.0) as usize + 24 {
            let x = Tensor::new(&toks[..], &Device::Cpu).and_then(|t| t.unsqueeze(0)).map_err(s)?;
            let y = self.net.decoder.forward(&x, &enc, true).map_err(s)?;
            let at = |p: usize| -> Result<Vec<f32>, String> {
                let l = self.net.decoder.final_linear(&y.i((..1, p..p + 1)).map_err(s)?).map_err(s)?;
                candle_nn::ops::softmax(&l.i((0, 0)).map_err(s)?, 0).and_then(|t| t.to_vec1()).map_err(s)
            };
            if i == 0 {
                none = self.none.map_or(Ok(0.0), |n| at(0).map(|p| p[n as usize]))?;
            }
            let p = at(toks.len() - 1)?;
            let (best, conf) = p.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or((self.end, 1.0), |(i, c)| (i as u32, *c));
            sure += (conf.max(1e-9) as f64).ln();
            if best == self.end {
                break;
            }
            toks.push(best);
        }
        let said = &toks[self.start.len()..];
        let sure = sure / (said.len() + 1) as f64;
        if sure < -1.0 || (none > 0.6 && sure < -0.4) {
            return Ok(String::new());
        }
        Ok(clean(&self.tok.decode(said, true).map_err(s)?))
    }
}

/// Takes out what repeats (three times the same words in a row are said once), and gives "" when no letter is left.
///
/// Why: Whisper can loop on music and noise.
pub fn clean(text: &str) -> String {
    let w: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < w.len() {
        let mut skip = 0;
        for n in 1..=((w.len() - i) / 3).min(12) {
            let times = (1..).take_while(|k| w.get(i + k * n..i + (k + 1) * n) == Some(&w[i..i + n])).count() + 1;
            if times >= 3 {
                out.extend(&w[i..i + n]);
                skip = times * n;
                break;
            }
        }
        if skip == 0 {
            out.push(w[i]);
            skip = 1;
        }
        i += skip;
    }
    if out.iter().any(|x| x.chars().any(char::is_alphanumeric)) { out.join(" ") } else { String::new() }
}

/// Makes the pool that Whisper thinks in. Why: see the head of this file.
fn pool() -> Option<rayon::ThreadPool> {
    let n = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 4);
    rayon::ThreadPoolBuilder::new().num_threads(n).thread_name(|i| format!("whisper-{i}"))
        .start_handler(|_| {
            #[cfg(target_os = "linux")]
            // SAFETY: only this thread's own priority (who 0 = the calling thread on Linux).
            unsafe {
                libc::setpriority(libc::PRIO_PROCESS, 0, 10);
            }
        })
        .build().ok()
}

/// The loop: loads the model when the captioner is on, takes each phrase, and hands the rows to the sender.
pub(crate) fn run(rx: Receiver<(u64, Phrase)>) {
    let pool = pool();
    let mut ear: Option<(String, Ear)> = None;
    let mut retry: Option<std::time::Instant> = None;
    while !wbs_common::is_shutting_down() {
        let (enable, size, lang) = { let g = lock(st()); (g.enable, g.size.clone(), g.lang.clone()) };
        let gen = GEN.load(Ordering::Acquire);
        let set = |s: State| { if GEN.load(Ordering::Acquire) == gen { lock(st()).state = s; } };
        if !enable {
            ear = None;
            retry = None;
            set(State::Off);
            while rx.try_recv().is_ok() {}
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        let model = Model::of(&size, &lang);
        let key = format!("{}|{lang}", model.name());
        if ear.as_ref().is_none_or(|(k, _)| *k != key) {
            ear = None;
            if retry.is_some_and(|t| t.elapsed() < Duration::from_secs(20)) {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            let same = || GEN.load(Ordering::Acquire) == gen;
            let got = (|| {
                if !model.here() {
                    lock(st()).progress = 0.0;
                    set(State::Download);
                    model.fetch(&same)?;
                }
                set(State::Loading);
                Ear::load(&model.dir(), &lang)
            })();
            match got {
                Ok(e) => {
                    wbs_log::info("captions", &format!("whisper-{} is loaded", model.name()));
                    lock(st()).anc_error.clear();
                    ear = Some((key, e));
                    retry = None;
                }
                Err(_) if !same() => {}
                Err(e) => {
                    wbs_log::warn("captions", &e);
                    let mut g = lock(st());
                    (g.state, g.error) = (State::Error, e);
                    drop(g);
                    retry = Some(std::time::Instant::now());
                }
            }
            continue;
        }
        set(State::Listening);
        let p = match rx.recv_timeout(Duration::from_millis(250)) {
            Ok((g, p)) if g == gen => p,
            Ok(_) | Err(RecvTimeoutError::Timeout) => continue,
            Err(_) => return,
        };
        set(State::Writing);
        let Some((_, e)) = ear.as_mut() else { continue };
        let text = match &pool {
            Some(x) => x.install(|| e.hear(&p.pcm)),
            None => e.hear(&p.pcm),
        };
        if GEN.load(Ordering::Acquire) != gen {
            continue; // Another input or model since.
        }
        let now = wbs_common::now_f64();
        let mut g = lock(st());
        match text {
            Ok(t) if !t.is_empty() => {
                g.lag_s = now - p.end;
                g.purge(now);
                let rows = g.say(p.at, p.end, &t);
                drop(g);
                send::say(&rows);
            }
            Ok(_) => {}
            Err(e) => g.error = e,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_repeats_is_said_once() {
        assert_eq!(clean(" And so my fellow. And so my fellow. And so my fellow."), "And so my fellow.");
        assert_eq!(clean("no no that is fine"), "no no that is fine");
        assert_eq!(clean(" ... . "), "");
    }

    /// The real model on real speech: `WBS_WHISPER=<model folder> WBS_SPEECH=<16 kHz mono 16-bit wav> cargo test … -- --ignored`.
    #[test]
    #[ignore]
    fn hears_speech() {
        let mut e = Ear::load(std::path::Path::new(&std::env::var("WBS_WHISPER").unwrap()), "en").unwrap();
        let wav = std::fs::read(std::env::var("WBS_SPEECH").unwrap()).unwrap();
        let pcm: Vec<f32> = wav[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
        let t = std::time::Instant::now();
        let text = pool().unwrap().install(|| e.hear(&pcm)).unwrap();
        eprintln!("{:?}: {text}", t.elapsed());
        assert!(text.to_lowercase().contains("ask what you can do for your country"), "{text}");
        assert_eq!(e.hear(&vec![0.0; RATE * 3]).unwrap(), "", "silence says nothing");
    }
}
