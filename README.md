# ANC: SMPTE ST 2110-40 ancillary data

Two Ward-Beck modules for ancillary data over IP (SMPTE ST 2110-40, the RFC 8331 RTP payload of ST 291-1 ANC packets).
The XTM shows them under **MOIP → ANC**, and the Ward-Beck Audio Tap runs them (`/api/anc`).

| Module | What it does |
|---|---|
| **ADG-40** ANC generator | Sends one RTP packet each frame (PT 100, 90 kHz, TAI-timed) to `239.40.<host octet 4>.1:5040`, announced over SAP. Each packet carries ATC timecode (ST 12-2, DID 60/60, line 9, UTC time of day, drop-frame at 29.97/59.94), CEA-608 captions in a CEA-708 CDP (DID 61/01, line 10, roll-up 2, every 5 s) and the metadata text (DID 50/01, line 11, UTF-8, up to 255 bytes). |
| **ADR-40** ANC receiver | Joins any ST 2110-40 stream (one Discovery heard, this Tap's own ADG-40, or a group and port). It shows the timecode, captions and metadata, every DID/SDID with its line and count, and the errors: RTP sequence gaps, 10-bit parity, checksums, bad CDPs and short payloads. |

## Layout

- `web/`: the XTM faces (`index.ts`, the state in `anc.ts`, `anc.css`)
- `rust/`: the Tap crate `wbs-anc`. `st2110_40.rs` holds the RFC 8331 writer and reader (10-bit words, parity, checksum, RTP), ATC and CDP. `lib.rs` holds the generator and receiver.

## API

```
GET  /api/anc   {gen: {...}, rx: {...}, sources: [{key, name, protocol}]}
POST /api/anc   {"gen": {"enable": true, "rate": "29.97", "tc": true, "cc": true, "meta": true, "text": "...", "caption": "...", "group": "239.40.1.1", "port": 5040}}
POST /api/anc   {"rx": {"enable": true, "src": "<Discovery key>"}}  or  {"rx": {"group": "239.40.1.1", "port": 5040}}  or  {"rx": {"clear": true}}
```

The packets were written from RFC 8331, ST 12-2 and CEA-708 themselves. The
[NEOAdvancedTechnology ST 2110-40 Wireshark dissector](https://github.com/NEOAdvancedTechnology/smpte2110-40-dissector)
(GPL) reads them. None of its code is in this repo.

Licensed under the Apache License 2.0 (see LICENSE and NOTICE).
