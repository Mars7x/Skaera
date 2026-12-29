//! `frames` on iOS: a window's images are its `CAMetalLayer`'s, which lends one
//! for each frame and shows it once the GPU is done.

use blade_graphics as gpu;
use raw_window_handle::HasWindowHandle;
use std::{os::fd::OwnedFd, sync::Arc};

/// The formats a window's frames come in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameFormat {
    /// 8 bits a channel, holding sRGB-encoded values: SDR.
    Bgra8,
    /// 16-bit float a channel, holding linear light: HDR. Not drawn here yet.
    Rgba16Float,
}

impl FrameFormat {
    pub const fn texture_format(self) -> gpu::TextureFormat {
        match self {
            FrameFormat::Bgra8 => gpu::TextureFormat::Bgra8Unorm,
            FrameFormat::Rgba16Float => gpu::TextureFormat::Rgba16Float,
        }
    }
}

/// One image to draw a frame into: handles, copied freely.
#[derive(Clone, Copy)]
pub struct Frame {
    texture: gpu::Texture,
    view: gpu::TextureView,
}

impl Frame {
    pub fn texture(&self) -> gpu::Texture {
        self.texture
    }
    pub fn texture_view(&self) -> gpu::TextureView {
        self.view
    }
}

/// A window's images.
pub struct Frames {
    gpu: Arc<gpu::Context>,
    surface: gpu::Surface,
    config: gpu::SurfaceConfig,
    /// The one being drawn into.
    lent: Option<gpu::Frame>,
    /// Whether a frame has been copied from yet.
    copied: bool,
}

impl Frames {
    /// Draws to `window`, a view whose layer is a `CAMetalLayer`.
    pub fn new(
        gpu: &Arc<gpu::Context>,
        config: gpu::SurfaceConfig,
        window: &impl HasWindowHandle,
    ) -> anyhow::Result<Self> {
        let surface = gpu
            .create_surface(window)
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        let mut frames = Self {
            gpu: Arc::clone(gpu),
            surface,
            config,
            lent: None,
            copied: false,
        };
        frames.configure();
        Ok(frames)
    }

    fn configure(&mut self) {
        let mut config = self.config;
        // Only where it's needed: images that are drawn to and shown, and nothing else, are
        // kept packed by the GPU, which has less to write and read.
        if self.copied {
            config.usage |= gpu::TextureUsage::COPY;
        }
        self.gpu.reconfigure_surface(&mut self.surface, config);
    }

    /// Said before a frame is taken: whether it'll be copied from, as a backdrop's blur does.
    /// Once one is, all are, rather than have new images each time a blur comes or goes.
    pub fn copied_from(&mut self, copied: bool) {
        if copied && !self.copied {
            self.copied = true;
            self.configure();
        }
    }

    /// Whether HDR (16-bit float) frames can be made: not yet.
    pub fn half_float_supported(&self) -> bool {
        false
    }

    pub fn format(&self) -> FrameFormat {
        FrameFormat::Bgra8
    }

    /// New images in `format`: there's only the one so far.
    pub fn set_format(&mut self, _format: FrameFormat) -> bool {
        false
    }

    /// The images' format and how their alpha is meant.
    pub fn info(&self) -> gpu::SurfaceInfo {
        self.surface.info()
    }

    /// A new size or transparency. Returns whether the images are new.
    pub fn reconfigure(&mut self, config: gpu::SurfaceConfig) -> bool {
        let remake = self.will_remake(config);
        self.config = config;
        if remake {
            self.configure();
        }
        remake
    }

    /// Whether `reconfigure(config)` makes new images.
    pub fn will_remake(&self, config: gpu::SurfaceConfig) -> bool {
        config != self.config
    }

    /// An image to draw into, the only one at a time.
    pub fn acquire(&mut self) -> Option<usize> {
        self.lent = self.surface.acquire_frame();
        self.lent.is_some().then_some(0)
    }

    /// The image `acquire` got.
    pub fn frame(&self, _index: usize) -> Frame {
        let lent = self.lent.as_ref().expect("a frame is drawn after it's acquired");
        Frame {
            texture: lent.texture(),
            view: lent.texture_view(),
        }
    }

    /// Has the GPU draw the frame, and the layer show it after.
    pub fn submit(
        &mut self,
        encoder: &mut gpu::CommandEncoder,
        _index: usize,
    ) -> (gpu::SyncPoint, Option<OwnedFd>) {
        if let Some(lent) = self.lent.take() {
            encoder.present(lent);
        }
        (self.gpu.submit(encoder), None)
    }

    /// Whether the frame can go on before the GPU is done: it has.
    pub fn hand_over(&self, _index: usize, _fence: Option<OwnedFd>) -> bool {
        true
    }

    pub fn finish(&mut self, _index: usize) {}

    /// The images' size in pixels: the window's, exactly.
    pub fn image_size(&self) -> (u32, u32) {
        (self.config.size.width.max(1), self.config.size.height.max(1))
    }

    pub fn destroy(&mut self) {
        self.lent = None;
        self.gpu.destroy_surface(&mut self.surface);
    }
}
