//! Dma-buf images laid out by DRM format modifiers, the GPU's own
//! tiled layouts, which it draws into faster than a linear one. Only
//! single-plane layouts are offered: a compressed layout's extra planes
//! would each have to be shared and described too.

use ash::vk;
use std::os::fd::{AsRawFd as _, IntoRawFd as _};

impl super::Context {
    /// The tiled layouts (DRM format modifiers, besides linear) `format` can
    /// be drawn into and exported as a single-plane dma-buf with.
    pub fn dma_buf_modifiers(&self, format: crate::TextureFormat) -> Vec<u64> {
        if self.device.drm_format_modifier.is_none() {
            return Vec::new();
        }
        let vk_format = super::map_texture_format(format);
        let count = {
            let mut list = vk::DrmFormatModifierPropertiesListEXT::default();
            let mut properties = vk::FormatProperties2::default().push_next(&mut list);
            unsafe {
                self.instance.core.get_physical_device_format_properties2(
                    self.physical_device,
                    vk_format,
                    &mut properties,
                )
            };
            list.drm_format_modifier_count as usize
        };
        let mut modifiers = vec![vk::DrmFormatModifierPropertiesEXT::default(); count];
        {
            let mut list = vk::DrmFormatModifierPropertiesListEXT::default()
                .drm_format_modifier_properties(&mut modifiers);
            let mut properties = vk::FormatProperties2::default().push_next(&mut list);
            unsafe {
                self.instance.core.get_physical_device_format_properties2(
                    self.physical_device,
                    vk_format,
                    &mut properties,
                )
            };
        }
        modifiers
            .iter()
            .filter(|m| {
                m.drm_format_modifier != 0
                    && m.drm_format_modifier_plane_count == 1
                    && m.drm_format_modifier_tiling_features
                        .contains(vk::FormatFeatureFlags::COLOR_ATTACHMENT)
                    && self.exportable(vk_format, m.drm_format_modifier)
            })
            .map(|m| m.drm_format_modifier)
            .collect()
    }

    /// Whether an image of `format` laid out by `modifier` can be drawn
    /// into and exported as a dma-buf.
    fn exportable(&self, format: vk::Format, modifier: u64) -> bool {
        let mut modifier_info = vk::PhysicalDeviceImageDrmFormatModifierInfoEXT::default()
            .drm_format_modifier(modifier)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        let mut external_info = vk::PhysicalDeviceExternalImageFormatInfo::default()
            .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let info = vk::PhysicalDeviceImageFormatInfo2::default()
            .format(format)
            .ty(vk::ImageType::TYPE_2D)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC)
            .push_next(&mut modifier_info)
            .push_next(&mut external_info);
        let mut external = vk::ExternalImageFormatProperties::default();
        let mut properties = vk::ImageFormatProperties2::default().push_next(&mut external);
        let supported = unsafe {
            self.instance
                .core
                .get_physical_device_image_format_properties2(
                    self.physical_device,
                    &info,
                    &mut properties,
                )
                .is_ok()
        };
        supported
            && external
                .external_memory_properties
                .external_memory_features
                .contains(vk::ExternalMemoryFeatureFlags::EXPORTABLE)
    }

    /// Whether `format` can be drawn into and exported as a linearly laid
    /// out dma-buf: what `create_texture` makes for
    /// `ExternalMemorySource::Dma(None)`, which otherwise fails outright on
    /// a format the driver can't do that with.
    pub fn dma_buf_linear_supported(&self, format: crate::TextureFormat) -> bool {
        let mut external_info = vk::PhysicalDeviceExternalImageFormatInfo::default()
            .handle_type(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let info = vk::PhysicalDeviceImageFormatInfo2::default()
            .format(super::map_texture_format(format))
            .ty(vk::ImageType::TYPE_2D)
            .tiling(vk::ImageTiling::LINEAR)
            .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC)
            .push_next(&mut external_info);
        let mut external = vk::ExternalImageFormatProperties::default();
        let mut properties = vk::ImageFormatProperties2::default().push_next(&mut external);
        let supported = unsafe {
            self.instance
                .core
                .get_physical_device_image_format_properties2(
                    self.physical_device,
                    &info,
                    &mut properties,
                )
                .is_ok()
        };
        supported
            && external
                .external_memory_properties
                .external_memory_features
                .contains(vk::ExternalMemoryFeatureFlags::EXPORTABLE)
    }

    /// An exported dma-buf texture laid out by one of `modifiers`, the
    /// driver's pick; None if it can't be made.
    pub fn create_dma_buf_texture(
        &self,
        desc: crate::TextureDesc,
        modifiers: &[u64],
    ) -> Option<super::Texture> {
        let extension = self.device.drm_format_modifier.as_ref()?;
        if modifiers.is_empty() {
            return None;
        }
        let mut list =
            vk::ImageDrmFormatModifierListCreateInfoEXT::default().drm_format_modifiers(modifiers);
        let mut external = vk::ExternalMemoryImageCreateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(super::map_texture_format(desc.format))
            .extent(super::map_extent_3d(&desc.size))
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(super::resource::map_texture_usage(
                desc.usage,
                desc.format.aspects(),
            ))
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .push_next(&mut list)
            .push_next(&mut external);
        let raw = unsafe { self.device.core.create_image(&info, None) }.ok()?;
        let mut chosen = vk::ImageDrmFormatModifierPropertiesEXT::default();
        if unsafe { extension.get_image_drm_format_modifier_properties(raw, &mut chosen) }.is_err() {
            unsafe { self.device.core.destroy_image(raw, None) };
            return None;
        }
        let requirements = unsafe { self.device.core.get_image_memory_requirements(raw) };
        let allocation = self.allocate_memory(
            requirements,
            crate::Memory::External(crate::ExternalMemorySource::Dma(None)),
            Some(raw),
        );
        unsafe {
            self.device
                .core
                .bind_image_memory(raw, allocation.memory, allocation.offset)
                .ok()?
        };
        let memory_handle = allocation.handle;
        Some(super::Texture {
            raw,
            memory_handle,
            target_size: [desc.size.width as u16, desc.size.height as u16],
            format: desc.format,
            external: super::resource::fetch_external_source(&self.device, allocation),
            drm_modifier: Some(chosen.drm_format_modifier),
        })
    }
}

impl super::Context {
    /// A texture over a dma-buf made elsewhere (another process's GPU
    /// frame): one plane of `desc.format`, laid out by `modifier` with
    /// `stride` bytes a row from `offset`, to sample from. None if it can't
    /// be made. Freed with `destroy_texture`.
    pub fn import_dma_buf_texture(
        &self,
        desc: crate::TextureDesc,
        fd: std::os::fd::OwnedFd,
        modifier: u64,
        offset: u64,
        stride: u64,
    ) -> Option<super::Texture> {
        let fd_device = self.device.external_memory.as_ref()?;
        self.device.drm_format_modifier.as_ref()?;
        // The size is what the other process says it is.
        let sides = 1..=self.capabilities().max_texture_side;
        if !sides.contains(&desc.size.width) || !sides.contains(&desc.size.height) {
            return None;
        }
        let plane = [vk::SubresourceLayout {
            offset,
            size: 0,
            row_pitch: stride,
            array_pitch: 0,
            depth_pitch: 0,
        }];
        let mut explicit = vk::ImageDrmFormatModifierExplicitCreateInfoEXT::default()
            .drm_format_modifier(modifier)
            .plane_layouts(&plane);
        let mut external = vk::ExternalMemoryImageCreateInfo::default()
            .handle_types(vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT);
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(super::map_texture_format(desc.format))
            .extent(super::map_extent_3d(&desc.size))
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT)
            .usage(vk::ImageUsageFlags::SAMPLED)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .push_next(&mut explicit)
            .push_next(&mut external);
        let raw = unsafe { self.device.core.create_image(&info, None) }.ok()?;
        let mut requirements = unsafe { self.device.core.get_image_memory_requirements(raw) };
        // Only memory types the buffer itself can be.
        let mut fd_properties = vk::MemoryFdPropertiesKHR::default();
        let fd_types = unsafe {
            fd_device.get_memory_fd_properties(
                vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT,
                fd.as_raw_fd(),
                &mut fd_properties,
            )
        }
        .map(|()| fd_properties.memory_type_bits)
        .unwrap_or(0);
        requirements.memory_type_bits &= fd_types;
        // Nor more than there is of it: not every driver looks, and the GPU
        // would read what's past its end.
        let whole = size_of_file(fd).is_none_or(|size| requirements.size <= size);
        if requirements.memory_type_bits == 0 || !whole {
            unsafe { self.device.core.destroy_image(raw, None) };
            return None;
        }
        let Some(allocation) = self.try_allocate_memory(
            requirements,
            crate::Memory::External(crate::ExternalMemorySource::Dma(Some(fd.as_raw_fd()))),
            Some(raw),
        ) else {
            unsafe { self.device.core.destroy_image(raw, None) };
            return None;
        };
        // The memory's from here, closed as it's freed.
        let _ = fd.into_raw_fd();
        if unsafe {
            self.device
                .core
                .bind_image_memory(raw, allocation.memory, allocation.offset)
        }
        .is_err()
        {
            unsafe { self.device.core.destroy_image(raw, None) };
            self.free_memory(allocation.handle);
            return None;
        }
        Some(super::Texture {
            raw,
            memory_handle: allocation.handle,
            target_size: [desc.size.width as u16, desc.size.height as u16],
            format: desc.format,
            external: None,
            drm_modifier: Some(modifier),
        })
    }
}

/// How much memory a dma-buf has. None if it doesn't say.
fn size_of_file(fd: i32) -> Option<u64> {
    use std::io::{Seek, SeekFrom};
    use std::os::fd::FromRawFd;
    // SAFETY: only borrowed: it's never dropped, so never closed.
    let file = unsafe { std::fs::File::from_raw_fd(fd) };
    std::mem::ManuallyDrop::new(file).seek(SeekFrom::End(0)).ok()
}
