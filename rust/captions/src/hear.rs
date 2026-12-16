// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The audio thread: reads the INPUT, sends it on as `wbs-captions-audio`, and hands each phrase to the recognizer.
//!
//! Why a separate file: the audio must run on while the recognizer thinks. Used by: lib.rs `start`.

use crate::cut::{Cutter, To16k};
use crate::{st, Job, types::State, AUDIO_FLOW, GEN};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wbs_mxl::{engine, MxlFlow};
use wbs_rackio::{lock, Reader, MAX_BLOCK, MAX_CHANNELS, RING_S};

/// The audio sent on, with its width and rate. Why: a new width or rate needs a new flow.
struct Out(Arc<MxlFlow>, usize, u32);

/// Makes the output flow at this width and rate. Takes the old one away.
fn open(old: Option<Out>, ch: usize, rate: u32) -> Option<Out> {
    if let Some(o) = old {
        if o.1 == ch && o.2 == rate {
            return Some(o);
        }
        close(Some(o));
    }
    let e = engine();
    let f = Arc::new(MxlFlow::new(&e.shm_base_dir(), &e.domain_id(), AUDIO_FLOW, "ACC-40 AUDIO", rate, ch, rate as usize * RING_S, 256, "rack"));
    wbs_mxl::register_flow(f.clone());
    Some(Out(f, ch, rate))
}
/// Takes the output flow away. Why: an idle captioner transmits nothing.
fn close(o: Option<Out>) {
    if let Some(o) = o {
        wbs_mxl::unregister_flow(&o.0.flow_id);
        o.0.close();
    }
}

/// The loop: opens the INPUT (again each second while it is missing), reads each new block, sends it on and cuts it.
pub(crate) fn run(tx: SyncSender<Job>) {
    let mut gen = u64::MAX;
    let mut r: Option<Reader> = None;
    let mut out: Option<Out> = None;
    let mut cursor = 0usize;
    let mut tries: Option<Instant> = None;
    let mut cutter = Cutter::default();
    let mut to16 = To16k::new(48_000);
    let mut pass = Instant::now();
    while !wbs_common::is_shutting_down() {
        let now = GEN.load(Ordering::Acquire);
        if now != gen {
            (gen, r, tries) = (now, None, None);
            cutter = Cutter::default();
        }
        let (enable, src) = { let g = lock(st()); (g.enable, g.src.clone()) };
        if !enable {
            close(out.take());
            r = None;
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        let Some(x) = &r else {
            if !src.is_empty() && tries.is_none_or(|t| t.elapsed() >= Duration::from_secs(1)) {
                tries = Some(Instant::now());
                match Reader::open(&src).filter(|x| (1..=MAX_CHANNELS).contains(&x.channels())) {
                    Some(x) => {
                        cursor = x.head().unwrap_or(0);
                        to16 = To16k::new(x.rate());
                        cutter = Cutter::default();
                        pass = Instant::now();
                        out = open(out.take(), x.channels(), x.rate());
                        let mut g = lock(st());
                        (g.src_label, g.channels, g.rate) = (x.label(), x.channels(), x.rate());
                        g.error.clear();
                        drop(g);
                        r = Some(x);
                    }
                    None => { let mut g = lock(st()); g.error = format!("INPUT: {src} not found"); g.peak = 0.0; }
                }
            }
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let (Some(head), len) = (x.head(), x.len().max(1)) else { r = None; continue };
        let mut n = (head + len - cursor) % len;
        if n == 0 {
            pass = Instant::now();
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        // A late caption is better than a missing word: it catches up from as far back as the ring safely holds.
        if n > len / 5 * 4 {
            cursor = (head + len - MAX_BLOCK) % len;
            n = MAX_BLOCK;
        }
        let n = n.min(MAX_BLOCK);
        let block = x.read(cursor, n); // It waits here while the Tap sleeps (wbs_common::demand).
        if pass.elapsed() > Duration::from_millis(1500) {
            // It slept (nobody looks and SEND is off): what was said before and what comes now are not one phrase.
            (cutter, to16, pass) = (Cutter::default(), To16k::new(x.rate()), Instant::now());
            cursor = x.head().unwrap_or(0);
            continue;
        }
        pass = Instant::now();
        cursor = (cursor + n) % len;
        let behind = ((head + len - cursor) % len) as f64 / x.rate().max(1) as f64;
        let at = wbs_common::now_f64() - behind;
        if let Some(o) = &out {
            let b: Vec<Vec<f64>> = block.iter().map(|c| c.iter().map(|v| *v as f64).collect()).collect();
            wbs_mxl::write_planar(&o.0, &b);
        }
        let k = 1.0 / block.len().max(1) as f32;
        let mono: Vec<f32> = (0..block.first().map_or(0, Vec::len)).map(|i| block.iter().map(|c| c[i]).sum::<f32>() * k).collect();
        let peak = mono.iter().fold(0.0f32, |a, v| a.max(v.abs()));
        let ready = { let mut g = lock(st()); g.peak = peak.max(g.peak * 0.97); matches!(g.state, State::Listening | State::Writing) };
        let phrases = cutter.push(&to16.push(&mono), at);
        if !ready {
            continue; // No model yet: nothing to hand over.
        }
        for p in phrases {
            if let Err(TrySendError::Full(_)) = tx.try_send(Job { gen, who: None, p }) {
                lock(st()).dropped += 1; // The recognizer is too slow for this model: the newest audio counts.
            }
        }
    }
}
