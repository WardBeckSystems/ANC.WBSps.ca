// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! SMPTE ST 2110-40 ancillary data: the RTP payload of RFC 8331 (SMPTE ST 291-1 ANC packets in IP). This file writes
//! and reads it from the RFC only. A Wireshark dissector (NEOAdvancedTechnology/smpte2110-40-dissector) reads what
//! this file writes. None of its code is in this file.
//!
//! Why a separate file: the wire format is one job, with no state, no threads and no network. Used by gen.rs (the
//! writer), rx.rs (the reader) and lib.rs (Rate, Tc).
//!
//! RTP payload (after the 12-byte RTP header):
//! ```text
//!  Extended Sequence Number (16) | Length (16)            Length: octets from the first ANC packet's C bit on
//!  ANC_Count (8) | F (2) | reserved (22)
//!  per ANC packet:
//!    C (1) | Line_Number (11) | Horizontal_Offset (12) | S (1) | StreamNum (7)
//!    DID (10) | SDID (10) | Data_Count (10) | User_Data_Words (10 each) | Checksum_Word (10)
//!    word_align: zero bits to the next 32-bit boundary
//! ```
//! A 10-bit word is the 8-bit value, with its even parity in b8 and b9 = !b8. The checksum is the 9-bit sum of DID,
//! SDID, Data_Count and the UDWs (their b0-b8), with b9 = !b8.

/// One ST 291 ANC packet. Why: the writer takes these packets, and the reader gives them back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AncPacket {
    /// The colour-difference channel (else luma).
    pub c: bool,
    pub line: u16,
    pub hoffset: u16,
    /// StreamNum, if used (S = 1).
    pub stream: Option<u8>,
    pub did: u8,
    pub sdid: u8,
    /// The 8-bit values of the user data words.
    pub udw: Vec<u8>,
}

/// A received ANC packet, with the result of its parity and checksum checks.
///
/// Why: the receiver counts the parity and checksum errors of each packet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    pub pkt: AncPacket,
    pub parity_errors: u32,
    pub checksum_ok: bool,
}

/// Gives the 10-bit word of an 8-bit value: b8 even parity, b9 its complement. Why: ST 291 words are 10-bit.
pub fn word10(v: u8) -> u16 {
    let p = (v.count_ones() & 1) as u16;
    (v as u16) | (p << 8) | ((p ^ 1) << 9)
}

/// Tells if the parity of this 10-bit word is correct. Why: the receiver counts parity errors.
pub fn parity_ok(w: u16) -> bool {
    let p = ((w as u8).count_ones() & 1) as u16;
    (w >> 8) & 1 == p && (w >> 9) & 1 == p ^ 1
}

/// Gives the checksum word of these 10-bit words: the 9-bit sum, b9 = !b8. Why: each ANC packet ends with it.
pub fn checksum(words: &[u16]) -> u16 {
    let s = words.iter().fold(0u16, |a, w| (a + (w & 0x1FF)) & 0x1FF);
    s | ((!(s >> 8) & 1) << 9)
}

/// Writes fields of any bit width into bytes, MSB first. Why: the RFC 8331 fields are not byte-aligned.
struct BitWriter {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}
impl BitWriter {
    /// Gives an empty writer. Why: each payload body starts empty.
    fn new() -> Self {
        BitWriter { out: Vec::new(), acc: 0, n: 0 }
    }
    /// Writes the low `bits` bits of `v`. Why: each RFC 8331 field has its own width.
    fn put(&mut self, v: u64, bits: u32) {
        self.acc = (self.acc << bits) | (v & ((1u64 << bits) - 1));
        self.n += bits;
        while self.n >= 8 {
            self.n -= 8;
            self.out.push((self.acc >> self.n) as u8);
        }
    }
    /// Gives the number of bits written. Why: align32 needs it.
    fn bits(&self) -> usize {
        self.out.len() * 8 + self.n as usize
    }
    /// Writes zero bits to the next 32-bit boundary. Why: each ANC packet ends on a 32-bit boundary (word_align).
    fn align32(&mut self) {
        let pad = (32 - self.bits() % 32) % 32;
        if pad > 0 {
            self.put(0, pad as u32);
        }
    }
}

/// Reads fields of any bit width from bytes, MSB first. Why: the RFC 8331 fields are not byte-aligned.
struct BitReader<'a> {
    b: &'a [u8],
    pos: usize,
}
impl BitReader<'_> {
    /// Reads `bits` bits. Gives None at the end of the data. Why: each RFC 8331 field has its own width.
    fn get(&mut self, bits: usize) -> Option<u32> {
        if self.pos + bits > self.b.len() * 8 {
            return None;
        }
        let mut v = 0u32;
        for _ in 0..bits {
            let bit = (self.b[self.pos / 8] >> (7 - self.pos % 8)) & 1;
            v = (v << 1) | bit as u32;
            self.pos += 1;
        }
        Some(v)
    }
    /// Skips to the next 32-bit boundary. Why: each ANC packet ends on a 32-bit boundary (word_align).
    fn align32(&mut self) {
        self.pos = self.pos.div_ceil(32) * 32;
    }
}

/// Gives the RFC 8331 payload (no RTP header) of these ANC packets. Why: the generator sends one payload each frame.
pub fn payload(esn: u16, field: u8, pkts: &[AncPacket]) -> Vec<u8> {
    let mut body = BitWriter::new();
    for p in pkts {
        body.put(p.c as u64, 1);
        body.put(p.line as u64, 11);
        body.put(p.hoffset as u64, 12);
        body.put(p.stream.is_some() as u64, 1);
        body.put(p.stream.unwrap_or(0) as u64, 7);
        let dc = p.udw.len().min(255) as u8;
        let mut words = vec![word10(p.did), word10(p.sdid), word10(dc)];
        words.extend(p.udw.iter().take(255).map(|&v| word10(v)));
        let cs = checksum(&words);
        for w in words.iter().chain(std::iter::once(&cs)) {
            body.put(*w as u64, 10);
        }
        body.align32();
    }
    let body = body.out;
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&esn.to_be_bytes());
    out.extend_from_slice(&(body.len() as u16).to_be_bytes());
    out.push(pkts.len().min(255) as u8);
    out.extend_from_slice(&[(field & 3) << 6, 0, 0]);
    out.extend_from_slice(&body);
    out
}

/// A payload that was read: its header and the ANC packets, each with its parity and checksum results.
///
/// Why: the receiver counts truncated payloads and reads each packet.
#[derive(Clone, Debug, Default)]
pub struct Payload {
    pub esn: u16,
    pub length: u16,
    pub anc_count: u8,
    pub field: u8,
    pub packets: Vec<Decoded>,
    /// The payload ended before all ANC_Count packets were read.
    pub truncated: bool,
}

/// Reads an RFC 8331 payload (after the RTP header). Gives None when it is shorter than its 8-byte header.
///
/// Why: the receiver reads each datagram with it.
pub fn parse_payload(b: &[u8]) -> Option<Payload> {
    if b.len() < 8 {
        return None;
    }
    let mut p = Payload {
        esn: u16::from_be_bytes([b[0], b[1]]),
        length: u16::from_be_bytes([b[2], b[3]]),
        anc_count: b[4],
        field: b[5] >> 6,
        ..Default::default()
    };
    let mut r = BitReader { b: &b[8..], pos: 0 };
    for _ in 0..p.anc_count {
        let mut one = || -> Option<Decoded> {
            let c = r.get(1)? == 1;
            let line = r.get(11)? as u16;
            let hoffset = r.get(12)? as u16;
            let s = r.get(1)? == 1;
            let sn = r.get(7)? as u8;
            let did = r.get(10)? as u16;
            let sdid = r.get(10)? as u16;
            let dc = r.get(10)? as u16;
            let mut words = vec![did, sdid, dc];
            for _ in 0..(dc & 0xFF) {
                words.push(r.get(10)? as u16);
            }
            let cs = r.get(10)? as u16;
            r.align32();
            let parity_errors = words.iter().filter(|w| !parity_ok(**w)).count() as u32;
            Some(Decoded {
                checksum_ok: checksum(&words) & 0x1FF == cs & 0x1FF,
                parity_errors,
                pkt: AncPacket {
                    c,
                    line,
                    hoffset,
                    stream: s.then_some(sn),
                    did: did as u8,
                    sdid: sdid as u8,
                    udw: words[3..].iter().map(|w| *w as u8).collect(),
                },
            })
        };
        match one() {
            Some(d) => p.packets.push(d),
            None => {
                p.truncated = true;
                break;
            }
        }
    }
    Some(p)
}

// ─── RTP ───

/// The length of an RTP header with no CSRC and no extension. Why: the header writer and reader use it.
pub const RTP_HEADER: usize = 12;

/// Gives a 12-byte RTP header (version 2). Why: the generator puts it before each payload.
pub fn rtp_header(marker: bool, pt: u8, seq: u16, ts: u32, ssrc: u32) -> [u8; 12] {
    let mut h = [0u8; 12];
    h[0] = 0x80;
    h[1] = ((marker as u8) << 7) | (pt & 0x7F);
    h[2..4].copy_from_slice(&seq.to_be_bytes());
    h[4..8].copy_from_slice(&ts.to_be_bytes());
    h[8..12].copy_from_slice(&ssrc.to_be_bytes());
    h
}

/// The header fields of an RTP packet and its payload (after the CSRCs and the extension, with no padding).
///
/// Why: parse_rtp gives the receiver these fields.
pub type Rtp<'a> = (bool, u8, u16, u32, u32, &'a [u8]);

/// Reads an RTP packet: (marker, payload type, sequence, timestamp, ssrc, payload). Gives None when it is not RTP v2.
///
/// Why: the receiver needs the payload type and the sequence to find gaps.
pub fn parse_rtp(b: &[u8]) -> Option<Rtp<'_>> {
    if b.len() < RTP_HEADER || b[0] >> 6 != 2 {
        return None;
    }
    let cc = (b[0] & 0x0F) as usize;
    let mut off = RTP_HEADER + 4 * cc;
    if b[0] & 0x10 != 0 {
        let ext = b.get(off + 2..off + 4)?;
        off += 4 + 4 * u16::from_be_bytes([ext[0], ext[1]]) as usize;
    }
    let mut end = b.len();
    if b[0] & 0x20 != 0 {
        end = end.checked_sub(*b.last()? as usize)?;
    }
    Some((
        b[1] >> 7 == 1,
        b[1] & 0x7F,
        u16::from_be_bytes([b[2], b[3]]),
        u32::from_be_bytes([b[4], b[5], b[6], b[7]]),
        u32::from_be_bytes([b[8], b[9], b[10], b[11]]),
        b.get(off..end)?,
    ))
}

// ─── What the packets carry ───

/// A frame rate: numerator / denominator, nominal whole frames, drop-frame timecode.
///
/// Why: the timecode and the CDP depend on the rate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rate {
    pub num: u64,
    pub den: u64,
}
impl Rate {
    /// Gives the rate rounded up to whole frames (29.97 → 30). Why: timecode counts whole frames.
    pub fn nominal(&self) -> u32 {
        self.num.div_ceil(self.den) as u32
    }
    /// Tells if the rate uses drop-frame timecode (29.97, 59.94). Why: SMPTE 12 drops frame numbers at these rates.
    pub fn drop_frame(&self) -> bool {
        self.den == 1001 && (self.nominal() == 30 || self.nominal() == 60)
    }
    /// Gives the CEA-708 cdp_frame_rate code (29.97 for an unknown rate). Why: the CDP header carries it.
    pub fn cdp_code(&self) -> u8 {
        match (self.num, self.den) {
            (24000, 1001) => 1,
            (24, 1) => 2,
            (25, 1) => 3,
            (30000, 1001) => 4,
            (30, 1) => 5,
            (50, 1) => 6,
            (60000, 1001) => 7,
            (60, 1) => 8,
            _ => 4,
        }
    }
    /// Gives the rate as text ("25", "29.97"). Why: screens show the rate.
    pub fn label(&self) -> String {
        if self.den == 1 { format!("{}", self.num) } else { format!("{:.2}", self.num as f64 / self.den as f64) }
    }
}

/// Timecode: hours, minutes, seconds, frames, drop-frame. Why: the ATC writer and reader use it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Tc {
    pub h: u8,
    pub m: u8,
    pub s: u8,
    pub f: u8,
    pub df: bool,
}
impl std::fmt::Display for Tc {
    fn fmt(&self, w: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(w, "{:02}:{:02}:{:02}{}{:02}", self.h, self.m, self.s, if self.df { ';' } else { ':' }, self.f)
    }
}

/// The DID of SMPTE ST 12-2 ATC (DID 0x60, SDID 0x60).
///
/// ATC has 16 UDWs. Each UDW carries a nibble of the 64-bit timecode word in b4-b7 (frames units, binary group 1,
/// frames tens + flags, BG2, … hours tens + flags, BG8). It carries a distributed binary bit in b3 (UDW1-8: DBB1, the
/// payload type, 0x01 = ATC_LTC).
///
/// Why: the generator writes the ATC, and the receiver finds it by DID and SDID.
pub const ATC_DID: u8 = 0x60;
/// The SDID of ST 12-2 ATC. Why: see ATC_DID.
pub const ATC_SDID: u8 = 0x60;

/// Gives the 16 ATC UDWs of a timecode (DBB1 = ATC_LTC, no binary groups).
///
/// Why: the tests write a timecode at any rate with it.
pub fn atc_udw(tc: Tc) -> Vec<u8> {
    let nib = [
        tc.f % 10,
        0,
        (tc.f / 10) | if tc.df { 0x4 } else { 0 },
        0,
        tc.s % 10,
        0,
        tc.s / 10,
        0,
        tc.m % 10,
        0,
        tc.m / 10,
        0,
        tc.h % 10,
        0,
        tc.h / 10,
        0,
    ];
    let dbb1: u8 = 0x01;
    nib.iter()
        .enumerate()
        .map(|(i, n)| (n << 4) | if i < 8 { ((dbb1 >> i) & 1) << 3 } else { 0 })
        .collect()
}

/// Gives the ATC of an LTC word as the TCG writes it (bits 0-63, one nibble in each UDW, DBB1 ATC_LTC). The frame
/// groups of the high rates (bits 27, 43) stay as they are in the LTC.
///
/// Why: the ATC must be the same word that the TCG writes (user, 2026-12-11: "this should always be the UTC 100 from
/// the tcg").
pub fn atc_from_word(bits: &[bool; 80]) -> Vec<u8> {
    let dbb1: u8 = 0x01;
    (0..16)
        .map(|i| {
            let n = (0..4).fold(0u8, |a, b| a | (u8::from(bits[i * 4 + b]) << b));
            (n << 4) | if i < 8 { ((dbb1 >> i) & 1) << 3 } else { 0 }
        })
        .collect()
}

/// Gives the frame in its group at the high rates: bit 27 (1) and bit 43 (2) of the word.
///
/// Why: at 100 fps the frame field holds the quad. The receiver needs these bits to show the true frame.
pub fn atc_sub(udw: &[u8]) -> u8 {
    if udw.len() < 16 {
        return 0;
    }
    ((udw[6] >> 7) & 1) | (((udw[10] >> 7) & 1) << 1)
}

/// Reads the timecode from 16 ATC UDWs. Gives None when there are fewer than 16.
///
/// Why: the receiver shows the timecode that comes.
pub fn atc_read(udw: &[u8]) -> Option<Tc> {
    if udw.len() < 16 {
        return None;
    }
    let n = |i: usize| udw[i] >> 4;
    Some(Tc {
        f: (n(2) & 0x3) * 10 + n(0),
        df: n(2) & 0x4 != 0,
        s: (n(6) & 0x7) * 10 + n(4),
        m: (n(10) & 0x7) * 10 + n(8),
        h: (n(14) & 0x3) * 10 + n(12),
    })
}

/// The DID of the CEA-708 caption distribution packet (DID 0x61, SDID 0x01), which carries the CEA-608 field 1 bytes.
///
/// Why: the generator writes the CDP, and the receiver finds it by DID and SDID.
pub const CDP_DID: u8 = 0x61;
/// The SDID of the CEA-708 CDP. Why: see CDP_DID.
pub const CDP_SDID: u8 = 0x01;

/// Gives the cc_count for each frame at a cdp_frame_rate (the CEA-708 table). Why: the CDP must carry this count.
fn cc_count(rate: Rate) -> usize {
    match rate.cdp_code() {
        1 | 2 => 25,
        3 => 24,
        4 | 5 => 20,
        6 => 12,
        _ => 10,
    }
}

/// Gives a CEA-608 byte with odd parity in b7. Why: CEA-608 bytes carry odd parity.
pub fn odd(b: u8) -> u8 {
    let b = b & 0x7F;
    if b.count_ones().is_multiple_of(2) { b | 0x80 } else { b }
}

/// Gives a CEA-708 CDP with one CEA-608 field 1 pair, a null field 2 pair and DTVCC padding, with its checksum.
///
/// Why: the generator sends the captions in a CDP, one pair each CDP.
pub fn cdp(rate: Rate, seq: u16, cc1: [u8; 2]) -> Vec<u8> {
    let n = cc_count(rate);
    let mut v = vec![0x96, 0x69, 0, (rate.cdp_code() << 4) | 0x0F, 0x43];
    v.extend_from_slice(&seq.to_be_bytes());
    v.push(0x72);
    v.push(0xE0 | n as u8);
    v.extend_from_slice(&[0xFC, odd(cc1[0]), odd(cc1[1])]); // Field 1, valid.
    v.extend_from_slice(&[0xFD, 0x80, 0x80]); // Field 2, null.
    for _ in 2..n {
        v.extend_from_slice(&[0xFA, 0x00, 0x00]); // DTVCC padding, not valid.
    }
    v.push(0x74);
    v.extend_from_slice(&seq.to_be_bytes());
    v.push(0);
    v[2] = v.len() as u8;
    let sum = v.iter().fold(0u8, |a, b| a.wrapping_add(*b));
    let last = v.len() - 1;
    v[last] = 0u8.wrapping_sub(sum);
    v
}

/// Reads a CDP: its sequence counter, if its checksum is correct, and its valid field 1 608 byte pairs (with no
/// parity). Gives None when it is not a CDP.
///
/// Why: the receiver counts bad CDPs and builds the caption row from the pairs.
pub fn cdp_read(udw: &[u8]) -> Option<(u16, bool, Vec<[u8; 2]>)> {
    if udw.len() < 11 || udw[0] != 0x96 || udw[1] != 0x69 {
        return None;
    }
    let len = (udw[2] as usize).min(udw.len());
    let ok = udw[..len].iter().fold(0u8, |a, b| a.wrapping_add(*b)) == 0;
    let seq = u16::from_be_bytes([udw[5], udw[6]]);
    let mut i = 7;
    let mut pairs = Vec::new();
    while i < len {
        match udw[i] {
            0x71 => i += 6,      // The time code section.
            0x72 => {
                let n = (udw.get(i + 1)? & 0x1F) as usize;
                for k in 0..n {
                    let t = udw.get(i + 2 + 3 * k..i + 5 + 3 * k)?;
                    if t[0] & 0x04 != 0 && t[0] & 0x03 == 0 {
                        pairs.push([t[1] & 0x7F, t[2] & 0x7F]);
                    }
                }
                i += 2 + 3 * n;
            }
            _ => break,
        }
    }
    Some((seq, ok, pairs))
}

/// The DID of the user's metadata (DID 0x50, SDID 0x01: the "user application" type 2 range of ST 291). The metadata
/// is UTF-8 text, max. 255 bytes.
///
/// Why: the generator writes the metadata, and the receiver finds it by DID and SDID.
pub const TEXT_DID: u8 = 0x50;
/// The SDID of the user's metadata. Why: see TEXT_DID.
pub const TEXT_SDID: u8 = 0x01;
/// The SDID of an M5040T chat line (DID 0x50, SDID 0x02, the same user range as the metadata). Its UDW: the line's
/// sequence (u16, big end), the length of the talker's name (u8), the name, then the UTF-8 text; max. 255 bytes.
///
/// Why: the chat room (chat.rs) writes and reads its lines by this DID / SDID, apart from the M5040G's metadata.
pub const CHAT_SDID: u8 = 0x02;

/// Gives the name of a DID / SDID. Why: the receiver's DID SDID list shows the name of each type.
pub fn name_of(did: u8, sdid: u8) -> &'static str {
    match (did, sdid) {
        (0x60, 0x60) => "ATC TIMECODE",
        (0x61, 0x01) => "CEA-708 CDP",
        (0x61, 0x02) => "CEA-608",
        (0x41, 0x05) => "AFD",
        (0x41, 0x07) => "SCTE-104",
        (0x41, 0x08) => "DVB/SCTE VBI",
        (0x43, 0x02) => "OP-47 SDP",
        (0x43, 0x03) => "OP-47 VANC",
        (0x45, _) => "AUDIO METADATA",
        (0x50, 0x02) => "ANC CHAT",
        (0x50..=0x5F, _) => "USER DATA",
        _ => "OTHER",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_checksum() {
        assert_eq!(word10(0x60), 0x260); // Two ones: even, b8 0, b9 1.
        assert_eq!(word10(0x61), 0x161); // Three ones: b8 1, b9 0.
        assert!(parity_ok(word10(0xA5)) && !parity_ok(0xA5));
        let w = [word10(0x60), word10(0x60), word10(0x10)];
        let s = (0x260 & 0x1FF) + (0x260 & 0x1FF) + (word10(0x10) & 0x1FF);
        assert_eq!(checksum(&w) & 0x1FF, s & 0x1FF);
    }

    #[test]
    fn payload_round_trip() {
        let tc = Tc { h: 13, m: 7, s: 42, f: 29, df: true };
        let pkts = vec![
            AncPacket { c: false, line: 9, hoffset: 0, stream: None, did: ATC_DID, sdid: ATC_SDID, udw: atc_udw(tc) },
            AncPacket { c: false, line: 10, hoffset: 0, stream: Some(3), did: TEXT_DID, sdid: TEXT_SDID, udw: b"hello".to_vec() },
        ];
        let b = payload(0x1234, 0, &pkts);
        assert_eq!((b.len() - 8) % 4, 0, "each packet ends on a 32-bit boundary");
        assert_eq!(u16::from_be_bytes([b[2], b[3]]) as usize, b.len() - 8);
        let p = parse_payload(&b).unwrap();
        assert_eq!((p.esn, p.anc_count, p.truncated), (0x1234, 2, false));
        assert!(p.packets.iter().all(|d| d.checksum_ok && d.parity_errors == 0));
        assert_eq!(p.packets.iter().map(|d| d.pkt.clone()).collect::<Vec<_>>(), pkts);
        assert_eq!(atc_read(&p.packets[0].pkt.udw), Some(tc));
    }

    #[test]
    fn a_flipped_bit_is_caught() {
        let pkts = vec![AncPacket { c: false, line: 11, hoffset: 0, stream: None, did: TEXT_DID, sdid: TEXT_SDID, udw: b"WBS".to_vec() }];
        let mut b = payload(0, 0, &pkts);
        b[14] ^= 0x08; // In a user data word.
        let d = &parse_payload(&b).unwrap().packets[0];
        assert!(d.parity_errors > 0 || !d.checksum_ok);
    }

    #[test]
    fn rtp_round_trip() {
        let mut b = rtp_header(true, 100, 7, 90_000, 0xDEADBEEF).to_vec();
        b.extend_from_slice(&[1, 2, 3]);
        assert_eq!(parse_rtp(&b), Some((true, 100, 7, 90_000, 0xDEADBEEF, &[1u8, 2, 3][..])));
    }

    #[test]
    fn cdp_round_trip() {
        let r = Rate { num: 30000, den: 1001 };
        let c = cdp(r, 513, [b'H', b'I']);
        assert_eq!(c[2] as usize, c.len());
        assert_eq!(c.iter().fold(0u8, |a, b| a.wrapping_add(*b)), 0);
        assert_eq!(cdp_read(&c), Some((513, true, vec![[b'H', b'I']])));
    }
}

#[cfg(test)]
mod atc_word_tests {
    use super::*;

    #[test]
    fn tc100_word_reads_back() {
        let r = &wbs_generators::ltc::RATES[6];
        // Frame 87 at 100 fps: quad 21, frame 3 in the quad (sub 3).
        let tc = wbs_generators::ltc::Tc { h: 13, m: 45, s: 7, f: 87 };
        let u = atc_from_word(&wbs_generators::ltc::word(r, tc));
        let t = atc_read(&u).unwrap();
        assert_eq!((t.h, t.m, t.s, t.f, atc_sub(&u)), (13, 45, 7, 21, 3));
    }
}
