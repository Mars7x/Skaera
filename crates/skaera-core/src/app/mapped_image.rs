//! A producer writes tightly packed RGBA directly into storage on the
//! window's Vulkan device. The device-specific binding stays in the renderer.

use std::{
    any::Any,
    fmt,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

/// Renderer seam for a single CPU-writable, shader-readable allocation.
#[doc(hidden)]
pub trait MappedStorage: Any + Send + Sync {
    /// Read-only fallback for producers retaining a published frame.
    fn bytes(&self) -> &[u8];

    /// Exclusive access while there are no scene or submission leases.
    fn pixels(&mut self) -> &mut [u8];
}

/// Renderer seam for creating storage on the consuming logical device.
#[doc(hidden)]
pub trait MappedAllocator: Send + Sync {
    /// Allocate initialized, coherent storage or report it unavailable.
    fn allocate(&self, bytes: usize) -> Option<Arc<dyn MappedStorage>>;
}

static ALLOCATORS: Mutex<Vec<Weak<dyn MappedAllocator>>> = Mutex::new(Vec::new());

/// Register one renderer. Its registration expires when the owner drops.
#[doc(hidden)]
pub fn register_mapped_allocator(allocator: &Arc<dyn MappedAllocator>) {
    if let Ok(mut allocators) = ALLOCATORS.lock() {
        allocators.retain(|a| a.strong_count() > 0);
        allocators.push(Arc::downgrade(allocator));
    }
}

#[derive(Clone, Copy)]
enum PixelFormat {
    Srgb8,
    LinearBt2020,
}

/// Direct-write storage for CPU-composed straight-alpha RGBA images.
/// Each slot is reused only after every reference to its frame, including
/// the renderer's submission lease, has gone away.
pub struct MappedImagePool {
    size: (u32, u32),
    format: PixelFormat,
    bytes: usize,
    allocator: Weak<dyn MappedAllocator>,
    slots: Vec<Arc<dyn MappedStorage>>,
    selected: Option<usize>,
    failed: Arc<AtomicBool>,
}

impl MappedImagePool {
    /// Requires a single live renderer and a suitable memory type. When
    /// there is no unambiguous destination the producer should use a
    /// portable image path instead. Allocate additional slots on demand.
    pub fn new(width: u32, height: u32) -> Option<Self> {
        Self::with_format(width, height, PixelFormat::Srgb8)
    }

    /// Linear BT.2020 straight-alpha RGBA32Float. One unit is reference
    /// white. Each texel occupies four native little-endian floats.
    pub fn new_hdr(width: u32, height: u32) -> Option<Self> {
        Self::with_format(width, height, PixelFormat::LinearBt2020)
    }

    fn with_format(width: u32, height: u32, format: PixelFormat) -> Option<Self> {
        if !(1..=8192).contains(&width)
            || !(1..=8192).contains(&height)
            || width * height > 16_777_216
        {
            return None;
        }
        let allocator = {
            let mut allocators = ALLOCATORS.lock().ok()?;
            allocators.retain(|a| a.strong_count() > 0);
            let [single] = allocators.as_slice() else {
                return None;
            };
            single.clone()
        };
        let pixel_size = match format {
            PixelFormat::Srgb8 => 4,
            PixelFormat::LinearBt2020 => 16,
        };
        let bytes = (width * height) as usize * pixel_size;
        let first = allocator.upgrade()?.allocate(bytes)?;
        Some(Self {
            size: (width, height),
            format,
            bytes,
            allocator,
            slots: vec![first],
            selected: None,
            failed: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Borrow an exclusively writable slot until submission. Repeated
    /// calls before submission return the same storage. Returns None on
    /// backpressure, renderer loss, rejection, or allocation failure.
    pub fn pixels(&mut self) -> Option<&mut [u8]> {
        let allocator = self.allocator.upgrade()?;
        if self.failed.load(Ordering::Acquire) {
            return None;
        }
        let index = match self.selected {
            Some(index) => index,
            None => match self
                .slots
                .iter()
                .position(|slot| Arc::strong_count(slot) == 1)
            {
                Some(index) => index,
                None if self.slots.len() < 4
                    && self.bytes * (self.slots.len() + 1) <= 512 << 20 =>
                {
                    self.slots.push(allocator.allocate(self.bytes)?);
                    self.slots.len() - 1
                }
                None => return None,
            },
        };
        // Arc::get_mut is the synchronization point. The count above is
        // just a search hint, never sufficient to authorize a CPU write.
        let pixels = Arc::get_mut(&mut self.slots[index])?.pixels();
        if pixels.len() != self.bytes {
            return None;
        }
        self.selected = Some(index);
        Some(pixels)
    }

    /// Reserve a writable slot. Freezing the writer always returns a read
    /// lease, even if the renderer disappears during the producer's work.
    pub fn writer(&mut self) -> Option<MappedWriter<'_>> {
        self.pixels()?;
        Some(MappedWriter(self))
    }

    /// Publish the last writable slot once. A new publication requires
    /// calling [Self::pixels] again, even if the previous frame was dropped.
    pub fn submit(&mut self) -> Option<MappedFrame> {
        self.selected?;
        let frame = MappedFrame::from(MappedWriter(self));
        (!self.failed.load(Ordering::Acquire)).then_some(frame)
    }
}

/// Exclusive write access to one unpublished allocation. Dropping a
/// writer without publishing leaves the slot selected for the next write.
pub struct MappedWriter<'a>(&'a mut MappedImagePool);

impl AsMut<[u8]> for MappedWriter<'_> {
    fn as_mut(&mut self) -> &mut [u8] {
        // writer() checked exclusivity. Only the writer can reach this
        // slot or create another lease until the borrow ends.
        let index = self.0.selected.expect("reserved mapped slot");
        Arc::get_mut(&mut self.0.slots[index])
            .expect("exclusive mapped slot")
            .pixels()
    }
}

/// An immutable, cloneable read lease for [crate::RenderImage::from_mapped_frame].
#[derive(Clone)]
pub struct MappedFrame(Arc<Publication>);

impl From<MappedWriter<'_>> for MappedFrame {
    fn from(writer: MappedWriter<'_>) -> Self {
        writer.publish(1.0)
    }
}

impl MappedWriter<'_> {
    /// Publish a linear BT.2020 frame at its peak relative to reference
    /// white. The pool determines the encoding even if a caller supplies
    /// an invalid peak or uses the generic publication API.
    pub fn into_hdr_frame(self, peak: f32) -> MappedFrame {
        self.publish(peak)
    }

    fn publish(self, peak: f32) -> MappedFrame {
        let pool = self.0;
        let index = pool.selected.take().expect("reserved mapped slot");
        if pool.allocator.upgrade().is_none() {
            pool.failed.store(true, Ordering::Release);
        }
        let hdr_peak = match pool.format {
            PixelFormat::Srgb8 => None,
            PixelFormat::LinearBt2020 => Some(if peak.is_normal() && peak > 0.0 {
                peak
            } else {
                1.0
            }),
        };
        MappedFrame(Arc::new(Publication {
            size: pool.size,
            hdr_peak,
            allocator: pool.allocator.clone(),
            slot: pool.slots[index].clone(),
            accepted: Arc::new(AtomicBool::new(false)),
            failed: pool.failed.clone(),
        }))
    }
}

impl AsRef<[u8]> for MappedFrame {
    fn as_ref(&self) -> &[u8] {
        self.0.slot.bytes()
    }
}

struct Publication {
    size: (u32, u32),
    hdr_peak: Option<f32>,
    allocator: Weak<dyn MappedAllocator>,
    slot: Arc<dyn MappedStorage>,
    accepted: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
}

impl MappedFrame {
    /// Width and height of the RGBA buffer in pixels.
    pub fn dimensions(&self) -> (u32, u32) {
        self.0.size
    }

    /// A positive finite peak identifies a linear BT.2020 RGBA32Float
    /// buffer. An sRGB RGBA8 buffer always returns None.
    pub fn hdr_peak(&self) -> Option<f32> {
        self.0.hdr_peak
    }

    /// Raised when the renderer accepts this frame for drawing.
    pub fn acceptance_signal(&self) -> Arc<AtomicBool> {
        self.0.accepted.clone()
    }

    /// Raised on rejection of any frame in this pool. Takes precedence
    /// over acceptance, so a producer can permanently switch paths.
    pub fn failure_signal(&self) -> Arc<AtomicBool> {
        self.0.failed.clone()
    }

    /// Require the original renderer and its private storage type. A
    /// weak identity also excludes address reuse after renderer teardown.
    #[doc(hidden)]
    pub fn read_for_renderer<T: Any>(&self, allocator: &Arc<dyn MappedAllocator>) -> Option<&T> {
        if self.0.failed.load(Ordering::Acquire) {
            return None;
        }
        if self.0.allocator.ptr_eq(&Arc::downgrade(allocator))
            && let Some(storage) = (self.0.slot.as_ref() as &dyn Any).downcast_ref::<T>()
        {
            self.0.accepted.store(true, Ordering::Release);
            Some(storage)
        } else {
            self.0.failed.store(true, Ordering::Release);
            None
        }
    }
}

impl fmt::Debug for MappedFrame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MappedFrame")
            .field("dimensions", &self.dimensions())
            .field("hdr_peak", &self.hdr_peak())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct HostStorage(Vec<u8>);

    impl MappedStorage for HostStorage {
        fn bytes(&self) -> &[u8] {
            &self.0
        }

        fn pixels(&mut self) -> &mut [u8] {
            &mut self.0
        }
    }

    struct HostAllocator;

    impl MappedAllocator for HostAllocator {
        fn allocate(&self, bytes: usize) -> Option<Arc<dyn MappedStorage>> {
            Some(Arc::new(HostStorage(vec![0; bytes])))
        }
    }

    #[test]
    fn storage_layout_controls_hdr_even_on_generic_publication_and_bad_peaks() {
        let allocator: Arc<dyn MappedAllocator> = Arc::new(HostAllocator);
        register_mapped_allocator(&allocator);
        assert!(MappedImagePool::new_hdr(u32::MAX, 1).is_none());
        assert!(MappedImagePool::new_hdr(8192, 8192).is_none());
        let mut hdr = MappedImagePool::new_hdr(3, 2).unwrap();
        let mut writer = hdr.writer().unwrap();
        assert_eq!(writer.as_mut().len(), 3 * 2 * 16);
        writer.as_mut()[..4].copy_from_slice(&9.5_f32.to_ne_bytes());
        let held = writer.into_hdr_frame(9.5);
        assert_eq!(held.hdr_peak(), Some(9.5));
        assert!(hdr.submit().is_none());
        hdr.pixels().unwrap().fill(0);
        assert_eq!(hdr.submit().unwrap().hdr_peak(), Some(1.0));
        for invalid in [f32::NAN, f32::INFINITY, -1.0, 0.0, f32::from_bits(1)] {
            let frame = hdr.writer().unwrap().into_hdr_frame(invalid);
            assert_eq!(frame.hdr_peak(), Some(1.0));
        }
        assert_eq!(&held.as_ref()[..4], &9.5_f32.to_ne_bytes());
        let mut sdr = MappedImagePool::new(3, 2).unwrap();
        let frame = sdr.writer().unwrap().into_hdr_frame(9.5);
        assert_eq!(frame.as_ref().len(), 3 * 2 * 4);
        assert_eq!(frame.hdr_peak(), None);
    }
}
