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
use std::cell::{Cell, RefCell};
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
#[derive(Clone)]
struct Kept {
    travel: Option<Travel>,
    chosen: usize,
    last: Instant,
    covered: Vec<f32>,
    press: Rc<Cell<f32>>,
}

/// One frame's items, shared by the fill and what's in them.
struct Frame {
    chosen: usize,
    /// How much of each the fill covers.
    covered: RefCell<Vec<f32>>,
    /// Where each is, this frame.
    places: RefCell<Vec<Option<Bounds<Pixels>>>>,
    /// How far a press has shrunk the chosen one.
    press: RefCell<Rc<Cell<f32>>>,
}

/// See the module's notes.
#[derive(Clone)]
pub(crate) struct Slide(Rc<Frame>);

impl Slide {
    /// For `count` items, `chosen` filled (none, past the last).
    pub fn new(count: usize, chosen: usize) -> Slide {
        Slide(Rc::new(Frame {
            chosen,
            covered: RefCell::new(only(count, chosen)),
            places: RefCell::new(vec![None; count]),
            press: RefCell::new(Rc::new(Cell::new(1.))),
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
                scale: chosen.then(|| self.0.press.borrow().clone()),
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
            slide.0.covered.borrow().get(index).copied().unwrap_or(0.)
        })
    }
}

fn only(count: usize, chosen: usize) -> Vec<f32> {
    (0..count)
        .map(|index| if index == chosen { 1. } else { 0. })
        .collect()
}

/// See [`Slide::fill`].
pub(crate) struct SlidingFill {
    id: ElementId,
    slide: Slide,
    colour: Hsla,
    radius: f32,
    rim: Option<Hsla>,
}

impl SlidingFill {
    fn kept(&self, id: Option<&GlobalElementId>, window: &mut Window) -> Kept {
        let chosen = self.slide.0.chosen;
        window.with_element_state(id.expect("it has an id"), |kept: Option<Kept>, _| {
            let kept = kept.unwrap_or_else(|| Kept {
                travel: None,
                chosen,
                last: motion::now(),
                covered: Vec::new(),
                press: Rc::new(Cell::new(1.)),
            });
            (kept.clone(), kept)
        })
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
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    /// First in its track, so what the items' words need from last frame is
    /// there before they're laid out.
    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let kept = self.kept(id, window);
        let frame = &self.slide.0;
        *frame.press.borrow_mut() = kept.press;
        if motion::animate(cx) && kept.covered.len() == frame.covered.borrow().len() {
            *frame.covered.borrow_mut() = kept.covered;
        }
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
        id: Option<&GlobalElementId>,
        track: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let mut kept = self.kept(id, window);
        let frame = self.slide.0.clone();
        let places = frame.places.borrow();
        // Along the track, so one that moves carries its fill with it.
        let along = |place: &Bounds<Pixels>| {
            (
                f32::from(place.left() - track.left()),
                f32::from(place.right() - track.left()),
            )
        };
        let now = motion::now();
        let since = now.saturating_duration_since(kept.last).as_secs_f32();
        let place = places.get(frame.chosen).copied().flatten();
        let mut moving = false;
        kept.travel = place.map(|place| {
            let (left, right) = along(&place);
            let mut travel = match kept.travel {
                Some(travel) if motion::animate(cx) => travel,
                _ => Travel::rest(left, right),
            };
            let resting = travel.left.speed == 0. && travel.right.speed == 0.;
            if resting && kept.chosen == frame.chosen {
                // The items were laid out anew, not another chosen.
                travel = Travel::rest(left, right);
            } else {
                // A first step from rest takes one frame's time, however
                // long ago the last was drawn.
                moving = travel.run(left, right, since.min(1. / 30.));
            }
            travel
        });
        if !moving {
            kept.chosen = frame.chosen;
        }
        let covered: Vec<f32> = places
            .iter()
            .map(|place| match (place, &kept.travel) {
                (Some(place), Some(travel)) => {
                    let (left, right) = along(place);
                    travel.covers(left, right)
                }
                _ => 0.,
            })
            .collect();
        // The words follow in the next frame.
        if moving || covered != kept.covered {
            motion::next_frame(window);
        }
        kept.covered = covered;
        kept.last = now;
        if let (Some(place), Some(travel)) = (place, kept.travel) {
            let press = kept.press.get();
            let (left, right) = (travel.left.at, travel.right.at.max(travel.left.at + 1.));
            let centre = (left + right) / 2.;
            let half = (right - left) / 2. * press;
            let full = f32::from(place.size.height);
            let height = full * travel.height.at.clamp(0.1, 1.) * press;
            let middle = place.center().y;
            let bounds = Bounds::from_corners(
                point(track.left() + px(centre - half), middle - px(height / 2.)),
                point(track.left() + px(centre + half), middle + px(height / 2.)),
            );
            window.paint_quad(quad(
                bounds,
                px(self.radius.min(height / 2.).min(half)),
                self.colour,
                px(if self.rim.is_some() { 1. } else { 0. }),
                self.rim.unwrap_or_else(transparent_black),
                BorderStyle::default(),
            ));
        }
        window.with_element_state(id.expect("it has an id"), |_: Option<Kept>, _| ((), kept));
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
