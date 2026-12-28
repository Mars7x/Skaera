//! `sandbox` where there are no workers: every picture is decoded in the
//! app's own process.
//!
//! That's iOS, where an app can't start another process. The system confines
//! the whole app instead, so a decoder that's taken over reaches what the app
//! does, and nothing of other apps'.

pub use crate::limits::Limits;

use crate::{DecodeError, DecodeTarget, DecodedImage, ImageInfo};

/// Nothing here: no process is started as a worker.
pub fn dispatch() {}

/// Sets the most memory a picture may take. The rest is the workers', and
/// there are none.
pub fn set_limits(limits: Limits) {
    crate::set_memory_limit(limits.memory);
}

/// True: there's nothing [`dispatch`] has to have done.
pub fn dispatched() -> bool {
    true
}

/// Nothing here: pictures are decoded whether [`dispatch`] was called or not.
pub fn warn_unless_dispatched() {}

/// Whether pictures are decoded in workers: they aren't.
pub fn is_enabled() -> bool {
    false
}

/// How many pictures can be decoded at once: for the caller to decide.
pub fn concurrency() -> Option<usize> {
    None
}

/// Decodes a picture at `target`. Blocks until it's done: call it from a
/// background task.
pub fn decode_image(bytes: &[u8], target: DecodeTarget) -> Result<DecodedImage, DecodeError> {
    crate::decode_image(bytes, target)
}

/// Decodes a picture at `target`, wherever it's from.
pub fn decode_image_from(
    _source: &str,
    bytes: &[u8],
    target: DecodeTarget,
) -> Result<DecodedImage, DecodeError> {
    crate::decode_image(bytes, target)
}

/// Reads a picture's size.
pub fn probe_image(bytes: &[u8]) -> Result<ImageInfo, DecodeError> {
    crate::probe_image(bytes)
}

/// Reads a picture's size, wherever it's from.
pub fn probe_image_from(_source: &str, bytes: &[u8]) -> Result<ImageInfo, DecodeError> {
    crate::probe_image(bytes)
}

/// The source a file's pictures belong to: its folder.
pub fn source_of(path: &std::path::Path) -> String {
    path.parent()
        .map(|folder| folder.to_string_lossy().into_owned())
        .unwrap_or_default()
}
