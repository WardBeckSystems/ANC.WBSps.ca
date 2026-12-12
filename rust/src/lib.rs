// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! ANC: SMPTE ST 2110-40 ancillary data, sent and received (user, 2026-12-11: "an AnC data receiver module …
//! and an anc data generator that generates a meta data payload over SMPTE ST 2110-40 payloads").
//!
//! ADG-40, the generator: one RTP packet each TC100 frame, 100 a second (RFC 8331, payload type 100, 90 kHz: 900
//! ticks a frame, the marker on each), on the TAI clock, carrying
//!   - ATC timecode (ST 12-2, DID 0x60 / 0x60, line 9): always TC100 UTC, the TCG's own (user, 2026-12-11: "this
//!     should always be the UTC 100 from the tcg"): the very LTC word the TCG writes (wbs_generators::ltc), its frame
//!     quad 0-24 in the frame field and the frame in the quad in bits 27 and 43
//!   - CEA-708 CDP (DID 0x61 / 0x01, line 10) with CEA-608 field 1 captions on every fourth (a 25 fps CDP): the
//!     CAPTION text, roll-up 2, every 5 s
//!   - the metadata (DID 0x50 / 0x01, line 11): the text typed (user, 2026-12-12: "in the caption and meta data I would
//!     like to be able to type into a box"), else the song playing (user, 2026-12-11: "the meta data should be the song
//!     name"), "Artist - Title" from MPRIS (services::aes67().song()), UTF-8, up to 255 bytes; none while neither
//!   - ART (art.rs): random moving ASCII art in place of both, a new caption row as fast as 608 carries one (about one
//!     a second), the metadata eight steps a second
//!
//! to 239.40.<host octet 4>.1:5040 (127.0.0.1 in WBS_DRY_RUN), announced over SAP by Discovery (owner "anc").
//!
//! ADR-40, the receiver: joins any ST 2110-40 stream (an SDP Discovery heard, or a group and port) and says what
//! comes: the packets a second, every DID / SDID with its count and line, the timecode, the captions, the metadata,
//! and what went wrong (RTP sequence gaps, parity and checksum errors, truncated payloads).
//!
//!   GET  /api/anc   {gen: {…}, rx: {…}, sources: [{key, name}]}
//!   POST /api/anc   {gen: {enable, name, caption, text, art, tc, cc, meta, group, port}} | {rx: {enable, src, group, port, clear}}

pub mod art;
pub mod plugin;
pub mod st2110_40;

pub use plugin::plug;

use serde_json::{json, Map, Value};
use socket2::{Domain, Protocol, SockAddr, Socket, Type};
use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use wbs_plugin::services;

use st2110_40::{AncPacket, Rate, Tc};

const OWNER: &str = "anc";
const PT: u8 = 100;
/// 5040 ("-40"), off AES67's 5004 so a receiver bound to its port hears no audio streams
pub const DEFAULT_PORT: u16 = 5040;
/// TC100: 100 frames a second, the TCG's house rate
pub const FPS: u64 = 100;
/// the timecode's name on the face and in the SDP
pub const TC_NAME: &str = "TC100 UTC";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// 239.40.<host octet 4>.1: ST 2110-40's "40", this machine's own group.
pub fn default_group() -> Ipv4Addr {
    Ipv4Addr::new(239, 40, wbs_net::host_v4().octets()[3], 1)
}

// ─────────────────────────── the generator (ADG-40) ───────────────────────────

struct Gen {
    enable: bool,
    name: String,
    caption: String,
    /// the metadata typed; empty = the song
    text: String,
    /// moving ASCII art in place of the caption and the metadata
    art: bool,
    /// the caption row and metadata going out now (the art's frame, or as typed)
    cap_now: String,
    meta_now: String,
    tc: bool,
    cc: bool,
    meta: bool,
    group: String,
    port: u16,
    // running
    song: String,
    frames: u64,
    last_tc: String,
    error: String,
    started: Option<Instant>,
}

fn gen() -> &'static Mutex<Gen> {
    static G: OnceLock<Mutex<Gen>> = OnceLock::new();
    G.get_or_init(|| {
        Mutex::new(Gen {
            enable: false,
            name: format!("{} ANC", wbs_sdp_host()),
            caption: "WARD-BECK SYSTEMS ANC TEST".into(),
            text: String::new(),
            art: false,
            cap_now: String::new(),
            meta_now: String::new(),
            tc: true,
            cc: true,
            meta: true,
            group: default_group().to_string(),
            port: DEFAULT_PORT,
            song: String::new(),
            frames: 0,
            last_tc: String::new(),
            error: String::new(),
            started: None,
        })
    })
}

fn wbs_sdp_host() -> String {
    let h = wbs_sdp::host_name();
    if h.is_empty() { "WBS".into() } else { h.to_uppercase() }
}

/// The generator's SDP (ST 2110-40 / RFC 8331: smpte291/90000, its DID_SDID pairs, 100 frames a second).
pub fn gen_sdp() -> String {
    let g = lock(gen());
    let host = wbs_net::host_v4();
    let mut ids = Vec::new();
    if g.tc {
        ids.push("DID_SDID={0x60,0x60}");
    }
    if g.cc {
        ids.push("DID_SDID={0x61,0x01}");
    }
    if g.meta {
        ids.push("DID_SDID={0x50,0x01}");
    }
    let mut fmtp = ids.join(";");
    if !fmtp.is_empty() {
        fmtp.push(';');
    }
    fmtp.push_str(&format!("exactframerate={FPS}"));
    let sess = wbs_sdp::fnv(&format!("{}{}", g.group, g.port));
    let refclk = wbs_net::refclk(services::aoip().ptp_leader());
    format!(
        "v=0\r\no=- {sess} 1 IN IP4 {host}\r\ns={name}\r\ni=Ward-Beck ADG-40 ANC generator: {TC_NAME} timecode (the TCG's), CEA-608 captions, the song as metadata (SMPTE ST 2110-40)\r\n\
         c=IN IP4 {grp}/32\r\nt=0 0\r\na=clock-domain:PTPv2 0\r\nm=video {port} RTP/AVP {PT}\r\nc=IN IP4 {grp}/32\r\n\
         a=source-filter: incl IN IP4 {grp} {host}\r\na=rtpmap:{PT} smpte291/90000\r\na=fmtp:{PT} {fmtp}\r\n\
         a=ts-refclk:{refclk}\r\na=mediaclk:direct=0\r\n",
        name = g.name,
        grp = g.group,
        port = g.port,
    )
}

/// Hand Discovery the generator's announcement (none while it is off, or the install profile allows no transmitter).
pub fn announce() {
    let on = lock(gen()).enable && wbs_common::profile::refuse_transmit().is_none();
    let outs = if on {
        let name = lock(gen()).name.clone();
        vec![json!({"id": "anc-adg40", "name": name, "from": "", "src": "ADG-40", "sdp": gen_sdp(),
                    "sap": true, "ravenna": false, "nmos": false})]
    } else {
        Vec::new()
    };
    services::discovery().put_owned(OWNER, outs);
}

/// TC100 frame `n` of the UTC day, as the TCG labels it.
pub fn tc100(n: u64) -> wbs_generators::ltc::Tc {
    wbs_generators::ltc::label(&wbs_generators::ltc::RATES[6], n)
}

/// "13:45:07:87": the TCG's own way of writing it.
fn tc100_text(t: &wbs_generators::ltc::Tc) -> String {
    t.to_string()
}

/// Frames since UTC midnight → timecode (drop-frame counting at 29.97 / 59.94); the receiver's for other rates.
pub fn tc_of(frames_today: u64, r: Rate) -> Tc {
    let fps = r.nominal() as u64;
    let mut n = frames_today;
    let df = r.drop_frame();
    if df {
        let drop = if fps == 60 { 4 } else { 2 };
        let per10 = fps * 600 - drop * 9;
        let per1 = fps * 60 - drop;
        let d = n / per10;
        let m = n % per10;
        n += drop * 9 * d + if m > drop { drop * ((m - drop) / per1) } else { 0 };
    }
    Tc {
        f: (n % fps) as u8,
        s: ((n / fps) % 60) as u8,
        m: ((n / (fps * 60)) % 60) as u8,
        h: ((n / (fps * 3600)) % 24) as u8,
        df,
    }
}

/// CEA-608 pairs waiting to go out, one a CDP (field 1).
struct Captions {
    queue: std::collections::VecDeque<[u8; 2]>,
    last: Option<Instant>,
}

fn caption_burst(text: &str) -> Vec<[u8; 2]> {
    // roll-up 2 rows, carriage return (each control code sent twice), then the text two characters a pair
    let mut v = vec![[0x14, 0x25], [0x14, 0x25], [0x14, 0x2D], [0x14, 0x2D]];
    let chars: Vec<u8> = text.chars().filter(|c| (' '..='~').contains(c)).take(32).map(|c| c as u8).collect();
    for ch in chars.chunks(2) {
        v.push([ch[0], *ch.get(1).unwrap_or(&0)]);
    }
    v
}

/// The song, asked every 3 s off the frame loop (MPRIS asks the session bus: too slow for 10 ms frames).
fn song_loop() {
    loop {
        let (on, meta) = {
            let g = lock(gen());
            (g.enable, g.meta)
        };
        if on && meta {
            let s = services::aes67().song();
            lock(gen()).song = s;
        }
        std::thread::sleep(Duration::from_secs(3));
    }
}

fn gen_loop() {
    let mut sock: Option<UdpSocket> = None;
    let (mut seq, mut esn) = (0u16, 0u16);
    let ssrc = wbs_sdp::fnv(&format!("adg40-{}", wbs_net::host_v4()));
    let mut cdp_seq = 0u16;
    let mut caps = Captions { queue: Default::default(), last: None };
    let mut last_frame: Option<u64> = None;
    let cdp_rate = Rate { num: 25, den: 1 };
    loop {
        // off, or the install profile allows no transmitter (enable kept: it sends again when allowed)
        if !lock(gen()).enable || wbs_common::profile::refuse_transmit().is_some() {
            sock = None;
            last_frame = None;
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        // the next TC100 frame on the TAI clock
        let tai = wbs_common::current_tai_ns() as u128;
        let frame = (tai * FPS as u128 / 1_000_000_000) as u64;
        if last_frame == Some(frame) {
            let next_ns = (frame as u128 + 1) * 1_000_000_000 / FPS as u128;
            std::thread::sleep(Duration::from_nanos(next_ns.saturating_sub(tai) as u64));
            continue;
        }
        last_frame = Some(frame);
        if sock.is_none() {
            sock = match out_socket() {
                Ok(s) => Some(s),
                Err(e) => {
                    lock(gen()).error = format!("socket: {e}");
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
            };
        }
        let (group, port, tc_on, cc_on, meta_on, art_on, song, caption) = {
            let g = lock(gen());
            let meta = if g.text.is_empty() { g.song.clone() } else { g.text.clone() };
            (g.group.clone(), g.port, g.tc, g.cc, g.meta, g.art, meta, g.caption.clone())
        };
        let secs = frame / FPS;
        let dest: Ipv4Addr = if wbs_common::dry_run() { Ipv4Addr::LOCALHOST } else { group.parse().unwrap_or(default_group()) };
        // TC100 UTC: the frame of the UTC day, as the TCG's generator counts it (the same TAI clock, less TAI - UTC)
        let utc_ns = tai.saturating_sub(wbs_common::TAI_OFFSET_SEC as u128 * 1_000_000_000);
        let n = ((utc_ns % (86_400u128 * 1_000_000_000)) * FPS as u128 / 1_000_000_000) as u64;
        let tc = tc100(n);
        let mut pkts = Vec::new();
        if tc_on {
            let word = wbs_generators::ltc::word(&wbs_generators::ltc::RATES[6], tc);
            pkts.push(AncPacket { c: false, line: 9, hoffset: 0, stream: None, did: st2110_40::ATC_DID, sdid: st2110_40::ATC_SDID, udw: st2110_40::atc_from_word(&word) });
        }
        // captions on every fourth frame: a 25 fps CDP (CEA-708 has no 100 fps)
        if cc_on && frame.is_multiple_of(4) {
            // art: the next row as soon as the last is out; else the caption again every 5 s
            if caps.queue.is_empty() && (art_on || caps.last.is_none_or(|t| t.elapsed() >= Duration::from_secs(5))) {
                let row = if art_on { art::frame(art::piece_at(secs, 0), frame / 4) } else { caption.clone() };
                caps.queue.extend(caption_burst(&row));
                caps.last = Some(Instant::now());
                lock(gen()).cap_now = row;
            }
            let pair = caps.queue.pop_front().unwrap_or([0, 0]);
            pkts.push(AncPacket { c: false, line: 10, hoffset: 0, stream: None, did: st2110_40::CDP_DID, sdid: st2110_40::CDP_SDID, udw: st2110_40::cdp(cdp_rate, cdp_seq, pair) });
            cdp_seq = cdp_seq.wrapping_add(1);
        }
        let song = if art_on { art::frame(art::piece_at(secs, 1), frame / 12) } else { song };
        if meta_on && !song.is_empty() {
            let mut b = song.clone().into_bytes();
            while b.len() > 255 {
                b.pop();
            }
            // never a UTF-8 character cut in half
            while !b.is_empty() && std::str::from_utf8(&b).is_err() {
                b.pop();
            }
            pkts.push(AncPacket { c: false, line: 11, hoffset: 0, stream: None, did: st2110_40::TEXT_DID, sdid: st2110_40::TEXT_SDID, udw: b });
        }
        let ts = ((frame as u128 * 90_000 / FPS as u128) & 0xFFFF_FFFF) as u32;
        let mut p = st2110_40::rtp_header(true, PT, seq, ts, ssrc).to_vec();
        p.extend_from_slice(&st2110_40::payload(esn, 0, &pkts));
        seq = seq.wrapping_add(1);
        if seq == 0 {
            esn = esn.wrapping_add(1);
        }
        let res = sock.as_ref().map(|s| s.send_to(&p, SocketAddrV4::new(dest, port)));
        let mut g = lock(gen());
        g.meta_now = if meta_on { song } else { String::new() };
        g.frames += 1;
        g.last_tc = tc100_text(&tc);
        match res {
            Some(Err(e)) => g.error = format!("send to {dest}:{port}: {e}"),
            _ => g.error.clear(),
        }
    }
}

fn out_socket() -> std::io::Result<UdpSocket> {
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

fn gen_json() -> Value {
    let g = lock(gen());
    json!({
        "enable": g.enable, "name": g.name, "caption": g.caption, "song": g.song, "text": g.text, "art": g.art,
        "art_names": if g.art { let s = (wbs_common::current_tai_ns() / 1_000_000_000); format!("{} · {}", art::NAMES[art::piece_at(s, 0)], art::NAMES[art::piece_at(s, 1)]) } else { String::new() },
        "cap_now": if g.enable { g.cap_now.clone() } else { String::new() }, "meta_now": if g.enable { g.meta_now.clone() } else { String::new() },
        "rate": TC_NAME,
        "tc": g.tc, "cc": g.cc, "meta": g.meta, "group": g.group, "port": g.port,
        "frames": g.frames, "timecode": g.last_tc, "error": g.error,
        "dest": if wbs_common::dry_run() { format!("127.0.0.1:{}", g.port) } else { format!("{}:{}", g.group, g.port) },
        "up_s": g.started.map(|t| t.elapsed().as_secs()).unwrap_or(0),
        // the install profile: why the generator may not send now (the face shows the yellow dot alarm), or null
        "refused": wbs_common::profile::refuse_transmit(),
    })
}

fn gen_post(o: &Map<String, Value>) -> Result<(), String> {
    let mut g = lock(gen());
    let s = |k: &str| o.get(k).and_then(Value::as_str).map(str::to_string);
    let b = |k: &str| o.get(k).and_then(Value::as_bool);
    if let Some(v) = s("name") {
        g.name = v.trim().chars().take(64).collect();
    }
    if let Some(v) = s("caption") {
        g.caption = v.chars().take(32).collect();
    }
    if let Some(v) = s("text") {
        g.text = v.chars().take(255).collect();
    }
    if let Some(v) = b("art") {
        g.art = v;
    }
    if let Some(v) = s("group") {
        let ip: Ipv4Addr = v.trim().parse().map_err(|_| format!("group {v}: not an IPv4 address"))?;
        g.group = ip.to_string();
    }
    if let Some(p) = o.get("port").and_then(Value::as_u64) {
        g.port = u16::try_from(p).ok().filter(|p| *p > 0).ok_or("port 1 … 65535")?;
    }
    if let Some(v) = b("tc") {
        g.tc = v;
    }
    if let Some(v) = b("cc") {
        g.cc = v;
    }
    if let Some(v) = b("meta") {
        g.meta = v;
    }
    if let Some(v) = b("enable") {
        if v && !g.enable {
            g.started = Some(Instant::now());
            g.frames = 0;
        }
        if !v {
            g.started = None;
        }
        g.enable = v;
    }
    Ok(())
}

// ─────────────────────────── the receiver (ADR-40) ───────────────────────────

#[derive(Default)]
struct DidStat {
    count: u64,
    line: u16,
    last: f64,
}

#[derive(Default)]
struct Rx {
    enable: bool,
    /// the Discovery key of the stream taken ("" = the group and port below)
    src: String,
    src_name: String,
    group: String,
    port: u16,
    // what came
    packets: u64,
    anc: u64,
    seq_gaps: u64,
    parity_errors: u64,
    checksum_errors: u64,
    truncated: u64,
    not_anc: u64,
    from: String,
    pt: u8,
    last_at: f64,
    last_seq: Option<u16>,
    dids: BTreeMap<(u8, u8), DidStat>,
    timecode: String,
    caption: String,
    captions_now: String,
    text: String,
    cdp_bad: u64,
    error: String,
    /// packets a second (last second)
    pps: f64,
    /// the stream's frames a second (its SDP's exactframerate; TC100 when not said): the ATC's frame groups above 30
    fps: u64,
}

fn rx() -> &'static Mutex<Rx> {
    static R: OnceLock<Mutex<Rx>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(Rx { group: default_group().to_string(), port: DEFAULT_PORT, fps: FPS, ..Default::default() }))
}

/// Bumped whenever the receiver must (re)join.
static RX_GEN: AtomicU64 = AtomicU64::new(0);

/// The ST 2110-40 streams Discovery heard (an SDP with smpte291).
fn anc_sources() -> Vec<Value> {
    services::discovery()
        .sources()
        .into_iter()
        .filter(|s| s["sdp"].as_str().is_some_and(|d| d.to_ascii_lowercase().contains("smpte291")))
        .collect()
}

/// (group, port) of an SDP's first m= line.
pub fn sdp_dest(sdp: &str) -> Option<(Ipv4Addr, u16)> {
    let mut port = None;
    let mut group = None;
    for l in sdp.lines().map(str::trim) {
        if let Some(m) = l.strip_prefix("m=") {
            if port.is_none() {
                port = m.split_whitespace().nth(1).and_then(|p| p.parse().ok());
            }
        } else if let Some(c) = l.strip_prefix("c=IN IP4 ") {
            if group.is_none() || port.is_some() {
                group = c.split('/').next().and_then(|g| g.trim().parse().ok());
            }
        }
    }
    Some((group?, port?))
}

/// An SDP's exactframerate, rounded to whole frames (30000/1001 → 30).
pub fn sdp_fps(sdp: &str) -> Option<u64> {
    let v = sdp.split("exactframerate=").nth(1)?.split([';', '\r', '\n', ' ']).next()?;
    let (n, d) = v.split_once('/').unwrap_or((v, "1"));
    let (n, d): (f64, f64) = (n.trim().parse().ok()?, d.trim().parse().ok()?);
    (d > 0.0).then(|| (n / d).round() as u64)
}

fn rx_post(o: &Map<String, Value>) -> Result<(), String> {
    let mut r = lock(rx());
    let mut rejoin = false;
    if let Some(src) = o.get("src").and_then(Value::as_str) {
        if src.is_empty() {
            r.src.clear();
            r.src_name.clear();
        } else {
            let s = anc_sources().into_iter().find(|s| s["key"].as_str() == Some(src) || s["name"].as_str() == Some(src));
            let s = s.ok_or_else(|| format!("no ST 2110-40 stream {src} heard"))?;
            let (g, p) = sdp_dest(s["sdp"].as_str().unwrap_or_default()).ok_or("its SDP has no group and port")?;
            r.src = s["key"].as_str().unwrap_or(src).to_string();
            r.src_name = s["name"].as_str().unwrap_or(src).to_string();
            r.group = g.to_string();
            r.port = p;
            r.fps = sdp_fps(s["sdp"].as_str().unwrap_or_default()).unwrap_or(FPS);
        }
        rejoin = true;
    }
    if let Some(v) = o.get("group").and_then(Value::as_str) {
        let ip: Ipv4Addr = v.trim().parse().map_err(|_| format!("group {v}: not an IPv4 address"))?;
        r.group = ip.to_string();
        r.src.clear();
        r.src_name.clear();
        r.fps = FPS;
        rejoin = true;
    }
    if let Some(p) = o.get("port").and_then(Value::as_u64) {
        r.port = u16::try_from(p).ok().filter(|p| *p > 0).ok_or("port 1 … 65535")?;
        rejoin = true;
    }
    if let Some(v) = o.get("enable").and_then(Value::as_bool) {
        r.enable = v;
        rejoin = true;
    }
    if o.get("clear").and_then(Value::as_bool) == Some(true) {
        clear_counts(&mut r);
    }
    if rejoin {
        clear_counts(&mut r);
        RX_GEN.fetch_add(1, Ordering::Relaxed);
    }
    Ok(())
}

fn clear_counts(r: &mut Rx) {
    let keep = (r.enable, r.src.clone(), r.src_name.clone(), r.group.clone(), r.port, r.fps);
    *r = Rx { enable: keep.0, src: keep.1, src_name: keep.2, group: keep.3, port: keep.4, fps: keep.5, ..Default::default() };
}

fn in_socket(group: Ipv4Addr, port: u16) -> std::io::Result<UdpSocket> {
    let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
    s.set_reuse_address(true)?;
    wbs_sys::reuse_port(&s);
    // bound to the group itself (Linux, macOS): only what is sent to it, not every group this machine joined on the
    // port; Windows binds the port alone
    let bind = if cfg!(windows) { Ipv4Addr::UNSPECIFIED } else { group };
    s.bind(&SockAddr::from(SocketAddrV4::new(bind, port)))?;
    if group.is_multicast() {
        let mut joined = 0;
        for (idx, _) in wbs_sys::interfaces() {
            if s.join_multicast_v4_n(&group, &socket2::InterfaceIndexOrAddress::Index(idx)).is_ok() {
                joined += 1;
            }
        }
        if joined == 0 {
            s.join_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED)?;
        }
    }
    s.set_read_timeout(Some(Duration::from_millis(250)))?;
    Ok(s.into())
}

fn rx_loop() {
    let mut joined: Option<(u64, UdpSocket, Ipv4Addr)> = None;
    let mut buf = vec![0u8; 9000];
    let mut window = (Instant::now(), 0u64);
    loop {
        let (enable, group, port) = {
            let r = lock(rx());
            (r.enable, r.group.parse::<Ipv4Addr>().ok(), r.port)
        };
        let gen_now = RX_GEN.load(Ordering::Relaxed);
        if !enable || group.is_none() {
            joined = None;
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        let group = group.unwrap_or(Ipv4Addr::UNSPECIFIED);
        if joined.as_ref().is_none_or(|(g, _, _)| *g != gen_now) {
            match in_socket(group, port) {
                Ok(s) => {
                    lock(rx()).error.clear();
                    joined = Some((gen_now, s, group));
                }
                Err(e) => {
                    lock(rx()).error = format!("join {group}:{port}: {e}");
                    joined = None;
                    std::thread::sleep(Duration::from_secs(1));
                    continue;
                }
            }
        }
        let Some((_, sock, _)) = joined.as_ref() else { continue };
        let got = sock.recv_from(&mut buf);
        let now = wbs_common::now_f64();
        if window.0.elapsed() >= Duration::from_secs(1) {
            let mut r = lock(rx());
            r.pps = (r.packets - window.1) as f64 / window.0.elapsed().as_secs_f64();
            window = (Instant::now(), r.packets);
        }
        let Ok((n, from)) = got else { continue };
        take(&buf[..n], &from.to_string(), now);
    }
}

/// One datagram in.
fn take(b: &[u8], from: &str, now: f64) {
    let mut r = lock(rx());
    r.packets += 1;
    r.last_at = now;
    r.from = from.split(':').next().unwrap_or(from).to_string();
    let Some((_marker, pt, seq, _ts, _ssrc, body)) = st2110_40::parse_rtp(b) else {
        r.not_anc += 1;
        return;
    };
    r.pt = pt;
    if let Some(prev) = r.last_seq {
        if seq != prev.wrapping_add(1) {
            r.seq_gaps += 1;
        }
    }
    r.last_seq = Some(seq);
    let Some(p) = st2110_40::parse_payload(body) else {
        r.not_anc += 1;
        return;
    };
    if p.truncated {
        r.truncated += 1;
    }
    for d in p.packets {
        r.anc += 1;
        r.parity_errors += d.parity_errors as u64;
        if !d.checksum_ok {
            r.checksum_errors += 1;
        }
        let k = (d.pkt.did, d.pkt.sdid);
        let e = r.dids.entry(k).or_default();
        e.count += 1;
        e.line = d.pkt.line;
        e.last = now;
        match k {
            (st2110_40::ATC_DID, st2110_40::ATC_SDID) => {
                if let Some(tc) = st2110_40::atc_read(&d.pkt.udw) {
                    r.timecode = atc_text(tc, st2110_40::atc_sub(&d.pkt.udw), r.fps);
                }
            }
            (st2110_40::CDP_DID, st2110_40::CDP_SDID) => match st2110_40::cdp_read(&d.pkt.udw) {
                Some((_, ok, pairs)) => {
                    if !ok {
                        r.cdp_bad += 1;
                    }
                    for [a, b] in pairs {
                        caption_byte_pair(&mut r, a, b);
                    }
                }
                None => r.cdp_bad += 1,
            },
            (st2110_40::TEXT_DID, st2110_40::TEXT_SDID) => {
                r.text = String::from_utf8_lossy(&d.pkt.udw).into_owned();
            }
            _ => {}
        }
    }
}

/// The ATC as the stream counts it: above 30 fps the frame field holds the frame group (pairs at 50 / 60, quads at
/// 100, as the TCG's LTC), the frame in it from bits 27 / 43.
fn atc_text(tc: Tc, sub: u8, fps: u64) -> String {
    let g = wbs_generators::ltc::group(fps) as u8;
    if g <= 1 {
        return tc.to_string();
    }
    let f = tc.f as u32 * g as u32 + (sub % g) as u32;
    format!("{:02}:{:02}:{:02}{}{:02}", tc.h, tc.m, tc.s, if tc.df { ';' } else { ':' }, f)
}

/// CEA-608 field 1: control codes (0x10-0x1F first byte) end a row on a carriage return; characters build the row.
fn caption_byte_pair(r: &mut Rx, a: u8, b: u8) {
    if a == 0 && b == 0 {
        return;
    }
    if (0x10..=0x1F).contains(&a) {
        if (a == 0x14 || a == 0x1C) && (b == 0x2D || b == 0x2F || b == 0x2C) {
            // CR / EOC / EDM: the row being built is the caption now
            if !r.captions_now.is_empty() {
                r.caption = std::mem::take(&mut r.captions_now);
            }
        }
        return;
    }
    for c in [a, b] {
        if (0x20..0x7F).contains(&c) {
            r.captions_now.push(c as char);
        }
    }
    if r.captions_now.len() >= 32 {
        r.caption = std::mem::take(&mut r.captions_now);
    }
}

fn rx_json() -> Value {
    let r = lock(rx());
    let now = wbs_common::now_f64();
    json!({
        "enable": r.enable, "src": r.src, "src_name": r.src_name, "group": r.group, "port": r.port,
        "packets": r.packets, "anc": r.anc, "pps": (r.pps * 10.0).round() / 10.0,
        "seq_gaps": r.seq_gaps, "parity_errors": r.parity_errors, "checksum_errors": r.checksum_errors,
        "truncated": r.truncated, "not_anc": r.not_anc, "cdp_bad": r.cdp_bad,
        "from": r.from, "pt": r.pt, "fps": r.fps,
        "age_s": if r.last_at > 0.0 { ((now - r.last_at) * 10.0).round() / 10.0 } else { -1.0 },
        "timecode": r.timecode, "caption": if r.captions_now.is_empty() { r.caption.clone() } else { r.captions_now.clone() },
        "text": r.text, "error": r.error,
        "dids": r.dids.iter().map(|((d, s), e)| json!({
            "did": format!("0x{d:02X}"), "sdid": format!("0x{s:02X}"), "name": st2110_40::name_of(*d, *s),
            "count": e.count, "line": e.line, "age_s": ((now - e.last) * 10.0).round() / 10.0,
        })).collect::<Vec<_>>(),
    })
}

// ─────────────────────────── the whole ───────────────────────────

pub fn status() -> Value {
    json!({
        "gen": gen_json(),
        "rx": rx_json(),
        "sources": anc_sources().iter().map(|s| json!({"key": s["key"], "name": s["name"], "protocol": s["protocol"]})).collect::<Vec<_>>(),
    })
}

/// The generator and the receiver as devices of the plugin (GET /api/plugins): their group:port, what the receiver
/// takes. Read under their locks; no I/O.
pub fn devices() -> Vec<wbs_plugin::Device> {
    let g = {
        let g = lock(gen());
        let dest = if wbs_common::dry_run() { format!("127.0.0.1:{}", g.port) } else { format!("{}:{}", g.group, g.port) };
        wbs_plugin::Device {
            id: "adg-40".into(),
            label: "ADG-40".into(),
            kind: "anc-generator".into(),
            on: g.enable,
            reads: vec![TC_NAME.into()],
            endpoints: vec!["/api/anc#gen".into()],
            extra: json!({
                "group": g.group, "port": g.port, "dest": dest, "sap": g.name, "enabled": g.enable,
                "tc": g.tc, "cc": g.cc, "meta": g.meta, "error": g.error,
            }),
            ..Default::default()
        }
    };
    let r = {
        let r = lock(rx());
        let gp = format!("{}:{}", r.group, r.port);
        wbs_plugin::Device {
            id: "adr-40".into(),
            label: "ADR-40".into(),
            kind: "anc-receiver".into(),
            on: r.enable,
            reads: if !r.enable { Vec::new() } else if r.src.is_empty() { vec![gp.clone()] } else { vec![r.src.clone()] },
            endpoints: vec!["/api/anc#rx".into()],
            extra: json!({
                "group": r.group, "port": r.port, "group_port": gp, "src": r.src, "sap": r.src_name,
                "enabled": r.enable, "pps": (r.pps * 10.0).round() / 10.0, "error": r.error,
            }),
            ..Default::default()
        }
    };
    vec![g, r]
}

/// Would this POST /api/anc body switch the generator on? (`gen.enable: true`; the receiver is never a start.)
pub fn would_start(o: &Map<String, Value>) -> bool {
    o.get("gen").and_then(|g| g.get("enable")).and_then(Value::as_bool) == Some(true)
}

pub fn post(o: &Map<String, Value>) -> Result<Value, String> {
    if let Some(g) = o.get("gen").and_then(Value::as_object) {
        gen_post(g)?;
        announce();
    }
    if let Some(r) = o.get("rx").and_then(Value::as_object) {
        rx_post(r)?;
    }
    save();
    Ok(status())
}

fn file() -> std::path::PathBuf {
    wbs_log::log_path().with_file_name("anc.json")
}

fn save() {
    let v = {
        let g = lock(gen());
        let r = lock(rx());
        json!({
            "gen": {"enable": g.enable, "name": g.name, "caption": g.caption, "text": g.text, "art": g.art,
                    "tc": g.tc, "cc": g.cc, "meta": g.meta, "group": g.group, "port": g.port},
            "rx": {"enable": r.enable, "src": r.src, "src_name": r.src_name, "group": r.group, "port": r.port},
        })
    };
    if let Err(e) = std::fs::write(file(), serde_json::to_string_pretty(&v).unwrap_or_default()) {
        wbs_log::warn("anc", &format!("could not save {}: {e}", file().display()));
    }
}

/// As saved, then the generator and receiver threads.
pub fn start() {
    if let Some(v) = std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        if let Some(g) = v["gen"].as_object() {
            let _ = gen_post(g);
        }
        if let Some(r) = v["rx"].as_object() {
            let mut rr = lock(rx());
            rr.enable = r.get("enable").and_then(Value::as_bool).unwrap_or(false);
            rr.src = r.get("src").and_then(Value::as_str).unwrap_or_default().into();
            rr.src_name = r.get("src_name").and_then(Value::as_str).unwrap_or_default().into();
            if let Some(g) = r.get("group").and_then(Value::as_str).filter(|g| g.parse::<Ipv4Addr>().is_ok()) {
                rr.group = g.into();
            }
            rr.port = r.get("port").and_then(Value::as_u64).and_then(|p| u16::try_from(p).ok()).filter(|p| *p > 0).unwrap_or(DEFAULT_PORT);
        }
    }
    let _ = std::thread::Builder::new().name("anc-gen".into()).spawn(gen_loop);
    let _ = std::thread::Builder::new().name("anc-rx".into()).spawn(rx_loop);
    let _ = std::thread::Builder::new().name("anc-song".into()).spawn(song_loop);
    // the SAP announcement, again once Discovery listens (it waits a little before announcing anything)
    let _ = std::thread::Builder::new().name("anc-sap".into()).spawn(|| loop {
        announce();
        std::thread::sleep(Duration::from_secs(30));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_generator_on_is_a_start() {
        let m = |s: &str| serde_json::from_str::<Map<String, Value>>(s).unwrap();
        assert!(would_start(&m(r#"{"gen": {"enable": true}}"#)));
        assert!(!would_start(&m(r#"{"gen": {"enable": false}}"#)));
        assert!(!would_start(&m(r#"{"gen": {"caption": "X"}}"#)));
        assert!(!would_start(&m(r#"{"rx": {"enable": true}}"#)));
    }

    #[test]
    fn drop_frame_timecode() {
        let r = Rate { num: 30000, den: 1001 };
        assert_eq!(tc_of(0, r).to_string(), "00:00:00;00");
        assert_eq!(tc_of(1800, r).to_string(), "00:01:00;02", "minute 1 skips ;00 and ;01");
        assert_eq!(tc_of(17982, r).to_string(), "00:10:00;00", "minute 10 keeps them");
        let n = Rate { num: 25, den: 1 };
        assert_eq!(tc_of(25 * 3661 + 7, n).to_string(), "01:01:01:07");
    }

    #[test]
    fn sdp_fps_reads_the_rate() {
        assert_eq!(sdp_fps("a=fmtp:100 DID_SDID={0x60,0x60};exactframerate=100\r\n"), Some(100));
        assert_eq!(sdp_fps("a=fmtp:100 exactframerate=30000/1001\r\n"), Some(30));
        assert_eq!(atc_text(Tc { h: 1, m: 2, s: 3, f: 21, df: false }, 3, 100), "01:02:03:87");
    }

    #[test]
    fn sdp_dest_reads_the_media_group() {
        let sdp = "v=0\r\nc=IN IP4 239.1.1.1/32\r\nm=video 5040 RTP/AVP 100\r\nc=IN IP4 239.40.9.1/32\r\n";
        assert_eq!(sdp_dest(sdp), Some(("239.40.9.1".parse().unwrap(), 5040)));
    }

    #[test]
    fn captions_build_a_row() {
        let mut r = Rx::default();
        for p in caption_burst("HELLO") {
            caption_byte_pair(&mut r, p[0], p[1]);
        }
        caption_byte_pair(&mut r, 0x14, 0x2D);
        assert_eq!(r.caption, "HELLO");
    }

    #[test]
    fn generator_frame_received() {
        // what the generator writes for a frame, read back by the receiver
        let tc = tc100(100 * 3600 + 87);
        let word = wbs_generators::ltc::word(&wbs_generators::ltc::RATES[6], tc);
        let pkts = vec![
            AncPacket { c: false, line: 9, hoffset: 0, stream: None, did: 0x60, sdid: 0x60, udw: st2110_40::atc_from_word(&word) },
            AncPacket { c: false, line: 11, hoffset: 0, stream: None, did: 0x50, sdid: 0x01, udw: b"META".to_vec() },
        ];
        let mut p = st2110_40::rtp_header(true, PT, 1, 0, 1).to_vec();
        p.extend_from_slice(&st2110_40::payload(0, 0, &pkts));
        take(&p, "10.0.0.1:5040", 1.0);
        let r = lock(rx());
        assert_eq!((r.timecode.as_str(), r.text.as_str(), r.checksum_errors), ("01:00:00:87", "META", 0));
    }
}
