// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
use super::*;
use serde_json::json;

/// Checks that a schema file is `now`, or writes it under `WBS_SCHEMA_BLESS=1`.
fn check_schema(file: &str, now: String, test: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../schema").join(file);
    if std::env::var("WBS_SCHEMA_BLESS").is_ok_and(|v| v == "1") {
        std::fs::write(&path, &now).unwrap();
        return;
    }
    assert!(std::fs::read_to_string(&path).unwrap_or_default() == now, "{} is not current: WBS_SCHEMA_BLESS=1 cargo test -p wbs-captions {test}, then node tools/gen-types.mjs in the XTM", path.display());
}

#[test]
fn schema_is_current() {
    check_schema("captions.schema.json", serde_json::to_string_pretty(&schemars::schema_for!(types::Captions)).unwrap() + "\n", "schema_is_current");
}

#[test]
fn post_schema_is_current() {
    let gen = schemars::gen::SchemaSettings::draft07().with(|s| s.option_add_null_type = false).into_generator();
    check_schema("captions-post.schema.json", serde_json::to_string_pretty(&gen.into_root_schema_for::<body::CaptionsPost>()).unwrap() + "\n", "post_schema_is_current");
}

#[test]
fn typed_body_parses_back_and_a_bad_key_fails_whole() {
    let full = body::CaptionsPost { enable: Some(true), send: Some(false), src: Some("wbs-x".into()), size: Some("small".into()), lang: Some("fr".into()), intercom: Some(false), clear: Some(true) };
    for b in [full, body::CaptionsPost::default()] {
        let v = serde_json::to_value(&b).unwrap();
        assert_eq!(body::parse(v.as_object().unwrap()).as_ref(), Ok(&b), "{v}");
    }
    let p = |v: Value| body::parse(v.as_object().unwrap());
    assert!(p(json!({"enable": true, "lang": "xx"})).is_err());
    assert!(p(json!({"size": "huge"})).is_err());
    assert_eq!(p(json!({"send": 1})), Err("send must be true or false".into()));
}

#[test]
fn rows_are_cea608_rows_in_time_and_go_after_five_minutes() {
    assert_eq!(rows_of(""), Vec::<String>::new());
    assert_eq!(rows_of(&"x".repeat(40)), ["x".repeat(32), "x".repeat(8)]);
    let mut g = Caps::default();
    let r = g.say(100.0, 110.0, "the quick brown fox jumps over the lazy dog and then it goes on for a third row");
    assert!(r.len() == 3 && r.iter().all(|r| r.text.chars().count() <= ROW));
    assert!(r[0].at == 100.0 && r.windows(2).all(|w| w[0].end == w[1].at) && (r[2].end - 110.0).abs() < 1e-6);
    g.purge(410.1);
    assert_eq!(g.rows.len(), 0);
}

#[test]
fn it_is_off_and_hears_the_main_bus_until_someone_says_otherwise() {
    let g = Caps::default();
    assert!(!g.enable && !g.send && g.src == MAIN);
}
