//! Language of everything the buyer reads: window, tray menu, log, messages
//! and the commented configuration file.
//!
//! There are three languages: English, Spanish and Japanese. Text is written
//! where it is used, with the three versions side by side:
//!
//! ```ignore
//! t!("Saving the photo", "Guardando la foto", "写真を保存中")
//! t!("Capture {}: {}", "Captura {}: {}", "撮影 {}: {}", id, summary)
//! ```
//!
//! `t!` formats like `format!` and returns a `String`. The three texts take the
//! same arguments, so a version that forgets one does not compile. `ts!` is for
//! text without arguments and returns a `&'static str`.
//!
//! Developer tools (`cli`, `selftest`) and tests are English only and do not
//! use these macros.
//!
//! The language is one value for the whole process. It is set once at startup
//! and again when the user picks another one from the tray menu. Unit tests
//! never set it, so they always see English; code that has to be tested in
//! another language takes the language as an argument (see [`pick`]).

use std::ffi::c_void;
use std::sync::atomic::{AtomicU8, Ordering};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{HKEY, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::HSTRING;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En = 0,
    Es = 1,
    Ja = 2,
}

/// Registry key and value where the installer leaves the language the user
/// chose, under `HKEY_LOCAL_MACHINE`. The same names are in
/// `installer/vrcam-companion.nsi`.
pub const INSTALL_KEY: &str = r"Software\VRCam Companion";
pub const INSTALL_VALUE: &str = "Language";

impl Lang {
    pub const ALL: [Lang; 3] = [Lang::En, Lang::Es, Lang::Ja];

    /// Code used in the configuration file and by the installer.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Es => "es",
            Lang::Ja => "ja",
        }
    }

    /// The language's own name, for the menu where it is chosen.
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Es => "Español",
            Lang::Ja => "日本語",
        }
    }

    /// Reads a code such as `en`, `es-419` or `ja_JP`. Anything else, including
    /// `auto`, is `None`.
    pub fn from_code(code: &str) -> Option<Lang> {
        let primary = code.trim().split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase();
        Lang::ALL.into_iter().find(|lang| lang.code() == primary)
    }

    /// From a Windows language identifier (`LANGID`): its low ten bits are the
    /// primary language.
    pub fn from_langid(id: u16) -> Option<Lang> {
        match id & 0x3FF {
            0x09 => Some(Lang::En),
            0x0A => Some(Lang::Es),
            0x11 => Some(Lang::Ja),
            _ => None,
        }
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(Lang::En as u8);

/// Language in use.
pub fn lang() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::Es,
        2 => Lang::Ja,
        _ => Lang::En,
    }
}

/// Changes the language of the whole process. Not for unit tests: they run in
/// parallel and share it.
pub fn set_lang(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

/// One of three values, by language.
pub fn pick<T>(lang: Lang, en: T, es: T, ja: T) -> T {
    match lang {
        Lang::En => en,
        Lang::Es => es,
        Lang::Ja => ja,
    }
}

/// Which language to use: the one in the configuration; if that says `auto`,
/// the one chosen in the installer; without an installer, the one Windows
/// shows its own interface in; and English when that is none of the three.
pub fn resolve(configured: &str, installed: Option<&str>, system: Option<Lang>) -> Lang {
    Lang::from_code(configured).or_else(|| installed.and_then(Lang::from_code)).or(system).unwrap_or(Lang::En)
}

fn read_text(root: HKEY, key: &str, name: &str) -> Option<String> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut buf = vec![0u16; 64];
    let mut size = (buf.len() * 2) as u32;
    let code = unsafe { RegGetValueW(root, &key, &name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut c_void), Some(&mut size)) };
    if code != ERROR_SUCCESS {
        return None;
    }
    let len = (size as usize / 2).min(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]).trim_end_matches('\0').to_string())
}

/// Language code the installer left in the registry, if the app was installed.
pub fn installed() -> Option<String> {
    read_text(HKEY_LOCAL_MACHINE, INSTALL_KEY, INSTALL_VALUE)
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

/// Language of the Windows interface for this user, when it is one of the three.
pub fn system() -> Option<Lang> {
    Lang::from_langid(unsafe { GetUserDefaultUILanguage() })
}

/// Sets the language from the configuration value (`auto` or a code) and
/// returns it.
pub fn apply(configured: &str) -> Lang {
    let lang = resolve(configured, installed().as_deref(), system());
    set_lang(lang);
    lang
}

/// Text in the language in use, formatted like `format!`.
#[macro_export]
macro_rules! t {
    ($en:literal, $es:literal, $ja:literal $(,)?) => {
        match $crate::i18n::lang() {
            $crate::i18n::Lang::En => format!($en),
            $crate::i18n::Lang::Es => format!($es),
            $crate::i18n::Lang::Ja => format!($ja),
        }
    };
    ($en:literal, $es:literal, $ja:literal, $($arg:tt)+) => {
        match $crate::i18n::lang() {
            $crate::i18n::Lang::En => format!($en, $($arg)+),
            $crate::i18n::Lang::Es => format!($es, $($arg)+),
            $crate::i18n::Lang::Ja => format!($ja, $($arg)+),
        }
    };
}

/// Text without arguments in the language in use, as a `&'static str`.
#[macro_export]
macro_rules! ts {
    ($en:literal, $es:literal, $ja:literal $(,)?) => {
        $crate::i18n::pick::<&'static str>($crate::i18n::lang(), $en, $es, $ja)
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteTreeW, RegSetKeyValueW};

    #[test]
    fn codes_are_read_loosely() {
        assert_eq!(Lang::from_code("en"), Some(Lang::En));
        assert_eq!(Lang::from_code(" EN-us "), Some(Lang::En));
        assert_eq!(Lang::from_code("es-419"), Some(Lang::Es));
        assert_eq!(Lang::from_code("ja_JP"), Some(Lang::Ja));
        for other in ["auto", "", "fr", "english", "e"] {
            assert_eq!(Lang::from_code(other), None, "{other}");
        }
        for lang in Lang::ALL {
            assert_eq!(Lang::from_code(lang.code()), Some(lang));
            assert!(!lang.native_name().is_empty());
        }
    }

    #[test]
    fn windows_language_identifiers() {
        // English (United States), Spanish (Spain, modern sort), Spanish (Mexico), Japanese.
        assert_eq!(Lang::from_langid(0x0409), Some(Lang::En));
        assert_eq!(Lang::from_langid(0x0C0A), Some(Lang::Es));
        assert_eq!(Lang::from_langid(0x080A), Some(Lang::Es));
        assert_eq!(Lang::from_langid(0x0411), Some(Lang::Ja));
        // French, German, Chinese.
        for other in [0x040C, 0x0407, 0x0804] {
            assert_eq!(Lang::from_langid(other), None);
        }
    }

    #[test]
    fn configuration_wins_then_installer_then_windows() {
        assert_eq!(resolve("ja", Some("es"), Some(Lang::En)), Lang::Ja);
        assert_eq!(resolve("auto", Some("es"), Some(Lang::Ja)), Lang::Es);
        assert_eq!(resolve("auto", None, Some(Lang::Ja)), Lang::Ja);
        assert_eq!(resolve("auto", None, None), Lang::En);
        // A value the app does not know is skipped, not an error.
        assert_eq!(resolve("auto", Some("fr"), Some(Lang::Es)), Lang::Es);
        assert_eq!(resolve("", Some(""), None), Lang::En);
    }

    #[test]
    fn installer_language_is_read_from_the_registry() {
        // An own key under the current user, never the real one.
        let key = format!(r"Software\VRCamCompanionTest-lang-{}", std::process::id());
        assert_eq!(read_text(HKEY_CURRENT_USER, &key, INSTALL_VALUE), None);
        let wide: Vec<u16> = "ja".encode_utf16().chain(std::iter::once(0)).collect();
        let written = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(key.as_str()),
                &HSTRING::from(INSTALL_VALUE),
                REG_SZ.0,
                Some(wide.as_ptr() as *const c_void),
                (wide.len() * 2) as u32,
            )
        };
        assert_eq!(written, ERROR_SUCCESS);
        let read = read_text(HKEY_CURRENT_USER, &key, INSTALL_VALUE);
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key.as_str())) };
        assert_eq!(read.as_deref(), Some("ja"));
        assert_eq!(resolve("auto", read.as_deref(), Some(Lang::Es)), Lang::Ja);
    }

    #[test]
    fn text_macros_format_and_default_to_english() {
        // Tests never change the language, so this is always English.
        assert_eq!(lang(), Lang::En);
        assert_eq!(t!("Saved", "Guardada", "保存しました"), "Saved");
        let pages = 12;
        assert_eq!(t!("page {} of {pages}", "página {} de {pages}", "{}/{pages} ページ", 7), "page 7 of 12");
        assert_eq!(ts!("Open", "Abrir", "開く"), "Open");
        assert_eq!(pick(Lang::Es, "Open", "Abrir", "開く"), "Abrir");
        assert_eq!(pick(Lang::Ja, "Open", "Abrir", "開く"), "開く");
    }
}
