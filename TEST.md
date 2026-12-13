# Test: ANC

## Automated test

Run this command in the XTM ([XTM.WBSps.ca](https://github.com/WardBeckSystems/XTM.WBSps.ca)):

```sh
node tools/module-test.mjs ANC.WBSps.ca
```

The command uses [test/module-test.json](test/module-test.json). It checks these items:

| Check | What it checks |
|---|---|
| `cargo test -p wbs-anc` | The RFC 8331 round trip. A flipped bit is found. The RTP header round trip. Drop-frame timecode. The CDP round trip and a caption row. The TC100 LTC word as ATC. The SDP rate and group. A generator frame that the receiver reads back. Each ART frame is two rows of 608-safe characters. Only `gen.enable: true` is a start. The devices list (ADG-40, ADR-40). |
| The XTM, headless, on MOIP → ANC | 2 modules (ADG-40, ADR-40): one `.anc-gen` and one `.anc-rx` |
| `GET /api/anc` (only when the Tap answers) | The keys `gen`, `rx`, `sources` |

## Test by hand

1. Open MOIP → ANC. On the ADG-40, push SEND. Make sure that the lamp comes on green and TC100 UTC runs.
2. On the ADR-40, click SOURCE and pick ADG-40 (THIS TAP). Make sure that RECEIVE comes on and the timecode follows
   the generator's.
3. Make sure that the caption and the metadata show, and DID SDID lists 6060 ATC TIMECODE, 6101 CEA-708 CDP and
   5001 USER DATA. Make sure that the error lamps stay dark.
4. Click METADATA on the ADG-40 and type a new text. Make sure that the ADR-40 shows it within a frame.
5. Push ART. Make sure that both screens show moving ASCII art.
6. In Wireshark with the NEO dissector (payload type 100), make sure that the packets decode as ST 2110-40 with
   valid checksums.

Last test by hand: not recorded.
