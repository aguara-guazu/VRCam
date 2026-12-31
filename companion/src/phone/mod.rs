//! A real phone as the camera (see `docs/phone-link.md`).
//!
//! `engine` decides and touches nothing; this thread brings it what happens
//! and carries out what it asks for: parameters for the game, events for the
//! phone, the image, the mark on the monitor.

pub mod align;
pub mod calibrate;
pub mod clock;
pub mod encoder;
pub mod engine;
pub mod flow;
pub mod math;
pub mod net;
pub mod qr;
pub mod secure;
pub mod sim;
pub mod store;
pub mod stream;
pub mod strip;
pub mod wire;

use crate::channel::{busy, in_use};
use crate::osc::{self, Arg, Message};
use crate::status::Thumb;
use crate::vr::{DevicePose, Poses};
use crate::{app, t};
use engine::{Effect, Engine};
pub use engine::{Known, Summary};
use math::Pose;
use net::Net;
use qr::{CodeWindow, Purpose};
use std::collections::VecDeque;
use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::Duration;
use store::Store;
use stream::Stream;
use windows::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};

/// Photos the phone can still ask for whole.
/// Attempts to calibrate that are kept.
const ATTEMPTS: usize = 8;
const PHOTOS: usize = 30;
/// Between two readings of the devices of SteamVR.
const POSE_GAP: f64 = 0.0035;

/// A photo that was saved.
pub struct Photo {
    pub number: u32,
    pub name: String,
    pub caption: String,
    pub width: usize,
    pub height: usize,
    /// A small one, as a PNG.
    pub thumb: Arc<Vec<u8>>,
    /// The developed photo, if it was saved.
    pub picture: Option<PathBuf>,
}

/// What reaches the thread that moves the camera.
pub enum Input {
    /// A phone proved it has the key: the number of the connection and where it is.
    Connected(u64, SocketAddr),
    Disconnected(u64),
    Phone(u64, wire::FromPhone),
    /// What a frame of the game says, and when it was drawn on the monitor.
    Strip(Box<strip::Strip>, f64),
    Stream(stream::Report),
    /// A parameter of the prop, without its prefix.
    Param(String, Arg),
    /// The user changed avatar: the parameters start again.
    Avatar,
    /// The mark is on the monitor, with that shape; or the user closed it.
    MarkShown(Option<calibrate::CodeShape>),
    Photo(Box<Photo>),
    /// Part of the photo already read, from 0 to 1; nothing if it could not be read.
    Reading(Option<f64>),
    /// Something is ready to go to the phone, with the number of its file.
    File(u32, Arc<Vec<u8>>),
    /// Where VRChat listens.
    Target(SocketAddr),
    /// The user wants to connect a phone.
    AskCode,
    /// The user closed the window with the code.
    CodeClosed,
    /// The phones that were paired no longer can connect.
    Forget,
    Stop,
}

/// Numbers of the files that go to the phone: two per photo.
pub fn thumb_file(photo: u32) -> u32 {
    photo.wrapping_mul(2)
}

pub fn whole_file(photo: u32) -> u32 {
    photo.wrapping_mul(2).wrapping_add(1)
}

/// Another program that wants to know where the phone is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Share {
    pub to: SocketAddr,
    /// Number of the tracker in Virtual Motion Tracker; without it, the pose alone.
    pub tracker: Option<i32>,
}

impl Share {
    /// Unity's axes, with the floor at zero. The format of Virtual Motion
    /// Tracker: https://gpsnmeajp.github.io/VirtualMotionTrackerDocument/api/
    fn message(&self, pose: Option<Pose>) -> Option<Message> {
        let numbers = |pose: Pose| pose.at.into_iter().chain(pose.turn.array()).map(|v| Arg::Float(v as f32));
        match (self.tracker, pose) {
            (Some(index), pose) => {
                let on = Arg::Int(pose.is_some() as i32);
                let args = [Arg::Int(index), on, Arg::Float(0.0)].into_iter().chain(numbers(pose.unwrap_or(Pose::IDENTITY))).collect();
                Some(Message { addr: "/VMT/Room/Unity".into(), args })
            }
            (None, Some(pose)) => Some(Message { addr: "/vrcam/phone/pose".into(), args: numbers(pose).collect() }),
            (None, None) => None,
        }
    }
}

pub struct Setup {
    pub listen: SocketAddr,
    /// Bits per second of the image.
    pub bitrate: u32,
    pub window_class: String,
    pub window_title: String,
    /// The configuration file: the key is kept next to it.
    pub config: Option<PathBuf>,
    pub share: Option<Share>,
    pub poses: Poses,
    /// Where VRChat listens.
    pub target: SocketAddr,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The link with the phones, for as long as this exists.
pub struct Service {
    tx: Sender<Input>,
    thread: Option<JoinHandle<()>>,
    summary: Arc<Mutex<Summary>>,
    port: u16,
}

impl Service {
    pub fn start(setup: Setup) -> Result<Service, String> {
        let (tx, rx) = channel();
        let store = Store::open(setup.config.as_deref());
        let listen = setup.listen;
        let failed = |e: std::io::Error| {
            let e = if busy(&e) { in_use() } else { e.to_string() };
            t!(
                "could not listen on {listen} for the phone ({e})",
                "no se pudo escuchar en {listen} para el celular ({e})",
                "スマホ用に {listen} で待ち受けできませんでした ({e})"
            )
        };
        let net = Net::open(listen, store.identity.clone(), tx.clone()).map_err(failed)?;
        let socket = UdpSocket::bind("0.0.0.0:0").map_err(failed)?;
        let commands = Arc::default();
        let stream = Stream::start(stream::Setup {
            window_class: setup.window_class,
            window_title: setup.window_title,
            bitrate: setup.bitrate,
            images: net.images(),
            commands: Arc::clone(&commands),
            events: tx.clone(),
        });
        let summary = Arc::new(Mutex::new(Summary::default()));
        let port = net.port();
        let worker = Worker {
            engine: Engine::new(store, commands),
            net,
            stream,
            socket,
            target: setup.target,
            listen,
            share: setup.share,
            shared: false,
            poses: setup.poses,
            poses_at: 0.0,
            list: Vec::new(),
            floor: None,
            code: None,
            photos: VecDeque::new(),
            hurry: None,
            tx: tx.clone(),
            summary: summary.clone(),
        };
        let thread = std::thread::spawn(move || worker.run(rx));
        Ok(Service { tx, thread: Some(thread), summary, port })
    }

    pub fn post(&self, input: Input) {
        let _ = self.tx.send(input);
    }

    pub fn summary(&self) -> Summary {
        lock(&self.summary).clone()
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Tells the phone about a photo that was saved.
    pub fn photo(&self, number: u32, caption: String, thumb: Arc<Thumb>, size: (usize, usize), picture: Option<PathBuf>) {
        let tx = self.tx.clone();
        // Compressing it takes longer than the camera can wait.
        std::thread::spawn(move || {
            let rgb: Vec<u8> = thumb.bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
            let mut data = Vec::new();
            let mut encoder = png::Encoder::new(&mut data, thumb.width as u32, thumb.height as u32);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_compression(png::Compression::Fast);
            let written = encoder.write_header().and_then(|mut w| w.write_image_data(&rgb).and_then(|_| w.finish()));
            if written.is_err() {
                return;
            }
            let name = picture.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let photo = Photo { number, name, caption, width: size.0, height: size.1, thumb: Arc::new(data), picture };
            let _ = tx.send(Input::Photo(Box::new(photo)));
        });
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.tx.send(Input::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// While it exists Windows wakes up this thread on time, and before the others.
struct Hurry;

impl Hurry {
    fn new() -> Hurry {
        unsafe {
            timeBeginPeriod(1);
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        }
        Hurry
    }
}

impl Drop for Hurry {
    fn drop(&mut self) {
        unsafe {
            timeEndPeriod(1);
            let _ = SetThreadPriority(GetCurrentThread(), Default::default());
        }
    }
}

struct Worker {
    engine: Engine,
    net: Net,
    stream: Stream,
    /// Towards the game, and towards whoever wants the pose.
    socket: UdpSocket,
    target: SocketAddr,
    listen: SocketAddr,
    share: Option<Share>,
    /// Someone was told where the phone is: they have to be told when it leaves.
    shared: bool,
    poses: Poses,
    poses_at: f64,
    list: Vec<DevicePose>,
    floor: Option<Pose>,
    code: Option<CodeWindow>,
    photos: VecDeque<(u32, PathBuf)>,
    hurry: Option<Hurry>,
    tx: Sender<Input>,
    summary: Arc<Mutex<Summary>>,
}

impl Worker {
    fn run(mut self, rx: Receiver<Input>) {
        loop {
            let busy = self.engine.needs_devices();
            if busy != self.hurry.is_some() {
                self.hurry = busy.then(Hurry::new);
            }
            let wait = Duration::from_millis(if busy { 2 } else { 250 });
            let mut next = match rx.recv_timeout(wait) {
                Ok(input) => Some(input),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            };
            while let Some(input) = next.take() {
                if matches!(input, Input::Stop) {
                    self.end();
                    return;
                }
                self.handle(input);
                self.carry_out();
                next = rx.try_recv().ok();
            }
            let now = clock::now();
            if busy && now - self.poses_at >= POSE_GAP {
                self.poses_at = now;
                if self.poses.read(&mut self.list, &mut self.floor) {
                    self.engine.devices(now, &self.list, self.floor);
                }
            }
            self.engine.tick(now);
            self.carry_out();
            let summary = self.engine.summary();
            let mut shown = lock(&self.summary);
            if *shown != summary {
                *shown = summary;
            }
        }
        self.end();
    }

    /// The camera goes back to the hand.
    fn end(&mut self) {
        let list = self.engine.leave();
        if !list.is_empty() {
            self.set(&list);
        }
        self.tell_share(None);
    }

    fn handle(&mut self, input: Input) {
        match input {
            Input::Target(target) => self.target = target,
            Input::AskCode => self.show(Purpose::Connect),
            Input::CodeClosed => {
                let mark = self.code.take().is_some_and(|w| w.purpose == Purpose::Mark);
                if mark {
                    self.engine.handle(Input::MarkShown(None), clock::now());
                }
            }
            Input::Forget => {
                self.code = None;
                self.engine.forget();
                self.net.set_identity(self.engine.store().identity.clone());
            }
            Input::File(number, data) => self.net.send_file(number, data),
            Input::Connected(..) => {
                // The code did its job.
                if self.code.as_ref().is_some_and(|w| w.purpose == Purpose::Connect) {
                    self.code = None;
                }
                self.engine.handle(input, clock::now());
            }
            Input::Photo(photo) => {
                let (number, thumb, picture) = (photo.number, photo.thumb.clone(), photo.picture.clone());
                self.engine.handle(Input::Photo(photo), clock::now());
                self.carry_out();
                self.net.send_file(thumb_file(number), thumb);
                if let Some(picture) = picture {
                    self.photos.push_back((number, picture));
                    if self.photos.len() > PHOTOS {
                        self.photos.pop_front();
                    }
                }
            }
            input => self.engine.handle(input, clock::now()),
        }
    }

    fn show(&mut self, purpose: Purpose) {
        let identity = &self.engine.store().identity;
        let text = match purpose {
            Purpose::Connect => qr::pairing(identity, self.net.port(), &qr::addresses(self.listen)),
            Purpose::Mark => qr::mark(identity),
        };
        // The old one goes first: there is only one place for a code.
        self.code = None;
        let tx = self.tx.clone();
        self.code = CodeWindow::open(&text, purpose, move || {
            let _ = tx.send(Input::CodeClosed);
        });
        if purpose == Purpose::Mark {
            let shape = self.code.as_ref().map(|w| w.shape);
            self.engine.handle(Input::MarkShown(shape), clock::now());
        }
    }

    fn carry_out(&mut self) {
        while !self.engine.out.is_empty() {
            for effect in std::mem::take(&mut self.engine.out) {
                match effect {
                    Effect::Set(list) => self.set(&list),
                    Effect::Tell(event) => self.net.post(wire::event(&event)),
                    Effect::Read(wanted) => self.stream.want(wanted),
                    Effect::KeyFrame => self.stream.key_frame(),
                    Effect::Track(pose) => self.tell_share(Some(pose)),
                    Effect::ShowMark(true) => self.show(Purpose::Mark),
                    Effect::ShowMark(false) => {
                        if self.code.as_ref().is_some_and(|w| w.purpose == Purpose::Mark) {
                            self.code = None;
                        }
                    }
                    Effect::Fetch(number) => self.fetch(number),
                    Effect::Log(text) => app::log(&text),
                    Effect::Attempt(text) => self.keep_attempt(&text),
                }
            }
        }
        if self.shared && !self.engine.summary().moving {
            self.tell_share(None);
        }
    }

    /// The last attempts to calibrate are kept next to the configuration.
    fn keep_attempt(&mut self, text: &str) {
        app::log(text.lines().take_while(|l| !l.starts_with('#')).collect::<Vec<_>>().join("; ").as_str());
        let Some(folder) = self.engine.folder() else { return };
        let name = |n: usize| folder.join(format!("vrcam-calibration-{n}.txt"));
        for n in (1..ATTEMPTS).rev() {
            let _ = std::fs::rename(name(n), name(n + 1));
        }
        let _ = std::fs::write(name(1), text);
    }

    /// Parameters for the prop. The ones that go together arrive together.
    fn set(&self, list: &[(&'static str, Arg)]) {
        let messages: Vec<Message> = list.iter().map(|(name, value)| Message::new(&format!("{}{name}", app::PARAM_PREFIX), value.clone())).collect();
        let packet = match messages.as_slice() {
            [only] => osc::encode(only),
            all => osc::encode_bundle(all),
        };
        let _ = self.socket.send_to(&packet, self.target);
    }

    fn tell_share(&mut self, pose: Option<Pose>) {
        let Some(share) = &self.share else { return };
        if pose.is_none() && !self.shared {
            return;
        }
        self.shared = pose.is_some();
        if let Some(message) = share.message(pose) {
            let _ = self.socket.send_to(&osc::encode(&message), share.to);
        }
    }

    /// The phone wants a photo whole.
    fn fetch(&self, number: u32) {
        let Some((_, path)) = self.photos.iter().rev().find(|(n, _)| *n == number).cloned() else { return };
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            if let Ok(data) = std::fs::read(path) {
                let _ = tx.send(Input::File(whole_file(number), Arc::new(data)));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pose_is_shared_as_other_programs_expect_it() {
        let to = "127.0.0.1:39570".parse().unwrap();
        let pose = Pose::new([1.0, 1.5, -2.0], math::Quat::IDENTITY);
        let numbers = [1.0, 1.5, -2.0, 0.0, 0.0, 0.0, 1.0].map(Arg::Float);
        let tracker = Share { to, tracker: Some(3) };
        let message = tracker.message(Some(pose)).unwrap();
        assert_eq!(message.addr, "/VMT/Room/Unity");
        assert_eq!(message.args[..3], [Arg::Int(3), Arg::Int(1), Arg::Float(0.0)]);
        assert_eq!(message.args[3..], numbers);
        // When it leaves, the tracker is turned off.
        assert_eq!(tracker.message(None).unwrap().args[..2], [Arg::Int(3), Arg::Int(0)]);
        let alone = Share { to, tracker: None };
        assert_eq!(alone.message(Some(pose)).unwrap(), Message { addr: "/vrcam/phone/pose".into(), args: numbers.to_vec() });
        assert_eq!(alone.message(None), None);
    }
}
