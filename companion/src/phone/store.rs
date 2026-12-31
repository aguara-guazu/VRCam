//! What is kept from one day to the next: the key of the link, where the monitor
//! with the code is and where the space of the phone is. It lives next to the
//! configuration, and the key is encrypted by Windows for this user on this
//! computer (DPAPI).

use super::math::{Placement, Pose, Quat};
use super::secure::{Identity, from_base64url, base64url};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData};
use windows::core::PCWSTR;

pub const FILE_NAME: &str = "vrcam-phone.json";

/// Where the code of the monitor is in the room of SteamVR.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CodePlace {
    pub at: [f64; 3],
    pub turn: [f64; 4],
    /// Between the centers of its finder patterns, in meters.
    pub size: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<CodeSeenAt>,
}

/// The same in the space of the phone that saw it. It does not change when the
/// headset is set up again: from there the code finds its new place by itself.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CodeSeenAt {
    pub space: i64,
    pub at: [f64; 3],
    pub turn: [f64; 4],
    pub size: f64,
}

impl CodePlace {
    /// Seen there by a phone whose space, with that number, is there.
    pub fn new(space: i64, pose: Pose, size: f64, room: Placement) -> CodePlace {
        let there = room.place(pose);
        let seen = (space != 0).then(|| CodeSeenAt { space, at: pose.at, turn: pose.turn.array(), size });
        CodePlace { at: there.at, turn: there.turn.array(), size: size * room.scale, seen }
    }

    pub fn pose(&self) -> Pose {
        Pose::new(self.at, Quat::new(self.turn))
    }

    pub fn is_seen_in(&self, space: i64) -> bool {
        self.seen.is_some_and(|seen| seen.space == space)
    }
}

/// Where the space of the phone was in the room of SteamVR when it was found out.
/// The phone gives its space the same number as long as it keeps its map of the
/// room.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpacePlace {
    pub space: i64,
    pub at: [f64; 3],
    pub turn: [f64; 4],
    pub scale: f64,
}

impl SpacePlace {
    pub fn new(space: i64, place: Placement) -> SpacePlace {
        SpacePlace { space, at: place.pose.at, turn: place.pose.turn.array(), scale: place.scale }
    }

    pub fn placement(&self) -> Placement {
        Placement::new(self.scale, self.at, Quat::new(self.turn))
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    id: String,
    /// Encrypted by Windows.
    key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    code: Option<CodePlace>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    space: Option<SpacePlace>,
    #[serde(flatten)]
    hand: Hand,
}

/// How some things of the screen of the camera in the game were before the phone
/// took it, until they are so again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Hand {
    /// Whether it could be touched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touch: Option<bool>,
    /// The language it was written in (`Lang`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<i32>,
}

pub struct Store {
    path: Option<PathBuf>,
    pub identity: Identity,
    pub code: Option<CodePlace>,
    pub space: Option<SpacePlace>,
    pub hand: Hand,
}

fn protect(data: &[u8], back: bool) -> Option<Vec<u8>> {
    let from = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut to = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if back {
            CryptUnprotectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to).ok()?;
        } else {
            CryptProtectData(&from, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to).ok()?;
        }
        let out = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(to.pbData.cast())));
        Some(out)
    }
}

impl Store {
    /// Where it is kept, for what goes next to it.
    pub fn folder(&self) -> Option<&Path> {
        self.path.as_deref()?.parent()
    }

    /// Reads what was kept next to that configuration file. Without it, or if
    /// it belongs to another user or computer, a new key is made.
    pub fn open(config: Option<&Path>) -> Store {
        let path = config.map(|c| c.with_file_name(FILE_NAME));
        let kept = path.as_ref().and_then(|p| Store::read(p));
        match kept {
            Some((identity, file)) => Store { path, identity, code: file.code, space: file.space, hand: file.hand },
            None => {
                let store = Store { path, identity: Identity::random(), code: None, space: None, hand: Hand::default() };
                store.save();
                store
            }
        }
    }

    fn read(path: &Path) -> Option<(Identity, File)> {
        let file: File = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
        let id = from_base64url(&file.id)?.try_into().ok()?;
        let key = protect(&from_base64url(&file.key)?, true)?.try_into().ok()?;
        Some((Identity { id, key }, file))
    }

    /// Whether what was kept could be written. It is not essential: without it
    /// the phone has to be paired again the next time.
    pub fn save(&self) -> bool {
        let Some(path) = &self.path else { return false };
        let Some(key) = protect(&self.identity.key, false) else { return false };
        let file = File { id: base64url(&self.identity.id), key: base64url(&key), code: self.code, space: self.space, hand: self.hand };
        let Ok(text) = serde_json::to_string_pretty(&file) else { return false };
        if let Some(folder) = path.parent().filter(|folder| !folder.as_os_str().is_empty()) {
            let _ = std::fs::create_dir_all(folder);
        }
        // First on the side: a cut in the middle must not lose the key.
        let side = path.with_extension("tmp");
        std::fs::write(&side, text).and_then(|_| std::fs::rename(&side, path)).is_ok()
    }

    /// The phones that were paired no longer can connect.
    pub fn forget(&mut self) {
        self.identity = Identity::random();
        self.space = None;
        self.save();
    }

    pub fn keep_hand(&mut self, hand: Hand) {
        self.hand = hand;
        self.save();
    }

    /// Where the code is, or that it is not known any more.
    pub fn learn(&mut self, code: Option<CodePlace>) {
        self.code = code;
        self.save();
    }

    /// Where the space of the phone is. The code that was seen in it goes along.
    pub fn place(&mut self, space: Option<SpacePlace>) {
        self.space = space;
        if let (Some(to), Some(code)) = (space, &mut self.code)
            && let Some(seen) = code.seen.filter(|seen| seen.space == to.space)
        {
            *code = CodePlace::new(to.space, Pose::new(seen.at, Quat::new(seen.turn)), seen.size, to.placement());
        }
        self.save();
    }

    /// From now on the room is measured from somewhere else.
    pub fn shift(&mut self, by: Placement) {
        if self.code.is_none() && self.space.is_none() {
            return;
        }
        self.code = self.code.map(|c| {
            let there = by.place(c.pose());
            CodePlace { at: there.at, turn: there.turn.array(), ..c }
        });
        self.space = self.space.map(|s| SpacePlace::new(s.space, by * s.placement()));
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_and_place_are_kept_and_the_key_is_not_readable() {
        let dir = std::env::temp_dir().join(format!("vrcam-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("vrcam-companion.toml");
        let mut first = Store::open(Some(&config));
        let seen = Pose::new([1.0, 2.0, 3.0], Quat::yaw(0.5));
        first.learn(Some(CodePlace::new(9, seen, 0.12, Placement::rigid(Pose::IDENTITY))));
        let space = SpacePlace::new(9, Placement::new(1.01, [0.5, 0.0, -0.5], Quat::yaw(1.0)));
        first.place(Some(space));
        // The code went along with the space it was seen in, and not with another one.
        let place = first.code.unwrap();
        let there = space.placement().place(seen);
        assert!((0..3).all(|i| (place.at[i] - there.at[i]).abs() < 1.0e-9) && place.pose().turn.angle_to(there.turn) < 1.0e-6 && (place.size - 0.12 * 1.01).abs() < 1.0e-9);
        first.place(Some(SpacePlace::new(8, Placement::rigid(Pose::IDENTITY))));
        assert_eq!(first.code.unwrap(), place);
        first.place(Some(space));
        let again = Store::open(Some(&config));
        assert_eq!(again.identity, first.identity);
        assert_eq!(again.space.unwrap().space, 9);
        assert!((again.space.unwrap().placement().apply([1.0, 0.0, 0.0])[0] - space.placement().apply([1.0, 0.0, 0.0])[0]).abs() < 1.0e-9);
        let kept = again.code.unwrap();
        assert!(kept.at == place.at && kept.size == place.size && kept.pose().turn.angle_to(place.pose().turn) < 1.0e-9);
        let text = std::fs::read_to_string(dir.join(FILE_NAME)).unwrap();
        assert!(!text.contains(&base64url(&first.identity.key)));
        first.forget();
        // The monitor stays where it is, but the next phone will have its own space.
        let other = Store::open(Some(&config));
        assert!(other.identity != again.identity && other.code.is_some() && other.space.is_none());
        // What cannot be read is replaced.
        std::fs::write(dir.join(FILE_NAME), "{").unwrap();
        assert_ne!(Store::open(Some(&config)).identity, first.identity);
        assert!(Store::open(None).code.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
