//! A page that comes in from its tab's side, a part of it at a time.

use super::{ENTER, Layer, Spring, ease_out, elapsed, layer, progress};
use skaera::{
    Along, AnyElement, App, Axis, Bounds, Element, ElementId, Float, GlobalElementId, IntoElement,
    LayoutId, Pixels, Window, div, point, prelude::*, px,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

/// What pages move on. The one that goes and the first part of the one that comes share it, so
/// they stay side by side and are never read over each other.
const SPRING: Spring = Spring::lively(16.);
/// How much further each part comes than the one before it, in points, and how much later it
/// sets off, in seconds: they string out behind the first.
const BEHIND: f32 = 60.;
const AFTER: f32 = 0.025;
/// How many string out. The rest come with the last of them, so that a long page is there as
/// soon as a short one.
const MOST: usize = 4;
/// Until the last is in its place.
pub(super) const LASTS: f32 = 0.8;
/// A page's title goes only this far, and fades: it's in a bar that stays, with its buttons.
const SHORT: f32 = 24.;
/// How long a title takes to go, and when the next one sets off, in seconds.
const GO: f32 = 0.09;
const NEXT: f32 = 0.06;

thread_local! {
    /// The page that's being laid out as it comes in.
    static TURN: RefCell<Option<Turn>> = const { RefCell::new(None) };
}

/// One page taking another's place.
#[derive(Clone)]
pub(super) struct Turn {
    since: Instant,
    axis: Axis,
    /// The side it comes from: 1 for the right or below, and -1 for the other.
    side: f32,
    /// It's a title.
    short: bool,
    /// Where the page is, once it's laid out.
    place: Rc<Cell<Bounds<Pixels>>>,
    /// How many of its parts have been given a turn.
    taken: Rc<Cell<usize>>,
}

impl Turn {
    pub fn new(since: Instant, axis: Axis, later: bool, short: bool) -> Turn {
        Turn {
            since,
            axis,
            side: if later { 1. } else { -1. },
            short,
            place: Rc::default(),
            taken: Rc::default(),
        }
    }

    /// So far along the way it goes, seen only where the page is.
    fn at(&self, along: f32, opacity: f32, moving: bool) -> Float {
        let along = px(along * self.side);
        let place = self.place.get();
        Float {
            offset: match self.axis {
                Axis::Horizontal => point(along, px(0.)),
                Axis::Vertical => point(px(0.), along),
            },
            opacity,
            moving,
            within: (moving && !self.short).then_some(place),
            ..Float::REST
        }
    }

    /// The part `at` in line, as it comes.
    fn part(&self, at: usize) -> Float {
        let since = elapsed(self.since).as_secs_f32();
        let moving = since < LASTS;
        let left = |begun: f32| match moving {
            true => SPRING.after(1., 0., (since - begun).max(0.)).0,
            false => 0.,
        };
        if self.short {
            let shown = ease_out(((since - NEXT) / ENTER).clamp(0., 1.));
            return self.at(SHORT * left(NEXT), shown, moving);
        }
        let behind = at.min(MOST - 1) as f32;
        let far = f32::from(self.place.get().size.along(self.axis)) + BEHIND * behind;
        self.at(far * left(AFTER * behind), 1., moving)
    }

    /// What was there, going the other way.
    pub fn going(&self) -> Rc<dyn Fn() -> Float> {
        let turn = self.clone();
        Rc::new(move || {
            if turn.short {
                let (gone, moving) = progress(turn.since, GO);
                return turn.at(-SHORT * gone, 1. - gone, moving);
            }
            let first = turn.part(0);
            let far = turn.place.get().size.along(turn.axis);
            let along = f32::from(first.offset.along(turn.axis)) * turn.side - f32::from(far);
            // Once it's there, there's nothing left of it.
            turn.at(along, if first.moving { 1. } else { 0. }, first.moving)
        })
    }

    /// `page`, coming in whole unless it has parts to come one by one. This isn't a component,
    /// as what's inside one goes by another name: all that `page` keeps between frames would
    /// start again as it sets off, and once more as it's there.
    pub fn whole(&self, page: AnyElement) -> impl IntoElement + use<> {
        let turn = self.clone();
        let now = move || match turn.taken.get() {
            0 => turn.part(0),
            _ => Float::REST,
        };
        let page = Laid { turn: self.clone(), page };
        div().absolute().inset_0().child(layer(page).carried(Rc::new(now)))
    }
}

/// The page itself, whose parts find its turn as they're laid out.
struct Laid {
    turn: Turn,
    page: AnyElement,
}

impl IntoElement for Laid {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Laid {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.page.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.turn.place.set(bounds);
        self.turn.taken.set(0);
        let around = TURN.replace(Some(self.turn.clone()));
        self.page.prepaint(window, cx);
        TURN.set(around);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.page.paint(window, cx);
    }
}

/// A part of a page, such as a group of settings: as a tab brings that page
/// ([`super::Crossfade::along`]), its parts come in from the tab's side one after another. At
/// any other time it's only `child`.
pub fn in_turn(child: impl IntoElement) -> InTurn {
    InTurn(layer(child))
}

/// See [`in_turn`].
pub struct InTurn(Layer);

impl IntoElement for InTurn {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for InTurn {
    type RequestLayoutState = ();
    type PrepaintState = bool;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        self.0.request_layout(id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        // One in another comes with that.
        let turn = TURN.take();
        if let Some(turn) = turn.clone() {
            let at = turn.taken.replace(turn.taken.get() + 1);
            self.0.now = Some(Rc::new(move || turn.part(at)));
        }
        let moving = self.0.prepaint(id, bounds, state, window, cx);
        TURN.set(turn);
        moving
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        moving: &mut bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.0.paint(id, bounds, state, moving, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{advance, crossfade, freeze_clock, now};
    use super::*;
    use skaera::{Hsla, VisualTestContext};
    use std::time::Duration;

    /// The tab that's shown, and whether its page is in parts.
    struct Page(usize, bool);

    const PARTS: [u32; 6] = [0x110000, 0x220000, 0x330000, 0x440000, 0x550000, 0x660000];

    impl skaera::Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut skaera::Context<Self>) -> impl IntoElement {
            let parts = PARTS.map(|colour| {
                let part = div().w_full().h(px(20.)).bg(skaera::rgb(colour));
                match self.1 {
                    true => in_turn(part).into_any_element(),
                    false => part.into_any_element(),
                }
            });
            let page = div().size_full().children(parts);
            let page = crossfade("tabs", self.0, skaera::black(), page);
            div().size_full().child(page.along(self.0, Axis::Horizontal))
        }
    }

    /// How far from its place each part is, once `ms` more have gone.
    fn places(window: &mut VisualTestContext, ms: u64) -> Vec<f32> {
        for _ in 0..ms / 10 {
            advance(Duration::from_millis(10));
            window.update(|window, cx| window.run_next_frame(cx));
            window.run_until_parked();
        }
        window.update(|window, _| {
            let scale = window.scale_factor();
            let fills: Vec<_> = window.rendered_scene().fills().collect();
            let place = |colour| {
                let colour = Hsla::from(skaera::rgb(colour));
                // The page that comes is painted over the one that goes.
                let part = fills.iter().rfind(|(_, fill)| fill.l == colour.l && fill.s == colour.s && fill.a > 0.);
                part.map_or(f32::NAN, |(bounds, _)| bounds.left().0 / scale)
            };
            PARTS.map(place).to_vec()
        })
    }

    #[skaera::test]
    fn a_tab_scrolls_during_motion(cx: &mut skaera::TestAppContext) {
        use skaera::{ScrollDelta, ScrollWheelEvent, size};
        struct Tabs(usize);
        impl skaera::Render for Tabs {
            fn render(&mut self, _: &mut Window, _: &mut skaera::Context<Self>) -> impl IntoElement {
                let row = div().w_full().h(px(500.)).bg(skaera::rgb(PARTS[self.0]));
                let page = div().id("scroll").size_full().overflow_y_scroll().child(row);
                crossfade("tabs", self.0, skaera::black(), page).along(self.0, Axis::Horizontal)
            }
        }
        cx.disable_accessibility();
        cx.update(|cx| cx.set_animations_enabled(true));
        freeze_clock(Some(now()));
        let (tabs, window) = cx.add_window_view(|_, _| Tabs(0));
        window.simulate_resize(size(px(300.), px(200.)));
        window.run_until_parked();
        tabs.update(window, |tabs, cx| {
            tabs.0 = 1;
            cx.notify();
        });
        window.run_until_parked();
        places(window, 180);
        for step in 1..=5 {
            window.simulate_event(ScrollWheelEvent {
                position: point(px(150.), px(100.)),
                delta: ScrollDelta::Pixels(point(px(0.), px(-10.))),
                ..Default::default()
            });
            places(window, 10);
            let top = window.update(|window, _| {
                let colour = Hsla::from(skaera::rgb(PARTS[1]));
                let (bounds, _) = window.rendered_scene().fills().find(|(_, c)| c.l == colour.l).unwrap();
                bounds.top().0 / window.scale_factor()
            });
            assert!((top + 10. * step as f32).abs() < 1., "step {step}: {top}");
        }
        freeze_clock(None);
    }

    /// A page that comes in by itself too the first time it's drawn.
    struct Once(usize);

    impl skaera::Render for Once {
        fn render(&mut self, _: &mut Window, _: &mut skaera::Context<Self>) -> impl IntoElement {
            let part = div().w_full().h(px(20.)).bg(skaera::rgb(PARTS[0]));
            let page = div().size_full().child(super::super::appear("once", (), part).rise());
            let page = crossfade("tabs", self.0, skaera::black(), page);
            div().size_full().child(page.along(self.0, Axis::Horizontal))
        }
    }

    /// What a page keeps, it has still when it's there and drawn again.
    #[skaera::test]
    fn a_page_doesnt_start_again_once_its_there(cx: &mut skaera::TestAppContext) {
        cx.disable_accessibility();
        cx.update(|cx| cx.set_animations_enabled(true));
        freeze_clock(Some(now()));
        let (page, window) = cx.add_window_view(|_, _| Once(0));
        window.run_until_parked();
        places(window, 600);
        let top = |window: &mut VisualTestContext| {
            window.update(|window, _| {
                let colour = Hsla::from(skaera::rgb(PARTS[0]));
                let scale = window.scale_factor();
                let scene = window.rendered_scene();
                let mut fills = scene.fills().collect::<Vec<_>>().into_iter().rev();
                let part = fills.find(|(_, fill)| fill.l == colour.l && fill.s == colour.s);
                part.map(|(bounds, fill)| (bounds.top().0 / scale, fill.a))
            })
        };
        assert_eq!(top(window), Some((0., 1.)));
        page.update(window, |page, cx| {
            page.0 = 1;
            cx.notify();
        });
        window.run_until_parked();
        places(window, 600);
        // As a press does.
        for _ in 0..2 {
            page.update(window, |_, cx| cx.notify());
            window.run_until_parked();
            assert_eq!(top(window), Some((0., 1.)), "it came in again");
        }
        freeze_clock(None);
    }

    /// Where the first part of the page that goes is, and of the one that comes.
    fn lefts(window: &mut VisualTestContext) -> (f32, f32) {
        window.update(|window, _| {
            let scale = window.scale_factor();
            let colour = Hsla::from(skaera::rgb(PARTS[0]));
            let scene = window.rendered_scene();
            let first = scene.fills().filter(|(_, fill)| fill.l == colour.l && fill.s == colour.s);
            let lefts: Vec<f32> = first.map(|(bounds, _)| bounds.left().0 / scale).collect();
            assert_eq!(lefts.len(), 2);
            (lefts[0], lefts[1])
        })
    }

    #[skaera::test]
    fn a_tabs_page_comes_from_its_side_a_part_at_a_time(cx: &mut skaera::TestAppContext) {
        cx.disable_accessibility();
        cx.update(|cx| cx.set_animations_enabled(true));
        freeze_clock(Some(now()));
        let (page, window) = cx.add_window_view(|_, _| Page(0, true));
        window.run_until_parked();
        assert_eq!(places(window, 0), [0.; 6], "there from the start");
        for (tab, parts) in [(1, true), (0, true), (1, false)] {
            page.update(window, |page, cx| {
                *page = Page(tab, parts);
                cx.notify();
            });
            window.run_until_parked();
            let side = if tab == 1 { 1. } else { -1. };
            let far: Vec<f32> = places(window, 120).iter().map(|x| x * side).collect();
            let wide = window.update(|window, _| f32::from(window.viewport_size().width));
            assert!(far[0] > 0. && far[0] < wide, "on its way: {far:?}");
            if parts {
                assert!(far.windows(2).take(MOST - 1).all(|two| two[0] < two[1]), "{far:?}");
                assert!(far[3] == far[4] && far[4] == far[5], "the rest together: {far:?}");
            } else {
                assert!(far.iter().all(|x| *x == far[0]), "all at once: {far:?}");
            }
            // The one that goes is right beside it, and never under it.
            let went = lefts(window).0 * side;
            assert!((far[0] - went - wide).abs() < 1.5, "{went} {far:?}");
            assert_eq!(places(window, 800), [0.; 6], "in its place");
        }
        freeze_clock(None);
    }
}
