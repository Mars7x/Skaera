//! Swiping a bottom sheet down to close it: every [`Dialog`](super::Dialog)
//! drawn as a sheet does, once it has something to do on closing.
//!
//! - Fingers going down take the sheet with them, and the dim behind fades.
//!   Let go past half its height, or while still moving, it closes as Escape
//!   closes it; else it comes back up.
//! - What's inside scrolls first: a swipe pulls the sheet only when nothing
//!   in it could scroll that way as the swipe began.
//! - A finger on a touchscreen does as a touchpad's do. A mouse wheel does
//!   nothing here.
//! - An app that stays open all the same gets its sheet back in its place.
//!
//! A [`Toast`](crate::toast::Toast) is swiped away the same.

use super::Handler;
use crate::motion;
use crate::navigation::swipe::{Motion, Swipe};
use skaera::prelude::*;
use skaera::{
    App, Canvas, DispatchPhase, EntityId, Haptic, Hitbox, HitboxBehavior, Pixels, ScrollDelta,
    ScrollWheelEvent, TouchPhase, Window, canvas, point, px,
};
use std::cell::RefCell;
use std::rc::Rc;

/// Where a swipe down has a sheet, kept from frame to frame. It's a page's
/// swipe back turned on its side: down is that one's right.
#[derive(Clone, Default)]
pub(crate) struct SheetSwipe(Rc<RefCell<Motion>>);

impl SheetSwipe {
    /// How far down the sheet is, of its height.
    pub(crate) fn gone(&self) -> f32 {
        self.0.borrow().offset()
    }

    /// How far down the sheet is, in points.
    pub(crate) fn down(&self) -> f32 {
        let motion = self.0.borrow();
        motion.offset() * motion.extent
    }

    /// It's closing: it goes from where it is, rather than back up.
    pub(crate) fn leave(&self) {
        let mut motion = self.0.borrow_mut();
        (motion.goal, motion.swipe) = (None, Swipe::None);
    }

    /// The fingers lifted: whether the swipe was the sheet's, closing it
    /// where they left it going.
    fn lift(&self, close: &Handler, window: &mut Window, cx: &mut App) -> bool {
        let (ours, closes) = {
            let mut motion = self.0.borrow_mut();
            let (ours, went) = motion.lifted(motion::now());
            let closes = went.is_some() || motion.goal == Some(1.);
            if closes && motion.goal.is_some() {
                // Back up from the frame after next, unless it's closing by
                // then.
                (motion.goal, motion.last) = (Some(0.), None);
            }
            (ours, closes)
        };
        if closes {
            window.haptic(Haptic::Drop);
            close(window, cx);
        }
        ours
    }

    fn tick(&self, view: EntityId, close: Handler, window: &Window) {
        {
            let mut motion = self.0.borrow_mut();
            if motion.ticking || !motion.moving() {
                return;
            }
            motion.ticking = true;
        }
        let state = self.clone();
        window.on_next_frame(move |window, cx| {
            let now = motion::now();
            state.0.borrow_mut().ticking = false;
            let (held, before) = {
                let motion = state.0.borrow();
                (motion.swipe == Swipe::Ours, motion.shown)
            };
            // Its end was never told.
            if held && state.0.borrow().paused(now) {
                state.lift(&close, window, cx);
            } else {
                state.0.borrow_mut().step(now);
            }
            window.set_moving();
            if state.0.borrow().shown != before {
                cx.notify(view);
            }
            state.tick(view, close, window);
        });
    }

    /// Takes the swipes over its parent, the sheet: put it first there, so
    /// it hears of one last, once what's inside has had its turn. It's out of
    /// sight once it has gone its height and `foot`, what's under it.
    pub(crate) fn listen(&self, foot: f32, close: Handler) -> Canvas<Hitbox> {
        self.0.borrow_mut().back = true;
        let (state, measured) = (self.clone(), self.clone());
        canvas(
            move |bounds, window, cx| {
                let mut motion = measured.0.borrow_mut();
                motion.extent = f32::from(bounds.size.height) + foot;
                motion.animate = motion::animate(cx);
                window.insert_hitbox(bounds, HitboxBehavior::Normal)
            },
            move |_, hitbox: Hitbox, window, _| {
                let view = window.current_view();
                state.tick(view, close.clone(), window);
                window.press_after_rest(hitbox.id);
                window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
                    // Once it's the sheet's it stays so, though a touchpad's
                    // pointer is left behind as the sheet goes down.
                    let ours = state.0.borrow().swipe == Swipe::Ours;
                    if !ours && !hitbox.should_handle_scroll(window) {
                        return;
                    }
                    let now = motion::now();
                    let capture = phase == DispatchPhase::Capture;
                    let taken = match event.touch_phase {
                        TouchPhase::Started => {
                            let caught = capture && state.0.borrow_mut().touched(now);
                            if caught {
                                window.prevent_default();
                            }
                            caught
                        }
                        TouchPhase::Ended => capture && state.lift(&close, window, cx),
                        _ => {
                            let ScrollDelta::Pixels(by) = event.delta else {
                                return;
                            };
                            let mut motion = state.0.borrow_mut();
                            // Its own swipe is taken before what's inside
                            // hears of it; one not yet anyone's, after.
                            let ours = ours && !motion.paused(now);
                            // It comes down itself, rather than what's in it
                            // being pulled.
                            if capture && motion.swipe != Swipe::Theirs && by.y > px(0.) {
                                window.keep_start_still();
                            }
                            if ours != capture {
                                return;
                            }
                            if !ours && window.scrolled() {
                                (motion.swipe, motion.heard) = (Swipe::Theirs, Some(now));
                            }
                            let by = by.map(|by: Pixels| f32::from(by));
                            motion.swiped(point(by.y, by.x), now)
                        }
                    };
                    if taken {
                        cx.stop_propagation();
                        window.set_moving();
                        cx.notify(view);
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }
}
