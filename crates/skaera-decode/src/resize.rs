//! Scaling decoded pictures down to the size they're shown, with
//! `fast_image_resize` (SIMD), in linear light.
//!
//! sRGB values aren't proportional to light, so averaging them darkens fine
//! detail and fringes edges between colours. The pixels are mapped to 16-bit
//! linear light first, resized there (premultiplied by alpha, so transparent
//! pixels don't bleed their colour), and mapped back.

use fast_image_resize::{
    FilterType, PixelComponentMapper, PixelType, ResizeAlg, ResizeOptions, Resizer,
    create_srgb_mapper, images::Image,
};
use image::RgbaImage;
use std::{cell::RefCell, sync::LazyLock};

/// The sRGB curve, both ways, as lookup tables (built once).
static SRGB: LazyLock<PixelComponentMapper> = LazyLock::new(create_srgb_mapper);

thread_local! {
    /// Each thread's resizer, kept: it holds buffers (and the CPU's
    /// features, read once) that a new one would make again for each
    /// picture and each frame of an animation.
    static RESIZER: RefCell<Resizer> = RefCell::new(Resizer::new());
}

/// Runs `resize` with this thread's resizer.
fn with_resizer<T>(resize: impl FnOnce(&mut Resizer) -> T) -> T {
    RESIZER.with(|resizer| resize(&mut resizer.borrow_mut()))
}

/// Scales straight-alpha sRGB RGBA pixels to `width` × `height`. `opaque`
/// skips the alpha weighting when the caller knows every pixel is opaque.
pub(crate) fn resize_rgba(source: &RgbaImage, width: u32, height: u32, opaque: bool) -> RgbaImage {
    let (source_width, source_height) = source.dimensions();
    resize_rgba_raw(
        source.as_raw(),
        (source_width, source_height),
        (width, height),
        opaque,
    )
}

/// [`resize_rgba`] from `size.0` × `size.1` pixels borrowed as bytes.
pub(crate) fn resize_rgba_raw(
    source: &[u8],
    (source_width, source_height): (u32, u32),
    (width, height): (u32, u32),
    opaque: bool,
) -> RgbaImage {
    let source_view = fast_image_resize::images::ImageRef::new(
        source_width,
        source_height,
        source,
        PixelType::U8x4,
    )
    .expect("width × height × 4 bytes");
    if (source_width, source_height) == (width, height) {
        return RgbaImage::from_raw(width, height, source.to_vec()).expect("sized");
    }
    let width = width.max(1);
    let height = height.max(1);

    let mut linear = Image::new(source_width, source_height, PixelType::U16x4);
    SRGB.forward_map(&source_view, &mut linear)
        .expect("the u8 to u16 mapping is supported");

    let mut scaled = Image::new(width, height, PixelType::U16x4);
    // Catmull-Rom: sharp enough for thumbnails, and two-thirds the work of
    // Lanczos 3 over a big source.
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom))
        .use_alpha(!opaque);
    with_resizer(|resizer| resizer.resize(&linear, &mut scaled, &options))
        .expect("source and destination are both U16x4");
    drop(linear);

    let mut output = RgbaImage::new(width, height);
    let mut output_view =
        Image::from_slice_u8(width, height, output.as_mut(), PixelType::U8x4).expect("sized");
    SRGB.backward_map(&scaled, &mut output_view)
        .expect("the u16 to u8 mapping is supported");
    output
}

/// Scales straight-alpha linear RGBA pixels in 32-bit float (HDR pictures,
/// already linear) from `width` × `height` to `out_width` × `out_height`.
pub(crate) fn resize_rgba_f32(
    source: &[f32],
    width: u32,
    height: u32,
    out_width: u32,
    out_height: u32,
) -> Vec<f32> {
    if (width, height) == (out_width, out_height) {
        return source.to_vec();
    }
    let (out_width, out_height) = (out_width.max(1), out_height.max(1));
    let source = fast_image_resize::images::ImageRef::new(
        width,
        height,
        bytemuck::cast_slice(source),
        PixelType::F32x4,
    )
    .expect("width × height RGBA floats");
    let mut output = vec![0f32; out_width as usize * out_height as usize * 4];
    let mut output_view = Image::from_slice_u8(
        out_width,
        out_height,
        bytemuck::cast_slice_mut(&mut output),
        PixelType::F32x4,
    )
    .expect("sized");
    let options = ResizeOptions::new()
        .resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom))
        .use_alpha(true);
    with_resizer(|resizer| resizer.resize(&source, &mut output_view, &options))
        .expect("source and destination are both F32x4");
    output
}


#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn scales_to_the_requested_size() {
        let source = RgbaImage::from_pixel(400, 300, Rgba([10, 20, 30, 255]));
        let scaled = resize_rgba(&source, 40, 30, true);
        assert_eq!(scaled.dimensions(), (40, 30));
        // A flat colour stays that colour (the round trip through linear
        // light loses nothing visible).
        for pixel in scaled.pixels() {
            for (got, want) in pixel.0.iter().zip([10, 20, 30, 255]) {
                assert!(got.abs_diff(want) <= 1, "{pixel:?}");
            }
        }
    }

    #[test]
    fn averages_in_linear_light() {
        // Alternating black and white columns, scaled to half: averaged in
        // sRGB that's 128; in linear light it's half the light, sRGB 188.
        let source = RgbaImage::from_fn(64, 8, |x, _| {
            let v = if x % 2 == 0 { 0 } else { 255 };
            Rgba([v, v, v, 255])
        });
        let scaled = resize_rgba(&source, 8, 1, true);
        let middle = scaled.get_pixel(4, 0)[0];
        assert!((180..=196).contains(&middle), "{middle}");
    }

    #[test]
    fn float_pictures_scale_and_keep_highlights() {
        // Linear light averaged as is: a 4.0 highlight beside black is 2.0.
        let source: Vec<f32> = (0..16 * 4)
            .flat_map(|x| {
                let v = if x % 2 == 0 { 4.0 } else { 0.0 };
                [v, v, v, 1.0]
            })
            .collect();
        let scaled = resize_rgba_f32(&source, 16, 4, 4, 1);
        assert_eq!(scaled.len(), 4 * 4);
        assert!((scaled[4] - 2.0).abs() < 0.1, "{scaled:?}");
        assert!((scaled[7] - 1.0).abs() < 1e-3);
    }

    #[test]
    fn transparent_pixels_do_not_bleed_colour() {
        // Opaque red beside fully transparent green: the green must not
        // tint the red where they're averaged.
        let source = RgbaImage::from_fn(64, 8, |x, _| {
            if x % 2 == 0 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 255, 0, 0])
            }
        });
        let scaled = resize_rgba(&source, 8, 1, false);
        let pixel = scaled.get_pixel(4, 0);
        assert!(pixel[0] > 240 && pixel[1] < 10, "{pixel:?}");
        assert!((110..=145).contains(&pixel[3]), "{pixel:?}");
    }
}
