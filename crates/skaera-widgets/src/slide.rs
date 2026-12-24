//! The fill of what's chosen among several side by side, sliding from one
//! to the next: a toggle group's and tabs' (option C1, "Slim stretch",
//! chosen from mockups). The edge in front leaps ahead and the one behind
//! catches up, while the fill thins with its speed and fills back out as it
//! lands. Each label brightens as the fill passes over it.
//!
//! Put a [`Slide::fill`] first in the (relative) track, then in each item a
//! [`Slide::place`], its own fill from [`Slide::item`] and its words in
//! [`Slide::ink`].

use crate::motion;
use crate::press::{Drawn, Fill, Ink, drawn_press_fill, ink};
use skaera::{
    App, BorderStyle, Bounds, Element, ElementId, GlobalElementId, Hsla, IntoElement, LayoutId,
    Pixels, SharedString, Styled, Window, canvas, point, px, quad, transparent_black,
};
use std::cell::RefCell;
use std::mem;
use std::rc::Rc;
use std::time::Instant;

/// Each edge's spring, as how fast and how damped: the one in front, and
/// the one behind.
const FRONT: (f32, f32) = (33., 0.9);
const BEHIND: (f32, f32) = (18., 0.92);
/// How much of its height it loses at full speed.
const THINS: f32 = 0.52;
/// Full speed, in points a second.
const FULL_SPEED: f32 = 520.;
/// Its height's spring, thinning and filling back out.
const THINNING: (f32, f32) = (50., 0.85);
const FILLING: (f32, f32) = (30., 0.85);
/// The springs' step, short enough to be the same at any frame rate.
const STEP: f32 = 1. / 480.;

/// A value on a spring.
#[derive(Clone, Copy, Debug)]
struct Sprung {
    at: f32,
    speed: f32,
}

impl Sprung {
    fn rest(at: f32) -> Sprung {
        Sprung { at, speed: 0. }
    }

    fn step(&mut self, to: f32, (rate, damping): (f32, f32), dt: f32) {
        let pull = rate * rate * (to - self.at) - 2. * damping * rate * self.speed;
        self.speed += pull * dt;
        self.at += self.speed * dt;
    }

    fn settled(&self, to: f32, near: f32) -> bool {
        (self.at - to).abs() < near && self.speed.abs() < near * 20.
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
    chosen: usize,
    last: Instant,
    /// How much of each item the fill covers.
    covered: Vec<f32>,
    moving: bool,
    /// How far a press has shrunk the chosen one.
    press: f32,
}

impl Kept {
    /// On to `now`, heading for the `chosen` of the items that are at
    /// `places` along the track.
    fn run(
        &mut self,
        places: &[Option<(f32, f32)>],
        chosen: usize,
        now: Instant,
        animate: bool,
    ) {
        let since = now.saturating_duration_since(self.last).as_secs_f32();
        self.last = now;
        self.moving = false;
        let place = places.get(chosen).copied().flatten();
        self.travel = place.map(|(left, right)| {
            let mut travel = match self.travel {
                Some(travel) if animate => travel,
                _ => Travel::rest(left, right),
            };
            let resting = travel.left.speed == 0. && travel.right.speed == 0.;
            if resting && self.chosen == chosen {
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
            self.chosen = chosen;
        }
        self.covered.clear();
        self.covered.extend(places.iter().map(|place| match (place, &self.travel) {
            (Some((left, right)), Some(travel)) => travel.covers(*left, *right),
            _ => 0.,
        }));
    }
}

/// One frame's items, shared by the fill and what's in them.
struct Frame {
    chosen: usize,
    /// Where each is, this frame.
    places: RefCell<Vec<Option<Bounds<Pixels>>>>,
    /// The fill's, once it's laid out.
    kept: RefCell<Option<Rc<RefCell<Kept>>>>,
}

/// See the module's notes.
#[derive(Clone)]
pub(crate) struct Slide(Rc<Frame>);

impl Slide {
    /// For `count` items, `chosen` filled (none, past the last).
    pub fn new(count: usize, chosen: usize) -> Slide {
        Slide(Rc::new(Frame {
            chosen,
            places: RefCell::new(vec![None; count]),
            kept: RefCell::new(None),
        }))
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

    /// Item `index`'s own fill, `hover` under the pointer and `pressed` on
    /// a press. The chosen one's is the sliding fill, which a press springs.
    pub fn item(
        &self,
        index: usize,
        id: String,
        hover: Hsla,
        pressed: Hsla,
        radius: f32,
    ) -> impl IntoElement + use<> {
        let chosen = index == self.0.chosen;
        let clear = |colour: Hsla| if chosen { transparent_black() } else { colour };
        drawn_press_fill(
            id,
            Fill {
                rest: clear(hover.opacity(0.)),
                hover: clear(hover),
                pressed: clear(pressed),
                radius,
                spring: true,
            },
            Drawn {
                scale: chosen.then(|| {
                    let frame = self.0.clone();
                    let told: Rc<dyn Fn(f32) -> bool> = Rc::new(move |scale| {
                        frame.kept.borrow().as_ref().is_some_and(|kept| {
                            let before = mem::replace(&mut kept.borrow_mut().press, scale);
                            before == 1. && scale != 1.
                        })
                    });
                    told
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

/// See [`Slide::fill`].
pub(crate) struct SlidingFill {
    id: ElementId,
    slide: Slide,
    colour: Hsla,
    radius: f32,
    rim: Option<Hsla>,
}

impl IntoElement for SlidingFill {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for SlidingFill {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let chosen = self.slide.0.chosen;
        let kept = window.with_element_state(id.expect("it has an id"), |kept, _| {
            let kept: Rc<RefCell<Kept>> = kept.unwrap_or_else(|| {
                Rc::new(RefCell::new(Kept {
                    travel: None,
                    chosen,
                    last: motion::now(),
                    covered: Vec::new(),
                    moving: false,
                    press: 1.,
                }))
            });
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
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        track: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(kept) = self.slide.0.kept.borrow().clone() else {
            return;
        };
        let (frame, animate) = (&self.slide.0, motion::animate(cx));
        let chosen = frame.chosen;
        let height = frame.places.borrow().get(chosen).copied().flatten();
        let height = height.map(|place| (place.center().y, f32::from(place.size.height)));
        // Along the track, so one that moves carries its fill with it.
        let along = |place: &Bounds<Pixels>| {
            let [left, right] = [place.left(), place.right()].map(|x| f32::from(x - track.left()));
            (left, right)
        };
        let places = frame.places.borrow();
        let places: Vec<_> = places.iter().map(|place| place.as_ref().map(along)).collect();
        let (radius, colour, rim) = (self.radius, self.colour, self.rim);
        // First in its track: the words, painted after it, go by where it is.
        motion::paint_moving(window, move |shapes| {
            let mut kept = kept.borrow_mut();
            kept.run(&places, chosen, motion::now(), animate);
            let press = kept.press;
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

    #[test]
    fn words_light_as_far_as_it_covers_them() {
        let travel = Travel::rest(0., 50.);
        assert_eq!(travel.covers(0., 50.), 1.);
        assert_eq!(travel.covers(25., 75.), 0.5);
        assert_eq!(travel.covers(60., 90.), 0.);
    }
}
