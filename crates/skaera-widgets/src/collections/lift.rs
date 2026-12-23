//! A picture lifting under the pointer, as Cubby's library covers do
//! (`GridView` items carry no buttons or marks: a cover answers the pointer
//! only by rising a little, and sinking in under a press). It moves in paint only, so the layout holds;
//! with animations off it lifts at once.
//!
//! From Cubby's `motion::lift`.

use crate::motion::{self, Fade, HOVER_IN, HOVER_OUT, SINK, Track, animate, next_frame};
use crate::press::shows_since;
use skaera::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, IntoElement, LayoutId, Pixels,
    Window, px,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

/// How far, in points, a cover lifts under the pointer ([`lift`]).
pub const LIFT: f32 = 3.;

/// `child` lifting [`LIFT`] points under the pointer, easing up over
/// [`HOVER_IN`] and back over [`HOVER_OUT`]: a cover in the grid. In paint
/// only, so the layout holds.
pub fn lift(id: impl Into<ElementId>, child: impl IntoElement) -> Lift {
    Lift {
        id: id.into(),
        child: child.into_any_element(),
    }
}

pub struct Lift {
    id: ElementId,
    child: AnyElement,
}

impl IntoElement for Lift {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Lift {
    type RequestLayoutState = ();
    /// Its hitbox, and how far pressed in it is (0 to 1, eased).
    type PrepaintState = (skaera::Hitbox, f32);

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> (skaera::Hitbox, f32) {
        let hitbox = window.insert_hitbox(bounds, skaera::HitboxBehavior::Normal);
        let animate = animate(cx);
        let id = id.expect("a lift has an id");
        // Hover is known as it's painted (a hitbox is hit-tested once it's
        // drawn), so this frame lifts by what the last one found.
        let ((t, moving), (sunk, sinking)) = window.with_element_state(id, |state: Option<LiftState>, _| {
            let mut state = state.unwrap_or_else(|| LiftState::new(false));
            let (held, down) = state.press.get();
            let pressed = held || animate && down.is_some_and(shows_since);
            state.sunk.set(pressed, animate);
            let mut sunk = state.sunk.sample();
            // Another frame lets go of a quick press.
            sunk.1 |= pressed && !held;
            state.fade.seconds = if state.hovered { HOVER_IN } else { HOVER_OUT };
            state
                .fade
                .head_for(if state.hovered { 1. } else { 0. }, animate);
            ((state.fade.sample(), sunk), state)
        });
        if moving || sinking {
            next_frame(window);
        }
        // By whole pixels, as everything that moves (`pixels::whole`).
        let offset = skaera::point(px(0.), crate::pixels::whole(px(-LIFT * t), window));
        let child = &mut self.child;
        window.with_element_offset(offset, |window| child.prepaint(window, cx));
        (hitbox, motion::ease_out(sunk))
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        (hitbox, sunk): &mut (skaera::Hitbox, f32),
        window: &mut Window,
        cx: &mut App,
    ) {
        // Whether the pointer is over it now: kept for the next frame, which
        // is asked for when that changed, and whenever the pointer moves in
        // or out.
        let pointer = hitbox.is_hovered(window);
        // The keyboard's focus on its cover lifts it as the pointer does.
        let hovered = pointer || crate::focus::keyboard_on(bounds, window);
        let id = id.expect("a lift has an id");
        let (changed, press) = window.with_element_state(id, |state: Option<LiftState>, _| {
            let mut state = state.unwrap_or_else(|| LiftState::new(hovered));
            let changed = state.hovered != hovered;
            state.hovered = hovered;
            ((changed, state.press.clone()), state)
        });
        // A refresh asked for while drawing is dropped: the next frame is
        // asked for instead.
        if changed {
            next_frame(window);
        }
        let watched = hitbox.clone();
        window.on_mouse_event(move |_: &skaera::MouseMoveEvent, phase, window, _| {
            if phase.bubble() && watched.is_hovered(window) != pointer {
                window.refresh();
            }
        });
        let (held, down) = (hitbox.clone(), press.clone());
        window.on_mouse_event(move |event: &skaera::MouseDownEvent, phase, window, _| {
            if phase.capture()
                && event.button == skaera::MouseButton::Left
                && held.is_hovered(window)
            {
                down.set((true, Some(motion::now())));
                window.refresh();
            }
        });
        let let_go = move |window: &mut Window| {
            let (held, down) = press.get();
            if held {
                press.set((false, down));
                window.refresh();
            }
        };
        let up = let_go.clone();
        window.on_mouse_event(move |_: &skaera::MouseUpEvent, phase, window, _| {
            if phase.capture() {
                up(window);
            }
        });
        window.on_mouse_event(move |_: &skaera::MouseExitEvent, _, window, _| let_go(window));
        let child = &mut self.child;
        window.with_element_zoom(bounds.center(), 1. - SINK * *sunk, |window| {
            child.paint(window, cx)
        });
    }
}

/// A [`Lift`]'s easing, whether the pointer was over it last frame, and how
/// it's pressed.
struct LiftState {
    fade: Fade,
    hovered: bool,
    /// Whether it's held down, and when it last went down.
    press: Rc<Cell<(bool, Option<Instant>)>>,
    sunk: Track,
}

impl LiftState {
    fn new(hovered: bool) -> LiftState {
        LiftState {
            fade: Fade::new(HOVER_IN, 0.),
            hovered,
            press: Rc::default(),
            sunk: Track::new(HOVER_IN, HOVER_OUT, 0.),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera::prelude::*;
    use skaera::{Context, MouseButton, Render, TestAppContext, div, point};
    use std::time::Duration;

    struct Cover;
    impl Render for Cover {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(lift("cover", div().size(px(200.))))
        }
    }

    /// Even a quick press sinks it and lets it back, and then it's still.
    #[skaera::test]
    fn a_quick_press_sinks_it_and_lets_it_back(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_animations_enabled(true));
        crate::motion::freeze_clock(Some(motion::now()));
        let (_, window) = cx.add_window_view(|_, _| Cover);
        let at = point(px(100.), px(100.));
        let settle = |window: &mut skaera::VisualTestContext| {
            // A release is seen in one frame and fades in those after.
            for _ in 0..3 {
                crate::motion::advance(Duration::from_millis(400));
                window.update(|window, _| window.refresh());
                window.run_until_parked();
            }
            let before = motion::frames_requested();
            window.update(|window, _| window.refresh());
            window.run_until_parked();
            motion::frames_requested() - before
        };
        window.simulate_mouse_move(at, None, Default::default());
        assert_eq!(settle(window), 0, "lifted, still");
        let before = motion::frames_requested();
        window.simulate_mouse_down(at, MouseButton::Left, Default::default());
        window.simulate_mouse_up(at, MouseButton::Left, Default::default());
        assert!(motion::frames_requested() > before, "it shows the press");
        assert_eq!(settle(window), 0, "back, still");
        crate::motion::freeze_clock(None);
    }
}
