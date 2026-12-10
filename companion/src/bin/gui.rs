//! `vrcam-companion.exe`: the app with a window. It opens no console.
#![windows_subsystem = "windows"]

fn main() -> std::process::ExitCode {
    vrcam_companion::gui::main()
}
