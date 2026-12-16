// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The intercom's ears: what each line, panel and turret says is written down, and goes to the people that it talks to.
//!
//! The user asked for it (user, 2026-12-16: "I would like each of these turrets and panels to have Whisper voice to text
//! enabled as well", "when their mic is open and they talk to that person their intercom chat and whisper voice to text
//! goes with it").
//!
//! GET /api/coms/talk says who talks to whom, some times a second. Each talker with a voice gets an ear: its flow at
//! 16 kHz, cut into phrases. When the talk ends, or goes to other people, the phrase ends too: no word goes to a person
//! who was not talked to. stt.rs writes the phrase with the one model that all ears share, and [`say`] gives the text to
//! the chat room (POST /api/anc {say}), with the talker and the destinations.
//!
//! Nobody talks: nothing is read, and the model is let go after [`KEEP`].
//!
//! Why a separate file: hear.rs is the one INPUT of the ACC-40; here the inputs come and go with the keys.

use crate::cut::{Cutter, Phrase, To16k, RATE};
use crate::{st, Job};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use wbs_rackio::{lock, Reader, MAX_BLOCK, MAX_CHANNELS};

/// The time between two looks at the talk crosspoints, and between two reads of the voices.
const LOOK: Duration = Duration::from_millis(150);
const READ: Duration = Duration::from_millis(30);
/// The voice read from before the look that found the talk. Why: the first word is said within that look.
const PRE_S: f64 = 0.25;
/// How long the model stays loaded after the last talk. Why: loading it takes a second or more; an intercom rests often.
const KEEP: Duration = Duration::from_secs(600);

/// Who says a phrase, and to whom (the ids of /api/coms/talk: stn3, pnl1, line2 …).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Talk {
    pub id: String,
    pub to: Vec<String>,
}

/// One talker's voice on its way to the recognizer.
struct Ear {
    flow: String,
    to: Vec<String>,
    voice: Option<(Reader, usize)>,
    to16: To16k,
    cutter: Cutter,
}

impl Ear {
    /// Opens the voice of a talker, PRE_S before now.
    fn new(flow: &str, to: Vec<String>) -> Ear {
        let voice = Reader::open(flow).filter(|r| (1..=MAX_CHANNELS).contains(&r.channels())).map(|r| {
            let len = r.len().max(1);
            let back = ((r.rate() as f64 * PRE_S) as usize).min(len / 2);
            let at = (r.head().unwrap_or(0) + len - back) % len;
            (r, at)
        });
        let rate = voice.as_ref().map_or(48_000, |v| v.0.rate());
        Ear { flow: flow.into(), to, voice, to16: To16k::new(rate), cutter: Cutter::default() }
    }
    /// Reads what is new. Gives the phrases that ended.
    fn read(&mut self) -> Vec<Phrase> {
        let mut out = Vec::new();
        let Some((r, cursor)) = self.voice.as_mut() else { return out };
        let len = r.len().max(1);
        let Some(head) = r.head() else { return out };
        let mut left = (head + len - *cursor) % len;
        if left > len / 5 * 4 {
            (*cursor, left) = ((head + len - MAX_BLOCK) % len, MAX_BLOCK);
        }
        while left > 0 {
            let n = left.min(MAX_BLOCK);
            let block = r.read(*cursor, n);
            *cursor = (*cursor + n) % len;
            left -= n;
            let k = 1.0 / block.len().max(1) as f32;
            let mono: Vec<f32> = (0..block.first().map_or(0, Vec::len)).map(|i| block.iter().map(|c| c[i]).sum::<f32>() * k).collect();
            let at = wbs_common::now_f64() - left as f64 / r.rate().max(1) as f64;
            out.extend(self.cutter.push(&self.to16.push(&mono), at));
        }
        out
    }
    /// Ends the phrase that is being said: the talk is over, or goes to other people.
    fn end(&mut self) -> Vec<Phrase> {
        let mut out = self.read();
        out.extend(self.cutter.push(&vec![0.0; RATE * 6 / 10], wbs_common::now_f64() + 0.6));
        self.cutter = Cutter::default();
        out
    }
}

/// When somebody talked last. Why: the model stays loaded for KEEP after it.
static LAST: Mutex<Option<Instant>> = Mutex::new(None);

/// Tells if the intercom needs the model now.
pub(crate) fn wanted() -> bool {
    lock(&LAST).is_some_and(|t| t.elapsed() < KEEP)
}

/// Reads the answer of GET /api/coms/talk: talker → (its voice, whom it talks to). A talker with no mic has no ear.
pub(crate) fn talkers(v: &Value) -> BTreeMap<String, (String, Vec<String>)> {
    v.as_object().into_iter().flatten().filter_map(|(id, t)| {
        let flow = t["flow"].as_str().filter(|f| !f.is_empty())?;
        let to: Vec<String> = t["to"].as_array()?.iter().filter_map(|d| d.as_str().map(String::from)).collect();
        (!to.is_empty()).then(|| (id.clone(), (flow.to_string(), to)))
    }).collect()
}

/// The loop: looks who talks, reads each voice, hands its phrases to the recognizer.
pub(crate) fn run(tx: SyncSender<Job>) {
    let mut ears: BTreeMap<String, Ear> = BTreeMap::new();
    let mut looked: Option<Instant> = None;
    while !wbs_common::is_shutting_down() {
        // A Tap that sleeps moves no audio: nobody can be heard.
        if !lock(st()).intercom || !wbs_common::demand::awake() {
            ears.clear();
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }
        let hand = |id: &str, to: &[String], phrases: Vec<Phrase>| {
            for p in phrases {
                let who = Some(Talk { id: id.into(), to: to.to_vec() });
                if let Err(TrySendError::Full(_)) = tx.try_send(Job { gen: 0, who, p }) {
                    lock(st()).dropped += 1;
                }
            }
        };
        if looked.is_none_or(|t| t.elapsed() >= LOOK) {
            looked = Some(Instant::now());
            let now = wbs_plugin::route_get("/api/coms/talk", "").and_then(|r| wbs_plugin::params::reply_value(&r)).map(|v| talkers(&v)).unwrap_or_default();
            if !now.is_empty() {
                *lock(&LAST) = Some(Instant::now());
            }
            ears.retain(|id, e| {
                let same = now.get(id).is_some_and(|(flow, _)| *flow == e.flow);
                if !same {
                    let p = e.end();
                    hand(id, &e.to, p);
                }
                same
            });
            for (id, (flow, to)) in now {
                match ears.get_mut(&id) {
                    Some(e) if e.to != to => {
                        let p = e.end();
                        hand(&id, &e.to, p);
                        e.to = to;
                    }
                    Some(e) if e.voice.is_none() => *e = Ear::new(&flow, to),
                    Some(_) => {}
                    None => { ears.insert(id, Ear::new(&flow, to)); }
                }
            }
        }
        for (id, e) in ears.iter_mut() {
            let p = e.read();
            hand(id, &e.to, p);
        }
        std::thread::sleep(if ears.is_empty() { LOOK } else { READ });
    }
}

/// Gives a written phrase to the chat room: from the talker to the people that it talked to. Why: stt.rs wrote it.
pub(crate) fn say(who: &Talk, text: &str) {
    let body = json!({"say": {"id": who.id, "to": who.to, "text": text}});
    if let Some(Err(e)) = wbs_plugin::route_post("/api/anc", &body.to_string()) {
        wbs_log::warn("captions", &format!("intercom text of {}: {e}", who.id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_talker_with_a_mic_and_someone_to_talk_to_has_an_ear() {
        let t = talkers(&json!({
            "stn3": {"flow": "wbs-coms-mic3", "to": ["stn2", "pnl1"]},
            "stn4": {"flow": "", "to": ["stn2"]},
            "pnl2": {"flow": "wbs-x", "to": []},
        }));
        assert_eq!(t.len(), 1);
        assert_eq!(t["stn3"], ("wbs-coms-mic3".to_string(), vec!["stn2".to_string(), "pnl1".to_string()]));
        assert!(talkers(&Value::Null).is_empty(), "a Tap with no intercom");
    }

    #[test]
    fn the_end_of_the_talk_ends_the_phrase() {
        let mut e = Ear { flow: String::new(), to: vec!["stn2".into()], voice: None, to16: To16k::new(48_000), cutter: Cutter::default() };
        let tone: Vec<f32> = (0..RATE).map(|i| 0.3 * (i as f32 * 0.2).sin()).collect();
        assert!(e.cutter.push(&tone, wbs_common::now_f64()).is_empty(), "still talking");
        let p = e.end();
        assert_eq!(p.len(), 1);
        assert!(p[0].pcm.len() >= RATE, "the whole word: {}", p[0].pcm.len());
        assert!(e.end().is_empty(), "said once");
    }
}
