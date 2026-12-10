//! Nominal exposure values in one-third stops.
//!
//! The camera computes with exact powers of two; real cameras record the
//! nominal value (1/320 and not 1/322.5). These tables are the same ones the
//! prop's display uses (`VRCamNominal.cginc`).

/// Exposure times in seconds.
pub const SHUTTER: &[f64] = &[
    30.0,
    25.0,
    20.0,
    15.0,
    13.0,
    10.0,
    8.0,
    6.0,
    5.0,
    4.0,
    3.2,
    2.5,
    2.0,
    1.6,
    1.3,
    1.0,
    0.8,
    0.6,
    0.5,
    0.4,
    0.3,
    1.0 / 4.0,
    1.0 / 5.0,
    1.0 / 6.0,
    1.0 / 8.0,
    1.0 / 10.0,
    1.0 / 13.0,
    1.0 / 15.0,
    1.0 / 20.0,
    1.0 / 25.0,
    1.0 / 30.0,
    1.0 / 40.0,
    1.0 / 50.0,
    1.0 / 60.0,
    1.0 / 80.0,
    1.0 / 100.0,
    1.0 / 125.0,
    1.0 / 160.0,
    1.0 / 200.0,
    1.0 / 250.0,
    1.0 / 320.0,
    1.0 / 400.0,
    1.0 / 500.0,
    1.0 / 640.0,
    1.0 / 800.0,
    1.0 / 1000.0,
    1.0 / 1250.0,
    1.0 / 1600.0,
    1.0 / 2000.0,
    1.0 / 2500.0,
    1.0 / 3200.0,
    1.0 / 4000.0,
    1.0 / 5000.0,
    1.0 / 6400.0,
    1.0 / 8000.0,
];

pub const F_NUMBER: &[f64] = &[
    1.0, 1.1, 1.2, 1.4, 1.6, 1.8, 2.0, 2.2, 2.5, 2.8, 3.2, 3.5, 4.0, 4.5, 5.0, 5.6, 6.3, 7.1, 8.0, 9.0, 10.0, 11.0,
    13.0, 14.0, 16.0, 18.0, 20.0, 22.0, 25.0, 29.0, 32.0,
];

pub const ISO: &[f64] = &[
    50.0, 64.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 320.0, 400.0, 500.0, 640.0, 800.0, 1000.0, 1250.0, 1600.0,
    2000.0, 2500.0, 3200.0, 4000.0, 5000.0, 6400.0, 8000.0, 10000.0, 12800.0, 16000.0, 20000.0, 25600.0, 32000.0,
    40000.0, 51200.0, 64000.0, 80000.0, 102400.0,
];

/// Returns the closest nominal value if it is within one sixth of a stop;
/// otherwise, leaves the value as it came.
pub fn snap(value: f64, table: &[f64]) -> f64 {
    if !value.is_finite() || value <= 0.0 {
        return value;
    }
    let mut best = value;
    let mut best_d = f64::MAX;
    for &t in table {
        let d = (value / t).log2().abs();
        if d < best_d {
            best_d = d;
            best = t;
        }
    }
    // One third of a stop of exposure is log2 = 1/3 for time and ISO and 1/6
    // for the f-number; one sixth covers both cases without jumping a value.
    if best_d <= 1.0 / 6.0 { best } else { value }
}

/// Display text of the exposure time: `1/250`, `2.5"`.
pub fn shutter_label(seconds: f64) -> String {
    let s = snap(seconds, SHUTTER);
    if s < 0.26 {
        format!("1/{:.0}", 1.0 / s)
    } else if (s - s.round()).abs() < 1e-9 {
        format!("{:.0}\"", s)
    } else {
        format!("{:.1}\"", s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_exact_powers_of_two_to_nominal() {
        // 2^(-25/3) s is the exact value the camera uses for "1/320".
        let exact = 2f64.powf(-25.0 / 3.0);
        assert_eq!(snap(exact, SHUTTER), 1.0 / 320.0);
        assert_eq!(snap(2f64.powf(1.5), F_NUMBER), 2.8);
        assert_eq!(snap(100.0 * 2f64.powf(7.0 / 3.0), ISO), 500.0);
        assert_eq!(snap(1.0 / 20000.0, SHUTTER), 1.0 / 20000.0);
    }

    /// Table `name[...] = { ... }` of the file the prop's display uses.
    fn shader_table(text: &str, name: &str) -> Vec<f64> {
        let start = text.find(name).unwrap_or_else(|| panic!("falta {name}"));
        let open = start + text[start..].find('{').unwrap();
        let close = open + text[open..].find('}').unwrap();
        text[open + 1..close].split(',').map(|v| v.trim().parse::<f64>().unwrap()).collect()
    }

    #[test]
    fn shader_tables_match() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../Assets/VRCam/Shaders/VRCamNominal.cginc");
        let text = std::fs::read_to_string(path).expect("VRCamNominal.cginc");
        // Times shorter than 0.3 s go as a negative denominator.
        let shutter: Vec<f64> =
            shader_table(&text, "VRCAM_SHUTTER_NOMINAL").iter().map(|&v| if v < 0.0 { -1.0 / v } else { v }).collect();
        for (name, shader, table) in [
            ("shutter", &shutter, SHUTTER),
            ("f-number", &shader_table(&text, "VRCAM_FNUMBER_NOMINAL"), F_NUMBER),
            ("ISO", &shader_table(&text, "VRCAM_ISO_NOMINAL"), ISO),
        ] {
            assert_eq!(shader.len(), table.len(), "length of the {name} table");
            for (i, (a, b)) in shader.iter().zip(table).enumerate() {
                assert!((a / b - 1.0).abs() < 1e-6, "{name}, index {i}: {a} in the shader, {b} in the app");
            }
        }
    }

    #[test]
    fn labels() {
        assert_eq!(shutter_label(1.0 / 250.0), "1/250");
        assert_eq!(shutter_label(2.5), "2.5\"");
        assert_eq!(shutter_label(30.0), "30\"");
    }
}
