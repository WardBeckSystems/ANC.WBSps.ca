// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Whom a chat line is for, and if it was spoken: two more fields of the timed record (50 / 02).
//!
//! | Tag | Field | Value |
//! | --- | --- | --- |
//! | 6 | TO | the ids of the intercom that the line is for, short: `stn1-3,5 pnl2`. Not there: the whole room |
//! | 7 | SPOKEN | one byte, 1: Whisper wrote it down. Not there: typed |
//!
//! The ids are of the talker's own Tap. A reader that does not know the tags skips them.
//!
//! Why: the user asked for it (user, 2026-12-16: "when their mic is open and they talk to that person their intercom
//! chat and whisper voice to text goes with it"). TO is an address, not a secret: the packet is on the network.

use crate::{cut, encode, tag, Msg, FORMAT, MAX_NAME, MAX_UDW};
use std::collections::BTreeMap;

/// What a line has beside who, when and what.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mark {
    /// The ids that it is for (stn2, pnl1, line4 …); empty: the whole room.
    pub to: Vec<String>,
    pub spoken: bool,
}

/// Puts ids in the short form: the numbers of each kind together, runs as `1-3`. Why: "ALL" is 57 destinations and a
/// record has 255 bytes.
pub fn pack(ids: &[String]) -> String {
    let mut kinds: BTreeMap<&str, Vec<u32>> = BTreeMap::new();
    for id in ids {
        let name = id.trim_end_matches(|c: char| c.is_ascii_digit());
        if let (false, Ok(n)) = (name.is_empty(), id[name.len()..].parse()) {
            kinds.entry(name).or_default().push(n);
        }
    }
    let run = |v: &mut Vec<u32>| {
        v.sort_unstable();
        v.dedup();
        let mut out: Vec<(u32, u32)> = Vec::new();
        for n in v.iter() {
            match out.last_mut() {
                Some(r) if r.1 + 1 == *n => r.1 = *n,
                _ => out.push((*n, *n)),
            }
        }
        out.iter().map(|(a, b)| if a == b { a.to_string() } else { format!("{a}-{b}") }).collect::<Vec<_>>().join(",")
    };
    kinds.iter_mut().map(|(k, v)| format!("{k}{}", run(v))).collect::<Vec<_>>().join(" ")
}

/// Reads the short form. What is not an id is skipped; a run has at most 256 numbers (a packet can hold anything).
pub fn unpack(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in s.split(' ') {
        let Some(at) = part.find(|c: char| c.is_ascii_digit()).filter(|at| *at > 0) else { continue };
        let (kind, runs) = part.split_at(at);
        for r in runs.split(',') {
            let (a, b) = r.split_once('-').unwrap_or((r, r));
            if let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>()) {
                out.extend((a..=b.min(a.saturating_add(255))).map(|n| format!("{kind}{n}")));
            }
        }
    }
    out
}

/// The bytes that `mark` takes of a record.
fn size(mark: &Mark) -> usize {
    (if mark.to.is_empty() { 0 } else { 2 + pack(&mark.to).len() }) + if mark.spoken { 3 } else { 0 }
}

/// The bytes of text that fit in one record of `name` with `mark`. Why: a longer text is said in more lines.
pub fn room(name: &str, mark: &Mark) -> usize {
    MAX_UDW.saturating_sub(crate::FIXED + cut(name, MAX_NAME).len() + size(mark))
}

/// Gives the UDW of a line with its mark. The text is cut to what is left.
pub fn encode_marked(m: &Msg, mark: &Mark) -> Vec<u8> {
    let mut b = encode(&Msg { text: cut(&m.text, room(&m.name, mark)).to_string(), ..m.clone() });
    if !mark.to.is_empty() {
        crate::field(&mut b, tag::TO, pack(&mark.to).as_bytes());
    }
    if mark.spoken {
        crate::field(&mut b, tag::SPOKEN, &[1]);
    }
    b
}

/// Reads the mark of a record. Why: the receivers ask whom it is for before they show it.
///
/// A TO that names nobody readable gives the id "?": it was for somebody, so it is not for the whole room.
pub fn mark(udw: &[u8]) -> Mark {
    let mut m = Mark::default();
    let Some((&FORMAT, mut rest)) = udw.split_first() else { return m };
    while let [t, n, after @ ..] = rest {
        let Some(v) = after.get(..*n as usize) else { break };
        rest = &after[*n as usize..];
        match *t {
            tag::TO => {
                m.to = unpack(&String::from_utf8_lossy(v));
                if m.to.is_empty() {
                    m.to.push("?".into());
                }
            }
            tag::SPOKEN => m.spoken = v == [1],
            _ => {}
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode;

    fn ids(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn ids_go_short_and_come_back() {
        let a = ids("stn5 stn1 stn2 stn3 pnl2 stn2");
        assert_eq!(pack(&a), "pnl2 stn1-3,5");
        assert_eq!(unpack("pnl2 stn1-3,5"), ids("pnl2 stn1 stn2 stn3 stn5"));
        assert_eq!(unpack(" 7 x stn stn1-x stn4"), ids("stn4"), "what is not an id is skipped");
        assert_eq!(unpack("stn0-4000000000").len(), 256);
        assert!(unpack("stn9-2").is_empty());
    }

    #[test]
    fn a_marked_line_fits_and_old_readers_still_read_it() {
        let all: Vec<String> = [("tb", 4), ("line", 8), ("pnl", 8), ("stn", 8), ("ifb", 8), ("aux", 4), ("zone", 16)].iter().flat_map(|(k, n)| (1..=*n).map(move |i| format!("{k}{i}"))).collect();
        let m = Msg { sender: 7, seq: 9, time_ms: 1, name: "N".repeat(40), text: "é".repeat(300) };
        let k = Mark { to: all.clone(), spoken: true };
        let b = encode_marked(&m, &k);
        assert!(b.len() <= MAX_UDW, "{}", b.len());
        let back = mark(&b);
        assert!(back.spoken && back.to.len() == all.len() && all.iter().all(|i| back.to.contains(i)));
        let d = decode(&b).unwrap();
        assert!(d.text.len() > 80 && d.seq == 9, "{}", d.text.len());
        assert_eq!(encode_marked(&m, &Mark::default()), encode(&m), "a line for the room is as before");
        assert_eq!(mark(&encode(&m)), Mark::default());
    }

    #[test]
    fn a_broken_address_is_not_the_whole_room() {
        let mut b = encode(&Msg { sender: 7, seq: 9, time_ms: 1, name: "A".into(), text: "B".into() });
        crate::field(&mut b, tag::TO, b"garbage");
        assert_eq!(mark(&b).to, ["?"]);
        b.push(tag::SPOKEN);
        assert!(!mark(&b).spoken, "a cut field");
    }
}
