//! Where a popover goes: just below what it opens from, with no arrow, or
//! above when there's no room below; along it as asked, flipped to the
//! other edge and then shifted to stay inside the window; and no larger
//! than the window, at a phone's width too.

use skaera::{Bounds, Pixels, Size, Window, point, px, size};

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
