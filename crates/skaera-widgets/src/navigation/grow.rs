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

use super::toolbar_view::SHADOW_HEIGHT;
use crate::motion::{self, ColourFade};
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    AnyElement, App, AvailableSpace, Bounds, Canvas, Corner, Div, Element, ElementId, Float, Global,
    GlobalElementId, Hsla, IntoElement, LayoutId, Loose, Pixels, ScrollHandle, ShadowEdge, Size,
    Stays, Window, canvas, div, point, px, size,
};
use std::cell::{Cell, RefCell};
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
    /// The shadow its page's header casts there.
    cast: Rc<RefCell<Option<Cast>>>,
}

/// The shadow a header casts on what's scrolled under it, for a picture there
/// to have it over it as it sets off and as it arrives: over both pages, it
/// would come and go at once.
#[derive(Clone, Debug)]
pub(super) struct Cast {
    pub(super) scroll: ScrollHandle,
    pub(super) gradient: skaera::Background,
    /// Where it falls, once that's known.
    pub(super) at: Bounds<Pixels>,
}

/// The shadows over what's being put in its place now, the nearest last.
#[derive(Default)]
struct Casts(Vec<Option<Cast>>);

impl Global for Casts {}

impl Cast {
    /// Has `cast` fall over what comes after this, up to where it
    /// [ends](Cast::ends), `top` under the top of the element this fills.
    pub(super) fn over_what_follows(cast: Option<Cast>, top: f32) -> Canvas<()> {
        canvas(
            move |bounds, _, cx| {
                let mut at = bounds;
                at.origin.y += px(top);
                at.size.height = px(SHADOW_HEIGHT);
                let cast = cast.map(|cast| Cast { at, ..cast });
                cx.default_global::<Casts>().0.push(cast);
            },
            |_, _, _, _| {},
        )
    }

    pub(super) fn ends() -> Canvas<()> {
        canvas(
            |_, _, cx| {
                cx.default_global::<Casts>().0.pop();
            },
            |_, _, _, _| {},
        )
    }

    /// How much of it there is, as its area is scrolled.
    fn strength(&self) -> f32 {
        skaera::scroll_shadow_strength(&self.scroll, ShadowEdge::Top)
    }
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

    // As in a card-to-page transition, carry the existing header shadow
    // over the moving picture until it clears its original scroll view.
    fn header_shadow(&self, progress: f32) -> Option<(Bounds<Pixels>, skaera::Background)> {
        let cast = self.cast.borrow();
        let cast = cast.as_ref()?;
        let opacity = cast.strength() * (1. - motion::stage(progress, 0., HALF));
        (opacity > 0.).then(|| (cast.at, cast.gradient.opacity(opacity)))
    }

    /// Reveal a full-size child of an expanding picture from the portion
    /// visible in its scroll view. Keep the original crop, even under a header.
    pub fn reveal(&self, progress: f32, content: impl IntoElement) -> AnyElement {
        let Some(full) = self.bounds() else { return content.into_any_element() };
        let seen = self.seen.get();
        let content = match self.header_shadow(progress) {
            Some((at, gradient)) if at.intersects(&seen) => {
                let shadow = canvas(|_, _, _| {}, move |_, _, window, _| {
                    window.paint_quad(skaera::fill(at, gradient));
                }).absolute().inset_0();
                div().absolute().inset_0().overflow_hidden().child(content).child(shadow)
                    .into_any_element()
            }
            _ => content.into_any_element(),
        };
        if full == seen || progress >= 1. {
            return content.into_any_element();
        }
        let left = 1. - progress.clamp(0., 1.);
        let l = (seen.left() - full.left()) * left;
        let t = (seen.top() - full.top()) * left;
        let r = (full.right() - seen.right()) * left;
        let b = (full.bottom() - seen.bottom()) * left;
        div().absolute().overflow_hidden().left(l).top(t).right(r).bottom(b)
            .child(div().absolute().left(-l).top(-t).right(-r).bottom(-b).child(content))
            .into_any_element()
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
        self.cast.take();
    }
}

/// One of the two pictures: where it is, and what it looks like.
pub struct GrowEnd {
    spot: PictureSpot,
    picture: AnyElement,
    over: Vec<(Corner, AnyElement)>,
    passing: Vec<(Corner, AnyElement)>,
    corners: Pixels,
    shade: Option<AnyElement>,
    shared: Option<AnyElement>,
    shared_at: Option<Within>,
    whole: Option<Size<Pixels>>,
}

/// Where something is in a picture of this size.
type Within = Rc<dyn Fn(Size<Pixels>) -> Bounds<Pixels>>;

impl GrowEnd {
    /// The one at `spot`, which looks like `picture`: something that fills
    /// the box it's in, its corners left square.
    pub fn new(spot: &PictureSpot, picture: impl IntoElement) -> Self {
        GrowEnd {
            spot: spot.clone(),
            picture: picture.into_any_element(),
            over: Vec::new(),
            passing: Vec::new(),
            corners: px(0.),
            shade: None,
            shared: None,
            shared_at: None,
            whole: None,
        }
    }

    /// How large the picture is before it's cropped to fill its place, or
    /// anything of that shape. It's cropped anew all the way with this, so that
    /// the same picture in both lies on itself. Without, each is cropped as in
    /// its own place, and the one is seen beside the other as it comes in.
    pub fn whole(mut self, whole: Size<Pixels>) -> Self {
        let there = whole.width > px(0.) && whole.height > px(0.);
        self.whole = there.then_some(whole);
        self
    }

    /// Something drawn over it, such as a name: laid out in the picture's
    /// box, it keeps its size and its distance from `corner` on the way. If
    /// the other picture has nothing over it, it fades.
    pub fn over(mut self, corner: Corner, child: impl IntoElement) -> Self {
        self.over.push((corner, child.into_any_element()));
        self
    }

    /// As [`GrowEnd::over`], for what looks otherwise over the other picture,
    /// such as a name that's larger there: one is gone before the other comes.
    pub fn passing(mut self, corner: Corner, child: impl IntoElement) -> Self {
        self.passing.push((corner, child.into_any_element()));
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

    /// Where that is in a picture of this size, if it isn't in the middle, or
    /// is another share of the height than in the other picture: it goes from
    /// its place in the one to its place in the other. Draw it there in what
    /// you give to [`GrowEnd::shared`].
    pub fn shared_at(
        mut self,
        place: impl Fn(Size<Pixels>) -> Bounds<Pixels> + 'static,
    ) -> Self {
        self.shared_at = Some(Rc::new(place));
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
    shared_at: Option<Within>,
}

impl End {
    /// Where what both have is, with the picture `at` this place.
    fn shared_in(&self, at: Bounds<Pixels>) -> Bounds<Pixels> {
        let Some(place) = &self.shared_at else { return at };
        place(at.size) + at.origin
    }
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
    /// The same, for what isn't alike over both.
    Passing(Corner),
    /// The shadow of its page's header, which stays where that is.
    Cast,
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
        let on_way = |from: Bounds<Pixels>, to: Bounds<Pixels>| {
            Bounds::new(
                point(between(from.left(), to.left()), between(from.top(), to.top())),
                size(
                    between(from.size.width, to.size.width),
                    between(from.size.height, to.size.height),
                ),
            )
        };
        let here = on_way(card, page);
        let (from_shared, to_shared) = (self.card.shared_in(card), self.page.shared_in(page));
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
            Is::Over(_) if self.card.named && self.page.named => either,
            Is::Over(_) | Is::Passing(_) => match piece.page {
                true => motion::stage(t, 0.6, 1.),
                false => 1. - motion::stage(t, 0., 0.4),
            },
            // The larger all the way: it's as sharp at either end.
            Is::Shared => {
                let page = cover(to_shared.size, from_shared.size) <= 1.;
                (page == piece.page) as u8 as f32
            }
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
            // As its page goes, and comes.
            Is::Cast => {
                let end = if piece.page { &self.page } else { &self.card };
                let strength = end.spot.cast.borrow().as_ref().map_or(0., Cast::strength);
                strength
                    * match piece.page {
                        true => motion::stage(t, HALF, 0.95),
                        false => 1. - motion::stage(t, 0., HALF),
                    }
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
            Is::Over(corner) | Is::Passing(corner) => {
                (1., here.corner(corner) - own.corner(corner))
            }
            Is::Shared => {
                let end = if piece.page { &self.page } else { &self.card };
                let (in_own, there) = (end.shared_in(own), on_way(from_shared, to_shared));
                let scale = there.size.height / in_own.size.height;
                let aside = (in_own.center() - own.center()) * scale;
                (scale, there.center() - own.center() - aside)
            }
            Is::Cast => (1., point(px(0.), px(0.))),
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

/// Where the picture that is `whole` before it's cropped would lie to fill
/// `place`, all of it, or as large as there's room for in `sight`: what's drawn
/// out of the window isn't there on the way.
fn uncropped(whole: Size<Pixels>, place: Bounds<Pixels>, sight: Size<Pixels>) -> Bounds<Pixels> {
    let filling = whole.map(|length| length * cover(whole, place.size));
    let fits = (sight.width / filling.width).min(sight.height / filling.height);
    let size = filling.map(|length| length * fits.min(1.));
    Bounds::centered_at(place.center(), size)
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
        shared_at: end.shared_at.clone(),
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
    let whole = [card.whole, page.whole];
    let mut pieces = Vec::new();
    let mut under = Vec::new();
    let mut shared = Vec::new();
    let mut shades = Vec::new();
    let mut lights = Vec::new();
    let mut names = Vec::new();
    let mut casts = Vec::new();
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
            // A whole card's is a colour of its own, under all that's on it.
            let on = if full.a < 1. { &mut lights } else { &mut under };
            on.push((end.spot.clone(), light, piece(Is::Light)));
        }
        for (corner, child) in end.over {
            names.push((end.spot.clone(), child, piece(Is::Over(corner))));
        }
        for (corner, child) in end.passing {
            names.push((end.spot.clone(), child, piece(Is::Passing(corner))));
        }
        casts.push((end.spot, div().into_any_element(), piece(Is::Cast)));
    }
    // Over both pictures: under the page's, they would go as that came in.
    pieces.append(&mut under);
    pieces.append(&mut shared);
    pieces.append(&mut shades);
    pieces.append(&mut lights);
    pieces.append(&mut names);
    pieces.append(&mut casts);
    stack.child(film).child(Flying { pieces, way, whole })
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
    /// How large the card's picture and the page's are before they're cropped.
    whole: [Option<Size<Pixels>>; 2],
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
        let cast = cx.default_global::<Casts>().0.last().cloned().flatten();
        self.spot.cast.replace(cast);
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
            let cast = spot.cast.borrow().clone().filter(|_| matches!(piece.is, Is::Cast));
            let (own, child) = match (cast, piece.is) {
                (Some(cast), _) => {
                    let shadow = div().size_full().bg(cast.gradient).into_any_element();
                    (Some(cast.at), shadow)
                }
                (None, Is::Cast) => continue,
                (None, Is::Picture) => {
                    let whole = self.whole[piece.page as usize];
                    let sight = window.content_mask().bounds.size;
                    let own = spot.bounds().filter(|own| !own.is_empty());
                    let all = |own| whole.map_or(own, |whole| uncropped(whole, own, sight));
                    (own.map(all), child)
                }
                _ => (spot.bounds(), child),
            };
            let Some(own) = own.filter(|own| !own.is_empty()) else {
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
                shared_at: None,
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

    /// A name that's larger on the page isn't seen twice, at two sizes.
    #[test]
    fn what_is_not_alike_is_gone_before_the_other_comes() {
        let mut way = way(true);
        (way.card.named, way.page.named) = (true, true);
        let is = Is::Passing(Corner::TopLeft);
        let there = |way: &Way| {
            [(&way.card, false), (&way.page, true)].map(|(end, page)| {
                way.float(end.spot.bounds().unwrap(), Piece { page, is }).opacity
            })
        };
        assert_eq!(there(&way), [1., 0.]);
        for _ in 0..60 {
            let both = there(&way);
            assert!(both[0] == 0. || both[1] == 0., "{both:?}");
            motion::advance(Duration::from_millis(16));
        }
        assert_eq!(there(&way), [0., 1.]);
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

    /// Something at the end of a card goes from there to the middle of its page.
    #[test]
    fn what_both_have_goes_from_its_place_in_the_one_to_that_in_the_other() {
        let mut way = way(true);
        // Larger than the card, and cut by it.
        let place = |of: Size<Pixels>| {
            Bounds::new(point(of.width - px(150.), px(10.)), size(px(190.), px(190.)))
        };
        way.card.shared_at = Some(Rc::new(place));
        let (card, page) = (way.card.spot.bounds().unwrap(), way.page.spot.bounds().unwrap());
        let seen = |own: Bounds<Pixels>, page: bool| {
            let float = way.float(own, Piece { page, is: Is::Shared });
            let end = if page { &way.page } else { &way.card };
            let at = end.shared_in(own);
            // As the window draws it: about the middle of what was laid out.
            let middle = own.center() + (at.center() - own.center()) * float.scale + float.offset;
            (middle, at.size.height * float.scale)
        };
        let near = |(at, tall): (skaera::Point<Pixels>, Pixels), to: Bounds<Pixels>| {
            let off = at - to.center();
            assert!(off.x.abs() < px(0.01) && off.y.abs() < px(0.01), "{at:?} {to:?}");
            assert!((tall - to.size.height).abs() < px(0.01), "{tall:?} {to:?}");
        };
        let from = place(card.size) + card.origin;
        near(seen(card, false), from);
        near(seen(page, true), from);
        motion::advance(Duration::from_secs_f32(motion::PAGE + 0.1));
        near(seen(card, false), page);
        near(seen(page, true), page);
        motion::freeze_clock(None);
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

    /// The same picture in both lies on itself all the way, however each crops
    /// it, and is cropped as in its place at either end.
    #[test]
    fn the_same_picture_lies_on_itself() {
        let whole = size(px(1040.), px(316.));
        let near = |a: Bounds<Pixels>, b: Bounds<Pixels>| {
            let off = [a.left() - b.left(), a.top() - b.top(), a.right() - b.right()];
            assert!(off.iter().all(|off| off.abs() < px(0.05)), "{a:?} {b:?}");
        };
        let sight = size(px(1080.), px(900.));
        for (wide, tall) in [(736., 240.), (300., 260.), (900., 200.)] {
            let way = way(true);
            let place = Bounds::new(point(px(20.), px(60.)), size(px(wide), px(tall)));
            way.card.spot.at.set(Some(place));
            way.card.spot.seen.set(place);
            let to = way.page.spot.bounds().unwrap();
            let own = [place, to].map(|place| uncropped(whole, place, sight));
            for step in 0..=10 {
                let on_way = [CARD, PAGE].map(|piece| {
                    let own = own[piece.page as usize];
                    drawn(own, &way.float(own, piece))
                });
                near(on_way[0], on_way[1]);
                if step == 0 {
                    near(on_way[0], uncropped(whole, place, size(px(1e5), px(1e5))));
                }
                motion::advance(Duration::from_secs_f32(motion::PAGE / 9.));
            }
            motion::freeze_clock(None);
        }
    }

    /// The shadow of a header is over what's scrolled under it from the start,
    /// as it was on its page, and stays at the header as the picture goes.
    #[test]
    fn a_headers_shadow_goes_with_its_page() {
        let way = way(true);
        let at = Bounds::new(point(px(0.), px(50.)), size(px(800.), px(14.)));
        let scroll = ScrollHandle::new();
        scroll.set_offset(point(px(0.), px(-60.)));
        let gradient = ShadowEdge::Top.gradient(skaera::black().opacity(0.19));
        way.card.spot.cast.replace(Some(Cast { scroll: scroll.clone(), gradient, at }));
        let shadow = |page| way.float(at, Piece { page, is: Is::Cast });
        assert_eq!((shadow(false).opacity, shadow(true).opacity), (1., 0.));
        motion::advance(Duration::from_secs_f32(motion::PAGE / 6.));
        let on_way = shadow(false);
        assert!(on_way.opacity > 0. && on_way.opacity < 1., "{}", on_way.opacity);
        assert_eq!((on_way.scale, on_way.offset), (1., point(px(0.), px(0.))));
        motion::advance(Duration::from_secs_f32(motion::PAGE));
        assert_eq!(shadow(false).opacity, 0.);
        motion::freeze_clock(None);
        // There's none on a page at its top.
        let way = self::way(true);
        scroll.set_offset(point(px(0.), px(0.)));
        way.card.spot.cast.replace(Some(Cast { scroll, gradient, at }));
        assert_eq!(way.float(at, Piece { page: false, is: Is::Cast }).opacity, 0.);
        motion::freeze_clock(None);
    }

    #[skaera::test]
    fn an_expanding_picture_fades_the_header_shadow_in_both_directions(cx: &mut skaera::TestAppContext) {
        let _window = cx.add_empty_window();
        let spot = PictureSpot::default();
        let at = Bounds::new(point(px(0.), px(50.)), size(px(800.), px(14.)));
        let scroll = ScrollHandle::new();
        scroll.set_offset(point(px(0.), px(-60.)));
        let gradient = ShadowEdge::Top.gradient(skaera::black().opacity(0.19));
        spot.cast.replace(Some(Cast { scroll: scroll.clone(), gradient, at }));
        for progress in [0., 0.25, 0.5, 1., 0.5, 0.25, 0.] {
            let opacity = 1. - motion::stage(progress, 0., HALF);
            let expected = (opacity > 0.).then(|| (at, gradient.opacity(opacity)));
            assert_eq!(spot.header_shadow(progress), expected);
        }
        scroll.set_offset(point(px(0.), px(0.)));
        assert!(spot.header_shadow(0.).is_none());
    }

    #[skaera::test]
    fn an_expanding_picture_keeps_its_crop_below_the_header(cx: &mut skaera::TestAppContext) {
        let cx = cx.add_empty_window();
        let spot = PictureSpot::default();
        let full = Bounds::new(point(px(0.), px(0.)), size(px(400.), px(300.)));
        spot.at.set(Some(full));
        spot.seen.set(Bounds::new(point(px(0.), px(60.)), size(px(400.), px(240.))));
        for p in [0., 0.5, 1., 0.5, 0.] {
            let picture = spot.clone();
            let got = Rc::new(Cell::new(None));
            let read = got.clone();
            cx.draw(full.origin, full.size, move |_, _| {
                let child = canvas(move |area, w, _| {
                    read.set(Some((area, w.content_mask().bounds.top())));
                }, |_, _, _, _| {}).absolute().inset_0();
                div().size_full().child(picture.reveal(p, child))
            });
            assert_eq!(got.get(), Some((full, px(60. * (1. - p)))));
        }
    }

    /// A picture knows the shadow of the view it's in, and one outside has none.
    #[skaera::test]
    fn a_picture_has_the_shadow_of_its_own_view(cx: &mut skaera::TestAppContext) {
        let [inside, outside] = [(); 2].map(|_| PictureSpot::default());
        let cx = cx.add_empty_window();
        let scroll = ScrollHandle::new();
        let (held, beside) = (inside.clone(), outside.clone());
        cx.draw(point(px(0.), px(0.)), size(px(400.), px(300.)), move |_, _| {
            let style = Style::for_scheme("Inter".into(), false, 0x3584e4);
            let picture = |spot: &PictureSpot| spot.holds(div().h(px(40.)).w(px(60.)));
            let view = crate::ToolbarView::new("view")
                .top_bar(div().h(px(46.)))
                .scroll(&scroll)
                .content(picture(&held))
                .build(&style);
            let view = div().h(px(200.)).flex().flex_col().child(view);
            div().size_full().child(view).child(picture(&beside))
        });
        let cast = inside.cast.borrow().as_ref().map(|cast| cast.at);
        let falls = Bounds::new(point(px(0.), px(46.)), size(px(400.), px(SHADOW_HEIGHT)));
        assert_eq!(cast, Some(falls));
        assert!(outside.cast.borrow().is_none());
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
