//! Runs the shader that writes the strip of the phone mode
//! (`Assets/VRCam/Shaders/VRCamPhone.cginc`) on Windows' software renderer and
//! reads what it draws with the companion's reader. The two descriptions of the
//! strip are checked against each other without opening Unity.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use vrcam_companion::phone::math::{Pose, Quat, length, scale, sub};
use vrcam_companion::phone::strip::{self, Area, Pixels, Strip, flag};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_ENABLE_BACKWARDS_COMPATIBILITY, D3DCompile, D3DReflect};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_WARP, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_SAMPLE_DESC};
use windows::core::{PCSTR, s};

const SHADERS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../Assets/VRCam/Shaders");

/// What the shader takes from Unity.
const UNITY: &str = "
#define sampler2D_float sampler2D
#define UNITY_VERTEX_INPUT_INSTANCE_ID
#define UNITY_VERTEX_OUTPUT_STEREO
#define UNITY_SETUP_INSTANCE_ID(v)
#define UNITY_INITIALIZE_OUTPUT(type, name) name = (type)0;
#define UNITY_INITIALIZE_VERTEX_OUTPUT_STEREO(o)
float4 _Time, unity_DeltaTime, _ScreenParams, unity_OrthoParams, _ProjectionParams;
float4x4 unity_ObjectToWorld, unity_MatrixVP;
float4 UnityObjectToClipPos(float4 v) { return mul(unity_MatrixVP, mul(unity_ObjectToWorld, float4(v.xyz, 1.0))); }
float4 UnityObjectToClipPos(float3 v) { return UnityObjectToClipPos(float4(v, 1.0)); }
";

/// Draws the strip where `PhoneColor` of `VRCamPipeline.cginc` does.
const ENTRY: &str = "
float _TestPage, _TestSelfie;
float4 corner(uint id : SV_VertexID) : SV_Position { return float4(id == 2 ? 3.0 : -1.0, id == 1 ? 3.0 : -1.0, 0.0, 1.0); }
float4 main(float4 at : SV_Position) : SV_Target
{
    int column = (int)at.x - VRCAM_PHONE_X;
    int row = (int)at.y - 16;
    if (column < 0 || column >= VRCAM_PHONE_PIXELS || row < 0 || row >= 4) { return float4(0.2, 0.4, 0.6, 1.0); }
    int w = (int)_ScreenParams.x, h = (int)_ScreenParams.y;
    return float4(VRCamPhoneBytes(column, w, h, (int)_TestPage, _TestSelfie > 0.5, _VRCamStateA) / 255.0, 1.0);
}
";

fn source(name: &str, seen: &mut Vec<String>) -> String {
    if name == "UnityCG.cginc" {
        return UNITY.into();
    }
    let path = Path::new(SHADERS).join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    seen.push(name.into());
    text.lines()
        .map(|line| match line.trim().strip_prefix("#include \"").and_then(|r| r.strip_suffix('"')) {
            Some(inner) => source(inner, seen),
            None => line.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

unsafe fn compile(text: &str, entry: PCSTR, target: PCSTR) -> ID3DBlob {
    let (mut code, mut errors) = (None, None);
    let result = unsafe {
        D3DCompile(text.as_ptr().cast(), text.len(), PCSTR::null(), None, None, entry, target, D3DCOMPILE_ENABLE_BACKWARDS_COMPATIBILITY, 0, &mut code, Some(&mut errors))
    };
    if let Err(e) = result {
        let said = errors.map(|b: ID3DBlob| unsafe { String::from_utf8_lossy(bytes(&b)).into_owned() }).unwrap_or_default();
        panic!("{e}: {said}");
    }
    code.unwrap()
}

unsafe fn bytes(blob: &ID3DBlob) -> &[u8] {
    unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast(), blob.GetBufferSize()) }
}

/// The shader on a device of its own, to draw windows with several contents.
struct Prop {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    places: HashMap<&'static str, u32>,
    globals: u32,
}

/// Values for the shader: the numbers of Unity and the state texture.
struct Frame {
    numbers: Vec<(&'static str, Vec<u32>)>,
    state: [[f32; 4]; 32],
    size: (u32, u32),
}

const NAMES: [&str; 15] = [
    "_ScreenParams", "unity_ObjectToWorld", "_VRCamImage", "_TestPage", "_TestSelfie", "_PhX", "_PhY", "_PhZ", "_PhYaw", "_PhPitch", "_PhRoll",
    "_VRChatScreenCameraPos", "_VRChatScreenCameraRot", "_VRChatTimeUTCUnixSeconds", "_VRChatTimeEncoded2",
];

impl Prop {
    fn new() -> Prop {
        let text = format!("{}\n{ENTRY}", source("VRCamPhone.cginc", &mut Vec::new()));
        unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context)).unwrap();
            let (device, context) = (device.unwrap(), context.unwrap());
            let (vs, ps) = (compile(&text, s!("corner"), s!("vs_5_0")), compile(&text, s!("main"), s!("ps_5_0")));
            let (mut vertex, mut pixel) = (None, None);
            device.CreateVertexShader(bytes(&vs), None, Some(&mut vertex)).unwrap();
            device.CreatePixelShader(bytes(&ps), None, Some(&mut pixel)).unwrap();
            let reflection: ID3D11ShaderReflection = {
                let mut out: Option<ID3D11ShaderReflection> = None;
                D3DReflect(ps.GetBufferPointer(), ps.GetBufferSize(), &<ID3D11ShaderReflection as windows::core::Interface>::IID, &mut out as *mut _ as *mut _).unwrap();
                out.unwrap()
            };
            let globals = reflection.GetConstantBufferByName(s!("$Globals")).unwrap();
            let mut about = D3D11_SHADER_BUFFER_DESC::default();
            globals.GetDesc(&mut about).unwrap();
            let places = NAMES
                .iter()
                .map(|name| {
                    let c = std::ffi::CString::new(*name).unwrap();
                    let variable = globals.GetVariableByName(PCSTR(c.as_ptr().cast())).unwrap();
                    let mut desc = D3D11_SHADER_VARIABLE_DESC::default();
                    variable.GetDesc(&mut desc).unwrap_or_else(|_| panic!("{name} is not in the shader"));
                    (*name, desc.StartOffset)
                })
                .collect();
            Prop { device, context, vertex: vertex.unwrap(), pixel: pixel.unwrap(), places, globals: about.Size }
        }
    }

    fn texture(&self, size: (u32, u32), format: DXGI_FORMAT, usage: D3D11_USAGE, bind: D3D11_BIND_FLAG, data: Option<&D3D11_SUBRESOURCE_DATA>) -> ID3D11Texture2D {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: size.0,
            Height: size.1,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: usage,
            BindFlags: bind.0 as u32,
            CPUAccessFlags: if usage == D3D11_USAGE_STAGING { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
            MiscFlags: 0,
        };
        let mut out = None;
        unsafe { self.device.CreateTexture2D(&desc, data.map(|d| d as *const _), Some(&mut out)).unwrap() };
        out.unwrap()
    }

    /// The window, as the capture delivers it: 8-bit BGRA.
    fn draw(&self, frame: &Frame) -> Vec<u8> {
        unsafe {
            let mut numbers = vec![0u32; self.globals.div_ceil(16) as usize * 4];
            for (name, values) in &frame.numbers {
                let at = self.places[name] as usize / 4;
                numbers[at..at + values.len()].copy_from_slice(values);
            }
            let desc = D3D11_BUFFER_DESC { ByteWidth: numbers.len() as u32 * 4, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
            let data = D3D11_SUBRESOURCE_DATA { pSysMem: numbers.as_ptr().cast(), ..Default::default() };
            let mut constants = None;
            self.device.CreateBuffer(&desc, Some(&data), Some(&mut constants)).unwrap();
            let data = D3D11_SUBRESOURCE_DATA { pSysMem: frame.state.as_ptr().cast(), SysMemPitch: 32 * 16, SysMemSlicePitch: 0 };
            let state = self.texture((32, 1), DXGI_FORMAT_R32G32B32A32_FLOAT, D3D11_USAGE_DEFAULT, D3D11_BIND_SHADER_RESOURCE, Some(&data));
            let mut view = None;
            self.device.CreateShaderResourceView(&state, None, Some(&mut view)).unwrap();
            let target = self.texture(frame.size, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET, None);
            let mut into = None;
            self.device.CreateRenderTargetView(&target, None, Some(&mut into)).unwrap();
            let point = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_POINT,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            let mut sampler = None;
            self.device.CreateSamplerState(&point, Some(&mut sampler)).unwrap();
            let c = &self.context;
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.vertex, None);
            c.PSSetShader(&self.pixel, None);
            c.PSSetConstantBuffers(0, Some(&[constants]));
            c.PSSetShaderResources(0, Some(&vec![view; 16]));
            c.PSSetSamplers(0, Some(&vec![sampler; 16]));
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: frame.size.0 as f32, Height: frame.size.1 as f32, MaxDepth: 1.0, ..Default::default() }]));
            c.OMSetRenderTargets(Some(&[into]), None);
            c.Draw(3, 0);
            let staging = self.texture(frame.size, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_USAGE_STAGING, D3D11_BIND_FLAG(0), None);
            c.CopyResource(&staging, &target);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            c.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).unwrap();
            let row = frame.size.0 as usize * 4;
            let out = (0..frame.size.1 as usize).flat_map(|y| std::slice::from_raw_parts((mapped.pData as *const u8).add(y * mapped.RowPitch as usize), row)).copied().collect();
            c.Unmap(&staging, 0);
            out
        }
    }
}

fn reals(values: &[f64]) -> Vec<u32> {
    values.iter().map(|v| (*v as f32).to_bits()).collect()
}

/// A frame with everything different from zero.
fn frame(size: (u32, u32), camera: Pose, selfie: bool, page: f64) -> Frame {
    let world = |v: [f64; 3], w: f64| [v[0] as f32, v[1] as f32, v[2] as f32, w as f32];
    let mut state = [[0.0f32; 4]; 32];
    state[0] = [2.5, 0.0, 0.0, -1.0];
    state[1] = [2.0, 0.0, 0.0, 41.0];
    state[3] = [36.0, 12.0, 3.0, 9.0];
    // The photo was taken long ago: the screen no longer shows it.
    state[4] = [0.0, 0.0, 0.0, -10.0];
    state[7] = [0.0, 0.0, 1.0, 0.0];
    state[8] = [1.0, 2.0, 0.0, 0.0];
    // Bias, focal length, brightness; the flags: link, left-handed, auto ISO.
    state[9] = [-0.33, 50.0, 12.0, 7.0];
    state[10] = [0.0, 0.0, 0.0, 11.5];
    // During a selfie the state keeps the camera that looks out of the screen:
    // the one of the lens, turned half a turn around its up.
    let looks = if selfie { camera.turn * Quat::yaw(std::f64::consts::PI) } else { camera.turn };
    state[13] = world(looks.rotate([1.0, 0.0, 0.0]), camera.at[0]);
    state[14] = world(looks.rotate([0.0, 1.0, 0.0]), camera.at[1]);
    state[15] = world(looks.rotate([0.0, 0.0, 1.0]), camera.at[2]);
    state[19] = [0.0, 0.0, 0.0, 1.0];
    state[20] = [0.25, 0.75, 3.0, 1.0];
    // The prop, 1.25 times its size and turned: its scale is the length of a column.
    let s = 1.25;
    let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|v| scale(camera.turn.rotate(v), s));
    let matrix: Vec<f64> = axes.iter().flat_map(|a| [a[0], a[1], a[2], 0.0]).chain([0.0, 0.0, 0.0, 1.0]).collect();
    let head = Quat::from_unity_angles(77.0, 12.0, -5.0);
    Frame {
        numbers: vec![
            ("_ScreenParams", reals(&[size.0 as f64, size.1 as f64, 1.0 + 1.0 / size.0 as f64, 1.0 + 1.0 / size.1 as f64])),
            ("unity_ObjectToWorld", reals(&matrix)),
            ("_VRCamImage", reals(&[1080.0, 720.0, 1.0 / 1080.0, 1.0 / 720.0])),
            ("_TestPage", reals(&[page])),
            ("_TestSelfie", reals(&[selfie as u8 as f64])),
            ("_PhX", reals(&[0.0123])),
            ("_PhY", reals(&[0.0171])),
            ("_PhZ", reals(&[-0.0214])),
            ("_PhYaw", reals(&[0.6])),
            ("_PhPitch", reals(&[0.44])),
            ("_PhRoll", reals(&[0.54])),
            ("_VRChatScreenCameraPos", reals(&[3.0, 1.5, -2.0])),
            ("_VRChatScreenCameraRot", reals(&head.array())),
            ("_VRChatTimeUTCUnixSeconds", vec![1_798_454_000]),
            // The milliseconds are the lowest ten bits; above, other things.
            ("_VRChatTimeEncoded2", vec![789 | 0x5A << 10]),
        ],
        state,
        size,
    }
}

fn read(window: &[u8], size: (u32, u32)) -> Strip {
    let pixels = Pixels { data: window, width: size.0 as usize, height: size.1 as usize, stride: size.0 as usize * 4 };
    let Some((x, y, strip)) = pixels.find(strip::X, strip::Y, 8) else {
        let at = (strip::Y * size.0 as usize + strip::X) * 4;
        panic!("the strip was not found: {:02x?}", &window[at..at + strip::PIXELS * 4]);
    };
    assert_eq!((x, y), (strip::X, strip::Y));
    // The four rows say the same.
    for row in 1..strip::ROWS {
        assert_eq!(pixels.read(x, y + row).as_ref(), Some(&strip));
    }
    strip
}

#[test]
fn what_the_shader_draws_is_read_back() {
    let prop = Prop::new();
    let camera = Pose::new([3.25, 1.25, -1.5], Quat::from_unity_angles(-20.0, 5.0, 90.0));
    let size = (1280, 720);
    let strip = read(&prop.draw(&frame(size, camera, false, 0.0)), size);
    assert_eq!(strip.flags, flag::LINK | flag::LEFT_HANDED | flag::AUTO_ISO | flag::FOCUS_LOCKED | flag::HOLDING | flag::FOLLOWING | flag::IN_SIGHT);
    assert_eq!((strip.exposure_mode, strip.focus_mode, strip.capture, strip.page), (1, 2, 41, 0));
    assert_eq!(strip.utc_ms, 1_798_454_000_789);
    assert!(length(sub(strip.camera.at, camera.at)) < 1.0e-6 && strip.camera.turn.angle_to(camera.turn) < 1.0e-6);
    let head = strip.head.unwrap();
    assert_eq!(head.at, [3.0, 1.5, -2.0]);
    assert!(head.turn.angle_to(Quat::from_unity_angles(77.0, 12.0, -5.0)) < 1.0e-6);
    assert!((strip.scale - 1.25).abs() < 1.0e-6);
    // Bit by bit: that is how an image is matched with the command that placed it.
    assert_eq!(strip.place.map(f32::to_bits), [0.0123f32, 0.0171, -0.0214, 0.6, 0.44, 0.54].map(f32::to_bits));
    assert_eq!(strip.image, Area { x: 118, y: 24, width: 1044, height: 696 });
    assert_eq!((strip.focal_mm, strip.focus_m, strip.meter_ev, strip.compensation_ev), (50.0, 2.5, 11.5, -0.33));
    assert_eq!((strip.shutter, strip.aperture, strip.iso), (36, 12, 3));
    assert!((strip.followed[0] - 0.25).abs() < 1.0e-4 && (strip.followed[1] - 0.75).abs() < 1.0e-4);
}

#[test]
fn selfies_pages_and_other_windows() {
    let prop = Prop::new();
    let camera = Pose::new([-8.0, 0.4, 7.0], Quat::from_unity_angles(140.0, -35.0, 12.0));
    // During a selfie the strip still says where the lens looks.
    let size = (1920, 1080);
    let strip = read(&prop.draw(&frame(size, camera, true, 0.0)), size);
    assert!(strip.flags & flag::SELFIE != 0);
    assert!(strip.camera.turn.angle_to(camera.turn) < 1.0e-6, "{:?}", strip.camera);
    // Never larger than the live view, and centered.
    assert_eq!(strip.image, Area { x: 420, y: 24, width: 1080, height: 720 });
    // While a page is on the window there is no image.
    let strip = read(&prop.draw(&frame(size, camera, false, 3.0)), size);
    assert_eq!((strip.page, strip.image.width, strip.image.height), (3, 0, 0));
    // Small and odd windows: whole blocks, inside the window.
    for size in [(1024, 576), (801, 601), (640, 360), (2560, 1440)] {
        let area = read(&prop.draw(&frame(size, camera, false, 0.0)), size).image;
        assert!(area.width > 0 && area.width % 6 == 0 && area.height % 4 == 0 && area.x % 2 == 0, "{size:?} {area:?}");
        assert_eq!(area.width * 2, area.height * 3);
        assert!(area.x + area.width <= size.0 && area.y + area.height <= size.1, "{size:?} {area:?}");
    }
}

/// What the prop draws inside Unity. `tools/dev/unity-test.sh phone` leaves the
/// corner of the window and the 48 words it says in `testout-phone`; the folder
/// is given in `VRCAM_UNITY_STRIP`. Without it there is nothing to check.
#[test]
fn window_drawn_by_unity() {
    let Some(dir) = std::env::var_os("VRCAM_UNITY_STRIP").map(PathBuf::from) else { return };
    let image = std::fs::File::open(dir.join("phone-strip.png")).unwrap();
    let mut reader = png::Decoder::new(std::io::BufReader::new(image)).read_info().unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    let window: Vec<u8> = data[..info.buffer_size()].chunks_exact(info.color_type.samples()).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
    let strip = read(&window, (info.width, info.height));
    let words: Vec<u32> = std::fs::read_to_string(dir.join("phone-strip.txt")).unwrap().lines().map(|w| u32::from_str_radix(w.trim(), 16).unwrap()).collect();
    let real = |i: usize| f32::from_bits(words[i]);
    assert_eq!(strip.camera.at.map(|v| v as f32), [real(17), real(18), real(19)]);
    assert_eq!(strip.place.map(f32::to_bits), [words[21], words[22], words[23], words[24], words[25], words[26]]);
    assert_eq!(strip.utc_ms, words[2] as u64 * 1000 + (words[3] & 0xFFFF) as u64);
    assert_eq!((strip.focal_mm, strip.focus_m), (real(29), real(30)));
}
