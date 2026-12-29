//! A page that comes in from its tab's side, a part of it at a time.

use super::{ENTER, Layer, ease_out, elapsed, layer, progress};
use skaera::{
    AnyElement, App, Axis, Bounds, Element, ElementId, Float, GlobalElementId, IntoElement,
    LayoutId, Pixels, Point, Window, div, point, prelude::*, px,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

/// How far a part comes from, in points.
const FAR: f32 = 28.;
/// How long what was there takes to go, and when the first part sets off, in seconds: hardly any
/// of the last page is left by then. Both at once were words over words.
const GO: f32 = 0.1;
const FIRST: f32 = 0.05;
/// How long each part takes, and how long after the last one it starts. Any closer, they look
/// like one.
const EACH: f32 = 0.26;
const AFTER: f32 = 0.05;
/// How many start one after another. The rest come with the last of them, so that a long page
/// is there as soon as a short one.
const MOST: usize = 4;
/// Until the last is in its place.
pub(super) const LASTS: f32 = FIRST + AFTER * (MOST - 1) as f32 + EACH;

thread_local! {
    /// The page that's being laid out as it comes in.
    static TURN: RefCell<Option<Turn>> = const { RefCell::new(None) };
}

/// One page taking another's place.
#[derive(Clone)]
pub(super) struct Turn {
    since: Instant,
    /// Where it comes from.
    from: Point<Pixels>,
    /// How many of its parts have been given a turn.
    taken: Rc<Cell<usize>>,
}

impl Turn {
    pub fn new(since: Instant, axis: Axis, later: bool) -> Turn {
        let far = px(if later { FAR } else { -FAR });
        Turn {
            since,
            from: match axis {
                Axis::Horizontal => point(far, px(0.)),
                Axis::Vertical => point(px(0.), far),
            },
            taken: Rc::default(),
        }
    }

    /// The part `at` in line, as it comes.
    fn part(&self, at: usize) -> Float {
        let begun = FIRST + AFTER * at.min(MOST - 1) as f32;
        let since = elapsed(self.since).as_secs_f32() - begun;
        let left = 1. - ease_out((since / EACH).clamp(0., 1.));
        Float {
            opacity: ease_out((since / ENTER).clamp(0., 1.)),
            offset: self.from.map(|far| far * left),
            moving: since < EACH,
            ..Float::REST
        }
    }

    /// What was there, going the other way.
    pub fn going(&self) -> Rc<dyn Fn() -> Float> {
        let (since, from) = (self.since, self.from);
        Rc::new(move || {
            let (gone, moving) = progress(since, GO);
            Float {
                opacity: 1. - gone,
                offset: from.map(|far| far * -gone),
                moving,
                ..Float::REST
            }
        })
    }

    /// `page`, coming in whole unless it has parts to come one by one.
    pub fn whole(&self, page: impl IntoElement) -> Whole {
        let turn = self.clone();
        let now = move || match turn.taken.get() {
            0 => turn.part(0),
            _ => Float::REST,
        };
        let page = Laid { turn: self.clone(), page: page.into_any_element() };
        Whole(layer(page).carried(Rc::new(now)))
    }
}

/// A page on its way in.
#[derive(IntoElement)]
pub(super) struct Whole(Layer);

impl RenderOnce for Whole {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().absolute().inset_0().child(self.0)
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
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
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
            // The last page is gone before the fourth part sets off.
            let gone = places(window, 100);
            assert!(!parts || gone[3].is_nan(), "one page at a time: {gone:?}");
            // Past where the fourth has set off: until then it isn't painted.
            let far: Vec<f32> = places(window, 130).iter().map(|x| x * side).collect();
            assert!(far[0] > 0. && far[0] < FAR, "on its way: {far:?}");
            if parts {
                assert!(far.windows(2).take(MOST - 1).all(|two| two[0] < two[1]), "{far:?}");
                assert!(far[3] == far[4] && far[4] == far[5], "the rest together: {far:?}");
            } else {
                assert!(far.iter().all(|x| *x == far[0]), "all at once: {far:?}");
            }
            assert_eq!(places(window, 400), [0.; 6], "in its place");
        }
        freeze_clock(None);
    }
}
