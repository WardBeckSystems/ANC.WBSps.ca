// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Moving ASCII art for the ADG-40's ART key (user, 2026-12-12: "a bunch of random moving asci art as well").
//!
//! A frame is two rows of 16 characters. The generator sends it as one 32-character caption row and as the
//! metadata. A random piece plays for 12 s.
//!
//! The art uses only the characters that CEA-608 carries as themselves: letters, digits, space and
//! ! " # $ % & ' ( ) + , - . / : ; < = > ? @ [ ]. (608 replaces * \ ^ _ ` { | } ~ with accented letters.)
//!
//! Why a separate file: the art is one job, apart from the generator. Used by gen.rs (the frames) and lib.rs (NAMES
//! in the status).

/// The number of columns in a row. A frame is two rows. Why: two rows of 16 fill one 32-character 608 caption row.
pub const W: usize = 16;

/// The METERS piece (the L and R of the main meters). Why: the METERS key of the ADG-40 shows it alone.
pub const METERS: usize = 5;

/// The names of the pieces. Why: the face's tooltip shows which pieces play.
pub const NAMES: [&str; 11] = ["FISH", "BALL", "TRAIN", "WAVE", "ROCKET", "METERS", "WALKER", "SNAKE", "RAIN", "SCANNER", "DANCE"];

/// The DANCE piece: a string of dancers that moves around. Why: the ART key plays it (user, 2026-12-12: "I would like
/// more of a string of dancing ascii that moves around").
pub const DANCE: usize = 10;

/// Gives an empty frame (spaces). Why: each frame starts empty.
fn blank() -> [[u8; W]; 2] {
    [[b' '; W]; 2]
}

/// Writes `s` into a row from column `col`, and clips it at the edges. Why: the pieces move in and out of the frame.
fn put(g: &mut [[u8; W]; 2], row: usize, col: i64, s: &str) {
    for (i, c) in s.bytes().enumerate() {
        let x = col + i as i64;
        if (0..W as i64).contains(&x) {
            g[row][x as usize] = c;
        }
    }
}

/// Gives a fast, repeatable hash. Why: the same step always draws the same frame.
fn h(a: u64) -> u64 {
    let mut x = a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^ (x >> 29)
}

/// Gives the number of cells lit on a METERS row for `db` dBFS: 3 dB a cell, 14 cells from −42 to 0 dBFS.
///
/// Why: METERS mirrors the main meters of the XTM (user, 2026-12-12: "i really liked the Left and right as meters
/// --- it they mirroed the audio level meters.... that would be amazing").
pub fn cells_for(db: f64) -> usize {
    if !db.is_finite() { return 0; }
    (((db + 42.0) / 3.0).floor().max(0.0) as usize).min(W - 2)
}

/// Gives piece `p` at step `t`: 32 characters, row one then row two. `lr` is the level of the main meters (L, R in
/// dBFS); without it, METERS moves at random.
///
/// Why: the generator sends this text as the caption row and as the metadata.
pub fn frame(p: usize, t: u64, lr: Option<(f64, f64)>) -> String {
    let mut g = blank();
    let span = W as i64 + 8;
    let along = |speed: u64| (t / speed) as i64 % span - 4;
    match p % NAMES.len() {
        0 => {
            // A fish swims to the right. Its bubbles rise behind it.
            let x = along(1);
            put(&mut g, 1, x, "><(('>");
            if t.is_multiple_of(2) {
                put(&mut g, 0, x - 2, "o");
            } else {
                put(&mut g, 0, x - 4, ".");
            }
        }
        1 => {
            // A ball bounces between the walls, up and down.
            let x = (t % 28) as i64;
            let x = if x < 14 { x + 1 } else { 28 - x };
            g[0][0] = b'['; g[1][0] = b'[';
            g[0][W - 1] = b']'; g[1][W - 1] = b']';
            put(&mut g, (t % 2) as usize, x, "O");
        }
        2 => {
            // A train goes to the left, with smoke above the engine.
            let x = W as i64 - (t as i64 % (W as i64 + 16));
            put(&mut g, 1, x, "[]o=[]=[]=[]=[]");
            put(&mut g, 0, x + 1 + (t % 2) as i64, "()");
        }
        3 => {
            // A wave rolls along.
            const UP: &[u8] = b".-'\"'-.  ";
            for c in 0..W {
                // The crests of the wave are on row one, its troughs on row two.
                let k = (c + t as usize) % 9;
                g[0][c] = if (2..=4).contains(&k) { UP[k] } else { b' ' };
                g[1][c] = if (2..=4).contains(&k) { b' ' } else { UP[k] };
            }
        }
        4 => {
            // A rocket moves along the row. Its flame flickers.
            let x = along(1);
            put(&mut g, 0, x, "=>");
            put(&mut g, 0, x - 3, if t.is_multiple_of(2) { ")))" } else { "))" });
            put(&mut g, 1, x - 6, ". . ");
        }
        5 => {
            // The L and R of the main meters (the Tap's meter tap), 3 dB a cell; the top three cells (above −9 dBFS)
            // are '!'. Without levels, two meters move at random.
            for row in 0..2 {
                let lev = match lr {
                    Some((l, r)) => cells_for(if row == 0 { l } else { r }),
                    None => (h(t * 2 + row as u64) % 13) as usize + 1,
                };
                g[row][0] = if row == 0 { b'L' } else { b'R' };
                for c in 0..lev.min(W - 2) {
                    g[row][c + 2] = if c >= 11 { b'!' } else { b'#' };
                }
            }
        }
        6 => {
            // A person walks across and waves.
            let x = along(1);
            put(&mut g, 0, x, if t.is_multiple_of(2) { "o/" } else { "o-" });
            put(&mut g, 1, x - 1, if t.is_multiple_of(2) { "/(" } else { "/)" });
        }
        7 => {
            // A snake goes around both rows.
            let n = 2 * W as u64;
            for k in 0..7u64 {
                let i = (t + n - k) % n;
                let (row, col) = if i < W as u64 { (0, i as usize) } else { (1, W - 1 - (i - W as u64) as usize) };
                g[row][col] = if k == 0 { b'@' } else { b'o' };
            }
        }
        8 => {
            // Rain falls.
            for row in 0..2 {
                for c in 0..W {
                    // A drop on row one at this step is on row two at the next step.
                    if h((t + 1 - row as u64) * 64 + c as u64).is_multiple_of(5) {
                        g[row][c] = if row == 0 { b'\'' } else { b'.' };
                    }
                }
            }
        }
        10 => {
            // A string of dancers, one every 5 columns, that slides one way then back. Each dancer changes its arms
            // and its legs on its own beat. (No backslash or bar: 608 does not carry them.)
            const ARMS: [&str; 6] = ["<o>", ">o<", "-o-", "(o)", "<o/", "/o>"];
            const LEGS: [&str; 5] = ["/ >", "< )", "( )", ") (", "< >"];
            let s = (t / 2) % 60;
            let off = if s < 30 { s } else { 60 - s } as i64;
            for k in -1..5i64 {
                let x = k * 5 + off % 5 - 1;
                let id = (k - off / 5 + 100) as u64;
                let beat = t / 2 + id % 3;
                put(&mut g, 0, x, ARMS[(h(beat * 31 + id) % ARMS.len() as u64) as usize]);
                put(&mut g, 1, x, LEGS[(h(beat * 37 + id + 1000) % LEGS.len() as u64) as usize]);
            }
        }
        _ => {
            // A scanner light moves back and forth.
            let k = (t % 26) as i64;
            let x = if k < 13 { k } else { 26 - k };
            put(&mut g, 0, x, "<==>");
            put(&mut g, 1, 0, "-.-.-.-.-.-.-.-.");
        }
    }
    g.iter().map(|r| String::from_utf8_lossy(r).into_owned()).collect()
}

/// Gives the piece that plays at `secs` (seconds since the epoch, or any clock). The piece changes each 12 s.
///
/// Why: `lane` keeps the caption and the metadata on different pieces.
pub fn piece_at(secs: u64, lane: u64) -> usize {
    let a = (h(secs / 12 + lane * 7919) % NAMES.len() as u64) as usize;
    if lane == 0 {
        return a;
    }
    let b = piece_at(secs, 0);
    if a == b { (a + 1) % NAMES.len() } else { a }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_frame_is_two_rows_of_608_safe_characters() {
        for p in 0..NAMES.len() {
            for t in 0..200 {
                let f = frame(p, t, if t % 2 == 0 { Some((-12.0, -60.0)) } else { None });
                assert_eq!(f.len(), 2 * W, "{} at {t}: {f:?}", NAMES[p]);
                assert!(!f.bytes().any(|c| b"*\\^_`{|}~".contains(&c) || !(0x20..0x7F).contains(&c)), "{} at {t}: {f:?}", NAMES[p]);
            }
        }
    }

    #[test]
    fn meters_mirror_the_main_meters() {
        let f = frame(5, 0, Some((0.0, -60.0)));
        assert_eq!(&f[..W], "L ###########!!!");
        assert_eq!(&f[W..], "R               ");
        assert_eq!(cells_for(-21.0), 7);
        assert_eq!(cells_for(f64::NEG_INFINITY), 0);
    }

    #[test]
    fn the_two_lanes_differ() {
        for s in (0..10_000).step_by(12) {
            assert_ne!(piece_at(s, 0), piece_at(s, 1));
        }
    }
}
