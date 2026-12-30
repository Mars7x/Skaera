//! What's under a search bar or rows that come and go, laid out once for all of their way.

use skaera::{
    AnyElement, App, AvailableSpace, Bounds, ContentMask, Element, ElementId, GlobalElementId,
    IntoElement, LayoutId, Pixels, Style, Window, px, relative, size,
};
use std::cell::Cell;
use std::rc::Rc;

/// How much of the room that's taken now is to be given back once all is still, in points: less
/// than nothing where more is taken yet. One for each page, made anew each frame, for what takes
/// room ([`crate::SearchBar::making_room`], [`super::OpeningRows::making_room`]) and what's
/// under it ([`steady`]).
#[derive(Clone, Default)]
pub struct Room(Rc<Cell<f32>>);

impl Room {
    pub(crate) fn takes(&self, now: f32, then: f32) {
        self.0.set(self.0.get() + now - then);
    }
}

/// `child`, filling what the rest of its column leaves. While that grows by `room`, it's as tall
/// as it's going to be, with its foot cut off: it slides, and nothing in it is laid out again
/// and again.
pub fn steady(room: &Room, child: impl IntoElement) -> Steady {
    Steady {
        room: room.clone(),
        child: child.into_any_element(),
    }
}

/// See [`steady`].
pub struct Steady {
    room: Room,
    child: AnyElement,
}

/// How much too short it may be on the way, in points, which isn't seen at a page's foot. A page
/// that shrinks by more is laid out as it goes, or there'd be a gap under it.
const UNSEEN: f32 = 8.;

impl IntoElement for Steady {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Steady {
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
        let mut style = Style::default();
        style.size = size(relative(1.).into(), relative(1.).into());
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // Stay continuous across the allowance. Switching from zero to
        // -UNSEEN in one frame resized an entire month mid-transition.
        let left = self.room.0.get().max(-UNSEEN);
        let whole = size(bounds.size.width, bounds.size.height + px(left));
        window.with_content_mask(Some(ContentMask::new(bounds)), |window| {
            let whole = whole.map(AvailableSpace::Definite);
            self.child.prepaint_as_root(bounds.origin, whole, window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask::new(bounds)), |window| {
            self.child.paint(window, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::{self, OpeningRows};
    use skaera::prelude::*;
    use skaera::{Context, TestAppContext, canvas, div};
    use std::time::Duration;

    struct Page {
        row: bool,
        tall: Rc<Cell<f32>>,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (room, tall) = (Room::default(), self.tall.clone());
            let rows = OpeningRows::new("rows").making_room(&room);
            let rows = match self.row {
                true => rows.row("row", div().h(px(40.)).w_full()),
                false => rows,
            };
            let see = move |bounds: Bounds<Pixels>, _: &mut Window, _: &mut App| {
                tall.set(bounds.size.height.into());
            };
            let view = canvas(see, |_, _, _, _| {}).size_full();
            let view = div().flex_1().min_h_0().child(steady(&room, view));
            div().h(px(200.)).w(px(100.)).flex().flex_col().child(rows).child(view)
        }
    }

    #[skaera::test]
    fn a_page_is_as_tall_as_itll_be_once_what_goes_has_gone(cx: &mut TestAppContext) {
        cx.update(|cx| cx.set_animations_enabled(true));
        motion::freeze_clock(Some(motion::now()));
        let tall = Rc::new(Cell::new(0.));
        let seen = tall.clone();
        let (page, window) = cx.add_window_view(|_, _| Page { row: true, tall });
        window.run_until_parked();
        assert_eq!(seen.get(), 160.);
        page.update(window, |page, cx| {
            page.row = false;
            cx.notify();
        });
        window.run_until_parked();
        for _ in 0..60 {
            assert_eq!(seen.get(), 200.);
            motion::advance(Duration::from_millis(16));
            window.update(|window, cx| window.run_next_frame(cx));
            window.run_until_parked();
        }
        motion::freeze_clock(None);
    }

    #[skaera::test]
    fn closing_search_counts_returning_rows_on_the_first_frame(cx: &mut TestAppContext) {
        struct Search(bool);
        impl Render for Search {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let room = Room::default();
                let bar = crate::SearchBar::new("search", self.0).making_room(&room);
                let mut rows = OpeningRows::new("rows").making_room(&room);
                if !self.0 {
                    rows = rows.row("month", div().h(px(40.))).row("days", div().h(px(28.)));
                }
                let grid = div().size_full().debug_selector(|| "grid".into());
                div().h(px(600.)).w(px(360.)).flex().flex_col()
                    .child(bar)
                    .child(div().flex_none().child(rows))
                    .child(div().flex_1().min_h_0().child(steady(&room, grid)))
            }
        }
        cx.update(|cx| cx.set_animations_enabled(true));
        motion::freeze_clock(Some(motion::now()));
        let (view, window) = cx.add_window_view(|_, _| Search(true));
        window.run_until_parked();
        for open in [false, true, false, true, false] {
            view.update(window, |view, cx| {
                view.0 = open;
                cx.notify();
            });
            window.run_until_parked();
            let mut last = px(536.);
            for frame in 0..36 {
                let height = window.debug_bounds("grid").unwrap().size.height;
                if open {
                    assert_eq!(height, px(544.));
                } else {
                    assert!((height - last).abs() <= px(3.), "frame {frame}: {last:?} to {height:?}");
                    last = height;
                }
                motion::advance(Duration::from_millis(16));
                window.update(|window, cx| window.run_next_frame(cx));
                window.run_until_parked();
            }
        }
        motion::freeze_clock(None);
    }
}
