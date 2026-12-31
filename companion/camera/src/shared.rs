//! The memory the companion leaves its pictures in, and the camera takes them
//! from.
//!
//! The camera lives inside each program that uses it (OBS, Discord, a browser)
//! and there may be several at once: none of them talks to the companion. The
//! companion writes each picture in one of three places, in turns; whoever
//! reads one checks afterwards that it was not being written meanwhile.
//!
//! The two sides may be from different versions of the companion, because a
//! program keeps the library it loaded: a change in what is described here
//! needs another number in the names.

use std::ptr::NonNull;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering, fence};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows::Win32::System::Memory::{CreateFileMappingW, FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{CreateEventW, OpenEventW, ResetEvent, SYNCHRONIZATION_SYNCHRONIZE, SetEvent, WaitForSingleObject};
use windows::core::{HSTRING, Result};

/// The largest picture: 3:2, as the one of the camera.
pub const WIDTH: usize = 1620;
pub const HEIGHT: usize = 1080;
/// NV12: a byte of light for each pixel and two of color for every four.
const PICTURE: usize = WIDTH * HEIGHT * 3 / 2;
const SLOTS: usize = 3;
const NAME: &str = r"Local\VRCamCamera-1";
/// Milliseconds without a sign of life after which the other side is gone.
const GONE: u64 = 1500;

/// What the companion has to show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum State {
    /// What the camera sees.
    Picture = 0,
    /// The companion is not open, or its virtual camera is off.
    #[default]
    Closed = 1,
    /// VRChat is not open.
    NoGame = 2,
    Minimized = 3,
    /// The camera of the avatar is off, or the avatar does not have one.
    CameraOff = 4,
    /// It is about to have one.
    Starting = 5,
    /// The camera is on, but the window shows the game.
    ViewOff = 6,
}

impl State {
    pub fn from(value: u32) -> State {
        [State::Picture, State::Closed, State::NoGame, State::Minimized, State::CameraOff, State::Starting, State::ViewOff].into_iter().find(|s| *s as u32 == value).unwrap_or_default()
    }
}

/// The language of what is written when there is no picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Language {
    #[default]
    English = 1,
    Spanish = 2,
    Japanese = 3,
}

impl Language {
    fn from(value: u32) -> Option<Language> {
        [Language::English, Language::Spanish, Language::Japanese].into_iter().find(|l| *l as u32 == value)
    }
}

#[repr(C)]
struct Slot {
    /// Odd while it is being written.
    turn: AtomicU32,
    width: AtomicU32,
    height: AtomicU32,
    _rest: AtomicU32,
}

#[repr(C)]
struct Header {
    state: AtomicU32,
    language: AtomicU32,
    /// When the companion last said that it is there, and a program that it is looking.
    beat: AtomicU64,
    watched: AtomicU64,
    /// Pictures so far. The newest is in the place of the one before this number.
    count: AtomicU64,
    slots: [Slot; SLOTS],
}

/// The pictures start here, so that each one begins in a page.
const START: usize = 4096;
const STEP: usize = PICTURE.next_multiple_of(4096);
const SIZE: usize = START + STEP * SLOTS;

struct Memory {
    mapping: HANDLE,
    base: NonNull<u8>,
    /// One for the even pictures and one for the odd: each is set when its
    /// picture is there and reset when the next one is, so that it wakes all
    /// who wait for it, however many they are.
    events: [HANDLE; 2],
}

// It is memory of the system and handles, which any thread may use.
unsafe impl Send for Memory {}

fn event_name(i: usize) -> HSTRING {
    HSTRING::from(format!("{NAME}-{i}"))
}

impl Memory {
    fn from(mapping: HANDLE, events: [Result<HANDLE>; 2]) -> Result<Memory> {
        let [first, second] = events;
        let view = unsafe { MapViewOfFile(mapping, FILE_MAP_ALL_ACCESS, 0, 0, SIZE) };
        match (first, second, NonNull::new(view.Value.cast::<u8>())) {
            (Ok(first), Ok(second), Some(base)) => Ok(Memory { mapping, base, events: [first, second] }),
            (first, second, base) => {
                let error = windows::core::Error::from_thread();
                unsafe {
                    if base.is_some() {
                        let _ = UnmapViewOfFile(view);
                    }
                    for handle in [first, second, Ok(mapping)].into_iter().flatten() {
                        let _ = CloseHandle(handle);
                    }
                }
                Err(error)
            }
        }
    }

    fn header(&self) -> &Header {
        // Everything in it is atomic, and any bytes are a valid value of it.
        unsafe { self.base.cast::<Header>().as_ref() }
    }

    fn picture(&self, slot: usize) -> *mut u8 {
        unsafe { self.base.as_ptr().add(START + STEP * slot) }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.base.as_ptr().cast() });
            for handle in [self.mapping, self.events[0], self.events[1]] {
                let _ = CloseHandle(handle);
            }
        }
    }
}

fn ticks() -> u64 {
    unsafe { GetTickCount64() }
}

fn since(moment: &AtomicU64) -> u64 {
    ticks().saturating_sub(moment.load(Ordering::Relaxed))
}

/// The side of the companion.
pub struct Writer {
    memory: Memory,
}

impl Writer {
    pub fn open() -> Result<Writer> {
        let events = [0, 1].map(|i| unsafe { CreateEventW(None, true, false, &event_name(i)) });
        let mapping = unsafe { CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, (SIZE as u64 >> 32) as u32, SIZE as u32, &HSTRING::from(NAME)) }?;
        let writer = Writer { memory: Memory::from(mapping, events)? };
        // A program that was looking may have kept it from the last time, in
        // the middle of a picture that nobody will finish.
        for slot in &writer.memory.header().slots {
            let turn = slot.turn.load(Ordering::Relaxed);
            slot.turn.store(turn.next_multiple_of(2), Ordering::Release);
        }
        Ok(writer)
    }

    /// It is there, and this is what it has. To be said several times a second.
    pub fn say(&self, state: State, language: Language) {
        let header = self.memory.header();
        header.language.store(language as u32, Ordering::Relaxed);
        header.state.store(state as u32, Ordering::Relaxed);
        header.beat.store(ticks(), Ordering::Release);
    }

    /// A program is using the camera.
    pub fn watched(&self) -> bool {
        since(&self.memory.header().watched) < GONE
    }

    /// The next picture, which is written in the two planes that are given:
    /// the light, `width` by `height`, and the color, of half the rows.
    /// Both sizes are even.
    pub fn picture(&self, width: usize, height: usize, write: impl FnOnce(&mut [u8], &mut [u8])) {
        if width == 0 || height == 0 || width > WIDTH || height > HEIGHT || (width | height) & 1 != 0 {
            return;
        }
        let header = self.memory.header();
        let count = header.count.load(Ordering::Relaxed);
        let at = (count % SLOTS as u64) as usize;
        let slot = &header.slots[at];
        let turn = slot.turn.load(Ordering::Relaxed);
        slot.turn.store(turn.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        slot.width.store(width as u32, Ordering::Relaxed);
        slot.height.store(height as u32, Ordering::Relaxed);
        // Nobody else writes here, and whoever reads it meanwhile throws it away.
        let bytes = unsafe { std::slice::from_raw_parts_mut(self.memory.picture(at), width * height * 3 / 2) };
        let (light, color) = bytes.split_at_mut(width * height);
        write(light, color);
        slot.turn.store(turn.wrapping_add(2), Ordering::Release);
        let events = &self.memory.events;
        unsafe {
            let _ = ResetEvent(events[(count & 1) as usize]);
            header.count.store(count + 1, Ordering::Release);
            let _ = SetEvent(events[((count + 1) & 1) as usize]);
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        // Whoever was looking knows at once.
        self.memory.header().beat.store(0, Ordering::Release);
    }
}

/// A picture as the companion left it.
#[derive(Default)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// The light and, after it, the color.
    pub nv12: Vec<u8>,
}

/// The side of the camera.
#[derive(Default)]
pub struct Reader {
    memory: Option<Memory>,
    seen: u64,
    tried: Option<u64>,
}

impl Reader {
    fn memory(&mut self) -> Option<&Memory> {
        if self.memory.is_none() && self.tried.is_none_or(|at| ticks() - at >= 300) {
            self.tried = Some(ticks());
            let opened = unsafe {
                OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, &HSTRING::from(NAME)).and_then(|mapping| {
                    Memory::from(mapping, [0, 1].map(|i| OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, &event_name(i))))
                })
            };
            self.memory = opened.ok();
            self.seen = 0;
        }
        self.memory.as_ref()
    }

    /// What the companion has now, and in which language it speaks, if it is
    /// there. It also tells it that someone is looking.
    pub fn look(&mut self) -> (State, Option<Language>) {
        let Some(memory) = self.memory() else { return (State::Closed, None) };
        let header = memory.header();
        header.watched.store(ticks(), Ordering::Relaxed);
        let language = Language::from(header.language.load(Ordering::Relaxed));
        if since(&header.beat) >= GONE {
            return (State::Closed, language);
        }
        (State::from(header.state.load(Ordering::Relaxed)), language)
    }

    /// Waits for a picture that was not seen yet, up to those milliseconds.
    pub fn wait(&mut self, millis: u32) -> bool {
        let seen = self.seen;
        let Some(memory) = self.memory() else {
            std::thread::sleep(std::time::Duration::from_millis(millis as u64));
            return false;
        };
        let count = || memory.header().count.load(Ordering::Acquire);
        if count() != seen {
            return true;
        }
        let event = memory.events[((seen + 1) & 1) as usize];
        unsafe { WaitForSingleObject(event, millis) == WAIT_OBJECT_0 && count() != seen }
    }

    /// The ones there are so far are not new any more.
    pub fn skip(&mut self) {
        if let Some(memory) = &self.memory {
            self.seen = memory.header().count.load(Ordering::Acquire);
        }
    }

    /// The newest picture, if there is any that is whole.
    pub fn take(&mut self, to: &mut Picture) -> bool {
        let Some(memory) = self.memory.as_ref() else { return false };
        let header = memory.header();
        for _ in 0..4 {
            let count = header.count.load(Ordering::Acquire);
            if count == 0 {
                return false;
            }
            let at = ((count - 1) % SLOTS as u64) as usize;
            let slot = &header.slots[at];
            let turn = slot.turn.load(Ordering::Acquire);
            let (width, height) = (slot.width.load(Ordering::Relaxed) as usize, slot.height.load(Ordering::Relaxed) as usize);
            // What another program wrote is never trusted with the size of this memory.
            if turn & 1 != 0 || width == 0 || height == 0 || width > WIDTH || height > HEIGHT || (width | height) & 1 != 0 {
                continue;
            }
            let size = width * height * 3 / 2;
            to.nv12.resize(size, 0);
            unsafe { std::ptr::copy_nonoverlapping(memory.picture(at), to.nv12.as_mut_ptr(), size) };
            fence(Ordering::Acquire);
            if slot.turn.load(Ordering::Relaxed) == turn {
                (to.width, to.height) = (width, height);
                self.seen = count;
                return true;
            }
        }
        false
    }
}

/// Chooses among pictures that come at any pace the ones for a fixed one.
pub struct Pace {
    period: f64,
    due: f64,
}

impl Pace {
    /// Seconds between two of them.
    pub fn new(period: f64) -> Pace {
        Pace { period, due: f64::MIN }
    }

    /// Whether the one that arrives now is taken.
    pub fn takes(&mut self, now: f64) -> bool {
        if now < self.due - self.period / 2.0 {
            return false;
        }
        // After a pause it does not try to catch up.
        self.due = if now > self.due + self.period { now } else { self.due } + self.period;
        true
    }
}

/// The names are of the whole session: only one test may use them at a time.
#[cfg(test)]
pub(crate) static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn pictures_go_from_one_side_to_the_other() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let (mut reader, mut picture) = (Reader::default(), Picture::default());
        assert_eq!(reader.look(), (State::Closed, None));
        assert!(!reader.wait(1) && !reader.take(&mut picture));
        let writer = Writer::open().unwrap();
        assert!(!writer.watched());
        writer.say(State::CameraOff, Language::Spanish);
        std::thread::sleep(Duration::from_millis(320));
        assert_eq!(reader.look(), (State::CameraOff, Some(Language::Spanish)));
        assert!(writer.watched() && !reader.take(&mut picture));
        for i in 1..=5u8 {
            writer.picture(6, 4, |light, color| {
                assert_eq!((light.len(), color.len()), (24, 12));
                light.fill(i);
                color.fill(100 + i);
            });
            assert!(reader.wait(0) && reader.take(&mut picture));
            assert_eq!((picture.width, picture.height, picture.nv12.len()), (6, 4, 36));
            assert!(picture.nv12[..24].iter().all(|b| *b == i) && picture.nv12[24..].iter().all(|b| *b == 100 + i));
            assert!(!reader.wait(1), "it is not new any more");
        }
        // One that does not fit is not written.
        for (width, height) in [(WIDTH + 2, 4), (6, HEIGHT + 2), (5, 4), (0, 4)] {
            writer.picture(width, height, |_, _| panic!("it was written"));
        }
        // The companion closes, and opens again while the program still looks.
        drop(writer);
        assert_eq!(reader.look().0, State::Closed);
        let writer = Writer::open().unwrap();
        writer.say(State::Picture, Language::English);
        assert_eq!(reader.look(), (State::Picture, Some(Language::English)));
        writer.picture(2, 2, |light, _| light.fill(9));
        assert!(reader.wait(0) && reader.take(&mut picture) && picture.nv12[0] == 9);
    }

    #[test]
    fn nobody_gets_half_a_picture() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let writer = Writer::open().unwrap();
        writer.say(State::Picture, Language::English);
        let end = Instant::now() + Duration::from_millis(1500);
        let readers: Vec<_> = (0..3)
            .map(|_| {
                std::thread::spawn(move || {
                    let (mut reader, mut picture, mut taken, mut last) = (Reader::default(), Picture::default(), 0, 0u8);
                    while Instant::now() < end {
                        reader.look();
                        if reader.wait(50) && reader.take(&mut picture) {
                            let first = picture.nv12[0];
                            assert!(picture.nv12.iter().all(|b| *b == first), "two pictures in one");
                            assert!(first.wrapping_sub(last) < 128, "it went back");
                            last = first;
                            taken += 1;
                        }
                    }
                    taken
                })
            })
            .collect();
        let mut written = 0u32;
        while Instant::now() < end {
            written += 1;
            writer.picture(800, 600, |light, color| {
                light.fill(written as u8);
                color.fill(written as u8);
            });
            std::thread::sleep(Duration::from_millis(3));
        }
        for reader in readers {
            let taken = reader.join().unwrap();
            assert!(taken > written / 4, "{taken} of {written}");
        }
    }

    #[test]
    fn a_pace_is_kept_from_any_other() {
        for (from, to) in [(72.0, 60.0), (90.0, 60.0), (120.0, 60.0), (60.0, 60.0), (45.0, 60.0), (144.0, 30.0), (60.0, 30.0)] {
            let mut pace = Pace::new(1.0 / to);
            let mut uneven = 0;
            // They never come exactly when they should.
            let taken = (0..(from * 20.0) as usize).filter(|i| {
                uneven = (uneven * 31 + 7) % 11;
                pace.takes(*i as f64 / from + uneven as f64 * 2.0e-4)
            });
            let rate = taken.count() as f64 / 20.0;
            assert!((rate - f64::min(from, to)).abs() < 1.0, "from {from} to {to}: {rate}");
        }
        let mut pace = Pace::new(1.0 / 60.0);
        assert!(pace.takes(1.0) && !pace.takes(1.001) && pace.takes(9.0) && !pace.takes(9.001));
    }
}
