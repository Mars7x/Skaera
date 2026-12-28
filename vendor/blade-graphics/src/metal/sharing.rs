//! What Metal has none of: images shared by descriptor (dma-bufs, Vulkan's
//! opaque handles) and sync files. Nothing can be imported.

use std::{
    convert::Infallible,
    os::fd::{BorrowedFd, OwnedFd},
    sync::Arc,
};

/// See the Vulkan side's.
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

/// There are none.
pub struct ImportedImage(Infallible);

impl ImportedImage {
    pub fn view(&self) -> super::TextureView {
        match self.0 {}
    }

    pub fn acquire(&self, _encoder: &mut super::CommandEncoder) {
        match self.0 {}
    }

    pub fn release(&self, _encoder: &mut super::CommandEncoder) {
        match self.0 {}
    }
}

impl super::Context {
    pub fn supports_dma_buf(&self) -> bool {
        false
    }

    pub fn supports_shared_device(&self, _device_uuid: [u8; 16], _driver_uuid: [u8; 16]) -> bool {
        false
    }

    /// None, always.
    ///
    /// # Safety
    /// Nothing is asked of the caller here; see the Vulkan side's.
    pub unsafe fn import_shared_image(
        self: &Arc<Self>,
        _info: SharedImageImport<'_>,
    ) -> Option<ImportedImage> {
        None
    }

    /// None, always.
    pub fn import_dma_buf_texture(
        &self,
        _desc: crate::TextureDesc,
        _fd: OwnedFd,
        _modifier: u64,
        _offset: u64,
        _stride: u64,
    ) -> Option<super::Texture> {
        None
    }

    /// Waits for everything submitted so far.
    pub fn wait_for_queue(&self) {
        use objc2_metal::{MTLCommandBuffer as _, MTLCommandQueue as _};
        objc2::rc::autoreleasepool(|_| {
            if let Some(last) = self.queue.lock().unwrap().commandBuffer() {
                last.commit();
                last.waitUntilCompleted();
            }
        });
    }
}
