use std::{
    cell::{RefCell, RefMut},
    hash::Hash,
    os::fd::{AsRawFd, BorrowedFd},
    path::PathBuf,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

use anyhow::Context as _;
use calloop::{
    EventLoop, LoopHandle,
    timer::{TimeoutAction, Timer},
};
use calloop_wayland_source::WaylandSource;
use skaera_core::collections::HashMap;
use skaera_core::platform::ResultExt;
use wayland_backend::client::ObjectId;
use wayland_backend::protocol::WEnum;
use wayland_client::event_created_child;
use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_callback::{self, WlCallback};
use wayland_client::protocol::wl_data_device_manager::DndAction;
use wayland_client::protocol::wl_data_offer::WlDataOffer;
use wayland_client::protocol::wl_pointer::AxisSource;
use wayland_client::protocol::{
    wl_data_device, wl_data_device_manager, wl_data_offer, wl_data_source, wl_output, wl_region,
};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
    protocol::{
        wl_buffer, wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat, wl_shm,
        wl_shm_pool, wl_surface, wl_touch,
    },
};
use wayland_protocols::ext::background_effect::v1::client::{
    ext_background_effect_manager_v1, ext_background_effect_surface_v1,
};
use wayland_protocols::wp::linux_dmabuf::zv1::client::{
    zwp_linux_buffer_params_v1, zwp_linux_dmabuf_v1,
};
use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1, wp_cursor_shape_manager_v1,
};
use wayland_protocols::wp::idle_inhibit::zv1::client::zwp_idle_inhibit_manager_v1;
use wayland_protocols::wp::pointer_constraints::zv1::client::zwp_pointer_constraints_v1;
use wayland_protocols::wp::relative_pointer::zv1::client::zwp_relative_pointer_manager_v1;
use wayland_protocols::wp::pointer_gestures::zv1::client::{
    zwp_pointer_gesture_pinch_v1, zwp_pointer_gesture_swipe_v1, zwp_pointer_gestures_v1,
};
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1, wp_fractional_scale_v1,
};
use wayland_protocols::wp::primary_selection::zv1::client::zwp_primary_selection_offer_v1::{
    self, ZwpPrimarySelectionOfferV1,
};
use wayland_protocols::wp::primary_selection::zv1::client::{
    zwp_primary_selection_device_manager_v1, zwp_primary_selection_device_v1,
    zwp_primary_selection_source_v1,
};
use wayland_protocols::wp::text_input::zv3::client::zwp_text_input_v3::{
    ContentHint, ContentPurpose,
};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3, zwp_text_input_v3,
};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols::xdg::activation::v1::client::{xdg_activation_token_v1, xdg_activation_v1};
use wayland_protocols::xdg::decoration::zv1::client::{
    zxdg_decoration_manager_v1, zxdg_toplevel_decoration_v1,
};
use wayland_protocols::xdg::foreign::zv2::client::{
    zxdg_exported_v2, zxdg_exporter_v2, zxdg_imported_v2, zxdg_importer_v2,
};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};
use wayland_protocols::xdg::toplevel_drag::v1::client::xdg_toplevel_drag_manager_v1;
use wayland_protocols_plasma::blur::client::{org_kde_kwin_blur, org_kde_kwin_blur_manager};

use super::{
    clipboard::{Clipboard, DataOffer, FILE_LIST_MIME_TYPE, TEXT_MIME_TYPES},
    cursor::Cursor,
    cursor_shape,
    display::WaylandDisplay,
    serial::{SerialKind, SerialTracker},
    touch::{self, Gesture, Touch},
    window_drag,
    window::{ImeInput, WaylandWindow, WaylandWindowStatePtr},
};
use crate::linux::xkb::{self, Keycode};
use crate::linux::{
    LinuxClient, capslock_from_xkb, cursor_icon_names, is_within_click_distance,
    keystroke_from_xkb, modifiers_from_xkb, open_uri_internal, read_fd, reveal_path_internal,
    underlying_dead_key,
    xdg_desktop_portal::{self, Event as XDPEvent, XDPEventSource},
};
use crate::{DOUBLE_CLICK_INTERVAL, LinuxCommon, LinuxKeyboardLayout, SCROLL_LINES};
use skaera_core::SharedString;
use skaera_core::platform::PlatformWindow;
use skaera_core::platform::WindowParams;
use skaera_core::{
    AnyWindowHandle, Bounds, Capslock, CursorStyle, DevicePixels, FileDropEvent,
    ForegroundExecutor, KeyDownEvent, KeyUpEvent, Keystroke, ModifierMasks, Modifiers,
    ModifiersChangedEvent, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent,
    MouseUpEvent, NavigationDirection,
    PinchEvent, Pixels, PlatformDisplay, PlatformInput, PlatformKeyboardLayout, Point, ScrollDelta,
    ScrollWheelEvent, Size, TouchHold, TouchHoldEvent, TouchPhase, point, px, size,
};
use skaera_render::BladeContext;

/// Used to convert evdev scancode to xkb scancode
const MIN_KEYCODE: u32 = 8;

const UNKNOWN_KEYBOARD_LAYOUT_NAME: SharedString = SharedString::new_static("unknown");

#[derive(Clone)]
pub struct Globals {
    pub qh: QueueHandle<WaylandClientStatePtr>,
    pub activation: Option<xdg_activation_v1::XdgActivationV1>,
    pub compositor: wl_compositor::WlCompositor,
    pub cursor_shape_manager: Option<wp_cursor_shape_manager_v1::WpCursorShapeManagerV1>,
    pub data_device_manager: Option<wl_data_device_manager::WlDataDeviceManager>,
    pub primary_selection_manager:
        Option<zwp_primary_selection_device_manager_v1::ZwpPrimarySelectionDeviceManagerV1>,
    pub wm_base: xdg_wm_base::XdgWmBase,
    pub shm: wl_shm::WlShm,
    pub seat: wl_seat::WlSeat,
    pub viewporter: Option<wp_viewporter::WpViewporter>,
    pub fractional_scale_manager:
        Option<wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1>,
    /// Touchpad gestures, to close menus when a workspace swipe starts.
    pub pointer_gestures: Option<zwp_pointer_gestures_v1::ZwpPointerGesturesV1>,
    /// Holding the pointer for a game, and its movement while it's held.
    pub pointer_constraints: Option<zwp_pointer_constraints_v1::ZwpPointerConstraintsV1>,
    pub relative_pointer_manager:
        Option<zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1>,
    /// Keeping the screen on.
    pub idle_inhibit_manager: Option<zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1>,
    pub decoration_manager: Option<zxdg_decoration_manager_v1::ZxdgDecorationManagerV1>,
    /// Windows that go with the pointer during a drag (`window_drag.rs`).
    pub toplevel_drags: Option<xdg_toplevel_drag_manager_v1::XdgToplevelDragManagerV1>,
    pub blur_manager: Option<org_kde_kwin_blur_manager::OrgKdeKwinBlurManager>,
    /// The standard background blur (GNOME 51, Plasma 6.7).
    pub background_effect_manager:
        Option<ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1>,
    pub text_input_manager: Option<zwp_text_input_manager_v3::ZwpTextInputManagerV3>,
    /// For handing frames to the compositor as dma-bufs, and the
    /// tiled layouts it takes them in (sent as it's bound).
    pub dmabuf: Option<zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1>,
    pub dmabuf_layouts: Rc<RefCell<skaera_render::Layouts>>,
    /// The formats `wl_shm` takes (sent as it's bound).
    pub shm_formats: Rc<RefCell<Vec<u32>>>,
    /// Colour management, for HDR (`colour.rs`), and what it offers (sent
    /// as it's bound).
    pub colour_manager: Option<
        wayland_protocols::wp::color_management::v1::client::wp_color_manager_v1::WpColorManagerV1,
    >,
    pub colour_support: Rc<RefCell<super::colour::ColourSupport>>,
    /// For exporting a window's handle to portal dialogs.
    pub exporter: Option<zxdg_exporter_v2::ZxdgExporterV2>,
    /// For making a window a dialog of another app's.
    pub importer: Option<zxdg_importer_v2::ZxdgImporterV2>,
    pub executor: ForegroundExecutor,
}

impl Globals {
    /// Whether `wl_shm` takes 16-bit float frames, with and without alpha.
    pub(crate) fn shm_half_float(&self) -> bool {
        use skaera_render::{ABGR16161616F, XBGR16161616F};
        let formats = self.shm_formats.borrow();
        formats.contains(&ABGR16161616F) && formats.contains(&XBGR16161616F)
    }

    fn new(
        globals: GlobalList,
        executor: ForegroundExecutor,
        qh: QueueHandle<WaylandClientStatePtr>,
        seat: wl_seat::WlSeat,
    ) -> Self {
        Globals {
            activation: globals.bind(&qh, 1..=1, ()).ok(),
            compositor: globals
                .bind(
                    &qh,
                    wl_surface::REQ_SET_BUFFER_SCALE_SINCE
                        ..=wl_surface::EVT_PREFERRED_BUFFER_SCALE_SINCE,
                    (),
                )
                .unwrap(),
            cursor_shape_manager: globals.bind(&qh, 1..=1, ()).ok(),
            data_device_manager: globals
                .bind(
                    &qh,
                    WL_DATA_DEVICE_MANAGER_VERSION..=WL_DATA_DEVICE_MANAGER_VERSION,
                    (),
                )
                .ok(),
            primary_selection_manager: globals.bind(&qh, 1..=1, ()).ok(),
            shm: globals.bind(&qh, 1..=1, ()).unwrap(),
            seat,
            // Version 6 for the `suspended` state, which stops a window
            // the compositor can't show from drawing.
            wm_base: globals.bind(&qh, 2..=6, ()).unwrap(),
            viewporter: globals.bind(&qh, 1..=1, ()).ok(),
            fractional_scale_manager: globals.bind(&qh, 1..=1, ()).ok(),
            pointer_gestures: globals.bind(&qh, 1..=3, ()).ok(),
            pointer_constraints: globals.bind(&qh, 1..=1, ()).ok(),
            relative_pointer_manager: globals.bind(&qh, 1..=1, ()).ok(),
            idle_inhibit_manager: globals.bind(&qh, 1..=1, ()).ok(),
            decoration_manager: globals.bind(&qh, 1..=1, ()).ok(),
            toplevel_drags: globals.bind(&qh, 1..=1, ()).ok(),
            blur_manager: globals.bind(&qh, 1..=1, ()).ok(),
            background_effect_manager: globals.bind(&qh, 1..=1, ()).ok(),
            text_input_manager: globals.bind(&qh, 1..=1, ()).ok(),
            // Version 3, which lists the layouts as events.
            dmabuf: globals.bind(&qh, 3..=3, ()).ok(),
            dmabuf_layouts: Default::default(),
            shm_formats: Default::default(),
            // Version 2 (Mutter 51's) at most: `preferred_changed2` and
            // `ready2` are handled, and 3 adds nothing Skaera uses.
            colour_manager: globals.bind(&qh, 1..=2, ()).ok(),
            colour_support: Default::default(),
            exporter: globals.bind(&qh, 1..=1, ()).ok(),
            importer: globals.bind(&qh, 1..=1, ()).ok(),
            executor,
            qh,
        }
    }
}

#[derive(Default, Debug, Clone, PartialEq, Eq, Hash)]
pub struct InProgressOutput {
    scale: Option<i32>,
    position: Option<Point<DevicePixels>>,
    size: Option<Size<DevicePixels>>,
    /// The current mode's refresh rate, in millihertz; 0 if the compositor
    /// gives none (a virtual output).
    refresh: i32,
}

impl InProgressOutput {
    fn complete(&self) -> Option<Output> {
        if let Some((position, size)) = self.position.zip(self.size) {
            let scale = self.scale.unwrap_or(1);
            Some(Output {
                scale,
                bounds: Bounds::new(position, size),
                refresh: self.refresh,
            })
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Hash)]
pub struct Output {
    pub scale: i32,
    pub bounds: Bounds<DevicePixels>,
    /// The current mode's refresh rate, in millihertz; 0 if unknown.
    pub refresh: i32,
}

impl Output {
    /// The refresh rate in hertz, if the compositor gave one.
    pub fn refresh_rate(&self) -> Option<f32> {
        (self.refresh > 0).then(|| self.refresh as f32 / 1000.)
    }
}

/// The scale a window most likely opens at, by the displays': the largest, as
/// what's drawn too large is still sharp.
fn likely_scale(displays: impl Iterator<Item = i32>) -> f32 {
    displays.max().unwrap_or(1).max(1) as f32
}

static PORTAL_TRANSFERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
struct PortalSlot;
impl Drop for PortalSlot {
    fn drop(&mut self) {
        PORTAL_TRANSFERS.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

pub(super) struct NativeFileDrag {
    source: wl_data_source::WlDataSource,
    uris: String,
    sends: usize,
    paths: Vec<PathBuf>,
    portal_requested: bool,
    portal_cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    finished: Option<Box<dyn FnOnce(bool)>>,
    cancelled: bool,
    icon: Option<(wl_surface::WlSurface, wl_buffer::WlBuffer)>,
    /// Whether the compositor shows the icon. Over the app's own window the
    /// app draws the drag itself, so a drop or cancel there continues from
    /// what is on screen; the icon carries the drag outside it.
    icon_visible: bool,
    /// A finger carries it, not the pointer.
    touch: bool,
}
impl NativeFileDrag {
    fn show_icon(&mut self, visible: bool) {
        let Some((surface, buffer)) = &self.icon else {
            return;
        };
        if self.icon_visible == visible {
            return;
        }
        self.icon_visible = visible;
        surface.attach(visible.then_some(buffer), 0, 0);
        surface.damage(0, 0, i32::MAX, i32::MAX);
        surface.commit();
    }
}
impl Drop for NativeFileDrag {
    fn drop(&mut self) {
        if self.cancelled {
            self.portal_cancelled
                .store(true, std::sync::atomic::Ordering::Release);
        }
        if let Some(finished) = self.finished.take() {
            finished(self.cancelled);
        }
        self.source.destroy();
        if let Some((surface, buffer)) = self.icon.take() {
            surface.destroy();
            buffer.destroy();
        }
    }
}

impl WaylandClientState {
    /// Done with an offer that was dragged over a window.
    pub(super) fn forget_offer(&mut self, offer: &wl_data_offer::WlDataOffer) {
        self.data_offers.retain(|kept| kept.inner != *offer);
        offer.destroy();
    }
}

pub(crate) struct WaylandClientState {
    pub(super) serial_tracker: SerialTracker,
    pub(super) globals: Globals,
    gpu_context: BladeContext,
    wl_seat: wl_seat::WlSeat, // TODO: Multi seat support
    pub(super) wl_pointer: Option<wl_pointer::WlPointer>,
    /// The pointer held in a window (`pointer_lock.rs`).
    pub(super) pointer_lock: Option<super::pointer_lock::PointerLock>,
    /// The pointer's touchpad swipes (`zwp_pointer_gestures_v1`).
    swipe_gesture: Option<zwp_pointer_gesture_swipe_v1::ZwpPointerGestureSwipeV1>,
    /// Its pinches, and the one under way: the window and place it began on,
    /// and how far it has got.
    pinch_gesture: Option<zwp_pointer_gesture_pinch_v1::ZwpPointerGesturePinchV1>,
    pinching: Option<(WaylandWindowStatePtr, Point<Pixels>, f32)>,
    /// The touchscreen, its finger, and the window it's on.
    wl_touch: Option<wl_touch::WlTouch>,
    pub(super) touch: Touch,
    pub(super) touch_window: Option<WaylandWindowStatePtr>,
    /// The last press was a finger's.
    touch_pressed: bool,
    wl_keyboard: Option<wl_keyboard::WlKeyboard>,
    cursor_shape_device: Option<wp_cursor_shape_device_v1::WpCursorShapeDeviceV1>,
    pub(super) data_device: Option<wl_data_device::WlDataDevice>,
    pub(super) native_drag: Option<NativeFileDrag>,
    pub(super) window_drag: Option<super::window_drag::NativeWindowDrag>,
    primary_selection: Option<zwp_primary_selection_device_v1::ZwpPrimarySelectionDeviceV1>,
    text_input: Option<zwp_text_input_v3::ZwpTextInputV3>,
    pre_edit_text: Option<String>,
    ime_pre_edit: Option<String>,
    composing: bool,
    // Surface to Window mapping
    windows: HashMap<ObjectId, WaylandWindowStatePtr>,
    // Output to scale mapping
    outputs: HashMap<ObjectId, Output>,
    /// Each output's state as its events give it, applied on its `done`.
    in_progress_outputs: HashMap<ObjectId, InProgressOutput>,
    /// The outputs bound, by their global's name, to let go of when it's
    /// removed (the monitor unplugged).
    output_globals: HashMap<u32, wl_output::WlOutput>,
    keyboard_layout: LinuxKeyboardLayout,
    /// The window last exported to a portal dialog, kept so its
    /// handle stays valid while the dialog is open.
    exported: Option<zxdg_exported_v2::ZxdgExportedV2>,
    keymap_state: Option<xkb::State>,
    compose_state: Option<xkb::Compose>,
    drag: DragState,
    click: ClickState,
    repeat: KeyRepeat,
    pub modifiers: Modifiers,
    pub capslock: Capslock,
    axis_source: AxisSource,
    pub mouse_location: Option<Point<Pixels>>,
    continuous_scroll_delta: Option<Point<Pixels>>,
    discrete_scroll_delta: Option<Point<f32>>,
    vertical_modifier: f32,
    horizontal_modifier: f32,
    scroll_event_received: bool,
    /// A touchpad's fingers lifted in this pointer frame: the frame ends
    /// with a scroll event in [`TouchPhase::Ended`], for kinetic scrolling.
    axis_stopped: bool,
    enter_token: Option<()>,
    pub(super) button_pressed: Option<MouseButton>,
    pub(super) mouse_focused_window: Option<WaylandWindowStatePtr>,
    keyboard_focused_window: Option<WaylandWindowStatePtr>,
    loop_handle: LoopHandle<'static, WaylandClientStatePtr>,
    cursor_style: Option<CursorStyle>,
    clipboard: Clipboard,
    data_offers: Vec<DataOffer<WlDataOffer>>,
    primary_data_offer: Option<DataOffer<ZwpPrimarySelectionOfferV1>>,
    cursor: Cursor,
    pending_activation: Option<PendingActivation>,
    event_loop: Option<EventLoop<'static, WaylandClientStatePtr>>,
    common: LinuxCommon,
}

pub struct DragState {
    ready: bool,
    drop_pending: bool,
    data_offer: Option<wl_data_offer::WlDataOffer>,
    window: Option<WaylandWindowStatePtr>,
    position: Point<Pixels>,
    /// The offer's enter serial, for accepting or declining it later.
    serial: u32,
    /// Whether the app takes a drop where the pointer is, and whether the
    /// offer currently says so.
    wanted: bool,
    accepting: bool,
}

pub struct ClickState {
    last_mouse_button: Option<MouseButton>,
    last_click: Instant,
    last_location: Point<Pixels>,
    current_count: usize,
}

pub(crate) struct KeyRepeat {
    characters_per_second: u32,
    delay: Duration,
    current_id: u64,
    current_keycode: Option<xkb::Keycode>,
}

pub(crate) enum PendingActivation {
    /// URI to open in the web browser.
    Uri(String),
    /// Path to open in the file explorer.
    Path(PathBuf),
    /// A window from ourselves to raise.
    Window(ObjectId),
}

/// This struct is required to conform to Rust's orphan rules, so we can dispatch on the state but hand the
/// window to Skaera.
#[derive(Clone)]
pub struct WaylandClientStatePtr(Weak<RefCell<WaylandClientState>>);

/// Accepts the offer or declines it where the pointer is. Jellyfiche's own drag
/// settles on a move, keeping the plain cursor (the app decides whether it
/// moves or copies); a drag from another application stays a copy. Only the
/// app's own drag is ever declined: the compositor then counts a drop there
/// as failed and eases the icon back to where the drag began.
fn set_drop_acceptance(state: &mut WaylandClientState, data_offer: &wl_data_offer::WlDataOffer) {
    let accept = state.native_drag.is_none() || state.drag.wanted;
    if accept == state.drag.accepting {
        return;
    }
    state.drag.accepting = accept;
    if accept {
        data_offer.accept(state.drag.serial, Some(FILE_LIST_MIME_TYPE.into()));
        let preferred = if state.native_drag.is_some() {
            DndAction::Move
        } else {
            DndAction::Copy
        };
        data_offer.set_actions(DndAction::Copy | DndAction::Move, preferred);
    } else {
        data_offer.accept(state.drag.serial, None);
        data_offer.set_actions(DndAction::empty(), DndAction::empty());
    }
}

/// The pointer is about to go, and a lock of it with it: its window is told
/// once what's being heard now is dealt with.
fn pointer_lost(state: &mut WaylandClientState) {
    if let Some(lock) = state.pointer_lock.take() {
        let window = lock.lost();
        state
            .globals
            .executor
            .spawn(async move { window.pointer_lock(skaera_core::PointerLockEvent::Unlocked) })
            .detach();
    }
}

impl WaylandClientStatePtr {
    /// The app's say on whether a drop where the pointer is would be taken.
    pub fn set_drop_accepted(&self, accepted: bool) {
        let client = self.get_client();
        let Ok(mut state) = client.try_borrow_mut() else {
            return;
        };
        state.drag.wanted = accepted;
        if let Some(offer) = state.drag.data_offer.clone() {
            set_drop_acceptance(&mut state, &offer);
        }
    }
    pub fn native_file_drag_active(&self) -> bool {
        self.get_client().borrow().native_drag.is_some()
    }
    pub fn start_file_drag(
        &self,
        paths: &[PathBuf],
        image: Option<std::sync::Arc<skaera_core::RenderImage>>,
        finished: Box<dyn FnOnce(bool)>,
    ) -> bool {
        if paths.is_empty() || paths.len() > 1024 {
            return false;
        }
        let mut uris = String::new();
        for path in paths {
            let Some(uri) = skaera_portal::uri::from_path(path) else {
                return false;
            };
            uris.push_str(&uri);
            uris.push_str("\r\n");
            if uris.len() > 1024 * 1024 {
                return false;
            }
        }
        let client = self.get_client();
        let mut state = client.borrow_mut();
        let touch = state.touch.dragging();
        let pressed = touch || state.button_pressed == Some(MouseButton::Left);
        if state.native_drag.is_some() || !pressed {
            return false;
        }
        // The drag begins over the dragged items, where a drop does nothing;
        // the app says where it would take one as the pointer moves.
        state.drag.wanted = false;
        let (Some(manager), Some(device), Some(window)) = (
            state.globals.data_device_manager.as_ref(),
            state.data_device.as_ref(),
            match touch {
                true => state.touch_window.as_ref(),
                false => state.mouse_focused_window.as_ref(),
            },
        ) else {
            return false;
        };
        let source = manager.create_data_source(&state.globals.qh, ());
        source.offer(FILE_LIST_MIME_TYPE.into());
        source.offer("application/vnd.portal.filetransfer".into());
        source.offer("text/plain;charset=utf-8".into());
        source.offer("text/plain".into());
        // Move as well as copy, so a drop on Jellyfiche itself can settle on a
        // move: GNOME shows its copy cursor, with a plus, for a copy.
        source.set_actions(DndAction::Copy | DndAction::Move);
        let icon_offset = image.as_ref().map_or((0, 0), |image| {
            let size = image.size(0);
            (
                -(u32::from(size.width) as i32 / 4),
                -(u32::from(size.height) as i32 / 4),
            )
        });
        let icon = image.and_then(|image| {
            use std::io::Write;
            use std::os::fd::{AsFd, FromRawFd};
            let size = image.size(0);
            let width = u32::from(size.width);
            let height = u32::from(size.height);
            if width == 0 || height == 0 || width > 512 || height > 512 {
                return None;
            }
            let source = image.as_bytes(0)?;
            if source.len() != (width * height * 4) as usize {
                return None;
            }
            // The surface has buffer scale 2, which requires even buffer
            // dimensions (otherwise wl_surface error 2); pad odd ones with a
            // transparent column or row.
            let (padded_width, padded_height) = (width + width % 2, height + height % 2);
            let mut bytes = vec![0u8; (padded_width * padded_height * 4) as usize];
            for row in 0..height as usize {
                let from = row * width as usize * 4;
                let to = row * padded_width as usize * 4;
                bytes[to..to + width as usize * 4]
                    .copy_from_slice(&source[from..from + width as usize * 4]);
            }
            let (width, height) = (padded_width, padded_height);
            // wl_shm ARGB8888 uses premultiplied BGRA bytes on little-endian Linux.
            let radius = width as f32 * 0.125;
            for (index, pixel) in bytes.chunks_exact_mut(4).enumerate() {
                let x = (index as u32 % width) as f32 + 0.5;
                let y = (index as u32 / width) as f32 + 0.5;
                let dx = (radius - x).max(x - (width as f32 - radius)).max(0.);
                let dy = (radius - y).max(y - (height as f32 - radius)).max(0.);
                let coverage = (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0., 1.);
                pixel[3] = (pixel[3] as f32 * coverage).round() as u8;
                let a = pixel[3] as u16;
                for channel in &mut pixel[..3] {
                    *channel = ((*channel as u16 * a + 127) / 255) as u8;
                }
            }
            let fd = unsafe { libc::memfd_create(c"skaera-drag".as_ptr(), libc::MFD_CLOEXEC) };
            if fd < 0 {
                return None;
            }
            let mut file = unsafe { std::fs::File::from_raw_fd(fd) };
            file.write_all(&bytes).ok()?;
            let pool = state.globals.shm.create_pool(
                file.as_fd(),
                bytes.len() as i32,
                &state.globals.qh,
                (),
            );
            let buffer = pool.create_buffer(
                0,
                width as i32,
                height as i32,
                width as i32 * 4,
                wl_shm::Format::Argb8888,
                &state.globals.qh,
                (),
            );
            pool.destroy();
            let surface = state
                .globals
                .compositor
                .create_surface(&state.globals.qh, ());
            surface.set_buffer_scale(2);
            Some((surface, buffer))
        });
        device.start_drag(
            Some(&source),
            &window.surface(),
            icon.as_ref().map(|(s, _)| s),
            state.serial_tracker.get(SerialKind::MousePress),
        );
        if let Some((surface, buffer)) = &icon {
            if surface.version() >= 5 {
                surface.offset(icon_offset.0, icon_offset.1);
                surface.attach(Some(buffer), 0, 0);
            } else {
                surface.attach(Some(buffer), icon_offset.0, icon_offset.1);
            }
            surface.damage(0, 0, i32::MAX, i32::MAX);
            surface.commit();
            // The drag begins over the app's window, which draws it there:
            // placed, then hidden before the compositor shows it.
            surface.attach(None, 0, 0);
            surface.commit();
        }
        let serial = state.serial_tracker.get(SerialKind::MouseEnter);
        state.cursor_style = Some(CursorStyle::Arrow);
        if let Some(device) = &state.cursor_shape_device {
            device.set_shape(serial, cursor_shape(CursorStyle::Arrow));
        } else if let (Some(pointer), Some(window)) =
            (state.wl_pointer.clone(), state.mouse_focused_window.clone())
        {
            state.cursor.set_icon(
                &pointer,
                serial,
                cursor_icon_names(CursorStyle::Arrow),
                window.primary_output_scale(),
            );
        }
        state.native_drag = Some(NativeFileDrag {
            source,
            uris,
            icon,
            sends: 0,
            paths: paths.to_vec(),
            portal_requested: false,
            portal_cancelled: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            finished: Some(finished),
            cancelled: true,
            icon_visible: false,
            touch,
        });
        if touch {
            state.touch.hand_over();
        }
        true
    }
    /// Shows or hides the compositor's icon for the app's own drag.
    pub fn set_drag_icon_visible(&self, visible: bool) {
        let client = self.get_client();
        let Ok(mut state) = client.try_borrow_mut() else {
            return;
        };
        if let Some(drag) = &mut state.native_drag {
            drag.show_icon(visible);
        }
    }

    pub fn get_client(&self) -> Rc<RefCell<WaylandClientState>> {
        self.0
            .upgrade()
            .expect("The pointer should always be valid when dispatching in wayland")
    }

    pub fn get_serial(&self, kind: SerialKind) -> u32 {
        self.0.upgrade().unwrap().borrow().serial_tracker.get(kind)
    }

    pub fn set_pending_activation(&self, window: ObjectId) {
        self.0.upgrade().unwrap().borrow_mut().pending_activation =
            Some(PendingActivation::Window(window));
    }

    pub fn enable_ime(&self) {
        let client = self.get_client();
        let mut state = client.borrow_mut();
        let Some(text_input) = state.text_input.take() else {
            return;
        };

        text_input.enable();
        text_input.set_content_type(ContentHint::None, ContentPurpose::Normal);
        if let Some(window) = state.keyboard_focused_window.clone() {
            drop(state);
            if let Some(area) = window.get_ime_area() {
                text_input.set_cursor_rectangle(
                    area.origin.x.as_f32() as i32,
                    area.origin.y.as_f32() as i32,
                    area.size.width.as_f32() as i32,
                    area.size.height.as_f32() as i32,
                );
            }
            state = client.borrow_mut();
        }
        text_input.commit();
        state.text_input = Some(text_input);
    }

    pub fn disable_ime(&self) {
        let client = self.get_client();
        let mut state = client.borrow_mut();
        state.composing = false;
        if let Some(text_input) = &state.text_input {
            text_input.disable();
            text_input.commit();
        }
    }

    pub fn update_ime_position(&self, bounds: Bounds<Pixels>) {
        let client = self.get_client();
        let state = client.borrow_mut();
        if state.composing || state.text_input.is_none() || state.pre_edit_text.is_some() {
            return;
        }

        let text_input = state.text_input.as_ref().unwrap();
        text_input.set_cursor_rectangle(
            bounds.origin.x.as_f32() as i32,
            bounds.origin.y.as_f32() as i32,
            bounds.size.width.as_f32() as i32,
            bounds.size.height.as_f32() as i32,
        );
        text_input.commit();
    }

    pub fn handle_keyboard_layout_change(&self) {
        let client = self.get_client();
        let mut state = client.borrow_mut();
        let changed = if let Some(keymap_state) = &state.keymap_state {
            let layout_name = keymap_state.layout_name(keymap_state.layout());
            let changed = layout_name != state.keyboard_layout.name();
            if changed {
                state.keyboard_layout = LinuxKeyboardLayout::new(layout_name.to_string().into());
            }
            changed
        } else {
            let changed = &UNKNOWN_KEYBOARD_LAYOUT_NAME != state.keyboard_layout.name();
            if changed {
                state.keyboard_layout = LinuxKeyboardLayout::new(UNKNOWN_KEYBOARD_LAYOUT_NAME);
            }
            changed
        };

        if changed && let Some(mut callback) = state.common.callbacks.keyboard_layout_change.take()
        {
            drop(state);
            callback();
            state = client.borrow_mut();
            state.common.callbacks.keyboard_layout_change = Some(callback);
        }
    }

    pub fn drop_window(&self, surface_id: &ObjectId) {
        let client = self.get_client();
        let mut state = client.borrow_mut();
        let closed_window = state.windows.remove(surface_id).unwrap();
        if let Some(lock) = state.pointer_lock.take_if(|lock| lock.is_of(surface_id)) {
            lock.lost();
        }
        if let Some(window) = state.mouse_focused_window.take()
            && !window.ptr_eq(&closed_window)
        {
            state.mouse_focused_window = Some(window);
        }
        if let Some(window) = state.keyboard_focused_window.take()
            && !window.ptr_eq(&closed_window)
        {
            state.keyboard_focused_window = Some(window);
        }
        if state.windows.is_empty() {
            state.common.signal.stop();
        }
    }
}

#[derive(Clone)]
pub struct WaylandClient(Rc<RefCell<WaylandClientState>>);

impl Drop for WaylandClient {
    fn drop(&mut self) {
        let mut state = self.0.borrow_mut();
        state.windows.clear();

        if let Some(wl_pointer) = &state.wl_pointer {
            wl_pointer.release();
        }
        if let Some(cursor_shape_device) = &state.cursor_shape_device {
            cursor_shape_device.destroy();
        }
        if let Some(data_device) = &state.data_device {
            data_device.release();
        }
        if let Some(text_input) = &state.text_input {
            text_input.destroy();
        }
    }
}

const WL_DATA_DEVICE_MANAGER_VERSION: u32 = 3;

fn wl_seat_version(version: u32) -> u32 {
    // We rely on the wl_pointer.frame event
    const WL_SEAT_MIN_VERSION: u32 = 5;
    const WL_SEAT_MAX_VERSION: u32 = 9;

    if version < WL_SEAT_MIN_VERSION {
        panic!(
            "wl_seat below required version: {} < {}",
            version, WL_SEAT_MIN_VERSION
        );
    }

    version.clamp(WL_SEAT_MIN_VERSION, WL_SEAT_MAX_VERSION)
}

fn wl_output_version(version: u32) -> u32 {
    const WL_OUTPUT_MIN_VERSION: u32 = 2;
    const WL_OUTPUT_MAX_VERSION: u32 = 4;

    if version < WL_OUTPUT_MIN_VERSION {
        panic!(
            "wl_output below required version: {} < {}",
            version, WL_OUTPUT_MIN_VERSION
        );
    }

    version.clamp(WL_OUTPUT_MIN_VERSION, WL_OUTPUT_MAX_VERSION)
}

impl WaylandClient {
    pub(crate) fn new() -> Self {
        // Loading the system's fonts and asking the portal for the
        // desktop's settings need nothing from Wayland or the GPU, and take
        // milliseconds each (about 15 and 3 in a release build), so they
        // run on threads of their own while the GPU starts (about 26).
        let fonts = std::thread::Builder::new()
            .name("skaera fonts".into())
            .spawn(|| skaera_core::platform::CosmicTextSystem::new().ready_for_windows())
            .expect("starting the font loading thread");
        let settings = std::thread::Builder::new()
            .name("skaera portal".into())
            .spawn(xdg_desktop_portal::initial_settings)
            .expect("starting the portal thread");
        let conn = Connection::connect_to_env().unwrap();

        let (globals, event_queue) = registry_queue_init::<WaylandClientStatePtr>(&conn).unwrap();
        let qh = event_queue.handle();

        let mut seat: Option<wl_seat::WlSeat> = None;
        #[allow(clippy::mutable_key_type)]
        let mut in_progress_outputs = HashMap::default();
        let mut output_globals = HashMap::default();
        globals.contents().with_list(|list| {
            for global in list {
                match &global.interface[..] {
                    "wl_seat" => {
                        seat = Some(globals.registry().bind::<wl_seat::WlSeat, _, _>(
                            global.name,
                            wl_seat_version(global.version),
                            &qh,
                            (),
                        ));
                    }
                    "wl_output" => {
                        let output = globals.registry().bind::<wl_output::WlOutput, _, _>(
                            global.name,
                            wl_output_version(global.version),
                            &qh,
                            (),
                        );
                        in_progress_outputs.insert(output.id(), InProgressOutput::default());
                        output_globals.insert(global.name, output);
                    }
                    _ => {}
                }
            }
        });

        let event_loop = EventLoop::<WaylandClientStatePtr>::try_new().unwrap();

        // Every frame is drawn with Vulkan, shared memory frames too (they're
        // copied out of the GPU's images), so there's nothing to fall back
        // to: say so plainly and stop, rather than panic.
        let gpu_context = match BladeContext::new() {
            Ok(context) => context,
            Err(error) => {
                log::error!("Couldn't start the GPU: {error:#}");
                eprintln!(
                    "This app needs a GPU with Vulkan to draw its windows, and \
                     couldn't start one: {error:#}. Check that a Vulkan driver \
                     (Mesa's, or your GPU vendor's) is installed."
                );
                std::process::exit(1);
            }
        };

        skaera_core::mark_startup("GPU ready");
        let fonts = fonts.join().expect("loading the system's fonts");
        skaera_core::mark_startup("fonts ready");
        let (mut common, main_receiver) =
            LinuxCommon::new(event_loop.get_signal(), std::sync::Arc::new(fonts));
        let settings = settings.join().expect("reading the desktop's settings");
        if let Some(appearance) = settings.appearance {
            common.appearance = appearance;
        }
        if let Some(blink) = settings.cursor_blink {
            common.cursor_blink = blink;
        }

        let handle = event_loop.handle();
        handle
            .insert_source(main_receiver, {
                let handle = handle.clone();
                move |event, _, _: &mut WaylandClientStatePtr| {
                    if let calloop::channel::Event::Msg(runnable) = event {
                        handle.insert_idle(|_| {
                            runnable.run();
                        });
                    }
                }
            })
            .unwrap();

        let seat = seat.unwrap();
        let globals = Globals::new(
            globals,
            common.foreground_executor.clone(),
            qh.clone(),
            seat.clone(),
        );

        let data_device = globals
            .data_device_manager
            .as_ref()
            .map(|data_device_manager| data_device_manager.get_data_device(&seat, &qh, ()));

        let primary_selection = globals
            .primary_selection_manager
            .as_ref()
            .map(|primary_selection_manager| primary_selection_manager.get_device(&seat, &qh, ()));

        let cursor = Cursor::new(&conn, &globals, 24);

        handle
            .insert_source(XDPEventSource::new(&common.background_executor), {
                move |event, _, client| match event {
                    XDPEvent::WindowAppearance(appearance) => {
                        if let Some(client) = client.0.upgrade() {
                            // Let go of before the windows hear of it: what
                            // they do about it may need the client.
                            let windows: Vec<_> = {
                                let mut client = client.borrow_mut();
                                client.common.appearance = appearance;
                                client.windows.values().cloned().collect()
                            };
                            for mut window in windows {
                                window.set_appearance(appearance);
                            }
                        }
                    }
                    XDPEvent::CursorBlink(blink) => {
                        if let Some(client) = client.0.upgrade() {
                            client.borrow_mut().common.cursor_blink = blink;
                        }
                    }
                    XDPEvent::CursorTheme(theme) => {
                        if let Some(client) = client.0.upgrade() {
                            let mut client = client.borrow_mut();
                            client.cursor.set_theme(theme);
                        }
                    }
                    XDPEvent::CursorSize(size) => {
                        if let Some(client) = client.0.upgrade() {
                            let mut client = client.borrow_mut();
                            client.cursor.set_size(size);
                        }
                    }
                }
            })
            .unwrap();

        let state = Rc::new(RefCell::new(WaylandClientState {
            serial_tracker: SerialTracker::new(),
            globals,
            gpu_context,
            wl_seat: seat,
            wl_pointer: None,
            pointer_lock: None,
            swipe_gesture: None,
            pinch_gesture: None,
            pinching: None,
            wl_touch: None,
            touch: Touch::default(),
            touch_window: None,
            touch_pressed: false,
            wl_keyboard: None,
            cursor_shape_device: None,
            data_device,
            native_drag: None,
            window_drag: None,
            primary_selection,
            text_input: None,
            pre_edit_text: None,
            ime_pre_edit: None,
            composing: false,
            outputs: HashMap::default(),
            in_progress_outputs,
            output_globals,
            windows: HashMap::default(),
            common,
            keyboard_layout: LinuxKeyboardLayout::new(UNKNOWN_KEYBOARD_LAYOUT_NAME),
            exported: None,
            keymap_state: None,
            compose_state: None,
            drag: DragState {
                ready: false,
                drop_pending: false,
                data_offer: None,
                window: None,
                position: Point::default(),
                serial: 0,
                wanted: true,
                accepting: true,
            },
            click: ClickState {
                last_click: Instant::now(),
                last_mouse_button: None,
                last_location: Point::default(),
                current_count: 0,
            },
            repeat: KeyRepeat {
                characters_per_second: 16,
                delay: Duration::from_millis(500),
                current_id: 0,
                current_keycode: None,
            },
            modifiers: Modifiers {
                shift: false,
                control: false,
                alt: false,
                function: false,
                platform: false,
            },
            capslock: Capslock { on: false },
            scroll_event_received: false,
            axis_stopped: false,
            axis_source: AxisSource::Wheel,
            mouse_location: None,
            continuous_scroll_delta: None,
            discrete_scroll_delta: None,
            vertical_modifier: -1.0,
            horizontal_modifier: -1.0,
            button_pressed: None,
            mouse_focused_window: None,
            keyboard_focused_window: None,
            loop_handle: handle.clone(),
            enter_token: None,
            cursor_style: None,
            clipboard: Clipboard::new(conn.clone(), handle.clone()),
            data_offers: Vec::new(),
            primary_data_offer: None,
            cursor,
            pending_activation: None,
            event_loop: Some(event_loop),
        }));

        // The events binding sent (the layouts dma-bufs are taken in,
        // the seat), in before the first window is made.
        let mut event_queue = event_queue;
        if let Err(error) = event_queue.roundtrip(&mut WaylandClientStatePtr(Rc::downgrade(&state))) {
            log::error!("Wayland roundtrip failed: {error}");
        }

        WaylandSource::new(conn, event_queue)
            .insert(handle)
            .unwrap();

        Self(state)
    }
}

impl LinuxClient for WaylandClient {
    fn keyboard_layout(&self) -> Box<dyn PlatformKeyboardLayout> {
        Box::new(self.0.borrow().keyboard_layout.clone())
    }

    fn displays(&self) -> Vec<Rc<dyn PlatformDisplay>> {
        self.0
            .borrow()
            .outputs
            .iter()
            .map(|(id, output)| {
                Rc::new(WaylandDisplay {
                    id: id.clone(),
                    bounds: output.bounds.to_pixels(output.scale as f32),
                    refresh_rate: output.refresh_rate(),
                }) as Rc<dyn PlatformDisplay>
            })
            .collect()
    }

    fn primary_display(&self) -> Option<Rc<dyn PlatformDisplay>> {
        None
    }

    fn open_window(
        &self,
        handle: AnyWindowHandle,
        params: WindowParams,
    ) -> anyhow::Result<Box<dyn PlatformWindow>> {
        let mut state = self.0.borrow_mut();

        let carried = params.carried;
        let input = state.serial_tracker.popup_input();
        if params.kind == skaera_core::WindowKind::PopUp && input.is_none() {
            anyhow::bail!("Native popup requires an input serial");
        }
        let (popup_serial, keyboard_popup) = input.unwrap_or((0, false));
        let parent = if params.kind == skaera_core::WindowKind::PopUp && !keyboard_popup {
            // The pointer's focused window, or the one a finger is on, for a long press.
            state
                .mouse_focused_window
                .clone()
                .or_else(|| state.touch_window.clone())
                .or_else(|| state.keyboard_focused_window.clone())
        } else {
            state.keyboard_focused_window.clone()
        };

        // The compositor gives a window's scale once it's asked for one. Till
        // then it's the one it most likely has: at any other, its images would
        // be made and its first frame laid out twice.
        let scale = parent.as_ref().map_or_else(
            || likely_scale(state.outputs.values().map(|output| output.scale)),
            WaylandWindowStatePtr::scale,
        );
        let (window, surface_id) = WaylandWindow::new(
            handle,
            scale,
            state.globals.clone(),
            &state.gpu_context,
            WaylandClientStatePtr(Rc::downgrade(&self.0)),
            state.loop_handle.clone(),
            params,
            state.common.appearance,
            parent,
            // A popup a finger opened takes no grab. Mutter 51 crashes
            // granting one for a touch (an assertion in its grab code), and
            // Jellyfiche closes its menus on presses in its own window anyway.
            (!state.touch_pressed).then_some(popup_serial),
        )?;
        state.windows.insert(surface_id, window.0.clone());
        if let (Some(at), Some(drag), Some(toplevel)) =
            (carried, &state.window_drag, window.0.toplevel())
        {
            drag.carry(&toplevel, at);
        }

        Ok(Box::new(window))
    }

    fn set_cursor_style(&self, style: CursorStyle) {
        let mut state = self.0.borrow_mut();

        let need_update = state.cursor_style != Some(style);

        if need_update {
            let serial = state.serial_tracker.get(SerialKind::MouseEnter);
            state.cursor_style = Some(style);

            if let CursorStyle::None = style {
                // None once the mouse is unplugged.
                if let Some(wl_pointer) = &state.wl_pointer {
                    wl_pointer.set_cursor(serial, None, 0, 0);
                }
            } else if let Some(cursor_shape_device) = &state.cursor_shape_device {
                cursor_shape_device.set_shape(serial, cursor_shape(style));
            } else if let Some(focused_window) = &state.mouse_focused_window {
                // cursor-shape-v1 isn't supported, set the cursor using a surface.
                let Some(wl_pointer) = state.wl_pointer.clone() else {
                    return;
                };
                let scale = focused_window.primary_output_scale();
                state
                    .cursor
                    .set_icon(&wl_pointer, serial, cursor_icon_names(style), scale);
            }
        }
    }

    fn open_uri(&self, uri: &str) {
        let mut state = self.0.borrow_mut();
        if let (Some(activation), Some(window)) = (
            state.globals.activation.clone(),
            state.mouse_focused_window.clone(),
        ) {
            state.pending_activation = Some(PendingActivation::Uri(uri.to_string()));
            let token = activation.get_activation_token(&state.globals.qh, ());
            let serial = state.serial_tracker.get(SerialKind::MousePress);
            token.set_serial(serial, &state.wl_seat);
            token.set_surface(&window.surface());
            token.commit();
        } else {
            let executor = state.common.background_executor.clone();
            open_uri_internal(executor, uri, None);
        }
    }

    fn reveal_path(&self, path: PathBuf) {
        let mut state = self.0.borrow_mut();
        if let (Some(activation), Some(window)) = (
            state.globals.activation.clone(),
            state.mouse_focused_window.clone(),
        ) {
            state.pending_activation = Some(PendingActivation::Path(path));
            let token = activation.get_activation_token(&state.globals.qh, ());
            let serial = state.serial_tracker.get(SerialKind::MousePress);
            token.set_serial(serial, &state.wl_seat);
            token.set_surface(&window.surface());
            token.commit();
        } else {
            let executor = state.common.background_executor.clone();
            reveal_path_internal(executor, path, None);
        }
    }

    fn with_common<R>(&self, f: impl FnOnce(&mut LinuxCommon) -> R) -> R {
        f(&mut self.0.borrow_mut().common)
    }

    fn run(&self) {
        let mut event_loop = self
            .0
            .borrow_mut()
            .event_loop
            .take()
            .expect("App is already running");

        event_loop
            .run(
                None,
                &mut WaylandClientStatePtr(Rc::downgrade(&self.0)),
                |_| {},
            )
            .log_err();
    }

    fn write_to_primary(&self, item: skaera_core::ClipboardItem) {
        let mut state = self.0.borrow_mut();
        let (Some(primary_selection_manager), Some(primary_selection)) = (
            state.globals.primary_selection_manager.clone(),
            state.primary_selection.clone(),
        ) else {
            return;
        };
        if state.mouse_focused_window.is_some() || state.keyboard_focused_window.is_some() {
            state.clipboard.set_primary(item);
            let serial = state.serial_tracker.get(SerialKind::KeyPress);
            let data_source = primary_selection_manager.create_source(&state.globals.qh, ());
            for mime_type in TEXT_MIME_TYPES {
                data_source.offer(mime_type.to_string());
            }
            data_source.offer(state.clipboard.self_mime());
            primary_selection.set_selection(Some(&data_source), serial);
        }
    }

    fn write_to_clipboard(&self, item: skaera_core::ClipboardItem) {
        let mut state = self.0.borrow_mut();
        let (Some(data_device_manager), Some(data_device)) = (
            state.globals.data_device_manager.clone(),
            state.data_device.clone(),
        ) else {
            return;
        };
        if state.mouse_focused_window.is_some() || state.keyboard_focused_window.is_some() {
            let files = item
                .metadata()
                .is_some_and(|m| m == "skaera:files:cut" || m == "skaera:files:copy");
            state.clipboard.set(item);
            let serial = state.serial_tracker.get(SerialKind::KeyPress);
            let data_source = data_device_manager.create_data_source(&state.globals.qh, ());
            for mime_type in TEXT_MIME_TYPES {
                data_source.offer(mime_type.to_string());
            }
            if files {
                data_source.offer(FILE_LIST_MIME_TYPE.into());
                data_source.offer("x-special/gnome-copied-files".into());
            }
            data_source.offer(state.clipboard.self_mime());
            data_device.set_selection(Some(&data_source), serial);
        }
    }

    fn read_from_primary(&self) -> Option<skaera_core::ClipboardItem> {
        self.0.borrow_mut().clipboard.read_primary()
    }

    fn read_from_clipboard(&self) -> Option<skaera_core::ClipboardItem> {
        self.0.borrow_mut().clipboard.read()
    }

    fn active_window(&self) -> Option<AnyWindowHandle> {
        self.0
            .borrow_mut()
            .keyboard_focused_window
            .as_ref()
            .map(|window| window.handle())
    }

    fn window_stack(&self) -> Option<Vec<AnyWindowHandle>> {
        None
    }

    fn compositor_name(&self) -> &'static str {
        "Wayland"
    }

    /// The focused window's handle for portal dialogs, exported over
    /// xdg_foreign in Rust rather than through libwayland.
    fn window_identifier(&self) -> impl Future<Output = Option<String>> + Send + 'static {
        let (sender, receiver) = futures::channel::oneshot::channel();
        let mut state = self.0.borrow_mut();
        if let (Some(window), Some(exporter)) = (
            state.keyboard_focused_window.as_ref(),
            state.globals.exporter.as_ref(),
        ) {
            let exported = exporter.export_toplevel(
                &window.surface(),
                &state.globals.qh,
                ExportedHandle(std::sync::Mutex::new(Some(sender))),
            );
            if let Some(old) = state.exported.replace(exported) {
                old.destroy();
            }
        }
        drop(state);
        async move {
            let handle = receiver.await.ok()?;
            // As a portal takes its parent window.
            Some(format!("wayland:{handle}"))
        }
    }
}

/// Where an exported window's handle goes once the compositor sends it.
pub(crate) struct ExportedHandle(std::sync::Mutex<Option<futures::channel::oneshot::Sender<String>>>);

impl Dispatch<zxdg_exported_v2::ZxdgExportedV2, ExportedHandle> for WaylandClientStatePtr {
    fn event(
        _: &mut Self,
        _: &zxdg_exported_v2::ZxdgExportedV2,
        event: zxdg_exported_v2::Event,
        data: &ExportedHandle,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zxdg_exported_v2::Event::Handle { handle } = event
            && let Some(sender) = data.0.lock().ok().and_then(|mut s| s.take())
        {
            let _ = sender.send(handle);
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let mut state = client.borrow_mut();

        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => match &interface[..] {
                "wl_seat" => {
                    // The seat made again: everything made from the old one
                    // goes with it. The new seat's capabilities bring the
                    // pointer (with its cursor shape device), keyboard (with
                    // its text input) and touchscreen back; the clipboards'
                    // devices are made for it here.
                    pointer_lost(&mut state);
                    if let Some(wl_pointer) = state.wl_pointer.take() {
                        wl_pointer.release();
                    }
                    if let Some(device) = state.cursor_shape_device.take() {
                        device.destroy();
                    }
                    if let Some(wl_keyboard) = state.wl_keyboard.take() {
                        wl_keyboard.release();
                    }
                    if let Some(text_input) = state.text_input.take() {
                        text_input.destroy();
                    }
                    if let Some(touch) = state.wl_touch.take() {
                        touch.release();
                        touch_lost(&mut state);
                    }
                    if let Some(data_device) = state.data_device.take() {
                        data_device.release();
                    }
                    if let Some(primary_selection) = state.primary_selection.take() {
                        primary_selection.destroy();
                    }
                    state.wl_seat.release();
                    let seat = registry.bind::<wl_seat::WlSeat, _, _>(
                        name,
                        wl_seat_version(version),
                        qh,
                        (),
                    );
                    state.data_device = state
                        .globals
                        .data_device_manager
                        .as_ref()
                        .map(|manager| manager.get_data_device(&seat, qh, ()));
                    state.primary_selection = state
                        .globals
                        .primary_selection_manager
                        .as_ref()
                        .map(|manager| manager.get_device(&seat, qh, ()));
                    state.globals.seat = seat.clone();
                    state.wl_seat = seat;
                }
                "wl_output" => {
                    let output = registry.bind::<wl_output::WlOutput, _, _>(
                        name,
                        wl_output_version(version),
                        qh,
                        (),
                    );

                    state
                        .in_progress_outputs
                        .insert(output.id(), InProgressOutput::default());
                    state.output_globals.insert(name, output);
                }
                _ => {}
            },
            wl_registry::Event::GlobalRemove { name } => {
                // A monitor unplugged: it leaves the displays, and the
                // windows on it work out their scale without it.
                if let Some(output) = state.output_globals.remove(&name) {
                    let id = output.id();
                    state.outputs.remove(&id);
                    state.in_progress_outputs.remove(&id);
                    let windows: Vec<_> = state.windows.values().cloned().collect();
                    drop(state);
                    for window in windows {
                        window.output_changed(&id, None);
                    }
                    if output.version() >= wl_output::REQ_RELEASE_SINCE {
                        output.release();
                    }
                }
            }
            _ => {}
        }
    }
}

delegate_noop!(WaylandClientStatePtr: ignore xdg_activation_v1::XdgActivationV1);
delegate_noop!(WaylandClientStatePtr: ignore wl_compositor::WlCompositor);
delegate_noop!(WaylandClientStatePtr: ignore wp_cursor_shape_device_v1::WpCursorShapeDeviceV1);
delegate_noop!(WaylandClientStatePtr: ignore wp_cursor_shape_manager_v1::WpCursorShapeManagerV1);
delegate_noop!(WaylandClientStatePtr: ignore wl_data_device_manager::WlDataDeviceManager);
delegate_noop!(WaylandClientStatePtr: ignore zwp_primary_selection_device_manager_v1::ZwpPrimarySelectionDeviceManagerV1);
/// The formats shared memory takes.
impl Dispatch<wl_shm::WlShm, ()> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        _: &wl_shm::WlShm,
        event: wl_shm::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_shm::Event::Format {
            format: wayland_client::WEnum::Value(format),
        } = event
        {
            let client = this.get_client();
            let state = client.borrow();
            state.globals.shm_formats.borrow_mut().push(format.into());
        }
    }
}
delegate_noop!(WaylandClientStatePtr: ignore wl_shm_pool::WlShmPool);
delegate_noop!(WaylandClientStatePtr: ignore wl_buffer::WlBuffer);
/// The layouts the compositor takes dma-bufs in.
impl Dispatch<zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1, ()> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        _: &zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
        event: zwp_linux_dmabuf_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use skaera_render::{ABGR16161616F, ARGB8888, XBGR16161616F, XRGB8888};
        if let zwp_linux_dmabuf_v1::Event::Modifier {
            format,
            modifier_hi,
            modifier_lo,
        } = event
        {
            let modifier = (u64::from(modifier_hi) << 32) | u64::from(modifier_lo);
            let client = this.get_client();
            let state = client.borrow();
            let mut layouts = state.globals.dmabuf_layouts.borrow_mut();
            match format {
                ARGB8888 => layouts.argb.push(modifier),
                XRGB8888 => layouts.xrgb.push(modifier),
                ABGR16161616F => layouts.abgr16f.push(modifier),
                XBGR16161616F => layouts.xbgr16f.push(modifier),
                _ => {}
            }
        }
    }
}
delegate_noop!(WaylandClientStatePtr: ignore zwp_linux_buffer_params_v1::ZwpLinuxBufferParamsV1);
delegate_noop!(WaylandClientStatePtr: ignore zxdg_exporter_v2::ZxdgExporterV2);
delegate_noop!(WaylandClientStatePtr: ignore zxdg_importer_v2::ZxdgImporterV2);
// Its one event says the other window has gone, which leaves this one its own.
delegate_noop!(WaylandClientStatePtr: ignore zxdg_imported_v2::ZxdgImportedV2);

/// A window's frame let go by the compositor, free to draw into again.
impl Dispatch<wl_buffer::WlBuffer, super::window::FrameBuffer> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        _: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        data: &super::window::FrameBuffer,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            let client = this.get_client();
            let mut state = client.borrow_mut();
            let window = get_window(&mut state, &data.surface);
            drop(state);
            if let Some(window) = window {
                window.release_frame(data.drawn);
            }
        }
    }
}
delegate_noop!(WaylandClientStatePtr: ignore wl_region::WlRegion);
delegate_noop!(WaylandClientStatePtr: ignore wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1);
delegate_noop!(WaylandClientStatePtr: ignore zwp_pointer_gestures_v1::ZwpPointerGesturesV1);

/// A workspace swipe (three fingers or more) closes every open menu: GNOME
/// holds a menu's grab until it closes, and only then can the shell follow the
/// swipe, which it takes up from the next movement.
impl Dispatch<zwp_pointer_gesture_swipe_v1::ZwpPointerGestureSwipeV1, ()>
    for WaylandClientStatePtr
{
    fn event(
        this: &mut Self,
        _: &zwp_pointer_gesture_swipe_v1::ZwpPointerGestureSwipeV1,
        event: zwp_pointer_gesture_swipe_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let zwp_pointer_gesture_swipe_v1::Event::Begin { fingers, .. } = event else {
            return;
        };
        if fingers < 3 {
            return;
        }
        let client = this.get_client();
        let popups: Vec<_> = client
            .borrow()
            .windows
            .values()
            .filter(|window| window.is_popup())
            .cloned()
            .collect();
        for popup in popups {
            popup.close();
        }
    }
}

/// A pinch on the touchpad, over whatever the pointer was on as it began. That
/// has it to its end, even if the pointer leaves the window.
impl Dispatch<zwp_pointer_gesture_pinch_v1::ZwpPointerGesturePinchV1, ()>
    for WaylandClientStatePtr
{
    fn event(
        this: &mut Self,
        _: &zwp_pointer_gesture_pinch_v1::ZwpPointerGesturePinchV1,
        event: zwp_pointer_gesture_pinch_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_pointer_gesture_pinch_v1::Event;
        let client = this.get_client();
        let mut state = client.borrow_mut();
        if let Event::Begin { .. } = event {
            state.pinching = state
                .mouse_focused_window
                .clone()
                .zip(state.mouse_location)
                .map(|(window, position)| (window, position, 1.));
        }
        let Some((window, position, so_far)) = state.pinching.clone() else {
            return;
        };
        let (scale, delta, phase) = match event {
            Event::Begin { .. } => (1., Point::default(), TouchPhase::Started),
            // Its scale is from where the pinch began.
            Event::Update { dx, dy, scale, .. } => {
                let scale = (scale as f32).max(0.01);
                state.pinching = Some((window.clone(), position, scale));
                let delta = point(px(dx as f32), px(dy as f32));
                (scale / so_far, delta, TouchPhase::Moved)
            }
            Event::End { .. } => {
                state.pinching = None;
                (1., Point::default(), TouchPhase::Ended)
            }
            _ => return,
        };
        let modifiers = state.modifiers;
        drop(state);
        window.handle_input(PlatformInput::Pinch(PinchEvent {
            position,
            scale,
            delta,
            phase,
            modifiers,
        }));
    }
}
delegate_noop!(WaylandClientStatePtr: ignore zxdg_decoration_manager_v1::ZxdgDecorationManagerV1);
delegate_noop!(WaylandClientStatePtr: ignore org_kde_kwin_blur_manager::OrgKdeKwinBlurManager);
delegate_noop!(WaylandClientStatePtr: ignore zwp_text_input_manager_v3::ZwpTextInputManagerV3);
delegate_noop!(WaylandClientStatePtr: ignore org_kde_kwin_blur::OrgKdeKwinBlur);
delegate_noop!(WaylandClientStatePtr: ignore ext_background_effect_manager_v1::ExtBackgroundEffectManagerV1);
delegate_noop!(WaylandClientStatePtr: ignore ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1);
delegate_noop!(WaylandClientStatePtr: ignore wp_viewporter::WpViewporter);
delegate_noop!(WaylandClientStatePtr: ignore wp_viewport::WpViewport);

impl Dispatch<WlCallback, ObjectId> for WaylandClientStatePtr {
    fn event(
        state: &mut WaylandClientStatePtr,
        _: &wl_callback::WlCallback,
        event: wl_callback::Event,
        surface_id: &ObjectId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = state.get_client();
        let mut state = client.borrow_mut();
        let Some(window) = get_window(&mut state, surface_id) else {
            return;
        };
        drop(state);

        if let wl_callback::Event::Done { .. } = event {
            window.frame();
        }
    }
}

pub(super) fn get_window(
    state: &mut RefMut<WaylandClientState>,
    surface_id: &ObjectId,
) -> Option<WaylandWindowStatePtr> {
    state.windows.get(surface_id).cloned()
}

impl Dispatch<wl_surface::WlSurface, ()> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        surface: &wl_surface::WlSurface,
        event: <wl_surface::WlSurface as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let mut state = client.borrow_mut();

        let Some(window) = get_window(&mut state, &surface.id()) else {
            return;
        };
        #[allow(clippy::mutable_key_type)]
        let outputs = state.outputs.clone();
        drop(state);

        window.handle_surface_event(event, outputs);
    }
}

impl Dispatch<wl_output::WlOutput, ()> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        output: &wl_output::WlOutput,
        event: <wl_output::WlOutput as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let mut state = client.borrow_mut();

        // Kept after the first `done`: later events (a new scale, mode or
        // position) change only what they say, applied on their `done`.
        let Some(in_progress_output) = state.in_progress_outputs.get_mut(&output.id()) else {
            return;
        };

        match event {
            wl_output::Event::Scale { factor } => {
                in_progress_output.scale = Some(factor);
            }
            wl_output::Event::Geometry { x, y, .. } => {
                in_progress_output.position = Some(point(DevicePixels(x), DevicePixels(y)))
            }
            wl_output::Event::Mode {
                flags,
                width,
                height,
                refresh,
            } => {
                // Only the current mode: an older compositor lists the
                // others too.
                if let WEnum::Value(flags) = flags
                    && flags.contains(wl_output::Mode::Current)
                {
                    in_progress_output.size =
                        Some(size(DevicePixels(width), DevicePixels(height)));
                    in_progress_output.refresh = refresh;
                }
            }
            wl_output::Event::Done => {
                let Some(complete) = in_progress_output.complete() else {
                    return;
                };
                let id = output.id();
                if state.outputs.get(&id) == Some(&complete) {
                    return;
                }
                let first = state.outputs.insert(id.clone(), complete.clone()).is_none();
                if !first {
                    // The windows on it take its new scale or mode.
                    let windows: Vec<_> = state.windows.values().cloned().collect();
                    drop(state);
                    for window in windows {
                        window.output_changed(&id, Some(&complete));
                    }
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ObjectId> for WaylandClientStatePtr {
    fn event(
        state: &mut Self,
        _: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        surface_id: &ObjectId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = state.get_client();
        let mut state = client.borrow_mut();
        let Some(window) = get_window(&mut state, surface_id) else {
            return;
        };
        drop(state);
        window.handle_xdg_surface_event(event);
    }
}

impl Dispatch<wayland_protocols::xdg::shell::client::xdg_positioner::XdgPositioner, ()>
    for WaylandClientStatePtr
{
    fn event(
        _: &mut Self,
        _: &wayland_protocols::xdg::shell::client::xdg_positioner::XdgPositioner,
        _: wayland_protocols::xdg::shell::client::xdg_positioner::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<wayland_protocols::xdg::shell::client::xdg_popup::XdgPopup, ObjectId>
    for WaylandClientStatePtr
{
    fn event(
        this: &mut Self,
        _: &wayland_protocols::xdg::shell::client::xdg_popup::XdgPopup,
        event: wayland_protocols::xdg::shell::client::xdg_popup::Event,
        surface_id: &ObjectId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let mut state = client.borrow_mut();
        let Some(window) = get_window(&mut state, surface_id) else {
            return;
        };
        drop(state);
        if window.handle_popup_event(event) {
            window.close();
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ObjectId> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: <xdg_toplevel::XdgToplevel as Proxy>::Event,
        surface_id: &ObjectId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let mut state = client.borrow_mut();
        let Some(window) = get_window(&mut state, surface_id) else {
            return;
        };

        drop(state);
        let should_close = window.handle_toplevel_event(event);

        if should_close {
            // The close logic will be handled in drop_window()
            window.close();
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for WaylandClientStatePtr {
    fn event(
        _: &mut Self,
        wm_base: &xdg_wm_base::XdgWmBase,
        event: <xdg_wm_base::XdgWmBase as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm_base.pong(serial);
        }
    }
}

impl Dispatch<xdg_activation_token_v1::XdgActivationTokenV1, ()> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        token: &xdg_activation_token_v1::XdgActivationTokenV1,
        event: <xdg_activation_token_v1::XdgActivationTokenV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let mut state = client.borrow_mut();

        if let xdg_activation_token_v1::Event::Done { token } = event {
            let executor = state.common.background_executor.clone();
            match state.pending_activation.take() {
                Some(PendingActivation::Uri(uri)) => open_uri_internal(executor, &uri, Some(token)),
                Some(PendingActivation::Path(path)) => {
                    reveal_path_internal(executor, path, Some(token))
                }
                Some(PendingActivation::Window(window)) => {
                    let Some(window) = get_window(&mut state, &window) else {
                        return;
                    };
                    let activation = state.globals.activation.as_ref().unwrap();
                    activation.activate(token, &window.surface());
                }
                None => log::error!("activation token received with no pending activation"),
            }
        }

        token.destroy();
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for WaylandClientStatePtr {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        {
            let client = state.get_client();
            let mut state = client.borrow_mut();
            if capabilities.contains(wl_seat::Capability::Keyboard) {
                let keyboard = seat.get_keyboard(qh, ());

                if let Some(text_input) = state.text_input.take() {
                    text_input.destroy();
                }
                state.text_input = state
                    .globals
                    .text_input_manager
                    .as_ref()
                    .map(|text_input_manager| text_input_manager.get_text_input(seat, qh, ()));

                if let Some(wl_keyboard) = &state.wl_keyboard {
                    wl_keyboard.release();
                }

                state.wl_keyboard = Some(keyboard);
            }
            // Touchscreens, read as taps, pans and long presses. A
            // touchscreen that goes away is let go, and asked for anew when
            // one comes back.
            if capabilities.contains(wl_seat::Capability::Touch) {
                if state.wl_touch.is_none() {
                    state.wl_touch = Some(seat.get_touch(qh, ()));
                }
            } else if let Some(touch) = state.wl_touch.take() {
                touch.release();
                touch_lost(&mut state);
            }
            if capabilities.contains(wl_seat::Capability::Pointer) {
                let pointer = seat.get_pointer(qh, ());
                if let Some(device) = state.cursor_shape_device.take() {
                    device.destroy();
                }
                state.cursor_shape_device = state
                    .globals
                    .cursor_shape_manager
                    .as_ref()
                    .map(|cursor_shape_manager| cursor_shape_manager.get_pointer(&pointer, qh, ()));

                if let Some(swipe) = state.swipe_gesture.take() {
                    swipe.destroy();
                }
                state.swipe_gesture = state
                    .globals
                    .pointer_gestures
                    .as_ref()
                    .map(|gestures| gestures.get_swipe_gesture(&pointer, qh, ()));
                if let Some(pinch) = state.pinch_gesture.take() {
                    pinch.destroy();
                }
                state.pinch_gesture = state
                    .globals
                    .pointer_gestures
                    .as_ref()
                    .map(|gestures| gestures.get_pinch_gesture(&pointer, qh, ()));

                pointer_lost(&mut state);
                if let Some(wl_pointer) = &state.wl_pointer {
                    wl_pointer.release();
                }

                state.wl_pointer = Some(pointer);
            }
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let mut state = client.borrow_mut();
        match event {
            wl_keyboard::Event::RepeatInfo { rate, delay } => {
                state.repeat.characters_per_second = rate as u32;
                state.repeat.delay = Duration::from_millis(delay as u64);
            }
            wl_keyboard::Event::Keymap {
                format: WEnum::Value(format),
                fd,
                size,
                ..
            } => {
                if format != wl_keyboard::KeymapFormat::XkbV1 {
                    log::error!("Received keymap format {:?}, expected XkbV1", format);
                    return;
                }
                // Read and compiled in Rust (kbvm), not libxkbcommon.
                let text = {
                    use std::os::unix::fs::FileExt;
                    let file = std::fs::File::from(fd);
                    let mut text = vec![0; size as usize];
                    match file.read_exact_at(&mut text, 0) {
                        Ok(()) => text,
                        Err(error) => {
                            log::error!("Couldn't read the keymap: {error}");
                            return;
                        }
                    }
                };
                state.keymap_state = Some(xkb::State::from_text(text));
                // The locale stays as it is, whatever the keymap.
                match &mut state.compose_state {
                    Some(compose) => compose.reset(),
                    compose => *compose = Some(xkb::Compose::from_locale()),
                }
                drop(state);

                this.handle_keyboard_layout_change();
            }
            wl_keyboard::Event::Enter { surface, .. } => {
                state.keyboard_focused_window = get_window(&mut state, &surface.id());
                state.enter_token = Some(());

                if let Some(window) = state.keyboard_focused_window.clone() {
                    drop(state);
                    window.set_focused(true);
                }
            }
            wl_keyboard::Event::Leave { surface, .. } => {
                let keyboard_focused_window = get_window(&mut state, &surface.id());
                state.keyboard_focused_window = None;
                state.enter_token.take();
                // Prevent keyboard events from repeating after opening e.g. a file chooser and closing it quickly
                state.repeat.current_id += 1;

                if let Some(window) = keyboard_focused_window {
                    if let Some(ref mut compose) = state.compose_state {
                        compose.reset();
                    }
                    state.pre_edit_text.take();
                    drop(state);
                    window.handle_ime(ImeInput::DeleteText);
                    window.set_focused(false);
                }
            }
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                let focused_window = state.keyboard_focused_window.clone();

                // None until a keymap arrives that can be read.
                let Some(keymap_state) = state.keymap_state.as_mut() else {
                    return;
                };
                let old_layout = keymap_state.layout();
                keymap_state.update_mask(mods_depressed, mods_latched, mods_locked, group);
                let modifiers = modifiers_from_xkb(keymap_state);
                let capslock = capslock_from_xkb(keymap_state);
                state.modifiers = modifiers;
                state.capslock = capslock;

                let input = PlatformInput::ModifiersChanged(ModifiersChangedEvent {
                    modifiers: state.modifiers,
                    capslock: state.capslock,
                    masks: ModifierMasks {
                        held: mods_depressed,
                        latched: mods_latched,
                        locked: mods_locked,
                        layout: group,
                    },
                });
                drop(state);

                if let Some(focused_window) = focused_window {
                    focused_window.handle_input(input);
                }

                if group != old_layout {
                    this.handle_keyboard_layout_change();
                }
            }
            wl_keyboard::Event::Key {
                serial,
                key,
                state: WEnum::Value(key_state),
                ..
            } => {
                state.serial_tracker.update(SerialKind::KeyPress, serial);
                state.touch_pressed = false;

                let focused_window = state.keyboard_focused_window.clone();
                let Some(focused_window) = focused_window else {
                    return;
                };

                let Some(keymap_state) = state.keymap_state.as_ref() else {
                    return;
                };
                let keycode = Keycode::from(key + MIN_KEYCODE);
                let keysym = keymap_state.key_get_one_sym(keycode);

                match key_state {
                    wl_keyboard::KeyState::Pressed if !keysym.is_modifier() => {
                        let mut keystroke =
                            keystroke_from_xkb(keymap_state, state.modifiers, keycode);
                        if let Some(mut compose) = state.compose_state.take() {
                            compose.feed(keysym);
                            match compose.status() {
                                xkb::Status::Composing => {
                                    keystroke.key_char = None;
                                    state.pre_edit_text =
                                        compose.utf8().or(underlying_dead_key(keysym));
                                    let pre_edit =
                                        state.pre_edit_text.clone().unwrap_or(String::default());
                                    drop(state);
                                    focused_window.handle_ime(ImeInput::SetMarkedText(pre_edit));
                                    state = client.borrow_mut();
                                }

                                xkb::Status::Composed => {
                                    state.pre_edit_text.take();
                                    keystroke.key_char = compose.utf8();
                                    if let Some(keysym) = compose.keysym() {
                                        keystroke.key = xkb::keysym_get_name(keysym);
                                    }
                                }
                                xkb::Status::Cancelled => {
                                    let pre_edit = state.pre_edit_text.take();
                                    let new_pre_edit = underlying_dead_key(keysym);
                                    state.pre_edit_text = new_pre_edit.clone();
                                    drop(state);
                                    if let Some(pre_edit) = pre_edit {
                                        focused_window.handle_ime(ImeInput::InsertText(pre_edit));
                                    }
                                    if let Some(current_key) = new_pre_edit {
                                        focused_window
                                            .handle_ime(ImeInput::SetMarkedText(current_key));
                                    }
                                    compose.feed(keysym);
                                    state = client.borrow_mut();
                                }
                                _ => {}
                            }
                            state.compose_state = Some(compose);
                        }
                        let input = PlatformInput::KeyDown(KeyDownEvent {
                            keystroke: keystroke.clone(),
                            is_held: false,
                            keycode: Some(keycode.raw()),
                        });

                        state.repeat.current_id += 1;
                        state.repeat.current_keycode = Some(keycode);

                        let rate = state.repeat.characters_per_second;
                        let id = state.repeat.current_id;
                        state
                            .loop_handle
                            .insert_source(Timer::from_duration(state.repeat.delay), {
                                let input = PlatformInput::KeyDown(KeyDownEvent {
                                    keystroke,
                                    is_held: true,
                                    keycode: Some(keycode.raw()),
                                });
                                move |_event, _metadata, this| {
                                    let client = this.get_client();
                                    let state = client.borrow_mut();
                                    let is_repeating = id == state.repeat.current_id
                                        && state.repeat.current_keycode.is_some()
                                        && state.keyboard_focused_window.is_some();

                                    if !is_repeating || rate == 0 {
                                        return TimeoutAction::Drop;
                                    }

                                    let focused_window =
                                        state.keyboard_focused_window.as_ref().unwrap().clone();

                                    drop(state);
                                    focused_window.handle_input(input.clone());

                                    TimeoutAction::ToDuration(Duration::from_secs(1) / rate)
                                }
                            })
                            .unwrap();

                        drop(state);
                        focused_window.handle_input(input);
                    }
                    wl_keyboard::KeyState::Released if !keysym.is_modifier() => {
                        let input = PlatformInput::KeyUp(KeyUpEvent {
                            keystroke: keystroke_from_xkb(keymap_state, state.modifiers, keycode),
                            keycode: Some(keycode.raw()),
                        });

                        if state.repeat.current_keycode == Some(keycode) {
                            state.repeat.current_keycode = None;
                        }

                        drop(state);
                        focused_window.handle_input(input);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<zwp_text_input_v3::ZwpTextInputV3, ()> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        text_input: &zwp_text_input_v3::ZwpTextInputV3,
        event: <zwp_text_input_v3::ZwpTextInputV3 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let mut state = client.borrow_mut();
        match event {
            zwp_text_input_v3::Event::Enter { .. } => {
                drop(state);
                this.enable_ime();
            }
            zwp_text_input_v3::Event::Leave { .. } => {
                drop(state);
                this.disable_ime();
            }
            zwp_text_input_v3::Event::CommitString { text } => {
                state.composing = false;
                let Some(window) = state.keyboard_focused_window.clone() else {
                    return;
                };

                if let Some(commit_text) = text {
                    drop(state);
                    // IBus Intercepts keys like `a`, `b`, but those keys are needed for vim mode.
                    // We should only send ASCII characters to Zed, otherwise a user could remap a letter like `か` or `相`.
                    if commit_text.len() == 1 {
                        window.handle_input(PlatformInput::KeyDown(KeyDownEvent {
                            keystroke: Keystroke {
                                modifiers: Modifiers::default(),
                                key: commit_text.clone(),
                                key_char: Some(commit_text),
                            },
                            is_held: false,
                            keycode: None,
                        }));
                    } else {
                        window.handle_ime(ImeInput::InsertText(commit_text));
                    }
                }
            }
            zwp_text_input_v3::Event::PreeditString { text, .. } => {
                state.composing = true;
                state.ime_pre_edit = text;
            }
            zwp_text_input_v3::Event::Done { serial } => {
                let last_serial = state.serial_tracker.get(SerialKind::InputMethod);
                state.serial_tracker.update(SerialKind::InputMethod, serial);
                let Some(window) = state.keyboard_focused_window.clone() else {
                    return;
                };

                if let Some(text) = state.ime_pre_edit.take() {
                    drop(state);
                    window.handle_ime(ImeInput::SetMarkedText(text));
                    if let Some(area) = window.get_ime_area() {
                        text_input.set_cursor_rectangle(
                            area.origin.x.as_f32() as i32,
                            area.origin.y.as_f32() as i32,
                            area.size.width.as_f32() as i32,
                            area.size.height.as_f32() as i32,
                        );
                        if last_serial == serial {
                            text_input.commit();
                        }
                    }
                } else {
                    state.composing = false;
                    drop(state);
                    window.handle_ime(ImeInput::DeleteText);
                }
            }
            _ => {}
        }
    }
}

fn linux_button_to_mouse_button(button: u32) -> Option<MouseButton> {
    // These values are coming from <linux/input-event-codes.h>.
    const BTN_LEFT: u32 = 0x110;
    const BTN_RIGHT: u32 = 0x111;
    const BTN_MIDDLE: u32 = 0x112;
    const BTN_SIDE: u32 = 0x113;
    const BTN_EXTRA: u32 = 0x114;
    const BTN_FORWARD: u32 = 0x115;
    const BTN_BACK: u32 = 0x116;

    Some(match button {
        BTN_LEFT => MouseButton::Left,
        BTN_RIGHT => MouseButton::Right,
        BTN_MIDDLE => MouseButton::Middle,
        BTN_BACK | BTN_SIDE => MouseButton::Navigate(NavigationDirection::Back),
        BTN_FORWARD | BTN_EXTRA => MouseButton::Navigate(NavigationDirection::Forward),
        _ => return None,
    })
}

/// What a timer set as a finger went down reads it as, if it's still there.
fn touch_after(
    state: &WaylandClientState,
    wait: Duration,
    read: fn(&mut Touch, Instant) -> Option<Gesture>,
) {
    state
        .loop_handle
        .insert_source(Timer::from_duration(wait), move |_, _, this| {
            let client = this.get_client();
            let mut state = client.borrow_mut();
            let gesture = read(&mut state.touch, Instant::now());
            let window = state.touch_window.clone();
            let modifiers = state.modifiers;
            drop(state);
            if let (Some(gesture), Some(window)) = (gesture, window) {
                touch_act(&client, &window, gesture, modifiers);
            }
            TimeoutAction::Drop
        })
        .ok();
}

/// The touchscreen went away: lets go of what a finger was doing, once
/// `state` is free.
fn touch_lost(state: &mut WaylandClientState) {
    let gesture = state.touch.cancel();
    if let (Some(gesture), Some(window)) = (gesture, state.touch_window.take()) {
        let modifiers = state.modifiers;
        state
            .loop_handle
            .insert_idle(move |_| {
                touch_gesture(&window, gesture, modifiers);
            });
    }
}

/// Gives `window` a touch `gesture`, and tells the finger what came of it.
fn touch_act(
    client: &Rc<RefCell<WaylandClientState>>,
    window: &WaylandWindowStatePtr,
    gesture: Gesture,
    modifiers: Modifiers,
) {
    let taken = touch_gesture(window, gesture, modifiers);
    match gesture {
        Gesture::Hold { .. } | Gesture::Touch { .. } if taken => client.borrow_mut().touch.grab(),
        Gesture::Pull { .. } if !taken => client.borrow_mut().touch.let_go(),
        Gesture::Pinch {
            phase: TouchPhase::Started,
            ..
        } if !taken => client.borrow_mut().touch.unpinch(),
        Gesture::ContextMenu { .. } if !taken => client.borrow_mut().touch.nothing_opened(),
        _ => {}
    }
}

/// A touch gesture, given to `window` as the pointer input it means. Whether
/// something was there to pick up, came with the finger, or opened.
pub(super) fn touch_gesture(
    window: &WaylandWindowStatePtr,
    gesture: Gesture,
    modifiers: Modifiers,
) -> bool {
    let at = |position| {
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: None,
            modifiers,
        })
    };
    let drag = |position| {
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            modifiers,
        })
    };
    let hold = |position, phase| PlatformInput::TouchHold(TouchHoldEvent { position, phase });
    let press = |position, button, click_count| {
        [
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position,
                modifiers,
                click_count,
                first_mouse: false,
            }),
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position,
                modifiers,
                click_count,
            }),
        ]
    };
    let scroll = |position, delta, touch_phase| {
        PlatformInput::ScrollWheel(ScrollWheelEvent {
            position,
            delta: ScrollDelta::Pixels(delta),
            modifiers,
            touch_phase,
        })
    };
    // A finger leaves nothing hovered: the pointer Skaera follows is taken off
    // the window.
    let away = point(px(-10000.), px(-10000.));
    let leave = || {
        window.handle_input(at(away));
        window.handle_input(PlatformInput::MouseExited(MouseExitEvent {
            position: away,
            pressed_button: None,
            modifiers,
        }));
    };
    match gesture {
        Gesture::Click { position, count } => {
            window.handle_input(at(position));
            for input in press(position, MouseButton::Left, count) {
                window.handle_input(input);
            }
            leave();
        }
        Gesture::Scroll { position, delta } => {
            window.handle_input(scroll(position, delta, TouchPhase::Moved));
            // What goes by under the finger doesn't light.
            window.handle_input(PlatformInput::MouseExited(MouseExitEvent {
                position,
                pressed_button: None,
                modifiers,
            }));
        }
        Gesture::Lift { position } => {
            window.handle_input(scroll(position, Point::default(), TouchPhase::Ended));
            leave();
        }
        Gesture::Touch { position } => {
            return window.handle_input(hold(position, TouchHold::Touched));
        }
        Gesture::Rest { position } => {
            window.handle_input(at(position));
            window.handle_input(hold(position, TouchHold::Rested));
        }
        Gesture::Leave => leave(),
        Gesture::Pinch {
            position,
            delta,
            scale,
            phase,
        } => {
            let taken = window.handle_input(PlatformInput::Pinch(PinchEvent {
                position,
                scale,
                delta,
                phase,
                modifiers,
            }));
            // Nor does what's under a pinch.
            window.handle_input(PlatformInput::MouseExited(MouseExitEvent {
                position,
                pressed_button: None,
                modifiers,
            }));
            return taken;
        }
        Gesture::Hold { position } => {
            return window.handle_input(hold(position, TouchHold::Held));
        }
        Gesture::Pull { start, position } => {
            window.handle_input(hold(start, TouchHold::Pulled));
            window.handle_input(at(start));
            let [down, _] = press(start, MouseButton::Left, 1);
            window.handle_input(down);
            if window.handle_input(drag(position)) {
                return true;
            }
            // Nothing came: let go where there's nothing to click.
            let [_, up] = press(away, MouseButton::Left, 1);
            window.handle_input(drag(away));
            window.handle_input(up);
            leave();
        }
        Gesture::Drag { position } => {
            window.handle_input(drag(position));
        }
        Gesture::Drop { position } => {
            let [_, up] = press(position, MouseButton::Left, 1);
            window.handle_input(up);
            leave();
        }
        Gesture::Abandon => {
            let [_, up] = press(away, MouseButton::Left, 1);
            window.handle_input(drag(away));
            window.handle_input(up);
            leave();
        }
        Gesture::ContextMenu { position } => {
            window.handle_input(at(position));
            // A menu takes the press that opens it.
            let [down, up] = press(position, MouseButton::Right, 1);
            let opened = !window.give_input(down).propagate;
            window.handle_input(up);
            if opened {
                window.handle_input(hold(position, TouchHold::Opened));
            }
            return opened;
        }
    }
    false
}

impl Dispatch<wl_touch::WlTouch, ()> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        _: &wl_touch::WlTouch,
        event: wl_touch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let mut state = client.borrow_mut();
        let now = Instant::now();
        let gesture = match event {
            wl_touch::Event::Down {
                serial,
                surface,
                id,
                x,
                y,
                ..
            } => {
                let position = point(px(x as f32), px(y as f32));
                if !state.touch.down(id, position, now) {
                    let gesture = state.touch.second(id, position);
                    let window = state.touch_window.clone();
                    let modifiers = state.modifiers;
                    drop(state);
                    if let (Some(gesture), Some(window)) = (gesture, window) {
                        touch_act(&client, &window, gesture, modifiers);
                        // What the first was scrolling is let go, and stops.
                        let from = client.borrow().touch.scrolled_from();
                        if let Some(position) = from {
                            for touch_phase in [TouchPhase::Ended, TouchPhase::Started] {
                                window.handle_input(PlatformInput::ScrollWheel(ScrollWheelEvent {
                                    position,
                                    delta: ScrollDelta::Pixels(Point::default()),
                                    modifiers,
                                    touch_phase,
                                }));
                            }
                        }
                    }
                    return;
                }
                // Popups and window moves take the touch as a press.
                state.serial_tracker.update(SerialKind::MousePress, serial);
                state.touch_pressed = true;
                state.touch_window = get_window(&mut state, &surface.id());
                touch_after(&state, touch::REST, Touch::rest);
                touch_after(&state, touch::HOLD, Touch::hold);
                // Still down and still after a while: the context menu.
                touch_after(&state, touch::LONG_PRESS, Touch::long_press);
                let window = state.touch_window.clone();
                let modifiers = state.modifiers;
                drop(state);
                // Said first, so what's still moving stops under it; what
                // stopped takes the touch for itself, and it's no tap.
                let began = PlatformInput::ScrollWheel(ScrollWheelEvent {
                    position,
                    delta: ScrollDelta::Pixels(Point::default()),
                    modifiers,
                    touch_phase: TouchPhase::Started,
                });
                if let Some(window) = window {
                    if window.handle_input(began) {
                        client.borrow_mut().touch.caught();
                    } else {
                        touch_act(&client, &window, Gesture::Touch { position }, modifiers);
                    }
                }
                return;
            }
            wl_touch::Event::Motion { id, x, y, .. } => {
                state.touch.motion(id, point(px(x as f32), px(y as f32)))
            }
            wl_touch::Event::Up { id, .. } => state.touch.up(id, now),
            wl_touch::Event::Cancel => state.touch.cancel(),
            _ => None,
        };
        let window = state.touch_window.clone();
        let modifiers = state.modifiers;
        drop(state);
        if let (Some(gesture), Some(window)) = (gesture, window) {
            touch_act(&client, &window, gesture, modifiers);
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        wl_pointer: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let mut state = client.borrow_mut();

        match event {
            wl_pointer::Event::Enter {
                serial,
                surface,
                surface_x,
                surface_y,
                ..
            } => {
                state.serial_tracker.update(SerialKind::MouseEnter, serial);
                state.mouse_location = Some(point(px(surface_x as f32), px(surface_y as f32)));
                state.button_pressed = None;

                if let Some(window) = get_window(&mut state, &surface.id()) {
                    state.mouse_focused_window = Some(window.clone());

                    if state.enter_token.is_some() {
                        state.enter_token = None;
                    }
                    if let Some(style) = state.cursor_style {
                        if let CursorStyle::None = style {
                            let wl_pointer = state
                                .wl_pointer
                                .clone()
                                .expect("window is focused by pointer");
                            wl_pointer.set_cursor(serial, None, 0, 0);
                        } else if let Some(cursor_shape_device) = &state.cursor_shape_device {
                            cursor_shape_device.set_shape(serial, cursor_shape(style));
                        } else {
                            let scale = window.primary_output_scale();
                            state.cursor.set_icon(
                                wl_pointer,
                                serial,
                                cursor_icon_names(style),
                                scale,
                            );
                        }
                    }
                    drop(state);
                    window.set_hovered(true);
                }
            }
            wl_pointer::Event::Leave { .. } => {
                if let Some(focused_window) = state.mouse_focused_window.clone() {
                    let input = PlatformInput::MouseExited(MouseExitEvent {
                        position: state.mouse_location.unwrap(),
                        pressed_button: state.button_pressed,
                        modifiers: state.modifiers,
                    });
                    // A finger going down takes the pointer off the window.
                    // Said as it is, that read as the finger going, and what
                    // it held was let go. The finger says when it goes.
                    let fingered = state.touch.following()
                        && state
                            .touch_window
                            .as_ref()
                            .is_some_and(|window| window.ptr_eq(&focused_window));
                    state.mouse_focused_window = None;
                    state.mouse_location = None;
                    state.button_pressed = None;

                    drop(state);
                    if !fingered {
                        focused_window.handle_input(input);
                    }
                    focused_window.set_hovered(false);
                }
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                if state.mouse_focused_window.is_none() {
                    return;
                }
                state.mouse_location = Some(point(px(surface_x as f32), px(surface_y as f32)));

                if let Some(window) = state.mouse_focused_window.clone() {
                    if state
                        .keyboard_focused_window
                        .as_ref()
                        .is_some_and(|keyboard_window| window.ptr_eq(keyboard_window))
                    {
                        state.enter_token = None;
                    }
                    let input = PlatformInput::MouseMove(MouseMoveEvent {
                        position: state.mouse_location.unwrap(),
                        pressed_button: state.button_pressed,
                        modifiers: state.modifiers,
                    });
                    drop(state);
                    window.handle_input(input);
                }
            }
            wl_pointer::Event::Button {
                serial,
                button,
                state: WEnum::Value(button_state),
                ..
            } => {
                state.serial_tracker.update(SerialKind::MousePress, serial);
                state.touch_pressed = false;
                let button = linux_button_to_mouse_button(button);
                let Some(button) = button else { return };
                if state.mouse_focused_window.is_none() {
                    return;
                }
                match button_state {
                    wl_pointer::ButtonState::Pressed => {
                        if let Some(window) = state.keyboard_focused_window.clone() {
                            if state.composing && state.text_input.is_some() {
                                drop(state);
                                // text_input_v3 don't have something like a reset function
                                this.disable_ime();
                                this.enable_ime();
                                window.handle_ime(ImeInput::UnmarkText);
                                state = client.borrow_mut();
                            } else if let (Some(text), Some(compose)) =
                                (state.pre_edit_text.take(), state.compose_state.as_mut())
                            {
                                compose.reset();
                                drop(state);
                                window.handle_ime(ImeInput::InsertText(text));
                                state = client.borrow_mut();
                            }
                        }
                        let click_elapsed = state.click.last_click.elapsed();

                        if click_elapsed < DOUBLE_CLICK_INTERVAL
                            && state
                                .click
                                .last_mouse_button
                                .is_some_and(|prev_button| prev_button == button)
                            && is_within_click_distance(
                                state.click.last_location,
                                state.mouse_location.unwrap(),
                            )
                        {
                            state.click.current_count += 1;
                        } else {
                            state.click.current_count = 1;
                        }

                        state.click.last_click = Instant::now();
                        state.click.last_mouse_button = Some(button);
                        state.click.last_location = state.mouse_location.unwrap();

                        state.button_pressed = Some(button);

                        if let Some(window) = state.mouse_focused_window.clone() {
                            let input = PlatformInput::MouseDown(MouseDownEvent {
                                button,
                                position: state.mouse_location.unwrap(),
                                modifiers: state.modifiers,
                                click_count: state.click.current_count,
                                first_mouse: state.enter_token.take().is_some(),
                            });
                            drop(state);
                            window.handle_input(input);
                        }
                    }
                    wl_pointer::ButtonState::Released => {
                        state.button_pressed = None;

                        if let Some(window) = state.mouse_focused_window.clone() {
                            let input = PlatformInput::MouseUp(MouseUpEvent {
                                button,
                                position: state.mouse_location.unwrap(),
                                modifiers: state.modifiers,
                                click_count: state.click.current_count,
                            });
                            drop(state);
                            window.handle_input(input);
                        }
                    }
                    _ => {}
                }
            }

            // Axis Events
            wl_pointer::Event::AxisSource {
                axis_source: WEnum::Value(axis_source),
            } => {
                state.axis_source = axis_source;
            }
            wl_pointer::Event::Axis {
                axis: WEnum::Value(axis),
                value,
                ..
            } => {
                if state.axis_source == AxisSource::Wheel {
                    return;
                }
                let axis = if state.modifiers.shift {
                    wl_pointer::Axis::HorizontalScroll
                } else {
                    axis
                };
                let axis_modifier = match axis {
                    wl_pointer::Axis::VerticalScroll => state.vertical_modifier,
                    wl_pointer::Axis::HorizontalScroll => state.horizontal_modifier,
                    _ => 1.0,
                };
                state.scroll_event_received = true;
                let scroll_delta = state
                    .continuous_scroll_delta
                    .get_or_insert(point(px(0.0), px(0.0)));
                let modifier = 3.0;
                match axis {
                    wl_pointer::Axis::VerticalScroll => {
                        scroll_delta.y += px(value as f32 * modifier * axis_modifier);
                    }
                    wl_pointer::Axis::HorizontalScroll => {
                        scroll_delta.x += px(value as f32 * modifier * axis_modifier);
                    }
                    _ => unreachable!(),
                }
            }
            wl_pointer::Event::AxisDiscrete {
                axis: WEnum::Value(axis),
                discrete,
            } => {
                state.scroll_event_received = true;
                let axis = if state.modifiers.shift {
                    wl_pointer::Axis::HorizontalScroll
                } else {
                    axis
                };
                let axis_modifier = match axis {
                    wl_pointer::Axis::VerticalScroll => state.vertical_modifier,
                    wl_pointer::Axis::HorizontalScroll => state.horizontal_modifier,
                    _ => 1.0,
                };

                let scroll_delta = state.discrete_scroll_delta.get_or_insert(point(0.0, 0.0));
                match axis {
                    wl_pointer::Axis::VerticalScroll => {
                        scroll_delta.y += discrete as f32 * axis_modifier * SCROLL_LINES;
                    }
                    wl_pointer::Axis::HorizontalScroll => {
                        scroll_delta.x += discrete as f32 * axis_modifier * SCROLL_LINES;
                    }
                    _ => unreachable!(),
                }
            }
            wl_pointer::Event::AxisValue120 {
                axis: WEnum::Value(axis),
                value120,
            } => {
                state.scroll_event_received = true;
                let axis = if state.modifiers.shift {
                    wl_pointer::Axis::HorizontalScroll
                } else {
                    axis
                };
                let axis_modifier = match axis {
                    wl_pointer::Axis::VerticalScroll => state.vertical_modifier,
                    wl_pointer::Axis::HorizontalScroll => state.horizontal_modifier,
                    _ => unreachable!(),
                };

                let scroll_delta = state.discrete_scroll_delta.get_or_insert(point(0.0, 0.0));
                let wheel_percent = value120 as f32 / 120.0;
                match axis {
                    wl_pointer::Axis::VerticalScroll => {
                        scroll_delta.y += wheel_percent * axis_modifier * SCROLL_LINES;
                    }
                    wl_pointer::Axis::HorizontalScroll => {
                        scroll_delta.x += wheel_percent * axis_modifier * SCROLL_LINES;
                    }
                    _ => unreachable!(),
                }
            }
            // The fingers lifting off a touchpad: the content flings on
            // (the core's `wheel_motion`). Only a finger's scrolling is
            // kinetic, as in GTK.
            wl_pointer::Event::AxisStop { .. } => {
                if state.axis_source == AxisSource::Finger {
                    state.axis_stopped = true;
                    state.scroll_event_received = true;
                }
            }
            wl_pointer::Event::Frame => {
                if state.scroll_event_received {
                    state.scroll_event_received = false;
                    let continuous = state.continuous_scroll_delta.take();
                    let discrete = state.discrete_scroll_delta.take();
                    let stopped = std::mem::take(&mut state.axis_stopped);
                    if stopped && continuous.is_none() {
                        if let Some(window) = state.mouse_focused_window.clone() {
                            let input = PlatformInput::ScrollWheel(ScrollWheelEvent {
                                position: state.mouse_location.unwrap_or_default(),
                                delta: ScrollDelta::Pixels(point(px(0.), px(0.))),
                                modifiers: state.modifiers,
                                touch_phase: TouchPhase::Ended,
                            });
                            drop(state);
                            window.handle_input(input);
                        }
                    } else if let Some(continuous) = continuous {
                        if let Some(window) = state.mouse_focused_window.clone() {
                            let input = PlatformInput::ScrollWheel(ScrollWheelEvent {
                                position: state.mouse_location.unwrap(),
                                delta: ScrollDelta::Pixels(continuous),
                                modifiers: state.modifiers,
                                touch_phase: TouchPhase::Moved,
                            });
                            drop(state);
                            window.handle_input(input);
                        }
                    } else if let Some(discrete) = discrete
                        && let Some(window) = state.mouse_focused_window.clone()
                    {
                        let input = PlatformInput::ScrollWheel(ScrollWheelEvent {
                            position: state.mouse_location.unwrap(),
                            delta: ScrollDelta::Lines(discrete),
                            modifiers: state.modifiers,
                            touch_phase: TouchPhase::Moved,
                        });
                        drop(state);
                        window.handle_input(input);
                    }
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wp_fractional_scale_v1::WpFractionalScaleV1, ObjectId> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        _: &wp_fractional_scale_v1::WpFractionalScaleV1,
        event: <wp_fractional_scale_v1::WpFractionalScaleV1 as Proxy>::Event,
        surface_id: &ObjectId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let mut state = client.borrow_mut();

        let Some(window) = get_window(&mut state, surface_id) else {
            return;
        };

        drop(state);
        window.handle_fractional_scale_event(event);
    }
}

impl Dispatch<zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1, ObjectId>
    for WaylandClientStatePtr
{
    fn event(
        this: &mut Self,
        _: &zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1,
        event: zxdg_toplevel_decoration_v1::Event,
        surface_id: &ObjectId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let mut state = client.borrow_mut();
        let Some(window) = get_window(&mut state, surface_id) else {
            return;
        };

        drop(state);
        window.handle_toplevel_decoration_event(event);
    }
}

impl Dispatch<wl_data_device::WlDataDevice, ()> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        _: &wl_data_device::WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        // A window's drag, not the files' below.
        let ours = match &event {
            wl_data_device::Event::Enter {
                serial,
                surface,
                x,
                y,
                id: Some(offer),
            } => {
                let position = Point::new((*x).into(), (*y).into());
                window_drag::enter(&client, surface, (*serial, position), offer)
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                window_drag::motion(&client, Point::new((*x).into(), (*y).into()))
            }
            wl_data_device::Event::Leave => window_drag::leave(&client, false),
            wl_data_device::Event::Drop => window_drag::leave(&client, true),
            _ => false,
        };
        if ours {
            return;
        }
        let mut state = client.borrow_mut();

        match event {
            // Clipboard
            wl_data_device::Event::DataOffer { id: data_offer } => {
                state.data_offers.push(DataOffer::new(data_offer));
                if state.data_offers.len() > 2 {
                    // At most we store a clipboard offer and a drag and drop offer.
                    state.data_offers.remove(0).inner.destroy();
                }
            }
            wl_data_device::Event::Selection { id: data_offer } => {
                if let Some(offer) = data_offer {
                    let offer = state
                        .data_offers
                        .iter()
                        .find(|wrapper| wrapper.inner.id() == offer.id());
                    let offer = offer.cloned();
                    state.clipboard.set_offer(offer);
                } else {
                    state.clipboard.set_offer(None);
                }
            }

            // Drag and drop
            wl_data_device::Event::Enter {
                serial,
                surface,
                x,
                y,
                id: data_offer,
            } => {
                state.serial_tracker.update(SerialKind::DataDevice, serial);
                if let Some(data_offer) = data_offer {
                    let Some(drag_window) = get_window(&mut state, &surface.id()) else {
                        return;
                    };

                    if !state
                        .data_offers
                        .iter()
                        .any(|o| o.inner == data_offer && o.has_mime_type(FILE_LIST_MIME_TYPE))
                    {
                        data_offer.accept(serial, None);
                        return;
                    }
                    state.drag.serial = serial;
                    state.drag.accepting = false;
                    set_drop_acceptance(&mut state, &data_offer);

                    let (fd, write) = std::io::pipe().unwrap();
                    data_offer.receive(FILE_LIST_MIME_TYPE.to_string(), unsafe {
                        BorrowedFd::borrow_raw(write.as_raw_fd())
                    });
                    drop(write);

                    if let Some(old) = state.drag.data_offer.take() {
                        state.data_offers.retain(|o| o.inner != old);
                        old.destroy();
                    }
                    state.drag.data_offer = Some(data_offer.clone());
                    state.drag.window = Some(drag_window.clone());
                    state.drag.position = Point::new(x.into(), y.into());
                    state.drag.ready = false;
                    state.drag.drop_pending = false;
                    let read_task = state.common.background_executor.spawn(async {
                        let buffer = unsafe { read_fd(fd.into(), crate::ReadLimits::BACKGROUND)? };
                        let text = String::from_utf8(buffer)?;
                        anyhow::Ok(text)
                    });

                    let this = this.clone();
                    state
                        .common
                        .foreground_executor
                        .spawn(async move {
                            let result = read_task.await.and_then(|file_list| {
                                if file_list.len() > 1024 * 1024 {
                                    anyhow::bail!("File offer exceeds byte budget");
                                }
                                let mut paths = Vec::new();
                                for line in file_list
                                    .lines()
                                    .filter(|l| !l.is_empty() && !l.starts_with('#'))
                                {
                                    if paths.len() == 1024 {
                                        anyhow::bail!("File offer exceeds item budget");
                                    }
                                    let path = skaera_portal::uri::to_path(line)
                                        .context("Only local file URIs are supported")?;
                                    paths.push(path);
                                }
                                if paths.is_empty() {
                                    anyhow::bail!("Empty file offer");
                                }
                                Ok(paths)
                            });
                            let client = this.get_client();
                            let mut state = client.borrow_mut();
                            // Leave/new Enter invalidates the in-flight URI read.
                            if state.drag.data_offer.as_ref() != Some(&data_offer) {
                                return;
                            }
                            let paths = match result {
                                Ok(paths) => paths,
                                Err(err) => {
                                    log::error!("file offer rejected: {err}");
                                    state.drag.data_offer.take();
                                    state.data_offers.retain(|o| o.inner != data_offer);
                                    data_offer.destroy();
                                    state.drag.window = None;
                                    drop(state);
                                    drag_window.handle_input(PlatformInput::FileDrop(
                                        FileDropEvent::Exited,
                                    ));
                                    return;
                                }
                            };
                            let position = state.drag.position;
                            state.drag.ready = true;
                            let submit = state.drag.drop_pending;
                            if submit {
                                data_offer.finish();
                                state.data_offers.retain(|o| o.inner != data_offer);
                                data_offer.destroy();
                                state.drag.data_offer = None;
                                state.drag.window = None;
                            }
                            drop(state);
                            drag_window.handle_input(PlatformInput::FileDrop(
                                FileDropEvent::Entered {
                                    position,
                                    paths: paths.into_iter().collect(),
                                },
                            ));
                            if submit {
                                drag_window.handle_input(PlatformInput::FileDrop(
                                    FileDropEvent::Submit { position },
                                ));
                            }
                        })
                        .detach();
                }
            }
            wl_data_device::Event::Motion { x, y, .. } => {
                let Some(drag_window) = state.drag.window.clone() else {
                    return;
                };
                let position = Point::new(x.into(), y.into());
                state.drag.position = position;
                if !state.drag.ready {
                    return;
                }

                let input = PlatformInput::FileDrop(FileDropEvent::Pending { position });
                drop(state);
                drag_window.handle_input(input);
            }
            wl_data_device::Event::Leave => {
                if state.drag.drop_pending {
                    return;
                }
                let Some(drag_window) = state.drag.window.clone() else {
                    return;
                };
                let data_offer = state.drag.data_offer.clone().unwrap();
                state.data_offers.retain(|o| o.inner != data_offer);
                data_offer.destroy();

                state.drag.data_offer = None;
                state.drag.window = None;

                let input = PlatformInput::FileDrop(FileDropEvent::Exited {});
                drop(state);
                drag_window.handle_input(input);
            }
            wl_data_device::Event::Drop => {
                if !state.drag.ready && state.drag.window.is_some() {
                    state.drag.drop_pending = true;
                    return;
                }
                let Some(drag_window) = state.drag.window.clone() else {
                    return;
                };
                let data_offer = state.drag.data_offer.clone().unwrap();
                data_offer.finish();
                state.data_offers.retain(|o| o.inner != data_offer);
                data_offer.destroy();

                state.drag.data_offer = None;
                state.drag.window = None;

                let input = PlatformInput::FileDrop(FileDropEvent::Submit {
                    position: state.drag.position,
                });
                drop(state);
                drag_window.handle_input(input);
            }
            _ => {}
        }
    }

    event_created_child!(WaylandClientStatePtr, wl_data_device::WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (wl_data_offer::WlDataOffer, ()),
    ]);
}

impl Dispatch<wl_data_offer::WlDataOffer, ()> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        data_offer: &wl_data_offer::WlDataOffer,
        event: wl_data_offer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let mut state = client.borrow_mut();

        if let wl_data_offer::Event::Offer { mime_type } = event {
            // Clipboard
            if let Some(offer) = state
                .data_offers
                .iter_mut()
                .find(|wrapper| wrapper.inner.id() == data_offer.id())
            {
                offer.add_mime_type(mime_type);
            }
        }
    }
}

impl Dispatch<wl_data_source::WlDataSource, ()> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        data_source: &wl_data_source::WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        if window_drag::source_event(&client, data_source, &event) {
            return;
        }
        let mut state = client.borrow_mut();

        if state
            .native_drag
            .as_ref()
            .is_some_and(|d| d.source == *data_source)
        {
            match event {
                wl_data_source::Event::Send { mime_type, fd } => {
                    if mime_type == "application/vnd.portal.filetransfer" {
                        let drag = state.native_drag.as_mut().unwrap();
                        if drag.portal_requested {
                            return;
                        }
                        drag.portal_requested = true;
                        if PORTAL_TRANSFERS
                            .try_update(
                                std::sync::atomic::Ordering::Relaxed,
                                std::sync::atomic::Ordering::Relaxed,
                                |n| (n < 8).then_some(n + 1),
                            )
                            .is_err()
                        {
                            return;
                        }
                        let slot = PortalSlot;
                        let cancelled = drag.portal_cancelled.clone();
                        let paths = drag.paths.clone();
                        let executor = state.common.background_executor.clone();
                        let timer = executor.clone();
                        let work = executor.spawn(async move {
                            use std::os::unix::fs::OpenOptionsExt;
                            // Read-only grants, eight descriptors per D-Bus message.
                            // Nonblocking opens cannot hang on an accidentally selected FIFO.
                            let transfer = skaera_portal::Transfer::start().await?;
                            let add = async {
                                for batch in paths.chunks(8) {
                                    let mut files = Vec::new();
                                    for path in batch {
                                        let file = std::fs::OpenOptions::new()
                                            .read(true)
                                            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
                                            .open(path)?;
                                        let m = file.metadata()?;
                                        if !m.is_file() && !m.is_dir() {
                                            anyhow::bail!("Unsupported transfer object");
                                        }
                                        files.push(file);
                                    }
                                    transfer.add(&files).await?;
                                }
                                anyhow::Ok(())
                            }
                            .await;
                            if let Err(error) = add {
                                let _ = transfer.stop().await;
                                return Err(error);
                            }
                            if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                                let _ = transfer.stop().await;
                                anyhow::bail!("Drag cancelled");
                            }
                            anyhow::Ok((transfer, slot))
                        });
                        let this = this.clone();
                        state
                            .common
                            .foreground_executor
                            .spawn(async move {
                                match work.await {
                                    Ok((transfer, slot)) => {
                                        this.get_client()
                                            .borrow()
                                            .clipboard
                                            .send_internal(fd, transfer.key().as_bytes().to_vec());
                                        // Retrieval autostops the grant. Clean up unclaimed keys
                                        // too, without cutting off a target's asynchronous retrieval.
                                        let executor = timer.clone();
                                        executor
                                            .spawn(async move {
                                                timer.timer(Duration::from_secs(30)).await;
                                                let _ = transfer.stop().await;
                                                drop(slot);
                                            })
                                            .detach();
                                    }
                                    Err(error) => {
                                        log::warn!("File transfer portal unavailable: {error}")
                                    }
                                }
                            })
                            .detach();
                    } else if matches!(
                        mime_type.as_str(),
                        FILE_LIST_MIME_TYPE | "text/plain;charset=utf-8" | "text/plain"
                    ) {
                        let drag = state.native_drag.as_mut().unwrap();
                        if drag.sends >= 8 {
                            return;
                        }
                        drag.sends += 1;
                        let bytes = state.native_drag.as_ref().unwrap().uris.as_bytes().to_vec();
                        state.clipboard.send_internal(fd, bytes);
                    }
                }
                wl_data_source::Event::Cancelled | wl_data_source::Event::DndFinished => {
                    if let Some(drag) = &mut state.native_drag {
                        drag.cancelled = matches!(event, wl_data_source::Event::Cancelled);
                    }
                    let touch = state.native_drag.take().is_some_and(|drag| drag.touch);
                    state.button_pressed = None;
                    if touch && let Some(window) = state.touch_window.clone() {
                        // The finger that carried it has gone.
                        let modifiers = state.modifiers;
                        drop(state);
                        touch_gesture(&window, Gesture::Leave, modifiers);
                    }
                }
                _ => {}
            }
            return;
        }
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                state.clipboard.send(mime_type, fd);
            }
            wl_data_source::Event::Cancelled => {
                data_source.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<zwp_primary_selection_device_v1::ZwpPrimarySelectionDeviceV1, ()>
    for WaylandClientStatePtr
{
    fn event(
        this: &mut Self,
        _: &zwp_primary_selection_device_v1::ZwpPrimarySelectionDeviceV1,
        event: zwp_primary_selection_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let mut state = client.borrow_mut();

        match event {
            zwp_primary_selection_device_v1::Event::DataOffer { offer } => {
                let old_offer = state.primary_data_offer.replace(DataOffer::new(offer));
                if let Some(old_offer) = old_offer {
                    old_offer.inner.destroy();
                }
            }
            zwp_primary_selection_device_v1::Event::Selection { id: data_offer } => {
                if data_offer.is_some() {
                    let offer = state.primary_data_offer.clone();
                    state.clipboard.set_primary_offer(offer);
                } else {
                    state.clipboard.set_primary_offer(None);
                }
            }
            _ => {}
        }
    }

    event_created_child!(WaylandClientStatePtr, zwp_primary_selection_device_v1::ZwpPrimarySelectionDeviceV1, [
        zwp_primary_selection_device_v1::EVT_DATA_OFFER_OPCODE => (zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1, ()),
    ]);
}

impl Dispatch<zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1, ()>
    for WaylandClientStatePtr
{
    fn event(
        this: &mut Self,
        _data_offer: &zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1,
        event: zwp_primary_selection_offer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let mut state = client.borrow_mut();

        if let zwp_primary_selection_offer_v1::Event::Offer { mime_type } = event
            && let Some(offer) = state.primary_data_offer.as_mut()
        {
            offer.add_mime_type(mime_type);
        }
    }
}

impl Dispatch<zwp_primary_selection_source_v1::ZwpPrimarySelectionSourceV1, ()>
    for WaylandClientStatePtr
{
    fn event(
        this: &mut Self,
        selection_source: &zwp_primary_selection_source_v1::ZwpPrimarySelectionSourceV1,
        event: zwp_primary_selection_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let state = client.borrow_mut();

        match event {
            zwp_primary_selection_source_v1::Event::Send { mime_type, fd } => {
                state.clipboard.send_primary(mime_type, fd);
            }
            zwp_primary_selection_source_v1::Event::Cancelled => {
                selection_source.destroy();
            }
            _ => {}
        }
    }
}
