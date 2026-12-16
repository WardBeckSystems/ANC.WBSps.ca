// Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca).
//! The Whisper model on the disk: where it is, and its one download from Hugging Face (openai/whisper-…).
//!
//! - Downloaded the first time that a captioner needs it, then kept beside the Tap's log
//!   (models/whisper-<name>). Nothing is sent: it is a plain file download with `curl` (part of Linux, macOS and
//!   Windows 10). Why not a Rust client: the Tap has no TLS of its own.
//! - The weights are checked against their SHA-256 before they are used.
//!
//! Used by: each recognizer (the load) and its API (the list of the models).

use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A model: its name, the size and the SHA-256 of its weights.
pub struct Model {
    pub size: &'static str,
    pub english: bool,
    pub bytes: u64,
    sha: &'static str,
}

/// The models: three sizes, each for English only and for every language.
pub const MODELS: [Model; 6] = [
    Model { size: "tiny", english: true, bytes: 151_060_136, sha: "db59695928ded6043adaef491a53ef4e12da9611184d77c53baa691a60b958ad" },
    Model { size: "tiny", english: false, bytes: 151_061_672, sha: "7ebd0e69e78190ffe1438491fa05cc1f5c1aa3a4c4db3bc1723adbb551ea2395" },
    Model { size: "base", english: true, bytes: 290_401_888, sha: "d4dd5542fd6a1d35639e21384238f3bfe6c557c849d392b5905d33ee29e71db5" },
    Model { size: "base", english: false, bytes: 290_403_936, sha: "07cadb9f25677c8d50df603e66a98fbd842cce45047139baeb16e6219a1e807b" },
    Model { size: "small", english: true, bytes: 966_992_008, sha: "6014ac49b506df900f66f4aca6b0801eed7245594ace97bcaf73e0ae5b863066" },
    Model { size: "small", english: false, bytes: 966_995_080, sha: "1d7734884874f1a1513ed9aa760a4f8e97aaa02fd6d93a3a85d27b2ae9ca596b" },
];

impl Model {
    /// Gives the model for a size and a language. Why: the English models hear English better than the others.
    pub fn of(size: &str, lang: &str) -> &'static Model {
        MODELS.iter().find(|m| m.size == size && m.english == (lang == "en")).unwrap_or(&MODELS[2])
    }
    /// Gives its name at Hugging Face: "base.en", "base".
    pub fn name(&self) -> String {
        format!("{}{}", self.size, if self.english { ".en" } else { "" })
    }
    /// Gives its folder.
    pub fn dir(&self) -> PathBuf {
        wbs_log::log_path().with_file_name("models").join(format!("whisper-{}", self.name()))
    }
    /// Tells if the whole model is on the disk. Why: the weights get their name only after the check.
    pub fn here(&self) -> bool {
        let d = self.dir();
        ["config.json", "tokenizer.json"].iter().all(|f| d.join(f).is_file()) && std::fs::metadata(d.join("model.safetensors")).is_ok_and(|m| m.len() == self.bytes)
    }
    /// Downloads what is missing. `go` is asked while it runs: false stops it. Tells `progress` how much there is, 0 to 1.
    /// One download at a time: each recognizer is its own process, and two would write into one file.
    pub fn fetch(&self, go: &dyn Fn() -> bool, progress: &dyn Fn(f64)) -> Result<(), String> {
        let dir = self.dir();
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let gate = std::fs::File::create(dir.join("download.lock")).map_err(|e| e.to_string())?;
        while gate.try_lock().is_err() {
            if !go() {
                return Err(String::new());
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        if self.here() {
            return Ok(()); // Another recognizer fetched it while this one waited.
        }
        wbs_log::info("speech", &format!("downloading whisper-{} ({} MB) from huggingface.co", self.name(), self.bytes / 1_000_000));
        for f in ["config.json", "tokenizer.json", "model.safetensors"] {
            let to = dir.join(f);
            let part = dir.join(format!("{f}.part"));
            if f != "model.safetensors" && to.is_file() {
                continue;
            }
            let url = format!("https://huggingface.co/openai/whisper-{}/resolve/main/{f}", self.name());
            let mut c = Command::new("curl").args(["-fsSL", "--retry", "3", "-C", "-", "-o"]).arg(&part).arg(&url)
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("curl: {e}"))?;
            let ok = loop {
                match c.try_wait() {
                    Ok(Some(s)) => break s.success(),
                    Ok(None) if !go() => {
                        let _ = c.kill();
                        let _ = c.wait();
                        return Err(String::new()); // Switched off: the part stays, and the next time goes on from it.
                    }
                    _ => {}
                }
                if f == "model.safetensors" {
                    let n = std::fs::metadata(&part).map_or(0, |m| m.len());
                    progress(n as f64 / self.bytes as f64);
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
            };
            // A part that was whole already: curl asks for what comes after the end and fails.
            let whole = f == "model.safetensors" && std::fs::metadata(&part).is_ok_and(|m| m.len() == self.bytes);
            if !ok && !whole {
                return Err(format!("the download of whisper-{} failed: is this machine online?", self.name()));
            }
            if f == "model.safetensors" && sha(&part).map_err(|e| e.to_string())? != self.sha {
                let _ = std::fs::remove_file(&part);
                return Err(format!("whisper-{}: the download is damaged (SHA-256), it was removed", self.name()));
            }
            std::fs::rename(&part, &to).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}

/// Gives the SHA-256 of a file in hex.
fn sha(p: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(p)?;
    let mut h = Sha256::new();
    let mut b = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut b)?;
        if n == 0 {
            break;
        }
        h.update(&b[..n]);
    }
    Ok(h.finalize().iter().map(|x| format!("{x:02x}")).collect())
}
