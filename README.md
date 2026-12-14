# ANC: SMPTE ST 2110-40 ancillary data

ANC.WBSps.ca holds three Ward-Beck modules for ancillary data over IP (SMPTE ST 2110-40, the RFC 8331 RTP payload of
ST 291-1 ANC packets).

- The XTM shows them under **MOIP → ANC**.
- The Ward-Beck Audio Tap runs them (`/api/anc`, crate `wbs-anc`).
- The user asked for them (user, 2026-12-11: "an AnC data receiver module … and an anc data generator that generates
  a meta data payload over SMPTE ST 2110-40 payloads").

| Module | What it does |
|---|---|
| **ADG-40** ANC generator | Sends one RTP packet for each frame (PT 100, 90 kHz, TAI clock) to `239.40.<host octet 4>.1:5040`. Discovery announces it over SAP. Each packet carries ATC timecode, CEA-608 captions in a CEA-708 CDP, and the metadata text. The Tap refuses SEND while the install profile allows no transmitter. |
| **ADC-40** ANC chat room | Me and five talkers (issue #1). Each line I say goes out as one ANC packet (DID 50 / SDID 02) to `239.40.<host octet 4>.2:5040`, ten times in about 1 s. Each seat listens to one talker's stream and drops the repeats. Every line goes into the Tap's log and into `anc-chat.jsonl` beside it. Discovery announces the room over SAP. The Tap refuses CHAT and a line while the install profile allows no transmitter. Each talker's lines are also written as an MXL data flow (see MXL below), and a seat can listen to an MXL data flow on this machine. |
| **ADR-40** ANC receiver | Joins an ST 2110-40 stream: a stream that Discovery heard, this Tap's own ADG-40, or a group and port. It shows the timecode, the captions, the metadata, and each DID/SDID with its line and count. It counts the errors: RTP sequence gaps, 10-bit parity, checksums, bad CDPs and short payloads. |

What the ADG-40 sends:

| Data | DID / SDID | Line | Contents |
|---|---|---|---|
| ATC timecode (ST 12-2) | 60 / 60 | 9 | Always TC100 UTC, the TCG's own LTC word (user, 2026-12-11: "this should always be the UTC 100 from the tcg"). 100 packets a second. |
| CEA-708 CDP | 61 / 01 | 10 | CEA-608 field 1 captions: the CAPTION text, roll-up 2, each 5 s. One CDP on each fourth frame (25 fps). |
| Metadata | 50 / 01 | 11 | UTF-8, max. 255 bytes. The typed METADATA; with no typed text, the song that plays ("Artist - Title" from MPRIS). |

A chat line (DID 50 / SDID 02, line 12): the line's sequence (16 bits), the length of the talker's name (8 bits), the
name (max. 32 bytes), then the UTF-8 text. The whole UDW is max. 255 bytes, cut on a character. A packet with no text
is a presence packet: the room sends one each second, so each seat shows the talker's name before the first line.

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

ADC-40 (the chat room):

| Control | What it does |
|---|---|
| CHAT | Joins and leaves the room: my presence goes out and the five seats listen. Saying a line turns it on. The lamp is green in the room, red on an error or a refusal. |
| MXL | Writes each talker's lines as an MXL data flow (on by default). The lamp is green while the room writes, red on an MXL error. Without libmxl the key is dark and cannot be pressed: the room works over the network alone. |
| Row 1 (me) | My name on yellow and my last line. Click the line to type a new one on the dot keyboard; ENTER says it. Click the name to rename me. |
| Rows 2-6 (the talkers) | Each talker's name on yellow (the seat's label, else the name the talker sends), a lamp lit for 5 s after a line, and the last line. Click a row to pick the seat's talker: NONE, THIS TAP (a test on one box), an ST 2110-40 stream that Discovery heard, or an MXL data flow on this machine (MXL …). |
| TRANSCRIPT | The last lines, mine green and the talkers' red, the newest at the bottom. The hover gives each line's TC100 timecode. |

Without the Tap, each module shows **NO TAP**.

## API

```
GET  /api/anc   {gen: {...}, rx: {...}, sources: [{key, name, protocol}]}
POST /api/anc   {"gen": {"enable": true, "tc": true, "cc": true, "meta": true, "art": false, "text": "...", "caption": "...", "name": "...", "group": "239.40.1.1", "port": 5040}}
POST /api/anc   {"rx": {"enable": true, "src": "<Discovery key>"}}  or  {"rx": {"group": "239.40.1.1", "port": 5040}}  or  {"rx": {"clear": true}}
POST /api/anc   {"chat": {"enable": true, "name": "ANTHONY", "line": "STAND BY", "clear": false, "mxl": true,
                          "seats": [{"src": "<Discovery key>"}, {"src": "@own"}, {"src": "mxl:<flow id>"}, {"group": "239.40.7.2", "port": 5040, "name": "PRODUCER"}, {"src": ""}]}}
```

`GET` fields:

| Field | Contents |
|---|---|
| `gen` | `enable`, `name`, `caption`, `song`, `text`, `art`, `art_names`, `cap_now`, `meta_now`, `rate`, `tc`, `cc`, `meta`, `group`, `port`, `frames`, `timecode`, `error`, `dest`, `up_s`, `refused` |
| `rx` | `enable`, `src`, `src_name`, `group`, `port`, `packets`, `anc`, `pps`, `seq_gaps`, `parity_errors`, `checksum_errors`, `truncated`, `not_anc`, `cdp_bad`, `from`, `pt`, `fps`, `age_s` (−1: nothing yet), `timecode`, `caption`, `text`, `error`, `dids[]` (`did`, `sdid`, `name`, `count`, `line`, `age_s`) |
| `chat` | `enable`, `name`, `line` (my last line), `group`, `port`, `dest`, `sent`, `error`, `rate`, `refused`, `mxl` (the setting), `mxl_on` (it writes: the setting and libmxl loaded), `mxl_loaded`, `mxl_flow` (my flow id), `mxl_grains`, `mxl_error`, `mxl_sources[]` (the MXL data flows on this machine: `key` = `mxl:<flow id>`, `name`, `protocol` MXL), `transcript` (the path of `anc-chat.jsonl`), `seats[]` (`src`, `src_name`, `name`, `talker`, `shown`, `group`, `port`, `packets`, `lines`, `age_s`, `line_age_s`, `last_line`, `error`, `kind` = `""` / `net` / `mxl`, `mxl_flow`), `lines[]` (the last 50: `at`, `tc`, `seat` 0 = me, `name`, `text`, `seq`) |
| `sources` | Each ST 2110-40 stream that Discovery heard: `key`, `name`, `protocol` |

`POST` limits: `name` max. 64 characters, `caption` max. 32, `text` max. 255, `group` an IPv4 address, `port` 1 … 65535.
`POST {"gen": {"enable": true}}`, `{"chat": {"enable": true}}` and `{"chat": {"line": "…"}}` answer 409 `{refused}`
while the install profile allows no transmitter. In `chat`: `name` max. 32 bytes; `seats` up to 5, `null` leaves a
seat; `src` is a Discovery key, `@own` (this Tap's room), `mxl:<flow id>` (an MXL data flow) or `""` (an empty seat).

Each line is logged once, in the Tap's log (`anc-chat`, `<TC100> NAME: text`) and in `anc-chat.jsonl` beside the log
(one JSON object a line, with no time limit).

The Tap keeps the settings in `anc.json` beside its log (the room: CHAT, MXL, my name and the seats). The parameters
`anc/gen/enable`, `anc/gen/meta`, `anc/gen/caption`, `anc/gen/text`, `anc/gen/art`, `anc/rx/enable`, `anc/rx/src`,
`anc/chat/enable`, `anc/chat/name`, `anc/chat/line` and `anc/chat/mxl` give the same settings to IS-07, IS-12, the
API card and LOGIC.

## MXL

The room writes each talker's chat ANC as an MXL data flow (issue #1: "ANC being written and created as MXL flows"):
one flow for me and one for each network seat, six for the full room. Each flow is `urn:x-nmos:format:data`,
`video/smpte291`, 100 grains a second (TC100), in the domain `domain-wbs-anc` under the MXL root, with 2 s of history.
A grain is the frame's RFC 8331 payload from its Length field on (the SDK stores no RTP header and no extended
sequence number), with only the 50 / 02 chat packets. My flow gets each frame that I send (each line ten times, and the
presence each second); a seat's flow gets each frame heard on that seat. The flow ids are fixed, made from the host
address and the seat (`adc40:<host>:me`, `adc40:<host>:seat-2` … `seat-6`), so their readers find them again after a
restart. The labels are `ADC-40 <MY NAME>` and `ADC-40 SEAT <n> <talker>`.

A seat on an MXL data flow (`mxl:<flow id>`) reads the flow's new grains each 100 ms, from its head on, and drops the
repeats by the sequence as a network seat does. Its lines are logged the same way; it is not written to a flow again.
Any `video/smpte291` flow on this machine can be a seat, for example another room's flow, or this room's own flow for
a test on one box.

The writes and reads go through the Tap's `mxl_sdk` service (`apps/mxl-sdk`, the MXL SDK's GrainWriter and
GrainReader), so this crate does not depend on it. The SDK needs libmxl at run time (`linux/build-mxl-sdk.sh`, or
`WBS_MXL_SO`). Without it the room works over the network alone and the face shows MXL off. MXL is shared memory on
this machine, not a network transmitter: the install profile's refusal stops the network send only.

The packets were written from RFC 8331, ST 12-2 and CEA-708 only. The
[NEOAdvancedTechnology ST 2110-40 Wireshark dissector](https://github.com/NEOAdvancedTechnology/smpte2110-40-dissector)
(GPL) reads them. None of its code is in this repo.

## Files

| File | Job |
|---|---|
| `rust/src/lib.rs` | The shared constants, `GET`/`POST /api/anc`, the devices list and the start |
| `rust/src/gen.rs` | The ADG-40 generator: its state, SDP, SAP announcement and frame loop |
| `rust/src/rx.rs` | The ADR-40 receiver: its state, the join and the read of each packet |
| `rust/src/chat.rs` | The ADC-40 chat room: the line's UDW, the seats, the repeats, the log, the transcript and the MXL data flows |
| `rust/src/store.rs` | The settings in `anc.json` |
| `rust/src/st2110_40.rs` | The RFC 8331 writer and reader (10-bit words, parity, checksum, RTP), ATC and CDP |
| `rust/src/art.rs` | The moving ASCII art of the ART key |
| `rust/src/plugin.rs` | The plugin for the Tap host: the route, the devices and the parameters |
| `rust/build.rs` | Writes the plugin's endpoint catalogue |
| `web/index.ts` | The face: the ADG-40, ADR-40 and ADC-40 modules and their clicks |
| `web/anc.ts` | The face's state: the poll of `GET /api/anc` and the `POST`s |
| `web/anc.css` | The face's styles |
| `test/module-test.json` | The checks for `tools/module-test.mjs` (see [TEST.md](TEST.md)) |

The face imports only the XTM shell (`src/app/api-hover`, `src/views/xtm/lib/*`, `src/modules/visible-loop`).

## Licence

Licensed under the Apache License 2.0 (see LICENSE and NOTICE). © 2016 Tony Kuzub, contributor and maintainer.
