//! Pictures an app makes put on the GPU ahead of the frame that shows them,
//! as the loader does with its own.

use crate::{AtlasKey, PlatformAtlas, RenderImage, Window};
use std::sync::{Arc, Weak};

/// `image`'s one tile, if it can go in before a window draws it. An
/// animation's frames go in as each is shown, and which of an HDR picture's
/// two is wanted is for the window to say.
pub(super) fn only_tile(image: &RenderImage) -> Option<(AtlasKey, &[u8])> {
    if image.frame_count() != 1 || image.hdr_peak().is_some() || image.surface.is_some() {
        return None;
    }
    Some((image.key(), image.as_bytes(0)?))
}

/// Puts pictures an app made on a window's GPU from a background thread
/// ([`Window::image_preparer`]), so that the first frame with a large one
/// isn't held up.
#[derive(Clone)]
pub struct ImagePreparer {
    atlas: Weak<dyn PlatformAtlas>,
}

impl ImagePreparer {
    /// Puts `image` on the GPU. Blocks until it's copied: call it from a
    /// background task, with [`PreparedImage::take`] once back in the app.
    ///
    /// Animations, HDR pictures and those in shared memory are handed on as
    /// they are, to go in as they're drawn. So are all once the window has
    /// closed.
    pub fn prepare(&self, image: RenderImage) -> PreparedImage {
        if let (Some((key, bytes)), Some(atlas)) = (only_tile(&image), self.atlas.upgrade()) {
            atlas.prepare(&key, image.size(0), bytes);
        }
        PreparedImage {
            image: Some(Arc::new(image)),
            atlas: Weak::clone(&self.atlas),
        }
    }
}

/// A picture that's ready to be drawn ([`ImagePreparer::prepare`]). Dropped
/// before it's taken, as when its task is cancelled, it's off the GPU again.
#[must_use = "dropping it takes the picture off the GPU again"]
pub struct PreparedImage {
    image: Option<Arc<RenderImage>>,
    atlas: Weak<dyn PlatformAtlas>,
}

impl PreparedImage {
    /// The picture, to draw as any other. It's on the GPU until
    /// [`App::drop_image`](crate::App::drop_image).
    pub fn take(mut self) -> Arc<RenderImage> {
        self.image.take().expect("only taken here")
    }
}

impl Drop for PreparedImage {
    fn drop(&mut self) {
        if let (Some(image), Some(atlas)) = (self.image.take(), self.atlas.upgrade()) {
            // Nobody else has had it, so nothing's drawing it.
            atlas.remove(&image.key());
        }
    }
}

impl Window {
    /// What puts pictures the app makes on this window's GPU from a
    /// background thread. Ask for it here, then move it into the task.
    pub fn image_preparer(&self) -> ImagePreparer {
        ImagePreparer {
            atlas: Arc::downgrade(&self.sprite_atlas),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AtlasTile, DevicePixels, Size};
    use image::{Frame, RgbaImage};
    use std::{borrow::Cow, collections::HashSet};

    #[derive(Default)]
    struct Holds(parking_lot::Mutex<HashSet<AtlasKey>>);

    impl PlatformAtlas for Holds {
        fn get_or_insert_with<'a>(
            &self,
            key: &AtlasKey,
            build: &mut dyn FnMut() -> anyhow::Result<Option<(Size<DevicePixels>, Cow<'a, [u8]>)>>,
        ) -> anyhow::Result<Option<AtlasTile>> {
            build()?;
            self.0.lock().insert(key.clone());
            Ok(None)
        }
        fn remove(&self, key: &AtlasKey) {
            self.0.lock().remove(key);
        }
    }

    fn picture(frames: usize) -> RenderImage {
        let frame = || Frame::new(RgbaImage::new(2, 2));
        RenderImage::new((0..frames).map(|_| frame()).collect::<Vec<_>>())
    }

    #[test]
    fn a_picture_an_app_made_is_there_before_its_drawn() {
        let holds = Arc::new(Holds::default());
        let atlas: Arc<dyn PlatformAtlas> = holds.clone();
        let preparer = ImagePreparer {
            atlas: Arc::downgrade(&atlas),
        };
        let there = || holds.0.lock().len();

        // From another thread, and there still once it's taken.
        let from = preparer.clone();
        let prepared = std::thread::spawn(move || from.prepare(picture(1)));
        let image = prepared.join().unwrap().take();
        assert!(holds.0.lock().contains(&image.key()));

        // One that nobody took is out again.
        let unwanted = preparer.prepare(picture(1));
        assert_eq!(there(), 2);
        drop(unwanted);
        assert_eq!(there(), 1);

        // An animation's frames go in as they're shown.
        assert_eq!(preparer.prepare(picture(2)).take().frame_count(), 2);
        assert_eq!(there(), 1);

        // The window has closed: the picture's still good.
        drop((atlas, holds));
        assert_eq!(preparer.prepare(picture(1)).take().frame_count(), 1);
    }
}
