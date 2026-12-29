//! End-to-end self-test without VRChat.
//!
//! It opens a window of its own that behaves like the prop: it draws the pages
//! requested over OSC, and simulates a previous held capture, an exposure in
//! progress and the new capture. The app runs against that window with the
//! same code it uses with VRChat (window capture, closed loop, saving).
//!
//! After the first photo it changes the RAW folder, as the user does from the
//! window, and reads the held photo again: the second one has to end up in the
//! new folder and the choice, saved in the configuration.

use crate::app::{self, App, Options, PARAM_PREFIX};
use crate::config::Config;
use crate::demo;
use crate::osc::{Arg, Link, Message};
use crate::output::Folders;
use crate::protocol::{self, RawImage, field, phase};
use crate::status::{Action, Status};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, InvalidateRect, PAINTSTRUCT, SetDIBitsToDevice,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, MSG, PM_REMOVE,
    PeekMessageW, PostQuitMessage, RegisterClassW, SW_SHOWNOACTIVATE, ShowWindow, TranslateMessage, WM_DESTROY, WM_ERASEBKGND,
    WM_PAINT, WM_QUIT, WNDCLASSW, WS_CAPTION, WS_EX_NOACTIVATE, WS_OVERLAPPED, WS_SYSMENU,
};
use windows::core::w;

const TITLE: &str = "VRCam Self Test";
const CLASS: &str = "VRCamSelfTest";
const PROP_LISTEN: &str = "127.0.0.1:19000";
const APP_LISTEN: &str = "127.0.0.1:19001";
const SENSOR: (usize, usize) = (720, 480);
const CLIENT: (i32, i32) = (640, 360);
const EXPOSURE: Duration = Duration::from_millis(400);
/// The new capture is taken with the phone standing up: the app has to save it
/// turned this many quarter turns.
const TURN: u8 = 1;

/// BGRA pixels the window shows, top row first.
static PIXELS: Mutex<Option<(Vec<u8>, i32, i32)>> = Mutex::new(None);

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                if let Some((px, w, h)) = PIXELS.lock().unwrap().as_ref() {
                    let mut bmi = BITMAPINFO::default();
                    bmi.bmiHeader = BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: *w,
                        biHeight: -*h,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    };
                    SetDIBitsToDevice(hdc, 0, 0, *w as u32, *h as u32, 0, 0, 0, *h as u32, px.as_ptr() as *const c_void, &bmi, DIB_RGB_COLORS);
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn create_window() -> Result<(HWND, usize, usize), String> {
    unsafe {
        let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: w!("VRCamSelfTest"), ..Default::default() };
        RegisterClassW(&wc);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
        let mut rect = RECT { left: 0, top: 0, right: CLIENT.0, bottom: CLIENT.1 };
        let _ = AdjustWindowRectEx(&mut rect, style, false, WS_EX_NOACTIVATE);
        let hwnd = CreateWindowExW(
            WS_EX_NOACTIVATE,
            w!("VRCamSelfTest"),
            w!("VRCam Self Test"),
            style,
            80,
            80,
            rect.right - rect.left,
            rect.bottom - rect.top,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .map_err(|e| e.to_string())?;
        // Without activating: the test does not take the focus from the window in use.
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        // The real size of the client area rules, like `_ScreenParams` in the prop.
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client).map_err(|e| e.to_string())?;
        Ok((hwnd, client.right as usize, client.bottom as usize))
    }
}

struct Emitter {
    stale: RawImage,
    fresh: RawImage,
    page_w: usize,
    page_h: usize,
    started: Instant,
    full_at: Option<Instant>,
}

impl Emitter {
    fn render(&self, page: usize) -> Vec<u8> {
        let mut bgra = vec![96u8; self.page_w * self.page_h * 4];
        if page == 0 {
            return bgra;
        }
        // The prop's clock: it starts high so that the old capture has an age.
        let clock = 1000.0 + self.started.elapsed().as_secs_f32();
        let mut h = demo::header();
        h.floats[field::NOW_S] = clock;
        let (img, page) = match self.full_at {
            None => {
                h.capture_id = 6;
                h.floats[field::TIME_S] = 700.0;
                (&self.stale, page)
            }
            Some(t) if t.elapsed() < EXPOSURE => {
                h.capture_id = 7;
                h.phase = phase::EXPOSING;
                h.floats[field::TURN] = TURN as f32;
                (&self.fresh, 1)
            }
            Some(t) => {
                h.capture_id = 7;
                h.floats[field::TURN] = TURN as f32;
                h.floats[field::TIME_S] = clock - (t.elapsed() - EXPOSURE).as_secs_f32();
                (&self.fresh, page)
            }
        };
        if let Some(rgb) = protocol::encode_page(img, &h, page, self.page_w, self.page_h) {
            for (dst, src) in bgra.chunks_exact_mut(4).zip(rgb.chunks_exact(3)) {
                dst.copy_from_slice(&[src[2], src[1], src[0], 255]);
            }
        }
        bgra
    }
}

fn emitter_thread(stop: Arc<AtomicBool>, ready: Sender<Result<(), String>>, stale: RawImage, fresh: RawImage) {
    let setup = || -> Result<(HWND, Emitter, Link), String> {
        let (hwnd, page_w, page_h) = create_window()?;
        let link = Link::open(PROP_LISTEN, APP_LISTEN).map_err(|e| format!("port {PROP_LISTEN}: {e}"))?;
        Ok((hwnd, Emitter { stale, fresh, page_w, page_h, started: Instant::now(), full_at: None }, link))
    };
    let (hwnd, mut em, mut link) = match setup() {
        Ok(v) => {
            let _ = ready.send(Ok(()));
            v
        }
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    let param = |name: &str, on: bool| Message::new(&format!("{PARAM_PREFIX}{name}"), Arg::Bool(on));
    let mut page = 0usize;
    let mut dirty = true;
    let mut was_exposing = false;
    let mut inbox = Vec::new();
    loop {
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
        if stop.load(Ordering::Relaxed) {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return;
        }
        inbox.clear();
        link.poll(&mut inbox);
        for m in &inbox {
            if m.addr.strip_prefix(PARAM_PREFIX) == Some("Page") {
                if let Some(v) = m.args.first().and_then(Arg::as_f32) {
                    page = (v * 100.0).round().max(0.0) as usize;
                    dirty = true;
                }
            }
        }
        // The "user" pulls the trigger: half press, focus and shutter.
        if em.full_at.is_none() && em.started.elapsed() > Duration::from_millis(700) {
            for (name, on) in [("On", true), ("Half", true), ("AFLock", true), ("Full", true)] {
                let _ = link.send(&param(name, on));
            }
            em.full_at = Some(Instant::now());
            dirty = true;
        }
        let exposing = em.full_at.is_some_and(|t| t.elapsed() < EXPOSURE);
        if exposing != was_exposing {
            was_exposing = exposing;
            dirty = true;
        }
        if dirty {
            dirty = false;
            *PIXELS.lock().unwrap() = Some((em.render(page), em.page_w as i32, em.page_h as i32));
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

pub fn run() -> Result<(), String> {
    let stale = demo::image(SENSOR.0, SENSOR.1, 1);
    let fresh = demo::image(SENSOR.0, SENSOR.1, 2);
    let out_dir = std::env::temp_dir().join(format!("vrcam-selftest-{}", std::process::id()));
    let mut cfg = Config::default();
    // Fixed port: the test advertises nothing on the network.
    cfg.osc.mode = "fixed".into();
    cfg.osc.listen = APP_LISTEN.into();
    cfg.osc.send = PROP_LISTEN.into();
    cfg.output.dir = out_dir.to_string_lossy().into_owned();
    cfg.haptics.enabled = false;
    cfg.steamvr.panel = false;
    cfg.capture.route = "window".into();
    cfg.capture.window_title = TITLE.into();
    cfg.capture.window_class = CLASS.into();

    let stop = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = channel();
    let emitter = {
        let (stop, stale, fresh) = (stop.clone(), stale.clone(), fresh.clone());
        std::thread::spawn(move || emitter_thread(stop, ready_tx, stale, fresh))
    };
    ready_rx.recv().map_err(|_| "the test window did not start".to_string())??;

    let folders = Folders::of(&cfg.output);
    let moved_raws = out_dir.join("other folder").join("生データ");
    let cfg_file = out_dir.join("configuración").join(crate::config::FILE_NAME);
    let output_cfg = cfg.output.clone();
    let opts = Options { max_captures: Some(2), deadline: Some(Duration::from_secs(30)), ..Default::default() };
    let mut app = App::new(cfg, opts, Arc::new(AtomicBool::new(false)))?;
    let status = Status::new(&folders);
    app.attach(status.clone());
    // The "user": on seeing the first photo saved, chooses another folder for
    // the RAW files and asks to read the held photo again.
    let user = {
        let (status, stop, moved_raws, cfg_file) = (status.clone(), stop.clone(), moved_raws.clone(), cfg_file.clone());
        std::thread::spawn(move || -> Result<(), String> {
            while status.snapshot().last.is_none() {
                if stop.load(Ordering::Relaxed) {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            app::change_raw_folder(&status, Some(&cfg_file), &output_cfg, &moved_raws)?;
            status.request(Action::ReadNow);
            Ok(())
        })
    };
    let outcome = app.run();
    stop.store(true, Ordering::Relaxed);
    let _ = emitter.join();
    let changed = user.join().map_err(|_| "the thread that changes the folder ended badly".to_string());
    outcome?;
    changed?.map_err(|e| format!("could not change the RAW folder: {e}"))?;

    let check = || -> Result<(), String> {
        if app.failures > 0 || app.saved.len() != 2 {
            return Err(format!("two saved photos were expected and there are {} (failed readings: {})", app.saved.len(), app.failures));
        }
        // The new capture says it was taken standing up: what is saved is the
        // original, turned.
        let fresh = fresh.clone().turned(TURN);
        match &app.last_image {
            Some(img) if *img == fresh => {}
            Some(img) if *img == stale => return Err("the previous capture was read instead of the new one".into()),
            Some(img) if (img.width, img.height) != (fresh.width, fresh.height) => {
                return Err(format!(
                    "the image read is {} x {} and, turned, it had to be {} x {}",
                    img.width, img.height, fresh.width, fresh.height
                ));
            }
            Some(img) => {
                // Where it differs: helps to tell a broken page from a format error.
                let w = img.width;
                let rows: Vec<usize> = (0..img.height)
                    .filter(|&y| img.rgb[y * w * 3..(y + 1) * w * 3] != fresh.rgb[y * w * 3..(y + 1) * w * 3])
                    .collect();
                let depth_rows = (0..img.height).filter(|&y| img.depth[y * w..(y + 1) * w] != fresh.depth[y * w..(y + 1) * w]).count();
                return Err(format!(
                    "the image read does not match the original: {} differing color rows (from {:?} to {:?}) and {depth_rows} depth rows",
                    rows.len(),
                    rows.first(),
                    rows.last()
                ));
            }
            None => return Err("no image read was left".into()),
        }
        // Each photo: the RAW and the depth in the RAW folder that applied at
        // that time, and the developed photo always in the photo folder.
        for (saved, raws) in app.saved.iter().zip([&folders.raws, &moved_raws]) {
            let len = std::fs::metadata(&saved.dng).map_err(|e| e.to_string())?.len();
            if len < (SENSOR.0 * SENSOR.1 * 8) as u64 {
                return Err(format!("the saved DNG is too small ({len} bytes)"));
            }
            for (extra, folder) in [(&saved.depth, raws), (&saved.picture, &folders.pictures)] {
                let path = extra.as_ref().ok_or("a companion file is missing")?;
                if std::fs::metadata(path).map_err(|e| e.to_string())?.len() == 0 {
                    return Err(format!("{} ended up empty", path.display()));
                }
                if !path.starts_with(folder) {
                    return Err(format!("{} had to end up in {}", path.display(), folder.display()));
                }
            }
            if !saved.dng.starts_with(raws) {
                return Err(format!("{} had to end up in {}", saved.dng.display(), raws.display()));
            }
        }
        // The choice was saved, in a file that can be read again.
        let (stored, _) = Config::load(Some(&cfg_file))?;
        if std::path::Path::new(&stored.output.raw_dir) != moved_raws {
            return Err(format!("the configuration saved \"{}\" as the RAW folder", stored.output.raw_dir));
        }
        // The same has to have reached the state the interface shows.
        let saved = &app.saved[1];
        let shown = status.snapshot();
        let last = shown.last.as_ref().ok_or("the interface did not receive the last photo")?;
        let thumb = last.thumb.as_ref().ok_or("the interface did not receive the thumbnail")?;
        if shown.saved != 2 || shown.failed != 0 || shown.activity.is_some() || last.dng != saved.dng || (thumb.width, thumb.height) != (fresh.width, fresh.height) {
            return Err("the state the interface shows does not match what was saved".into());
        }
        if shown.raws != moved_raws || shown.pictures != folders.pictures || last.picture != saved.picture {
            return Err("the folders the interface shows are not the ones that were used".into());
        }
        Ok(())
    };
    let result = check();
    let _ = std::fs::remove_dir_all(&out_dir);
    result?;
    println!("SELF-TEST PASSED: the image read from the window is identical, bit for bit, to the original");
    println!("turned upright, and every file ended up in its folder, before and after changing the RAW folder.");
    Ok(())
}

/// Leaves the simulated prop open to test the app with a window against it.
/// At 0.7 s it "pulls the trigger"; after that it serves the held capture.
pub fn simulate(seconds: u64) -> Result<(), String> {
    let stop = Arc::new(AtomicBool::new(false));
    let (ready_tx, ready_rx) = channel();
    let emitter = {
        let stop = stop.clone();
        let (stale, fresh) = (demo::image(SENSOR.0, SENSOR.1, 1), demo::image(SENSOR.0, SENSOR.1, 2));
        std::thread::spawn(move || emitter_thread(stop, ready_tx, stale, fresh))
    };
    ready_rx.recv().map_err(|_| "the simulated prop's window did not start".to_string())??;
    println!("Simulated prop for {seconds} s. The app has to use this configuration:");
    for line in [
        "[osc]".to_string(),
        "mode = \"fixed\"".to_string(),
        format!("listen = \"{APP_LISTEN}\""),
        format!("send = \"{PROP_LISTEN}\""),
        "[capture]".to_string(),
        "route = \"window\"".to_string(),
        format!("window_title = \"{TITLE}\""),
        format!("window_class = \"{CLASS}\""),
    ] {
        println!("  {line}");
    }
    std::thread::sleep(Duration::from_secs(seconds));
    stop.store(true, Ordering::Relaxed);
    let _ = emitter.join();
    Ok(())
}
