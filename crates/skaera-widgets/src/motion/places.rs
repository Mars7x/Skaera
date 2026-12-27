//! Things that go to their new places when a layout changes at once: a grid's
//! cards as another column fits, or a page's parts at a breakpoint.
//!
//! Between changes they're simply where they're laid out, so they keep up with
//! a window's edge as it's dragged.

use super::{Layer, animate, layer, now, page_progress};
use skaera::prelude::*;
use skaera::{App, Bounds, ElementId, Float, GlobalElementId, LayoutId, Pixels, Window, point, px};
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;
use std::time::Instant;

#[derive(Default)]
struct Kept {
    /// The layout they were last laid out in.
    layout: Option<u64>,
    /// Where each is laid out, as of the last frame.
    places: HashMap<ElementId, Bounds<Pixels>>,
    /// Where each was seen as the layout changed, and when that was.
    from: HashMap<ElementId, Bounds<Pixels>>,
    since: Option<Instant>,
}

impl Kept {
    /// Laid out as `layout` now: it changed, or it goes on.
    fn lay_out(&mut self, layout: u64, animate: bool) {
        let changed = self.layout.replace(layout).is_some_and(|was| was != layout);
        let places = std::mem::take(&mut self.places);
        let (at, moving) = self.since.map_or((1., false), page_progress);
        if changed && animate && !places.is_empty() {
            let from = std::mem::take(&mut self.from);
            let seen = |(id, place): (ElementId, Bounds<Pixels>)| {
                let was = from.get(&id).filter(|_| moving);
                let place = was.map_or(place, |was| between(*was, place, at));
                (id, place)
            };
            self.from = places.into_iter().map(seen).collect();
            self.since = Some(now());
        } else if !moving || !animate {
            self.from.clear();
            self.since = None;
        }
    }
}

/// `at` of the way from one place to another.
fn between(from: Bounds<Pixels>, to: Bounds<Pixels>, at: f32) -> Bounds<Pixels> {
    let mix = |from: Pixels, to: Pixels| from + (to - from) * at;
    Bounds {
        origin: point(
            mix(from.origin.x, to.origin.x),
            mix(from.origin.y, to.origin.y),
        ),
        size: skaera::size(
            mix(from.size.width, to.size.width),
            mix(from.size.height, to.size.height),
        ),
    }
}

/// Where the things in a layout are, for them to move from as it changes.
/// Made each time they're drawn, and each of them goes in
/// [`Places::holds`].
#[derive(Clone)]
pub struct Places(Rc<RefCell<Kept>>);

impl Places {
    /// The places kept under `id`. When `layout` is another than last time (a
    /// number of columns, a breakpoint), what's in them goes to its new place
    /// from its last. With animations off it's there at once.
    pub fn new(
        id: impl Into<ElementId>,
        layout: impl Hash,
        window: &mut Window,
        cx: &mut App,
    ) -> Places {
        let kept = window.use_keyed_state(id, cx, |_, _| Rc::<RefCell<Kept>>::default());
        let kept = kept.read(cx).clone();
        let mut hasher = DefaultHasher::new();
        layout.hash(&mut hasher);
        kept.borrow_mut().lay_out(hasher.finish(), animate(cx));
        Places(kept)
    }

    /// `child`, which is `id` in every layout. One that wasn't there before
    /// the layout changed grows in as the others go to their places.
    pub fn holds(&self, id: impl Into<ElementId>, child: impl IntoElement) -> Placed {
        Placed {
            id: id.into(),
            places: self.clone(),
            layer: layer(child),
        }
    }
}

/// See [`Places::holds`].
pub struct Placed {
    id: ElementId,
    places: Places,
    layer: Layer,
}

impl IntoElement for Placed {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Placed {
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
        self.layer.request_layout(id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        state: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let mut kept = self.places.0.borrow_mut();
        kept.places.insert(self.id.clone(), bounds);
        if let Some(since) = kept.since {
            let from = kept.from.get(&self.id).copied();
            // A new one grows about its middle.
            let about = if from.is_some() { 0. } else { 0.5 };
            self.layer.about = point(about, about);
            self.layer.now = Some(Rc::new(move || on_its_way(from, bounds, since)));
        }
        drop(kept);
        self.layer.prepaint(id, bounds, state, window, cx)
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
        self.layer.paint(id, bounds, state, moving, window, cx);
    }
}

/// How what was at `from` as the layout changed, `since` when, is drawn on its
/// way to `to`.
fn on_its_way(from: Option<Bounds<Pixels>>, to: Bounds<Pixels>, since: Instant) -> Float {
    let (at, moving) = page_progress(since);
    let Some(from) = from else {
        return Float {
            scale: at,
            moving,
            ..Float::REST
        };
    };
    let seen = between(from, to, at);
    // As wide as that is, so one that only grows taller isn't drawn smaller. One
    // that narrows is no larger than it needs to be to fit there, so it isn't
    // over its neighbours.
    let share = |seen: Pixels, to: Pixels| if to > px(0.) { seen / to } else { 1. };
    let wide = share(seen.size.width, to.size.width);
    let tall = share(seen.size.height, to.size.height);
    let scale = if wide > 1. { wide.min(tall.max(1. / wide)) } else { wide };
    let aside = (seen.size.width - to.size.width * scale) / 2.;
    Float {
        offset: seen.origin - to.origin + point(aside, px(0.)),
        scale,
        moving,
        ..Float::REST
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion;
    use skaera::{Context, Render, TestAppContext, div};
    use std::time::Duration;

    struct Cards {
        columns: usize,
        count: usize,
    }

    impl Render for Cards {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let places = Places::new("places", self.columns, window, cx);
            let width = 100. * self.columns as f32;
            let cards = (0..self.count).map(|index| {
                let card = div().size(px(100.)).debug_selector(move || format!("card-{index}"));
                places.holds(index, card)
            });
            div().w(px(width)).flex().flex_wrap().children(cards)
        }
    }

    fn on(window: &mut skaera::VisualTestContext, milliseconds: u64) {
        motion::advance(Duration::from_millis(milliseconds));
        window.update(|window, _| window.refresh());
        window.run_until_parked();
    }

    /// Where the third card is drawn: it starts the second row of two.
    fn third(places: &Places) -> Float {
        let kept = places.0.borrow();
        let id = ElementId::from(2usize);
        let to = kept.places[&id];
        kept.since.map_or(Float::REST, |since| on_its_way(kept.from.get(&id).copied(), to, since))
    }

    #[skaera::test]
    fn cards_go_to_their_places_as_the_columns_change(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_animations_enabled(true));
        motion::freeze_clock(Some(motion::now()));
        let (view, window) = cx.add_window_view(|_, _| Cards {
            columns: 3,
            count: 4,
        });
        window.run_until_parked();
        let places = |window: &mut skaera::VisualTestContext| {
            // As of the frame drawn last: the same columns change nothing.
            window.debug_bounds("card-2").expect("a card").origin
        };
        assert_eq!(places(window), point(px(200.), px(0.)));
        view.update(window, |cards, cx| {
            cards.columns = 2;
            cx.notify();
        });
        window.run_until_parked();
        // Laid out in its new place at once, for the pointer.
        assert_eq!(places(window), point(px(0.), px(100.)));
        on(window, 2_000);
        assert_eq!(places(window), point(px(0.), px(100.)));
        motion::freeze_clock(None);
    }

    #[test]
    fn what_changes_its_shape_starts_inside_where_it_was() {
        motion::freeze_clock(Some(motion::now()));
        let place = |x, y, wide, tall| Bounds::new(point(px(x), px(y)), skaera::size(px(wide), px(tall)));
        // A tile of two in a row, then of four, then a card beside another
        // that goes under it.
        for (from, to) in [
            (place(0., 0., 200., 80.), place(100., 0., 100., 80.)),
            (place(100., 0., 100., 80.), place(0., 90., 200., 80.)),
            (place(300., 0., 100., 300.), place(0., 200., 400., 150.)),
        ] {
            let Float { scale, offset, .. } = on_its_way(Some(from), to, motion::now());
            let seen = Bounds::new(to.origin + offset, to.size.map(|side| side * scale));
            assert!(from.contains(&seen.origin), "{seen:?}");
            assert!(seen.size.width <= from.size.width && seen.size.height <= from.size.height);
            assert_eq!((seen.center().x, seen.top()), (from.center().x, from.top()));
        }
        // One that's only taller, as its window's dragged a little narrower,
        // is as large as it was.
        for wide in [300., 298.] {
            let to = place(0., 0., wide, 200.);
            let now = on_its_way(Some(place(0., 0., 300., 120.)), to, motion::now());
            assert!((now.scale - 1.).abs() < 0.01, "{now:?}");
        }
        motion::freeze_clock(None);
    }

    #[test]
    fn a_place_is_left_for_the_next_from_where_it_was_seen() {
        motion::freeze_clock(Some(motion::now()));
        let places = Places(Rc::default());
        let id = ElementId::from(2usize);
        let place = |x: f32, y: f32| Bounds::new(point(px(x), px(y)), skaera::size(px(100.), px(100.)));
        let lay_out = |layout: u64, at: Bounds<Pixels>| {
            let mut kept = places.0.borrow_mut();
            kept.lay_out(layout, true);
            kept.places.insert(id.clone(), at);
        };
        lay_out(3, place(200., 0.));
        assert_eq!(third(&places), Float::REST);
        // Resized, but laid out as it was: it keeps up.
        lay_out(3, place(210., 0.));
        assert_eq!(third(&places), Float::REST);
        lay_out(2, place(0., 100.));
        assert_eq!(third(&places).offset, point(px(210.), px(-100.)));
        motion::advance(Duration::from_millis(80));
        let part = third(&places);
        assert!(part.moving && part.offset.x > px(10.) && part.offset.x < px(200.));
        // Back again part way: from where it's seen, with no jump.
        lay_out(3, place(210., 0.));
        let turned = third(&places);
        assert!((turned.offset.x - (part.offset.x - px(210.))).abs() < px(0.1), "{turned:?}");
        motion::advance(Duration::from_secs(2));
        lay_out(3, place(210., 0.));
        assert_eq!(third(&places), Float::REST);
        motion::freeze_clock(None);
    }
}
