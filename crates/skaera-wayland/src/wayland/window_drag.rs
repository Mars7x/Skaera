//! A drag that takes a window along: a tab pulled out of its strip becomes a
//! window under the pointer (`xdg_toplevel_drag_v1`). It's a drag and drop the
//! compositor carries, of something no app takes. Over the window it began in,
//! that window goes on hearing the pointer, as it did before.

use super::client::{WaylandClientState, WaylandClientStatePtr, touch_gesture};
use super::serial::SerialKind;
use super::window::WaylandWindowStatePtr;
use skaera_core::platform::touch::Gesture;
use skaera_core::{
    Modifiers, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, WindowDrag,
};
use std::rc::Rc;
use wayland_client::protocol::wl_data_device_manager::DndAction;
use wayland_client::protocol::{wl_data_offer, wl_data_source, wl_surface};
use wayland_client::{Proxy, delegate_noop};
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use wayland_protocols::xdg::toplevel_drag::v1::client::{
    xdg_toplevel_drag_manager_v1, xdg_toplevel_drag_v1,
};

/// What it says it is: nothing takes it.
const MIME_TYPE: &str = "application/x-skaera-window";

pub(super) struct NativeWindowDrag {
    source: wl_data_source::WlDataSource,
    carries: xdg_toplevel_drag_v1::XdgToplevelDragV1,
    from: WaylandWindowStatePtr,
    heard: Rc<dyn Fn(WindowDrag)>,
    /// The offer, while it's over the window it began in or the room round it.
    over: Option<wl_data_offer::WlDataOffer>,
    /// It's on that window, as far as can be seen.
    inside: bool,
    position: Point<Pixels>,
    /// It was let go, rather than given up.
    dropped: bool,
    /// A finger carries it, not the pointer.
    touch: bool,
}

impl NativeWindowDrag {
    pub fn carry(&self, toplevel: &XdgToplevel, at: Point<Pixels>) {
        self.carries
            .attach(toplevel, f32::from(at.x) as i32, f32::from(at.y) as i32);
    }

    /// It has gone to `position`: what the app hears of that.
    fn goes_to(&mut self, position: Point<Pixels>) -> Option<WindowDrag> {
        self.position = position;
        let was = std::mem::replace(&mut self.inside, self.from.shows_at(position));
        (was != self.inside).then_some(match self.inside {
            true => WindowDrag::In,
            false => WindowDrag::Out,
        })
    }

    fn moved(&self) -> PlatformInput {
        PlatformInput::MouseMove(MouseMoveEvent {
            position: self.position,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        })
    }
}

impl WaylandClientStatePtr {
    pub(super) fn start_window_drag(&self, heard: Box<dyn Fn(WindowDrag)>) -> bool {
        let client = self.get_client();
        let mut state = client.borrow_mut();
        let touch = state.touch.dragging();
        let pressed = touch || state.button_pressed == Some(MouseButton::Left);
        if state.native_drag.is_some() || state.window_drag.is_some() || !pressed {
            return false;
        }
        let window = match touch {
            true => state.touch_window.clone(),
            false => state.mouse_focused_window.clone(),
        };
        let globals = state.globals.clone();
        let (Some(manager), Some(drags), Some(device), Some(from)) = (
            globals.data_device_manager.as_ref(),
            globals.toplevel_drags.as_ref(),
            state.data_device.as_ref(),
            window,
        ) else {
            return false;
        };
        let source = manager.create_data_source(&globals.qh, ());
        source.offer(MIME_TYPE.into());
        source.set_actions(DndAction::Move);
        let carries = drags.get_xdg_toplevel_drag(&source, &globals.qh, ());
        let serial = state.serial_tracker.get(SerialKind::MousePress);
        device.start_drag(Some(&source), &from.surface(), None, serial);
        state.window_drag = Some(NativeWindowDrag {
            source,
            carries,
            from,
            heard: heard.into(),
            over: None,
            inside: false,
            position: Point::default(),
            dropped: false,
            touch,
        });
        if touch {
            state.touch.hand_over();
        }
        true
    }
}

/// The drag has come over one of the app's windows. Whether it's one of these.
pub(super) fn enter(
    client: &std::cell::RefCell<WaylandClientState>,
    surface: &wl_surface::WlSurface,
    (serial, position): (u32, Point<Pixels>),
    offer: &wl_data_offer::WlDataOffer,
) -> bool {
    let mut state = client.borrow_mut();
    let Some(drag) = state.window_drag.as_mut() else {
        return false;
    };
    if drag.from.surface().id() != surface.id() {
        offer.accept(serial, None);
        return true;
    }
    offer.accept(serial, Some(MIME_TYPE.into()));
    offer.set_actions(DndAction::Move, DndAction::Move);
    drag.over = Some(offer.clone());
    drop(state);
    motion(client, position)
}

/// It has moved over that window. Whether there is such a drag.
pub(super) fn motion(
    client: &std::cell::RefCell<WaylandClientState>,
    position: Point<Pixels>,
) -> bool {
    let mut state = client.borrow_mut();
    let Some(drag) = state.window_drag.as_mut() else {
        return false;
    };
    if drag.over.is_some() {
        let event = drag.goes_to(position);
        let (heard, from, moved) = (drag.heard.clone(), drag.from.clone(), drag.moved());
        let inside = drag.inside;
        drop(state);
        if let Some(event) = event {
            heard(event);
        }
        if inside {
            from.handle_input(moved);
        }
    }
    true
}

/// It has gone from over that window, or was let go there. Whether there is
/// such a drag.
pub(super) fn leave(client: &std::cell::RefCell<WaylandClientState>, dropped: bool) -> bool {
    let mut state = client.borrow_mut();
    let Some(drag) = state.window_drag.as_mut() else {
        return false;
    };
    let Some(offer) = drag.over.take() else {
        return true;
    };
    let (heard, from, position) = (drag.heard.clone(), drag.from.clone(), drag.position);
    let inside = std::mem::take(&mut drag.inside);
    if dropped {
        offer.finish();
    }
    state.forget_offer(&offer);
    match dropped {
        // Let go outside: its source hears of that.
        _ if !inside => {}
        true => {
            // Over for the app: only the drag's own end is still to come.
            if let Some(drag) = state.window_drag.as_mut() {
                drag.heard = Rc::new(|_| {});
            }
            drop(state);
            from.handle_input(PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: 1,
            }));
        }
        false => {
            drop(state);
            heard(WindowDrag::Out);
        }
    }
    true
}

/// What the drag's source hears. Whether it's this drag's.
pub(super) fn source_event(
    client: &std::cell::RefCell<WaylandClientState>,
    source: &wl_data_source::WlDataSource,
    event: &wl_data_source::Event,
) -> bool {
    let mut state = client.borrow_mut();
    let Some(drag) = state.window_drag.as_mut().filter(|drag| drag.source == *source) else {
        return false;
    };
    match event {
        wl_data_source::Event::DndDropPerformed => drag.dropped = true,
        wl_data_source::Event::Cancelled | wl_data_source::Event::DndFinished => {
            let drag = state.window_drag.take().expect("it was just there");
            if let Some(offer) = &drag.over {
                state.forget_offer(offer);
            }
            state.button_pressed = None;
            let modifiers = state.modifiers;
            let touched = state.touch_window.clone().filter(|_| drag.touch);
            drop(state);
            drag.carries.destroy();
            drag.source.destroy();
            (drag.heard)(match drag.dropped {
                true => WindowDrag::Dropped,
                false => WindowDrag::Cancelled,
            });
            if let Some(window) = touched {
                // The finger that carried it has gone.
                touch_gesture(&window, Gesture::Leave, modifiers);
            }
        }
        _ => {}
    }
    true
}

delegate_noop!(WaylandClientStatePtr: ignore xdg_toplevel_drag_manager_v1::XdgToplevelDragManagerV1);
delegate_noop!(WaylandClientStatePtr: ignore xdg_toplevel_drag_v1::XdgToplevelDragV1);
