//! CPU producers only see a safe mutable RGBA slice. The identity of
//! the allocating renderer and the submission lifetime stay local here.
use blade_graphics as gpu;
use skaera_core::{MappedAllocator, MappedFrame, MappedStorage, register_mapped_allocator};
use std::sync::Arc;

struct Allocator(Arc<gpu::Context>);

impl MappedAllocator for Allocator {
    fn allocate(&self, bytes: usize) -> Option<Arc<dyn MappedStorage>> {
        Some(Arc::new(Storage(gpu::MappedStorageBuffer::new(
            &self.0, bytes,
        )?)))
    }
}

struct Storage(gpu::MappedStorageBuffer);

impl MappedStorage for Storage {
    fn bytes(&self) -> &[u8] {
        self.0.bytes()
    }

    fn pixels(&mut self) -> &mut [u8] {
        self.0.pixels()
    }
}

#[derive(Default)]
pub(super) struct MappedImages {
    allocator: Option<Arc<dyn MappedAllocator>>,
    encoding: Vec<MappedFrame>,
    submitted: Vec<MappedFrame>,
}

impl MappedImages {
    pub fn new(gpu: &Arc<gpu::Context>) -> Self {
        let allocator: Arc<dyn MappedAllocator> = Arc::new(Allocator(gpu.clone()));
        register_mapped_allocator(&allocator);
        Self {
            allocator: Some(allocator),
            ..Self::default()
        }
    }

    pub fn bind(&mut self, frame: &MappedFrame) -> Option<gpu::BufferPiece> {
        let storage = frame.read_for_renderer::<Storage>(self.allocator.as_ref()?)?;
        self.encoding.push(frame.clone());
        // SAFETY: the private allocation type and renderer identity were
        // checked. The immutable lease stays alive through the submission
        // fence. Queue submission makes prior coherent host writes visible.
        Some(unsafe { storage.0.binding() })
    }

    pub fn has_pending_frames(&self) -> bool {
        !self.encoding.is_empty() || !self.submitted.is_empty()
    }

    pub fn retire(&mut self) {
        self.submitted.clear();
    }

    pub fn submitted(&mut self) {
        debug_assert!(self.submitted.is_empty());
        std::mem::swap(&mut self.encoding, &mut self.submitted);
    }
}
