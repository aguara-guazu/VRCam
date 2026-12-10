//! Sensor sizes the prop carries and which one suits each headset.
//!
//! An avatar cannot change the size of a texture inside the game, so the prop
//! carries a set of textures for each size and a parameter says which one is
//! used. The app picks the closest one, in pixel count, to what SteamVR renders
//! for each eye and tells it with `VRCam/SensorAuto`. The prop's menu
//! (`VRCam/Sensor`) takes priority when it is not on "Auto".

/// Width and height of each sensor. The sensor number starts at 1.
/// The list has to match `Assets/VRCam/Editor/VRCamSpec.cs`.
pub const SIZES: [(u32, u32); 5] = [(1620, 1080), (2160, 1440), (2700, 1800), (3240, 2160), (3840, 2560)];

/// The one the prop uses when nobody chose.
pub const DEFAULT: usize = 1;

pub fn size(number: usize) -> Option<(u32, u32)> {
    SIZES.get(number.checked_sub(1)?).copied()
}

pub fn label(number: usize) -> String {
    match size(number) {
        Some((w, h)) => format!("{w} × {h}"),
        None => format!("sensor {number}"),
    }
}

/// Sensor with the pixel count closest to that of one eye of the headset,
/// without exceeding `max`. The comparison is by ratio: twice the pixels is
/// as far away as half.
pub fn closest(eye_width: u32, eye_height: u32, max: usize) -> usize {
    let target = (eye_width.max(1) as f64 * eye_height.max(1) as f64).ln();
    let limit = max.clamp(1, SIZES.len());
    let distance = |number: usize| {
        let (w, h) = SIZES[number - 1];
        ((w as f64 * h as f64).ln() - target).abs()
    };
    // On a tie the smaller one wins, which costs less.
    (1..=limit).fold(1, |best, number| if distance(number) < distance(best) { number } else { best })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_matches_the_prop() {
        let spec = include_str!("../../Assets/VRCam/Editor/VRCamSpec.cs");
        let start = spec.find("Sensors =").expect("the prop's sensor list");
        let block = &spec[start..start + spec[start..].find("};").unwrap()];
        let sizes: Vec<(u32, u32)> = block
            .split("new Vector2Int(")
            .skip(1)
            .map(|item| {
                let inner = &item[..item.find(')').unwrap()];
                let (w, h) = inner.split_once(',').unwrap();
                (w.trim().parse().unwrap(), h.trim().parse().unwrap())
            })
            .collect();
        assert_eq!(sizes, SIZES);
        let rest = &spec[spec.find("DefaultSensor =").expect("the prop's default sensor") + "DefaultSensor =".len()..];
        let default: usize = rest[..rest.find(';').unwrap()].trim().parse().unwrap();
        assert_eq!(default, DEFAULT);
    }

    #[test]
    fn all_sizes_are_three_by_two() {
        for (w, h) in SIZES {
            assert_eq!(w * 2, h * 3);
        }
        assert_eq!(label(2), "2160 × 1440");
        assert_eq!(size(0), None);
        assert_eq!(size(6), None);
    }

    #[test]
    fn closest_follows_the_pixel_count() {
        // An eye of 2016 × 2240 is 4.5 megapixels: the closest one is 2700 × 1800.
        assert_eq!(closest(2016, 2240, 5), 3);
        // Each sensor picks itself.
        for (i, (w, h)) in SIZES.iter().enumerate() {
            assert_eq!(closest(*w, *h, 5), i + 1);
        }
        // Outside the list: the corresponding end.
        assert_eq!(closest(800, 600, 5), 1);
        assert_eq!(closest(6000, 6000, 5), 5);
        // The cap in the configuration rules.
        assert_eq!(closest(6000, 6000, 3), 3);
        assert_eq!(closest(6000, 6000, 0), 1);
        assert_eq!(closest(0, 0, 5), 1);
    }
}
