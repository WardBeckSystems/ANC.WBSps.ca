// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! ANC plugs in /api/anc and its parameters.

use wbs_plugin::reply::{loads_obj, refused};
use wbs_plugin::{json_reply, Plugin, RouteResult};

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
        // the install profile switches transmit: the generator's announcement withdrawn or made again (its sender
        // loop follows on its own)
        wbs_common::profile::on_change(|old, new| {
            if old.transmit != new.transmit {
                crate::announce();
            }
        });
        crate::start();
    }
    fn get(&self, path: &str, _query: &str) -> Option<RouteResult> {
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

/// Plug ANC into the host.
pub fn plug() {
    wbs_plugin::register(&AncPlugin);
    wbs_plugin::params::declare(params());
}

/// ANC's parameters for the registry (IS-07, IS-12, the API card, LOGIC): anc/….
pub fn params() -> Vec<wbs_plugin::params::Param> {
    use wbs_plugin::params::Param;
    const M: &str = "anc";
    const A: &str = "/api/anc";
    vec![
        Param::boolean(M, "anc/gen/enable", "ADG-40 · SEND").read(A, "/gen/enable").write(A, r#"{"gen": {"enable": $v}}"#).on_air(),
        Param::boolean(M, "anc/gen/meta", "ADG-40 · META").read(A, "/gen/meta").write(A, r#"{"gen": {"meta": $v}}"#),
        Param::text(M, "anc/gen/caption", "ADG-40 · CAPTION").read(A, "/gen/caption").write(A, r#"{"gen": {"caption": $v}}"#).on_air(),
        Param::text(M, "anc/gen/text", "ADG-40 · METADATA (typed; empty = the song)").read(A, "/gen/text").write(A, r#"{"gen": {"text": $v}}"#).on_air(),
        Param::boolean(M, "anc/gen/art", "ADG-40 · ART (moving ASCII art)").read(A, "/gen/art").write(A, r#"{"gen": {"art": $v}}"#),
        Param::boolean(M, "anc/rx/enable", "ADR-40 · RECEIVE").read(A, "/rx/enable").write(A, r#"{"rx": {"enable": $v}}"#),
        Param::text(M, "anc/rx/src", "ADR-40 · SOURCE").read(A, "/rx/src").write(A, r#"{"rx": {"src": $v}}"#),
    ]
}

#[cfg(test)]
mod tests {
    use wbs_plugin::Plugin;

    #[test]
    fn devices_are_the_generator_and_the_receiver() {
        let d = super::AncPlugin.devices();
        let ids: Vec<(&str, &str)> = d.iter().map(|d| (d.id.as_str(), d.kind.as_str())).collect();
        assert_eq!(ids, [("adg-40", "anc-generator"), ("adr-40", "anc-receiver")]);
        assert_eq!(d[0].extra["port"], crate::DEFAULT_PORT);
        assert_eq!(d[1].extra["group"], crate::default_group().to_string());
    }
}
