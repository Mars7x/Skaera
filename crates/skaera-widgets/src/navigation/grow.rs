//! A page growing out of the picture that opened it, and back into it.
//!
//! A card with a picture leads to a page with the same picture, larger. The
//! picture goes from one place to the other over both pages: the page left
//! shrinks a little and fades behind it, and the page opened fades in after.
//! Going back is the same, reversed. The window's own buttons stay as they are.
//!
//! The app holds each picture in a [`PictureSpot`] and hands both to the view
//! as the page changes ([`NavigationView::grows`]). While they're on their way,
//! neither is drawn in its place.
//!
//! [`NavigationView::grows`]: super::NavigationView::grows

use crate::motion::{self, ColourFade};
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    AnyElement, App, AvailableSpace, Bounds, Corner, Div, Element, ElementId, Float,
    GlobalElementId, Hsla, IntoElement, LayoutId, Loose, Pixels, Size, Stays, Window, div, point,
    px, size,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

/// How much of its size the page left is at when the picture has arrived.
const BEHIND: f32 = 0.965;

/// How far the picture has come when the page left is gone, and the one opened
/// begins to show.
const HALF: f32 = 0.5;

/// Where a picture was last drawn, and the light on it. Clones share it.
#[derive(Clone, Debug, Default)]
pub struct PictureSpot {
    at: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// What of that was in sight, where its page is scrolled.
    seen: Rc<Cell<Bounds<Pixels>>>,
    light: Rc<Cell<Option<Light>>>,
    /// Whether its page is left: its light is on its way out.
    left: Rc<Cell<bool>>,
    /// What's there, which is away while it's on its way.
    loose: Loose,
}

/// The light on a picture, on its way or there, and what it is at its fullest.
#[derive(Clone, Copy, Debug)]
struct Light {
    now: ColourFade,
    full: Hsla,
}

impl PictureSpot {
    /// The picture there, and all that's on it. It isn't drawn while a page
    /// grows out of it, or goes back into it.
    pub fn holds(&self, picture: impl IntoElement) -> Held {
        Held {
            spot: self.clone(),
            picture: skaera::loose(&self.loose, picture).into_any_element(),
        }
    }

    /// Where it was last drawn, in the window.
    pub fn bounds(&self) -> Option<Bounds<Pixels>> {
        self.at.get()
    }

    /// Notes the light drawn on it ([`crate::press::whole_light`]).
    pub(crate) fn lights(&self, now: ColourFade, full: Hsla) {
        // A page that's left is drawn as it was, which says it's still lit.
        if !self.left.get() {
            self.light.set(Some(Light { now, full }));
        }
    }

    /// The page it's on is there to use, and says how lit it is.
    pub(crate) fn back(&self) {
        self.left.set(false);
    }

    /// The light drawn on it last, for one drawn anew to go on from.
    pub(crate) fn lit(&self) -> Option<ColourFade> {
        self.light.get().map(|light| light.now)
    }

    /// The page it's on is left: its light goes out, from as lit as it was.
    fn left(&self) {
        self.left.set(true);
        if let Some(mut light) = self.light.get() {
            let out = light.full.opacity(0.);
            light.now.retarget_over(out, motion::LIGHT_OUT);
            self.light.set(Some(light));
        }
    }

    /// The light on it at its fullest, how much of that there is by now, and
    /// whether it's changing. It fades in its own time even while the picture
    /// isn't drawn.
    pub fn light(&self) -> Option<(Hsla, f32, bool)> {
        let light = self.light.get()?;
        let (now, fading) = light.now.sample();
        let part = if light.full.a > 0. { now.a / light.full.a } else { 0. };
        Some((light.full, part, fading))
    }

    /// It's no longer drawn.
    pub fn forget(&self) {
        self.at.set(None);
        self.light.set(None);
        self.left.set(false);
    }
}

/// One of the two pictures: where it is, and what it looks like.
pub struct GrowEnd {
    spot: PictureSpot,
    picture: AnyElement,
    over: Vec<(Corner, AnyElement)>,
    corners: Pixels,
    shade: Option<AnyElement>,
    shared: Option<AnyElement>,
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
            shade: None,
            shared: None,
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

    /// What's in the middle of both pictures and looks the same in each, as
    /// large a share of its picture's height all the way. Don't draw it in the
    /// picture: that fades a part at a time as the one gives way to the other,
    /// and what's behind this would show through it.
    pub fn shared(mut self, shared: impl IntoElement) -> Self {
        self.shared = Some(shared.into_any_element());
        self
    }

    /// The shade over it, for a name to be read on, which fills it as the
    /// picture does. Don't draw it in the picture: if the other has none, it
    /// fades all the way there, and in the picture it would go at once, as the
    /// other came in.
    pub fn shade(mut self, shade: impl IntoElement) -> Self {
        self.shade = Some(shade.into_any_element());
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
    shaded: bool,
}

/// What's drawn on the way.
#[derive(Clone, Copy)]
struct Piece {
    /// The page's, not the card's.
    page: bool,
    is: Is,
}

#[derive(Clone, Copy)]
enum Is {
    Picture,
    /// What both pictures have in the middle.
    Shared,
    /// The shade over the picture.
    Shade,
    /// The light on it.
    Light,
    /// Something over it, which keeps to this corner. All else fills the place
    /// the pictures share.
    Over(Corner),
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
        // Cut where its page cuts it, and no longer by the time it's all there.
        let (from, to) = (self.card.spot.seen.get(), self.page.spot.seen.get());
        let within = Bounds::from_corners(
            point(between(from.left(), to.left()), between(from.top(), to.top())),
            point(between(from.right(), to.right()), between(from.bottom(), to.bottom())),
        );
        let mut changing = moving;
        // Where both have the same, the one is there till the other is.
        let either = ((t >= HALF) == piece.page) as u8 as f32;
        let opacity = match piece.is {
            Is::Over(_) => match (self.card.named && self.page.named, piece.page) {
                (true, _) => either,
                (false, true) => motion::stage(t, 0.6, 1.),
                (false, false) => 1. - motion::stage(t, 0., 0.4),
            },
            // The larger all the way: it's as sharp at either end.
            Is::Shared => ((cover(page.size, card.size) <= 1.) == piece.page) as u8 as f32,
            // All the way, as the picture goes: it's a large part of how
            // bright that is.
            Is::Shade => match (self.card.shaded && self.page.shaded, piece.page) {
                (true, _) => either,
                (false, true) => t,
                (false, false) => 1. - t,
            },
            // As it is where the picture was: from as lit as that had got.
            Is::Light => {
                let end = if piece.page { &self.page } else { &self.card };
                let light = end.spot.light();
                changing |= light.is_some_and(|(_, _, fading)| fading);
                light.map_or(0., |(_, part, _)| part)
            }
            Is::Picture => {
                // The page's comes in over the card's: soon, or if it would
                // have to be enlarged to fill the card, only once they're
                // nearly the same size: sooner, what's on them shows twice.
                // The card's stays under it, as the page's may still be loading.
                match (piece.page, cover(page.size, card.size) > 1.) {
                    (false, _) => 1.,
                    (true, false) => motion::stage(t, 0., 0.6),
                    (true, true) => motion::stage(t, 0.88, 1.),
                }
            }
        };
        let (scale, offset) = match piece.is {
            Is::Over(corner) => (1., here.corner(corner) - own.corner(corner)),
            Is::Shared => (here.size.height / own.size.height, here.center() - own.center()),
            _ => (cover(own.size, here.size), here.center() - own.center()),
        };
        // The shade reaches a pixel past the picture, to be whole at its edge
        // ([`crate::collections::picture_shade`]).
        let past = if matches!(piece.is, Is::Shade) { px(1.) } else { px(0.) };
        Float {
            scale,
            opacity,
            offset,
            clip: Some(here.dilate(past)),
            clip_corners: between(self.card.corners, self.page.corners) + past,
            within: Some(within.dilate(past)),
            moving: changing,
        }
    }
}

/// `own` moved by whole points to lie in `sight`, as much of it as can.
fn in_sight(own: Bounds<Pixels>, sight: Bounds<Pixels>) -> Bounds<Pixels> {
    let into = |start: Pixels, end: Pixels, low: Pixels, high: Pixels| {
        let up = (end - high).max(px(0.)).ceil();
        let start = start - up;
        start + (low - start).max(px(0.)).ceil()
    };
    let x = into(own.left(), own.right(), sight.left(), sight.right());
    let y = into(own.top(), own.bottom(), sight.top(), sight.bottom());
    Bounds::new(point(x, y), own.size)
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
        shaded: end.shade.is_some(),
    };
    let (left, back) = if opening { (&card, &page) } else { (&page, &card) };
    left.spot.left();
    back.spot.back();
    let way = Way {
        start,
        opening,
        card: end(&card),
        page: end(&page),
    };
    let carried = |layer: Div, end: &GrowEnd, now: fn(f32) -> Float| {
        let way = way.clone();
        let layer = skaera::without([end.spot.loose.clone()], layer);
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
    let mut shared = Vec::new();
    let mut shades = Vec::new();
    let mut lights = Vec::new();
    let mut names = Vec::new();
    for (end, page) in [(card, false), (page, true)] {
        let piece = |is| Piece { page, is };
        pieces.push((end.spot.clone(), end.picture, piece(Is::Picture)));
        if let Some(both) = end.shared {
            shared.push((end.spot.clone(), both, piece(Is::Shared)));
        }
        if let Some(shade) = end.shade {
            shades.push((end.spot.clone(), shade, piece(Is::Shade)));
        }
        if let Some((full, ..)) = end.spot.light() {
            let light = div().size_full().bg(full).into_any_element();
            lights.push((end.spot.clone(), light, piece(Is::Light)));
        }
        for (corner, child) in end.over {
            names.push((end.spot.clone(), child, piece(Is::Over(corner))));
        }
    }
    // Over both pictures: under the page's, they would go as that came in.
    pieces.append(&mut shared);
    pieces.append(&mut shades);
    pieces.append(&mut lights);
    pieces.append(&mut names);
    stack.child(film).child(Flying { pieces, way })
}

/// A picture in its place: see [`PictureSpot::holds`].
pub struct Held {
    spot: PictureSpot,
    picture: AnyElement,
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

impl IntoElement for Held {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Held {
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
        (self.picture.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // One that's scrolled out of sight goes there whole.
        let seen = bounds.intersect(&window.content_mask().bounds);
        self.spot.at.set(Some(bounds));
        self.spot.seen.set(if seen.is_empty() { bounds } else { seen });
        self.picture.prepaint(window, cx);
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
        self.picture.paint(window, cx);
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
            // Where all of it is in the window: what's outside isn't painted, and
            // it would come into sight without that.
            let own = in_sight(own, window.content_mask().bounds);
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
        is: Is::Picture,
    };
    const PAGE: Piece = Piece {
        page: true,
        is: Is::Picture,
    };

    fn way(opening: bool) -> Way {
        let end = |x: f32, y: f32, width: f32, height: f32, corners: f32| {
            let spot = PictureSpot::default();
            let at = Bounds::new(point(px(x), px(y)), size(px(width), px(height)));
            spot.at.set(Some(at));
            spot.seen.set(at);
            End {
                spot,
                corners: px(corners),
                named: false,
                shaded: false,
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

    /// A tap opens the page before the light has got far: it doesn't jump to
    /// its fullest, and goes from where it was.
    #[test]
    fn its_light_goes_on_from_as_lit_as_it_was() {
        let way = way(true);
        let own = way.card.spot.bounds().unwrap();
        let light = Piece {
            page: false,
            is: Is::Light,
        };
        assert_eq!(way.float(own, light).opacity, 0.);
        let full = skaera::white().opacity(0.08);
        let mut fade = ColourFade::new(full.opacity(0.));
        fade.retarget_over(full, motion::LIGHT_IN);
        motion::advance(Duration::from_millis(16));
        let was = fade.sample().0.a / full.a;
        assert!(was > 0. && was < 0.5, "{was}");
        way.card.spot.lights(fade, full);
        way.card.spot.left();
        let mut last = way.float(own, light).opacity;
        assert!((last - was).abs() < 0.01, "{was} to {last}");
        for _ in 0..30 {
            motion::advance(Duration::from_millis(16));
            // As its page does, which is drawn as it was.
            way.card.spot.lights(fade, full);
            let now = way.float(own, light).opacity;
            assert!(now <= last && last - now < 0.2, "{last} to {now}");
            last = now;
        }
        assert_eq!(last, 0.);
        way.card.spot.back();
        way.card.spot.lights(fade, full);
        assert_eq!(way.float(own, light).opacity, 1.);
        motion::freeze_clock(None);
    }

    /// Cut off just where the picture is, both would be half there along the
    /// corners, with a bright line of the picture between.
    #[test]
    fn its_shade_reaches_past_its_soft_edge() {
        let way = way(true);
        let own = way.card.spot.bounds().unwrap();
        let clip = |is| {
            let float = way.float(own, Piece { page: false, is });
            (float.clip.unwrap(), float.clip_corners)
        };
        let (picture, corners) = clip(Is::Picture);
        assert_eq!(clip(Is::Shade), (picture.dilate(px(1.)), corners + px(1.)));
        assert_eq!(clip(Is::Light), (picture, corners));
        motion::freeze_clock(None);
    }

    /// Two of it, each half there, would show what's behind them.
    #[test]
    fn what_both_have_is_there_once_and_whole() {
        for opening in [true, false] {
            let way = way(opening);
            for _ in 0..60 {
                let both = [(&way.card, false), (&way.page, true)].map(|(end, page)| {
                    let own = end.spot.bounds().unwrap();
                    let is = Is::Shared;
                    way.float(own, Piece { page, is }).opacity
                });
                assert!(both == [1., 0.] || both == [0., 1.], "{both:?}");
                motion::advance(Duration::from_millis(11));
            }
            motion::freeze_clock(None);
        }
    }

    /// One scrolled part way under a header stays under it as it sets off, and
    /// is all there when it arrives.
    #[test]
    fn what_a_scrolled_page_cuts_comes_in_on_the_way() {
        let way = way(true);
        let card = Bounds::new(point(px(20.), px(-60.)), size(px(600.), px(200.)));
        let seen = Bounds::from_corners(point(px(20.), px(50.)), card.bottom_right());
        way.card.spot.at.set(Some(card));
        way.card.spot.seen.set(seen);
        let float = way.float(card, CARD);
        assert_eq!((float.clip, float.within), (Some(card), Some(seen)));
        motion::advance(Duration::from_secs_f32(motion::PAGE + 0.1));
        let page = way.page.spot.bounds();
        let float = way.float(card, CARD);
        assert_eq!((float.clip, float.within), (page, page));
        motion::freeze_clock(None);
    }

    #[test]
    fn a_picture_partly_out_of_the_window_is_drawn_in_it() {
        let window = Bounds::new(point(px(0.), px(0.)), size(px(800.), px(600.)));
        let at = |x: f32, y: f32| {
            let own = Bounds::new(point(px(x), px(y)), size(px(600.), px(200.)));
            in_sight(own, window).origin
        };
        assert_eq!(at(20.5, 30.25), point(px(20.5), px(30.25)), "in it, it stays");
        assert_eq!(at(20., -60.5), point(px(20.), px(0.5)));
        assert_eq!(at(20., 500.5), point(px(20.), px(399.5)));
    }

    /// Pictures of other shapes than each other included, or it would be
    /// another size at once as it sets off.
    #[test]
    fn what_both_have_is_as_tall_a_share_of_either() {
        for (width, height) in [(104., 65.), (320., 180.), (60., 180.)] {
            let way = way(true);
            let own = way.page.spot.bounds().unwrap();
            let card = Bounds::new(point(px(20.), px(400.)), size(px(width), px(height)));
            way.card.spot.at.set(Some(card));
            way.card.spot.seen.set(card);
            for page in [true, false] {
                let float = way.float(own, Piece { page, is: Is::Shared });
                let tall = drawn(own, &float).size.height;
                assert!((tall - card.size.height).abs() < px(0.01), "{tall:?} on {card:?}");
            }
        }
        motion::freeze_clock(None);
    }

    /// The shade goes as the picture does, and not as the other comes in.
    #[test]
    fn a_shade_fades_all_the_way() {
        let mut way = way(true);
        way.card.shaded = true;
        let own = way.card.spot.bounds().unwrap();
        let shade = |page| Piece { page, is: Is::Shade };
        let mut last = way.float(own, shade(false)).opacity;
        assert_eq!(last, 1.);
        for _ in 0..60 {
            motion::advance(Duration::from_millis(11));
            let now = way.float(own, shade(false)).opacity;
            assert!(now <= last && last - now < 0.1, "{last} to {now}");
            last = now;
        }
        assert_eq!(last, 0.);
        // With one on both, there's always just the one.
        way.page.shaded = true;
        way.start = motion::now();
        for _ in 0..60 {
            let both = [false, true].map(|page| way.float(own, shade(page)).opacity);
            assert_eq!(both[0] + both[1], 1.);
            motion::advance(Duration::from_millis(11));
        }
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
            is: Is::Over(Corner::BottomLeft),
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
