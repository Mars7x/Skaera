//! Persistent Vulkan imports and per-submission read leases have different
//! lifetimes. An import must never keep an otherwise free producer slot busy.
use blade_graphics as gpu;
use skaera_core::{
    SharedImage,
    platform::{PaintSurface, SurfaceSource},
};
use std::{
    collections::{HashMap, hash_map::Entry},
    os::fd::{AsFd, OwnedFd},
    sync::{Arc, Weak, atomic::Ordering},
};

struct Slot {
    image: gpu::ImportedImage,
    allocation: Weak<OwnedFd>,
    used: u64,
}

#[derive(Default)]
pub(super) struct SharedImages {
    identity: Arc<()>,
    slots: HashMap<u64, Slot>,
    encoding: Vec<SharedImage>,
    submitted: Vec<SharedImage>,
}

impl SharedImages {
    pub fn has_pending_frames(&self) -> bool {
        !self.encoding.is_empty() || !self.submitted.is_empty()
    }

    pub fn acquire(
        &mut self,
        gpu: &Arc<gpu::Context>,
        encoder: &mut gpu::CommandEncoder,
        surfaces: &[PaintSurface],
        now: u64,
    ) {
        // The previous submission may still be running. Retire imports
        // only once that work has completed and the allocation is gone.
        self.slots.retain(|_, slot| {
            now - slot.used <= 1 || (now - slot.used <= 120 && slot.allocation.strong_count() > 0)
        });
        for surface in surfaces {
            let SurfaceSource::Shared(frame) = &surface.source else {
                continue;
            };
            let d = frame.descriptor();
            if d.failed.load(Ordering::Acquire) {
                continue;
            }
            if !frame.claim_renderer(&self.identity) {
                frame.reject();
                continue;
            }
            let slot = match self.slots.entry(d.key) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    // SAFETY: SharedImage is sealed by its unsafe constructor,
                    // which requires the producer's dedicated allocation and
                    // a completed release to EXTERNAL in GENERAL layout.
                    let Some(image) = (unsafe {
                        gpu.import_shared_image(gpu::SharedImageImport {
                            fd: d.fd.as_fd(),
                            width: d.width,
                            height: d.height,
                            linear: d.linear,
                            half_float: d.hdr_peak.is_some(),
                            memory_type: d.memory_type,
                            allocation_size: d.allocation_size,
                            device_uuid: d.device_uuid,
                            driver_uuid: d.driver_uuid,
                        })
                    }) else {
                        frame.reject();
                        log::warn!("Shared image import unavailable, requesting host frames");
                        continue;
                    };
                    entry.insert(Slot {
                        image,
                        allocation: Arc::downgrade(&d.fd),
                        used: now - 1,
                    })
                }
            };
            if slot.allocation.as_ptr() != Arc::as_ptr(&d.fd) {
                // A recycled key must never display pixels from a prior
                // allocation, even when its dimensions happen to match.
                frame.reject();
                continue;
            }
            if slot.used != now {
                slot.used = now;
                slot.image.acquire(encoder);
                d.accepted.store(true, Ordering::Release);
                self.encoding.push(frame.clone());
            }
        }
    }

    pub fn view(&self, frame: &SharedImage, now: u64) -> Option<gpu::TextureView> {
        let d = frame.descriptor();
        let slot = self.slots.get(&d.key)?;
        (slot.used == now
            && !d.failed.load(Ordering::Acquire)
            && slot.allocation.as_ptr() == Arc::as_ptr(&d.fd)
            && frame.claim_renderer(&self.identity))
        .then(|| slot.image.view())
    }

    pub fn release(&self, encoder: &mut gpu::CommandEncoder) {
        for frame in &self.encoding {
            self.slots[&frame.descriptor().key].image.release(encoder);
        }
    }

    /// Called only after wait_for_gpu completed the previous submission.
    pub fn retire(&mut self) {
        self.submitted.clear();
    }

    pub fn submitted(&mut self) {
        debug_assert!(self.submitted.is_empty());
        std::mem::swap(&mut self.encoding, &mut self.submitted);
    }
}
