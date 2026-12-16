// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Cuts the audio into phrases: 16 kHz mono in, one piece of audio for each phrase out, with the time it was said.
//!
//! - A phrase starts when the level rises above the room's noise and ends after END_S of quiet.
//! - A phrase longer than MAX_S is cut at its quietest place in the last two seconds (between words).
//! - What is shorter than MIN_SPEECH_S (a click) is dropped.
//!
//! Why a separate file: the cutting is arithmetic with no clock and no thread, so the tests step it. Used by: each captioner.

/// The rate that Whisper hears.
pub const RATE: usize = 16_000;
/// The length of one look at the level: 30 ms.
const FRAME: usize = RATE * 30 / 1000;
/// Seconds of quiet that end a phrase, of audio kept before and after it, the longest phrase, the shortest speech.
const END_S: f64 = 0.4;
const PAD_S: f64 = 0.3;
const MAX_S: f64 = 5.0;
const MIN_SPEECH_S: f64 = 0.25;
/// The level (dBFS) that is never speech, and how far speech stands above the noise (dB).
const GATE_DB: f64 = -50.0;
const ABOVE_DB: f64 = 9.0;

/// Gives a time as a count of frames.
const fn frames(s: f64) -> usize {
    (s * RATE as f64 / FRAME as f64) as usize
}

/// One phrase: its audio (16 kHz mono) and the time of its first and last sample (unix seconds).
#[derive(Debug, Clone, PartialEq)]
pub struct Phrase {
    pub at: f64,
    pub end: f64,
    pub pcm: Vec<f32>,
}

impl Phrase {
    /// Adds the phrase that came after this one, with the quiet between them (max. half a second).
    pub fn join(&mut self, n: Phrase) {
        let gap = (n.at - self.end).clamp(0.0, 0.5);
        self.pcm.resize(self.pcm.len() + (gap * RATE as f64) as usize, 0.0);
        self.pcm.extend_from_slice(&n.pcm);
        self.end = n.end;
    }
}

/// The cutter. Why: the audio comes in small blocks; the phrase is kept between them.
pub struct Cutter {
    part: Vec<f32>,
    pcm: Vec<f32>,
    levels: Vec<f64>,
    noise: f64,
    speaking: bool,
    quiet: usize,
    speech: usize,
}

impl Default for Cutter {
    fn default() -> Cutter {
        Cutter { part: Vec::new(), pcm: Vec::new(), levels: Vec::new(), noise: -60.0, speaking: false, quiet: 0, speech: 0 }
    }
}

impl Cutter {
    /// Takes audio that ends at the time `now`, and gives the phrases that it ended.
    pub fn push(&mut self, audio: &[f32], now: f64) -> Vec<Phrase> {
        self.part.extend_from_slice(audio);
        let mut out = Vec::new();
        while self.part.len() >= FRAME {
            let f: Vec<f32> = self.part.drain(..FRAME).collect();
            let end = now - self.part.len() as f64 / RATE as f64;
            if let Some(p) = self.frame(&f, end) {
                out.push(p);
            }
        }
        out
    }

    /// Takes one frame that ends at `now`. Gives the phrase that it ended.
    fn frame(&mut self, f: &[f32], now: f64) -> Option<Phrase> {
        let db = 10.0 * (f.iter().map(|v| (*v as f64) * (*v as f64)).sum::<f64>() / f.len() as f64).max(1e-12).log10();
        // The noise falls at once and climbs 0.6 dB a second, so that speech does not raise it.
        self.noise = db.min(self.noise + 0.018).clamp(-80.0, -35.0);
        let loud = db > (self.noise + ABOVE_DB).max(GATE_DB);
        self.pcm.extend_from_slice(f);
        self.levels.push(db);
        if !self.speaking {
            if !loud {
                // Only the last PAD_S before a phrase.
                let drop = self.levels.len().saturating_sub(frames(PAD_S));
                self.pcm.drain(..drop * FRAME);
                self.levels.drain(..drop);
                return None;
            }
            self.speaking = true;
            (self.quiet, self.speech) = (0, 0);
        }
        if loud {
            self.quiet = 0;
            self.speech += 1;
        } else {
            self.quiet += 1;
        }
        if self.quiet >= frames(END_S) {
            let n = self.levels.len() - (self.quiet - frames(PAD_S));
            let p = self.take(n, now);
            self.speaking = false;
            return p;
        }
        if self.levels.len() >= frames(MAX_S) {
            // The quietest 150 ms in the last two seconds.
            let from = self.levels.len() - frames(2.0);
            let best = (from..self.levels.len() - 5).min_by(|a, b| {
                let s = |i: usize| self.levels[i..i + 5].iter().sum::<f64>();
                s(*a).total_cmp(&s(*b))
            });
            return self.take(best.unwrap_or(from) + 2, now);
        }
        None
    }

    /// Takes the first `n` frames as a phrase (None when there was no speech in them). The rest begins the next one.
    fn take(&mut self, n: usize, now: f64) -> Option<Phrase> {
        let left = (self.levels.len() - n) as f64 * FRAME as f64 / RATE as f64;
        let pcm: Vec<f32> = self.pcm.drain(..n * FRAME).collect();
        self.levels.drain(..n);
        let spoke = self.speech >= frames(MIN_SPEECH_S);
        self.speech = 0;
        self.quiet = 0;
        let end = now - left;
        spoke.then(|| Phrase { at: end - pcm.len() as f64 / RATE as f64, end, pcm })
    }
}

/// Changes a mono stream to 16 kHz with a windowed sinc (a low pass at 7.2 kHz). Why: Whisper hears 16 kHz, and the
/// flows are 44.1, 48 or 96 kHz.
pub struct To16k {
    step: f64,
    half: usize,
    cut: f64,
    hist: Vec<f32>,
    pos: f64,
}

impl To16k {
    /// Makes the converter from `rate` Hz.
    pub fn new(rate: u32) -> To16k {
        let step = rate.max(1) as f64 / RATE as f64;
        let half = (16.0 * step.max(1.0)).ceil() as usize;
        To16k { step, half, cut: 0.9 / step.max(1.0), hist: vec![0.0; half], pos: half as f64 }
    }
    /// Takes a block and gives what it makes at 16 kHz.
    pub fn push(&mut self, x: &[f32]) -> Vec<f32> {
        self.hist.extend_from_slice(x);
        let mut out = Vec::with_capacity((x.len() as f64 / self.step) as usize + 1);
        while (self.pos as usize) + self.half < self.hist.len() {
            let c = self.pos as usize;
            let frac = self.pos - c as f64;
            let mut s = 0.0f64;
            for i in c + 1 - self.half..=c + self.half {
                let d = i as f64 - c as f64 - frac;
                let a = std::f64::consts::PI * d * self.cut;
                let sinc = if a.abs() < 1e-9 { 1.0 } else { a.sin() / a };
                let w = 0.5 + 0.5 * (std::f64::consts::PI * d / self.half as f64).clamp(-std::f64::consts::PI, std::f64::consts::PI).cos();
                s += self.hist[i] as f64 * sinc * w;
            }
            out.push((s * self.cut) as f32);
            self.pos += self.step;
        }
        let drop = (self.pos as usize + 1).saturating_sub(self.half).min(self.hist.len());
        self.hist.drain(..drop);
        self.pos -= drop as f64;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gives `s` seconds of a tone at `amp`.
    fn tone(s: f64, amp: f32) -> Vec<f32> {
        (0..(s * RATE as f64) as usize).map(|i| amp * (i as f32 * 0.2).sin()).collect()
    }
    /// Plays audio into a cutter in 10 ms blocks from the time 100.
    fn play(a: &[f32]) -> Vec<Phrase> {
        let mut c = Cutter::default();
        let mut out = Vec::new();
        for (i, b) in a.chunks(160).enumerate() {
            out.extend(c.push(b, 100.0 + (i * 160 + b.len()) as f64 / RATE as f64));
        }
        out
    }

    #[test]
    fn a_phrase_has_the_time_it_was_said() {
        let a = [tone(2.0, 0.0), tone(1.5, 0.2), tone(2.0, 0.0)].concat();
        let p = play(&a);
        assert_eq!(p.len(), 1);
        assert!((p[0].at - 101.7).abs() < 0.1, "{}", p[0].at);
        assert!((p[0].end - 103.8).abs() < 0.1, "{}", p[0].end);
        assert!((p[0].pcm.len() as f64 / RATE as f64 - (p[0].end - p[0].at)).abs() < 1e-6);
    }

    #[test]
    fn silence_and_a_click_give_nothing() {
        assert!(play(&[tone(1.0, 0.0), tone(0.05, 0.5), tone(3.0, 0.0)].concat()).is_empty());
    }

    #[test]
    fn long_speech_is_cut_at_a_quiet_place_and_nothing_is_lost() {
        let a = [tone(1.0, 0.0), tone(4.0, 0.2), tone(0.3, 0.0005), tone(4.0, 0.2), tone(1.5, 0.0)].concat();
        let p = play(&a);
        assert_eq!(p.len(), 2);
        assert!((p[0].end - 105.15).abs() < 0.2, "cut in the gap: {}", p[0].end);
        assert!((p[1].at - p[0].end).abs() < 1e-6, "the next begins where the first ended");
    }

    #[test]
    fn a_tone_keeps_its_level_and_count_at_16_khz() {
        for rate in [44_100u32, 48_000, 96_000, 16_000] {
            let x: Vec<f32> = (0..rate).map(|i| (i as f64 * 1000.0 * std::f64::consts::TAU / rate as f64).sin() as f32 * 0.5).collect();
            let mut r = To16k::new(rate);
            let y: Vec<f32> = x.chunks(480).flat_map(|b| r.push(b)).collect();
            assert!((y.len() as i64 - 16_000).abs() < 40, "{rate}: {}", y.len());
            let rms = (y[2000..14000].iter().map(|v| v * v).sum::<f32>() / 12000.0).sqrt();
            assert!((rms - 0.3535).abs() < 0.01, "{rate}: {rms}");
        }
    }
}
