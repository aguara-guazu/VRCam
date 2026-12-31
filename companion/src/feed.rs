//! What the virtual camera of the PC shows: what the camera of the avatar sees.
//!
//! The picture comes from the window of the game, as everything does here:
//! while a real phone moves the camera, from the place the strip says; without
//! a phone, from the desktop view of the prop, which fills the window with it.
//! It is turned so that it is seen upright, brought to the size of the camera
//! by the graphics card, and left in the memory the camera takes it from
//! (`vrcam_camera::shared`).
//!
//! Nothing is captured while no program uses the camera.

use crate::capture;
use crate::i18n::{self, Lang};
use crate::phone::clock;
use crate::phone::strip::{Area, Strip, flag};
use crate::phone::stream::{Source, create_device, texture};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use vrcam_camera::shared::{HEIGHT, Language, Pace, State, WIDTH, Writer};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{PCSTR, Result, s};

const FPS: f64 = 60.0;
const WINDOW_CHECK: Duration = Duration::from_millis(500);
/// Without a new picture for longer than this, the last one is not shown any more.
const HOLD: Duration = Duration::from_millis(1000);
/// Time it is given to have the first one before saying what is missing.
const PATIENCE: Duration = Duration::from_millis(2500);
/// And if everything seems to be there.
const MORE_PATIENCE: Duration = Duration::from_secs(8);
/// How long the window takes to change after the prop says that it did.
const CHANGE: Duration = Duration::from_millis(150);
/// The prop is asked again for its view after this.
const ASK_AGAIN: Duration = Duration::from_secs(2);
/// How much of the band beside the image has to be black to believe that the
/// window has the image. Not all: a counter of frames may be written on it.
const BLACK: f64 = 0.7;
/// The shape of the image.
const SHAPE: f64 = 1.5;

/// What the prop says of itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Game {
    /// The camera is on. `None` if the avatar did not say.
    pub camera: Option<bool>,
    /// A real phone moves it.
    pub phone: bool,
    /// Its desktop view is on.
    pub view: bool,
}

/// The desktop view of the prop, which is borrowed while a program looks at
/// the virtual camera: what was turned on from here is turned off after.
#[derive(Default)]
pub struct View {
    /// The avatar in use, and the ones that have it on because of this.
    avatar: String,
    borrowed: BTreeSet<String>,
    /// What the avatar said of it.
    said: Option<bool>,
    /// The user turned it off meanwhile, and that is respected.
    refused: bool,
    ask_at: Option<Instant>,
}

impl View {
    /// Another avatar, or the same one again.
    pub fn avatar(&mut self, id: &str) {
        self.avatar = id.to_owned();
        (self.said, self.refused, self.ask_at) = (None, false, None);
    }

    pub fn reported(&mut self, on: bool) {
        if !on && self.said == Some(true) && self.borrowed.remove(&self.avatar) {
            self.refused = true;
        }
        self.said = Some(on);
    }

    /// As far as it is known. A prop that was asked and says nothing already had it on.
    pub fn on(&self) -> bool {
        self.said.unwrap_or_else(|| self.borrowed.contains(&self.avatar))
    }

    /// What the prop has to be asked for now, if anything. `possible` if the
    /// window can have it: the camera is on and no phone moves it.
    pub fn wanted(&mut self, now: Instant, watched: bool, possible: bool) -> Option<bool> {
        if !watched {
            (self.refused, self.ask_at) = (false, None);
            return (self.said == Some(true) && self.borrowed.remove(&self.avatar)).then_some(false);
        }
        if !possible || self.refused || self.said == Some(true) || self.ask_at.is_some_and(|at| now < at) {
            return None;
        }
        self.ask_at = Some(now + ASK_AGAIN);
        self.borrowed.insert(self.avatar.clone());
        Some(true)
    }
}

enum Message {
    Frame,
    Game(Game),
    Stop,
}

/// The feed of the virtual camera, for as long as this exists.
pub struct Feed {
    tx: Sender<Message>,
    watched: Arc<AtomicBool>,
    state: Arc<AtomicU32>,
    thread: Option<JoinHandle<()>>,
    told: Game,
}

impl Feed {
    pub fn start(window_class: &str, window_title: &str) -> Result<Feed> {
        let writer = Writer::open()?;
        let (tx, rx) = channel();
        let watched = Arc::new(AtomicBool::new(false));
        let state = Arc::new(AtomicU32::new(State::Starting as u32));
        let (own, seen, says, window) = (tx.clone(), watched.clone(), state.clone(), (window_class.to_owned(), window_title.to_owned()));
        let thread = std::thread::spawn(move || {
            capture::init_thread();
            Worker::new(writer, own, seen, says, window).run(rx);
        });
        Ok(Feed { tx, watched, state, thread: Some(thread), told: Game::default() })
    }

    /// How the prop is now.
    pub fn game(&mut self, game: Game) {
        if self.told != game {
            self.told = game;
            let _ = self.tx.send(Message::Game(game));
        }
    }

    /// Some program is using the camera.
    pub fn watched(&self) -> bool {
        self.watched.load(Ordering::Relaxed)
    }

    /// What it shows.
    pub fn state(&self) -> State {
        State::from(self.state.load(Ordering::Relaxed))
    }
}

impl Drop for Feed {
    fn drop(&mut self) {
        let _ = self.tx.send(Message::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Which way is up in the image, as the prop decides it (`VRCAM_TURN_ANGLE`
/// and `VRCAM_TURN_FLAT`): quarters clockwise that leave it upright.
#[derive(Default)]
struct Upright(u8);

impl Upright {
    fn follow(&mut self, strip: &Strip) -> u8 {
        let axis = |v| strip.camera.turn.rotate(v)[1];
        let (x, y) = (axis([1.0, 0.0, 0.0]), axis([0.0, 1.0, 0.0]));
        // The strip gives the axes of the lens; a selfie looks the other way.
        let x = if strip.flags & flag::SELFIE != 0 { -x } else { x };
        let quarters = (-x).atan2(y).to_degrees() / 90.0;
        let away = quarters - self.0 as f64;
        if x.hypot(y) > 0.42 && (away - 4.0 * (away / 4.0).round()).abs() > 55.0 / 90.0 {
            self.0 = quarters.round().rem_euclid(4.0) as u8;
        }
        self.0
    }
}

/// The part of the desktop view that is taken: the image is fitted in the
/// middle of the window, lying down or standing up. In a window wider than the
/// image both are inside of its middle; in another, only the whole has them.
fn middle(client: Area) -> Area {
    let width = (client.height as f64 * SHAPE).round() as u32;
    if client.width > width { Area { x: client.x + (client.width - width) / 2, width, ..client } } else { client }
}

/// The size of the picture, even and as large as it fits.
fn fitted(width: u32, height: u32) -> (u32, u32) {
    let part = (WIDTH as f64 / width as f64).min(HEIGHT as f64 / height as f64);
    let even = |v: u32, most: usize| ((v as f64 * part / 2.0).round() as u32 * 2).clamp(2, most as u32);
    (even(width, WIDTH), even(height, HEIGHT))
}

const SHADER: &str = r#"
cbuffer Frame : register(b0)
{
    float4 Part;   // of the frame: x, y, width, height
    float4 About;  // size of the frame; quarters clockwise; not used
    float4 To;     // size of what is drawn
};
Texture2D<float4> Seen : register(t0);
SamplerState Smooth : register(s0);

float4 corner(uint id : SV_VertexID) : SV_Position { return float4(id == 2 ? 3.0 : -1.0, id == 1 ? 3.0 : -1.0, 0.0, 1.0); }

float3 tap(float2 at) { return Seen.SampleLevel(Smooth, clamp(at, Part.xy + 0.5, Part.xy + Part.zw - 0.5) / About.xy, 0).rgb; }

// Catmull-Rom, which keeps the detail when it is enlarged, in nine taps.
float3 taken(float2 at)
{
    float2 c = floor(at - 0.5) + 0.5, f = at - c;
    float2 a = f * (-0.5 + f * (1.0 - 0.5 * f)), b = 1.0 + f * f * (1.5 * f - 2.5), d = f * (0.5 + f * (2.0 - 1.5 * f)), e = f * f * (0.5 * f - 0.5);
    float2 m = b + d, l = c - 1.0, r = c + 2.0, k = c + d / m;
    return saturate((tap(float2(l.x, l.y)) * a.x + tap(float2(k.x, l.y)) * m.x + tap(float2(r.x, l.y)) * e.x) * a.y
        + (tap(float2(l.x, k.y)) * a.x + tap(float2(k.x, k.y)) * m.x + tap(float2(r.x, k.y)) * e.x) * m.y
        + (tap(float2(l.x, r.y)) * a.x + tap(float2(k.x, r.y)) * m.x + tap(float2(r.x, r.y)) * e.x) * e.y);
}

float3 upright(float2 at)
{
    // As VRCamTurnedUV, with y downwards.
    float2 v = at / To.xy;
    int turn = (int)About.z;
    v = turn == 1 ? float2(v.y, 1.0 - v.x) : turn == 2 ? 1.0 - v : turn == 3 ? float2(1.0 - v.y, v.x) : v;
    return taken(Part.xy + v * Part.zw);
}

static const float3 LIGHT = float3(0.2126, 0.7152, 0.0722);

float light(float4 at : SV_Position) : SV_Target { return (16.0 + 219.0 * dot(upright(at.xy), LIGHT)) / 255.0; }

float2 color(float4 at : SV_Position) : SV_Target
{
    float3 c = upright(at.xy);
    return (128.0 + 224.0 * (c.br - dot(c, LIGHT)) / float2(1.8556, 1.5748)) / 255.0;
}
"#;

fn compile(entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    let mut code: Option<ID3DBlob> = None;
    unsafe {
        D3DCompile(SHADER.as_ptr().cast(), SHADER.len(), PCSTR::null(), None, None, entry, target, 0, 0, &mut code, None)?;
        let code = code.expect("code without an error");
        Ok(std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize()).to_vec())
    }
}

/// One of the two parts of a picture: where it is drawn, and where it is read.
struct Plane {
    to: ID3D11Texture2D,
    view: ID3D11RenderTargetView,
    copy: ID3D11Texture2D,
    size: (u32, u32),
}

impl Plane {
    fn new(device: &ID3D11Device, size: (u32, u32), format: DXGI_FORMAT) -> Result<Plane> {
        let to = texture(device, size.0, size.1, format, D3D11_BIND_RENDER_TARGET.0, false)?;
        let mut view = None;
        unsafe { device.CreateRenderTargetView(&to, None, Some(&mut view))? };
        Ok(Plane { to, view: view.expect("a view without an error"), copy: texture(device, size.0, size.1, format, 0, true)?, size })
    }
}

/// Turns a part of a frame into the picture of the camera.
struct Painter {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    vertex: ID3D11VertexShader,
    shaders: [ID3D11PixelShader; 2],
    constants: ID3D11Buffer,
    smooth: ID3D11SamplerState,
    planes: Option<[Plane; 2]>,
}

impl Painter {
    fn new(device: &ID3D11Device, context: &ID3D11DeviceContext) -> Result<Painter> {
        unsafe {
            let mut vertex = None;
            device.CreateVertexShader(&compile(s!("corner"), s!("vs_5_0"))?, None, Some(&mut vertex))?;
            let pixel = |entry| {
                let mut shader = None;
                device.CreatePixelShader(&compile(entry, s!("ps_5_0"))?, None, Some(&mut shader))?;
                Ok::<_, windows::core::Error>(shader.expect("a shader without an error"))
            };
            let mut constants = None;
            let about = D3D11_BUFFER_DESC { ByteWidth: 48, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
            device.CreateBuffer(&about, None, Some(&mut constants))?;
            let mut smooth = None;
            let clamp = D3D11_TEXTURE_ADDRESS_CLAMP;
            let linear = D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: clamp, AddressV: clamp, AddressW: clamp, ..Default::default() };
            device.CreateSamplerState(&linear, Some(&mut smooth))?;
            Ok(Painter {
                device: device.clone(),
                context: context.clone(),
                vertex: vertex.expect("a shader without an error"),
                shaders: [pixel(s!("light"))?, pixel(s!("color"))?],
                constants: constants.expect("a buffer without an error"),
                smooth: smooth.expect("a sampler without an error"),
                planes: None,
            })
        }
    }

    /// Leaves in the memory of the camera that part of the frame, turned those
    /// quarters clockwise.
    fn paint(&mut self, frame: &ID3D11Texture2D, part: Area, quarters: u8, writer: &Writer) -> Result<()> {
        let (width, height) = if quarters & 1 == 0 { fitted(part.width, part.height) } else { fitted(part.height, part.width) };
        if self.planes.as_ref().is_none_or(|[light, _]| light.size != (width, height)) {
            let light = Plane::new(&self.device, (width, height), DXGI_FORMAT_R8_UNORM)?;
            self.planes = Some([light, Plane::new(&self.device, (width / 2, height / 2), DXGI_FORMAT_R8G8_UNORM)?]);
        }
        let planes = self.planes.as_ref().expect("just created");
        let c = &self.context;
        unsafe {
            let mut whole = D3D11_TEXTURE2D_DESC::default();
            frame.GetDesc(&mut whole);
            let mut seen = None;
            self.device.CreateShaderResourceView(frame, None, Some(&mut seen))?;
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.vertex, None);
            c.PSSetShaderResources(0, Some(&[seen]));
            c.PSSetSamplers(0, Some(&[Some(self.smooth.clone())]));
            c.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            for (plane, shader) in planes.iter().zip(&self.shaders) {
                let (w, h) = (plane.size.0 as f32, plane.size.1 as f32);
                let constants = [
                    [part.x as f32, part.y as f32, part.width as f32, part.height as f32],
                    [whole.Width as f32, whole.Height as f32, quarters as f32, 0.0],
                    [w, h, 0.0, 0.0],
                ];
                c.UpdateSubresource(&self.constants, 0, None, constants.as_ptr().cast(), 0, 0);
                c.OMSetRenderTargets(Some(&[Some(plane.view.clone())]), None);
                c.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: w, Height: h, MaxDepth: 1.0, ..Default::default() }]));
                c.PSSetShader(shader, None);
                c.Draw(3, 0);
            }
            // The frame goes back to the capture: nothing keeps it.
            c.OMSetRenderTargets(None, None);
            c.PSSetShaderResources(0, Some(&[None]));
            for plane in planes {
                c.CopyResource(&plane.copy, &plane.to);
            }
            let map = |plane: &Plane| {
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                c.Map(&plane.copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).map(|_| mapped)
            };
            let first = map(&planes[0])?;
            let second = map(&planes[1]).inspect_err(|_| c.Unmap(&planes[0].copy, 0))?;
            let wide = width as usize;
            let copy = |to: &mut [u8], from: &D3D11_MAPPED_SUBRESOURCE| {
                for (y, row) in to.chunks_exact_mut(wide).enumerate() {
                    row.copy_from_slice(std::slice::from_raw_parts(from.pData.cast::<u8>().add(y * from.RowPitch as usize), wide));
                }
            };
            writer.picture(wide, height as usize, |light, color| {
                copy(light, &first);
                copy(color, &second);
            });
            planes.iter().for_each(|plane| c.Unmap(&plane.copy, 0));
        }
        Ok(())
    }
}

struct Worker {
    writer: Writer,
    tx: Sender<Message>,
    watched: Arc<AtomicBool>,
    says: Arc<AtomicU32>,
    window: (String, String),
    game: Game,
    /// Since when the window should have the desktop view.
    viewed: Option<Instant>,
    device: Option<(ID3D11Device, ID3D11DeviceContext)>,
    source: Option<Source>,
    painter: Option<Painter>,
    upright: Upright,
    pace: Pace,
    check_at: Instant,
    /// Since when a program looks, and when it last got a picture.
    since: Instant,
    shown: Option<Instant>,
    /// Nothing is worth trying before then: something failed.
    rest_until: Option<Instant>,
}

impl Worker {
    fn new(writer: Writer, tx: Sender<Message>, watched: Arc<AtomicBool>, says: Arc<AtomicU32>, window: (String, String)) -> Worker {
        let now = Instant::now();
        Worker {
            writer,
            tx,
            watched,
            says,
            window,
            game: Game::default(),
            viewed: None,
            device: None,
            source: None,
            painter: None,
            upright: Upright::default(),
            pace: Pace::new(1.0 / FPS),
            check_at: now,
            since: now,
            shown: None,
            rest_until: None,
        }
    }

    fn run(mut self, rx: Receiver<Message>) {
        loop {
            self.tick();
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Message::Game(game)) => {
                    let viewing = game.camera == Some(true) && game.view && !game.phone;
                    self.viewed = viewing.then(|| self.viewed.unwrap_or_else(Instant::now));
                    self.game = game;
                }
                Ok(Message::Frame) => {
                    if self.frame().is_err() {
                        // Another size, a lost device: everything is opened again.
                        self.close();
                        self.rest_until = Some(Instant::now() + WINDOW_CHECK);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    fn close(&mut self) {
        (self.source, self.painter, self.device) = (None, None, None);
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let watched = self.writer.watched();
        if self.watched.swap(watched, Ordering::Relaxed) != watched {
            (self.since, self.shown, self.check_at) = (now, None, now);
            if !watched {
                self.close();
            }
        }
        if watched && now >= self.check_at && self.rest_until.is_none_or(|until| now >= until) {
            self.check_at = now + WINDOW_CHECK;
            if self.source.as_ref().is_some_and(|s| !s.alive()) {
                self.source = None;
            }
            if self.source.is_none() && self.open().is_err() {
                self.close();
                self.rest_until = Some(now + 4 * WINDOW_CHECK);
            }
        }
        let language = match i18n::lang() {
            Lang::En => Language::English,
            Lang::Es => Language::Spanish,
            Lang::Ja => Language::Japanese,
        };
        let state = self.state(now);
        self.says.store(state as u32, Ordering::Relaxed);
        self.writer.say(state, language);
    }

    fn open(&mut self) -> Result<()> {
        let Some(hwnd) = capture::find_window(&self.window.0, &self.window.1) else { return Ok(()) };
        if self.device.is_none() {
            self.device = Some(create_device()?);
        }
        let (device, context) = self.device.as_ref().expect("just created");
        if self.painter.is_none() {
            self.painter = Some(Painter::new(device, context)?);
        }
        let tx = self.tx.clone();
        self.source = Some(Source::open(hwnd, device, move || {
            let _ = tx.send(Message::Frame);
        })?);
        Ok(())
    }

    /// What whoever looks has to know now.
    fn state(&self, now: Instant) -> State {
        if !self.watched.load(Ordering::Relaxed) {
            return State::Starting;
        }
        let Some(source) = &self.source else {
            return if self.rest_until.is_some_and(|until| now < until) { State::Starting } else { State::NoGame };
        };
        if source.minimized() {
            return State::Minimized;
        }
        if self.shown.is_some_and(|at| now - at < HOLD) {
            return State::Picture;
        }
        let waited = now - self.shown.map_or(self.since, |at| at.max(self.since));
        match self.game {
            _ if self.shown.is_none() && waited < PATIENCE => State::Starting,
            Game { camera: Some(true), view: false, phone: false } => State::ViewOff,
            Game { camera: Some(true), .. } if waited < MORE_PATIENCE => State::Starting,
            _ => State::CameraOff,
        }
    }

    fn frame(&mut self) -> Result<()> {
        let (Some(source), Some(painter), Some((_, context))) = (&mut self.source, &mut self.painter, &self.device) else { return Ok(()) };
        let Some((frame, texture)) = source.newest()? else { return Ok(()) };
        let result = (|| {
            if !self.pace.takes(clock::now()) {
                return Ok(());
            }
            let viewing = self.viewed.is_some_and(|at| at.elapsed() >= CHANGE);
            let wanted = source.look(context, &texture, |look| {
                if let Some((x, y, strip)) = look.strip() {
                    // Without a place there is a page of a photo in it.
                    let part = (strip.image.width >= 60).then(|| Area { x: x + strip.image.x, y: y + strip.image.y, ..strip.image });
                    return Wanted::from(part, self.upright.follow(&strip));
                }
                if !viewing {
                    return Wanted::Nothing;
                }
                if look.page() {
                    return Wanted::Same;
                }
                let part = middle(look.client);
                let high = (look.client.width as f64 / SHAPE).round() as u32;
                let band = look.black((look.client.width - part.width) / 2, look.client.height.saturating_sub(high) / 2);
                // The game and what it says do not change at once: for a moment the
                // window may have what the user sees, which nobody else has to see.
                if band.is_none_or(|black| black >= BLACK) { Wanted::Part(part, 0) } else { Wanted::Nothing }
            })?;
            match wanted.unwrap_or(Wanted::Nothing) {
                Wanted::Part(part, quarters) if part.fits(&texture) => {
                    painter.paint(&texture, part, quarters, &self.writer)?;
                    self.shown = Some(Instant::now());
                }
                // The last one stays.
                Wanted::Same => self.shown = self.shown.map(|_| Instant::now()),
                _ => {}
            }
            Ok(())
        })();
        let _ = frame.Close();
        result
    }
}

/// What to do with a frame.
enum Wanted {
    /// That part of it is the image, to be turned those quarters.
    Part(Area, u8),
    /// It has a page of a photo: the image is the one there was.
    Same,
    Nothing,
}

impl Wanted {
    fn from(part: Option<Area>, quarters: u8) -> Wanted {
        part.map_or(Wanted::Same, |part| Wanted::Part(part, quarters))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{App, Options, PARAM_PREFIX};
    use crate::config::Config;
    use crate::osc::{Arg, Link, Message as Osc};
    use crate::phone::math::{Placement, Pose, Quat, V3, dot, sub};
    use crate::phone::sim::{self, Drawn, Sim, World};
    use crate::phone::strip::tests::sample;
    use crate::status::{Action, Light, Status};
    use std::sync::Mutex;
    use vrcam_camera::shared::{Picture, Reader};
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;

    /// The names of the memory are of the whole session.
    static ALONE: Mutex<()> = Mutex::new(());

    #[test]
    fn the_desktop_view_is_borrowed() {
        let (mut view, start) = (View::default(), Instant::now());
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        view.avatar("one");
        view.reported(false);
        // Only while someone looks and the camera is on, and not all the time.
        assert_eq!(view.wanted(at(0), false, true), None);
        assert_eq!(view.wanted(at(0), true, false), None);
        assert_eq!(view.wanted(at(0), true, true), Some(true));
        assert_eq!(view.wanted(at(1), true, true), None);
        assert_eq!(view.wanted(at(3), true, true), Some(true));
        assert!(!view.on());
        view.reported(true);
        assert!(view.on() && view.wanted(at(9), true, true).is_none());
        // It is given back once, and that is not the user turning it off.
        assert_eq!(view.wanted(at(10), false, true), Some(false));
        view.reported(false);
        assert_eq!(view.wanted(at(11), false, true), None);
        assert_eq!(view.wanted(at(12), true, true), Some(true));
        view.reported(true);
        // The user turns it off: it stays so until the program stops looking.
        view.reported(false);
        assert_eq!(view.wanted(at(20), true, true), None);
        assert_eq!(view.wanted(at(21), false, true), None);
        assert_eq!(view.wanted(at(22), true, true), Some(true));
        view.reported(true);
        // With another avatar, which has it on because the user wants so.
        view.avatar("two");
        view.reported(true);
        assert_eq!(view.wanted(at(30), false, true), None);
        // The first one gets it back when it is in use again.
        view.avatar("one");
        assert_eq!(view.wanted(at(31), false, true), None);
        view.reported(true);
        assert_eq!(view.wanted(at(32), false, true), Some(false));
        // One that does not say how it is had it on already: it is not turned off.
        view.avatar("three");
        assert_eq!(view.wanted(at(40), true, true), Some(true));
        assert!(view.on());
        assert_eq!(view.wanted(at(41), false, true), None);
    }

    #[test]
    fn the_image_is_turned_as_the_prop_does() {
        let strip = |yaw: f64, pitch: f64, roll: f64, flags: u32| {
            let mut strip = sample();
            strip.camera.turn = Quat::from_unity_angles(yaw, pitch, roll);
            strip.flags = flags as _;
            strip
        };
        let mut upright = Upright::default();
        assert_eq!(upright.follow(&strip(30.0, 10.0, 0.0, 0)), 0);
        // It needs more than half of the way, and then the same to come back.
        assert_eq!(upright.follow(&strip(30.0, 10.0, 50.0, 0)), 0);
        let quarter = upright.follow(&strip(30.0, 10.0, 60.0, 0));
        assert!(quarter == 1 || quarter == 3);
        assert_eq!(upright.follow(&strip(30.0, 10.0, 40.0, 0)), quarter);
        assert_eq!(upright.follow(&strip(30.0, 10.0, 30.0, 0)), 0);
        assert_eq!(Upright::default().follow(&strip(0.0, 0.0, 180.0, 0)), 2);
        assert_eq!(Upright::default().follow(&strip(0.0, 0.0, -90.0, 0)), 4 - quarter);
        // Looking straight down nothing says which way is up.
        assert_eq!(upright.follow(&strip(0.0, 80.0, 90.0, 0)), 0);
        // The image of a selfie needs the opposite turn.
        assert_eq!(Upright::default().follow(&strip(0.0, 0.0, 90.0, flag::SELFIE as u32)), 4 - quarter);
    }

    #[test]
    fn a_part_of_the_window_becomes_the_picture() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(middle(Area { x: 8, y: 31, width: 1920, height: 1080 }), Area { x: 158, y: 31, width: 1620, height: 1080 });
        assert_eq!(middle(Area { x: 0, y: 0, width: 1000, height: 900 }), Area { x: 0, y: 0, width: 1000, height: 900 });
        assert_eq!((fitted(1044, 696), fitted(696, 1044), fitted(3000, 2000), fitted(1000, 900)), ((1620, 1080), (720, 1080), (1620, 1080), (1200, 1080)));
        capture::init_thread();
        // The same with and without a graphics card.
        let (mut device, mut context) = (None, None);
        unsafe { D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context)).unwrap() };
        let (device, context) = (device.unwrap(), context.unwrap());
        // White around, and inside a red, a green, a blue and a gray quarter.
        let (width, height, part) = (640u32, 400u32, Area { x: 80, y: 40, width: 480, height: 320 });
        let colors = [[0u8, 0, 255, 255], [0, 255, 0, 255], [255, 0, 0, 255], [128, 128, 128, 255]];
        let pixels: Vec<u8> = (0..width * height)
            .flat_map(|i| {
                let (x, y) = ((i % width).wrapping_sub(part.x), (i / width).wrapping_sub(part.y));
                if x >= part.width || y >= part.height { [255; 4] } else { colors[(y / 160 * 2 + x / 240) as usize] }
            })
            .collect();
        let frame = texture(&device, width, height, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_SHADER_RESOURCE.0, false).unwrap();
        unsafe { context.UpdateSubresource(&frame, 0, None, pixels.as_ptr().cast(), width * 4, 0) };
        let (writer, mut reader, mut picture) = (Writer::open().unwrap(), Reader::default(), Picture::default());
        let mut painter = Painter::new(&device, &context).unwrap();
        // Light, blue and red of each, as video has them (BT.709).
        let as_video = [[63u8, 102, 240], [173, 42, 26], [32, 240, 118], [126, 128, 128]];
        for (quarters, order) in [(0u8, [0usize, 1, 2, 3]), (1, [2, 0, 3, 1]), (2, [3, 2, 1, 0]), (3, [1, 3, 0, 2])] {
            painter.paint(&frame, part, quarters, &writer).unwrap();
            reader.look();
            assert!(reader.take(&mut picture));
            let (w, h) = if quarters & 1 == 0 { (1620, 1080) } else { (720, 1080) };
            assert_eq!((picture.width, picture.height), (w, h));
            // The corners too: nothing of what is around comes in.
            for (place, color) in order.into_iter().enumerate() {
                let (right, low) = (place & 1, place >> 1);
                for (x, y) in [(w / 4 + right * w / 2, h / 4 + low * h / 2), (right * (w - 1), low * (h - 1))] {
                    let c = w * h + y / 2 * w + (x & !1);
                    let seen = [picture.nv12[y * w + x], picture.nv12[c], picture.nv12[c + 1]];
                    assert!(seen.iter().zip(as_video[color]).all(|(a, b)| a.abs_diff(b) <= 1), "{quarters} quarters, {place}: {seen:?} and not {:?}", as_video[color]);
                }
            }
        }
    }

    /// Where a point is in the picture of a camera that is held upright, if
    /// it is lying down or standing up.
    fn seen(at: V3, yaw: f64, focal: f64, standing: bool, point: V3) -> [f64; 2] {
        let local = Quat::yaw(yaw).inverse().rotate(sub(point, at));
        let (half, tall) = if standing { (12.0 / focal, 18.0 / focal) } else { (18.0 / focal, 12.0 / focal) };
        let z = dot(local, [0.0, 0.0, 1.0]);
        [0.5 + local[0] / z / half / 2.0, 0.5 - local[1] / z / tall / 2.0]
    }

    /// From the window of the simulated game to whoever uses the camera, with
    /// the whole app in the middle.
    #[test]
    #[ignore = "opens a window for twenty seconds"]
    fn another_program_sees_what_the_camera_sees() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        capture::init_process();
        let dir = std::env::temp_dir().join(format!("vrcam-feed-{}", std::process::id()));
        let mut cfg = Config::parse(&sim::configuration().join("\n")).unwrap();
        cfg.output.dir = dir.to_string_lossy().into_owned();
        cfg.haptics.enabled = false;
        cfg.steamvr.panel = false;
        cfg.sensor.auto = false;
        cfg.virtual_camera.enabled = true;
        let last: Arc<Mutex<Option<Drawn>>> = Arc::default();
        let game = {
            let last = last.clone();
            Sim::start(Arc::new(|_| Pose::new([0.0, 1.6, 0.0], Quat::yaw(0.0))), move |drawn| *last.lock().unwrap() = Some(drawn)).unwrap()
        };
        *game.world.lock().unwrap() = World { room: Placement::new(1.0, [0.0, 0.0, -3.5], Quat::yaw(0.0)), ..World::default() };
        let stop = Arc::new(AtomicBool::new(false));
        let status = Status::new(&crate::output::Folders::default());
        let app = {
            let (stop, status) = (stop.clone(), status.clone());
            std::thread::spawn(move || {
                let mut app = App::new(cfg, Options::default(), stop).unwrap();
                app.attach(status);
                app.run().unwrap();
            })
        };
        let (mut reader, mut picture) = (Reader::default(), Picture::default());
        // What is used of the camera is asked for all the time, as a program does.
        let mut look_until = |what: &str, seconds: f64, done: &mut dyn FnMut(State, Option<&Picture>) -> bool| {
            let end = Instant::now() + Duration::from_secs_f64(seconds);
            loop {
                let state = reader.look().0;
                let new = reader.wait(15) && reader.take(&mut picture);
                if done(state, new.then_some(&picture)) {
                    return;
                }
                assert!(Instant::now() < end, "{what}: it did not come; the camera says {state:?}");
            }
        };
        let monitor = || last.lock().unwrap().is_some_and(|d| d.monitor);
        let prop = Link::open("127.0.0.1:0", sim::LISTEN).unwrap();
        let set = |name: &str, value: Arg| prop.send(&Osc::new(&format!("{PARAM_PREFIX}{name}"), value)).unwrap();
        // The widest lens, to have the three balls in it.
        set("Zoom", Arg::Float(0.0));
        let balls: [(V3, fn(u8, u8) -> bool); 3] =
            [([-2.5, 0.6, 3.0], |b, r| r > 150 && b < 125), ([0.5, 1.4, 4.5], |b, r| b < 105 && r > 128), ([3.2, 0.5, 1.5], |b, r| b > 145 && r < 115)];
        let right = |picture: &Picture, at: V3, yaw: f64, standing: bool| {
            let (w, h) = (picture.width, picture.height);
            (w, h) == if standing { (720, 1080) } else { (1620, 1080) }
                && balls.iter().all(|(ball, color)| {
                    let [u, v] = seen(at, yaw, 16.0, standing, *ball);
                    let (x, y) = ((u * w as f64) as usize, (v * h as f64) as usize);
                    let c = w * h + y / 2 * w + (x & !1);
                    x < w && y < h && color(picture.nv12[c], picture.nv12[c + 1])
                })
        };

        // The desktop view was off: it is turned on for whoever looks.
        assert!(!monitor());
        let hand = World::default().hand;
        look_until("the view of the camera in the hand", 8.0, &mut |state, new| state == State::Picture && new.is_some_and(|p| right(p, hand.at, 0.0, false)));
        assert!(monitor());
        let (start, mut count) = (Instant::now(), 0);
        look_until("two seconds of it", 5.0, &mut |state, new| {
            assert_eq!(state, State::Picture);
            count += new.is_some() as u32;
            start.elapsed() > Duration::from_secs(2)
        });
        println!("{:.1} pictures a second", count as f64 / start.elapsed().as_secs_f64());
        assert!(count > 80);
        assert_eq!(status.snapshot().feed_on, true);

        // A phone moves it, in the four positions and with both cameras. The
        // place it has in the room comes from what was drawn.
        let place = [("PhX", 0.0f32), ("PhY", 1.5 / crate::phone::align::RANGE as f32), ("PhZ", 0.5 / crate::phone::align::RANGE as f32), ("PhPitch", 0.5)];
        for (name, value) in place {
            set(name, Arg::Float(value));
        }
        for selfie in [false, true] {
            for roll in [0.0f32, 90.0, -90.0, 179.0] {
                set("Selfie", Arg::Bool(selfie));
                set("PhYaw", Arg::Float(if selfie { 1.0 } else { 0.5 }));
                set("PhRoll", Arg::Float(0.5 + roll / 360.0));
                set("Phone", Arg::Bool(true));
                let (standing, since) = (roll.abs() == 90.0, Instant::now());
                look_until(&format!("selfie {selfie}, turned {roll}"), 4.0, &mut |state, new| {
                    let camera = last.lock().unwrap().and_then(|d| d.camera);
                    // Not the ones of the position before.
                    since.elapsed() > Duration::from_millis(400) && state == State::Picture && camera.is_some_and(|c| new.is_some_and(|p| right(p, c.at, 0.0, standing)))
                });
            }
        }
        let text = status.snapshot().feed;
        assert_eq!(text.light, if vrcam_camera::installed().is_some() { Light::Good } else { Light::Warn });

        // Back in the hand, and then nobody looks: the window is the game's again.
        set("Selfie", Arg::Bool(false));
        set("Phone", Arg::Bool(false));
        look_until("the camera in the hand again", 4.0, &mut |_, new| new.is_some_and(|p| right(p, hand.at, 0.0, false)));
        let end = Instant::now() + Duration::from_secs(5);
        while monitor() {
            assert!(Instant::now() < end, "the desktop view stayed on");
            std::thread::sleep(Duration::from_millis(50));
        }
        // The game closes, and the option is turned off.
        drop(game);
        look_until("no game", 6.0, &mut |state, _| state == State::NoGame);
        status.request(Action::ToggleFeed);
        look_until("the end", 4.0, &mut |state, _| state == State::Closed);
        let end = Instant::now() + Duration::from_secs(2);
        while status.snapshot().feed_on {
            assert!(Instant::now() < end, "the interface says that it is on");
            std::thread::sleep(Duration::from_millis(20));
        }
        stop.store(true, Ordering::Relaxed);
        app.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
