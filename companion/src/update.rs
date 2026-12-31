//! New versions of the app, from the releases of the repository on GitHub.
//!
//! The repository publishes each part on its own, with a tag of its own:
//! `companion-v1.2.3` is one of this app. The list of releases is asked for a
//! little after starting and every few hours. The installer of a newer version
//! is downloaded and checked against the SHA-256 that GitHub publishes for it,
//! and then the user is told: nothing is installed until they say so, because
//! it closes the app and Windows asks for permission.
//!
//! While the repository is private GitHub answers "not found" to whoever does
//! not identify themselves. For its developers, `VRCAM_GITHUB_TOKEN` in the
//! environment identifies them. The token only goes to the API of GitHub.

use crate::{app, t};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, w};

const FEED: &str = "https://api.github.com/repos/aguara-guazu/NitroCam/releases?per_page=100";
const TAG: &str = "companion-v";
const FIRST: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(6 * 3600);
/// The installer takes about 1 MB. More than this is not one.
const LARGEST: u64 = 200 << 20;

type Version = (u32, u32, u32);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    url: String,
    size: u64,
    /// `sha256:…`. GitHub computes it when the file is uploaded.
    digest: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct Found {
    version: Version,
    url: String,
    size: u64,
    sha256: String,
}

/// An installer that was downloaded and checked.
#[derive(Clone, Debug, PartialEq)]
pub struct Ready {
    pub version: String,
    path: PathBuf,
    sha256: String,
}

/// What the window has to tell the user.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Ready(String),
    /// Only after asking by hand.
    Current,
    Failed(String),
}

static READY: Mutex<Option<Ready>> = Mutex::new(None);
static NEWS: Mutex<Option<News>> = Mutex::new(None);
static LOOKING: AtomicBool = AtomicBool::new(false);

pub fn ready() -> Option<Ready> {
    READY.lock().unwrap().clone()
}

pub fn take_news() -> Option<News> {
    NEWS.lock().unwrap().take()
}

fn parse_version(text: &str) -> Option<Version> {
    let mut parts = text.split('.').map(|part| part.parse().ok());
    let version = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(version)
}

fn text_of(v: Version) -> String {
    format!("{}.{}.{}", v.0, v.1, v.2)
}

fn installer_name(v: Version) -> String {
    format!("VRCamCompanion-Setup-{}.exe", text_of(v))
}

/// The newest release of this app in the list, if it is newer than `current`.
fn newest(feed: &str, current: Version) -> Result<Option<Found>, String> {
    let releases: Vec<Release> = serde_json::from_str(feed).map_err(|e| e.to_string())?;
    let found = releases.iter().filter(|r| !r.draft && !r.prerelease).filter_map(|r| {
        let version = parse_version(r.tag_name.strip_prefix(TAG)?)?;
        let asset = r.assets.iter().find(|a| a.name == installer_name(version))?;
        // Without its checksum there is no way to know that it arrived whole.
        let sha256 = asset.digest.as_deref()?.strip_prefix("sha256:")?.to_ascii_lowercase();
        (sha256.len() == 64 && asset.size <= LARGEST).then(|| Found { version, url: asset.url.clone(), size: asset.size, sha256 })
    });
    Ok(found.filter(|f| f.version > current).max_by_key(|f| f.version))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(300)))
        .timeout_connect(Some(Duration::from_secs(15)))
        .user_agent(concat!("NitroCam-Companion/", env!("CARGO_PKG_VERSION")))
        // What Windows trusts, and nothing more to carry.
        .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build())
        .build()
        .into()
}

/// The token is dropped when GitHub redirects to where the files are: `ureq`
/// does not carry it to another address unless it is told to.
fn get(agent: &ureq::Agent, url: &str, accept: &str) -> Result<ureq::Body, String> {
    let mut request = agent.get(url).header("Accept", accept).header("X-GitHub-Api-Version", "2022-11-28");
    if let Ok(token) = std::env::var("VRCAM_GITHUB_TOKEN")
        && !token.is_empty()
        && url.starts_with("https://api.github.com/")
    {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    request.call().map(|answer| answer.into_body()).map_err(|e| e.to_string())
}

fn folder() -> Result<PathBuf, String> {
    let base = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA")?;
    Ok(PathBuf::from(base).join(crate::config::APP_FOLDER).join("updates"))
}

fn hash(reader: &mut impl Read) -> std::io::Result<String> {
    let mut digest = Sha256::new();
    let mut block = [0u8; 1 << 16];
    loop {
        match reader.read(&mut block)? {
            0 => break,
            n => digest.update(&block[..n]),
        }
    }
    Ok(digest.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn is_whole(path: &Path, sha256: &str) -> bool {
    File::open(path).and_then(|mut file| hash(&mut file)).is_ok_and(|got| got == sha256)
}

fn download(agent: &ureq::Agent, found: &Found, folder: &Path) -> Result<PathBuf, String> {
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let path = folder.join(installer_name(found.version));
    // The ones of other versions are of no use any more.
    for old in fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|p| *p != path) {
        let _ = fs::remove_file(old);
    }
    if is_whole(&path, &found.sha256) {
        return Ok(path);
    }
    let part = path.with_extension("part");
    let mut body = get(agent, &found.url, "application/octet-stream")?;
    // One byte more than it should have: enough to see that it is another file.
    let mut reader = body.as_reader().take(found.size + 1);
    let mut file = File::create(&part).map_err(|e| e.to_string())?;
    std::io::copy(&mut reader, &mut file).and_then(|_| file.flush()).map_err(|e| e.to_string())?;
    drop(file);
    if !is_whole(&part, &found.sha256) {
        let _ = fs::remove_file(&part);
        return Err(t!("the file did not arrive whole", "el archivo no llegó completo", "ファイルが正しくダウンロードされませんでした"));
    }
    fs::rename(&part, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Looks for a newer version than `current` and leaves its installer ready.
pub fn look(current: &str, folder: &Path) -> Result<Option<Ready>, String> {
    let agent = agent();
    let current = parse_version(current).ok_or("version")?;
    let feed = get(&agent, FEED, "application/vnd.github+json")?.read_to_string().map_err(|e| e.to_string())?;
    let Some(found) = newest(&feed, current)? else { return Ok(None) };
    let path = download(&agent, &found, folder)?;
    Ok(Some(Ready { version: text_of(found.version), path, sha256: found.sha256 }))
}

/// Looks once. `asked` is whether the user did: then they are also told that
/// there is nothing new, or that it could not be known.
fn check(asked: bool) {
    if LOOKING.swap(true, Ordering::AcqRel) {
        return;
    }
    let outcome = folder().and_then(|folder| look(env!("CARGO_PKG_VERSION"), &folder));
    let news = match outcome {
        Ok(Some(new)) => {
            let known = READY.lock().unwrap().replace(new.clone()).is_some_and(|old| old == new);
            if !known {
                app::log(&t!(
                    "Version {} is ready to install, from the tray icon.",
                    "La versión {} está lista para instalarse, desde el icono de la bandeja.",
                    "バージョン {} をインストールできます（トレイアイコンから）。",
                    new.version
                ));
            }
            (asked || !known).then_some(News::Ready(new.version))
        }
        Ok(None) => asked.then_some(News::Current),
        // Without being asked it says nothing: there may simply be no network.
        Err(problem) => asked.then_some(News::Failed(problem)),
    };
    if news.is_some() {
        *NEWS.lock().unwrap() = news;
    }
    LOOKING.store(false, Ordering::Release);
}

pub fn check_now() {
    std::thread::spawn(|| check(true));
}

/// Looks by itself while the app is open. The thread ends with the process.
pub fn watch() {
    std::thread::spawn(|| {
        std::thread::sleep(FIRST);
        loop {
            check(false);
            std::thread::sleep(EVERY);
        }
    });
}

/// Runs the installer, which closes this app, replaces it and opens it again.
/// Windows asks for permission first.
pub fn install(ready: &Ready) -> Result<(), String> {
    // Held open so that nobody can change it between checking it and running it.
    let mut file = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(&ready.path).map_err(|e| e.to_string())?;
    if hash(&mut file).map_err(|e| e.to_string())? != ready.sha256 {
        return Err(t!("the installer changed after it was downloaded", "el instalador cambió después de descargarse", "ダウンロード後にインストーラーが変更されています"));
    }
    let done = unsafe { ShellExecuteW(None, w!("runas"), &HSTRING::from(ready.path.as_os_str()), w!("/S /RELAUNCH"), None, SW_SHOWNORMAL) };
    // By its documentation, more than 32 is that it worked.
    if done.0 as usize > 32 { Ok(()) } else { Err(windows::core::Error::from_thread().message()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(tag: &str, file: &str, more: &str) -> String {
        let digest = "Ab".repeat(32);
        format!(r#"{{"tag_name":"{tag}"{more},"assets":[{{"name":"{file}","url":"https://api.github.com/a/{tag}","size":9,"digest":"sha256:{digest}"}}]}}"#)
    }

    #[test]
    fn versions_are_read_and_compared_as_numbers() {
        assert_eq!(parse_version("0.10.2"), Some((0, 10, 2)));
        assert!(parse_version("0.10.0") > parse_version("0.9.9"));
        for bad in ["", "1", "1.2", "1.2.3.4", "1.2.x", "1.2.3-beta"] {
            assert_eq!(parse_version(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_newer_releases_of_this_app_count() {
        let feed = format!(
            "[{},{},{},{},{},{}]",
            release("android-v9.0.0", "VRCam-9.0.0.apk", ""),
            release("companion-v0.9.0", "VRCamCompanion-Setup-0.9.0.exe", ""),
            release("companion-v0.10.0", "VRCamCompanion-Setup-0.10.0.exe", ""),
            release("companion-v2.0.0", "VRCamCompanion-Setup-2.0.0.exe", r#","prerelease":true"#),
            release("companion-v3.0.0", "VRCamCompanion-Setup-3.0.0.exe", r#","draft":true"#),
            release("companion-v4.0.0", "something-else.exe", ""),
        );
        let found = newest(&feed, (0, 9, 0)).unwrap().unwrap();
        assert_eq!((found.version, found.sha256), ((0, 10, 0), "ab".repeat(32)));
        assert_eq!(newest(&feed, (0, 10, 0)).unwrap(), None);
        assert_eq!(newest("[]", (0, 1, 0)).unwrap(), None);
        assert!(newest(r#"{"message":"Not Found"}"#, (0, 1, 0)).is_err());
    }

    #[test]
    fn a_release_without_checksum_is_left_out() {
        let feed = r#"[{"tag_name":"companion-v1.0.0","assets":[{"name":"VRCamCompanion-Setup-1.0.0.exe","url":"x","size":1,"digest":null}]}]"#;
        assert_eq!(newest(feed, (0, 1, 0)).unwrap(), None);
    }

    #[test]
    fn an_installer_that_changed_is_not_run() {
        let path = std::env::temp_dir().join(format!("vrcam-update-{}.exe", std::process::id()));
        fs::write(&path, b"abc").unwrap();
        assert!(is_whole(&path, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
        assert!(install(&Ready { version: "1.0.0".into(), path: path.clone(), sha256: "0".repeat(64) }).is_err());
        fs::remove_file(path).unwrap();
    }

    /// Against GitHub: `VRCAM_GITHUB_TOKEN=… cargo test the_published -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs the network"]
    fn the_published_installer_arrives_whole() {
        let folder = std::env::temp_dir().join(format!("vrcam-update-{}", std::process::id()));
        let ready = look("0.0.1", &folder).unwrap().expect("a release");
        println!("{} {}", ready.version, ready.path.display());
        assert!(is_whole(&ready.path, &ready.sha256));
        assert_eq!(look(&ready.version, &folder).unwrap(), None);
        fs::remove_dir_all(folder).unwrap();
    }
}
