//! Main loop: listens to the prop over OSC, buzzes the controllers and, when
//! the shutter is fired, reads the raw image page by page and saves it.
//!
//! The reading is closed-loop: the app asks for a page with the `VRCam/Page`
//! parameter, waits to see it (its header says which page it is) and asks for
//! the next one. It does not depend on fixed timings or on the frame rate.
//!
//! The loop also publishes its state (`status::Status`) for the desktop window
//! and draws the same interface in the SteamVR tab.

use crate::capture::{self, WindowCapture};
use crate::channel::{Channel, Via};
use crate::config::{self, Config, OscMode, Route};
use crate::dng::Metadata;
use crate::feed::{self, Feed};
use crate::osc::{Arg, Message};
use crate::output::{self, Folders, Saved};
use crate::phone::{self, Input, Known, Share};
use crate::protocol::{self, Assembler, DecodeError, Frame, Header, Page, RawImage, field, flag, phase};
use crate::status::{self, Action, Activity, LastCapture, Light, Row, Status, Thumb};
use crate::ui::{self, Canvas};
use crate::vr::{self, Hand, PanelEvent, Session};
use crate::vrclog::{self, WorldTracker};
use crate::{nominal, sensor, t, ts, wintime};
use std::collections::{BTreeMap, HashSet};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime};
use vrcam_camera::shared::State;

pub const PARAM_PREFIX: &str = "/avatar/parameters/VRCam/";
const ADDR_AVATAR_CHANGE: &str = "/avatar/change";
const ADDR_PHOTO: &str = "/usercamera/Capture";
const ADDR_PHOTO_MODE: &str = "/usercamera/Mode";
const PHOTO_MODE: i32 = 1;

const LINK_PERIOD: Duration = Duration::from_secs(2);
const PAGE_RESEND: Duration = Duration::from_millis(400);
const PHOTO_SETTLE: Duration = Duration::from_millis(350);
const PHOTO_WAIT: Duration = Duration::from_secs(6);
const PHOTO_POLL: Duration = Duration::from_millis(100);
/// Inexact pages in a row that are tolerated before giving up.
const MAX_INEXACT: usize = 8;

const PUBLISH_PERIOD: Duration = Duration::from_millis(100);
const WINDOW_CHECK: Duration = Duration::from_secs(2);
const VR_RETRY: Duration = Duration::from_secs(5);
const PHONE_RETRY: Duration = Duration::from_secs(3);
const VR_TICK: Duration = Duration::from_millis(20);
/// How often SteamVR is asked what size it renders each eye at.
const EYE_CHECK: Duration = Duration::from_secs(5);
const PANEL_UPLOAD: Duration = Duration::from_millis(100);
/// While a photo is being read the tab is updated less often: drawing and
/// sending it takes time away from the reading and from the shutter haptics.
const PANEL_UPLOAD_READING: Duration = Duration::from_millis(250);
const PANEL_KEY: &str = "vrcam.companion";
const PANEL_NAME: &str = "Nitro Cam";
const PANEL_ICON: usize = 128;
/// Pixels per logical unit of the tab. SteamVR limits the size of the images
/// it accepts without saying how much: if it rejects one, the next is tried.
const PANEL_SCALES: [f32; 2] = [1.5, 1.0];
/// Maximum width of the thumbnail of the last photo.
const THUMB_WIDTH: usize = 720;

/// Logs a line with the time. It goes to the console and, if there is an interface, to its log.
pub fn log(text: &str) {
    let line = format!("[{}] {text}", wintime::clock());
    println!("{line}");
    if let Some(status) = status::sink() {
        status.log(line);
    }
}

/// Changes the RAW folder to the one the user chose: checks that it can be
/// written to, saves it in the configuration and hands it to the main loop,
/// which uses it from the next photo on. `cfg` is the `[output]` section the
/// app started with.
pub fn change_raw_folder(status: &Status, config_path: Option<&Path>, cfg: &config::Output, chosen: &Path) -> Result<(), String> {
    std::fs::create_dir_all(chosen).map_err(|e| {
        t!("could not create the folder {}: {e}", "no se pudo crear la carpeta {}: {e}", "フォルダー {} を作成できませんでした: {e}", chosen.display())
    })?;
    let probe = chosen.join(format!("vrcam-probe-{}.tmp", std::process::id()));
    std::fs::write(&probe, b"").map_err(|e| {
        t!("cannot write to the folder {}: {e}", "no se puede escribir en la carpeta {}: {e}", "フォルダー {} に書き込めません: {e}", chosen.display())
    })?;
    let _ = std::fs::remove_file(&probe);
    let setting = output::raw_dir_setting(cfg, chosen);
    match config_path {
        Some(path) => Config::set_raw_dir(path, &setting).map_err(|e| {
            t!(
                "could not save the folder to the configuration: {e}",
                "no se pudo guardar la carpeta en la configuración: {e}",
                "フォルダーを設定に保存できませんでした: {e}"
            )
        })?,
        None => log(ts!(
            "There is no configuration file to save it in: the RAW folder applies until the app is closed.",
            "No hay un archivo de configuración donde guardarla: la carpeta de los RAW vale hasta cerrar la aplicación.",
            "保存先の設定ファイルがありません。RAWフォルダーはアプリを終了するまで有効です。"
        )),
    }
    status.show_folders(&Folders::of(&config::Output { raw_dir: setting.clone(), ..cfg.clone() }));
    status.request_raw_dir(setting);
    Ok(())
}

#[derive(Clone, Default)]
pub struct Options {
    /// Ends after saving this many captures.
    pub max_captures: Option<u32>,
    /// Ends with an error if this much time passes.
    pub deadline: Option<Duration>,
    /// Reads right away the capture the prop is already holding.
    pub read_now: bool,
    /// The configuration file, whether it exists or not: what is chosen from
    /// the interface is remembered there, and the key of the phone next to it.
    pub config_path: Option<PathBuf>,
}

enum PhotoStep {
    Settle { until: Instant },
    WaitFile { since: Instant, baseline: SystemTime, next_poll: Instant, candidate: Option<(PathBuf, u64)> },
}

struct Reading {
    route: Route,
    tried_photo: bool,
    accept_stale: bool,
    started: Instant,
    last_progress: Instant,
    sent_at: Instant,
    want: usize,
    asm: Option<Assembler>,
    seen_exposing: bool,
    inexact: usize,
    ramp_errors: usize,
    pages_seen: usize,
    note: &'static str,
    photo: PhotoStep,
    photo_misses: usize,
    seen_files: HashSet<PathBuf>,
    debug_frame: Option<(Vec<u8>, usize, usize)>,
    debug_at: Instant,
}

enum Step {
    Continue,
    Done,
    Failed(String),
}

struct SaveResult {
    id: u32,
    /// Full summary, for the log.
    summary: String,
    /// Only the exposure data, for the interface.
    caption: String,
    thumb: Arc<Thumb>,
    size: (usize, usize),
    result: Result<Saved, String>,
}

/// Connection with SteamVR, as the interface shows it.
enum VrLink {
    /// The configuration asks for neither haptics nor the tab.
    Unused,
    Closed,
    Failed,
    Connected,
}

/// The SteamVR tab and what is needed to draw it.
struct PanelState {
    panel: vr::Panel,
    canvas: Canvas,
    /// Position in `PANEL_SCALES`.
    scale: usize,
    hover: Option<Action>,
    pressed: Option<Action>,
    /// State revision and highlighted buttons of the last image sent.
    shown: Option<(u64, Option<Action>, Option<Action>)>,
    upload_at: Instant,
    events: Vec<PanelEvent>,
    /// Room for the image in the color order SteamVR asks for.
    rgba: Vec<u8>,
}

pub struct App {
    cfg: Config,
    opts: Options,
    osc: Channel,
    status: Arc<Status>,
    publish_at: Instant,
    vr: Option<Session>,
    vr_link: VrLink,
    vr_retry: Instant,
    vr_tick_at: Instant,
    vr_note: Option<String>,
    /// Process of the SteamVR that said it is closing: no reconnecting to that one.
    vr_closing: Option<u32>,
    panel: Option<PanelState>,
    /// SteamVR did not accept the tab: it is not tried again in this session.
    panel_off: bool,
    window_seen: bool,
    window_at: Instant,
    osc_seen: bool,
    camera_seen: bool,
    camera_on: Option<bool>,
    /// What the user chose in the prop's menu: 0 is "Auto".
    sensor_menu: Option<i32>,
    /// Pixels SteamVR renders each eye with, if there is a headset.
    eye: Option<(u32, u32)>,
    eye_at: Instant,
    /// Sensor that matches that size.
    sensor_auto: Option<usize>,
    tracker: WorldTracker,
    tracker_at: Instant,
    capture: Option<WindowCapture>,
    left_handed: bool,
    last_saved_id: Option<u32>,
    reading: Option<Reading>,
    link_at: Instant,
    stop: Arc<AtomicBool>,
    save_tx: Sender<SaveResult>,
    save_rx: Receiver<SaveResult>,
    saving: u32,
    pub saved: Vec<Saved>,
    pub failures: u32,
    /// Last image read in full; the self-test compares it with the original.
    pub last_image: Option<RawImage>,
    /// The link with a real phone, if it may be the camera.
    phone: Option<phone::Service>,
    phone_problem: Option<String>,
    /// When to try again to open the link, if it could not be.
    phone_retry: Option<Instant>,
    /// The virtual camera of the PC, if it is on.
    feed: Option<Feed>,
    feed_problem: Option<String>,
    /// Windows has it.
    feed_there: bool,
    /// The desktop view of the prop, which it needs.
    view: feed::View,
    /// Where the devices of SteamVR are, for that link.
    poses: vr::Poses,
    /// What the prop reported, for whoever connects later.
    params: BTreeMap<String, Arg>,
    target: Option<SocketAddr>,
}

fn describe(h: &Header) -> String {
    let t = h.f(field::EXPOSURE_TIME) as f64;
    let n = nominal::snap(h.f(field::F_NUMBER) as f64, nominal::F_NUMBER);
    let iso = nominal::snap(h.f(field::ISO) as f64, nominal::ISO);
    format!("{} s  f/{:.1}  ISO {:.0}  {:.0} mm", nominal::shutter_label(t), n, iso, h.f(field::FOCAL_LENGTH_MM))
}

/// "a", "a and b", "a, b and c".
fn list_text(parts: &[&str]) -> String {
    match parts {
        [] => ts!("no features", "sin funciones", "機能なし").into(),
        [only] => only.to_string(),
        [first @ .., last] => {
            let first = first.join(ts!(", ", ", ", "、"));
            t!("{first} and {last}", "{first} y {last}", "{first}、{last}")
        }
    }
}

/// What a reading says went wrong when nothing from the prop was seen at all.
fn no_page_note() -> &'static str {
    ts!("no page from the prop appeared", "no apareció ninguna página del prop", "カメラのデータページが表示されませんでした")
}

fn open_panel(session: &Session, width_m: f32) -> Result<PanelState, String> {
    let canvas = Canvas::new(PANEL_SCALES[0])?;
    let panel = session.create_panel(PANEL_KEY, PANEL_NAME, width_m)?;
    let size = PANEL_ICON as u32;
    if let Err(e) = session.panel_icon(&panel, &ui::icon_rgba(PANEL_ICON), size, size) {
        log(&t!(
            "SteamVR: could not set the tab icon ({e}).",
            "SteamVR: no se pudo poner el icono de la pestaña ({e}).",
            "SteamVR: タブのアイコンを設定できませんでした ({e})。"
        ));
    }
    Ok(PanelState { panel, canvas, scale: 0, hover: None, pressed: None, shown: None, upload_at: Instant::now(), events: Vec::new(), rgba: Vec::new() })
}

impl App {
    pub fn new(cfg: Config, opts: Options, stop: Arc<AtomicBool>) -> Result<App, String> {
        // A busy port does not prevent starting: the channel reports it and retries.
        let osc = Channel::open(&cfg.osc, PARAM_PREFIX)?;
        let (save_tx, save_rx) = channel();
        let now = Instant::now();
        let uses_vr = cfg.haptics.enabled || cfg.steamvr.panel || cfg.sensor.auto || cfg.phone.enabled;
        Ok(App {
            left_handed: cfg.haptics.hand == "left",
            status: Status::new(&Folders::of(&cfg.output)),
            publish_at: now,
            vr: None,
            vr_link: if uses_vr { VrLink::Closed } else { VrLink::Unused },
            vr_retry: now,
            vr_tick_at: now,
            vr_note: None,
            vr_closing: None,
            panel: None,
            panel_off: false,
            window_seen: false,
            window_at: now,
            osc_seen: false,
            camera_seen: false,
            camera_on: None,
            sensor_menu: None,
            eye: None,
            eye_at: now,
            sensor_auto: None,
            cfg,
            opts,
            osc,
            tracker: WorldTracker::new(vrclog::default_log_dir()),
            tracker_at: now,
            capture: None,
            last_saved_id: None,
            reading: None,
            link_at: now,
            stop,
            save_tx,
            save_rx,
            saving: 0,
            saved: Vec::new(),
            failures: 0,
            last_image: None,
            phone: None,
            phone_problem: None,
            phone_retry: None,
            feed: None,
            feed_problem: None,
            feed_there: vrcam_camera::installed().is_some(),
            view: feed::View::default(),
            poses: vr::Poses::default(),
            params: BTreeMap::new(),
            target: None,
        })
    }

    /// Publishes to this shared state instead of its own, so that a window
    /// shows it and passes on what the user asks for.
    pub fn attach(&mut self, status: Arc<Status>) {
        self.status = status;
    }

    /// For the tests: the devices come from somewhere else than SteamVR.
    pub fn use_poses(&mut self, poses: vr::Poses) {
        self.poses = poses;
    }

    fn send(&self, name: &str, arg: Arg) {
        self.osc.send(&Message::new(&format!("{PARAM_PREFIX}{name}"), arg));
    }

    /// Heartbeat: tells the prop that the app is there and, if known, which
    /// sensor matches the headset. It is repeated because the prop can show up
    /// at any time (another avatar, another instance).
    fn send_link(&mut self, on: bool) {
        self.send("Link", Arg::Bool(on));
        if let (true, Some(number)) = (on, self.sensor_auto) {
            self.send("SensorAuto", Arg::Int(number as i32));
        }
        self.link_at = Instant::now() + LINK_PERIOD;
    }

    /// Follows the size SteamVR renders each eye at and picks the closest sensor.
    fn tick_sensor(&mut self, now: Instant) {
        if !self.cfg.sensor.auto || now < self.eye_at {
            return;
        }
        self.eye_at = now + EYE_CHECK;
        let eye = self.vr.as_ref().and_then(Session::render_size);
        if eye == self.eye {
            return;
        }
        self.eye = eye;
        match eye {
            Some((width, height)) => {
                let number = sensor::closest(width, height, self.cfg.sensor.max);
                self.sensor_auto = Some(number);
                log(&t!(
                    "SteamVR renders {width} × {height} pixels per eye: {} sensor for automatic mode.",
                    "SteamVR dibuja {width} × {height} píxeles por ojo: sensor de {} para el modo automático.",
                    "SteamVRは片目 {width} × {height} ピクセルで描画しています。自動モードのセンサーは {} です。",
                    sensor::label(number)
                ));
                self.send("SensorAuto", Arg::Int(number as i32));
            }
            None => {
                // Without a headset there is nothing to choose with: the prop goes back to its default size.
                self.sensor_auto = None;
                self.send("SensorAuto", Arg::Int(0));
            }
        }
    }

    /// Sensor size in use and who chose it, for the interface.
    fn sensor_text(&self) -> Option<String> {
        if !self.camera_seen {
            return None;
        }
        match (self.sensor_menu, self.sensor_auto) {
            (Some(chosen), _) if chosen >= 1 => {
                Some(t!("Sensor: {}, set in the menu", "Sensor: {}, fijado en el menú", "センサー: {}（メニューで指定）", sensor::label(chosen as usize)))
            }
            (_, Some(number)) => {
                Some(t!("Sensor: {}, from the headset", "Sensor: {}, según el visor", "センサー: {}（自動・ヘッドセット）", sensor::label(number)))
            }
            (Some(_), None) => Some(t!("Sensor: {}, default", "Sensor: {}, por defecto", "センサー: {}（既定）", sensor::label(sensor::DEFAULT))),
            (None, None) => None,
        }
    }

    fn hand(&self) -> Hand {
        if self.left_handed { Hand::Left } else { Hand::Right }
    }

    /// The connection with SteamVR, only if haptics are enabled.
    fn haptics(&self) -> Option<&Session> {
        self.vr.as_ref().filter(|_| self.cfg.haptics.enabled)
    }

    fn buzz(&self, millis: u32, scale: f32) {
        if let Some(session) = self.haptics() {
            session.buzz(self.hand(), millis, self.cfg.haptics.strength * scale);
        }
    }

    fn connect_vr(&mut self, now: Instant) {
        let want_panel = self.cfg.steamvr.panel && !self.panel_off;
        // The automatic sensor also needs SteamVR: it asks it for the size per
        // eye. And the phone, to know where the headset is.
        if !(self.cfg.haptics.enabled || want_panel || self.cfg.sensor.auto || self.phone.is_some()) || now < self.vr_retry {
            return;
        }
        self.vr_retry = now + VR_RETRY;
        // It only connects if SteamVR is already open, and never to the one that is closing.
        let server = vr::server_pid();
        if server.is_none() || server == self.vr_closing {
            if server.is_none() {
                self.vr_closing = None;
            }
            self.vr_note = None;
            self.vr_link = VrLink::Closed;
            return;
        }
        self.vr_closing = None;
        match Session::connect() {
            Ok(mut session) => {
                session.share_poses(&self.poses);
                let mut parts = Vec::new();
                if self.cfg.haptics.enabled {
                    parts.push(ts!("haptics", "vibración", "振動"));
                }
                if want_panel {
                    match open_panel(&session, self.cfg.steamvr.panel_width_m) {
                        Ok(panel) => {
                            self.panel = Some(panel);
                            parts.push(ts!("dashboard tab", "pestaña en el tablero", "ダッシュボードのタブ"));
                        }
                        Err(e) => {
                            self.panel_off = true;
                            log(&t!(
                                "SteamVR: could not create the dashboard tab ({e}).",
                                "SteamVR: no se pudo crear la pestaña del tablero ({e}).",
                                "SteamVR: ダッシュボードのタブを作成できませんでした ({e})。"
                            ));
                        }
                    }
                }
                if self.cfg.sensor.auto {
                    parts.push(ts!("automatic sensor", "sensor automático", "自動センサー"));
                }
                log(&t!("SteamVR: connected ({}).", "SteamVR: conectado ({}).", "SteamVR: 接続しました（{}）。", list_text(&parts)));
                self.vr = Some(session);
                self.vr_note = None;
                self.vr_link = VrLink::Connected;
            }
            Err(e) => {
                // The same reason is not repeated on every retry.
                if self.vr_note.as_deref() != Some(e.as_str()) {
                    log(&t!(
                        "SteamVR: could not connect ({e}). Retrying every {} s.",
                        "SteamVR: no se pudo conectar ({e}). Se reintenta cada {} s.",
                        "SteamVR: 接続できませんでした ({e})。{} 秒ごとに再試行します。",
                        VR_RETRY.as_secs()
                    ));
                    self.vr_note = Some(e);
                }
                self.vr_link = VrLink::Failed;
            }
        }
    }

    /// Looks after SteamVR: connection, closing notice and dashboard tab.
    fn tick_vr(&mut self, now: Instant) {
        if now < self.vr_tick_at {
            return;
        }
        self.vr_tick_at = now + VR_TICK;
        if self.vr.is_none() {
            self.connect_vr(now);
        }
        let Some(session) = &self.vr else { return };
        if session.quitting() {
            // The tab goes away with the connection.
            self.panel = None;
            self.vr = None;
            self.vr_link = VrLink::Closed;
            self.vr_closing = vr::server_pid();
            self.vr_retry = now + VR_RETRY;
            log(ts!(
                "SteamVR is closing: the connection was released.",
                "SteamVR se está cerrando: se soltó la conexión.",
                "SteamVRが終了中のため、接続を解除しました。"
            ));
            return;
        }
        self.tick_panel(now);
    }

    fn tick_panel(&mut self, now: Instant) {
        let (Some(session), Some(p)) = (&self.vr, &mut self.panel) else { return };
        let mut rejected = false;
        let mut clicked = None;
        session.panel_events(&p.panel, &mut p.events);
        for event in p.events.drain(..) {
            let over = |x: f32, y: f32| ui::hit(x * ui::WIDTH as f32, y * ui::HEIGHT as f32);
            match event {
                PanelEvent::Move { x, y } => p.hover = over(x, y),
                PanelEvent::Press { x, y } => {
                    p.hover = over(x, y);
                    p.pressed = p.hover;
                }
                PanelEvent::Release { x, y } => {
                    p.hover = over(x, y);
                    // It counts as a click if it is released over the same button that was pressed.
                    clicked = p.pressed.take().filter(|pressed| Some(*pressed) == p.hover).or(clicked);
                }
                PanelEvent::Leave => {
                    p.hover = None;
                    p.pressed = None;
                }
                PanelEvent::ImageFailed => rejected = true,
            }
        }
        if let Some(action) = clicked {
            ui::perform(&self.status, action);
        }
        // The first image is always sent; after that, only with the tab in view.
        let visible = p.shown.is_none() || session.panel_active(&p.panel);
        // The revision is read before the state: if it changes in between, it is drawn again.
        let key = (self.status.revision(), p.hover, p.pressed);
        if !rejected && visible && p.shown != Some(key) && now >= p.upload_at {
            p.upload_at = now + if self.reading.is_some() { PANEL_UPLOAD_READING } else { PANEL_UPLOAD };
            p.canvas.draw(&self.status.snapshot(), p.hover, p.pressed);
            let (w, h) = (p.canvas.width() as u32, p.canvas.height() as u32);
            p.canvas.rgba_into(&mut p.rgba);
            match session.panel_image(&mut p.panel, &p.rgba, w, h) {
                Ok(()) => p.shown = Some(key),
                Err(e) => {
                    log(&t!(
                        "SteamVR: did not accept the tab image ({e}).",
                        "SteamVR: no aceptó la imagen de la pestaña ({e}).",
                        "SteamVR: タブの画像が受け付けられませんでした ({e})。"
                    ));
                    rejected = true;
                }
            }
        }
        if !rejected {
            return;
        }
        // A smaller image is tried; if that fails too, the tab is removed.
        let smaller = PANEL_SCALES.get(p.scale + 1).and_then(|scale| Canvas::new(*scale).ok());
        match smaller {
            Some(canvas) => {
                p.scale += 1;
                p.canvas = canvas;
                p.shown = None;
                log(ts!(
                    "SteamVR: retrying the tab with a lower-resolution image.",
                    "SteamVR: se reintenta la pestaña con una imagen de menor resolución.",
                    "SteamVR: 解像度を下げた画像でタブを再試行します。"
                ));
            }
            None => {
                if let Some(p) = self.panel.take() {
                    session.destroy_panel(p.panel);
                }
                self.panel_off = true;
                log(ts!(
                    "SteamVR: the dashboard tab was removed. The desktop window keeps working.",
                    "SteamVR: se retira la pestaña del tablero. La ventana del escritorio sigue funcionando.",
                    "SteamVR: ダッシュボードのタブを取り外しました。デスクトップのウィンドウは引き続き使えます。"
                ));
            }
        }
    }

    fn close_vr(&mut self) {
        if let (Some(session), Some(p)) = (&self.vr, self.panel.take()) {
            session.destroy_panel(p.panel);
        }
        self.vr = None;
    }

    fn haptic_test(&self) {
        let Some(session) = self.haptics() else { return };
        let hands: Vec<&str> = [(Hand::Right, ts!("right", "derecha", "右手")), (Hand::Left, ts!("left", "izquierda", "左手"))]
            .into_iter()
            .filter(|(hand, _)| session.buzz(*hand, 150, self.cfg.haptics.strength))
            .map(|(_, name)| name)
            .collect();
        if hands.is_empty() {
            log(ts!(
                "Haptics test: SteamVR reports no connected controller.",
                "Prueba de vibración: SteamVR no informa ningún control conectado.",
                "振動テスト: SteamVRに接続中のコントローラーがありません。"
            ));
        } else {
            let hands = hands.join(ts!(" and ", " y mano ", "と"));
            log(&t!("Haptics test sent: {hands} hand.", "Prueba de vibración enviada: mano {hands}.", "振動テストを送信しました: {hands}。"));
        }
    }

    /// Handles what was requested with the buttons of the interface.
    fn handle_requests(&mut self) {
        for action in self.status.take_requests() {
            match action {
                Action::ReadNow => {
                    if self.reading.is_none() {
                        log(ts!(
                            "Reading the held photo, requested from the interface.",
                            "Lectura de la foto retenida, pedida desde la interfaz.",
                            "保持中の写真を読み込みます（画面から要求）。"
                        ));
                        self.start_reading(true);
                    }
                }
                Action::HapticTest => self.haptic_test(),
                Action::ConnectPhone => self.connect_phone(),
                Action::ForgetPhones => self.forget_phones(),
                Action::ToggleFeed => self.toggle_feed(),
                // Opening folders and files, choosing the RAW folder and start
                // with Windows are handled by the interface.
                Action::OpenFolder | Action::OpenRaws | Action::ChooseRaws | Action::OpenLast | Action::ToggleAutostart => {}
            }
        }
        // The RAW folder the user chose applies from the next photo on.
        if let Some(setting) = self.status.take_raw_dir() {
            self.cfg.output.raw_dir = setting;
            let folders = Folders::of(&self.cfg.output);
            log(&t!("RAW files are now saved in {}", "Los RAW se guardan desde ahora en {}", "今後のRAWの保存先: {}", folders.raws.display()));
            self.status.show_folders(&folders);
        }
    }

    fn tell_phone(&self, input: Input) {
        if let Some(phone) = &self.phone {
            phone.post(input);
        }
    }

    /// Opens the link a real phone connects to.
    fn start_phone(&mut self) {
        self.phone_retry = None;
        let (cfg, capture) = (&self.cfg.phone, &self.cfg.capture);
        // The configuration was checked when it was read.
        let Ok(listen) = cfg.listen.parse() else { return };
        let share = cfg.share_to.parse().ok().map(|to| Share { to, tracker: (cfg.share_as == "vmt").then_some(cfg.share_index) });
        let started = phone::Service::start(phone::Setup {
            listen,
            bitrate: cfg.bitrate_mbps * 1_000_000,
            window_class: capture.window_class.clone(),
            window_title: capture.window_title.clone(),
            config: self.opts.config_path.clone(),
            share,
            poses: self.poses.clone(),
            target: self.osc.target(),
        });
        match started {
            Ok(service) => {
                log(&t!(
                    "Phone as camera: listening on port {}.",
                    "Celular como cámara: se escucha en el puerto {}.",
                    "スマホカメラ: ポート {} で待ち受けています。",
                    service.port()
                ));
                for (name, value) in &self.params {
                    service.post(Input::Param(name.clone(), value.clone()));
                }
                self.phone = Some(service);
                self.phone_problem = None;
                if matches!(self.vr_link, VrLink::Unused) {
                    self.vr_link = VrLink::Closed;
                }
            }
            Err(problem) => {
                // For example, the previous companion that is still closing.
                self.phone_retry = Some(Instant::now() + PHONE_RETRY);
                if self.phone_problem.as_ref() == Some(&problem) {
                    return;
                }
                log(&t!(
                    "Phone as camera: {problem}. Retrying every {} s.",
                    "Celular como cámara: {problem}. Se reintenta cada {} s.",
                    "スマホカメラ: {problem}。{} 秒ごとに再試行します。",
                    PHONE_RETRY.as_secs()
                ));
                self.phone_problem = Some(problem);
            }
        }
    }

    /// The user wants to connect a phone: from here on the link stays open,
    /// also the next time the app starts.
    fn connect_phone(&mut self) {
        if self.phone.is_none() {
            self.start_phone();
            if self.phone.is_none() {
                return;
            }
            self.remember_phone(true);
        }
        self.tell_phone(Input::AskCode);
    }

    /// No phone connects any more: the key changes and the link is closed.
    fn forget_phones(&mut self) {
        let Some(service) = self.phone.take() else { return };
        service.post(Input::Forget);
        drop(service);
        self.remember_phone(false);
        log(ts!(
            "The paired phones were forgotten and the link is off.",
            "Se olvidaron los celulares conectados y el enlace quedó desactivado.",
            "登録済みのスマホを解除し、接続を無効にしました。"
        ));
    }

    fn remember_phone(&mut self, on: bool) {
        if self.cfg.phone.enabled == on {
            return;
        }
        self.cfg.phone.enabled = on;
        let Some(path) = &self.opts.config_path else { return };
        if let Err(e) = Config::set_phone(path, on) {
            log(&t!(
                "The choice about the phone could not be saved ({e}); it applies until the app is closed.",
                "No se pudo guardar la elección sobre el celular ({e}); vale hasta cerrar la aplicación.",
                "スマホの設定を保存できませんでした ({e})。アプリを終了するまでの間だけ有効です。"
            ));
        }
    }

    /// The PC has one more camera, which shows what the one of the avatar sees.
    fn start_feed(&mut self) {
        match Feed::start(&self.cfg.capture.window_class, &self.cfg.capture.window_title) {
            Ok(feed) => {
                self.feed = Some(feed);
                self.feed_problem = None;
            }
            Err(e) => {
                let problem = e.message();
                log(&t!("Virtual camera: {problem}", "Cámara virtual: {problem}", "仮想カメラ: {problem}"));
                self.feed_problem = Some(problem);
            }
        }
    }

    fn toggle_feed(&mut self) {
        let on = self.feed.is_none();
        if on {
            self.start_feed();
            if self.feed.is_none() {
                return;
            }
            log(ts!(
                "Virtual camera on: in OBS, add a video capture device and choose \"Nitro Cam\".",
                "Cámara virtual activada: en OBS, agregue un dispositivo de captura de video y elija «Nitro Cam».",
                "仮想カメラをオンにしました。OBSで「映像キャプチャデバイス」を追加し、「Nitro Cam」を選んでください。"
            ));
        } else {
            self.feed = None;
            log(ts!("Virtual camera off.", "Cámara virtual desactivada.", "仮想カメラをオフにしました。"));
        }
        self.cfg.virtual_camera.enabled = on;
        let Some(path) = &self.opts.config_path else { return };
        if let Err(e) = Config::set_virtual_camera(path, on) {
            log(&t!(
                "The choice about the virtual camera could not be saved ({e}); it applies until the app is closed.",
                "No se pudo guardar la elección sobre la cámara virtual ({e}); vale hasta cerrar la aplicación.",
                "仮想カメラの設定を保存できませんでした ({e})。アプリを終了するまでの間だけ有効です。"
            ));
        }
    }

    /// Tells the virtual camera how the prop is, and asks the prop for its
    /// desktop view while some program looks.
    fn tick_feed(&mut self, now: Instant) {
        let said = |name: &str| self.params.get(name).and_then(Arg::as_bool);
        let phone = said("Phone") == Some(true);
        // A prop that did not say whether it is on may be.
        let camera = said("On").or(self.camera_seen.then_some(true));
        let watched = self.feed.as_ref().is_some_and(Feed::watched);
        if let Some(on) = self.view.wanted(now, watched, camera == Some(true) && !phone) {
            self.send("Monitor", Arg::Bool(on));
        }
        let view = self.view.on();
        if let Some(feed) = &mut self.feed {
            feed.game(feed::Game { camera, phone, view });
        }
    }

    fn feed_row(&self) -> Row {
        let Some(feed) = &self.feed else {
            return match &self.feed_problem {
                Some(problem) => Row::new(Light::Bad, problem.clone()),
                None if self.feed_there => Row::new(Light::Off, ts!("Not in use", "Sin usar", "未使用")),
                None => Row::new(Light::Off, ts!("Not on this PC: the installer adds it", "No está en este equipo: la agrega el instalador", "未インストール（インストーラーで追加されます）")),
            };
        };
        if !self.feed_there {
            return Row::new(Light::Warn, ts!("Not on this PC: the installer adds it", "No está en este equipo: la agrega el instalador", "未インストール（インストーラーで追加されます）"));
        }
        if !feed.watched() {
            return Row::new(Light::Good, ts!("Ready · choose \"Nitro Cam\" in OBS", "Lista · elija «Nitro Cam» en OBS", "準備完了 · OBSで「Nitro Cam」を選択"));
        }
        let missing = match feed.state() {
            State::Picture => return Row::new(Light::Good, ts!("In use by another program", "En uso por otro programa", "ほかのアプリで使用中")),
            State::NoGame => ts!("In use · VRChat is not open", "En uso · VRChat no está abierto", "使用中 · VRChatが起動していません"),
            State::Minimized => ts!("In use · the VRChat window is minimized", "En uso · la ventana de VRChat está minimizada", "使用中 · VRChatのウィンドウが最小化されています"),
            State::ViewOff => ts!("In use · the desktop view is off", "En uso · la vista en PC está apagada", "使用中 · デスクトップ表示がオフです"),
            State::CameraOff => ts!("In use · the camera is off", "En uso · la cámara está apagada", "使用中 · カメラの電源がオフです"),
            State::Starting | State::Closed => ts!("In use · starting", "En uso · iniciando", "使用中 · 開始しています"),
        };
        Row::new(Light::Warn, missing)
    }

    fn phone_row(&self) -> Row {
        let Some(phone) = &self.phone else {
            return match &self.phone_problem {
                Some(problem) => Row::new(Light::Bad, problem.clone()),
                None => Row::new(Light::Off, ts!("Not in use", "Sin usar", "未使用")),
            };
        };
        let s = phone.summary();
        let Some(model) = &s.phone else {
            return Row::new(Light::Off, ts!("Waiting for the phone", "Esperando al celular", "スマホの接続待ち"));
        };
        match (s.calibrating, s.moving, s.known) {
            (true, ..) => Row::new(Light::Warn, t!("{model} · calibrating", "{model} · calibrando", "{model} · キャリブレーション中")),
            (_, true, Known::Near) => {
                Row::new(Light::Warn, t!("{model} · is the camera, not calibrated", "{model} · es la cámara, sin calibrar", "{model} · カメラとして動作中（未調整）"))
            }
            (_, true, _) => Row::new(Light::Good, t!("{model} · is the camera", "{model} · es la cámara", "{model} · カメラとして動作中")),
            (_, false, _) => Row::new(Light::Good, t!("{model} · connected", "{model} · conectado", "{model} · 接続済み")),
        }
    }

    fn activity(&self) -> Option<Activity> {
        if let Some(r) = &self.reading {
            return Some(match &r.asm {
                Some(asm) => {
                    let total = asm.page_count().max(1);
                    Activity {
                        text: t!(
                            "Reading the photo · page {} of {total}",
                            "Leyendo la foto · página {} de {total}",
                            "写真を読み込み中 · {}/{total} ページ",
                            r.want.min(total)
                        ),
                        progress: Some(r.want.saturating_sub(1).min(total) as f32 / total as f32),
                    }
                }
                None if r.seen_exposing => Activity { text: ts!("Exposing", "Exponiendo", "露光中").into(), progress: None },
                None => Activity {
                    text: ts!("Waiting for the photo from the prop", "Esperando la foto del prop", "カメラからの写真を待機中").into(),
                    progress: None,
                },
            });
        }
        (self.saving > 0).then(|| Activity { text: ts!("Saving the photo", "Guardando la foto", "写真を保存中").into(), progress: Some(1.0) })
    }

    /// Updates the state the interface shows.
    fn publish(&mut self, now: Instant) {
        if now < self.publish_at {
            return;
        }
        self.publish_at = now + PUBLISH_PERIOD;
        if now >= self.window_at {
            self.window_at = now + WINDOW_CHECK;
            let c = &self.cfg.capture;
            let seen = capture::find_window(&c.window_class, &c.window_title).is_some();
            if self.window_seen && !seen {
                // VRChat closed: what was known about it no longer holds.
                self.osc_seen = false;
                self.camera_seen = false;
                self.camera_on = None;
                self.sensor_menu = None;
            }
            self.window_seen = seen;
            self.feed_there = vrcam_camera::installed().is_some();
        }
        let trouble = self.osc.trouble();
        let vrchat = match (self.window_seen, self.osc_seen) {
            (true, true) => match self.osc.via() {
                Via::Port => {
                    Row::new(Light::Good, t!("Open · OSC on port {}", "Abierto · OSC por el puerto {}", "起動中 · OSC ポート {}", self.osc.fixed_port()))
                }
                _ => Row::new(Light::Good, ts!("Open · OSC via OSCQuery", "Abierto · OSC por OSCQuery", "起動中 · OSCQuery経由のOSC")),
            },
            (true, false) => match &trouble {
                Some(trouble) => Row::new(Light::Bad, t!("Open · {trouble}", "Abierto · {trouble}", "起動中 · {trouble}")),
                None => Row::new(Light::Warn, ts!("Open · no OSC messages yet", "Abierto · sin mensajes OSC todavía", "起動中 · OSCメッセージ未受信")),
            },
            (false, true) => {
                Row::new(Light::Warn, ts!("OSC arriving · window not found", "Llega OSC · no se ve la ventana", "OSC受信中 · ウィンドウが見つかりません"))
            }
            (false, false) => match &trouble {
                // With the fixed port it is worth knowing before opening VRChat.
                Some(trouble) if self.osc.mode() == OscMode::Fixed => {
                    let mut text = trouble.clone();
                    if let Some(first) = text.get_mut(..1) {
                        first.make_ascii_uppercase();
                    }
                    Row::new(Light::Bad, t!("{text} · retrying", "{text} · se reintenta", "{text} · 再試行します"))
                }
                _ => Row::new(Light::Off, ts!("Not running", "No está abierto", "起動していません")),
            },
        };
        let camera = match (self.camera_seen, self.camera_on) {
            (true, Some(true)) => {
                Row::new(Light::Good, ts!("Detected on the avatar · on", "Detectada en el avatar · encendida", "アバターで検出 · 電源オン"))
            }
            (true, Some(false)) => {
                Row::new(Light::Good, ts!("Detected on the avatar · off", "Detectada en el avatar · apagada", "アバターで検出 · 電源オフ"))
            }
            (true, None) => Row::new(Light::Good, ts!("Detected on the avatar", "Detectada en el avatar", "アバターで検出")),
            (false, _) => Row::new(
                if self.osc_seen { Light::Warn } else { Light::Off },
                ts!("No signal from the prop yet", "Sin señales del prop todavía", "カメラからの信号はまだありません"),
            ),
        };
        let haptics = self.cfg.haptics.enabled;
        let steamvr = match self.vr_link {
            VrLink::Unused => Row::new(Light::Off, ts!("Disabled in the configuration", "Desactivado en la configuración", "設定で無効")),
            VrLink::Closed => Row::new(Light::Off, ts!("Not running", "No está abierto", "起動していません")),
            VrLink::Failed => Row::new(Light::Bad, ts!("Could not connect · retrying", "No se pudo conectar · se reintenta", "接続できません · 再試行します")),
            VrLink::Connected => Row::new(
                Light::Good,
                match (haptics, self.panel.is_some()) {
                    (true, true) => ts!("Connected: haptics and tab", "Conectado: vibración y pestaña", "接続済み: 振動とタブ"),
                    (true, false) => ts!("Connected: haptics", "Conectado: vibración", "接続済み: 振動"),
                    (false, true) => ts!("Connected: tab", "Conectado: pestaña", "接続済み: タブ"),
                    (false, false) if self.cfg.sensor.auto => ts!("Connected: automatic sensor", "Conectado: sensor automático", "接続済み: 自動センサー"),
                    (false, false) => ts!("Connected", "Conectado", "接続済み"),
                },
            ),
        };
        let haptics_ready = self.haptics().is_some();
        let activity = self.activity();
        if self.reading.is_some() {
            self.tell_phone(Input::Reading(Some(activity.as_ref().and_then(|a| a.progress).unwrap_or(0.0) as f64)));
        }
        let (phone, phone_on) = (self.phone_row(), self.phone.is_some());
        let (feed, feed_on, feed_there) = (self.feed_row(), self.feed.is_some(), self.feed_there);
        let sensor = self.sensor_text();
        let (saved, failed) = (self.saved.len() as u32, self.failures);
        self.status.update(|s| {
            s.vrchat = vrchat;
            s.camera = camera;
            s.steamvr = steamvr;
            s.haptics_ready = haptics_ready;
            s.activity = activity;
            s.sensor = sensor;
            s.saved = saved;
            s.failed = failed;
            s.phone = phone;
            s.phone_on = phone_on;
            s.feed = feed;
            s.feed_on = feed_on;
            s.feed_there = feed_there;
        });
    }

    /// Keeps what the prop reported and passes it on to the phone. The place
    /// of the camera is left out: it is the phone that sends it.
    fn note_param(&mut self, m: &Message) {
        let Some(name) = m.addr.strip_prefix(PARAM_PREFIX) else { return };
        let Some(value) = m.args.first() else { return };
        if name.starts_with("Ph") && name != "Phone" {
            return;
        }
        self.tell_phone(Input::Param(name.to_owned(), value.clone()));
        if let ("Monitor", Some(on)) = (name, value.as_bool()) {
            self.view.reported(on);
        }
        self.params.insert(name.to_owned(), value.clone());
    }

    fn on_message(&mut self, m: &Message) {
        if m.addr == ADDR_AVATAR_CHANGE {
            // Another avatar or a reload: the prop's capture counter starts over.
            if self.camera_seen {
                log(ts!("VRChat reports an avatar change.", "VRChat avisa un cambio de avatar.", "VRChatからアバター変更の通知がありました。"));
            }
            self.last_saved_id = None;
            self.camera_seen = false;
            self.camera_on = None;
            self.sensor_menu = None;
            self.params.clear();
            self.view.avatar(match m.args.first() {
                Some(Arg::Str(id)) => id,
                _ => "",
            });
            self.tell_phone(Input::Avatar);
            self.send_link(true);
            // The new avatar may bring the prop in a different state.
            self.osc.request_values(Instant::now());
            return;
        }
        let Some(name) = m.addr.strip_prefix(PARAM_PREFIX) else { return };
        if !self.camera_seen {
            self.camera_seen = true;
            log(ts!("Camera detected on the avatar.", "Cámara detectada en el avatar.", "アバターでカメラを検出しました。"));
        }
        if name == "Sensor" {
            // It is a number, not a switch: 0 is "Auto".
            if let Some(chosen) = m.args.first().and_then(Arg::as_f32) {
                self.sensor_menu = Some(chosen.round() as i32);
            }
            return;
        }
        let Some(on) = m.args.first().and_then(Arg::as_bool) else { return };
        match name {
            "On" => self.camera_on = Some(on),
            "Left" => {
                if self.cfg.haptics.hand == "auto" {
                    self.left_handed = on;
                }
            }
            "Half" if on => self.buzz(12, 0.5),
            "AFLock" if on => {
                if let Some(session) = self.haptics() {
                    session.double_tick(self.hand(), self.cfg.haptics.strength);
                }
            }
            "Full" if on => {
                self.buzz(35, 1.0);
                if self.reading.is_none() {
                    self.start_reading(false);
                }
            }
            _ => {}
        }
    }

    fn start_reading(&mut self, accept_stale: bool) {
        let now = Instant::now();
        let route = match self.cfg.capture.route() {
            Route::Photo => Route::Photo,
            _ => Route::Window,
        };
        let mut r = Reading {
            route,
            tried_photo: route == Route::Photo,
            accept_stale,
            started: now,
            last_progress: now,
            sent_at: now,
            want: 1,
            asm: None,
            seen_exposing: false,
            inexact: 0,
            ramp_errors: 0,
            pages_seen: 0,
            note: no_page_note(),
            photo: PhotoStep::Settle { until: now + PHOTO_SETTLE },
            photo_misses: 0,
            seen_files: HashSet::new(),
            debug_frame: None,
            debug_at: now,
        };
        self.request_page(&mut r);
        self.reading = Some(r);
    }

    fn request_page(&self, r: &mut Reading) {
        self.send("Page", Arg::Float(r.want as f32 / 100.0));
        r.sent_at = Instant::now();
        r.photo = PhotoStep::Settle { until: r.sent_at + PHOTO_SETTLE };
    }

    fn on_page(&mut self, r: &mut Reading, page: Page) -> Step {
        let h = &page.header;
        r.pages_seen += 1;
        if h.flags & flag::LEFT_HANDED != 0 && self.cfg.haptics.hand == "auto" {
            self.left_handed = true;
        }
        if h.phase == phase::EXPOSING {
            r.seen_exposing = true;
            r.last_progress = Instant::now();
            r.note = ts!("the exposure did not finish", "la exposición no terminó", "露光が完了しませんでした");
            return Step::Continue;
        }
        if h.phase != phase::LATCHED || h.page == 0 {
            r.note = ts!("the prop holds no capture", "el prop no tiene ninguna captura retenida", "カメラに保持中の撮影データがありません");
            return Step::Continue;
        }
        if r.asm.is_none() {
            if !r.accept_stale {
                // Is it the capture of this shot or the previous one, still held?
                let age = h.f(field::NOW_S) - h.f(field::TIME_S);
                let elapsed = r.started.elapsed().as_secs_f32();
                if Some(h.capture_id) == self.last_saved_id || (!r.seen_exposing && age > elapsed + 0.75) {
                    r.note = ts!("only the previous capture was seen", "solo se vio la captura anterior", "前回の撮影データしか見つかりませんでした");
                    return Step::Continue;
                }
            }
            match Assembler::new(h) {
                Ok(a) => r.asm = Some(a),
                Err(e) => return Step::Failed(e.to_string()),
            }
            if r.seen_exposing && h.f(field::EXPOSURE_TIME) > 0.3 {
                // End of a long exposure.
                self.buzz(20, 0.8);
            }
        }
        let asm = r.asm.as_mut().unwrap();
        if h.capture_id != asm.header.capture_id {
            // The shutter was fired again in the middle of the reading: start over with the new one.
            r.asm = None;
            r.want = 1;
            r.last_progress = Instant::now();
            self.request_page(r);
            return Step::Continue;
        }
        if h.page as usize != r.want {
            return Step::Continue;
        }
        match asm.add(&page) {
            Ok(()) => {
                r.last_progress = Instant::now();
                r.inexact = 0;
                match asm.next_missing() {
                    Some(next) => {
                        r.want = next;
                        self.request_page(r);
                        Step::Continue
                    }
                    None => Step::Done,
                }
            }
            Err(DecodeError::Inexact { ramp_errors }) => {
                r.inexact += 1;
                r.ramp_errors = ramp_errors;
                r.note = ts!("the page bytes arrive altered", "los bytes de la página llegan alterados", "ページのデータが変化した状態で届いています");
                if r.inexact >= MAX_INEXACT {
                    Step::Failed(t!(
                        "page {} arrives altered ({ramp_errors} values of the calibration ramp do not match): something modifies the image between the prop and the capture",
                        "la página {} llega alterada ({ramp_errors} valores de la rampa de calibración no coinciden): algo modifica la imagen entre el prop y la captura",
                        "ページ {} が変化した状態で届いています（キャリブレーション用ランプの値が {ramp_errors} 個一致しません）。カメラからキャプチャまでの間で映像が加工されています",
                        r.want
                    ))
                } else {
                    Step::Continue
                }
            }
            Err(e) => Step::Failed(e.to_string()),
        }
    }

    fn step_window(&mut self, r: &mut Reading) -> Step {
        if self.capture.as_ref().is_some_and(|c| !c.is_alive()) {
            self.capture = None;
        }
        if self.capture.is_none() {
            let c = &self.cfg.capture;
            let Some(hwnd) = capture::find_window(&c.window_class, &c.window_title) else {
                return Step::Failed(t!("window \"{}\" not found", "no se encontró la ventana \"{}\"", "ウィンドウ「{}」が見つかりません", c.window_title));
            };
            match WindowCapture::open(hwnd) {
                Ok(c) => self.capture = Some(c),
                Err(e) => return Step::Failed(e),
            }
        }
        let cap = self.capture.as_mut().unwrap();
        if cap.is_minimized() {
            r.note = ts!("the VRChat window is minimized", "la ventana de VRChat está minimizada", "VRChatのウィンドウが最小化されています");
        }
        let hint = cap.client_hint();
        let page = match cap.latest() {
            Ok(Some(c)) => {
                let frame = Frame { data: c.data, width: c.width, height: c.height, stride: c.stride, bpp: 4, bgr: true };
                let found = protocol::find_page(&frame, hint);
                if found.is_err() && r.debug_at <= Instant::now() {
                    r.debug_frame = Some((c.data.to_vec(), c.width, c.height));
                    r.debug_at = Instant::now() + Duration::from_millis(500);
                }
                found
            }
            Ok(None) => {
                std::thread::sleep(Duration::from_millis(1));
                return Step::Continue;
            }
            Err(e) => {
                self.capture = None;
                return Step::Failed(e);
            }
        };
        match page {
            Ok(p) => self.on_page(r, p),
            Err(_) => Step::Continue,
        }
    }

    fn newest_photo(&self, baseline: SystemTime, seen: &HashSet<PathBuf>) -> Option<(PathBuf, u64)> {
        let root = output::vrchat_photo_dir(&self.cfg.capture);
        let now = wintime::now();
        let mut best: Option<(SystemTime, PathBuf, u64)> = None;
        for dir in [root.join(format!("{:04}-{:02}", now.year, now.month)), root] {
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            for e in entries.flatten() {
                let path = e.path();
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                if !name.starts_with("vrchat_") || !name.ends_with(".png") || seen.contains(&path) {
                    continue;
                }
                let Ok(meta) = e.metadata() else { continue };
                let Ok(modified) = meta.modified() else { continue };
                if modified < baseline {
                    continue;
                }
                if best.as_ref().is_none_or(|(t, _, _)| modified > *t) {
                    best = Some((modified, path, meta.len()));
                }
            }
        }
        best.map(|(_, p, len)| (p, len))
    }

    fn step_photo(&mut self, r: &mut Reading) -> Step {
        let now = Instant::now();
        std::thread::sleep(Duration::from_millis(3));
        match &mut r.photo {
            PhotoStep::Settle { until } => {
                if now >= *until {
                    if self.cfg.capture.photo_set_mode {
                        self.osc.send(&Message::new(ADDR_PHOTO_MODE, Arg::Int(PHOTO_MODE)));
                    }
                    let args = match self.cfg.capture.photo_trigger.as_str() {
                        "true" => vec![Arg::Bool(true)],
                        "int" => vec![Arg::Int(1)],
                        _ => vec![],
                    };
                    self.osc.send(&Message { addr: ADDR_PHOTO.into(), args });
                    r.photo = PhotoStep::WaitFile {
                        since: now,
                        baseline: SystemTime::now() - Duration::from_secs(1),
                        next_poll: now + PHOTO_POLL,
                        candidate: None,
                    };
                }
                Step::Continue
            }
            PhotoStep::WaitFile { since, baseline, next_poll, candidate } => {
                if since.elapsed() > PHOTO_WAIT {
                    return Step::Failed(t!(
                        "VRChat saved no photo: open the VRChat camera (it stays open, there is no need to hold it)",
                        "VRChat no guardó ninguna foto: abra la cámara de VRChat (queda abierta, no hace falta sostenerla)",
                        "VRChatが写真を保存しませんでした。VRChatカメラを開いてください（開いたままで構いません。手に持つ必要はありません）"
                    ));
                }
                if now < *next_poll {
                    return Step::Continue;
                }
                *next_poll = now + PHOTO_POLL;
                let found = self.newest_photo(*baseline, &r.seen_files);
                // The file is read once its size stops changing between two polls.
                let stable = matches!((&found, &*candidate), (Some(a), Some(b)) if a == b && a.1 > 0);
                if !stable {
                    *candidate = found;
                    return Step::Continue;
                }
                let (path, _) = found.unwrap();
                r.seen_files.insert(path.clone());
                let page = output::read_png(&path).ok().and_then(|pic| {
                    let frame = Frame {
                        data: &pic.data,
                        width: pic.width,
                        height: pic.height,
                        stride: pic.width * pic.bpp,
                        bpp: pic.bpp,
                        bgr: false,
                    };
                    protocol::find_page(&frame, None).ok()
                });
                let Some(page) = page else {
                    r.photo_misses += 1;
                    r.note = ts!(
                        "the VRChat camera photo does not contain the prop's page",
                        "la foto de la cámara de VRChat no trae la página del prop",
                        "VRChatカメラの写真にカメラのデータページが写っていません"
                    );
                    if r.photo_misses >= 2 {
                        return Step::Failed(t!(
                            "the VRChat camera photos do not contain the prop's page (is the camera pointing elsewhere, or is the world altering the image?)",
                            "las fotos de la cámara de VRChat no traen la página del prop (¿la cámara apunta a otro lado o el mundo altera la imagen?)",
                            "VRChatカメラの写真にカメラのデータページが写っていません（VRChatカメラが別の方向を向いているか、ワールドが映像を加工している可能性があります）"
                        ));
                    }
                    r.photo = PhotoStep::Settle { until: now + PHOTO_SETTLE };
                    return Step::Continue;
                };
                if self.cfg.capture.photo_cleanup {
                    // It is a data page generated by this reading, not a photo.
                    let _ = std::fs::remove_file(&path);
                }
                let wanted = r.want;
                let step = self.on_page(r, page);
                if matches!(step, Step::Continue) && r.want == wanted {
                    // It was not the requested page (or it is still exposing): another photo.
                    r.photo = PhotoStep::Settle { until: Instant::now() + PHOTO_SETTLE };
                }
                step
            }
        }
    }

    fn dump_debug(&self, r: &mut Reading) -> Option<PathBuf> {
        if !self.cfg.capture.debug_dump {
            return None;
        }
        let (bgra, w, h) = r.debug_frame.take()?;
        let rgb: Vec<u8> = bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect();
        let dir = Folders::of(&self.cfg.output).diagnostics();
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(format!("NitroCam_failed_reading_{}.png", wintime::now().file_stamp()));
        output::write_png(&path, w, h, png::ColorType::Rgb, png::BitDepth::Eight, &rgb).ok()?;
        Some(path)
    }

    fn finish(&mut self, mut r: Reading) {
        let Some(asm) = r.asm.take() else { return };
        let pages = asm.page_count();
        let Some((header, image)) = asm.finish() else { return };
        // A shot taken with the phone standing up is saved upright.
        let image = image.turned(header.turn());
        self.last_saved_id = Some(header.capture_id);
        self.tracker.refresh();
        let meta = Metadata {
            header: header.clone(),
            time: wintime::now(),
            world: self.tracker.info.clone(),
            software: format!("Nitro Cam Companion {}", env!("CARGO_PKG_VERSION")),
        };
        let caption = describe(&header);
        let size = (image.width, image.height);
        let summary = t!(
            "{caption}  ({} × {}, {pages} pages in {:.2} s)",
            "{caption}  ({} × {}, {pages} páginas en {:.2} s)",
            "{caption}  ({} × {}、{pages} ページ、{:.2} 秒)",
            image.width,
            image.height,
            r.started.elapsed().as_secs_f32()
        );
        self.last_image = Some(image.clone());
        self.saving += 1;
        let tx = self.save_tx.clone();
        let out_cfg = self.cfg.output.clone();
        // Saving takes time; it is done apart so as not to delay the shutter haptics.
        std::thread::spawn(move || {
            let result = output::save_capture(&out_cfg, &image, &meta).map_err(|e| e.to_string());
            let thumb = Arc::new(Thumb::from_raw(&image, THUMB_WIDTH));
            let _ = tx.send(SaveResult { id: header.capture_id, summary, caption, thumb, size, result });
        });
    }

    fn step_reading(&mut self) {
        let Some(mut r) = self.reading.take() else { return };
        let timeout = Duration::from_millis(self.cfg.capture.timeout_ms);
        let mut step = match r.route {
            Route::Photo => self.step_photo(&mut r),
            _ => {
                if r.sent_at.elapsed() > PAGE_RESEND {
                    self.request_page(&mut r);
                }
                self.step_window(&mut r)
            }
        };
        if matches!(step, Step::Continue) && r.last_progress.elapsed() > timeout {
            step = Step::Failed(t!("timed out: {}", "tiempo agotado: {}", "タイムアウト: {}", r.note));
        }
        match step {
            Step::Continue => self.reading = Some(r),
            Step::Done => {
                for _ in 0..2 {
                    self.send("Page", Arg::Float(0.0));
                }
                self.finish(r);
            }
            Step::Failed(reason) => {
                let exact_problem = r.inexact > 0;
                if r.route == Route::Window && !r.tried_photo && !exact_problem && self.cfg.capture.route() == Route::Auto {
                    log(&t!(
                        "Reading through the window gave no result ({reason}). Trying the VRChat camera.",
                        "Lectura por la ventana sin resultado ({reason}). Se prueba con la cámara de VRChat.",
                        "ウィンドウからの読み込みに失敗しました ({reason})。VRChatカメラで試します。"
                    ));
                    let now = Instant::now();
                    r.route = Route::Photo;
                    r.tried_photo = true;
                    r.last_progress = now;
                    r.asm = None;
                    r.want = 1;
                    r.note = no_page_note();
                    self.request_page(&mut r);
                    self.reading = Some(r);
                    return;
                }
                self.send("Page", Arg::Float(0.0));
                self.failures += 1;
                self.tell_phone(Input::Reading(None));
                log(&t!("Could not read the capture: {reason}.", "No se pudo leer la captura: {reason}.", "撮影データを読み込めませんでした: {reason}。"));
                if let Some(path) = self.dump_debug(&mut r) {
                    log(&t!("  Diagnostic image: {}", "  Imagen de diagnóstico: {}", "  診断用の画像: {}", path.display()));
                }
            }
        }
    }

    fn drain_saves(&mut self) {
        while let Ok(done) = self.save_rx.try_recv() {
            self.saving -= 1;
            match done.result {
                Ok(saved) => {
                    log(&t!("Capture {}: {}", "Captura {}: {}", "撮影 {}: {}", done.id, done.summary));
                    log(&format!("  {}", saved.dng.display()));
                    if let Some(picture) = &saved.picture {
                        log(&format!("  {}", picture.display()));
                    }
                    if let Some(phone) = &self.phone {
                        phone.photo(self.saved.len() as u32 + 1, done.caption.clone(), done.thumb.clone(), done.size, saved.picture.clone());
                    }
                    let last = LastCapture {
                        summary: done.caption,
                        dng: saved.dng.clone(),
                        picture: saved.picture.clone(),
                        thumb: Some(done.thumb),
                    };
                    self.status.update(|s| s.last = Some(last));
                    self.saved.push(saved);
                }
                Err(e) => {
                    self.failures += 1;
                    self.tell_phone(Input::Reading(None));
                    log(&t!("Capture {}: could not be saved: {e}", "Captura {}: no se pudo guardar: {e}", "撮影 {}: 保存できませんでした: {e}", done.id));
                }
            }
        }
    }

    pub fn run(&mut self) -> Result<(), String> {
        let started = Instant::now();
        self.tracker.refresh();
        self.send_link(true);
        if self.cfg.phone.enabled {
            self.start_phone();
        }
        if self.cfg.virtual_camera.enabled {
            self.start_feed();
        }
        if self.opts.read_now {
            self.start_reading(true);
        }
        let mut inbox = Vec::new();
        let outcome = loop {
            if self.stop.load(Ordering::Relaxed) {
                break Ok(());
            }
            if self.opts.deadline.is_some_and(|d| started.elapsed() > d) {
                break Err(t!("timed out", "tiempo agotado", "タイムアウト"));
            }
            inbox.clear();
            self.osc.poll(&mut inbox);
            self.osc_seen |= !inbox.is_empty();
            for m in &inbox {
                self.on_message(m);
                self.note_param(m);
            }
            let now = Instant::now();
            self.osc.tick(now, self.window_seen);
            let target = Some(self.osc.target());
            if self.target != target {
                self.target = target;
                self.tell_phone(Input::Target(self.osc.target()));
            }
            for m in self.osc.take_values() {
                self.note_param(&m);
                // It is the prop's state on connecting, not something that just happened:
                // only what describes a state is taken. The shutter and the focus
                // are events and are not repeated from here.
                let name = m.addr.strip_prefix(PARAM_PREFIX);
                if matches!(name, Some("On" | "Left" | "Sensor")) {
                    self.on_message(&m);
                }
            }
            if now >= self.link_at {
                self.send_link(true);
            }
            self.tick_vr(now);
            self.tick_sensor(now);
            self.handle_requests();
            self.tick_feed(now);
            if self.phone_retry.is_some_and(|at| now >= at) {
                self.start_phone();
            }
            self.drain_saves();
            if self.reading.is_some() {
                self.step_reading();
            } else {
                if now >= self.tracker_at {
                    self.tracker.refresh();
                    self.tracker_at = now + Duration::from_secs(2);
                }
                std::thread::sleep(Duration::from_millis(3));
            }
            self.publish(now);
            let finished = self.saved.len() as u32 + self.failures;
            if self.reading.is_none() && self.saving == 0 && self.opts.max_captures.is_some_and(|n| finished >= n) {
                break Ok(());
            }
        };
        // The camera goes back to the hand.
        self.phone = None;
        // And the window, to the game.
        self.feed = None;
        self.tick_feed(Instant::now());
        // Leaves the prop at rest and waits for the saves in progress.
        self.send("Page", Arg::Float(0.0));
        self.send("Link", Arg::Bool(false));
        self.reading = None;
        let end = Instant::now() + Duration::from_secs(20);
        while self.saving > 0 && Instant::now() < end {
            self.drain_saves();
            std::thread::sleep(Duration::from_millis(10));
        }
        self.close_vr();
        self.publish_at = Instant::now();
        self.publish(self.publish_at);
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::list_text;

    #[test]
    fn lists_read_naturally() {
        assert_eq!(list_text(&[]), "no features");
        assert_eq!(list_text(&["haptics"]), "haptics");
        assert_eq!(list_text(&["haptics", "automatic sensor"]), "haptics and automatic sensor");
        assert_eq!(list_text(&["haptics", "dashboard tab", "automatic sensor"]), "haptics, dashboard tab and automatic sensor");
    }
}
