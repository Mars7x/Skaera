//! A picture that sinks in under a press, as Cubby's covers and a
//! [`super::PictureCard`] do. It stays still under the pointer. It moves in
//! paint only, so the layout holds; with animations off it sinks at once.

use crate::motion::{self, RISE_IN, RISE_OUT, SINK, Track, animate, next_frame};
use crate::press::shows_since;
use skaera::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, IntoElement, LayoutId, Pixels,
    Window,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

/// `child`, sinking in while it's pressed.
pub fn press_in(id: impl Into<ElementId>, child: impl IntoElement) -> PressIn {
    PressIn {
        id: id.into(),
        child: child.into_any_element(),
    }
}

pub struct PressIn {
    id: ElementId,
    child: AnyElement,
}

impl IntoElement for PressIn {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for PressIn {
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
        let id = id.expect("it has an id");
        let (sunk, moving) = window.with_element_state(id, |state: Option<Pressed>, _| {
            let mut state = state.unwrap_or_default();
            let (held, down) = state.press.get();
            let pressed = held || animate && down.is_some_and(shows_since);
            state.sunk.set(pressed, animate);
            let (sunk, moving) = state.sunk.sample();
            // Another frame lets go of a quick press.
            ((sunk, moving || pressed && !held), state)
        });
        if moving {
            next_frame(window);
        }
        self.child.prepaint(window, cx);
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
        let id = id.expect("it has an id");
        let press = window.with_element_state(id, |state: Option<Pressed>, _| {
            let state = state.unwrap_or_default();
            (state.press.clone(), state)
        });
        let (held, down) = (hitbox.clone(), press.clone());
        window.on_mouse_event(move |event: &skaera::MouseDownEvent, phase, window, _| {
            // Let an overlay consume dismissal before the card presses.
            if phase.bubble()
                && event.button == skaera::MouseButton::Left
                && held.is_hovered(window)
            {
                down.set((true, Some(motion::now())));
                window.refresh();
            }
        });
        // A finger resting on it presses it too, before it clicks.
        let (held, down) = (hitbox.clone(), press.clone());
        window.on_mouse_event(move |event: &skaera::TouchHoldEvent, phase, window, cx| {
            if !phase.bubble() {
                return;
            }
            match event.phase {
                skaera::TouchHold::Rested if held.is_hovered(window) => {
                    down.set((true, Some(motion::now())));
                    cx.stop_propagation();
                    window.refresh();
                }
                skaera::TouchHold::Opened if down.get().0 => {
                    down.set((false, None));
                    window.refresh();
                }
                _ => {}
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
        window.on_mouse_event(move |event: &skaera::MouseUpEvent, phase, window, _| {
            if phase.capture() && event.button == skaera::MouseButton::Left {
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

struct Pressed {
    /// Whether it's held down, and when it last went down.
    press: Rc<Cell<(bool, Option<Instant>)>>,
    sunk: Track,
}

impl Default for Pressed {
    fn default() -> Self {
        Pressed {
            press: Rc::default(),
            sunk: Track::new(RISE_IN, RISE_OUT, 0.),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera::prelude::*;
    use skaera::{Context, MouseButton, Render, TestAppContext, div, point, px};
    use std::time::Duration;

    struct Cover;
    impl Render for Cover {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(press_in(
                "cover",
                div().debug_selector(|| "picture".into()).size(px(200.)),
            ))
        }
    }

    /// The menu's outside listener is painted after the card. Dismissing
    /// the menu must not start even a transient press on that card.
    #[skaera::test]
    fn dismissing_over_a_card_does_not_sink_it(cx: &mut TestAppContext) {
        struct Page(bool);
        impl Render for Page {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let card = press_in("card", div().size(px(200.)).bg(skaera::white()));
                let page = div().relative().size_full().child(card);
                page.when(self.0, |page| {
                    let weak = cx.weak_entity();
                    let close = crate::menu::outside_closes(Rc::new(move |_, cx| {
                        let _ = weak.update(cx, |page, cx| {
                            page.0 = false;
                            cx.notify();
                        });
                    }));
                    page.child(div().absolute().size(px(40.)).child(close))
                })
            }
        }
        cx.update(|cx| cx.set_animations_enabled(false));
        let (page, window) = cx.add_window_view(|_, _| Page(true));
        let width = |window: &mut skaera::VisualTestContext| {
            window.run_until_parked();
            window.update(|w, _| w.rendered_scene().quads()[0].bounds.size.width)
        };
        let at = point(px(100.), px(100.));
        let normal = width(window);
        window.simulate_mouse_down(at, MouseButton::Left, Default::default());
        assert_eq!(width(window), normal);
        assert!(!page.read_with(window, |page, _| page.0));
        window.simulate_mouse_up(at, MouseButton::Left, Default::default());
        window.simulate_mouse_down(at, MouseButton::Left, Default::default());
        assert!(width(window) < normal);
    }

    /// The pointer over it moves nothing. Even a quick press sinks it and lets it back, and then it's still.
    #[skaera::test]
    fn it_only_moves_for_a_press(cx: &mut TestAppContext) {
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
        let rests = window.debug_bounds("picture").unwrap();
        let before = motion::frames_requested();
        window.simulate_mouse_move(at, None, Default::default());
        assert_eq!(motion::frames_requested(), before, "nothing moves");
        settle(window);
        assert_eq!(window.debug_bounds("picture").unwrap(), rests, "nor rises");
        let before = motion::frames_requested();
        window.simulate_mouse_down(at, MouseButton::Left, Default::default());
        window.simulate_mouse_up(at, MouseButton::Left, Default::default());
        assert!(motion::frames_requested() > before, "it shows the press");
        assert_eq!(settle(window), 0, "back, still");
        crate::motion::freeze_clock(None);
    }
}
