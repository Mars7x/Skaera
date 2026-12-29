//! The fill of what's chosen among several side by side, sliding from one
//! to the next: a toggle group's and tabs' (option C1, "Slim stretch",
//! chosen from mockups). The edge in front leaps ahead and the one behind
//! catches up, while the fill thins with its speed and fills back out as it
//! lands. Each label brightens as the fill passes over it.
//!
//! A toggle group's and a view switcher's can also be slid along by hand
//! ([`Slide::tabs`]), and move more playfully (`play`). A switch's knob is slid
//! the same way ([`Knob`]).
//!
//! Put a [`Slide::fill`] first in the (relative) track, then in each item a
//! [`Slide::place`], its own fill from [`Slide::item`] and its words in
//! [`Slide::ink`].

use crate::motion;
use crate::navigation::{Edges, Give};
use crate::press::{Covers, Drawn, Fill, Ink, Over, drawn_press_fill, ink};
use play::{Followed, Play};
use skaera::{
    App, BorderStyle, Bounds, ClickEvent, ContentMask, Corners, Element, ElementId,
    GlobalElementId, Haptic, Hitbox, HitboxBehavior, Hsla, IntoElement, LayoutId, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollDelta, ScrollWheelEvent,
    SharedString, Spring, Styled, TouchHold, TouchHoldEvent, TouchPhase, Window, canvas, point, px, quad,
    transparent_black,
};
use std::cell::{Cell, RefCell};
use std::mem;
use std::rc::Rc;
use std::time::Instant;

mod play;

/// Each edge's spring: the one in front, and the one behind.
const FRONT: Spring = Spring::lively(33.);
const BEHIND: Spring = Spring::lively(18.);
/// How much of its height it loses at full speed.
const THINS: f32 = 0.52;
/// Full speed, in points a second.
const FULL_SPEED: f32 = 520.;
/// Its height's spring, thinning and filling back out.
const THINNING: Spring = Spring::lively(50.);
const FILLING: Spring = Spring::lively(30.);
/// How near the pill's end the highlight is for that edge to take it along.
const NEAR_END: f32 = 14.;
/// The springs' step, short enough to be the same at any frame rate.
const STEP: f32 = 1. / 480.;

thread_local! {
    /// Where the finger that may slide a highlight went down.
    static FINGER: Cell<Option<Point<Pixels>>> = const { Cell::new(None) };
}

/// Whether what's scrolled from `position` is a finger on tabs it can slide
/// along, for the page they're on not to be swiped away by it.
pub(crate) fn has_finger(position: Point<Pixels>) -> bool {
    FINGER.get() == Some(position)
}

/// Has a finger that went down at `position` slide something along, as
/// [`has_finger`] says; None once it's let go of.
pub(crate) fn hold_finger(position: Option<Point<Pixels>>) {
    FINGER.set(position);
}

/// Shows the tab it's given, once the highlight is let go on it.
pub(crate) type Choose = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

/// A value on a spring.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sprung {
    pub at: f32,
    pub speed: f32,
}

impl Sprung {
    pub fn rest(at: f32) -> Sprung {
        Sprung { at, speed: 0. }
    }

    fn step(&mut self, to: f32, spring: Spring, dt: f32) {
        self.speed += spring.pull(self.at - to, self.speed) * dt;
        self.at += self.speed * dt;
    }

    fn settled(&self, to: f32, near: f32) -> bool {
        (self.at - to).abs() < near && self.speed.abs() < near * 20.
    }

    /// `seconds` on, heading for `to` and at rest once it's `near`; whether
    /// it's still moving.
    pub fn run(&mut self, to: f32, spring: Spring, seconds: f32, near: f32) -> bool {
        let mut left_over = seconds;
        while left_over > 0. {
            let dt = left_over.min(STEP);
            left_over -= dt;
            self.step(to, spring, dt);
        }
        let there = self.settled(to, near);
        if there {
            *self = Sprung::rest(to);
        }
        !there
    }
}

/// Where the fill is, along its track.
#[derive(Clone, Copy, Debug)]
struct Travel {
    left: Sprung,
    right: Sprung,
    /// How much of its height it has.
    height: Sprung,
}

impl Travel {
    fn rest(left: f32, right: f32) -> Travel {
        Travel {
            left: Sprung::rest(left),
            right: Sprung::rest(right),
            height: Sprung::rest(1.),
        }
    }

    /// `seconds` on, heading for `left` to `right`; whether it's still
    /// moving.
    fn run(&mut self, left: f32, right: f32, seconds: f32) -> bool {
        let mut left_over = seconds;
        while left_over > 0. {
            let dt = left_over.min(STEP);
            left_over -= dt;
            let rightward = left + right > self.left.at + self.right.at;
            let (on_left, on_right) = match rightward {
                true => (BEHIND, FRONT),
                false => (FRONT, BEHIND),
            };
            self.left.step(left, on_left, dt);
            self.right.step(right, on_right, dt);
            let speed = (self.left.speed.abs() + self.right.speed.abs()) / 2.;
            let speed = (speed / FULL_SPEED).min(1.);
            let height = 1. - THINS * speed * (2. - speed);
            let spring = match height < self.height.at {
                true => THINNING,
                false => FILLING,
            };
            self.height.step(height, spring, dt);
        }
        let there = self.left.settled(left, 0.2)
            && self.right.settled(right, 0.2)
            && self.height.settled(1., 0.005);
        if there {
            *self = Travel::rest(left, right);
        }
        !there
    }

    /// How much of `left` to `right` it covers, 0 to 1.
    fn covers(&self, left: f32, right: f32) -> f32 {
        let over = self.right.at.min(right) - self.left.at.max(left);
        (over / (right - left).max(1.)).clamp(0., 1.)
    }
}

/// What the fill keeps between frames.
struct Kept {
    travel: Option<Travel>,
    /// The item it was last at rest on.
    chosen: ElementId,
    /// The one it was last heading for.
    heading: ElementId,
    last: Instant,
    /// How much of each item the fill covers.
    covered: Vec<f32>,
    moving: bool,
    /// How far a press has shrunk the chosen one, and whether the fill goes
    /// with it: only if it was at rest there as the press began. The press
    /// that chose the item is still springing back as the fill sets off.
    press: f32,
    pressed: bool,
    /// What a view switcher's does besides.
    play: Play,
    /// Where it was last painted, and its corners.
    shown: Option<(Bounds<Pixels>, Pixels)>,
    /// Where its track begins across the window.
    begins: Pixels,
}

impl Kept {
    fn new(key: &ElementId, now: Instant) -> Kept {
        Kept {
            travel: None,
            chosen: key.clone(),
            heading: key.clone(),
            last: now,
            covered: Vec::new(),
            moving: false,
            press: 1.,
            pressed: false,
            play: Play::default(),
            shown: None,
            begins: px(0.),
        }
    }

    /// Told of the press's `scale`; whether it's one that has just begun to
    /// shrink the fill.
    fn press(&mut self, scale: f32) -> bool {
        let before = mem::replace(&mut self.press, scale);
        let begins = before == 1. && scale != 1.;
        if begins {
            self.pressed = !self.moving;
        }
        begins && self.pressed
    }

    /// What a press leaves of the fill's size.
    fn shrunk(&self) -> f32 {
        if self.pressed { self.press } else { 1. }
    }

    /// As [`Kept::run`], for tabs that can be slid along, those `enabled`.
    fn run_tabs(
        &mut self,
        (places, enabled): (&[Option<(f32, f32)>], &[bool]),
        (chosen, key): (usize, &ElementId),
        now: Instant,
        animate: bool,
    ) {
        let since = now.saturating_duration_since(self.last).as_secs_f32();
        self.last = now;
        let turned = self.heading != *key;
        if turned {
            self.heading = key.clone();
        }
        let place = places.get(chosen).copied().flatten();
        let Some((left, right)) = place else {
            (self.travel, self.moving, self.chosen) = (None, false, key.clone());
            return;
        };
        let mut travel = self.travel.unwrap_or(Travel::rest(left, right));
        let resting = travel.left.speed == 0. && travel.right.speed == 0.;
        // Not by the last it was all at rest on: an icon still rocks once the highlight has
        // landed, and going back to the tab before then would be a jump.
        if resting && !turned && !self.play.away() {
            // The tabs were laid out anew.
            if (travel.left.at, travel.right.at) != (left, right) {
                (travel.left, travel.right) = (Sprung::rest(left), Sprung::rest(right));
            }
        }
        // A first step from rest takes one frame's time.
        let seconds = since.min(1. / 30.);
        let tabs = (places, enabled);
        self.moving = self.play.run(&mut travel, tabs, (chosen, turned), seconds, animate);
        self.travel = Some(travel);
        if !self.moving {
            self.chosen = key.clone();
        }
    }

    /// The slid highlight, let go now: which tab it goes to.
    fn release(
        &mut self,
        places: &[Option<(f32, f32)>],
        enabled: &[bool],
        now: Instant,
    ) -> Option<usize> {
        self.play.release(&mut self.travel, places, enabled, now)
    }

    /// Item `index`'s icon is at `bounds`, for the highlight to run into.
    fn icon_at(&mut self, index: usize, bounds: Bounds<Pixels>) {
        let icons = &mut self.play.icons;
        if icons.len() <= index {
            icons.resize(index + 1, None);
        }
        let [left, right] = [bounds.left(), bounds.right()].map(|x| f32::from(x - self.begins));
        icons[index] = Some((left, right));
    }

    /// How item `index`'s words, or its `icon`, are where they're within
    /// `bounds`.
    fn over(&self, index: usize, icon: bool, bounds: Bounds<Pixels>) -> Over {
        let covers = match self.shown {
            Some((fill, _)) if holds(&fill, &bounds) => Covers::All,
            Some((fill, corners)) if fill.intersects(&bounds) => {
                Covers::Part(ContentMask::rounded(fill, Corners::all(corners)))
            }
            _ => Covers::None,
        };
        let knock = self.play.knocks.get(index).filter(|_| icon);
        Over {
            covers,
            turn: knock.map_or(0., |knock| knock.turn.at),
            scale: knock.map_or(1., |knock| 1. + knock.swell.at.clamp(-0.25, 0.6)),
            aside: knock.map_or(0., |knock| knock.aside.at),
            moving: self.moving,
        }
    }

    /// On to `now`, heading for the `chosen` of the items that are at
    /// `places` along the track.
    fn run(
        &mut self,
        places: &[Option<(f32, f32)>],
        (chosen, key): (usize, &ElementId),
        now: Instant,
        animate: bool,
    ) {
        let since = now.saturating_duration_since(self.last).as_secs_f32();
        self.last = now;
        self.moving = false;
        if self.heading != *key {
            // A press on the one it leaves is over.
            self.heading = key.clone();
            (self.press, self.pressed) = (1., false);
        }
        let place = places.get(chosen).copied().flatten();
        self.travel = place.map(|(left, right)| {
            let mut travel = match self.travel {
                Some(travel) if animate => travel,
                _ => Travel::rest(left, right),
            };
            let resting = travel.left.speed == 0. && travel.right.speed == 0.;
            if resting && self.chosen == *key {
                // The items were laid out anew, not another chosen.
                travel = Travel::rest(left, right);
            } else {
                // A first step from rest takes one frame's time, however
                // long ago the last was drawn.
                self.moving = travel.run(left, right, since.min(1. / 30.));
            }
            travel
        });
        if !self.moving {
            self.chosen = key.clone();
        }
        self.covered.clear();
        self.covered.extend(places.iter().map(|place| match (place, &self.travel) {
            (Some((left, right)), Some(travel)) => travel.covers(*left, *right),
            _ => 0.,
        }));
    }
}

/// Whether `inner` is all inside `outer`, or as good as.
fn holds(outer: &Bounds<Pixels>, inner: &Bounds<Pixels>) -> bool {
    let near = px(0.5);
    inner.left() >= outer.left() - near
        && inner.right() <= outer.right() + near
        && inner.top() >= outer.top() - near
        && inner.bottom() <= outer.bottom() + near
}

/// One frame's items, shared by the fill and what's in them.
struct Frame {
    chosen: usize,
    /// What tells the chosen one from the others, wherever it is.
    key: ElementId,
    /// Where each is, this frame.
    places: RefCell<Vec<Option<Bounds<Pixels>>>>,
    /// The fill's, once it's laid out.
    kept: RefCell<Option<Rc<RefCell<Kept>>>>,
    /// Which can be shown, for tabs the highlight can be slid along.
    tabs: Option<Rc<[bool]>>,
}

/// See the module's notes.
#[derive(Clone)]
pub(crate) struct Slide(Rc<Frame>);

impl Slide {
    /// For `count` items that come, go and move, `chosen` filled (none, past
    /// the last): while `key`, its own, stays the same, the fill stays on it.
    pub fn keyed(count: usize, chosen: usize, key: impl Into<ElementId>) -> Slide {
        Self::of(count, chosen, key.into(), None)
    }

    /// For a toggle group's or a view switcher's tabs, those that are `enabled`: the highlight
    /// moves playfully, and can be slid along them where its
    /// [`SlidingFill::on_slide`] says what that does.
    pub fn tabs(enabled: Vec<bool>, chosen: usize) -> Slide {
        Self::of(enabled.len(), chosen, chosen.into(), Some(enabled.into()))
    }

    fn of(count: usize, chosen: usize, key: ElementId, tabs: Option<Rc<[bool]>>) -> Slide {
        Slide(Rc::new(Frame {
            chosen,
            key,
            places: RefCell::new(vec![None; count]),
            kept: RefCell::new(None),
            tabs,
        }))
    }

    /// Whether a click on an item is one: the press may have slid the
    /// highlight instead.
    pub fn clicked(&self, event: &ClickEvent) -> bool {
        let kept = self.0.kept.borrow();
        let Some(mut kept) = kept.as_ref().map(|kept| kept.borrow_mut()) else {
            return true;
        };
        event.is_keyboard() || !mem::take(&mut kept.play.spent)
    }

    /// Whether item `index` is the one that's chosen.
    pub fn is_on(&self, index: usize) -> bool {
        self.0.chosen == index
    }

    /// The fill, kept under `id`: first in the track.
    pub fn fill(
        &self,
        id: impl Into<SharedString>,
        colour: Hsla,
        radius: f32,
        rim: Option<Hsla>,
    ) -> SlidingFill {
        SlidingFill {
            id: ElementId::Name(id.into()),
            slide: self.clone(),
            colour,
            radius,
            rim,
            shadow: None,
            held: colour,
            on_slide: None,
            give: None,
        }
    }

    /// Notes where item `index` is: in it, which must be `relative`.
    pub fn place(&self, index: usize) -> impl IntoElement + use<> {
        let frame = self.0.clone();
        canvas(
            move |bounds, _, _| {
                if let Some(place) = frame.places.borrow_mut().get_mut(index) {
                    *place = Some(bounds);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    /// Item `index`'s own fill, `hover` under the pointer. A press lights only its words: a
    /// fill of its own, still fading as the sliding one leaves, looked like a second
    /// highlight when tabs were tapped fast. The chosen one's is the sliding fill, which a press
    /// springs.
    pub fn item(
        &self,
        index: usize,
        id: String,
        hover: Hsla,
        radius: f32,
    ) -> impl IntoElement + use<> {
        let chosen = index == self.0.chosen;
        let clear = |colour: Hsla| if chosen { transparent_black() } else { colour };
        let tabs = self.0.tabs.is_some();
        drawn_press_fill(
            id,
            Fill {
                rest: clear(hover.opacity(0.)),
                hover: clear(hover),
                pressed: clear(hover),
                radius,
                spring: true,
            },
            Drawn {
                pointer_only: true,
                scale: (chosen && !tabs).then(|| {
                    let frame = self.0.clone();
                    let told: Rc<dyn Fn(f32) -> bool> = Rc::new(move |scale| {
                        let kept = frame.kept.borrow();
                        kept.as_ref().is_some_and(|kept| kept.borrow_mut().press(scale))
                    });
                    told
                }),
                quiet: tabs.then(|| {
                    let frame = self.0.clone();
                    let quiet: Rc<dyn Fn() -> bool> = Rc::new(move || {
                        let kept = frame.kept.borrow();
                        kept.as_ref().is_some_and(|kept| kept.borrow().play.sliding())
                    });
                    quiet
                }),
                ..Drawn::default()
            },
        )
    }

    /// Item `index`'s words and icons, `id` its fill's: `rest`, and `lit`
    /// under the pointer and as far as the fill is over it.
    pub fn ink(
        &self,
        index: usize,
        id: impl Into<String>,
        rest: Hsla,
        lit: Hsla,
        child: impl IntoElement,
    ) -> Ink {
        if self.0.tabs.is_some() {
            return self.lit(index, false, ink(id, rest, lit, child));
        }
        let slide = self.clone();
        ink(id, rest, lit, child).covered(move || {
            let kept = slide.0.kept.borrow();
            kept.as_ref().map_or((0., false), |kept| {
                let kept = kept.borrow();
                (kept.covered.get(index).copied().unwrap_or(0.), kept.moving)
            })
        })
    }
}

impl Slide {
    /// As [`Slide::ink`], for item `index`'s icon, which a highlight knocks as
    /// it runs into it.
    pub fn icon_ink(
        &self,
        index: usize,
        id: impl Into<String>,
        rest: Hsla,
        lit: Hsla,
        child: impl IntoElement,
    ) -> Ink {
        self.lit(index, true, ink(id, rest, lit, child))
    }

    fn lit(&self, index: usize, icon: bool, ink: Ink) -> Ink {
        let frame = self.0.clone();
        ink.over(move |bounds| match frame.kept.borrow().as_ref() {
            Some(kept) => {
                let mut kept = kept.borrow_mut();
                if icon {
                    kept.icon_at(index, bounds);
                }
                kept.over(index, icon, bounds)
            }
            None => Over {
                covers: Covers::None,
                turn: 0.,
                scale: 1.,
                aside: 0.,
                moving: false,
            },
        })
    }
}

/// See [`Slide::fill`].
pub(crate) struct SlidingFill {
    id: ElementId,
    slide: Slide,
    colour: Hsla,
    radius: f32,
    rim: Option<Hsla>,
    shadow: Option<skaera::BoxShadow>,
    /// Its colour while it's held.
    held: Hsla,
    on_slide: Option<Choose>,
    /// How the pill it's in gives.
    give: Option<Give>,
}

impl SlidingFill {
    /// It's in a pill that gives as `give` says: at an end, it goes with that edge rather than
    /// squash against it.
    pub fn gives(mut self, give: Give, shadow: Option<skaera::BoxShadow>) -> Self {
        self.shadow = shadow;
        self.give = Some(give);
        self
    }

    /// Lets it be slid along its tabs ([`Slide::tabs`]), `held` its colour
    /// meanwhile. Let go on another tab, it calls `choose` with that one.
    pub fn on_slide(mut self, held: Hsla, choose: Option<Choose>) -> Self {
        (self.held, self.on_slide) = (held, choose);
        self
    }
}

impl IntoElement for SlidingFill {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for SlidingFill {
    type RequestLayoutState = ();
    /// Where it can be slid.
    type PrepaintState = Option<Hitbox>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let chosen = &self.slide.0.key;
        let kept = window.with_element_state(id.expect("it has an id"), |kept, _| {
            let kept: Rc<RefCell<Kept>> = kept
                .unwrap_or_else(|| Rc::new(RefCell::new(Kept::new(chosen, motion::now()))));
            (kept.clone(), kept)
        });
        *self.slide.0.kept.borrow_mut() = Some(kept);
        let mut style = skaera::Style {
            position: skaera::Position::Absolute,
            ..skaera::Style::default()
        };
        style.inset = skaera::Edges::all(px(0.).into());
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        track: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) -> Option<Hitbox> {
        self.on_slide
            .is_some()
            .then(|| window.insert_hitbox(track, HitboxBehavior::Normal))
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        track: Bounds<Pixels>,
        _: &mut (),
        reach: &mut Option<Hitbox>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(kept) = self.slide.0.kept.borrow().clone() else {
            return;
        };
        let (frame, animate) = (&self.slide.0, motion::animate(cx));
        let (chosen, key) = (frame.chosen, frame.key.clone());
        let height = frame.places.borrow().get(chosen).copied().flatten();
        let height = height.map(|place| (place.center().y, f32::from(place.size.height)));
        // Along the track, so one that moves carries its fill with it.
        let along = |place: &Bounds<Pixels>| {
            let [left, right] = [place.left(), place.right()].map(|x| f32::from(x - track.left()));
            (left, right)
        };
        let places = frame.places.borrow();
        let places: Rc<[_]> = places.iter().map(|place| place.as_ref().map(along)).collect();
        let (radius, colour, rim) = (self.radius, self.colour, self.rim);
        if let Some(enabled) = frame.tabs.clone() {
            if let (Some(reach), Some(choose)) = (reach.take(), self.on_slide.take()) {
                let row = Row {
                    kept: kept.clone(),
                    track,
                    places: places.clone(),
                    enabled: enabled.clone(),
                    chosen,
                    carried: false,
                };
                row.listen(reach, choose, window);
            }
            let shadow = self.shadow.clone();
            let (held, give) = (self.held, self.give.clone());
            let ends = places.iter().flatten().fold(None, |ends: Option<(f32, f32)>, place| {
                Some(ends.map_or(*place, |ends| (ends.0, place.1)))
            });
            motion::paint_moving(window, move |shapes| {
                let mut kept = kept.borrow_mut();
                kept.play.gives = give.is_some();
                let (edges, giving) = give.as_ref().map_or_else(Default::default, Give::now);
                kept.run_tabs((&places, &enabled), (chosen, &key), motion::now(), animate);
                (kept.shown, kept.begins) = (None, track.left());
                if let (Some((middle, full)), Some(travel)) = (height, kept.travel) {
                    let grip = kept.play.grip.at.clamp(0., 1.);
                    let tall = travel.height.at.clamp(0.35, 1.3);
                    let height = full * tall * (1. - 0.03 * grip);
                    let left = travel.left.at + 1.2 * grip;
                    let right = (travel.right.at - 1.2 * grip).max(left + 1.);
                    // An edge of the pill takes it along as far as it's at that end.
                    let (first, last) = ends.unwrap_or((left, right));
                    let at = |gap: f32| (1. - gap.abs() / NEAR_END).clamp(0., 1.);
                    let edges = Edges {
                        left: edges.left * at(travel.left.at - first),
                        right: edges.right * at(travel.right.at - last),
                        ..edges
                    };
                    let bounds = edges.moved(Bounds::from_corners(
                        point(track.left() + px(left), middle - px(height / 2.)),
                        point(track.left() + px(right), middle + px(height / 2.)),
                    ));
                    let (height, left, right) = (
                        f32::from(bounds.size.height),
                        f32::from(bounds.left()),
                        f32::from(bounds.right()),
                    );
                    // Squashed, it keeps its shape: it's never a pill.
                    // In a pill that gives it stays as round as that.
                    let corners = if give.is_some() { height } else { radius * tall.min(1.) };
                    let corners = px(corners.min(height / 2.).min((right - left) / 2.));
                    kept.shown = Some((bounds, corners));
                    if let Some(shadow) = &shadow {
                        shapes.paint_shadows(bounds, Corners::all(corners), std::slice::from_ref(shadow));
                    }
                    shapes.paint_quad(quad(
                        bounds,
                        corners,
                        motion::mix(colour, held, grip),
                        px(if rim.is_some() { 1. } else { 0. }),
                        rim.unwrap_or_else(transparent_black),
                        BorderStyle::default(),
                    ));
                }
                kept.moving || giving
            });
            return;
        }
        // First in its track: the words, painted after it, go by where it is.
        motion::paint_moving(window, move |shapes| {
            let mut kept = kept.borrow_mut();
            kept.run(&places, (chosen, &key), motion::now(), animate);
            let press = kept.shrunk();
            if let (Some((middle, full)), Some(travel)) = (height, kept.travel) {
                let (left, right) = (travel.left.at, travel.right.at.max(travel.left.at + 1.));
                let centre = (left + right) / 2.;
                let half = (right - left) / 2. * press;
                let height = full * travel.height.at.clamp(0.1, 1.) * press;
                let bounds = Bounds::from_corners(
                    point(track.left() + px(centre - half), middle - px(height / 2.)),
                    point(track.left() + px(centre + half), middle + px(height / 2.)),
                );
                shapes.paint_quad(quad(
                    bounds,
                    px(radius.min(height / 2.).min(half)),
                    colour,
                    px(if rim.is_some() { 1. } else { 0. }),
                    rim.unwrap_or_else(transparent_black),
                    BorderStyle::default(),
                ));
            }
            kept.moving || press != 1.
        });
    }
}

/// A switch's knob, for it to be slid across: [`Row`] with its two places as
/// the tabs. The switch draws it.
#[derive(Clone)]
pub(crate) struct Knob(Rc<RefCell<Kept>>);

/// How far a knob goes, in points.
pub(crate) const KNOB_TRAVEL: f32 = 20.;

impl Knob {
    pub fn new() -> Knob {
        Knob(Rc::new(RefCell::new(Kept::new(&0usize.into(), motion::now()))))
    }

    /// Where it's held, 0 (off) to 1; None if it isn't.
    pub fn held(&self) -> Option<f32> {
        let along = self.0.borrow().play.slid_to()? / KNOB_TRAVEL;
        Some((along - 0.5).clamp(0., 1.))
    }

    /// Lets it be slid from anywhere on the switch, which fills `reach` and is
    /// `on` or not. Let go on the other side, it calls `toggle`. A press that
    /// slid it clicks nothing under it, whoever's that is.
    pub fn listen(
        &self,
        reach: Hitbox,
        on: bool,
        toggle: Rc<dyn Fn(&bool, &mut Window, &mut App)>,
        window: &mut Window,
    ) {
        let row = Row {
            kept: self.0.clone(),
            track: reach.bounds,
            places: Rc::new([Some((0., KNOB_TRAVEL)), Some((KNOB_TRAVEL, 2. * KNOB_TRAVEL))]),
            enabled: Rc::new([true, true]),
            chosen: usize::from(on),
            carried: true,
        };
        let choose = move |to: &usize, window: &mut Window, cx: &mut App| {
            toggle(&(*to == 1), window, cx)
        };
        row.listen(reach, Rc::new(choose), window);
    }
}

/// The tabs as they were painted, for what the pointer does to them.
#[derive(Clone)]
struct Row {
    kept: Rc<RefCell<Kept>>,
    track: Bounds<Pixels>,
    places: Rc<[Option<(f32, f32)>]>,
    enabled: Rc<[bool]>,
    chosen: usize,
    /// It goes as far as the pointer does, rather than to the pointer.
    carried: bool,
}

impl Row {
    /// Presses at `position`, if that's on the tabs and one is shown.
    fn press(&self, position: Point<Pixels>, finger: bool) -> bool {
        let shown = self.places.get(self.chosen).copied().flatten();
        let at = match shown.filter(|_| self.carried) {
            Some((left, right)) => (left + right) / 2.,
            None => f32::from(position.x - self.track.left()),
        };
        let within = |place: &Option<(f32, f32)>| {
            place.is_some_and(|(left, right)| (left..=right).contains(&at))
        };
        let mut there = self.places.iter().flatten();
        let first = there.next();
        let last = there.next_back().or(first);
        let on_them = first.zip(last).is_some_and(|(first, last)| at >= first.0 && at <= last.1);
        if !on_them || shown.is_none() {
            return false;
        }
        let on_it = within(&shown);
        let mut kept = self.kept.borrow_mut();
        kept.play.press(position, at, (finger, on_it), motion::now());
        true
    }

    /// Follows what has hold of it, now `by` from where it went down.
    /// Whether that's a slide, or may still be one.
    fn follow(&self, by: Point<Pixels>, window: &mut Window, cx: &mut App) -> bool {
        let mut kept = self.kept.borrow_mut();
        let followed = kept.play.follow(by, motion::now());
        if followed == Followed::Begins {
            kept.play.spent = true;
            let slid = Rc::downgrade(&self.kept);
            kept.play.escape = Some(cx.intercept_keystrokes(move |event, window, cx| {
                let key = &event.keystroke;
                if key.key == "escape"
                    && !key.modifiers.modified()
                    && let Some(kept) = slid.upgrade()
                    && kept.borrow_mut().play.cancel()
                {
                    cx.stop_propagation();
                    window.refresh();
                }
            }));
        }
        // Its two places are a switch's.
        let passed = if self.carried { Haptic::Click } else { Haptic::Tick };
        if let Some(felt) = kept.play.feels(&self.places, &self.enabled, passed) {
            window.haptic(felt);
        }
        // On its way, the frames it needs come by themselves.
        if followed == Followed::Begins || followed == Followed::Slides && !kept.moving {
            window.refresh();
        }
        !matches!(followed, Followed::Nothing | Followed::Leaves)
    }

    /// Lets go, and shows the tab it was slid to.
    fn release(&self, choose: &Choose, window: &mut Window, cx: &mut App) {
        let mut kept = self.kept.borrow_mut();
        let to = kept.release(&self.places, &self.enabled, motion::now());
        let escape = kept.play.escape.take();
        drop(kept);
        drop(escape);
        window.refresh();
        if let Some(to) = to.filter(|_| !self.carried) {
            window.haptic(Haptic::Drop);
            self.focus_goes(to, window);
        }
        if let Some(to) = to.filter(|to| *to != self.chosen) {
            choose(&to, window, cx);
        }
    }

    /// The focus, on the one that was pressed, goes to the one it was let go
    /// on, as a click there has it.
    fn focus_goes(&self, to: usize, window: &mut Window) {
        let Some(focused) = window.focused_bounds().map(|bounds| bounds.center()) else {
            return;
        };
        let along = f32::from(focused.x - self.track.left());
        let on = |place: &Option<(f32, f32)>| {
            place.is_some_and(|(left, right)| (left..=right).contains(&along))
        };
        let from = self.places.iter().position(on);
        if let Some(from) = from.filter(|_| self.track.contains(&focused)) {
            // Those that can't be chosen are no Tab stops.
            let rank = |index: usize| self.enabled[..index].iter().filter(|on| **on).count();
            crate::navigation::move_focus(rank(from), rank(to), window);
        }
    }

    /// Lets go of a finger that has hold of it, if one does.
    fn forget_finger(&self, window: &mut Window) {
        if self.kept.borrow().play.grabbed(true) {
            FINGER.set(None);
            self.cancel(window);
        }
    }

    fn cancel(&self, window: &mut Window) {
        self.kept.borrow_mut().play.cancel();
        window.refresh();
    }

    fn listen(self, reach: Hitbox, choose: Choose, window: &mut Window) {
        let row = self.clone();
        let over = reach.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _| {
            if !phase.capture() {
                return;
            }
            // A finger held on it asks for a menu with a right press, and has hold of it still
            // if there's none.
            if event.button != MouseButton::Left {
                return;
            }
            // A finger that's held on, or taken away, isn't heard to lift.
            row.forget_finger(window);
            row.kept.borrow_mut().play.spent = false;
            if over.is_hovered(window) && row.press(event.position, false) {
                window.refresh();
            }
        });
        let row = self.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if !phase.capture() {
                return;
            }
            // What's taken away is let go far outside the window.
            let gone = event.position.x < px(-5000.);
            if gone {
                row.forget_finger(window);
            }
            let (grabbed, spent) = {
                let play = &row.kept.borrow().play;
                (play.grabbed(false), play.spent)
            };
            if !grabbed {
                // Put back with Escape, the press is still the slide's.
                if spent && event.dragging() {
                    cx.stop_propagation();
                }
                return;
            }
            if event.pressed_button != Some(MouseButton::Left) || gone {
                return row.cancel(window);
            }
            let by = row.kept.borrow().play.gone_to(event.position);
            // Not on to the header's own, which would move the window.
            if row.follow(by, window, cx) {
                cx.stop_propagation();
            }
        });
        let (row, chosen) = (self.clone(), choose.clone());
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase.capture()
                && event.button == MouseButton::Left
                && row.kept.borrow().play.grabbed(false)
            {
                row.release(&chosen, window, cx);
            }
            // Whatever the switch is on has let go of the press by now, and
            // would only click.
            if phase.capture()
                && event.button == MouseButton::Left
                && row.carried
                && mem::take(&mut row.kept.borrow_mut().play.spent)
            {
                cx.stop_propagation();
            }
        });
        // A finger scrolls until it's held a moment, so its slide comes as
        // that. Only a touchscreen says a scroll has started.
        let (row, over, held) = (self.clone(), reach.clone(), self);
        window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
            if !phase.capture() {
                return;
            }
            let ours = has_finger(event.position) && row.kept.borrow().play.grabbed(true);
            match event.touch_phase {
                TouchPhase::Started => {
                    row.forget_finger(window);
                    let on_it = over.is_hovered(window) && row.press(event.position, true);
                    if on_it {
                        FINGER.set(Some(event.position));
                    }
                }
                TouchPhase::Ended if ours => {
                    FINGER.set(None);
                    row.release(&choose, window, cx);
                }
                TouchPhase::Moved if ours => {
                    let ScrollDelta::Pixels(by) = event.delta else {
                        return;
                    };
                    let by = row.kept.borrow().play.gone_by(by);
                    if row.follow(by, window, cx) {
                        cx.stop_propagation();
                    } else {
                        FINGER.set(None);
                    }
                }
                _ => {}
            }
        });
        // Held a moment, it can still slide, until a menu opens.
        window.on_mouse_event(move |event: &TouchHoldEvent, phase, window, cx| {
            if phase.capture() && event.phase == TouchHold::Opened {
                held.forget_finger(window);
            }
            if phase.capture()
                && event.phase == TouchHold::Held
                && reach.is_hovered(window)
                && has_finger(event.position)
            {
                window.prevent_default();
                cx.stop_propagation();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The front edge goes ahead, the fill thins on the way, and it lands
    /// full height where it was going.
    #[test]
    fn it_stretches_and_thins_on_its_way() {
        for (from, to) in [((0., 50.), (120., 180.)), ((120., 180.), (0., 50.))] {
            let mut travel = Travel::rest(from.0, from.1);
            let (mut widest, mut thinnest, mut frames) = (0f32, 1f32, 0);
            while travel.run(to.0, to.1, 1. / 60.) {
                widest = widest.max(travel.right.at - travel.left.at);
                thinnest = thinnest.min(travel.height.at);
                frames += 1;
                assert!(frames < 60, "still moving after a second");
            }
            assert!(widest > 80., "{widest}");
            assert!((0.4..0.8).contains(&thinnest), "{thinnest}");
            assert_eq!((travel.left.at, travel.right.at), to);
            assert_eq!(travel.height.at, 1.);
        }
    }

    /// It's in the same place whatever the frame rate.
    #[test]
    fn it_moves_alike_at_any_frame_rate() {
        let after = |frames: usize| {
            let mut travel = Travel::rest(0., 50.);
            for _ in 0..frames {
                travel.run(120., 180., 0.1 / frames as f32);
            }
            travel.left.at
        };
        assert!((after(6) - after(12)).abs() < 1.5, "{} {}", after(6), after(12));
    }

    /// A fill at rest on `key`, its frames and where it is.
    struct Try(Kept, Instant);

    impl Try {
        fn on(key: &'static str, place: (f32, f32)) -> Try {
            let now = Instant::now();
            let mut kept = Kept::new(&key.into(), now);
            kept.run(&[Some(place)], (0, &key.into()), now, true);
            Try(kept, now)
        }

        /// The next frame, with `key` chosen and at `place`: the fill's
        /// left, right and height.
        fn frame(&mut self, key: &'static str, place: (f32, f32)) -> (f32, f32, f32) {
            self.1 += std::time::Duration::from_millis(16);
            self.0.run(&[Some(place)], (0, &key.into()), self.1, true);
            let travel = self.0.travel.expect("it's somewhere");
            (travel.left.at, travel.right.at, travel.height.at)
        }

        /// The thinnest it gets on its way to `key` at `place`, where it
        /// ends.
        fn thinnest(&mut self, key: &'static str, place: impl Fn(f32) -> (f32, f32)) -> f32 {
            let mut thinnest = 1f32;
            for frame in 1..90 {
                let at = self.frame(key, place(frame as f32 * 0.016));
                thinnest = thinnest.min(at.2);
            }
            let (left, right) = place(90. * 0.016);
            assert!(!self.0.moving);
            let end = self.frame(key, (left, right));
            assert_eq!(end, (left, right, 1.));
            thinnest
        }
    }

    /// The same one laid out anew carries the fill with it, wherever it is
    /// in the row.
    #[test]
    fn it_stays_on_what_moves() {
        let mut fill = Try::on("b", (50., 100.));
        for at in [(48., 100.), (40., 96.), (20., 90.), (0., 75.)] {
            assert_eq!(fill.frame("b", at), (at.0, at.1, 1.));
            assert!(!fill.0.moving);
        }
    }

    /// Another in the very place the one before had is still another: it
    /// sets off after it, and squishes, as that one goes to its place.
    #[test]
    fn it_squishes_to_another_that_moves() {
        // The first was closed: the second widens leftward into its place.
        let widens = |t: f32| (200. * (-24. * t).exp(), 400.);
        assert!(Try::on("a", (0., 200.)).thinnest("b", widens) < 0.8);
        // A new one grows at the end.
        let grows = |t: f32| (400. - 130. * (1. - (-24. * t).exp()), 400.);
        assert!(Try::on("a", (0., 400.)).thinnest("b", grows) < 0.8);
    }

    /// Whenever it's sent back to the tab it left, it slides there: as it goes, as its icon
    /// still rocks, and at rest.
    #[test]
    fn tabs_never_jump_back() {
        let places = [Some((0., 80.)), Some((82., 210.))];
        let frame = std::time::Duration::from_micros(16_667);
        for frames in 1..90 {
            let mut now = Instant::now();
            let mut kept = Kept::new(&0usize.into(), now);
            let mut go = |kept: &mut Kept, to: usize| {
                now += frame;
                let was = kept.travel.map(|travel| travel.left.at);
                kept.run_tabs((&places, &[true; 2]), (to, &to.into()), now, true);
                let at = kept.travel.unwrap().left.at;
                was.map_or(0., |was| (at - was).abs())
            };
            go(&mut kept, 0);
            for _ in 0..frames {
                go(&mut kept, 1);
            }
            for _ in 0..90 {
                let step = go(&mut kept, 0);
                assert!(step < 40., "{step} in a frame, sent back after {frames}");
            }
            assert_eq!(kept.travel.unwrap().left.at, 0.);
        }
    }

    /// Another chosen part way there: it goes on from where it is, as fast
    /// as it was going.
    #[test]
    fn it_turns_part_way_without_a_jump() {
        let mut fill = Try::on("a", (0., 100.));
        let mut before = (0., 100., 1.);
        for frame in 0..5 {
            before = fill.frame("b", (300. - frame as f32, 400.));
        }
        let speed = fill.0.travel.unwrap().right.speed;
        assert!(speed > 500., "{speed}");
        let after = fill.frame("a", (0., 100.));
        assert!((after.0 - before.0).abs() < 30. && (after.1 - before.1).abs() < 30.);
        assert!((after.2 - before.2).abs() < 0.2);
    }

    /// The press that chose an item doesn't squeeze the fill on its way
    /// there; one on it at rest does.
    #[test]
    fn a_press_shrinks_only_a_fill_at_rest() {
        let mut fill = Try::on("a", (0., 100.));
        assert!(fill.0.press(0.98), "it's leaving one that's pressed");
        fill.frame("b", (300., 400.));
        assert!(!fill.0.press(0.95));
        assert_eq!(fill.0.shrunk(), 1.);
        for _ in 0..90 {
            fill.frame("b", (300., 400.));
        }
        // Still that press, as slow as it is.
        assert!(!fill.0.press(0.97));
        assert_eq!(fill.0.shrunk(), 1.);
        fill.0.press(1.);
        assert!(fill.0.press(0.95), "one that begins now");
        assert_eq!(fill.0.shrunk(), 0.95);
    }

    #[test]
    fn words_light_as_far_as_it_covers_them() {
        let travel = Travel::rest(0., 50.);
        assert_eq!(travel.covers(0., 50.), 1.);
        assert_eq!(travel.covers(25., 75.), 0.5);
        assert_eq!(travel.covers(60., 90.), 0.);
    }
}
