// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The ANC wire format (crate wbs-anc-wire): what the ANC rack's two crates put on the wire and read from it.
//!
//! - st2110_40.rs: the RFC 8331 writer and reader, ATC timecode and the CDP.
//! - The timed record (DID 50 / SDID 02): SENDER, SEQ, TIME, NAME, TEXT; TO and SPOKEN (dest.rs). The M5040T sends chat lines with it, the
//!   M5040C sends caption rows with it.
//! - The CEA-608 pairs of a caption row, the MXL grain and the socket.
//!
//! Why a library: wbs-anc (M5040G, M5040R, M5040T) and wbs-captions (M5040C) are two plugins, and a plugin never
//! depends on another plugin (Tap host/tests/modular.rs).

/// Whom a line is for, and if it was spoken.
pub mod dest;
/// What a captioner has to send, 25 times a second.
pub mod queue;
/// The RFC 8331 writer and reader, ATC timecode and the CDP.
pub mod st2110_40;

use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use st2110_40::{AncPacket, CHAT_SDID, TEXT_DID};
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};

/// The default UDP port: 5040 ("-40").
///
/// Why: it is not AES67's 5004, so that a receiver bound to this port hears no audio streams.
pub const DEFAULT_PORT: u16 = 5040;
/// TC100: 100 frames a second. Why: this is the TCG's house rate, and the generator sends one packet each frame.
pub const FPS: u64 = 100;
/// The RTP payload type of the packets. Why: the SDP and each RTP header must give the same type.
pub const PT: u8 = 100;
/// The max. bytes of a name in a packet. Why: the text must keep most of the 255 bytes.
pub const MAX_NAME: usize = 32;
/// The max. bytes of a whole UDW (ST 291 Data_Count is 8 bits).
pub const MAX_UDW: usize = 255;
/// The first byte of a chat UDW: the format of its fields. Why: a later format can be told apart.
pub const FORMAT: u8 = 1;
/// The tags of a chat line's fields (see the table at the top). Why: encode and decode share them.
pub mod tag {
    /// The talker's id, 32 bits.
    pub const SENDER: u8 = 1;
    /// The number of the line, 32 bits.
    pub const SEQ: u8 = 2;
    /// When it was said, UTC milliseconds, 64 bits.
    pub const TIME: u8 = 3;
    /// The talker's name, UTF-8.
    pub const NAME: u8 = 4;
    /// The line, UTF-8.
    pub const TEXT: u8 = 5;
    /// Whom the line is for, and if it was spoken (dest.rs).
    pub const TO: u8 = 6;
    /// The line was spoken, not typed (dest.rs).
    pub const SPOKEN: u8 = 7;
}
/// The bytes of a record before its name and text: the format byte, SENDER, SEQ, TIME, and the tag and length of
/// NAME and TEXT. Why: the text gets what is left of 255 bytes.
pub const FIXED: usize = 1 + (2 + 4) + (2 + 4) + (2 + 8) + 2 + 2;

/// Gives the MXL grain of these ANC packets: their RFC 8331 payload from the Length field on (the SDK does not
/// store the RTP header and the extended sequence number). Why: each frame that the room sends or hears.
pub fn grain_of(pkts: &[AncPacket]) -> Vec<u8> {
    st2110_40::payload(0, 0, pkts)[2..].to_vec()
}

/// Gives the chat packets (50 / 02, good checksum) of an RFC 8331 payload. Why: the RTP and MXL readers share it.
pub fn chat_packets(payload: &[u8]) -> Vec<AncPacket> {
    st2110_40::parse_payload(payload)
        .map(|p| p.packets.into_iter().filter(|d| d.checksum_ok && d.pkt.did == TEXT_DID && d.pkt.sdid == CHAT_SDID).map(|d| d.pkt).collect())
        .unwrap_or_default()
}

/// Gives the chat packets of one MXL grain (the payload from its Length field on). Why: an MXL seat reads them.
pub fn grain_packets(grain: &[u8]) -> Vec<AncPacket> {
    let mut p = Vec::with_capacity(grain.len() + 2);
    p.extend_from_slice(&[0, 0]);
    p.extend_from_slice(grain);
    chat_packets(&p)
}

/// Cuts a string to at most `max` bytes, on a character. Why: the UDW must stay valid UTF-8 within 255 bytes.
pub fn cut(s: &str, max: usize) -> &str {
    let mut n = max.min(s.len());
    while !s.is_char_boundary(n) {
        n -= 1;
    }
    &s[..n]
}

/// One chat line on the wire, as its metadata fields: who (SENDER, NAME), its number (SEQ), when (TIME) and what
/// (TEXT; empty = presence).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Msg {
    pub sender: u32,
    pub seq: u32,
    /// UTC milliseconds since 1970 (0 = not sent).
    pub time_ms: u64,
    pub name: String,
    pub text: String,
}

/// Adds one field (tag, length, value) to a record. Why: encode() writes each field the same way.
fn field(b: &mut Vec<u8>, tag: u8, v: &[u8]) {
    b.push(tag);
    b.push(v.len() as u8);
    b.extend_from_slice(v);
}

/// Gives the UDW of a chat line: the format byte, then SENDER, SEQ, TIME, NAME and (when there is text) TEXT. The
/// name is cut to 32 bytes and the text to what is left of 255 bytes, each on a character.
///
/// Why: the room writes each line and each presence with it, and the seats read it back with decode().
pub fn encode(m: &Msg) -> Vec<u8> {
    let name = cut(&m.name, MAX_NAME);
    let text = cut(&m.text, MAX_UDW - FIXED - name.len());
    let mut b = Vec::with_capacity(FIXED + name.len() + text.len());
    b.push(FORMAT);
    field(&mut b, tag::SENDER, &m.sender.to_be_bytes());
    field(&mut b, tag::SEQ, &m.seq.to_be_bytes());
    field(&mut b, tag::TIME, &m.time_ms.to_be_bytes());
    field(&mut b, tag::NAME, name.as_bytes());
    if !text.is_empty() {
        field(&mut b, tag::TEXT, text.as_bytes());
    }
    b
}

/// Reads the UDW of a chat line. Gives None when the format byte is not 1, a field runs past the end, a number
/// field has the wrong length, or SENDER or SEQ is missing. A tag it does not know is skipped.
///
/// Why: each seat reads each 50 / 02 packet with it.
pub fn decode(udw: &[u8]) -> Option<Msg> {
    let (&format, mut rest) = udw.split_first()?;
    if format != FORMAT {
        return None;
    }
    let (mut sender, mut seq, mut time_ms, mut name, mut text) = (None, None, 0u64, String::new(), String::new());
    while !rest.is_empty() {
        let (&t, after) = rest.split_first()?;
        let (&n, after) = after.split_first()?;
        let v = after.get(..n as usize)?;
        rest = &after[n as usize..];
        match t {
            tag::SENDER => sender = Some(u32::from_be_bytes(v.try_into().ok()?)),
            tag::SEQ => seq = Some(u32::from_be_bytes(v.try_into().ok()?)),
            tag::TIME => time_ms = u64::from_be_bytes(v.try_into().ok()?),
            tag::NAME => name = String::from_utf8_lossy(v).into_owned(),
            tag::TEXT => text = String::from_utf8_lossy(v).into_owned(),
            _ => {}
        }
    }
    Some(Msg { sender: sender?, seq: seq?, time_ms, name, text })
}

/// Gives the CEA-608 pairs of one caption row: roll-up 2 rows and a carriage return, then the text.
///
/// Why: a CEA-608 decoder needs the control codes before the characters. The receiver's test uses it too.
pub fn caption_burst(text: &str) -> Vec<[u8; 2]> {
    // Roll-up 2 rows and a carriage return. Each control code goes twice. Then the text, two characters in each pair.
    let mut v = vec![[0x14, 0x25], [0x14, 0x25], [0x14, 0x2D], [0x14, 0x2D]];
    let chars: Vec<u8> = text.chars().filter(|c| (' '..='~').contains(c)).take(32).map(|c| c as u8).collect();
    for ch in chars.chunks(2) {
        v.push([ch[0], *ch.get(1).unwrap_or(&0)]);
    }
    v
}

/// Opens the generator's UDP socket: multicast TTL (WBS_AES67_TTL, default 16), loopback on, the host's interface.
///
/// Why: the receiver on the same Tap must hear the generator (loopback), and the TTL must match the AES67 senders.
pub fn out_socket() -> std::io::Result<UdpSocket> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_multicast_ttl_v4(std::env::var("WBS_AES67_TTL").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(16))?;
    s.set_multicast_loop_v4(true)?;
    let host = wbs_net::host_v4();
    if !host.is_loopback() {
        let _ = s.set_multicast_if_v4(&host);
    }
    s.bind(&SockAddr::from(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)))?;
    Ok(s.into())
}
