//! HDR pictures: JPEG XLs and PNGs encoded with PQ or HLG (or, for JPEG
//! XL, linear light above SDR white), decoded to Skaera's HDR form (linear
//! BT.2020, 1.0 = SDR reference white, in 16-bit float; see [`crate::hdr`]),
//! with 8-bit sRGB frames tone mapped from them beside. What's here is what
//! both share, and PNG; JPEG XL's own part is in [`crate::jpeg_xl`].
//!
//! Only these two formats so far. Gain-mapped photos (a JPEG XL's `jhgm`
//! box, Ultra HDR JPEGs, AVIF and HEIC gain maps) show their SDR base
//! picture: applying a gain map needs its own parser (`jxl-gainmap` for JPEG
//! XL) and is left for later (`docs/hdr.md`).

use crate::{
    DecodeError, DecodeTarget, DecodedImage, HdrFrame, HdrFrames, ImageColorSpace, ImageInfo,
    hdr::{self, Primaries},
    resize,
};
use half::f16;
use image::{Delay, Frame, RgbaImage};
use smallvec::SmallVec;
use std::io::Cursor;

/// The brightest an HDR picture's samples are kept at, over reference
/// white: PQ's full 10 000 cd/m². (The sandbox protocol refuses a peak
/// above 64.)
const MAX_RELATIVE: f32 = hdr::PQ_PEAK / hdr::REFERENCE_WHITE;

/// How an HDR picture's samples are encoded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HdrSource {
    pub space: ImageColorSpace,
    pub primaries: Primaries,
    /// For linear light: the cd/m² a sample of 1.0 stands for.
    pub linear_nits: f32,
}

impl HdrSource {
    /// Turns encoded samples (RGBA, straight alpha) into linear BT.2020
    /// with 1.0 at reference white, in place, and returns the brightest
    /// channel value (at least 1).
    pub(crate) fn linearize(&self, pixels: &mut [f32]) -> f32 {
        let to_bt2020 = hdr::conversion(self.primaries, Primaries::BT2020);
        let identity = self.primaries == Primaries::BT2020;
        let mut peak = 1.0_f32;
        for pixel in pixels.chunks_exact_mut(4) {
            let encoded = [pixel[0], pixel[1], pixel[2]];
            let nits = match self.space {
                ImageColorSpace::Pq => encoded.map(hdr::pq_eotf),
                ImageColorSpace::Hlg => hdr::hlg_eotf(encoded, hdr::HLG_NOMINAL_PEAK),
                _ => encoded.map(|v| v.max(0.0) * self.linear_nits),
            };
            let relative = nits.map(|v| v / hdr::REFERENCE_WHITE);
            let bt2020 = if identity {
                relative
            } else {
                hdr::apply(&to_bt2020, relative)
            };
            for (out, value) in pixel.iter_mut().zip(bt2020) {
                // Out-of-gamut leftovers (a little below 0) are dropped,
                // and nothing goes past PQ's 10 000 cd/m² (a linear
                // picture's float samples could), which no display shows.
                *out = if value.is_finite() {
                    value.clamp(0.0, MAX_RELATIVE)
                } else {
                    0.0
                };
                peak = peak.max(*out);
            }
            pixel[3] = pixel[3].clamp(0.0, 1.0);
        }
        peak
    }
}

/// An HDR frame, decoded at full size and linearized: scaled to the target,
/// then made into an HDR frame and its tone-mapped SDR frame.
pub(crate) fn finish_frame(
    linear: &[f32],
    (width, height): (u32, u32),
    (out_width, out_height): (u32, u32),
    peak: f32,
    delay: Delay,
) -> (Frame, HdrFrame) {
    let scaled = resize::resize_rgba_f32(linear, width, height, out_width, out_height);
    let to_bt709 = hdr::bt2020_to_bt709();
    let mut sdr = RgbaImage::new(out_width, out_height);
    let mut half = Vec::with_capacity(scaled.len());
    for (pixel, out) in scaled.chunks_exact(4).zip(sdr.chunks_exact_mut(4)) {
        let rgb = [pixel[0].max(0.0), pixel[1].max(0.0), pixel[2].max(0.0)];
        let alpha = pixel[3].clamp(0.0, 1.0);
        half.extend(
            [rgb[0], rgb[1], rgb[2], alpha].map(|v| f16::from_f32(v.min(f16::MAX.to_f32()))),
        );
        let [r, g, b] = hdr::hdr_to_sdr(rgb, peak, &to_bt709);
        // BGRA, as the renderer takes.
        out.copy_from_slice(&[b, g, r, alpha].map(|v| (v * 255.0).round() as u8));
    }
    (
        Frame::from_parts(sdr, 0, 0, delay),
        HdrFrame {
            width: out_width,
            height: out_height,
            pixels: half,
        },
    )
}

/// A PNG's `cICP` chunk, if it has one before its pixels: colour
/// primaries, transfer characteristics, matrix and full-range flag
/// (ITU-T H.273). Read by walking the chunks rather than decoding, as every
/// PNG is checked.
pub(crate) fn png_cicp(bytes: &[u8]) -> Option<[u8; 4]> {
    let mut at = 8;
    while at + 12 <= bytes.len() {
        let len = u32::from_be_bytes(bytes[at..at + 4].try_into().ok()?) as usize;
        let kind = &bytes[at + 4..at + 8];
        if kind == b"IDAT" {
            return None;
        }
        if kind == b"cICP" && len == 4 && at + 12 <= bytes.len() {
            return bytes[at + 8..at + 12].try_into().ok();
        }
        at = at.checked_add(12)?.checked_add(len)?;
    }
    None
}

/// The HDR encoding a PNG's `cICP` describes, if it's HDR: PQ (16) or HLG
/// (18), with BT.709 (1), BT.2020 (9) or Display P3 (12) primaries, as RGB
/// (matrix 0). Anything else is left to the SDR decoder.
pub(crate) fn png_hdr_source(cicp: [u8; 4]) -> Option<HdrSource> {
    let [primaries, transfer, matrix, _full_range] = cicp;
    let space = match transfer {
        16 => ImageColorSpace::Pq,
        18 => ImageColorSpace::Hlg,
        _ => return None,
    };
    let primaries = match primaries {
        1 => Primaries::BT709,
        9 => Primaries::BT2020,
        12 => Primaries::DISPLAY_P3,
        _ => return None,
    };
    (matrix == 0).then_some(HdrSource {
        space,
        primaries,
        linear_nits: 0.0,
    })
}

fn png_error(error: png::DecodingError) -> DecodeError {
    DecodeError::Invalid(format!("PNG: {error}"))
}

/// An HDR PNG (8 or 16 bits a channel, any colour type), its first frame.
pub(crate) fn decode_png_hdr(
    bytes: &[u8],
    source: HdrSource,
    full_range: bool,
    target: DecodeTarget,
) -> Result<DecodedImage, DecodeError> {
    let mut decoder = png::Decoder::new_with_limits(
        Cursor::new(bytes),
        png::Limits {
            bytes: crate::memory_limit(),
        },
    );
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().map_err(png_error)?;
    let len = reader
        .output_buffer_size()
        .ok_or_else(|| DecodeError::Invalid("PNG: too big".into()))?;
    if len > crate::memory_limit() {
        return Err(DecodeError::Invalid("PNG: too big".into()));
    }
    let mut buffer = vec![0; len];
    let output = reader.next_frame(&mut buffer).map_err(png_error)?;
    let (width, height) = (output.width, output.height);
    let channels = output.color_type.samples();
    let sixteen = output.bit_depth == png::BitDepth::Sixteen;
    let max = if sixteen { 65535.0 } else { 255.0 };
    // Narrow range (H.273): black at 16 and white at 235, scaled to the
    // bit depth.
    let (offset, range) = if full_range {
        (0.0, max)
    } else {
        let scale = if sixteen { 256.0 } else { 1.0 };
        (16.0 * scale, 219.0 * scale)
    };
    let mut pixels = Vec::with_capacity(crate::within_memory_limit(
        width as usize,
        height as usize,
        16,
    )?);
    for row in buffer.chunks_exact(output.line_size).take(height as usize) {
        let sample = |i: usize| -> f32 {
            if sixteen {
                f32::from(u16::from_be_bytes([row[i * 2], row[i * 2 + 1]]))
            } else {
                f32::from(row[i])
            }
        };
        for x in 0..width as usize {
            let base = x * channels;
            let colour = |i: usize| ((sample(base + i) - offset) / range).clamp(0.0, 1.0);
            let alpha = |i: usize| sample(base + i) / max;
            let rgba = match channels {
                1 => [colour(0), colour(0), colour(0), 1.0],
                2 => [colour(0), colour(0), colour(0), alpha(1)],
                3 => [colour(0), colour(1), colour(2), 1.0],
                _ => [colour(0), colour(1), colour(2), alpha(3)],
            };
            pixels.extend(rgba);
        }
    }
    drop(buffer);
    let orientation = reader.info().exif_metadata.as_deref()
        .and_then(image::metadata::Orientation::from_exif_chunk)
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let rgba = image::Rgba32FImage::from_raw(width, height, pixels)
        .ok_or_else(|| DecodeError::Invalid("PNG: incomplete frame".into()))?;
    let mut upright = image::DynamicImage::ImageRgba32F(rgba);
    upright.apply_orientation(orientation);
    let rgba = upright.into_rgba32f();
    let (width, height) = rgba.dimensions();
    let mut pixels = rgba.into_raw();
    let peak = source.linearize(&mut pixels);
    let info = ImageInfo {
        width,
        height,
        vector: false,
    };
    let (frame, hdr_frame) = finish_frame(
        &pixels,
        (width, height),
        target.size_for(&info),
        peak,
        Delay::from_numer_denom_ms(0, 1),
    );
    Ok(DecodedImage {
        frames: SmallVec::from_elem(frame, 1),
        info,
        color_space: source.space,
        hdr: Some(HdrFrames {
            frames: SmallVec::from_elem(hdr_frame, 1),
            peak,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_chunks_are_walked_to_find_cicp() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let chunk = |png: &mut Vec<u8>, kind: &[u8], data: &[u8]| {
            png.extend((data.len() as u32).to_be_bytes());
            png.extend(kind);
            png.extend(data);
            png.extend([0; 4]);
        };
        chunk(&mut png, b"IHDR", &[0; 13]);
        chunk(&mut png, b"cICP", &[9, 16, 0, 1]);
        chunk(&mut png, b"IDAT", &[0; 3]);
        assert_eq!(png_cicp(&png), Some([9, 16, 0, 1]));
        // After the pixels it doesn't count, and a cut-short file is fine.
        let mut late = png[..8 + 25].to_vec();
        chunk(&mut late, b"IDAT", &[0; 3]);
        chunk(&mut late, b"cICP", &[9, 16, 0, 1]);
        assert_eq!(png_cicp(&late), None);
        assert_eq!(png_cicp(&png[..20]), None);
    }

    #[test]
    fn only_pq_and_hlg_with_known_primaries_are_hdr() {
        assert_eq!(
            png_hdr_source([9, 16, 0, 1]).unwrap().space,
            ImageColorSpace::Pq
        );
        assert_eq!(
            png_hdr_source([1, 18, 0, 1]).unwrap().space,
            ImageColorSpace::Hlg
        );
        // sRGB, BT.709 and linear transfer, unknown primaries, YCbCr.
        for cicp in [
            [1, 13, 0, 1],
            [1, 1, 0, 1],
            [9, 8, 0, 1],
            [22, 16, 0, 1],
            [9, 16, 9, 1],
        ] {
            assert!(png_hdr_source(cicp).is_none(), "{cicp:?}");
        }
    }

    #[test]
    fn pq_samples_become_relative_bt2020() {
        let source = png_hdr_source([9, 16, 0, 1]).unwrap();
        let white = hdr::pq_inverse_eotf(hdr::REFERENCE_WHITE);
        let bright = hdr::pq_inverse_eotf(1000.0);
        let mut pixels = vec![white, white, white, 1.0, bright, 0.0, 0.0, 0.5];
        let peak = source.linearize(&mut pixels);
        assert!((pixels[0] - 1.0).abs() < 1e-3, "{pixels:?}");
        assert!((pixels[4] - 1000.0 / 203.0).abs() < 1e-2, "{pixels:?}");
        assert_eq!(pixels[7], 0.5);
        assert!((peak - 1000.0 / 203.0).abs() < 1e-2);
        // BT.709 primaries are converted: pure sRGB red has some green.
        let source = png_hdr_source([1, 16, 0, 1]).unwrap();
        let mut red = vec![white, 0.0, 0.0, 1.0];
        source.linearize(&mut red);
        assert!(red[1] > 0.05 && red[0] < 1.0, "{red:?}");
    }
}
