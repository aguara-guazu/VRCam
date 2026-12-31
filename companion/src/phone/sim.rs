//! A small world with the prop in phone mode, in a window of its own: it does
//! what VRChat and the prop would do, to try the link without either.
//!
//! The camera goes where the parameters say, the window carries the strip and
//! the image as `VRCamPhone.cginc` draws them, and a shot gives the pages of a
//! photo of that same world. It is a development tool.

use super::align::{LENS, RANGE, rounded};
use super::clock;
use super::math::{Placement, Pose, Quat, V3, add, dot, scale, sub, unit};
use super::strip::{self, Area, Strip, flag};
use crate::app::PARAM_PREFIX;
use crate::demo;
use crate::osc::{Arg, Link, Message};
use crate::protocol::{self, RawImage, field, phase};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCSTR, s, w};

pub const TITLE: &str = "VRCam Phone Simulation";
pub const CLASS: &str = "VRCamPhoneSimulation";
pub const LISTEN: &str = "127.0.0.1:19020";
pub const SEND: &str = "127.0.0.1:19021";
const CLIENT: (i32, i32) = (1280, 720);
/// The live view of the prop.
const VIEW: (u32, u32) = (1080, 720);
const SENSOR: (usize, usize) = (1080, 720);
const EXPOSURE: f64 = 0.25;
const REVIEW: f64 = 2.0;

/// Where the headset is in the room at a moment of the clock.
pub type Movement = Arc<dyn Fn(f64) -> Pose + Send + Sync>;

/// What can be changed from outside while it runs.
#[derive(Clone, Copy, Debug)]
pub struct World {
    /// The room of the user in the world.
    pub room: Placement,
    /// Scale of the avatar, which the prop inherits.
    pub avatar: f64,
    /// The camera in the hand of the avatar, in the world.
    pub hand: Pose,
}

impl Default for World {
    fn default() -> World {
        World { room: Placement::new(1.0, [1.0, 0.0, -2.0], Quat::yaw(0.4)), avatar: 1.0, hand: Pose::new([0.0, 1.5, -3.0], Quat::yaw(0.0)) }
    }
}

/// Where the camera was in a frame.
#[derive(Clone, Copy, Debug)]
pub struct Drawn {
    pub at: f64,
    /// `None` while the prop is in the hand.
    pub camera: Option<Pose>,
    /// The window has the view of the camera that is in the hand.
    pub monitor: bool,
}

/// The headset of someone who stands still, more or less. The simulated SteamVR
/// of `tools/dev/openvr-mock` says the same at each moment of [`clock::system`].
pub fn idle(t: f64) -> Pose {
    Pose::new([0.03 * (t * 0.7).sin(), 1.62 + 0.01 * (t * 1.1).sin(), 0.02 * t.cos()], Quat::from_unity_angles(8.0 * (t * 0.5).sin(), 4.0 * (t * 0.8).cos(), 0.0))
}

const SHADER: &str = r#"
cbuffer Frame : register(b0)
{
    float4 Eye;     // place; tangent of half the width
    float4 Right;   // direction; height over width
    float4 Up;      // direction; brightness
    float4 Ahead;   // direction; seconds
    float4 Image;   // where the image goes: x, y, width, height
    float4 Feet;    // of the avatar; scale of the avatar
    float4 Look;    // where the avatar looks; 1 if the camera is a selfie
};
Texture2D<float4> Over : register(t0);

float4 corner(uint id : SV_VertexID) : SV_Position { return float4(id == 2 ? 3.0 : -1.0, id == 1 ? 3.0 : -1.0, 0.0, 1.0); }

float ball(float3 o, float3 d, float3 c, float r)
{
    float3 m = o - c;
    float b = dot(m, d), e = b * b - dot(m, m) + r * r;
    if (e < 0.0) return 1e9;
    float t = -b - sqrt(e);
    return t > 0.01 ? t : 1e9;
}

float box(float3 o, float3 d, float3 lo, float3 hi, out float3 n)
{
    float3 a = (lo - o) / d, b = (hi - o) / d, near = min(a, b), far = max(a, b);
    float t = max(near.x, max(near.y, near.z)), e = min(far.x, min(far.y, far.z));
    n = near.x == t ? float3(-sign(d.x), 0, 0) : near.y == t ? float3(0, -sign(d.y), 0) : float3(0, 0, -sign(d.z));
    return t < e && t > 0.01 ? t : 1e9;
}

// Color in light, and distance.
float4 world(float3 o, float3 d)
{
    // The hall: 14 by 5 by 14 meters, each wall of a color, with a grid.
    float3 lo = float3(-7, 0, -7), hi = float3(7, 5, 7);
    float3 b = max((lo - o) / d, (hi - o) / d);
    float t = min(b.x, min(b.y, b.z));
    float3 p = o + d * t, n, base;
    float2 at;
    if (b.y == t) { at = p.xz; n = float3(0, -sign(d.y), 0); base = d.y < 0 ? float3(0.30, 0.28, 0.25) : float3(0.55, 0.58, 0.62); }
    else if (b.x == t) { at = p.zy; n = float3(-sign(d.x), 0, 0); base = d.x < 0 ? float3(0.45, 0.16, 0.12) : float3(0.12, 0.22, 0.45); }
    else { at = p.xy; n = float3(0, 0, -sign(d.z)); base = d.z < 0 ? float3(0.42, 0.34, 0.10) : float3(0.12, 0.36, 0.18); }
    float2 cell = frac(at), line2 = smoothstep(0.0, 0.006 + t * 0.002, min(cell, 1.0 - cell));
    float check = fmod(abs(floor(at.x) + floor(at.y)), 2.0);
    base *= (0.72 + 0.28 * check) * (0.35 + 0.65 * line2.x * line2.y);

    float k = 1e9, h;
    float3 m;
    // Things around, to tell where one is.
    const float3 spots[5] = { float3(-2.5, 0.6, 3.0), float3(0.5, 1.4, 4.5), float3(3.2, 0.5, 1.5), float3(-4.0, 1.0, -2.0), float3(2.0, 2.2, -4.0) };
    const float sizes[5] = { 0.6, 0.35, 0.5, 0.45, 0.7 };
    const float3 tints[5] = { float3(0.75, 0.10, 0.08), float3(0.85, 0.65, 0.08), float3(0.08, 0.45, 0.70), float3(0.55, 0.12, 0.60), float3(0.10, 0.60, 0.25) };
    for (int i = 0; i < 5; i++)
    {
        h = ball(o, d, spots[i], sizes[i]);
        if (h < t) { t = h; p = o + d * t; n = normalize(p - spots[i]); base = tints[i]; }
    }
    h = box(o, d, float3(-0.9, 0.0, 2.6), float3(-0.1, 0.9, 3.4), m);
    if (h < t) { t = h; p = o + d * t; n = m; base = float3(0.62, 0.60, 0.56); }
    h = box(o, d, float3(4.0, 0.0, -3.2), float3(5.0, 2.4, -2.2), m);
    if (h < t) { t = h; p = o + d * t; n = m; base = float3(0.16, 0.16, 0.18); }
    // The avatar: a body, a head and two eyes that say where it looks.
    float z = Feet.w;
    float3 f = Look.xyz, r = normalize(cross(float3(0, 1, 0), f)), head = Feet.xyz + float3(0, 1.62 * z, 0);
    h = ball(o, d, Feet.xyz + float3(0, 1.05 * z, 0), 0.30 * z);
    if (h < t) { t = h; p = o + d * t; n = normalize(p - Feet.xyz - float3(0, 1.05 * z, 0)); base = float3(0.14, 0.20, 0.55); }
    h = ball(o, d, head - f * 0.02 * z, 0.15 * z);
    if (h < t) { t = h; p = o + d * t; n = normalize(p - head + f * 0.02 * z); base = float3(0.80, 0.55, 0.40); }
    for (int e = -1; e <= 1; e += 2)
    {
        float3 eye = head + (f * 0.11 + r * 0.05 * e + float3(0, 0.02, 0)) * z;
        h = ball(o, d, eye, 0.03 * z);
        if (h < t) { t = h; p = o + d * t; n = normalize(p - eye); base = float3(0.02, 0.02, 0.03); }
    }
    float light = 0.35 + 0.65 * saturate(dot(n, normalize(float3(0.4, 0.8, -0.45))));
    return float4(base * light * Up.w, t);
}

float4 look(float2 at)
{
    float2 side = float2(at.x * 2.0 - 1.0, (1.0 - at.y * 2.0) * Right.w) * Eye.w;
    float3 d = Right.xyz * side.x + Up.xyz * side.y + Ahead.xyz;
    float far = length(d);
    float4 seen = world(Eye.xyz, d / far);
    return float4(seen.rgb, seen.a / far);
}

float3 screen(float3 c) { c = saturate(c); return c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1.0 / 2.4) - 0.055; }

float4 window(float4 at : SV_Position) : SV_Target
{
    float4 over = Over.Load(int3(at.xy, 0));
    if (over.a > 0.5) return float4(over.rgb, 1.0);
    float2 part = (at.xy - Image.xy) / Image.zw;
    if (any(part <= 0.0) || any(part >= 1.0)) return float4(0, 0, 0, 1);
    return float4(screen(look(part).rgb), 1.0);
}

float4 photo(float4 at : SV_Position) : SV_Target { return look(at.xy / Image.zw); }
"#;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Constants {
    eye: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    ahead: [f32; 4],
    image: [f32; 4],
    feet: [f32; 4],
    look: [f32; 4],
}

fn four(v: V3, w: f64) -> [f32; 4] {
    [v[0] as f32, v[1] as f32, v[2] as f32, w as f32]
}

struct Painter {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    chain: IDXGISwapChain1,
    vertex: ID3D11VertexShader,
    window: ID3D11PixelShader,
    photo: ID3D11PixelShader,
    constants: ID3D11Buffer,
    over: ID3D11Texture2D,
    over_view: ID3D11ShaderResourceView,
    size: (u32, u32),
}

fn compile(entry: PCSTR, target: PCSTR) -> windows::core::Result<Vec<u8>> {
    let (mut code, mut said) = (None, None);
    unsafe {
        let bytes = |blob: &ID3DBlob| std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()).to_vec();
        D3DCompile(SHADER.as_ptr().cast(), SHADER.len(), PCSTR::null(), None, None, entry, target, 0, 0, &mut code, Some(&mut said)).inspect_err(|_| {
            if let Some(said) = &said {
                eprintln!("{}", String::from_utf8_lossy(&bytes(said)));
            }
        })?;
        Ok(bytes(&code.expect("code without an error")))
    }
}

impl Painter {
    fn new(hwnd: HWND, size: (u32, u32)) -> windows::core::Result<Painter> {
        unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))?;
            let (device, context) = (device.expect("a device"), context.expect("a context"));
            // Without images waiting in line, which a game in VR does not have.
            device.cast::<IDXGIDevice1>()?.SetMaximumFrameLatency(1)?;
            let factory: IDXGIFactory2 = device.cast::<IDXGIDevice>()?.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0,
                Height: size.1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                ..Default::default()
            };
            let chain = factory.CreateSwapChainForHwnd(&device, hwnd, &desc, None, None)?;
            let (mut vertex, mut window, mut photo) = (None, None, None);
            device.CreateVertexShader(&compile(s!("corner"), s!("vs_5_0"))?, None, Some(&mut vertex))?;
            device.CreatePixelShader(&compile(s!("window"), s!("ps_5_0"))?, None, Some(&mut window))?;
            device.CreatePixelShader(&compile(s!("photo"), s!("ps_5_0"))?, None, Some(&mut photo))?;
            let mut constants = None;
            let about = D3D11_BUFFER_DESC { ByteWidth: size_of::<Constants>() as u32, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
            device.CreateBuffer(&about, None, Some(&mut constants))?;
            let over = Painter::texture(&device, size, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_SHADER_RESOURCE.0 as u32, D3D11_USAGE_DEFAULT)?;
            let mut over_view = None;
            device.CreateShaderResourceView(&over, None, Some(&mut over_view))?;
            Ok(Painter {
                device,
                context,
                chain,
                vertex: vertex.expect("a shader"),
                window: window.expect("a shader"),
                photo: photo.expect("a shader"),
                constants: constants.expect("a buffer"),
                over,
                over_view: over_view.expect("a view"),
                size,
            })
        }
    }

    fn texture(device: &ID3D11Device, size: (u32, u32), format: DXGI_FORMAT, bind: u32, usage: D3D11_USAGE) -> windows::core::Result<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: usage,
            BindFlags: bind,
            CPUAccessFlags: if usage == D3D11_USAGE_STAGING { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
            MiscFlags: 0,
        };
        let mut out = None;
        unsafe { device.CreateTexture2D(&desc, None, Some(&mut out))? };
        Ok(out.expect("a texture"))
    }

    /// Puts pixels (BGRA) over the image, in a rectangle of the window.
    fn cover(&self, at: Area, pixels: &[u8]) {
        let part = D3D11_BOX { left: at.x, top: at.y, front: 0, right: at.x + at.width, bottom: at.y + at.height, back: 1 };
        unsafe { self.context.UpdateSubresource(&self.over, 0, Some(&part), pixels.as_ptr().cast(), at.width * 4, 0) };
    }

    fn draw(&self, to: &ID3D11Texture2D, size: (u32, u32), shader: &ID3D11PixelShader, constants: &Constants) -> windows::core::Result<()> {
        unsafe {
            let c = &self.context;
            c.UpdateSubresource(&self.constants, 0, None, (constants as *const Constants).cast(), 0, 0);
            let mut view = None;
            self.device.CreateRenderTargetView(to, None, Some(&mut view))?;
            c.OMSetRenderTargets(Some(&[view]), None);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: size.0 as f32, Height: size.1 as f32, MaxDepth: 1.0, ..Default::default() }]));
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.vertex, None);
            c.PSSetShader(shader, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            c.PSSetShaderResources(0, Some(&[Some(self.over_view.clone())]));
            c.Draw(3, 0);
            c.OMSetRenderTargets(None, None);
        }
        Ok(())
    }

    fn show(&self, constants: &Constants) -> windows::core::Result<()> {
        unsafe {
            let back: ID3D11Texture2D = self.chain.GetBuffer(0)?;
            self.draw(&back, self.size, &self.window, constants)?;
            self.chain.Present(1, DXGI_PRESENT(0)).ok()
        }
    }

    /// A photo of what the camera sees, with its depth.
    fn shoot(&self, constants: &Constants) -> windows::core::Result<RawImage> {
        let size = (SENSOR.0 as u32, SENSOR.1 as u32);
        let mut out = RawImage::new(SENSOR.0, SENSOR.1);
        unsafe {
            let to = Painter::texture(&self.device, size, DXGI_FORMAT_R32G32B32A32_FLOAT, D3D11_BIND_RENDER_TARGET.0 as u32, D3D11_USAGE_DEFAULT)?;
            let copy = Painter::texture(&self.device, size, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, D3D11_USAGE_STAGING)?;
            let whole = Constants { image: [0.0, 0.0, size.0 as f32, size.1 as f32], ..*constants };
            self.draw(&to, size, &self.photo, &whole)?;
            self.context.CopyResource(&copy, &to);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            for y in 0..SENSOR.1 {
                let row = std::slice::from_raw_parts(mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize).cast::<[f32; 4]>(), SENSOR.0);
                for (x, p) in row.iter().enumerate() {
                    let i = y * SENSOR.0 + x;
                    for c in 0..3 {
                        out.rgb[i * 3 + c] = (p[c].clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
                    }
                    out.depth[i] = demo::encode_depth(p[3]);
                }
            }
            self.context.Unmap(&copy, 0);
        }
        Ok(out)
    }
}

/// Distance, in meters, to the walls of the hall: what the focus finds.
fn distance(from: V3, ahead: V3) -> f64 {
    let (lo, hi) = ([-7.0, 0.0, -7.0], [7.0, 5.0, 7.0]);
    (0..3).map(|i| if ahead[i].abs() < 1.0e-6 { f64::INFINITY } else { ((if ahead[i] > 0.0 { hi[i] } else { lo[i] }) - from[i]) / ahead[i] }).fold(f64::INFINITY, f64::min).clamp(0.25, 20.0)
}

/// The prop: its parameters and what they do.
struct Prop {
    values: BTreeMap<String, Arg>,
    stage: Option<Placement>,
    capture: u16,
    shot_at: Option<f64>,
    raw: Option<RawImage>,
    lock_at: Option<f64>,
    /// Quarter turns that leave the image upright: of the camera as it is now, and of the last shot.
    turn: f64,
    shot_turn: f64,
}

impl Prop {
    fn new() -> Prop {
        let real = [("Shutter", 0.6667), ("Aperture", 0.375), ("ISO", 0.0909), ("EVComp", 0.5), ("Zoom", 0.4511), ("Focus", 0.5), ("SceneEV", 0.6667), ("AFX", 0.5), ("AFY", 0.5), ("Page", 0.0), ("PhX", 0.0), ("PhY", 0.0), ("PhZ", 0.0), ("PhYaw", 0.5), ("PhPitch", 0.5), ("PhRoll", 0.5), ("UiScroll", 0.0), ("UiRead", 0.0)];
        let whole = [("Mode", 1), ("AFMode", 0), ("Timer", 0), ("Sensor", 0), ("Near", 1), ("Lang", 0), ("UiOpen", 0), ("UiTurn", 0), ("UiSay", 0), ("UiMove", 0)];
        let off = ["Left", "Silent", "Phone", "Follow", "Selfie", "AFSpot", "Peaking", "Monitor", "Link", "Half", "Full", "AFLock", "TimerOn", "UiGrid", "UiLeft", "UiSteady", "UiButtons", "UiVibrate", "UiKeep", "Credits"];
        let mut values: BTreeMap<String, Arg> = real.into_iter().map(|(n, v)| (n.to_string(), Arg::Float(v))).collect();
        values.extend(whole.map(|(n, v)| (n.to_string(), Arg::Int(v))));
        values.extend(off.map(|n| (n.to_string(), Arg::Bool(false))));
        values.extend(["On", "AutoISO", "UiLevel", "UiTouch"].map(|n| (n.to_string(), Arg::Bool(true))));
        Prop { values, stage: None, capture: 0, shot_at: None, raw: None, lock_at: None, turn: 0.0, shot_turn: 0.0 }
    }

    fn real(&self, name: &str) -> f64 {
        self.values.get(name).and_then(Arg::as_f32).unwrap_or(0.0) as f64
    }

    fn on(&self, name: &str) -> bool {
        self.values.get(name).and_then(Arg::as_bool).unwrap_or(false)
    }

    /// Where the prop is, by the parameters, and where its lens looks from.
    fn camera(&self, avatar: f64) -> Option<Pose> {
        let stage = Placement { scale: avatar, ..self.stage? };
        let turn = |name: &str| (self.real(name) - 0.5) * 360.0;
        let at = scale([self.real("PhX"), self.real("PhY"), self.real("PhZ")], RANGE);
        let prop = stage.place(Pose::new(at, Quat::from_unity_angles(turn("PhYaw"), turn("PhPitch"), turn("PhRoll"))));
        let look = if self.on("Left") { prop.turn * Quat::HALF_ROLL } else { prop.turn };
        Some(Pose::new(add(prop.at, prop.turn.rotate(scale(LENS, avatar))), look))
    }

    /// Which way is up, as the prop decides it (`VRCAM_TURN_ANGLE`, `VRCAM_TURN_FLAT`).
    fn hold(&mut self, camera: &Pose) {
        let (x, y) = (camera.turn.rotate([1.0, 0.0, 0.0])[1], camera.turn.rotate([0.0, 1.0, 0.0])[1]);
        let angle = (-x).atan2(y).to_degrees() / 90.0;
        let away = angle - self.turn;
        if x.hypot(y) > 0.42 && (away - 4.0 * (away / 4.0).round()).abs() > 55.0 / 90.0 {
            self.turn = angle.round().rem_euclid(4.0);
        }
    }

    fn exposing(&self, now: f64) -> bool {
        self.shot_at.is_some_and(|at| now - at < EXPOSURE)
    }
}

/// The image inside a window of that size, as `VRCamPhoneImage`.
fn image_area(width: u32, height: u32) -> Area {
    let blocks = (width / 6).min(height.saturating_sub(strip::IMAGE_Y as u32) / 4).min(VIEW.1 / 4);
    Area { x: (width - blocks * 6) / 4 * 2, y: strip::IMAGE_Y as u32, width: blocks * 6, height: blocks * 4 }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_DESTROY {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

fn window() -> Result<(HWND, (u32, u32)), String> {
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: w!("VRCamPhoneSimulation"), ..Default::default() });
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
        let mut rect = RECT { left: 0, top: 0, right: CLIENT.0, bottom: CLIENT.1 };
        let _ = AdjustWindowRectEx(&mut rect, style, false, WS_EX_NOACTIVATE);
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        let hwnd = CreateWindowExW(WS_EX_NOACTIVATE, w!("VRCamPhoneSimulation"), w!("VRCam Phone Simulation"), style, 60, 60, width, height, None, None, Some(instance.into()), None)
            .map_err(|e| e.to_string())?;
        // Behind the other windows and without the focus: it can be captured all the same.
        let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client).map_err(|e| e.to_string())?;
        Ok((hwnd, (client.right as u32, client.bottom as u32)))
    }
}

/// The simulation, for as long as this exists.
pub struct Sim {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    pub world: Arc<Mutex<World>>,
}

impl Sim {
    /// Opens the window. `drawn` is told where the camera was in each frame.
    pub fn start(head: Movement, drawn: impl Fn(Drawn) + Send + 'static) -> Result<Sim, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let world = Arc::new(Mutex::new(World::default()));
        let (ready, started) = channel();
        let thread = {
            let (stop, world) = (stop.clone(), world.clone());
            std::thread::spawn(move || run(&stop, &world, &head, &drawn, &ready))
        };
        started.recv().map_err(|_| "the simulation did not start".to_string())??;
        Ok(Sim { stop, thread: Some(thread), world })
    }
}

impl Drop for Sim {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(stop: &AtomicBool, world: &Mutex<World>, head: &Movement, drawn: &dyn Fn(Drawn), ready: &Sender<Result<(), String>>) {
    let opened = window().and_then(|(hwnd, size)| {
        let painter = Painter::new(hwnd, size).map_err(|e| e.to_string())?;
        let link = Link::open(LISTEN, SEND).map_err(|e| format!("port {LISTEN}: {e}"))?;
        Ok((hwnd, size, painter, link))
    });
    let (hwnd, size, painter, mut link) = match opened {
        Ok(parts) => {
            let _ = ready.send(Ok(()));
            parts
        }
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let mut prop = Prop::new();
    let say = |link: &Link, name: &str, value: &Arg| {
        let _ = link.send(&Message::new(&format!("{PARAM_PREFIX}{name}"), value.clone()));
    };
    let mut inbox = Vec::new();
    let (mut told_at, mut covered) = (0.0, None);
    while !stop.load(Ordering::Relaxed) {
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let now = clock::now();
        let World { room, avatar, hand } = *world.lock().unwrap_or_else(|e| e.into_inner());
        let eyes = room.place(head(now));
        inbox.clear();
        link.poll(&mut inbox);
        for message in &inbox {
            let (Some(name), Some(value)) = (message.addr.strip_prefix(PARAM_PREFIX), message.args.first()) else { continue };
            let before = prop.values.insert(name.to_string(), value.clone());
            // VRChat says back what changes.
            if before.as_ref() != Some(value) {
                say(&link, name, value);
            }
            match (name, value.as_bool()) {
                ("Phone", Some(true)) if prop.stage.is_none() => {
                    // Frozen where the avatar stands.
                    let feet = [eyes.at[0], room.pose.at[1], eyes.at[2]];
                    prop.stage = Some(Placement::new(avatar, feet, Quat::yaw(eyes.turn.heading().0)));
                }
                ("Phone", Some(false)) => prop.stage = None,
                ("Shoot", Some(true)) => {
                    if prop.shot_at.is_none_or(|at| now - at > 0.5) {
                        prop.shot_at = Some(now);
                        prop.raw = None;
                        prop.capture += 1;
                        say(&link, "Half", &Arg::Bool(true));
                        say(&link, "Full", &Arg::Bool(true));
                    }
                    for name in ["Shoot", "Half", "Full"] {
                        prop.values.insert(name.into(), Arg::Bool(false));
                        say(&link, name, &Arg::Bool(false));
                    }
                }
                ("Tap", Some(true)) => {
                    prop.lock_at = Some(now + 0.2);
                    prop.values.insert("Tap".into(), Arg::Bool(false));
                }
                _ => {}
            }
        }
        // Whoever starts to listen learns how everything is.
        if now - told_at > 3.0 {
            told_at = now;
            for (name, value) in prop.values.iter().filter(|(name, _)| !name.starts_with("Ph")) {
                say(&link, name, value);
            }
        }

        let selfie = prop.on("Selfie");
        let lens = prop.camera(avatar);
        // The desktop view: the image fitted in the window.
        let monitor = lens.is_none() && prop.on("On") && prop.on("Monitor");
        drawn(Drawn { at: now, camera: lens, monitor });
        if let Some(camera) = &lens {
            prop.hold(camera);
        }
        // Out of phone mode, the window shows what the user sees.
        let mut eye = lens.unwrap_or(if monitor { hand } else { eyes });
        if selfie && (lens.is_some() || monitor) {
            // The camera of the selfie looks at whoever holds the phone.
            eye.turn = eye.turn * Quat::yaw(std::f64::consts::PI);
        }
        let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|v| eye.turn.rotate(v));
        let focal = 16.0 * 12.5f64.powf(prop.real("Zoom"));
        let (k, j, m) = ((54.0 * prop.real("Shutter")).round(), 3.0 + (24.0 * prop.real("Aperture")).round(), (33.0 * prop.real("ISO")).round());
        let compensation = ((prop.real("EVComp") - 0.5) * 18.0).round() / 3.0;
        let (time, aperture, iso) = (2f64.powf((15.0 - k) / 3.0), 2f64.powf(j / 6.0), 100.0 * 2f64.powf((m - 3.0) / 3.0));
        let manual = prop.real("Mode") > 2.5 && !prop.on("AutoISO");
        let meter = if manual { 12.0 - ((aperture * aperture / time).log2() - (iso / 100.0).log2()) } else { compensation };
        let area = image_area(size.0, size.1);
        let whole = Area { x: 0, y: 0, width: size.0, height: size.1 };
        let across = (size.1 * 3 / 2).min(size.0);
        let middle = Area { x: (size.0 - across) / 2, width: across, ..whole };
        let shown = if lens.is_some() { area } else if monitor { middle } else { whole };
        let ahead = eyes.turn.rotate([0.0, 0.0, 1.0]);
        let constants = Constants {
            eye: four(eye.at, if lens.is_some() || monitor { 18.0 / focal } else { 1.0 }),
            right: four(axes[0], shown.height as f64 / shown.width as f64),
            up: four(axes[1], 2f64.powf(meter.clamp(-8.0, 8.0))),
            ahead: four(axes[2], now),
            image: [shown.x as f32, shown.y as f32, shown.width as f32, shown.height as f32],
            feet: four([eyes.at[0], eyes.at[1] - 1.62 * room.scale, eyes.at[2]], room.scale),
            look: four(unit([ahead[0], 0.0, ahead[2]]), selfie as u8 as f64),
        };
        if prop.raw.is_none() && prop.shot_at.is_some() {
            prop.raw = painter.shoot(&constants).ok();
            prop.shot_turn = if selfie { (4.0 - prop.turn) % 4.0 } else { prop.turn };
        }

        // What goes over the image: a page of a photo and the strip.
        let page = (prop.real("Page") * 100.0).round() as usize;
        let exposing = prop.exposing(now);
        let wanted = (page, prop.capture, exposing, lens.is_some());
        if covered != Some(wanted) || exposing {
            covered = Some(wanted);
            let mut pixels = vec![0u8; (size.0 * size.1 * 4) as usize];
            if let (Some(raw), true) = (&prop.raw, page > 0) {
                let mut h = demo::header();
                h.capture_id = prop.capture as u32;
                h.phase = if exposing { phase::EXPOSING } else { phase::LATCHED };
                h.floats[field::NOW_S] = now as f32;
                h.floats[field::TIME_S] = (prop.shot_at.unwrap_or(now) + EXPOSURE) as f32;
                h.floats[field::EXPOSURE_TIME] = time as f32;
                h.floats[field::F_NUMBER] = aperture as f32;
                h.floats[field::ISO] = iso as f32;
                h.floats[field::FOCAL_LENGTH_MM] = focal as f32;
                h.floats[field::TURN] = prop.shot_turn as f32;
                if let Some(rgb) = protocol::encode_page(raw, &h, page, size.0 as usize, size.1 as usize) {
                    for (to, from) in pixels.chunks_exact_mut(4).zip(rgb.chunks_exact(3)) {
                        to.copy_from_slice(&[from[2], from[1], from[0], 255]);
                    }
                }
            }
            painter.cover(whole, &pixels);
        }
        if let Some(camera) = lens {
            let locked = prop.lock_at.is_some_and(|at| now > at);
            let holding = prop.shot_at.is_some() && !exposing;
            let review = holding && prop.shot_at.is_some_and(|at| now - at < EXPOSURE + REVIEW);
            let bits = [
                (locked, flag::FOCUS_LOCKED),
                (prop.on("Left"), flag::LEFT_HANDED),
                (prop.on("AutoISO"), flag::AUTO_ISO),
                (selfie, flag::SELFIE),
                (exposing, flag::EXPOSING),
                (holding, flag::HOLDING),
                (review, flag::REVIEW),
                (prop.on("Follow"), flag::FOLLOWING | flag::IN_SIGHT),
                (prop.on("Link"), flag::LINK),
            ];
            let utc = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
            let [x, y, z, yaw, pitch, roll] = ["PhX", "PhY", "PhZ", "PhYaw", "PhPitch", "PhRoll"].map(|name| prop.values.get(name).and_then(Arg::as_f32).unwrap_or(0.0));
            let place = [rounded(x), rounded(y), rounded(z), yaw, pitch, roll];
            let strip = Strip {
                flags: bits.into_iter().filter(|(on, _)| *on).fold(0, |all, (_, bit)| all | bit),
                exposure_mode: prop.real("Mode") as u8,
                focus_mode: prop.real("AFMode") as u8,
                utc_ms: utc.as_millis() as u64,
                capture: prop.capture,
                head: Some(eyes),
                camera,
                scale: avatar,
                place,
                image: if page > 0 { Area::default() } else { area },
                focal_mm: focal as f32,
                focus_m: if prop.real("AFMode") > 1.5 { 1.0 / (4.0 * (1.0 - prop.real("Focus"))).max(0.01) } else { distance(eye.at, axes[2]) } as f32,
                shutter: k as u8,
                aperture: j as u8,
                iso: m as u8,
                page: page as u8,
                meter_ev: meter as f32,
                compensation_ev: compensation as f32,
                // Touched on a mirror: the strip says it on the image of the lens.
                followed: [if selfie { 1.0 - prop.real("AFX") } else { prop.real("AFX") } as f32, prop.real("AFY") as f32],
            };
            let row: Vec<u8> = strip::encode(&strip).chunks_exact(3).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
            let at = Area { x: strip::X as u32, y: strip::Y as u32, width: strip::PIXELS as u32, height: strip::ROWS as u32 };
            painter.cover(at, &row.repeat(strip::ROWS));
        }
        if painter.show(&constants).is_err() {
            std::thread::sleep(Duration::from_millis(16));
        }
    }
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
}

/// Leaves the simulation open, to try the app and a phone against it.
pub fn simulate(seconds: u64) -> Result<(), String> {
    let _sim = Sim::start(Arc::new(|_| idle(clock::system())), |_| {})?;
    println!("Simulation for {seconds} s. The app has to use this configuration:");
    for line in configuration() {
        println!("  {line}");
    }
    std::thread::sleep(Duration::from_secs(seconds));
    Ok(())
}

/// What the app needs to work with the simulation instead of VRChat.
pub fn configuration() -> [String; 9] {
    [
        "[osc]".into(),
        "mode = \"fixed\"".into(),
        format!("listen = \"{SEND}\""),
        format!("send = \"{LISTEN}\""),
        "[capture]".into(),
        "route = \"window\"".into(),
        format!("window_title = \"{TITLE}\""),
        format!("window_class = \"{CLASS}\""),
        "photo_cleanup = false".into(),
    ]
}

/// How far a point is from what a camera looks at, as a part of its image.
/// For the tests.
pub fn seen_at(camera: Pose, focal_mm: f64, point: V3) -> [f64; 2] {
    let local = camera.turn.inverse().rotate(sub(point, camera.at));
    let half = 18.0 / focal_mm;
    let z = dot(local, [0.0, 0.0, 1.0]);
    [0.5 + local[0] / z / half / 2.0, 0.5 - local[1] / z / half / 2.0 * 1.5]
}

#[cfg(test)]
mod tests {
    use super::super::align;
    use super::super::calibrate::tests::wave;
    use super::super::encoder::decode::Decoder;
    use super::super::math::length;
    use super::super::net::tests::Phone;
    use super::super::store::Store;
    use super::super::stream::{HEIGHT, WIDTH};
    use super::super::{thumb_file, whole_file, wire};
    use super::*;
    use crate::app::{App, Options};
    use crate::config::Config;
    use crate::status::{Action, Status};
    use crate::vr::{DeviceClass, DevicePose, Poses};
    use serde_json::{Value, json};
    use std::sync::atomic::AtomicU32;
    use vrcam_camera::shared::{Picture, Reader, State};

    /// The clock of the phone is another one.
    const OFFSET: f64 = 777.125;
    /// Its space, in the room.
    fn space() -> Placement {
        Placement::new(1.0, [0.4, 1.0, -0.6], Quat::yaw(2.2))
    }
    fn grip() -> Pose {
        Pose::new([0.02, 0.07, -0.04], Quat::from_unity_angles(10.0, -50.0, 80.0))
    }
    /// The phone in the room: first held together with a controller, then on its own.
    fn hand(t: f64, together: bool) -> Pose {
        if together {
            return wave(t);
        }
        Pose::new([0.15 + 0.1 * (t * 1.1).sin(), 1.4 + 0.05 * (t * 1.7).cos(), 0.45], Quat::from_unity_angles(-15.0 + 18.0 * (t * 0.9).sin(), 6.0 * t.cos(), 4.0 * (t * 1.3).sin()))
    }

    fn headset(t: f64) -> Pose {
        Pose::new([0.05 * (t * 1.3).sin(), 1.6, 0.04 * t.cos()], Quat::from_unity_angles(25.0 * (t * 1.4).sin(), 8.0 * (t * 1.9).cos(), 0.0))
    }

    /// The whole link, in real time: this app, the simulated game in its
    /// window, a simulated SteamVR and a phone that speaks over the network.
    #[test]
    #[ignore = "opens a window for half a minute"]
    fn a_phone_is_the_camera_from_the_network_to_the_photo() {
        crate::capture::init_process();
        let dir = std::env::temp_dir().join(format!("vrcam-phone-sim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let config_path = dir.join(crate::config::FILE_NAME);
        let mut cfg = Config::parse(&configuration().join("\n")).unwrap();
        cfg.output.dir = dir.join("photos").to_string_lossy().into_owned();
        cfg.haptics.enabled = false;
        cfg.steamvr.panel = false;
        cfg.sensor.auto = false;
        cfg.phone.enabled = true;
        // Someone streams it meanwhile.
        cfg.virtual_camera.enabled = true;
        let listen = "127.0.0.1:29571";
        cfg.phone.listen = listen.into();

        let together = Arc::new(AtomicBool::new(false));
        let frames: Arc<Mutex<Vec<Drawn>>> = Arc::default();
        let sim = {
            let frames = frames.clone();
            Sim::start(Arc::new(headset), move |drawn| frames.lock().unwrap().push(drawn)).unwrap()
        };
        let room = Placement::new(0.8, [1.5, 0.0, -1.0], Quat::yaw(-0.7));
        *sim.world.lock().unwrap() = World { room, avatar: 0.8, ..World::default() };
        let poses = {
            let together = together.clone();
            Poses::simulated(move |list| {
                let t = clock::now();
                let controller = if together.load(Ordering::Relaxed) { wave(t) * grip().inverse() } else { Pose::new([-0.3, 1.0, 0.2 + 0.05 * t.sin()], Quat::IDENTITY) };
                list.push(DevicePose { index: 0, class: DeviceClass::Headset, pose: headset(t), eyes: [0.0; 3] });
                list.push(DevicePose { index: 2, class: DeviceClass::Controller, pose: controller, eyes: [0.0; 3] });
            })
        };
        let identity = Store::open(Some(&config_path)).identity;
        let stop = Arc::new(AtomicBool::new(false));
        let status = Status::new(&crate::output::Folders::of(&cfg.output));
        let app = {
            let (stop, status) = (stop.clone(), status.clone());
            let options = Options { config_path: Some(config_path.clone()), ..Default::default() };
            std::thread::spawn(move || {
                crate::capture::init_thread();
                let mut app = App::new(cfg, options, stop).unwrap();
                app.attach(status);
                app.use_poses(poses);
                app.run().unwrap();
                (app.saved.len(), app.failures)
            })
        };
        std::thread::sleep(Duration::from_millis(400));

        // The phone: a thread sends where it is, this one listens.
        let mut phone = Phone::connect(listen.parse().unwrap(), &identity).expect("the companion did not take the phone");
        let mut speak = phone.sender();
        let image = Arc::new(AtomicU32::new(u32::MAX));
        let speaking = {
            let (stop, together, image) = (stop.clone(), together.clone(), image.clone());
            std::thread::spawn(move || {
                let mut told = u32::MAX;
                while !stop.load(Ordering::Relaxed) {
                    let number = image.load(Ordering::Relaxed);
                    if number != std::mem::replace(&mut told, number) {
                        speak.send_datagram(&wire::tests::encode_seen(number, number));
                    }
                    // Measured a moment ago, as the sensors do.
                    let taken = clock::now() - 0.004;
                    let at = |t: f64| space().locate(hand(t, together.load(Ordering::Relaxed)));
                    let (pose, before) = (at(taken), at(taken - 0.004));
                    let velocity = scale(sub(pose.at, before.at), 250.0);
                    let turning = scale((before.turn.inverse() * pose.turn).vector(), 250.0);
                    speak.send_datagram(&wire::tests::encode_pose(&wire::PhonePose {
                        time_ns: ((taken + OFFSET) * 1.0e9) as u64,
                        tracking: wire::Tracking::Full,
                        pose,
                        velocity,
                        turning,
                    }));
                    std::thread::sleep(Duration::from_millis(4));
                }
            })
        };
        let (events, files): (Arc<Mutex<Vec<Value>>>, Arc<Mutex<BTreeMap<u32, Vec<u8>>>>) = Default::default();
        let images: Arc<Mutex<Vec<(f64, wire::FrameInfo, Vec<u8>)>>> = Arc::default();
        let mut ears = phone.receiver();
        let phone = Arc::new(Mutex::new(phone));
        let staying = {
            let (stop, phone) = (stop.clone(), phone.clone());
            std::thread::spawn(move || {
                // Something has to be heard from it every now and then.
                while !stop.load(Ordering::Relaxed) {
                    let ping = [&[wire::PING][..], &7u32.to_le_bytes(), &clock::ns().to_le_bytes()].concat();
                    if !phone.lock().unwrap().try_send(&ping) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(500));
                }
            })
        };
        let say = |command: Value| {
            let _ = phone.lock().unwrap().try_send(&[&[wire::TEXT][..], command.to_string().as_bytes()].concat());
        };
        say(json!({ "do": "hello", "model": "Simulated" }));
        say(json!({ "do": "clock", "offset": (-OFFSET * 1.0e9) as i64 }));
        say(json!({ "do": "space", "id": 1 }));
        say(json!({ "do": "video", "on": true }));
        say(json!({ "do": "camera", "on": true }));
        let listening = {
            let (events, files, images) = (events.clone(), files.clone(), images.clone());
            let image = image.clone();
            std::thread::spawn(move || {
                while let Some(message) = ears.receive() {
                    match message[0] {
                        wire::EVENT => events.lock().unwrap().push(serde_json::from_slice(&message[1..]).unwrap()),
                        wire::VIDEO => {
                            let real = |at: usize| f32::from_le_bytes(message[at..at + 4].try_into().unwrap());
                            let info = wire::FrameInfo {
                                flags: message[1],
                                number: u32::from_le_bytes(message[2..6].try_into().unwrap()),
                                turn: Quat::new(std::array::from_fn(|i| real(6 + i * 4) as f64)),
                                focal_mm: real(22),
                                width: WIDTH as u16,
                                height: HEIGHT as u16,
                            };
                            image.store(info.number, Ordering::Relaxed);
                            images.lock().unwrap().push((clock::now(), info, message[30..].to_vec()));
                        }
                        wire::FILE => {
                            let number = u32::from_le_bytes(message[1..5].try_into().unwrap());
                            files.lock().unwrap().entry(number).or_default().extend_from_slice(&message[13..]);
                        }
                        _ => {}
                    }
                }
            })
        };
        let last = |kind: &str| events.lock().unwrap().iter().rev().find(|e| e["is"] == kind).cloned().unwrap_or(Value::Null);
        let until = |what: &str, seconds: f64, done: &dyn Fn() -> bool| {
            let end = clock::now() + seconds;
            while !done() {
                assert!(clock::now() < end, "{what} did not happen. Status: {}. Calibration: {}", last("status"), last("calibration"));
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        until("the camera on the phone", 6.0, &|| last("status")["mode"] == "on" && last("status")["place"] == "near");
        until("the video", 4.0, &|| images.lock().unwrap().len() > 30);

        // What this one would take to decode an image and show it.
        const SHOWN_AFTER: f64 = 0.025;
        say(json!({ "do": "delay", "ms": SHOWN_AFTER * 1000.0 }));

        // The calibration, with the controller next to the phone.
        together.store(true, Ordering::Relaxed);
        say(json!({ "do": "calibrate", "how": "device" }));
        until("the calibration", 20.0, &|| last("calibration")["state"] == "done");
        let calibration = last("calibration");
        together.store(false, Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(1500));

        // From here, where the phone is, the camera is.
        let streaming = std::thread::spawn(|| {
            let (mut reader, mut picture, mut count, start) = (Reader::default(), Picture::default(), 0, clock::now());
            while clock::now() < start + 4.5 {
                let state = reader.look().0;
                if reader.wait(15) && reader.take(&mut picture) && state == State::Picture && clock::now() > start + 0.5 {
                    count += 1;
                }
            }
            count
        });
        std::thread::sleep(Duration::from_millis(500));
        frames.lock().unwrap().clear();
        images.lock().unwrap().clear();
        std::thread::sleep(Duration::from_secs(4));
        let drawn = std::mem::take(&mut *frames.lock().unwrap());
        let mut off: Vec<(f64, f64)> = drawn
            .iter()
            .filter_map(|f| {
                let (camera, truth) = (f.camera?, align::camera_for(room.place(hand(f.at, false)), room.scale, 0.8, false));
                Some((length(sub(camera.at, truth.at)) / room.scale * 1000.0, camera.turn.angle_to(truth.turn).to_degrees()))
            })
            .collect();
        let count = off.len();
        off.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (middle, most) = (off[count / 2], off[count * 98 / 100]);
        let turned = off.iter().map(|o| o.1).fold(0.0, f64::max);
        let shown = images.lock().unwrap().clone();
        let live = last("live");
        println!("calibration: {calibration}");
        println!("camera: {count} frames, {:.1} mm off as usual and {:.1} mm at most (98 %); {turned:.2} degrees at most", middle.0, most.0);
        println!("video: {} images in 4 s; latency from the command to the frame: {} ms", shown.len(), live["latency"]);
        let streamed = streaming.join().unwrap();
        println!("virtual camera: {streamed} pictures in 4 s");
        assert!(streamed > 200, "{streamed} pictures");
        assert!(count > 150 && middle.0 < 15.0 && most.0 < 30.0 && turned < 4.0);
        assert!(shown.len() > 150, "{} images", shown.len());
        assert!(live["latency"].as_f64().is_some_and(|l| l < 100.0));
        // The phone is told how it was turned when each image was drawn.
        assert_eq!(shown.iter().filter(|(_, info, _)| info.flags & wire::video::LOOSE != 0).count(), 0);

        // Each image carries how the phone was turned when it was drawn: the
        // difference with how it is turned when it arrives is the delay.
        let mut delays: Vec<f64> = shown
            .iter()
            .filter_map(|(arrival, info, _)| {
                let turn_at = |ago: f64| space().locate(hand(arrival - ago, false)).turn.angle_to(info.turn);
                (-120..200).map(|i| i as f64 * 0.001).min_by(|a, b| turn_at(*a).total_cmp(&turn_at(*b)))
            })
            .collect();
        delays.sort_by(f64::total_cmp);
        println!("delay of the image, from the movement to the network of the phone: {:.0} ms as usual, {:.0} ms at most (95 %)", delays[delays.len() / 2] * 1000.0, delays[delays.len() * 95 / 100] * 1000.0);

        // What it is turned from there when it is seen is what is missing at the edge.
        let mut missing: Vec<f64> = shown.iter().map(|(arrival, info, _)| space().locate(hand(arrival + SHOWN_AFTER, false)).turn.angle_to(info.turn).to_degrees()).collect();
        missing.sort_by(f64::total_cmp);
        println!("missing at the edge when it is seen: {:.2} degrees as usual, {:.2} at most (95 %)", missing[missing.len() / 2], missing[missing.len() * 95 / 100]);

        // And they can be decoded from a key frame on.
        images.lock().unwrap().clear();
        say(json!({ "do": "key" }));
        until("a key frame", 3.0, &|| {
            let images = images.lock().unwrap();
            images.iter().position(|(_, info, _)| info.flags & wire::video::KEY != 0).is_some_and(|first| images.len() > first + 20)
        });
        let kept = images.lock().unwrap().clone();
        let first = kept.iter().position(|(_, info, _)| info.flags & wire::video::KEY != 0).unwrap();
        let mut decoder = Decoder::new(WIDTH, HEIGHT);
        let mut pictures = 0;
        for (i, (_, _, data)) in kept[first..].iter().enumerate() {
            pictures += decoder.decode(data, i as i64 * 166_667).len();
        }
        assert!(pictures >= 15, "{pictures} images decoded");

        // The phone changes something and shoots; the photo comes back.
        say(json!({ "do": "set", "name": "Zoom", "value": 0.2 }));
        until("the zoom", 2.0, &|| last("live")["focal"].as_f64().is_some_and(|f| (f - 26.5).abs() < 0.5));
        assert_eq!(last("values")["values"]["Zoom"], json!(0.2f32));
        say(json!({ "do": "shoot" }));
        until("the photo", 12.0, &|| last("photo")["number"] == 1);
        let photo = last("photo");
        println!("photo: {photo}");
        assert_eq!((&photo["width"], &photo["height"], &photo["whole"]), (&json!(1080), &json!(720), &json!(true)));
        say(json!({ "do": "fetch", "photo": 1 }));
        let whole = |number: u32| files.lock().unwrap().get(&number).is_some_and(|data| data.ends_with(b"IEND\xAEB`\x82"));
        until("the files", 6.0, &|| whole(thumb_file(1)) && whole(whole_file(1)));

        // The interface says it too, and "Forget" lets the phone go.
        let row = status.snapshot().phone;
        assert_eq!(row.text, "Simulated · is the camera", "{row:?}");
        status.request(Action::ForgetPhones);
        listening.join().unwrap();
        until("the camera back in the hand", 3.0, &|| frames.lock().unwrap().last().is_some_and(|f| f.camera.is_none()));
        until("the link off", 2.0, &|| !status.snapshot().phone_on);
        assert!(!Config::load(Some(&config_path)).unwrap().0.phone.enabled);
        assert_ne!(Store::open(Some(&config_path)).identity, identity);
        stop.store(true, Ordering::Relaxed);
        speaking.join().unwrap();
        staying.join().unwrap();
        assert_eq!(app.join().unwrap(), (1, 0));
        drop(sim);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn image_has_the_place_the_shader_gives_it() {
        assert_eq!(image_area(1280, 720), Area { x: 118, y: 24, width: 1044, height: 696 });
        assert_eq!(image_area(3840, 2160), Area { x: 1380, y: 24, width: 1080, height: 720 });
        // A point ahead of the camera is seen at the middle, and one to its right, to the right.
        let camera = Pose::new([1.0, 2.0, 3.0], Quat::yaw(0.5));
        let ahead = camera.apply([0.0, 0.0, 2.0]);
        let seen = seen_at(camera, 50.0, ahead);
        assert!((seen[0] - 0.5).abs() < 1.0e-9 && (seen[1] - 0.5).abs() < 1.0e-9);
        assert!(seen_at(camera, 50.0, camera.apply([0.1, 0.1, 2.0])).iter().zip([true, false]).all(|(v, more)| (*v > 0.5) == more));
    }
}
