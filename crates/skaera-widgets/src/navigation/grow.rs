//! A page growing out of the picture that opened it, and back into it.
//!
//! A card with a picture leads to a page with the same picture, larger. The
//! picture goes from one place to the other over both pages: the page left
//! shrinks a little and fades behind it, and the page opened fades in after.
//! Going back is the same, reversed. The window's own buttons stay as they are.
//!
//! The app marks where each picture is ([`PictureSpot`]) and hands both to
//! the view as the page changes ([`NavigationView::grows`]).
//!
//! [`NavigationView::grows`]: super::NavigationView::grows

use crate::motion;
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    AnyElement, App, AvailableSpace, Bounds, Corner, Div, Element, ElementId, Float,
    GlobalElementId, Hsla, IntoElement, LayoutId, Pixels, Size, Stays, Window, canvas, div, fill,
    point, px, size,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

/// How much of its size the page left is at when the picture has arrived.
const BEHIND: f32 = 0.965;

/// How far the picture has come when the page left is gone, and the one opened
/// begins to show.
const HALF: f32 = 0.5;

/// Where a picture was last drawn. Clones share it.
#[derive(Clone, Debug, Default)]
pub struct PictureSpot(Rc<Cell<Option<Bounds<Pixels>>>>);

impl PictureSpot {
    /// What finds it out: a child of the picture's own box, which has to be
    /// `relative` (or `absolute`).
    pub fn mark(&self) -> impl IntoElement + use<> {
        let spot = self.0.clone();
        canvas(move |bounds, _, _| spot.set(Some(bounds)), |_, _, _, _| {})
            .absolute()
            .inset_0()
    }

    /// Where it was last drawn, in the window.
    pub fn bounds(&self) -> Option<Bounds<Pixels>> {
        self.0.get()
    }

    /// It's no longer drawn.
    pub fn forget(&self) {
        self.0.set(None);
    }
}

/// One of the two pictures: where it is, and what it looks like.
pub struct GrowEnd {
    spot: PictureSpot,
    picture: AnyElement,
    over: Vec<(Corner, AnyElement)>,
    corners: Pixels,
    on: Option<Hsla>,
    light: Option<Hsla>,
}

impl GrowEnd {
    /// The one at `spot`, which looks like `picture`: something that fills
    /// the box it's in, its corners left square.
    pub fn new(spot: &PictureSpot, picture: impl IntoElement) -> Self {
        GrowEnd {
            spot: spot.clone(),
            picture: picture.into_any_element(),
            over: Vec::new(),
            corners: px(0.),
            on: None,
            light: None,
        }
    }

    /// Something drawn over it, such as a name: laid out in the picture's
    /// box, it keeps its size and its distance from `corner` on the way. If
    /// the other picture has nothing over it, it fades.
    pub fn over(mut self, corner: Corner, child: impl IntoElement) -> Self {
        self.over.push((corner, child.into_any_element()));
        self
    }

    /// How round its corners are in its place.
    pub fn corners(mut self, corners: impl Into<Pixels>) -> Self {
        self.corners = corners.into();
        self
    }

    /// What it was lit with as it was pressed ([`Style::picture_light`]),
    /// which fades as it leaves for a page.
    pub fn lit(mut self, light: Hsla) -> Self {
        self.light = Some(light);
        self
    }

    /// The colour of what it's on, which its place shows while it's away: the
    /// window's, unless given.
    pub fn on(mut self, colour: impl Into<Hsla>) -> Self {
        self.on = Some(colour.into());
        self
    }
}

/// The move from one to the other, or back.
#[derive(Clone)]
struct Way {
    start: Instant,
    opening: bool,
    card: End,
    page: End,
}

#[derive(Clone)]
struct End {
    spot: PictureSpot,
    corners: Pixels,
    named: bool,
}

/// What's drawn on the way.
#[derive(Clone, Copy)]
struct Piece {
    /// The page's, not the card's.
    page: bool,
    /// The corner it keeps to; a picture fills the place instead.
    keeps: Option<Corner>,
    /// The light on the picture, which goes as it leaves.
    light: bool,
}

/// How much `own` has to grow to fill `place`.
fn cover(own: Size<Pixels>, place: Size<Pixels>) -> f32 {
    (place.width / own.width).max(place.height / own.height)
}

impl Way {
    /// How far it is from the card to the page, and whether it's moving.
    fn at(&self) -> (f32, bool) {
        let (k, moving) = motion::page_progress(self.start);
        (if self.opening { k } else { 1. - k }, moving)
    }

    /// A piece laid out in `own`, drawn in the place the two pictures share
    /// by now. A picture fills it, cropped, as the one is another shape than
    /// the other.
    fn float(&self, own: Bounds<Pixels>, piece: Piece) -> Float {
        let (t, moving) = self.at();
        let (Some(card), Some(page)) = (self.card.spot.bounds(), self.page.spot.bounds()) else {
            return Float {
                opacity: 0.,
                moving,
                ..Float::REST
            };
        };
        let between = |from: Pixels, to: Pixels| from + (to - from) * t;
        let here = Bounds::new(
            point(
                between(card.left(), page.left()),
                between(card.top(), page.top()),
            ),
            size(
                between(card.size.width, page.size.width),
                between(card.size.height, page.size.height),
            ),
        );
        let (scale, offset, opacity) = match piece.keeps {
            Some(corner) => {
                let both = self.card.named && self.page.named;
                let opacity = match (both, piece.page) {
                    (true, page) => ((t >= HALF) == page) as u8 as f32,
                    (false, true) => motion::stage(t, 0.6, 1.),
                    (false, false) => 1. - motion::stage(t, 0., 0.4),
                };
                (1., here.corner(corner) - own.corner(corner), opacity)
            }
            None => {
                // The page's comes in over the card's: soon, or if it would
                // have to be enlarged to fill the card, only once they're
                // nearly the same size: sooner, what's on them shows twice.
                // The card's stays under it, as the page's may still be loading.
                let opacity = match (piece.page, cover(page.size, card.size) > 1.) {
                    // In its own time, as it would with the pointer gone: the
                    // picture is most of the way there in a few frames.
                    _ if piece.light => {
                        let gone = motion::elapsed(self.start).as_secs_f32();
                        1. - motion::stage(gone, 0., motion::LIGHT_OUT)
                    }
                    (false, _) => 1.,
                    (true, false) => motion::stage(t, 0., 0.6),
                    (true, true) => motion::stage(t, 0.88, 1.),
                };
                let scale = cover(own.size, here.size);
                (scale, here.center() - own.center(), opacity)
            }
        };
        Float {
            scale,
            opacity,
            offset,
            clip: Some(here),
            clip_corners: between(self.card.corners, self.page.corners),
            moving,
        }
    }
}

/// The two pages, the one at the card shrinking and fading behind the other,
/// and the picture over both.
pub(super) fn grown_stack(
    coming: Div,
    leaving: Option<Div>,
    (start, opening): (Instant, bool),
    (card, page): (GrowEnd, GrowEnd),
    style: &Style,
) -> Div {
    let end = |end: &GrowEnd| End {
        spot: end.spot.clone(),
        corners: end.corners,
        named: !end.over.is_empty(),
    };
    let way = Way {
        start,
        opening,
        card: end(&card),
        page: end(&page),
    };
    let carried = |layer: Div, end: &GrowEnd, now: fn(f32) -> Float| {
        let way = way.clone();
        let layer = layer.child(Place {
            spot: end.spot.clone(),
            colour: end.on.unwrap_or(style.main),
        });
        motion::layer(layer).carried(Rc::new(move || {
            let (t, moving) = way.at();
            Float { moving, ..now(t) }
        }))
    };
    // One is gone before the other shows, both through the window's colour:
    // faded, each thing on a page would show what's under it.
    let under = |t: f32| Float {
        scale: 1. - (1. - BEHIND) * t,
        opacity: if t < HALF { 1. } else { 0. },
        ..Float::REST
    };
    let over = |t: f32| Float {
        opacity: if t < HALF { 0. } else { 1. },
        ..Float::REST
    };
    let film = {
        let way = way.clone();
        let film = div().absolute().inset_0().bg(style.main);
        motion::layer(film).carried(Rc::new(move || {
            let (t, moving) = way.at();
            let opacity = motion::stage(t, 0., HALF) - motion::stage(t, HALF, 0.95);
            Float {
                opacity,
                moving,
                ..Float::REST
            }
        }))
    };
    let stack = div().relative().size_full().overflow_hidden();
    // The window's own buttons stay as they are.
    let coming = div()
        .absolute()
        .inset_0()
        .child(skaera::with_staying(Stays::Over, coming));
    let leaving = leaving.map(|old| {
        div()
            .absolute()
            .inset_0()
            .child(skaera::with_staying(Stays::Out, old))
    });
    let stack = if opening {
        stack
            .children(leaving.map(|old| carried(old, &card, under).inert(true)))
            .child(carried(coming, &page, over))
    } else {
        stack
            .child(carried(coming, &card, under))
            .children(leaving.map(|old| carried(old, &page, over).inert(true)))
    };
    let mut pieces = Vec::new();
    let mut lights = Vec::new();
    let mut names = Vec::new();
    for (end, page) in [(card, false), (page, true)] {
        let piece = |keeps| Piece {
            page,
            keeps,
            light: false,
        };
        pieces.push((end.spot.clone(), end.picture, piece(None)));
        if let Some(light) = end.light.filter(|_| opening && !page) {
            let light = div().size_full().bg(light).into_any_element();
            let lit = Piece {
                light: true,
                ..piece(None)
            };
            lights.push((end.spot.clone(), light, lit));
        }
        for (corner, child) in end.over {
            names.push((end.spot.clone(), child, piece(Some(corner))));
        }
    }
    // Over both pictures: under the page's, it would go as that came in.
    pieces.append(&mut lights);
    pieces.append(&mut names);
    stack.child(film).child(Flying { pieces, way })
}

/// What a picture's place shows while it's away.
struct Place {
    spot: PictureSpot,
    colour: Hsla,
}

/// The pictures on their way, drawn once each.
struct Flying {
    /// The card's picture, the page's over it, and what's over both.
    pieces: Vec<(PictureSpot, AnyElement, Piece)>,
    way: Way,
}

/// An element with no size, which lies where the spots say.
fn nowhere(window: &mut Window, cx: &mut App) -> LayoutId {
    let style = skaera::Style {
        position: skaera::Position::Absolute,
        ..Default::default()
    };
    window.request_layout(style, [], cx)
}

impl IntoElement for Place {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Place {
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
        (nowhere(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        if let Some(bounds) = self.spot.bounds() {
            window.paint_quad(fill(bounds, self.colour));
        }
    }
}

impl IntoElement for Flying {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Flying {
    type RequestLayoutState = ();
    type PrepaintState = Vec<(Bounds<Pixels>, AnyElement, Piece)>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (nowhere(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        // The pages are in place by now, so both spots are known.
        let mut laid = Vec::with_capacity(self.pieces.len());
        for (spot, child, piece) in self.pieces.drain(..) {
            let Some(own) = spot.bounds().filter(|own| !own.is_empty()) else {
                continue;
            };
            let mut child = div()
                .relative()
                .w(own.size.width)
                .h(own.size.height)
                .child(child)
                .into_any_element();
            let room = own.size.map(AvailableSpace::Definite);
            window.with_inert(true, |window| {
                child.layout_as_root(room, window, cx);
                child.prepaint_at(own.origin, window, cx);
            });
            laid.push((own, child, piece));
        }
        laid
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        pieces: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        for (own, mut child, piece) in pieces.drain(..) {
            let way = self.way.clone();
            let now = Rc::new(move || way.float(own, piece));
            window.paint_floating(own.center(), now, cx, |window, cx| {
                child.paint(window, cx);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const CARD: Piece = Piece {
        page: false,
        keeps: None,
        light: false,
    };
    const PAGE: Piece = Piece {
        page: true,
        keeps: None,
        light: false,
    };

    fn way(opening: bool) -> Way {
        let end = |x: f32, y: f32, width: f32, height: f32, corners: f32| {
            let spot = PictureSpot::default();
            spot.0.set(Some(Bounds::new(
                point(px(x), px(y)),
                size(px(width), px(height)),
            )));
            End {
                spot,
                corners: px(corners),
                named: false,
            }
        };
        motion::freeze_clock(Some(Instant::now()));
        Way {
            start: motion::now(),
            opening,
            card: end(100., 400., 320., 180., 12.),
            page: end(80., 60., 640., 220., 20.),
        }
    }

    /// What's seen of a picture laid out at `own` and drawn by `float`.
    fn drawn(own: Bounds<Pixels>, float: &Float) -> Bounds<Pixels> {
        let size = own.size.map(|side| side * float.scale);
        let middle = own.center() + float.offset;
        Bounds::new(
            point(middle.x - size.width / 2., middle.y - size.height / 2.),
            size,
        )
    }

    #[test]
    fn it_leaves_the_card_and_arrives_on_the_page() {
        for opening in [true, false] {
            let way = way(opening);
            let ends = [
                way.card.spot.bounds().unwrap(),
                way.page.spot.bounds().unwrap(),
            ];
            let [from, to] = if opening { ends } else { [ends[1], ends[0]] };
            assert_eq!(way.float(ends[0], CARD).clip, Some(from));
            motion::advance(Duration::from_secs_f32(motion::PAGE));
            let there = way.float(ends[0], CARD);
            assert_eq!(there.clip, Some(to));
            assert!(!there.moving);
            motion::freeze_clock(None);
        }
    }

    #[test]
    fn both_pictures_fill_the_place_they_share_all_the_way() {
        let way = way(true);
        for _ in 0..30 {
            for (own, piece) in [(&way.card, CARD), (&way.page, PAGE)] {
                let own = own.spot.bounds().unwrap();
                let float = way.float(own, piece);
                let (seen, here) = (drawn(own, &float), float.clip.unwrap());
                let near = px(0.01);
                assert!(seen.left() <= here.left() + near && seen.right() >= here.right() - near);
                assert!(seen.top() <= here.top() + near && seen.bottom() >= here.bottom() - near);
            }
            motion::advance(Duration::from_millis(16));
        }
        motion::freeze_clock(None);
    }

    #[test]
    fn its_light_fades_as_it_leaves() {
        let way = way(true);
        let own = way.card.spot.bounds().unwrap();
        let light = Piece {
            light: true,
            ..CARD
        };
        let mut last = way.float(own, light).opacity;
        assert_eq!(last, 1.);
        for _ in 0..30 {
            motion::advance(Duration::from_millis(16));
            let now = way.float(own, light).opacity;
            // Never gone at once.
            assert!(now <= last && last - now < 0.2, "{last} to {now}");
            last = now;
        }
        assert_eq!(last, 0.);
        motion::freeze_clock(None);
    }

    #[test]
    fn without_a_place_to_go_it_is_not_seen() {
        let way = way(true);
        let own = way.card.spot.bounds().unwrap();
        way.page.spot.forget();
        assert_eq!(way.float(own, CARD).opacity, 0.);
        motion::freeze_clock(None);
    }

    #[test]
    fn a_name_keeps_its_size_and_its_corner() {
        let way = way(true);
        let own = way.page.spot.bounds().unwrap();
        let name = Piece {
            page: true,
            keeps: Some(Corner::BottomLeft),
            light: false,
        };
        for _ in 0..30 {
            let float = way.float(own, name);
            let corner = own.bottom_left() + float.offset;
            let place = float.clip.unwrap().bottom_left();
            assert_eq!(float.scale, 1.);
            assert!((corner.x - place.x).abs() < px(0.01) && (corner.y - place.y).abs() < px(0.01));
            motion::advance(Duration::from_millis(16));
        }
        motion::freeze_clock(None);
    }
}
