//! A page that comes in from its tab's side, a part of it at a time.

use super::{ENTER, Layer, Spring, ease_out, elapsed, layer, now, progress};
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

/// Rank only visible parts. A heading borrows the rank of the following row.
#[derive(Clone, Copy, Default)]
enum Kind {
    #[default]
    Row,
    Heading,
    Card,
    GridHeading,
    Group,
    Tile(usize, usize),
}

#[derive(Clone, Copy, Default)]
struct Part {
    order: usize,
    rank: f32,
    lead: f32,
    mirrored_lead: f32,
    tile: bool,
}

impl Part {
    fn tile(order: usize, row: usize, column: usize, columns: usize, side: f32) -> Self {
        let across = column as f32 / columns.saturating_sub(1).max(1) as f32;
        let across = if columns <= 1 || side > 0. { across } else { 1. - across };
        Self {
            order,
            rank: (row as f32 * 0.9 + across * 1.2).min(3.),
            lead: ((1.2 - row as f32 * 0.6).max(0.) + (1. - across) * 1.8).min(3.),
            mirrored_lead: (1.2 - row as f32 * 0.6).max(0.) + across * 1.8,
            tile: true,
        }
    }
}

#[derive(Clone, Copy)]
struct Exit {
    start: Instant,
    side: f32,
    reverse: bool,
}

fn remaining(t: f32) -> f32 {
    if t >= LASTS { 0. } else { SPRING.after(1., 0., t.max(0.)).0 }
}

/// Only two pages are kept. Sample into plain distances when reversing so
/// repeated taps never accumulate closures referring to earlier transitions.
pub(super) struct Tabs {
    index: usize,
    current: Turn,
    previous: Option<(usize, Turn)>,
}

impl Tabs {
    pub fn new(index: usize) -> Self {
        let mut current = Turn::new(now(), Axis::Horizontal, true, false);
        current.idle = true;
        Self { index, current, previous: None }
    }

    pub fn show(&mut self, index: usize, animate: bool) -> Turn {
        if !animate || (!self.current.idle && elapsed(self.current.since).as_secs_f32() >= LASTS) {
            *self = Self::new(if animate { self.index } else { index });
        }
        if index != self.index {
            let mut next = Turn::new(now(), Axis::Horizontal, index > self.index, false);
            if let Some((old, departing)) = &self.previous && *old == index {
                let width = f32::from(departing.place.get().size.width);
                let offset = next.side * width * (1. - remaining(elapsed(self.current.since).as_secs_f32()));
                next.resume = Some(Rc::new(departing.parts.borrow().iter()
                    .map(|part| offset + departing.distance(*part)).collect()));
            }
            self.current.exit.set(Some(Exit {
                start: next.since,
                side: next.side,
                reverse: next.resume.is_some(),
            }));
            self.previous = Some((self.index, std::mem::replace(&mut self.current, next)));
            self.index = index;
        }
        self.current.clone()
    }
}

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
    idle: bool,
    parts: Rc<RefCell<Vec<Part>>>,
    exit: Rc<Cell<Option<Exit>>>,
    resume: Option<Rc<Vec<f32>>>,
    first_grid_row: Rc<Cell<Option<usize>>>,
    rows: Rc<Cell<usize>>,
    /// A clipped card carries its rows. Their stagger is relative to its leading edge.
    card: Option<Part>,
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
            idle: false,
            parts: Rc::default(),
            exit: Rc::default(),
            resume: None,
            first_grid_row: Rc::default(),
            rows: Rc::default(),
            card: None,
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

    pub fn active(&self) -> Option<Instant> {
        (!self.idle).then_some(self.since)
    }

    fn assign(&self, kind: Kind) -> Part {
        let order = self.taken.replace(self.taken.get() + 1);
        let rank = self.rows.get();
        let part = match kind {
            Kind::GridHeading => {
                self.first_grid_row.set(None);
                Part { order, ..Part::default() }
            }
            Kind::Tile(index, columns) => {
                let row = index / columns;
                let first = self.first_grid_row.get().unwrap_or(row);
                self.first_grid_row.set(Some(first));
                Part::tile(order, row.saturating_sub(first), index % columns, columns, self.side)
            }
            Kind::Heading | Kind::Card | Kind::Row | Kind::Group => {
                if matches!(kind, Kind::Row) {
                    self.rows.set(rank + 1);
                }
                Part { order, rank: (rank as f32 * (5.1 / 9.)).min(5.1), ..Part::default() }
            }
        };
        self.parts.borrow_mut().push(part);
        part
    }

    fn distance(&self, part: Part) -> f32 {
        let exit = self.exit.get();
        let t = exit.map_or_else(now, |exit| exit.start)
            .saturating_duration_since(self.since).as_secs_f32();
        let width = f32::from(self.place.get().size.width);
        let (gap, delay) = if part.tile { (12., 0.023) } else { (10., 0.011) };
        let mut x = if self.idle || t >= LASTS {
            0.
        } else if let Some(start) = &self.resume {
            // A return can start well after the page has left the screen.
            // Keep each part at its sampled position, with less delay for
            // short reversals and the full stagger for a whole page.
            let from = start.get(part.order).or_else(|| start.first()).copied()
                .unwrap_or(self.side * width);
            let travel = (from.abs() / width.max(1.)).min(1.);
            from * remaining(t - delay * part.rank * travel)
        } else {
            self.side * (width + gap * part.rank) * remaining(t - delay * part.rank)
        };
        if let Some(exit) = exit {
            let rest = remaining(elapsed(exit.start).as_secs_f32());
            x *= rest;
            if part.tile && !exit.reverse {
                let lead = if exit.side == self.side { part.lead } else {
                    // Mirror across the columns on the return trip.
                    part.mirrored_lead
                };
                x -= exit.side * 16. * lead * 4. * rest * (1. - rest);
            }
        }
        x
    }

    fn sample(&self, part: Part) -> Float {
        if self.axis == Axis::Vertical || self.short {
            return self.part(part.order);
        }
        if self.idle && self.exit.get().is_none() {
            return Float::REST;
        }
        let mut value = self.at(self.distance(part) * self.side, 1., true);
        if let Some(card) = self.card {
            value.offset.x -= px(self.distance(card));
            // The outer layer already clips to the page in window coordinates.
            value.within = None;
        }
        value.moving = self.exit.get().map_or_else(
            || elapsed(self.since).as_secs_f32() < LASTS,
            |exit| elapsed(exit.start).as_secs_f32() < LASTS,
        );
        value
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
            0 => turn.sample(Part::default()),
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
        // A full-height tab can paint past the safe edge. Its horizontal
        // motion must use that same vertical clip, including on the way out.
        self.turn.place.set(match self.turn.axis {
            Axis::Horizontal => window.page_paint_bounds(bounds),
            Axis::Vertical => bounds,
        });
        self.turn.taken.set(0);
        self.turn.rows.set(0);
        self.turn.parts.borrow_mut().clear();
        self.turn.first_grid_row.set(None);
        let around = TURN.replace(Some(self.turn.clone()));
        self.page.prepaint(window, cx);
        TURN.set(around);
        if self.turn.taken.get() == 0 {
            self.turn.parts.borrow_mut().push(Part::default());
        }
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
    InTurn(layer(child), Kind::Row, false)
}

pub(crate) fn group(child: impl IntoElement) -> InTurn {
    InTurn(layer(child), Kind::Group, false)
}

/// A heading that travels with the leading cell of the next grid.
pub fn grid_heading(child: impl IntoElement) -> InTurn {
    InTurn(layer(child), Kind::GridHeading, false)
}

pub(crate) fn heading(child: impl IntoElement) -> InTurn {
    InTurn(layer(child), Kind::Heading, false)
}

/// The rounded mask and background travel together, with the first visible row.
pub(crate) fn card(child: impl IntoElement) -> InTurn {
    InTurn(layer(child), Kind::Card, false)
}

/// A custom grid cell, including its caption. Pass the zero-based item index and column count.
pub fn tile(index: usize, columns: usize, child: impl IntoElement) -> InTurn {
    InTurn(layer(child), Kind::Tile(index, columns.max(1)), false)
}

/// See [`in_turn`].
pub struct InTurn(Layer, Kind, bool);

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
        if matches!(self.1, Kind::Group)
            && TURN.with_borrow(|turn| turn.as_ref().is_some_and(|t| t.axis == Axis::Horizontal))
        {
            return self.0.prepaint(id, bounds, state, window, cx);
        }
        let turn = TURN.take();
        if let Some(turn) = turn.clone()
            && bounds.intersects(&turn.place.get())
        {
            let part = turn.assign(self.1);
            if matches!(self.1, Kind::Card) && turn.axis == Axis::Horizontal {
                TURN.set(Some(Turn { card: Some(part), ..turn.clone() }));
            }
            if part.tile && turn.idle {
                self.2 = true;
            }
            self.0.now = Some(Rc::new(move || turn.sample(part)));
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
        if self.2 && let Some(now) = self.0.now.take() {
            window.paint_on_departure(bounds.center(), now, cx, |window, cx| {
                self.0.paint(id, bounds, state, moving, window, cx)
            });
        } else {
            self.0.paint(id, bounds, state, moving, window, cx);
        }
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
    fn moving_tabs_keep_the_home_inset_visible(cx: &mut skaera::TestAppContext) {
        struct Tabs(usize);
        impl skaera::Render for Tabs {
            fn render(&mut self, _: &mut Window, _: &mut skaera::Context<Self>) -> impl IntoElement {
                let tile = div().w_full().h(px(480.)).bg(skaera::rgb(PARTS[self.0]));
                let page = div().size_full().overflow_hidden().child(in_turn(tile));
                let turn = crossfade("tabs", self.0, skaera::black(), page).along(self.0, Axis::Horizontal);
                div().size_full().child(crate::navigation::floating::over(turn.into_any_element()))
            }
        }
        cx.disable_accessibility();
        cx.update(|cx| cx.set_animations_enabled(true));
        freeze_clock(Some(now()));
        let (tabs, window) = cx.add_window_view(|_, _| Tabs(0));
        window.simulate_typing_on_screen();
        window.simulate_keyboard(px(34.), skaera::size(px(360.), px(400.)));
        window.run_until_parked();
        for index in [1, 0] {
            tabs.update(window, |tabs, cx| {
                tabs.0 = index;
                cx.notify();
            });
            window.run_until_parked();
            for ms in [100, 80, 400] {
                places(window, ms);
                window.update(|w, _| {
                    let scale = w.scale_factor();
                    let mut tiles = 0;
                    for quad in w.rendered_scene().quads() {
                        if (quad.bounds.size.height.0 / scale - 480.).abs() < 0.5 {
                            tiles += 1;
                            assert_eq!(quad.content_mask.bounds.bottom().0 / scale, 434., "at {ms}ms");
                        }
                    }
                    assert!(tiles > 0);
                });
            }
        }
        freeze_clock(None);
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
                assert!(far.windows(2).all(|two| two[0] < two[1]), "{far:?}");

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

    #[test]
    fn tight_ranks_pair_headings_and_bound_long_pages() {
        let turn = Turn::new(now(), Axis::Horizontal, true, false);
        for i in 0..100 {
            let heading = turn.assign(Kind::Heading);
            let first = turn.assign(Kind::Row);
            let next = turn.assign(Kind::Row);
            assert_eq!(heading.rank, first.rank);
            assert!(next.rank <= 5.1);
            if i < 4 {
                assert!(first.rank < next.rank);
            }
        }
        let grid = turn.assign(Kind::GridHeading);
        let first = turn.assign(Kind::Tile(200, 2));
        assert_eq!(grid.rank, first.rank);
        for side in [1., -1.] {
            for columns in 2..8 {
                let first = Part::tile(0, 0, 0, columns, side);
                let last = Part::tile(0, 0, columns - 1, columns, side);
                assert_eq!(first.rank < last.rank, side > 0.);
                assert_eq!(first.lead > last.lead, side > 0.);
                assert!(Part::tile(0, 50000, 1, columns, side).rank <= 3.);
            }
        }
    }

    #[skaera::test]
    fn preferences_clip_travels_with_the_first_row(cx: &mut skaera::TestAppContext) {
        struct Settings(usize);
        impl skaera::Render for Settings {
            fn render(&mut self, _: &mut Window, _: &mut skaera::Context<Self>) -> impl IntoElement {
                let style = crate::style::Style::for_scheme(
                    "Inter".into(), self.0 == 1, crate::style::DEFAULT_ACCENT,
                );
                let card = crate::PreferencesGroup::new()
                    .inset(self.0 == 0)
                    .rows([27., 31.].map(|h| div().w_full().h(px(h)).bg(skaera::red())))
                    .build(&style);
                let page = div().size_full().px(px(60.)).child(card);
                crossfade("settings", self.0, skaera::black(), page).along(self.0, Axis::Horizontal)
            }
        }
        cx.disable_accessibility();
        cx.update(|cx| cx.set_animations_enabled(true));
        freeze_clock(Some(now()));
        let (page, window) = cx.add_window_view(|_, _| Settings(0));
        window.simulate_resize(skaera::size(px(360.), px(600.)));
        window.run_until_parked();
        for index in [1, 0] {
            page.update(window, |page, cx| {
                page.0 = index;
                cx.notify();
            });
            window.run_until_parked();
            let edges = |window: &mut VisualTestContext| window.update(|window, _| {
                let scale = window.scale_factor();
                let row = |height: f32| {
                    let quad = window.rendered_scene().quads().iter().rev()
                        .find(|q| (q.bounds.size.height.0 / scale - height).abs() < 0.5).unwrap();
                    let clip = quad.content_mask.bounds;
                    (quad.bounds.left().0 / scale, clip.left().0 / scale, clip.right().0 / scale)
                };
                (row(27.), row(31.))
            });
            places(window, 210);
            let (first, second) = edges(window);
            places(window, 650);
            let (rest, _) = edges(window);
            let shift = first.0 - rest.0;
            assert!(shift.abs() > 10., "{first:?} vs {rest:?}");
            assert!((first.1 - rest.1 - shift).abs() < 1. && (first.2 - rest.2 - shift).abs() < 1.,
                "clip {first:?} vs {rest:?}");
            assert_eq!((first.1, first.2), (second.1, second.2));
            assert!((second.0 - first.0) * shift.signum() > 0., "rows must still trail");
        }
        freeze_clock(None);
    }

    struct Mixed(usize);
    impl skaera::Render for Mixed {
        fn render(&mut self, _: &mut Window, _: &mut skaera::Context<Self>) -> impl IntoElement {
            let mut page = div().size_full().flex().flex_col();
            for (index, colour) in PARTS.into_iter().enumerate() {
                let item = div().w_full().h(px(20.)).bg(skaera::rgb(colour));
                page = page.child(if self.0 == 0 {
                    tile(index, 2, item)
                } else if index == 1 {
                    heading(item)
                } else {
                    in_turn(item)
                });
            }
            crossfade("mixed", self.0, skaera::black(), page).along(self.0, Axis::Horizontal)
        }
    }

    #[skaera::test]
    fn rows_and_tiles_follow_the_reference_and_reverse_in_place(cx: &mut skaera::TestAppContext) {
        cx.disable_accessibility();
        cx.update(|cx| cx.set_animations_enabled(true));
        freeze_clock(Some(now()));
        let (page, window) = cx.add_window_view(|_, _| Mixed(0));
        window.simulate_resize(skaera::size(px(360.), px(600.)));
        window.run_until_parked();
        let switch = |window: &mut VisualTestContext, index| {
            page.update(window, |page, cx| {
                page.0 = index;
                cx.notify();
            });
            window.run_until_parked();
        };
        switch(window, 1);
        let list = places(window, 120);
        assert!(list[0] < list[1] && list[1] == list[2] && list[2] < list[3], "{list:?}");
        let outgoing = lefts(window).0;
        let rest = remaining(0.120);
        assert!((outgoing + 360. * (1. - rest) + 48. * 4. * rest * (1. - rest)).abs() < 1.5, "{outgoing}");
        switch(window, 0);
        let resumed = places(window, 0);
        assert!((resumed[0] - outgoing).abs() <= 1., "{resumed:?} vs {outgoing}");
        places(window, 60);
        let old = lefts(window).0;
        switch(window, 1);
        assert!((places(window, 0)[0] - old).abs() <= 1.);
        places(window, 820);
        switch(window, 0);
        let grid = places(window, 120);
        for (x, j) in grid.into_iter().zip([1.2, 0., 2.1, 0.9, 3., 1.8]) {
            let expected = -(360. + 12. * j) * remaining(0.120 - 0.023 * j);
            assert!((x - expected).abs() < 1., "{x} vs {expected}");
        }
        // Return after the page has gone, but before its turn expires.
        // Repeated switches must still stagger both the rows and the tiles.
        for _ in 0..3 {
            places(window, 380);
            switch(window, 1);
            let list = places(window, 120);
            assert!(list[0] < list[1] && list[1] == list[2] && list[2] < list[3], "{list:?}");
            places(window, 380);
            switch(window, 0);
            let grid = places(window, 120);
            assert!(grid[0] < grid[1] && grid[2] < grid[0], "{grid:?}");
        }
        window.update(|_, cx| cx.set_animations_enabled(false));
        switch(window, 1);
        assert_eq!(places(window, 0), [0.; 6]);
        freeze_clock(None);
    }
}
