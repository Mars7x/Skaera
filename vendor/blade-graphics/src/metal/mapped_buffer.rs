//! Storage the CPU writes and shaders read, with no copy between: on Apple's
//! GPUs they share their memory.

use super::{Buffer, Context};
use std::sync::Arc;

pub struct MappedStorageBuffer {
    context: Arc<Context>,
    buffer: Buffer,
    bytes: usize,
}

impl MappedStorageBuffer {
    /// Room for tightly packed RGBA pixels.
    pub fn new(context: &Arc<Context>, bytes: usize) -> Option<Self> {
        if bytes == 0 || bytes > 256 << 20 || bytes % 4 != 0 {
            return None;
        }
        // Metal gives it zeroed.
        let buffer = context.create_buffer(crate::BufferDesc {
            name: "mapped pixels",
            size: bytes as u64,
            memory: crate::Memory::Shared,
        });
        Some(Self {
            context: context.clone(),
            buffer,
            bytes,
        })
    }

    /// Mutable while the owner has no outstanding GPU reads.
    pub fn pixels(&mut self) -> &mut [u8] {
        // SAFETY: the buffer is this long, zeroed when made, and a binding
        // excludes mutable borrows until the GPU is done.
        unsafe { std::slice::from_raw_parts_mut(self.buffer.data(), self.bytes) }
    }

    pub fn bytes(&self) -> &[u8] {
        // SAFETY: as above, and shaders never write this buffer.
        unsafe { std::slice::from_raw_parts(self.buffer.data(), self.bytes) }
    }

    /// Borrow a storage buffer binding for shader reads on this context.
    ///
    /// # Safety
    /// The caller must keep an immutable lease on the owner until the last
    /// submission using this binding has completed.
    pub unsafe fn binding(&self) -> crate::BufferPiece {
        self.buffer.into()
    }
}

impl Drop for MappedStorageBuffer {
    fn drop(&mut self) {
        self.context.destroy_buffer(self.buffer);
    }
}
