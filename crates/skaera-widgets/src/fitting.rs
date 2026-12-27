//! Controls in a row that drops the least important as it runs out of room,
//! and has them back as it's given more: a header's buttons as its window
//! narrows. One that goes shrinks as the room it had closes, and grows
//! again as it comes back, so nothing beside it jumps.

use crate::motion::{self, Glide};
use skaera::prelude::*;
use skaera::{
    AnyElement, App, AvailableSpace, Bounds, ElementId, GlobalElementId, LayoutId, Pixels, Point,
    SharedString, Style as Layout, Window, point, px, size,
};

/// Whether each of `widths` is there, `gap` apart in `room`, the most
/// important kept longest. Of two as important, the first.
fn fits(widths: &[(f32, u8)], gap: f32, room: f32) -> Vec<bool> {
    let mut order: Vec<usize> = (0..widths.len()).collect();
    order.sort_by_key(|&index| std::cmp::Reverse(widths[index].1));
    let mut there = vec![false; widths.len()];
    let mut used = -gap;
    for index in order {
        used += gap + widths[index].0;
        // The rest are less important: none takes the place of this one.
        if used > room + 0.5 {
            break;
        }
        there[index] = true;
    }
    there
}

struct Entry {
    id: SharedString,
    what: Kind,
    child: AnyElement,
}

#[derive(Clone, Copy)]
enum Kind {
    /// A control, this important.
    Control(u8),
    /// What has the room the controls leave, and at least this.
    Filling(f32),
}

/// `Fitting::new("tools", 8.).item("search", 2, search).item("sort", 1, sort)`:
/// they take the room the row they're in has to spare, and stand at its start.
/// With something [`Fitting::filling`] among them they stand at both ends of it.
pub struct Fitting {
    id: ElementId,
    gap: f32,
    at_end: bool,
    entries: Vec<Entry>,
}

impl Fitting {
    /// A row called `id`, its controls `gap` apart.
    pub fn new(id: impl Into<ElementId>, gap: f32) -> Fitting {
        Fitting {
            id: id.into(),
            gap,
            at_end: false,
            entries: Vec::new(),
        }
    }

    /// They stand at the end of its room.
    pub fn at_end(mut self) -> Fitting {
        self.at_end = true;
        self
    }

    /// The control called `id`. Those with the least `importance` go first.
    pub fn item(
        mut self,
        id: impl Into<SharedString>,
        importance: u8,
        child: impl IntoElement,
    ) -> Fitting {
        self.entries.push(Entry {
            id: id.into(),
            what: Kind::Control(importance),
            child: child.into_any_element(),
        });
        self
    }

    /// Something among them that fills the room they leave, as a title or a
    /// search field does. Controls go for it to keep `least`, and it widens as
    /// they do. One to a row.
    pub fn filling(mut self, least: f32, child: impl IntoElement) -> Fitting {
        debug_assert!(self.least().is_none(), "one thing fills a row");
        self.entries.push(Entry {
            id: "filling".into(),
            what: Kind::Filling(least),
            // As a block's child it's as wide as the room it's given.
            child: skaera::div().child(child).into_any_element(),
        });
        self
    }

    /// The least that what fills the row is given, if anything does.
    fn least(&self) -> Option<f32> {
        self.entries.iter().find_map(|entry| match entry.what {
            Kind::Filling(least) => Some(least),
            Kind::Control(_) => None,
        })
    }
}

impl IntoElement for Fitting {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

/// How much of each is there, by its name.
type Shares = Vec<(SharedString, Glide)>;

impl Element for Fitting {
    /// How large each is.
    type RequestLayoutState = Vec<skaera::Size<Pixels>>;
    /// Where each is seen, and how much of it is.
    type PrepaintState = Vec<(Bounds<Pixels>, f32)>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let free = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
        let sizes: Vec<_> = self
            .entries
            .iter_mut()
            .map(|entry| {
                let room = match entry.what {
                    Kind::Control(_) => free,
                    // Its height, until the room there is known.
                    Kind::Filling(least) => size(px(least).into(), AvailableSpace::MaxContent),
                };
                entry.child.layout_as_root(room, window, cx)
            })
            .collect();
        let tallest = sizes
            .iter()
            .map(|size| size.height)
            .fold(px(0.), Pixels::max);
        let mut layout = Layout::default();
        layout.flex_grow = 1.;
        layout.flex_shrink = 1.;
        layout.flex_basis = px(0.).into();
        layout.min_size.width = px(0.).into();
        layout.size.height = tallest.into();
        (window.request_layout(layout, [], cx), sizes)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        sizes: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let room = f32::from(bounds.size.width);
        let widths: Vec<f32> = sizes.iter().map(|size| size.width.into()).collect();
        let controls: Vec<(f32, u8)> = self
            .entries
            .iter()
            .zip(&widths)
            .filter_map(|(entry, width)| match entry.what {
                Kind::Control(importance) => Some((*width, importance)),
                Kind::Filling(_) => None,
            })
            .collect();
        let least = self.least();
        let mut fit = fits(
            &controls,
            self.gap,
            room - least.map_or(0., |least| least + self.gap),
        )
        .into_iter();
        let there: Vec<bool> = self
            .entries
            .iter()
            .map(|entry| match entry.what {
                Kind::Control(_) => fit.next().unwrap_or(false),
                Kind::Filling(_) => true,
            })
            .collect();
        let (animate, now) = (motion::animate(cx), motion::now());
        let entries = &self.entries;
        let (shares, moving) =
            window.with_element_state(id.expect("it has an id"), |kept: Option<Shares>, _| {
                let (mut kept, mut moving) = (kept.unwrap_or_default(), false);
                let glides: Shares = entries
                    .iter()
                    .zip(&there)
                    .map(|(entry, there)| {
                        let to = if *there { 1. } else { 0. };
                        let at = kept.iter().position(|(name, _)| *name == entry.id);
                        let mut glide = at.map_or(Glide::new(to), |at| kept.swap_remove(at).1);
                        glide.head_for(to, animate);
                        (entry.id.clone(), glide)
                    })
                    .collect();
                let mut glides = glides;
                let shares: Vec<f32> = glides
                    .iter_mut()
                    .map(|(_, glide)| {
                        let (share, still) = glide.sample(now);
                        moving |= still;
                        share.clamp(0., 1.)
                    })
                    .collect();
                ((shares, moving), glides)
            });
        if moving {
            motion::next_frame(window);
        }
        // What fills it has what the rest leave, laid out anew as they go.
        let mut widths = widths;
        if let Some((filling, least)) = (self
            .entries
            .iter()
            .position(|entry| matches!(entry.what, Kind::Filling(_))))
        .zip(least)
        {
            let others = (0..shares.len()).filter(|&index| index != filling);
            let taken: f32 = others
                .map(|index| (widths[index] + self.gap) * shares[index])
                .sum();
            widths[filling] = (room - taken).max(least);
            let given = size(px(widths[filling]).into(), AvailableSpace::MaxContent);
            sizes[filling] = self.entries[filling]
                .child
                .layout_as_root(given, window, cx);
            sizes[filling].width = px(widths[filling]);
        }
        // Each takes its share of its width and of the gap beside it.
        let takes = |index: usize| (widths[index] + self.gap) * shares[index];
        let whole = ((0..shares.len()).map(takes).sum::<f32>() - self.gap).max(0.);
        let mut left = match self.at_end {
            true => bounds.right() - px(whole),
            false => bounds.left(),
        };
        let mut seen = Vec::new();
        for (index, entry) in self.entries.iter_mut().enumerate() {
            let (share, wide) = (shares[index], sizes[index]);
            let top = bounds.top() + (bounds.size.height - wide.height) / 2.;
            let place = Bounds::new(point(left, top), size(wide.width * share, wide.height));
            if share > 0. {
                let leaving = !there[index];
                window.with_inert(leaving, |window| {
                    entry.child.prepaint_at(place.origin, window, cx)
                });
            }
            left += px((widths[index] + self.gap) * share);
            seen.push((place, share));
        }
        seen
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        seen: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        for (entry, (place, share)) in self.entries.iter_mut().zip(seen) {
            if *share <= 0. {
                continue;
            }
            // Drawn as large as its share, about the middle of its start.
            let about = point(place.left(), place.center().y);
            window.with_element_zoom(about, *share, |window| entry.child.paint(window, cx));
        }
    }
}

/// What stands beside something while there's any of it, as an icon beside a
/// label: it grows in as it comes, and shrinks away as it goes, drawn as it
/// last was.
pub(crate) struct Tuck<T> {
    id: ElementId,
    now: Option<T>,
    /// The room between it and what it's beside: its own, so none is left as it
    /// goes. Their row has no gap.
    gap: f32,
    before: bool,
    draw: Option<Box<dyn FnOnce(T) -> AnyElement>>,
    child: Option<AnyElement>,
}

/// What it last was, and how much of it is there.
type Tucked<T> = (Option<T>, Glide);

impl<T: Clone + 'static> Tuck<T> {
    /// `now`, drawn with `draw`, `gap` from what comes after it.
    pub(crate) fn before(
        id: impl Into<ElementId>,
        now: Option<T>,
        gap: f32,
        draw: impl FnOnce(T) -> AnyElement + 'static,
    ) -> Tuck<T> {
        Tuck {
            id: id.into(),
            now,
            gap,
            before: true,
            draw: Some(Box::new(draw)),
            child: None,
        }
    }

    /// The same, `gap` from what comes before it.
    pub(crate) fn after(
        id: impl Into<ElementId>,
        now: Option<T>,
        gap: f32,
        draw: impl FnOnce(T) -> AnyElement + 'static,
    ) -> Tuck<T> {
        Tuck {
            before: false,
            ..Tuck::before(id, now, gap, draw)
        }
    }

    /// Where it's drawn in `bounds`, with this much of its gap.
    fn start(&self, bounds: Bounds<Pixels>, share: f32) -> Point<Pixels> {
        let gap = if self.before { 0. } else { self.gap * share };
        point(bounds.left() + px(gap), bounds.top())
    }
}

impl<T: Clone + 'static> IntoElement for Tuck<T> {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl<T: Clone + 'static> Element for Tuck<T> {
    /// How much of it is there.
    type RequestLayoutState = f32;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, f32) {
        let (animate, now) = (motion::animate(cx), motion::now());
        let here = self.now.clone();
        let (what, share, moving) =
            window.with_element_state(id.expect("it has an id"), |kept: Option<Tucked<T>>, _| {
                let to = if here.is_some() { 1. } else { 0. };
                let (last, mut glide) = kept.unwrap_or((None, Glide::new(to)));
                glide.head_for(to, animate);
                let (share, moving) = glide.sample(now);
                let what = here.or(last).filter(|_| moving || share > 0.);
                ((what.clone(), share.clamp(0., 1.), moving), (what, glide))
            });
        if moving {
            motion::next_frame(window);
        }
        let free = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
        self.child = what.zip(self.draw.take()).map(|(what, draw)| draw(what));
        let child = self.child.as_mut();
        let whole = child.map_or(size(px(0.), px(0.)), |child| {
            child.layout_as_root(free, window, cx)
        });
        let mut layout = Layout::default();
        layout.flex_shrink = 0.;
        layout.size.width = ((whole.width + px(self.gap)) * share).into();
        layout.size.height = whole.height.into();
        (window.request_layout(layout, [], cx), share)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        share: &mut f32,
        window: &mut Window,
        cx: &mut App,
    ) {
        let start = self.start(bounds, *share);
        if let Some(child) = &mut self.child {
            child.prepaint_at(start, window, cx);
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        share: &mut f32,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let start = self.start(bounds, *share);
        if let Some(child) = self.child.as_mut().filter(|_| *share > 0.) {
            let about = point(start.x, bounds.center().y);
            window.with_element_zoom(about, *share, |window| child.paint(window, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Back, a place, Search and Sort in a row this wide.
    struct Bar(f32);

    impl skaera::Render for Bar {
        fn render(&mut self, _: &mut Window, _: &mut skaera::Context<Self>) -> impl IntoElement {
            let button = |name: &'static str| {
                skaera::div()
                    .debug_selector(move || name.into())
                    .size(px(40.))
            };
            let place = skaera::div()
                .flex()
                .debug_selector(|| "place".into())
                .h(px(30.));
            skaera::div().flex().w(px(self.0)).child(
                Fitting::new("bar", 4.)
                    .item("back", 9, button("back"))
                    .filling(100., place)
                    .item("search", 1, button("search"))
                    .item("sort", 5, button("sort")),
            )
        }
    }

    #[skaera::test]
    fn what_fills_it_has_the_room_the_rest_leave(cx: &mut skaera::TestAppContext) {
        cx.update(|cx| {
            cx.set_global(crate::style::Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ))
        });
        motion::freeze_clock(Some(motion::now()));
        let (view, window) = cx.add_window_view(|_, _| Bar(400.));
        let set = |wide, after, window: &mut skaera::VisualTestContext| {
            view.update(window, |view, cx| {
                view.0 = wide;
                cx.notify();
            });
            window.run_until_parked();
            motion::advance(std::time::Duration::from_millis(after));
            window.update(|window, _| window.refresh());
            window.run_until_parked();
        };
        let at = |name, window: &mut skaera::VisualTestContext| {
            let bounds = window.debug_bounds(name).unwrap();
            (f32::from(bounds.left()), f32::from(bounds.size.width))
        };
        set(400., 2_000, window);
        // Three buttons and the gaps leave it the rest, and stand round it.
        assert_eq!(at("place", window), (44., 400. - 3. * 44.));
        assert_eq!(at("sort", window).0, 360.);
        // The least important goes for it to keep its least, and it widens
        // as that shrinks.
        set(230., 0, window);
        let before = at("place", window).1;
        assert_eq!(before, 100.);
        set(230., 100, window);
        let part = at("place", window).1;
        assert!(part > before && part < 230. - 2. * 44., "{part}");
        set(230., 2_000, window);
        assert_eq!(at("place", window), (44., 230. - 2. * 44.));
        assert_eq!(at("sort", window).0, 190.);
        motion::freeze_clock(None);
    }

    #[test]
    fn the_least_important_go_first() {
        let widths = [(40., 1), (40., 3), (40., 2)];
        assert_eq!(fits(&widths, 8., 136.), [true, true, true]);
        assert_eq!(fits(&widths, 8., 130.), [false, true, true]);
        assert_eq!(fits(&widths, 8., 80.), [false, true, false]);
        assert_eq!(fits(&widths, 8., 20.), [false, false, false]);
        // A narrow one doesn't slip in where a more important didn't fit.
        assert_eq!(fits(&[(100., 2), (10., 1)], 8., 50.), [false, false]);
    }
}
