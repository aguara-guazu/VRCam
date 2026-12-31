//! Console commands: diagnostics and use without a window.

use crate::app::{self, App, Options, log};
use crate::channel::Channel;
use crate::config::{self, Config};
use crate::i18n::{self, Lang};
use crate::output::Folders;
use crate::status::{self, Action, Light, Row, Snapshot, Status};
use crate::ui::{self, Canvas};
use crate::vr::{self, Hand};
use crate::{capture, demo, dng, osc, output, phone, protocol, selftest, t, vrclog, wintime};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const HELP: &str = "\
Nitro Cam Companion, console commands

Development tool. The app that is delivered and used every day is
vrcam-companion.exe: window, tray icon and tab in the SteamVR dashboard. This
program does the same without a window and carries the diagnostic and test
commands. Its messages are in English only.

Usage: vrcam-companion-cli [command] [options]

Commands:
  run            (default) Accompanies the prop: haptics and saving photos.
  read           Reads now the capture the prop is holding, and exits.
  sample [DNG]   Generates a sample DNG to try in Camera Raw or Lightroom.
  decode DNG PNG...  Builds a DNG from pages saved as PNG.
  selftest       End-to-end test with a window of its own, without VRChat.
  prop-sim [S]   Simulates the prop for S seconds (10 by default), to test the
                 app with a window against it.
  phone-sim [S]  Simulates the game with the prop in phone mode for S seconds
                 (60 by default), to test the app and a phone without VRChat.
  phone-code FILE [ADDRESS]  Saves the code that connects a phone as an image,
                 for the tests: whoever reads it can move the camera. ADDRESS is
                 where the phone will look for this computer.
  phone-mark FILE  Saves the mark that is shown on the monitor to place the
                 phone as an image, for the tests.
  capture-test [N]  Captures the VRChat window and says whether it sees a page
                 from the prop. With N, it first asks the prop to draw page N.
  haptic-test    Buzzes both controllers through SteamVR.
  osc-monitor    Shows the prop's OSC messages (--all: every message).
  ui-test [FOLDER]  Saves images of the interface and of the windows with a code,
                 in several states and in the three languages, to review their
                 look without opening them.
  icon PATH      Writes the app's icon to PATH as an .ico file: the one the
                 executables and the installer carry.
  camera on|off  Adds the virtual camera built next to this program to the
                 cameras of this user, or takes it away. For development: the
                 installer adds it for everyone.
  config [PATH]  Prints the default configuration, commented, or writes it to
                 PATH if the file does not exist yet.

Options:
  --config PATH  Configuration file. By default, vrcam-companion.toml next to
                 the executable if it exists; otherwise, the one in the
                 %APPDATA%\\VRCam Companion folder.
";

static STOP: OnceLock<Arc<AtomicBool>> = OnceLock::new();

unsafe extern "system" fn on_console_ctrl(_kind: u32) -> windows::core::BOOL {
    if let Some(stop) = STOP.get() {
        stop.store(true, Ordering::Relaxed);
    }
    true.into()
}

fn stop_flag() -> Arc<AtomicBool> {
    let flag = STOP.get_or_init(|| Arc::new(AtomicBool::new(false))).clone();
    unsafe {
        let _ = windows::Win32::System::Console::SetConsoleCtrlHandler(Some(on_console_ctrl), true);
    }
    flag
}

fn metadata(header: &protocol::Header) -> dng::Metadata {
    let mut tracker = vrclog::WorldTracker::new(vrclog::default_log_dir());
    tracker.refresh();
    dng::Metadata {
        header: header.clone(),
        time: wintime::now(),
        world: tracker.info,
        software: format!("Nitro Cam Companion {}", env!("CARGO_PKG_VERSION")),
    }
}

fn cmd_run(mut cfg: Config, cfg_path: Option<PathBuf>, read_now: bool) -> Result<(), String> {
    println!("Nitro Cam Companion {}", env!("CARGO_PKG_VERSION"));
    match &cfg_path {
        Some(p) => println!("  Configuration: {}", p.display()),
        None => println!("  Configuration: defaults (`config` command to see the template)"),
    }
    println!("  OSC: mode {}", cfg.osc.mode);
    let folders = Folders::of(&cfg.output);
    println!("  Photos: {}", folders.pictures.display());
    println!("  RAW: {}", folders.raws.display());
    println!("  Reading route: {}", cfg.capture.route);
    println!("  Ctrl+C to quit.\n");
    let opts = if read_now {
        // A single reading does not justify putting a tab in SteamVR.
        cfg.steamvr.panel = false;
        cfg.phone.enabled = false;
        cfg.virtual_camera.enabled = false;
        Options { max_captures: Some(1), deadline: Some(Duration::from_secs(90)), read_now: true, config_path: cfg_path }
    } else {
        Options { config_path: cfg_path.or_else(Config::default_path), ..Default::default() }
    };
    // The same state the window uses: that way the SteamVR tab shows the log.
    let status = Status::new(&folders);
    status::install(&status);
    let mut app = App::new(cfg, opts, stop_flag())?;
    app.attach(status);
    app.run()?;
    if read_now && app.saved.is_empty() {
        return Err("no capture was saved".into());
    }
    Ok(())
}

fn cmd_sample(cfg: &Config, target: Option<&String>) -> Result<(), String> {
    let image = demo::image(2160, 1440, 0);
    let meta = metadata(&demo::header());
    match target {
        Some(path) => {
            dng::write_dng(Path::new(path), &image, &meta).map_err(|e| e.to_string())?;
            println!("{path}");
        }
        None => {
            let saved = output::save_capture(&cfg.output, &image, &meta).map_err(|e| e.to_string())?;
            println!("{}", saved.dng.display());
            for extra in [saved.depth, saved.picture].into_iter().flatten() {
                println!("{}", extra.display());
            }
        }
    }
    Ok(())
}

fn cmd_decode(args: &[String]) -> Result<(), String> {
    let [target, pages @ ..] = args else { return Err("usage: decode OUTPUT.dng PAGE.png...".into()) };
    if pages.is_empty() {
        return Err("usage: decode OUTPUT.dng PAGE.png...".into());
    }
    let mut asm: Option<protocol::Assembler> = None;
    for path in pages {
        let pic = output::read_png(Path::new(path)).map_err(|e| format!("{path}: {e}"))?;
        let frame =
            protocol::Frame { data: &pic.data, width: pic.width, height: pic.height, stride: pic.width * pic.bpp, bpp: pic.bpp, bgr: false };
        let page = protocol::find_page(&frame, None).map_err(|e| format!("{path}: {e}"))?;
        if asm.is_none() {
            asm = Some(protocol::Assembler::new(&page.header).map_err(|e| format!("{path}: {e}"))?);
        }
        asm.as_mut().unwrap().add(&page).map_err(|e| format!("{path}: {e}"))?;
        println!("{path}: page {} of {}", page.header.page, page.header.page_count);
    }
    let asm = asm.unwrap();
    if let Some(missing) = asm.next_missing() {
        return Err(format!("page {missing} of {} is missing", asm.page_count()));
    }
    let (header, image) = asm.finish().unwrap();
    // As the app does: a shot taken with the phone standing up is saved upright.
    let image = image.turned(header.turn());
    dng::write_dng(Path::new(target), &image, &metadata(&header)).map_err(|e| e.to_string())?;
    println!("{target}");
    // The developed photo next to it, to look at the result without a RAW editor.
    let picture = Path::new(target).with_extension("png");
    output::write_png(&picture, image.width, image.height, png::ColorType::Rgb, png::BitDepth::Eight, &output::develop_preview(&image))
        .map_err(|e| e.to_string())?;
    println!("{}  ({} x {}, turn {})", picture.display(), image.width, image.height, header.turn());
    Ok(())
}

/// Asks the prop for a page over OSC, without taking the listening port, so
/// that the capture test has something to read even with no shot in progress.
struct PageRequest {
    socket: std::net::UdpSocket,
}

impl PageRequest {
    fn start(cfg: &Config, page: u32) -> Result<PageRequest, String> {
        let socket = std::net::UdpSocket::bind("127.0.0.1:0").map_err(|e| format!("OSC: {e}"))?;
        socket.connect(&cfg.osc.send).map_err(|e| format!("OSC {}: {e}", cfg.osc.send))?;
        let request = PageRequest { socket };
        request.send("Link", osc::Arg::Bool(true));
        request.send("Page", osc::Arg::Float(page as f32 / 100.0));
        Ok(request)
    }

    fn send(&self, name: &str, arg: osc::Arg) {
        let message = osc::Message::new(&format!("{}{name}", app::PARAM_PREFIX), arg);
        let _ = self.socket.send(&osc::encode(&message));
    }
}

impl Drop for PageRequest {
    fn drop(&mut self) {
        self.send("Page", osc::Arg::Float(0.0));
        self.send("Link", osc::Arg::Bool(false));
    }
}

fn cmd_capture_test(cfg: &Config, page: Option<&String>) -> Result<(), String> {
    let _request = match page {
        Some(text) => {
            let page: u32 = text.parse().ok().filter(|p| (1..=100).contains(p)).ok_or("capture-test: the page is a number from 1 to 100")?;
            let request = PageRequest::start(cfg, page)?;
            println!("Page {page} requested from the prop. Waiting one second for it to draw it.");
            std::thread::sleep(Duration::from_secs(1));
            Some(request)
        }
        None => None,
    };
    let c = &cfg.capture;
    let hwnd = capture::find_window(&c.window_class, &c.window_title)
        .ok_or_else(|| format!("window \"{}\" not found (class {})", c.window_title, c.window_class))?;
    let mut cap = capture::WindowCapture::open(hwnd)?;
    if cap.is_minimized() {
        println!("Warning: the window is minimized; it cannot be captured like that.");
    }
    let hint = cap.client_hint();
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(frame) = cap.latest()? {
            println!("Captured frame: {} × {} pixels.", frame.width, frame.height);
            match hint {
                Some((x, y, w, h)) => println!("Client area: {w} × {h} at ({x}, {y})."),
                None => println!("The client area could not be measured."),
            }
            let view = protocol::Frame { data: frame.data, width: frame.width, height: frame.height, stride: frame.stride, bpp: 4, bgr: true };
            match protocol::find_page(&view, hint) {
                Ok(page) => {
                    let h = &page.header;
                    println!(
                        "Prop page found: page {} of {}, capture {}, phase {}, sensor {} × {}.",
                        h.page, h.page_count, h.capture_id, h.phase, h.sensor_w, h.sensor_h
                    );
                    if page.flipped {
                        println!("The image arrives flipped vertically; the program straightens it when reading.");
                    }
                    if page.ramp_errors == 0 {
                        println!("Calibration ramp: exact. The bytes arrive unaltered.");
                    } else {
                        println!("Calibration ramp: {} values do not match. Something alters the image.", page.ramp_errors);
                    }
                }
                Err(e) if page.is_some() => println!(
                    "There is no prop page in the window ({e}). The prop did not draw it or the image arrives altered; the saved capture shows which of the two."
                ),
                Err(e) => println!("There is no prop page in the window ({e}). That is normal if the prop is not being read."),
            }
            let rgb: Vec<u8> = frame.data.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
            let dir = Folders::of(&cfg.output).diagnostics();
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let path = dir.join(format!("NitroCam_capture_{}.png", wintime::now().file_stamp()));
            output::write_png(&path, frame.width, frame.height, png::ColorType::Rgb, png::BitDepth::Eight, &rgb).map_err(|e| e.to_string())?;
            println!("Image saved: {}", path.display());
            return Ok(());
        }
        if Instant::now() > end {
            return Err("the window delivered no frame in 3 s".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn cmd_haptic_test(cfg: &Config) -> Result<(), String> {
    let session = vr::Session::connect()?;
    for (hand, name) in [(Hand::Right, "Right"), (Hand::Left, "Left")] {
        match session.device(hand) {
            Some(index) => {
                println!("{name} hand: controller {index}. Short tick, double tick and shutter pulse.");
                session.buzz(hand, 12, cfg.haptics.strength * 0.5);
                std::thread::sleep(Duration::from_millis(600));
                session.double_tick(hand, cfg.haptics.strength);
                std::thread::sleep(Duration::from_millis(600));
                session.buzz(hand, 35, cfg.haptics.strength);
                std::thread::sleep(Duration::from_millis(600));
            }
            None => println!("{name} hand: no controller connected."),
        }
    }
    Ok(())
}

fn cmd_osc_monitor(cfg: &Config, all: bool) -> Result<(), String> {
    // The same channel the app uses, with VRChat taken as open.
    let mut channel = Channel::open(&cfg.osc, app::PARAM_PREFIX)?;
    let stop = stop_flag();
    println!("Ctrl+C to quit.");
    let mut inbox = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        channel.tick(Instant::now(), true);
        inbox.clear();
        channel.poll(&mut inbox);
        for m in &inbox {
            if all || m.addr.starts_with(app::PARAM_PREFIX) || m.addr == "/avatar/change" {
                log(&format!("{} {:?}", m.addr, m.args));
            }
        }
        for m in channel.take_values() {
            log(&format!("(current value, through OSCQuery) {} {:?}", m.addr, m.args));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}

/// States of the interface that `ui-test` draws, in the language in use.
fn ui_states() -> [(&'static str, Snapshot, Option<Action>); 5] {
    let mut starting = Snapshot {
        pictures: r"C:\Users\user\Pictures\Nitro Cam\pictures".into(),
        raws: r"D:\VR photos\camera raw files".into(),
        can_choose_raws: true,
        ..Default::default()
    };
    starting.log.push_back(format!("[{}] Nitro Cam Companion {}", wintime::clock(), env!("CARGO_PKG_VERSION")));
    starting.autostart = Some(false);
    starting.feed = Row::new(Light::Off, t!("Not on this PC: the installer adds it", "No está en este equipo: la agrega el instalador", "未インストール（インストーラーで追加されます）"));
    let fatal = t!(
        "Could not open a local port for OSC (os error 10055).",
        "No se pudo abrir un puerto local para OSC (os error 10055).",
        "OSC用のローカルポートを開けませんでした (os error 10055)。"
    );
    let failed = Snapshot { fatal: Some(fatal), ..starting.clone() };
    // At rest, with the camera detected and the fixed port taken by another application.
    let mut idle = ui::sample_snapshot();
    idle.activity = None;
    idle.sensor = Some(t!("Sensor: {}, from the headset", "Sensor: {}, según el visor", "センサー: {}（自動・ヘッドセット）", "2700 × 1800"));
    let mut busy = starting.clone();
    busy.vrchat = Row::new(Light::Bad, t!("Open · OSC port 9001 busy", "Abierto · puerto OSC 9001 ocupado", "起動中 · OSCポート 9001 は使用中"));
    busy.feed = Row::new(Light::Warn, t!("In use · the VRChat window is minimized", "En uso · la ventana de VRChat está minimizada", "使用中 · VRChatのウィンドウが最小化されています"));
    (busy.feed_on, busy.feed_there) = (true, true);
    [
        ("sample", ui::sample_snapshot(), Some(Action::OpenFolder)),
        ("idle", idle, Some(Action::ConnectPhone)),
        ("starting", starting, Some(Action::ChooseRaws)),
        ("busy", busy, None),
        ("error", failed, None),
    ]
}

/// Draws the interface in several states and in the three languages and saves
/// it as PNG, at the scale of the window (1) and of the SteamVR tab (1.5).
fn cmd_ui_test(target: Option<&String>) -> Result<(), String> {
    let dir = PathBuf::from(target.map(String::as_str).unwrap_or("."));
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for lang in Lang::ALL {
        i18n::set_lang(lang);
        let states = ui_states();
        for scale in [1.0f32, 1.5] {
            let mut canvas = Canvas::new(scale)?;
            // How long drawing takes: in the SteamVR tab that comes out of the main loop.
            let mut rgba = Vec::new();
            let started = Instant::now();
            for _ in 0..20 {
                canvas.draw(&states[0].1, None, None);
                canvas.rgba_into(&mut rgba);
            }
            let millis = started.elapsed().as_secs_f64() * 50.0;
            println!("Language {}, scale {scale}: {millis:.1} ms per image, between drawing and converting.", lang.code());
            for (name, snapshot, hover) in &states {
                canvas.draw(snapshot, *hover, None);
                let path = dir.join(format!("vrcam-ui-{}-{name}-x{scale}.png", lang.code()));
                output::write_png(&path, canvas.width() as usize, canvas.height() as usize, png::ColorType::Rgba, png::BitDepth::Eight, &canvas.rgba())
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                println!("{}", path.display());
            }
        }
        for (name, purpose) in [("connect", phone::qr::Purpose::Connect), ("mark", phone::qr::Purpose::Mark)] {
            let (width, height, rgba) = phone::qr::preview(purpose).ok_or("the window with the code could not be drawn")?;
            let path = dir.join(format!("vrcam-code-{}-{name}.png", lang.code()));
            output::write_png(&path, width, height, png::ColorType::Rgba, png::BitDepth::Eight, &rgba).map_err(|e| format!("{}: {e}", path.display()))?;
            println!("{}", path.display());
        }
    }
    i18n::set_lang(Lang::En);
    let path = dir.join("vrcam-icon-128.png");
    output::write_png(&path, 128, 128, png::ColorType::Rgba, png::BitDepth::Eight, &ui::icon_rgba(128))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    println!("{}", path.display());
    Ok(())
}

fn cmd_camera(what: Option<&String>) -> Result<(), String> {
    use vrcam_camera::{Whose, installed, register, unregister};
    capture::init_thread();
    match what.map(String::as_str) {
        Some("on") => {
            let library = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("vrcam_camera.dll");
            if !library.is_file() {
                return Err(format!("{} is not there: build the whole workspace", library.display()));
            }
            register(&library, Whose::User).map_err(|e| e.to_string())?;
        }
        Some("off") => unregister(Whose::User).map_err(|e| e.to_string())?,
        Some(_) => return Err("usage: camera on|off".into()),
        None => {}
    }
    match installed() {
        Some(library) => println!("The virtual camera is {}.", library.display()),
        None => println!("There is no virtual camera."),
    }
    Ok(())
}

fn cmd_phone_code(cfg: &Config, path: Option<&Path>, rest: &[String]) -> Result<(), String> {
    let file = rest.first().ok_or("phone-code needs the file to write")?;
    let listen: SocketAddr = cfg.phone.listen.parse().map_err(|e| format!("phone.listen: {e}"))?;
    let addresses = match rest.get(1) {
        Some(address) => vec![address.parse().map_err(|_| format!("phone-code: {address} is not an address"))?],
        None => phone::qr::addresses(listen),
    };
    let identity = phone::store::Store::open(path).identity;
    save_code(file, &phone::qr::pairing(&identity, listen.port(), &addresses))
}

fn cmd_phone_mark(path: Option<&Path>, rest: &[String]) -> Result<(), String> {
    let file = rest.first().ok_or("phone-mark needs the file to write")?;
    save_code(file, &phone::qr::mark(&phone::store::Store::open(path).identity))
}

fn save_code(file: &str, text: &str) -> Result<(), String> {
    let (side, gray) = phone::qr::picture(text, 8).ok_or("the code does not fit")?;
    output::write_png(Path::new(file), side, side, png::ColorType::Grayscale, png::BitDepth::Eight, &gray).map_err(|e| format!("{file}: {e}"))?;
    println!("Saved {file}.");
    Ok(())
}

fn real_main() -> Result<(), String> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut cfg_arg = None;
    if let Some(i) = args.iter().position(|a| a == "--config") {
        if i + 1 >= args.len() {
            return Err("--config needs a path".into());
        }
        cfg_arg = Some(PathBuf::from(args.remove(i + 1)));
        args.remove(i);
    }
    let command = args.first().cloned().unwrap_or_else(|| "run".into());
    let rest = if args.is_empty() { &args[..] } else { &args[1..] };
    if matches!(command.as_str(), "help" | "--help" | "-h" | "/?") {
        print!("{HELP}");
        return Ok(());
    }
    if command == "config" {
        match rest.first() {
            Some(path) => {
                Config::write_template(Path::new(path))?;
                println!("Default configuration written to {path}.");
            }
            None => print!("{}", config::template()),
        }
        return Ok(());
    }
    if command == "ui-test" {
        return cmd_ui_test(rest.first());
    }
    if command == "icon" {
        let path = rest.first().ok_or("usage: icon PATH.ico")?;
        std::fs::write(path, ui::icon_ico()?).map_err(|e| format!("{path}: {e}"))?;
        println!("{path}");
        return Ok(());
    }
    if command == "camera" {
        return cmd_camera(rest.first());
    }
    capture::init_process();
    let (cfg, cfg_path) = Config::load(cfg_arg.as_deref())?;
    match command.as_str() {
        "run" => cmd_run(cfg, cfg_path, false),
        "read" => cmd_run(cfg, cfg_path, true),
        "sample" => cmd_sample(&cfg, rest.first()),
        "decode" => cmd_decode(rest),
        "selftest" => selftest::run(),
        "prop-sim" => match rest.first().map(|s| s.parse::<u64>()) {
            Some(Err(_)) => Err("prop-sim: the duration is a number of seconds".into()),
            seconds => selftest::simulate(seconds.and_then(Result::ok).unwrap_or(10)),
        },
        "phone-sim" => match rest.first().map(|s| s.parse::<u64>()) {
            Some(Err(_)) => Err("phone-sim: the duration is a number of seconds".into()),
            seconds => phone::sim::simulate(seconds.and_then(Result::ok).unwrap_or(60)),
        },
        "phone-code" => cmd_phone_code(&cfg, cfg_path.or_else(Config::default_path).as_deref(), rest),
        "phone-mark" => cmd_phone_mark(cfg_path.or_else(Config::default_path).as_deref(), rest),
        "capture-test" => cmd_capture_test(&cfg, rest.first()),
        "haptic-test" => cmd_haptic_test(&cfg),
        "osc-monitor" => cmd_osc_monitor(&cfg, rest.iter().any(|a| a == "--all")),
        other => Err(format!("unknown command: {other}\n\n{HELP}")),
    }
}

/// Entry point of the console executable.
pub fn main() -> ExitCode {
    match real_main() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Error: {e}");
            ExitCode::FAILURE
        }
    }
}
