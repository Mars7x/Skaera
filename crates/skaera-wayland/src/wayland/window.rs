use std::{
    cell::{Cell, Ref, RefCell, RefMut},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use calloop::{
    LoopHandle,
    timer::{TimeoutAction, Timer},
};

use skaera_core::collections::HashMap;
use skaera_render::gpu;

use wayland_backend::client::ObjectId;
use wayland_client::WEnum;
use wayland_client::{
    Proxy,
    protocol::{wl_buffer, wl_shm, wl_surface},
};
use wayland_protocols::wp::idle_inhibit::zv1::client::zwp_idle_inhibitor_v1;
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_surface_v1;
use wayland_protocols::wp::linux_dmabuf::zv1::client::zwp_linux_buffer_params_v1;
use wayland_protocols::wp::fractional_scale::v1::client::wp_fractional_scale_v1;
use wayland_protocols::wp::viewporter::client::wp_viewport;
use wayland_protocols::xdg::decoration::zv1::client::zxdg_toplevel_decoration_v1;
use wayland_protocols::xdg::foreign::zv2::client::zxdg_imported_v2;
use wayland_protocols::xdg::shell::client::xdg_toplevel::{self};
use wayland_protocols::xdg::shell::client::{xdg_popup, xdg_positioner, xdg_surface};
use wayland_protocols_plasma::blur::client::org_kde_kwin_blur;

use super::pacing::{Completion, Fire, Next, Pacer};
use super::{display::WaylandDisplay, serial::SerialKind};
use crate::{Globals, Output, WaylandClientStatePtr};
use skaera_core::{Capslock, DispatchEventResult};
use skaera_core::WindowKind;
use skaera_core::platform::Scene;
use skaera_core::platform::{PlatformAtlas, PlatformInputHandler, PlatformWindow};
use skaera_core::platform::{RequestFrameOptions, WindowParams};
use skaera_core::{
    AnyWindowHandle, Bounds, Decorations, DevicePixels, GpuSpecs, Modifiers, Pixels, PlatformDisplay,
    PlatformInput, Point, ResizeEdge, Size, Tiling, WindowAppearance,
    WindowBackgroundAppearance, WindowBounds, WindowControlArea, WindowControls, WindowDecorations,
    px, size,
};
use skaera_render::{ARGB8888, BladeContext, BladeRenderer, BladeSurfaceConfig, XRGB8888};

/// When the window draws (`pacing.rs`): frames come when the compositor
/// answers a frame callback, which the window asks for only while it wants
/// frames, or when the core wakes an idle window.
pub(crate) struct Pacing {
    pacer: RefCell<Pacer>,
    loop_handle: LoopHandle<'static, WaylandClientStatePtr>,
    /// A frame was drawn since the frame began.
    presented: Cell<bool>,
    /// The times its frames are drawn for.
    beat: Cell<skaera_core::clock::Beat>,
    /// Whether the last frame asked for the next: something was moving.
    moving: Cell<bool>,
    /// The first frame waits for the window's colour to be known
    /// (`hold_first_frame`).
    first_frame_held: Cell<bool>,
}
/// The longest a window's first frame waits for its colour to be known.
const FIRST_FRAME_WAIT: Duration = Duration::from_millis(100);

#[derive(Default)]
pub(crate) struct Callbacks {
    request_frame: Option<Box<dyn FnMut(RequestFrameOptions)>>,
    input: Option<Box<dyn FnMut(skaera_core::PlatformInput) -> skaera_core::DispatchEventResult>>,
    active_status_change: Option<Box<dyn FnMut(bool)>>,
    hover_status_change: Option<Box<dyn FnMut(bool)>>,
    pointer_lock: Option<Box<dyn FnMut(skaera_core::PointerLockEvent)>>,
    resize: Option<Box<dyn FnMut(Size<Pixels>, f32)>>,
    moved: Option<Box<dyn FnMut()>>,
    should_close: Option<Box<dyn FnMut() -> bool>>,
    close: Option<Box<dyn FnOnce()>>,
    appearance_changed: Option<Box<dyn FnMut()>>,
    pub(super) display_colour_changed: Option<Box<dyn FnMut()>>,
}


#[derive(Debug)]
struct InProgressConfigure {
    size: Option<Size<Pixels>>,
    fullscreen: bool,
    maximized: bool,
    resizing: bool,
    tiling: Tiling,
}

pub struct WaylandWindowState {
    xdg_surface: xdg_surface::XdgSurface,
    acknowledged_first_configure: bool,
    pub surface: wl_surface::WlSurface,
    decoration: Option<zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1>,
    app_id: Option<String>,
    appearance: WindowAppearance,
    blur: Option<org_kde_kwin_blur::OrgKdeKwinBlur>,
    /// Keeps the screen on while there is one.
    idle_inhibitor: Option<zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1>,
    /// The standard background blur; the corner radius the app gave
    /// a blurred background, else its background's own corners; and the
    /// elements painted with a backdrop blur.
    background_effect: Option<ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1>,
    background_radius: Option<f32>,
    background_corners: Option<skaera_core::Corners<Pixels>>,
    blur_panels: Vec<skaera_core::platform::BlurShape>,
    toplevel: Option<xdg_toplevel::XdgToplevel>,
    popup: Option<xdg_popup::XdgPopup>,
    /// The other app's window this is a dialog of, for as long as it's held.
    foreign_parent: Option<zxdg_imported_v2::ZxdgImportedV2>,
    /// Where a popup is placed against its parent, to place it again at a
    /// new size ([`PopupPlacement`]).
    popup_placement: Option<PopupPlacement>,
    /// It's a popup without the grab that has the compositor close it on a press elsewhere.
    ungrabbed: bool,
    viewport: Option<wp_viewport::WpViewport>,
    /// What the compositor sends the window's preferred fractional scale on.
    fractional_scale: Option<wp_fractional_scale_v1::WpFractionalScaleV1>,
    outputs: HashMap<ObjectId, Output>,
    display: Option<(ObjectId, Output)>,
    pub(super) globals: Globals,
    pub(super) renderer: BladeRenderer,
    /// The compositor's buffer for each of the renderer's frames,
    /// with the set of frames it was made for.
    direct: super::direct::Direct,
    frame_buffers: [Option<(u64, wl_buffer::WlBuffer)>; skaera_render::FRAMES],
    /// Shared memory holding shm frames, for one set of frames.
    shm_frames: Option<(u64, std::fs::File)>,
    /// When a frame was last written out for `SKAERA_DUMP_FRAMES`.
    last_dump: Option<std::time::Instant>,
    bounds: Bounds<Pixels>,
    scale: f32,
    input_handler: Option<PlatformInputHandler>,
    decorations: WindowDecorations,
    background_appearance: WindowBackgroundAppearance,
    fullscreen: bool,
    maximized: bool,
    tiling: Tiling,
    window_bounds: Bounds<Pixels>,
    client: WaylandClientStatePtr,
    handle: AnyWindowHandle,
    active: bool,
    hovered: bool,
    in_progress_configure: Option<InProgressConfigure>,
    resize_throttle: bool,
    in_progress_window_controls: Option<WindowControls>,
    window_controls: WindowControls,
    client_inset: Option<Pixels>,
    /// What that was when the window last floated.
    floating_inset: Option<Pixels>,
    accesskit_adapter: Option<accesskit_unix::Adapter>,
    /// HDR: the display the window is on, and its frames' description
    /// (`colour.rs`); None without a colour manager.
    pub(super) colour: Option<super::colour::WindowColour>,
}

#[derive(Clone)]
pub struct WaylandWindowStatePtr {
    pub(super) state: Rc<RefCell<WaylandWindowState>>,
    pub(super) callbacks: Rc<RefCell<Callbacks>>,
    pacing: Rc<Pacing>,
}

/// What changed in a frame, for the compositor to recompose: rectangles
/// of it, in the buffer's pixels (`BladeRenderer::take_damage`); none
/// counts as the whole frame, since a new buffer always shows something
/// new.
#[derive(Clone, Copy)]
pub(crate) enum Damage<'a> {
    Rects(&'a [Bounds<DevicePixels>]),
}

impl Damage<'_> {
    fn send(self, surface: &wl_surface::WlSurface) {
        match self {
            // Rectangles: as many as the compositor needs, merged by it.
            Damage::Rects(rects) if !rects.is_empty() => {
                for rect in rects {
                    surface.damage_buffer(
                        rect.origin.x.0,
                        rect.origin.y.0,
                        rect.size.width.0,
                        rect.size.height.0,
                    );
                }
            }
            _ => surface.damage_buffer(0, 0, i32::MAX, i32::MAX),
        }
    }
}

/// A compositor buffer for one of a window's frames, so its release
/// frees that frame to draw into again.
pub(crate) struct FrameBuffer {
    pub surface: ObjectId,
    pub drawn: skaera_render::Drawn,
}

impl WaylandWindowState {
    /// Attaches the frame the renderer drew last, ready for the
    /// commit that completes the frame, with what changed in it.
    fn attach_drawn(&mut self, damage: Damage<'_>) {
        let Some(drawn) = self.renderer.take_drawn() else {
            return;
        };
        match self.frame_buffer(drawn) {
            Some(buffer) => self.attach_buffer(&buffer, damage),
            None => {
                self.renderer.release(drawn);
            }
        }
    }

    fn attach_buffer(&mut self, buffer: &wl_buffer::WlBuffer, damage: Damage<'_>) {
        // A change of description goes with the first frame in
        // the new format, in the same commit.
        if let Some(colour) = self.colour.as_mut() {
            colour.before_commit(
                self.globals.colour_manager.as_ref(),
                &self.surface,
                &self.globals.qh,
            );
        }
        self.crop();
        self.surface.attach(Some(buffer), 0, 0);
        damage.send(&self.surface);
    }

    /// With a viewport, shows only the window's part of the buffer: a
    /// dma-buf frame's image is rounded up in size steps
    /// (`skaera_render::frames::SIZE_STEP`), and a buffer narrower than
    /// its image isn't safe for every tiled layout. The source is in the
    /// buffer's pixels over its scale: 1 with fractional scaling, else the
    /// window's whole-number scale.
    fn crop(&self) {
        let Some(viewport) = &self.viewport else {
            return;
        };
        let (width, height) = self.renderer.frames().size();
        let buffer_scale = if self.globals.fractional_scale_manager.is_some() {
            1.0
        } else {
            f64::from(self.scale.round().max(1.0))
        };
        viewport.set_source(
            0.0,
            0.0,
            f64::from(width) / buffer_scale,
            f64::from(height) / buffer_scale,
        );
        viewport.set_destination(
            self.bounds.size.width.as_f32() as i32,
            self.bounds.size.height.as_f32() as i32,
        );
    }

    /// The compositor's buffer for `drawn`, made once for each set of
    /// frames; an shm frame is copied into its shared memory first.
    fn frame_buffer(&mut self, drawn: skaera_render::Drawn) -> Option<wl_buffer::WlBuffer> {
        use skaera_render::{FRAMES, Sharing};
        let frames = self.renderer.frames();
        let (width, height) = frames.size();
        let format = frames.format().drm_format(frames.transparent());
        let bytes_per_pixel = frames.format().bytes_per_pixel() as usize;
        let bytes = width as usize * height as usize * bytes_per_pixel;
        if frames.sharing() == Sharing::Shm {
            if self.shm_frames.as_ref().map(|(g, _)| *g) != Some(drawn.generation) {
                let file = shm_file(bytes * FRAMES)?;
                self.shm_frames = Some((drawn.generation, file));
            }
            let (_, file) = self.shm_frames.as_ref()?;
            let pixels = frames.pixels(drawn.index)?;
            use std::os::unix::fs::FileExt;
            file.write_all_at(pixels, (drawn.index * bytes) as u64).ok()?;
            if frames.format() == skaera_render::FrameFormat::Bgra8 {
                dump_frame(&self.surface.id(), pixels, width, height, &mut self.last_dump);
            }
        }
        if let Some((generation, buffer)) = &self.frame_buffers[drawn.index]
            && *generation == drawn.generation
        {
            return Some(buffer.clone());
        }
        if let Some((_, old)) = self.frame_buffers[drawn.index].take() {
            old.destroy();
        }
        let qh = &self.globals.qh;
        let data = FrameBuffer {
            surface: self.surface.id(),
            drawn,
        };
        let buffer = match frames.sharing() {
            Sharing::DmaBuf => {
                let dmabuf = self.globals.dmabuf.as_ref()?;
                let (fd, offset, stride) = frames.dma_buf(drawn.index)?;
                let params = dmabuf.create_params(qh, ());
                // One plane, in its layout (modifier 0 is linear).
                let modifier = frames.modifier(drawn.index);
                params.add(
                    fd,
                    0,
                    offset,
                    stride,
                    (modifier >> 32) as u32,
                    modifier as u32,
                );
                // The image may be bigger than the window (sizes go in
                // steps); with a viewport, the buffer is the whole image
                // and the viewport crops it, so its layout is the one the
                // GPU made whatever the modifier (see `crop`).
                let (buffer_width, buffer_height) = if self.viewport.is_some() {
                    frames.image_size()
                } else {
                    (width, height)
                };
                let buffer = params.create_immed(
                    buffer_width as i32,
                    buffer_height as i32,
                    format,
                    zwp_linux_buffer_params_v1::Flags::empty(),
                    qh,
                    data,
                );
                params.destroy();
                buffer
            }
            Sharing::Shm => {
                let (_, file) = self.shm_frames.as_ref()?;
                let pool = self.globals.shm.create_pool(
                    std::os::fd::AsFd::as_fd(file),
                    (bytes * FRAMES) as i32,
                    qh,
                    (),
                );
                // wl_shm's own codes for the two 8-bit formats; DRM's
                // fourccs for the rest.
                let shm_format = match format {
                    ARGB8888 => wl_shm::Format::Argb8888,
                    XRGB8888 => wl_shm::Format::Xrgb8888,
                    fourcc => wl_shm::Format::try_from(fourcc).ok()?,
                };
                let buffer = pool.create_buffer(
                    (drawn.index * bytes) as i32,
                    width as i32,
                    height as i32,
                    (width as usize * bytes_per_pixel) as i32,
                    shm_format,
                    qh,
                    data,
                );
                pool.destroy();
                buffer
            }
        };
        self.frame_buffers[drawn.index] = Some((drawn.generation, buffer.clone()));
        Some(buffer)
    }

    /// The compositor let go of a frame; true when a skipped frame should
    /// be drawn now.
    pub(crate) fn release_frame(&mut self, drawn: skaera_render::Drawn) -> bool {
        self.renderer.release(drawn)
    }
}

impl WaylandWindowState {
    pub(crate) fn new(
        handle: AnyWindowHandle,
        surface: wl_surface::WlSurface,
        xdg_surface: xdg_surface::XdgSurface,
        toplevel: Option<xdg_toplevel::XdgToplevel>,
        popup: Option<xdg_popup::XdgPopup>,
        decoration: Option<zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1>,
        appearance: WindowAppearance,
        viewport: Option<wp_viewport::WpViewport>,
        client: WaylandClientStatePtr,
        globals: Globals,
        gpu_context: &BladeContext,
        options: WindowParams,
        scale: f32,
    ) -> anyhow::Result<Self> {
        // Frames reach the compositor as dma-bufs, or copied into
        // shared memory where the GPU or compositor can't share them; no
        // Vulkan window surface, which needs libwayland-client.
        let sharing = if globals.dmabuf.is_some()
            && gpu_context.supports_dma_buf()
            && std::env::var_os("SKAERA_SHM_FRAMES").is_none()
            // Dumped frames are read from shared memory.
            && std::env::var_os("SKAERA_DUMP_FRAMES").is_none()
        {
            skaera_render::Sharing::DmaBuf
        } else {
            skaera_render::Sharing::Shm
        };
        let renderer = {
            let size = options.bounds.to_device_pixels(scale).size;
            let config = BladeSurfaceConfig {
                size: gpu::Extent {
                    width: size.width.0 as u32,
                    height: size.height.0 as u32,
                    depth: 1,
                },
                transparent: true,
            };
            let mut layouts = globals.dmabuf_layouts.borrow().clone();
            layouts.shm_half_float = globals.shm_half_float();
            BladeRenderer::new(gpu_context, sharing, layouts, config)?
        };
        let colour = globals.colour_manager.as_ref().map(|manager| {
            super::colour::WindowColour::new(
                manager,
                *globals.colour_support.borrow(),
                &surface,
                &globals.qh,
                renderer.hdr_frames_supported(),
                &renderer.gpu_specs().driver_name,
            )
        });

        Ok(Self {
            popup_placement: None,
            ungrabbed: false,
            foreign_parent: None,
            xdg_surface,
            acknowledged_first_configure: false,
            surface,
            decoration,
            app_id: options.app_id.clone(),
            blur: None,
            idle_inhibitor: None,
            background_effect: None,
            background_radius: None,
            background_corners: None,
            blur_panels: Vec::new(),
            toplevel,
            popup,
            viewport,
            fractional_scale: None,
            globals,
            outputs: HashMap::default(),
            display: None,
            renderer,
            direct: Default::default(),
            frame_buffers: Default::default(),
            shm_frames: None,
            last_dump: None,
            bounds: options.bounds,
            scale,
            input_handler: None,
            decorations: WindowDecorations::Client,
            background_appearance: WindowBackgroundAppearance::Opaque,
            fullscreen: false,
            maximized: false,
            tiling: Tiling::default(),
            window_bounds: options.bounds,
            in_progress_configure: None,
            resize_throttle: false,
            client,
            appearance,
            handle,
            active: false,
            hovered: false,
            in_progress_window_controls: None,
            window_controls: WindowControls::default(),
            client_inset: None,
            floating_inset: None,
            accesskit_adapter: None,
            colour,
        })
    }

    pub fn is_transparent(&self) -> bool {
        self.decorations == WindowDecorations::Client
            || self.background_appearance != WindowBackgroundAppearance::Opaque
    }

    pub fn primary_output_scale(&mut self) -> i32 {
        let mut scale = 1;
        // The display it was on, as that is now, while it's still on it.
        let mut current_output = self
            .display
            .take()
            .and_then(|(id, _)| Some((id.clone(), self.outputs.get(&id)?.clone())));
        for (id, output) in self.outputs.iter() {
            if let Some((_, output_data)) = &current_output {
                if output.scale > output_data.scale {
                    current_output = Some((id.clone(), output.clone()));
                }
            } else {
                current_output = Some((id.clone(), output.clone()));
            }
            scale = scale.max(output.scale);
        }
        self.display = current_output;
        scale
    }

    pub fn inset(&self) -> Pixels {
        match self.decorations {
            WindowDecorations::Server => px(0.0),
            WindowDecorations::Client => self.client_inset.unwrap_or(px(0.0)),
        }
    }
}

pub(crate) struct WaylandWindow(pub WaylandWindowStatePtr);
pub enum ImeInput {
    InsertText(String),
    SetMarkedText(String),
    UnmarkText,
    DeleteText,
}

impl Drop for WaylandWindow {
    fn drop(&mut self) {
        // Before the wait for the GPU below, which is long when it's busy.
        self.hide();
        let mut state = self.0.state.borrow_mut();
        let surface_id = state.surface.id();
        let client = state.client.clone();

        for (_, buffer) in state.frame_buffers.iter_mut().filter_map(Option::take) {
            buffer.destroy();
        }
        state.renderer.destroy();
        if let Some(colour) = state.colour.as_mut() {
            colour.destroy();
        }
        if let Some(decoration) = &state.decoration {
            decoration.destroy();
        }
        if let Some(blur) = &state.blur {
            blur.release();
        }
        if let Some(effect) = &state.background_effect {
            effect.destroy();
        }
        if let Some(inhibitor) = &state.idle_inhibitor {
            inhibitor.destroy();
        }
        // Before the surface it's of.
        client.unlock_pointer(&surface_id, None);
        if let Some(parent) = &state.foreign_parent {
            parent.destroy();
        }
        if let Some(popup) = &state.popup {
            popup.destroy();
        }
        if let Some(toplevel) = &state.toplevel {
            toplevel.destroy();
        }
        if let Some(viewport) = &state.viewport {
            viewport.destroy();
        }
        if let Some(fractional_scale) = &state.fractional_scale {
            fractional_scale.destroy();
        }
        state.xdg_surface.destroy();
        state.surface.destroy();

        let state_ptr = self.0.clone();
        state
            .globals
            .executor
            .spawn(async move {
                state_ptr.close();
                client.drop_window(&surface_id)
            })
            .detach();
        drop(state);
    }
}

impl WaylandWindow {
    fn borrow(&self) -> Ref<'_, WaylandWindowState> {
        self.0.state.borrow()
    }

    fn borrow_mut(&self) -> RefMut<'_, WaylandWindowState> {
        self.0.state.borrow_mut()
    }

    /// A window that's drawn at `scale` until the compositor gives its own.
    pub fn new(
        handle: AnyWindowHandle,
        scale: f32,
        globals: Globals,
        gpu_context: &BladeContext,
        client: WaylandClientStatePtr,
        loop_handle: LoopHandle<'static, WaylandClientStatePtr>,
        params: WindowParams,
        appearance: WindowAppearance,
        parent: Option<WaylandWindowStatePtr>,
        popup_serial: Option<u32>,
    ) -> anyhow::Result<(Self, ObjectId)> {
        let mut params = params;
        if params.kind == WindowKind::Normal
            && let Some(size) = window_size_override()
        {
            params.bounds.size = size;
        }
        let surface = globals.compositor.create_surface(&globals.qh, ());
        let xdg_surface = globals
            .wm_base
            .get_xdg_surface(&surface, &globals.qh, surface.id());
        let mut popup_placement = None;
        let mut foreign_parent = None;
        let (toplevel, popup) = if params.kind == WindowKind::PopUp {
            let parent = parent
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("Popup requires a focused parent"))?;
            let parent = parent.state.borrow();
            let placement = if let Some(anchor) = params.popup_anchor {
                // Below the anchor, right edges aligned; the compositor flips
                // it above only when it would leave the screen.
                PopupPlacement {
                    anchor_rect: (
                        (anchor.origin.x.as_f32() - parent.inset().as_f32()).max(0.) as i32,
                        (anchor.origin.y.as_f32() - parent.inset().as_f32()).max(0.) as i32,
                        anchor.size.width.as_f32().max(1.) as i32,
                        anchor.size.height.as_f32().max(1.) as i32,
                    ),
                    gravity: xdg_positioner::Gravity::BottomLeft,
                }
            } else {
                PopupPlacement {
                    anchor_rect: (
                        (params.bounds.origin.x.as_f32() - parent.inset().as_f32()).max(0.) as i32,
                        (params.bounds.origin.y.as_f32() - parent.inset().as_f32()).max(0.) as i32,
                        1,
                        1,
                    ),
                    gravity: xdg_positioner::Gravity::BottomRight,
                }
            };
            let positioner = placement.positioner(&globals, params.bounds.size);
            popup_placement = Some(placement);
            let popup = xdg_surface.get_popup(
                Some(&parent.xdg_surface),
                &positioner,
                &globals.qh,
                surface.id(),
            );
            positioner.destroy();
            if let Some(serial) = popup_serial {
                popup.grab(&globals.seat, serial);
            }
            (None, Some(popup))
        } else {
            let toplevel = xdg_surface.get_toplevel(&globals.qh, surface.id());
            if params.kind == WindowKind::Floating {
                let parent = parent.as_ref().and_then(|p| p.toplevel());
                toplevel.set_parent(parent.as_ref());
            }
            if let Some(size) = params.window_min_size {
                toplevel.set_min_size(size.width.as_f32() as i32, size.height.as_f32() as i32);
            }
            // In the same flush as `get_toplevel`: GNOME Shell matches a window to
            // its app when the window is created, and the renderer set-up below
            // round-trips to the compositor before `set_app_id` would run.
            if let Some(app_id) = &params.app_id {
                toplevel.set_app_id(app_id.clone());
            }
            if let Some(title) = params.titlebar.as_ref().and_then(|t| t.title.as_ref()) {
                toplevel.set_title(title.to_string());
            }
            // Before it's mapped, so it opens where a dialog does, focused.
            foreign_parent = params
                .foreign_parent
                .as_ref()
                .zip(globals.importer.as_ref())
                .map(|(handle, importer)| {
                    let imported = importer.import_toplevel(handle.clone(), &globals.qh, ());
                    imported.set_parent_of(&surface);
                    imported
                });
            (Some(toplevel), None)
        };

        let fractional_scale = globals
            .fractional_scale_manager
            .as_ref()
            .map(|manager| manager.get_fractional_scale(&surface, &globals.qh, surface.id()));

        // Attempt to set up window decorations based on the requested configuration
        let decoration = toplevel.as_ref().and_then(|toplevel| {
            globals
                .decoration_manager
                .as_ref()
                .map(|manager| manager.get_toplevel_decoration(toplevel, &globals.qh, surface.id()))
        });

        if globals.fractional_scale_manager.is_none() {
            surface.set_buffer_scale(scale as i32);
        }

        let viewport = globals
            .viewporter
            .as_ref()
            .map(|viewporter| viewporter.get_viewport(&surface, &globals.qh, ()));

        let this = Self(WaylandWindowStatePtr {
            state: Rc::new(RefCell::new(WaylandWindowState::new(
                handle,
                surface.clone(),
                xdg_surface,
                toplevel,
                popup,
                decoration,
                appearance,
                viewport,
                client,
                globals,
                gpu_context,
                params,
                scale,
            )?)),
            callbacks: Rc::new(RefCell::new(Callbacks::default())),
            pacing: Rc::new(Pacing {
                pacer: RefCell::new(Pacer::default()),
                loop_handle,
                presented: Cell::new(false),
                beat: Cell::default(),
                moving: Cell::default(),
                first_frame_held: Cell::new(false),
            }),
        });

        {
            let mut state = this.borrow_mut();
            state.ungrabbed = popup_placement.is_some() && popup_serial.is_none();
            state.popup_placement = popup_placement;
            state.foreign_parent = foreign_parent;
            state.fractional_scale = fractional_scale;
        }

        // The initial commit waits for `map_window`, which runs after the app
        // ID is set: the shell matches a window to its app when it is created.
        Ok((this, surface.id()))
    }
}

/// Where a popup goes against its parent: the anchor rectangle (in the
/// parent's surface, inset left out) and which way from its bottom-right
/// corner the popup grows. Kept to place the popup again at a new size.
#[derive(Clone, Copy)]
struct PopupPlacement {
    anchor_rect: (i32, i32, i32, i32),
    gravity: xdg_positioner::Gravity,
}

impl PopupPlacement {
    /// A positioner for a popup of `size` placed so: flipped and slid by
    /// the compositor to stay on screen, and shortened if it must be.
    fn positioner(&self, globals: &Globals, size: Size<Pixels>) -> xdg_positioner::XdgPositioner {
        let positioner = globals.wm_base.create_positioner(&globals.qh, ());
        positioner.set_size(
            size.width.as_f32().max(1.) as i32,
            size.height.as_f32().max(1.) as i32,
        );
        let (x, y, width, height) = self.anchor_rect;
        positioner.set_anchor_rect(x, y, width, height);
        positioner.set_anchor(xdg_positioner::Anchor::BottomRight);
        positioner.set_gravity(self.gravity);
        positioner.set_constraint_adjustment(
            xdg_positioner::ConstraintAdjustment::FlipX
                | xdg_positioner::ConstraintAdjustment::FlipY
                | xdg_positioner::ConstraintAdjustment::SlideX
                | xdg_positioner::ConstraintAdjustment::SlideY
                | xdg_positioner::ConstraintAdjustment::ResizeY,
        );
        positioner
    }
}

impl WaylandWindowStatePtr {
    /// The compositor let go of one of this window's frames.
    pub(crate) fn release_frame(&self, drawn: skaera_render::Drawn) {
        let skipped = self.state.borrow_mut().release_frame(drawn);
        if skipped {
            // The frame skipped while every image was held, drawn now. The
            // core counts it as shown, so it's asked to show it again.
            self.run_frame(false, true);
        }
    }

    pub fn handle(&self) -> AnyWindowHandle {
        self.state.borrow().handle
    }

    pub fn surface(&self) -> wl_surface::WlSurface {
        self.state.borrow().surface.clone()
    }

    pub fn toplevel(&self) -> Option<xdg_toplevel::XdgToplevel> {
        self.state.borrow().toplevel.clone()
    }

    /// How many device pixels one of its own is.
    pub fn scale(&self) -> f32 {
        self.state.borrow().scale
    }

    pub fn ptr_eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.state, &other.state)
    }

    /// The compositor answered the frame callback.
    pub fn frame(&self) {
        self.run_frame(true, false);
    }

    /// Draws a frame: for a frame callback, or one the compositor hasn't
    /// sent (the first, or drawn without one). `show` has it drawn even if
    /// nothing changed.
    fn run_frame(&self, from_callback: bool, show: bool) {
        if let Ok(mut state) = self.state.try_borrow_mut() {
            state.resize_throttle = false;
        }
        let Ok(mut cb) = self.callbacks.try_borrow_mut() else {
            return;
        };
        self.pacing
            .pacer
            .borrow_mut()
            .begin_frame(Instant::now(), from_callback);
        let mut beat = self.pacing.beat.get();
        let at = skaera_core::clock::frame_time(
            &mut beat,
            Instant::now(),
            self.refresh_interval(),
            self.pacing.moving.get(),
        );
        self.pacing.beat.set(beat);
        if let Some(fun) = cb.request_frame.as_mut() {
            let options = RequestFrameOptions {
                require_presentation: show,
            };
            skaera_core::clock::during_frame(at, || fun(options));
        }
        drop(cb);
        // The core completes its frames (`completed_frame`); one it didn't
        // (no frame callback set, or its window gone) ends here.
        if self.pacing.pacer.borrow().in_frame() {
            self.finish_frame(false);
        }
    }

    /// Ends the frame: commits what it drew, with a request for the next
    /// frame callback for animation or a streaming surface. A frame that drew
    /// nothing and wants nothing commits nothing, so an idle window costs
    /// nothing until the core wakes it.
    fn finish_frame(&self, wants_another: bool) {
        let presented = self.pacing.presented.take();
        self.pacing.moving.set(wants_another);
        let Completion {
            request_callback,
            commit,
            next,
        } = self
            .pacing
            .pacer
            .borrow_mut()
            .end_frame(Instant::now(), presented, wants_another);
        if let Ok(state) = self.state.try_borrow() {
            if request_callback {
                state.surface.frame(&state.globals.qh, state.surface.id());
            }
            if commit {
                state.surface.commit();
            }
        }
        self.schedule(next);
    }

    /// The compositor says the window can't be seen at all (minimized,
    /// fully covered, on another workspace), or no longer: suspended, it
    /// draws nothing, not even on the withheld timer, until it can be seen.
    fn set_suspended(&self, suspended: bool) {
        let next = self
            .pacing
            .pacer
            .borrow_mut()
            .set_suspended(suspended, Instant::now());
        self.schedule(next);
    }

    /// The core wants a frame.
    fn wake(&self) {
        let next = self.pacing.pacer.borrow_mut().wake(Instant::now());
        self.schedule(next);
    }

    /// Runs the pacer's timer, if it asks for one.
    fn schedule(&self, next: Next) {
        let Next::Schedule(wait, timer) = next else {
            return;
        };
        let (state, callbacks, pacing) = (
            Rc::downgrade(&self.state),
            Rc::downgrade(&self.callbacks),
            Rc::downgrade(&self.pacing),
        );
        let _ = self
            .pacing
            .loop_handle
            .insert_source(Timer::from_duration(wait), move |_, _, _| {
                if let (Some(state), Some(callbacks), Some(pacing)) =
                    (state.upgrade(), callbacks.upgrade(), pacing.upgrade())
                {
                    WaylandWindowStatePtr {
                        state,
                        callbacks,
                        pacing,
                    }
                    .timer_fired(timer);
                }
                TimeoutAction::Drop
            });
    }

    fn timer_fired(&self, timer: u64) {
        let refresh = self.refresh_interval();
        let fire = self
            .pacing
            .pacer
            .borrow_mut()
            .fire(timer, Instant::now(), refresh);
        match fire {
            Fire::Nothing => {}
            Fire::Draw => self.run_frame(false, false),
            Fire::RequestCallback => {
                if let Ok(state) = self.state.try_borrow() {
                    state.surface.frame(&state.globals.qh, state.surface.id());
                    state.surface.commit();
                }
            }
            Fire::Schedule(wait, timer) => self.schedule(Next::Schedule(wait, timer)),
        }
    }

    /// A refresh of the display the window is on.
    fn refresh_interval(&self) -> Duration {
        self.state
            .try_borrow()
            .ok()
            .and_then(|state| state.display.as_ref()?.1.refresh_rate())
            .filter(|hz| *hz > 1.)
            .map_or(super::pacing::DEFAULT_REFRESH, |hz| {
                Duration::from_secs_f32(1. / hz)
            })
    }

    /// Holds the first frame until the window's colour is known (at most
    /// `FIRST_FRAME_WAIT`): on an HDR display the answer comes a few round
    /// trips after the window is made, and a first frame drawn before it
    /// was drawn in SDR and then again in HDR, with the frames' images and
    /// the pipelines made twice (about 13 ms in a release build).
    fn hold_first_frame(&self) {
        self.pacing.first_frame_held.set(true);
        let (state, callbacks, pacing) = (
            Rc::downgrade(&self.state),
            Rc::downgrade(&self.callbacks),
            Rc::downgrade(&self.pacing),
        );
        let _ = self.pacing.loop_handle.insert_source(
            Timer::from_duration(FIRST_FRAME_WAIT),
            move |_, _, _| {
                if let (Some(state), Some(callbacks), Some(pacing)) =
                    (state.upgrade(), callbacks.upgrade(), pacing.upgrade())
                {
                    WaylandWindowStatePtr {
                        state,
                        callbacks,
                        pacing,
                    }
                    .release_first_frame();
                }
                TimeoutAction::Drop
            },
        );
    }

    /// Draws the first frame, if it's held.
    pub(super) fn release_first_frame(&self) {
        if self.pacing.first_frame_held.take() {
            self.run_frame(false, false);
        }
    }

    /// The waker the core calls when the window needs drawing.
    fn redraw_waker(&self) -> Rc<dyn Fn()> {
        let (state, callbacks, pacing) = (
            Rc::downgrade(&self.state),
            Rc::downgrade(&self.callbacks),
            Rc::downgrade(&self.pacing),
        );
        Rc::new(move || {
            if let (Some(state), Some(callbacks), Some(pacing)) =
                (state.upgrade(), callbacks.upgrade(), pacing.upgrade())
            {
                WaylandWindowStatePtr {
                    state,
                    callbacks,
                    pacing,
                }
                .wake();
            }
        })
    }

    pub fn handle_xdg_surface_event(&self, event: xdg_surface::Event) {
        if let xdg_surface::Event::Configure { serial } = event {
            {
                let mut state = self.state.borrow_mut();
                if let Some(window_controls) = state.in_progress_window_controls.take() {
                    state.window_controls = window_controls;

                    drop(state);
                    let mut callbacks = self.callbacks.borrow_mut();
                    if let Some(appearance_changed) = callbacks.appearance_changed.as_mut() {
                        appearance_changed();
                    }
                }
            }
            {
                let mut state = self.state.borrow_mut();

                if let Some(mut configure) = state.in_progress_configure.take() {
                    let got_unmaximized = state.maximized && !configure.maximized;
                    let filled = state.fullscreen != configure.fullscreen;
                    state.fullscreen = configure.fullscreen;
                    state.maximized = configure.maximized;
                    state.tiling = configure.tiling;
                    // Limit interactive resizes to once per vblank
                    if configure.resizing && state.resize_throttle {
                        return;
                    } else if configure.resizing {
                        state.resize_throttle = true;
                    }
                    let floats =
                        !configure.fullscreen && !configure.maximized && !configure.tiling.is_tiled();
                    // Floating again, it has room for its shadow again. The app
                    // says so only as it next draws, and by then its size would
                    // have been worked out without that: it would shrink.
                    let returns = floats && state.floating_inset.is_some_and(|inset| {
                        state.client_inset.replace(inset) != Some(inset)
                    });
                    if !configure.fullscreen && !configure.maximized {
                        configure.size = if got_unmaximized {
                            Some(state.window_bounds.size)
                        } else {
                            compute_outer_size(state.inset(), configure.size, state.tiling)
                        };
                        if let Some(size) = configure.size {
                            state.window_bounds = Bounds {
                                origin: Point::default(),
                                size,
                            };
                        }
                    }
                    drop(state);
                    if let Some(size) = configure.size {
                        self.resize(size);
                    }
                    if returns || filled {
                        update_window(self.state.borrow_mut());
                    }
                }
            }
            let mut state = self.state.borrow_mut();
            state.xdg_surface.ack_configure(serial);

            let window_geometry = inset_by_tiling(
                state.bounds.map_origin(|_| px(0.0)),
                state.inset(),
                state.tiling,
            )
            .map(|v| v.as_f32() as i32)
            .map_size(|v| if v <= 0 { 1 } else { v });

            state.xdg_surface.set_window_geometry(
                window_geometry.origin.x,
                window_geometry.origin.y,
                window_geometry.size.width,
                window_geometry.size.height,
            );

            let request_frame_callback = !state.acknowledged_first_configure;
            if request_frame_callback {
                state.acknowledged_first_configure = true;
                skaera_core::mark_startup("the compositor has answered");
                let deciding = state
                    .colour
                    .as_ref()
                    .is_some_and(|colour| colour.deciding());
                drop(state);
                // Before the first buffer, as GTK does, so the shell maps the
                // window already activated instead of activating it afterwards.
                self.complete_startup();
                if deciding {
                    self.hold_first_frame();
                } else {
                    self.run_frame(false, false);
                }
            } else {
                // The acknowledgement takes effect on a commit: the next
                // frame makes one even if it draws nothing.
                drop(state);
                self.pacing.pacer.borrow_mut().want_commit();
                self.wake();
            }
        }
    }

    /// Activates the first toplevel with the launcher's token, which ends
    /// the launch's startup notification (the shell's busy cursor).
    fn complete_startup(&self) {
        let state = self.state.borrow();
        if state.toplevel.is_none() {
            return;
        }
        if let Some(activation) = &state.globals.activation
            && let Some(token) = crate::take_startup_token("XDG_ACTIVATION_TOKEN")
        {
            activation.activate(token, &state.surface);
        }
    }

    pub fn handle_toplevel_decoration_event(&self, event: zxdg_toplevel_decoration_v1::Event) {
        if let zxdg_toplevel_decoration_v1::Event::Configure { mode } = event {
            match mode {
                WEnum::Value(zxdg_toplevel_decoration_v1::Mode::ServerSide) => {
                    self.state.borrow_mut().decorations = WindowDecorations::Server;
                    if let Some(appearance_changed) =
                        self.callbacks.borrow_mut().appearance_changed.as_mut()
                    {
                        appearance_changed();
                    }
                }
                WEnum::Value(zxdg_toplevel_decoration_v1::Mode::ClientSide) => {
                    self.state.borrow_mut().decorations = WindowDecorations::Client;
                    // Update background to be transparent
                    if let Some(appearance_changed) =
                        self.callbacks.borrow_mut().appearance_changed.as_mut()
                    {
                        appearance_changed();
                    }
                }
                WEnum::Value(_) => {
                    log::warn!("Unknown decoration mode");
                }
                WEnum::Unknown(v) => {
                    log::warn!("Unknown decoration mode: {}", v);
                }
            }
        }
    }

    pub fn handle_fractional_scale_event(&self, event: wp_fractional_scale_v1::Event) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            self.rescale(scale as f32 / 120.0);
        }
    }

    pub fn handle_popup_event(&self, event: xdg_popup::Event) -> bool {
        match event {
            xdg_popup::Event::Configure { width, height, .. } => {
                self.state.borrow_mut().in_progress_configure = Some(InProgressConfigure {
                    size: Some(size(px(width.max(1) as f32), px(height.max(1) as f32))),
                    fullscreen: false,
                    maximized: false,
                    resizing: false,
                    tiling: Tiling::default(),
                });
                false
            }
            xdg_popup::Event::PopupDone => true,
            _ => false,
        }
    }

    pub fn handle_toplevel_event(&self, event: xdg_toplevel::Event) -> bool {
        match event {
            xdg_toplevel::Event::Configure {
                width,
                height,
                states,
            } => {
                let size = if width == 0 || height == 0 {
                    None
                } else {
                    Some(size(px(width as f32), px(height as f32)))
                };

                let states = extract_states::<xdg_toplevel::State>(&states);

                let mut tiling = Tiling::default();
                let mut suspended = false;
                let mut fullscreen = false;
                let mut maximized = false;
                let mut resizing = false;

                for state in states {
                    match state {
                        xdg_toplevel::State::Maximized => {
                            maximized = true;
                        }
                        xdg_toplevel::State::Fullscreen => {
                            fullscreen = true;
                        }
                        xdg_toplevel::State::Resizing => resizing = true,
                        xdg_toplevel::State::Suspended => suspended = true,
                        xdg_toplevel::State::TiledTop => {
                            tiling.top = true;
                        }
                        xdg_toplevel::State::TiledLeft => {
                            tiling.left = true;
                        }
                        xdg_toplevel::State::TiledRight => {
                            tiling.right = true;
                        }
                        xdg_toplevel::State::TiledBottom => {
                            tiling.bottom = true;
                        }
                        _ => {
                            // noop
                        }
                    }
                }

                if fullscreen || maximized {
                    tiling = Tiling::tiled();
                }
                self.set_suspended(suspended);

                let mut state = self.state.borrow_mut();
                state.in_progress_configure = Some(InProgressConfigure {
                    size,
                    fullscreen,
                    maximized,
                    resizing,
                    tiling,
                });

                false
            }
            xdg_toplevel::Event::Close => {
                let mut cb = self.callbacks.borrow_mut();
                if let Some(mut should_close) = cb.should_close.take() {
                    let result = (should_close)();
                    cb.should_close = Some(should_close);
                    if result {
                        drop(cb);
                        self.close();
                    }
                    result
                } else {
                    true
                }
            }
            xdg_toplevel::Event::WmCapabilities { capabilities } => {
                let mut window_controls = WindowControls::default();

                let states = extract_states::<xdg_toplevel::WmCapabilities>(&capabilities);

                for state in states {
                    match state {
                        xdg_toplevel::WmCapabilities::Maximize => {
                            window_controls.maximize = true;
                        }
                        xdg_toplevel::WmCapabilities::Minimize => {
                            window_controls.minimize = true;
                        }
                        xdg_toplevel::WmCapabilities::Fullscreen => {
                            window_controls.fullscreen = true;
                        }
                        xdg_toplevel::WmCapabilities::WindowMenu => {
                            window_controls.window_menu = true;
                        }
                        _ => {}
                    }
                }

                let mut state = self.state.borrow_mut();
                state.in_progress_window_controls = Some(window_controls);
                false
            }
            _ => false,
        }
    }

    #[allow(clippy::mutable_key_type)]
    pub fn handle_surface_event(
        &self,
        event: wl_surface::Event,
        outputs: HashMap<ObjectId, Output>,
    ) {
        let mut state = self.state.borrow_mut();

        match event {
            wl_surface::Event::Enter { output } => {
                let id = output.id();

                let Some(output) = outputs.get(&id) else {
                    return;
                };

                state.outputs.insert(id, output.clone());
                drop(state);
                self.outputs_changed();
            }
            wl_surface::Event::Leave { output } => {
                state.outputs.remove(&output.id());
                drop(state);
                self.outputs_changed();
            }
            wl_surface::Event::PreferredBufferScale { factor } => {
                // We use `WpFractionalScale` instead to set the scale if it's available
                if state.globals.fractional_scale_manager.is_none() {
                    state.surface.set_buffer_scale(factor);
                    drop(state);
                    self.rescale(factor as f32);
                }
            }
            _ => {}
        }
    }

    /// An output changed (a new scale, mode or position), or went
    /// (`None`: unplugged); a window on it works out its scale and display
    /// again.
    pub fn output_changed(&self, id: &ObjectId, output: Option<&Output>) {
        {
            let mut state = self.state.borrow_mut();
            if !state.outputs.contains_key(id) {
                return;
            }
            match output {
                Some(output) => state.outputs.insert(id.clone(), output.clone()),
                None => state.outputs.remove(id),
            };
        }
        self.outputs_changed();
        if let Some(moved) = self.callbacks.borrow_mut().moved.as_mut() {
            moved();
        }
    }

    /// The outputs the window is on changed: its display is worked out
    /// again, and its scale, where the compositor gives none itself.
    fn outputs_changed(&self) {
        let mut state = self.state.borrow_mut();
        let scale = state.primary_output_scale();
        // We use `PreferredBufferScale` instead to set the scale if it's available
        if state.surface.version() < wl_surface::EVT_PREFERRED_BUFFER_SCALE_SINCE {
            state.surface.set_buffer_scale(scale);
            drop(state);
            self.rescale(scale as f32);
        }
    }

    pub fn handle_ime(&self, ime: ImeInput) {
        let mut state = self.state.borrow_mut();
        if let Some(mut input_handler) = state.input_handler.take() {
            drop(state);
            match ime {
                ImeInput::InsertText(text) => {
                    input_handler.replace_text_in_range(None, &text);
                }
                ImeInput::SetMarkedText(text) => {
                    input_handler.replace_and_mark_text_in_range(None, &text, None);
                }
                ImeInput::UnmarkText => {
                    input_handler.unmark_text();
                }
                ImeInput::DeleteText => {
                    if let Some(marked) = input_handler.marked_text_range() {
                        input_handler.replace_text_in_range(Some(marked), "");
                    }
                }
            }
            self.state.borrow_mut().input_handler = Some(input_handler);
        }
    }

    pub fn get_ime_area(&self) -> Option<Bounds<Pixels>> {
        let mut state = self.state.borrow_mut();
        let mut bounds: Option<Bounds<Pixels>> = None;
        if let Some(mut input_handler) = state.input_handler.take() {
            drop(state);
            if let Some(selection) = input_handler.marked_text_range() {
                bounds = input_handler.bounds_for_range(selection.start..selection.start);
            }
            self.state.borrow_mut().input_handler = Some(input_handler);
        }
        bounds
    }

    pub fn set_size_and_scale(&self, size: Option<Size<Pixels>>, scale: Option<f32>) {
        let (size, scale) = {
            let mut state = self.state.borrow_mut();
            if size.is_none_or(|size| size == state.bounds.size)
                && scale.is_none_or(|scale| scale == state.scale)
            {
                return;
            }
            if let Some(size) = size {
                state.bounds.size = size;
            }
            if let Some(scale) = scale {
                state.scale = scale;
            }
            let device_bounds = state.bounds.to_device_pixels(state.scale);
            state.renderer.update_drawable_size(device_bounds.size);
            (state.bounds.size, state.scale)
        };

        if let Some(ref mut fun) = self.callbacks.borrow_mut().resize {
            fun(size, scale);
        }

        {
            let state = self.state.borrow();
            if let Some(viewport) = &state.viewport {
                viewport.set_destination(size.width.as_f32() as i32, size.height.as_f32() as i32);
            }
        }
        // The input region follows the window's new size.
        update_window(self.state.borrow_mut());
    }

    pub fn resize(&self, size: Size<Pixels>) {
        self.set_size_and_scale(Some(size), None);
    }

    pub fn rescale(&self, scale: f32) {
        self.set_size_and_scale(None, Some(scale));
    }

    /// Whether this window is a popup: a menu or popover over its parent.
    pub fn is_popup(&self) -> bool {
        self.state.borrow().popup.is_some()
    }

    /// Whether it's a popup that a press elsewhere closes only if Skaera does it.
    pub fn is_ungrabbed_popup(&self) -> bool {
        self.state.borrow().ungrabbed
    }

    pub fn close(&self) {
        let mut callbacks = self.callbacks.borrow_mut();
        if let Some(fun) = callbacks.close.take() {
            fun()
        }
    }

    /// Whether `at` is on the window that's seen, not in the room round it
    /// for its shadow and its resize edge.
    pub fn shows_at(&self, at: Point<Pixels>) -> bool {
        let state = self.state.borrow();
        let (inset, whole) = (state.inset(), state.bounds.size);
        let along = |at: Pixels, whole: Pixels| at >= inset && at < whole - inset;
        along(at.x, whole.width) && along(at.y, whole.height)
    }

    /// Gives `input` to the window: whether something in it prevented what
    /// would come of it by default.
    /// Gives the app `input`. Whether its default was prevented.
    pub fn handle_input(&self, input: PlatformInput) -> bool {
        self.give_input(input).default_prevented
    }

    /// Gives the app `input`, and says what came of it.
    pub fn give_input(&self, input: PlatformInput) -> DispatchEventResult {
        let mut result = DispatchEventResult {
            propagate: true,
            default_prevented: false,
        };
        if let Some(ref mut fun) = self.callbacks.borrow_mut().input {
            result = fun(input.clone());
            if !result.propagate {
                return result;
            }
        }
        if let PlatformInput::KeyDown(event) = input
            && event.keystroke.modifiers.is_subset_of(&Modifiers::shift())
            && let Some(key_char) = &event.keystroke.key_char
        {
            let mut state = self.state.borrow_mut();
            if let Some(mut input_handler) = state.input_handler.take() {
                drop(state);
                input_handler.replace_text_in_range(None, key_char);
                self.state.borrow_mut().input_handler = Some(input_handler);
            }
        }
        result
    }

    pub fn set_focused(&self, focus: bool) {
        self.state.borrow_mut().active = focus;
        if let Some(ref mut fun) = self.callbacks.borrow_mut().active_status_change {
            fun(focus);
        }
        if let Some(adapter) = self.state.borrow_mut().accesskit_adapter.as_mut() {
            adapter.update_window_focus_state(focus);
        }
    }

    pub fn set_hovered(&self, focus: bool) {
        if let Some(ref mut fun) = self.callbacks.borrow_mut().hover_status_change {
            fun(focus);
        }
    }

    pub fn pointer_lock(&self, event: skaera_core::PointerLockEvent) {
        if let Some(ref mut fun) = self.callbacks.borrow_mut().pointer_lock {
            fun(event);
        }
    }

    pub fn set_appearance(&mut self, appearance: WindowAppearance) {
        self.state.borrow_mut().appearance = appearance;

        let mut callbacks = self.callbacks.borrow_mut();
        if let Some(ref mut fun) = callbacks.appearance_changed {
            (fun)()
        }
    }

    pub fn primary_output_scale(&self) -> i32 {
        self.state.borrow_mut().primary_output_scale()
    }
}

fn extract_states<'a, S: TryFrom<u32> + 'a>(states: &'a [u8]) -> impl Iterator<Item = S> + 'a
where
    <S as TryFrom<u32>>::Error: 'a,
{
    states
        .chunks_exact(4)
        .flat_map(TryInto::<[u8; 4]>::try_into)
        .map(u32::from_ne_bytes)
        .flat_map(S::try_from)
}


// With the Wayland protocol spoken in Rust there are no libwayland
// pointers to give; nothing in Jellyfiche asks for them.
impl raw_window_handle::HasWindowHandle for WaylandWindow {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        Err(raw_window_handle::HandleError::Unavailable)
    }
}

impl raw_window_handle::HasDisplayHandle for WaylandWindow {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Err(raw_window_handle::HandleError::Unavailable)
    }
}

/// Sends what's been asked of the compositor so far. Should the socket be
/// full, it's sent with the rest.
fn send_now(surface: &wl_surface::WlSurface) {
    if let Some(backend) = surface.backend().upgrade() {
        backend.flush().ok();
    }
}

impl PlatformWindow for WaylandWindow {
    fn allows_backdrop(&self) -> bool {
        true
    }

    fn hide(&self) {
        let state = self.borrow();
        state.surface.attach(None, 0, 0);
        state.surface.commit();
        // The loop sends what's asked for as it goes round, and it may not
        // again.
        send_now(&state.surface);
    }

    fn bounds(&self) -> Bounds<Pixels> {
        self.borrow().bounds
    }

    fn is_maximized(&self) -> bool {
        self.borrow().maximized
    }

    fn window_bounds(&self) -> WindowBounds {
        let state = self.borrow();
        if state.fullscreen {
            WindowBounds::Fullscreen(state.window_bounds)
        } else if state.maximized {
            WindowBounds::Maximized(state.window_bounds)
        } else {
            drop(state);
            WindowBounds::Windowed(self.bounds())
        }
    }

    fn inner_window_bounds(&self) -> WindowBounds {
        let state = self.borrow();
        if state.fullscreen {
            WindowBounds::Fullscreen(state.window_bounds)
        } else if state.maximized {
            WindowBounds::Maximized(state.window_bounds)
        } else {
            let inset = state.inset();
            drop(state);
            WindowBounds::Windowed(self.bounds().inset(inset))
        }
    }

    fn content_size(&self) -> Size<Pixels> {
        self.borrow().bounds.size
    }

    fn resize(&mut self, size: Size<Pixels>) {
        let state = self.borrow();
        let state_ptr = self.0.clone();
        let dp_size = size.to_device_pixels(self.scale_factor());

        // A popup can't size itself: it asks to be placed again at the new
        // size (`xdg_popup.reposition`, xdg-shell 3, which every GNOME
        // since 40 has), so the compositor keeps it on screen. Older
        // compositors keep the popup at its first size.
        if let (Some(popup), Some(placement)) = (&state.popup, &state.popup_placement)
            && popup.version() >= 3
        {
            let positioner = placement.positioner(&state.globals, size);
            popup.reposition(&positioner, 0);
            positioner.destroy();
        }

        state.xdg_surface.set_window_geometry(
            state.bounds.origin.x.as_f32() as i32,
            state.bounds.origin.y.as_f32() as i32,
            dp_size.width.0,
            dp_size.height.0,
        );

        state
            .globals
            .executor
            .spawn(async move { state_ptr.resize(size) })
            .detach();
    }

    fn scale_factor(&self) -> f32 {
        self.borrow().scale
    }

    fn appearance(&self) -> WindowAppearance {
        self.borrow().appearance
    }

    fn display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        let state = self.borrow();
        state.display.as_ref().map(|(id, display)| {
            Rc::new(WaylandDisplay {
                id: id.clone(),
                bounds: display.bounds.to_pixels(state.scale),
                refresh_rate: display.refresh_rate(),
            }) as Rc<dyn PlatformDisplay>
        })
    }

    fn mouse_position(&self) -> Point<Pixels> {
        self.borrow()
            .client
            .get_client()
            .borrow()
            .mouse_location
            .unwrap_or_default()
    }

    fn modifiers(&self) -> Modifiers {
        self.borrow().client.get_client().borrow().modifiers
    }

    fn capslock(&self) -> Capslock {
        self.borrow().client.get_client().borrow().capslock
    }

    fn set_input_handler(&mut self, input_handler: PlatformInputHandler) {
        self.borrow_mut().input_handler = Some(input_handler);
    }

    fn take_input_handler(&mut self) -> Option<PlatformInputHandler> {
        self.borrow_mut().input_handler.take()
    }

    fn activate(&self) {
        // Try to request an activation token. Even though the activation is likely going to be rejected,
        // KWin and Mutter can use the app_id to visually indicate we're requesting attention.
        let state = self.borrow();
        if let (Some(activation), Some(app_id)) = (&state.globals.activation, state.app_id.clone())
        {
            state.client.set_pending_activation(state.surface.id());
            let token = activation.get_activation_token(&state.globals.qh, ());
            // The serial isn't exactly important here, since the activation is probably going to be rejected anyway.
            let serial = state.client.get_serial(SerialKind::MousePress);
            token.set_app_id(app_id);
            token.set_serial(serial, &state.globals.seat);
            token.set_surface(&state.surface);
            token.commit();
        }
    }

    fn activate_with_token(&self, token: String) {
        let state = self.borrow();
        match &state.globals.activation {
            Some(activation) => activation.activate(token, &state.surface),
            None => {
                drop(state);
                self.activate();
            }
        }
    }

    fn is_active(&self) -> bool {
        self.borrow().active
    }

    fn is_hovered(&self) -> bool {
        self.borrow().hovered
    }

    fn set_title(&mut self, title: &str) {
        if let Some(toplevel) = &self.borrow().toplevel {
            toplevel.set_title(title.to_string());
        }
    }

    fn map_window(&mut self) -> anyhow::Result<()> {
        let state = self.borrow();
        state.surface.commit();
        // The compositor works out the window's size while its first frame is
        // laid out, not after.
        send_now(&state.surface);
        Ok(())
    }

    fn set_app_id(&mut self, app_id: &str) {
        let mut state = self.borrow_mut();
        if let Some(toplevel) = &state.toplevel {
            toplevel.set_app_id(app_id.to_owned());
        }
        state.app_id = Some(app_id.to_owned());
    }

    fn set_background_appearance(&self, background_appearance: WindowBackgroundAppearance) {
        let mut state = self.borrow_mut();
        state.background_appearance = background_appearance;
        update_window(state);
    }

    fn set_background_corner_radius(&self, radius: Pixels) {
        let mut state = self.borrow_mut();
        state.background_radius = Some(radius.as_f32().max(0.0));
        update_window(state);
    }

    fn set_blur_shapes(
        &self,
        background: Option<skaera_core::Corners<Pixels>>,
        panels: Vec<skaera_core::platform::BlurShape>,
    ) {
        let mut state = self.borrow_mut();
        state.background_corners = background;
        state.blur_panels = panels;
        update_window(state);
    }

    fn minimize(&self) {
        if let Some(toplevel) = &self.borrow().toplevel {
            toplevel.set_minimized();
        }
    }

    fn zoom(&self) {
        let state = self.borrow();
        let Some(toplevel) = &state.toplevel else {
            return;
        };
        if !state.maximized {
            toplevel.set_maximized();
        } else {
            toplevel.unset_maximized();
        }
    }

    fn toggle_fullscreen(&self) {
        let state = self.borrow_mut();
        let Some(toplevel) = &state.toplevel else {
            return;
        };
        if !state.fullscreen {
            toplevel.set_fullscreen(None);
        } else {
            toplevel.unset_fullscreen();
        }
    }

    fn is_fullscreen(&self) -> bool {
        self.borrow().fullscreen
    }

    fn on_request_frame(&self, callback: Box<dyn FnMut(RequestFrameOptions)>) {
        self.0.callbacks.borrow_mut().request_frame = Some(callback);
    }

    fn on_input(
        &self,
        callback: Box<dyn FnMut(PlatformInput) -> skaera_core::DispatchEventResult>,
    ) {
        self.0.callbacks.borrow_mut().input = Some(callback);
    }

    fn on_active_status_change(&self, callback: Box<dyn FnMut(bool)>) {
        self.0.callbacks.borrow_mut().active_status_change = Some(callback);
    }

    fn on_hover_status_change(&self, callback: Box<dyn FnMut(bool)>) {
        self.0.callbacks.borrow_mut().hover_status_change = Some(callback);
    }

    fn on_pointer_lock(&self, callback: Box<dyn FnMut(skaera_core::PointerLockEvent)>) {
        self.0.callbacks.borrow_mut().pointer_lock = Some(callback);
    }

    fn lock_pointer(&self) -> bool {
        let state = self.borrow();
        let (client, surface) = (state.client.clone(), state.surface.clone());
        drop(state);
        client.lock_pointer(&self.0, &surface)
    }

    fn unlock_pointer(&self, to: Option<Point<Pixels>>) {
        let state = self.borrow();
        let (client, surface) = (state.client.clone(), state.surface.id());
        drop(state);
        client.unlock_pointer(&surface, to);
    }

    fn keep_screen_on(&self, on: bool) -> bool {
        let mut state = self.borrow_mut();
        if !on {
            if let Some(inhibitor) = state.idle_inhibitor.take() {
                inhibitor.destroy();
            }
            return true;
        }
        if state.idle_inhibitor.is_none() {
            state.idle_inhibitor = state.globals.idle_inhibit_manager.as_ref().map(|manager| {
                manager.create_inhibitor(&state.surface, &state.globals.qh, ())
            });
        }
        state.idle_inhibitor.is_some()
    }

    fn on_resize(&self, callback: Box<dyn FnMut(Size<Pixels>, f32)>) {
        self.0.callbacks.borrow_mut().resize = Some(callback);
    }

    fn on_moved(&self, callback: Box<dyn FnMut()>) {
        self.0.callbacks.borrow_mut().moved = Some(callback);
    }

    fn on_should_close(&self, callback: Box<dyn FnMut() -> bool>) {
        self.0.callbacks.borrow_mut().should_close = Some(callback);
    }

    fn on_close(&self, callback: Box<dyn FnOnce()>) {
        self.0.callbacks.borrow_mut().close = Some(callback);
    }

    fn on_hit_test_window_control(&self, _callback: Box<dyn FnMut() -> Option<WindowControlArea>>) {
    }

    fn on_appearance_changed(&self, callback: Box<dyn FnMut()>) {
        self.0.callbacks.borrow_mut().appearance_changed = Some(callback);
    }

    fn display_colour(&self) -> skaera_core::DisplayColour {
        self.borrow()
            .colour
            .as_ref()
            .map_or(skaera_core::DisplayColour::SDR, |colour| colour.applied())
    }

    fn on_display_colour_changed(&self, callback: Box<dyn FnMut()>) {
        self.0.callbacks.borrow_mut().display_colour_changed = Some(callback);
    }

    fn draw(&self, scene: &Scene) {
        let mut state = self.borrow_mut();
        // An HDR picture coming into view, or the last going, moves the
        // window to HDR or back, after this frame: the app hears of it
        // (`display_colour_changed`) outside its drawing.
        let pictures = scene.shows_hdr_pictures();
        if state
            .colour
            .as_mut()
            .is_some_and(|colour| colour.set_hdr_pictures(pictures))
        {
            let window = self.0.clone();
            state
                .globals
                .executor
                .spawn(async move { window.reconsider_colour() })
                .detach();
        }
        let size = state.renderer.frames().size();
        let globals = state.globals.clone();
        if state.fullscreen
            && !pictures
            && state.renderer.frames().sharing() == skaera_render::Sharing::DmaBuf
            && state.renderer.frames().format() == skaera_render::FrameFormat::Bgra8
            && state.colour.as_ref().is_none_or(|colour| {
                !colour.deciding() && colour.applied() == skaera_core::DisplayColour::SDR
            })
            && let Some(buffer) = state.direct.buffer(scene, size, &globals)
        {
            if !state.direct.active {
                // No subsequent renderer submission will wait for its last
                // read of a producer buffer while we present directly.
                state.renderer.wait_for_gpu();
                state.direct.active = true;
            }
            state.attach_buffer(&buffer, Damage::Rects(&[]));
            self.0.pacing.pacer.borrow_mut().stream_frame();
            self.0.pacing.presented.set(true);
            return;
        }
        state.renderer.draw(scene);
        if state.renderer.device_lost() {
            log::error!("the GPU was lost, shutting down");
            eprintln!("error: the GPU was lost, saving and closing the app");
            return;
        }
        // Only what changed since the last frame is recomposed.
        let damage = state.renderer.take_damage();
        // The damage tracker last saw a different image before direct mode.
        let damage = if std::mem::take(&mut state.direct.active) {
            &[][..]
        } else {
            &damage[..]
        };
        state.attach_drawn(Damage::Rects(damage));
        if scene.surfaces().iter().any(|surface| {
            matches!(surface.source, skaera_core::platform::SurfaceSource::DmaBuf(_))
        }) {
            self.0.pacing.pacer.borrow_mut().stream_frame();
        }
        self.0.pacing.presented.set(true);
    }

    fn graphics_failed(&self) -> bool {
        self.borrow().renderer.device_lost()
    }

    fn completed_frame(&self, wants_another: bool) {
        // An idle frame commits nothing, and asks for no callback: no empty
        // commits. (Mutter 51 repaints a surface with an image description
        // on every commit, even an empty one, and answers its frame
        // callback at once, so empty commits kept an idle HDR window
        // drawing at the display's refresh rate.)
        self.0.finish_frame(wants_another);
    }

    fn redraw_waker(&self) -> Option<Rc<dyn Fn()>> {
        Some(self.0.redraw_waker())
    }

    fn set_drop_accepted(&self, accepted: bool) {
        let client = self.borrow().client.clone();
        client.set_drop_accepted(accepted);
    }

    fn set_drag_icon_visible(&self, visible: bool) {
        let client = self.borrow().client.clone();
        client.set_drag_icon_visible(visible);
    }

    fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
        let state = self.borrow();
        state.renderer.sprite_atlas().clone()
    }

    fn show_window_menu(&self, position: Point<Pixels>) {
        let state = self.borrow();
        let Some(toplevel) = &state.toplevel else {
            return;
        };
        let serial = state.client.get_serial(SerialKind::MousePress);
        toplevel.show_window_menu(
            &state.globals.seat,
            serial,
            position.x.as_f32() as i32,
            position.y.as_f32() as i32,
        );
    }

    fn start_file_drag(
        &self,
        paths: &[std::path::PathBuf],
        image: Option<Arc<skaera_core::RenderImage>>,
        finished: Box<dyn FnOnce(bool)>,
    ) -> bool {
        let state = self.borrow();
        state.client.start_file_drag(paths, image, finished)
    }
    fn start_window_drag(&self, heard: Box<dyn Fn(skaera_core::WindowDrag)>) -> bool {
        let client = self.borrow().client.clone();
        client.start_window_drag(heard)
    }
    fn native_file_drag_active(&self) -> bool {
        self.borrow().client.native_file_drag_active()
    }

    fn start_window_move(&self) {
        let state = self.borrow();
        let Some(toplevel) = &state.toplevel else {
            return;
        };
        let serial = state.client.get_serial(SerialKind::MousePress);
        toplevel._move(&state.globals.seat, serial);
    }

    fn start_window_resize(&self, edge: skaera_core::ResizeEdge) {
        let state = self.borrow();
        let Some(toplevel) = &state.toplevel else {
            return;
        };
        toplevel.resize(
            &state.globals.seat,
            state.client.get_serial(SerialKind::MousePress),
            xdg_resize_edge(edge),
        )
    }

    fn window_decorations(&self) -> Decorations {
        let state = self.borrow();
        match state.decorations {
            WindowDecorations::Server => Decorations::Server,
            WindowDecorations::Client => Decorations::Client {
                tiling: state.tiling,
            },
        }
    }

    fn request_decorations(&self, decorations: WindowDecorations) {
        let mut state = self.borrow_mut();
        state.decorations = decorations;
        if let Some(decoration) = state.decoration.as_ref() {
            decoration.set_mode(decoration_mode(decorations));
            update_window(state);
        }
    }

    fn window_controls(&self) -> WindowControls {
        self.borrow().window_controls
    }

    fn set_client_inset(&self, inset: Pixels) {
        let mut state = self.borrow_mut();
        if inset > px(0.) {
            state.floating_inset = Some(inset);
        }
        if Some(inset) != state.client_inset {
            state.client_inset = Some(inset);
            update_window(state);
        }
    }

    fn update_ime_position(&self, bounds: Bounds<Pixels>) {
        let state = self.borrow();
        state.client.update_ime_position(bounds);
    }

    fn gpu_specs(&self) -> Option<GpuSpecs> {
        self.borrow().renderer.gpu_specs().into()
    }

    fn a11y_init(&self, callbacks: skaera_core::A11yCallbacks) {
        let activation_handler = TrivialActivationHandler {
            callback: callbacks.activation,
        };
        let action_handler = TrivialActionHandler(callbacks.action);
        let deactivation_handler = TrivialDeactivationHandler {
            callback: callbacks.deactivation,
        };

        let adapter =
            accesskit_unix::Adapter::new(activation_handler, action_handler, deactivation_handler);

        self.borrow_mut().accesskit_adapter = Some(adapter);
    }

    fn a11y_tree_update(&self, update: skaera_core::A11yUpdate) {
        let mut state = self.borrow_mut();
        if let Some(adapter) = state.accesskit_adapter.as_mut() {
            // Taken here, where the adapter applies it: a screen reader
            // started since it was built gets the root again, not changes
            // to a tree it no longer has.
            adapter.update_if_active(|| update.into_tree_update());
        }
    }
}

/// Whether nothing shows through the window. Full screen nothing may, whatever
/// it's drawn on (`xdg_toplevel.set_fullscreen`), and once the compositor
/// knows it needn't blend a game or a video over anything.
fn is_solid(
    fullscreen: bool,
    background: WindowBackgroundAppearance,
    decorations: WindowDecorations,
) -> bool {
    fullscreen
        || background == WindowBackgroundAppearance::Opaque
            && decorations == WindowDecorations::Server
}

fn update_window(mut state: RefMut<WaylandWindowState>) {
    let opaque = !state.is_transparent();

    state.renderer.update_transparency(!opaque);
    let opaque_area = state.window_bounds.map(|v| v.as_f32() as i32);
    let window_area = opaque_area;
    let opaque_area = opaque_area.inset(state.inset().as_f32() as i32);
    let solid = if state.fullscreen { window_area } else { opaque_area };

    let region = state
        .globals
        .compositor
        .create_region(&state.globals.qh, ());
    region.add(
        solid.origin.x,
        solid.origin.y,
        solid.size.width,
        solid.size.height,
    );

    // Note that rounded corners make this rectangle API hard to work with.
    // As this is common when using CSD, let's just disable this API.
    if is_solid(
        state.fullscreen,
        state.background_appearance,
        state.decorations,
    ) {
        // Promise the compositor that this region of the window surface
        // contains no transparent pixels. This allows the compositor to skip
        // updating whatever is behind the surface for better performance.
        state.surface.set_opaque_region(Some(&region));
    } else {
        state.surface.set_opaque_region(None);
    }

    // Where the desktop is blurred behind the window: all of it, its
    // corners as its background's, for a blurred background; and behind
    // each element painted with a backdrop blur, so glass over a
    // see-through window shows the desktop blurred. Nothing for an opaque
    // window, whose pixels hide whatever is behind them.
    let mut blurred = Vec::new();
    if state.background_appearance == WindowBackgroundAppearance::Blurred {
        let corners = match state.background_radius {
            Some(radius) => [radius; 4],
            None => state
                .background_corners
                .as_ref()
                .map_or([0.0; 4], corner_array),
        };
        blurred.extend(rounded_area(opaque_area, corners));
    }
    if !opaque {
        for panel in &state.blur_panels {
            let area = panel.bounds.map(|v| v.as_f32().round() as i32);
            blurred.extend(rounded_area(area, corner_array(&panel.corner_radii)));
        }
    }
    let blur_region = (!blurred.is_empty()).then(|| {
        let region = state
            .globals
            .compositor
            .create_region(&state.globals.qh, ());
        for (x, y, width, height) in &blurred {
            region.add(*x, *y, *width, *height);
        }
        region
    });

    if let Some(ref blur_manager) = state.globals.blur_manager {
        if let Some(region) = &blur_region {
            if state.blur.is_none() {
                let blur = blur_manager.create(&state.surface, &state.globals.qh, ());
                state.blur = Some(blur);
            }
            let blur = state.blur.as_ref().unwrap();
            blur.set_region(Some(region));
            blur.commit();
        } else {
            // It probably doesn't hurt to clear the blur for opaque windows
            blur_manager.unset(&state.surface);
            if let Some(b) = state.blur.take() {
                b.release()
            }
        }
    }

    // The standard background blur, where the compositor has it.
    if let Some(manager) = state.globals.background_effect_manager.clone() {
        if let Some(region) = &blur_region {
            if state.background_effect.is_none() {
                let effect = manager.get_background_effect(&state.surface, &state.globals.qh, ());
                state.background_effect = Some(effect);
            }
            if let Some(effect) = &state.background_effect {
                effect.set_blur_region(Some(region));
            }
        } else if let Some(effect) = state.background_effect.take() {
            effect.destroy();
        }
    }
    if let Some(region) = blur_region {
        region.destroy();
    }

    // Presses reach the window and a band just outside its edge, to
    // resize it; the rest of its shadow lets them through to what's behind.
    let inset = state.inset().as_f32();
    let input = if inset > 0.0 {
        let area = state
            .bounds
            .map_origin(|_| px(0.0))
            .map(|v| v.as_f32() as i32)
            .inset((inset - skaera_core::CLIENT_RESIZE_REACH).max(0.0) as i32);
        let input = state
            .globals
            .compositor
            .create_region(&state.globals.qh, ());
        input.add(area.origin.x, area.origin.y, area.size.width, area.size.height);
        Some(input)
    } else {
        None
    };
    state.surface.set_input_region(input.as_ref());
    if let Some(input) = input {
        input.destroy();
    }

    region.destroy();
}

/// `corners` as `[top left, top right, bottom right, bottom left]`.
fn corner_array(corners: &skaera_core::Corners<Pixels>) -> [f32; 4] {
    [
        corners.top_left.as_f32(),
        corners.top_right.as_f32(),
        corners.bottom_right.as_f32(),
        corners.bottom_left.as_f32(),
    ]
}

/// `area` with its corners rounded (`corners`: top left, top right,
/// bottom right, bottom left), as rectangles a region takes: a row a pixel
/// tall for each line of the corners, and the middle whole.
fn rounded_area(area: Bounds<i32>, corners: [f32; 4]) -> Vec<(i32, i32, i32, i32)> {
    let (x, y) = (area.origin.x, area.origin.y);
    let (width, height) = (area.size.width, area.size.height);
    if width <= 0 || height <= 0 {
        return Vec::new();
    }
    let most = (width.min(height) as f32 / 2.0).max(0.0);
    let [top_left, top_right, bottom_right, bottom_left] =
        corners.map(|radius| radius.clamp(0.0, most));
    // How far in a corner of `radius` is on its `row`th line, at its middle.
    let inset = |radius: f32, row: i32| -> i32 {
        if row as f32 >= radius {
            return 0;
        }
        let up = radius - (row as f32 + 0.5);
        (radius - (radius * radius - up * up).max(0.0).sqrt()).round() as i32
    };
    let top = top_left.max(top_right).ceil() as i32;
    let bottom = bottom_left.max(bottom_right).ceil() as i32;
    let mut rects = Vec::with_capacity((top + bottom) as usize + 1);
    for row in 0..top {
        let (left, right) = (inset(top_left, row), inset(top_right, row));
        if width - left - right > 0 {
            rects.push((x + left, y + row, width - left - right, 1));
        }
    }
    for row in 0..bottom {
        let (left, right) = (inset(bottom_left, row), inset(bottom_right, row));
        if width - left - right > 0 {
            rects.push((x + left, y + height - 1 - row, width - left - right, 1));
        }
    }
    if height > top + bottom {
        rects.push((x, y + top, width, height - top - bottom));
    }
    rects
}

fn decoration_mode(decorations: WindowDecorations) -> zxdg_toplevel_decoration_v1::Mode {
    match decorations {
        WindowDecorations::Client => zxdg_toplevel_decoration_v1::Mode::ClientSide,
        WindowDecorations::Server => zxdg_toplevel_decoration_v1::Mode::ServerSide,
    }
}

struct TrivialActivationHandler {
    callback: Box<dyn Fn() -> Option<accesskit::TreeUpdate> + Send + 'static>,
}

impl accesskit::ActivationHandler for TrivialActivationHandler {
    fn request_initial_tree(&mut self) -> Option<accesskit::TreeUpdate> {
        (self.callback)()
    }
}

struct TrivialActionHandler(Box<dyn Fn(accesskit::ActionRequest) + Send + 'static>);

impl accesskit::ActionHandler for TrivialActionHandler {
    fn do_action(&mut self, request: accesskit::ActionRequest) {
        (self.0)(request);
    }
}

struct TrivialDeactivationHandler {
    callback: Box<dyn Fn() + Send + 'static>,
}

impl accesskit::DeactivationHandler for TrivialDeactivationHandler {
    fn deactivate_accessibility(&mut self) {
        (self.callback)();
    }
}

fn xdg_resize_edge(edge: ResizeEdge) -> xdg_toplevel::ResizeEdge {
    match edge {
        ResizeEdge::Top => xdg_toplevel::ResizeEdge::Top,
        ResizeEdge::TopRight => xdg_toplevel::ResizeEdge::TopRight,
        ResizeEdge::Right => xdg_toplevel::ResizeEdge::Right,
        ResizeEdge::BottomRight => xdg_toplevel::ResizeEdge::BottomRight,
        ResizeEdge::Bottom => xdg_toplevel::ResizeEdge::Bottom,
        ResizeEdge::BottomLeft => xdg_toplevel::ResizeEdge::BottomLeft,
        ResizeEdge::Left => xdg_toplevel::ResizeEdge::Left,
        ResizeEdge::TopLeft => xdg_toplevel::ResizeEdge::TopLeft,
    }
}

/// The configuration event is in terms of the window geometry, which we are constantly
/// updating to account for the client decorations. But that's not the area we want to render
/// to, due to our intrusize CSD. So, here we calculate the 'actual' size, by adding back in the insets
fn compute_outer_size(
    inset: Pixels,
    new_size: Option<Size<Pixels>>,
    tiling: Tiling,
) -> Option<Size<Pixels>> {
    new_size.map(|mut new_size| {
        if !tiling.top {
            new_size.height += inset;
        }
        if !tiling.bottom {
            new_size.height += inset;
        }
        if !tiling.left {
            new_size.width += inset;
        }
        if !tiling.right {
            new_size.width += inset;
        }

        new_size
    })
}

fn inset_by_tiling(mut bounds: Bounds<Pixels>, inset: Pixels, tiling: Tiling) -> Bounds<Pixels> {
    if !tiling.top {
        bounds.origin.y += inset;
        bounds.size.height -= inset;
    }
    if !tiling.bottom {
        bounds.size.height -= inset;
    }
    if !tiling.left {
        bounds.origin.x += inset;
        bounds.size.width -= inset;
    }
    if !tiling.right {
        bounds.size.width -= inset;
    }

    bounds
}

/// Anonymous shared memory of `len` bytes, for shm frames.
fn shm_file(len: usize) -> Option<std::fs::File> {
    let fd = rustix::fs::memfd_create("skaera-frames", rustix::fs::MemfdFlags::CLOEXEC).ok()?;
    let file = std::fs::File::from(fd);
    file.set_len(len as u64).ok()?;
    Some(file)
}

#[cfg(test)]
mod blur_region_tests {
    use super::*;

    fn area(width: i32, height: i32) -> Bounds<i32> {
        Bounds {
            origin: Point { x: 10, y: 20 },
            size: Size { width, height },
        }
    }

    #[test]
    fn only_a_window_that_fills_the_screen_is_solid_with_rounded_corners() {
        let clear = WindowBackgroundAppearance::Transparent;
        assert!(is_solid(true, clear, WindowDecorations::Client));
        assert!(!is_solid(false, clear, WindowDecorations::Client));
        let opaque = WindowBackgroundAppearance::Opaque;
        assert!(!is_solid(false, opaque, WindowDecorations::Client));
        assert!(is_solid(false, opaque, WindowDecorations::Server));
    }

    #[test]
    fn square_corners_are_one_rectangle() {
        assert_eq!(
            rounded_area(area(100, 50), [0.0; 4]),
            vec![(10, 20, 100, 50)]
        );
    }

    #[test]
    fn rounded_corners_cover_the_area_less_the_curves() {
        let rects = rounded_area(area(100, 50), [8.0, 8.0, 0.0, 0.0]);
        // The top line is the narrowest, inset at both ends alike; the
        // bottom is square, so the middle reaches it.
        let (x, y, width, height) = rects[0];
        assert_eq!((y, height), (20, 1));
        assert!(x > 10 && width == 100 - 2 * (x - 10));
        assert_eq!(*rects.last().unwrap(), (10, 28, 100, 42));
        let covered: i32 = rects.iter().map(|(_, _, w, h)| w * h).sum();
        assert!(covered < 100 * 50 && covered > 100 * 50 - 64);
    }

    #[test]
    fn radii_larger_than_the_area_are_capped() {
        let rects = rounded_area(area(20, 10), [100.0; 4]);
        assert!(rects.iter().all(|(_, y, _, h)| *y >= 20 && y + h <= 30));
        assert!(rounded_area(area(0, 10), [4.0; 4]).is_empty());
    }
}

/// `SKAERA_WINDOW_SIZE=<width>x<height>`: the size an app's windows open
/// at, whatever it asks for, to check how its views adapt (a phone's, say)
/// without resizing a window by hand. A size that doesn't read is ignored.
fn window_size_override() -> Option<Size<Pixels>> {
    let value = std::env::var("SKAERA_WINDOW_SIZE").ok()?;
    let (width, height) = value.split_once('x')?;
    let width = width.trim().parse::<f32>().ok()?;
    let height = height.trim().parse::<f32>().ok()?;
    (width > 0. && height > 0.).then(|| size(px(width), px(height)))
}

/// Writes the window's newest frame to `SKAERA_DUMP_FRAMES/<surface>.png`
/// (a developer's switch: frames then come through shared memory), at most
/// twice a second, encoded on a thread of its own so drawing never waits.
/// For checking what's on screen where taking a screenshot needs someone to
/// allow it. SDR frames only (8 bits, sRGB).
fn dump_frame(
    surface: &wayland_client::backend::ObjectId,
    bgra: &[u8],
    width: u32,
    height: u32,
    last: &mut Option<std::time::Instant>,
) {
    let Some(dir) = std::env::var_os("SKAERA_DUMP_FRAMES") else {
        return;
    };
    if last.is_some_and(|at| at.elapsed() < std::time::Duration::from_millis(500)) {
        return;
    }
    *last = Some(std::time::Instant::now());
    let mut rgba = bgra.to_vec();
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let path = std::path::Path::new(&dir).join(format!("{}.png", surface.protocol_id()));
    std::thread::spawn(move || {
        let write = || -> Result<(), Box<dyn std::error::Error>> {
            let partial = path.with_extension("png.part");
            let file = std::io::BufWriter::new(std::fs::File::create(&partial)?);
            let mut encoder = png::Encoder::new(file, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header()?.write_image_data(&rgba)?;
            std::fs::rename(&partial, &path)?;
            Ok(())
        };
        if let Err(error) = write() {
            log::warn!("SKAERA_DUMP_FRAMES: couldn't write {}: {error}", path.display());
        }
    });
}
