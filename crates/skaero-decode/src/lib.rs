//! Skaero's picture decoding, with no UI dependencies: encoded bytes in,
//! BGRA frames out, at the size they'll be shown and in sRGB, with 16-bit
//! float frames beside them for HDR pictures ([`hdr`]).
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
mod decode_hdr;
pub mod hdr;
mod resize;
pub mod sandbox;
mod svg;

pub use decode::{
    DecodeTarget, DecodedImage, HdrFrame, HdrFrames, ImageInfo, decode_first_frame, decode_image,
    probe_image,
};
/// A half-precision float, as HDR frames hold their samples.
pub use half::f16;
pub use svg::system_fonts;

/// The colour space a decoded picture came in, and so what its frames
/// hold.
///
/// Every picture's [`DecodedImage::frames`] are 8-bit sRGB, which is what
/// SDR displays and apps reading pixels take. An HDR picture (PQ, HLG or
/// extended linear light) also carries [`DecodedImage::hdr`]: the same
/// frames in 16-bit float, linear light with BT.2020 primaries, where 1.0 is
/// SDR reference white ([`hdr::REFERENCE_WHITE`]); its 8-bit frames are
/// those tone mapped into SDR. The renderer draws the HDR frames at their
/// true brightness in a window on an HDR display (`docs/hdr.md`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ImageColorSpace {
    /// SDR, in sRGB (any ICC profile converted), with straight (not
    /// premultiplied) alpha.
    #[default]
    Srgb,
    /// HDR, encoded with the perceptual quantizer (SMPTE ST 2084, BT.2100):
    /// a JPEG XL or a PNG with a `cICP` chunk saying so.
    Pq,
    /// HDR, encoded with hybrid log-gamma (BT.2100), shown as on the
    /// nominal 1000 cd/m² display.
    Hlg,
    /// HDR in linear light beyond SDR white: a JPEG XL in linear light
    /// whose intensity target is above SDR's.
    LinearExtended,
}

impl ImageColorSpace {
    /// Whether this is an HDR picture, which carries [`DecodedImage::hdr`].
    pub fn is_hdr(self) -> bool {
        self != Self::Srgb
    }

    /// The number the sandbox protocol sends it as.
    pub(crate) fn to_u8(self) -> u8 {
        match self {
            Self::Srgb => 0,
            Self::Pq => 1,
            Self::Hlg => 2,
            Self::LinearExtended => 3,
        }
    }

    pub(crate) fn from_u8(value: u8) -> Option<Self> {
        Some(match value {
            0 => Self::Srgb,
            1 => Self::Pq,
            2 => Self::Hlg,
            3 => Self::LinearExtended,
            _ => return None,
        })
    }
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
