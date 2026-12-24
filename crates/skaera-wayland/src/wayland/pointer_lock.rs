//! Holding the pointer where it is, for a game looking around with it
//! (`zwp_pointer_constraints_v1`), with its movement told as distances
//! (`zwp_relative_pointer_manager_v1`), and keeping the screen on
//! (`zwp_idle_inhibit_manager_v1`).

use super::client::WaylandClientStatePtr;
use super::window::WaylandWindowStatePtr;
use skaera_core::{Pixels, Point, PointerLockEvent, point, px};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, backend::ObjectId, delegate_noop,
    protocol::wl_surface,
};
use wayland_protocols::wp::{
    idle_inhibit::zv1::client::{zwp_idle_inhibit_manager_v1, zwp_idle_inhibitor_v1},
    pointer_constraints::zv1::client::{
        zwp_locked_pointer_v1, zwp_pointer_constraints_v1,
        zwp_pointer_constraints_v1::Lifetime,
    },
    relative_pointer::zv1::client::{zwp_relative_pointer_manager_v1, zwp_relative_pointer_v1},
};

/// The lock a window asked for: held, or waiting for the compositor.
pub(super) struct PointerLock {
    window: WaylandWindowStatePtr,
    surface: wl_surface::WlSurface,
    locked: zwp_locked_pointer_v1::ZwpLockedPointerV1,
    relative: zwp_relative_pointer_v1::ZwpRelativePointerV1,
}

impl PointerLock {
    /// Lets go of the pointer, which comes back at `to` in the window, or
    /// where it was held.
    fn end(&self, to: Option<Point<Pixels>>) {
        if let Some(to) = to {
            self.locked
                .set_cursor_position_hint(to.x.to_f64(), to.y.to_f64());
            // The hint is the surface's state, and taken as it's committed.
            self.surface.commit();
        }
        self.locked.destroy();
        self.relative.destroy();
    }

    pub fn is_of(&self, surface: &ObjectId) -> bool {
        self.surface.id() == *surface
    }

    /// Ends it as the compositor did, or as the pointer or window went.
    pub fn lost(self) -> WaylandWindowStatePtr {
        self.end(None);
        self.window
    }
}

impl WaylandClientStatePtr {
    /// Asks for the pointer to be held in `window`, whose surface is
    /// `surface`. False with no pointer, or a compositor that can't.
    pub(super) fn lock_pointer(
        &self,
        window: &WaylandWindowStatePtr,
        surface: &wl_surface::WlSurface,
    ) -> bool {
        let client = self.get_client();
        let mut state = client.borrow_mut();
        // A second lock of the same surface is a protocol error.
        if let Some(lock) = &state.pointer_lock
            && lock.is_of(&surface.id())
        {
            return true;
        }
        let (Some(constraints), Some(relative), Some(pointer)) = (
            state.globals.pointer_constraints.clone(),
            state.globals.relative_pointer_manager.clone(),
            state.wl_pointer.clone(),
        ) else {
            return false;
        };
        let qh = state.globals.qh.clone();
        let lock = PointerLock {
            window: window.clone(),
            surface: surface.clone(),
            // Once: ended by the compositor, it's the app's to ask again.
            locked: constraints.lock_pointer(surface, &pointer, None, Lifetime::Oneshot, &qh, ()),
            relative: relative.get_relative_pointer(&pointer, &qh, ()),
        };
        if let Some(before) = state.pointer_lock.replace(lock) {
            // Another window's. Told later: this one is in the middle of
            // its own update.
            let window = before.lost();
            let executor = state.globals.executor.clone();
            executor
                .spawn(async move { window.pointer_lock(PointerLockEvent::Unlocked) })
                .detach();
        }
        true
    }

    /// Lets go of the pointer for the window whose surface is `surface`.
    pub(super) fn unlock_pointer(&self, surface: &ObjectId, to: Option<Point<Pixels>>) {
        let client = self.get_client();
        let mut state = client.borrow_mut();
        if let Some(lock) = state.pointer_lock.take_if(|lock| lock.is_of(surface)) {
            lock.end(to);
        }
    }
}

impl Dispatch<zwp_locked_pointer_v1::ZwpLockedPointerV1, ()> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        locked: &zwp_locked_pointer_v1::ZwpLockedPointerV1,
        event: zwp_locked_pointer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let client = this.get_client();
        let mut state = client.borrow_mut();
        let (window, event) = match event {
            zwp_locked_pointer_v1::Event::Locked => {
                let Some(lock) = state.pointer_lock.as_mut().filter(|lock| lock.locked == *locked)
                else {
                    return;
                };
                (lock.window.clone(), PointerLockEvent::Locked)
            }
            zwp_locked_pointer_v1::Event::Unlocked => {
                let Some(lock) = state.pointer_lock.take_if(|lock| lock.locked == *locked) else {
                    return;
                };
                (lock.lost(), PointerLockEvent::Unlocked)
            }
            _ => return,
        };
        drop(state);
        window.pointer_lock(event);
    }
}

impl Dispatch<zwp_relative_pointer_v1::ZwpRelativePointerV1, ()> for WaylandClientStatePtr {
    fn event(
        this: &mut Self,
        relative: &zwp_relative_pointer_v1::ZwpRelativePointerV1,
        event: zwp_relative_pointer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let zwp_relative_pointer_v1::Event::RelativeMotion {
            dx,
            dy,
            dx_unaccel,
            dy_unaccel,
            ..
        } = event
        else {
            return;
        };
        let client = this.get_client();
        let state = client.borrow();
        let Some(lock) = &state.pointer_lock else {
            return;
        };
        if lock.relative != *relative {
            return;
        }
        let window = lock.window.clone();
        drop(state);
        window.pointer_lock(PointerLockEvent::Moved {
            by: point(px(dx as f32), px(dy as f32)),
            raw: point(px(dx_unaccel as f32), px(dy_unaccel as f32)),
        });
    }
}

delegate_noop!(WaylandClientStatePtr: ignore zwp_pointer_constraints_v1::ZwpPointerConstraintsV1);
delegate_noop!(WaylandClientStatePtr: ignore zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1);
delegate_noop!(WaylandClientStatePtr: ignore zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1);
delegate_noop!(WaylandClientStatePtr: ignore zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1);
