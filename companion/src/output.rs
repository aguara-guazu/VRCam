//! Output files: the DNG and its companions, and PNG reading.
//!
//! Each shot leaves the RAW (DNG) and the depth in the RAW folder, and the
//! developed photo in the photo folder:
//!
//! ```text
//! Pictures\Nitro Cam\raws\YYYY-MM\NitroCam_<date>_<width>x<height>.dng
//! Pictures\Nitro Cam\raws\YYYY-MM\NitroCam_<date>_<width>x<height>_depth.png
//! Pictures\Nitro Cam\pictures\YYYY-MM\NitroCam_<date>_<width>x<height>.png
//! ```
//!
//! The user can change the RAW folder from the app.

use crate::config;
use crate::dng::{self, Metadata};
use crate::protocol::RawImage;
use crate::{t, ts};
use std::fs::File;
use std::io::{self, BufReader, BufWriter};
use std::path::{Path, PathBuf};
use windows::core::GUID;

/// Subfolder of the RAW files inside the Nitro Cam folder, if the user did not choose another.
pub const RAW_FOLDER: &str = "raws";
/// Subfolder of the developed photos inside the Nitro Cam folder.
pub const PICTURE_FOLDER: &str = "pictures";

fn known_folder(id: &GUID) -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string();
        CoTaskMemFree(Some(p.0 as *const _));
        s.ok().filter(|s| !s.is_empty()).map(PathBuf::from)
    }
}

/// The user's "Pictures" folder (it may be redirected, for example to OneDrive).
pub fn pictures_dir() -> PathBuf {
    use windows::Win32::UI::Shell::FOLDERID_Pictures;
    known_folder(&FOLDERID_Pictures).unwrap_or_else(|| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Pictures"))
}

/// The user's application data folder (`%APPDATA%`).
pub fn app_data_dir() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::FOLDERID_RoamingAppData;
    known_folder(&FOLDERID_RoamingAppData).or_else(|| std::env::var_os("APPDATA").filter(|v| !v.is_empty()).map(PathBuf::from))
}

/// Where the photos go inside "Pictures". Whoever used the app when it was
/// called VRCam keeps the folder of then, so that the photos stay together.
const FOLDER: &str = "Nitro Cam";
const OLD_FOLDER: &str = "VRCam";

/// Output folders, already resolved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folders {
    /// Nitro Cam folder: `Pictures\Nitro Cam` if no other was configured, or
    /// `Pictures\VRCam` if it is already there.
    pub base: PathBuf,
    /// RAW (DNG and depth): `raws` inside the Nitro Cam one, or the one the user chose.
    pub raws: PathBuf,
    /// Developed photos: `pictures` inside the Nitro Cam one.
    pub pictures: PathBuf,
}

impl Folders {
    pub fn of(cfg: &config::Output) -> Folders {
        Folders::resolve(cfg, &pictures_dir())
    }

    fn resolve(cfg: &config::Output, user_pictures: &Path) -> Folders {
        let old = user_pictures.join(OLD_FOLDER);
        let base = match cfg.dir.trim() {
            "" if old.is_dir() => old,
            "" => user_pictures.join(FOLDER),
            chosen => PathBuf::from(chosen),
        };
        let raws = if cfg.raw_dir.trim().is_empty() { base.join(RAW_FOLDER) } else { PathBuf::from(cfg.raw_dir.trim()) };
        let pictures = base.join(PICTURE_FOLDER);
        Folders { base, raws, pictures }
    }

    /// Captures saved when a reading fails.
    pub fn diagnostics(&self) -> PathBuf {
        self.base.join("diagnostics")
    }
}

/// Value of `raw_dir` that corresponds to a folder chosen by the user: empty
/// if it is the default one, so that it keeps following the Nitro Cam folder.
pub fn raw_dir_setting(cfg: &config::Output, chosen: &Path) -> String {
    let default = Folders::of(&config::Output { raw_dir: String::new(), ..cfg.clone() }).raws;
    if same_path(&default, chosen) { String::new() } else { chosen.to_string_lossy().into_owned() }
}

fn same_path(a: &Path, b: &Path) -> bool {
    let tidy = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).replace('/', "\\").to_lowercase();
    tidy(a) == tidy(b)
}

pub fn vrchat_photo_dir(cfg: &config::Capture) -> PathBuf {
    if cfg.photo_dir.trim().is_empty() { pictures_dir().join("VRChat") } else { PathBuf::from(cfg.photo_dir.trim()) }
}

fn png_err(e: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e.to_string())
}

pub fn write_png(path: &Path, width: usize, height: usize, color: png::ColorType, depth: png::BitDepth, data: &[u8]) -> io::Result<()> {
    let mut enc = png::Encoder::new(BufWriter::new(File::create(path)?), width as u32, height as u32);
    enc.set_color(color);
    enc.set_depth(depth);
    let mut w = enc.write_header().map_err(png_err)?;
    w.write_image_data(data).map_err(png_err)?;
    w.finish().map_err(png_err)
}

/// 8-bit image read from a PNG.
pub struct Picture {
    pub data: Vec<u8>,
    pub width: usize,
    pub height: usize,
    pub bpp: usize,
}

pub fn read_png(path: &Path) -> io::Result<Picture> {
    let mut decoder = png::Decoder::new(BufReader::new(File::open(path)?));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(png_err)?;
    let size = reader.output_buffer_size().ok_or_else(|| png_err(ts!("image too large", "imagen demasiado grande", "画像が大きすぎます")))?;
    let mut data = vec![0u8; size];
    let info = reader.next_frame(&mut data).map_err(png_err)?;
    data.truncate(info.buffer_size());
    let bpp = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        other => return Err(png_err(t!("unsupported color type: {other:?}", "tipo de color no admitido: {other:?}", "対応していないカラータイプです: {other:?}"))),
    };
    Ok(Picture { data, width: info.width as usize, height: info.height as usize, bpp })
}

/// Simple development for the preview: sRGB curve over the linear value.
pub fn develop_preview(img: &RawImage) -> Vec<u8> {
    let lut: Vec<u8> = (0..65536u32)
        .map(|v| {
            let l = v as f64 / 65535.0;
            let s = if l <= 0.003_130_8 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 };
            (s * 255.0 + 0.5) as u8
        })
        .collect();
    img.rgb.iter().map(|&v| lut[v as usize]).collect()
}

pub struct Saved {
    pub dng: PathBuf,
    pub depth: Option<PathBuf>,
    /// The developed photo, in the photo folder.
    pub picture: Option<PathBuf>,
}

/// Saves the capture: the RAW and the depth in `<raws>\<year-month>` and the
/// developed photo in `<pictures>\<year-month>`, with the same name.
pub fn save_capture(cfg: &config::Output, img: &RawImage, meta: &Metadata) -> io::Result<Saved> {
    save_in(&Folders::of(cfg), cfg, img, meta)
}

fn save_in(folders: &Folders, cfg: &config::Output, img: &RawImage, meta: &Metadata) -> io::Result<Saved> {
    let month = format!("{:04}-{:02}", meta.time.year, meta.time.month);
    let raw_dir = folders.raws.join(&month);
    std::fs::create_dir_all(&raw_dir)?;
    let stem = format!("NitroCam_{}_{}x{}", meta.time.file_stamp(), img.width, img.height);
    let dng_path = raw_dir.join(format!("{stem}.dng"));
    dng::write_dng(&dng_path, img, meta)?;
    let mut saved = Saved { dng: dng_path, depth: None, picture: None };
    if cfg.depth_png {
        let path = raw_dir.join(format!("{stem}_depth.png"));
        let bytes: Vec<u8> = img.depth.iter().flat_map(|v| v.to_be_bytes()).collect();
        write_png(&path, img.width, img.height, png::ColorType::Grayscale, png::BitDepth::Sixteen, &bytes)?;
        saved.depth = Some(path);
    }
    if cfg.picture_png {
        let picture_dir = folders.pictures.join(&month);
        std::fs::create_dir_all(&picture_dir)?;
        let path = picture_dir.join(format!("{stem}.png"));
        write_png(&path, img.width, img.height, png::ColorType::Rgb, png::BitDepth::Eight, &develop_preview(img))?;
        saved.picture = Some(path);
    }
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_round_trip() {
        let dir = std::env::temp_dir().join(format!("vrcam-png-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.png");
        let data: Vec<u8> = (0..300 * 20 * 3).map(|i| (i * 7 % 256) as u8).collect();
        write_png(&path, 300, 20, png::ColorType::Rgb, png::BitDepth::Eight, &data).unwrap();
        let pic = read_png(&path).unwrap();
        assert_eq!((pic.width, pic.height, pic.bpp), (300, 20, 3));
        assert_eq!(pic.data, data);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn folders_follow_the_configuration() {
        let user = Path::new(r"C:\Users\ana\Pictures");
        let default = Folders::resolve(&config::Output::default(), user);
        assert_eq!(default.base, Path::new(r"C:\Users\ana\Pictures\Nitro Cam"));
        assert_eq!(default.raws, Path::new(r"C:\Users\ana\Pictures\Nitro Cam\raws"));
        assert_eq!(default.pictures, Path::new(r"C:\Users\ana\Pictures\Nitro Cam\pictures"));
        assert_eq!(default.diagnostics(), Path::new(r"C:\Users\ana\Pictures\Nitro Cam\diagnostics"));
        // The RAW files can be taken elsewhere; the photos stay in the Nitro Cam folder.
        let moved = Folders::resolve(&config::Output { raw_dir: r" D:\Photos\raw ".into(), ..Default::default() }, user);
        assert_eq!(moved.raws, Path::new(r"D:\Photos\raw"));
        assert_eq!(moved.pictures, default.pictures);
        // With another Nitro Cam folder, both subfolders follow it.
        let other = Folders::resolve(&config::Output { dir: r"E:\VRCam".into(), ..Default::default() }, user);
        assert_eq!((other.raws, other.pictures), (PathBuf::from(r"E:\VRCam\raws"), PathBuf::from(r"E:\VRCam\pictures")));
    }

    #[test]
    fn the_folder_of_when_it_was_called_vrcam_goes_on() {
        let user = std::env::temp_dir().join(format!("vrcam-old-folder-test-{}", std::process::id()));
        std::fs::create_dir_all(&user).unwrap();
        assert_eq!(Folders::resolve(&config::Output::default(), &user).base, user.join("Nitro Cam"));
        std::fs::create_dir(user.join("VRCam")).unwrap();
        let kept = Folders::resolve(&config::Output::default(), &user);
        assert_eq!((kept.raws, kept.pictures), (user.join(r"VRCam\raws"), user.join(r"VRCam\pictures")));
        // The one the user chose is still first.
        let chosen = config::Output { dir: r"E:\Photos".into(), ..Default::default() };
        assert_eq!(Folders::resolve(&chosen, &user).base, Path::new(r"E:\Photos"));
        std::fs::remove_dir_all(&user).unwrap();
    }

    #[test]
    fn default_raw_folder_is_stored_as_empty() {
        let cfg = config::Output { dir: r"E:\VRCam".into(), raw_dir: r"D:\otra".into(), ..Default::default() };
        assert_eq!(raw_dir_setting(&cfg, Path::new(r"e:/vrcam/RAWS\")), "");
        assert_eq!(raw_dir_setting(&cfg, Path::new(r"D:\Fotos\crudos")), r"D:\Fotos\crudos");
    }

    #[test]
    fn capture_is_split_between_raws_and_pictures() {
        let root = std::env::temp_dir().join(format!("vrcam-save-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let folders = Folders { base: root.join("Nitro Cam"), raws: root.join("crudos"), pictures: root.join("Nitro Cam").join(PICTURE_FOLDER) };
        let image = crate::demo::image(48, 32, 0);
        let meta = Metadata { header: crate::demo::header(), time: crate::wintime::now(), world: Default::default(), software: "prueba".into() };
        let month = format!("{:04}-{:02}", meta.time.year, meta.time.month);
        let saved = save_in(&folders, &config::Output::default(), &image, &meta).unwrap();
        let (depth, picture) = (saved.depth.unwrap(), saved.picture.unwrap());
        assert_eq!(saved.dng.parent().unwrap(), folders.raws.join(&month));
        assert_eq!(depth.parent().unwrap(), folders.raws.join(&month));
        assert_eq!(picture.parent().unwrap(), folders.pictures.join(&month));
        // The same name in both folders: that is how the RAW of a photo is found.
        assert_eq!(picture.file_stem(), saved.dng.file_stem());
        assert!(depth.file_name().unwrap().to_string_lossy().ends_with("_depth.png"));
        let shown = read_png(&picture).unwrap();
        assert_eq!((shown.width, shown.height, shown.bpp), (48, 32, 3));
        // Without a developed photo the photo folder is not created.
        let _ = std::fs::remove_dir_all(&root);
        let only_raw = save_in(&folders, &config::Output { picture_png: false, depth_png: false, ..Default::default() }, &image, &meta).unwrap();
        assert!(only_raw.dng.is_file() && only_raw.depth.is_none() && only_raw.picture.is_none());
        assert!(!folders.pictures.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn preview_curve_endpoints() {
        let mut img = RawImage::new(2, 1);
        img.rgb = vec![0, 65535, 11796, 0, 0, 0];
        let p = develop_preview(&img);
        // 0.18 linear (middle gray) lands near 118 in sRGB.
        assert_eq!((p[0], p[1]), (0, 255));
        assert!((117..=119).contains(&p[2]));
    }
}
