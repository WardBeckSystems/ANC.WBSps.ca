# ANC: SMPTE ST 2110-40 ancillary data

ANC.WBSps.ca holds four Ward-Beck modules for ancillary data over IP (SMPTE ST 2110-40, the RFC 8331 RTP payload of
ST 291-1 ANC packets).

- The XTM shows them under **MOIP → ANC**.
- The Ward-Beck Audio Tap runs them (`/api/anc`, crate `wbs-anc`; the captioner `/api/captions`, crate `wbs-captions`, in a process of its own).
- The user asked for them (user, 2026-12-11: "an AnC data receiver module … and an anc data generator that generates
  a meta data payload over SMPTE ST 2110-40 payloads").

Until 2026|59 their numbers were ADG-40 (now M5040G), ADR-40 (M5040R), ADC-40 (M5040T) and ACC-40 (M5040C). The stored ids
(`adg-40`, `adr-40`, `adc-40`, `acc40`) did not change. 5040 is the network port that they use.

| Module | What it does |
|---|---|
| **M5040G** ANC generator | Sends one RTP packet for each frame (PT 100, 90 kHz, TAI clock) to `239.40.<host octet 4>.1:5040`. Discovery announces it over SAP. Each packet carries ATC timecode, CEA-608 captions in a CEA-708 CDP, and the metadata text. The Tap refuses SEND while the install profile allows no transmitter. |
| **M5040T** ANC chat room | Me and five talkers, other people (issue #1). Each line is typed; ENTER sends it at once as one ANC packet (DID 50 / SDID 02) of metadata fields (sender, sequence, time, name, text) to `239.40.<host octet 4>.2:5040`, ten times in about 1 s. Each seat is set by an ANC address or a pointer to a flow, shows that person's lines and drops the repeats. Every line goes into the Tap's log and into `anc-chat.jsonl` beside it. Discovery announces the room over SAP. The Tap refuses CHAT and a line while the install profile allows no transmitter. Each talker's lines are also written as an MXL data flow (see MXL below), and a seat can listen to an MXL data flow on this machine. |
| **M5040R** ANC receiver | Joins an ST 2110-40 stream: a stream that Discovery heard, this Tap's own M5040G, or a group and port. It shows the timecode, the captions, the metadata, and each DID/SDID with its line and count. It counts the errors: RTP sequence gaps, 10-bit parity, checksums, bad CDPs and short payloads. |
| **M5040C** ANC closed captioner | Speech to text: it listens to an MXL flow (new: the main bus) and writes what is said as closed captions, 1 to 6 s late. Each row (max. 32 characters) is ANC with the time that it was said. The XTM's loudness chart fades the rows in over its trace. See [Closed captions](#closed-captions). |

What the M5040G sends:

| Data | DID / SDID | Line | Contents |
|---|---|---|---|
| ATC timecode (ST 12-2) | 60 / 60 | 9 | Always TC100 UTC, the TCG's own LTC word (user, 2026-12-11: "this should always be the UTC 100 from the tcg"). 100 packets a second. |
| CEA-708 CDP | 61 / 01 | 10 | CEA-608 field 1 captions: the CAPTION text, roll-up 2, each 5 s. One CDP on each fourth frame (25 fps). |
| Metadata | 50 / 01 | 11 | UTF-8, max. 255 bytes. The typed METADATA; with no typed text, the song that plays ("Artist - Title" from MPRIS). |

A chat line (DID 50 / SDID 02, line 12) is ANC metadata, not plain text (owner, 2026-12-14). Its UDW is a record: the
format byte `01`, then fields, each a tag (8 bits), a length (8 bits) and the value:

| Tag | Field | Value |
|---|---|---|
| 1 | SENDER | 32 bits, big-endian: the talker's id, fixed for each Tap (made from its address), written as 8 hex digits |
| 2 | SEQ | 32 bits, big-endian: the line's number, one up for each line (it starts from the clock) |
| 3 | TIME | 64 bits, big-endian: when the line was said, UTC milliseconds since 1970 |
| 4 | NAME | UTF-8, max. 32 bytes: the talker's name |
| 5 | TEXT | UTF-8: the line |

SENDER and SEQ must be there; a reader skips a tag it does not know. The whole UDW is max. 255 bytes: the text is cut
on a character to what is left (194 bytes with a name of 32). A record without TEXT is a presence packet: the room
sends one each second, so each seat shows the talker's name before the first line. A seat drops repeats by SENDER and
SEQ, and the transcript stamps each line with its TIME (shown as TC100 UTC).

A seat's address: `<group>[:<port>]` (an ANC address, port 5040 when left out), `mxl:<flow id>` (a pointer to an MXL
data flow on this machine), `@own` / `THIS TAP` (this Tap's own room), `NONE`, or the Discovery key of an ST 2110-40
stream. `/<sender>` after it (1 to 8 hex digits) keeps only that person's lines. My own address is
`<my group>:5040/<my sender>` (`chat.addr`); it is the one to give the other people.

## Closed captions

The user asked for it (user, 2026-12-14: "build a rust audio to closed captions", "use an open source voice to text
library in rust", "these can be a bit delayed", "a loudness anc overlay").

```text
INPUT (MXL flow) -> 16 kHz mono -> phrases -> Whisper -> rows of 32 characters -> ANC
       \-> wbs-captions-audio (the same audio, sent on)
```

- **The recognizer** is OpenAI's open-source Whisper (MIT), run by [candle](https://github.com/huggingface/candle)
  (Apache 2.0 / MIT), all in Rust, on the CPU: at most half the cores (max. 4), at a low priority. No audio leaves the
  machine.
- **The model** (TINY 151 MB, BASE 290 MB, SMALL 967 MB; English, or every language) is downloaded from
  huggingface.co with `curl` the first time that CAPTION is on with it, checked by its SHA-256, and kept in
  `models/whisper-<name>` beside the Tap's log.
- **A phrase** ends after 0.4 s of quiet, or is cut at its quietest place after 5 s. Music and noise that Whisper is not
  sure of give no row, but a sung line or a noisy place can give wrong words: it is a machine's hearing.
- **Speed:** BASE needs about 1 s for a phrase and SMALL about 3 s on a busy 6-core PC; TINY is the fastest and hears
  worst. The decoder has a memory (`decoder.rs`), so each word costs one step. When it falls behind, it takes the phrases
  that wait (up to 18 s) in one look.
- **Each row is ANC twice:** a timed record (DID 50 / SDID 02, the M5040T's fields, NAME `CAPTIONS`, TIME = when it was
  said, sent five times) and CEA-608 pairs in a CDP (DID 61 / SDID 01, 25 a second).
- **Where it goes:** the MXL data flow `M5040C CAPTIONS` (when libmxl is installed), and while SEND is on also
  `239.40.<host octet 4>.3:5040`, announced over SAP. The Tap refuses SEND while the install profile allows no
  transmitter.
- **Reception:** the Tap reads the MXL flow back. A row is `heard` (green) when its record came in, and only then does
  the loudness chart show it.
- The rows stay five minutes, in memory only. No text goes to the log or the disk.
- With SEND off and no page open, the Tap sleeps and the captioner sleeps with it. SEND keeps the Tap awake.

```
GET  /api/captions   {enable, send, src, state, size, lang, rows: [{seq, at, end, heard, tc, text}], ...}
POST /api/captions   {"enable": true, "send": false, "src": "<MXL flow>", "size": "tiny|base|small", "lang": "en", "clear": true}
```

| M5040C control | What it does |
|---|---|
| INPUT | The MXL flow that it listens to. The lamp is green while there is sound. |
| WHISPER | OFF, DOWNLOAD %, LOADING, LISTENING, WRITING, or the fault. The tooltip gives the delay. |
| MODEL, LANGUAGE | Lists. A larger model hears better and works harder. |
| CAPTION | Speech to text on or off. |
| SEND | The captions to the network too. |
| CAPTIONS | The rows, newest at the foot, with the time that each was said (UTC). CLEAR takes them away. |

## How to use

In the XTM, open MOIP → ANC. To see data go round with no other equipment, push SEND on the M5040G, then pick M5040G
(THIS TAP) at SOURCE on the M5040R. SEND and CHAT go out on the network.

## Controls

M5040G (the generator):

| Control | What it does |
|---|---|
| SEND | Turns the generator on and off. The lamp is green while it sends and red on an error. |
| TC, CC, META | Turn the timecode, the captions and the metadata on and off. |
| ART | Puts random moving ASCII art (`rust/src/art.rs`, 10 pieces) in place of the caption and the metadata. A new piece plays each 12 s (user, 2026-12-12: "a bunch of randome moving asci art as well"). |
| TC100 UTC | The timecode that goes out. Green while it sends. |
| CAPTION | The caption (max. 32 characters). Click it to type into a box (user, 2026-12-12: "in the caption and meta data I would like to be able to type into a box"). ENTER or a click elsewhere keeps the text. Escape keeps the old text. |
| METADATA | The metadata (max. 255 characters). Click it to type. An empty METADATA sends the song that plays. |

M5040R (the receiver):

| Control | What it does |
|---|---|
| SOURCE | The stream that it takes. Click it to see the list: M5040G (THIS TAP) and each ST 2110-40 stream that Discovery heard. A pick turns RECEIVE on. |
| RECEIVE | Joins the stream and lets it go. The lamp is green while packets come and red on errors. |
| TIMECODE, CAPTION, METADATA | What came. |
| DID SDID | Each DID / SDID that came, with its name. Its lamp is lit while it comes. |
| ERRORS (SEQ, PAR, SUM) | Sequence gaps, parity errors, and checksum errors with bad CDPs and short payloads. Click to set the counts to zero. |

M5040T (the chat room):

| Control | What it does |
|---|---|
| CHAT | Joins and leaves the room: my presence goes out and the five seats listen. Saying a line turns it on. The lamp is green in the room, red on an error or a refusal. |
| MXL | Writes each talker's lines as an MXL data flow (on by default). The lamp is green while the room writes, red on an MXL error. Without libmxl the key is dark and cannot be pressed: the room works over the network alone. |
| SEAT | A setting ring: ME, then SEAT 2 … 6. BACK and NEXT step round it; a click on its screen gives the list. It picks the row that ADDRESS shows; a click on a row picks it too, and the picked row glows. |
| ADDRESS | The picked seat's address on a red screen: the place (`239.40.7.2:5040`, `MXL:<flow id>`, THIS TAP or NONE) and, on the second row, the person it keeps (`/<sender>`, else ANY TALKER). Click it to type an address on the dot keyboard; ENTER sets the seat, and an empty address or NONE empties it. On ME it shows my own address in green, to give the other people. |
| Row 1 (me) | My name on yellow and my last line. Click the line to type a new one on the dot keyboard; ENTER sends it at once. Click the name to rename me. |
| Rows 2-6 (the talkers) | Each talker's name on yellow (the seat's label, else the name the talker sends), a lamp lit for 5 s after a line, and the last line. Click the name to type the seat's label. Click the row for the list: NONE, TYPE AN ADDRESS, THIS TAP (a test on one box), an ST 2110-40 stream that Discovery heard, or an MXL data flow on this machine (MXL …). |
| TRANSCRIPT | The last lines, oldest first: each line's time (the sender's TIME as TC100 UTC, to the second), who and what; mine green, the talkers' red. The hover gives the whole timecode, the sender id and the line number. |

Without the Tap, each module shows **NO TAP**.

## API

```
GET  /api/anc   {gen: {...}, rx: {...}, sources: [{key, name, protocol}]}
POST /api/anc   {"gen": {"enable": true, "tc": true, "cc": true, "meta": true, "art": false, "text": "...", "caption": "...", "name": "...", "group": "239.40.1.1", "port": 5040}}
POST /api/anc   {"rx": {"enable": true, "src": "<Discovery key>"}}  or  {"rx": {"group": "239.40.1.1", "port": 5040}}  or  {"rx": {"clear": true}}
POST /api/anc   {"chat": {"enable": true, "name": "ANTHONY", "line": "STAND BY", "clear": false, "mxl": true,
                          "seats": [{"addr": "239.40.7.2:5040/1A2B3C4D", "name": "PRODUCER"}, {"addr": "mxl:<flow id>"}, {"src": "<Discovery key>"}, {"src": "@own"}, {"addr": "NONE"}]}}
```

`GET` fields:

| Field | Contents |
|---|---|
| `gen` | `enable`, `name`, `caption`, `song`, `text`, `art`, `art_names`, `cap_now`, `meta_now`, `rate`, `tc`, `cc`, `meta`, `group`, `port`, `frames`, `timecode`, `error`, `dest`, `up_s`, `refused` |
| `rx` | `enable`, `src`, `src_name`, `group`, `port`, `packets`, `anc`, `pps`, `seq_gaps`, `parity_errors`, `checksum_errors`, `truncated`, `not_anc`, `cdp_bad`, `from`, `pt`, `fps`, `age_s` (−1: nothing yet), `timecode`, `caption`, `text`, `error`, `dids[]` (`did`, `sdid`, `name`, `count`, `line`, `age_s`) |
| `chat` | `enable`, `name`, `line` (my last line), `addr` (my address), `sender` (my sender id), `group`, `port`, `dest`, `sent`, `error`, `rate`, `refused`, `mxl` (the setting), `mxl_on` (it writes: the setting and libmxl loaded), `mxl_loaded`, `mxl_flow` (my flow id), `mxl_grains`, `mxl_error`, `mxl_sources[]` (the MXL data flows on this machine: `key` = `mxl:<flow id>`, `name`, `protocol` MXL), `transcript` (the path of `anc-chat.jsonl`), `seats[]` (`src`, `src_name`, `name`, `talker`, `shown`, `group`, `port`, `packets`, `lines`, `age_s`, `line_age_s`, `last_line`, `error`, `kind` = `""` / `net` / `mxl`, `mxl_flow`, `addr`, `sender` (the person it keeps, `""` = anyone), `heard_sender`), `lines[]` (the last 50, oldest first: `at` and `tc` (the line's TIME), `heard`, `seat` 0 = me, `sender`, `name`, `text`, `seq`) |
| `sources` | Each ST 2110-40 stream that Discovery heard: `key`, `name`, `protocol` |

`POST` limits: `name` max. 64 characters, `caption` max. 32, `text` max. 255, `group` an IPv4 address, `port` 1 … 65535.
`POST {"gen": {"enable": true}}`, `{"chat": {"enable": true}}` and `{"chat": {"line": "…"}}` answer 409 `{refused}`
while the install profile allows no transmitter. In `chat`: `name` max. 32 bytes; `seats` up to 5, `null` leaves a
seat; `addr` is an address as above; `src` is a Discovery key, `@own` (this Tap's room), `mxl:<flow id>` (an MXL data
flow) or `""` (an empty seat); `sender` (8 hex digits, `""` = anyone) sets the person a seat keeps.

Each line is logged once, in the Tap's log (`anc-chat`, `<TC100> NAME: text`, the TC100 of the line's TIME) and in
`anc-chat.jsonl` beside the log (one JSON object a line, with no time limit). How long the log is kept is not decided
yet (owner, 2026-12-14); until then it stays so: the file keeps every line, the Tap keeps the last 200 in memory, the
API gives the last 50 and the face shows the last 12.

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
restart. The labels are `M5040T <MY NAME>` and `M5040T SEAT <n> <talker>`.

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

## Reuse it

- **The wire format:** the crate `wbs-anc-wire` (`rust/wire`) writes and reads ST 2110-40 packets, timecode, caption pairs
  and text lines. See `rust/examples/use_it.rs`.
- **Speech to text:** the crate `wbs-speech` (`rust/speech`) cuts audio into phrases, runs Whisper and gives timed caption
  rows. The M5040C and the C303 are built on it.
- **In the Tap:** `wbs_anc::plug()` adds the generator, the receiver and the chat room, and `wbs_captions::plug()` adds the
  captioner. The crates take their versions from the Tap's workspace.
- **As a face:** `AncView` in `web/index.ts` draws the four modules into an element.
- It is not a plugin for an audio program, and not an insert.

## Files

| File | Job |
|---|---|
| `rust/src/lib.rs` | The shared constants, `GET`/`POST /api/anc`, the devices list and the start |
| `rust/src/gen.rs` | The M5040G generator: its state, SDP, SAP announcement and frame loop |
| `rust/src/rx.rs` | The M5040R receiver: its state, the join and the read of each packet |
| `rust/src/chat.rs` | The M5040T chat room: the line's UDW, the seats, the repeats, the log, the transcript and the MXL data flows |
| `rust/src/store.rs` | The settings in `anc.json` |
| `rust/wire/` | The wire format, a library that both crates use: the timed record, the CEA-608 pairs, the MXL grain |
| `rust/captions/` | The M5040C: `hear.rs` (audio), `stt.rs` (its loop), `send.rs` (ANC out and back). It writes down one flow; the intercom has the C303s ([Captioner](https://github.com/WardBeckSystems/Captioner.WBSps.ca)) |
| `rust/speech/` | Speech to text as a library, for the M5040C and each C303: `cut.rs` (phrases), `whisper.rs`, `decoder.rs` (its words, one at a time), `model.rs` (the download), `rows.rs` (caption rows) |
| `rust/wire/` `queue.rs` | What a captioner has to send: timed records and CEA-608, 25 times a second |
| `rust/wire/src/st2110_40.rs` | The RFC 8331 writer and reader (10-bit words, parity, checksum, RTP), ATC and CDP |
| `rust/src/art.rs` | The moving ASCII art of the ART key |
| `rust/src/plugin.rs` | The plugin for the Tap host: the route, the devices and the parameters |
| `rust/build.rs` | Writes the plugin's endpoint catalogue |
| `web/index.ts` | The face: the M5040G, M5040R and M5040T modules and their clicks |
| `web/anc.ts` | The face's state: the poll of `GET /api/anc` and the `POST`s |
| `web/captions-face.ts`, `web/captions.ts` | The M5040C module, and its state (the loudness chart reads it too) |
| `web/anc.css` | The face's styles |
| `test/module-test.json` | The checks for `tools/module-test.mjs` (see [TEST.md](TEST.md)) |

The face imports only the XTM shell (`src/app/api-hover`, `src/views/xtm/lib/*`, `src/modules/visible-loop`).

## Licence

Licensed under the Apache License 2.0 (see LICENSE and NOTICE). © 2016 Tony Kuzub, contributor and maintainer.
