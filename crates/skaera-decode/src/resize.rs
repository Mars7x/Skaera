//! Scaling decoded pictures down to the size they're shown, in linear light.
//!
//! sRGB values aren't proportional to light, so averaging them darkens fine
//! detail and fringes edges between colours. The pixels are mapped to linear
//! light in float, mixed there (premultiplied by alpha, so transparent
//! pixels don't bleed their colour), and mapped back.
//!
//! Catmull-Rom: sharp enough for thumbnails, and two-thirds the work of
//! Lanczos 3 over a big source.

use image::RgbaImage;
use std::{collections::VecDeque, sync::LazyLock};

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
    if (source_width, source_height) == (width, height) {
        return RgbaImage::from_raw(width, height, source.to_vec()).expect("sized");
    }
    resize_channels::<4>(source, (source_width, source_height), (width, height), opaque)
}

/// Scale RGB directly without expanding the whole photo.
pub(crate) fn resize_rgb(source: &image::RgbImage, width: u32, height: u32) -> RgbaImage {
    resize_channels::<3>(source.as_raw(), source.dimensions(), (width, height), true)
}

fn resize_channels<const N: usize>(
    source: &[u8],
    (source_width, source_height): (u32, u32),
    (width, height): (u32, u32),
    opaque: bool,
) -> RgbaImage {
    let mut output = RgbaImage::new(width.max(1), height.max(1));
    let from = (source_width as usize, source_height as usize);
    let to = (output.width() as usize, output.height() as usize);
    let (linear, encoded) = (&*LINEAR, &**ENCODED);
    let encode = |value: f32| encoded[((value * STEPS as f32 + 0.5) as usize).min(STEPS)];
    let read = |y: usize, row: &mut [[f32; 4]]| {
        let (source, _) = source[y * from.0 * N..].as_chunks::<N>();
        for (out, pixel) in row.iter_mut().zip(source) {
            let alpha = if opaque || N == 3 { 1. } else { f32::from(pixel[N - 1]) / 255. };
            *out = [
                linear[usize::from(pixel[0])] * alpha,
                linear[usize::from(pixel[1])] * alpha,
                linear[usize::from(pixel[2])] * alpha,
                alpha,
            ];
        }
    };
    let write = |y: usize, row: &[[f32; 4]]| {
        let (output, _) = output.as_mut()[y * to.0 * 4..].as_chunks_mut::<4>();
        for (out, pixel) in output.iter_mut().zip(row) {
            let [red, green, blue, alpha] = straight(*pixel);
            *out = [encode(red), encode(green), encode(blue), (alpha * 255. + 0.5) as u8];
        }
    };
    scale(from, to, read, write);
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
    let from = (width as usize, height as usize);
    let to = (out_width.max(1) as usize, out_height.max(1) as usize);
    let mut output = vec![0f32; to.0 * to.1 * 4];
    let read = |y: usize, row: &mut [[f32; 4]]| {
        let (source, _) = source[y * from.0 * 4..].as_chunks::<4>();
        for (out, &[red, green, blue, alpha]) in row.iter_mut().zip(source) {
            *out = [red * alpha, green * alpha, blue * alpha, alpha];
        }
    };
    let write = |y: usize, row: &[[f32; 4]]| {
        let (output, _) = output[y * to.0 * 4..].as_chunks_mut::<4>();
        for (out, pixel) in output.iter_mut().zip(row) {
            *out = straight(*pixel);
        }
    };
    scale(from, to, read, write);
    output
}

/// A mixed pixel without its colour premultiplied. The curve overshoots a
/// little at hard edges, so its alpha is brought back within 0 to 1.
fn straight([red, green, blue, alpha]: [f32; 4]) -> [f32; 4] {
    let alpha = alpha.clamp(0., 1.);
    let by = if alpha > 0. { 1. / alpha } else { 0. };
    [red * by, green * by, blue * by, alpha]
}

/// sRGB's 8-bit values as linear light, 0 to 1.
static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|value| {
        let value = value as f32 / 255.;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    })
});

/// How finely linear light is told apart on its way back: enough that the
/// darkest values, where the curve is steepest, come back as they were.
const STEPS: usize = 65535;

/// Linear light, in [`STEPS`], as sRGB's 8-bit values.
static ENCODED: LazyLock<Box<[u8]>> = LazyLock::new(|| {
    (0..=STEPS)
        .map(|step| {
            let linear = step as f32 / STEPS as f32;
            let value = if linear <= 0.003_130_8 {
                linear * 12.92
            } else {
                1.055 * linear.powf(1. / 2.4) - 0.055
            };
            (value * 255.).round() as u8
        })
        .collect()
});

/// Which source pixels an output pixel is made of, and how much of each.
struct Mix {
    first: usize,
    weights: Vec<f32>,
}

/// Catmull-Rom's curve, two pixels to each side.
fn catmull_rom(x: f32) -> f32 {
    let x = x.abs();
    if x < 1. {
        (1.5 * x - 2.5) * x * x + 1.
    } else if x < 2. {
        ((-0.5 * x + 2.5) * x - 4.) * x + 2.
    } else {
        0.
    }
}

/// How each of `to` pixels is mixed from `from`.
fn mixes(from: usize, to: usize) -> Vec<Mix> {
    let scale = from as f64 / to as f64;
    // Scaled down, the curve is as much wider, so that every pixel counts.
    let width = scale.max(1.);
    (0..to)
        .map(|at| {
            let middle = (at as f64 + 0.5) * scale;
            let first = (middle - 2. * width).floor().max(0.) as usize;
            let end = ((middle + 2. * width).ceil() as usize).min(from);
            let weight = |pixel| catmull_rom(((pixel as f64 + 0.5 - middle) / width) as f32);
            let mut weights: Vec<f32> = (first..end).map(weight).collect();
            let all: f32 = weights.iter().sum();
            weights.iter_mut().for_each(|weight| *weight /= all);
            Mix { first, weights }
        })
        .collect()
}

/// Scales `from.0` × `from.1` pixels to `to.0` × `to.1`. `read` puts a row
/// of the source into linear light, premultiplied; `write` is handed each
/// row of the result, in order.
///
/// Rows are mixed first, each as it's read, so only the few being mixed are
/// ever held in float, never the whole picture.
fn scale(
    from: (usize, usize),
    to: (usize, usize),
    mut read: impl FnMut(usize, &mut [[f32; 4]]),
    mut write: impl FnMut(usize, &[[f32; 4]]),
) {
    let down = mixes(from.1, to.1);
    let across = mixes(from.0, to.0);
    let mut row = vec![[0f32; 4]; from.0];
    let mut out = vec![[0f32; 4]; to.0];
    // The rows being mixed: each output row's, from its first source row to
    // its last. They start and end in order.
    let mut mixing: VecDeque<Vec<f32>> = Default::default();
    let mut spare: Vec<Vec<f32>> = Vec::new();
    let mut done = 0;
    for y in 0..from.1 {
        read(y, &mut row);
        while down.get(done + mixing.len()).is_some_and(|mix| mix.first <= y) {
            let mut fresh = spare.pop().unwrap_or_default();
            fresh.clear();
            fresh.resize(row.len() * 4, 0.);
            mixing.push_back(fresh);
        }
        for (mixed, mix) in mixing.iter_mut().zip(&down[done..]) {
            if let Some(weight) = mix.weights.get(y - mix.first) {
                for (mixed, value) in mixed.iter_mut().zip(row.as_flattened()) {
                    *mixed += value * weight;
                }
            }
        }
        while down
            .get(done)
            .is_some_and(|mix| mix.first + mix.weights.len() <= y + 1)
        {
            let Some(mixed) = mixing.pop_front() else {
                break;
            };
            let (pixels, _) = mixed.as_chunks::<4>();
            for (out, mix) in out.iter_mut().zip(&across) {
                let mut sum = [0f32; 4];
                for (pixel, weight) in pixels[mix.first..].iter().zip(&mix.weights) {
                    for channel in 0..4 {
                        sum[channel] += pixel[channel] * weight;
                    }
                }
                *out = sum;
            }
            write(done, &out);
            spare.push(mixed);
            done += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn resizing_rgb_directly_matches_expanding_first() {
        let rgb = image::RgbImage::from_fn(97, 53, |x, y| image::Rgb([x as u8, y as u8, (x * y) as u8]));
        let rgba = image::DynamicImage::ImageRgb8(rgb.clone()).into_rgba8();
        assert_eq!(super::resize_rgb(&rgb, 27, 19), super::resize_rgba(&rgba, 27, 19, true));
    }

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

    /// The same mixing, worked out pixel by pixel in double precision.
    fn exact(source: &RgbaImage, width: u32, height: u32) -> Vec<u8> {
        let mix = |from: u32, to: u32, at: u32| {
            let scale = f64::from(from) / f64::from(to);
            let middle = (f64::from(at) + 0.5) * scale;
            let curve = move |pixel: u32| {
                let x = ((f64::from(pixel) + 0.5 - middle) / scale.max(1.)).abs();
                match x {
                    x if x < 1. => (1.5 * x - 2.5) * x * x + 1.,
                    x if x < 2. => ((-0.5 * x + 2.5) * x - 4.) * x + 2.,
                    _ => 0.,
                }
            };
            let all: f64 = (0..from).map(curve).sum();
            (0..from).map(move |pixel| (pixel, curve(pixel) / all)).collect::<Vec<_>>()
        };
        let mut out = Vec::new();
        for y in 0..height {
            let down = mix(source.height(), height, y);
            for x in 0..width {
                let across = mix(source.width(), width, x);
                let mut sum = [0f64; 4];
                for (from_y, by_y) in &down {
                    for (from_x, by_x) in &across {
                        let pixel = source.get_pixel(*from_x, *from_y).0;
                        let alpha = f64::from(pixel[3]) / 255. * by_x * by_y;
                        for channel in 0..3 {
                            let value = f64::from(pixel[channel]) / 255.;
                            sum[channel] += alpha
                                * if value <= 0.04045 {
                                    value / 12.92
                                } else {
                                    ((value + 0.055) / 1.055).powf(2.4)
                                };
                        }
                        sum[3] += alpha;
                    }
                }
                let alpha = sum[3].clamp(0., 1.);
                for value in &sum[..3] {
                    let light = if alpha > 0. { value / alpha } else { 0. }.clamp(0., 1.);
                    let value = if light <= 0.0031308 {
                        light * 12.92
                    } else {
                        1.055 * light.powf(1. / 2.4) - 0.055
                    };
                    out.push((value * 255.).round() as u8);
                }
                out.push((alpha * 255.).round() as u8);
            }
        }
        out
    }

    #[test]
    fn every_size_is_what_working_it_out_exactly_gives() {
        // Hard edges, the darkest greys and thin alpha, to odd sizes: down
        // both ways, one way only, barely, and up.
        let mut noise = 7u32;
        let source = RgbaImage::from_fn(61, 47, |x, y| {
            noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
            let grey = if (x / 5 + y / 7) % 2 == 0 { 250 } else { 3 };
            let value = |shift: u32| grey ^ ((noise >> shift) & 7) as u8;
            Rgba([value(8), value(14), value(20), (noise >> 24) as u8])
        });
        for (width, height) in [(20, 15), (61, 9), (60, 46), (1, 1), (7, 47), (90, 60)] {
            let scaled = resize_rgba(&source, width, height, false);
            let exact = exact(&source, width, height);
            // Hardly there at all, a colour is only roughly known.
            for (got, want) in scaled.chunks_exact(4).zip(exact.chunks_exact(4)) {
                assert!(got[3].abs_diff(want[3]) <= 1, "{width}x{height}: {got:?} {want:?}");
                let near = got.iter().zip(want).all(|(got, want)| got.abs_diff(*want) <= 1);
                assert!(near || want[3] < 8, "{width}x{height}: {got:?} {want:?}");
            }
        }
    }
}
