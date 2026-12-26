//! Moving the keyboard's focus by where things are on screen, as a TV's or
//! a console's interface does with its arrows and a controller's d-pad:
//! from the focused control to the nearest one that way.
//!
//! Each tab stop says where it was painted ([`StopPlace`]). A candidate
//! lies on the far side of the focused one's centre and starts no nearer
//! than its near edge; it's scored by the gap along the way plus twice its
//! offset across, the offset measured from a remembered line, so a run of
//! moves down a column keeps to the column it started in even past a wider
//! row.
//!
//! Up and down keep to the pane they're in: the stops in the same scroll
//! area first, then anything over that area's column (a header bar over a
//! page), never a pane beside it (a sidebar). Left and right go anywhere, to
//! what's level first: along a window's header, into the page only once it
//! ends.
//!
//! Down from a card goes to the button at its foot before what's under the
//! card, and up or left from a button on a card goes to the card. From
//! something about as wide as its page, up and down take every row in turn: a
//! button at the far end of a heading isn't passed by.

use crate::{Bounds, Pixels, point, px, size};

/// Which way focus moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FocusDirection {
    /// Toward the left.
    Left,
    /// Toward the right.
    Right,
    /// Up the window.
    Up,
    /// Down the window.
    Down,
}

impl FocusDirection {
    /// The way back.
    pub fn opposite(self) -> FocusDirection {
        match self {
            FocusDirection::Up => FocusDirection::Down,
            FocusDirection::Down => FocusDirection::Up,
            FocusDirection::Left => FocusDirection::Right,
            FocusDirection::Right => FocusDirection::Left,
        }
    }

    /// Whether it moves up or down, rather than across.
    pub fn vertical(self) -> bool {
        matches!(self, FocusDirection::Up | FocusDirection::Down)
    }

    /// The direction an unmodified arrow key names (`"left"`, `"up"`...).
    pub fn from_key(key: &str) -> Option<FocusDirection> {
        Some(match key {
            "left" => FocusDirection::Left,
            "right" => FocusDirection::Right,
            "up" => FocusDirection::Up,
            "down" => FocusDirection::Down,
            _ => return None,
        })
    }
}

/// How the keyboard's focus came to something that holds many items under
/// one focus handle, such as a virtual grid: by an arrow, from beside it. It
/// says which item that leads to ([`crate::Window::take_focus_arrival`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FocusArrival {
    /// The way the focus went.
    pub direction: FocusDirection,
    /// What it came from, in the window.
    pub from: Bounds<Pixels>,
    /// The position across it kept to ([`choose`]).
    pub(crate) line: Option<Pixels>,
}

impl FocusArrival {
    /// The item to go to among `items`, each with its place in the window:
    /// the nearest that way, level with what the focus came from. Give it
    /// those in view.
    pub fn nearest<T: Copy>(
        &self,
        items: impl IntoIterator<Item = (T, Bounds<Pixels>)>,
    ) -> Option<T> {
        choose(self.from, self.direction, self.line, items)
    }
}

/// Where a tab stop was painted this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StopPlace {
    /// Its bounds, in the window.
    pub bounds: Bounds<Pixels>,
    /// What its ancestors clipped it to.
    pub clip: Bounds<Pixels>,
    /// The scroll area it sits in, innermost (an id for it, and its
    /// viewport): it can be scrolled to though it's out of view now.
    pub area: Option<(usize, Bounds<Pixels>)>,
    /// The focus section it's in, innermost (an id for it): what Tab
    /// moves between ([`crate::InteractiveElement::focus_section`]).
    pub section: Option<u64>,
    /// All of that section: a header bar is over what's under any of it, not
    /// only under its buttons.
    pub bar: Option<Bounds<Pixels>>,
}

impl StopPlace {
    /// Whether it lies on `other`, as a button does on a card.
    fn is_on(&self, other: &StopPlace) -> bool {
        let (own, all) = (self.bounds, other.bounds);
        let slack = px(1.);
        self.area.map(|(id, _)| id) == other.area.map(|(id, _)| id)
            && own.left() + slack >= all.left()
            && own.right() <= all.right() + slack
            && own.top() + slack >= all.top()
            && own.bottom() <= all.bottom() + slack
            && extent(own) < extent(all)
    }

    /// Whether focus can go to it: on screen, or in an area that can
    /// scroll it there.
    pub fn reachable(&self) -> bool {
        self.area.is_some() || self.bounds.intersects(&self.clip)
    }
}

/// The stop to move to from `from` toward `direction` among `stops`, with
/// `line` the position across to keep to, keeping up and down to their
/// pane.
pub fn toward<T: Copy>(
    from: StopPlace,
    direction: FocusDirection,
    line: Option<Pixels>,
    stops: &[(T, StopPlace)],
) -> Option<T> {
    let best = |start: Bounds<Pixels>, keep: &dyn Fn(&StopPlace) -> bool| {
        choose(
            start,
            direction,
            line,
            stops
                .iter()
                .enumerate()
                .filter(|(_, (_, place))| keep(place))
                .map(|(index, (_, place))| (index, place.bounds)),
        )
    };
    // The card it lies on: the smallest, if it's on several.
    let card = stops
        .iter()
        .enumerate()
        .filter(|(_, (_, place))| from.is_on(place))
        .min_by(|(_, (_, a)), (_, (_, b))| extent(a.bounds).total_cmp(&extent(b.bounds)));
    let on_it = |keep: &dyn Fn(&StopPlace) -> bool| {
        choose(
            from.bounds,
            direction,
            None,
            stops
                .iter()
                .enumerate()
                .filter(|(_, (_, place))| place.is_on(&from) && keep(place))
                .map(|(index, (_, place))| (index, place.bounds)),
        )
    };
    let chosen = if direction.vertical() {
        // A row's button is level with it, and a card's is at its foot.
        let below = |place: &StopPlace| place.bounds.center().y > from.bounds.center().y + px(1.);
        if direction == FocusDirection::Down
            && let Some(button) = on_it(&below)
        {
            return Some(stops[button].0);
        }
        let foot = card.filter(|(_, (_, card))| {
            from.bounds.center().y > card.bounds.center().y + px(1.)
        });
        if direction == FocusDirection::Up
            && let Some((card, _)) = foot
        {
            return Some(stops[card].0);
        }
        // Down from the button at a card's foot is down from the card.
        let from = match foot {
            Some((_, (_, card))) => *card,
            None => from,
        };
        let area = |place: &StopPlace| place.area.map(|(id, _)| id);
        // The pane's column: its scroll area's, else its own.
        let column = from.area.map_or(from.bounds, |(_, bounds)| bounds);
        // Leaving the pane from something scrolled out of its view, it's from
        // the view's edge that way: a header isn't below what's hidden above.
        let edge = match (from.area, direction) {
            (Some((_, view)), _) if from.bounds.intersects(&view) => from.bounds,
            (Some((_, view)), FocusDirection::Down) => Bounds::new(
                point(from.bounds.left(), view.bottom()),
                size(from.bounds.size.width, px(0.)),
            ),
            (Some((_, view)), _) => Bounds::new(
                point(from.bounds.left(), view.top()),
                size(from.bounds.size.width, px(0.)),
            ),
            (None, _) => from.bounds,
        };
        // From a bar over or under a page, the page is next, by what of it
        // is in sight, not the bar at its other end.
        let from_bar = || {
            // As wide as what's in the bar: a sidebar's last row isn't over
            // the page beside it.
            let bar = stops
                .iter()
                .filter(|(_, place)| from.section.is_some() && place.section == from.section)
                .fold(from.bounds, |bar, (_, place)| bar.union(&place.bounds));
            let bar = from.bar.map_or(bar, |all| bar.union(&all));
            let seen: Vec<_> = stops
                .iter()
                .enumerate()
                .filter_map(|(index, (_, place))| {
                    let bounds = match place.area {
                        Some((_, view)) => place.bounds.intersect(&view),
                        None => place.bounds,
                    };
                    let shows = bounds.size.width > px(0.) && bounds.size.height > px(0.);
                    let along = from.section.is_none()
                        || bounds.left() < bar.right() && bounds.right() > bar.left();
                    (shows && along).then_some((index, bounds))
                })
                .collect();
            in_next_row(from.bounds, direction, line, &seen)
        };
        let near = match from.area {
            Some(_) => {
                let page: Vec<_> = stops
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, place))| area(place) == area(&from))
                    .map(|(index, (_, place))| (index, place.bounds))
                    .collect();
                let all = page.iter().fold(from.bounds, |all, (_, one)| all.union(one));
                // Straight under something that wide is all that's under it.
                match from.bounds.size.width > all.size.width / 2. {
                    true => in_next_row(from.bounds, direction, line, &page),
                    false => best(from.bounds, &|place| area(place) == area(&from)),
                }
            }
            None => from_bar(),
        };
        near.or_else(|| {
            let over = |place: &StopPlace| {
                place.bounds.left() < column.right() && place.bounds.right() > column.left()
            };
            // With all of the bar that's there, if some of it is over the
            // page: its Back may stand clear of the page's column.
            let bar = stops[best(edge, &over)?].1.section;
            // Something most of the page's width is over all of the bar: from
            // where it starts, which is where Back is.
            let wide = edge.size.width > column.size.width / 2.;
            let (start, line) = match wide {
                true => (
                    Bounds::new(edge.origin, size(px(1.), edge.size.height)),
                    None,
                ),
                false => (edge, line),
            };
            let there = stops.iter().enumerate().filter_map(|(index, (_, place))| {
                (over(place) || bar.is_some() && place.section == bar)
                    .then_some((index, place.bounds))
            });
            choose(start, direction, line, there)
        })
    } else {
        // Left from a button on a row or a card is to what's before it there,
        // then to the row or the card.
        let card = card.filter(|(_, (_, card))| {
            direction == FocusDirection::Left
                && card.bounds.center().x < from.bounds.center().x
        });
        if let Some((index, (_, card))) = card {
            let beside = best(from.bounds, &|place| {
                place.is_on(card)
                    && place.bounds.top() < from.bounds.bottom()
                    && place.bounds.bottom() > from.bounds.top()
            });
            return Some(stops[beside.unwrap_or(index)].0);
        }
        // Along its own row first, to the far end of a header bar if need be.
        best(from.bounds, &|place| {
            from.section.is_some()
                && place.section == from.section
                && place.bounds.top() < from.bounds.bottom()
                && place.bounds.bottom() > from.bounds.top()
        })
        // What it's level with, before something nearer that it isn't: from a
        // sidebar's header on into the page's header, not down into the page.
        .or_else(|| {
            let middle = line.unwrap_or(from.bounds.center().y);
            best(from.bounds, &|place| {
                place.bounds.top() <= middle && place.bounds.bottom() >= middle
            })
        })
        // Then what's nearest that way. From on a page that's what is beside
        // it: not as far up or down as it is across, nor in a bar over or
        // under the page.
        .or_else(|| {
            best(from.bounds, &|place| {
                let (at, to) = (from.bounds, place.bounds);
                let across = (to.top() - at.bottom()).max(at.top() - to.bottom());
                let along = (to.left() - at.right()).max(at.left() - to.right());
                match (from.area, place.area) {
                    (None, _) => true,
                    (Some((own, _)), Some((id, _))) if own == id => across * 2. <= along,
                    (_, Some((_, view))) => view.top() < at.bottom() && view.bottom() > at.top(),
                    (_, None) => across < px(0.),
                }
            })
        })
    }?;
    Some(stops[chosen].0)
}

/// How large `bounds` is.
fn extent(bounds: Bounds<Pixels>) -> f32 {
    f32::from(bounds.size.width) * f32::from(bounds.size.height)
}

/// The nearest of `stops` in the next row toward `direction`: one further off
/// doesn't come first for being more nearly in line.
fn in_next_row(
    from: Bounds<Pixels>,
    direction: FocusDirection,
    line: Option<Pixels>,
    stops: &[(usize, Bounds<Pixels>)],
) -> Option<usize> {
    let gap = |bounds: &Bounds<Pixels>| match direction {
        FocusDirection::Up => from.top() - bounds.bottom(),
        _ => bounds.top() - from.bottom(),
    };
    let row = stops
        .iter()
        .filter(|(_, bounds)| gap(bounds) >= px(-1.))
        .min_by(|(_, a), (_, b)| f32::from(gap(a)).total_cmp(&f32::from(gap(b))))
        .map(|(_, bounds)| *bounds);
    let in_row = stops.iter().copied().filter(|(_, bounds)| {
        row.is_none_or(|row| bounds.top() < row.bottom() && bounds.bottom() > row.top())
    });
    choose(from, direction, line, in_row)
}

/// The best of `candidates` (each with its place) to move to from `from`
/// toward `direction`, with `line` the position across to keep to (an x
/// moving up or down, a y moving across), else `from`'s centre.
pub fn choose<T: Copy>(
    from: Bounds<Pixels>,
    direction: FocusDirection,
    line: Option<Pixels>,
    candidates: impl IntoIterator<Item = (T, Bounds<Pixels>)>,
) -> Option<T> {
    let centre = from.center();
    let line = line.unwrap_or(if direction.vertical() {
        centre.x
    } else {
        centre.y
    });
    // Rounding lets things that touch, or overlap by a hair, still count
    // as beyond.
    let slack = px(1.);
    candidates
        .into_iter()
        .filter_map(|(item, to)| {
            let middle = to.center();
            let (along, beyond) = match direction {
                FocusDirection::Down => (
                    to.top() - from.bottom(),
                    middle.y > centre.y && to.top() + slack >= from.top() + from.size.height / 2.,
                ),
                FocusDirection::Up => (
                    from.top() - to.bottom(),
                    middle.y < centre.y
                        && to.bottom() - slack <= from.top() + from.size.height / 2.,
                ),
                FocusDirection::Right => (
                    to.left() - from.right(),
                    middle.x > centre.x && to.left() + slack >= from.left() + from.size.width / 2.,
                ),
                FocusDirection::Left => (
                    from.left() - to.right(),
                    middle.x < centre.x && to.right() - slack <= from.left() + from.size.width / 2.,
                ),
            };
            // Partly over or under it, with no part of it on the same row:
            // a tab under a row as wide as the page isn't beside that.
            let apart = to.top() + slack >= from.bottom() || to.bottom() <= from.top() + slack;
            let diagonal = !direction.vertical() && along < -slack && apart;
            if !beyond || diagonal {
                return None;
            }
            // How far the line passes beside it: nothing when it crosses it.
            let (low, high) = if direction.vertical() {
                (to.left(), to.right())
            } else {
                (to.top(), to.bottom())
            };
            let across = if line < low {
                low - line
            } else if line > high {
                line - high
            } else {
                px(0.)
            };
            let score = f32::from(along.max(px(0.))) + 2. * f32::from(across);
            Some((item, score))
        })
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map(|(item, _)| item)
}

/// The stop to start from when nothing has the focus: the one nearest the
/// top left.
pub fn first<T: Copy>(candidates: impl IntoIterator<Item = (T, Bounds<Pixels>)>) -> Option<T> {
    let corner = point(px(0.), px(0.));
    candidates
        .into_iter()
        .min_by(|(_, a), (_, b)| {
            let distance = |bounds: &Bounds<Pixels>| {
                let (x, y) = (bounds.left() - corner.x, bounds.top() - corner.y);
                f32::from(y) * 2. + f32::from(x)
            };
            distance(a).total_cmp(&distance(b))
        })
        .map(|(item, _)| item)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::size;

    fn at(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    /// A sidebar of three rows beside a grid of covers, three across.
    fn screen() -> Vec<(&'static str, Bounds<Pixels>)> {
        vec![
            ("all", at(0., 60., 200., 36.)),
            ("friends", at(0., 100., 200., 36.)),
            ("downloads", at(0., 140., 200., 36.)),
            ("a", at(240., 60., 120., 160.)),
            ("b", at(380., 60., 120., 160.)),
            ("c", at(520., 60., 120., 160.)),
            ("d", at(240., 240., 120., 160.)),
            ("e", at(380., 240., 120., 160.)),
        ]
    }

    fn go(from: &str, direction: FocusDirection) -> Option<&'static str> {
        let items = screen();
        let here = items.iter().find(|(name, _)| *name == from).unwrap().1;
        choose(
            here,
            direction,
            None,
            items.into_iter().filter(|(name, _)| *name != from),
        )
    }

    #[test]
    fn arrows_walk_a_grid() {
        assert_eq!(go("a", FocusDirection::Right), Some("b"));
        assert_eq!(go("b", FocusDirection::Down), Some("e"));
        assert_eq!(go("e", FocusDirection::Up), Some("b"));
        assert_eq!(go("e", FocusDirection::Left), Some("d"));
        // Nothing beyond the last column, or below the last row.
        assert_eq!(go("c", FocusDirection::Right), None);
        assert_eq!(go("d", FocusDirection::Down), None);
    }

    #[test]
    fn across_from_a_sidebar_and_back() {
        // The cover level with it, not one further down.
        assert_eq!(go("friends", FocusDirection::Right), Some("a"));
        assert_eq!(go("downloads", FocusDirection::Right), Some("a"));
        // Back from a cover: the place level with its middle, or, come
        // across from a place, that place again (the line kept).
        assert_eq!(go("a", FocusDirection::Left), Some("downloads"));
        let items = screen();
        let friends = items[1].1;
        let back = choose(
            items[3].1,
            FocusDirection::Left,
            Some(friends.center().y),
            items[..3].iter().copied(),
        );
        assert_eq!(back, Some("friends"));
        // Down the sidebar stays in it.
        assert_eq!(go("all", FocusDirection::Down), Some("friends"));
    }

    #[test]
    fn a_column_keeps_to_its_line() {
        // A wide row between two narrow ones: down from the right one and
        // down again lands under where it started, kept by the line.
        let items = [
            ("top-right", at(300., 0., 100., 40.)),
            ("wide", at(0., 60., 400., 40.)),
            ("left", at(0., 120., 100., 40.)),
            ("right", at(300., 120., 100., 40.)),
        ];
        let line = Some(items[0].1.center().x);
        let under = choose(items[1].1, FocusDirection::Down, line, [items[2], items[3]]);
        assert_eq!(under, Some("right"));
        let without = choose(items[1].1, FocusDirection::Down, None, [items[2], items[3]]);
        assert_eq!(
            without,
            Some("left"),
            "from the wide row's centre, the nearer"
        );
    }

    #[test]
    fn out_of_view_counts_only_where_it_scrolls() {
        let clip = at(0., 0., 400., 300.);
        let below = at(0., 400., 100., 40.);
        let place = |scrolls: bool| StopPlace {
            bounds: below,
            clip,
            area: scrolls.then_some((1, clip)),
            section: None,
            bar: None,
        };
        assert!(place(true).reachable());
        assert!(!place(false).reachable());
    }

    fn placed(bounds: Bounds<Pixels>, area: Option<(usize, Bounds<Pixels>)>) -> StopPlace {
        StopPlace {
            bounds,
            clip: bounds,
            area,
            section: None,
            bar: None,
        }
    }

    /// From a sidebar's header past two greyed out buttons to the page's
    /// header, though the page itself starts nearer.
    #[test]
    fn right_goes_on_along_the_header() {
        let menu = placed(at(160., 8., 36., 36.), None);
        let stops = [
            ("page", placed(at(210., 50., 800., 600.), Some((1, at(210., 50., 800., 600.))))),
            ("location", placed(at(300., 8., 500., 36.), None)),
            ("search", placed(at(860., 8., 36., 36.), None)),
        ];
        let right = |stops: &[_]| toward(menu, FocusDirection::Right, None, stops);
        assert_eq!(right(&stops), Some("location"));
        assert_eq!(right(&[stops[0], stops[2]]), Some("search"));
        assert_eq!(right(&stops[..1]), Some("page"), "nothing's level with it");
    }

    #[test]
    fn up_and_down_keep_to_their_pane() {
        // A sidebar (its own scroll area) beside a page (another), a header
        // bar over the page in neither.
        let side = (1, at(0., 50., 200., 500.));
        let page = (2, at(220., 50., 600., 500.));
        let stops = [
            ("place", placed(at(0., 60., 200., 36.), Some(side))),
            ("back", placed(at(230., 8., 34., 34.), None)),
            ("play", placed(at(400., 120., 110., 40.), Some(page))),
            ("tab", placed(at(240., 200., 90., 32.), Some(page))),
        ];
        let from = |name: &str| stops.iter().find(|(n, _)| *n == name).unwrap().1;
        // Up from a tab: Play, above in the page, not the place beside it.
        assert_eq!(
            toward(from("tab"), FocusDirection::Up, None, &stops),
            Some("play")
        );
        // Up from Play: nothing above in the page, so the header over it,
        // never the sidebar.
        assert_eq!(
            toward(from("play"), FocusDirection::Up, None, &stops),
            Some("back")
        );
        // Across still reaches the sidebar.
        assert_eq!(
            toward(from("tab"), FocusDirection::Left, None, &stops),
            Some("place")
        );
    }

    #[test]
    fn a_page_between_two_bars_is_next_from_either() {
        // Phone width: a menu above, rows as wide as the page, tabs below.
        let view = at(0., 60., 390., 580.);
        let stops = [
            ("menu", placed(at(340., 10., 36., 36.), None)),
            ("row", placed(at(12., 100., 366., 40.), Some((1, view)))),
            ("last", placed(at(12., 590., 366., 40.), Some((1, view)))),
            ("unseen", placed(at(12., 700., 366., 40.), Some((1, view)))),
            ("recent", placed(at(0., 640., 195., 60.), None)),
            ("browse", placed(at(195., 640., 195., 60.), None)),
        ];
        let go = |from: &str, direction| {
            let at = stops.iter().position(|(name, _)| *name == from).unwrap();
            let others: Vec<_> = stops.iter().filter(|(name, _)| *name != from).copied().collect();
            toward(stops[at].1, direction, None, &others)
        };
        assert_eq!(go("browse", FocusDirection::Up), Some("last"));
        assert_eq!(go("menu", FocusDirection::Down), Some("row"));
        assert_eq!(go("recent", FocusDirection::Right), Some("browse"));
        // The tabs are under a row, not beside it.
        assert_eq!(go("last", FocusDirection::Right), None);
        assert_eq!(go("last", FocusDirection::Left), None);
        // Items under one focus: the page, not the menu over it, however
        // far it's scrolled.
        let grid = placed(at(12., -2000., 366., 2640.), Some((1, view)));
        let stops = [stops[0], ("grid", grid), stops[5]];
        assert_eq!(toward(stops[2].1, FocusDirection::Up, None, &stops[..2]), Some("grid"));
    }

    #[test]
    fn a_header_is_reached_whole_from_a_narrower_page() {
        // Back and a picture at a header's ends, over a page in a column.
        let view = at(52., 60., 880., 740.);
        let bar = |bounds| StopPlace {
            section: Some(1),
            ..placed(bounds, None)
        };
        let page = |bounds| StopPlace {
            section: Some(2),
            ..placed(bounds, Some((1, view)))
        };
        let stops = [
            ("back", bar(at(8., 18., 34., 34.))),
            ("picture", bar(at(908., 20., 26., 26.))),
            ("status", page(at(173., 127., 168., 33.))),
            ("game", page(at(72., 259., 840., 82.))),
        ];
        let go = |from: &str, direction| {
            let at = stops.iter().position(|(name, _)| *name == from).unwrap();
            let others: Vec<_> = stops.iter().filter(|(name, _)| *name != from).copied().collect();
            toward(stops[at].1, direction, None, &others)
        };
        assert_eq!(go("status", FocusDirection::Up), Some("back"));
        assert_eq!(go("back", FocusDirection::Down), Some("status"));
        // A row as wide as the page, with nothing over it but the header.
        let bare: Vec<_> = stops[..2].to_vec();
        let up = toward(stops[3].1, FocusDirection::Up, Some(px(492.)), &bare);
        assert_eq!(up, Some("back"));
        assert_eq!(go("picture", FocusDirection::Left), Some("back"));
        assert_eq!(go("back", FocusDirection::Right), Some("picture"));
        assert_eq!(go("status", FocusDirection::Down), Some("game"));
    }

    #[test]
    fn back_leads_into_a_narrow_page() {
        // Back at the window's edge, over a page in a column clear of it.
        let view = at(0., 50., 1100., 700.);
        let back = StopPlace {
            section: Some(1),
            bar: Some(at(0., 0., 1100., 50.)),
            ..placed(at(10., 8., 36., 36.), None)
        };
        let play = placed(at(740., 320., 114., 40.), Some((1, view)));
        let go = |from, to| toward(from, FocusDirection::Down, None, &[("play", to)]);
        assert_eq!(go(back, play), Some("play"));
        // Not from a bar over a sidebar only.
        let side = StopPlace { bar: Some(at(0., 0., 220., 50.)), ..back };
        assert_eq!(go(side, play), None);
    }

    #[test]
    fn every_button_on_a_page_of_cards_is_reached() {
        // A wide card, a heading with a button, and cards with one each.
        let view = Some((1, at(0., 50., 1100., 700.)));
        let stops = [
            ("large", placed(at(30., 60., 776., 320.), view)),
            ("large play", placed(at(676., 326., 114., 40.), view)),
            ("new", placed(at(660., 410., 140., 34.), view)),
            ("add", placed(at(920., 410., 148., 34.), view)),
            ("a", placed(at(30., 460., 248., 200.), view)),
            ("a play", placed(at(206., 612., 62., 34.), view)),
            ("b", placed(at(294., 460., 248., 200.), view)),
            ("b play", placed(at(470., 612., 62., 34.), view)),
            ("row", placed(at(30., 700., 1040., 60.), view)),
            ("bin", placed(at(930., 713., 34., 34.), view)),
            ("switch", placed(at(980., 713., 60., 34.), view)),
        ];
        let go = |from: &str, direction| {
            let at = stops.iter().position(|(name, _)| *name == from).unwrap();
            let others: Vec<_> = stops.iter().filter(|(name, _)| *name != from).copied().collect();
            toward(stops[at].1, direction, None, &others).unwrap_or("nothing")
        };
        use FocusDirection::*;
        assert_eq!(go("large", Down), "large play");
        assert_eq!(go("large play", Up), "large");
        assert_eq!(go("large play", Down), "new", "not past the heading's buttons");
        assert_eq!(go("new", Right), "add");
        assert_eq!(go("a", Down), "a play");
        assert_eq!(go("a play", Down), "row");
        assert_eq!(go("a play", Up), "a");
        assert_eq!(go("a", Right), "b", "across is from card to card");
        assert_eq!(go("a play", Right), "b");
        assert_eq!(go("b play", Left), "b");
        assert_eq!(go("b", Left), "a");
        // A row's buttons are beside it, and lead back to it.
        assert_eq!(go("row", Right), "bin");
        assert_eq!(go("bin", Right), "switch");
        assert_eq!(go("switch", Left), "bin");
        assert_eq!(go("bin", Left), "row");
        assert_eq!(go("row", Up), "b", "the card over it, not what's on it");
    }

    #[test]
    fn across_isnt_far_up_or_down() {
        let view = Some((1, at(0., 50., 1100., 700.)));
        let play = placed(at(740., 320., 114., 40.), view);
        let delete = placed(at(230., 640., 200., 34.), view);
        let go = |from, direction, to| toward(from, direction, None, &[("other", to)]);
        assert_eq!(go(play, FocusDirection::Left, delete), None);
        assert_eq!(go(play, FocusDirection::Down, delete), Some("other"));
        // Nor is a menu in the header over the page.
        let menu = placed(at(1012., 8., 36., 36.), None);
        assert_eq!(go(play, FocusDirection::Right, menu), None);
    }

    #[test]
    fn the_first_stop_is_top_left() {
        assert_eq!(first(screen()), Some("all"));
    }
}
