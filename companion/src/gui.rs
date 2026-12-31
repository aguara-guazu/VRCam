//! The app's window on the desktop, with an icon in the system tray.
//!
//! The app stays open: closing the window leaves it in the tray, and running
//! it again brings the one that is already open to the front. The work with
//! the prop runs on another thread (`app::App`); this window only shows its
//! state and passes on what the user asks for with the buttons.

use crate::app::{self, App, Options};
use crate::config::{self, Config};
use crate::i18n::{self, Lang};
use crate::output::Folders;
use crate::status::{self, Action, Status};
use crate::ui::{self, Canvas};
use crate::update::{self, News};
use crate::{autostart, capture, t, ts};
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_CANCELLED, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{BeginPaint, CreateBitmap, DeleteObject, EndPaint, HGDIOBJ, InvalidateRect, PAINTSTRUCT, ScreenToClient};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, NIF_ICON, NIF_INFO, NIF_MESSAGE,
    NIF_TIP, NIIF_INFO, NIN_BALLOONUSERCLICK, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, SHCreateItemFromParsingName, SIGDN_FILESYSPATH, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, AppendMenuW, CW_USEDEFAULT, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW, GetClientRect, GetCursorPos, GetMessageW,
    GetWindowRect, GetWindowThreadProcessId, HICON, HMENU, ICONINFO, IDC_ARROW, IDYES, IsIconic, LoadCursorW, MB_ICONERROR,
    MB_ICONQUESTION, MB_OK, MB_YESNO, MENU_ITEM_FLAGS, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetForegroundWindow, SetTimer,
    SetWindowPos, ShowWindow, TPM_BOTTOMALIGN, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WINDOW_EX_STYLE, WM_APP,
    WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_MINIMIZEBOX, WS_OVERLAPPED,
    WS_SYSMENU,
};
use windows::core::{BOOL, HRESULT, HSTRING, PCWSTR, w};

const CLASS: PCWSTR = w!("VRCamCompanionWindow");
const TITLE: PCWSTR = w!("Nitro Cam Companion");
const INSTANCE_MUTEX: PCWSTR = w!("Local\\VRCamCompanion.Instance");
const SHOW_MESSAGE: PCWSTR = w!("VRCamCompanion.Show");
/// Message with which the installer asks the app to close before it replaces
/// or removes the program.
const QUIT_MESSAGE: PCWSTR = w!("VRCamCompanion.Quit");

const TRAY_MESSAGE: u32 = WM_APP + 1;
const TRAY_ID: u32 = 1;
const TIMER_REFRESH: usize = 1;
const TIMER_EXIT: usize = 2;
const TIMER_AUTOSTART: usize = 3;
const MENU_OPEN: usize = 101;
const MENU_FOLDER: usize = 102;
const MENU_QUIT: usize = 103;
const MENU_AUTOSTART: usize = 104;
const MENU_CONFIG: usize = 105;
const MENU_RAWS: usize = 106;
const MENU_CHOOSE_RAWS: usize = 107;
const MENU_PHONE: usize = 108;
const MENU_UPDATE: usize = 109;
const MENU_FEED: usize = 110;
/// First of the language entries: one per language, in the order of `Lang::ALL`.
const MENU_LANGUAGE: usize = 120;
/// "Facility" code of Win32 errors inside an HRESULT (`HRESULT_FROM_WIN32`).
const FACILITY_WIN32: u32 = 7;

struct Ui {
    status: Arc<Status>,
    canvas: Canvas,
    /// Revision of the state the window is showing.
    painted: u64,
    hover: Option<Action>,
    pressed: Option<Action>,
    icon: Option<HICON>,
    close_to_tray: bool,
    tray_notice_shown: bool,
    /// The last notice of the tray was the one of a new version: touching it installs it.
    update_notice: bool,
    /// File that "Open configuration" opens, and where the RAW folder and the language are saved.
    config_path: Option<PathBuf>,
    /// Folders configured at startup.
    output: config::Output,
    /// The dialog to choose the RAW folder is open.
    choosing: bool,
    /// Test option: the window is shown without taking the focus from the one in use.
    quiet: bool,
    show_message: u32,
    quit_message: u32,
    taskbar_created: u32,
}

thread_local! {
    // The window lives on a single thread. The borrow is released before calling
    // any Windows function that may re-enter the `wndproc`.
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
}

fn with_ui<T>(f: impl FnOnce(&mut Ui) -> T) -> Option<T> {
    UI.with(|ui| ui.try_borrow_mut().ok()?.as_mut().map(f))
}

struct Arguments {
    config: Option<PathBuf>,
    hidden: bool,
    no_activate: bool,
    exit_after: Option<u32>,
}

fn message_box(text: &str) {
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), TITLE, MB_OK | MB_ICONERROR);
    }
}

fn make_icon(size: i32) -> Option<HICON> {
    let bgra = ui::icon_bgra(size as usize);
    // One-bit-per-pixel mask, rows aligned to 16 bits. All zeros: the
    // transparency comes from the alpha channel of the color.
    let mask = vec![0u8; ((size as usize).div_ceil(16) * 2) * size as usize];
    unsafe {
        let color = CreateBitmap(size, size, 1, 32, Some(bgra.as_ptr() as *const c_void));
        let mask = CreateBitmap(size, size, 1, 1, Some(mask.as_ptr() as *const c_void));
        let info = ICONINFO { fIcon: true.into(), xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(HGDIOBJ(color.0));
        let _ = DeleteObject(HGDIOBJ(mask.0));
        icon
    }
}

fn copy_text(target: &mut [u16], text: &str) {
    let wide: Vec<u16> = text.encode_utf16().collect();
    let n = wide.len().min(target.len() - 1);
    target[..n].copy_from_slice(&wide[..n]);
    target[n] = 0;
}

fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: TRAY_ID, ..Default::default() }
}

fn tray_add(hwnd: HWND, icon: Option<HICON>) {
    let mut data = tray_data(hwnd);
    data.uFlags = NIF_MESSAGE | NIF_TIP | NIF_ICON;
    data.uCallbackMessage = TRAY_MESSAGE;
    data.hIcon = icon.unwrap_or_default();
    copy_text(&mut data.szTip, "Nitro Cam Companion");
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &data);
    }
}

fn tray_notice(hwnd: HWND, title: &str, text: &str) {
    let mut data = tray_data(hwnd);
    data.uFlags = NIF_INFO;
    data.dwInfoFlags = NIIF_INFO;
    copy_text(&mut data.szInfoTitle, title);
    copy_text(&mut data.szInfo, text);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
    }
}

/// Resizes the window so that its client area has the requested size.
fn fit_client(hwnd: HWND, width: i32, height: i32) {
    unsafe {
        let (mut outer, mut inner) = (RECT::default(), RECT::default());
        if GetWindowRect(hwnd, &mut outer).is_err() || GetClientRect(hwnd, &mut inner).is_err() {
            return;
        }
        let extra_w = (outer.right - outer.left) - inner.right;
        let extra_h = (outer.bottom - outer.top) - inner.bottom;
        let _ = SetWindowPos(hwnd, None, 0, 0, width + extra_w, height + extra_h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// Shows the window and brings it to the front. Only called at the user's request.
fn reveal(hwnd: HWND) {
    let quiet = with_ui(|ui| ui.quiet).unwrap_or(false);
    unsafe {
        if quiet {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            return;
        }
        let _ = ShowWindow(hwnd, if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
        let _ = SetForegroundWindow(hwnd);
    }
}

fn menu_item(menu: HMENU, flags: MENU_ITEM_FLAGS, id: usize, text: &str) {
    unsafe {
        let _ = AppendMenuW(menu, flags, id, &HSTRING::from(text));
    }
}

fn tray_menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        menu_item(menu, MF_STRING, MENU_OPEN, ts!("Open Nitro Cam Companion", "Abrir Nitro Cam Companion", "Nitro Cam Companion を開く"));
        menu_item(menu, MF_STRING, MENU_FOLDER, ts!("Open photo folder", "Abrir carpeta de fotos", "写真フォルダーを開く"));
        menu_item(menu, MF_STRING, MENU_RAWS, ts!("Open RAW folder", "Abrir carpeta de los RAW", "RAWフォルダーを開く"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        menu_item(menu, MF_STRING, MENU_PHONE, ts!("Connect phone as camera…", "Conectar celular como cámara…", "スマホをカメラとして接続…"));
        if let Some(s) = with_ui(|ui| ui.status.snapshot()) {
            let mark = if s.feed_on { MF_CHECKED } else { MF_UNCHECKED };
            let able = if s.enabled(Action::ToggleFeed) { MF_STRING } else { MF_GRAYED };
            menu_item(menu, able | mark, MENU_FEED, ts!("Virtual camera for OBS", "Cámara virtual para OBS", "OBS用の仮想カメラ"));
        }
        menu_item(menu, MF_STRING, MENU_CHOOSE_RAWS, ts!("Choose RAW folder…", "Elegir carpeta de los RAW…", "RAWフォルダーを選択…"));
        if let Some(entry) = autostart::current() {
            let mark = if entry.enabled() { MF_CHECKED } else { MF_UNCHECKED };
            menu_item(menu, MF_STRING | mark, MENU_AUTOSTART, ts!("Start with Windows", "Iniciar con Windows", "Windows起動時に実行"));
        }
        // Each language under its own name, so that it can be found from any of them.
        if let Ok(languages) = CreatePopupMenu() {
            for (index, lang) in Lang::ALL.into_iter().enumerate() {
                let mark = if lang == i18n::lang() { MF_CHECKED } else { MF_UNCHECKED };
                menu_item(languages, MF_STRING | mark, MENU_LANGUAGE + index, lang.native_name());
            }
            // The parent menu destroys this one along with itself.
            menu_item(menu, MF_POPUP, languages.0 as usize, ts!("Language", "Idioma (Language)", "言語 (Language)"));
        }
        menu_item(menu, MF_STRING, MENU_CONFIG, ts!("Open configuration", "Abrir configuración", "設定を開く"));
        let update = match update::ready() {
            Some(new) => t!("Install version {}…", "Instalar la versión {}…", "バージョン {} をインストール…", new.version),
            None => t!("Check for updates", "Buscar actualizaciones", "更新を確認"),
        };
        menu_item(menu, MF_STRING, MENU_UPDATE, &update);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        menu_item(menu, MF_STRING, MENU_QUIT, ts!("Quit", "Salir", "終了"));
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Without this the menu does not close when clicking outside it.
        let _ = SetForegroundWindow(hwnd);
        let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, at.x, at.y, None, hwnd, None);
        let _ = DestroyMenu(menu);
    }
}

/// Opens the configuration file in Notepad. If it does not exist yet, creates
/// it with the defaults and their comments.
fn open_config(path: &Path) {
    if !path.exists() {
        match Config::write_template(path) {
            Ok(()) => app::log(&t!(
                "Configuration created with the defaults: {}",
                "Configuración creada con los valores por defecto: {}",
                "既定値の設定ファイルを作成しました: {}",
                path.display()
            )),
            Err(e) => {
                app::log(&t!(
                    "Could not create the configuration file: {e}",
                    "No se pudo crear el archivo de configuración: {e}",
                    "設定ファイルを作成できませんでした: {e}"
                ));
                return;
            }
        }
    }
    app::log(&t!(
        "Configuration opened in Notepad. Changes apply after quitting the app from the tray and opening it again.",
        "Configuración abierta en el Bloc de notas. Los cambios se aplican al cerrar la aplicación desde la bandeja y abrirla de nuevo.",
        "設定ファイルをメモ帳で開きました。変更は、トレイからアプリを終了して起動し直すと反映されます。"
    ));
    ui::shell_run("notepad.exe".into(), Some(format!("\"{}\"", path.display())));
}

/// Changes the language of the app and remembers it in the configuration.
fn choose_language(hwnd: HWND, lang: Lang) {
    if lang == i18n::lang() {
        return;
    }
    i18n::set_lang(lang);
    app::log(&t!("Language: English.", "Idioma: español.", "言語: 日本語。"));
    let saved = match with_ui(|ui| ui.config_path.clone()).flatten() {
        Some(path) => Config::set_language(&path, lang.code()),
        None => Err(t!("there is no configuration file", "no hay un archivo de configuración", "設定ファイルがありません")),
    };
    if let Err(problem) = saved {
        app::log(&t!(
            "The language could not be saved, so it applies until the app is closed: {problem}.",
            "No se pudo guardar el idioma: vale hasta cerrar la aplicación ({problem}).",
            "言語を保存できなかったため、アプリを終了するまでの間だけ有効です: {problem}。"
        ));
    }
    // The state rows are written again by the main loop; the rest is drawn from here.
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// Windows dialog to choose a folder. `None` if the user cancels it.
fn pick_folder(owner: HWND, title: &str, button: &str, start: &Path) -> Result<Option<PathBuf>, String> {
    let problem = |e: windows::core::Error| {
        t!("could not show the folder dialog: {e}", "no se pudo mostrar el diálogo para elegir la carpeta: {e}", "フォルダーを選ぶダイアログを表示できませんでした: {e}")
    };
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).map_err(problem)?;
        let options = dialog.GetOptions().map_err(problem)?;
        // Only folders on disk: not libraries or virtual locations, where a file cannot be saved.
        dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST).map_err(problem)?;
        let _ = dialog.SetTitle(&HSTRING::from(title));
        let _ = dialog.SetOkButtonLabel(&HSTRING::from(button));
        // Starts in the folder in use or, if it does not exist yet, in the closest one that does.
        if let Some(existing) = start.ancestors().find(|folder| folder.is_dir()) {
            let item: windows::core::Result<IShellItem> = SHCreateItemFromParsingName(&HSTRING::from(existing.as_os_str()), None);
            if let Ok(item) = item {
                let _ = dialog.SetFolder(&item);
            }
        }
        match dialog.Show(Some(owner)) {
            Ok(()) => {}
            // The user closed the dialog without choosing: the Windows "cancelled" error, as an HRESULT.
            Err(e) if e.code() == HRESULT::from_components(1, FACILITY_WIN32, ERROR_CANCELLED.0) => return Ok(None),
            Err(e) => return Err(problem(e)),
        }
        let name = dialog.GetResult().and_then(|item| item.GetDisplayName(SIGDN_FILESYSPATH)).map_err(problem)?;
        let folder = name.to_string();
        CoTaskMemFree(Some(name.0 as *const c_void));
        folder
            .map(|folder| Some(PathBuf::from(folder)))
            .map_err(|e| t!("the chosen path is not valid: {e}", "la ruta elegida no es válida: {e}", "選択したパスが正しくありません: {e}"))
    }
}

/// Shows the dialog to choose the RAW folder and applies the choice.
fn choose_raw_folder(hwnd: HWND) {
    // One dialog at a time: the request can be repeated from the SteamVR tab.
    let taken = with_ui(|ui| {
        if ui.choosing {
            return None;
        }
        ui.choosing = true;
        Some((ui.status.clone(), ui.config_path.clone(), ui.output.clone()))
    });
    let Some(Some((status, config_path, output))) = taken else { return };
    // The request may have come from the tray or from the SteamVR tab, with the window hidden.
    reveal(hwnd);
    app::log(&t!(
        "Choose the RAW folder in the dialog that opened on the desktop.",
        "Elija la carpeta de los RAW en el diálogo que se abrió en el escritorio.",
        "デスクトップに開いたダイアログでRAWフォルダーを選んでください。"
    ));
    let current = status.snapshot().raws;
    let title = ts!("Folder for Nitro Cam's RAW files", "Carpeta para los RAW de Nitro Cam", "Nitro CamのRAWを保存するフォルダー");
    let button = ts!("Save RAW files here", "Guardar los RAW aquí", "ここにRAWを保存");
    let picked = pick_folder(hwnd, title, button, &current);
    with_ui(|ui| ui.choosing = false);
    let outcome = match picked {
        Ok(Some(folder)) => app::change_raw_folder(&status, config_path.as_deref(), &output, &folder),
        Ok(None) => return,
        Err(e) => Err(e),
    };
    if let Err(problem) = outcome {
        app::log(&t!(
            "The RAW folder was not changed: {problem}.",
            "No se cambió la carpeta de los RAW: {problem}.",
            "RAWフォルダーは変更されませんでした: {problem}。"
        ));
        unsafe {
            let text = t!(
                "The RAW folder was not changed.\n\n{problem}.",
                "No se cambió la carpeta de los RAW.\n\n{problem}.",
                "RAWフォルダーは変更されませんでした。\n\n{problem}。"
            );
            MessageBoxW(Some(hwnd), &HSTRING::from(text), TITLE, MB_OK | MB_ICONERROR);
        }
    }
}

/// Installs the version that is ready, after asking, or looks for one.
fn update_app(hwnd: HWND) {
    let Some(new) = update::ready() else {
        update::check_now();
        return;
    };
    let question = t!(
        "Install version {} of Nitro Cam Companion now?\n\nThe app closes, Windows asks for permission and the app opens again.",
        "¿Instalar ahora la versión {} de Nitro Cam Companion?\n\nLa aplicación se cierra, Windows pide permiso y la aplicación se abre de nuevo.",
        "Nitro Cam Companion のバージョン {} を今すぐインストールしますか？\n\nWindowsの確認のあとアプリが終了し、更新後に再び起動します。",
        new.version
    );
    if unsafe { MessageBoxW(Some(hwnd), &HSTRING::from(question), TITLE, MB_YESNO | MB_ICONQUESTION) } != IDYES {
        return;
    }
    if let Err(problem) = update::install(&new) {
        app::log(&t!(
            "The new version was not installed: {problem}.",
            "No se instaló la versión nueva: {problem}.",
            "新しいバージョンはインストールされませんでした: {problem}。"
        ));
    }
}

/// Tells what the search for new versions found.
fn tell_news(hwnd: HWND, news: News) {
    with_ui(|ui| ui.update_notice = matches!(news, News::Ready(_)));
    let (title, text) = match news {
        News::Ready(version) => (
            t!("Nitro Cam Companion {version} is ready", "Nitro Cam Companion {version} está lista", "Nitro Cam Companion {version} を利用できます"),
            t!("Click here to install it, or do it later from the tray icon's menu.", "Haga clic aquí para instalarla, o hágalo después desde el menú del icono de la bandeja.", "ここをクリックするとインストールできます。後でトレイアイコンのメニューからも行えます。"),
        ),
        News::Current => (
            t!("There is no newer version", "No hay una versión más nueva", "新しいバージョンはありません"),
            t!("This is version {}.", "Esta es la versión {}.", "現在のバージョンは {} です。", env!("CARGO_PKG_VERSION")),
        ),
        News::Failed(problem) => (
            t!("Could not look for updates", "No se pudieron buscar actualizaciones", "更新を確認できませんでした"),
            problem,
        ),
    };
    tray_notice(hwnd, &title, &text);
}

fn point(lparam: LPARAM) -> (f32, f32) {
    ((lparam.0 & 0xFFFF) as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                with_ui(|ui| {
                    // The revision is read before the state: if it changes in between, it is drawn again.
                    ui.painted = ui.status.revision();
                    let snapshot = ui.status.snapshot();
                    ui.canvas.draw(&snapshot, ui.hover, ui.pressed);
                    ui.canvas.blit(hdc);
                });
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_TIMER if wparam.0 == TIMER_REFRESH => {
                // Did the pointer leave the window? Windows does not say so on its own.
                let mut at = POINT::default();
                let mut client = RECT::default();
                let inside = GetCursorPos(&mut at).is_ok()
                    && ScreenToClient(hwnd, &mut at).as_bool()
                    && GetClientRect(hwnd, &mut client).is_ok()
                    && at.x >= 0
                    && at.y >= 0
                    && at.x < client.right
                    && at.y < client.bottom;
                let stale = with_ui(|ui| {
                    let mut stale = ui.status.revision() != ui.painted;
                    if !inside && (ui.hover.is_some() || ui.pressed.is_some()) {
                        ui.hover = None;
                        ui.pressed = None;
                        stale = true;
                    }
                    stale
                });
                if stale == Some(true) {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                // Was choosing the RAW folder requested? The dialog is shown on this thread.
                if with_ui(|ui| ui.status.take_choose_raws()) == Some(true) {
                    choose_raw_folder(hwnd);
                }
                if let Some(news) = update::take_news() {
                    tell_news(hwnd, news);
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == TIMER_EXIT => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == TIMER_AUTOSTART => {
                // Start with Windows can also be changed from Windows itself.
                if let (Some(entry), Some(status)) = (autostart::current(), with_ui(|ui| ui.status.clone())) {
                    let on = entry.enabled();
                    status.update(|s| s.autostart = Some(on));
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                let (x, y) = point(lparam);
                let clicked = with_ui(|ui| {
                    let scale = ui.canvas.scale();
                    let over = ui::hit(x / scale, y / scale);
                    let before = (ui.hover, ui.pressed);
                    let mut clicked = None;
                    ui.hover = over;
                    match msg {
                        WM_LBUTTONDOWN => ui.pressed = over,
                        WM_LBUTTONUP => {
                            // It counts as a click if it is released over the same button that was pressed.
                            clicked = ui.pressed.take().filter(|pressed| Some(*pressed) == over);
                        }
                        _ => {}
                    }
                    ((ui.hover, ui.pressed) != before, clicked.map(|action| (ui.status.clone(), action)))
                });
                if let Some((changed, clicked)) = clicked {
                    if changed {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    if let Some((status, action)) = clicked {
                        ui::perform(&status, action);
                    }
                }
                LRESULT(0)
            }
            WM_DPICHANGED => {
                let scale = (wparam.0 & 0xFFFF) as f32 / 96.0;
                if let Ok(canvas) = Canvas::new(scale) {
                    let size = (canvas.width(), canvas.height());
                    with_ui(|ui| ui.canvas = canvas);
                    fit_client(hwnd, size.0, size.1);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let to_tray = with_ui(|ui| {
                    let first = ui.close_to_tray && !ui.tray_notice_shown;
                    ui.tray_notice_shown |= first;
                    ui.update_notice &= !first;
                    (ui.close_to_tray, first)
                });
                match to_tray {
                    Some((true, first)) => {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                        if first {
                            tray_notice(
                                hwnd,
                                ts!("Nitro Cam Companion is still running", "Nitro Cam Companion sigue abierta", "Nitro Cam Companion は動作中です"),
                                ts!(
                                    "It stays in the system tray. To close it completely: right-click the icon and choose \"Quit\".",
                                    "Queda en la bandeja del sistema. Para cerrarla del todo: clic derecho en el icono y «Salir».",
                                    "システムトレイに常駐しています。完全に終了するには、アイコンを右クリックして「終了」を選んでください。"
                                ),
                            );
                        }
                    }
                    _ => {
                        let _ = DestroyWindow(hwnd);
                    }
                }
                LRESULT(0)
            }
            TRAY_MESSAGE => {
                match lparam.0 as u32 {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => reveal(hwnd),
                    WM_RBUTTONUP | WM_CONTEXTMENU => tray_menu(hwnd),
                    NIN_BALLOONUSERCLICK if with_ui(|ui| std::mem::take(&mut ui.update_notice)) == Some(true) => update_app(hwnd),
                    _ => {}
                }
                LRESULT(0)
            }
            WM_COMMAND => {
                match wparam.0 & 0xFFFF {
                    MENU_OPEN => reveal(hwnd),
                    command @ (MENU_FOLDER | MENU_RAWS | MENU_CHOOSE_RAWS | MENU_AUTOSTART | MENU_PHONE | MENU_FEED) => {
                        let action = match command {
                            MENU_FOLDER => Action::OpenFolder,
                            MENU_RAWS => Action::OpenRaws,
                            MENU_CHOOSE_RAWS => Action::ChooseRaws,
                            MENU_PHONE => Action::ConnectPhone,
                            MENU_FEED => Action::ToggleFeed,
                            _ => Action::ToggleAutostart,
                        };
                        if let Some(status) = with_ui(|ui| ui.status.clone()) {
                            ui::perform(&status, action);
                        }
                    }
                    MENU_CONFIG => {
                        if let Some(Some(path)) = with_ui(|ui| ui.config_path.clone()) {
                            open_config(&path);
                        }
                    }
                    MENU_UPDATE => update_app(hwnd),
                    MENU_QUIT => {
                        let _ = DestroyWindow(hwnd);
                    }
                    command if (MENU_LANGUAGE..MENU_LANGUAGE + Lang::ALL.len()).contains(&command) => {
                        choose_language(hwnd, Lang::ALL[command - MENU_LANGUAGE]);
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = Shell_NotifyIconW(NIM_DELETE, &tray_data(hwnd));
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => {
                let special = with_ui(|ui| (ui.show_message, ui.quit_message, ui.taskbar_created, ui.icon));
                match special {
                    // Another copy of the app asked this one to show itself.
                    Some((show, _, _, _)) if msg == show => {
                        reveal(hwnd);
                        LRESULT(0)
                    }
                    // The installer asked the app to close.
                    Some((_, quit, _, _)) if msg == quit => {
                        let _ = DestroyWindow(hwnd);
                        LRESULT(0)
                    }
                    // Explorer restarted: the icon has to be put back.
                    Some((_, _, created, icon)) if msg == created => {
                        tray_add(hwnd, icon);
                        LRESULT(0)
                    }
                    _ => DefWindowProcW(hwnd, msg, wparam, lparam),
                }
            }
        }
    }
}

/// If a copy is already open, asks it to show itself and returns `true`.
fn hand_over_to_running_copy(show_message: u32) -> bool {
    unsafe {
        // The system releases the object when the process ends.
        let mutex = CreateMutexW(None, false, INSTANCE_MUTEX);
        if mutex.is_err() || GetLastError() != ERROR_ALREADY_EXISTS {
            return false;
        }
        if let Ok(other) = FindWindowW(CLASS, PCWSTR::null()) {
            let mut process = 0u32;
            GetWindowThreadProcessId(other, Some(&mut process));
            // This copy is allowed to bring a window to the front; it hands that right to the other one.
            let _ = AllowSetForegroundWindow(process);
            let _ = PostMessageW(Some(other), show_message, WPARAM(0), LPARAM(0));
        }
        true
    }
}

fn run(arguments: Arguments) -> Result<(), String> {
    capture::init_dpi();
    let (show_message, quit_message, taskbar_created) =
        unsafe { (RegisterWindowMessageW(SHOW_MESSAGE), RegisterWindowMessageW(QUIT_MESSAGE), RegisterWindowMessageW(w!("TaskbarCreated"))) };
    if hand_over_to_running_copy(show_message) {
        return Ok(());
    }
    // The folder dialog wants COM in single-threaded mode.
    let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
    let (cfg, cfg_path) = Config::load(arguments.config.as_deref())?;
    i18n::apply(&cfg.ui.language);
    let check_updates = cfg.updates.check && arguments.exit_after.is_none();
    let folders = Folders::of(&cfg.output);
    let status = Status::new(&folders);
    status.update(|s| s.can_choose_raws = true);
    status::install(&status);
    app::log(&format!("Nitro Cam Companion {}", env!("CARGO_PKG_VERSION")));
    match &cfg_path {
        Some(path) => app::log(&t!("Configuration: {}", "Configuración: {}", "設定ファイル: {}", path.display())),
        None => app::log(&t!("Configuration: defaults.", "Configuración: valores por defecto.", "設定: 既定値を使用します。")),
    }
    app::log(&t!("Photos in {}", "Fotos en {}", "写真の保存先: {}", folders.pictures.display()));
    app::log(&t!("RAW files in {}", "RAW en {}", "RAWの保存先: {}", folders.raws.display()));
    // Start with Windows: the option is always offered; the registry is only
    // written when the user turns it on.
    if let Some(entry) = autostart::Entry::for_this_program(arguments.config.as_deref()) {
        match entry.repair() {
            Ok(true) => app::log(&t!(
                "Start with Windows: the program's location was updated.",
                "Inicio con Windows: se actualizó la ubicación del programa.",
                "Windows起動時の実行: プログラムの場所を更新しました。"
            )),
            Ok(false) => {}
            Err(e) => app::log(&t!(
                "Start with Windows: could not update the program's location ({e}).",
                "Inicio con Windows: no se pudo actualizar la ubicación del programa ({e}).",
                "Windows起動時の実行: プログラムの場所を更新できませんでした ({e})。"
            )),
        }
        let on = entry.enabled();
        status.update(|s| s.autostart = Some(on));
        autostart::install(entry);
    }
    let config_path = cfg_path.clone().or_else(Config::default_path);
    let options = Options { config_path: config_path.clone(), ..Default::default() };

    unsafe {
        let instance = GetModuleHandleW(None).map_err(|e| e.to_string())?;
        let icon = make_icon(32);
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            hIcon: icon.unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            TITLE,
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            ui::WIDTH,
            ui::HEIGHT,
            None,
            None,
            Some(instance.into()),
            None,
        )
        .map_err(|e| t!("could not create the window: {e}", "no se pudo crear la ventana: {e}", "ウィンドウを作成できませんでした: {e}"))?;
        // Dark title bar, like the rest of the window. If the system does not support it, the usual one stays.
        let dark = BOOL(1);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const BOOL as *const c_void, size_of::<BOOL>() as u32);
        let canvas = Canvas::new(GetDpiForWindow(hwnd).max(96) as f32 / 96.0)?;
        fit_client(hwnd, canvas.width(), canvas.height());
        UI.with(|ui| {
            *ui.borrow_mut() = Some(Ui {
                status: status.clone(),
                canvas,
                painted: u64::MAX,
                hover: None,
                pressed: None,
                icon,
                close_to_tray: cfg.window.close_to_tray,
                tray_notice_shown: false,
                update_notice: false,
                config_path,
                output: cfg.output.clone(),
                choosing: false,
                quiet: arguments.no_activate,
                show_message,
                quit_message,
                taskbar_created,
            })
        });
        tray_add(hwnd, icon);
        SetTimer(Some(hwnd), TIMER_REFRESH, 100, None);
        SetTimer(Some(hwnd), TIMER_AUTOSTART, 3000, None);
        if let Some(seconds) = arguments.exit_after {
            SetTimer(Some(hwnd), TIMER_EXIT, seconds * 1000, None);
        }
        if !(arguments.hidden || cfg.window.start_hidden) {
            let _ = ShowWindow(hwnd, if arguments.no_activate { SW_SHOWNOACTIVATE } else { SW_SHOW });
        }
    }

    if check_updates {
        update::watch();
    }

    // The work with the prop runs apart, so that the window always responds.
    let stop = Arc::new(AtomicBool::new(false));
    let worker = {
        let (status, stop) = (status.clone(), stop.clone());
        std::thread::spawn(move || {
            capture::init_thread();
            let outcome = App::new(cfg, options, stop).and_then(|mut app| {
                app.attach(status.clone());
                app.run()
            });
            if let Err(problem) = outcome {
                app::log(&t!("Error: {problem}", "Error: {problem}", "エラー: {problem}"));
                status.update(|s| s.fatal = Some(problem));
            }
        })
    };

    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    stop.store(true, Ordering::Relaxed);
    let _ = worker.join();
    let icon = UI.with(|ui| ui.borrow_mut().take()).and_then(|ui| ui.icon);
    unsafe {
        if let Some(icon) = icon {
            let _ = DestroyIcon(icon);
        }
        if com.is_ok() {
            CoUninitialize();
        }
    }
    Ok(())
}

/// Entry point of the executable with a window.
pub fn main() -> ExitCode {
    // Until the configuration is read: the language of the installer or of Windows.
    i18n::apply("auto");
    let mut arguments = Arguments { config: None, hidden: false, no_activate: false, exit_after: None };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => arguments.config = args.next().map(PathBuf::from),
            "--hidden" => arguments.hidden = true,
            // For tests: does not take the focus from the window in use, and closes by itself.
            "--no-activate" => arguments.no_activate = true,
            "--exit-after" => arguments.exit_after = args.next().and_then(|v| v.parse().ok()),
            other => {
                message_box(&t!(
                    "Unknown option: {other}\n\nOptions:\n  --config PATH   uses that configuration file\n  --hidden        starts without showing the window, in the tray only",
                    "Opción desconocida: {other}\n\nOpciones:\n  --config RUTA   usa ese archivo de configuración\n  --hidden        arranca sin mostrar la ventana, solo en la bandeja",
                    "不明なオプション: {other}\n\nオプション:\n  --config PATH   指定した設定ファイルを使います\n  --hidden        ウィンドウを表示せず、トレイだけで起動します"
                ));
                return ExitCode::FAILURE;
            }
        }
    }
    match run(arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            message_box(&problem);
            ExitCode::FAILURE
        }
    }
}
