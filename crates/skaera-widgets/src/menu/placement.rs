//! Where a popover goes: just below what it opens from, with no arrow, or
//! above when there's no room below; along it as asked, flipped to the
//! other edge and then shifted to stay inside the window; and no larger
//! than the window, at a phone's width too.

use skaera::{Bounds, Pixels, Point, Size, Window, point, px, size};

/// The gap between a popover and what it opens from.
pub const GAP: f32 = 4.;
/// The least room between a popover and the window's edge.
pub const MARGIN: f32 = 8.;

/// Which edges a popover lines up with along what it opens from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// Its start edge with the anchor's, running on past its end: a context
    /// menu from the pointer, a menu from a button at the window's start.
    Start,
    /// Its end edge with the anchor's: a menu from a header's end.
    #[default]
    End,
    /// Centred under it.
    Center,
}

/// Where a popover is drawn, in the window, and whether it went above.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub bounds: Bounds<Pixels>,
    pub above: bool,
}

impl Placement {
    /// The point of it nearest `anchor`, as a share of its width and
    /// height: what it grows out of as it opens, and back into.
    pub fn corner(&self, anchor: Bounds<Pixels>) -> Point<f32> {
        let share = |at: Pixels, start: Pixels, length: Pixels| {
            (f32::from(at - start) / f32::from(length).max(1.)).clamp(0., 1.)
        };
        let (at, bounds) = (anchor.center(), self.bounds);
        point(
            share(at.x, bounds.left(), bounds.size.width),
            share(at.y, bounds.top(), bounds.size.height),
        )
    }
}

/// Where a popover of `wanted` size goes, opening from `anchor` (a button's
/// bounds, or a point's: zero-sized), inside `area` (the window's,
/// [`area`]), lined up as `align` says, `gap` from the anchor.
///
/// Below the anchor if it fits there, else above if it fits there, else on
/// the side with more room, as tall as that room (its content scrolls).
/// Along the anchor as `align` says; if that would leave the area, the
/// other way about (a start-aligned popover's end edge to the anchor's
/// end); then shifted to fit, and narrowed if the area's narrower.
pub fn place(
    anchor: Bounds<Pixels>,
    wanted: Size<Pixels>,
    area: Bounds<Pixels>,
    align: Align,
    gap: f32,
) -> Placement {
    let (left, right) = (
        f32::from(area.left()) + MARGIN,
        f32::from(area.right()) - MARGIN,
    );
    let (top, bottom) = (
        f32::from(area.top()) + MARGIN,
        f32::from(area.bottom()) - MARGIN,
    );
    let width = f32::from(wanted.width).min((right - left).max(0.));
    let height = f32::from(wanted.height);

    let below = bottom - (f32::from(anchor.bottom()) + gap);
    let above_room = (f32::from(anchor.top()) - gap) - top;
    let (above, height) = if height <= below {
        (false, height)
    } else if height <= above_room {
        (true, height)
    } else if above_room > below {
        (true, above_room.max(0.))
    } else {
        (false, below.max(0.))
    };
    let y = if above {
        f32::from(anchor.top()) - gap - height
    } else {
        f32::from(anchor.bottom()) + gap
    };

    let (start, end) = (f32::from(anchor.left()), f32::from(anchor.right()));
    let fits = |x: f32| x >= left && x + width <= right;
    let x = match align {
        Align::Start if !fits(start) && fits(end - width) => end - width,
        Align::Start => start,
        Align::End if !fits(end - width) && fits(start) => start,
        Align::End => end - width,
        Align::Center => (start + end - width) / 2.,
    };
    let x = x.min(right - width).max(left);
    Placement {
        bounds: Bounds::new(point(px(x), px(y)), size(px(width), px(height))),
        above,
    }
}

/// Where a popover of `wanted` size goes beside `anchor`: past its end, else
/// before its start, their tops together, shifted to stay inside `area`; for
/// one about a thing in a page, which it then leaves in sight. `None` where
/// there's room on neither side: [`place`] it.
pub fn place_beside(
    anchor: Bounds<Pixels>,
    wanted: Size<Pixels>,
    area: Bounds<Pixels>,
    gap: f32,
) -> Option<Placement> {
    let after = anchor.right() + px(gap);
    let before = anchor.left() - px(gap) - wanted.width;
    let x = if after + wanted.width <= area.right() - px(MARGIN) {
        after
    } else if before >= area.left() + px(MARGIN) {
        before
    } else {
        return None;
    };
    let lowest = area.bottom() - px(MARGIN) - wanted.height;
    let y = anchor.top().min(lowest).max(area.top() + px(MARGIN));
    Some(Placement {
        bounds: Bounds::new(point(x, y), wanted),
        above: false,
    })
}

/// The part of `window` a popover can use: where the window shows, short
/// of the margin round a floating one, in the window's coordinates.
pub fn area(window: &Window) -> Bounds<Pixels> {
    let inset = window.client_inset().unwrap_or_default();
    let viewport = window.viewport_size();
    Bounds::new(
        point(inset, inset),
        size(
            (viewport.width - inset * 2.).max(px(0.)),
            (viewport.height - inset * 2.).max(px(0.)),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    fn window() -> Bounds<Pixels> {
        bounds(0., 0., 800., 600.)
    }

    #[test]
    fn a_popover_drops_just_below_its_button_end_edges_aligned() {
        let button = bounds(500., 100., 36., 36.);
        let placed = place(button, size(px(220.), px(118.)), window(), Align::End, GAP);
        assert!(!placed.above);
        assert_eq!(placed.bounds, bounds(316., 140., 220., 118.));
        let start = place(
            button,
            size(px(220.), px(118.)),
            window(),
            Align::Start,
            GAP,
        );
        assert_eq!(start.bounds.origin.x, px(500.));
        let centre = place(
            button,
            size(px(100.), px(50.)),
            window(),
            Align::Center,
            GAP,
        );
        assert_eq!(centre.bounds.origin.x, px(468.));
    }

    #[test]
    fn a_popover_flips_above_when_theres_no_room_below() {
        let low = bounds(500., 520., 36., 36.);
        let placed = place(low, size(px(220.), px(118.)), window(), Align::End, GAP);
        assert!(placed.above);
        assert_eq!(placed.bounds.origin.y, px(520. - 4. - 118.));
    }

    #[test]
    fn it_grows_out_of_what_it_opens_from() {
        let from = |anchor, align, gap| {
            let wanted = size(px(200.), px(100.));
            place(anchor, wanted, window(), align, gap).corner(anchor)
        };
        // A header's end button, its middle 18 points from the menu's end.
        let button = bounds(500., 100., 36., 36.);
        assert_eq!(from(button, Align::End, GAP), point(0.91, 0.));
        // The pointer: its corner there, whichever way the menu went.
        let pointer = |x, y| from(bounds(x, y, 0., 0.), Align::Start, 0.);
        assert_eq!(pointer(100., 100.), point(0., 0.));
        assert_eq!(pointer(700., 100.), point(1., 0.));
        assert_eq!(pointer(100., 550.), point(0., 1.));
    }

    #[test]
    fn beside_a_thing_it_goes_past_the_end_then_before_the_start() {
        let wanted = size(px(300.), px(200.));
        let beside = |anchor| place_beside(anchor, wanted, window(), GAP);
        let at = |x, y| Some(point(px(x), px(y)));
        let origin = |placed: Option<Placement>| placed.map(|placed| placed.bounds.origin);
        assert_eq!(origin(beside(bounds(100., 100., 50., 40.))), at(154., 100.));
        assert_eq!(origin(beside(bounds(600., 100., 50., 40.))), at(296., 100.));
        // Up from the window's foot.
        assert_eq!(origin(beside(bounds(100., 500., 50., 40.))), at(154., 392.));
        // As wide as the window: neither side.
        assert_eq!(beside(bounds(100., 100., 600., 40.)), None);
    }

    #[test]
    fn too_tall_either_way_it_takes_the_side_with_more_room() {
        let button = bounds(500., 100., 36., 36.);
        let placed = place(button, size(px(220.), px(900.)), window(), Align::End, GAP);
        assert!(!placed.above);
        assert_eq!(placed.bounds.origin.y, px(140.));
        assert_eq!(placed.bounds.size.height, px(600. - 8. - 140.));
        let low = bounds(500., 400., 36., 36.);
        let placed = place(low, size(px(220.), px(900.)), window(), Align::End, GAP);
        assert!(placed.above);
        assert_eq!(placed.bounds.origin.y, px(8.));
        assert_eq!(placed.bounds.size.height, px(400. - 4. - 8.));
    }

    #[test]
    fn a_context_menu_flips_back_from_the_windows_end_and_shifts_in() {
        let pointer = |x, y| bounds(x, y, 0., 0.);
        // Room to the right: from the pointer on.
        let placed = place(
            pointer(100., 100.),
            size(px(240.), px(200.)),
            window(),
            Align::Start,
            0.,
        );
        assert_eq!(placed.bounds.origin, point(px(100.), px(100.)));
        // Near the end: back from the pointer, its end at the pointer.
        let placed = place(
            pointer(700., 100.),
            size(px(240.), px(200.)),
            window(),
            Align::Start,
            0.,
        );
        assert_eq!(placed.bounds.origin.x, px(460.));
        // Near the foot: up from the pointer.
        let placed = place(
            pointer(100., 500.),
            size(px(240.), px(200.)),
            window(),
            Align::Start,
            0.,
        );
        assert!(placed.above);
        assert_eq!(placed.bounds.origin.y, px(300.));
        // A start-aligned button near the window's end, too wide either
        // way: shifted in from the edge.
        let placed = place(
            bounds(700., 40., 36., 36.),
            size(px(760.), px(100.)),
            window(),
            Align::Start,
            GAP,
        );
        assert_eq!(placed.bounds.origin.x, px(32.));
    }

    #[test]
    fn at_a_phones_width_a_popover_narrows_to_fit() {
        let phone = bounds(0., 0., 360., 740.);
        let placed = place(
            bounds(312., 10., 36., 36.),
            size(px(420.), px(200.)),
            phone,
            Align::End,
            GAP,
        );
        assert_eq!(placed.bounds.size.width, px(360. - 16.));
        assert_eq!(placed.bounds.origin.x, px(8.));
        // A floating window's margin is left out of the area.
        let area = bounds(18., 18., 324., 704.);
        let placed = place(
            bounds(280., 30., 36., 36.),
            size(px(300.), px(100.)),
            area,
            Align::End,
            GAP,
        );
        assert!(placed.bounds.origin.x >= px(26.));
        assert!(placed.bounds.right() <= px(334.));
    }
}
