use objc2::{ClassType, msg_send, rc::Retained, runtime::NSObject, runtime::ProtocolObject};
use objc2_core_foundation::CGSize;
use objc2_quartz_core::{CALayer, CAMetalDrawable as _, CAMetalLayer};

impl super::Surface {
    pub fn info(&self) -> crate::SurfaceInfo {
        self.info
    }

    /// The next image to draw into. None if the display has them all still,
    /// after a second.
    pub fn acquire_frame(&self) -> Option<super::Frame> {
        objc2::rc::autoreleasepool(|_| {
            let drawable = self.render_layer.nextDrawable()?;
            let texture = drawable.texture();
            Some(super::Frame { drawable, texture })
        })
    }
}

impl super::Context {
    /// Draws to `window`, a `UIView` whose own layer is a `CAMetalLayer`.
    pub fn create_surface<I: raw_window_handle::HasWindowHandle>(
        &self,
        window: &I,
    ) -> Result<super::Surface, crate::NotSupportedError> {
        let handle = window.window_handle().map(|handle| handle.as_raw());
        let Ok(raw_window_handle::RawWindowHandle::UiKit(handle)) = handle else {
            return Err(crate::NotSupportedError::PlatformNotSupported);
        };
        // SAFETY: the handle is of a live view, and this is its thread.
        let layer: Retained<CALayer> = unsafe {
            let view = handle.ui_view.cast::<NSObject>().as_ref();
            msg_send![view, layer]
        };
        let render_layer = layer
            .downcast::<CAMetalLayer>()
            .map_err(|_| crate::NotSupportedError::PlatformNotSupported)?;
        Ok(super::Surface {
            render_layer,
            info: crate::SurfaceInfo {
                format: crate::TextureFormat::Bgra8Unorm,
                alpha: crate::AlphaMode::Ignored,
            },
        })
    }

    pub fn destroy_surface(&self, _surface: &mut super::Surface) {}

    pub fn reconfigure_surface(&self, surface: &mut super::Surface, config: crate::SurfaceConfig) {
        surface.info = crate::SurfaceInfo {
            format: match config.color_space {
                crate::ColorSpace::Linear => crate::TextureFormat::Bgra8UnormSrgb,
                crate::ColorSpace::Srgb => crate::TextureFormat::Bgra8Unorm,
                crate::ColorSpace::ExtendedLinear | crate::ColorSpace::PassThroughFloat => {
                    crate::TextureFormat::Rgba16Float
                }
            },
            alpha: if config.transparent {
                crate::AlphaMode::PreMultiplied
            } else {
                crate::AlphaMode::Ignored
            },
        };
        let device = self.device.lock().unwrap();
        let layer = &surface.render_layer;
        layer.setOpaque(!config.transparent);
        layer.setDevice(Some(device.as_ref()));
        layer.setPixelFormat(super::map_texture_format(surface.info.format));
        layer.setFramebufferOnly(config.usage == crate::TextureUsage::TARGET);
        layer.setMaximumDrawableCount(3);
        layer.setDrawableSize(CGSize {
            width: config.size.width as f64,
            height: config.size.height as f64,
        });
    }
}
