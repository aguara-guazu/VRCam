//! Current world according to VRChat's log.
//!
//! VRChat writes `output_log_<date>.txt` in `AppData\LocalLow\VRChat\VRChat`.
//! On entering a world it leaves two lines:
//!
//! ```text
//! 2026.12.01 00:23:48 Debug      -  [Behaviour] Entering Room: Two of Us
//! 2026.12.01 00:23:48 Debug      -  [Behaviour] Joining wrld_<id>:<instance>~...
//! ```
//!
//! It is only read; nothing is ever written and the game is never touched.

use crate::dng::WorldInfo;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;

const ENTERING: &str = "[Behaviour] Entering Room: ";
const JOINING: &str = "[Behaviour] Joining wrld_";

pub fn default_log_dir() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE")?;
    Some(PathBuf::from(home).join("AppData").join("LocalLow").join("VRChat").join("VRChat"))
}

/// Applies a line of the log to the known state.
pub fn apply_line(line: &str, info: &mut WorldInfo) {
    if let Some(i) = line.find(ENTERING) {
        let name = line[i + ENTERING.len()..].trim();
        if !name.is_empty() {
            info.name = Some(name.to_string());
        }
    } else if let Some(i) = line.find(JOINING) {
        let rest = line[i + JOINING.len() - "wrld_".len()..].trim();
        let (id, instance) = match rest.split_once(':') {
            Some((id, inst)) => (id, Some(inst)),
            None => (rest, None),
        };
        info.id = Some(id.to_string());
        // Only the instance number: what follows `~` may carry identifiers of
        // other people and is not kept.
        info.instance = instance.map(|s| s.split('~').next().unwrap_or("").to_string()).filter(|s| !s.is_empty());
    }
}

pub struct WorldTracker {
    dir: Option<PathBuf>,
    current: Option<PathBuf>,
    pos: u64,
    pending: Vec<u8>,
    pub info: WorldInfo,
}

impl WorldTracker {
    pub fn new(dir: Option<PathBuf>) -> WorldTracker {
        WorldTracker { dir, current: None, pos: 0, pending: Vec::new(), info: WorldInfo::default() }
    }

    fn newest_log(&self) -> Option<PathBuf> {
        let dir = self.dir.as_ref()?;
        let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
        for e in std::fs::read_dir(dir).ok()?.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            if !name.starts_with("output_log_") || !name.ends_with(".txt") {
                continue;
            }
            let Ok(modified) = e.metadata().and_then(|m| m.modified()) else { continue };
            if best.as_ref().map(|(t, _)| modified > *t).unwrap_or(true) {
                best = Some((modified, e.path()));
            }
        }
        best.map(|(_, p)| p)
    }

    /// Reads what was added to the log since the last time.
    pub fn refresh(&mut self) {
        let Some(path) = self.newest_log() else { return };
        if self.current.as_ref() != Some(&path) {
            self.current = Some(path.clone());
            self.pos = 0;
            self.pending.clear();
            self.info = WorldInfo::default();
        }
        let Ok(mut f) = File::open(&path) else { return };
        let Ok(len) = f.metadata().map(|m| m.len()) else { return };
        if len < self.pos {
            self.pos = 0;
            self.pending.clear();
        }
        if len == self.pos || f.seek(SeekFrom::Start(self.pos)).is_err() {
            return;
        }
        let mut buf = Vec::new();
        if f.take(len - self.pos).read_to_end(&mut buf).is_err() {
            return;
        }
        self.pos += buf.len() as u64;
        self.pending.extend_from_slice(&buf);
        // Only complete lines are processed; the rest waits for the next reading.
        let Some(last_nl) = self.pending.iter().rposition(|&b| b == b'\n') else { return };
        let complete: Vec<u8> = self.pending.drain(..=last_nl).collect();
        for line in String::from_utf8_lossy(&complete).lines() {
            if line.contains("[Behaviour]") {
                apply_line(line, &mut self.info);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_room_and_instance() {
        let mut info = WorldInfo::default();
        apply_line("2026.12.01 00:23:48 Debug      -  [Behaviour] Entering Room: Two of Us", &mut info);
        apply_line(
            "2026.12.01 00:23:48 Debug      -  [Behaviour] Joining wrld_32760ca3-9756-47f7-8c64-d2bd729d1e7d:23544~hidden(usr_abc)~region(us)",
            &mut info,
        );
        apply_line("2026.12.01 00:23:48 Debug      -  [Behaviour] Joining or Creating Room: Two of Us", &mut info);
        assert_eq!(info.name.as_deref(), Some("Two of Us"));
        assert_eq!(info.id.as_deref(), Some("wrld_32760ca3-9756-47f7-8c64-d2bd729d1e7d"));
        assert_eq!(info.instance.as_deref(), Some("23544"));
    }

    #[test]
    fn follows_a_growing_file() {
        let dir = std::env::temp_dir().join(format!("vrcam-log-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("output_log_2026-12-06_10-00-00.txt");
        std::fs::write(&path, "x [Behaviour] Entering Room: One\r\nx [Behaviour] Joining wrld_a:1~region(us)\r\nx [Behaviour] Entering Ro").unwrap();
        let mut t = WorldTracker::new(Some(dir.clone()));
        t.refresh();
        assert_eq!(t.info.name.as_deref(), Some("One"));
        let mut all = std::fs::read(&path).unwrap();
        all.extend_from_slice(b"om: Two\r\n");
        std::fs::write(&path, all).unwrap();
        t.refresh();
        assert_eq!(t.info.name.as_deref(), Some("Two"));
        assert_eq!(t.info.id.as_deref(), Some("wrld_a"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
