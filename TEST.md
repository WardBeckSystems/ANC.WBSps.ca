# Test: ANC

## Automated

From the XTM ([XTM.WBSps.ca](https://github.com/WardBeckSystems/XTM.WBSps.ca)):

```sh
node tools/module-test.mjs ANC.WBSps.ca
```

It runs [test/module-test.json](test/module-test.json): `cargo test -p wbs-anc` (RFC 8331 round trip, a flipped bit is
caught, drop-frame timecode, CDP and captions, a generator frame read back by the receiver), the XTM headless on
MOIP → ANC, and `GET /api/anc` when the Tap answers.

## By hand

1. MOIP → ANC. On the ADG-40 press SEND: its lamp goes green, TIMECODE runs.
2. On the ADR-40 click SOURCE and pick ADG-40 (THIS TAP): RECEIVE lights, the timecode follows the generator's, the
   caption and metadata show, DID SDID lists 6060 ATC TIMECODE, 6101 CEA-708 CDP, 5001 USER DATA, the errors stay dark.
3. Type a new METADATA on the ADG-40: the ADR-40 shows it within a frame.
4. In Wireshark with the NEO dissector (payload type 100), the packets decode as ST 2110-40 with valid checksums.
