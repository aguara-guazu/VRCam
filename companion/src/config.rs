//! App configuration (`vrcam-companion.toml`).
//!
//! Everything is optional: without a file the defaults are used, which are the
//! ones in the templates.
//!
//! The file lives in the user's data folder (`%APPDATA%\VRCam Companion`),
//! because an app installed in "Program Files" cannot write next to its
//! executable. If there is a file next to the executable, that one wins: it
//! serves to carry the app in a loose folder and for development.

use crate::i18n::{self, Lang};
use crate::t;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const FILE_NAME: &str = "vrcam-companion.toml";
/// The app's folder inside the user's data folder.
pub const APP_FOLDER: &str = "VRCam Companion";

/// Commented templates, one per language. They differ only in the comments; a
/// test verifies that each one matches the defaults.
pub const TEMPLATE_EN: &str = r#"# Nitro Cam Companion — configuration. Every key is optional.

[ui]
# Language of the app: "auto", "en" (English), "es" (español) or "ja" (日本語).
# "auto" uses the language chosen in the installer and, without an installer,
# the language of Windows. It can also be changed from the tray icon's menu.
language = "auto"

[osc]
# How it connects to VRChat:
#   "auto"      through OSCQuery, with a port of its own that does not compete
#               with other apps; if VRChat does not answer, also through the
#               fixed port.
#   "oscquery"  through OSCQuery only.
#   "fixed"     through the fixed port in `listen` only.
mode = "auto"
# Fixed port VRChat sends to (VRChat's output, 9001 by default).
listen = "127.0.0.1:9001"
# Port VRChat listens on (VRChat's input, 9000 by default). With OSCQuery the
# one VRChat announces is used.
send = "127.0.0.1:9000"

[output]
# Nitro Cam folder. Empty = Pictures\Nitro Cam, or Pictures\VRCam if you already
# have it. Developed photos go in its `pictures` subfolder.
dir = ""
# Folder for the RAW files (DNG and depth). Empty = the `raws` subfolder of the
# Nitro Cam folder. Choose it from the tray icon's menu, with
# "Choose RAW folder…".
raw_dir = ""
# Also saves the depth as a 16-bit PNG, next to the RAW.
depth_png = true
# Also saves the developed photo as an 8-bit PNG, in `pictures`.
picture_png = true

[haptics]
enabled = true
# Strength of the haptic pulse, from 0 to 1.
strength = 0.7
# Trigger hand: "auto" follows the camera's left-handed mode; "right" or "left" fix it.
hand = "auto"

[capture]
# "window": reads the VRChat window. "photo": uses the VRChat camera and its PNG files.
# "auto": the window first and, if the page does not appear, the VRChat camera.
route = "auto"
window_title = "VRChat"
window_class = "UnityWndClass"
# Longest time without progress before a readout is abandoned, in milliseconds.
timeout_ms = 4000
# VRChat photo folder for the "photo" route. Empty = Pictures\VRChat.
photo_dir = ""
# On the "photo" route, deletes the photos that turn out to be data pages of the camera.
photo_cleanup = true
# Argument sent with /usercamera/Capture: "none", "true" or "int".
# The VRChat documentation does not specify it; if the camera does not shoot, try another.
photo_trigger = "none"
# Before shooting, asks the VRChat camera for photo mode (/usercamera/Mode 1).
photo_set_mode = true
# Saves the captured image when a readout fails, for diagnosis.
debug_dump = true

[window]
# When the window is closed, the app stays open in the system tray.
close_to_tray = true
# Starts without showing the window, with the tray icon only.
start_hidden = false

[steamvr]
# Shows the app as a tab in the SteamVR dashboard.
panel = true
# Width of the tab inside the headset, in meters.
panel_width_m = 2.0

[sensor]
# Chooses the camera's sensor size from the pixels SteamVR renders for each eye.
# The camera's menu (Settings → Sensor) wins when it is not on "Auto".
auto = true
# The largest it may choose: 1 = 1620 × 1080, 2 = 2160 × 1440,
# 3 = 2700 × 1800, 4 = 3240 × 2160, 5 = 3840 × 2560. The large ones need more
# video memory and more time per photo.
max = 5

[updates]
# Looks for new versions of the app on GitHub and downloads them. They are only
# installed when you say so, from the tray icon's menu.
check = true

[phone]
# Lets an Android phone be the camera: it moves it and shows what it sees. The
# "Connect phone" button of the window turns it on; "Forget", off.
enabled = false
# Address and port where the phone connects, on the local network.
listen = "0.0.0.0:29570"
# Quality of the image on the phone, in megabits per second.
bitrate_mbps = 20
# Also sends where the phone is to another program through OSC: an address with
# a port, such as 127.0.0.1:39570. Empty = it is not sent.
share_to = ""
# How it is sent: "vmt" for Virtual Motion Tracker, which makes the phone one
# more tracker of SteamVR; "pose" for /vrcam/phone/pose with seven numbers: the
# place in meters and how it is turned, as a quaternion, in Unity's axes.
share_as = "vmt"
# Number of the tracker in Virtual Motion Tracker, from 0 to 57.
share_index = 0

[virtual_camera]
# Shows what the camera sees as one more camera of this PC, "Nitro Cam", for OBS and
# other programs that use cameras. The button of the window turns it on and off.
enabled = false
"#;

pub const TEMPLATE_ES: &str = r#"# Nitro Cam Companion — configuración. Todas las claves son opcionales.

[ui]
# Idioma de la aplicación: "auto", "en" (English), "es" (español) o "ja" (日本語).
# "auto" usa el idioma elegido en el instalador y, sin instalador, el de
# Windows. También se cambia desde el menú del icono de la bandeja.
language = "auto"

[osc]
# Cómo se conecta con VRChat:
#   "auto"      por OSCQuery, con un puerto propio que no compite con otras
#               aplicaciones; si VRChat no responde, también por el puerto
#               fijo.
#   "oscquery"  solo por OSCQuery.
#   "fixed"     solo por el puerto fijo de `listen`.
mode = "auto"
# Puerto fijo donde VRChat envía (salida de VRChat, 9001 por defecto).
listen = "127.0.0.1:9001"
# Puerto donde VRChat escucha (entrada de VRChat, 9000 por defecto). Con
# OSCQuery se usa el que VRChat anuncia.
send = "127.0.0.1:9000"

[output]
# Carpeta de Nitro Cam. Vacío = Imágenes\Nitro Cam, o Imágenes\VRCam si ya la
# tiene. Las fotos reveladas van en su subcarpeta `pictures`.
dir = ""
# Carpeta de los RAW (DNG y profundidad). Vacío = subcarpeta `raws` de la
# carpeta de Nitro Cam. Se elige desde el menú del icono de la bandeja, con
# «Elegir carpeta de los RAW…».
raw_dir = ""
# Guarda además la profundidad en un PNG de 16 bits, junto al RAW.
depth_png = true
# Guarda además la foto revelada en un PNG de 8 bits, en `pictures`.
picture_png = true

[haptics]
enabled = true
# Fuerza de la vibración, de 0 a 1.
strength = 0.7
# Mano del gatillo: "auto" sigue el modo zurdo de la cámara; "right" o "left" la fijan.
hand = "auto"

[capture]
# "window": lee la ventana de VRChat. "photo": usa la cámara de VRChat y sus PNG.
# "auto": ventana primero y, si no aparece la página, cámara de VRChat.
route = "auto"
window_title = "VRChat"
window_class = "UnityWndClass"
# Tiempo máximo sin avances antes de abandonar una lectura, en milisegundos.
timeout_ms = 4000
# Carpeta de fotos de VRChat para la ruta "photo". Vacío = Imágenes\VRChat.
photo_dir = ""
# En la ruta "photo", borra las fotos que resultan ser páginas de datos de la cámara.
photo_cleanup = true
# Argumento que acompaña a /usercamera/Capture: "none", "true" o "int".
# La documentación de VRChat no lo especifica; si la cámara no dispara, probar otro.
photo_trigger = "none"
# Antes de disparar, pide a la cámara de VRChat el modo de foto (/usercamera/Mode 1).
photo_set_mode = true
# Guarda la imagen capturada cuando una lectura falla, para diagnóstico.
debug_dump = true

[window]
# Al cerrar la ventana, la aplicación sigue abierta en la bandeja del sistema.
close_to_tray = true
# Arranca sin mostrar la ventana, solo con el icono de la bandeja.
start_hidden = false

[steamvr]
# Muestra la aplicación como pestaña en el tablero de SteamVR.
panel = true
# Ancho de la pestaña dentro del visor, en metros.
panel_width_m = 2.0

[sensor]
# Elige el tamaño del sensor de la cámara según los píxeles con que SteamVR
# dibuja cada ojo. El menú de la cámara (Ajustes → Sensor) manda cuando no está
# en «Automático».
auto = true
# El más grande que puede elegir: 1 = 1620 × 1080, 2 = 2160 × 1440,
# 3 = 2700 × 1800, 4 = 3240 × 2160, 5 = 3840 × 2560. Los grandes piden más
# memoria de video y más tiempo por foto.
max = 5

[updates]
# Busca versiones nuevas de la aplicación en GitHub y las descarga. Solo se
# instalan cuando usted lo indica, desde el menú del icono de la bandeja.
check = true

[phone]
# Permite que un celular Android sea la cámara: la mueve y muestra lo que ve.
# El botón «Conectar celular» de la ventana lo activa; «Olvidar» lo desactiva.
enabled = false
# Dirección y puerto donde se conecta el celular, en la red local.
listen = "0.0.0.0:29570"
# Calidad de la imagen en el celular, en megabits por segundo.
bitrate_mbps = 20
# Envía además la posición del celular a otro programa por OSC: una dirección
# con puerto, como 127.0.0.1:39570. Vacío = no se envía.
share_to = ""
# Cómo se envía: "vmt" para Virtual Motion Tracker, que convierte el celular en
# un rastreador más de SteamVR; "pose" para /vrcam/phone/pose con siete números:
# la posición en metros y el giro, como cuaternión, en los ejes de Unity.
share_as = "vmt"
# Número del rastreador en Virtual Motion Tracker, de 0 a 57.
share_index = 0

[virtual_camera]
# Muestra lo que ve la cámara como una cámara más de este equipo, «Nitro Cam», para
# OBS y otros programas que usan cámaras. Se activa con el botón de la ventana.
enabled = false
"#;

pub const TEMPLATE_JA: &str = r#"# Nitro Cam Companion — 設定ファイル。すべての項目は省略できます。

[ui]
# アプリの言語: "auto"、"en" (English)、"es" (español)、"ja" (日本語)。
# "auto" はインストーラーで選んだ言語を使い、インストーラーを使っていない
# 場合は Windows の言語を使います。トレイアイコンのメニューからも変更できます。
language = "auto"

[osc]
# VRChat との接続方法:
#   "auto"      OSCQuery を使い、ほかのアプリと競合しない専用ポートで
#               接続します。VRChat が応答しない場合は固定ポートも
#               使います。
#   "oscquery"  OSCQuery のみ。
#   "fixed"     `listen` の固定ポートのみ。
mode = "auto"
# VRChat の送信先となる固定ポート（VRChat の出力、既定は 9001）。
listen = "127.0.0.1:9001"
# VRChat が受信するポート（VRChat の入力、既定は 9000）。OSCQuery では
# VRChat が通知するポートを使います。
send = "127.0.0.1:9000"

[output]
# Nitro Cam のフォルダー。空欄 = ピクチャ\Nitro Cam（すでに ピクチャ\VRCam が
# ある場合はそちら）。現像済みの写真はその中の `pictures` に保存されます。
dir = ""
# RAW（DNG と深度）のフォルダー。空欄 = Nitro Cam フォルダー内の `raws`。
# トレイアイコンのメニューの「RAWフォルダーを選択…」で
# 選べます。
raw_dir = ""
# 深度を 16 ビット PNG としても RAW と同じ場所に保存します。
depth_png = true
# 現像済みの写真を 8 ビット PNG として `pictures` に保存します。
picture_png = true

[haptics]
enabled = true
# 振動の強さ（0 ～ 1）。
strength = 0.7
# シャッターを切る手: "auto" はカメラの左利きモードに従います。"right" または "left" で固定します。
hand = "auto"

[capture]
# "window": VRChat のウィンドウを読み取ります。"photo": VRChat カメラとその PNG を使います。
# "auto": まずウィンドウを使い、ページが見つからない場合は VRChat カメラを使います。
route = "auto"
window_title = "VRChat"
window_class = "UnityWndClass"
# 読み込みが進まないまま中止するまでの最長時間（ミリ秒）。
timeout_ms = 4000
# "photo" の場合に使う VRChat の写真フォルダー。空欄 = ピクチャ\VRChat。
photo_dir = ""
# "photo" の場合、カメラのデータページだった写真を削除します。
photo_cleanup = true
# /usercamera/Capture に付ける引数: "none"、"true"、"int"。
# VRChat のドキュメントに記載がないため、カメラが撮影しない場合は別の値を試してください。
photo_trigger = "none"
# 撮影の前に VRChat カメラを写真モードにします（/usercamera/Mode 1）。
photo_set_mode = true
# 読み込みに失敗したとき、診断用にキャプチャした画像を保存します。
debug_dump = true

[window]
# ウィンドウを閉じても、アプリはシステムトレイで動き続けます。
close_to_tray = true
# ウィンドウを表示せず、トレイアイコンだけで起動します。
start_hidden = false

[steamvr]
# SteamVR ダッシュボードにアプリをタブとして表示します。
panel = true
# ヘッドセット内でのタブの幅（メートル）。
panel_width_m = 2.0

[sensor]
# SteamVR が片目あたりに描画するピクセル数に合わせて、カメラのセンサーサイズを
# 選びます。カメラのメニュー（設定 → センサー）が「オート」以外のときは、
# メニューが優先されます。
auto = true
# 選択できる最大サイズ: 1 = 1620 × 1080、2 = 2160 × 1440、
# 3 = 2700 × 1800、4 = 3240 × 2160、5 = 3840 × 2560。大きいほどビデオメモリと
# 1 枚あたりの時間が多く必要です。
max = 5

[updates]
# アプリの新しいバージョンをGitHubで確認し、ダウンロードします。
# インストールは、トレイアイコンのメニューから指示したときだけ行います。
check = true

[phone]
# Android スマホをカメラとして使えるようにします。スマホでカメラを動かし、映像を
# 見られます。ウィンドウの「スマホを接続」で有効、「解除」で無効になります。
enabled = false
# スマホが接続するアドレスとポート（ローカルネットワーク）。
listen = "0.0.0.0:29570"
# スマホに送る映像の品質（Mbps）。
bitrate_mbps = 20
# スマホの位置を OSC でほかのプログラムにも送ります。127.0.0.1:39570 のように
# ポート付きのアドレスを指定します。空欄 = 送信しません。
share_to = ""
# 送信形式: "vmt" は Virtual Motion Tracker 用で、スマホが SteamVR の
# トラッカーになります。"pose" は /vrcam/phone/pose に 7 つの数値（位置
# [メートル] と回転のクォータニオン、Unity の座標軸）を送ります。
share_as = "vmt"
# Virtual Motion Tracker でのトラッカー番号（0 ～ 57）。
share_index = 0

[virtual_camera]
# カメラの映像を、このパソコンのカメラ「Nitro Cam」として OBS などのアプリで使える
# ようにします。ウィンドウのボタンで切り替えられます。
enabled = false
"#;

/// The template in that language.
pub fn template_in(lang: Lang) -> &'static str {
    i18n::pick(lang, TEMPLATE_EN, TEMPLATE_ES, TEMPLATE_JA)
}

/// The template in the language in use.
pub fn template() -> &'static str {
    template_in(i18n::lang())
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ui {
    /// `auto` or a language code (`en`, `es`, `ja`).
    pub language: String,
}

impl Default for Ui {
    fn default() -> Self {
        Ui { language: "auto".into() }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Osc {
    pub mode: String,
    pub listen: String,
    pub send: String,
}

impl Default for Osc {
    fn default() -> Self {
        Osc { mode: "auto".into(), listen: "127.0.0.1:9001".into(), send: "127.0.0.1:9000".into() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OscMode {
    Auto,
    OscQuery,
    Fixed,
}

impl Osc {
    pub fn mode(&self) -> OscMode {
        match self.mode.as_str() {
            "fixed" => OscMode::Fixed,
            "oscquery" => OscMode::OscQuery,
            _ => OscMode::Auto,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Output {
    pub dir: String,
    pub raw_dir: String,
    pub depth_png: bool,
    pub picture_png: bool,
}

impl Default for Output {
    fn default() -> Self {
        Output { dir: String::new(), raw_dir: String::new(), depth_png: true, picture_png: true }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HapticsCfg {
    pub enabled: bool,
    pub strength: f32,
    pub hand: String,
}

impl Default for HapticsCfg {
    fn default() -> Self {
        HapticsCfg { enabled: true, strength: 0.7, hand: "auto".into() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Window,
    Photo,
    Auto,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Capture {
    pub route: String,
    pub window_title: String,
    pub window_class: String,
    pub timeout_ms: u64,
    pub photo_dir: String,
    pub photo_cleanup: bool,
    pub photo_trigger: String,
    pub photo_set_mode: bool,
    pub debug_dump: bool,
}

impl Default for Capture {
    fn default() -> Self {
        Capture {
            route: "auto".into(),
            window_title: "VRChat".into(),
            window_class: "UnityWndClass".into(),
            timeout_ms: 4000,
            photo_dir: String::new(),
            photo_cleanup: true,
            photo_trigger: "none".into(),
            photo_set_mode: true,
            debug_dump: true,
        }
    }
}

impl Capture {
    pub fn route(&self) -> Route {
        match self.route.as_str() {
            "window" => Route::Window,
            "photo" => Route::Photo,
            _ => Route::Auto,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Window {
    pub close_to_tray: bool,
    pub start_hidden: bool,
}

impl Default for Window {
    fn default() -> Self {
        Window { close_to_tray: true, start_hidden: false }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Updates {
    pub check: bool,
}

impl Default for Updates {
    fn default() -> Self {
        Updates { check: true }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SteamVr {
    pub panel: bool,
    pub panel_width_m: f32,
}

impl Default for SteamVr {
    fn default() -> Self {
        SteamVr { panel: true, panel_width_m: 2.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sensor {
    pub auto: bool,
    pub max: usize,
}

impl Default for Sensor {
    fn default() -> Self {
        Sensor { auto: true, max: crate::sensor::SIZES.len() }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Phone {
    pub enabled: bool,
    pub listen: String,
    pub bitrate_mbps: u32,
    pub share_to: String,
    pub share_as: String,
    pub share_index: i32,
}

impl Default for Phone {
    fn default() -> Self {
        Phone { enabled: false, listen: "0.0.0.0:29570".into(), bitrate_mbps: 20, share_to: String::new(), share_as: "vmt".into(), share_index: 0 }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VirtualCamera {
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub ui: Ui,
    pub osc: Osc,
    pub output: Output,
    pub haptics: HapticsCfg,
    pub capture: Capture,
    pub window: Window,
    pub steamvr: SteamVr,
    pub updates: Updates,
    pub sensor: Sensor,
    pub phone: Phone,
    pub virtual_camera: VirtualCamera,
}

impl Config {
    pub fn parse(text: &str) -> Result<Config, String> {
        let cfg: Config = toml::from_str(text).map_err(|e| e.to_string())?;
        if cfg.ui.language != "auto" && Lang::ALL.iter().all(|lang| lang.code() != cfg.ui.language) {
            return Err(t!(
                "ui.language = \"{}\": expected auto, en, es or ja",
                "ui.language = \"{}\": se espera auto, en, es o ja",
                "ui.language = \"{}\": auto、en、es、ja のいずれかを指定してください",
                cfg.ui.language
            ));
        }
        if !matches!(cfg.osc.mode.as_str(), "auto" | "oscquery" | "fixed") {
            return Err(t!(
                "osc.mode = \"{}\": expected auto, oscquery or fixed",
                "osc.mode = \"{}\": se espera auto, oscquery o fixed",
                "osc.mode = \"{}\": auto、oscquery、fixed のいずれかを指定してください",
                cfg.osc.mode
            ));
        }
        let share = Some(&cfg.phone.share_to).filter(|to| !to.is_empty());
        let addresses = [("osc.listen", &cfg.osc.listen), ("osc.send", &cfg.osc.send), ("phone.listen", &cfg.phone.listen)];
        for (key, value) in addresses.into_iter().chain(share.map(|to| ("phone.share_to", to))) {
            if value.parse::<std::net::SocketAddr>().is_err() {
                return Err(t!(
                    "{key} = \"{value}\": expected an address with a port, such as 127.0.0.1:9001",
                    "{key} = \"{value}\": se espera una dirección con puerto, como 127.0.0.1:9001",
                    "{key} = \"{value}\": 127.0.0.1:9001 のように、ポート付きのアドレスを指定してください"
                ));
            }
        }
        if !(3..=80).contains(&cfg.phone.bitrate_mbps) {
            return Err(t!(
                "phone.bitrate_mbps = {}: expected a number from 3 to 80",
                "phone.bitrate_mbps = {}: se espera un número de 3 a 80",
                "phone.bitrate_mbps = {}: 3 ～ 80 の数値を指定してください",
                cfg.phone.bitrate_mbps
            ));
        }
        if !matches!(cfg.phone.share_as.as_str(), "vmt" | "pose") {
            return Err(t!(
                "phone.share_as = \"{}\": expected vmt or pose",
                "phone.share_as = \"{}\": se espera vmt o pose",
                "phone.share_as = \"{}\": vmt、pose のいずれかを指定してください",
                cfg.phone.share_as
            ));
        }
        if !(0..=57).contains(&cfg.phone.share_index) {
            return Err(t!(
                "phone.share_index = {}: expected a number from 0 to 57",
                "phone.share_index = {}: se espera un número de 0 a 57",
                "phone.share_index = {}: 0 ～ 57 の数値を指定してください",
                cfg.phone.share_index
            ));
        }
        let sensors = crate::sensor::SIZES.len();
        if !(1..=sensors).contains(&cfg.sensor.max) {
            return Err(t!(
                "sensor.max = {}: expected a number from 1 to {sensors}",
                "sensor.max = {}: se espera un número de 1 a {sensors}",
                "sensor.max = {}: 1 ～ {sensors} の数値を指定してください",
                cfg.sensor.max
            ));
        }
        if !matches!(cfg.capture.route.as_str(), "window" | "photo" | "auto") {
            return Err(t!(
                "capture.route = \"{}\": expected window, photo or auto",
                "capture.route = \"{}\": se espera window, photo o auto",
                "capture.route = \"{}\": window、photo、auto のいずれかを指定してください",
                cfg.capture.route
            ));
        }
        if !matches!(cfg.capture.photo_trigger.as_str(), "none" | "true" | "int") {
            return Err(t!(
                "capture.photo_trigger = \"{}\": expected none, true or int",
                "capture.photo_trigger = \"{}\": se espera none, true o int",
                "capture.photo_trigger = \"{}\": none、true、int のいずれかを指定してください",
                cfg.capture.photo_trigger
            ));
        }
        if !matches!(cfg.haptics.hand.as_str(), "auto" | "right" | "left") {
            return Err(t!(
                "haptics.hand = \"{}\": expected auto, right or left",
                "haptics.hand = \"{}\": se espera auto, right o left",
                "haptics.hand = \"{}\": auto、right、left のいずれかを指定してください",
                cfg.haptics.hand
            ));
        }
        if !(0.5..=5.0).contains(&cfg.steamvr.panel_width_m) {
            return Err(t!(
                "steamvr.panel_width_m = {}: expected a value between 0.5 and 5",
                "steamvr.panel_width_m = {}: se espera un valor entre 0.5 y 5",
                "steamvr.panel_width_m = {}: 0.5 ～ 5 の値を指定してください",
                cfg.steamvr.panel_width_m
            ));
        }
        Ok(cfg)
    }

    /// Default path: the file next to the executable if it exists; otherwise
    /// the one in the user's data folder (whether it exists yet or not).
    pub fn default_path() -> Option<PathBuf> {
        let beside = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join(FILE_NAME)));
        let user = crate::output::app_data_dir().map(|dir| dir.join(APP_FOLDER).join(FILE_NAME));
        Config::pick_path(beside, user)
    }

    fn pick_path(beside: Option<PathBuf>, user: Option<PathBuf>) -> Option<PathBuf> {
        match beside {
            Some(path) if path.is_file() => Some(path),
            beside => user.or(beside),
        }
    }

    /// Reads the configuration. Without `path`, uses the default file if it exists.
    pub fn load(path: Option<&Path>) -> Result<(Config, Option<PathBuf>), String> {
        let (path, required) = match path {
            Some(p) => (Some(p.to_path_buf()), true),
            None => (Config::default_path(), false),
        };
        let Some(path) = path else { return Ok((Config::default(), None)) };
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            // Without a file the defaults are used.
            Err(e) if !required && e.kind() == std::io::ErrorKind::NotFound => return Ok((Config::default(), None)),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        let text = Config::decode(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        Config::parse(text).map(|c| (c, Some(path.clone()))).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The file has to be UTF-8. A file that exists and cannot be read is an
    /// error: carrying on with the defaults would hide the problem.
    fn decode(bytes: &[u8]) -> Result<&str, String> {
        if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
            return Err(t!(
                "it is UTF-16 and UTF-8 is expected. Save it as UTF-8 from the editor, or delete it and use \"Open configuration\" in the tray icon's menu, which creates {FILE_NAME} again",
                "está en UTF-16 y se espera UTF-8. Guárdelo como UTF-8 desde el editor, o bórrelo y use «Abrir configuración» en el menú del icono de la bandeja, que crea {FILE_NAME} de nuevo",
                "UTF-16 で保存されていますが、UTF-8 が必要です。エディターで UTF-8 として保存し直すか、ファイルを削除してトレイアイコンのメニューの「設定を開く」を使うと、{FILE_NAME} が新しく作成されます"
            ));
        }
        let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        std::str::from_utf8(bytes).map_err(|_| t!("it is not UTF-8 text", "no es texto UTF-8", "UTF-8 のテキストではありません"))
    }

    /// Saves in the file the RAW folder the user chose (empty = the default
    /// one) without touching anything else.
    pub fn set_raw_dir(path: &Path, dir: &str) -> Result<(), String> {
        Config::set_text(path, "output", "raw_dir", dir, |cfg| &cfg.output.raw_dir)
    }

    /// Saves in the file the language the user chose (`auto` or a code) without
    /// touching anything else.
    pub fn set_language(path: &Path, code: &str) -> Result<(), String> {
        Config::set_text(path, "ui", "language", code, |cfg| &cfg.ui.language)
    }

    /// Remembers whether a phone may connect.
    pub fn set_phone(path: &Path, on: bool) -> Result<(), String> {
        Config::rewrite(path, |text| Config::with_value(text, "phone", "enabled", on, |cfg| cfg.phone.enabled == on))
    }

    /// Remembers whether the PC has the virtual camera.
    pub fn set_virtual_camera(path: &Path, on: bool) -> Result<(), String> {
        Config::rewrite(path, |text| Config::with_value(text, "virtual_camera", "enabled", on, |cfg| cfg.virtual_camera.enabled == on))
    }

    /// Saves one text value in the file. `read` says where that value ends up
    /// in the configuration.
    fn set_text(path: &Path, section: &str, key: &str, value: &str, read: fn(&Config) -> &String) -> Result<(), String> {
        Config::rewrite(path, |text| Config::with_text(text, section, key, value, read))
    }

    /// Changes the text of the file: the comments and the other keys stay as
    /// they were. If the file does not exist, it starts from the template.
    fn rewrite(path: &Path, change: impl FnOnce(&str) -> Result<String, String>) -> Result<(), String> {
        // The window and the main loop may want to at the same time.
        static WRITING: Mutex<()> = Mutex::new(());
        let _turn = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let in_file = |e: String| format!("{}: {e}", path.display());
        let text = match std::fs::read(path) {
            Ok(bytes) => Config::decode(&bytes).map_err(in_file)?.to_owned(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => template().to_owned(),
            Err(e) => return Err(in_file(e.to_string())),
        };
        let updated = change(&text).map_err(in_file)?;
        if let Some(folder) = path.parent().filter(|folder| !folder.as_os_str().is_empty()) {
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        // To a separate file first: if the write is cut short, the original stays whole.
        let draft = path.with_extension("toml.new");
        std::fs::write(&draft, updated).map_err(|e| format!("{}: {e}", draft.display()))?;
        std::fs::rename(&draft, path).map_err(|e| {
            let _ = std::fs::remove_file(&draft);
            in_file(e.to_string())
        })
    }

    /// The configuration text with `[section] key` changed.
    fn with_text(text: &str, section: &str, key: &str, value: &str, read: fn(&Config) -> &String) -> Result<String, String> {
        Config::with_value(text, section, key, value, |cfg| read(cfg) == value)
    }

    /// The same for any value. `holds` says whether it ended up where it should.
    fn with_value(text: &str, section: &str, key: &str, value: impl Into<toml_edit::Value>, holds: impl Fn(&Config) -> bool) -> Result<String, String> {
        let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
        if doc.get(section).is_none() {
            doc[section] = toml_edit::table();
        }
        doc[section][key] = toml_edit::value(value);
        let updated = doc.to_string();
        // What is about to be saved has to parse and say what was meant.
        match Config::parse(&updated) {
            Ok(cfg) if holds(&cfg) => Ok(updated),
            Ok(_) => Err(t!(
                "could not change `{key}` in the [{section}] section; it has to be edited by hand",
                "no se pudo cambiar `{key}` en la sección [{section}]; hay que editarlo a mano",
                "[{section}] セクションの `{key}` を変更できませんでした。手動で編集してください"
            )),
            Err(e) => Err(e),
        }
    }

    /// Writes the default configuration, commented. Does not overwrite a file that already exists.
    pub fn write_template(path: &Path) -> Result<(), String> {
        use std::io::Write;
        if let Some(folder) = path.parent().filter(|folder| !folder.as_os_str().is_empty()) {
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        file.write_all(template().as_bytes()).map_err(|e| format!("{}: {e}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_raw_dir(text: &str, dir: &str) -> Result<String, String> {
        Config::with_text(text, "output", "raw_dir", dir, |cfg| &cfg.output.raw_dir)
    }

    fn with_language(text: &str, code: &str) -> Result<String, String> {
        Config::with_text(text, "ui", "language", code, |cfg| &cfg.ui.language)
    }

    #[test]
    fn decode_accepts_bom_and_rejects_utf16() {
        assert_eq!(Config::decode(b"\xEF\xBB\xBF[osc]\n").unwrap(), "[osc]\n");
        assert_eq!(Config::decode(b"[osc]\n").unwrap(), "[osc]\n");
        assert!(Config::decode(b"\xFF\xFE[\x00o\x00").unwrap_err().contains("UTF-16"));
        assert!(Config::decode(b"[osc]\xC3\x28").is_err());
    }

    #[test]
    fn template_is_written_once() {
        let dir = std::env::temp_dir().join(format!("vrcam-config-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE_NAME);
        let _ = std::fs::remove_file(&path);
        Config::write_template(&path).unwrap();
        assert!(Config::load(Some(&path)).is_ok());
        assert!(Config::write_template(&path).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn config_beside_the_program_wins_only_if_it_exists() {
        let dir = std::env::temp_dir().join(format!("vrcam-config-path-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (beside, user) = (dir.join(FILE_NAME), PathBuf::from(r"C:\Users\ana\AppData\Roaming\VRCam Companion").join(FILE_NAME));
        let _ = std::fs::remove_file(&beside);
        // Installed: there is nothing next to the executable and the user's folder applies.
        assert_eq!(Config::pick_path(Some(beside.clone()), Some(user.clone())), Some(user.clone()));
        // Loose folder with its own file: that one wins.
        std::fs::write(&beside, "").unwrap();
        assert_eq!(Config::pick_path(Some(beside.clone()), Some(user.clone())), Some(beside.clone()));
        std::fs::remove_dir_all(&dir).unwrap();
        // Without a user folder the executable's one remains, whether it exists or not.
        assert_eq!(Config::pick_path(Some(beside.clone()), None), Some(beside));
        assert_eq!(Config::pick_path(None, Some(user.clone())), Some(user));
    }

    #[test]
    fn raw_folder_is_saved_without_touching_the_rest() {
        let chosen = r"D:\VR photos\raw files";
        for lang in Lang::ALL {
            // In the template only that line changes.
            let template = template_in(lang);
            let updated = with_raw_dir(template, chosen).unwrap();
            let changed: Vec<(&str, &str)> = template.lines().zip(updated.lines()).filter(|(a, b)| a != b).collect();
            assert_eq!(changed.len(), 1, "{changed:?}");
            assert_eq!(changed[0].0, "raw_dir = \"\"");
            assert_eq!(template.lines().count(), updated.lines().count());
            let cfg = Config::parse(&updated).unwrap();
            assert_eq!(cfg.output.raw_dir, chosen);
            assert_eq!(Config { output: Output { raw_dir: String::new(), ..cfg.output.clone() }, ..cfg }, Config::default());
            // And the default folder can be restored.
            assert_eq!(with_raw_dir(&updated, "").unwrap(), template);
        }
        // A file of the user's own: its comments and its other keys are kept.
        let own = "# my settings\n[output]\ndepth_png = false # no depth\n\n[haptics]\nstrength = 0.4\n";
        let updated = with_raw_dir(own, chosen).unwrap();
        assert!(updated.contains("# my settings") && updated.contains("depth_png = false # no depth") && updated.contains("strength = 0.4"));
        let cfg = Config::parse(&updated).unwrap();
        assert_eq!((cfg.output.raw_dir.as_str(), cfg.output.depth_png, cfg.haptics.strength), (chosen, false, 0.4));
        // Without an [output] section, it is added.
        let cfg = Config::parse(&with_raw_dir("[sensor]\nmax = 3\n", chosen).unwrap()).unwrap();
        assert_eq!((cfg.output.raw_dir.as_str(), cfg.sensor.max), (chosen, 3));
        // Paths with quotes and non-ASCII characters.
        for odd in [r"D:\My 'photos'\ñandú", "D:\\with \"quotes\"\\x", r"D:\写真\RAW"] {
            assert_eq!(Config::parse(&with_raw_dir(TEMPLATE_EN, odd).unwrap()).unwrap().output.raw_dir, odd);
        }
        // A file that cannot be read is not overwritten.
        assert!(with_raw_dir("[output\n", chosen).is_err());
        assert!(with_raw_dir("[output]\nkey_that_does_not_exist = 1\n", chosen).is_err());
    }

    #[test]
    fn language_is_saved_without_touching_the_rest() {
        for lang in Lang::ALL {
            let template = template_in(lang);
            let updated = with_language(template, "ja").unwrap();
            let changed: Vec<(&str, &str)> = template.lines().zip(updated.lines()).filter(|(a, b)| a != b).collect();
            assert_eq!(changed, vec![("language = \"auto\"", "language = \"ja\"")]);
            assert_eq!(Config::parse(&updated).unwrap().ui.language, "ja");
            assert_eq!(with_language(&updated, "auto").unwrap(), template);
        }
        // A file from before the app had languages: the section is added and the rest is kept.
        let own = "# my settings\n[output]\nraw_dir = 'D:\\raws'\n";
        let updated = with_language(own, "es").unwrap();
        assert!(updated.starts_with(own), "{updated}");
        let cfg = Config::parse(&updated).unwrap();
        assert_eq!((cfg.ui.language.as_str(), cfg.output.raw_dir.as_str()), ("es", r"D:\raws"));
        // Only the languages the app has.
        assert!(with_language(TEMPLATE_EN, "fr").is_err());
        assert!(Config::parse("[ui]\nlanguage = \"english\"\n").is_err());
        assert_eq!(Config::parse("[ui]\nlanguage = \"en\"\n").unwrap().ui.language, "en");
    }

    #[test]
    fn raw_folder_is_written_to_a_new_or_existing_file() {
        let dir = std::env::temp_dir().join(format!("vrcam-config-raw-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // The folder does not exist yet: it is created, with the whole commented file.
        let path = dir.join("sub").join(FILE_NAME);
        Config::set_raw_dir(&path, r"D:\raws").unwrap();
        let (cfg, found) = Config::load(Some(&path)).unwrap();
        assert_eq!((cfg.output.raw_dir.as_str(), found.as_deref()), (r"D:\raws", Some(path.as_path())));
        assert!(std::fs::read_to_string(&path).unwrap().contains("# Folder for the RAW files"));
        Config::set_raw_dir(&path, r"E:\others").unwrap();
        assert_eq!(Config::load(Some(&path)).unwrap().0.output.raw_dir, r"E:\others");
        // The language goes to the same file and the folder stays.
        Config::set_language(&path, "ja").unwrap();
        let cfg = Config::load(Some(&path)).unwrap().0;
        assert_eq!((cfg.ui.language.as_str(), cfg.output.raw_dir.as_str()), ("ja", r"E:\others"));
        // And whether a phone may connect, which is not a text.
        Config::set_phone(&path, true).unwrap();
        let cfg = Config::load(Some(&path)).unwrap().0;
        assert_eq!((cfg.phone.enabled, cfg.ui.language.as_str(), cfg.phone.listen.as_str()), (true, "ja", "0.0.0.0:29570"));
        // The same with the virtual camera, which a file of an earlier version does not have.
        let older = std::fs::read_to_string(&path).unwrap().split("[virtual_camera]").next().unwrap().to_owned();
        std::fs::write(&path, older).unwrap();
        for on in [true, false] {
            Config::set_virtual_camera(&path, on).unwrap();
            let cfg = Config::load(Some(&path)).unwrap().0;
            assert_eq!((cfg.virtual_camera.enabled, cfg.phone.enabled, cfg.ui.language.as_str()), (on, true, "ja"));
        }
        // No half-written files are left behind.
        let names: Vec<String> = std::fs::read_dir(path.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, vec![FILE_NAME.to_string()]);
        // A UTF-16 file is not touched.
        std::fs::write(&path, b"\xFF\xFE[\x00o\x00").unwrap();
        assert!(Config::set_raw_dir(&path, r"D:\raws").unwrap_err().contains("UTF-16"));
        assert_eq!(std::fs::read(&path).unwrap(), b"\xFF\xFE[\x00o\x00");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn templates_match_defaults_and_each_other() {
        // Lines that are not comments: the same in the three languages.
        let settings = |text: &'static str| -> Vec<&'static str> { text.lines().filter(|line| !line.starts_with('#')).collect() };
        for lang in Lang::ALL {
            let template = template_in(lang);
            assert_eq!(Config::parse(template).unwrap(), Config::default(), "{lang:?}");
            assert_eq!(settings(template), settings(TEMPLATE_EN), "{lang:?}");
        }
    }

    #[test]
    fn partial_file_and_bad_values() {
        let c = Config::parse("[capture]\nroute = \"photo\"\n").unwrap();
        assert_eq!(c.capture.route(), Route::Photo);
        assert_eq!(c.osc, Osc::default());
        assert!(Config::parse("[capture]\nroute = \"other\"\n").is_err());
        assert!(Config::parse("[osc]\nport = 1\n").is_err());
        assert!(Config::parse("[capture]\nphoto_trigger = \"maybe\"\n").is_err());
    }

    #[test]
    fn osc_mode_and_sensor_are_validated() {
        assert_eq!(Config::default().osc.mode(), OscMode::Auto);
        assert_eq!(Config::parse("[osc]\nmode = \"fixed\"\n").unwrap().osc.mode(), OscMode::Fixed);
        assert_eq!(Config::parse("[osc]\nmode = \"oscquery\"\n").unwrap().osc.mode(), OscMode::OscQuery);
        assert!(Config::parse("[osc]\nmode = \"other\"\n").is_err());
        assert!(Config::parse("[osc]\nlisten = \"9001\"\n").is_err());
        assert!(Config::parse("[osc]\nsend = \"localhost\"\n").is_err());
        assert!(Config::parse("[sensor]\nmax = 0\n").is_err());
        assert!(Config::parse("[sensor]\nmax = 6\n").is_err());
        assert_eq!(Config::parse("[sensor]\nauto = false\nmax = 3\n").unwrap().sensor, Sensor { auto: false, max: 3 });
        for bad in ["listen = \"29570\"", "share_to = \"here\"", "share_as = \"other\"", "share_index = 58", "bitrate_mbps = 0"] {
            assert!(Config::parse(&format!("[phone]\n{bad}\n")).is_err(), "{bad}");
        }
        assert_eq!(Config::parse("[phone]\nshare_to = \"127.0.0.1:39570\"\n").unwrap().phone.share_to, "127.0.0.1:39570");
    }
}
