//! What happens with everything that arrives: the phone moves, the game draws a
//! frame, SteamVR says where the headset is; and the camera has to end up
//! where the phone is.
//!
//! It touches neither the network nor the screen: it receives what happened
//! with its time and leaves in `out` what has to be done. `mod.rs` does it. That
//! way the tests can play a whole game in an instant.

use super::{Input, Photo};
use super::align::{self, Command, Commands, Room, Track};
use super::calibrate::{self, CodeFit, CodeShape};
use super::math::{self, Placement, Pose, Quat, V3, add, length, scale, sub};
use super::store::{CodePlace, SpacePlace, Store};
use super::stream::{Report, Wanted};
use super::strip::{Strip, flag};
use super::wire::{CodeSeen, FromPhone, PhonePose, Tracking};
use crate::osc::Arg;
use crate::t;
use crate::vr::{DeviceClass, DevicePose};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

/// The phone was gone for this long: the camera goes back to the hand.
const GONE: f64 = 3.0;
/// Time a command takes to be used, on average, beyond the age of the pose.
const AHEAD: f64 = 0.012;
/// Farther than this the prediction would invent.
const FARTHEST_AHEAD: f64 = 0.045;
/// The same when the phone says how long an image takes to be seen. The turn that is
/// missed is corrected by the phone; without going ahead, all of it would be missing at
/// the edge of the image.
const FARTHEST_SEEN: f64 = 0.12;
/// The place is not corrected by the phone and a hand stops at once: it goes ahead less,
/// so that the camera does not overshoot in the game either.
const FARTHEST_PLACE: f64 = 0.06;
/// From the capture of an image until it leaves.
const ENCODING: f64 = 0.004;
/// Between two commands: the game reads them once per frame.
const COMMAND_GAP: f64 = 0.0075;
/// Part of the reach of the parameters from which the stage is brought closer.
const FAR: f32 = 0.8;
/// Eyes of someone standing, when there is no headset to measure them.
const USUAL_EYES: f64 = 1.6;
/// Where the phone is supposed to be, from the eyes, until it is calibrated.
const IN_FRONT: V3 = [0.0, -0.12, 0.35];
/// What the stick of the phone travels, in meters per second.
const STICK_SPEED: f64 = 1.6;
/// A new place is reached in this time.
const SLIDE: f64 = 0.25;
const LONGEST_CALIBRATION: f64 = 40.0;
/// From here on what is good enough to be used is taken.
const PATIENCE: f64 = 9.0;
/// As long as the controller was really being seen for this time.
const LEAST_SEEN: f64 = 6.0;
/// Readings of SteamVR farther apart than this, in seconds, say nothing of how
/// fast something moved.
const AT_ONCE: f64 = 0.03;
/// What moves all the devices at once may take this long to be seen in all of them.
const TOGETHER: f64 = 0.012;
/// What nobody moves in that time beyond how they were moving, in meters and
/// radians; and what is added for each second that a device was not heard.
const LEAP: (f64, f64) = (0.1, 0.15);
const UNSEEN: (f64, f64) = (1.5, 3.0);
/// Two devices that differ less than this moved in the same way.
const ALIKE: (f64, f64) = (0.05, 0.08);
/// Seconds saying exactly the same after which a device was not being heard: a
/// head is never that still.
const UNHEARD: f64 = 0.05;
/// Up to here (meters, radians) the code says the same place that was known.
const SAME: (f64, f64) = (0.04, 0.035);
/// Views of the code that are kept.
const MOST_VIEWS: usize = 40;
const LEAST_VIEWS: usize = 10;

/// What has to be done.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Parameters of the prop, without their prefix. They reach the game together.
    Set(Vec<(&'static str, Arg)>),
    /// An event for the phone.
    Tell(Value),
    Read(Wanted),
    KeyFrame,
    /// Where the phone is in the room of SteamVR, for other programs.
    Track(Pose),
    /// The mark on the monitor is needed, or no longer.
    ShowMark(bool),
    /// The whole photo with that number was asked for.
    Fetch(u32),
    Log(String),
    /// How an attempt to calibrate went, whole, to look at it afterwards.
    Attempt(String),
}

/// How well it is known where the phone is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Known {
    #[default]
    Nothing,
    /// In the world, but not with respect to the user.
    Free,
    /// More or less in front of the headset.
    Near,
    Exact,
}

impl Known {
    fn name(self) -> &'static str {
        match self {
            Known::Nothing => "none",
            Known::Free => "free",
            Known::Near => "near",
            Known::Exact => "exact",
        }
    }
}

/// How it is going, for the interface.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    /// The model of the phone that is connected.
    pub phone: Option<String>,
    pub moving: bool,
    pub known: Known,
    pub calibrating: bool,
    pub camera_out: Option<bool>,
    pub window: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Off,
    /// Phone mode was asked for and the strip has not been seen yet.
    Starting { since: f64, asked: f64 },
    On { since: f64 },
    /// It was turned off to turn it on again closer.
    Renewing { since: f64 },
}

/// Where the space of the phone is.
#[derive(Clone, Copy, Debug)]
enum Anchor {
    None,
    /// Directly in the world. `followed` is where the head was: what the
    /// avatar walks, the phone walks.
    World { place: Placement, followed: V3 },
    /// In the room of SteamVR.
    Room { from: Placement, to: Placement, since: f64, exact: bool },
}

struct Guest {
    number: u64,
    model: String,
    wants_camera: bool,
    wants_video: bool,
    /// The screen of the camera in the game can be touched while the phone has it.
    wants_touch: bool,
    /// The language of its texts (`Lang`): that screen is the one of the phone.
    language: Option<i32>,
    /// What has to be added to its clock to have this one, in nanoseconds.
    offset: Option<i64>,
    /// Until it says so: the smallest delay seen.
    guessed: i64,
    pose: Option<(f64, PhonePose)>,
    /// Where it was in its own space, by this clock.
    track: Track,
    space: i64,
    /// Seconds from when an image leaves until it is seen on the phone.
    shows_after: Option<f64>,
    /// Its middle when the place was last known: without it, what turns is the phone and not its lens.
    middle: Option<V3>,
    gone: Option<f64>,
}

enum Calibration {
    Device { since: f64, tried: f64 },
    Code { since: f64, tried: f64, views: Vec<CodeSeen>, shape: Option<CodeShape>, learning: bool },
}

struct Device {
    class: DeviceClass,
    track: Track,
}

pub struct Engine {
    pub out: Vec<Effect>,
    store: Store,
    commands: Arc<Mutex<Commands>>,
    guest: Option<Guest>,
    params: BTreeMap<String, Arg>,
    changed: BTreeSet<String>,
    values_at: f64,
    report: Report,
    /// The report is from this time: nothing is said of the window before looking at it.
    looked: bool,
    strip: Option<(Strip, f64)>,
    stage: Option<(Placement, f64)>,
    /// Frames in a row in which the stage was seen elsewhere.
    moved_stage: u32,
    sized: bool,
    /// The same with the headset, which tells it better.
    measured: bool,
    room: Room,
    /// Size of the world for the user when there is no headset.
    size: f64,
    eyes: Track,
    devices: HashMap<u32, Device>,
    /// From the raw room to the one with the floor at zero.
    floor: Option<Pose>,
    mode: Mode,
    anchor: Anchor,
    /// What is kept of the place of the phone is from before it connected. The
    /// room of SteamVR may be measured from somewhere else since then.
    old: bool,
    moved: V3,
    stick: Option<(V3, f64)>,
    calibration: Option<Calibration>,
    sent_at: f64,
    renewed_at: f64,
    ticked_at: f64,
    live_at: f64,
    told: Option<Value>,
    read: Wanted,
    capture: Option<u16>,
    locked: bool,
    /// What that screen shows of the photo that is being read.
    reading: f32,
    /// From sending a place to seeing it on the window, smoothed.
    latency: Option<f64>,
}

/// The parameters the phone may change, and between what values.
fn allowed(name: &str) -> Option<(&'static str, Kind)> {
    const LIST: [(&str, Kind); 38] = [
        ("On", Kind::Bool),
        ("Silent", Kind::Bool),
        ("Peaking", Kind::Bool),
        ("AutoISO", Kind::Bool),
        ("AFSpot", Kind::Bool),
        ("Follow", Kind::Bool),
        ("Selfie", Kind::Bool),
        ("Monitor", Kind::Bool),
        ("AFLock", Kind::Bool),
        ("Half", Kind::Bool),
        ("Timer", Kind::Int(5)),
        ("Mode", Kind::Int(3)),
        ("AFMode", Kind::Int(2)),
        ("Sensor", Kind::Int(9)),
        ("Shutter", Kind::Real),
        ("Aperture", Kind::Real),
        ("ISO", Kind::Real),
        ("EVComp", Kind::Real),
        ("Zoom", Kind::Real),
        ("Focus", Kind::Real),
        ("SceneEV", Kind::Real),
        ("TimerOn", Kind::Bool),
        // To stop the self-timer.
        ("Count", Kind::Bool),
        // What is closer than that is not seen.
        ("Near", Kind::Int(3)),
        // Its own screen is the one of the phone: what is open on it, how far the
        // settings are scrolled, how its signs are turned, what it says...
        ("UiOpen", Kind::Int(9)),
        ("UiScroll", Kind::Real),
        ("UiTurn", Kind::Int(4)),
        ("UiSay", Kind::Int(15)),
        ("UiMove", Kind::Int(3)),
        // ...and what is chosen.
        ("UiTouch", Kind::Bool),
        ("UiGrid", Kind::Bool),
        ("UiLevel", Kind::Bool),
        ("UiLeft", Kind::Bool),
        ("UiSteady", Kind::Bool),
        ("UiButtons", Kind::Bool),
        ("UiVibrate", Kind::Bool),
        ("UiKeep", Kind::Bool),
        // Who made the camera, on both screens.
        ("Credits", Kind::Bool),
    ];
    LIST.into_iter().find(|(n, _)| *n == name)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Bool,
    /// Up to that number.
    Int(i32),
    /// From 0 to 1.
    Real,
}

fn argument(kind: Kind, value: &Value) -> Option<Arg> {
    match kind {
        Kind::Bool => value.as_bool().map(Arg::Bool),
        Kind::Int(most) => value.as_i64().filter(|v| (0..=most as i64).contains(v)).map(|v| Arg::Int(v as i32)),
        Kind::Real => value.as_f64().filter(|v| v.is_finite()).map(|v| Arg::Float(v.clamp(0.0, 1.0) as f32)),
    }
}

fn to_json(arg: &Arg) -> Value {
    match arg {
        Arg::Bool(v) => json!(v),
        Arg::Int(v) => json!(v),
        Arg::Float(v) => json!(v),
        Arg::Str(v) => json!(v),
    }
}

/// Where something looks over the ground, in radians. Looking straight up or
/// down, where its top or its bottom points.
fn heading(turn: Quat) -> f64 {
    let ahead = turn.rotate(math::FORWARD);
    if ahead[0].hypot(ahead[2]) > 0.35 {
        return ahead[0].atan2(ahead[2]);
    }
    let up = scale(turn.rotate(math::UP), if ahead[1] > 0.0 { -1.0 } else { 1.0 });
    up[0].atan2(up[2])
}

impl Engine {
    pub fn new(store: Store, commands: Arc<Mutex<Commands>>) -> Engine {
        Engine {
            old: store.space.is_some(),
            out: Vec::new(),
            store,
            commands,
            guest: None,
            params: BTreeMap::new(),
            changed: BTreeSet::new(),
            values_at: 0.0,
            report: Report::default(),
            looked: false,
            strip: None,
            stage: None,
            moved_stage: 0,
            sized: false,
            measured: false,
            room: Room::new(),
            size: 1.0,
            eyes: Track::new(6.0),
            devices: HashMap::new(),
            floor: None,
            mode: Mode::Off,
            anchor: Anchor::None,
            moved: math::ZERO,
            stick: None,
            calibration: None,
            sent_at: 0.0,
            renewed_at: 0.0,
            ticked_at: 0.0,
            live_at: 0.0,
            told: None,
            read: Wanted::default(),
            capture: None,
            locked: false,
            reading: 0.0,
            latency: None,
        }
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// The phones that were paired no longer can connect.
    pub fn forget(&mut self) {
        self.store.forget();
    }

    /// Where its things are kept.
    pub fn folder(&self) -> Option<&std::path::Path> {
        self.store.folder()
    }

    pub fn summary(&self) -> Summary {
        Summary {
            phone: self.guest.as_ref().filter(|g| g.gone.is_none()).map(|g| g.model.clone()),
            moving: matches!(self.mode, Mode::On { .. }),
            known: self.known(),
            calibrating: self.calibration.is_some(),
            camera_out: self.flag("On"),
            window: self.report.window && !self.report.minimized,
        }
    }

    /// Whether the poses of SteamVR are needed now.
    pub fn needs_devices(&self) -> bool {
        self.guest.is_some()
    }

    fn known(&self) -> Known {
        match self.anchor {
            Anchor::None => Known::Nothing,
            Anchor::World { .. } => Known::Free,
            Anchor::Room { exact: false, .. } => Known::Near,
            Anchor::Room { exact: true, .. } => Known::Exact,
        }
    }

    fn flag(&self, name: &str) -> Option<bool> {
        self.params.get(name).and_then(Arg::as_bool)
    }

    fn tell(&mut self, event: Value) {
        if self.guest.as_ref().is_some_and(|g| g.gone.is_none()) {
            self.out.push(Effect::Tell(event));
        }
    }

    /// The user plays with a headset, and it was seen at least once.
    fn has_headset(&self) -> bool {
        self.eyes.last().is_some() && self.params.get("VRMode").and_then(Arg::as_f32) != Some(0.0)
    }

    pub fn handle(&mut self, input: Input, now: f64) {
        match input {
            Input::Connected(number, _) => self.connected(number),
            Input::Disconnected(number) => {
                if let Some(guest) = self.guest.as_mut().filter(|g| g.number == number) {
                    guest.gone = Some(now);
                    guest.pose = None;
                    self.stick = None;
                }
            }
            Input::Phone(number, message) => {
                if self.guest.as_ref().is_some_and(|g| g.number == number) {
                    match message {
                        FromPhone::Pose(pose) => self.pose(pose, now),
                        FromPhone::Text(text) => {
                            if let Ok(command) = serde_json::from_str::<Value>(&text) {
                                self.command(&command, now);
                            }
                        }
                        FromPhone::Code(seen) => self.code_seen(seen),
                        FromPhone::Ping { .. } | FromPhone::Seen { .. } => {}
                    }
                }
            }
            Input::Strip(strip, arrival) => self.frame(*strip, arrival, now),
            Input::Stream(report) => (self.report, self.looked) = (report, true),
            Input::Param(name, value) => self.param(name, value, now),
            Input::Avatar => {
                // Another avatar does not take the headset off.
                self.params.retain(|name, _| name == "VRMode");
                self.changed.clear();
            }
            Input::MarkShown(shape) => match (&mut self.calibration, shape) {
                (Some(Calibration::Code { shape: known, .. }), Some(_)) => *known = shape,
                // The user closed the window with the mark.
                (Some(Calibration::Code { .. }), None) => {
                    self.end_calibration(json!({ "is": "calibration", "how": "code", "state": "failed", "why": "closed" }));
                }
                _ => {}
            },
            Input::Photo(photo) => {
                let Photo { number, name, caption, width, height, picture, .. } = *photo;
                self.tell(json!({
                    "is": "photo", "number": number, "name": name, "caption": caption, "width": width, "height": height, "whole": picture.is_some(),
                }));
                self.show_reading(0.0);
            }
            Input::Reading(progress) => {
                self.tell(json!({ "is": "reading", "progress": progress }));
                // From the start there is something to see.
                self.show_reading(progress.map_or(0.0, |p| p.clamp(0.02, 1.0) as f32));
            }
            // The thread that carries the engine takes care of these.
            Input::Target(_) | Input::File(..) | Input::AskCode | Input::CodeClosed | Input::Forget | Input::Stop => {}
        }
    }

    /// How much of the photo was read, on the screen of the camera in the game too.
    fn show_reading(&mut self, part: f32) {
        if self.mode == Mode::Off || self.reading == part || part > 0.0 && part < 1.0 && (part - self.reading).abs() < 0.02 {
            return;
        }
        self.reading = part;
        self.out.push(Effect::Set(vec![("UiRead", Arg::Float(part))]));
    }

    fn connected(&mut self, number: u64) {
        let back = self.guest.take().filter(|g| g.gone.is_some());
        // The same phone after a cut goes on where it was: its space is the
        // same as long as it does not say otherwise.
        let (track, space, model, wants_camera, wants_video, wants_touch, language) = match back {
            Some(g) => (g.track, g.space, g.model, g.wants_camera, g.wants_video, g.wants_touch, g.language),
            None => (Track::new(30.0), 0, String::new(), false, false, false, None),
        };
        self.guest = Some(Guest { number, model, wants_camera, wants_video, wants_touch, language, offset: None, guessed: i64::MAX, pose: None, track, space, shows_after: None, middle: None, gone: None });
        self.told = None;
        self.changed = self.params.keys().cloned().collect();
        self.values_at = 0.0;
        self.out.push(Effect::KeyFrame);
    }

    /// Something the phone asks for.
    fn command(&mut self, c: &Value, now: f64) {
        let real = |name: &str| c[name].as_f64().filter(|v| v.is_finite());
        match c["do"].as_str().unwrap_or_default() {
            "hello" => {
                let model: String = c["model"].as_str().unwrap_or("Android").chars().filter(|ch| !ch.is_control()).take(40).collect();
                self.out.push(Effect::Log(t!("Phone connected: {model}.", "Celular conectado: {model}.", "スマホが接続されました: {model}。")));
                if let Some(guest) = &mut self.guest {
                    guest.model = model;
                }
                let name = std::env::var("COMPUTERNAME").unwrap_or_default();
                self.tell(json!({ "is": "welcome", "app": env!("CARGO_PKG_VERSION"), "name": name }));
            }
            "clock" => {
                if let (Some(guest), Some(offset)) = (&mut self.guest, c["offset"].as_i64()) {
                    guest.offset = Some(offset);
                }
            }
            "delay" => {
                if let Some(guest) = &mut self.guest {
                    guest.shows_after = real("ms").map(|ms| (ms / 1000.0).clamp(0.0, 0.2));
                }
            }
            "camera" => {
                let on = c["on"].as_bool().unwrap_or(false);
                if let Some(guest) = &mut self.guest {
                    guest.wants_camera = on;
                    guest.wants_touch = c["touch"].as_bool().unwrap_or(false);
                    guest.language = c["spanish"].as_bool().map(i32::from);
                }
            }
            "video" => {
                if let Some(guest) = &mut self.guest {
                    guest.wants_video = c["on"].as_bool().unwrap_or(false);
                }
            }
            "key" => self.out.push(Effect::KeyFrame),
            "space" => {
                // ARCore started again: whatever was known of its space is lost.
                let id = c["id"].as_i64().unwrap_or(0);
                if let Some(guest) = self.guest.as_mut().filter(|g| g.space != id) {
                    let first = guest.space == 0;
                    guest.space = id;
                    guest.track.clear();
                    guest.pose = None;
                    guest.middle = None;
                    if !first || !matches!(self.anchor, Anchor::None) {
                        self.anchor = Anchor::None;
                        self.moved = math::ZERO;
                        // Whoever is moving it goes on: it only starts counting again.
                        if let Some(Calibration::Device { since, .. }) = &mut self.calibration {
                            *since = now;
                        } else {
                            self.drop_calibration();
                        }
                    }
                    self.as_last_time(now);
                }
            }
            "set" => {
                let Some((name, kind)) = c["name"].as_str().and_then(allowed) else { return };
                if let Some(value) = argument(kind, &c["value"]) {
                    self.out.push(Effect::Set(vec![(name, value)]));
                }
            }
            "shoot" => self.out.push(Effect::Set(vec![("Shoot", Arg::Bool(true))])),
            "focus" => {
                let (Some(x), Some(y)) = (real("x"), real("y")) else { return };
                let place = |v: f64| Arg::Float(v.clamp(0.0, 1.0) as f32);
                let mut list = vec![("AFX", place(x)), ("AFY", place(1.0 - y))];
                if let Some(follow) = c["follow"].as_bool() {
                    list.push(("Follow", Arg::Bool(follow)));
                }
                list.push(("Tap", Arg::Bool(true)));
                self.out.push(Effect::Set(list));
            }
            "move" => {
                let part = |name: &str| real(name).unwrap_or(0.0).clamp(-1.0, 1.0);
                let way = [part("x"), part("y"), part("z")];
                // If the phone stops talking, the camera does not fly away.
                self.stick = (length(way) > 0.01).then_some((way, now + 0.5));
            }
            "recenter" => {
                self.moved = math::ZERO;
                if self.known() != Known::Exact {
                    self.anchor = Anchor::None;
                    self.place_in_front(now);
                }
            }
            "calibrate" => self.calibrate(c["how"].as_str().unwrap_or_default(), now),
            "fetch" => {
                if let Some(number) = c["photo"].as_u64() {
                    self.out.push(Effect::Fetch(number as u32));
                }
            }
            "bye" => {
                if let Some(guest) = &mut self.guest {
                    guest.wants_camera = false;
                    guest.gone = Some(now - GONE);
                }
            }
            _ => {}
        }
    }

    fn param(&mut self, name: String, value: Arg, now: f64) {
        if name == "Phone" && value.as_bool() == Some(false) {
            // Someone took the camera back from the menu of the prop.
            let ours = match self.mode {
                Mode::On { since } => now - since < 0.3,
                Mode::Starting { .. } | Mode::Renewing { .. } | Mode::Off => true,
            };
            if !ours && self.flag("On") != Some(false) {
                if let Some(guest) = &mut self.guest {
                    guest.wants_camera = false;
                }
                self.mode = Mode::Off;
                self.give_back();
                self.tell(json!({ "is": "released" }));
            }
        }
        // The places come back as they were sent, many times a second.
        if name.starts_with("Ph") || self.params.get(&name) == Some(&value) {
            return;
        }
        let lent = name == "UiTouch" || name == "Lang";
        self.changed.insert(name.clone());
        self.params.insert(name, value);
        if lent && self.mode == Mode::Off {
            // Either it is as it was in the hand, or this is the avatar that was
            // left without it: the game keeps it with each one.
            self.give_back();
        }
    }

    fn whole(&self, name: &str) -> Option<i32> {
        match self.params.get(name) {
            Some(Arg::Int(v)) => Some(*v),
            _ => None,
        }
    }

    /// While the phone has the camera, the screen of the one in the game is the
    /// one of the phone. It is in its language, and it cannot be touched unless
    /// the phone says so: whoever films does not touch it, and what passes in
    /// front of it does. How each was is kept until it is seen to be so again.
    fn borrow_screen(&mut self) {
        let Some((touch, language)) = self.guest.as_ref().map(|g| (g.wants_touch, g.language)) else { return };
        let mut hand = self.store.hand;
        // The game may not have said it: it is on until someone turns it off.
        hand.touch = hand.touch.or(Some(self.flag("UiTouch").unwrap_or(true)));
        let mut list = vec![("UiTouch", Arg::Bool(touch))];
        // This one is as it was installed: without knowing it, it is left alone.
        hand.language = hand.language.or(self.whole("Lang"));
        if let (Some(language), Some(_)) = (language, hand.language) {
            list.push(("Lang", Arg::Int(language)));
        }
        if hand != self.store.hand {
            self.store.keep_hand(hand);
        }
        self.out.push(Effect::Set(list));
    }

    /// What has to be said for that screen to be as it was in the hand.
    fn as_in_the_hand(&mut self) -> Vec<(&'static str, Arg)> {
        let mut hand = self.store.hand;
        hand.touch = hand.touch.filter(|was| self.flag("UiTouch") != Some(*was));
        hand.language = hand.language.filter(|was| self.whole("Lang") != Some(*was));
        if hand != self.store.hand {
            self.store.keep_hand(hand);
        }
        let touch = hand.touch.map(|was| ("UiTouch", Arg::Bool(was)));
        touch.into_iter().chain(hand.language.map(|was| ("Lang", Arg::Int(was)))).collect()
    }

    fn give_back(&mut self) {
        let list = self.as_in_the_hand();
        if !list.is_empty() {
            self.out.push(Effect::Set(list));
        }
    }

    /// What the game has to be told when nobody will be moving the camera any more.
    pub fn leave(&mut self) -> Vec<(&'static str, Arg)> {
        if std::mem::replace(&mut self.mode, Mode::Off) == Mode::Off {
            return Vec::new();
        }
        let mut list = self.as_in_the_hand();
        list.push(("Phone", Arg::Bool(false)));
        list
    }

    /// The moment of a pose by this clock.
    fn moment(guest: &mut Guest, pose: &PhonePose, now: f64) -> f64 {
        let arrived = (now * 1.0e9) as i64;
        guest.guessed = guest.guessed.min(arrived - pose.time_ns as i64);
        let offset = guest.offset.unwrap_or(guest.guessed);
        // Never from the future, whatever its clock says.
        ((pose.time_ns as i64 + offset) as f64 * 1.0e-9).min(now)
    }

    fn pose(&mut self, mut pose: PhonePose, now: f64) {
        let Some(guest) = &mut self.guest else { return };
        let moment = Engine::moment(guest, &pose, now);
        if guest.pose.is_some_and(|(last, _)| moment < last - 0.5) {
            guest.track.clear();
        }
        let lens = pose.pose.turn.rotate(align::PHONE_LENS);
        match (pose.tracking, guest.middle) {
            // While it only knows how it turns, it turns in the hand.
            (Tracking::Turning, Some(middle)) => (pose.pose.at, pose.velocity) = (add(middle, lens), math::ZERO),
            _ => guest.middle = Some(sub(pose.pose.at, lens)),
        }
        if pose.tracking == Tracking::Full {
            guest.track.push(moment, pose.pose);
        }
        if pose.tracking == Tracking::Lost {
            return;
        }
        guest.pose = Some((moment, pose));
        if matches!(self.mode, Mode::On { .. }) && now - self.sent_at >= COMMAND_GAP {
            self.send_camera(now);
        }
    }

    /// How long from now the image is seen that is drawn with what is said now, and how
    /// far ahead it can be said where the phone will be.
    fn lead(&self) -> (f64, f64) {
        match (self.latency, self.guest.as_ref().and_then(|g| g.shows_after)) {
            (Some(drawn), Some(shown)) => (drawn + ENCODING + shown, FARTHEST_SEEN),
            _ => (AHEAD, FARTHEST_AHEAD),
        }
    }

    /// The phone when what is said now will be seen, in its own space.
    fn phone_now(&self, now: f64) -> Option<Pose> {
        let (moment, pose) = self.guest.as_ref()?.pose?;
        if now - moment > 0.5 {
            return None;
        }
        let (lead, farthest) = self.lead();
        let ahead = (now - moment + lead).clamp(0.0, farthest);
        let at = add(pose.pose.at, scale(pose.velocity, ahead.min(FARTHEST_PLACE)));
        Some(Pose::new(at, (pose.pose.turn * Quat::from_vector(scale(pose.turning, ahead))).normalized()))
    }

    /// Where the space of the phone is in the world.
    fn phone_space(&self, now: f64) -> Option<Placement> {
        match self.anchor {
            Anchor::None => None,
            Anchor::World { place, .. } => Some(place),
            Anchor::Room { .. } => Some(self.room.placement()? * Placement::rigid(Pose::new(self.moved, Quat::IDENTITY)) * self.in_room(now)?),
        }
    }

    /// Where the space of the phone is in the room, without what the stick traveled.
    fn in_room(&self, now: f64) -> Option<Placement> {
        let Anchor::Room { from, to, since, .. } = self.anchor else { return None };
        let part = ((now - since) / SLIDE).clamp(0.0, 1.0);
        Some(if part >= 1.0 { to } else { from.mix(to, part * part * (3.0 - 2.0 * part)) })
    }

    fn send_camera(&mut self, now: f64) {
        let (Some(phone), Some(space), Some((stage, _)), Some((strip, _))) = (self.phone_now(now), self.phone_space(now), self.stage, &self.strip) else { return };
        let left_handed = strip.flags & flag::LEFT_HANDED != 0;
        let camera = align::camera_for(space.place(phone), space.scale, stage.scale, left_handed);
        let place = align::place_for(&stage, camera, left_handed);
        // Too far for the parameters: the stage is frozen again, closer.
        if place.is_none_or(|p| align::reach(&p) > FAR) && now - self.renewed_at > 4.0 {
            self.renewed_at = now;
            self.mode = Mode::Renewing { since: now };
            self.stage = None;
            self.out.push(Effect::Set(vec![("Phone", Arg::Bool(false))]));
            return;
        }
        let Some(place) = place else { return };
        self.sent_at = now;
        self.commands.lock().unwrap_or_else(|e| e.into_inner()).push(Command { place, turn: phone.turn, sent: now });
        const NAMES: [&str; 6] = ["PhX", "PhY", "PhZ", "PhYaw", "PhPitch", "PhRoll"];
        self.out.push(Effect::Set(NAMES.into_iter().zip(place).map(|(name, v)| (name, Arg::Float(v))).collect()));
        if let Some(room) = self.in_room(now) {
            let phone = room.place(phone);
            let standing = self.floor.map_or(phone, |f| f * phone);
            self.out.push(Effect::Track(standing));
        }
    }

    /// A frame of the game.
    fn frame(&mut self, strip: Strip, arrival: f64, now: f64) {
        match self.mode {
            Mode::Off => return,
            // The last frames before turning it off still arrive.
            Mode::Renewing { .. } => return,
            Mode::Starting { since, .. } => {
                // One from before it was turned off: the stage is not frozen yet.
                if arrival < since {
                    return;
                }
                self.mode = Mode::On { since: now };
                self.stage = None;
                (self.sized, self.measured) = (false, false);
                self.out.push(Effect::KeyFrame);
            }
            Mode::On { .. } => {}
        }
        // It is there: the next report is not needed to know it.
        (self.report.window, self.report.minimized, self.report.strip, self.looked) = (true, false, true, true);
        if let Some(command) = self.commands.lock().unwrap_or_else(|e| e.into_inner()).find(&strip.place) {
            let late = (arrival - command.sent).clamp(0.0, 1.0);
            self.latency = Some(self.latency.map_or(late, |l| l + (late - l) * 0.05));
        }
        self.see_stage(&strip);
        if let Some(head) = strip.head {
            self.see_head(&strip, head, arrival);
        }
        let events = [
            (self.capture.is_some_and(|c| c != strip.capture), "shot"),
            (strip.flags & flag::FOCUS_LOCKED != 0 && !self.locked, "focus"),
        ];
        (self.capture, self.locked) = (Some(strip.capture), strip.flags & flag::FOCUS_LOCKED != 0);
        self.strip = Some((strip, arrival));
        for (happened, kind) in events {
            if happened {
                self.tell(json!({ "is": "buzz", "kind": kind }));
            }
        }
        if matches!(self.anchor, Anchor::None) {
            self.place_in_front(now);
        }
    }

    /// The stage does not move while phone mode lasts: what changes from one
    /// frame to the next is the error of measuring it.
    fn see_stage(&mut self, strip: &Strip) {
        let seen = align::stage_of(strip);
        let Some((stage, weight)) = &mut self.stage else {
            self.stage = Some((seen, 1.0));
            return;
        };
        let off = length(sub(seen.pose.at, stage.pose.at)) / seen.scale;
        let resized = (seen.scale / stage.scale - 1.0).abs() > 0.001;
        if off > 0.05 || seen.pose.turn.angle_to(stage.pose.turn) > 0.03 || resized {
            self.moved_stage += 1;
            if self.moved_stage >= 3 || resized {
                self.moved_stage = 0;
                self.stage = Some((seen, 1.0));
            }
            return;
        }
        self.moved_stage = 0;
        *weight = (*weight + 1.0).min(150.0);
        *stage = stage.mix(seen, 1.0 / *weight);
    }

    fn see_head(&mut self, strip: &Strip, head: Pose, arrival: f64) {
        let Some((stage, _)) = self.stage else { return };
        // The stage was just frozen where the avatar stands: at its feet.
        let up = head.at[1] - stage.pose.at[1];
        if !std::mem::replace(&mut self.sized, true) && up > 0.02 {
            self.size = up / USUAL_EYES;
        }
        // The headset may be seen some frames later.
        if let (false, true, Some((_, eyes))) = (self.measured, self.has_headset(), self.eyes.last()) {
            self.measured = true;
            let standing = self.floor.map_or(eyes, |f| f * eyes);
            self.room.measure_size(up, standing.at[1], strip.scale);
        }
        if self.has_headset() {
            self.room.observe(strip.utc_ms as f64 / 1000.0, arrival, head, strip.scale, &self.eyes);
            // It appeared while the phone was loose in the world.
            if matches!(self.anchor, Anchor::World { .. }) {
                self.anchor = Anchor::None;
            }
        } else if let Anchor::World { place, followed } = &mut self.anchor {
            // The avatar walks and the phone goes along; looking around is not walking.
            let off = sub(head.at, *followed);
            let (far, margin) = (length(off), 0.25 * self.size);
            if far > margin {
                let step = scale(off, 1.0 - margin / far);
                *followed = add(*followed, step);
                place.pose.at = add(place.pose.at, step);
            }
        } else {
            // The game goes on without the headset, on the desktop.
            self.anchor = Anchor::None;
        }
    }

    /// In the space of the last time, the phone is where it was then. It takes a
    /// headset: that place is measured from where SteamVR measures.
    fn as_last_time(&mut self, now: f64) {
        let space = self.guest.as_ref().map_or(0, |g| g.space);
        if space == 0 || matches!(self.anchor, Anchor::Room { .. }) || !self.has_headset() {
            return;
        }
        if let Some(kept) = self.store.space.filter(|kept| kept.space == space) {
            let to = kept.placement();
            self.anchor = Anchor::Room { from: to, to, since: now, exact: true };
            self.moved = math::ZERO;
        }
    }

    /// Without a calibration: the phone is taken to be in front of the eyes,
    /// looking where they look.
    fn place_in_front(&mut self, now: f64) {
        self.as_last_time(now);
        if matches!(self.anchor, Anchor::Room { .. }) {
            return;
        }
        let Some(phone) = self.guest.as_ref().and_then(|g| g.pose).map(|(_, p)| p.pose) else { return };
        let put = |eyes: Pose, size: f64| {
            let turn = Quat::yaw(heading(eyes.turn));
            let at = add(eyes.at, turn.rotate(scale(IN_FRONT, size)));
            let turn = Quat::yaw(heading(eyes.turn) - heading(phone.turn));
            Placement::new(size, sub(at, turn.rotate(scale(phone.at, size))), turn)
        };
        if self.has_headset() {
            if let Some((_, eyes)) = self.eyes.last() {
                let place = put(eyes, 1.0);
                self.anchor = Anchor::Room { from: place, to: place, since: now, exact: false };
            }
        } else if let Some(head) = self.strip.as_ref().and_then(|(s, _)| s.head) {
            self.anchor = Anchor::World { place: put(head, self.size), followed: head.at };
        }
        self.moved = math::ZERO;
    }

    /// The camera goes to its new place without a jump.
    fn settle(&mut self, to: Placement, now: f64) {
        let from = self.in_room(now).unwrap_or(to);
        // From far away there is no point in crossing the room.
        let near = length(sub(from.pose.at, to.pose.at)) < 3.0;
        self.anchor = Anchor::Room { from: if near { from } else { to }, to, since: now, exact: true };
        self.moved = math::ZERO;
        self.old = false;
        // The next time it comes with the same space there is no need to do this again.
        let space = self.guest.as_ref().map_or(0, |g| g.space);
        self.store.place((space != 0 && to.pose.is_finite()).then(|| SpacePlace::new(space, to)));
    }

    /// Whether the headset measures from somewhere else since this reading: when
    /// the user centers the view, everything jumps at once and in the same way.
    /// Says how. It takes the headset and something else, the controller it was
    /// done with, to be sure: a mistake would leave the phone out of its place.
    /// What was not heard for a moment is not looked at: it had time to move.
    fn centered(&self, now: f64, list: &[DevicePose]) -> Option<Pose> {
        // Where it was, where it would be if it had gone on like that, and for
        // how long it had not been heard.
        let track = |device: &DevicePose| {
            let track = &self.devices.get(&device.index)?.track;
            let (then, quiet) = track.before(now - TOGETHER)?;
            let was = track.at(then)?;
            let expected = track.at(then - 0.02).map_or(was, |before| before.mix(was, 1.0 + (now - then) / 0.02));
            (now - track.last()?.0 < AT_ONCE && quiet < UNHEARD).then_some((was, expected, quiet))
        };
        let headset = list.iter().find(|d| d.class == DeviceClass::Headset)?;
        let ((was, from, quiet), to) = (track(headset)?, headset.pose);
        let near = |from: Pose| length(sub(to.at, from.at)) < LEAP.0 + UNSEEN.0 * quiet && from.turn.angle_to(to.turn) < LEAP.1 + UNSEEN.1 * quiet;
        if near(was) || near(from) {
            return None;
        }
        // Which way is down stays the same.
        let (angle, tilt) = (to.turn * from.turn.inverse()).heading();
        if tilt > ALIKE.1 {
            return None;
        }
        let turn = Quat::yaw(angle);
        let by = Pose::new(sub(to.at, turn.rotate(from.at)), turn);
        let jump = |device: &DevicePose| track(device).map(|(_, expected, _)| (expected, device.pose));
        let same = |(from, to): (Pose, Pose)| length(sub(by.apply(from.at), to.at)) < ALIKE.0 && (by.turn * from.turn).angle_to(to.turn) < ALIKE.1;
        let mut others = list.iter().filter(|d| d.class != DeviceClass::Headset).filter_map(jump).peekable();
        (others.peek().is_some() && others.all(same)).then_some(by)
    }

    /// The phone did not move: what is known of its place goes along.
    fn go_along(&mut self, by: Pose, now: f64) {
        let by = Placement::rigid(by);
        if let Anchor::Room { from, to, .. } = &mut self.anchor {
            (*from, *to) = (by * *from, by * *to);
        }
        self.moved = by.pose.turn.rotate(self.moved);
        self.store.shift(by);
        // Where things were before is measured from the other place.
        self.eyes.clear();
        self.devices.clear();
        if let Some(Calibration::Device { since, .. }) = &mut self.calibration {
            *since = now;
        }
        self.out.push(Effect::Log(t!(
            "The headset was centered again, and the phone goes along.",
            "Se recentró el visor y el celular lo acompaña.",
            "ヘッドセットの位置がリセットされたので、スマホの位置も合わせました。"
        )));
    }

    fn drop_calibration(&mut self) {
        if let Some(Calibration::Code { .. }) = self.calibration.take() {
            self.out.push(Effect::ShowMark(false));
        }
    }

    fn calibrate(&mut self, how: &str, now: f64) {
        if let Some(Calibration::Device { since, .. }) = self.calibration {
            self.keep_attempt("cancelled", since, now);
        }
        self.drop_calibration();
        self.calibration = match how {
            "device" => Some(Calibration::Device { since: now, tried: now }),
            "code" | "learn" => {
                // The phone in its place tells where the code is, or the code
                // in its place tells where the phone is.
                let learning = how == "learn";
                if if learning { self.known() != Known::Exact } else { self.store.code.is_none() } {
                    self.tell(json!({ "is": "calibration", "how": how, "state": "failed", "why": "unknown_code" }));
                    None
                } else {
                    self.out.push(Effect::ShowMark(true));
                    // Its shape comes when it is on the monitor.
                    Some(Calibration::Code { since: now, tried: now, views: Vec::new(), shape: None, learning })
                }
            }
            "forget" => {
                self.anchor = Anchor::None;
                self.store.place(None);
                None
            }
            _ => None,
        };
    }

    fn end_calibration(&mut self, event: Value) {
        self.drop_calibration();
        self.tell(event);
    }

    /// Everything there was to calibrate with, so that when it does not work it can be known why.
    fn keep_attempt(&mut self, verdict: &str, since: f64, now: f64) {
        use std::fmt::Write;
        let Some(guest) = &self.guest else { return };
        let (from, to) = ((since + 0.3).max(now - 12.0), now - 0.25);
        let mut text = format!("{verdict} after {:.1} s\nphone {} space {}\n", now - since, guest.model, guest.space);
        let turned = |track: &Track| calibrate::covered(track, from, to).map(|v| v.to_degrees().round());
        let _ = writeln!(text, "phone turned {:?}", turned(&guest.track));
        for (index, device) in &self.devices {
            let (jumps, seen) = (calibrate::jumps(&device.track, from, to).len(), calibrate::seen_for(&device.track, from, to));
            let _ = write!(text, "device {index} {} turned {:?}, {jumps} jumps, seen {seen:.1} s: ", device.class.name(), turned(&device.track));
            let _ = match calibrate::fit(&guest.track, &device.track, from, to) {
                Some(f) => writeln!(text, "{:.1} mm, {:.2} degrees, clock {:.3} s, size {:.3}", f.place_error * 1e3, f.turn_error.to_degrees(), f.clock, f.room.scale),
                None => writeln!(text, "it does not match"),
            };
        }
        text.push_str("# who time x y z qx qy qz qw\n");
        for (who, track) in std::iter::once(("phone".to_owned(), &guest.track)).chain(self.devices.iter().map(|(i, d)| (i.to_string(), &d.track))) {
            for (time, pose) in track.since(from - 0.5) {
                let ([x, y, z], [a, b, c, d]) = (pose.at, [pose.turn.x, pose.turn.y, pose.turn.z, pose.turn.w]);
                let _ = writeln!(text, "{who} {:.4} {x:.5} {y:.5} {z:.5} {a:.6} {b:.6} {c:.6} {d:.6}", time - from);
            }
        }
        self.out.push(Effect::Attempt(text));
    }

    /// Looks at how the calibration is going, a few times a second.
    fn tick_calibration(&mut self, now: f64) {
        match &mut self.calibration {
            None => {}
            Some(Calibration::Device { since, tried }) => {
                let since = *since;
                if now - *tried < 0.25 {
                    return;
                }
                *tried = now;
                self.try_device(since, now);
            }
            Some(Calibration::Code { since, tried, .. }) => {
                let since = *since;
                if now - *tried < 0.25 {
                    return;
                }
                *tried = now;
                self.try_code(since, now);
            }
        }
    }

    fn try_device(&mut self, since: f64, now: f64) {
        let Some(guest) = &self.guest else { return };
        // What is moved at the start and at the end is not always held together.
        let (from, to) = ((since + 0.3).max(now - 12.0), now - 0.25);
        let turned = calibrate::second_axis(&guest.track, from, to);
        let progress = ((to - from) / calibrate::ENOUGH_TIME).min(turned / calibrate::ENOUGH_TURN).clamp(0.0, 1.0);
        let mut event = json!({ "is": "calibration", "how": "device", "state": "moving", "progress": progress });
        // Those that move, whatever they are.
        let moving: Vec<&Device> = self.devices.values().filter(|d| calibrate::second_axis(&d.track, from, to) > 0.5 * calibrate::ENOUGH_TURN.min(turned)).collect();
        if moving.is_empty() && now - since > 3.0 {
            event["hint"] = json!("no_device");
        } else {
            let axes = calibrate::covered(&guest.track, from, to);
            let least = (0..3).min_by(|&a, &b| axes[a].total_cmp(&axes[b])).unwrap_or(0);
            event["hint"] = json!(["tilt", "turn", "roll"][least]);
        }
        if progress >= 1.0 {
            // If the hand slipped a moment ago, the last seconds may be good by themselves.
            let late = (to - calibrate::ENOUGH_TIME - 0.5).max(from);
            let late = (late > from + 1.0 && calibrate::second_axis(&guest.track, late, to) >= calibrate::ENOUGH_TURN).then_some(late);
            let best = std::iter::once(from).chain(late).find_map(|from| {
                moving
                    .iter()
                    .filter_map(|d| calibrate::fit(&guest.track, &d.track, from, to).map(|f| (d, f)))
                    .min_by(|a, b| a.1.error().total_cmp(&b.1.error()))
                    .filter(|(d, f)| f.acceptable() || now - since > PATIENCE && f.usable() && calibrate::seen_for(&d.track, from, to) >= LEAST_SEEN)
                    .map(|(d, f)| (d.class, f))
            });
            if let Some((class, fit)) = best {
                self.keep_attempt("done", since, now);
                let Some(guest) = &self.guest else { return };
                let (mm, degrees) = (fit.place_error * 1000.0, fit.turn_error.to_degrees());
                let space = guest.space;
                self.settle(fit.room, now);
                self.out.push(Effect::Log(t!(
                    "Phone calibrated: {mm:.1} mm and {degrees:.1} degrees of error.",
                    "Celular calibrado: {mm:.1} mm y {degrees:.1} grados de error.",
                    "スマホのキャリブレーションが完了しました（誤差 {mm:.1} mm、{degrees:.1}°）。"
                )));
                self.end_calibration(json!({
                    "is": "calibration", "how": "device", "state": "done", "error_mm": mm, "error_deg": degrees, "device": class.name(),
                    // Whether where the code is came along with it.
                    "code": self.store.code.is_some_and(|c| c.is_seen_in(space)),
                }));
                return;
            }
            // They move, but not together.
            event["hint"] = json!("hold_together");
        }
        if now - since > LONGEST_CALIBRATION {
            let why = event["hint"].take();
            self.keep_attempt("failed", since, now);
            self.end_calibration(json!({ "is": "calibration", "how": "device", "state": "failed", "why": why }));
            return;
        }
        self.tell(event);
    }

    fn code_seen(&mut self, seen: CodeSeen) {
        let Some(Calibration::Code { views, .. }) = &mut self.calibration else { return };
        // From the same place it says nothing new.
        let new = views.iter().all(|v| length(sub(v.camera.at, seen.camera.at)) > 0.015 || v.camera.turn.angle_to(seen.camera.turn) > 0.06);
        if new && views.len() < MOST_VIEWS {
            views.push(seen);
        }
    }

    fn try_code(&mut self, since: f64, now: f64) {
        let Some(Calibration::Code { views, shape, learning, .. }) = &self.calibration else { return };
        let learning = *learning;
        let how = if learning { "learn" } else { "code" };
        let mut progress = 0.0;
        if let (Some(shape), Some(last)) = (shape, views.last()) {
            // About where the code is, to know from how many sides it was seen.
            let middle = last.camera.apply([0.0, 0.0, 0.45]);
            let spread = calibrate::spread_of(views, middle);
            progress = (views.len() as f64 / LEAST_VIEWS as f64).min(spread / calibrate::ENOUGH_SPREAD).min(1.0);
            if progress >= 1.0 {
                if let Some(fit) = calibrate::solve_code(views, shape).filter(CodeFit::acceptable) {
                    self.use_code(fit, learning, now);
                    return;
                }
                progress = 0.95;
                // They are full and it does not work: the oldest half goes.
                if views.len() == MOST_VIEWS {
                    if let Some(Calibration::Code { views, .. }) = &mut self.calibration {
                        views.drain(..MOST_VIEWS / 2);
                    }
                }
            }
        }
        if now - since > LONGEST_CALIBRATION {
            self.end_calibration(json!({ "is": "calibration", "how": how, "state": "failed", "why": "not_seen" }));
            return;
        }
        self.tell(json!({ "is": "calibration", "how": how, "state": "moving", "progress": progress }));
    }

    fn use_code(&mut self, fit: CodeFit, learning: bool, now: f64) {
        let space = self.guest.as_ref().map_or(0, |g| g.space);
        if learning {
            let Some(room) = self.in_room(now) else { return };
            self.store.learn(Some(CodePlace::new(space, fit.pose, fit.size, room)));
            self.end_calibration(json!({ "is": "calibration", "how": "learn", "state": "done" }));
            return;
        }
        let known = self.store.code;
        let room = known.and_then(|c| calibrate::room_from_code(&CodeFit { pose: c.pose(), size: c.size, ..fit }, &fit));
        // If it says what was known, that stays: a controller is finer than a
        // code. And whoever asked has to know, because then what moved is the
        // headset, and the place of the code with it.
        let had = self.in_room(now).filter(|_| self.known() == Known::Exact);
        let same = had.zip(room).is_some_and(|(had, room)| {
            length(sub(had.apply(fit.middle()), room.apply(fit.middle()))) < SAME.0 && had.pose.turn.angle_to(room.pose.turn) < SAME.1
        });
        // In a room where the phone saw it before, what moved is the monitor.
        let moved = had.is_some() && !same && known.is_some_and(|c| c.is_seen_in(space));
        match room.filter(|_| !moved) {
            Some(room) => {
                let room = had.filter(|_| same).unwrap_or(room);
                self.store.learn(Some(CodePlace::new(space, fit.pose, fit.size, room)));
                self.settle(room, now);
                if !same {
                    self.out.push(Effect::Log(t!(
                        "Phone placed with the code on the monitor.",
                        "Celular ubicado con el código del monitor.",
                        "モニターのコードでスマホの位置を合わせました。"
                    )));
                }
                self.end_calibration(json!({ "is": "calibration", "how": "code", "state": "done", "same": same }));
            }
            None => {
                self.store.learn(None);
                self.end_calibration(json!({ "is": "calibration", "how": "code", "state": "failed", "why": "moved_code" }));
            }
        }
    }

    /// What SteamVR says of its devices at this moment.
    pub fn devices(&mut self, now: f64, list: &[DevicePose], floor: Option<Pose>) {
        self.floor = floor.or(self.floor);
        if let Some(by) = self.centered(now, list) {
            self.go_along(by, now);
        }
        for device in list {
            if device.class == DeviceClass::Headset {
                self.eyes.push(now, device.pose * Pose::new(device.eyes, Quat::IDENTITY));
            }
            let entry = self.devices.entry(device.index).or_insert_with(|| Device { class: device.class, track: Track::new(20.0) });
            entry.class = device.class;
            entry.track.push(now, device.pose);
        }
    }

    /// What happens with time.
    pub fn tick(&mut self, now: f64) {
        let passed = (now - self.ticked_at).clamp(0.0, 0.05);
        self.ticked_at = now;
        if self.guest.as_ref().is_some_and(|g| g.gone.is_some_and(|at| now - at >= GONE)) {
            self.guest = None;
            // Without a phone nobody watches the headset.
            self.old = self.store.space.is_some();
            self.out.push(Effect::Log(t!("Phone disconnected.", "Celular desconectado.", "スマホが切断されました。")));
            self.drop_calibration();
            self.anchor = Anchor::None;
            self.devices.clear();
        }
        // The headset may appear after the phone.
        self.as_last_time(now);
        self.drive(now);
        self.travel(now, passed);
        self.tick_calibration(now);
        self.report_to_phone(now);
    }

    /// Turns phone mode on and off.
    fn drive(&mut self, now: f64) {
        let wanted = self.guest.as_ref().is_some_and(|g| g.wants_camera) && self.flag("On") != Some(false);
        let start = |out: &mut Vec<Effect>| {
            out.push(Effect::Set(vec![("Phone", Arg::Bool(true))]));
            Mode::Starting { since: now, asked: now }
        };
        match self.mode {
            Mode::Off => {
                if wanted {
                    self.commands.lock().unwrap_or_else(|e| e.into_inner()).clear();
                    self.mode = start(&mut self.out);
                    self.reading = 0.0;
                    self.borrow_screen();
                }
            }
            _ if !wanted => {
                self.stage = None;
                self.strip = None;
                self.latency = None;
                let list = self.leave();
                self.out.push(Effect::Set(list));
            }
            Mode::Starting { since, asked } => {
                // The prop may show up at any moment: another avatar, another place.
                if now - asked > 0.7 {
                    self.out.push(Effect::Set(vec![("Phone", Arg::Bool(true))]));
                    self.mode = Mode::Starting { since, asked: now };
                }
            }
            Mode::Renewing { since } => {
                if now - since > 0.35 {
                    self.mode = start(&mut self.out);
                }
            }
            Mode::On { .. } => {
                // Nothing is seen any more: it is started again when it comes back.
                if self.strip.as_ref().is_some_and(|(_, at)| now - at > 2.5) {
                    self.mode = start(&mut self.out);
                }
            }
        }
        let on = self.mode != Mode::Off;
        let read = Wanted { strip: on, video: on && self.guest.as_ref().is_some_and(|g| g.wants_video && g.gone.is_none()) };
        if read != self.read {
            self.looked &= self.read.strip;
            self.read = read;
            self.out.push(Effect::Read(read));
        }
    }

    /// The stick of the phone.
    fn travel(&mut self, now: f64, passed: f64) {
        let Some((way, until)) = self.stick else { return };
        if now > until {
            self.stick = None;
            return;
        }
        let Some(phone) = self.phone_now(now) else { return };
        let step = |space: Quat| scale(Quat::yaw(heading(space * phone.turn)).rotate(way), STICK_SPEED * passed);
        match &mut self.anchor {
            Anchor::None => {}
            Anchor::World { place, .. } => place.pose.at = add(place.pose.at, scale(step(place.pose.turn), place.scale)),
            Anchor::Room { to, .. } => self.moved = add(self.moved, step(to.pose.turn)),
        }
    }

    fn report_to_phone(&mut self, now: f64) {
        if self.guest.as_ref().is_none_or(|g| g.gone.is_some()) {
            return;
        }
        let game = match &self.report {
            _ if !self.read.strip || !self.looked => "unknown",
            r if !r.window => "closed",
            r if r.minimized => "minimized",
            r if !r.strip => "hidden",
            _ => "ok",
        };
        let mode = match self.mode {
            Mode::Off => "off",
            Mode::Starting { .. } | Mode::Renewing { .. } => "starting",
            Mode::On { .. } => "on",
        };
        // Phone mode was asked for and the game never said it has it.
        let old = matches!(self.mode, Mode::Starting { since, .. } if now - since > 4.0) && game == "hidden";
        let status = json!({
            "is": "status",
            "game": game,
            "camera": self.flag("On"),
            "mode": mode,
            "silent": old,
            "headset": self.has_headset(),
            "place": self.known().name(),
            "again": self.old && self.known() == Known::Exact,
            "code": self.store.code.is_some(),
            "video": self.report.video,
            "problem": self.report.error,
        });
        if self.told.as_ref() != Some(&status) {
            self.told = Some(status.clone());
            self.tell(status);
        }
        if !self.changed.is_empty() && now - self.values_at >= 0.05 {
            self.values_at = now;
            let mut values = serde_json::Map::new();
            for name in std::mem::take(&mut self.changed) {
                if allowed(&name).is_some() || name == "Left" || name == "TimerLeft" {
                    if let Some(value) = self.params.get(&name) {
                        values.insert(name, to_json(value));
                    }
                }
            }
            if !values.is_empty() {
                self.tell(json!({ "is": "values", "values": values }));
            }
        }
        if now - self.live_at >= 0.1 {
            if let Some((s, _)) = self.strip.as_ref().filter(|(_, at)| now - at < 1.0) {
                self.live_at = now;
                let has = |bit: u16| s.flags & bit != 0;
                let live = json!({
                    "is": "live",
                    "shutter": s.shutter, "aperture": s.aperture, "iso": s.iso,
                    "focal": s.focal_mm, "focus": s.focus_m, "meter": s.meter_ev, "bias": s.compensation_ev,
                    "mode": s.exposure_mode, "af": s.focus_mode, "auto_iso": has(flag::AUTO_ISO),
                    "locked": has(flag::FOCUS_LOCKED), "selfie": has(flag::SELFIE),
                    "exposing": has(flag::EXPOSING), "holding": has(flag::HOLDING), "review": has(flag::REVIEW),
                    "following": has(flag::FOLLOWING), "in_sight": has(flag::IN_SIGHT),
                    "fx": s.followed[0], "fy": 1.0 - s.followed[1],
                    "page": s.page, "capture": s.capture,
                    "latency": self.latency.map(|l| (l * 1000.0).round()), "fps": self.report.fps,
                });
                self.tell(live);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::calibrate::tests::{Dice, look_at, wave};
    use super::super::strip::Area;
    use super::*;

    /// A user in VRChat with a headset, a controller and a phone, and the game
    /// that draws. The engine only sees what it would see.
    struct Play {
        engine: Engine,
        now: f64,
        /// The room in the world.
        world: Placement,
        /// The space of the phone in the room. The engine has to find it out.
        space: Placement,
        /// From the room to what the headset says of it: it changes when the user
        /// centers the view. The controller may show it a little later, or before.
        center: Pose,
        hand_center: Option<Pose>,
        /// What the phone does, in the room.
        phone: Box<dyn Fn(f64) -> Pose>,
        controller: Box<dyn Fn(f64) -> Pose>,
        headset: bool,
        /// What the game has: its parameters and the stage, if it is frozen.
        on: bool,
        touch: bool,
        language: i32,
        reading: Vec<f32>,
        /// The avatar does not have the camera: what it is told is lost.
        bare: bool,
        params: [f32; 6],
        stage: Option<Placement>,
        left_handed: bool,
        tracking: Tracking,
        avatar: f64,
        /// Orders on their way to the game, and frames on their way back.
        orders: Vec<(f64, Vec<(&'static str, Arg)>)>,
        frames: Vec<(f64, f64, Strip)>,
        next_frame: f64,
        next_pose: f64,
        told: Vec<Value>,
        tracked: Option<Pose>,
        read: Wanted,
        code_shown: bool,
        dice: Dice,
        /// Greatest error of the camera, in meters and degrees, since it was last cleared.
        worst: (f64, f64),
        measured: u32,
        renewals: u32,
    }

    /// The clock of the phone started some other time.
    const OFFSET: f64 = 5_000.25;

    impl Play {
        fn new() -> Play {
            Play::with(Store::open(None))
        }

        fn with(store: Store) -> Play {
            let mut engine = Engine::new(store, Arc::default());
            engine.handle(Input::Connected(1, "127.0.0.1:5".parse().unwrap()), 10.0);
            let mut play = Play {
                engine,
                now: 10.0,
                world: Placement::new(0.8, [40.0, 3.0, -12.0], Quat::yaw(2.0)),
                space: Placement::new(1.0, [0.7, 1.1, -0.4], Quat::yaw(-1.2)),
                center: Pose::IDENTITY,
                hand_center: None,
                phone: Box::new(|t| Pose::new([0.1 * (t * 1.1).sin(), 1.35, 0.4 + 0.05 * (t * 0.7).cos()], Quat::from_unity_angles(25.0 * (t * 0.8).sin(), 8.0 * t.cos(), 5.0 * (t * 1.3).sin()))),
                controller: Box::new(|t| Pose::new([-0.3, 1.0, 0.2 + 0.05 * t.sin()], Quat::from_unity_angles(20.0 * t.sin(), 30.0, 0.0))),
                headset: true,
                on: false,
                touch: true,
                language: 0,
                reading: Vec::new(),
                bare: false,
                params: [0.0, 0.0, 0.0, 0.5, 0.5, 0.5],
                stage: None,
                left_handed: false,
                tracking: Tracking::Full,
                avatar: 1.1,
                orders: Vec::new(),
                frames: Vec::new(),
                next_frame: 10.0,
                next_pose: 10.0,
                told: Vec::new(),
                tracked: None,
                read: Wanted::default(),
                code_shown: false,
                dice: Dice(0xABCD_EF01_2345_6789),
                worst: (0.0, 0.0),
                measured: 0,
                renewals: 0,
            };
            play.say(json!({ "do": "hello", "model": "Test" }));
            play.say(json!({ "do": "clock", "offset": (OFFSET * 1.0e9) as i64 }));
            play.say(json!({ "do": "space", "id": 1 }));
            play
        }

        fn say(&mut self, command: Value) {
            self.engine.handle(Input::Phone(1, FromPhone::Text(command.to_string())), self.now);
        }

        fn speak(&mut self, language: i32) {
            self.language = language;
            self.engine.handle(Input::Param("Lang".into(), Arg::Int(language)), self.now);
        }

        /// Something changes in the game by itself, or from its menu.
        fn param(&mut self, name: &str, value: bool) {
            match name {
                "UiTouch" => self.touch = value,
                "Phone" => (self.on, self.stage) = (value, None),
                _ => {}
            }
            self.engine.handle(Input::Param(name.into(), Arg::Bool(value)), self.now);
        }

        fn eyes(t: f64) -> Pose {
            Pose::new([0.06 * (t * 1.3).sin(), 1.6, 0.05 * t.cos()], Quat::from_unity_angles(30.0 * (t * 1.5).sin(), 10.0 * (t * 1.9).cos(), 0.0))
        }

        /// Where the camera should be: where the phone is.
        fn truth(&self, t: f64) -> Pose {
            align::camera_for(self.world.place(self.center * (self.phone)(t)), self.world.scale, self.avatar, self.left_handed)
        }

        /// Where the game puts it.
        fn drawn(&self) -> Option<Pose> {
            let stage = self.stage?;
            let p = self.params.map(|v| v as f64);
            let d = |v: f64| (v - 0.5) * 360.0;
            let prop = stage.place(Pose::new(scale([p[0], p[1], p[2]], align::RANGE), Quat::from_unity_angles(d(p[3]), d(p[4]), d(p[5]))));
            let turn = if self.left_handed { prop.turn * Quat::HALF_ROLL } else { prop.turn };
            Some(Pose::new(add(prop.at, prop.turn.rotate(scale(align::LENS, stage.scale))), turn))
        }

        fn effects(&mut self) {
            for effect in std::mem::take(&mut self.engine.out) {
                match effect {
                    Effect::Set(list) => self.orders.push((self.now + 0.001, list)),
                    Effect::Tell(event) => self.told.push(event),
                    Effect::Read(read) => self.read = read,
                    Effect::Track(pose) => self.tracked = Some(pose),
                    Effect::ShowMark(shown) => self.code_shown = shown,
                    _ => {}
                }
            }
        }

        fn draw(&mut self) {
            let t = self.now;
            let (arrived, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.orders).into_iter().partition(|(at, _)| *at <= t);
            self.orders = waiting;
            if self.bare {
                return;
            }
            for (name, value) in arrived.into_iter().flat_map(|(_, list)| list) {
                let place = ["PhX", "PhY", "PhZ", "PhYaw", "PhPitch", "PhRoll"].iter().position(|n| *n == name);
                match (place, &value) {
                    (Some(i), Arg::Float(v)) => self.params[i] = *v,
                    (None, Arg::Bool(v)) if name == "UiTouch" && *v != self.touch => self.param(name, *v),
                    (None, Arg::Int(v)) if name == "Lang" => self.speak(*v),
                    (None, Arg::Float(v)) if name == "UiRead" => self.reading.push(*v),
                    (None, Arg::Bool(v)) if name == "Phone" && *v != self.on => {
                        self.on = *v;
                        if self.on {
                            self.renewals += 1;
                        }
                        // It freezes where the avatar stands: under the head.
                        let eyes = self.world.place(self.center * Play::eyes(t));
                        let feet = [eyes.at[0], self.world.pose.at[1], eyes.at[2]];
                        self.stage = self.on.then(|| Placement::new(self.avatar, feet, Quat::yaw(eyes.turn.heading().0)));
                        self.engine.handle(Input::Param("Phone".into(), value.clone()), t);
                    }
                    _ => {}
                }
            }
            if let Some(stage) = &mut self.stage {
                // It is part of the avatar: frozen in its place, not in its size.
                stage.scale = self.avatar;
            }
            if let (Some(camera), true) = (self.drawn(), self.on) {
                // The headset pose the game uses is a little ahead of what it is drawn at.
                let strip = Strip {
                    flags: if self.left_handed { flag::LEFT_HANDED } else { 0 },
                    exposure_mode: 0,
                    focus_mode: 0,
                    utc_ms: ((1.7e9 + t) * 1000.0) as u64,
                    capture: 3,
                    head: Some(self.world.place(self.center * Play::eyes(t))),
                    camera,
                    scale: self.avatar,
                    place: {
                        let [x, y, z, yaw, pitch, roll] = self.params;
                        [align::rounded(x), align::rounded(y), align::rounded(z), yaw, pitch, roll]
                    },
                    image: Area { x: 96, y: 24, width: 1044, height: 696 },
                    focal_mm: 50.0,
                    focus_m: 1.0,
                    shutter: 0,
                    aperture: 0,
                    iso: 0,
                    page: 0,
                    meter_ev: 0.0,
                    compensation_ev: 0.0,
                    followed: [0.0; 2],
                };
                let late = 0.03 + 0.002 * self.dice.next().abs();
                self.frames.push((t + late, t + late, strip));
                let truth = self.truth(t);
                let off = (length(sub(camera.at, truth.at)) / self.world.scale, camera.turn.angle_to(truth.turn).to_degrees());
                self.worst = (self.worst.0.max(off.0), self.worst.1.max(off.1));
                self.measured += 1;
            }
        }

        fn run(&mut self, seconds: f64) {
            let end = self.now + seconds;
            while self.now < end {
                let t = self.now;
                let mut devices = vec![DevicePose { index: 3, class: DeviceClass::Controller, pose: self.hand_center.unwrap_or(self.center) * (self.controller)(t), eyes: [0.0; 3] }];
                if self.headset {
                    devices.push(DevicePose { index: 0, class: DeviceClass::Headset, pose: self.center * Play::eyes(t), eyes: [0.0; 3] });
                    self.engine.devices(t, &devices, Some(Pose::IDENTITY));
                }
                if t >= self.next_pose {
                    self.next_pose += 1.0 / 120.0;
                    // Measured some milliseconds ago; with the errors of ARCore.
                    let taken = t - 0.006;
                    let at = |t: f64| self.space.locate((self.phone)(t));
                    let (pose, before) = (at(taken), at(taken - 0.004));
                    let shake = self.dice.vector(0.0003);
                    let seen = PhonePose {
                        time_ns: ((taken - OFFSET) * 1.0e9) as u64,
                        tracking: self.tracking,
                        // Without the place, the app says always the same one.
                        pose: Pose::new(if self.tracking == Tracking::Full { add(pose.at, shake) } else { [0.0; 3] }, pose.turn),
                        velocity: if self.tracking == Tracking::Full { scale(sub(pose.at, before.at), 250.0) } else { [0.0; 3] },
                        turning: scale((before.turn.inverse() * pose.turn).vector(), 250.0),
                    };
                    self.engine.handle(Input::Phone(1, FromPhone::Pose(seen)), t);
                }
                if t >= self.next_frame {
                    self.next_frame += 1.0 / 80.0;
                    self.draw();
                }
                let (arrived, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.frames).into_iter().partition(|(at, ..)| *at <= t);
                self.frames = waiting;
                if self.read.strip {
                    for (_, arrival, strip) in arrived {
                        self.engine.handle(Input::Strip(Box::new(strip), arrival), t);
                    }
                }
                self.engine.tick(t);
                self.effects();
                self.now += 0.004;
            }
        }

        fn clear(&mut self) {
            self.worst = (0.0, 0.0);
            self.measured = 0;
        }

        fn last(&self, kind: &str) -> &Value {
            self.told.iter().rev().find(|e| e["is"] == kind).unwrap_or(&Value::Null)
        }

        /// The phone and the controller are held together and moved for a while.
        fn calibrate(&mut self) {
            let (phone, controller) = (std::mem::replace(&mut self.phone, Box::new(wave)), std::mem::replace(&mut self.controller, Box::new(|t| wave(t) * Pose::new([0.02, 0.06, -0.05], Quat::from_unity_angles(15.0, -60.0, 95.0)))));
            self.say(json!({ "do": "calibrate", "how": "device" }));
            for _ in 0..60 {
                self.run(0.25);
                if self.engine.calibration.is_none() {
                    break;
                }
            }
            (self.phone, self.controller) = (phone, controller);
            self.run(0.5);
        }

        fn take_camera(&mut self) {
            self.engine.handle(Input::Param("On".into(), Arg::Bool(true)), self.now);
            self.say(json!({ "do": "camera", "on": true }));
            self.run(1.0);
        }
    }

    /// How far the phone is turned, when an image is seen, from how it was drawn. That is
    /// what is missing at its edge.
    #[test]
    fn images_are_drawn_for_when_they_are_seen() {
        let missing = |delay: Option<f64>| {
            let mut play = Play::new();
            play.take_camera();
            // Someone who films: up to 45 degrees a second.
            play.phone = Box::new(|t| Pose::new([0.1, 1.3, 0.4], Quat::from_unity_angles(25.0 * (t * 1.8).sin(), 8.0 * (t * 2.3).cos(), 0.0)));
            if let Some(ms) = delay {
                play.say(json!({ "do": "delay", "ms": ms }));
            }
            play.run(3.0);
            let (mut sum, mut count) = (0.0, 0);
            for _ in 0..300 {
                play.run(0.0125);
                let Some(command) = play.engine.commands.lock().unwrap().find(&play.params) else { continue };
                // The parameters of the last frame: captured 31 ms after, and 40 ms more until it is seen.
                let seen = play.next_frame - 1.0 / 80.0 + 0.031 + ENCODING + 0.040;
                sum += command.turn.angle_to(play.space.locate((play.phone)(seen)).turn).to_degrees();
                count += 1;
            }
            assert!(count > 250, "{count}");
            sum / count as f64
        };
        let (before, after) = (missing(None), missing(Some(40.0)));
        println!("missing at the edge: {before:.2} degrees, and {after:.2} knowing the delay");
        assert!(before > 1.5 && after < before * 0.3, "{before} {after}");
        // What the phone says is not taken beyond what makes sense.
        let mut play = Play::new();
        play.take_camera();
        play.say(json!({ "do": "delay", "ms": 9.0e9 }));
        assert_eq!(play.engine.guest.as_ref().unwrap().shows_after, Some(0.2));
    }

    #[test]
    fn prop_turns_around_the_middle_of_the_phone() {
        // Turned in the hand, with the place known and without it.
        for tracking in [Tracking::Full, Tracking::Turning] {
            let mut play = Play::new();
            play.take_camera();
            let turned = |t: f64| Quat::from_unity_angles(50.0 * (t * 1.3).sin(), 30.0 * (t * 0.9).cos(), 40.0 * (t * 1.1).sin());
            play.tracking = tracking;
            play.phone = Box::new(move |t| Pose::new(add([0.1, 1.3, 0.4], turned(t).rotate(align::PHONE_LENS)), turned(t)));
            play.run(1.0);
            let middle = |play: &Play| {
                let p = play.params.map(|v| v as f64);
                play.stage.unwrap().place(Pose::new(scale([p[0], p[1], p[2]], align::RANGE), Quat::IDENTITY)).at
            };
            let first = middle(&play);
            let mut worst = 0.0f64;
            for _ in 0..200 {
                play.run(0.03);
                worst = worst.max(length(sub(middle(&play), first)));
            }
            assert!(worst < 0.012, "{tracking:?}: the middle went {worst} m away");
        }
    }

    #[test]
    fn calibrated_phone_and_camera_are_at_the_same_place() {
        for left_handed in [false, true] {
            let mut play = Play::new();
            play.left_handed = left_handed;
            play.take_camera();
            assert_eq!(play.last("status")["place"], "near");
            play.calibrate();
            let done = play.last("calibration").clone();
            assert_eq!(done["state"], "done", "{done}");
            assert_eq!(done["device"], "controller");
            assert_eq!(play.last("status")["place"], "exact");
            play.run(2.0);
            play.clear();
            play.run(6.0);
            assert!(play.measured > 400);
            assert!(play.worst.0 < 0.02 && play.worst.1 < 1.5, "off by {:?}", play.worst);
            // Every frame says which command it was drawn with.
            let late = play.engine.latency.expect("the commands are recognized");
            assert!((0.03..0.06).contains(&late), "{late}");
            // What is passed on to other programs is where it is in the room.
            let off = length(sub(play.tracked.unwrap().at, (play.phone)(play.now).at));
            assert!(off < 0.02, "{off}");
        }
    }

    #[test]
    fn nothing_is_said_of_the_window_before_looking_at_it() {
        let mut play = Play::new();
        let said = |play: &Play| play.told.iter().filter(|e| e["is"] == "status").map(|e| e["game"].as_str().unwrap().to_owned()).collect::<BTreeSet<_>>();
        let set = |list: &[&str]| list.iter().map(|x| x.to_string()).collect::<BTreeSet<_>>();
        play.take_camera();
        assert_eq!(said(&play), set(&["ok", "unknown"]));
        // It is let go while the window was covered, and taken again: that was another time.
        play.engine.handle(Input::Stream(Report { window: true, ..Report::default() }), play.now);
        play.run(0.1);
        play.say(json!({ "do": "camera", "on": false }));
        play.run(0.5);
        assert_eq!(play.last("status")["game"], "unknown");
        play.told.clear();
        play.take_camera();
        assert_eq!(said(&play), set(&["ok", "unknown"]));
        // Once it was looked at, what is wrong is said.
        play.engine.handle(Input::Stream(Report::default()), play.now);
        play.engine.tick(play.now);
        play.effects();
        assert_eq!(play.last("status")["game"], "closed");
    }

    #[test]
    fn a_slip_of_the_hand_is_soon_forgotten() {
        let mut play = Play::new();
        play.take_camera();
        let slips = play.now + 5.0;
        play.phone = Box::new(wave);
        play.controller = Box::new(move |t| wave(t) * Pose::new([0.02, if t < slips { 0.11 } else { 0.06 }, -0.05], Quat::from_unity_angles(15.0, if t < slips { -40.0 } else { -60.0 }, 95.0)));
        play.say(json!({ "do": "calibrate", "how": "device" }));
        play.run(4.5);
        // What came before the slip was fine.
        play.say(json!({ "do": "calibrate", "how": "device" }));
        play.run(5.0);
        assert_eq!(play.last("calibration")["state"], "moving");
        play.run(2.5);
        assert_eq!(play.last("calibration")["state"], "done", "{}", play.last("calibration"));
    }

    #[test]
    fn camera_goes_along_when_the_user_walks_or_teleports() {
        let mut play = Play::new();
        play.take_camera();
        play.calibrate();
        // To the other end of the world, turned, beyond what the parameters reach.
        play.world.pose = Pose::new([400.0, 20.0, -350.0], Quat::yaw(-0.7));
        play.run(2.5);
        assert!(play.renewals >= 2, "the stage was not brought closer");
        play.run(1.0);
        play.clear();
        play.run(3.0);
        assert!(play.measured > 200 && play.worst.0 < 0.025 && play.worst.1 < 1.5, "off by {:?}", play.worst);
        // The avatar grows: the phone moves the camera more.
        play.world.scale *= 1.5;
        play.avatar *= 1.5;
        play.run(1.5);
        play.clear();
        play.run(2.0);
        assert!(play.worst.0 < 0.03, "off by {:?}", play.worst);
    }

    #[test]
    fn code_on_the_monitor_brings_the_calibration_back() {
        let mut play = Play::new();
        play.say(json!({ "do": "space", "id": 1 }));
        play.take_camera();
        // Nothing is known of the code yet.
        play.say(json!({ "do": "calibrate", "how": "code" }));
        play.run(0.1);
        assert_eq!(play.last("calibration")["why"], "unknown_code");
        play.calibrate();
        assert_eq!(play.last("calibration")["code"], false);
        let shape = CodeShape::new(0.13, 29);
        let look = |play: &mut Play, how: &str, monitor: Pose| {
            play.say(json!({ "do": "calibrate", "how": how }));
            play.run(0.05);
            assert!(play.code_shown);
            play.engine.handle(Input::MarkShown(Some(shape)), play.now);
            for view in look_at(play.space.locate(monitor), &shape, 0.13, 30, 0.45, 0.4) {
                play.engine.handle(Input::Phone(1, FromPhone::Code(view)), play.now);
                play.run(0.05);
            }
            play.run(0.6);
            assert!(!play.code_shown);
            assert_eq!(play.last("calibration")["how"], how);
        };
        let place = |play: &Play| play.engine.store.space.unwrap().placement();
        let code = |play: &Play| play.engine.store.code.unwrap().pose();
        let apart = |a: Pose, b: Pose| length(sub(a.at, b.at)).max(a.turn.angle_to(b.turn));
        let monitor = Pose::new([0.2, 1.1, 0.9], Quat::from_unity_angles(10.0, 5.0, 0.0));
        look(&mut play, "learn", monitor);
        assert_eq!(play.last("calibration")["state"], "done");
        assert!(apart(code(&play), monitor) < 0.03, "{:?}", code(&play));

        // Now the two agree, and the place the controller gave stays.
        let good = place(&play);
        look(&mut play, "code", monitor);
        assert_eq!((&play.last("calibration")["state"], &play.last("calibration")["same"]), (&json!("done"), &json!(true)));
        assert!(apart(place(&play).pose, good.pose) < 1.0e-6);

        // The headset is set up again, and a controller says where the phone is
        // now: the code goes along, without being seen.
        let (by, before) = (Placement::rigid(Pose::new([0.35, 0.0, -0.2], Quat::yaw(0.2))), code(&play));
        play.engine.settle(by * good, play.now);
        assert!(apart(code(&play), by.place(before)) < 1.0e-6);
        play.engine.settle(good, play.now);
        assert!(apart(code(&play), before) < 1.0e-6);
        play.run(1.0);

        // Somebody moves the monitor: the phone is still where it was, and what
        // was known of the code is of no use.
        let monitor = Pose::new([0.5, 1.1, 0.7], Quat::from_unity_angles(10.0, 25.0, 0.0));
        look(&mut play, "code", monitor);
        assert_eq!(play.last("calibration")["why"], "moved_code");
        assert!(apart(place(&play).pose, good.pose) < 1.0e-6 && play.engine.store.code.is_none());
        look(&mut play, "learn", monitor);
        assert!(apart(code(&play), monitor) < 0.03, "{:?}", code(&play));

        // The next day the phone learns the room again, and it starts from
        // another place. It cannot say where the code is, but the other way
        // around it works.
        play.space = Placement::new(1.0, [-0.5, 0.9, 1.3], Quat::yaw(0.4));
        play.say(json!({ "do": "space", "id": 2 }));
        play.run(1.0);
        assert_eq!(play.last("status")["place"], "near");
        play.say(json!({ "do": "calibrate", "how": "learn" }));
        play.run(0.1);
        assert_eq!(play.last("calibration")["why"], "unknown_code");
        look(&mut play, "code", monitor);
        assert_eq!((&play.last("calibration")["state"], &play.last("calibration")["same"]), (&json!("done"), &json!(false)));
        assert_eq!(play.last("status")["place"], "exact");
        play.run(1.0);
        play.clear();
        play.run(3.0);
        assert!(play.worst.0 < 0.035 && play.worst.1 < 2.0, "off by {:?}", play.worst);
        // From here on there is no need to show it the code again.
        play.calibrate();
        assert_eq!(play.last("calibration")["code"], true);
        assert!(apart(code(&play), monitor) < 0.03, "{:?}", code(&play));
    }

    #[test]
    fn phone_that_comes_back_keeps_its_calibration() {
        let mut play = Play::new();
        play.say(json!({ "do": "space", "id": 7 }));
        play.take_camera();
        play.calibrate();
        // The same space as before, and then another one: ARCore started again.
        for (id, place) in [(7, "exact"), (8, "near")] {
            play.say(json!({ "do": "bye" }));
            play.run(0.5);
            play.engine.handle(Input::Connected(1, "127.0.0.1:9".parse().unwrap()), play.now);
            play.say(json!({ "do": "space", "id": id }));
            play.say(json!({ "do": "camera", "on": true }));
            play.run(1.0);
            assert_eq!(play.last("status")["place"], place);
        }
    }

    #[test]
    fn the_next_day_the_phone_is_where_it_was() {
        let dir = std::env::temp_dir().join(format!("vrcam-place-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("vrcam-companion.toml");
        let mut play = Play::with(Store::open(Some(&config)));
        play.say(json!({ "do": "space", "id": 7 }));
        play.take_camera();
        play.calibrate();
        assert_eq!((&play.last("status")["place"], &play.last("status")["again"]), (&json!("exact"), &json!(false)));
        // Another companion, with what the first one kept.
        let mut play = Play::with(Store::open(Some(&config)));
        play.say(json!({ "do": "space", "id": 7 }));
        play.take_camera();
        assert_eq!((&play.last("status")["place"], &play.last("status")["again"]), (&json!("exact"), &json!(true)));
        play.run(1.0);
        play.clear();
        play.run(3.0);
        assert!(play.worst.0 < 0.02 && play.worst.1 < 1.5, "off by {:?}", play.worst);
        // What is forgotten is forgotten for the next one too.
        play.say(json!({ "do": "calibrate", "how": "forget" }));
        assert!(Store::open(Some(&config)).space.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_place_of_the_last_time_takes_a_headset() {
        let dir = std::env::temp_dir().join(format!("vrcam-desktop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("vrcam-companion.toml");
        let mut play = Play::with(Store::open(Some(&config)));
        play.say(json!({ "do": "space", "id": 7 }));
        play.take_camera();
        play.calibrate();
        // The next day, without it: in front of the avatar, and it moves.
        let mut play = Play::with(Store::open(Some(&config)));
        std::fs::remove_dir_all(&dir).unwrap();
        play.headset = false;
        play.say(json!({ "do": "space", "id": 7 }));
        play.take_camera();
        let moves = |play: &mut Play| {
            let before = play.drawn().unwrap();
            play.run(0.7);
            let after = play.drawn().unwrap();
            after.turn.angle_to(before.turn) > 0.05 && length(sub(after.at, play.world.place(Play::eyes(play.now)).at)) < 1.5
        };
        assert_eq!((&play.last("status")["place"], &play.last("status")["again"]), (&json!("free"), &json!(false)));
        assert!(moves(&mut play));
        // SteamVR is opened, and the phone is where it was.
        play.headset = true;
        play.run(1.0);
        assert_eq!((&play.last("status")["place"], &play.last("status")["again"]), (&json!("exact"), &json!(true)));
        play.clear();
        play.run(3.0);
        assert!(play.worst.0 < 0.02 && play.worst.1 < 1.5, "off by {:?}", play.worst);
        // The game on the desktop, with SteamVR still open. Another avatar does
        // not change that.
        for input in [Input::Param("VRMode".into(), Arg::Int(0)), Input::Avatar] {
            play.engine.handle(input, play.now);
            play.run(0.5);
            assert_eq!((&play.last("status")["place"], &play.last("status")["headset"]), (&json!("free"), &json!(false)));
            assert!(moves(&mut play));
        }
        play.engine.handle(Input::Param("VRMode".into(), Arg::Int(1)), play.now);
        play.run(1.0);
        assert_eq!(play.last("status")["place"], "exact");
    }

    #[test]
    fn the_phone_goes_along_when_the_headset_is_centered() {
        let mut play = Play::new();
        play.say(json!({ "do": "space", "id": 7 }));
        play.take_camera();
        play.calibrate();
        let code = Pose::new([0.2, 1.1, 0.9], Quat::from_unity_angles(10.0, 5.0, 0.0));
        play.engine.store.learn(Some(CodePlace::new(0, code, 0.12, Placement::rigid(Pose::IDENTITY))));
        // Far and turned; turned in its place; moved without turning, much and
        // little; and turned a little. The controller at the same time, after
        // the headset or before it.
        let at = |x: f64, y: f64, z: f64, yaw: f64| Pose::new([x, y, z], Quat::yaw(yaw));
        for (center, controller) in [(at(0.9, -0.05, -0.6, 1.9), 0), (at(0.9, -0.05, -0.6, 1.4), 1), (at(0.2, 0.0, 0.3, 1.4), -1), (at(0.2, 0.0, 0.45, 1.4), 1), (at(0.2, 0.0, 0.45, 1.15), -1)] {
            if controller == 0 {
                play.center = center;
            } else {
                let before = play.center;
                (play.center, play.hand_center) = if controller > 0 { (center, Some(before)) } else { (before, Some(center)) };
                play.run(0.006);
                (play.center, play.hand_center) = (center, None);
            }
            play.run(1.0);
            assert_eq!(play.last("status")["place"], "exact");
            play.clear();
            play.run(3.0);
            assert!(play.measured > 200 && play.worst.0 < 0.025 && play.worst.1 < 1.5, "off by {:?}", play.worst);
            // The code on the monitor, and what is kept for the next day.
            let (kept, there) = (play.engine.store.code.unwrap().pose(), center * code);
            assert!(length(sub(kept.at, there.at)) < 0.01 && kept.turn.angle_to(there.turn) < 0.01);
            let (space, there) = (play.engine.store.space.unwrap().placement(), Placement::rigid(center) * play.space);
            assert!(length(sub(space.pose.at, there.pose.at)) < 0.02);
        }
        // A headset that is lost and comes back somewhere else is no reason to move it.
        let before = play.engine.store.space.unwrap();
        play.headset = false;
        play.run(0.2);
        play.headset = true;
        play.center = Pose::new([0.0, 0.0, 0.3], Quat::yaw(0.5));
        play.run(0.5);
        assert_eq!(play.engine.store.space.unwrap(), before);
        // Nor is one that jumps on its own, or that was not heard for a moment
        // while the user turned around with all of it.
        let controller = |at: f64| DevicePose { index: 3, class: DeviceClass::Controller, pose: Pose::new([at, 1.0, 0.0], Quat::IDENTITY), eyes: [0.0; 3] };
        let headset = |at: f64| DevicePose { index: 0, class: DeviceClass::Headset, pose: Pose::new([at, 1.6, 0.0], Quat::IDENTITY), eyes: [0.0; 3] };
        let mut said = |list: [DevicePose; 2]| {
            play.now += 0.01;
            let before = play.engine.store.space;
            play.engine.devices(play.now, &list, None);
            play.engine.store.space != before
        };
        for i in 0..20 {
            assert!(!said([controller(i as f64 * 1.0e-4), headset(i as f64 * 1.0e-4)]) || i == 0);
        }
        assert!(!said([controller(0.002), headset(0.9)]));
        for _ in 0..10 {
            assert!(!said([controller(0.002), headset(0.9)]));
        }
        assert!(!said([controller(0.602), headset(1.5)]));
        for i in 0..20 {
            assert!(!said([controller(0.602 + i as f64 * 1.0e-4), headset(1.5 + i as f64 * 1.0e-4)]));
        }
        assert!(said([controller(1.202), headset(2.1)]));
        // Someone who walks and turns fast, all of it at once, and is not heard
        // for a moment that is not long enough to look away.
        let mut play = Play::new();
        play.say(json!({ "do": "space", "id": 7 }));
        play.take_camera();
        play.calibrate();
        let before = play.engine.store.space.unwrap();
        let body = |t: f64| Pose::new([0.4 * (3.0 * t).sin(), 0.0, 0.3 * (4.0 * t).cos()], Quat::yaw(1.5 * (2.5 * t).sin()));
        for i in 0..2000 {
            play.now += 0.004;
            // One time in five, 44 ms saying the same.
            let heard = if i / 11 % 5 == 0 { i / 11 * 11 } else { i };
            let body = body(heard as f64 * 0.004);
            let list = [(3, DeviceClass::Controller, [0.3, 1.1, 0.4]), (0, DeviceClass::Headset, [0.0, 1.6, 0.1])];
            let list = list.map(|(index, class, at)| DevicePose { index, class, pose: body * Pose::new(at, Quat::IDENTITY), eyes: [0.0; 3] });
            play.engine.devices(play.now, &list, None);
            assert_eq!(play.engine.store.space.unwrap(), before, "at {i}");
        }
    }

    #[test]
    fn without_a_headset_the_camera_starts_in_front_and_follows_the_avatar() {
        let mut play = Play::new();
        play.headset = false;
        play.phone = Box::new(|_| Pose::new([0.0, 1.4, 0.4], Quat::from_unity_angles(70.0, 0.0, 0.0)));
        play.take_camera();
        assert_eq!(play.last("status")["place"], "free");
        let head = play.world.place(Play::eyes(play.now));
        let camera = play.drawn().unwrap();
        let away = length(sub(camera.at, head.at)) / play.world.scale;
        assert!((0.2..0.7).contains(&away), "{away} m from the eyes");
        assert!((math::wrap(heading(camera.turn) - heading(play.world.place(Play::eyes(play.now)).turn))).abs() < 0.8);
        // The avatar walks away, and the camera with it.
        play.world.pose.at = add(play.world.pose.at, [6.0, 0.0, 2.0]);
        play.run(1.0);
        let moved = sub(play.drawn().unwrap().at, camera.at);
        assert!(length(sub(moved, [6.0, 0.0, 2.0])) < 0.5, "{moved:?}");
        // With the stick it goes on by itself, forward, and stops.
        let before = play.drawn().unwrap();
        for _ in 0..10 {
            play.say(json!({ "do": "move", "z": 1.0 }));
            play.run(0.1);
        }
        play.run(1.0);
        let after = play.drawn().unwrap();
        let step = sub(after.at, before.at);
        assert!(length(step) > 0.8 && math::dot(math::unit(step), before.turn.rotate(math::FORWARD)) > 0.95, "{step:?}");
        play.run(1.0);
        assert!(length(sub(play.drawn().unwrap().at, after.at)) < 0.01);
    }

    #[test]
    fn camera_goes_back_to_the_hand() {
        // Because the user took it back from the menu.
        let mut play = Play::new();
        play.take_camera();
        assert!(play.on);
        play.engine.handle(Input::Param("Phone".into(), Arg::Bool(false)), play.now);
        play.on = false;
        play.run(1.0);
        assert_eq!(play.last("released")["is"], "released");
        assert!(!play.on && play.read == Wanted::default());
        // Because the phone went away. A short cut does not count.
        play.say(json!({ "do": "camera", "on": true }));
        play.run(1.0);
        assert!(play.on);
        play.engine.handle(Input::Disconnected(1), play.now);
        play.run(2.0);
        assert!(play.on);
        play.run(1.5);
        assert!(!play.on && play.engine.summary().phone.is_none());
        // Because the camera was put away.
        let mut play = Play::new();
        play.take_camera();
        play.engine.handle(Input::Param("On".into(), Arg::Bool(false)), play.now);
        play.run(0.5);
        assert!(!play.on);
    }

    #[test]
    fn the_screen_in_the_game_is_not_touched_while_the_phone_has_the_camera() {
        // How it is in the hand, and what the phone says about it.
        for (hand, phone) in [(true, None), (true, Some(false)), (true, Some(true)), (false, None), (false, Some(true))] {
            let mut play = Play::new();
            play.param("UiTouch", hand);
            let mut camera = json!({ "do": "camera", "on": true });
            if let Some(phone) = phone {
                camera["touch"] = json!(phone);
            }
            play.engine.handle(Input::Param("On".into(), Arg::Bool(true)), play.now);
            play.say(camera);
            play.run(1.0);
            assert!(play.on && play.touch == phone.unwrap_or(false), "{hand} {phone:?}");
            // From the menu of the game or from the phone, it can be changed meanwhile.
            play.param("UiTouch", true);
            play.run(0.3);
            assert!(play.touch && play.last("values")["values"]["UiTouch"] == json!(true));
            play.say(json!({ "do": "set", "name": "UiTouch", "value": false }));
            play.run(0.3);
            assert!(!play.touch);
            // The stage that is brought closer is not a reason to give it back.
            play.world.pose = Pose::new([400.0, 20.0, -350.0], Quat::yaw(-0.7));
            let renewals = play.renewals;
            play.run(3.0);
            assert!(play.renewals > renewals && !play.touch);
            play.say(json!({ "do": "camera", "on": false }));
            play.run(0.5);
            assert_eq!((play.on, play.touch, play.engine.store.hand.touch), (false, hand, None));
            // In the hand it is of whoever has it.
            play.param("UiTouch", !hand);
            play.run(0.3);
            assert_eq!(play.touch, !hand);
        }
        // The user takes the camera back from the menu.
        let mut play = Play::new();
        play.take_camera();
        assert!(!play.touch);
        play.param("Phone", false);
        play.run(0.5);
        assert!(!play.on && play.touch);
    }

    #[test]
    fn touching_the_screen_comes_back_whatever_happens() {
        let dir = std::env::temp_dir().join(format!("vrcam-touch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("vrcam-companion.toml");
        // The companion is gone in the middle, and the game keeps what it had.
        let mut play = Play::with(Store::open(Some(&config)));
        play.param("UiTouch", true);
        play.take_camera();
        assert!(!play.touch);
        let mut next = Play::with(Store::open(Some(&config)));
        next.param("UiTouch", false);
        next.run(0.3);
        assert!(next.touch && next.engine.store.hand.touch.is_none());
        assert_eq!(Store::open(Some(&config)).hand.touch, None);
        std::fs::remove_dir_all(&dir).unwrap();
        // It closes as it should: it says so on its way out.
        play.on = true;
        assert_eq!(play.engine.leave(), [("UiTouch", Arg::Bool(true)), ("Phone", Arg::Bool(false))]);
        assert!(play.engine.leave().is_empty());
        // Another avatar, without the camera: the first one was left without it.
        let mut play = Play::new();
        play.param("UiTouch", true);
        play.take_camera();
        play.engine.handle(Input::Avatar, play.now);
        play.bare = true;
        play.say(json!({ "do": "camera", "on": false }));
        play.run(0.3);
        assert_eq!(play.engine.store.hand.touch, Some(true));
        play.engine.handle(Input::Avatar, play.now);
        play.bare = false;
        play.param("UiTouch", false);
        play.run(0.3);
        assert!(play.touch && play.engine.store.hand.touch.is_none());
    }

    #[test]
    fn the_screen_in_the_game_speaks_as_the_phone_while_it_has_the_camera() {
        // What it was in, and what the phone speaks; an old app does not say it.
        for (hand, spanish) in [(0, Some(true)), (1, Some(false)), (1, Some(true)), (1, None)] {
            let mut play = Play::new();
            play.speak(hand);
            let mut camera = json!({ "do": "camera", "on": true });
            if let Some(spanish) = spanish {
                camera["spanish"] = json!(spanish);
            }
            play.engine.handle(Input::Param("On".into(), Arg::Bool(true)), play.now);
            play.say(camera);
            play.run(1.0);
            assert!(play.on && play.language == spanish.map_or(hand, i32::from), "{hand} {spanish:?}");
            play.say(json!({ "do": "camera", "on": false }));
            play.run(0.5);
            assert_eq!((play.on, play.language, play.engine.store.hand.language), (false, hand, None));
        }
        // Without knowing how it was it could not be left as it was.
        let mut play = Play::new();
        play.language = 1;
        play.engine.handle(Input::Param("On".into(), Arg::Bool(true)), play.now);
        play.say(json!({ "do": "camera", "on": true, "spanish": false }));
        play.run(1.0);
        assert!(play.on && play.language == 1);
    }

    #[test]
    fn the_game_shows_how_much_of_the_photo_was_read() {
        let mut play = Play::new();
        let read = |play: &mut Play, part: Option<f64>| {
            play.engine.handle(Input::Reading(part), play.now);
            play.run(0.1);
            std::mem::take(&mut play.reading)
        };
        assert_eq!(read(&mut play, Some(0.4)), [0.0; 0]);
        play.take_camera();
        // From the start there is something to see, and it is not said for nothing.
        assert_eq!(read(&mut play, Some(0.0)), [0.02]);
        assert_eq!(read(&mut play, Some(0.03)), [0.0; 0]);
        assert_eq!(read(&mut play, Some(0.5)), [0.5]);
        assert_eq!(read(&mut play, Some(1.0)), [1.0]);
        assert_eq!(read(&mut play, None), [0.0]);
        assert_eq!(read(&mut play, None), [0.0; 0]);
    }

    #[test]
    fn phone_changes_only_what_it_may() {
        let mut play = Play::new();
        let sent = |play: &mut Play, command: Value| {
            play.engine.out.clear();
            play.say(command);
            play.engine.out.iter().find_map(|e| if let Effect::Set(list) = e { Some(list.clone()) } else { None })
        };
        assert_eq!(sent(&mut play, json!({ "do": "set", "name": "Zoom", "value": 1.7 })), Some(vec![("Zoom", Arg::Float(1.0))]));
        assert_eq!(sent(&mut play, json!({ "do": "set", "name": "Mode", "value": 3 })), Some(vec![("Mode", Arg::Int(3))]));
        assert_eq!(sent(&mut play, json!({ "do": "set", "name": "UiOpen", "value": 9 })), Some(vec![("UiOpen", Arg::Int(9))]));
        assert_eq!(sent(&mut play, json!({ "do": "set", "name": "Near", "value": 3 })), Some(vec![("Near", Arg::Int(3))]));
        for bad in [json!({ "name": "Mode", "value": 9 }), json!({ "name": "UiOpen", "value": 10 }), json!({ "name": "Near", "value": 4 }), json!({ "name": "UiRead", "value": 0.5 }), json!({ "name": "TimerLeft", "value": 3 }), json!({ "name": "Page", "value": 1 }), json!({ "name": "Zoom", "value": "x" }), json!({ "name": "../On", "value": true }), json!({})] {
            let mut command = bad;
            command["do"] = json!("set");
            assert_eq!(sent(&mut play, command.clone()), None, "{command}");
        }
        assert_eq!(
            sent(&mut play, json!({ "do": "focus", "x": 0.25, "y": 0.1, "follow": true })),
            Some(vec![("AFX", Arg::Float(0.25)), ("AFY", Arg::Float(0.9)), ("Follow", Arg::Bool(true)), ("Tap", Arg::Bool(true))])
        );
        assert_eq!(sent(&mut play, json!({ "do": "shoot" })), Some(vec![("Shoot", Arg::Bool(true))]));
        // It learns what changes, except what it sends itself.
        play.engine.handle(Input::Param("Zoom".into(), Arg::Float(0.5)), play.now);
        play.engine.handle(Input::Param("PhX".into(), Arg::Float(0.5)), play.now);
        play.run(0.2);
        assert_eq!(play.last("values")["values"], json!({ "Zoom": 0.5 }));
        // The seconds that are left are only told.
        play.engine.handle(Input::Param("TimerLeft".into(), Arg::Int(3)), play.now);
        play.run(0.2);
        assert_eq!(play.last("values")["values"], json!({ "TimerLeft": 3 }));
    }
}
