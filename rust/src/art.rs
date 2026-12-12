// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! Moving ASCII art for the ADG-40's ART key (user, 2026-12-12: "a bunch of random moving asci art as well"): two rows
//! of 16, sent as one 32-character caption row and as the metadata, a random piece every 12 s.
//!
//! Only characters CEA-608 carries as themselves: letters, digits, space and ! " # $ % & ' ( ) + , - . / : ; < = > ? @ [ ]
//! (608 swaps * \ ^ _ ` { | } ~ for accented letters).

/// Columns in a row; a frame is two rows.
pub const W: usize = 16;

/// The pieces, by name (the face's tooltip says which is running).
pub const NAMES: [&str; 10] = ["FISH", "BALL", "TRAIN", "WAVE", "ROCKET", "METERS", "WALKER", "SNAKE", "RAIN", "SCANNER"];

fn blank() -> [[u8; W]; 2] {
    [[b' '; W]; 2]
}

fn put(g: &mut [[u8; W]; 2], row: usize, col: i64, s: &str) {
    for (i, c) in s.bytes().enumerate() {
        let x = col + i as i64;
        if (0..W as i64).contains(&x) {
            g[row][x as usize] = c;
        }
    }
}

/// A cheap repeatable hash: the same step always draws the same frame.
fn h(a: u64) -> u64 {
    let mut x = a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
    x ^= x >> 31;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^ (x >> 29)
}

/// Piece `p` at step `t`: 32 characters, row one then row two.
pub fn frame(p: usize, t: u64) -> String {
    let mut g = blank();
    let span = W as i64 + 8;
    let along = |speed: u64| (t / speed) as i64 % span - 4;
    match p % NAMES.len() {
        0 => {
            // a fish swimming right, its bubbles rising behind
            let x = along(1);
            put(&mut g, 1, x, "><(('>");
            if t.is_multiple_of(2) {
                put(&mut g, 0, x - 2, "o");
            } else {
                put(&mut g, 0, x - 4, ".");
            }
        }
        1 => {
            // a ball bouncing between the walls, up and down
            let x = (t % 28) as i64;
            let x = if x < 14 { x + 1 } else { 28 - x };
            g[0][0] = b'['; g[1][0] = b'[';
            g[0][W - 1] = b']'; g[1][W - 1] = b']';
            put(&mut g, (t % 2) as usize, x, "O");
        }
        2 => {
            // a train going left, smoke over the engine
            let x = W as i64 - (t as i64 % (W as i64 + 16));
            put(&mut g, 1, x, "[]o=[]=[]=[]=[]");
            put(&mut g, 0, x + 1 + (t % 2) as i64, "()");
        }
        3 => {
            // a wave rolling along
            const UP: &[u8] = b".-'\"'-.  ";
            for c in 0..W {
                // the wave's crests on row one, its troughs on row two
                let k = (c + t as usize) % 9;
                g[0][c] = if (2..=4).contains(&k) { UP[k] } else { b' ' };
                g[1][c] = if (2..=4).contains(&k) { b' ' } else { UP[k] };
            }
        }
        4 => {
            // a rocket going up the row, its flame flickering
            let x = along(1);
            put(&mut g, 0, x, "=>");
            put(&mut g, 0, x - 3, if t.is_multiple_of(2) { ")))" } else { "))" });
            put(&mut g, 1, x - 6, ". . ");
        }
        5 => {
            // two meters dancing
            for row in 0..2 {
                let lev = (h(t * 2 + row as u64) % 13) as usize + 1;
                g[row][0] = if row == 0 { b'L' } else { b'R' };
                for c in 0..lev.min(W - 2) {
                    g[row][c + 2] = if c >= 11 { b'!' } else { b'#' };
                }
            }
        }
        6 => {
            // someone walking across, waving
            let x = along(1);
            put(&mut g, 0, x, if t.is_multiple_of(2) { "o/" } else { "o-" });
            put(&mut g, 1, x - 1, if t.is_multiple_of(2) { "/(" } else { "/)" });
        }
        7 => {
            // a snake going round both rows
            let n = 2 * W as u64;
            for k in 0..7u64 {
                let i = (t + n - k) % n;
                let (row, col) = if i < W as u64 { (0, i as usize) } else { (1, W - 1 - (i - W as u64) as usize) };
                g[row][col] = if k == 0 { b'@' } else { b'o' };
            }
        }
        8 => {
            // rain falling
            for row in 0..2 {
                for c in 0..W {
                    // a drop on row one this step is on row two the next
                    if h((t + 1 - row as u64) * 64 + c as u64).is_multiple_of(5) {
                        g[row][c] = if row == 0 { b'\'' } else { b'.' };
                    }
                }
            }
        }
        _ => {
            // a scanner light sweeping back and forth
            let k = (t % 26) as i64;
            let x = if k < 13 { k } else { 26 - k };
            put(&mut g, 0, x, "<==>");
            put(&mut g, 1, 0, "-.-.-.-.-.-.-.-.");
        }
    }
    g.iter().map(|r| String::from_utf8_lossy(r).into_owned()).collect()
}

/// Which piece plays at `secs` (seconds since the epoch, or any clock), a different one every 12 s; `lane` keeps the
/// caption and the metadata on different pieces.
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
                let f = frame(p, t);
                assert_eq!(f.len(), 2 * W, "{} at {t}: {f:?}", NAMES[p]);
                assert!(!f.bytes().any(|c| b"*\\^_`{|}~".contains(&c) || !(0x20..0x7F).contains(&c)), "{} at {t}: {f:?}", NAMES[p]);
            }
        }
    }

    #[test]
    fn the_two_lanes_differ() {
        for s in (0..10_000).step_by(12) {
            assert_ne!(piece_at(s, 0), piece_at(s, 1));
        }
    }
}
