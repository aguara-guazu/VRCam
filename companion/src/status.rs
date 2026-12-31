//! State of the app that the interface shows.
//!
//! The main loop writes it; the desktop window and the SteamVR tab read it.
//! `revision` changes with every modification, so whoever draws knows when a
//! redraw is needed without comparing the content.

use crate::output::Folders;
use crate::protocol::RawImage;
use crate::ts;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const LOG_LINES: usize = 200;

/// Color of the indicator of each status row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Light {
    /// Does not apply or is not known yet.
    Off,
    /// Something that depends on the user is missing.
    Warn,
    Good,
    Bad,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub light: Light,
    pub text: String,
}

impl Row {
    pub fn new(light: Light, text: impl Into<String>) -> Row {
        Row { light, text: text.into() }
    }
}

impl Default for Row {
    fn default() -> Self {
        Row::new(Light::Off, ts!("No data yet", "Sin datos todavía", "データなし"))
    }
}

/// Developed thumbnail of a photo: 8-bit BGRA, top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thumb {
    pub bgra: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

impl Thumb {
    /// Shrinks the raw image by averaging blocks and applies the sRGB curve to it.
    pub fn from_raw(img: &RawImage, max_width: usize) -> Thumb {
        let step = img.width.div_ceil(max_width.max(1)).max(1);
        let (width, height) = ((img.width / step).max(1), (img.height / step).max(1));
        let lut: Vec<u8> = (0..=4096u32)
            .map(|v| {
                let l = v as f64 / 4096.0;
                let s = if l <= 0.003_130_8 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
                (s * 255.0 + 0.5) as u8
            })
            .collect();
        let mut bgra = Vec::with_capacity(width * height * 4);
        for ty in 0..height {
            for tx in 0..width {
                let mut sum = [0u64; 3];
                let mut count = 0u64;
                for y in (ty * step)..((ty + 1) * step).min(img.height) {
                    for x in (tx * step)..((tx + 1) * step).min(img.width) {
                        let i = (y * img.width + x) * 3;
                        for c in 0..3 {
                            sum[c] += img.rgb[i + c] as u64;
                        }
                        count += 1;
                    }
                }
                let to8 = |total: u64| lut[((total / count.max(1)) as usize * 4096 / 65535).min(4096)];
                bgra.extend_from_slice(&[to8(sum[2]), to8(sum[1]), to8(sum[0]), 255]);
            }
        }
        Thumb { bgra, width, height }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastCapture {
    /// Shutter speed, aperture, ISO and focal length.
    pub summary: String,
    pub dng: PathBuf,
    /// The developed photo, if it was saved.
    pub picture: Option<PathBuf>,
    pub thumb: Option<Arc<Thumb>>,
}

/// Reading of a photo in progress.
#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    pub text: String,
    /// Progress from 0 to 1, when known.
    pub progress: Option<f32>,
}

/// What the user can ask for from the interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Opens the folder of the developed photos.
    OpenFolder,
    /// Opens the RAW folder.
    OpenRaws,
    /// Asks to choose another folder for the RAW files.
    ChooseRaws,
    OpenLast,
    ReadNow,
    HapticTest,
    /// Turns start with Windows on or off.
    ToggleAutostart,
    /// Shows the code a phone reads to connect.
    ConnectPhone,
    /// No phone that was paired can connect any more.
    ForgetPhones,
    /// Turns the virtual camera of the PC on or off.
    ToggleFeed,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub vrchat: Row,
    pub camera: Row,
    pub steamvr: Row,
    /// Haptics can be tested: there is a connection with SteamVR.
    pub haptics_ready: bool,
    pub activity: Option<Activity>,
    pub last: Option<LastCapture>,
    pub saved: u32,
    pub failed: u32,
    /// Problem that prevents working.
    pub fatal: Option<String>,
    /// Does the app open on Windows sign-in? `None` when the option is not
    /// available (for example, in the console version).
    pub autostart: Option<bool>,
    /// Sensor size in use and who chose it, when known.
    pub sensor: Option<String>,
    /// Folder of the developed photos.
    pub pictures: PathBuf,
    /// RAW folder.
    pub raws: PathBuf,
    /// The RAW folder can be changed from the interface: there is a desktop
    /// window that shows the dialog to choose it.
    pub can_choose_raws: bool,
    /// The phone that acts as the camera.
    pub phone: Row,
    /// A phone may connect: there is something to forget.
    pub phone_on: bool,
    /// The virtual camera of the PC.
    pub feed: Row,
    pub feed_on: bool,
    /// Windows has it: the installer adds it.
    pub feed_there: bool,
    pub log: VecDeque<String>,
}

impl Snapshot {
    pub fn enabled(&self, action: Action) -> bool {
        match action {
            Action::OpenFolder | Action::OpenRaws => true,
            Action::ChooseRaws => self.can_choose_raws,
            Action::OpenLast => self.last.is_some(),
            Action::ReadNow => self.fatal.is_none() && self.activity.is_none(),
            Action::HapticTest => self.fatal.is_none() && self.haptics_ready,
            Action::ToggleAutostart => self.autostart.is_some(),
            Action::ConnectPhone => self.fatal.is_none(),
            Action::ForgetPhones => self.fatal.is_none() && self.phone_on,
            Action::ToggleFeed => self.fatal.is_none() && (self.feed_there || self.feed_on),
        }
    }
}

#[derive(Default)]
pub struct Status {
    inner: Mutex<Snapshot>,
    requests: Mutex<Vec<Action>>,
    /// New value of `[output] raw_dir`, waiting for the main loop to take it.
    raw_dir: Mutex<Option<String>>,
    /// Choosing the RAW folder was requested; the desktop window handles it.
    choose_raws: AtomicBool,
    revision: AtomicU64,
}

impl Status {
    pub fn new(folders: &Folders) -> Arc<Status> {
        let status = Status::default();
        status.show_folders(folders);
        Arc::new(status)
    }

    /// Shows in the interface the folders that are in use.
    pub fn show_folders(&self, folders: &Folders) {
        self.update(|s| {
            s.pictures = folders.pictures.clone();
            s.raws = folders.raws.clone();
        });
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    pub fn snapshot(&self) -> Snapshot {
        self.inner.lock().unwrap().clone()
    }

    /// Applies a change. It only counts as a new revision if something really changed.
    pub fn update(&self, change: impl FnOnce(&mut Snapshot)) {
        let mut inner = self.inner.lock().unwrap();
        let before = inner.clone();
        change(&mut inner);
        if *inner != before {
            self.revision.fetch_add(1, Ordering::AcqRel);
        }
    }

    pub fn log(&self, line: String) {
        self.update(|s| {
            s.log.push_back(line);
            while s.log.len() > LOG_LINES {
                s.log.pop_front();
            }
        });
    }

    /// Leaves a request for the main loop.
    pub fn request(&self, action: Action) {
        self.requests.lock().unwrap().push(action);
    }

    pub fn take_requests(&self) -> Vec<Action> {
        std::mem::take(&mut *self.requests.lock().unwrap())
    }

    /// Leaves for the main loop the new value of `[output] raw_dir` (empty =
    /// the default folder). If there is one not yet taken, it replaces it.
    pub fn request_raw_dir(&self, setting: String) {
        *self.raw_dir.lock().unwrap() = Some(setting);
    }

    pub fn take_raw_dir(&self) -> Option<String> {
        self.raw_dir.lock().unwrap().take()
    }

    /// Asks the desktop window to show the dialog to choose the RAW folder.
    /// The request may come from the SteamVR tab.
    pub fn request_choose_raws(&self) {
        self.choose_raws.store(true, Ordering::Release);
    }

    pub fn take_choose_raws(&self) -> bool {
        self.choose_raws.swap(false, Ordering::AcqRel)
    }
}

static SINK: OnceLock<Arc<Status>> = OnceLock::new();

/// From here on, what is logged with `app::log` also reaches the interface.
pub fn install(status: &Arc<Status>) {
    let _ = SINK.set(status.clone());
}

pub fn sink() -> Option<&'static Arc<Status>> {
    SINK.get()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revision_only_moves_on_real_changes() {
        let status = Status::new(&Folders::default());
        let start = status.revision();
        status.update(|s| s.saved = 0);
        assert_eq!(status.revision(), start);
        status.update(|s| s.saved = 1);
        assert_eq!(status.revision(), start + 1);
        status.log("hola".into());
        assert_eq!(status.revision(), start + 2);
        assert_eq!(status.snapshot().log.back().map(String::as_str), Some("hola"));
    }

    #[test]
    fn log_keeps_the_newest_lines() {
        let status = Status::new(&Folders::default());
        for i in 0..(LOG_LINES + 5) {
            status.log(i.to_string());
        }
        let snap = status.snapshot();
        assert_eq!(snap.log.len(), LOG_LINES);
        assert_eq!(snap.log.front().map(String::as_str), Some("5"));
    }

    #[test]
    fn requests_are_taken_once() {
        let status = Status::new(&Folders::default());
        status.request(Action::ReadNow);
        assert_eq!(status.take_requests(), vec![Action::ReadNow]);
        assert!(status.take_requests().is_empty());
        // The RAW folder: the last requested value applies, only once.
        assert_eq!(status.take_raw_dir(), None);
        status.request_raw_dir(r"D:\uno".into());
        status.request_raw_dir(String::new());
        assert_eq!(status.take_raw_dir(), Some(String::new()));
        assert_eq!(status.take_raw_dir(), None);
        assert!(!status.take_choose_raws());
        status.request_choose_raws();
        assert!(status.take_choose_raws() && !status.take_choose_raws());
    }

    #[test]
    fn folders_reach_the_interface() {
        let folders = Folders { base: "b".into(), raws: "r".into(), pictures: "p".into() };
        let status = Status::new(&folders);
        let shown = status.snapshot();
        assert_eq!((shown.pictures, shown.raws), (PathBuf::from("p"), PathBuf::from("r")));
        let before = status.revision();
        status.show_folders(&folders);
        assert_eq!(status.revision(), before);
        status.show_folders(&Folders { raws: "otra".into(), ..folders });
        assert_eq!(status.revision(), before + 1);
        assert_eq!(status.snapshot().raws, PathBuf::from("otra"));
    }

    #[test]
    fn thumbnail_averages_and_applies_the_curve() {
        let mut img = RawImage::new(4, 2);
        img.rgb.fill(65535);
        let thumb = Thumb::from_raw(&img, 2);
        assert_eq!((thumb.width, thumb.height), (2, 1));
        assert_eq!(&thumb.bgra[..4], &[255, 255, 255, 255]);
        assert_eq!(&Thumb::from_raw(&RawImage::new(2, 2), 8).bgra[..4], &[0, 0, 0, 255]);
    }

    #[test]
    fn buttons_follow_the_state() {
        let mut snap = Snapshot::default();
        assert!(snap.enabled(Action::OpenFolder) && snap.enabled(Action::OpenRaws));
        assert!(!snap.enabled(Action::ChooseRaws));
        snap.can_choose_raws = true;
        assert!(snap.enabled(Action::ChooseRaws));
        assert!(!snap.enabled(Action::OpenLast));
        assert!(snap.enabled(Action::ReadNow));
        assert!(!snap.enabled(Action::HapticTest));
        snap.activity = Some(Activity { text: "x".into(), progress: None });
        assert!(!snap.enabled(Action::ReadNow));
        snap.haptics_ready = true;
        assert!(snap.enabled(Action::HapticTest));
        assert!(!snap.enabled(Action::ToggleAutostart));
        snap.autostart = Some(false);
        assert!(snap.enabled(Action::ToggleAutostart));
        assert!(snap.enabled(Action::ConnectPhone) && !snap.enabled(Action::ForgetPhones));
        snap.phone_on = true;
        assert!(snap.enabled(Action::ForgetPhones));
        // Without the camera in Windows there is nothing to turn on, but it can be turned off.
        assert!(!snap.enabled(Action::ToggleFeed));
        snap.feed_on = true;
        assert!(snap.enabled(Action::ToggleFeed));
        (snap.feed_on, snap.feed_there) = (false, true);
        assert!(snap.enabled(Action::ToggleFeed));
    }
}
