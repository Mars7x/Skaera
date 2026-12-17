//! In-process Vulkan images. A frame holds the producer's lease until
//! both the scene and the submissions which sampled it have retired.
use std::{
    fmt,
    os::fd::OwnedFd,
    sync::{
        Arc, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

/// Metadata for a Vulkan external image. Only a Vulkan producer can
/// turn this into a renderable frame via [SharedImage::new].
pub struct SharedImageDescriptor {
    /// OPAQUE_FD exported by the image's dedicated memory allocation.
    /// Reuse this Arc across all publications of one allocation.
    pub fd: Arc<OwnedFd>,
    /// Stable allocation identity. Give replacement allocations new keys.
    pub key: u64,
    /// Width of mip zero in pixels.
    pub width: u32,
    /// Height of mip zero in pixels.
    pub height: u32,
    /// Linear host-written sampled image. A false value denotes the
    /// optimal storage, sampled and transfer-destination image path.
    pub linear: bool,
    /// Some for optimal RGBA16F linear BT.2020, with peak in reference whites.
    pub hdr_peak: Option<f32>,
    /// The memory type index used on the exporting device.
    pub memory_type: u32,
    /// Allocation size from the producer's image memory requirements.
    pub allocation_size: u64,
    /// Physical device UUID of the exporting Vulkan device.
    pub device_uuid: [u8; 16],
    /// Driver UUID of the exporting Vulkan device.
    pub driver_uuid: [u8; 16],
    /// Keeps the allocation unavailable for writing while a scene or
    /// pending GPU submission might still sample this frame.
    pub lease: Arc<dyn Send + Sync>,
    /// Set once the consumer has successfully imported the frame.
    /// A later failure takes precedence over earlier success.
    pub accepted: Arc<AtomicBool>,
    /// Set on import failure so the producer can switch to host images.
    pub failed: Arc<AtomicBool>,
}

/// A read lease on an external, straight-alpha RGBA8 Vulkan texture.
/// Clones refer to the same publication and share its lifetime.
#[derive(Clone)]
pub struct SharedImage(Arc<Publication>);

struct Publication {
    descriptor: SharedImageDescriptor,
    renderer: OnceLock<Weak<()>>,
}

impl SharedImage {
    /// Publish a completed frame. Subsequent drawing never accesses
    /// host pixels or uploads into the sprite atlas.
    ///
    /// # Safety
    ///
    /// The caller must supply a genuine Vulkan OPAQUE_FD exported from
    /// the described dedicated allocation. It must back an exclusive,
    /// 2D R8G8B8A8_UNORM image (R16G16B16A16_SFLOAT if hdr_peak is Some),
    /// no flags, single sample, mip and layer.
    /// Linear images use SAMPLED. Optimal images
    /// use STORAGE | SAMPLED | TRANSFER_DST. Both start UNDEFINED. All
    /// writes and the release to EXTERNAL in GENERAL layout must have
    /// completed. Keep the image immutable until every lease is dropped.
    /// Before writing again acquire it from EXTERNAL in GENERAL layout.
    /// Publish each release exactly once. To repeat a frame, clone the
    /// SharedImage so every use shares the same lease and renderer claim.
    /// Reuse the same key and fd Arc only for the same underlying allocation.
    /// The renderer checks compatibility but cannot inspect opaque handles.
    pub unsafe fn new(descriptor: SharedImageDescriptor) -> Self {
        Self(Arc::new(Publication {
            descriptor,
            renderer: OnceLock::new(),
        }))
    }

    /// Borrow immutable metadata for a renderer import.
    pub fn descriptor(&self) -> &SharedImageDescriptor {
        &self.0.descriptor
    }

    /// Bind this publication to one renderer. Drawing the same external
    /// release concurrently through two Vulkan queues is invalid, even
    /// when both consumers intend only to read it. Repaints are allowed.
    pub fn claim_renderer(&self, renderer: &Arc<()>) -> bool {
        // The weak reference prevents address reuse even if the renderer
        // goes away. Repaints only compare pointers, without refcount writes.
        let owner = self.0.renderer.get_or_init(|| Arc::downgrade(renderer));
        owner.as_ptr() == Arc::as_ptr(renderer)
    }

    /// Request fallback to the producer's host image path.
    pub fn reject(&self) {
        self.descriptor().failed.store(true, Ordering::Release);
    }
}

impl fmt::Debug for SharedImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SharedImage")
            .field("key", &self.descriptor().key)
            .field("width", &self.descriptor().width)
            .field("height", &self.descriptor().height)
            .finish_non_exhaustive()
    }
}
