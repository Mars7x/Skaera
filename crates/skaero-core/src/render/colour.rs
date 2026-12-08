//! The Rust mirror of the shaders' HDR output (`blade/shaders.wgsl`, the
//! "output" sections), for testing what the GPU does. In HDR the scene is
//! drawn and blended in sRGB-encoded values exactly as in SDR, into a
//! 16-bit target; HDR pictures reach it encoded through the same curve,
//! extended past 1.0 and below 0 (`encode_extended`); and `fs_output`
//! decodes each pixel, converts it to BT.2020 and scales it to reference
//! white. Keep the two in step. (Tone mapping's mirror is
//! `skaero_decode::hdr::tone_map`, tested there.)

use skaero_decode::hdr::{Matrix, apply};

/// The curve an SDR frame is shown with (Mutter reads sRGB as gamma 2.2).
const SDR_GAMMA: f32 = 2.2;

/// `encode_extended` in the shaders: the curve, mirrored below 0 and
/// unbounded above 1.
pub(crate) fn encode_extended(linear: [f32; 3]) -> [f32; 3] {
    linear.map(|v| v.abs().powf(1.0 / SDR_GAMMA).copysign(v))
}

/// `decode_extended` in the shaders.
pub(crate) fn decode_extended(encoded: [f32; 3]) -> [f32; 3] {
    encoded.map(|v| v.abs().powf(SDR_GAMMA).copysign(v))
}

/// `fs_output` in the shaders: one pixel of the encoded scene (`rgba`,
/// premultiplied in a transparent window) into the frame.
pub(crate) fn output(
    rgba: [f32; 4],
    premultiplied: bool,
    white: f32,
    to_bt2020: &Matrix,
) -> [f32; 4] {
    let a = rgba[3];
    let mut straight = [rgba[0], rgba[1], rgba[2]];
    if premultiplied {
        straight = if a > 0.0 {
            straight.map(|v| v / a)
        } else {
            [0.0; 3]
        };
    }
    let linear = apply(to_bt2020, decode_extended(straight)).map(|v| v * white);
    let scale = if premultiplied { a } else { 1.0 };
    [linear[0] * scale, linear[1] * scale, linear[2] * scale, a]
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaero_decode::hdr::{bt709_to_bt2020, bt2020_to_bt709};

    /// An SDR frame's pixel as the compositor shows it, in linear BT.709.
    fn shown_in_sdr(encoded: [f32; 3]) -> [f32; 3] {
        encoded.map(|v| v.powf(SDR_GAMMA))
    }

    #[test]
    fn the_interface_comes_out_as_an_sdr_frame_shows_it() {
        // Any blended interface colour (blended as in SDR, so the very
        // value an SDR frame holds) comes out as the light an SDR frame
        // shows, at reference white's scale, at any alpha.
        let to_bt2020 = bt709_to_bt2020();
        let to_bt709 = bt2020_to_bt709();
        let white = 0.247;
        for encoded in [[1.0, 1.0, 1.0], [0.5, 0.2, 0.9], [0.0; 3], [0.03, 0.6, 0.0]] {
            for alpha in [1.0, 0.5, 0.1] {
                let p = encoded.map(|v| v * alpha);
                let [r, g, b, a] = output([p[0], p[1], p[2], alpha], true, white, &to_bt2020);
                assert_eq!(a, alpha);
                let back = apply(&to_bt709, [r, g, b].map(|v| v / (white * alpha)));
                for (got, want) in back.iter().zip(shown_in_sdr(encoded)) {
                    assert!((got - want).abs() < 1e-4, "{encoded:?} at {alpha}");
                }
            }
        }
        // Reference white is exactly `white`.
        let [r, g, b, _] = output([1.0, 1.0, 1.0, 1.0], false, white, &to_bt2020);
        for v in [r, g, b] {
            assert!((v - white).abs() < 1e-5);
        }
    }

    #[test]
    fn hdr_pictures_survive_the_encoding_past_white_and_outside_srgb() {
        // A highlight 4 times reference white, and BT.2020's pure green
        // (negative red and blue in BT.709), come back exactly.
        let to_bt709 = bt2020_to_bt709();
        let to_bt2020 = bt709_to_bt2020();
        for bt2020 in [[4.0, 4.0, 4.0], [0.0, 1.0, 0.0], [2.5, 0.1, 0.0]] {
            let e = encode_extended(apply(&to_bt709, bt2020));
            let [r, g, b, _] = output([e[0], e[1], e[2], 1.0], false, 1.0, &to_bt2020);
            for (got, want) in [r, g, b].iter().zip(bt2020) {
                assert!((got - want).abs() < 1e-4, "{bt2020:?}: {got}");
            }
        }
        assert!(encode_extended([4.0; 3])[0] > 1.0);
        assert!(encode_extended([-0.1, 0.0, 0.0])[0] < 0.0);
    }

    #[test]
    fn a_clear_pixel_stays_clear() {
        let out = output([0.0; 4], true, 0.25, &bt709_to_bt2020());
        assert_eq!(out, [0.0; 4]);
    }
}
