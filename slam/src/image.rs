//! Gray images at several sizes, and the points of them worth following.

use crate::geometry::V2;

/// Sizes an image is kept at: each one is half the one before.
pub const LEVELS: usize = 5;

#[derive(Clone, Debug, Default)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl Image {
    pub fn new(width: usize, height: usize) -> Image {
        Image { width, height, data: vec![0; width * height] }
    }

    /// From rows that may have something after them.
    pub fn from_rows(width: usize, height: usize, stride: usize, data: &[u8]) -> Image {
        let mut image = Image { width, height, data: Vec::with_capacity(width * height) };
        for row in data.chunks(stride).take(height) {
            image.data.extend_from_slice(&row[..width]);
        }
        image.data.resize(width * height, 0);
        image
    }

    /// Half-sized directly from padded rows. Camera buffers are usually twice
    /// the tracking width; avoiding the full-sized copy saves about a megabyte
    /// of memory traffic per frame.
    pub fn half_rows(width: usize, height: usize, stride: usize, data: &[u8]) -> Image {
        let (out_width, out_height) = (width / 2, height / 2);
        let mut out = Image::new(out_width, out_height);
        let mut sums = vec![0u16; width + 2];
        let row = |y: usize| &data[y * stride..y * stride + width];
        for y in 0..out_height {
            let rows = [(2 * y).saturating_sub(1), 2 * y, 2 * y + 1, (2 * y + 2).min(height - 1)].map(row);
            for (i, sum) in sums[1..=width].iter_mut().enumerate() {
                *sum = rows[0][i] as u16 + 3 * (rows[1][i] as u16 + rows[2][i] as u16) + rows[3][i] as u16;
            }
            sums[0] = sums[1];
            sums[width + 1] = sums[width];
            let line = &mut out.data[y * out_width..(y + 1) * out_width];
            for (x, value) in line.iter_mut().enumerate() {
                let s = &sums[2 * x..2 * x + 4];
                *value = ((s[0] + 3 * (s[1] + s[2]) + s[3] + 32) >> 6) as u8;
            }
        }
        out
    }

    pub fn row(&self, y: usize) -> &[u8] {
        &self.data[y * self.width..(y + 1) * self.width]
    }

    /// The value between pixels. The four around it have to exist.
    #[inline(always)]
    pub fn at(&self, x: f32, y: f32) -> f32 {
        let (ix, iy) = (x as usize, y as usize);
        let (fx, fy) = (x - ix as f32, y - iy as f32);
        let i = iy * self.width + ix;
        let (a, b) = (&self.data[i..i + 2], &self.data[i + self.width..i + self.width + 2]);
        let top = a[0] as f32 + (a[1] as f32 - a[0] as f32) * fx;
        let bottom = b[0] as f32 + (b[1] as f32 - b[0] as f32) * fx;
        top + (bottom - top) * fy
    }

    /// Whether [`Image::at`] can be asked for everything up to `margin` pixels away.
    #[inline]
    pub fn holds(&self, x: f32, y: f32, margin: f32) -> bool {
        x >= margin && y >= margin && x < self.width as f32 - 1.0 - margin && y < self.height as f32 - 1.0 - margin
    }

    /// Half the size. Each pixel is made from the 4 × 4 around it, so that fine
    /// detail fades instead of turning into something else.
    pub fn half(&self) -> Image {
        let (width, height) = (self.width / 2, self.height / 2);
        let mut out = Image::new(width, height);
        let mut sums = vec![0u16; self.width + 2];
        for y in 0..height {
            let rows = [(2 * y).saturating_sub(1), 2 * y, 2 * y + 1, (2 * y + 2).min(self.height - 1)].map(|r| self.row(r));
            // 1 3 3 1 down the column, with the edges repeated.
            for (i, sum) in sums[1..=self.width].iter_mut().enumerate() {
                *sum = rows[0][i] as u16 + 3 * (rows[1][i] as u16 + rows[2][i] as u16) + rows[3][i] as u16;
            }
            sums[0] = sums[1];
            sums[self.width + 1] = sums[self.width];
            let line = &mut out.data[y * width..(y + 1) * width];
            for (x, value) in line.iter_mut().enumerate() {
                let s = &sums[2 * x..2 * x + 4];
                *value = ((s[0] + 3 * (s[1] + s[2]) + s[3] + 32) >> 6) as u8;
            }
        }
        out
    }
}

/// An image and its halves.
#[derive(Clone, Debug, Default)]
pub struct Pyramid {
    pub levels: Vec<Image>,
    /// Seconds that the light of each row came in for, or 0 if it is not known.
    /// What moves meanwhile leaves a streak.
    pub open: f64,
}

impl Pyramid {
    pub fn new(image: Image) -> Pyramid {
        let mut levels = vec![image];
        while levels.len() < LEVELS && levels[levels.len() - 1].height >= 48 {
            let half = levels[levels.len() - 1].half();
            levels.push(half);
        }
        Pyramid { levels, open: 0.0 }
    }

    pub fn lit(self, open: f64) -> Pyramid {
        Pyramid { open, ..self }
    }
}

/// A place of the full image, in one of its halves.
#[inline]
pub fn down(px: &V2, level: usize) -> V2 {
    let s = 1.0 / (1u32 << level) as f64;
    V2::new((px.x + 0.5) * s - 0.5, (px.y + 0.5) * s - 0.5)
}

/// The inverse of [`down`].
#[inline]
pub fn up(px: &V2, level: usize) -> V2 {
    let s = (1u32 << level) as f64;
    V2::new((px.x + 0.5) * s - 0.5, (px.y + 0.5) * s - 0.5)
}

/// Squares the image is divided into, so that the points cover all of it.
#[derive(Clone, Copy, Debug)]
pub struct Cells {
    pub size: usize,
    pub across: usize,
    pub down: usize,
}

impl Cells {
    pub fn new(width: usize, height: usize, size: usize) -> Cells {
        Cells { size, across: width.div_ceil(size), down: height.div_ceil(size) }
    }

    pub fn count(&self) -> usize {
        self.across * self.down
    }

    pub fn of(&self, px: &V2) -> usize {
        let x = (px.x.max(0.0) as usize / self.size).min(self.across - 1);
        let y = (px.y.max(0.0) as usize / self.size).min(self.down - 1);
        y * self.across + x
    }
}

/// A point of the image with detail around it, and how much: the typical slope
/// of the image in the direction it changes the least, in gray levels per pixel.
#[derive(Clone, Copy, Debug)]
pub struct Corner {
    pub px: V2,
    pub detail: f32,
}

/// Half the side of the square that is looked at around each corner.
const AROUND: usize = 3;
/// Nothing is looked for this close to the edges.
pub const BORDER: usize = 12;

/// The best corner of each cell that is not `taken`, with at least `least` detail.
pub fn corners(image: &Image, cells: &Cells, taken: &[bool], least: f32) -> Vec<Corner> {
    let (w, h) = (image.width, image.height);
    if w < 2 * BORDER + 8 || h < 2 * BORDER + 8 {
        return Vec::new();
    }
    let side = 2 * AROUND + 1;
    // Products of the slopes, added over the columns of the square; then over
    // the rows, sliding.
    let mut lines: Vec<[Vec<i32>; 3]> = (0..side).map(|_| std::array::from_fn(|_| vec![0; w])).collect();
    let mut sums: [Vec<i32>; 3] = std::array::from_fn(|_| vec![0; w]);
    let mut best = vec![(least * least, V2::zeros()); cells.count()];
    let area = (side * side) as f32;
    for y in 1..h - 1 {
        let (above, here, below) = (image.row(y - 1), image.row(y), image.row(y + 1));
        let line = &mut lines[y % side];
        for x in 1..w - 1 {
            let dx = here[x + 1] as i32 - here[x - 1] as i32;
            let dy = below[x] as i32 - above[x] as i32;
            let new = [dx * dx, dx * dy, dy * dy];
            for i in 0..3 {
                sums[i][x] += new[i] - line[i][x];
                line[i][x] = new[i];
            }
        }
        // The square that is complete now is centered some rows above.
        let Some(center) = y.checked_sub(AROUND) else { continue };
        if center < BORDER || center >= h - BORDER {
            continue;
        }
        let row = center / cells.size * cells.across;
        let mut run = [0i32; 3];
        for (i, run) in run.iter_mut().enumerate() {
            *run = sums[i][BORDER - AROUND..BORDER + AROUND].iter().sum();
        }
        for x in BORDER..w - BORDER {
            for (i, run) in run.iter_mut().enumerate() {
                *run += sums[i][x + AROUND] - if x == BORDER { 0 } else { sums[i][x - AROUND - 1] };
            }
            let cell = row + x / cells.size;
            if taken[cell] {
                continue;
            }
            // The least of the two eigenvalues. The slopes are over two pixels.
            let [xx, xy, yy] = run.map(|r| r as f32 / (4.0 * area));
            let value = 0.5 * (xx + yy - ((xx - yy) * (xx - yy) + 4.0 * xy * xy).sqrt());
            if value > best[cell].0 {
                best[cell] = (value, V2::new(x as f64, center as f64));
            }
        }
    }
    best.into_iter()
        .filter(|(_, px)| px.x > 0.0)
        .map(|(value, px)| Corner { px, detail: value.sqrt() })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_keep_their_place() {
        // A ramp: its value is its place, so half of it has to say where it came from.
        let mut image = Image::new(128, 96);
        for y in 0..96 {
            for x in 0..128 {
                image.data[y * 128 + x] = (x + y) as u8;
            }
        }
        let pyramid = Pyramid::new(image);
        let (px, half) = (V2::new(61.0, 40.0), &pyramid.levels[1]);
        let low = down(&px, 1);
        assert!((half.at(low.x as f32, low.y as f32) - 101.0).abs() < 0.6);
        assert!((up(&low, 1) - px).norm() < 1.0e-12);
    }

    #[test]
    fn padded_camera_rows_are_halved_without_a_full_copy() {
        let (width, height, stride) = (128, 96, 137);
        let mut rows = vec![231u8; stride * height];
        for y in 0..height {
            for x in 0..width {
                rows[y * stride + x] = ((3 * x + 5 * y + x * y) % 251) as u8;
            }
        }
        let copied = Image::from_rows(width, height, stride, &rows).half();
        let direct = Image::half_rows(width, height, stride, &rows);
        assert_eq!((direct.width, direct.height), (copied.width, copied.height));
        assert_eq!(direct.data, copied.data);
    }

    #[test]
    fn corners_are_found_where_they_are() {
        let mut image = Image::new(160, 120);
        // A square with its corner at 70, 50, and an edge without corners.
        for y in 0..120 {
            for x in 0..160 {
                image.data[y * 160 + x] = if (70..100).contains(&x) && (50..80).contains(&y) { 200 } else { 60 };
            }
        }
        let cells = Cells::new(160, 120, 40);
        let found = corners(&image, &cells, &vec![false; cells.count()], 4.0);
        let nearest = found.iter().map(|c| (c.px - V2::new(69.5, 49.5)).norm()).fold(f64::MAX, f64::min);
        // The square around it holds more of the two edges a little inside.
        assert!(nearest < 4.5, "{nearest}");
        // Four corners, and nothing along the edges.
        for c in &found {
            let x = (c.px.x - 69.5).abs().min((c.px.x - 99.5).abs());
            let y = (c.px.y - 49.5).abs().min((c.px.y - 79.5).abs());
            assert!(x < 5.0 && y < 5.0, "{:?}", c);
        }
    }
}
