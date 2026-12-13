//! A picture lifting under the pointer, as Skiff's library covers do
//! (`GridView` items carry no buttons or marks: a cover answers the pointer
//! only by rising a little). It moves in paint only, so the layout holds;
//! with animations off it lifts at once.
//!
//! From Skiff's `motion::lift`.

use crate::motion::{Fade, HOVER_IN, HOVER_OUT, animate, next_frame};
use skaera::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, IntoElement, LayoutId, Pixels,
    Window, px,
};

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
    /// Its hitbox, and how far up it is (0 to 1, eased).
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
        let (t, moving) = window.with_element_state(id, |state: Option<LiftState>, _| {
            let mut state = state.unwrap_or_else(|| LiftState {
                fade: Fade::new(HOVER_IN, 0.),
                hovered: false,
            });
            state.fade.seconds = if state.hovered { HOVER_IN } else { HOVER_OUT };
            state
                .fade
                .head_for(if state.hovered { 1. } else { 0. }, animate);
            (state.fade.sample(), state)
        });
        if moving {
            next_frame(window);
        }
        // By whole pixels, as everything that moves (`pixels::whole`).
        let offset = skaera::point(px(0.), crate::pixels::whole(px(-LIFT * t), window));
        let child = &mut self.child;
        window.with_element_offset(offset, |window| child.prepaint(window, cx));
        (hitbox, t)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        (hitbox, _): &mut (skaera::Hitbox, f32),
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
        let changed = window.with_element_state(id, |state: Option<LiftState>, _| {
            let mut state = state.unwrap_or_else(|| LiftState {
                fade: Fade::new(HOVER_IN, 0.),
                hovered,
            });
            let changed = state.hovered != hovered;
            state.hovered = hovered;
            (changed, state)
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
        self.child.paint(window, cx);
    }
}

/// A [`Lift`]'s easing, and whether the pointer was over it last frame.
struct LiftState {
    fade: Fade,
    hovered: bool,
}
