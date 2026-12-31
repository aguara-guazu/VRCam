//! The camera as Windows sees it: a DirectShow source with one output.
//!
//! It is what OBS calls a "video capture device", and what most programs with
//! a list of cameras show in it. Nothing here knows of the game: the pictures
//! are the ones the companion leaves in `shared`.
//!
//! It runs inside other programs, so it never panics on purpose nor waits
//! holding a lock while it calls them.

use crate::picture::{self, FORMATS, Format, Layout, compose};
use crate::shared::{Language, Pace, Picture, Reader, State};
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
use windows::Win32::Media::DirectShow::*;
use windows::Win32::Media::IReferenceClock;
use windows::Win32::Media::KernelStreaming::{IKsPropertySet, IKsPropertySet_Impl};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;
use windows::core::{ComObject, GUID, HRESULT, IUnknownImpl, Interface, OutRef, PCWSTR, PWSTR, Ref, Result, Weak, implement};

pub const CLSID: GUID = GUID::from_u128(0x9fcb7fec_0a87_4fef_93c0_6615f85e3d2d);
pub const NAME: &str = "Nitro Cam";
const PIN_NAME: &str = "Capture";

/// Time from one image to the next, in the units of DirectShow: 60 and 30 a second.
const FASTEST: i64 = 166_667;
const SLOWEST: i64 = 333_333;
/// When nothing changes the image is given again this often: some programs
/// believe that a camera that says nothing is broken.
const REPEAT: Duration = Duration::from_millis(100);
const BUFFERS: i32 = 4;

/// An image it can give, and how often.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Choice {
    format: Format,
    period: i64,
}

impl Choice {
    fn all() -> impl Iterator<Item = Choice> {
        FORMATS.into_iter().map(|format| Choice { format, period: FASTEST })
    }

    fn subtype(&self) -> GUID {
        match self.format.layout {
            Layout::Nv12 => MEDIASUBTYPE_NV12,
            Layout::Yuy2 => MEDIASUBTYPE_YUY2,
        }
    }

    /// What a program describes, if it is one of these.
    ///
    /// # Safety
    /// A null pointer, or one to a type as DirectShow defines it.
    unsafe fn read(from: *const AM_MEDIA_TYPE) -> Option<Choice> {
        let t = unsafe { from.as_ref()? };
        if t.majortype != MEDIATYPE_Video || t.formattype != FORMAT_VideoInfo || t.pbFormat.is_null() || (t.cbFormat as usize) < size_of::<VIDEOINFOHEADER>() {
            return None;
        }
        let info = unsafe { t.pbFormat.cast::<VIDEOINFOHEADER>().read_unaligned() };
        let size = (info.bmiHeader.biWidth, info.bmiHeader.biHeight.checked_abs()?);
        let period = if info.AvgTimePerFrame <= 0 { FASTEST } else { info.AvgTimePerFrame.clamp(FASTEST, SLOWEST) };
        Choice::all().find(|c| c.subtype() == t.subtype && (c.format.width as i32, c.format.height as i32) == size).map(|c| Choice { period, ..c })
    }

    /// Whether it is what a program asked for, which may leave parts open.
    fn suits(&self, t: &AM_MEDIA_TYPE) -> bool {
        let open = |asked: GUID, own: GUID| asked == GUID::zeroed() || asked == own;
        open(t.majortype, MEDIATYPE_Video) && open(t.subtype, self.subtype()) && open(t.formattype, FORMAT_VideoInfo)
    }

    /// Describes it. The memory of what goes inside is of whoever gets it.
    ///
    /// # Safety
    /// A valid place for a type, whose contents are not needed any more.
    unsafe fn write(&self, to: *mut AM_MEDIA_TYPE) -> Result<()> {
        if to.is_null() {
            return Err(E_POINTER.into());
        }
        let Format { width, height, .. } = self.format;
        let bytes = self.format.bytes();
        let whole = RECT { left: 0, top: 0, right: width as i32, bottom: height as i32 };
        let info = VIDEOINFOHEADER {
            rcSource: whole,
            rcTarget: whole,
            dwBitRate: (bytes as i64 * 8 * 10_000_000 / self.period).min(u32::MAX as i64) as u32,
            dwBitErrorRate: 0,
            AvgTimePerFrame: self.period,
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: height as i32,
                biPlanes: 1,
                biBitCount: self.format.bits() as u16,
                biCompression: self.subtype().data1,
                biSizeImage: bytes as u32,
                ..Default::default()
            },
        };
        unsafe {
            let inside = CoTaskMemAlloc(size_of::<VIDEOINFOHEADER>()).cast::<VIDEOINFOHEADER>();
            if inside.is_null() {
                return Err(E_OUTOFMEMORY.into());
            }
            inside.write(info);
            to.write(AM_MEDIA_TYPE {
                majortype: MEDIATYPE_Video,
                subtype: self.subtype(),
                bFixedSizeSamples: true.into(),
                bTemporalCompression: false.into(),
                lSampleSize: bytes as u32,
                formattype: FORMAT_VideoInfo,
                pUnk: ManuallyDrop::new(None),
                cbFormat: size_of::<VIDEOINFOHEADER>() as u32,
                pbFormat: inside.cast(),
            });
        }
        Ok(())
    }

    /// The same, in memory that whoever gets it frees.
    fn describe(&self) -> Result<*mut AM_MEDIA_TYPE> {
        unsafe {
            let to = CoTaskMemAlloc(size_of::<AM_MEDIA_TYPE>()).cast::<AM_MEDIA_TYPE>();
            self.write(to).inspect_err(|_| CoTaskMemFree(Some(to.cast())))?;
            Ok(to)
        }
    }
}

/// Frees what `describe` gave.
unsafe fn free(t: *mut AM_MEDIA_TYPE) {
    unsafe {
        CoTaskMemFree(Some((*t).pbFormat.cast()));
        CoTaskMemFree(Some(t.cast()));
    }
}

fn letters<const N: usize>(text: &str) -> [u16; N] {
    let mut out = [0; N];
    out.iter_mut().take(N - 1).zip(text.encode_utf16()).for_each(|(to, c)| *to = c);
    out
}

/// The program at the other end.
#[derive(Clone)]
struct Joined {
    peer: IPin,
    input: IMemInputPin,
    allocator: IMemAllocator,
    choice: Choice,
}

struct Inner {
    state: FILTER_STATE,
    /// The graph it is in, which it does not hold: the graph holds it.
    graph: *mut c_void,
    name: [u16; 128],
    clock: Option<IReferenceClock>,
    /// What the program chose, if it chose.
    chosen: Option<Choice>,
    joined: Option<Joined>,
    flow: Option<(Arc<Flow>, JoinHandle<()>)>,
}

/// What the camera and its output have in common.
struct Core(Mutex<Inner>);

// The objects of DirectShow inside are made to be used from any thread, and
// they are only touched with the lock.
unsafe impl Send for Core {}
unsafe impl Sync for Core {}

impl Core {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn offered(&self) -> Vec<Choice> {
        let inner = self.lock();
        match inner.joined.as_ref().map(|j| j.choice).or(inner.chosen) {
            Some(only) => vec![only],
            None => Choice::all().collect(),
        }
    }

    /// From still to giving images. The first one goes out right away, for
    /// whoever waits for it to be ready; the others, when it runs.
    fn wake(&self) -> Result<()> {
        let mut inner = self.lock();
        if let (None, Some(joined)) = (&inner.flow, inner.joined.clone()) {
            unsafe { joined.allocator.Commit()? };
            let flow = Arc::new(Flow::default());
            let (own, joined) = (flow.clone(), Shared(joined));
            let thread = std::thread::Builder::new().name("Nitro Cam camera".into()).spawn(move || {
                let joined = joined;
                own.run(&joined.0);
            });
            inner.flow = Some((flow, thread.map_err(|_| E_OUTOFMEMORY)?));
        }
        Ok(())
    }

    fn halt(&self) {
        let (flow, joined) = {
            let mut inner = self.lock();
            inner.state = State_Stopped;
            (inner.flow.take(), inner.joined.clone())
        };
        let Some((flow, thread)) = flow else { return };
        flow.stop.store(true, Ordering::Release);
        flow.changed.notify_all();
        if let Some(joined) = joined {
            // It may be waiting for a place to write.
            let _ = unsafe { joined.allocator.Decommit() };
        }
        let _ = thread.join();
    }

    fn start(&self, start: Option<Start>) {
        if let Some((flow, _)) = &self.lock().flow {
            *flow.start.lock().unwrap_or_else(|e| e.into_inner()) = start;
            flow.changed.notify_all();
        }
    }
}

/// An object of DirectShow, which is made to be used from any thread.
struct Shared<T>(T);
unsafe impl<T> Send for Shared<T> {}
unsafe impl<T> Sync for Shared<T> {}

/// From when its time counts.
struct Start {
    at: i64,
    clock: Option<IReferenceClock>,
    began: Instant,
}

impl Start {
    /// Time since then, by the clock of the graph if there is one.
    fn now(&self) -> i64 {
        self.clock
            .as_ref()
            .and_then(|clock| unsafe { clock.GetTime() }.ok())
            .map_or_else(|| (self.began.elapsed().as_nanos() / 100) as i64, |now| now - self.at)
    }
}

/// The thread that gives the images.
#[derive(Default)]
struct Flow {
    stop: AtomicBool,
    start: Mutex<Option<Start>>,
    changed: Condvar,
}

// Only the clock is not, and it is made for any thread.
unsafe impl Send for Flow {}
unsafe impl Sync for Flow {}

fn own_language() -> Language {
    match unsafe { GetUserDefaultUILanguage() } & 0x3FF {
        0x0A => Language::Spanish,
        0x11 => Language::Japanese,
        _ => Language::English,
    }
}

/// What is being shown.
#[derive(Default)]
struct Shown {
    reader: Reader,
    picture: Picture,
    /// The card that is in `picture`, if it is one.
    card: Option<(State, Language)>,
}

impl Shown {
    /// Brings it up to date, waiting a moment for something new. Says if it changed.
    fn follow(&mut self, pace: &mut Pace, now: f64, late: bool) -> bool {
        let (state, language) = self.reader.look();
        if state == State::Picture {
            let due = self.reader.wait(15) && pace.takes(now);
            if !due && !late && self.card.is_none() {
                self.reader.skip();
                return false;
            }
            if self.reader.take(&mut self.picture) {
                self.card = None;
                return true;
            }
            if self.card.is_none() && !self.picture.nv12.is_empty() {
                return false;
            }
        } else {
            std::thread::sleep(Duration::from_millis(15));
        }
        let card = (state, language.unwrap_or_else(own_language));
        if self.card == Some(card) {
            return false;
        }
        self.picture = picture::card(card.0, card.1);
        self.card = Some(card);
        true
    }
}

impl Flow {
    fn run(&self, to: &Joined) {
        // Without it, what the other end creates here would not work.
        let ready = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        self.images(to);
        if ready {
            unsafe { CoUninitialize() };
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    /// The time for the next image. While it is paused there is only one, of time zero.
    fn time(&self, sent: &mut u32) -> Option<i64> {
        let start = self.start.lock().unwrap_or_else(|e| e.into_inner());
        match &*start {
            Some(start) => Some(start.now()),
            None if *sent == 0 => Some(0),
            None => {
                drop(self.changed.wait_timeout_while(start, Duration::from_millis(200), |s| s.is_none() && !self.stopped()));
                None
            }
        }
    }

    fn images(&self, to: &Joined) {
        let Choice { format, period } = to.choice;
        let mut shown = Shown::default();
        let mut pace = Pace::new(period as f64 * 1.0e-7);
        let began = Instant::now();
        let (mut sent, mut last, mut given) = (0u32, i64::MIN, None::<Instant>);
        while !self.stopped() {
            let Some(_) = self.time(&mut sent) else { continue };
            let late = given.is_none_or(|at| at.elapsed() >= REPEAT);
            if !shown.follow(&mut pace, began.elapsed().as_secs_f64(), late) && !late {
                continue;
            }
            let mut sample = None;
            if unsafe { to.allocator.GetBuffer(&mut sample, None, None, 0) }.is_err() {
                // It is being stopped, or the other end is not ready.
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            let Some(sample) = sample else { continue };
            // After the wait for a place: it is when it goes out.
            let Some(now) = self.time(&mut sent) else { continue };
            let start = now.max(last.saturating_add(1));
            let end = start + period;
            let result = unsafe {
                let size = sample.GetSize();
                let Ok(bytes) = sample.GetPointer() else { continue };
                if bytes.is_null() || size < format.bytes() as i32 {
                    return;
                }
                let around = if shown.card.is_some() { picture::around_card() } else { picture::BLACK };
                compose(&shown.picture, around, format, std::slice::from_raw_parts_mut(bytes, format.bytes()));
                let _ = sample.SetActualDataLength(format.bytes() as i32);
                let _ = sample.SetTime(Some(&start), Some(&end));
                let _ = sample.SetSyncPoint(true);
                let _ = sample.SetPreroll(false);
                let _ = sample.SetDiscontinuity(sent == 0);
                // Called by hand to tell a "no more" from a "yes".
                (Interface::vtable(&to.input).Receive)(to.input.as_raw(), sample.as_raw())
            };
            (last, given, sent) = (start, Some(Instant::now()), sent.saturating_add(1));
            if result != S_OK {
                // It does not want it now: it may be stopping, or ending for good.
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

#[implement(IBaseFilter, IAMFilterMiscFlags)]
pub struct Camera {
    core: Arc<Core>,
    pin: OnceLock<Shared<IPin>>,
}

impl Camera {
    pub fn create() -> Result<IBaseFilter> {
        let core = Arc::new(Core(Mutex::new(Inner { state: State_Stopped, graph: std::ptr::null_mut(), name: letters(NAME), clock: None, chosen: None, joined: None, flow: None })));
        let camera = ComObject::new(Camera { core: core.clone(), pin: OnceLock::new() });
        let filter: IBaseFilter = camera.to_interface();
        let pin: IPin = Output { core, filter: Shared(filter.downgrade()?) }.into();
        let _ = camera.pin.set(Shared(pin));
        Ok(filter)
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        // A program that forgot to stop it.
        self.core.halt();
    }
}

impl Camera {
    fn output(&self) -> Result<IPin> {
        self.pin.get().map(|p| p.0.clone()).ok_or_else(|| E_UNEXPECTED.into())
    }
}

impl IPersist_Impl for Camera_Impl {
    fn GetClassID(&self) -> Result<GUID> {
        Ok(CLSID)
    }
}

impl IMediaFilter_Impl for Camera_Impl {
    fn Stop(&self) -> Result<()> {
        self.core.halt();
        Ok(())
    }

    fn Pause(&self) -> Result<()> {
        self.core.wake()?;
        self.core.start(None);
        self.core.lock().state = State_Paused;
        Ok(())
    }

    fn Run(&self, tstart: i64) -> Result<()> {
        self.core.wake()?;
        let clock = self.core.lock().clock.clone();
        self.core.start(Some(Start { at: tstart, clock, began: Instant::now() }));
        self.core.lock().state = State_Running;
        Ok(())
    }

    fn GetState(&self, _millis: u32) -> Result<FILTER_STATE> {
        Ok(self.core.lock().state)
    }

    fn SetSyncSource(&self, clock: Ref<IReferenceClock>) -> Result<()> {
        let before = std::mem::replace(&mut self.core.lock().clock, clock.cloned());
        drop(before);
        Ok(())
    }

    fn GetSyncSource(&self) -> Result<IReferenceClock> {
        self.core.lock().clock.clone().ok_or_else(|| VFW_E_NO_CLOCK.into())
    }
}

impl IBaseFilter_Impl for Camera_Impl {
    fn EnumPins(&self) -> Result<IEnumPins> {
        Ok(Pins { pin: Shared(self.output()?), done: AtomicBool::new(false) }.into())
    }

    fn FindPin(&self, id: &PCWSTR) -> Result<IPin> {
        let asked = if id.is_null() { return Err(E_POINTER.into()) } else { unsafe { id.to_string() }.unwrap_or_default() };
        if asked == PIN_NAME { self.output() } else { Err(VFW_E_NOT_FOUND.into()) }
    }

    // The interface of Windows says how it is declared.
    #[allow(clippy::not_unsafe_ptr_arg_deref)]
    fn QueryFilterInfo(&self, info: *mut FILTER_INFO) -> Result<()> {
        if info.is_null() {
            return Err(E_POINTER.into());
        }
        let inner = self.core.lock();
        // While it is in the graph, the graph exists.
        let graph = unsafe { IFilterGraph::from_raw_borrowed(&inner.graph) }.cloned();
        unsafe { info.write(FILTER_INFO { achName: inner.name, pGraph: ManuallyDrop::new(graph) }) };
        Ok(())
    }

    fn JoinFilterGraph(&self, graph: Ref<IFilterGraph>, name: &PCWSTR) -> Result<()> {
        let mut inner = self.core.lock();
        inner.graph = graph.as_ref().map_or(std::ptr::null_mut(), |g| g.as_raw());
        if !name.is_null() {
            inner.name = letters(&String::from_utf16_lossy(unsafe { name.as_wide() }));
        }
        Ok(())
    }

    fn QueryVendorInfo(&self) -> Result<PWSTR> {
        Err(E_NOTIMPL.into())
    }
}

impl IAMFilterMiscFlags_Impl for Camera_Impl {
    fn GetMiscFlags(&self) -> u32 {
        AM_FILTER_MISC_FLAGS_IS_SOURCE.0 as u32
    }
}

/// The only output of the camera.
#[implement(IPin, IAMStreamConfig, IKsPropertySet)]
struct Output {
    core: Arc<Core>,
    /// The camera holds its output, and not the other way round.
    filter: Shared<Weak<IBaseFilter>>,
}

impl Output {
    /// Where the images are written: the place of the other end or, if it does
    /// not have one that is enough, a common one.
    fn allocator(input: &IMemInputPin, choice: Choice) -> Result<IMemAllocator> {
        let bytes = choice.format.bytes() as i32;
        let asked = unsafe { input.GetAllocatorRequirements() }.unwrap_or_default();
        let request = ALLOCATOR_PROPERTIES { cBuffers: asked.cBuffers.max(BUFFERS), cbBuffer: asked.cbBuffer.max(bytes), cbAlign: asked.cbAlign.max(1), cbPrefix: asked.cbPrefix.max(0) };
        let agree = |allocator: IMemAllocator| unsafe {
            let given = allocator.SetProperties(&request)?;
            if given.cbBuffer < bytes || given.cBuffers < 1 {
                return Err(windows::core::Error::from(E_FAIL));
            }
            input.NotifyAllocator(&allocator, false)?;
            Ok(allocator)
        };
        unsafe { input.GetAllocator() }.and_then(agree).or_else(|_| agree(unsafe { CoCreateInstance(&CLSID_MemoryAllocator, None, CLSCTX_INPROC_SERVER)? }))
    }
}

impl Output_Impl {
    fn join(&self, peer: &IPin, choice: Choice) -> Result<()> {
        let own: IPin = self.to_object().to_interface();
        let described = choice.describe()?;
        let accepted = unsafe { peer.ReceiveConnection(&own, described) };
        unsafe { free(described) };
        accepted?;
        let joined = peer.cast::<IMemInputPin>().and_then(|input| {
            let allocator = Output::allocator(&input, choice)?;
            Ok(Joined { peer: peer.clone(), input, allocator, choice })
        });
        match joined {
            Ok(joined) => {
                self.core.lock().joined = Some(joined);
                Ok(())
            }
            Err(e) => {
                let _ = unsafe { peer.Disconnect() };
                Err(e)
            }
        }
    }

    fn still(&self) -> Result<()> {
        if self.core.lock().state == State_Stopped { Ok(()) } else { Err(VFW_E_NOT_STOPPED.into()) }
    }
}

impl IPin_Impl for Output_Impl {
    fn Connect(&self, peer: Ref<IPin>, asked: *const AM_MEDIA_TYPE) -> Result<()> {
        let peer = peer.ok()?;
        self.still()?;
        if self.core.lock().joined.is_some() {
            return Err(VFW_E_ALREADY_CONNECTED.into());
        }
        let choices = match unsafe { asked.as_ref() } {
            Some(t) if t.majortype != GUID::zeroed() && t.formattype != GUID::zeroed() => {
                vec![unsafe { Choice::read(asked) }.ok_or(VFW_E_TYPE_NOT_ACCEPTED)?]
            }
            Some(t) => self.core.offered().into_iter().filter(|c| c.suits(t)).collect(),
            None => self.core.offered(),
        };
        if choices.into_iter().any(|choice| self.join(peer, choice).is_ok()) { Ok(()) } else { Err(VFW_E_NO_ACCEPTABLE_TYPES.into()) }
    }

    fn ReceiveConnection(&self, _from: Ref<IPin>, _t: *const AM_MEDIA_TYPE) -> Result<()> {
        // It is an output.
        Err(E_UNEXPECTED.into())
    }

    fn Disconnect(&self) -> Result<()> {
        self.still()?;
        let joined = self.core.lock().joined.take();
        // S_FALSE: there was nothing to disconnect.
        joined.map(drop).ok_or_else(|| S_FALSE.into())
    }

    fn ConnectedTo(&self) -> Result<IPin> {
        self.core.lock().joined.as_ref().map(|j| j.peer.clone()).ok_or_else(|| VFW_E_NOT_CONNECTED.into())
    }

    fn ConnectionMediaType(&self, to: *mut AM_MEDIA_TYPE) -> Result<()> {
        if to.is_null() {
            return Err(E_POINTER.into());
        }
        let choice = self.core.lock().joined.as_ref().map(|j| j.choice);
        match choice {
            Some(choice) => unsafe { choice.write(to) },
            None => {
                unsafe { to.write(AM_MEDIA_TYPE::default()) };
                Err(VFW_E_NOT_CONNECTED.into())
            }
        }
    }

    fn QueryPinInfo(&self, info: *mut PIN_INFO) -> Result<()> {
        if info.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { info.write(PIN_INFO { pFilter: ManuallyDrop::new(self.filter.0.upgrade()), dir: PINDIR_OUTPUT, achName: letters(PIN_NAME) }) };
        Ok(())
    }

    fn QueryDirection(&self) -> Result<PIN_DIRECTION> {
        Ok(PINDIR_OUTPUT)
    }

    fn QueryId(&self) -> Result<PWSTR> {
        const LONG: usize = PIN_NAME.len() + 1;
        unsafe {
            let to = CoTaskMemAlloc(LONG * 2).cast::<u16>();
            if to.is_null() {
                return Err(E_OUTOFMEMORY.into());
            }
            to.copy_from_nonoverlapping(letters::<LONG>(PIN_NAME).as_ptr(), LONG);
            Ok(PWSTR(to))
        }
    }

    fn QueryAccept(&self, t: *const AM_MEDIA_TYPE) -> HRESULT {
        if unsafe { Choice::read(t) }.is_some() { S_OK } else { S_FALSE }
    }

    fn EnumMediaTypes(&self) -> Result<IEnumMediaTypes> {
        Ok(Types { list: self.core.offered(), at: AtomicUsize::new(0) }.into())
    }

    fn QueryInternalConnections(&self, _pins: OutRef<IPin>, _count: *mut u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EndOfStream(&self) -> Result<()> {
        Err(E_UNEXPECTED.into())
    }

    fn BeginFlush(&self) -> Result<()> {
        Err(E_UNEXPECTED.into())
    }

    fn EndFlush(&self) -> Result<()> {
        Err(E_UNEXPECTED.into())
    }

    fn NewSegment(&self, _start: i64, _stop: i64, _rate: f64) -> Result<()> {
        Ok(())
    }
}

impl IAMStreamConfig_Impl for Output_Impl {
    fn SetFormat(&self, t: *const AM_MEDIA_TYPE) -> Result<()> {
        let choice = if t.is_null() { None } else { Some(unsafe { Choice::read(t) }.ok_or(VFW_E_TYPE_NOT_ACCEPTED)?) };
        let graph = {
            let mut inner = self.core.lock();
            let now = inner.joined.as_ref().map(|j| j.choice);
            if inner.state != State_Stopped && now != choice {
                return Err(VFW_E_NOT_STOPPED.into());
            }
            inner.chosen = choice;
            if now.is_none() || now == choice {
                return Ok(());
            }
            unsafe { IFilterGraph::from_raw_borrowed(&inner.graph) }.cloned()
        };
        // Someone is connected already, with another one.
        let own: IPin = self.to_object().to_interface();
        unsafe { graph.ok_or(VFW_E_ALREADY_CONNECTED)?.Reconnect(&own) }
    }

    fn GetFormat(&self) -> Result<*mut AM_MEDIA_TYPE> {
        self.core.offered().first().ok_or(E_UNEXPECTED)?.describe()
    }

    fn GetNumberOfCapabilities(&self, count: *mut i32, size: *mut i32) -> Result<()> {
        if count.is_null() || size.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            count.write(FORMATS.len() as i32);
            size.write(size_of::<VIDEO_STREAM_CONFIG_CAPS>() as i32);
        }
        Ok(())
    }

    fn GetStreamCaps(&self, index: i32, t: *mut *mut AM_MEDIA_TYPE, caps: *mut u8) -> Result<()> {
        if t.is_null() || caps.is_null() {
            return Err(E_POINTER.into());
        }
        if index < 0 {
            return Err(E_INVALIDARG.into());
        }
        // S_FALSE: there are not so many.
        let choice = Choice::all().nth(index as usize).ok_or(S_FALSE)?;
        let size = SIZE { cx: choice.format.width as i32, cy: choice.format.height as i32 };
        let rate = |period: i64| (choice.format.bytes() as i64 * 8 * 10_000_000 / period).min(i32::MAX as i64) as i32;
        let can = VIDEO_STREAM_CONFIG_CAPS {
            guid: FORMAT_VideoInfo,
            InputSize: size,
            MinCroppingSize: size,
            MaxCroppingSize: size,
            CropGranularityX: 1,
            CropGranularityY: 1,
            CropAlignX: 1,
            CropAlignY: 1,
            MinOutputSize: size,
            MaxOutputSize: size,
            OutputGranularityX: 1,
            OutputGranularityY: 1,
            MinFrameInterval: FASTEST,
            MaxFrameInterval: SLOWEST,
            MinBitsPerSecond: rate(SLOWEST),
            MaxBitsPerSecond: rate(FASTEST),
            ..Default::default()
        };
        unsafe {
            t.write(choice.describe()?);
            caps.cast::<VIDEO_STREAM_CONFIG_CAPS>().write_unaligned(can);
        }
        Ok(())
    }
}

/// What the programs ask to know that it is the output of a camera.
impl IKsPropertySet_Impl for Output_Impl {
    fn Set(&self, _set: *const GUID, _id: u32, _instance: *const c_void, _instance_size: u32, _data: *const c_void, _size: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Get(&self, set: *const GUID, id: u32, _instance: *const c_void, _instance_size: u32, data: *mut c_void, size: u32, given: *mut u32) -> Result<()> {
        self.QuerySupported(set, id)?;
        if data.is_null() && given.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            if !given.is_null() {
                given.write(size_of::<GUID>() as u32);
            }
            if !data.is_null() {
                if (size as usize) < size_of::<GUID>() {
                    return Err(E_UNEXPECTED.into());
                }
                data.cast::<GUID>().write_unaligned(PIN_CATEGORY_CAPTURE);
            }
        }
        Ok(())
    }

    fn QuerySupported(&self, set: *const GUID, id: u32) -> Result<u32> {
        const SUPPORTS_GET: u32 = 1;
        const NO_SUCH_SET: HRESULT = HRESULT(0x8007_0492_u32 as i32);
        const NO_SUCH_PROPERTY: HRESULT = HRESULT(0x8007_0490_u32 as i32);
        if unsafe { set.as_ref() } != Some(&AMPROPSETID_Pin) {
            return Err(NO_SUCH_SET.into());
        }
        if id != AMPROPERTY_PIN_CATEGORY.0 as u32 { Err(NO_SUCH_PROPERTY.into()) } else { Ok(SUPPORTS_GET) }
    }
}

#[implement(IEnumPins)]
struct Pins {
    pin: Shared<IPin>,
    done: AtomicBool,
}

impl IEnumPins_Impl for Pins_Impl {
    fn Next(&self, wanted: u32, to: *mut Option<IPin>, given: *mut u32) -> HRESULT {
        if to.is_null() || (given.is_null() && wanted != 1) {
            return E_POINTER;
        }
        let gives = wanted > 0 && !self.done.swap(true, Ordering::Relaxed);
        unsafe {
            if gives {
                to.write(Some(self.pin.0.clone()));
            }
            if !given.is_null() {
                given.write(gives as u32);
            }
        }
        if gives as u32 == wanted { S_OK } else { S_FALSE }
    }

    fn Skip(&self, count: u32) -> Result<()> {
        if count == 0 || (count == 1 && !self.done.swap(true, Ordering::Relaxed)) { Ok(()) } else { Err(S_FALSE.into()) }
    }

    fn Reset(&self) -> Result<()> {
        self.done.store(false, Ordering::Relaxed);
        Ok(())
    }

    fn Clone(&self) -> Result<IEnumPins> {
        Ok(Pins { pin: Shared(self.pin.0.clone()), done: AtomicBool::new(self.done.load(Ordering::Relaxed)) }.into())
    }
}

#[implement(IEnumMediaTypes)]
struct Types {
    list: Vec<Choice>,
    at: AtomicUsize,
}

impl IEnumMediaTypes_Impl for Types_Impl {
    fn Next(&self, wanted: u32, to: *mut *mut AM_MEDIA_TYPE, given: *mut u32) -> HRESULT {
        if to.is_null() || (given.is_null() && wanted != 1) {
            return E_POINTER;
        }
        let from = self.at.load(Ordering::Relaxed);
        let mut count = 0;
        for choice in self.list.iter().skip(from).take(wanted as usize) {
            let Ok(described) = choice.describe() else { break };
            unsafe { to.add(count).write(described) };
            count += 1;
        }
        self.at.store(from + count, Ordering::Relaxed);
        if !given.is_null() {
            unsafe { given.write(count as u32) };
        }
        if count == wanted as usize { S_OK } else { S_FALSE }
    }

    fn Skip(&self, count: u32) -> Result<()> {
        let to = self.at.load(Ordering::Relaxed).saturating_add(count as usize);
        self.at.store(to.min(self.list.len()), Ordering::Relaxed);
        if to <= self.list.len() { Ok(()) } else { Err(S_FALSE.into()) }
    }

    fn Reset(&self) -> Result<()> {
        self.at.store(0, Ordering::Relaxed);
        Ok(())
    }

    fn Clone(&self) -> Result<IEnumMediaTypes> {
        Ok(Types { list: self.list.clone(), at: AtomicUsize::new(self.at.load(Ordering::Relaxed)) }.into())
    }
}
