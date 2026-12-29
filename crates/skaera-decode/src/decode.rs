//! Decoding: encoded bytes in, BGRA frames out, at the size they'll be shown
//! and in sRGB.
//!
//! - PNG (and APNG), JPEG, WebP and GIF through the `image` crate, which
//!   wraps `png`, `zune-jpeg`, `image-webp` and `gif`. Its decoders hand
//!   over each format's ICC profile and EXIF orientation, and its `Frame`
//!   is what `RenderImage` holds, so apps that build their own images keep
//!   compiling.
//! - JPEG XL through `jxl` (jxl-rs), including animation, in
//!   [`crate::jpeg_xl`]: only with the `jpeg-xl` feature.
//! - HDR JPEG XLs and PNGs (PQ, HLG) in float, in [`crate::decode_hdr`].
//! - SVG through resvg, drawn at the size it's shown.
//!
//! Raster pictures are decoded at full size and then scaled down in linear
//! light ([`crate::resize`]): neither JPEG decoder in pure Rust can scale
//! while decoding yet (see [`decode_raster`]), nor can jxl-rs.

use crate::{DecodeError, ImageColorSpace, color, decode_hdr, jpeg_xl, resize, svg};
use image::{
    AnimationDecoder, Delay, DynamicImage, Frame, ImageDecoder, ImageFormat, RgbaImage,
    codecs::{gif::GifDecoder, jpeg::JpegDecoder, png::PngDecoder, webp::WebPDecoder},
    metadata::Orientation as ExifOrientation,
};
use smallvec::SmallVec;
use std::{io::Cursor, time::Duration};

/// The longest side a picture is decoded to, in pixels: the most a texture
/// on a desktop GPU has.
pub const MOST_SIDE: u32 = 16384;

/// The most an animation's frames may take, decoded. One that would need
/// more is shown still: a small file can hold thousands of frames.
pub(crate) const MOST_ANIMATION: usize = 512 << 20;

// Both the decoders and the process reading their replies use these limits.
pub(crate) const MAX_FRAMES: usize = 1 << 16;
pub(crate) const MAX_SIDE: u32 = 1 << 30;

/// The size to decode a picture at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DecodeTarget {
    /// The picture's own size times this factor. Raster pictures are never
    /// scaled up, so `Scale(1.0)` is their full size; an SVG is drawn at
    /// exactly this multiple of its own size.
    Scale(f32),
    /// Scaled to fit inside a box of device pixels (`cover: false`), or to
    /// cover it (`cover: true`), keeping its aspect ratio. Raster pictures
    /// are never scaled up; an SVG is drawn at exactly that size.
    Fit {
        /// The box's width, in device pixels.
        width: u32,
        /// The box's height, in device pixels.
        height: u32,
        /// Whether to cover the box (the bigger fit) rather than fit inside it.
        cover: bool,
    },
}

impl DecodeTarget {
    /// The picture's full size (an SVG at its own size).
    pub const ORIGINAL: Self = Self::Scale(1.0);

    /// How much to scale a picture of `info`'s size by.
    pub fn scale_for(&self, info: &ImageInfo) -> f32 {
        let scale = match *self {
            DecodeTarget::Scale(scale) => scale,
            DecodeTarget::Fit {
                width,
                height,
                cover,
            } => {
                let x = width as f32 / info.width.max(1) as f32;
                let y = height as f32 / info.height.max(1) as f32;
                if cover { x.max(y) } else { x.min(y) }
            }
        };
        // A GPU can't show more: the picture is scaled to what it can.
        let most = MOST_SIDE as f32 / info.width.max(info.height).max(1) as f32;
        let scale = scale.min(most);
        if info.vector { scale } else { scale.min(1.) }
    }

    /// The size, in pixels, a picture of `info`'s size decodes to.
    pub fn size_for(&self, info: &ImageInfo) -> (u32, u32) {
        let scale = self.scale_for(info);
        let scaled = |v: u32| ((v as f32 * scale).round() as u32).max(1);
        (scaled(info.width), scaled(info.height))
    }
}

/// What a picture is, before decoding it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ImageInfo {
    /// Its width in pixels, upright (after its EXIF orientation). For an
    /// SVG, its own width.
    pub width: u32,
    /// Its height, likewise.
    pub height: u32,
    /// Whether it's a vector picture (an SVG), which can be drawn at any
    /// size without losing sharpness.
    pub vector: bool,
}

/// A decoded picture: BGRA frames (straight alpha) at the size asked for,
/// and for an HDR picture, the same frames in 16-bit float.
pub struct DecodedImage {
    /// The frames, in BGRA order: one for a still picture, more for an
    /// animation, each with its delay. Always 8-bit sRGB: an HDR picture's
    /// are tone mapped from its [`hdr`](Self::hdr) frames.
    pub frames: SmallVec<[Frame; 1]>,
    /// The picture's own size, before it was scaled.
    pub info: ImageInfo,
    /// The colour space the picture came in.
    pub color_space: ImageColorSpace,
    /// An HDR picture's frames at their full brightness (when
    /// `color_space.is_hdr()`), one for each of [`frames`](Self::frames).
    pub hdr: Option<HdrFrames>,
}

/// An HDR picture's frames: linear light with BT.2020 primaries, where 1.0
/// is SDR reference white ([`crate::hdr::REFERENCE_WHITE`]).
#[derive(Clone, Debug)]
pub struct HdrFrames {
    /// One for each of the picture's 8-bit frames, the same size, with the
    /// same delays.
    pub frames: SmallVec<[HdrFrame; 1]>,
    /// The brightest channel value in any frame (at least 1.0): where the
    /// renderer's tone mapping puts the display's peak.
    pub peak: f32,
}

/// One HDR frame: RGBA in 16-bit float, straight alpha, rows packed
/// tightly.
#[derive(Clone)]
pub struct HdrFrame {
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// Four samples a pixel.
    pub pixels: Vec<half::f16>,
}

impl HdrFrame {
    /// The pixels as bytes, as the GPU takes them (native-endian halves).
    pub fn as_bytes(&self) -> &[u8] {
        bytemuck::cast_slice(half_bits(&self.pixels))
    }
}

/// The halves' bits, which `bytemuck` can cast (`half` would need its
/// `bytemuck` feature, which nothing else here wants).
fn half_bits(pixels: &[half::f16]) -> &[u16] {
    // SAFETY: `f16` is `#[repr(transparent)]` over `u16`.
    unsafe { std::slice::from_raw_parts(pixels.as_ptr().cast(), pixels.len()) }
}

impl std::fmt::Debug for HdrFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HdrFrame")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish()
    }
}

impl std::fmt::Debug for DecodedImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecodedImage")
            .field("size", &self.size())
            .field("frames", &self.frames.len())
            .field("info", &self.info)
            .field("color_space", &self.color_space)
            .field("hdr", &self.hdr)
            .finish()
    }
}

impl DecodedImage {
    /// The decoded size, in pixels.
    pub fn size(&self) -> (u32, u32) {
        self.frames[0].buffer().dimensions()
    }

    /// How much smaller (or, for an SVG, bigger) than the picture's own
    /// size it was decoded: its decoded width over its own width. Skaera's
    /// `RenderImage` lays out at the picture's own size by this.
    pub fn scale_factor(&self) -> f32 {
        let (width, _) = self.size();
        width as f32 / self.info.width.max(1) as f32
    }
}

/// The formats this module knows by their first bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Raster(ImageFormat),
    Jxl,
    Svg,
}

fn sniff(bytes: &[u8]) -> Format {
    const JXL_CONTAINER: &[u8] = b"\0\0\0\x0cJXL \r\n\x87\n";
    if bytes.starts_with(&[0xff, 0x0a]) || bytes.starts_with(JXL_CONTAINER) {
        return Format::Jxl;
    }
    match image::guess_format(bytes) {
        Ok(format) => Format::Raster(format),
        Err(_) => Format::Svg,
    }
}

/// Reads a picture's size without decoding its pixels, in this process
/// (see [`decode_image`]; [`crate::sandbox::probe_image`] is the sandboxed
/// one).
pub fn probe_image(bytes: &[u8]) -> Result<ImageInfo, DecodeError> {
    match sniff(bytes) {
        Format::Raster(format) => {
            let mut decoder =
                image::ImageReader::with_format(Cursor::new(bytes), format).into_decoder()?;
            let orientation = decoder
                .orientation()
                .unwrap_or(ExifOrientation::NoTransforms);
            let (width, height) = upright(decoder.dimensions(), orientation);
            Ok(ImageInfo {
                width,
                height,
                vector: false,
            })
        }
        Format::Jxl => jpeg_xl::probe(bytes),
        Format::Svg => {
            let size = usvg::Tree::from_data(bytes, svg::options())?.size();
            Ok(svg_info(size))
        }
    }
}

/// Decodes a picture at `target`, converted to sRGB, in this process, on
/// the calling thread: call it from a background task. Only for pictures you
/// trust (ones compiled into the app); [`crate::sandbox::decode_image`]
/// decodes anything else in a locked-down worker.
pub fn decode_image(bytes: &[u8], target: DecodeTarget) -> Result<DecodedImage, DecodeError> {
    decode(bytes, target, true)
}

/// Decodes only a picture's first frame (an animation's), as
/// [`decode_image`] does otherwise: for a still preview of a file, where
/// decoding every frame of a long animation would be wasted.
pub fn decode_first_frame(bytes: &[u8], target: DecodeTarget) -> Result<DecodedImage, DecodeError> {
    decode(bytes, target, false)
}

fn decode(
    bytes: &[u8],
    target: DecodeTarget,
    every_frame: bool,
) -> Result<DecodedImage, DecodeError> {
    match sniff(bytes) {
        Format::Raster(format) => decode_raster(bytes, format, target, every_frame),
        Format::Jxl => jpeg_xl::decode(bytes, target, every_frame),
        Format::Svg => decode_svg(bytes, target),
    }
}

/// Width and height swapped, for orientations that turn the picture a
/// quarter.
fn upright((width, height): (u32, u32), orientation: ExifOrientation) -> (u32, u32) {
    use ExifOrientation::*;
    match orientation {
        Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH => (height, width),
        NoTransforms | Rotate180 | FlipHorizontal | FlipVertical => (width, height),
    }
}

/// PNG, JPEG, WebP and GIF (and whatever else the `image` crate was built
/// with) through the `image` crate.
///
/// Decoded at full size, then scaled. JPEG could be scaled by 1/2, 1/4 or
/// 1/8 while decoding (in its DCT), which makes big photos' thumbnails much
/// cheaper; `zune-jpeg`, which the `image` crate uses, can't yet
/// (zune-image#434, #103). `jpeg-decoder` can, but it's in maintenance mode
/// and would be a second JPEG decoder. Use the DCT scaling once zune-jpeg
/// has it.
fn decode_raster(
    bytes: &[u8],
    format: ImageFormat,
    target: DecodeTarget,
    every_frame: bool,
) -> Result<DecodedImage, DecodeError> {
    let cursor = Cursor::new(bytes);
    match format {
        ImageFormat::Png => {
            if let Some(cicp) = decode_hdr::png_cicp(bytes)
                && let Some(source) = decode_hdr::png_hdr_source(cicp)
            {
                return decode_hdr::decode_png_hdr(bytes, source, cicp[3] != 0, target);
            }
            let mut decoder = PngDecoder::new(cursor)?;
            let icc = decoder.icc_profile().ok().flatten();
            let orientation = decoder.orientation().unwrap_or(ExifOrientation::NoTransforms);
            if every_frame && decoder.is_apng()? {
                let (width, height) = decoder.dimensions();
                let info = raster_info(width, height);
                animation(decoder.apng()?.into_frames(), info, icc, target, orientation)
            } else {
                still(decoder, icc, orientation, target)
            }
        }
        ImageFormat::Jpeg => {
            let mut decoder = JpegDecoder::new(cursor)?;
            let icc = decoder.icc_profile().ok().flatten();
            let orientation = decoder
                .orientation()
                .unwrap_or(ExifOrientation::NoTransforms);
            still(decoder, icc, orientation, target)
        }
        ImageFormat::WebP => {
            let mut decoder = WebPDecoder::new(cursor)?;
            let icc = decoder.icc_profile().ok().flatten();
            if every_frame && decoder.has_animation() {
                // Transparent where no frame has drawn yet, as browsers do.
                decoder.set_background_color(image::Rgba([0, 0, 0, 0]))?;
                let (width, height) = decoder.dimensions();
                let info = raster_info(width, height);
                animation(decoder.into_frames(), info, icc, target, ExifOrientation::NoTransforms)
            } else {
                let orientation = decoder
                    .orientation()
                    .unwrap_or(ExifOrientation::NoTransforms);
                still(decoder, icc, orientation, target)
            }
        }
        ImageFormat::Gif => {
            let decoder = GifDecoder::new(cursor)?;
            if !every_frame {
                return still(decoder, None, ExifOrientation::NoTransforms, target);
            }
            let (width, height) = decoder.dimensions();
            let info = raster_info(width, height);
            animation(decoder.into_frames(), info, None, target, ExifOrientation::NoTransforms)
        }
        format => {
            let decoder = image::ImageReader::with_format(cursor, format).into_decoder()?;
            still(decoder, None, ExifOrientation::NoTransforms, target)
        }
    }
}

pub(crate) fn raster_info(width: u32, height: u32) -> ImageInfo {
    ImageInfo {
        width,
        height,
        vector: false,
    }
}

fn still(
    decoder: impl ImageDecoder,
    icc: Option<Vec<u8>>,
    orientation: ExifOrientation,
    target: DecodeTarget,
) -> Result<DecodedImage, DecodeError> {
    let opaque = !decoder.color_type().has_alpha();
    // Before a byte is decoded: the decoder makes room for what the header
    // says, and a header of a few bytes can say 65535 by 65535.
    let (wide, high) = decoder.dimensions();
    let pixel = u64::from(decoder.color_type().bytes_per_pixel()).max(4);
    crate::within_memory_limit(wide as usize, high as usize, pixel)?;
    let (width, height) = upright((wide, high), orientation);
    let info = raster_info(width, height);
    let pixels = DynamicImage::from_decoder(decoder)?;

    // Scale first, then turn upright and convert the colours, so the last
    // two run over the (usually much) smaller picture.
    let (out_width, out_height) = target.size_for(&info);
    let (scaled_width, scaled_height) = upright((out_width, out_height), orientation);
    let scaled = match pixels {
        image if (wide, high) == (scaled_width, scaled_height) => image.into_rgba8(),
        DynamicImage::ImageRgb8(rgb) => resize::resize_rgb(&rgb, scaled_width, scaled_height),
        image => resize::resize_rgba(&image.into_rgba8(), scaled_width, scaled_height, opaque),
    };
    let mut upright_pixels = DynamicImage::ImageRgba8(scaled);
    upright_pixels.apply_orientation(orientation);
    let pixels = finish(upright_pixels.into_rgba8(), icc.as_deref());

    Ok(DecodedImage {
        frames: SmallVec::from_elem(Frame::new(pixels), 1),
        info,
        color_space: ImageColorSpace::Srgb,
        hdr: None,
    })
}

/// The shortest delay a GIF, APNG or animated WebP frame is shown for.
/// Browsers show frames that ask for 10 ms or less for 100 ms instead, and
/// animations are made to look right there; without it, a delay of 0 would
/// redraw every frame.
const MIN_FRAME_DELAY: Duration = Duration::from_millis(11);
const DEFAULT_FRAME_DELAY: Duration = Duration::from_millis(100);

/// Whether an animation of `frames` frames so far, of `pixel` bytes a pixel,
/// takes more than [`MOST_ANIMATION`]. A still never does.
pub(crate) fn too_long(frames: usize, (width, height): (u32, u32), pixel: usize) -> bool {
    frames > MAX_FRAMES
        || (frames > 1
            && frames
                .saturating_mul(width as usize)
                .saturating_mul(height as usize)
                .saturating_mul(pixel)
                > MOST_ANIMATION)
}

fn animation(
    frames: image::Frames<'_>,
    info: ImageInfo,
    icc: Option<Vec<u8>>,
    target: DecodeTarget,
    orientation: ExifOrientation,
) -> Result<DecodedImage, DecodeError> {
    // Each frame is made the size of the whole canvas, which a header of a
    // few bytes can say is 65535 by 65535.
    crate::within_memory_limit(info.width as usize, info.height as usize, 4)?;
    let (wide, high) = upright((info.width, info.height), orientation);
    let info = raster_info(wide, high);
    let (width, height) = target.size_for(&info);
    let (scaled_width, scaled_height) = upright((width, height), orientation);
    let mut decoded = SmallVec::new();
    for frame in frames {
        let frame = frame?;
        let delay = frame_delay(frame.delay());
        // Each frame comes composed onto the whole canvas, so frames are
        // scaled one at a time and the full-size ones never pile up.
        let scaled = resize::resize_rgba(frame.buffer(), scaled_width, scaled_height, false);
        let mut pixels = DynamicImage::ImageRgba8(scaled);
        pixels.apply_orientation(orientation);
        decoded.push(Frame::from_parts(
            finish(pixels.into_rgba8(), icc.as_deref()),
            0,
            0,
            delay,
        ));
        if too_long(decoded.len(), (width, height), 4) {
            decoded.truncate(1);
            break;
        }
    }
    if decoded.is_empty() {
        return Err(DecodeError::Invalid("an animation without frames".into()));
    }
    Ok(DecodedImage {
        frames: decoded,
        info,
        color_space: ImageColorSpace::Srgb,
        hdr: None,
    })
}

pub(crate) fn frame_delay(delay: Delay) -> Delay {
    let delay = Duration::from(delay);
    if delay < MIN_FRAME_DELAY {
        Delay::from_saturating_duration(DEFAULT_FRAME_DELAY)
    } else {
        Delay::from_saturating_duration(delay)
    }
}

/// The last steps for every raster frame: its colour profile converted to
/// sRGB, then RGBA turned into the BGRA the renderer takes.
pub(crate) fn finish(mut pixels: RgbaImage, icc: Option<&[u8]>) -> RgbaImage {
    if let Some(icc) = icc {
        color::convert_to_srgb(&mut pixels, icc);
    }
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    pixels
}

fn svg_info(size: usvg::Size) -> ImageInfo {
    ImageInfo {
        width: (size.width().ceil() as u32).min(MAX_SIDE),
        height: (size.height().ceil() as u32).min(MAX_SIDE),
        vector: true,
    }
}

/// An SVG, drawn at the size asked for.
fn decode_svg(bytes: &[u8], target: DecodeTarget) -> Result<DecodedImage, DecodeError> {
    let tree = usvg::Tree::from_data(bytes, svg::options())?;
    let info = svg_info(tree.size());
    let (width, height) = target.size_for(&info);
    crate::within_memory_limit(width as usize, height as usize, 4)?;
    let mut pixmap =
        resvg::tiny_skia::Pixmap::new(width, height).ok_or(usvg::Error::InvalidSize)?;
    let transform = resvg::tiny_skia::Transform::from_scale(
        width as f32 / tree.size().width(),
        height as f32 / tree.size().height(),
    );
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    let mut pixels = RgbaImage::from_raw(width, height, pixmap.take()).expect("sized");
    // tiny-skia draws premultiplied RGBA; the renderer takes straight BGRA.
    for pixel in pixels.chunks_exact_mut(4) {
        premultiplied_rgba_to_straight_bgra(pixel);
    }
    Ok(DecodedImage {
        frames: SmallVec::from_elem(Frame::new(pixels), 1),
        info,
        color_space: ImageColorSpace::Srgb,
        hdr: None,
    })
}

/// One premultiplied RGBA pixel to straight BGRA.
fn premultiplied_rgba_to_straight_bgra(pixel: &mut [u8]) {
    pixel.swap(0, 2);
    if let Some(a) = std::num::NonZeroU32::new(u32::from(pixel[3])) {
        // Rounded, not cut short: truncating darkened every half-covered
        // edge by up to a level.
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * 255 + a.get() / 2) / a).min(255) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_very_long_picture_is_decoded_to_what_a_gpu_can_show() {
        let info = |width, height, vector| ImageInfo {
            width,
            height,
            vector,
        };
        let full = DecodeTarget::ORIGINAL;
        assert_eq!(full.size_for(&info(4000, 3000, false)), (4000, 3000));
        assert_eq!(full.size_for(&info(70_000, 16, false)), (MOST_SIDE, 4));
        assert_eq!(full.size_for(&info(1, 70_000, false)), (1, MOST_SIDE));
        let scaled = DecodeTarget::Scale(2.).size_for(&info(16_000, 100, true));
        assert_eq!(scaled, (MOST_SIDE, 102));
    }

    #[test]
    fn an_animation_too_long_to_keep_is_known() {
        assert!(!too_long(1, (16_384, 16_384), 4));
        assert!(!too_long(MAX_FRAMES, (1, 1), 4));
        assert!(too_long(MAX_FRAMES + 1, (1, 1), 4));
        assert!(too_long(2, (u32::MAX, u32::MAX), 4));
        assert!(!too_long(300, (480, 270), 4));
        assert!(too_long(3000, (1000, 1000), 4));
    }

    #[test]
    fn svg_pixels_are_unpremultiplied_with_rounding() {
        // 100 over half coverage (128) is 199.2: 199, and 1 over 3 is 85.
        let mut pixel = [100, 1, 0, 128];
        premultiplied_rgba_to_straight_bgra(&mut pixel);
        assert_eq!(pixel, [0, 2, 199, 128]);
        let mut pixel = [1, 0, 255, 3];
        premultiplied_rgba_to_straight_bgra(&mut pixel);
        assert_eq!(pixel, [255, 0, 85, 3]);
        let mut transparent = [0, 0, 0, 0];
        premultiplied_rgba_to_straight_bgra(&mut transparent);
        assert_eq!(transparent, [0, 0, 0, 0]);
    }

    #[test]
    fn an_svg_cannot_draw_a_local_file_into_itself() {
        let folder =
            std::env::temp_dir().join(format!("skaera-decode-href-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // resvg here draws no raster images, but it does draw an SVG named
        // by an `<image>`.
        let secret = folder.join("secret.svg");
        std::fs::write(
            &secret,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="red"/></svg>"#,
        )
        .unwrap();
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="4" height="4"><image width="4" height="4" xlink:href="{}"/></svg>"#,
            secret.display()
        );
        let decoded = decode_image(svg.as_bytes(), DecodeTarget::ORIGINAL).unwrap();
        assert!(
            decoded.frames[0]
                .buffer()
                .pixels()
                .all(|pixel| pixel[3] == 0)
        );
        std::fs::remove_dir_all(folder).ok();
    }
}
