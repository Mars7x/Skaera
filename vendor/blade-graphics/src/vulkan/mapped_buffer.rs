//! Host-written shader storage on this logical device. No handle exports,
//! cross-device imports, image tiling assumptions, or transfer commands.
use super::{Buffer, Context};
use ash::vk;
use std::sync::Arc;

/// A coherent, CPU-cached Vulkan storage buffer with a persistent mapping.
pub struct MappedStorageBuffer {
    context: Arc<Context>,
    buffer: Buffer,
    memory: vk::DeviceMemory,
    bytes: usize,
}

impl MappedStorageBuffer {
    /// Create a dedicated buffer for tightly packed RGBA pixels. A non-cached
    /// or non-coherent mapping is not a suitable direct-write destination.
    pub fn new(context: &Arc<Context>, bytes: usize) -> Option<Self> {
        if bytes == 0 || bytes > 256 << 20 || bytes % 4 != 0 || cfg!(target_endian = "big") {
            return None;
        }
        let device = &context.device.core;
        let instance = &context.instance.core;
        // SAFETY: this adapter belongs to this instance. A large RGBA32Float
        // image can exceed the implementation's storage descriptor limit.
        let properties =
            unsafe { instance.get_physical_device_properties(context.physical_device) };
        if bytes > properties.limits.max_storage_buffer_range as usize {
            return None;
        }
        // SAFETY: the same adapter belongs to this instance.
        let memory =
            unsafe { instance.get_physical_device_memory_properties(context.physical_device) };
        let info = vk::BufferCreateInfo::default()
            .size(bytes as u64)
            .usage(vk::BufferUsageFlags::STORAGE_BUFFER)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        // SAFETY: the create info has a valid nonzero byte count. Install
        // the partial owner immediately so all failures release resources.
        let raw = unsafe { device.create_buffer(&info, None) }.ok()?;
        let mut owner = Self {
            context: context.clone(),
            buffer: Buffer {
                raw,
                ..Buffer::default()
            },
            memory: vk::DeviceMemory::null(),
            bytes,
        };
        // SAFETY: raw is live and belongs to the same device.
        let requirements = unsafe { device.get_buffer_memory_requirements(raw) };
        let flags = vk::MemoryPropertyFlags::HOST_VISIBLE
            | vk::MemoryPropertyFlags::HOST_COHERENT
            | vk::MemoryPropertyFlags::HOST_CACHED;
        let index = (0..memory.memory_type_count).find(|&index| {
            requirements.memory_type_bits & (1 << index) != 0
                && memory.memory_types[index as usize]
                    .property_flags
                    .contains(flags)
        })?;
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().buffer(raw);
        let allocation = vk::MemoryAllocateInfo::default()
            .allocation_size(requirements.size)
            .memory_type_index(index)
            .push_next(&mut dedicated);
        // SAFETY: use the dedicated buffer's exact requirements at
        // offset zero. Mapping lasts until Drop. Initialize before exposing
        // a byte slice, even if the producer only paints a partial frame.
        unsafe {
            owner.memory = device.allocate_memory(&allocation, None).ok()?;
            device.bind_buffer_memory(raw, owner.memory, 0).ok()?;
            let mapped = device
                .map_memory(owner.memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())
                .ok()?;
            owner.buffer.mapped_data = mapped.cast();
            owner.buffer.mapped_data.write_bytes(0, bytes);
        }
        Some(owner)
    }

    /// Mutable while the owner has no outstanding GPU reads.
    pub fn pixels(&mut self) -> &mut [u8] {
        // SAFETY: new initialized this entire mapped range. Creating a
        // binding requires excluding mutable borrows until GPU completion.
        unsafe { std::slice::from_raw_parts_mut(self.buffer.mapped_data, self.bytes) }
    }

    /// Read a submitted allocation while retaining its owner. The only
    /// GPU access permitted by `binding` is a shader read on this device.
    pub fn bytes(&self) -> &[u8] {
        // SAFETY: the dedicated allocation was initialized before publication.
        // The owner keeps the coherent mapping and device alive. Shared
        // borrows exclude host writes, and shaders never write this buffer.
        unsafe { std::slice::from_raw_parts(self.buffer.mapped_data, self.bytes) }
    }

    /// Borrow a storage buffer binding for shader reads on this context.
    ///
    /// # Safety
    /// The caller must retain an immutable lease on the owner until the
    /// last submission using this binding has completed. Never destroy or
    /// modify the returned buffer or submit it on another device.
    pub unsafe fn binding(&self) -> crate::BufferPiece {
        self.buffer.into()
    }
}

impl Drop for MappedStorageBuffer {
    fn drop(&mut self) {
        let device = &self.context.device.core;
        // SAFETY: the read lease outlives all GPU accesses. Vulkan permits
        // a null allocation when unwinding a failed creation.
        unsafe {
            if !self.buffer.mapped_data.is_null() {
                device.unmap_memory(self.memory);
            }
            device.destroy_buffer(self.buffer.raw, None);
            device.free_memory(self.memory, None);
        }
    }
}
