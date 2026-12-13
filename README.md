# ANC: SMPTE ST 2110-40 ancillary data

ANC.WBSps.ca holds two Ward-Beck modules for ancillary data over IP (SMPTE ST 2110-40, the RFC 8331 RTP payload of
ST 291-1 ANC packets).

- The XTM shows them under **MOIP → ANC**.
- The Ward-Beck Audio Tap runs them (`/api/anc`, crate `wbs-anc`).
- The user asked for them (user, 2026-12-11: "an AnC data receiver module … and an anc data generator that generates
  a meta data payload over SMPTE ST 2110-40 payloads").

| Module | What it does |
|---|---|
| **ADG-40** ANC generator | Sends one RTP packet for each frame (PT 100, 90 kHz, TAI clock) to `239.40.<host octet 4>.1:5040`. Discovery announces it over SAP. Each packet carries ATC timecode, CEA-608 captions in a CEA-708 CDP, and the metadata text. The Tap refuses SEND while the install profile allows no transmitter. |
| **ADR-40** ANC receiver | Joins an ST 2110-40 stream: a stream that Discovery heard, this Tap's own ADG-40, or a group and port. It shows the timecode, the captions, the metadata, and each DID/SDID with its line and count. It counts the errors: RTP sequence gaps, 10-bit parity, checksums, bad CDPs and short payloads. |

What the ADG-40 sends:

| Data | DID / SDID | Line | Contents |
|---|---|---|---|
| ATC timecode (ST 12-2) | 60 / 60 | 9 | Always TC100 UTC, the TCG's own LTC word (user, 2026-12-11: "this should always be the UTC 100 from the tcg"). 100 packets a second. |
| CEA-708 CDP | 61 / 01 | 10 | CEA-608 field 1 captions: the CAPTION text, roll-up 2, each 5 s. One CDP on each fourth frame (25 fps). |
| Metadata | 50 / 01 | 11 | UTF-8, max. 255 bytes. The typed METADATA; with no typed text, the song that plays ("Artist - Title" from MPRIS). |

## Controls

ADG-40 (the generator):

| Control | What it does |
|---|---|
| SEND | Turns the generator on and off. The lamp is green while it sends and red on an error. |
| TC, CC, META | Turn the timecode, the captions and the metadata on and off. |
| ART | Puts random moving ASCII art (`rust/src/art.rs`, 10 pieces) in place of the caption and the metadata. A new piece plays each 12 s (user, 2026-12-12: "a bunch of randome moving asci art as well"). |
| TC100 UTC | The timecode that goes out. Green while it sends. |
| CAPTION | The caption (max. 32 characters). Click it to type into a box (user, 2026-12-12: "in the caption and meta data I would like to be able to type into a box"). ENTER or a click elsewhere keeps the text. Escape keeps the old text. |
| METADATA | The metadata (max. 255 characters). Click it to type. An empty METADATA sends the song that plays. |

ADR-40 (the receiver):

| Control | What it does |
|---|---|
| SOURCE | The stream that it takes. Click it to see the list: ADG-40 (THIS TAP) and each ST 2110-40 stream that Discovery heard. A pick turns RECEIVE on. |
| RECEIVE | Joins the stream and lets it go. The lamp is green while packets come and red on errors. |
| TIMECODE, CAPTION, METADATA | What came. |
| DID SDID | Each DID / SDID that came, with its name. Its lamp is lit while it comes. |
| ERRORS (SEQ, PAR, SUM) | Sequence gaps, parity errors, and checksum errors with bad CDPs and short payloads. Click to set the counts to zero. |

Without the Tap, each module shows **NO TAP**.

## API

```
GET  /api/anc   {gen: {...}, rx: {...}, sources: [{key, name, protocol}]}
POST /api/anc   {"gen": {"enable": true, "tc": true, "cc": true, "meta": true, "art": false, "text": "...", "caption": "...", "name": "...", "group": "239.40.1.1", "port": 5040}}
POST /api/anc   {"rx": {"enable": true, "src": "<Discovery key>"}}  or  {"rx": {"group": "239.40.1.1", "port": 5040}}  or  {"rx": {"clear": true}}
```

`GET` fields:

| Field | Contents |
|---|---|
| `gen` | `enable`, `name`, `caption`, `song`, `text`, `art`, `art_names`, `cap_now`, `meta_now`, `rate`, `tc`, `cc`, `meta`, `group`, `port`, `frames`, `timecode`, `error`, `dest`, `up_s`, `refused` |
| `rx` | `enable`, `src`, `src_name`, `group`, `port`, `packets`, `anc`, `pps`, `seq_gaps`, `parity_errors`, `checksum_errors`, `truncated`, `not_anc`, `cdp_bad`, `from`, `pt`, `fps`, `age_s` (−1: nothing yet), `timecode`, `caption`, `text`, `error`, `dids[]` (`did`, `sdid`, `name`, `count`, `line`, `age_s`) |
| `sources` | Each ST 2110-40 stream that Discovery heard: `key`, `name`, `protocol` |

`POST` limits: `name` max. 64 characters, `caption` max. 32, `text` max. 255, `group` an IPv4 address, `port` 1 … 65535.
`POST {"gen": {"enable": true}}` answers 409 `{refused}` while the install profile allows no transmitter.

The Tap keeps the settings in `anc.json` beside its log. The parameters `anc/gen/enable`, `anc/gen/meta`,
`anc/gen/caption`, `anc/gen/text`, `anc/gen/art`, `anc/rx/enable` and `anc/rx/src` give the same settings to IS-07,
IS-12, the API card and LOGIC.

The packets were written from RFC 8331, ST 12-2 and CEA-708 only. The
[NEOAdvancedTechnology ST 2110-40 Wireshark dissector](https://github.com/NEOAdvancedTechnology/smpte2110-40-dissector)
(GPL) reads them. None of its code is in this repo.

## Files

| File | Job |
|---|---|
| `rust/src/lib.rs` | The shared constants, `GET`/`POST /api/anc`, the devices list and the start |
| `rust/src/gen.rs` | The ADG-40 generator: its state, SDP, SAP announcement and frame loop |
| `rust/src/rx.rs` | The ADR-40 receiver: its state, the join and the read of each packet |
| `rust/src/store.rs` | The settings in `anc.json` |
| `rust/src/st2110_40.rs` | The RFC 8331 writer and reader (10-bit words, parity, checksum, RTP), ATC and CDP |
| `rust/src/art.rs` | The moving ASCII art of the ART key |
| `rust/src/plugin.rs` | The plugin for the Tap host: the route, the devices and the parameters |
| `rust/build.rs` | Writes the plugin's endpoint catalogue |
| `web/index.ts` | The face: the ADG-40 and ADR-40 modules and their clicks |
| `web/anc.ts` | The face's state: the poll of `GET /api/anc` and the `POST`s |
| `web/anc.css` | The face's styles |
| `test/module-test.json` | The checks for `tools/module-test.mjs` (see [TEST.md](TEST.md)) |

The face imports only the XTM shell (`src/app/api-hover`, `src/views/xtm/lib/*`, `src/modules/visible-loop`).

## Licence

Licensed under the Apache License 2.0 (see LICENSE and NOTICE). © 2016 Tony Kuzub, contributor and maintainer.
