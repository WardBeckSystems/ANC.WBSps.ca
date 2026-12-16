// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The typed GET /api/captions reply (XTM.WBSps.ca#22: one typed state schema for the faces and the crates).
//!
//! Why: the ACC-40 face and the loudness chart read this reply. These structs give its JSON Schema
//! (`rust/schema/captions.schema.json`, written by the test `schema_is_current`), and the XTM makes the TypeScript types
//! from that file (XTM tools/gen-types.mjs → web/api-types.ts).

use schemars::JsonSchema;
use serde::Serialize;

/// What the recognizer does now. Why: the face shows it on one screen.
#[derive(Serialize, JsonSchema, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Off,
    Download,
    Loading,
    Listening,
    Writing,
    Error,
}

/// One caption row: a CEA-608 row of at most 32 characters.
#[derive(Serialize, JsonSchema)]
pub struct CaptionRow {
    /// Its number, as in its ANC record.
    pub seq: u32,
    /// When it was said, unix seconds on the Tap's clock (the TIME of its ANC record).
    pub at: f64,
    /// When its last word was said.
    pub end: f64,
    /// When its ANC record was received, unix seconds (0: not yet, or no libmxl on this machine).
    pub heard: f64,
    /// `at` as UTC hh:mm:ss.
    pub tc: String,
    pub text: String,
}

/// A model that the captioner can use.
#[derive(Serialize, JsonSchema)]
pub struct CaptionModel {
    /// tiny, base or small.
    pub size: String,
    /// The size of the download, MB.
    pub mb: u32,
    /// It is on this machine already, for the language now.
    pub here: bool,
}

/// The GET /api/captions reply: the settings, the recognizer, the two outputs and the rows of the last five minutes.
#[derive(Serialize, JsonSchema)]
pub struct Captions {
    /// Always ACC-40.
    pub id: String,
    /// The Tap's clock, unix milliseconds. Why: the chart places the rows on the browser's clock.
    pub now_ms: f64,
    pub enable: bool,
    /// SEND: the captions also go to the network (ST 2110-40).
    pub send: bool,
    /// The MXL flow of the input.
    pub src: String,
    pub src_label: String,
    pub channels: usize,
    pub rate: u32,
    /// The level of the input, dBFS (−120 for silence).
    pub dbfs: f64,
    pub state: State,
    /// How much of the model is downloaded, 0 to 1 (while `state` is download).
    pub progress: f64,
    /// The model: tiny, base or small.
    pub size: String,
    pub models: Vec<CaptionModel>,
    /// The language that is spoken: en, fr …
    pub lang: String,
    /// The languages to choose from.
    pub langs: Vec<String>,
    /// The intercom is written down too (each turret, panel and line while it talks).
    pub intercom: bool,
    /// How long after its last word the last phrase was written, seconds.
    pub lag_s: f64,
    /// The phrases that the recognizer had no time for.
    pub dropped: u64,
    /// The MXL flow of the audio sent on.
    pub audio_flow: String,
    /// The MXL data flow of the captions ("" before the first one).
    pub anc_flow: String,
    /// Where SEND sends: 239.40.<host octet 4>.3:5040.
    pub dest: String,
    /// The ST 2110-40 packets sent.
    pub sent: u64,
    /// Why this Tap may not transmit ("" when it may).
    pub refused: String,
    /// The MXL library is on this machine: the captions go out, and come back, as an MXL data flow.
    pub mxl: bool,
    pub rows: Vec<CaptionRow>,
    /// The last error ("" for none).
    pub error: String,
}
