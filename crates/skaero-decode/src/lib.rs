//! Skaero's picture decoding, with no UI dependencies: encoded bytes in,
//! BGRA frames out, at the size they'll be shown and in sRGB.
//!
//! - [`decode_image`] and [`probe_image`] decode in the calling process.
//!   Use them for pictures you trust: ones compiled into the app.
//! - [`sandbox`] runs the same decoders in locked-down worker processes, for
//!   everything else (files, the network, the clipboard). Apps call
//!   [`sandbox::dispatch`] first thing in `main`.
//!
//! `docs/images.md` describes the decoders and `docs/sandboxing.md` the
//! workers. Skaero's core re-exports all of this (`skaero::decode_image`,
//! `skaero::sandbox`); Aera's own preview worker uses the decoders directly.

mod color;
mod decode;
mod resize;
pub mod sandbox;
mod svg;

pub use decode::{
    DecodeTarget, DecodedImage, ImageInfo, decode_first_frame, decode_image, probe_image,
};
pub use svg::system_fonts;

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

/// Why a picture couldn't be decoded.
#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    /// A PNG, JPEG, WebP or GIF the `image` crate couldn't read.
    #[error(transparent)]
    Image(#[from] image::ImageError),
    /// An SVG resvg couldn't read.
    #[error(transparent)]
    Svg(#[from] usvg::Error),
    /// Anything else wrong with the picture: a JPEG XL error, a file cut
    /// short, or (from a worker) any decoder's error, as text.
    #[error("{0}")]
    Invalid(String),
    /// The sandbox couldn't decode it: its worker crashed, ran out of
    /// memory or time, or couldn't be started.
    #[error("sandboxed decoder: {0}")]
    Sandbox(String),
}
