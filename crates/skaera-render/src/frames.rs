//! The images a window is drawn into, handed to the compositor without
//! Vulkan's window surface, which works only through libwayland-client.
//!
//! Each frame is drawn into one of three images. Where the GPU can export
//! them, they're dma-bufs the compositor reads directly (`zwp_linux_dmabuf_v1`);
//! otherwise each frame is copied out to memory the window shares with the
//! compositor (`wl_shm`). An image the compositor still holds isn't drawn
//! into again until it lets it go.

use blade_graphics as gpu;
use skaera_core::Later;
use std::sync::Arc;

/// How many images a window rotates through.
pub const FRAMES: usize = 3;

/// How frames reach the compositor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sharing {
    /// The images themselves, as dma-bufs.
    DmaBuf,
    /// A copy of each frame, in shared memory.
    Shm,
}

/// What the compositor takes frames in: the layouts (DRM format modifiers)
/// for each dma-buf format, and whether its shared memory takes 16-bit
/// float.
#[derive(Clone, Debug, Default)]
pub struct Layouts {
    /// ARGB8888 and XRGB8888: tiled layouts (linear is always taken).
    pub argb: Vec<u64>,
    pub xrgb: Vec<u64>,
    /// ABGR16161616F and XBGR16161616F, for HDR frames: every layout the
    /// compositor lists, linear (0) only if it lists it.
    pub abgr16f: Vec<u64>,
    pub xbgr16f: Vec<u64>,
    /// `wl_shm` lists both ABGR16161616F and XBGR16161616F.
    pub shm_half_float: bool,
}

/// DRM's linear layout.
const LINEAR: u64 = 0;

/// Images are made in steps of this many pixels each way.
pub const SIZE_STEP: u32 = 128;

/// The images' size for frames of `size`: rounded up to `SIZE_STEP`.
fn image_size(size: gpu::Extent) -> gpu::Extent {
    let step = |v: u32| v.max(1).next_multiple_of(SIZE_STEP);
    gpu::Extent {
        width: step(size.width),
        height: step(size.height),
        depth: 1,
    }
}

/// The formats a window's frames come in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameFormat {
    /// 8 bits a channel, blue first in memory (Wayland's ARGB8888 and
    /// XRGB8888), holding sRGB-encoded values: SDR. Plain UNORM, as the
    /// swapchain's was: Skaera's shaders write sRGB values themselves.
    Bgra8,
    /// 16-bit float a channel, red first (ABGR16161616F and XBGR16161616F),
    /// holding linear light: HDR, described to the compositor through
    /// colour management (`docs/hdr.md`).
    Rgba16Float,
}

impl FrameFormat {
    pub const fn texture_format(self) -> gpu::TextureFormat {
        match self {
            FrameFormat::Bgra8 => gpu::TextureFormat::Bgra8Unorm,
            FrameFormat::Rgba16Float => gpu::TextureFormat::Rgba16Float,
        }
    }

    pub fn bytes_per_pixel(self) -> u32 {
        match self {
            FrameFormat::Bgra8 => 4,
            FrameFormat::Rgba16Float => 8,
        }
    }

    /// The DRM fourcc (and `wl_shm` format, past the first two) of a frame
    /// with alpha (`transparent`) or without.
    pub fn drm_format(self, transparent: bool) -> u32 {
        match (self, transparent) {
            (FrameFormat::Bgra8, true) => ARGB8888,
            (FrameFormat::Bgra8, false) => XRGB8888,
            (FrameFormat::Rgba16Float, true) => ABGR16161616F,
            (FrameFormat::Rgba16Float, false) => XBGR16161616F,
        }
    }
}

/// DRM fourccs.
pub const ARGB8888: u32 = 0x3432_5241;
pub const XRGB8888: u32 = 0x3432_5258;
pub const ABGR16161616F: u32 = 0x4834_4241;
pub const XBGR16161616F: u32 = 0x4834_4258;

/// Whether HDR (16-bit float) frames can be shared, as `sharing` shares
/// them: the compositor takes the format both with and without alpha, in a
/// layout the GPU can draw and export (one of `gpu_tiled`, or linear where
/// `gpu_linear`).
pub fn half_float_frames(
    sharing: Sharing,
    compositor: &Layouts,
    gpu_tiled: &[u64],
    gpu_linear: bool,
) -> bool {
    match sharing {
        Sharing::Shm => compositor.shm_half_float,
        Sharing::DmaBuf => [&compositor.abgr16f, &compositor.xbgr16f]
            .iter()
            .all(|taken| {
                taken.iter().any(|&layout| {
                    if layout == LINEAR {
                        gpu_linear
                    } else {
                        gpu_tiled.contains(&layout)
                    }
                })
            }),
    }
}

/// One image to draw a frame into: handles, copied freely.
#[derive(Clone, Copy)]
pub struct Frame {
    texture: gpu::Texture,
    view: gpu::TextureView,
    /// Where an shm frame is copied out to.
    readback: Option<gpu::Buffer>,
}

impl Frame {
    pub fn texture(&self) -> gpu::Texture {
        self.texture
    }
    pub fn texture_view(&self) -> gpu::TextureView {
        self.view
    }
}

/// A frame drawn and ready to show: which image, from which set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drawn {
    pub index: usize,
    pub generation: u64,
}

/// Which images are free: the compositor holds those it was given until it
/// lets them go, and the one drawn last waits to be shown.
#[derive(Debug, Default)]
pub struct Rotation {
    /// Images the compositor holds.
    held: [bool; FRAMES],
    /// The image drawn last, not yet shown.
    drawn: Option<usize>,
    /// Counts each new set of images, or new size of the same images, so
    /// buffers made for an old one are recognised.
    generation: u64,
    /// The generation the images themselves were made in: a release of a
    /// buffer from then on is of these images.
    images_since: u64,
    /// A frame was due while the compositor held every image.
    skipped: bool,
}

impl Rotation {
    /// A new set of images, all free.
    pub fn renew(&mut self) {
        self.held = [false; FRAMES];
        self.drawn = None;
        self.generation += 1;
        self.images_since = self.generation;
    }

    /// The same images at a new size: buffers must be made again, but the
    /// compositor still holds what it holds, and its releases of the old
    /// buffers still count. A frame drawn at the old size isn't shown.
    pub fn resize(&mut self) {
        self.drawn = None;
        self.generation += 1;
    }

    /// An image free to draw into, or None while the compositor holds all
    /// (noted, so the frame is drawn once one comes back).
    pub fn acquire(&mut self) -> Option<usize> {
        let free = (0..FRAMES).find(|&i| !self.held[i] && self.drawn != Some(i));
        self.skipped = free.is_none();
        free
    }

    /// Notes that `index` is drawn, the GPU done with it.
    pub fn finish(&mut self, index: usize) {
        self.drawn = Some(index);
    }

    /// The frame drawn last, to show; from here the compositor holds it.
    pub fn take_drawn(&mut self) -> Option<Drawn> {
        let index = self.drawn.take()?;
        self.held[index] = true;
        Some(Drawn {
            index,
            generation: self.generation,
        })
    }

    /// The compositor let go of an image. True when a frame was skipped
    /// for want of one, and should be drawn now.
    pub fn release(&mut self, index: usize, generation: u64) -> bool {
        if generation >= self.images_since && generation <= self.generation && index < FRAMES {
            self.held[index] = false;
        }
        std::mem::take(&mut self.skipped)
    }

    #[cfg(test)]
    fn generation(&self) -> u64 {
        self.generation
    }
}

/// A window's images.
pub struct Frames {
    gpu: Arc<gpu::Context>,
    /// Its size is the frames' visible size (`size`).
    config: gpu::SurfaceConfig,
    /// The images' size: the visible size rounded up (`image_size`).
    image_size: gpu::Extent,
    sharing: Sharing,
    format: FrameFormat,
    /// The images made so far, each on a thread of its own: a big window's
    /// takes 5 ms. There's one until it's shown, and another is made then
    /// (`take_drawn`), so a window that's drawn once keeps to two.
    frames: Vec<Later<Frame>>,
    rotation: Rotation,
    /// The compositor's tiled layouts, and those of them the GPU can draw
    /// into and share.
    layouts: Layouts,
    /// Whether HDR frames can be made and shared (`half_float_frames`).
    half_float: bool,
}

impl Frames {
    pub fn new(
        gpu: &Arc<gpu::Context>,
        config: gpu::SurfaceConfig,
        sharing: Sharing,
        compositor: Layouts,
    ) -> Self {
        let dma_buf = sharing == Sharing::DmaBuf;
        let half_float_format = FrameFormat::Rgba16Float.texture_format();
        let gpu_tiled_half = if dma_buf {
            gpu.dma_buf_modifiers(half_float_format)
        } else {
            Vec::new()
        };
        let half_float = half_float_frames(
            sharing,
            &compositor,
            &gpu_tiled_half,
            dma_buf && gpu.dma_buf_linear_supported(half_float_format),
        );
        // Tiled layouts both the GPU and the compositor take, unless asked
        // for linear frames (`SKAERA_LINEAR_FRAMES`).
        let layouts = if dma_buf && std::env::var_os("SKAERA_LINEAR_FRAMES").is_none() {
            let gpu_layouts = gpu.dma_buf_modifiers(FrameFormat::Bgra8.texture_format());
            let shared = |gpu_layouts: &[u64], wanted: &[u64]| -> Vec<u64> {
                gpu_layouts
                    .iter()
                    .copied()
                    .filter(|m| *m != LINEAR && wanted.contains(m))
                    .collect()
            };
            Layouts {
                argb: shared(&gpu_layouts, &compositor.argb),
                xrgb: shared(&gpu_layouts, &compositor.xrgb),
                abgr16f: shared(&gpu_tiled_half, &compositor.abgr16f),
                xbgr16f: shared(&gpu_tiled_half, &compositor.xbgr16f),
                shm_half_float: compositor.shm_half_float,
            }
        } else {
            Layouts::default()
        };
        let mut frames = Self {
            gpu: Arc::clone(gpu),
            config,
            image_size: image_size(config.size),
            sharing,
            format: FrameFormat::Bgra8,
            frames: Vec::new(),
            rotation: Rotation::default(),
            layouts,
            half_float,
        };
        frames.create();
        frames
    }

    /// Whether HDR (16-bit float) frames can be made and shared here.
    pub fn half_float_supported(&self) -> bool {
        self.half_float
    }

    pub fn format(&self) -> FrameFormat {
        self.format
    }

    /// New images in `format`, if it's not the current one. Returns
    /// whether it changed.
    pub fn set_format(&mut self, format: FrameFormat) -> bool {
        if format == self.format || (format == FrameFormat::Rgba16Float && !self.half_float) {
            return false;
        }
        self.format = format;
        self.destroy_frames();
        self.create();
        true
    }

    fn create(&mut self) {
        self.image_size = image_size(self.config.size);
        self.rotation.renew();
        self.start_image();
    }

    /// Starts making the next image, if there's one to make yet.
    fn start_image(&mut self) {
        if self.frames.len() == FRAMES {
            return;
        }
        let gpu = Arc::clone(&self.gpu);
        let size = self.image_size;
        let dma_buf = self.sharing == Sharing::DmaBuf;
        let format = self.format.texture_format();
        let bytes_per_pixel = self.format.bytes_per_pixel();
        // A tiled layout where both sides take one, else linear.
        let tiled = match (self.format, self.config.transparent) {
            (FrameFormat::Bgra8, true) => &self.layouts.argb,
            (FrameFormat::Bgra8, false) => &self.layouts.xrgb,
            (FrameFormat::Rgba16Float, true) => &self.layouts.abgr16f,
            (FrameFormat::Rgba16Float, false) => &self.layouts.xbgr16f,
        };
        let tiled = tiled.clone();
        let make = move || {
            let desc = || gpu::TextureDesc {
                name: "window frame",
                format,
                size,
                array_layer_count: 1,
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                usage: gpu::TextureUsage::TARGET | gpu::TextureUsage::COPY,
                external: dma_buf.then_some(gpu::ExternalMemorySource::Dma(None)),
            };
            let texture = (dma_buf && !tiled.is_empty())
                .then(|| gpu.create_dma_buf_texture(desc(), &tiled))
                .flatten()
                .unwrap_or_else(|| gpu.create_texture(desc()));
            let view = gpu.create_texture_view(
                texture,
                gpu::TextureViewDesc {
                    name: "window frame",
                    format,
                    dimension: gpu::ViewDimension::D2,
                    subresources: &Default::default(),
                },
            );
            let readback = (!dma_buf).then(|| {
                gpu.create_buffer(gpu::BufferDesc {
                    name: "window frame readback",
                    size: u64::from(size.width)
                        * u64::from(size.height)
                        * u64::from(bytes_per_pixel),
                    memory: gpu::Memory::Download,
                })
            });
            Frame {
                texture,
                view,
                readback,
            }
        };
        self.frames.push(Later::new("skaera frame", make));
    }

    fn destroy_frames(&mut self) {
        for frame in std::mem::take(&mut self.frames) {
            let frame = frame.take();
            if self.sharing == Sharing::DmaBuf
                && let Some((fd, ..)) = self.gpu.dma_buf_layout(frame.texture)
            {
                // The exported descriptor is ours to close.
                drop(unsafe { <std::os::fd::OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(fd) });
            }
            self.gpu.destroy_texture_view(frame.view);
            self.gpu.destroy_texture(frame.texture);
            if let Some(buffer) = frame.readback {
                self.gpu.destroy_buffer(buffer);
            }
        }
    }

    /// The images' format and how their alpha is meant.
    pub fn info(&self) -> gpu::SurfaceInfo {
        gpu::SurfaceInfo {
            format: self.format.texture_format(),
            alpha: if self.config.transparent {
                gpu::AlphaMode::PreMultiplied
            } else {
                gpu::AlphaMode::Ignored
            },
        }
    }

    /// A new size or transparency: new images, unless only the size
    /// changed and the images (`image_size`) still fit it, when they're
    /// kept and only `size` and the buffers' generation change. Returns
    /// whether the images were made again; the GPU must be done with the
    /// old ones first when they are (`will_remake`).
    pub fn reconfigure(&mut self, config: gpu::SurfaceConfig) -> bool {
        let remake = self.will_remake(config);
        self.config = config;
        if remake {
            self.destroy_frames();
            self.create();
        } else {
            self.rotation.resize();
        }
        remake
    }

    /// Whether `reconfigure(config)` makes new images.
    pub fn will_remake(&self, config: gpu::SurfaceConfig) -> bool {
        config.transparent != self.config.transparent || image_size(config.size) != self.image_size
    }

    /// An image free to draw into (see `Rotation::acquire`).
    pub fn acquire(&mut self) -> Option<usize> {
        let index = self.rotation.acquire()?;
        // The lowest that's free, so at most the next there is to make.
        if index == self.frames.len() {
            self.start_image();
        }
        Some(index)
    }

    pub fn frame(&self, index: usize) -> Frame {
        *self.frames[index].get()
    }

    /// Records copying an shm frame out to memory, after it's drawn.
    fn record_readback(&self, encoder: &mut gpu::CommandEncoder, index: usize) {
        let frame = self.frame(index);
        let Some(buffer) = frame.readback else {
            return;
        };
        let size = gpu::Extent {
            width: self.config.size.width.max(1),
            height: self.config.size.height.max(1),
            depth: 1,
        };
        let mut transfer = encoder.transfer("window frame readback");
        transfer.copy_texture_to_buffer(
            frame.texture.into(),
            buffer.into(),
            size.width * self.format.bytes_per_pixel(),
            size,
        );
    }

    /// Has the GPU draw the frame, copying an shm frame out to memory after.
    /// A dma-buf frame's drawing also comes back as a sync file.
    pub fn submit(
        &mut self,
        encoder: &mut gpu::CommandEncoder,
        index: usize,
    ) -> (gpu::SyncPoint, Option<std::os::fd::OwnedFd>) {
        self.record_readback(encoder, index);
        if self.sharing == Sharing::DmaBuf {
            self.gpu.submit_with_sync_file(encoder)
        } else {
            (self.gpu.submit(encoder), None)
        }
    }

    /// Whether the compositor can have the frame before the GPU is done with
    /// it: with the drawing's sync file attached to the dma-buf, it waits for
    /// that itself.
    pub fn hand_over(&self, index: usize, fence: Option<std::os::fd::OwnedFd>) -> bool {
        fence.is_some_and(|fence| self.attach_fence(index, fence))
    }

    /// Notes that `index` is drawn, the GPU done with it.
    pub fn finish(&mut self, index: usize) {
        self.rotation.finish(index);
    }

    /// The frame drawn last, to show (see `Rotation::take_drawn`).
    pub fn take_drawn(&mut self) -> Option<Drawn> {
        let drawn = self.rotation.take_drawn()?;
        if drawn.index + 1 == self.frames.len() {
            // All there are may be held when the next frame is drawn.
            self.start_image();
        }
        Some(drawn)
    }

    /// How many images there are, made or being made.
    #[cfg(test)]
    pub fn images(&self) -> usize {
        self.frames.len()
    }

    /// The compositor let go of an image (see `Rotation::release`).
    pub fn release(&mut self, index: usize, generation: u64) -> bool {
        self.rotation.release(index, generation)
    }

    pub fn sharing(&self) -> Sharing {
        self.sharing
    }

    /// The frames' visible size in pixels: the window's, exactly. The
    /// compositor's buffers are this size (an shm frame's pixels are
    /// packed at it); the images may be bigger (`image_size`).
    pub fn size(&self) -> (u32, u32) {
        (self.config.size.width.max(1), self.config.size.height.max(1))
    }

    /// The images' own size in pixels: the visible size rounded up to
    /// `SIZE_STEP`, so a window resized a pixel at a time makes new images
    /// only each `SIZE_STEP` pixels. A dma-buf's frame is its top left
    /// `size()`, with the image's row pitch (`dma_buf`).
    pub fn image_size(&self) -> (u32, u32) {
        (self.image_size.width, self.image_size.height)
    }

    pub fn transparent(&self) -> bool {
        self.config.transparent
    }

    /// A dma-buf image's layout: its DRM format modifier, 0 for linear.
    pub fn modifier(&self, index: usize) -> u64 {
        self.gpu.dma_buf_modifier(self.frame(index).texture)
    }

    /// A dma-buf image's descriptor, the offset of its pixels and its row
    /// pitch in bytes.
    pub fn dma_buf(&self, index: usize) -> Option<(std::os::fd::BorrowedFd<'_>, u32, u32)> {
        let (fd, offset, stride) = self.gpu.dma_buf_layout(self.frame(index).texture)?;
        // The descriptor lives as long as the image.
        let fd = unsafe { std::os::fd::BorrowedFd::borrow_raw(fd) };
        Some((fd, offset as u32, stride as u32))
    }

    /// Makes `fence` (the frame's drawing, as a sync file) part of the
    /// image's dma-buf, so whoever reads it waits for the GPU to finish,
    /// as a Vulkan swapchain image's reader would. False where the kernel
    /// can't (before Linux 6.0), when the CPU has to wait instead.
    fn attach_fence(&self, index: usize, fence: std::os::fd::OwnedFd) -> bool {
        use std::os::fd::AsRawFd;
        let Some((dma_buf, ..)) = self.dma_buf(index) else {
            return false;
        };
        #[repr(C)]
        struct ImportSyncFile {
            flags: u32,
            fd: i32,
        }
        // DMA_BUF_IOCTL_IMPORT_SYNC_FILE, as a write: readers wait for it.
        const IMPORT_SYNC_FILE: libc::c_ulong = 0x4008_6203;
        const SYNC_WRITE: u32 = 2;
        let mut arg = ImportSyncFile {
            flags: SYNC_WRITE,
            fd: fence.as_raw_fd(),
        };
        let ret = unsafe { libc::ioctl(dma_buf.as_raw_fd(), IMPORT_SYNC_FILE, &mut arg) };
        ret == 0
    }

    /// An shm frame's pixels, rows packed tightly, once drawn.
    pub fn pixels(&self, index: usize) -> Option<&[u8]> {
        let buffer = self.frame(index).readback?;
        let (width, height) = self.size();
        let len = width as usize * height as usize * self.format.bytes_per_pixel() as usize;
        // Shared memory stays mapped for the buffer's life.
        Some(unsafe { std::slice::from_raw_parts(buffer.data(), len) })
    }

    pub fn destroy(&mut self) {
        self.destroy_frames();
    }
}

#[cfg(test)]
mod tests {
    use super::{Drawn, FRAMES, Layouts, Rotation, Sharing, half_float_frames};

    #[test]
    fn hdr_frames_need_both_formats_in_a_layout_both_sides_take() {
        const TILED: u64 = 0x0200_0000_0000_0001;
        const OTHER: u64 = 0x0200_0000_0000_0002;
        let mutter = Layouts {
            abgr16f: vec![0, TILED],
            xbgr16f: vec![0, TILED],
            shm_half_float: true,
            ..Default::default()
        };
        // A tiled layout both take, or linear where the GPU can.
        assert!(half_float_frames(Sharing::DmaBuf, &mutter, &[TILED], false));
        assert!(half_float_frames(Sharing::DmaBuf, &mutter, &[], true));
        assert!(!half_float_frames(
            Sharing::DmaBuf,
            &mutter,
            &[OTHER],
            false
        ));
        // Only with alpha isn't enough: opaque windows need XBGR too.
        let alpha_only = Layouts {
            abgr16f: vec![0],
            ..Default::default()
        };
        assert!(!half_float_frames(Sharing::DmaBuf, &alpha_only, &[], true));
        // Linear only when the compositor lists it.
        let tiled_only = Layouts {
            abgr16f: vec![TILED],
            xbgr16f: vec![TILED],
            ..Default::default()
        };
        assert!(!half_float_frames(Sharing::DmaBuf, &tiled_only, &[], true));
        // Shared memory: whatever `wl_shm` lists.
        assert!(half_float_frames(Sharing::Shm, &mutter, &[], false));
        assert!(!half_float_frames(
            Sharing::Shm,
            &tiled_only,
            &[TILED],
            true
        ));
    }

    #[test]
    fn images_rotate_and_wait_for_the_compositor() {
        let mut r = Rotation::default();
        r.renew();
        let g = r.generation();
        // Draw and show each image in turn: the compositor holds them all.
        for expected in 0..FRAMES {
            let i = r.acquire().unwrap();
            assert_eq!(i, expected);
            r.finish(i);
            assert_eq!(r.take_drawn(), Some(Drawn { index: i, generation: g }));
        }
        // None free: the frame is skipped, and drawn once one comes back.
        assert_eq!(r.acquire(), None);
        assert!(r.release(1, g));
        assert_eq!(r.acquire(), Some(1));
        // A release for an old set of images frees nothing.
        r.renew();
        let new = r.generation();
        for _ in 0..FRAMES {
            let i = r.acquire().unwrap();
            r.finish(i);
            r.take_drawn();
        }
        assert!(!r.release(0, g));
        assert_eq!(r.acquire(), None);
        r.release(2, new);
        assert_eq!(r.acquire(), Some(2));
    }

    #[test]
    fn a_resize_within_the_images_keeps_what_the_compositor_holds() {
        let mut r = Rotation::default();
        r.renew();
        let old = r.generation();
        let i = r.acquire().unwrap();
        r.finish(i);
        r.take_drawn();
        let j = r.acquire().unwrap();
        r.finish(j);
        r.resize();
        // New buffers; the frame drawn at the old size isn't shown.
        assert_ne!(r.generation(), old);
        assert_eq!(r.take_drawn(), None);
        // The image the compositor holds stays held, and its release of
        // the old buffer frees it.
        assert_ne!(r.acquire(), Some(i));
        for _ in 0..FRAMES - 1 {
            let k = r.acquire().unwrap();
            r.finish(k);
            r.take_drawn();
        }
        assert_eq!(r.acquire(), None);
        r.release(i, old);
        assert_eq!(r.acquire(), Some(i));
        // Once the images are made again, an old release frees nothing.
        r.renew();
        let new = r.generation();
        for _ in 0..FRAMES {
            let k = r.acquire().unwrap();
            r.finish(k);
            r.take_drawn();
        }
        r.release(0, old);
        assert_eq!(r.acquire(), None);
        r.release(1, new);
        assert_eq!(r.acquire(), Some(1));
    }

    #[test]
    fn images_grow_in_steps() {
        let extent = |width, height| super::gpu::Extent {
            width,
            height,
            depth: 1,
        };
        assert_eq!(super::image_size(extent(1, 0)), extent(128, 128));
        assert_eq!(super::image_size(extent(1920, 1081)), extent(1920, 1152));
    }

    #[test]
    fn a_drawn_image_is_not_drawn_over_before_it_is_shown() {
        let mut r = Rotation::default();
        r.renew();
        let first = r.acquire().unwrap();
        r.finish(first);
        assert_ne!(r.acquire(), Some(first));
    }
}
