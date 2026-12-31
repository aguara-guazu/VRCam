//! What is given to the program: the picture of the companion in the size and
//! the format it asked for, or a card that says why there is none.

use crate::shared::{HEIGHT, Language, Picture, State, WIDTH};
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::core::w;

/// How the bytes of an image are arranged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// The light of all the pixels, and then the color of every four.
    Nv12,
    /// Light and color together, the color of every two.
    Yuy2,
}

/// An image that the camera can give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub width: usize,
    pub height: usize,
    pub layout: Layout,
}

impl Format {
    pub fn bytes(&self) -> usize {
        self.width * self.height * self.bits() / 8
    }

    pub fn bits(&self) -> usize {
        match self.layout {
            Layout::Nv12 => 12,
            Layout::Yuy2 => 16,
        }
    }
}

/// The first one is the one that is given if nobody chooses: the shape of the
/// picture. The other shape is for the programs that only want 16:9.
pub const FORMATS: [Format; 4] = [
    Format { width: WIDTH, height: HEIGHT, layout: Layout::Nv12 },
    Format { width: 1920, height: 1080, layout: Layout::Nv12 },
    Format { width: WIDTH, height: HEIGHT, layout: Layout::Yuy2 },
    Format { width: 1920, height: 1080, layout: Layout::Yuy2 },
];

/// Light and color, as in the video of a computer: BT.709, from 16 to 235.
pub type Tone = [u8; 3];
pub const BLACK: Tone = [16, 128, 128];

fn tone(rgb: [f32; 3]) -> Tone {
    let [r, g, b] = rgb.map(|v| v / 255.0);
    let light = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    [16.0 + 219.0 * light, 128.0 + 224.0 * (b - light) / 1.8556, 128.0 + 224.0 * (r - light) / 1.5748].map(|v| v.round().clamp(0.0, 255.0) as u8)
}

/// Puts the picture in the middle of the image, with that tone around it. What
/// does not fit, on either side, is left out.
pub fn compose(picture: &Picture, around: Tone, format: Format, to: &mut [u8]) {
    let Format { width, height, layout } = format;
    let whole = picture.nv12.len() >= picture.width * picture.height * 3 / 2;
    if to.len() < format.bytes() || !whole || picture.width > width || picture.height > height {
        return;
    }
    let (inside, rows) = (picture.width, picture.height);
    // Both even: the color of four pixels stays together.
    let (left, top) = ((width - inside) / 4 * 2, (height - rows) / 4 * 2);
    let (light, color) = picture.nv12.split_at(inside * rows);
    let [y, u, v] = around;
    match layout {
        Layout::Nv12 => {
            let (above, below) = to[..format.bytes()].split_at_mut(width * height);
            for (row, line) in above.chunks_exact_mut(width).enumerate() {
                match row.checked_sub(top).filter(|r| *r < rows) {
                    Some(r) => {
                        line[..left].fill(y);
                        line[left..left + inside].copy_from_slice(&light[r * inside..][..inside]);
                        line[left + inside..].fill(y);
                    }
                    None => line.fill(y),
                }
            }
            let fill = |part: &mut [u8]| part.chunks_exact_mut(2).for_each(|p| p.copy_from_slice(&[u, v]));
            for (row, line) in below.chunks_exact_mut(width).enumerate() {
                match row.checked_sub(top / 2).filter(|r| *r < rows / 2) {
                    Some(r) => {
                        fill(&mut line[..left]);
                        line[left..left + inside].copy_from_slice(&color[r * inside..][..inside]);
                        fill(&mut line[left + inside..]);
                    }
                    None => fill(line),
                }
            }
        }
        Layout::Yuy2 => {
            let fill = |part: &mut [u8]| part.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[y, u, y, v]));
            for (row, line) in to[..format.bytes()].chunks_exact_mut(width * 2).enumerate() {
                match row.checked_sub(top).filter(|r| *r < rows) {
                    Some(r) => {
                        fill(&mut line[..left * 2]);
                        let (light, color) = (&light[r * inside..][..inside], &color[r / 2 * inside..][..inside]);
                        let pairs = light.chunks_exact(2).zip(color.chunks_exact(2));
                        for (p, (l, c)) in line[left * 2..][..inside * 2].chunks_exact_mut(4).zip(pairs) {
                            p.copy_from_slice(&[l[0], c[0], l[1], c[1]]);
                        }
                        fill(&mut line[(left + inside) * 2..]);
                    }
                    None => fill(line),
                }
            }
        }
    }
}

/// The background of a card, which goes from one tone to the other downwards.
const CARD: [[f32; 3]; 2] = [[24.0, 26.0, 32.0], [14.0, 15.0, 19.0]];
const TITLE: [f32; 3] = [236.0, 238.0, 243.0];
const HINT: [f32; 3] = [146.0, 152.0, 166.0];
const ACCENT: [f32; 3] = [255.0, 138.0, 61.0];

/// What the card has around it, where the image is wider.
pub fn around_card() -> Tone {
    tone([19.0, 20.5, 25.5])
}

fn words(state: State, language: Language) -> [&'static str; 2] {
    match (state, language) {
        (State::Closed, Language::English) => ["The camera is not connected", "Open Nitro Cam Companion and turn on the virtual camera"],
        (State::Closed, Language::Spanish) => ["La cámara no está conectada", "Abra Nitro Cam Companion y active la cámara virtual"],
        (State::Closed, Language::Japanese) => ["カメラが接続されていません", "Nitro Cam Companionを開き、仮想カメラをオンにしてください"],
        (State::NoGame, Language::English) => ["VRChat is not open", "The picture appears by itself when it opens"],
        (State::NoGame, Language::Spanish) => ["VRChat no está abierto", "La imagen aparece sola cuando se abra"],
        (State::NoGame, Language::Japanese) => ["VRChatが起動していません", "起動すると自動的に映像が表示されます"],
        (State::Minimized, Language::English) => ["The window of VRChat is minimized", "It may be behind others, but not minimized"],
        (State::Minimized, Language::Spanish) => ["La ventana de VRChat está minimizada", "Puede quedar detrás de otras, pero no minimizada"],
        (State::Minimized, Language::Japanese) => ["VRChatのウィンドウが最小化されています", "ほかのウィンドウの後ろにあっても構いませんが、最小化はできません"],
        (State::Starting, _) => ["", ""],
        (State::ViewOff, Language::English) => ["The desktop view is off", "Turn it on in the menu of the camera: Settings, Desktop view"],
        (State::ViewOff, Language::Spanish) => ["La vista en PC está apagada", "Enciéndala en el menú de la cámara: Ajustes, Vista en PC"],
        (State::ViewOff, Language::Japanese) => ["デスクトップ表示がオフです", "カメラのメニューの「設定」で「デスクトップ表示」をオンにしてください"],
        (State::CameraOff | State::Picture, Language::English) => ["The camera is off", "Turn it on in VRChat"],
        (State::CameraOff | State::Picture, Language::Spanish) => ["La cámara está apagada", "Enciéndala en VRChat"],
        (State::CameraOff | State::Picture, Language::Japanese) => ["カメラの電源がオフです", "VRChatでオンにしてください"],
    }
}

/// How much of a pixel is inside a rounded rectangle; with a line, only its border.
fn covered(x: f32, y: f32, center: [f32; 2], half: [f32; 2], round: f32, line: Option<f32>) -> f32 {
    let q = [(x - center[0]).abs() - half[0] + round, (y - center[1]).abs() - half[1] + round];
    let away = q[0].max(q[1]).min(0.0) + q[0].max(0.0).hypot(q[1].max(0.0)) - round;
    let away = line.map_or(away, |line| (away + line / 2.0).abs() - line / 2.0);
    (0.5 - away).clamp(0.0, 1.0)
}

/// How much of each pixel is text, drawn by Windows with its own fonts.
fn text(lines: [(&str, i32, i32, i32); 2]) -> Vec<u8> {
    let (width, height) = (WIDTH as i32, HEIGHT as i32);
    let mut out = vec![0u8; WIDTH * HEIGHT];
    unsafe {
        let dc = CreateCompatibleDC(None);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        if let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            let before = SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0xFF_FFFF));
            for (words, y, size, weight) in lines.into_iter().filter(|line| !line.0.is_empty()) {
                // For what this font does not have, as Japanese, Windows uses another.
                let font = CreateFontW(-size, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe UI"));
                let old = SelectObject(dc, font.into());
                let mut wide: Vec<u16> = words.encode_utf16().collect();
                let mut place = RECT { left: 60, top: y, right: width - 60, bottom: y + size * 2 };
                DrawTextW(dc, &mut wide, &mut place, DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
                SelectObject(dc, old);
                let _ = DeleteObject(font.into());
            }
            let _ = GdiFlush();
            let pixels = std::slice::from_raw_parts(bits.cast::<[u8; 4]>(), out.len());
            out.iter_mut().zip(pixels).for_each(|(to, from)| *to = from[1]);
            SelectObject(dc, before);
            let _ = DeleteObject(bitmap.into());
        }
        let _ = DeleteDC(dc);
    }
    out
}

/// What is seen when there is no picture: what happens, and what to do.
pub fn card(state: State, language: Language) -> Picture {
    let [title, hint] = words(state, language);
    let written = text([(title, 588, 52, 600), (hint, 676, 32, 400)]);
    let middle = WIDTH as f32 / 2.0;
    let color = |x: usize, y: usize| -> [f32; 3] {
        let part = y as f32 / HEIGHT as f32;
        let mut now: [f32; 3] = std::array::from_fn(|i| CARD[0][i] + (CARD[1][i] - CARD[0][i]) * part);
        let mut lay = |over: [f32; 3], much: f32| now.iter_mut().zip(over).for_each(|(c, o)| *c += (o - *c) * much);
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        if !title.is_empty() && (380..540).contains(&y) {
            // A camera: its body, its lens and its light.
            lay(TITLE, covered(px, py, [middle, 462.0], [92.0, 62.0], 22.0, Some(9.0)));
            lay(TITLE, covered(px, py, [middle, 464.0], [33.0, 33.0], 33.0, Some(9.0)));
            lay(TITLE, covered(px, py, [middle, 398.0], [30.0, 9.0], 8.0, None));
            lay(ACCENT, covered(px, py, [middle + 63.0, 430.0], [8.0, 8.0], 8.0, None));
        }
        let ink = written[y * WIDTH + x] as f32 / 255.0;
        lay(if y < 676 { TITLE } else { HINT }, ink);
        now
    };
    let mut nv12 = vec![0u8; WIDTH * HEIGHT * 3 / 2];
    let (light, tint) = nv12.split_at_mut(WIDTH * HEIGHT);
    for (y, line) in light.chunks_exact_mut(WIDTH).enumerate() {
        for (x, to) in line.iter_mut().enumerate() {
            *to = tone(color(x, y))[0];
        }
    }
    for (y, line) in tint.chunks_exact_mut(WIDTH).enumerate() {
        for (x, to) in line.chunks_exact_mut(2).enumerate() {
            let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(i, j)| color(x * 2 + i, y * 2 + j));
            to.copy_from_slice(&tone(std::array::from_fn(|c| four.iter().map(|p| p[c]).sum::<f32>() / 4.0))[1..]);
        }
    }
    Picture { width: WIDTH, height: HEIGHT, nv12 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The light and the color of a pixel of an image.
    fn at(image: &[u8], f: Format, x: usize, y: usize) -> Tone {
        match f.layout {
            Layout::Nv12 => {
                let c = f.width * f.height + y / 2 * f.width + x / 2 * 2;
                [image[y * f.width + x], image[c], image[c + 1]]
            }
            Layout::Yuy2 => {
                let p = (y * f.width + x / 2 * 2) * 2;
                [image[p + x % 2 * 2], image[p + 1], image[p + 3]]
            }
        }
    }

    #[test]
    fn a_picture_is_in_the_middle_of_any_image() {
        // A phone standing up, and one lying down that fills it.
        for (width, height) in [(720, 1080), (WIDTH, HEIGHT), (1000, 600)] {
            let mut nv12: Vec<u8> = (0..width * height).map(|i| (20 + i % width % 7 + i / width % 5) as u8).collect();
            nv12.extend((0..width * height / 2).map(|i| (100 + i % width % 2 * 60 + i / width % 9) as u8));
            let picture = Picture { width, height, nv12 };
            let own = Format { width, height, layout: Layout::Nv12 };
            for f in FORMATS {
                let mut image = vec![0u8; f.bytes() + 8];
                compose(&picture, BLACK, f, &mut image);
                let (left, top) = ((f.width - width) / 4 * 2, (f.height - height) / 4 * 2);
                for y in 0..f.height {
                    for x in (0..f.width).step_by(if y % 97 == 0 { 1 } else { 41 }) {
                        let inside = x >= left && x < left + width && y >= top && y < top + height;
                        let expected = if inside { at(&picture.nv12, own, x - left, y - top) } else { BLACK };
                        assert_eq!(at(&image, f, x, y), expected, "{x} {y} {f:?}");
                    }
                }
                assert_eq!(image[f.bytes()..], [0; 8], "it wrote beyond");
            }
        }
        // What cannot be, is not done.
        let mut image = [7u8; 16];
        compose(&Picture { width: 4, height: 4, nv12: vec![0; 3] }, BLACK, Format { width: 4, height: 2, layout: Layout::Nv12 }, &mut image);
        assert_eq!(image, [7; 16]);
    }

    #[test]
    fn colors_are_the_ones_of_video() {
        assert_eq!(tone([0.0; 3]), BLACK);
        assert_eq!(tone([255.0; 3]), [235, 128, 128]);
        assert_eq!(tone([255.0, 0.0, 0.0]), [63, 102, 240]);
    }

    #[test]
    fn a_card_says_what_happens() {
        let folder = std::env::var_os("VRCAM_CARDS").map(std::path::PathBuf::from);
        for language in [Language::English, Language::Spanish, Language::Japanese] {
            assert!(card(State::Starting, language).nv12[..WIDTH * HEIGHT].iter().all(|v| *v < 60));
            for state in [State::Closed, State::NoGame, State::Minimized, State::CameraOff, State::ViewOff] {
                let card = card(state, language);
                assert_eq!(card.nv12.len(), WIDTH * HEIGHT * 3 / 2);
                let bright = |from: usize, to: usize| card.nv12[from * WIDTH..to * WIDTH].iter().filter(|v| **v > 100).count();
                assert!(bright(395, 525) > 3000, "the drawing");
                assert!(bright(588, 676) > 2000 && bright(676, 740) > 1000, "{state:?} {language:?}: the words");
                // Neither line touches the border.
                assert!(card.nv12[..WIDTH * HEIGHT].chunks_exact(WIDTH).all(|l| l[..60].iter().chain(&l[WIDTH - 60..]).all(|v| *v < 60)));
                if let Some(folder) = &folder {
                    // To look at them: only the light.
                    let mut file = format!("P5 {WIDTH} {HEIGHT} 255\n").into_bytes();
                    file.extend(&card.nv12[..WIDTH * HEIGHT]);
                    std::fs::write(folder.join(format!("{state:?}-{language:?}.pgm")), file).unwrap();
                }
            }
        }
    }
}
