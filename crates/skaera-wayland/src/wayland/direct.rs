//! Present one opaque, unmodified producer buffer instead of sampling it
//! into a second GPU image. Import asynchronously: rejection of a foreign
//! buffer must leave the regular renderer usable.
use crate::{Globals, WaylandClientStatePtr};
use skaera_core::{
    DmaBufFrame,
    platform::{PaintSurface, PrimitiveBatch, Scene, SurfaceSource},
};
use std::{
    os::fd::{AsFd, OwnedFd},
    sync::{Arc, Mutex, Weak},
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, event_created_child,
    protocol::wl_buffer::{self, WlBuffer},
};
use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_buffer_params_v1 as params;

type Lease = Arc<dyn Send + Sync>;

#[derive(Default)]
struct Usage {
    lease: Option<Lease>,
    retired: bool,
}

impl Dispatch<WlBuffer, Mutex<Usage>> for WaylandClientStatePtr {
    fn event(
        _: &mut Self,
        buffer: &WlBuffer,
        event: wl_buffer::Event,
        usage: &Mutex<Usage>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            let mut usage = usage.lock().unwrap();
            usage.lease = None;
            if usage.retired {
                buffer.destroy();
            }
        }
    }
}

struct Imported(WlBuffer);

impl Drop for Imported {
    fn drop(&mut self) {
        let mut usage = self.0.data::<Mutex<Usage>>().unwrap().lock().unwrap();
        if usage.lease.is_some() {
            // Destroying a busy buffer would lose its release event.
            usage.retired = true;
        } else {
            self.0.destroy();
        }
    }
}

type Import = Arc<Mutex<Option<Imported>>>;

impl Dispatch<params::ZwpLinuxBufferParamsV1, Import> for WaylandClientStatePtr {
    fn event(
        _: &mut Self,
        params: &params::ZwpLinuxBufferParamsV1,
        event: params::Event,
        slot: &Import,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let params::Event::Created { buffer } = event {
            *slot.lock().unwrap() = Some(Imported(buffer));
        }
        params.destroy();
    }
    event_created_child!(WaylandClientStatePtr, params::ZwpLinuxBufferParamsV1, [
        params::EVT_CREATED_OPCODE => (WlBuffer, Mutex::new(Usage::default())),
    ]);
}

struct Entry {
    fd: Weak<OwnedFd>,
    layout: (u32, u32, u32, u32, u64),
    slot: Import,
}

#[derive(Default)]
pub(super) struct Direct {
    buffers: Vec<Entry>,
    pub active: bool,
}

fn fits(s: &PaintSurface, size: (u32, u32)) -> bool {
    let b = &s.bounds;
    s.opaque
        && !s.grayscale
        && s.opacity == 1.
        && s.corner_radii == Default::default()
        && s.content_mask.corner_radii == Default::default()
        && b.origin == Default::default()
        && b.size.width.0 == size.0 as f32
        && b.size.height.0 == size.1 as f32
        && b.intersect(&s.content_mask.bounds) == *b
}

/// Only a final opaque image can replace all the preceding draw calls.
/// Anything on top, including a tooltip, requires normal composition.
fn candidate(scene: &Scene, size: (u32, u32)) -> Option<(&DmaBufFrame, Lease)> {
    let PrimitiveBatch::Surfaces([surface]) = scene.batches().last()? else {
        return None;
    };
    let SurfaceSource::DmaBuf(frame) = &surface.source else {
        return None;
    };
    if !fits(surface, size) || (frame.width, frame.height) != size {
        return None;
    }
    let lease = surface.presentation.as_ref()?.upgrade()?;
    Some((frame, lease))
}

impl Direct {
    pub fn buffer(
        &mut self,
        scene: &Scene,
        size: (u32, u32),
        globals: &Globals,
    ) -> Option<WlBuffer> {
        let (frame, lease) = candidate(scene, size)?;
        if !globals
            .dmabuf_layouts
            .borrow()
            .xrgb
            .contains(&frame.modifier)
        {
            return None;
        }
        let slot = self.import(frame, globals)?;
        let guard = slot.lock().unwrap();
        let buffer = &guard.as_ref()?.0;
        let mut usage = buffer.data::<Mutex<Usage>>()?.lock().unwrap();
        if usage.lease.is_some() {
            return None;
        }
        usage.lease = Some(lease);
        Some(buffer.clone())
    }

    fn import(&mut self, frame: &DmaBufFrame, globals: &Globals) -> Option<Import> {
        self.buffers.retain(|entry| entry.fd.strong_count() != 0);
        let fd = Arc::downgrade(&frame.fd);
        let layout = (
            frame.width,
            frame.height,
            frame.offset,
            frame.stride,
            frame.modifier,
        );
        if let Some(entry) = self
            .buffers
            .iter()
            .find(|entry| entry.fd.ptr_eq(&fd) && entry.layout == layout)
        {
            return Some(entry.slot.clone());
        }
        if self.buffers.len() >= 16 {
            return None;
        }
        let slot = Import::default();
        let params = globals
            .dmabuf
            .as_ref()?
            .create_params(&globals.qh, slot.clone());
        params.add(
            frame.fd.as_fd(),
            0,
            frame.offset,
            frame.stride,
            (frame.modifier >> 32) as u32,
            frame.modifier as u32,
        );
        params.create(
            frame.width as i32,
            frame.height as i32,
            skaera_render::XRGB8888,
            params::Flags::empty(),
        );
        self.buffers.push(Entry { fd, layout, slot });
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera_core::{Bounds, ContentMask, ScaledPixels, platform::Quad, size};

    #[test]
    fn presentation_requires_a_live_owner_and_a_whole_unmodified_picture() {
        let owner: Lease = Arc::new(());
        let bounds = Bounds {
            origin: Default::default(),
            size: size(ScaledPixels(640.), ScaledPixels(480.)),
        };
        let s = PaintSurface {
            order: 0,
            bounds,
            content_mask: ContentMask {
                bounds,
                ..Default::default()
            },
            source: SurfaceSource::DmaBuf(DmaBufFrame {
                fd: Arc::new(std::fs::File::open("/dev/null").unwrap().into()),
                key: 1,
                width: 640,
                height: 480,
                stride: 2560,
                offset: 0,
                modifier: 0,
            }),
            corner_radii: Default::default(),
            opacity: 1.,
            opaque: true,
            grayscale: false,
            presentation: Some(Arc::downgrade(&owner)),
        };
        let overlay = Quad {
            order: 0,
            bounds,
            content_mask: s.content_mask.clone(),
            border_style: Default::default(),
            background: skaera_core::rgb(0x123456).into(),
            border_color: Default::default(),
            corner_radii: Default::default(),
            border_widths: Default::default(),
        };
        let size = (640, 480);
        let top = Scene::of_picture_between([overlay.clone()], s.clone(), []);
        assert!(candidate(&top, size).is_some());
        assert!(candidate(&top, (639, 480)).is_none());
        let covered = Scene::of_picture_between([], s.clone(), [overlay]);
        assert!(candidate(&covered, size).is_none());
        for changed in [
            PaintSurface {
                opaque: false,
                ..s.clone()
            },
            PaintSurface {
                opacity: 0.9,
                ..s.clone()
            },
            PaintSurface {
                grayscale: true,
                ..s.clone()
            },
            PaintSurface {
                presentation: None,
                ..s.clone()
            },
        ] {
            assert!(candidate(&Scene::of_surfaces([changed]), size).is_none());
        }
        let mut clipped = s.clone();
        clipped.content_mask.bounds.size.width = ScaledPixels(600.);
        assert!(!fits(&clipped, size));
        let mut rounded = s;
        rounded.content_mask.corner_radii.top_left = ScaledPixels(2.);
        assert!(!fits(&rounded, size));
        drop(owner);
        assert!(candidate(&top, size).is_none());
    }
}
