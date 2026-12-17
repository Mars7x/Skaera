//! In-process sharing between Vulkan devices on the same adapter. An
//! OPAQUE_FD has no inspectable layout. Both devices create the exact same
//! image and import dedicated memory with the original type and size.
use ash::vk;
use std::{
    os::fd::{AsRawFd, BorrowedFd, IntoRawFd},
    sync::Arc,
};

/// Metadata agreed by the Vulkan producer and the importing renderer.
pub struct SharedImageImport<'a> {
    pub fd: BorrowedFd<'a>,
    pub width: u32,
    pub height: u32,
    pub linear: bool,
    pub half_float: bool,
    pub memory_type: u32,
    pub allocation_size: u64,
    pub device_uuid: [u8; 16],
    pub driver_uuid: [u8; 16],
}

/// The renderer must keep an import until its last sampling pass completes.
/// The import owns its Vulkan objects, independently of the publication lease.
pub struct ImportedImage {
    context: Arc<super::Context>,
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: super::TextureView,
}

impl Drop for ImportedImage {
    fn drop(&mut self) {
        // SAFETY: Vulkan destroy/free functions accept null handles. This also
        // releases partially built imports on every fallible setup step.
        let device = &self.context.device.core;
        unsafe {
            device.destroy_image_view(self.view.raw, None);
            device.destroy_image(self.image, None);
            device.free_memory(self.memory, None);
        }
    }
}

const HANDLE: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD;

fn subresources() -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange::default()
        .aspect_mask(vk::ImageAspectFlags::COLOR)
        .level_count(1)
        .layer_count(1)
}

impl super::Context {
    /// Test the device and driver match required for opaque handles.
    pub fn supports_shared_device(&self, device_uuid: [u8; 16], driver_uuid: [u8; 16]) -> bool {
        if self.device.external_memory.is_none() {
            return false;
        }
        let mut id = vk::PhysicalDeviceIDProperties::default();
        let mut properties = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
        // SAFETY: query structures and their pNext chain are live, and the
        // adapter was enumerated from this instance.
        unsafe {
            self.instance
                .core
                .get_physical_device_properties2(self.physical_device, &mut properties)
        };
        id.device_uuid == device_uuid && id.driver_uuid == driver_uuid
    }

    /// For abnormal teardown without a known final submission fence.
    /// A normal frame uses its own timeline semaphore and never calls this.
    pub fn wait_for_queue(&self) {
        let queue = self.queue.lock().unwrap_or_else(|err| err.into_inner());
        // SAFETY: holding the queue lock excludes submissions. If the
        // device is lost, pending work can no longer access these images.
        unsafe {
            let _ = self.device.core.queue_wait_idle(queue.raw);
        }
    }

    /// Import a completed exclusive RGBA8 or RGBA16F texture.
    ///
    /// # Safety
    /// The fd must be a genuine OPAQUE_FD from a matching, dedicated
    /// Vulkan allocation. Its image must be released to EXTERNAL in
    /// GENERAL layout. The caller owns all producer/consumer ordering.
    /// Use only this device's encoders and its queue. Each drawing must
    /// acquire before sampling and release afterwards. Keep the import and
    /// producer's read lease alive through the final submission using its
    /// view. Never expose the view after dropping the import.
    pub unsafe fn import_shared_image(
        self: &Arc<Self>,
        info: SharedImageImport<'_>,
    ) -> Option<ImportedImage> {
        if info.width == 0 || info.height == 0 || info.memory_type >= 32 {
            return None;
        }
        let width = u16::try_from(info.width).ok()?;
        let height = u16::try_from(info.height).ok()?;
        let instance = &self.instance.core;
        if !self.supports_shared_device(info.device_uuid, info.driver_uuid) {
            return None;
        }

        let format = if info.half_float {
            if info.linear { return None; }
            vk::Format::R16G16B16A16_SFLOAT
        } else {
            vk::Format::R8G8B8A8_UNORM
        };
        let (tiling, usage) = if info.linear {
            // Reject host-linear hardware imports even if the producer
            // advertises them. Only opt-in software tests may use them.
            // SAFETY: this adapter belongs to the current instance.
            let adapter = unsafe { instance.get_physical_device_properties(self.physical_device) };
            if adapter.device_type != vk::PhysicalDeviceType::CPU {
                return None;
            }
            // The surface sampler uses linear filtering on both paths.
            let flags = unsafe {
                instance.get_physical_device_format_properties(self.physical_device, format)
            }
            .linear_tiling_features;
            if !flags.contains(vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR) {
                return None;
            }
            (vk::ImageTiling::LINEAR, vk::ImageUsageFlags::SAMPLED)
        } else {
            (
                vk::ImageTiling::OPTIMAL,
                vk::ImageUsageFlags::SAMPLED
                    | vk::ImageUsageFlags::STORAGE
                    | vk::ImageUsageFlags::TRANSFER_DST,
            )
        };
        let mut external = vk::PhysicalDeviceExternalImageFormatInfo::default().handle_type(HANDLE);
        let query = vk::PhysicalDeviceImageFormatInfo2::default()
            .format(format)
            .ty(vk::ImageType::TYPE_2D)
            .tiling(tiling)
            .usage(usage)
            .push_next(&mut external);
        let mut capabilities = vk::ExternalImageFormatProperties::default();
        let mut supported = vk::ImageFormatProperties2::default().push_next(&mut capabilities);
        unsafe {
            instance.get_physical_device_image_format_properties2(
                self.physical_device,
                &query,
                &mut supported,
            )
        }
        .ok()?;
        let max = supported.image_format_properties.max_extent;
        if info.width > max.width
            || info.height > max.height
            || !capabilities
                .external_memory_properties
                .external_memory_features
                .contains(vk::ExternalMemoryFeatureFlags::IMPORTABLE)
        {
            return None;
        }

        let device = &self.device.core;
        let mut handles = vk::ExternalMemoryImageCreateInfo::default().handle_types(HANDLE);
        let create = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(vk::Extent3D {
                width: info.width,
                height: info.height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(tiling)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .push_next(&mut handles);
        // SAFETY: this exact image format, extent and handle type were
        // checked above. Every partial import is owned by ImportedImage.
        let image = unsafe { device.create_image(&create, None) }.ok()?;
        let mut imported = ImportedImage {
            context: Arc::clone(self),
            image,
            memory: vk::DeviceMemory::null(),
            view: super::TextureView::default(),
        };
        let requirements = unsafe { device.get_image_memory_requirements(image) };
        if requirements.size != info.allocation_size
            || requirements.memory_type_bits & (1 << info.memory_type) == 0
        {
            return None;
        }

        let fd = info.fd.try_clone_to_owned().ok()?;
        let mut source = vk::ImportMemoryFdInfoKHR::default()
            .handle_type(HANDLE)
            .fd(fd.as_raw_fd());
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
        let allocate = vk::MemoryAllocateInfo::default()
            .allocation_size(info.allocation_size)
            .memory_type_index(info.memory_type)
            .push_next(&mut source)
            .push_next(&mut dedicated);
        // SAFETY: the producer promises a dedicated, compatible OPAQUE_FD.
        // Both size and memory type match this device's image requirements.
        imported.memory = unsafe { device.allocate_memory(&allocate, None) }.ok()?;
        // Only successful vkAllocateMemory consumes the duplicate. A
        // later bind or view failure leaves ownership with Vulkan.
        let _ = fd.into_raw_fd();
        unsafe { device.bind_image_memory(image, imported.memory, 0) }.ok()?;
        let view = vk::ImageViewCreateInfo::default()
            .image(image)
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(format)
            .subresource_range(subresources());
        imported.view = super::TextureView {
            raw: unsafe { device.create_image_view(&view, None) }.ok()?,
            target_size: [width, height],
            aspects: crate::TexelAspects::COLOR,
        };
        Some(imported)
    }
}

impl ImportedImage {
    pub fn view(&self) -> super::TextureView {
        self.view
    }

    /// Record the matching queue family acquire before first sampling.
    pub fn acquire(&self, encoder: &mut super::CommandEncoder) {
        self.transfer(encoder, true);
    }

    /// Return ownership to the external domain after the last sample.
    pub fn release(&self, encoder: &mut super::CommandEncoder) {
        self.transfer(encoder, false);
    }

    fn transfer(&self, encoder: &mut super::CommandEncoder, acquire: bool) {
        let local = self.context.queue_family_index;
        let barrier = vk::ImageMemoryBarrier::default()
            .image(self.image)
            .subresource_range(subresources())
            // UNDEFINED here would discard the producer's contents.
            .old_layout(vk::ImageLayout::GENERAL)
            .new_layout(vk::ImageLayout::GENERAL);
        let barrier = if acquire {
            barrier
                .src_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
                .dst_queue_family_index(local)
                .dst_access_mask(vk::AccessFlags::SHADER_READ)
        } else {
            barrier
                .src_queue_family_index(local)
                .dst_queue_family_index(vk::QUEUE_FAMILY_EXTERNAL)
                .src_access_mask(vk::AccessFlags::SHADER_READ)
        };
        // SAFETY: the caller supplies an active encoder on the owning
        // device outside a render pass. Both sides use GENERAL layout.
        unsafe {
            self.context.device.core.cmd_pipeline_barrier(
                encoder.buffers[0].raw,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::PipelineStageFlags::ALL_COMMANDS,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier],
            );
        }
    }
}
