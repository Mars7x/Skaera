//! Image loading: decoding at the size an image is shown, off the main
//! thread, into one cache with a memory budget. `docs/images.md` describes
//! the whole loader; in short:
//!
//! - [`decode_image`] turns encoded bytes (PNG, APNG, JPEG, WebP, GIF, JPEG
//!   XL or SVG) into BGRA frames at a [`DecodeTarget`], scaled down in linear
//!   light and converted from the image's colour profile to sRGB. Apps can
//!   call it themselves, off the main thread.
//! - The loader (`loader.rs`) is what `img()` uses for paths, embedded
//!   assets and [`crate::Image`]s: a bounded pool of decoders on the
//!   background executor, newest requests first, cancelling pictures that
//!   left the screen before they were decoded, and a cache keyed by source
//!   and size bucket that drops the least recently shown first.

mod color;
mod decode;
pub(crate) mod loader;
mod resize;

pub use decode::{DecodeTarget, DecodedImage, ImageInfo, decode_image, probe_image};
pub use loader::ImageLoaderStats;

/// The colour space a decoded image's pixels are in.
///
/// Every image is converted to sRGB as it's decoded, as that's what the
/// renderer draws in. This is the seam for HDR (phase 7 of the plan): HDR
/// pictures (PQ or HLG, and gain-mapped photos) will decode to a linear,
/// wide-gamut space with more than 8 bits, and carry that here, for the
/// renderer to place at their true brightness.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ImageColorSpace {
    /// 8-bit sRGB, with straight (not premultiplied) alpha.
    #[default]
    Srgb,
}
