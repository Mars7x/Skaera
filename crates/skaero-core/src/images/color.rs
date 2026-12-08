//! Colour profiles: an image's embedded ICC profile converted to sRGB with
//! moxcms, the same colour engine the JPEG XL decoder uses.

use moxcms::{ColorProfile, DataColorSpace, Layout, Transform8BitExecutor, TransformOptions};
use parking_lot::Mutex;
use std::{
    collections::VecDeque,
    hash::{Hash, Hasher},
    sync::{Arc, LazyLock},
};

/// How many transforms are kept. Most pictures carry one of a handful of
/// profiles (sRGB, Display P3, Adobe RGB), so a few cover nearly all.
const CACHED_TRANSFORMS: usize = 8;

type Transform = Arc<Transform8BitExecutor>;

/// Recently built transforms, by a hash of their profile's bytes. Building
/// one costs more than running it over a thumbnail.
static TRANSFORMS: LazyLock<Mutex<VecDeque<(u64, Option<Transform>)>>> =
    LazyLock::new(|| Mutex::new(VecDeque::with_capacity(CACHED_TRANSFORMS)));

fn profile_hash(icc: &[u8]) -> u64 {
    let mut hasher = crate::collections::FxHasher::default();
    icc.hash(&mut hasher);
    hasher.finish()
}

/// The transform from `icc` to sRGB, or `None` when the profile can't be
/// read or isn't an RGB one (a CMYK JPEG's profile, say: the JPEG decoder
/// has already turned those pixels into RGB, so its profile no longer
/// describes them; a grey profile's tone curve is left out the same way).
fn transform_for(icc: &[u8]) -> Option<Transform> {
    let key = profile_hash(icc);
    if let Some((_, transform)) = TRANSFORMS.lock().iter().find(|(k, _)| *k == key) {
        return transform.clone();
    }
    let transform = build_transform(icc);
    let mut cache = TRANSFORMS.lock();
    if cache.len() == CACHED_TRANSFORMS {
        cache.pop_back();
    }
    cache.push_front((key, transform.clone()));
    transform
}

fn build_transform(icc: &[u8]) -> Option<Transform> {
    let source = ColorProfile::new_from_slice(icc)
        .inspect_err(|error| log::debug!("unreadable colour profile: {error}"))
        .ok()?;
    if source.color_space != DataColorSpace::Rgb {
        return None;
    }
    let srgb = ColorProfile::new_srgb();
    source
        .create_transform_8bit(
            Layout::Rgba,
            &srgb,
            Layout::Rgba,
            TransformOptions::default(),
        )
        .inspect_err(|error| log::debug!("colour profile not convertible: {error}"))
        .ok()
        .map(Arc::from)
}

/// Converts RGBA pixels from the colour space `icc` describes to sRGB, in
/// place. Alpha is kept as it is. Returns whether it converted anything.
pub(crate) fn convert_to_srgb(pixels: &mut Vec<u8>, icc: &[u8]) -> bool {
    let Some(transform) = transform_for(icc) else {
        return false;
    };
    let mut converted = vec![0; pixels.len()];
    match transform.transform(pixels, &mut converted) {
        Ok(()) => {
            *pixels = converted;
            true
        }
        Err(error) => {
            log::debug!("colour conversion failed: {error}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_p3_red_becomes_out_of_gamut_srgb_red() {
        let p3 = ColorProfile::new_display_p3().encode().unwrap();
        // Pure P3 red is redder than sRGB can show: it clips to sRGB red,
        // with green and blue pushed to (nearly) nothing.
        let mut pixels = vec![255, 0, 0, 255, 128, 128, 128, 77];
        assert!(convert_to_srgb(&mut pixels, &p3));
        assert!(pixels[0] >= 250 && pixels[1] <= 5 && pixels[2] <= 5);
        // Grey stays grey (both spaces share the white point and curve).
        let grey = &pixels[4..7];
        assert!(grey.iter().all(|c| c.abs_diff(128) <= 2), "{grey:?}");
        // Alpha is untouched.
        assert_eq!((pixels[3], pixels[7]), (255, 77));
    }

    #[test]
    fn unreadable_profiles_are_skipped() {
        let mut pixels = vec![1, 2, 3, 4];
        assert!(!convert_to_srgb(&mut pixels, b"not a profile"));
        assert_eq!(pixels, [1, 2, 3, 4]);
    }
}
