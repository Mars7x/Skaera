//! Aera: the images a window is drawn into, handed to the compositor without
//! Vulkan's window surface, which works only through libwayland-client.
//!
//! Each frame is drawn into one of three images. Where the GPU can export
//! them, they're dma-bufs the compositor reads directly (`zwp_linux_dmabuf_v1`);
//! otherwise each frame is copied out to memory the window shares with the
//! compositor (`wl_shm`). An image the compositor still holds isn't drawn
//! into again until it lets it go.

use blade_graphics as gpu;
use std::sync::Arc;

/// How many images a window rotates through.
pub(crate) const FRAMES: usize = 3;

/// How frames reach the compositor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sharing {
    /// The images themselves, as dma-bufs.
    DmaBuf,
    /// A copy of each frame, in shared memory.
    Shm,
}

/// The tiled layouts (DRM format modifiers) the compositor takes dma-bufs
/// in, for ARGB8888 and XRGB8888 frames; linear is always taken.
#[derive(Clone, Debug, Default)]
pub(crate) struct Layouts {
    pub argb: Vec<u64>,
    pub xrgb: Vec<u64>,
}

/// One image to draw a frame into: handles, copied freely.
#[derive(Clone, Copy)]
pub(crate) struct Frame {
    texture: gpu::Texture,
    view: gpu::TextureView,
    /// Where an shm frame is copied out to.
    readback: Option<gpu::Buffer>,
}

impl Frame {
    pub(crate) fn texture(&self) -> gpu::Texture {
        self.texture
    }
    pub(crate) fn texture_view(&self) -> gpu::TextureView {
        self.view
    }
}

/// A frame drawn and ready to show: which image, from which set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Drawn {
    pub index: usize,
    pub generation: u64,
}

/// Which images are free: the compositor holds those it was given until it
/// lets them go, and the one drawn last waits to be shown.
#[derive(Debug, Default)]
pub(crate) struct Rotation {
    /// Images the compositor holds.
    held: [bool; FRAMES],
    /// The image drawn last, not yet shown.
    drawn: Option<usize>,
    /// Counts each new set of images, so buffers made for an old set are
    /// recognised.
    generation: u64,
    /// A frame was due while the compositor held every image.
    skipped: bool,
}

impl Rotation {
    /// A new set of images, all free.
    pub(crate) fn renew(&mut self) {
        self.held = [false; FRAMES];
        self.drawn = None;
        self.generation += 1;
    }

    /// An image free to draw into, or None while the compositor holds all
    /// (noted, so the frame is drawn once one comes back).
    pub(crate) fn acquire(&mut self) -> Option<usize> {
        let free = (0..FRAMES).find(|&i| !self.held[i] && self.drawn != Some(i));
        self.skipped = free.is_none();
        free
    }

    /// Notes that `index` is drawn, the GPU done with it.
    pub(crate) fn finish(&mut self, index: usize) {
        self.drawn = Some(index);
    }

    /// The frame drawn last, to show; from here the compositor holds it.
    pub(crate) fn take_drawn(&mut self) -> Option<Drawn> {
        let index = self.drawn.take()?;
        self.held[index] = true;
        Some(Drawn {
            index,
            generation: self.generation,
        })
    }

    /// The compositor let go of an image. True when a frame was skipped
    /// for want of one, and should be drawn now.
    pub(crate) fn release(&mut self, index: usize, generation: u64) -> bool {
        if generation == self.generation && index < FRAMES {
            self.held[index] = false;
        }
        std::mem::take(&mut self.skipped)
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }
}

/// A window's images.
pub(crate) struct Frames {
    gpu: Arc<gpu::Context>,
    config: gpu::SurfaceConfig,
    sharing: Sharing,
    frames: Vec<Frame>,
    rotation: Rotation,
    /// The compositor's tiled layouts, and those of them the GPU can draw
    /// into and share.
    layouts: Layouts,
}

/// The images' format: 8 bits a channel, blue first in memory, as Wayland's
/// ARGB8888 and XRGB8888 are. Plain UNORM, as the swapchain's was: Skaero's
/// shaders already write sRGB values.
const FORMAT: gpu::TextureFormat = gpu::TextureFormat::Bgra8Unorm;

impl Frames {
    pub(crate) fn new(
        gpu: &Arc<gpu::Context>,
        config: gpu::SurfaceConfig,
        sharing: Sharing,
        compositor: Layouts,
    ) -> Self {
        // Tiled layouts both the GPU and the compositor take, unless asked
        // for linear frames (`SKAERO_LINEAR_FRAMES`).
        let layouts = if sharing == Sharing::DmaBuf
            && std::env::var_os("SKAERO_LINEAR_FRAMES").is_none()
        {
            let gpu_layouts = gpu.dma_buf_modifiers(FORMAT);
            let shared = |wanted: &[u64]| -> Vec<u64> {
                gpu_layouts
                    .iter()
                    .copied()
                    .filter(|m| wanted.contains(m))
                    .collect()
            };
            Layouts {
                argb: shared(&compositor.argb),
                xrgb: shared(&compositor.xrgb),
            }
        } else {
            Layouts::default()
        };
        let mut frames = Self {
            gpu: Arc::clone(gpu),
            config,
            sharing,
            frames: Vec::new(),
            rotation: Rotation::default(),
            layouts,
        };
        frames.create();
        frames
    }

    fn create(&mut self) {
        let size = gpu::Extent {
            width: self.config.size.width.max(1),
            height: self.config.size.height.max(1),
            depth: 1,
        };
        let dma_buf = self.sharing == Sharing::DmaBuf;
        for i in 0..FRAMES {
            let desc = || gpu::TextureDesc {
                name: "window frame",
                format: FORMAT,
                size,
                array_layer_count: 1,
                mip_level_count: 1,
                sample_count: 1,
                dimension: gpu::TextureDimension::D2,
                usage: gpu::TextureUsage::TARGET | gpu::TextureUsage::COPY,
                external: dma_buf.then_some(gpu::ExternalMemorySource::Dma(None)),
            };
            // A tiled layout where both sides take one, else linear.
            let tiled = if self.config.transparent {
                &self.layouts.argb
            } else {
                &self.layouts.xrgb
            };
            let texture = (dma_buf && !tiled.is_empty())
                .then(|| self.gpu.create_dma_buf_texture(desc(), tiled))
                .flatten()
                .unwrap_or_else(|| self.gpu.create_texture(desc()));
            let view = self.gpu.create_texture_view(
                texture,
                gpu::TextureViewDesc {
                    name: "window frame",
                    format: FORMAT,
                    dimension: gpu::ViewDimension::D2,
                    subresources: &Default::default(),
                },
            );
            let readback = (!dma_buf).then(|| {
                self.gpu.create_buffer(gpu::BufferDesc {
                    name: "window frame readback",
                    size: u64::from(size.width) * u64::from(size.height) * 4,
                    memory: gpu::Memory::Shared,
                })
            });
            self.frames.push(Frame {
                texture,
                view,
                readback,
            });
            let _ = i;
        }
        self.rotation.renew();
    }

    fn destroy_frames(&mut self) {
        for frame in self.frames.drain(..) {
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
    pub(crate) fn info(&self) -> gpu::SurfaceInfo {
        gpu::SurfaceInfo {
            format: FORMAT,
            alpha: if self.config.transparent {
                gpu::AlphaMode::PreMultiplied
            } else {
                gpu::AlphaMode::Ignored
            },
        }
    }

    /// New images for a new size or transparency.
    pub(crate) fn reconfigure(&mut self, config: gpu::SurfaceConfig) {
        self.config = config;
        self.destroy_frames();
        self.create();
    }

    /// An image free to draw into (see `Rotation::acquire`).
    pub(crate) fn acquire(&mut self) -> Option<usize> {
        self.rotation.acquire()
    }

    pub(crate) fn frame(&self, index: usize) -> Frame {
        self.frames[index]
    }

    /// Records copying an shm frame out to memory, after it's drawn.
    pub(crate) fn record_readback(&self, encoder: &mut gpu::CommandEncoder, index: usize) {
        let frame = &self.frames[index];
        let Some(buffer) = frame.readback else {
            return;
        };
        let size = gpu::Extent {
            width: self.config.size.width.max(1),
            height: self.config.size.height.max(1),
            depth: 1,
        };
        let mut transfer = encoder.transfer("window frame readback");
        transfer.copy_texture_to_buffer(frame.texture.into(), buffer.into(), size.width * 4, size);
    }

    /// Notes that `index` is drawn, the GPU done with it.
    pub(crate) fn finish(&mut self, index: usize) {
        self.rotation.finish(index);
    }

    /// The frame drawn last, to show (see `Rotation::take_drawn`).
    pub(crate) fn take_drawn(&mut self) -> Option<Drawn> {
        self.rotation.take_drawn()
    }

    /// The compositor let go of an image (see `Rotation::release`).
    pub(crate) fn release(&mut self, index: usize, generation: u64) -> bool {
        self.rotation.release(index, generation)
    }

    pub(crate) fn sharing(&self) -> Sharing {
        self.sharing
    }

    pub(crate) fn generation(&self) -> u64 {
        self.rotation.generation()
    }

    /// The images' size in pixels.
    pub(crate) fn size(&self) -> (u32, u32) {
        (self.config.size.width.max(1), self.config.size.height.max(1))
    }

    pub(crate) fn transparent(&self) -> bool {
        self.config.transparent
    }

    /// A dma-buf image's layout: its DRM format modifier, 0 for linear.
    pub(crate) fn modifier(&self, index: usize) -> u64 {
        self.gpu.dma_buf_modifier(self.frames[index].texture)
    }

    /// A dma-buf image's descriptor, the offset of its pixels and its row
    /// pitch in bytes.
    pub(crate) fn dma_buf(&self, index: usize) -> Option<(std::os::fd::BorrowedFd<'_>, u32, u32)> {
        let (fd, offset, stride) = self.gpu.dma_buf_layout(self.frames[index].texture)?;
        // The descriptor lives as long as the image.
        let fd = unsafe { std::os::fd::BorrowedFd::borrow_raw(fd) };
        Some((fd, offset as u32, stride as u32))
    }

    /// Makes `fence` (the frame's drawing, as a sync file) part of the
    /// image's dma-buf, so whoever reads it waits for the GPU to finish,
    /// as a Vulkan swapchain image's reader would. False where the kernel
    /// can't (before Linux 6.0), when the CPU has to wait instead.
    pub(crate) fn attach_fence(&self, index: usize, fence: std::os::fd::OwnedFd) -> bool {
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
    pub(crate) fn pixels(&self, index: usize) -> Option<&[u8]> {
        let buffer = self.frames[index].readback?;
        let (width, height) = self.size();
        let len = width as usize * height as usize * 4;
        // Shared memory stays mapped for the buffer's life.
        Some(unsafe { std::slice::from_raw_parts(buffer.data(), len) })
    }

    pub(crate) fn destroy(&mut self) {
        self.destroy_frames();
    }
}

#[cfg(test)]
mod tests {
    use super::{Drawn, FRAMES, Rotation};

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
    fn a_drawn_image_is_not_drawn_over_before_it_is_shown() {
        let mut r = Rotation::default();
        r.renew();
        let first = r.acquire().unwrap();
        r.finish(first);
        assert_ne!(r.acquire(), Some(first));
    }
}
