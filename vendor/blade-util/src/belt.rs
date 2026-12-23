use blade_graphics as gpu;
use std::mem;

struct ReusableBuffer {
    raw: gpu::Buffer,
    size: u64,
}

/// Configuration of the Blade belt.
pub struct BufferBeltDescriptor {
    /// Kind of memory to allocate from.
    pub memory: gpu::Memory,
    pub min_chunk_size: u64,
    pub alignment: u64,
    /// Allocations bigger than this get a buffer of their own, destroyed
    /// once the GPU is done with it rather than kept for reuse. 0 for none.
    pub dedicated_size: u64,
    /// Free chunks unused for this many flushes are destroyed by `trim`.
    /// 0 keeps them.
    pub max_idle_flushes: u64,
}

/// A belt of reusable buffer space.
/// Could be useful for temporary data, such as texture staging areas.
pub struct BufferBelt {
    desc: BufferBeltDescriptor,
    /// Chunks submitted: the sync point of their last use, and the flush
    /// it was in.
    buffers: Vec<(ReusableBuffer, gpu::SyncPoint, u64)>,
    active: Vec<(ReusableBuffer, u64)>,
    /// Buffers for one allocation each, and the sync point after which
    /// they're destroyed (None until flushed).
    dedicated: Vec<(gpu::Buffer, Option<gpu::SyncPoint>)>,
    flushes: u64,
}

impl BufferBelt {
    /// Create a new belt.
    pub fn new(desc: BufferBeltDescriptor) -> Self {
        assert_ne!(desc.alignment, 0);
        Self {
            desc,
            buffers: Vec::new(),
            active: Vec::new(),
            dedicated: Vec::new(),
            flushes: 0,
        }
    }

    /// Destroy this belt.
    pub fn destroy(&mut self, gpu: &gpu::Context) {
        for (buffer, _, _) in self.buffers.drain(..) {
            gpu.destroy_buffer(buffer.raw);
        }
        for (buffer, _) in self.active.drain(..) {
            gpu.destroy_buffer(buffer.raw);
        }
        for (buffer, _) in self.dedicated.drain(..) {
            gpu.destroy_buffer(buffer);
        }
    }

    /// Allocate a region of `size` bytes.
    #[profiling::function]
    pub fn alloc(&mut self, size: u64, gpu: &gpu::Context) -> gpu::BufferPiece {
        if self.desc.dedicated_size != 0 && size > self.desc.dedicated_size {
            let buffer = gpu.create_buffer(gpu::BufferDesc {
                name: "dedicated",
                size,
                memory: self.desc.memory,
            });
            self.dedicated.push((buffer, None));
            return buffer.into();
        }

        for &mut (ref rb, ref mut offset) in self.active.iter_mut() {
            let aligned = offset.next_multiple_of(self.desc.alignment);
            if aligned + size <= rb.size {
                let piece = rb.raw.at(aligned);
                *offset = aligned + size;
                return piece;
            }
        }

        let index_maybe = self
            .buffers
            .iter()
            .position(|(rb, sp, _)| size <= rb.size && gpu.wait_for(sp, 0) == Ok(true));
        if let Some(index) = index_maybe {
            let (rb, _, _) = self.buffers.remove(index);
            let piece = rb.raw.into();
            self.active.push((rb, size));
            return piece;
        }

        let chunk_index = self.buffers.len() + self.active.len();
        let chunk_size = size.max(self.desc.min_chunk_size);
        let chunk = gpu.create_buffer(gpu::BufferDesc {
            name: &format!("chunk-{}", chunk_index),
            size: chunk_size,
            memory: self.desc.memory,
        });
        let rb = ReusableBuffer {
            raw: chunk,
            size: chunk_size,
        };
        self.active.push((rb, size));
        chunk.into()
    }

    /// Allocate a region to hold the byte `data` slice contents.
    pub fn alloc_bytes(&mut self, data: &[u8], gpu: &gpu::Context) -> gpu::BufferPiece {
        assert!(!data.is_empty());
        let bp = self.alloc(data.len() as u64, gpu);
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr(), bp.data(), data.len());
        }
        bp
    }

    // SAFETY: T should be zeroable and ordinary data, no references, pointers, cells or other complicated data type.
    /// Allocate a region to hold the typed `data` slice contents.
    pub unsafe fn alloc_typed<T>(&mut self, data: &[T], gpu: &gpu::Context) -> gpu::BufferPiece {
        assert!(!data.is_empty());
        let type_alignment = mem::align_of::<T>() as u64;
        debug_assert_eq!(
            self.desc.alignment % type_alignment,
            0,
            "Type alignment {} is too big",
            type_alignment
        );
        let total_bytes = std::mem::size_of_val(data);
        let bp = self.alloc(total_bytes as u64, gpu);
        unsafe {
            std::ptr::copy_nonoverlapping(data.as_ptr() as *const u8, bp.data(), total_bytes);
        }
        bp
    }

    /// Allocate a region to hold the POD `data` slice contents.
    pub fn alloc_pod<T: bytemuck::Pod>(
        &mut self,
        data: &[T],
        gpu: &gpu::Context,
    ) -> gpu::BufferPiece {
        unsafe { self.alloc_typed(data, gpu) }
    }

    /// Mark the actively used buffers as used by GPU with a given sync point.
    pub fn flush(&mut self, sp: &gpu::SyncPoint) {
        self.flushes += 1;
        let flushes = self.flushes;
        self.buffers.extend(
            self.active
                .drain(..)
                .map(|(rb, _)| (rb, sp.clone(), flushes)),
        );
        for (_, done_at) in &mut self.dedicated {
            done_at.get_or_insert_with(|| sp.clone());
        }
    }

    /// Destroys the dedicated buffers the GPU is done with, and the free
    /// chunks unused for `max_idle_flushes` flushes.
    pub fn trim(&mut self, gpu: &gpu::Context) {
        self.dedicated.retain(|(buffer, done_at)| {
            let done = done_at.as_ref().is_some_and(|sp| gpu.wait_for(sp, 0) == Ok(true));
            if done {
                gpu.destroy_buffer(*buffer);
            }
            !done
        });
        let max_idle = self.desc.max_idle_flushes;
        if max_idle == 0 {
            return;
        }
        let flushes = self.flushes;
        self.buffers.retain(|(rb, sp, used)| {
            let idle = flushes - used >= max_idle && gpu.wait_for(sp, 0) == Ok(true);
            if idle {
                gpu.destroy_buffer(rb.raw);
            }
            !idle
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn big_allocations_and_idle_chunks_are_freed() {
        let Ok(gpu) = (unsafe {
            gpu::Context::init(gpu::ContextDesc {
                presentation: false,
                ..Default::default()
            })
        }) else {
            eprintln!("no GPU: skipped");
            return;
        };
        let mut belt = BufferBelt::new(BufferBeltDescriptor {
            memory: gpu::Memory::Shared,
            min_chunk_size: 0x1000,
            alignment: 0x40,
            dedicated_size: 0x10000,
            max_idle_flushes: 3,
        });
        let mut encoder = gpu.create_command_encoder(gpu::CommandEncoderDesc {
            name: "test",
            buffer_count: 1,
        });
        let mut frame = |belt: &mut BufferBelt| {
            encoder.start();
            let sp = gpu.submit(&mut encoder);
            belt.flush(&sp);
            assert_eq!(gpu.wait_for(&sp, 10_000), Ok(true));
            belt.trim(&gpu);
        };

        belt.alloc(0x100, &gpu);
        belt.alloc(0x20000, &gpu);
        assert_eq!((belt.active.len(), belt.dedicated.len()), (1, 1));
        frame(&mut belt);
        // The big one is gone once its frame is done; the chunk is kept.
        assert_eq!((belt.buffers.len(), belt.dedicated.len()), (1, 0));
        // Reused while it's needed.
        for _ in 0..5 {
            belt.alloc(0x100, &gpu);
            frame(&mut belt);
            assert_eq!(belt.buffers.len(), 1);
        }
        // Freed after three frames without it.
        frame(&mut belt);
        frame(&mut belt);
        assert_eq!(belt.buffers.len(), 1);
        frame(&mut belt);
        assert!(belt.buffers.is_empty());

        belt.destroy(&gpu);
        gpu.destroy_command_encoder(&mut encoder);
    }
}
