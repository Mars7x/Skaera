//! The colour maths HDR pictures and HDR output share: the PQ and HLG
//! transfer functions (BT.2100), the sRGB curve, conversions between
//! primaries, and the tone mapping that fits a picture's highlights into
//! what a display can show.
//!
//! Skaera's HDR pictures are kept in one form whatever they were encoded
//! in: **linear light with BT.2020 primaries, where 1.0 is SDR reference
//! white** (203 cd/m², as BT.2408 and the Wayland colour-management protocol
//! put it). A picture's highlights go above 1.0, up to its peak. The
//! renderer's shaders (`render/blade/shaders.wgsl` in `skaera-core`) mirror
//! [`tone_map`] and the sRGB curve; keep the two in step.

/// SDR reference white, in cd/m²: what 1.0 means in Skaera's HDR pictures
/// and frames (BT.2408; also the protocol's default for PQ and HLG).
pub const REFERENCE_WHITE: f32 = 203.0;

/// The peak an HLG signal is shown at, in cd/m²: HLG is relative to the
/// display, and BT.2100 and the protocol take 1000 cd/m² as the nominal
/// display its absolute values assume.
pub const HLG_NOMINAL_PEAK: f32 = 1000.0;

// SMPTE ST 2084 (PQ) constants.
const PQ_M1: f32 = 2610.0 / 16384.0;
const PQ_M2: f32 = 2523.0 / 4096.0 * 128.0;
const PQ_C1: f32 = 3424.0 / 4096.0;
const PQ_C2: f32 = 2413.0 / 4096.0 * 32.0;
const PQ_C3: f32 = 2392.0 / 4096.0 * 32.0;
/// PQ's full scale, in cd/m².
pub const PQ_PEAK: f32 = 10000.0;

/// PQ's EOTF: a signal from 0 to 1 to light in cd/m² (0 to 10000).
pub fn pq_eotf(signal: f32) -> f32 {
    let e = signal.clamp(0.0, 1.0).powf(1.0 / PQ_M2);
    let y = ((e - PQ_C1).max(0.0) / (PQ_C2 - PQ_C3 * e)).powf(1.0 / PQ_M1);
    y * PQ_PEAK
}

/// PQ's inverse EOTF: light in cd/m² to a signal from 0 to 1.
pub fn pq_inverse_eotf(nits: f32) -> f32 {
    let y = (nits / PQ_PEAK).clamp(0.0, 1.0).powf(PQ_M1);
    ((PQ_C1 + PQ_C2 * y) / (1.0 + PQ_C3 * y)).powf(PQ_M2)
}

// BT.2100 HLG constants.
const HLG_A: f32 = 0.178_832_77;
const HLG_B: f32 = 1.0 - 4.0 * HLG_A;
const HLG_C: f32 = 0.559_910_7; // 0.5 - a ln(4a)

/// HLG's OETF: scene light from 0 to 1 to a signal from 0 to 1.
pub fn hlg_oetf(scene: f32) -> f32 {
    let e = scene.max(0.0);
    if e <= 1.0 / 12.0 {
        (3.0 * e).sqrt()
    } else {
        HLG_A * (12.0 * e - HLG_B).ln() + HLG_C
    }
}

/// HLG's inverse OETF: a signal from 0 to 1 to scene light from 0 to 1.
pub fn hlg_inverse_oetf(signal: f32) -> f32 {
    let e = signal.clamp(0.0, 1.0);
    if e <= 0.5 {
        e * e / 3.0
    } else {
        (((e - HLG_C) / HLG_A).exp() + HLG_B) / 12.0
    }
}

/// HLG's EOTF for a whole pixel: BT.2020 signals to display light in
/// cd/m² on a display of `peak` cd/m² (the inverse OETF, then the OOTF,
/// whose system gamma depends on the peak: 1.2 at 1000 cd/m²).
pub fn hlg_eotf(signal: [f32; 3], peak: f32) -> [f32; 3] {
    let scene = signal.map(hlg_inverse_oetf);
    let gamma = 1.2 + 0.42 * (peak / 1000.0).log10();
    // BT.2100's luminance of BT.2020 primaries.
    let y = 0.2627 * scene[0] + 0.6780 * scene[1] + 0.0593 * scene[2];
    let gain = peak * y.max(0.0).powf(gamma - 1.0);
    scene.map(|c| c * gain)
}

/// The sRGB curve, encoded to linear (IEC 61966-2-1), mirrored past 1 and
/// below 0 so extended values survive.
pub fn srgb_to_linear(v: f32) -> f32 {
    let a = v.abs();
    let l = if a <= 0.040_45 {
        a / 12.92
    } else {
        ((a + 0.055) / 1.055).powf(2.4)
    };
    l.copysign(v)
}

/// The sRGB curve, linear to encoded, mirrored as [`srgb_to_linear`] is.
pub fn linear_to_srgb(v: f32) -> f32 {
    let a = v.abs();
    let e = if a <= 0.003_130_8 {
        a * 12.92
    } else {
        1.055 * a.powf(1.0 / 2.4) - 0.055
    };
    e.copysign(v)
}

/// A 3 × 3 matrix taking linear RGB in one set of primaries to another,
/// row by row.
pub type Matrix = [[f32; 3]; 3];

/// Applies `m` to a linear RGB colour.
pub fn apply(m: &Matrix, c: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|row| m[row][0] * c[0] + m[row][1] * c[1] + m[row][2] * c[2])
}

/// A set of primaries and white point, as CIE 1931 xy chromaticities.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Primaries {
    /// Red, green and blue.
    pub rgb: [(f32, f32); 3],
    /// The white point.
    pub white: (f32, f32),
}

/// D65, the white point of sRGB, Display P3 and BT.2020.
pub const D65: (f32, f32) = (0.3127, 0.3290);

impl Primaries {
    /// sRGB and BT.709.
    pub const BT709: Self = Self {
        rgb: [(0.64, 0.33), (0.30, 0.60), (0.15, 0.06)],
        white: D65,
    };
    /// BT.2020 and BT.2100.
    pub const BT2020: Self = Self {
        rgb: [(0.708, 0.292), (0.170, 0.797), (0.131, 0.046)],
        white: D65,
    };
    /// Display P3 (DCI-P3 primaries, D65 white).
    pub const DISPLAY_P3: Self = Self {
        rgb: [(0.680, 0.320), (0.265, 0.690), (0.150, 0.060)],
        white: D65,
    };

    /// The matrix from linear RGB in these primaries to CIE XYZ.
    fn to_xyz(self) -> [[f64; 3]; 3] {
        let xyz = |(x, y): (f32, f32)| {
            let (x, y) = (f64::from(x), f64::from(y));
            [x / y, 1.0, (1.0 - x - y) / y]
        };
        let [r, g, b] = self.rgb.map(xyz);
        let columns = [[r[0], g[0], b[0]], [r[1], g[1], b[1]], [r[2], g[2], b[2]]];
        let white = xyz(self.white);
        let s = mul_vec(&invert(&columns), white);
        let mut m = columns;
        for row in &mut m {
            for (value, scale) in row.iter_mut().zip(s) {
                *value *= scale;
            }
        }
        m
    }
}

/// The matrix from linear RGB in `from`'s primaries to `to`'s, adapting
/// the white point with the Bradford transform when they differ.
pub fn conversion(from: Primaries, to: Primaries) -> Matrix {
    let mut m = mul(&invert(&to.to_xyz()), &from.to_xyz());
    if from.white != to.white {
        let adapt = bradford(from.white, to.white);
        m = mul(&invert(&to.to_xyz()), &mul(&adapt, &from.to_xyz()));
    }
    m.map(|row| row.map(|v| v as f32))
}

/// BT.709 (sRGB) to BT.2020, the conversion every SDR colour takes on its
/// way into an HDR frame.
pub fn bt709_to_bt2020() -> Matrix {
    conversion(Primaries::BT709, Primaries::BT2020)
}

/// BT.2020 to BT.709 (sRGB), for HDR pictures shown in SDR.
pub fn bt2020_to_bt709() -> Matrix {
    conversion(Primaries::BT2020, Primaries::BT709)
}

fn bradford(from: (f32, f32), to: (f32, f32)) -> [[f64; 3]; 3] {
    const M: [[f64; 3]; 3] = [
        [0.8951, 0.2664, -0.1614],
        [-0.7502, 1.7135, 0.0367],
        [0.0389, -0.0685, 1.0296],
    ];
    let xyz = |(x, y): (f32, f32)| {
        let (x, y) = (f64::from(x), f64::from(y));
        [x / y, 1.0, (1.0 - x - y) / y]
    };
    let s = mul_vec(&M, xyz(from));
    let d = mul_vec(&M, xyz(to));
    let scale = [
        [d[0] / s[0], 0.0, 0.0],
        [0.0, d[1] / s[1], 0.0],
        [0.0, 0.0, d[2] / s[2]],
    ];
    mul(&invert(&M), &mul(&scale, &M))
}

fn mul(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, value) in row.iter_mut().enumerate() {
            *value = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

fn mul_vec(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [0, 1, 2].map(|i| m[i][0] * v[0] + m[i][1] * v[1] + m[i][2] * v[2])
}

fn invert(m: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let [[a, b, c], [d, e, f], [g, h, i]] = *m;
    let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
    [
        [
            (e * i - f * h) / det,
            (c * h - b * i) / det,
            (b * f - c * e) / det,
        ],
        [
            (f * g - d * i) / det,
            (a * i - c * g) / det,
            (c * d - a * f) / det,
        ],
        [
            (d * h - e * g) / det,
            (b * g - a * h) / det,
            (a * e - b * d) / det,
        ],
    ]
}

/// Where tone mapping's shoulder starts, as a share of the display's
/// headroom: light below it is left exactly as it is.
pub const TONE_MAP_KNEE: f32 = 0.6;

/// Fits one linear value (1.0 = reference white) from a picture whose
/// brightest value is `peak` onto a display that shows up to `headroom`
/// (its peak over reference white; 1 for SDR).
///
/// Values below the knee (`TONE_MAP_KNEE × headroom`) pass unchanged. Above
/// it, an extended-Reinhard shoulder, starting with slope 1 so there's no
/// kink, takes the picture's peak exactly to the headroom. A picture that
/// already fits is left alone. Mirrored by `tone_map` in the shaders.
pub fn tone_map_value(x: f32, peak: f32, headroom: f32) -> f32 {
    let headroom = headroom.max(1.0);
    if peak <= headroom {
        return x.min(headroom);
    }
    let knee = TONE_MAP_KNEE * headroom;
    if x <= knee {
        return x;
    }
    let span = headroom - knee;
    let u = ((x - knee) / span).min((peak - knee) / span);
    let white = (peak - knee) / span;
    let r = u * (1.0 + u / (white * white)) / (1.0 + u);
    knee + span * r
}

/// Tone maps a linear RGB colour by its brightest channel, keeping its hue
/// (see [`tone_map_value`]).
pub fn tone_map(c: [f32; 3], peak: f32, headroom: f32) -> [f32; 3] {
    let max = c[0].max(c[1]).max(c[2]);
    if max <= 0.0 {
        return c;
    }
    let scale = tone_map_value(max, peak, headroom) / max;
    c.map(|v| v * scale)
}

/// An HDR colour (linear BT.2020, 1.0 = reference white) for SDR: tone
/// mapped into SDR's range, converted to sRGB primaries, clipped to the
/// gamut and encoded with the sRGB curve, from 0 to 1.
pub fn hdr_to_sdr(c: [f32; 3], peak: f32, to_bt709: &Matrix) -> [f32; 3] {
    let mapped = tone_map(c, peak, 1.0);
    apply(to_bt709, mapped).map(|v| linear_to_srgb(v.clamp(0.0, 1.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32, tolerance: f32) -> bool {
        (a - b).abs() <= tolerance
    }

    #[test]
    fn pq_round_trips_and_hits_its_reference_points() {
        assert_eq!(pq_eotf(0.0), 0.0);
        assert!(close(pq_eotf(1.0), 10000.0, 0.5));
        // BT.2408: 203 cd/m² is PQ 58%, 1000 cd/m² is 75%.
        assert!(close(pq_inverse_eotf(203.0), 0.5807, 0.001));
        assert!(close(pq_inverse_eotf(1000.0), 0.7518, 0.001));
        for nits in [0.01_f32, 1.0, 80.0, 203.0, 600.0, 1000.0, 4000.0, 10000.0] {
            let back = pq_eotf(pq_inverse_eotf(nits));
            assert!(close(back, nits, nits * 1e-3 + 1e-3), "{nits} → {back}");
        }
    }

    #[test]
    fn hlg_round_trips_and_puts_reference_white_at_75_percent() {
        for e in [0.0_f32, 0.01, 1.0 / 12.0, 0.2, 0.5, 1.0] {
            assert!(close(hlg_inverse_oetf(hlg_oetf(e)), e, 1e-5), "{e}");
        }
        // The curve's two pieces meet at signal 0.5.
        assert!(close(hlg_oetf(1.0 / 12.0), 0.5, 1e-6));
        assert!(close(hlg_oetf(1.0), 1.0, 1e-5));
        // BT.2408: HLG 75% grey is reference white (203 cd/m²) on the
        // nominal 1000 cd/m² display.
        let [r, g, b] = hlg_eotf([0.75; 3], HLG_NOMINAL_PEAK);
        assert!(close(r, 203.0, 2.0) && r == g && g == b, "{r}");
        // Full signal is the display's peak.
        assert!(close(hlg_eotf([1.0; 3], 1000.0)[0], 1000.0, 0.5));
    }

    #[test]
    fn srgb_curve_round_trips_and_extends() {
        for v in [0.0_f32, 0.02, 0.04045, 0.2, 0.5, 1.0] {
            assert!(close(linear_to_srgb(srgb_to_linear(v)), v, 1e-5));
        }
        assert!(close(srgb_to_linear(0.5), 0.2140, 1e-4));
        // Mirrored past 1 and below 0, not clipped.
        assert!(srgb_to_linear(1.2) > 1.0);
        assert!(close(srgb_to_linear(-0.5), -0.2140, 1e-4));
    }

    #[test]
    fn primaries_conversions_match_bt2087() {
        // BT.2087's BT.709 to BT.2020 matrix.
        let m = bt709_to_bt2020();
        let expected = [
            [0.6274, 0.3293, 0.0433],
            [0.0691, 0.9195, 0.0114],
            [0.0164, 0.0880, 0.8956],
        ];
        for (row, want) in m.iter().zip(expected) {
            for (got, want) in row.iter().zip(want) {
                assert!(close(*got, want, 2e-4), "{m:?}");
            }
        }
        // White stays white both ways, and the two are inverses.
        let white = apply(&m, [1.0; 3]);
        assert!(white.iter().all(|v| close(*v, 1.0, 1e-5)), "{white:?}");
        let back = apply(&bt2020_to_bt709(), apply(&m, [0.2, 0.5, 0.9]));
        for (got, want) in back.iter().zip([0.2, 0.5, 0.9]) {
            assert!(close(*got, want, 1e-5));
        }
        // BT.2020's pure green is outside sRGB: negative red and blue.
        let green = apply(&bt2020_to_bt709(), [0.0, 1.0, 0.0]);
        assert!(green[0] < 0.0 && green[2] < 0.0 && green[1] > 1.0);
    }

    #[test]
    fn a_different_white_point_is_adapted() {
        // DCI-P3 (white 0.314, 0.351) white comes out as BT.2020 white.
        let dci = Primaries {
            rgb: Primaries::DISPLAY_P3.rgb,
            white: (0.314, 0.351),
        };
        let white = apply(&conversion(dci, Primaries::BT2020), [1.0; 3]);
        assert!(white.iter().all(|v| close(*v, 1.0, 1e-3)), "{white:?}");
    }

    #[test]
    fn tone_mapping_keeps_shadows_and_fits_the_peak() {
        // A picture that fits is untouched.
        assert_eq!(tone_map_value(3.0, 4.0, 4.0), 3.0);
        // Below the knee: untouched.
        assert_eq!(tone_map_value(0.5, 10.0, 1.0), 0.5);
        // The picture's peak lands on the display's.
        assert!(close(tone_map_value(10.0, 10.0, 1.0), 1.0, 1e-5));
        assert!(close(tone_map_value(49.0, 49.0, 4.0), 4.0, 1e-4));
        // Nothing goes past it, even above the picture's stated peak.
        assert!(tone_map_value(80.0, 10.0, 1.0) <= 1.0);
        // Monotonic and continuous across the knee.
        let mut last = 0.0;
        for i in 0..=1000 {
            let x = i as f32 * 0.01;
            let y = tone_map_value(x, 10.0, 1.0);
            assert!(y >= last - 1e-6, "{x}: {y} < {last}");
            last = y;
        }
        let knee = TONE_MAP_KNEE;
        assert!(close(
            tone_map_value(knee + 1e-4, 10.0, 1.0),
            knee + 1e-4,
            1e-4
        ));
        // Hue kept: channels keep their ratios.
        let [r, g, b] = tone_map([8.0, 4.0, 2.0], 10.0, 1.0);
        assert!(close(r / g, 2.0, 1e-4) && close(g / b, 2.0, 1e-4) && r <= 1.0);
    }

    #[test]
    fn hdr_reference_white_shows_as_bright_sdr_white() {
        let to_709 = bt2020_to_bt709();
        // An HDR picture's reference white in SDR: dimmed by the shoulder,
        // but still light.
        let [r, g, b] = hdr_to_sdr([1.0; 3], 4.9, &to_709);
        assert!(r > 0.8 && r < 1.0 && close(r, g, 1e-5) && close(g, b, 1e-5));
        // Its highlights stay below white, and black stays black.
        assert!(hdr_to_sdr([4.9; 3], 4.9, &to_709)[0] <= 1.0);
        assert_eq!(hdr_to_sdr([0.0; 3], 4.9, &to_709), [0.0; 3]);
    }
}
