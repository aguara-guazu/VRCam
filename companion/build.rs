//! Embeds the app's icon and its version data in the executables, so that
//! Explorer, the Start menu and the list of installed programs show them.
//!
//! The icon is drawn in `ui::icon_bgra`. If it changes, the file has to be
//! regenerated with `vrcam-companion-cli icon assets\vrcam-companion.ico`.

fn main() {
    const ICON: &str = "assets/vrcam-companion.ico";
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource.set_icon(ICON);
    resource.set("ProductName", "Nitro Cam Companion");
    resource.set("FileDescription", "Nitro Cam Companion");
    // English (United States): the language of the version data. The app's
    // own language is chosen at run time (see `i18n`).
    resource.set_language(0x0409);
    if let Err(problem) = resource.compile() {
        // Without the resource compiler of the Windows SDK the app works the
        // same; it is only left without an icon in Explorer.
        println!("cargo:warning=could not embed the icon in the executables: {problem}");
    }
}
