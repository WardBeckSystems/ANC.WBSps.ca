// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The plugin that connects ANC to the Tap host: the route /api/anc, the devices and the parameters.
//!
//! Why a separate file: the host contract (wbs_plugin::Plugin) is one job, apart from the generator and the
//! receiver. Used by lib.rs (plug() is re-exported) and by the Tap host, which calls plug().

use wbs_plugin::reply::{loads_obj, refused};
use wbs_plugin::{json_reply, Plugin, RouteResult};

/// The ANC plugin. Why: the host calls its methods for each request and at the start.
struct AncPlugin;

impl Plugin for AncPlugin {
    wbs_plugin::endpoints!();
    fn name(&self) -> &'static str {
        "anc"
    }
    fn devices(&self) -> Vec<wbs_plugin::Device> {
        crate::devices()
    }
    fn start(&self) {
        // When the install profile changes transmit, withdraw or make again the generator's and the chat room's announcements. The sender
        // loop follows the profile without help.
        wbs_common::profile::on_change(|old, new| {
            if old.transmit != new.transmit {
                crate::announce();
            }
        });
        crate::start();
    }
    fn get(&self, path: &str, query: &str) -> Option<RouteResult> {
        if path == "/api/anc/panels" {
            let one = query.split('&').find_map(|q| q.strip_prefix("panel=")).unwrap_or_default();
            return Some(crate::panels::json(one).map(|v| json_reply(&v)));
        }
        (path == "/api/anc").then(|| Ok(json_reply(&crate::status())))
    }
    fn post(&self, path: &str, body: &str) -> Option<RouteResult> {
        (path == "/api/anc").then(|| {
            let d = loads_obj(body)?;
            if let Some(why) = wbs_common::profile::refuse_transmit().filter(|_| crate::would_start(&d)) {
                return Ok(refused(&why));
            }
            crate::post(&d).map(|v| json_reply(&v))
        })
    }
}

/// Registers the ANC plugin and declares its parameters.
///
/// Why: the Tap host calls it once at the start. Without it, /api/anc and the parameters do not exist.
pub fn plug() {
    wbs_plugin::register(&AncPlugin);
    wbs_plugin::params::declare(params());
}

/// Gives the ANC parameters for the registry: anc/….
///
/// Why: IS-07, IS-12, the API card and LOGIC read and write the rack through these parameters.
pub fn params() -> Vec<wbs_plugin::params::Param> {
    use wbs_plugin::params::Param;
    const M: &str = "anc";
    const A: &str = "/api/anc";
    let mut v = vec![
        Param::boolean(M, "anc/gen/enable", "M5040G · SEND").read(A, "/gen/enable").write(A, r#"{"gen": {"enable": $v}}"#).on_air(),
        Param::boolean(M, "anc/gen/meta", "M5040G · META").read(A, "/gen/meta").write(A, r#"{"gen": {"meta": $v}}"#),
        Param::text(M, "anc/gen/caption", "M5040G · CAPTION").read(A, "/gen/caption").write(A, r#"{"gen": {"caption": $v}}"#).on_air(),
        Param::text(M, "anc/gen/text", "M5040G · METADATA (typed; empty = the song)").read(A, "/gen/text").write(A, r#"{"gen": {"text": $v}}"#).on_air(),
        Param::boolean(M, "anc/gen/art", "M5040G · ART (moving ASCII art)").read(A, "/gen/art").write(A, r#"{"gen": {"art": $v}}"#),
        Param::boolean(M, "anc/gen/meters", "M5040G · METERS (the main meters' L and R)").read(A, "/gen/meters").write(A, r#"{"gen": {"meters": $v}}"#),
        Param::boolean(M, "anc/rx/enable", "M5040R · RECEIVE").read(A, "/rx/enable").write(A, r#"{"rx": {"enable": $v}}"#),
        Param::text(M, "anc/rx/src", "M5040R · SOURCE").read(A, "/rx/src").write(A, r#"{"rx": {"src": $v}}"#),
        Param::boolean(M, "anc/chat/enable", "M5040T · CHAT ON").read(A, "/chat/enable").write(A, r#"{"chat": {"enable": $v}}"#).on_air(),
        Param::text(M, "anc/chat/name", "M5040T · MY NAME").read(A, "/chat/name").write(A, r#"{"chat": {"name": $v}}"#),
        Param::text(M, "anc/chat/line", "M5040T · SAY (a chat line)").read(A, "/chat/line").write(A, r#"{"chat": {"line": $v}}"#).on_air(),
        Param::boolean(M, "anc/chat/mxl", "M5040T · MXL (each talker's lines as an MXL data flow)").read(A, "/chat/mxl").write(A, r#"{"chat": {"mxl": $v}}"#),
    ];
    for (id, name) in crate::panels::names() {
        v.push(Param::text(M, format!("anc/panel/{id}/source"), format!("{name} · ANC RECEIVER")).read("/api/anc/panels", format!("/panels/{id}/addr")).write(A, format!(r#"{{"panels": {{"{id}": {{"addr": $v}}}}}}"#)));
    }
    v
}

#[cfg(test)]
mod tests {
    use wbs_plugin::Plugin;

    #[test]
    fn devices_are_the_generator_the_receiver_and_the_chat_room() {
        let d = super::AncPlugin.devices();
        let ids: Vec<(&str, &str)> = d.iter().map(|d| (d.id.as_str(), d.kind.as_str())).collect();
        assert_eq!(ids[..3], [("adg-40", "anc-generator"), ("adr-40", "anc-receiver"), ("adc-40", "anc-chat")]);
        assert_eq!(d[0].extra["port"], crate::DEFAULT_PORT);
        assert_eq!(d[1].extra["group"], crate::default_group().to_string());
        assert_eq!(d[2].extra["group"], crate::chat_group().to_string());
        // Then a receiver for each turret and each panel.
        assert_eq!((ids.len(), ids[3], ids[18]), (19, ("anc-stn1", "anc-receiver"), ("anc-pnl8", "anc-receiver")));
    }
}
