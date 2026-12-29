//! Decoding each format at the size asked for: sizes, alpha, animation
//! frames and colour profiles.
//!
//! Most pictures are made here with encoders; the files in `fixtures/` are
//! what can't be: `still.jxl` (64 × 48, lossless, made with zune-jpegxl:
//! red rising to the right, green rising downwards, blue 64, the right half
//! at half alpha), `animated.jxl` (five numbered frames, from jxl-rs's test
//! data, BSD-3-Clause, The JPEG XL Project Authors), `animated.webp`
//! (16 × 12: red, green and blue frames of 100 ms, made with ImageMagick),
//! and two HDR JPEG XLs made with ffmpeg's libjxl, lossless, 64 × 16 in four
//! grey bands, BT.2020: `hdr_pq.jxl` (PQ: 0, 203, 1000 and 4000 cd/m²) and
//! `hdr_hlg.jxl` (HLG signal 0, 0.75, 1 and 0.5).

use image::{
    Delay, Frame, ImageEncoder, Rgba, RgbaImage,
    codecs::{gif::GifEncoder, jpeg::JpegEncoder, png::PngEncoder, webp::WebPEncoder},
};
use skaera_decode::{
    DecodeTarget, DecodedImage, ImageColorSpace, decode_first_frame, decode_image, hdr, probe_image,
};
use std::time::Duration;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{FIXTURES}/{name}")).unwrap()
}

fn fit(width: u32, height: u32) -> DecodeTarget {
    DecodeTarget::Fit {
        width,
        height,
        cover: false,
    }
}

fn cover(width: u32, height: u32) -> DecodeTarget {
    DecodeTarget::Fit {
        width,
        height,
        cover: true,
    }
}

/// A frame's pixel as RGBA (frames are BGRA).
fn rgba(decoded: &DecodedImage, frame: usize, x: u32, y: u32) -> [u8; 4] {
    let [b, g, r, a] = decoded.frames[frame].buffer().get_pixel(x, y).0;
    [r, g, b, a]
}

fn near(got: [u8; 4], want: [u8; 4], tolerance: u8) -> bool {
    got.iter()
        .zip(want)
        .all(|(g, w)| g.abs_diff(w) <= tolerance)
}

/// Left half `left`, right half `right`.
fn halves(width: u32, height: u32, left: [u8; 4], right: [u8; 4]) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, _| {
        Rgba(if x < width / 2 { left } else { right })
    })
}

fn png(pixels: &RgbaImage, icc: Option<Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = PngEncoder::new(&mut out);
    if let Some(icc) = icc {
        encoder.set_icc_profile(icc).unwrap();
    }
    let (width, height) = pixels.dimensions();
    encoder
        .write_image(pixels, width, height, image::ExtendedColorType::Rgba8)
        .unwrap();
    out
}

fn jpeg(pixels: &RgbaImage, icc: Option<Vec<u8>>) -> Vec<u8> {
    let rgb = image::DynamicImage::ImageRgba8(pixels.clone()).into_rgb8();
    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, 95);
    if let Some(icc) = icc {
        encoder.set_icc_profile(icc).unwrap();
    }
    let (width, height) = rgb.dimensions();
    encoder
        .write_image(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .unwrap();
    out
}

fn exif_orientation(orientation: u16) -> Vec<u8> {
    let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08".to_vec();
    exif.extend_from_slice(&1u16.to_be_bytes()); // One entry:
    exif.extend_from_slice(&0x0112u16.to_be_bytes()); // orientation,
    exif.extend_from_slice(&3u16.to_be_bytes()); // a short,
    exif.extend_from_slice(&1u32.to_be_bytes()); // one of them,
    exif.extend_from_slice(&orientation.to_be_bytes());
    exif.extend_from_slice(&[0, 0]);
    exif.extend_from_slice(&0u32.to_be_bytes()); // and no next IFD.
    exif
}

#[test]
fn png_orientation_agrees_with_the_probe_and_thumbnail() {
    let mut bytes = Vec::new();
    let mut encoder = PngEncoder::new(&mut bytes);
    encoder.set_exif_metadata(exif_orientation(6)[6..].to_vec()).unwrap();
    encoder.write_image(&halves(64, 32, RED, BLUE), 64, 32, image::ExtendedColorType::Rgba8).unwrap();
    let info = probe_image(&bytes).unwrap();
    assert_eq!((info.width, info.height), (32, 64));
    let decoded = decode_image(&bytes, DecodeTarget::ORIGINAL).unwrap();
    assert_eq!(decoded.size(), (32, 64));
    assert_eq!(rgba(&decoded, 0, 16, 4), RED);
    assert_eq!(rgba(&decoded, 0, 16, 60), BLUE);
    assert_eq!(decode_first_frame(&bytes, fit(16, 16)).unwrap().size(), (8, 16));
}

/// A JPEG with an EXIF orientation tag, put in after its start marker.
fn with_exif_orientation(jpeg: &[u8], orientation: u16) -> Vec<u8> {
    let exif = exif_orientation(orientation);
    let mut out = jpeg[..2].to_vec();
    out.extend_from_slice(&[0xff, 0xe1]);
    out.extend_from_slice(&(exif.len() as u16 + 2).to_be_bytes());
    out.extend_from_slice(&exif);
    out.extend_from_slice(&jpeg[2..]);
    out
}

fn display_p3() -> Vec<u8> {
    moxcms::ColorProfile::new_display_p3().encode().unwrap()
}

const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const CLEAR_GREEN: [u8; 4] = [0, 255, 0, 0];

#[test]
fn png_keeps_alpha_and_comes_out_bgra() {
    let bytes = png(&halves(40, 20, RED, CLEAR_GREEN), None);
    let decoded = decode_image(&bytes, DecodeTarget::ORIGINAL).unwrap();
    assert_eq!(decoded.size(), (40, 20));
    assert_eq!(decoded.frames.len(), 1);
    assert_eq!(decoded.color_space, ImageColorSpace::Srgb);
    assert_eq!(
        decoded.frames[0].buffer().get_pixel(5, 5).0,
        [0, 0, 255, 255]
    );
    assert_eq!(rgba(&decoded, 0, 35, 5)[3], 0);
}

#[test]
fn rasters_scale_down_to_fit_or_cover_and_never_up() {
    let bytes = png(&halves(40, 20, RED, BLUE), None);
    let size = |target| decode_image(&bytes, target).unwrap().size();
    assert_eq!(size(fit(10, 10)), (10, 5));
    assert_eq!(size(cover(10, 10)), (20, 10));
    assert_eq!(size(fit(400, 400)), (40, 20));
    assert_eq!(size(DecodeTarget::Scale(0.5)), (20, 10));
    assert_eq!(size(DecodeTarget::Scale(3.)), (40, 20));
    // Scaled, the halves keep their colours.
    let small = decode_image(&bytes, fit(10, 10)).unwrap();
    assert!(near(rgba(&small, 0, 1, 2), RED, 2));
    assert!(near(rgba(&small, 0, 8, 2), BLUE, 2));
    assert_eq!(probe_image(&bytes).unwrap().width, 40);
}

#[test]
fn a_colour_profile_is_converted_to_srgb() {
    // The same values read as Display P3 are more saturated than as sRGB,
    // so in sRGB the red goes up and the green and blue down. Grey stays.
    let colour = [200, 100, 50, 255];
    let grey = [128, 128, 128, 255];
    let pixels = halves(8, 8, colour, grey);
    for (name, bytes) in [
        ("png", png(&pixels, Some(display_p3()))),
        ("jpeg", jpeg(&pixels, Some(display_p3()))),
    ] {
        let tagged = decode_image(&bytes, DecodeTarget::ORIGINAL).unwrap();
        let [r, g, b, a] = rgba(&tagged, 0, 1, 1);
        assert!(
            r >= 205 && g <= 98 && b <= 45 && a == 255,
            "{name}: {r} {g} {b}"
        );
        assert!(near(rgba(&tagged, 0, 6, 1), grey, 3), "{name}");
    }
    // Untagged, the values are taken as sRGB.
    let plain = decode_image(&png(&pixels, None), DecodeTarget::ORIGINAL).unwrap();
    assert_eq!(rgba(&plain, 0, 1, 1), colour);
}

#[test]
fn jpeg_decodes_and_scales() {
    let bytes = jpeg(&halves(64, 32, RED, BLUE), None);
    let decoded = decode_image(&bytes, DecodeTarget::ORIGINAL).unwrap();
    assert_eq!(decoded.size(), (64, 32));
    assert!(near(rgba(&decoded, 0, 4, 16), RED, 12));
    assert!(near(rgba(&decoded, 0, 60, 16), BLUE, 12));
    assert_eq!(decode_image(&bytes, fit(16, 16)).unwrap().size(), (16, 8));
}

#[test]
fn jpeg_is_turned_upright_by_its_exif_orientation() {
    // Orientation 6: the picture is stored turned a quarter left, so it's
    // shown turned a quarter right, and the left (red) half ends up on top.
    let bytes = with_exif_orientation(&jpeg(&halves(64, 32, RED, BLUE), None), 6);
    let info = probe_image(&bytes).unwrap();
    assert_eq!((info.width, info.height), (32, 64));
    let decoded = decode_image(&bytes, DecodeTarget::ORIGINAL).unwrap();
    assert_eq!(decoded.size(), (32, 64));
    assert!(near(rgba(&decoded, 0, 16, 4), RED, 12));
    assert!(near(rgba(&decoded, 0, 16, 60), BLUE, 12));
    // Scaled: the box applies to the upright picture.
    assert_eq!(decode_image(&bytes, fit(16, 16)).unwrap().size(), (8, 16));
}

#[test]
fn webp_still_keeps_alpha() {
    let pixels = halves(20, 10, RED, CLEAR_GREEN);
    let mut bytes = Vec::new();
    WebPEncoder::new_lossless(&mut bytes)
        .write_image(&pixels, 20, 10, image::ExtendedColorType::Rgba8)
        .unwrap();
    let decoded = decode_image(&bytes, DecodeTarget::ORIGINAL).unwrap();
    assert_eq!(decoded.size(), (20, 10));
    assert_eq!(rgba(&decoded, 0, 2, 2), RED);
    assert_eq!(rgba(&decoded, 0, 18, 2)[3], 0);
}

#[test]
fn webp_animates() {
    let bytes = fixture("animated.webp");
    let decoded = decode_image(&bytes, DecodeTarget::ORIGINAL).unwrap();
    assert_eq!(decoded.size(), (16, 12));
    assert_eq!(decoded.frames.len(), 3);
    let colours = [RED, [0, 255, 0, 255], BLUE];
    for (index, colour) in colours.into_iter().enumerate() {
        assert!(
            near(rgba(&decoded, index, 8, 6), colour, 2),
            "frame {index}"
        );
        assert_eq!(
            Duration::from(decoded.frames[index].delay()),
            Duration::from_millis(100)
        );
    }
    // Every frame scaled.
    let small = decode_image(&bytes, fit(8, 8)).unwrap();
    assert!(
        small
            .frames
            .iter()
            .all(|frame| frame.buffer().dimensions() == (8, 6))
    );
}

#[test]
fn gif_animates_with_its_delays() {
    let colours = [RED, [0, 255, 0, 255], BLUE];
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        let frames = colours.iter().enumerate().map(|(index, colour)| {
            // The last frame asks for no delay, which is shown as 100 ms.
            let delay = if index == 2 { 0 } else { 50 };
            Frame::from_parts(
                RgbaImage::from_pixel(12, 8, Rgba(*colour)),
                0,
                0,
                Delay::from_numer_denom_ms(delay, 1),
            )
        });
        encoder.encode_frames(frames).unwrap();
    }
    let decoded = decode_image(&bytes, DecodeTarget::ORIGINAL).unwrap();
    assert_eq!(decoded.frames.len(), 3);
    assert_eq!(decoded.size(), (12, 8));
    for (index, colour) in colours.into_iter().enumerate() {
        assert!(
            near(rgba(&decoded, index, 3, 3), colour, 8),
            "frame {index}"
        );
    }
    let delays: Vec<Duration> = decoded
        .frames
        .iter()
        .map(|frame| frame.delay().into())
        .collect();
    assert_eq!(delays, [50, 50, 100].map(Duration::from_millis).to_vec());
}

#[test]
fn apng_animates() {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 10, 10);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_animated(2, 0).unwrap();
        encoder.set_frame_delay(1, 5).unwrap();
        let mut writer = encoder.write_header().unwrap();
        for colour in [RED, BLUE] {
            writer
                .write_image_data(&RgbaImage::from_pixel(10, 10, Rgba(colour)).into_raw())
                .unwrap();
        }
        writer.finish().unwrap();
    }
    let decoded = decode_image(&bytes, fit(5, 5)).unwrap();
    assert_eq!(decoded.frames.len(), 2);
    assert_eq!(decoded.size(), (5, 5));
    assert!(near(rgba(&decoded, 1, 2, 2), BLUE, 2));
    assert_eq!(
        Duration::from(decoded.frames[0].delay()),
        Duration::from_millis(200)
    );
}

#[test]
fn jxl_still_decodes_with_alpha_and_scales() {
    let bytes = fixture("still.jxl");
    let info = probe_image(&bytes).unwrap();
    assert_eq!((info.width, info.height, info.vector), (64, 48, false));
    let decoded = decode_image(&bytes, DecodeTarget::ORIGINAL).unwrap();
    assert_eq!(decoded.size(), (64, 48));
    assert_eq!(decoded.frames.len(), 1);
    // Lossless: the gradient's corners exactly, and half alpha on the right.
    assert_eq!(rgba(&decoded, 0, 0, 0), [0, 0, 64, 255]);
    assert_eq!(rgba(&decoded, 0, 63, 47), [255, 255, 64, 128]);
    let small = decode_image(&bytes, fit(16, 16)).unwrap();
    assert_eq!(small.size(), (16, 12));
}

#[test]
fn jxl_animates() {
    let bytes = fixture("animated.jxl");
    let decoded = decode_image(&bytes, DecodeTarget::ORIGINAL).unwrap();
    assert_eq!(decoded.frames.len(), 5);
    let size = decoded.size();
    assert!(
        decoded
            .frames
            .iter()
            .all(|frame| frame.buffer().dimensions() == size)
    );
    // Each frame shows a different number.
    for pair in decoded.frames.windows(2) {
        assert_ne!(pair[0].buffer().as_raw(), pair[1].buffer().as_raw());
    }
    let half = decode_image(&bytes, DecodeTarget::Scale(0.5)).unwrap();
    assert_eq!(half.frames.len(), 5);
    assert_eq!(half.size(), (size.0.div_ceil(2), size.1.div_ceil(2)));
}

const SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">
<rect width="10" height="10" fill="#ff0000"/>
<rect x="10" width="10" height="10" fill="#0000ff" fill-opacity="0.5"/>
</svg>"##;

#[test]
fn svg_is_drawn_at_the_size_asked_for() {
    let info = probe_image(SVG).unwrap();
    assert_eq!((info.width, info.height, info.vector), (20, 10, true));
    let size = |target| decode_image(SVG, target).unwrap().size();
    assert_eq!(size(DecodeTarget::ORIGINAL), (20, 10));
    assert_eq!(size(DecodeTarget::Scale(2.)), (40, 20));
    // Unlike a raster picture, it's drawn bigger when asked.
    assert_eq!(size(fit(100, 100)), (100, 50));
    assert_eq!(size(cover(100, 100)), (200, 100));
    let decoded = decode_image(SVG, fit(100, 100)).unwrap();
    assert_eq!(rgba(&decoded, 0, 10, 25), RED);
    // Straight alpha: half-transparent blue is still fully blue.
    let [r, g, b, a] = rgba(&decoded, 0, 90, 25);
    assert!(r == 0 && g == 0 && b >= 250 && a.abs_diff(128) <= 1);
}

#[test]
fn garbage_is_an_error() {
    assert!(decode_image(b"not a picture", DecodeTarget::ORIGINAL).is_err());
    assert!(probe_image(b"").is_err());
    // Cut short.
    let bytes = fixture("still.jxl");
    assert!(decode_image(&bytes[..bytes.len() / 2], DecodeTarget::ORIGINAL).is_err());
    let png = png(&halves(40, 20, RED, BLUE), None);
    assert!(decode_image(&png[..png.len() / 2], DecodeTarget::ORIGINAL).is_err());
}

#[test]
fn the_first_frame_alone_is_an_animation_s_first_frame() {
    let gif = {
        let mut out = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut out);
            for colour in [RED, BLUE] {
                let frame = Frame::from_parts(
                    RgbaImage::from_pixel(8, 6, Rgba(colour)),
                    0,
                    0,
                    Delay::from_numer_denom_ms(50, 1),
                );
                encoder.encode_frame(frame).unwrap();
            }
        }
        out
    };
    for (name, bytes) in [
        ("gif", gif),
        ("webp", fixture("animated.webp")),
        ("jxl", fixture("animated.jxl")),
    ] {
        let all = decode_image(&bytes, fit(8, 8)).unwrap();
        let first = decode_first_frame(&bytes, fit(8, 8)).unwrap();
        assert!(all.frames.len() > 1, "{name}");
        assert_eq!(first.frames.len(), 1, "{name}");
        assert_eq!(first.info, all.info, "{name}");
        assert_eq!(first.frames[0].buffer(), all.frames[0].buffer(), "{name}");
    }
}

/// An HDR frame's pixel, as linear RGBA floats.
fn hdr_rgba(decoded: &DecodedImage, x: u32, y: u32) -> [f32; 4] {
    let frame = &decoded.hdr.as_ref().expect("HDR frames").frames[0];
    let at = ((y * frame.width + x) * 4) as usize;
    [0, 1, 2, 3].map(|i| frame.pixels[at + i].to_f32())
}

fn close(got: f32, want: f32, tolerance: f32) -> bool {
    (got - want).abs() <= tolerance * want.abs().max(1.0)
}

#[test]
fn pq_jxl_decodes_to_linear_light_at_reference_white() {
    let decoded = decode_image(&fixture("hdr_pq.jxl"), DecodeTarget::ORIGINAL).unwrap();
    assert_eq!(decoded.color_space, ImageColorSpace::Pq);
    assert!(decoded.color_space.is_hdr());
    assert_eq!(decoded.size(), (64, 16));
    let hdr_frames = decoded.hdr.as_ref().unwrap();
    assert_eq!(hdr_frames.frames.len(), 1);
    // Bands: black, 203 cd/m² (1.0), 1000 (4.93) and 4000 (19.7).
    for (x, want) in [
        (8, 0.0),
        (24, 1.0),
        (40, 1000.0 / 203.0),
        (56, 4000.0 / 203.0),
    ] {
        let [r, g, b, a] = hdr_rgba(&decoded, x, 8);
        assert!(close(r, want, 0.01), "band at {x}: {r} for {want}");
        assert!(close(g, r, 1e-3) && close(b, r, 1e-3), "grey stays grey");
        assert_eq!(a, 1.0);
    }
    assert!(
        close(hdr_frames.peak, 4000.0 / 203.0, 0.01),
        "{}",
        hdr_frames.peak
    );
    // The SDR frames are tone mapped: black, a light reference white below
    // full white, and the highlights brighter still but never past white,
    // in order.
    let sdr: Vec<u8> = [8, 24, 40, 56].map(|x| rgba(&decoded, 0, x, 8)[0]).to_vec();
    assert_eq!(sdr[0], 0);
    assert!(
        sdr[1] > 150 && sdr[1] < sdr[2] && sdr[2] < sdr[3],
        "{sdr:?}"
    );
}

#[test]
fn hlg_jxl_puts_75_percent_at_reference_white() {
    let decoded = decode_image(&fixture("hdr_hlg.jxl"), DecodeTarget::ORIGINAL).unwrap();
    assert_eq!(decoded.color_space, ImageColorSpace::Hlg);
    // HLG 0.75 is reference white on the nominal 1000 cd/m² display, and
    // full signal its peak.
    assert!(close(hdr_rgba(&decoded, 24, 8)[0], 1.0, 0.02));
    assert!(close(hdr_rgba(&decoded, 40, 8)[0], 1000.0 / 203.0, 0.02));
    assert!(hdr_rgba(&decoded, 56, 8)[0] < 1.0);
    assert_eq!(hdr_rgba(&decoded, 8, 8)[0], 0.0);
}

#[test]
fn hdr_pictures_scale_down_in_both_forms() {
    let decoded = decode_image(&fixture("hdr_pq.jxl"), fit(16, 16)).unwrap();
    assert_eq!(decoded.size(), (16, 4));
    let frame = &decoded.hdr.as_ref().unwrap().frames[0];
    assert_eq!((frame.width, frame.height), (16, 4));
    assert_eq!(frame.pixels.len(), 16 * 4 * 4);
    // The 1000 cd/m² band is still that bright in the middle.
    assert!(close(hdr_rgba(&decoded, 10, 2)[0], 1000.0 / 203.0, 0.05));
}

/// A 16-bit RGB PNG with a `cICP` chunk.
fn png_with_cicp(cicp: [u8; 4], samples: &[[u16; 3]]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, samples.len() as u32, 1);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Sixteen);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_chunk(png::chunk::ChunkType(*b"cICP"), &cicp)
            .unwrap();
        let data: Vec<u8> = samples
            .iter()
            .flat_map(|pixel| pixel.iter().flat_map(|v| v.to_be_bytes()))
            .collect();
        writer.write_image_data(&data).unwrap();
    }
    out
}

#[test]
fn a_16_bit_png_with_cicp_pq_is_hdr() {
    let code = |nits: f32| (hdr::pq_inverse_eotf(nits) * 65535.0).round() as u16;
    let bytes = png_with_cicp(
        [9, 16, 0, 1],
        &[[code(203.0); 3], [code(1000.0); 3], [0, 0, 0]],
    );
    let decoded = decode_image(&bytes, DecodeTarget::ORIGINAL).unwrap();
    assert_eq!(decoded.color_space, ImageColorSpace::Pq);
    assert!(close(hdr_rgba(&decoded, 0, 0)[0], 1.0, 0.01));
    assert!(close(hdr_rgba(&decoded, 1, 0)[0], 1000.0 / 203.0, 0.01));
    assert_eq!(hdr_rgba(&decoded, 2, 0), [0.0, 0.0, 0.0, 1.0]);
    // HLG too, at BT.709 primaries.
    let bytes = png_with_cicp([1, 18, 0, 1], &[[49151; 3]]);
    let decoded = decode_image(&bytes, DecodeTarget::ORIGINAL).unwrap();
    assert_eq!(decoded.color_space, ImageColorSpace::Hlg);
    assert!(close(hdr_rgba(&decoded, 0, 0)[0], 1.0, 0.02));
    // A cICP saying sRGB leaves the PNG to the SDR decoder.
    let bytes = png_with_cicp([1, 13, 0, 1], &[[65535, 0, 0]]);
    let decoded = decode_image(&bytes, DecodeTarget::ORIGINAL).unwrap();
    assert_eq!(decoded.color_space, ImageColorSpace::Srgb);
    assert!(decoded.hdr.is_none());
    assert_eq!(rgba(&decoded, 0, 0, 0), [255, 0, 0, 255]);
}
