//! Going back and forward between pages with a swipe:
//! [`NavigationView`](super::NavigationView) and a collapsed
//! [`NavigationSplitView`](super::NavigationSplitView) do once the app gives
//! them a [`SwipeState`].
//!
//! - Fingers going right take the page with them, uncovering the one it was
//!   pushed over. Let go past half way, or while still moving, it goes; else
//!   it comes back.
//! - Fingers going left pull the page a little way, more and more stiffly:
//!   the page to come isn't made until it's gone to. Let go far enough, or
//!   while still moving, the app goes forward. An app that can draw that page
//!   before going to it says so
//!   ([`NavigationView::forward_follows`](super::NavigationView::forward_follows)):
//!   it then comes in with the fingers, as going back does the other way.
//! - It's a swipe once it's plainly sideways, and to where there's a page.
//!   Anything else is left to what's inside. Something inside that scrolls
//!   sideways itself never gets these, so don't give a state over one.
//! - Until it's plain, what's inside hears only of fingers going more up or
//!   down than sideways, and as it becomes a swipe what they pulled past its
//!   end springs back. The page swiped away goes straight across.
//! - The page keeps to the fingers, but goes no faster than can be seen
//!   going (`FASTEST`): fingers may cross a narrow window in a frame or two,
//!   and a page that did as well only flashed.
//! - A finger on a touchscreen does as a touchpad's do. A mouse wheel does
//!   nothing here.
//! - With animations off, the page still follows the fingers, and arrives at
//!   once.

use super::navigation_view::Handler;
use crate::motion;
use skaera::prelude::*;
use skaera::{
    App, Canvas, DispatchPhase, EntityId, Haptic, Hitbox, HitboxBehavior, Pixels, Point, ScrollDelta,
    ScrollWheelEvent, SharedString, TouchPhase, Window, canvas,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How far fingers go before it's plain which way, in points.
const DECIDED: f32 = 8.;
/// A pause this long ends a swipe whose end isn't told.
const PAUSE: Duration = Duration::from_millis(1000);
/// The stretch of a swipe its speed is taken over.
const SPEED_OVER: Duration = Duration::from_millis(100);
/// The slowest speed that goes by itself, in points a second.
const GOES: f32 = 300.;
/// How far of the page's width uncovers enough to go back when let go.
const HALF: f32 = 0.5;
/// How far fingers go left, of the page's width, to go forward when let go,
/// and the most the page moves for it.
const FORWARD: f32 = 0.25;
const PULL: f32 = 0.12;
/// How fast the page comes to rest, per second (exponential).
const SETTLE: f32 = 14.;
/// The fastest the page goes, in page widths a second. Quicker fingers are
/// caught up with.
const FASTEST: f32 = 6.;
/// How long it's taken to have had to move in, where nothing says.
const FRAME: f32 = 1. / 60.;
/// The same in points a second, for what's smaller than a page.
const FASTEST_POINTS: f32 = 1500.;
/// Nearer its place than this, of its width, it's there.
const THERE: f32 = 0.003;
/// Held this close to its place, in points, or to being out of sight, it's
/// drawn there: any nearer was a hair of the other page along its edge.
const HAIR: f32 = 2.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Swipe {
    #[default]
    None,
    /// How far, before it's plain which way.
    Undecided(Point<f32>),
    Ours,
    /// For what's inside, until the fingers lift.
    Theirs,
}

/// Where a swipe asks the app to go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Go {
    Back,
    Forward,
}

/// A swipe one way or the other, and what it moves coming to rest: a page
/// here, and a bottom sheet (`crate::dialog`).
#[derive(Default)]
pub(crate) struct Motion {
    /// How far the fingers have gone, in page widths: right above nought.
    pub(crate) gone: f32,
    /// Where the page is drawn, and when it was last moved: on its way to
    /// where the fingers have it.
    pub(crate) shown: f32,
    paced: Option<Instant>,
    /// Where the page is on its way to, once let go.
    pub(crate) goal: Option<f32>,
    pub(crate) swipe: Swipe,
    pub(crate) last: Option<Instant>,
    pub(crate) heard: Option<Instant>,
    /// A finger is on a touchscreen, whose lifting is always told.
    held: bool,
    samples: Vec<(Instant, f32)>,
    /// The page's width, as last drawn.
    pub(crate) extent: f32,
    pub(crate) back: bool,
    forward: bool,
    /// The page forward comes with the fingers, rather than being pulled for.
    follows: bool,
    pub(crate) animate: bool,
    pub(crate) ticking: bool,
    /// The page shown when last drawn.
    tag: Option<SharedString>,
    /// Gone to by a swipe, so the page shown next is in its place already.
    went: bool,
}

impl Motion {
    /// Where the fingers have the page, of its width.
    fn fingers(&self) -> f32 {
        if self.gone >= 0. {
            self.gone.min(1.)
        } else if self.follows {
            self.gone.max(-1.)
        } else {
            -PULL * (-self.gone / PULL).tanh()
        }
    }

    /// The fastest it goes, in its own widths a second.
    fn fastest(&self) -> f32 {
        FASTEST.max(FASTEST_POINTS / self.extent.max(1.))
    }

    /// Moves the page to where the fingers have it, or as far that way as it
    /// goes by `now`.
    fn pace(&mut self, now: Instant) {
        let since = self.paced.replace(now).map_or(FRAME, |last| {
            now.saturating_duration_since(last).as_secs_f32().min(0.05)
        });
        let most = if self.animate { self.fastest() * since } else { f32::INFINITY };
        self.shown += (self.fingers() - self.shown).clamp(-most, most);
    }

    /// Puts it `at` a place, at rest there or on its way from it.
    fn place(&mut self, at: f32) {
        (self.gone, self.shown) = (at, at);
    }

    /// How far right the page is drawn, of its width.
    pub(crate) fn offset(&self) -> f32 {
        let offset = self.shown;
        let hair = HAIR / self.extent.max(1.);
        if offset.abs() < hair {
            0.
        } else if offset.abs() > 1. - hair {
            offset.signum()
        } else {
            offset
        }
    }

    pub(crate) fn paused(&self, now: Instant) -> bool {
        let still = |heard| now.saturating_duration_since(heard) > PAUSE;
        !self.held && self.heard.is_none_or(still)
    }

    /// A finger went down on a touchscreen: whether it caught a page still
    /// moving, which then stays with it.
    pub(crate) fn touched(&mut self, now: Instant) -> bool {
        let caught = self.goal.take().is_some();
        self.swipe = if caught { Swipe::Ours } else { Swipe::None };
        self.held = true;
        self.heard = Some(now);
        self.samples.clear();
        caught
    }

    /// Fingers moving by `delta`: whether it's taken.
    pub(crate) fn swiped(&mut self, delta: Point<f32>, now: Instant) -> bool {
        if self.paused(now) {
            self.swipe = Swipe::None;
        }
        self.heard = Some(now);
        let moved = match self.swipe {
            Swipe::Theirs => return false,
            Swipe::Ours => delta.x,
            Swipe::None | Swipe::Undecided(_) => {
                let mut total = delta;
                if let Swipe::Undecided(before) = self.swipe {
                    total.x += before.x;
                    total.y += before.y;
                }
                let somewhere = if total.x > 0. { self.back } else { self.forward };
                // One that's still on its way is caught either way.
                let sideways =
                    total.x.abs() > total.y.abs() && (somewhere || self.goal.is_some());
                if total.x.abs().max(total.y.abs()) < DECIDED {
                    self.swipe = Swipe::Undecided(total);
                    return sideways;
                }
                if !sideways {
                    self.swipe = Swipe::Theirs;
                    return false;
                }
                self.swipe = Swipe::Ours;
                self.went = false;
                self.goal = None;
                self.samples.clear();
                total.x
            }
        } / self.extent.max(1.);
        self.samples.push((now, moved));
        self.gone = (self.gone + moved).clamp(
            if self.forward { -1. } else { 0. },
            if self.back { 1. } else { 0. },
        );
        self.pace(now);
        true
    }

    /// The fingers lifted: whether the swipe was taken, and where it goes at
    /// once.
    pub(crate) fn lifted(&mut self, now: Instant) -> (bool, Option<Go>) {
        let ours = std::mem::take(&mut self.swipe) == Swipe::Ours;
        self.held = false;
        self.heard = None;
        if !ours {
            return (false, None);
        }
        let recent = |at: &Instant| now.saturating_duration_since(*at) <= SPEED_OVER;
        let first = self.samples.iter().find(|(at, _)| recent(at));
        let speed = first.map_or(0., |(first, _)| {
            let moved: f32 = self
                .samples
                .iter()
                .filter(|(at, _)| recent(at))
                .map(|(_, moved)| moved)
                .sum();
            let took = now.saturating_duration_since(*first).as_secs_f32();
            moved * self.extent / took.max(0.016)
        });
        self.samples.clear();
        let mut go = None;
        let mut goal = 0.;
        if !skaera::platform::touch::pan_cancelled() {
            if self.gone > 0. {
                if speed > GOES || (self.gone > HALF && speed > -GOES) {
                    goal = 1.;
                }
            } else if self.gone < 0. && self.follows {
                if speed < -GOES || (self.gone < -HALF && speed < GOES) {
                    goal = -1.;
                }
            } else if self.gone < 0. && (speed < -GOES || (self.gone < -FORWARD && speed < GOES)) {
                go = Some(Go::Forward);
            }
        }
        // Drawn from where it is, not from how far the fingers went.
        self.place(self.offset());
        self.paced = None;
        if self.animate {
            (self.goal, self.last) = (Some(goal), Some(now));
        } else {
            self.place(0.);
            if goal != 0. {
                go = self.arrived(goal);
            }
        }
        (true, go)
    }

    /// The page is all the way out, or another all the way in over it.
    fn arrived(&mut self, goal: f32) -> Option<Go> {
        self.place(0.);
        (self.goal, self.went) = (None, true);
        Some(if goal > 0. { Go::Back } else { Go::Forward })
    }

    /// On to `now`: where to go, having arrived.
    pub(crate) fn step(&mut self, now: Instant) -> Option<Go> {
        if self.swipe == Swipe::Ours && self.paused(now) {
            return self.lifted(now).1;
        }
        if self.swipe == Swipe::Ours {
            self.pace(now);
        }
        let goal = self.goal?;
        // A frame that comes late goes no further than a slow one would.
        let since = self.last.map_or(0., |last| {
            now.saturating_duration_since(last).as_secs_f32().min(0.05)
        });
        self.last = Some(now);
        let left = goal - self.gone;
        let most = self.fastest() * since;
        let left = left - (left * (1. - (-SETTLE * since).exp())).clamp(-most, most);
        if left.abs() > THERE {
            self.place(goal - left);
            return None;
        }
        if goal != 0. {
            return self.arrived(goal);
        }
        self.place(0.);
        self.goal = None;
        None
    }

    pub(crate) fn moving(&self) -> bool {
        self.goal.is_some() || self.swipe == Swipe::Ours
    }
}

/// Where a swipe between a view's pages has got to: kept by the app from
/// frame to frame, one for each view.
#[derive(Clone, Default)]
pub struct SwipeState(Rc<RefCell<Motion>>);

impl SwipeState {
    /// How much of the page underneath is uncovered, from 0 to 1. Above
    /// nought, give the view that page
    /// ([`NavigationView::under`](super::NavigationView::under)).
    pub fn uncovered(&self) -> f32 {
        self.offset().max(0.)
    }

    /// How much of the page forward leads to has come in over this one, from
    /// 0 to 1, where it follows the fingers. Above nought, give the view that
    /// page ([`NavigationView::over`](super::NavigationView::over)).
    pub fn covered(&self) -> f32 {
        let motion = self.0.borrow();
        if motion.follows { (-motion.offset()).max(0.) } else { 0. }
    }

    /// How far right the page is, of its width: below nought, pulled left.
    pub(crate) fn offset(&self) -> f32 {
        self.0.borrow().offset()
    }

    /// Notes the page drawn: another one is in its place, whatever the swipe
    /// was doing. Whether a swipe brought it, so nothing need bring it in.
    pub(crate) fn follow(&self, tag: &SharedString) -> bool {
        let mut motion = self.0.borrow_mut();
        if motion.tag.as_ref() == Some(tag) {
            return false;
        }
        motion.tag = Some(tag.clone());
        motion.place(0.);
        motion.goal = None;
        if motion.swipe != Swipe::None {
            motion.swipe = Swipe::Theirs;
        }
        std::mem::take(&mut motion.went)
    }

    fn tick(&self, view: EntityId, back: Option<Handler>, forward: Option<Handler>, window: &Window) {
        {
            let mut motion = self.0.borrow_mut();
            if motion.ticking || !motion.moving() {
                return;
            }
            motion.ticking = true;
        }
        let state = self.clone();
        window.on_next_frame(move |window, cx| {
            let (before, go) = {
                let mut motion = state.0.borrow_mut();
                motion.ticking = false;
                (motion.shown, motion.step(motion::now()))
            };
            window.set_moving();
            to(go, &back, &forward, window, cx);
            if go.is_some() || state.0.borrow().shown != before {
                cx.notify(view);
            }
            state.tick(view, back, forward, window);
        });
    }

    /// Takes the swipes over its parent: put it first there, so it hears
    /// them before what's inside does.
    /// `follows` where the page forward comes with the fingers.
    pub(crate) fn listen(
        &self,
        back: Option<Handler>,
        forward: Option<Handler>,
        follows: bool,
    ) -> Canvas<Hitbox> {
        {
            let mut motion = self.0.borrow_mut();
            (motion.back, motion.forward) = (back.is_some(), forward.is_some());
            motion.follows = follows;
        }
        let state = self.clone();
        let measured = self.clone();
        canvas(
            move |bounds, window, cx| {
                let mut motion = measured.0.borrow_mut();
                motion.extent = f32::from(bounds.size.width);
                motion.animate = motion::animate(cx);
                window.insert_hitbox(bounds, HitboxBehavior::Normal)
            },
            move |_, hitbox: Hitbox, window, _| {
                let view = window.current_view();
                state.tick(view, back.clone(), forward.clone(), window);
                if back.is_some() || forward.is_some() {
                    window.press_after_rest(hitbox.id);
                }
                window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || !hitbox.should_handle_scroll(window) {
                        return;
                    }
                    let now = motion::now();
                    if event.touch_phase == TouchPhase::Started {
                        // During a committed back swipe, the exposed page is
                        // already stationary. Finish the pop before its tap.
                        // Only the moving page can be caught and dragged back.
                        let x = f32::from(event.position.x - hitbox.bounds.left());
                        let exposed = {
                            let motion = state.0.borrow();
                            motion.goal == Some(1.) && x < motion.offset() * motion.extent
                        };
                        if exposed {
                            let go = state.0.borrow_mut().arrived(1.);
                            to(go, &back, &forward, window, cx);
                            cx.notify(view);
                            // Stop old scroll handlers without suppressing
                            // the platform's subsequent touch and click.
                            cx.stop_propagation();
                        } else if state.0.borrow_mut().touched(now) {
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                        return;
                    }
                    // Along tabs, it slides their highlight.
                    if event.touch_phase == TouchPhase::Moved && window.handles_slide(event.position) {
                        return;
                    }
                    let was = state.0.borrow().swipe;
                    let (taken, go) = {
                        let mut motion = state.0.borrow_mut();
                        match event.delta {
                            _ if event.touch_phase == TouchPhase::Ended => motion.lifted(now),
                            ScrollDelta::Pixels(delta) => {
                                (motion.swiped(delta.map(|by: Pixels| f32::from(by)), now), None)
                            }
                            ScrollDelta::Lines(_) => (false, None),
                        }
                    };
                    if !taken {
                        return;
                    }
                    // Lifted, with another page coming or gone: it's set down, as a sheet is.
                    let turns = |goal: Option<f32>| goal.is_some_and(|goal| goal != 0.);
                    if event.touch_phase == TouchPhase::Ended
                        && (go.is_some() || turns(state.0.borrow().goal))
                    {
                        window.haptic(Haptic::Drop);
                    }
                    if was != Swipe::Ours && state.0.borrow().swipe == Swipe::Ours {
                        window.take_from_scrolling(cx);
                    }
                    cx.stop_propagation();
                    window.set_moving();
                    to(go, &back, &forward, window, cx);
                    cx.notify(view);
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

fn to(
    go: Option<Go>,
    back: &Option<Handler>,
    forward: &Option<Handler>,
    window: &mut Window,
    cx: &mut App,
) {
    let handler = match go {
        Some(Go::Back) => back,
        Some(Go::Forward) => forward,
        None => return,
    };
    if let Some(handler) = handler {
        handler(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera::point;

    const EVENT: Duration = Duration::from_millis(8);

    fn motion(back: bool, forward: bool) -> (Motion, Instant) {
        let motion = Motion {
            extent: 1000.,
            animate: true,
            back,
            forward,
            ..Motion::default()
        };
        (motion, Instant::now())
    }

    fn swipe(motion: &mut Motion, by: (f32, f32), events: u32, mut at: Instant) -> Instant {
        for _ in 0..events {
            motion.swiped(point(by.0, by.1), at);
            at += EVENT;
        }
        at
    }

    /// Lets go at `at`, and where that went once all is at rest.
    fn let_go(motion: &mut Motion, mut at: Instant) -> Option<Go> {
        let mut went = motion.lifted(at).1;
        for _ in 0..400 {
            at += EVENT;
            went = went.or(motion.step(at));
        }
        assert!(!motion.moving() && motion.offset() == 0., "at rest");
        went
    }

    #[test]
    fn held_a_hair_from_its_place_its_drawn_there() {
        let (mut motion, at) = motion(true, false);
        let at = swipe(&mut motion, (10., 0.), 30, at);
        // Back to a point and a half from home, still held.
        let at = swipe(&mut motion, (-9.95, 0.), 30, at);
        assert!(motion.gone > 0.001 && motion.offset() == 0., "{}", motion.gone);
        // Nor does the page going leave one at the far side.
        swipe(&mut motion, (39.9, 0.), 25, at);
        assert!(motion.gone < 1. && motion.offset() == 1., "{}", motion.gone);
    }

    #[test]
    fn fingers_too_fast_to_follow_are_caught_up_with() {
        let (mut motion, at) = motion(true, false);
        motion.extent = 340.;
        // Across the window in four events, as a flick is at phone width.
        let mut before = 0.;
        let mut at = at;
        let mut furthest = 0f32;
        for _ in 0..4 {
            motion.swiped(point(90., 0.), at);
            at += EVENT;
            furthest = furthest.max(motion.offset() - before);
            before = motion.offset();
        }
        assert!(motion.gone == 1. && motion.offset() < 0.35, "{}", motion.offset());
        // Lifted, it goes, on from where it's drawn, in steps to be seen.
        motion.lifted(at);
        assert_eq!(motion.offset(), before);
        let mut went = None;
        for _ in 0..60 {
            at += EVENT * 2;
            went = went.or(motion.step(at));
            if went.is_none() {
                furthest = furthest.max(motion.offset() - before);
                before = motion.offset();
            }
        }
        assert_eq!(went, Some(Go::Back));
        assert!(furthest < 0.11, "{furthest}");
    }

    #[test]
    fn held_still_the_page_comes_to_the_fingers() {
        let (mut motion, at) = motion(true, false);
        motion.swiped(point(500., 0.), at);
        assert!(motion.offset() < 0.2);
        for frame in 1..12 {
            motion.step(at + EVENT * 2 * frame);
        }
        assert_eq!(motion.offset(), 0.5);
        // With animations off it's there at once.
        motion.animate = false;
        motion.swiped(point(300., 0.), at + EVENT * 30);
        assert_eq!(motion.offset(), 0.8);
    }

    #[test]
    fn the_page_keeps_to_the_fingers_and_goes_from_half_way() {
        for (events, went) in [(30, None), (70, Some(Go::Back))] {
            let (mut motion, at) = motion(true, false);
            let at = swipe(&mut motion, (10., 1.), events, at);
            assert!((motion.offset() - events as f32 / 100.).abs() < 0.001);
            // Held a moment, so it's no flick.
            assert_eq!(let_go(&mut motion, at + EVENT * 30), went);
        }
    }

    #[test]
    fn a_cancelled_swipe_settles_without_dismissing_or_going_forward() {
        use skaera::platform::touch::{Gesture, give};
        let position = point(skaera::px(20.), skaera::px(30.));
        give(Gesture::Cancel { position }, Default::default(), |event| {
            if let skaera::PlatformInput::ScrollWheel(_) = event {
                for each in [10., -10.] {
                    let (mut motion, at) = motion(true, true);
                    let at = swipe(&mut motion, (each, 0.), 70, at);
                    assert_eq!(let_go(&mut motion, at), None);
                }
            }
            Default::default()
        });
    }

    #[test]
    fn a_flick_goes_however_short_and_one_back_again_does_not() {
        let (mut motion, at) = motion(true, false);
        let at = swipe(&mut motion, (15., 0.), 5, at);
        assert_eq!(let_go(&mut motion, at), Some(Go::Back));
        let at = swipe(&mut motion, (15., 0.), 50, at + EVENT * 500);
        let at = swipe(&mut motion, (-15., 0.), 8, at);
        assert_eq!(let_go(&mut motion, at), None);
    }

    #[test]
    fn left_pulls_the_page_a_little_and_goes_forward() {
        let (mut motion, at) = motion(true, true);
        let at = swipe(&mut motion, (-10., 0.), 60, at);
        assert!((-PULL..-PULL * 0.9).contains(&motion.offset()));
        assert_eq!(let_go(&mut motion, at + EVENT * 30), Some(Go::Forward));
        let at = swipe(&mut motion, (-5., 0.), 10, at + EVENT * 500);
        assert_eq!(let_go(&mut motion, at + EVENT * 30), None);
    }

    #[test]
    fn a_page_that_follows_comes_in_with_the_fingers() {
        for (events, went) in [(30, None), (70, Some(Go::Forward))] {
            let (mut motion, at) = motion(true, true);
            motion.follows = true;
            let at = swipe(&mut motion, (-10., 0.), events, at);
            assert!((motion.offset() + events as f32 / 100.).abs() < 0.001);
            assert_eq!(let_go(&mut motion, at + EVENT * 30), went);
            assert_eq!(motion.went, went.is_some());
        }
        // A flick goes however short, and with animations off at once.
        let (mut motion, at) = motion(true, true);
        motion.follows = true;
        let at = swipe(&mut motion, (-15., 0.), 5, at);
        assert_eq!(let_go(&mut motion, at), Some(Go::Forward));
        motion.animate = false;
        let at = swipe(&mut motion, (-15., 0.), 5, at + EVENT * 500);
        assert_eq!(motion.lifted(at), (true, Some(Go::Forward)));
        assert_eq!(motion.offset(), 0.);
    }

    #[test]
    fn whats_inside_hears_only_of_fingers_going_up_or_down() {
        let (mut motion, at) = motion(true, false);
        // Sideways, to where there's a page: held back till it's plain.
        assert!(motion.swiped(point(3., 2.), at));
        assert_eq!(motion.swipe, Swipe::Undecided(point(3., 2.)));
        assert_eq!(motion.offset(), 0.);
        // More down than that by now.
        assert!(!motion.swiped(point(0., 4.), at + EVENT));
        // The other way, where there's none.
        motion.lifted(at + EVENT * 2);
        assert!(!motion.swiped(point(-3., 1.), at + EVENT * 3));
    }

    #[test]
    fn scrolling_and_ways_with_no_page_are_left_alone() {
        for (back, forward, by) in [
            (true, true, (3., 10.)),
            (false, true, (10., 0.)),
            (true, false, (-10., 0.)),
        ] {
            let (mut motion, at) = motion(back, forward);
            swipe(&mut motion, by, 5, at);
            assert_eq!((motion.swipe, motion.offset()), (Swipe::Theirs, 0.));
            // Turning sideways later is still the same scroll.
            assert!(!motion.swiped(point(50., 0.), at + EVENT * 6));
        }
    }

    #[test]
    fn a_page_on_its_way_can_be_caught() {
        let (mut motion, at) = motion(true, false);
        let at = swipe(&mut motion, (15., 0.), 20, at);
        motion.lifted(at);
        assert_eq!(motion.step(at + EVENT), None);
        let caught = motion.offset();
        assert!(motion.touched(at + EVENT * 2));
        assert_eq!(motion.step(at + EVENT * 200), None, "held still, it stays");
        assert_eq!(motion.offset(), caught);
    }

    #[test]
    fn with_animations_off_it_arrives_at_once() {
        let (mut motion, at) = motion(true, false);
        motion.animate = false;
        let at = swipe(&mut motion, (15., 0.), 20, at);
        assert_eq!(motion.lifted(at), (true, Some(Go::Back)));
        assert!(!motion.moving() && motion.offset() == 0.);
    }
}
