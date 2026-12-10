//! Start with Windows: an entry in the user's `Run` key.
//!
//! On sign-in Windows runs every command stored in
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
//! (learn.microsoft.com/windows/win32/setupapi/run-and-runonce-registry-keys).
//! No administrator rights are needed and no service is installed. That same
//! page sets two limits: the command cannot exceed 260 characters
//! ([`MAX_COMMAND`]) and Windows does not guarantee when it runs it; it may
//! delay it.
//!
//! Task Manager and Windows Settings let the user disable an entry without
//! deleting it. They record it in the `StartupApproved\Run` key, under the same
//! value name: the first byte is odd when the entry is disabled. Microsoft does
//! not document that format; here it is only read to show the real state, and
//! that value is deleted when the user turns start with Windows on from the app.

use crate::t;
use std::ffi::c_void;
use std::path::Path;
use std::sync::OnceLock;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::HSTRING;

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const APPROVED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
pub const VALUE_NAME: &str = "VRCam Companion";
/// Maximum length of the command, in characters, according to Microsoft's
/// documentation of the `Run` keys. A longer command is not stored: Windows
/// might not run it and the option would stay checked with no effect.
pub const MAX_COMMAND: usize = 260;

/// This app's startup entry.
pub struct Entry {
    run_key: String,
    approved_key: String,
    name: String,
    command: String,
}

/// Command that starts the app without showing the window, with the same
/// configuration it was opened with.
pub fn command_for(exe: &Path, config: Option<&Path>) -> String {
    let mut command = format!("\"{}\" --hidden", exe.display());
    if let Some(config) = config {
        command.push_str(&format!(" --config \"{}\"", config.display()));
    }
    command
}

fn read_text(key: &str, name: &str) -> Option<String> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut buf = vec![0u16; 2048];
    let mut size = (buf.len() * 2) as u32;
    let code =
        unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut c_void), Some(&mut size)) };
    if code != ERROR_SUCCESS {
        return None;
    }
    let len = (size as usize / 2).min(buf.len());
    let text = String::from_utf16_lossy(&buf[..len]);
    Some(text.trim_end_matches('\0').to_string())
}

fn read_bytes(key: &str, name: &str) -> Option<Vec<u8>> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut buf = vec![0u8; 64];
    let mut size = buf.len() as u32;
    let code =
        unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr() as *mut c_void), Some(&mut size)) };
    if code != ERROR_SUCCESS {
        return None;
    }
    buf.truncate(size as usize);
    Some(buf)
}

fn delete(key: &str, name: &str) -> Result<(), String> {
    let code = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)) };
    if code == ERROR_SUCCESS || code == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(t!(
            "Windows error {} when deleting from the registry",
            "error {} de Windows al borrar del registro",
            "レジストリからの削除中にWindowsエラー {} が発生しました",
            code.0
        ))
    }
}

impl Entry {
    pub fn new(run_key: &str, approved_key: &str, name: &str, command: String) -> Entry {
        Entry { run_key: run_key.into(), approved_key: approved_key.into(), name: name.into(), command }
    }

    /// This program's entry in the user's startup key.
    pub fn for_this_program(config: Option<&Path>) -> Option<Entry> {
        let exe = std::env::current_exe().ok()?;
        Some(Entry::new(RUN_KEY, APPROVED_KEY, VALUE_NAME, command_for(&exe, config)))
    }

    pub fn command(&self) -> &str {
        &self.command
    }

    /// Command stored in the registry, if any.
    pub fn registered(&self) -> Option<String> {
        read_text(&self.run_key, &self.name)
    }

    /// Is Windows going to open the app on sign-in?
    pub fn enabled(&self) -> bool {
        let disabled = read_bytes(&self.approved_key, &self.name).and_then(|bytes| bytes.first().copied()).is_some_and(|first| first % 2 == 1);
        self.registered().is_some() && !disabled
    }

    pub fn set(&self, on: bool) -> Result<(), String> {
        if !on {
            return delete(&self.run_key, &self.name);
        }
        let wide: Vec<u16> = self.command.encode_utf16().chain(std::iter::once(0)).collect();
        let length = wide.len() - 1;
        if length > MAX_COMMAND {
            return Err(t!(
                "the program's path is too long: the startup command would have {length} characters and Windows allows up to {MAX_COMMAND}. Move the program's folder to a shorter path",
                "la ruta del programa es demasiado larga: la orden de inicio tendría {length} caracteres y Windows admite hasta {MAX_COMMAND}. Mueva la carpeta del programa a una ruta más corta",
                "プログラムのパスが長すぎます。起動コマンドが {length} 文字になりますが、Windowsで使えるのは {MAX_COMMAND} 文字までです。プログラムのフォルダーをより短いパスへ移動してください"
            ));
        }
        let code = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(self.run_key.as_str()),
                &HSTRING::from(self.name.as_str()),
                REG_SZ.0,
                Some(wide.as_ptr() as *const c_void),
                (wide.len() * 2) as u32,
            )
        };
        if code != ERROR_SUCCESS {
            return Err(t!(
                "Windows error {} when writing to the registry",
                "error {} de Windows al escribir en el registro",
                "レジストリへの書き込み中にWindowsエラー {} が発生しました",
                code.0
            ));
        }
        // If it was disabled from Windows, it becomes active again.
        delete(&self.approved_key, &self.name)
    }

    /// The program's folder changed: the stored entry points to the previous
    /// location. If it exists, it is corrected. Returns `true` if it had to change.
    pub fn repair(&self) -> Result<bool, String> {
        match self.registered() {
            Some(stored) if stored != self.command => {
                let was_enabled = self.enabled();
                let approved = read_bytes(&self.approved_key, &self.name);
                self.set(true)?;
                // Correcting the path does not change what the user chose in Windows.
                if let (false, Some(bytes)) = (was_enabled, approved) {
                    restore_bytes(&self.approved_key, &self.name, &bytes);
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

fn restore_bytes(key: &str, name: &str, bytes: &[u8]) {
    use windows::Win32::System::Registry::REG_BINARY;
    unsafe {
        let _ = RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(name),
            REG_BINARY.0,
            Some(bytes.as_ptr() as *const c_void),
            bytes.len() as u32,
        );
    }
}

static CURRENT: OnceLock<Entry> = OnceLock::new();

/// Makes the entry available to the interface. The app with a window installs
/// it at startup; without it, the option is not shown.
pub fn install(entry: Entry) {
    let _ = CURRENT.set(entry);
}

pub fn current() -> Option<&'static Entry> {
    CURRENT.get()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::RegDeleteTreeW;

    /// The test's own keys: never the user's real startup key.
    struct TestKeys {
        root: String,
    }

    impl TestKeys {
        fn new(tag: &str) -> TestKeys {
            TestKeys { root: format!(r"Software\VRCamCompanionTest-{}-{tag}", std::process::id()) }
        }

        fn entry(&self, command: &str) -> Entry {
            Entry::new(&format!(r"{}\Run", self.root), &format!(r"{}\Approved", self.root), "VRCam Test", command.into())
        }
    }

    impl Drop for TestKeys {
        fn drop(&mut self) {
            unsafe {
                let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(self.root.as_str()));
                let _ = windows::Win32::System::Registry::RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(self.root.as_str()));
            }
        }
    }

    #[test]
    fn command_quotes_the_paths() {
        let exe = Path::new(r"C:\My programs\VRCam\vrcam-companion.exe");
        assert_eq!(command_for(exe, None), r#""C:\My programs\VRCam\vrcam-companion.exe" --hidden"#);
        assert_eq!(
            command_for(exe, Some(Path::new(r"D:\cfg\my カメラ.toml"))),
            r#""C:\My programs\VRCam\vrcam-companion.exe" --hidden --config "D:\cfg\my カメラ.toml""#
        );
    }

    #[test]
    fn entry_is_written_read_and_removed() {
        let keys = TestKeys::new("basico");
        let entry = keys.entry(r#""C:\x\vrcam-companion.exe" --hidden"#);
        assert!(!entry.enabled());
        assert_eq!(entry.registered(), None);
        entry.set(true).unwrap();
        assert!(entry.enabled());
        assert_eq!(entry.registered().as_deref(), Some(entry.command()));
        // Enabling twice changes nothing.
        entry.set(true).unwrap();
        assert!(entry.enabled());
        entry.set(false).unwrap();
        assert!(!entry.enabled());
        assert_eq!(entry.registered(), None);
        // Disabling what is not there is not an error either.
        entry.set(false).unwrap();
    }

    #[test]
    fn command_over_the_windows_limit_is_refused() {
        let keys = TestKeys::new("largo");
        let prefix = r#""C:\"#;
        let suffix = r#"\vrcam-companion.exe" --hidden"#;
        let fill = |total: usize| format!("{prefix}{}{suffix}", "ñ".repeat(total - prefix.len() - suffix.len()));
        // The limit is counted in characters, not bytes: "ñ" takes two in UTF-8.
        let exact = keys.entry(&fill(MAX_COMMAND));
        assert_eq!(exact.command().encode_utf16().count(), MAX_COMMAND);
        assert!(exact.command().len() > MAX_COMMAND);
        exact.set(true).unwrap();
        assert!(exact.enabled());
        assert_eq!(exact.registered().as_deref(), Some(exact.command()));
        exact.set(false).unwrap();
        let long = keys.entry(&fill(MAX_COMMAND + 1));
        assert_eq!(long.command().encode_utf16().count(), MAX_COMMAND + 1);
        let error = long.set(true).unwrap_err();
        assert!(error.contains("261") && error.contains("260"), "{error}");
        // Nothing was written, and disabling still works.
        assert_eq!(long.registered(), None);
        assert!(!long.enabled());
        long.set(false).unwrap();
    }

    #[test]
    fn entry_disabled_from_windows_counts_as_off() {
        let keys = TestKeys::new("aprobado");
        let entry = keys.entry("orden");
        entry.set(true).unwrap();
        // This is how Task Manager leaves it when disabling an entry.
        restore_bytes(&entry.approved_key, &entry.name, &[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(!entry.enabled());
        assert!(entry.registered().is_some());
        // And like this when enabling it again.
        restore_bytes(&entry.approved_key, &entry.name, &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(entry.enabled());
        // Enabling it from the app deletes the Windows mark.
        restore_bytes(&entry.approved_key, &entry.name, &[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        entry.set(true).unwrap();
        assert!(entry.enabled());
        assert_eq!(read_bytes(&entry.approved_key, &entry.name), None);
    }

    #[test]
    fn moved_program_is_repaired_without_changing_the_choice() {
        let keys = TestKeys::new("mudanza");
        let old = keys.entry(r#""C:\viejo\vrcam-companion.exe" --hidden"#);
        let new = keys.entry(r#""D:\nuevo\vrcam-companion.exe" --hidden"#);
        // Without an entry there is nothing to correct, and none is created.
        assert_eq!(new.repair(), Ok(false));
        assert_eq!(new.registered(), None);
        old.set(true).unwrap();
        assert_eq!(new.repair(), Ok(true));
        assert_eq!(new.registered().as_deref(), Some(new.command()));
        assert!(new.enabled());
        assert_eq!(new.repair(), Ok(false));
        // Disabled from Windows: the path is corrected and it stays disabled.
        old.set(true).unwrap();
        restore_bytes(&old.approved_key, &old.name, &[3, 0, 0, 0]);
        assert_eq!(new.repair(), Ok(true));
        assert_eq!(new.registered().as_deref(), Some(new.command()));
        assert!(!new.enabled());
    }
}
