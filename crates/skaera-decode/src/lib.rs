//! Skaera's picture decoding, with no UI dependencies: encoded bytes in,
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
//! workers. Skaera's core re-exports all of this (`skaera::decode_image`,
//! `skaera::sandbox`); Jellyfiche's own preview worker uses the decoders directly.

mod color;
mod decode;
mod decode_hdr;
mod files;
pub mod hdr;
#[cfg(feature = "jpeg-xl")]
mod jpeg_xl;
#[cfg(not(feature = "jpeg-xl"))]
#[path = "jpeg_xl_left_out.rs"]
mod jpeg_xl;
mod limits;
mod resize;
#[cfg(target_os = "linux")]
pub mod sandbox;
#[cfg(not(target_os = "linux"))]
#[path = "sandbox_left_out.rs"]
pub mod sandbox;
mod svg;

pub use decode::{
    DecodeTarget, DecodedImage, HdrFrame, HdrFrames, ImageInfo, decode_first_frame, decode_image,
    probe_image,
};
/// A half-precision float, as HDR frames hold their samples.
pub use files::{MOST_READ, open_picture, read_picture};
pub use half::f16;
pub use svg::options as svg_options;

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
    #[cfg(target_os = "linux")]
    pub(crate) fn to_u8(self) -> u8 {
        match self {
            Self::Srgb => 0,
            Self::Pq => 1,
            Self::Hlg => 2,
            Self::LinearExtended => 3,
        }
    }

    #[cfg(target_os = "linux")]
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

/// The most bytes one buffer a decoder allocates up front (from sizes a
/// picture's header claims) may take: the workers' memory limit,
/// [`sandbox::Limits::memory`], 2 GiB by default. In a worker `RLIMIT_AS`
/// stops a decoder that goes over anyway; in-process (a trusted picture,
/// or `SKAERA_NO_SANDBOX=1`) this is all that does.
static MEMORY_LIMIT: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(limits::DEFAULT_MEMORY);

pub(crate) fn set_memory_limit(bytes: u64) {
    MEMORY_LIMIT.store(bytes, std::sync::atomic::Ordering::Relaxed);
}

/// The memory limit, in bytes, as a `usize`.
pub(crate) fn memory_limit() -> usize {
    usize::try_from(MEMORY_LIMIT.load(std::sync::atomic::Ordering::Relaxed)).unwrap_or(usize::MAX)
}

/// Fails unless a buffer of `width` × `height` pixels of `pixel` bytes each
/// fits under the memory limit; the number of samples (`width` × `height`
/// × 4) if it does.
pub(crate) fn within_memory_limit(
    width: usize,
    height: usize,
    pixel: u64,
) -> Result<usize, DecodeError> {
    let limit = MEMORY_LIMIT.load(std::sync::atomic::Ordering::Relaxed);
    (width as u64)
        .checked_mul(height as u64)
        .filter(|pixels| pixels.checked_mul(pixel).is_some_and(|bytes| bytes <= limit))
        .and_then(|pixels| usize::try_from(pixels.checked_mul(4)?).ok())
        .ok_or_else(|| {
            DecodeError::Invalid(format!(
                "the picture needs more than the memory limit ({} MiB)",
                limit >> 20
            ))
        })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffers_a_file_claims_are_held_to_the_memory_limit() {
        // The default limit, 2 GiB (no test here changes it).
        assert_eq!(within_memory_limit(10, 20, 4).unwrap(), 10 * 20 * 4);
        assert!(within_memory_limit(1 << 30, 1 << 30, 4).is_err());
        assert!(within_memory_limit(30_000, 30_000, 4).is_err());
        assert!(within_memory_limit(usize::MAX, usize::MAX, 16).is_err());
    }
}
