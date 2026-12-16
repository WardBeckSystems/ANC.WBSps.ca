// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The settings of the generator, the receiver and the chat room in anc.json, beside the Tap's log.
//!
//! Why a separate file: the save and the load are one job, apart from the generator and the receiver. Used by
//! lib.rs (post() saves, start() loads).

use serde_json::{json, Value};
use std::net::Ipv4Addr;

use crate::chat::{load_json, room, save_json};
use crate::gen::{gen, gen_post};
use crate::rx::rx;
use crate::{lock, DEFAULT_PORT};

/// Gives the path of anc.json, beside the Tap's log. Why: the save and the load use the same file.
fn file() -> std::path::PathBuf {
    wbs_log::log_path().with_file_name("anc.json")
}

/// Writes the settings of the generator and the receiver to anc.json. A failure goes to the log.
///
/// Why: the settings must stay after the Tap restarts. Each POST calls it.
pub(crate) fn save() {
    let v = {
        let g = lock(gen());
        let r = lock(rx());
        let chat = save_json(&lock(room()));
        json!({
            "gen": {"enable": g.enable, "name": g.name, "caption": g.caption, "text": g.text, "art": g.art, "meters": g.meters,
                    "tc": g.tc, "cc": g.cc, "meta": g.meta, "group": g.group, "port": g.port},
            "rx": {"enable": r.enable, "src": r.src, "src_name": r.src_name, "group": r.group, "port": r.port},
            "chat": chat,
            "panels": crate::panels::save_json(),
        })
    };
    if let Err(e) = std::fs::write(file(), serde_json::to_string_pretty(&v).unwrap_or_default()) {
        wbs_log::warn("anc", &format!("could not save {}: {e}", file().display()));
    }
}

/// Reads anc.json, if it is there, into the generator and the receiver. A bad group or port keeps the default.
///
/// Why: start() must give back the settings of the last run before the threads start.
pub(crate) fn load() {
    if let Some(v) = std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        if let Some(g) = v["gen"].as_object() {
            let _ = gen_post(g);
        }
        if let Some(r) = v["rx"].as_object() {
            let mut rr = lock(rx());
            rr.enable = r.get("enable").and_then(Value::as_bool).unwrap_or(false);
            rr.src = r.get("src").and_then(Value::as_str).unwrap_or_default().into();
            rr.src_name = r.get("src_name").and_then(Value::as_str).unwrap_or_default().into();
            if let Some(g) = r.get("group").and_then(Value::as_str).filter(|g| g.parse::<Ipv4Addr>().is_ok()) {
                rr.group = g.into();
            }
            rr.port = r.get("port").and_then(Value::as_u64).and_then(|p| u16::try_from(p).ok()).filter(|p| *p > 0).unwrap_or(DEFAULT_PORT);
        }
        if v["chat"].is_object() {
            load_json(&mut lock(room()), &v["chat"]);
        }
        crate::panels::load_json(&v["panels"]);
    }
}
