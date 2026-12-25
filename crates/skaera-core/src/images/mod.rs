//! Image loading: decoding at the size an image is shown, off the main
//! thread and (for anything not compiled into the app) in a sandboxed
//! worker process, into one cache with a memory budget. `docs/images.md`
//! describes the whole loader and `docs/sandboxing.md` the workers; in
//! short:
//!
//! - The decoders live in `skaera-decode`, which has no UI dependencies:
//!   PNG, APNG, JPEG, WebP, GIF, JPEG XL and SVG into BGRA frames at a
//!   [`DecodeTarget`], scaled down in linear light and converted from the
//!   image's colour profile to sRGB.
//! - [`decode_image`] decodes untrusted bytes in a worker ([`sandbox`]);
//!   [`decode_trusted_image`] decodes bytes compiled into the app
//!   in-process. Apps can call either themselves, off the main thread.
//! - The loader (`loader.rs`) is what `img()` uses for paths, embedded
//!   assets and [`crate::Image`]s: a bounded pool of decoders on the
//!   background executor, newest requests first, cancelling pictures that
//!   left the screen before they were decoded, and a cache keyed by source
//!   and size bucket that drops the least recently shown first.

pub(crate) mod loader;
mod prepare;

use crate::{ImageCacheError, RenderImage};
pub use loader::ImageLoaderStats;
pub use prepare::{ImagePreparer, PreparedImage};
pub use skaera_decode::{
    DecodeError, DecodeTarget, DecodedImage, HdrFrame, HdrFrames, ImageColorSpace, ImageInfo, f16,
    hdr, sandbox,
};
use std::sync::Arc;

/// Decodes a picture at `target`, converted to sRGB, in a sandboxed worker
/// process (in-process when the sandbox is off: see [`sandbox`]). For
/// anything from a file, the network, the clipboard or another program.
/// Blocks until it's done: call it from a background task.
pub fn decode_image(bytes: &[u8], target: DecodeTarget) -> Result<DecodedImage, ImageCacheError> {
    Ok(sandbox::decode_image(bytes, target)?)
}

/// Reads a picture's size without decoding its pixels, in a sandboxed
/// worker (see [`decode_image`]).
pub fn probe_image(bytes: &[u8]) -> Result<ImageInfo, ImageCacheError> {
    Ok(sandbox::probe_image(bytes)?)
}

/// [`decode_image`] in a worker that decodes for `source` only (a folder, a
/// host; [`sandbox::source_of`] names a file's): a picture that took its
/// worker over reaches none from anywhere else. The image loader decodes
/// files this way.
pub fn decode_image_from(
    source: &str,
    bytes: &[u8],
    target: DecodeTarget,
) -> Result<DecodedImage, ImageCacheError> {
    Ok(sandbox::decode_image_from(source, bytes, target)?)
}

/// [`probe_image`] in a worker for `source` only, as [`decode_image_from`].
pub fn probe_image_from(source: &str, bytes: &[u8]) -> Result<ImageInfo, ImageCacheError> {
    Ok(sandbox::probe_image_from(source, bytes)?)
}

/// Decodes a picture in this process, for pictures compiled into the app
/// (embedded assets), which needn't pay for a worker round trip. Never for
/// bytes from outside the app: use [`decode_image`].
pub fn decode_trusted_image(
    bytes: &[u8],
    target: DecodeTarget,
) -> Result<DecodedImage, ImageCacheError> {
    Ok(skaera_decode::decode_image(bytes, target)?)
}

/// Reads the size of a picture compiled into the app (see
/// [`decode_trusted_image`]).
pub fn probe_trusted_image(bytes: &[u8]) -> Result<ImageInfo, ImageCacheError> {
    Ok(skaera_decode::probe_image(bytes)?)
}

impl From<DecodedImage> for RenderImage {
    /// An image the renderer can draw. It lays out at the picture's own
    /// size, whatever size it was decoded at.
    fn from(decoded: DecodedImage) -> Self {
        let scale_factor = decoded.scale_factor();
        RenderImage::decoded(
            decoded.frames,
            scale_factor,
            decoded.color_space,
            decoded.hdr,
        )
    }
}

impl From<DecodeError> for ImageCacheError {
    fn from(error: DecodeError) -> Self {
        match error {
            DecodeError::Image(error) => ImageCacheError::Image(Arc::new(error)),
            DecodeError::Svg(error) => ImageCacheError::Usvg(Arc::new(error)),
            error => ImageCacheError::Other(Arc::new(anyhow::Error::new(error))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_decoded_smaller_lays_out_at_its_own_size() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"/>"#;
        let small = decode_trusted_image(svg, DecodeTarget::Scale(0.25)).unwrap();
        let image = RenderImage::from(small);
        assert_eq!(image.size(0).width.0, 10);
        assert_eq!(image.render_size(0).width.0, 40.);
        assert_eq!(image.render_size(0).height.0, 20.);
    }
}
