//! How a floating pill gives when it's pushed ("Stretch", chosen from mockups, as a
//! [`crate::Scale`]'s track does): held and pushed past an edge, that edge goes after the
//! pointer, less and less, and the pill thins. Let go, it springs back. What's in it stays
//! where it is, but for the highlight of the tabs, which goes with the edge it's at.
//!
//! The pill keeps its place all the while: nothing is laid out again. With animations off it
//! doesn't give.

use crate::motion;
use crate::slide::Sprung;
use skaera::{
    Bounds, Haptic, Hitbox, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, ScrollDelta, ScrollWheelEvent, SharedString, Spring, TouchPhase, Window, point,
    px,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

/// The furthest an edge goes, and how far a push goes for most of that.
const GIVES: f32 = 18.;
const PUSH: f32 = 80.;
/// How much of that it loses across.
const THINS: f32 = 0.22;
/// How far a push goes before it's felt.
const FELT: f32 = 6.;
/// The edge keeping to what pushes it, and springing back.
const PUSHED: Spring = Spring::settle(70.);
const BACK: Spring = Spring::bouncy(26.);

/// How far each edge is from where it rests, right and down being more.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Edges {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

impl Edges {
    fn of(x: f32, y: f32) -> Edges {
        let (narrower, lower) = (y.abs() * THINS / 2., x.abs() * THINS / 2.);
        Edges {
            left: x.min(0.) + narrower,
            right: x.max(0.) - narrower,
            top: y.min(0.) + lower,
            bottom: y.max(0.) - lower,
        }
    }

    /// `bounds` with its edges moved so.
    pub fn moved(self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        Bounds::from_corners(
            bounds.origin + point(px(self.left), px(self.top)),
            bounds.bottom_right() + point(px(self.right), px(self.bottom)),
        )
    }
}

/// How far an edge goes for a push `over` points past it.
fn give(over: f32) -> f32 {
    GIVES.copysign(over) * (1. - (-over.abs() / PUSH).exp())
}

/// How far `at` is past the nearest edge of `bounds`, along and down.
fn past(bounds: Bounds<Pixels>, at: Point<Pixels>) -> (f32, f32) {
    let beyond = |at: Pixels, start: Pixels, end: Pixels| f32::from(at - at.clamp(start, end));
    (
        beyond(at.x, bounds.left(), bounds.right()),
        beyond(at.y, bounds.top(), bounds.bottom()),
    )
}

/// What has hold of it.
#[derive(Clone, Copy)]
enum Hold {
    Pointer,
    /// A finger, told of as it scrolls: where it went down, and how far it has gone.
    Finger(Point<Pixels>, Point<Pixels>),
}

struct State {
    x: Sprung,
    y: Sprung,
    hold: Option<Hold>,
    over: (f32, f32),
    moving: bool,
    last: Instant,
}

impl State {
    fn new() -> State {
        State {
            x: Sprung::rest(0.),
            y: Sprung::rest(0.),
            hold: None,
            over: (0., 0.),
            moving: false,
            last: motion::now(),
        }
    }

    /// On to now.
    fn run(&mut self, animate: bool) {
        let now = motion::now();
        let since = now.saturating_duration_since(self.last).as_secs_f32();
        self.last = now;
        if !animate {
            (self.x, self.y, self.moving) = (Sprung::rest(0.), Sprung::rest(0.), false);
            return;
        }
        let (over, spring) = match self.hold {
            Some(_) => (self.over, PUSHED),
            None => ((0., 0.), BACK),
        };
        // A first step from rest takes one frame's time.
        let since = since.min(1. / 30.);
        let along = self.x.run(give(over.0), spring, since, 0.1);
        let down = self.y.run(give(over.1), spring, since, 0.1);
        self.moving = along || down;
    }

    fn push(&mut self, over: (f32, f32), window: &mut Window) {
        if self.over != over {
            let pushed = |(x, y): (f32, f32)| x.hypot(y) > FELT;
            if pushed(over) && !pushed(self.over) {
                window.haptic(Haptic::Stop);
            }
            self.over = over;
            // On its way, the frames it needs come by themselves.
            if !self.moving {
                window.refresh();
            }
        }
    }

    fn let_go(&mut self, window: &mut Window) {
        if self.hold.take().is_some() && self.over != (0., 0.) {
            self.over = (0., 0.);
            window.refresh();
        }
    }
}

/// How one pill gives, shared by all that's drawn of it.
#[derive(Clone, Default)]
pub(crate) struct Give(Rc<RefCell<Option<Rc<RefCell<State>>>>>);

impl Give {
    /// The pill fills `reach`: hears what pushes it from now on. As the pill is painted,
    /// before what's in it.
    pub fn listen(&self, id: &str, reach: Hitbox, window: &mut Window) {
        let id = SharedString::from(format!("{id}-gives"));
        #[cfg(test)]
        let name = id.to_string();
        let state = window.with_global_id(id.into(), |global, window| {
            window.with_element_state(global, |state: Option<Rc<RefCell<State>>>, _| {
                let state = state.unwrap_or_else(|| Rc::new(RefCell::new(State::new())));
                (state.clone(), state)
            })
        });
        *self.0.borrow_mut() = Some(state.clone());
        #[cfg(test)]
        tests::HEARD.with_borrow_mut(|heard| heard.insert(name, state.clone()));
        let bounds = reach.bounds;

        let (held, over) = (state.clone(), reach.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _| {
            // A right press may be a finger's that's still held on it.
            if phase.capture() && event.button == MouseButton::Left {
                let mut state = held.borrow_mut();
                // A finger that's held on isn't heard to lift.
                state.let_go(window);
                if over.is_hovered(window) {
                    state.hold = Some(Hold::Pointer);
                }
            }
        });
        let held = state.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            let mut state = held.borrow_mut();
            if !matches!(state.hold, Some(Hold::Pointer)) {
                return;
            }
            if phase.bubble() {
                // Once what's in the pill has heard: not on to a header's own, which would
                // move the window. A finger that rested first, as on tabs it could slide along,
                // is let go of unless something takes it.
                window.prevent_default();
                return cx.stop_propagation();
            }
            // What's taken away is let go far outside the window.
            let gone = skaera::platform::touch::cancelled(event.position);
            if gone || event.pressed_button != Some(MouseButton::Left) {
                state.let_go(window);
            } else {
                state.push(past(bounds, event.position), window);
            }
        });
        let held = state.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, _| {
            if phase.capture() && event.button == MouseButton::Left {
                held.borrow_mut().let_go(window);
            }
        });
        let held = state.clone();
        window.on_mouse_event(move |event: &MouseExitEvent, phase, window, _| {
            let mut state = held.borrow_mut();
            // Each step of a finger's scroll ends with one where the finger went down. One
            // anywhere else took the finger away.
            if phase.capture()
                && matches!(state.hold, Some(Hold::Finger(from, _)) if from != event.position)
            {
                state.let_go(window);
            }
        });
        // Until it's held a moment, a finger scrolls, and comes as that. Whatever it slides
        // hears of it too.
        window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, _| {
            if !phase.capture() {
                return;
            }
            let mut state = state.borrow_mut();
            if event.touch_phase == TouchPhase::Started {
                state.let_go(window);
                if reach.is_hovered(window) {
                    state.hold = Some(Hold::Finger(event.position, Point::default()));
                }
                return;
            }
            let Some(Hold::Finger(from, by)) = state.hold.filter(
                |hold| matches!(hold, Hold::Finger(from, _) if *from == event.position),
            ) else {
                return;
            };
            match (event.touch_phase, event.delta) {
                (TouchPhase::Ended, _) => state.let_go(window),
                (_, ScrollDelta::Pixels(further)) => {
                    let by = by + further;
                    state.hold = Some(Hold::Finger(from, by));
                    state.push(past(bounds, from + by), window);
                }
                _ => {}
            }
        });
    }

    /// Moves it on to now: once a frame, as the pill is painted. How far it gives, and
    /// whether that's still moving.
    pub fn run(&self, animate: bool) -> (Edges, bool) {
        if let Some(state) = self.0.borrow().as_ref() {
            state.borrow_mut().run(animate);
        }
        self.now()
    }

    /// The same, for what's painted over it in that frame.
    pub fn now(&self) -> (Edges, bool) {
        self.0.borrow().as_ref().map_or((Edges::default(), false), |state| {
            let state = state.borrow();
            (Edges::of(state.x.at, state.y.at), state.moving)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::navigation::{ViewSwitcherBar, ViewSwitcherItem};
    use crate::style::Style;
    use skaera::platform::touch::{self, Gesture, Touch};
    use skaera::{
        Context, InteractiveElement as _, IntoElement, ParentElement as _, Render, Styled as _,
        TestAppContext, VisualTestContext, div, size,
    };
    use std::collections::HashMap;
    use std::time::Duration;

    thread_local! {
        /// How each pill gives, by what it's called.
        pub(super) static HEARD: RefCell<HashMap<String, Rc<RefCell<State>>>> =
            RefCell::default();
    }

    fn edges(pill: &str) -> Edges {
        HEARD.with_borrow(|heard| {
            let state = heard[&format!("{pill}-gives")].borrow();
            Edges::of(state.x.at, state.y.at)
        })
    }

    struct Bar;

    impl Render for Bar {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let tab = |name: &'static str| ViewSwitcherItem::new(name, name).icon("library");
            let bar = ViewSwitcherBar::new("bar")
                .item(tab("one"))
                .item(tab("two"))
                .on_activate(|_, _, _| {})
                .action(tab("today"), |_, _| {});
            let bar = bar.build_with(&style, |index, tab| {
                tab.debug_selector(move || format!("tab-{index}"))
            });
            div().size_full().pt(px(300.)).child(bar)
        }
    }

    /// A finger on `on`, still for `rests` ms, then up by 120: how the pill gives by then, and
    /// a second after it lifts.
    fn pushed_up(cx: &mut TestAppContext, on: &'static str, pill: &str, rests: u64) -> [Edges; 2] {
        cx.disable_accessibility();
        cx.update(|cx| {
            cx.set_animations_enabled(true);
            cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
        });
        motion::freeze_clock(Some(Instant::now()));
        let (_, window) = cx.add_window_view(|_, _| Bar);
        window.run_until_parked();
        let from = window.debug_bounds(on).unwrap().center();
        let mut finger = Touch::default();
        let act = |finger: &mut Touch, gesture: Option<Gesture>, window: &mut VisualTestContext| {
            if let Some(gesture) = gesture {
                let taken = window.update(|window, cx| {
                    let window = RefCell::new(window);
                    let cx = RefCell::new(cx);
                    touch::give(gesture, Default::default(), |input| {
                        window.borrow_mut().dispatch_event(input, *cx.borrow_mut())
                    })
                });
                finger.answered(gesture, taken);
            }
            motion::advance(Duration::from_millis(16));
            window.update(|window, _| window.refresh());
            window.run_until_parked();
        };
        assert!(finger.down(0, from, motion::now()));
        window.simulate_event(ScrollWheelEvent {
            position: from,
            touch_phase: TouchPhase::Started,
            ..Default::default()
        });
        act(&mut finger, Some(Gesture::Touch { position: from }), window);
        if rests > 0 {
            motion::advance(Duration::from_millis(rests));
            let (rest, hold) = (finger.rest(motion::now()), finger.hold(motion::now()));
            act(&mut finger, rest, window);
            act(&mut finger, hold, window);
        }
        for step in 1..=30 {
            let moved = finger.motion(0, from - point(px(0.), px(4. * step as f32)));
            act(&mut finger, moved, window);
        }
        let held = edges(pill);
        let lifted = finger.up(0, motion::now());
        act(&mut finger, lifted, window);
        for _ in 0..60 {
            act(&mut finger, None, window);
        }
        motion::freeze_clock(None);
        [held, edges(pill)]
    }

    #[skaera::test]
    fn a_finger_stretches_the_tabs_pill(cx: &mut TestAppContext) {
        let [held, after] = pushed_up(cx, "tab-1", "pill", 0);
        assert!(held.top < -8. && held.right < 0., "{held:?}");
        assert_eq!(after, Edges::default());
    }

    /// By then the tabs have it, to slide along them.
    #[skaera::test]
    fn a_finger_that_rested_does_too(cx: &mut TestAppContext) {
        let [held, after] = pushed_up(cx, "tab-1", "pill", 320);
        assert!(held.top < -8., "{held:?}");
        assert_eq!(after, Edges::default());
    }

    #[skaera::test]
    fn a_finger_stretches_a_button_thats_a_pill(cx: &mut TestAppContext) {
        for rests in [0, 320] {
            let [held, after] = pushed_up(cx, "tab-2", "today-press", rests);
            assert!(held.top < -8., "{held:?}, rested {rests}");
            assert_eq!(after, Edges::default());
        }
    }

    #[test]
    fn the_edge_thats_pushed_goes_and_the_other_stays() {
        let bounds = Bounds::new(point(px(20.), px(50.)), size(px(100.), px(50.)));
        assert_eq!(past(bounds, point(px(60.), px(60.))), (0., 0.));
        assert_eq!(past(bounds, point(px(150.), px(40.))), (30., -10.));
        let pushed = Edges::of(give(400.), 0.);
        assert!(pushed.right > 17. && pushed.right <= GIVES);
        assert_eq!(pushed.left, 0.);
        assert!(pushed.top > 1.5 && pushed.bottom == -pushed.top);
        let moved = pushed.moved(bounds);
        assert_eq!(moved.left(), bounds.left());
        assert_eq!(moved.center().y, bounds.center().y);
        // Twice as hard, less than twice as far.
        assert!(give(80.) < 2. * give(40.));
        assert_eq!(give(-40.), -give(40.));
    }
}
