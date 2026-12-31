//! Reads the strip and the image from the window of the game, and sends the
//! image to the phone.
//!
//! The capture gives each frame inside the graphics card. Only the strip, some
//! hundred pixels, goes to the processor; the image is converted and encoded
//! without leaving the card.

use super::align::Commands;
use super::encoder::{Encoder, Settings, Signal};
use super::math::Quat;
use super::net::Images;
use super::strip::{self, Area, Pixels, Strip, flag};
use super::wire::{self, FrameInfo, video};
use super::{Input, clock};
use crate::capture;
use crate::protocol;
use crate::t;
use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow};
use windows::core::{Interface, Result, factory};

/// Size of the image that is sent: 3:2, as the camera's, and in whole blocks
/// of 16 pixels, which no encoder or decoder has to crop.
pub const WIDTH: u32 = 1152;
pub const HEIGHT: u32 = 768;
const FPS: u32 = 60;
/// Between two images: a little less than their period at 120 a second, because they do
/// not come at an even pace. How many the way can take is up to `flow.rs`.
const LEAST_GAP: f64 = 0.007;
/// How far from its place the strip is looked for.
pub const REACH: u32 = 8;
/// What is read of each frame: where the strip goes and, before it, where a
/// page of a photo starts.
const LOOK_X: u32 = protocol::MARGIN as u32 - REACH;
const LOOK_Y: u32 = strip::Y as u32 - REACH;
const LOOK_WIDTH: u32 = (strip::X + strip::PIXELS) as u32 + REACH - LOOK_X;
const LOOK_HEIGHT: u32 = strip::ROWS as u32 + 2 * REACH;
/// Textures for the encoder: the ones it has inside, the one being drawn and one more.
const RING: usize = 5;
const WINDOW_CHECK: Duration = Duration::from_millis(700);
const REPORT: Duration = Duration::from_millis(1000);
/// The rate goes down to here when the network does not keep up.
const LEAST_BITRATE: u32 = 3_000_000;

/// What is read from the window. The tracking needs the strip even if the
/// phone does not show the image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    pub strip: bool,
    pub video: bool,
}

/// How it is going, for the interface and for the phone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub window: bool,
    pub minimized: bool,
    /// The strip was seen in the last second.
    pub strip: bool,
    pub video: Option<String>,
    pub fps: u32,
    pub error: Option<String>,
}

pub struct Setup {
    pub window_class: String,
    pub window_title: String,
    pub bitrate: u32,
    pub images: Images,
    pub commands: Arc<Mutex<Commands>>,
    pub events: Sender<Input>,
}

enum Message {
    Frame,
    /// With the number of the encoder: what an old one says no longer matters.
    Encoder(u32, Signal),
    Want(Wanted),
    KeyFrame,
    Stop,
}

pub struct Stream {
    tx: Sender<Message>,
    thread: Option<JoinHandle<()>>,
}

impl Stream {
    pub fn start(setup: Setup) -> Stream {
        let (tx, rx) = channel();
        let own = tx.clone();
        let thread = std::thread::spawn(move || {
            capture::init_thread();
            Worker::new(setup, own).run(rx);
        });
        Stream { tx, thread: Some(thread) }
    }

    pub fn want(&self, wanted: Wanted) {
        let _ = self.tx.send(Message::Want(wanted));
    }

    pub fn key_frame(&self) {
        let _ = self.tx.send(Message::KeyFrame);
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.tx.send(Message::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub fn texture(device: &ID3D11Device, width: u32, height: u32, format: DXGI_FORMAT, bind: i32, staging: bool) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: if staging { D3D11_USAGE_STAGING } else { D3D11_USAGE_DEFAULT },
        BindFlags: bind as u32,
        CPUAccessFlags: if staging { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
        MiscFlags: 0,
    };
    let mut out = None;
    unsafe { device.CreateTexture2D(&desc, None, Some(&mut out))? };
    Ok(out.expect("a texture without an error"))
}

pub fn create_device() -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let create = |driver: D3D_DRIVER_TYPE, flags: D3D11_CREATE_DEVICE_FLAG| unsafe {
        let (mut device, mut context) = (None, None);
        D3D11CreateDevice(None, driver, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))?;
        Ok((device.expect("a device without an error"), context.expect("a context without an error")))
    };
    let (device, context) = create(D3D_DRIVER_TYPE_HARDWARE, D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT)
        .or_else(|_: windows::core::Error| create(D3D_DRIVER_TYPE_HARDWARE, D3D11_CREATE_DEVICE_BGRA_SUPPORT))
        .or_else(|_| create(D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT))?;
    // The encoder uses the device from threads of its own.
    if let Ok(shared) = context.cast::<ID3D11Multithread>() {
        unsafe {
            let _ = shared.SetMultithreadProtected(true);
        }
    }
    if let Ok(dxgi) = device.cast::<IDXGIDevice>() {
        // The game keeps the card busy, and this is a moment of work in each frame.
        unsafe {
            let _ = dxgi.SetGPUThreadPriority(7);
        }
    }
    Ok((device, context))
}

/// From the colors of the window to the ones of video, with the size of the video.
pub struct Converter {
    context: ID3D11DeviceContext,
    video: ID3D11VideoContext,
    processor: ID3D11VideoProcessor,
    source: ID3D11Texture2D,
    input: ID3D11VideoProcessorInputView,
    ring: Vec<(ID3D11Texture2D, ID3D11VideoProcessorOutputView)>,
    next: usize,
    size: (u32, u32),
    /// Where the last one was in the capture.
    area: Option<Area>,
}

impl Converter {
    pub fn new(device: &ID3D11Device, context: &ID3D11DeviceContext, size: (u32, u32)) -> Result<Converter> {
        unsafe {
            let maker: ID3D11VideoDevice = device.cast()?;
            let video: ID3D11VideoContext = context.cast()?;
            let rate = DXGI_RATIONAL { Numerator: FPS, Denominator: 1 };
            let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate,
                InputWidth: size.0,
                InputHeight: size.1,
                OutputFrameRate: rate,
                OutputWidth: WIDTH,
                OutputHeight: HEIGHT,
                Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
            };
            let choices = maker.CreateVideoProcessorEnumerator(&content)?;
            let processor = maker.CreateVideoProcessor(&choices, 0)?;
            // The capture may be reused before the card gets to it: a copy of its own.
            let source = texture(device, size.0, size.1, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0, false)?;
            let mut input = None;
            let view = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC { FourCC: 0, ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D, ..Default::default() };
            maker.CreateVideoProcessorInputView(&source, &choices, &view, Some(&mut input))?;
            let ring = (0..RING)
                .map(|_| {
                    let to = texture(device, WIDTH, HEIGHT, DXGI_FORMAT_NV12, D3D11_BIND_RENDER_TARGET.0, false)?;
                    let view = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC { ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, ..Default::default() };
                    let mut output = None;
                    maker.CreateVideoProcessorOutputView(&to, &choices, &view, Some(&mut output))?;
                    Ok((to, output.expect("a view without an error")))
                })
                .collect::<Result<Vec<_>>>()?;
            // Without the "improvements" of the driver, and with the colors said
            // outright: the window has the ones of a computer.
            video.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            video.VideoProcessorSetStreamFrameFormat(&processor, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            match video.cast::<ID3D11VideoContext1>() {
                Ok(video) => {
                    video.VideoProcessorSetStreamColorSpace1(&processor, 0, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709);
                    video.VideoProcessorSetOutputColorSpace1(&processor, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709);
                }
                Err(_) => {
                    // Bits: 2 the matrix of BT.709; 4 and 5 the range, 1 for the one of video.
                    video.VideoProcessorSetStreamColorSpace(&processor, 0, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 1 << 2 });
                    video.VideoProcessorSetOutputColorSpace(&processor, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 1 << 2 | 1 << 4 });
                }
            }
            Ok(Converter { context: context.clone(), video, processor, source, input: input.expect("a view without an error"), ring, next: 0, size, area: None })
        }
    }

    /// Takes a part of a frame and gives it ready for the encoder.
    pub fn convert(&mut self, frame: &ID3D11Texture2D, area: Area) -> Result<ID3D11Texture2D> {
        unsafe {
            let part = D3D11_BOX { left: area.x, top: area.y, front: 0, right: area.x + area.width, bottom: area.y + area.height, back: 1 };
            self.context.CopySubresourceRegion(&self.source, 0, 0, 0, 0, frame, 0, Some(&part));
            let (to, output) = &self.ring[self.next];
            self.next = (self.next + 1) % self.ring.len();
            let mut streams = [D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: ManuallyDrop::new(Some(self.input.clone())), ..Default::default() }];
            let result = self.video.VideoProcessorBlt(&self.processor, output, 0, &streams);
            ManuallyDrop::drop(&mut streams[0].pInputSurface);
            result?;
            let to = to.clone();
            self.area = Some(area);
            Ok(to)
        }
    }
}

impl Area {
    pub fn fits(&self, frame: &ID3D11Texture2D) -> bool {
        let mut whole = D3D11_TEXTURE2D_DESC::default();
        unsafe { frame.GetDesc(&mut whole) };
        self.x + self.width <= whole.Width && self.y + self.height <= whole.Height
    }
}

/// The capture of a window.
pub struct Source {
    hwnd: HWND,
    _item: GraphicsCaptureItem,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    winrt: IDirect3DDevice,
    look: ID3D11Texture2D,
    /// Where the client area starts in the capture, and where the strip was found.
    client: (u32, u32, u32, u32),
    client_at: Instant,
}

impl Source {
    /// `arrived` is called, from another thread, when there is a new frame.
    pub fn open(hwnd: HWND, device: &ID3D11Device, arrived: impl Fn() + Send + Sync + 'static) -> Result<Source> {
        let dxgi: IDXGIDevice = device.cast()?;
        let winrt: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi)? }.cast()?;
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = unsafe { interop.CreateForWindow(hwnd)? };
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 3, size)?;
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            arrived();
            Ok(())
        }))?;
        let session = pool.CreateCaptureSession(&item)?;
        // These do not exist in every version of Windows; the capture works the same.
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false);
        let _ = session.SetMinUpdateInterval(TimeSpan { duration: 50_000 });
        session.StartCapture()?;
        let look = texture(device, LOOK_WIDTH, LOOK_HEIGHT, DXGI_FORMAT_B8G8R8A8_UNORM, 0, true)?;
        Ok(Source { hwnd, _item: item, pool, session, size, winrt, look, client: (0, 0, 0, 0), client_at: Instant::now() - WINDOW_CHECK })
    }

    pub fn alive(&self) -> bool {
        unsafe { IsWindow(Some(self.hwnd)).as_bool() }
    }

    pub fn minimized(&self) -> bool {
        unsafe { IsIconic(self.hwnd).as_bool() }
    }

    pub fn newest(&mut self) -> Result<Option<(Direct3D11CaptureFrame, ID3D11Texture2D)>> {
        let mut newest: Option<Direct3D11CaptureFrame> = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            if let Some(old) = newest.replace(frame) {
                let _ = old.Close();
            }
        }
        let Some(frame) = newest else { return Ok(None) };
        let content = frame.ContentSize()?;
        if content.Width != self.size.Width || content.Height != self.size.Height {
            self.size = content;
            self.client_at = Instant::now() - WINDOW_CHECK;
            let _ = frame.Close();
            self.pool.Recreate(&self.winrt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 3, content)?;
            return Ok(None);
        }
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        let texture = unsafe { access.GetInterface()? };
        Ok(Some((frame, texture)))
    }

    /// Where the client area of the window is in the frames.
    pub fn client(&self) -> Area {
        let (x, y, width, height) = self.client;
        Area { x, y, width, height }
    }

    /// Looks for the strip in a frame. Gives where the client area starts and what it says.
    fn strip(&mut self, context: &ID3D11DeviceContext, frame: &ID3D11Texture2D) -> Result<Option<(u32, u32, Strip)>> {
        Ok(self.look(context, frame, |look| look.strip())?.flatten())
    }

    /// Reads the corner of a frame where the prop writes.
    pub fn look<T>(&mut self, context: &ID3D11DeviceContext, frame: &ID3D11Texture2D, read: impl FnOnce(&Look) -> T) -> Result<Option<T>> {
        if self.client_at.elapsed() >= WINDOW_CHECK {
            self.client_at = Instant::now();
            if let Some((x, y, w, h)) = capture::client_area(self.hwnd) {
                self.client = (x as u32, y as u32, w as u32, h as u32);
            }
        }
        let (width, height) = (self.size.Width.max(0) as u32, self.size.Height.max(0) as u32);
        let (left, top) = (self.client.0 + LOOK_X, self.client.1 + LOOK_Y);
        if left + LOOK_WIDTH > width || top + LOOK_HEIGHT > height {
            return Ok(None);
        }
        unsafe {
            let part = D3D11_BOX { left, top, front: 0, right: left + LOOK_WIDTH, bottom: top + LOOK_HEIGHT, back: 1 };
            context.CopySubresourceRegion(&self.look, 0, 0, 0, 0, frame, 0, Some(&part));
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(&self.look, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let stride = mapped.RowPitch as usize;
            let size = stride * (LOOK_HEIGHT as usize - 1) + LOOK_WIDTH as usize * 4;
            let data = std::slice::from_raw_parts(mapped.pData as *const u8, size);
            let pixels = Pixels { data, width: LOOK_WIDTH as usize, height: LOOK_HEIGHT as usize, stride };
            let found = read(&Look { pixels, left, top, client: self.client() });
            context.Unmap(&self.look, 0);
            Ok(Some(found))
        }
    }
}

/// The corner of a frame.
pub struct Look<'a> {
    pixels: Pixels<'a>,
    /// Where it is in the frame.
    left: u32,
    top: u32,
    /// And the client area of the window.
    pub client: Area,
}

impl Look<'_> {
    /// Where the client area starts, by where the strip is, and what the strip says.
    pub fn strip(&self) -> Option<(u32, u32, Strip)> {
        let (x, y, strip) = self.pixels.find(strip::X - LOOK_X as usize, REACH as usize, REACH as usize)?;
        Some(((self.left + x as u32).checked_sub(strip::X as u32)?, (self.top + y as u32).checked_sub(strip::Y as u32)?, strip))
    }

    /// The window has a page of a photo and not an image.
    pub fn page(&self) -> bool {
        let [v, r, c, m] = protocol::MAGIC;
        let reach = 2 * REACH as usize;
        (0..=reach).any(|y| {
            let row = &self.pixels.data[y * self.pixels.stride..];
            (0..=reach).any(|x| row[x * 4..x * 4 + 3] == [c, r, v] && row[x * 4 + 6] == m)
        })
    }

    /// How much of the band beside an image is black, from 0 to 1. The band is
    /// `width` wide, at the left, or `height` high, at the top; `None` if it is
    /// too thin to say.
    pub fn black(&self, width: u32, height: u32) -> Option<f64> {
        let columns = (self.client.x + width).saturating_sub(self.left).min(LOOK_WIDTH);
        let rows = (self.client.y + height).saturating_sub(self.top).min(LOOK_HEIGHT);
        let (columns, rows) = if columns >= 32 { (columns, LOOK_HEIGHT) } else { (LOOK_WIDTH, rows) };
        if rows < 6 {
            return None;
        }
        let black = (0..rows as usize)
            .flat_map(|y| self.pixels.data[y * self.pixels.stride..][..columns as usize * 4].chunks_exact(4))
            .filter(|p| p[..3].iter().all(|c| *c <= 2))
            .count();
        Some(black as f64 / (rows * columns) as f64)
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

struct Worker {
    setup: Setup,
    tx: Sender<Message>,
    wanted: Wanted,
    device: Option<(ID3D11Device, ID3D11DeviceContext)>,
    source: Option<Source>,
    converter: Option<Converter>,
    encoder: Option<Encoder>,
    /// Counts the encoders there have been.
    generation: u32,
    /// What goes with each image inside the encoder.
    inside: VecDeque<(i64, FrameInfo)>,
    number: u32,
    last_time: i64,
    last_image: f64,
    /// How the phone was turned for the last image it placed the camera for.
    turn: Option<Quat>,
    need_key: bool,
    fresh: bool,
    bitrate: u32,
    slow_at: Instant,
    check_at: Instant,
    /// The video failed: it is not tried again until then.
    video_off: Option<Instant>,
    strip_at: Option<Instant>,
    frames: u32,
    counted_at: Instant,
    report: Report,
}

impl Worker {
    fn new(setup: Setup, tx: Sender<Message>) -> Worker {
        let now = Instant::now();
        Worker {
            bitrate: setup.bitrate,
            setup,
            tx,
            wanted: Wanted::default(),
            device: None,
            source: None,
            converter: None,
            encoder: None,
            generation: 0,
            inside: VecDeque::new(),
            number: 0,
            last_time: 0,
            last_image: 0.0,
            turn: None,
            need_key: true,
            fresh: true,
            slow_at: now,
            check_at: now,
            video_off: None,
            strip_at: None,
            frames: 0,
            counted_at: now,
            report: Report::default(),
        }
    }

    fn run(mut self, rx: Receiver<Message>) {
        loop {
            let wait = if self.wanted == Wanted::default() { Duration::from_secs(2) } else { Duration::from_millis(100) };
            match rx.recv_timeout(wait) {
                Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => return self.stop_video(),
                Ok(Message::Want(wanted)) => {
                    if wanted.video && !self.wanted.video {
                        self.need_key = true;
                        self.fresh = true;
                        self.video_off = None;
                    }
                    if !wanted.video {
                        self.stop_video();
                    }
                    if self.wanted == Wanted::default() {
                        // The first report tells about a whole second of looking.
                        (self.counted_at, self.frames, self.strip_at) = (Instant::now(), 0, None);
                    }
                    self.wanted = wanted;
                    if wanted == Wanted::default() {
                        // Nothing stays open while nobody looks: the capture
                        // draws a border around the window in some versions of Windows.
                        self.source = None;
                        self.device = None;
                        self.report = Report::default();
                    }
                    self.check_at = Instant::now();
                }
                Ok(Message::KeyFrame) => self.need_key = true,
                Ok(Message::Encoder(generation, signal)) if generation == self.generation => {
                    if let Some(encoder) = &mut self.encoder {
                        if let Err(e) = encoder.signal(signal) {
                            self.fail_video(e);
                        }
                    }
                    self.deliver();
                }
                Ok(Message::Encoder(..)) => {}
                Ok(Message::Frame) => {
                    if let Err(e) = self.frame() {
                        // Another size, a lost device: everything is opened again.
                        self.report.error = Some(e.to_string());
                        self.stop_video();
                        self.source = None;
                        self.device = None;
                        self.check_at = Instant::now() + WINDOW_CHECK;
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.tick();
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        if self.wanted != Wanted::default() && now >= self.check_at {
            self.check_at = now + WINDOW_CHECK;
            if self.source.as_ref().is_some_and(|s| !s.alive()) {
                self.source = None;
            }
            if self.source.is_none() {
                self.open();
            }
        }
        if now - self.counted_at >= REPORT {
            let report = Report {
                window: self.source.is_some(),
                minimized: self.source.as_ref().is_some_and(Source::minimized),
                strip: self.strip_at.is_some_and(|at| now - at < REPORT),
                video: self.encoder.as_ref().map(|e| e.name.clone()),
                fps: (self.frames as f64 / (now - self.counted_at).as_secs_f64()).round() as u32,
                error: self.report.error.take(),
            };
            // The images are left out by themselves; smaller ones only help the network.
            if self.setup.images.held().needs_smaller(self.frames) {
                self.lower(now);
            }
            self.frames = 0;
            self.counted_at = now;
            if self.wanted != Wanted::default() {
                let _ = self.setup.events.send(Input::Stream(report.clone()));
            }
            self.report = report;
            // Ten seconds without trouble: a little more is tried.
            if self.bitrate < self.setup.bitrate && now - self.slow_at > Duration::from_secs(10) {
                self.slow_at = now;
                self.set_bitrate((self.bitrate / 10 * 12).min(self.setup.bitrate));
            }
        }
    }

    fn open(&mut self) {
        let Some(hwnd) = capture::find_window(&self.setup.window_class, &self.setup.window_title) else { return };
        let opened = (|| {
            if self.device.is_none() {
                self.device = Some(create_device()?);
            }
            let tx = self.tx.clone();
            Source::open(hwnd, &self.device.as_ref().expect("just created").0, move || {
                let _ = tx.send(Message::Frame);
            })
        })();
        match opened {
            Ok(source) => self.source = Some(source),
            Err(e) => {
                self.device = None;
                self.report.error = Some(t!(
                    "could not start capturing the window: {e}",
                    "no se pudo iniciar la captura de la ventana: {e}",
                    "ウィンドウのキャプチャを開始できませんでした: {e}"
                ));
            }
        }
    }

    fn frame(&mut self) -> Result<()> {
        let (Some(source), Some((_, context))) = (&mut self.source, &self.device) else { return Ok(()) };
        let context = context.clone();
        let Some((frame, texture)) = source.newest()? else { return Ok(()) };
        let arrival = frame.SystemRelativeTime().map(|t| clock::from_system(t.duration)).unwrap_or_else(|_| clock::now());
        // Reading the strip waits for the card, which is busy with the game. The image is
        // almost always where the last one was: it is asked for first, and one wait does for both.
        let early = match &mut self.converter {
            Some(converter) if self.wanted.video && arrival - self.last_image >= LEAST_GAP && self.encoder.as_ref().is_some_and(Encoder::ready) => {
                converter.area.filter(|a| a.fits(&texture)).and_then(|area| Some((area, converter.convert(&texture, area).ok()?)))
            }
            _ => None,
        };
        let found = source.strip(&context, &texture);
        let result = found.and_then(|found| {
            let Some((x, y, strip)) = found else { return Ok(()) };
            self.strip_at = Some(Instant::now());
            let _ = self.setup.events.send(Input::Strip(Box::new(strip.clone()), arrival));
            self.image(&texture, x, y, &strip, arrival, early)
        });
        let _ = frame.Close();
        result
    }

    fn image(&mut self, frame: &ID3D11Texture2D, x: u32, y: u32, strip: &Strip, arrival: f64, early: Option<(Area, ID3D11Texture2D)>) -> Result<()> {
        if !self.wanted.video || strip.image.width < 60 || arrival - self.last_image < LEAST_GAP {
            return Ok(());
        }
        if self.video_off.is_some_and(|until| Instant::now() < until) {
            return Ok(());
        }
        let (device, context) = self.device.clone().expect("there is a frame");
        if self.encoder.is_none() {
            self.generation += 1;
            let (tx, generation) = (self.tx.clone(), self.generation);
            let settings = Settings { width: WIDTH, height: HEIGHT, fps: FPS, bitrate: self.bitrate };
            match Encoder::new(&device, settings, move |signal| {
                let _ = tx.send(Message::Encoder(generation, signal));
            }) {
                Ok(encoder) => self.encoder = Some(encoder),
                Err(e) => {
                    self.fail_video(e);
                    return Ok(());
                }
            }
            (self.need_key, self.fresh) = (true, true);
        }
        if !self.encoder.as_ref().is_some_and(Encoder::ready) || !self.setup.images.room(self.inside.len()) {
            return Ok(());
        }
        let area = Area { x: x + strip.image.x, y: y + strip.image.y, ..strip.image };
        if !area.fits(frame) {
            return Ok(());
        }
        if self.converter.as_ref().is_none_or(|c| c.size != (area.width, area.height)) {
            match Converter::new(&device, &context, (area.width, area.height)) {
                Ok(converter) => self.converter = Some(converter),
                Err(e) => {
                    self.fail_video(e.to_string());
                    return Ok(());
                }
            }
        }
        let ready = match early {
            Some((at, ready)) if at == area => ready,
            _ => self.converter.as_mut().expect("just created").convert(frame, area)?,
        };
        // The image belongs to the command that placed the camera for it.
        if let Some(command) = self.setup.commands.lock().unwrap_or_else(|e| e.into_inner()).find(&strip.place) {
            self.turn = Some(command.turn);
        }
        let time = ((arrival * 1.0e7) as i64).max(self.last_time + 1);
        (self.last_time, self.last_image) = (time, arrival);
        let key = std::mem::take(&mut self.need_key);
        let info = FrameInfo {
            flags: if strip.flags & flag::SELFIE != 0 { video::SELFIE } else { 0 } | if self.turn.is_none() { video::LOOSE } else { 0 },
            number: self.number,
            turn: self.turn.unwrap_or(Quat::IDENTITY),
            focal_mm: strip.focal_mm,
            width: WIDTH as u16,
            height: HEIGHT as u16,
        };
        self.number = self.number.wrapping_add(1);
        self.inside.push_back((time, info));
        if let Err(e) = self.encoder.as_mut().expect("just checked").feed(&ready, time, key) {
            self.fail_video(e);
        }
        self.deliver();
        Ok(())
    }

    /// Sends what the encoder has finished.
    fn deliver(&mut self) {
        while let Some(done) = self.encoder.as_mut().and_then(Encoder::take) {
            // What came before was dropped by the encoder.
            while self.inside.front().is_some_and(|(time, _)| *time < done.time) {
                self.inside.pop_front();
            }
            let Some((_, mut info)) = self.inside.pop_front() else { continue };
            if done.key {
                info.flags |= video::KEY;
                if std::mem::take(&mut self.fresh) {
                    info.flags |= video::CONFIGURATION;
                }
            }
            self.frames += 1;
            if !self.setup.images.push(info.number, done.key, wire::frame(&info, &done.data)) && !self.need_key {
                self.need_key = true;
                self.lower(Instant::now());
            }
        }
    }

    fn lower(&mut self, now: Instant) {
        self.slow_at = now;
        self.set_bitrate((self.bitrate / 4 * 3).max(LEAST_BITRATE.min(self.setup.bitrate)));
    }

    fn set_bitrate(&mut self, bitrate: u32) {
        self.bitrate = bitrate;
        if let Some(encoder) = &mut self.encoder {
            encoder.set_bitrate(bitrate);
        }
    }

    fn stop_video(&mut self) {
        self.encoder = None;
        self.converter = None;
        self.inside.clear();
        self.turn = None;
    }

    fn fail_video(&mut self, why: String) {
        self.stop_video();
        self.report.error = Some(why);
        self.video_off = Some(Instant::now() + Duration::from_secs(5));
    }
}

#[cfg(test)]
mod tests {
    use super::super::encoder::decode::Decoder;
    use super::super::encoder::{SPS, contains};
    use super::*;

    /// A window of colors: a frame around the image that must not be seen, and
    /// four quarters inside, the last one moving.
    fn window(device: &ID3D11Device, area: Area, step: u32) -> ID3D11Texture2D {
        let (width, height) = (area.x * 2 + area.width, area.y + area.height + 9);
        let mut data = vec![0u8; (width * height * 4) as usize];
        for (i, p) in data.chunks_exact_mut(4).enumerate() {
            let (x, y) = (i as u32 % width, i as u32 / width);
            let inside = x >= area.x && y >= area.y && x < area.x + area.width && y < area.y + area.height;
            let (right, below) = (x >= area.x + area.width / 2, y >= area.y + area.height / 2);
            let color: [u8; 3] = match (inside, below, right) {
                (false, ..) => [255, 255, 255],
                (_, false, false) => COLORS[0],
                (_, false, true) => COLORS[1],
                (_, true, false) => COLORS[2],
                _ if (x / 16 + y / 16 + step) % 9 == 0 => [250, 250, 250],
                _ => COLORS[3],
            };
            p.copy_from_slice(&[color[2], color[1], color[0], 255]);
        }
        let to = texture(device, width, height, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_SHADER_RESOURCE.0, false).unwrap();
        unsafe { device.GetImmediateContext().unwrap().UpdateSubresource(&to, 0, None, data.as_ptr().cast(), width * 4, 0) };
        to
    }

    const COLORS: [[u8; 3]; 4] = [[200, 30, 40], [40, 180, 60], [30, 60, 210], [90, 90, 90]];

    /// The color of a point of the decoded image, as a phone would show it.
    fn color(nv12: &[u8], x: usize, y: usize) -> [f64; 3] {
        let (w, h) = (WIDTH as usize, HEIGHT as usize);
        let luma = (nv12[y * w + x] as f64 - 16.0) / 219.0;
        let at = w * h + y / 2 * w + x / 2 * 2;
        let (cb, cr) = ((nv12[at] as f64 - 128.0) / 224.0, (nv12[at + 1] as f64 - 128.0) / 224.0);
        [luma + 1.5748 * cr, luma - 0.187_324 * cb - 0.468_124 * cr, luma + 1.8556 * cb].map(|v| v * 255.0)
    }

    fn check(name: &str, mut encoder: Encoder, device: &ID3D11Device, context: &ID3D11DeviceContext, signals: &Receiver<Signal>) {
        // An odd place, and a size that is not the one of the video.
        let area = Area { x: 38, y: 24, width: 996, height: 664 };
        let mut converter = Converter::new(device, context, (area.width, area.height)).unwrap();
        let mut decoder = Decoder::new(WIDTH, HEIGHT);
        let (mut shown, mut keys, mut late) = (Vec::new(), Vec::new(), 0.0f64);
        for i in 0..24i64 {
            let frame = window(device, area, i as u32);
            let limit = Instant::now() + Duration::from_secs(5);
            while !encoder.ready() {
                assert!(Instant::now() < limit, "{name}: it does not take images");
                if let Ok(signal) = signals.recv_timeout(Duration::from_millis(100)) {
                    encoder.signal(signal).unwrap();
                }
            }
            let started = Instant::now();
            let image = converter.convert(&frame, area).unwrap();
            // The first one, and another one on request.
            encoder.feed(&image, i * 166_667, i == 0 || i == 12).unwrap();
            // It comes out before the next one goes in: nothing is held back.
            let done = loop {
                if let Some(done) = encoder.take() {
                    break done;
                }
                assert!(Instant::now() < limit, "{name}: image {i} does not come out");
                if let Ok(signal) = signals.recv_timeout(Duration::from_millis(100)) {
                    encoder.signal(signal).unwrap();
                }
            };
            if i > 2 {
                late = late.max(started.elapsed().as_secs_f64());
            }
            assert_eq!(done.time, i * 166_667, "{name}");
            if done.key {
                assert!(contains(&done.data, SPS), "{name}: a key frame without its configuration");
                keys.push(i);
            }
            shown.extend(decoder.decode(&done.data, done.time));
        }
        println!("{name}: {} images, key frames {keys:?}, {:.1} ms at most", shown.len(), late * 1000.0);
        assert_eq!(keys, [0, 12], "{name}");
        assert!(shown.len() >= 20, "{name}: only {} images were decoded", shown.len());
        let last = &shown.last().unwrap().1;
        let (w, h) = (WIDTH as usize, HEIGHT as usize);
        for (i, (x, y)) in [(w / 4, h / 4), (w * 3 / 4, h / 4), (w / 4, h * 3 / 4)].into_iter().enumerate() {
            let seen = color(last, x, y);
            let off = (0..3).map(|c| (seen[c] - COLORS[i][c] as f64).abs()).fold(0.0, f64::max);
            assert!(off < 6.0, "{name}: quarter {i} is {seen:?}");
        }
        // Up to the very corner, and nothing of what surrounds it.
        for (x, y, i) in [(1, 1, 0), (w - 2, 1, 1), (1, h - 2, 2)] {
            let seen = color(last, x, y);
            let off = (0..3).map(|c| (seen[c] - COLORS[i][c] as f64).abs()).fold(0.0, f64::max);
            assert!(off < 25.0, "{name}: corner {i} is {seen:?}");
        }
    }

    /// The driver keeps working for a moment after it is told to stop: letting
    /// go of the encoder too soon crashed the app every now and then.
    #[test]
    fn encoder_can_be_closed_while_it_works() {
        for round in 0..6 {
            std::thread::spawn(move || {
                capture::init_thread();
                let (device, context) = create_device().unwrap();
                let area = Area { x: 38, y: 24, width: 996, height: 664 };
                let Ok(mut converter) = Converter::new(&device, &context, (area.width, area.height)) else { return };
                let settings = Settings { width: WIDTH, height: HEIGHT, fps: FPS, bitrate: 20_000_000 };
                let (tx, rx) = channel();
                let mut encoder = Encoder::new(&device, settings, move |s| {
                    let _ = tx.send(s);
                })
                .unwrap();
                let frame = window(&device, area, round);
                for i in 0..(3 + round % 4) as i64 {
                    while !encoder.ready() {
                        encoder.signal(rx.recv_timeout(Duration::from_secs(3)).unwrap()).unwrap();
                    }
                    let image = converter.convert(&frame, area).unwrap();
                    encoder.feed(&image, i * 166_667, i == 0).unwrap();
                }
            })
            .join()
            .unwrap();
        }
    }

    #[test]
    fn image_goes_through_the_encoders_and_back() {
        capture::init_thread();
        let (device, context) = create_device().unwrap();
        if Converter::new(&device, &context, (960, 640)).is_err() {
            eprintln!("This computer has no video converter: the test is skipped.");
            return;
        }
        let settings = Settings { width: WIDTH, height: HEIGHT, fps: FPS, bitrate: 20_000_000 };
        let (tx, rx) = channel();
        let encoder = Encoder::new(&device, settings, move |s| {
            let _ = tx.send(s);
        })
        .unwrap();
        println!("encoder: {}, of the card: {}", encoder.name, encoder.is_hardware());
        check("the preferred one", encoder, &device, &context, &rx);
        let (_tx, rx) = channel();
        check("the one of Windows", Encoder::of_windows(&device, settings).unwrap(), &device, &context, &rx);
    }

    /// Images as the companion sends them, to time the decoder of a phone with
    /// `tools/dev/DecoderTimes.java`: `VRCAM_STREAM=file cargo test a_stream -- --ignored`.
    #[test]
    #[ignore = "writes a file"]
    fn a_stream_for_a_decoder() {
        capture::init_thread();
        let (device, context) = create_device().unwrap();
        let area = Area { x: 38, y: 24, width: 996, height: 664 };
        let mut converter = Converter::new(&device, &context, (area.width, area.height)).unwrap();
        let (tx, rx) = channel();
        let settings = Settings { width: WIDTH, height: HEIGHT, fps: FPS, bitrate: 20_000_000 };
        let mut encoder = Encoder::new(&device, settings, move |s| {
            let _ = tx.send(s);
        })
        .unwrap();
        let mut out = Vec::new();
        for i in 0..240i64 {
            while !encoder.ready() {
                encoder.signal(rx.recv_timeout(Duration::from_secs(3)).unwrap()).unwrap();
            }
            let image = converter.convert(&window(&device, area, i as u32), area).unwrap();
            encoder.feed(&image, i * 166_667, i == 0).unwrap();
            let done = loop {
                if let Some(done) = encoder.take() {
                    break done;
                }
                encoder.signal(rx.recv_timeout(Duration::from_secs(3)).unwrap()).unwrap();
            };
            // Each one with its length in front.
            out.extend((done.data.len() as u32).to_be_bytes());
            out.extend(&done.data);
        }
        std::fs::write(std::env::var("VRCAM_STREAM").unwrap(), out).unwrap();
    }
}
