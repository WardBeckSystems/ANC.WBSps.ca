// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The ACC-40, the ANC closed captioner (MOIP → ANC of the XTM): audio in, closed captions out.
//!
//! The user asked for it (user, 2026-12-14: "voice to text recognition over time", "build a rust audio to closed
//! captions", "I would like to use an open source voice to text library in rust", "these can be a bit delayed", "they
//! can fade in on the time line as anc receptions with the time stamp", "a loudness anc overlay").
//!
//! ```text
//!   INPUT (an MXL flow) ─► hear.rs: 16 kHz mono ─► cut.rs: phrases ─► stt.rs: Whisper ─► rows of 32 characters
//!        └► wbs-captions-audio (the same audio, sent on)                                   │
//!   ANC: send.rs: each row as a timed record (50 / 02, TIME = when it was said) and as CEA-608 (61 / 01)
//!        ├► an MXL data flow (video/smpte291), always while it is on, and read back: that is a reception
//!        └► ST 2110-40 to 239.40.<octet 4>.3:5040 while SEND is on, announced over SAP
//! ```
//!
//! The recognizer is OpenAI's open-source Whisper on candle (Hugging Face), all in Rust. It runs on this machine: no
//! audio leaves it. The model is fetched once, when the captioner is first switched on (model.rs).
//!
//! The same recognizer writes down the intercom (ears.rs): each turret, panel and line while it talks, to the people
//! that it talks to.
//!
//! The rows are kept for five minutes (the analyzers' rule), in memory only: no transcript goes to the disk or the log.
//!
//! ```text
//! GET  /api/captions
//! POST /api/captions {enable?, send?, src?, size?, lang?, clear?, intercom?}
//! ```
//!
//! Why a crate of its own beside wbs-anc: the recognizer is large and runs in its own process (host/racks.toml).

mod api;
#[cfg(test)]
mod api_tests;
pub mod body;
pub mod cut;
mod decoder;
mod ears;
mod hear;
mod model;
mod plugin;
mod send;
mod stt;
pub mod types;
pub use api::{devices, post, status};
pub use plugin::plug;

use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::AtomicU64;
use std::sync::{Mutex, OnceLock};
use wbs_rackio::lock;

/// The MXL flow of the audio sent on. Why: the API, the worker and the path must agree.
pub const AUDIO_FLOW: &str = "wbs-captions-audio";
/// The input of a new captioner: the bus that the XTM's meters listen to. Why: the rows then stand under the same
/// sound on the loudness chart.
pub const MAIN: &str = "wbs-flow-master-stereo";
/// The longest row: a CEA-608 row.
pub const ROW: usize = 32;
/// The seconds that a row is kept. Why: no analyzer keeps more than five minutes (user, 2026-12-05).
pub const KEEP_S: f64 = 300.0;

/// One caption row: when it was said, when it came back as ANC (0: not yet), and the text.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Row {
    pub seq: u32,
    pub at: f64,
    pub end: f64,
    pub heard: f64,
    pub text: String,
}

/// The state of the captioner. Why: the API and the three threads share it under one lock.
pub(crate) struct Caps {
    pub enable: bool,
    pub send: bool,
    pub src: String,
    pub size: String,
    pub lang: String,
    /// The intercom's ears (ears.rs) are on.
    pub intercom: bool,
    // live
    pub src_label: String,
    pub channels: usize,
    pub rate: u32,
    pub peak: f32,
    pub state: types::State,
    pub progress: f64,
    pub error: String,
    pub lag_s: f64,
    pub dropped: u64,
    pub rows: VecDeque<Row>,
    pub seq: u32,
    pub anc_flow: String,
    pub anc_error: String,
    pub sent: u64,
}

impl Default for Caps {
    fn default() -> Caps {
        Caps {
            enable: false, send: false, src: MAIN.into(), size: "base".into(), lang: "en".into(), intercom: true, src_label: String::new(), channels: 0, rate: 0,
            peak: 0.0, state: types::State::Off, progress: 0.0, error: String::new(), lag_s: 0.0, dropped: 0, rows: VecDeque::new(),
            seq: 0, anc_flow: String::new(), anc_error: String::new(), sent: 0,
        }
    }
}

impl Caps {
    /// Drops the rows older than five minutes. Why: the rule holds also while nothing is said.
    pub fn purge(&mut self, now: f64) {
        while self.rows.front().is_some_and(|r| now - r.end > KEEP_S) {
            self.rows.pop_front();
        }
    }
    /// Adds the rows of one phrase said from `at` to `end`, and gives them. Why: the sender takes them.
    pub fn say(&mut self, at: f64, end: f64, text: &str) -> Vec<Row> {
        let cut = rows_of(text);
        let total: usize = cut.iter().map(|r| r.chars().count() + 1).sum::<usize>().max(1);
        let mut done = 0;
        let mut out = Vec::new();
        for text in cut {
            let t = |n: usize| at + (end - at) * n as f64 / total as f64;
            let n = text.chars().count() + 1;
            self.seq = self.seq.wrapping_add(1);
            let r = Row { seq: self.seq, at: t(done), end: t(done + n), heard: 0.0, text };
            done += n;
            self.rows.push_back(r.clone());
            out.push(r);
        }
        out
    }
}

/// Cuts a text into rows of at most ROW characters, between words (a longer word is cut).
///
/// Why: a row is one CEA-608 row and one timed record, so that each stands at its own time.
pub fn rows_of(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut row = String::new();
    for word in text.split_whitespace() {
        let mut word: Vec<char> = word.chars().collect();
        if !row.is_empty() && row.chars().count() + 1 + word.len() > ROW {
            out.push(std::mem::take(&mut row));
        }
        while word.len() > ROW {
            out.push(word.drain(..ROW).collect());
        }
        if !row.is_empty() {
            row.push(' ');
        }
        row.extend(word);
    }
    if !row.is_empty() {
        out.push(row);
    }
    out
}

/// A phrase for the recognizer: of the INPUT (`gen` tells if it is still the same one), or of a talker of the intercom.
pub(crate) struct Job {
    pub gen: u64,
    pub who: Option<ears::Talk>,
    pub p: cut::Phrase,
}

/// Gives the state of the captioner.
pub(crate) fn st() -> &'static Mutex<Caps> {
    static S: OnceLock<Mutex<Caps>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Caps::default()))
}
/// Counts up at each change of the input, the model or ENABLE. Why: the threads begin again when it changes.
pub(crate) static GEN: AtomicU64 = AtomicU64::new(0);

/// Tells if it transmits to the network now (None: the state is busy). Why: demand keeps the Tap awake for it.
pub(crate) fn sending() -> Option<bool> {
    st().try_lock().ok().map(|g| g.enable && g.send)
}

/// Gives the path of captions.json, beside the Tap's log.
fn file() -> std::path::PathBuf {
    wbs_log::log_path().with_file_name("captions.json")
}

/// Saves the settings (never the text). Why: they stay after a restart of the Tap.
pub(crate) fn save() {
    let v = { let g = lock(st()); json!({"enable": g.enable, "send": g.send, "src": g.src, "size": g.size, "lang": g.lang, "intercom": g.intercom}) };
    if let Err(e) = std::fs::write(file(), v.to_string()) {
        wbs_log::warn("captions", &format!("could not save {}: {e}", file().display()));
    }
}

/// Brings back the settings and starts the threads. Why: the plugin calls it once.
pub fn start() {
    if let Some(Value::Object(v)) = std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str(&t).ok()) {
        if let Ok(b) = body::parse(&v) {
            api::apply(&mut lock(st()), b);
        }
    }
    // The record's number starts from the clock. Why: a receiver drops a number that it has seen.
    lock(st()).seq = wbs_common::now_f64() as u32;
    let (tx, rx) = std::sync::mpsc::sync_channel(32);
    let spawn = |name: &str, f: Box<dyn FnOnce() + Send>| { let _ = std::thread::Builder::new().name(name.into()).spawn(f); };
    let tx2 = tx.clone();
    spawn("captions-hear", Box::new(move || hear::run(tx)));
    spawn("captions-ears", Box::new(move || ears::run(tx2)));
    spawn("captions-stt", Box::new(move || stt::run(rx)));
    spawn("captions-anc", Box::new(send::run));
}
