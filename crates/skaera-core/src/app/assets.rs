use crate::{DevicePixels, Pixels, Result, SharedString, Size, size};
use smallvec::SmallVec;

use image::{Delay, Frame};
use std::{
    borrow::Cow,
    fmt,
    hash::Hash,
    sync::atomic::{AtomicUsize, Ordering::SeqCst},
};

/// A source of assets for this app to use.
pub trait AssetSource: 'static + Send + Sync {
    /// Load the given asset from the source path.
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>>;

    /// List the assets at the given path.
    fn list(&self, path: &str) -> Result<Vec<SharedString>>;
}

impl AssetSource for () {
    fn load(&self, _path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(None)
    }

    fn list(&self, _path: &str) -> Result<Vec<SharedString>> {
        Ok(vec![])
    }
}

/// A unique identifier for the image cache
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ImageId(pub usize);

/// A frame of a picture: an atlas key.
#[derive(PartialEq, Eq, Hash, Clone)]
pub struct RenderImageParams {
    pub(crate) image_id: ImageId,
    pub(crate) frame_index: usize,
    /// The HDR frame rather than the 8-bit one.
    pub(crate) hdr: bool,
}

/// A cached and processed image, in BGRA format, and for an HDR picture
/// its frames in 16-bit float too.
pub struct RenderImage {
    /// The ID associated with this image
    pub id: ImageId,
    /// The scale factor of this image on render: its decoded width over the
    /// width it lays out at. Below 1 for a picture decoded smaller than its
    /// own size, 2 for an SVG drawn at twice its size.
    pub(crate) scale_factor: f32,
    data: SmallVec<[Frame; 1]>,
    pub(crate) surface: Option<crate::platform::SurfaceSource>,
    color_space: crate::ImageColorSpace,
    /// An HDR picture's frames at full brightness, drawn instead of
    /// `data` in windows on an HDR display (`docs/hdr.md`).
    hdr: Option<crate::HdrFrames>,
}

impl PartialEq for RenderImage {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for RenderImage {}

impl RenderImage {
    /// What the atlas knows its first frame by.
    pub(crate) fn key(&self) -> crate::AtlasKey {
        let (image_id, frame_index, hdr) = (self.id, 0, false);
        RenderImageParams {
            image_id,
            frame_index,
            hdr,
        }
        .into()
    }

    /// Create a new image from the given data.
    pub fn new(data: impl Into<SmallVec<[Frame; 1]>>) -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

        Self {
            id: ImageId(NEXT_ID.fetch_add(1, SeqCst)),
            scale_factor: 1.0,
            data: data.into(),
            surface: None,
            color_space: crate::ImageColorSpace::Srgb,
            hdr: None,
        }
    }

    /// An already rendered external image. It has one frame and no CPU
    /// bytes. Image layout, fit, opacity and clipping work as for sprites.
    pub fn from_shared_frame(frame: crate::SharedImage) -> Self {
        let mut image = Self::new(SmallVec::new());
        if frame.descriptor().hdr_peak.is_some() {
            image.color_space = crate::ImageColorSpace::LinearExtended;
        }
        image.surface = Some(crate::platform::SurfaceSource::Shared(frame));
        image
    }

    /// A direct-write RGBA8 or linear BT.2020 RGBA32Float frame. The renderer owns its buffer and
    /// samples it directly, bypassing the CPU sprite atlas.
    pub fn from_mapped_frame(frame: crate::MappedFrame) -> Self {
        let mut image = Self::new(SmallVec::new());
        if frame.hdr_peak().is_some() {
            image.color_space = crate::ImageColorSpace::LinearExtended;
        }
        image.surface = Some(crate::platform::SurfaceSource::Mapped(frame));
        image
    }

    /// An image decoded at `scale_factor` times the size it lays out at.
    /// HDR frames must match `data` frame for frame, in size too.
    pub(crate) fn decoded(
        data: SmallVec<[Frame; 1]>,
        scale_factor: f32,
        color_space: crate::ImageColorSpace,
        hdr: Option<crate::HdrFrames>,
    ) -> Self {
        let mut image = Self::new(data);
        image.scale_factor = scale_factor;
        image.color_space = color_space;
        image.hdr = hdr.filter(|hdr| {
            hdr.frames.len() == image.data.len()
                && hdr.frames.iter().zip(&image.data).all(|(hdr, frame)| {
                    (hdr.width, hdr.height) == frame.buffer().dimensions()
                        && hdr.pixels.len() == hdr.width as usize * hdr.height as usize * 4
                })
        });
        image
    }

    /// The colour space the picture came in. An HDR one has HDR frames
    /// too ([`RenderImage::hdr_peak`]).
    pub fn color_space(&self) -> crate::ImageColorSpace {
        self.color_space
    }

    /// For an HDR picture, its brightest value over SDR reference white,
    /// where the renderer's tone mapping puts a display's peak; `None` for
    /// an SDR one.
    pub fn hdr_peak(&self) -> Option<f32> {
        if let Some(crate::platform::SurfaceSource::Shared(frame)) = &self.surface {
            return frame.descriptor().hdr_peak;
        }
        if let Some(crate::platform::SurfaceSource::Mapped(frame)) = &self.surface {
            return frame.hdr_peak();
        }
        self.hdr.as_ref().map(|hdr| hdr.peak)
    }

    /// A frame's HDR pixels (RGBA, 16-bit float, linear BT.2020, 1.0 at
    /// SDR reference white) as bytes, for an HDR picture.
    pub fn hdr_bytes(&self, frame_index: usize) -> Option<&[u8]> {
        self.hdr
            .as_ref()?
            .frames
            .get(frame_index)
            .map(|frame| frame.as_bytes())
    }

    /// How many bytes its frames occupy on the host. GPU-only images
    /// have no host allocation for pixel data.
    pub fn byte_size(&self) -> usize {
        self.data
            .iter()
            .map(|frame| frame.buffer().as_raw().len())
            .sum::<usize>()
            + self.hdr.as_ref().map_or(0, |hdr| {
                hdr.frames.iter().map(|frame| frame.as_bytes().len()).sum()
            })
    }

    /// Convert this image into a byte slice.
    pub fn as_bytes(&self, frame_index: usize) -> Option<&[u8]> {
        self.data
            .get(frame_index)
            .map(|frame| frame.buffer().as_raw().as_slice())
    }

    /// Get the size of this image, in pixels.
    pub fn size(&self, frame_index: usize) -> Size<DevicePixels> {
        if let Some(surface) = &self.surface {
            assert_eq!(frame_index, 0);
            let (width, height) = surface.dimensions();
            return size(width.into(), height.into());
        }
        let (width, height) = self.data[frame_index].buffer().dimensions();
        size(width.into(), height.into())
    }

    /// Get the size of this image, in pixels for display, adjusted for the scale factor.
    pub(crate) fn render_size(&self, frame_index: usize) -> Size<Pixels> {
        self.size(frame_index)
            .map(|v| (v.0 as f32 / self.scale_factor).into())
    }

    /// Get the delay of this frame from the previous
    pub fn delay(&self, frame_index: usize) -> Delay {
        if self.surface.is_some() {
            assert_eq!(frame_index, 0);
            return Delay::from_numer_denom_ms(0, 1);
        }
        self.data[frame_index].delay()
    }

    /// Get the number of frames for this image.
    pub fn frame_count(&self) -> usize {
        self.data.len() + usize::from(self.surface.is_some())
    }
}

impl fmt::Debug for RenderImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ImageData")
            .field("id", &self.id)
            .field("size", &self.size(0))
            .finish()
    }
}
