//! Pages one after another, turned by a swipe: weeks, months, pictures. They
//! have no first or last, unless the app says so ([`PagerState::ends`]). [`Pager`] shows one page at a time; a view that draws
//! its own rows endlessly takes the same swipes from [`PagerState::listen`].
//!
//! The app keeps what's current and is told to go on or back
//! ([`Pager::on_turn`]). All that's kept here is how far off its place the
//! current page is drawn, which always comes to rest at nothing. So there's
//! no list of pages and no end to them, and only those in sight are made:
//! one at rest, two on the way.
//!
//! How a swipe goes, the same wherever there's one:
//!
//! - It's taken once it's clearly along the pager's way, and is the pager's
//!   until the fingers lift. One across it is left to what's inside (hours
//!   that scroll).
//! - The pages keep to the fingers. Let go, a page goes on the way it was
//!   moving, or back if it had hardly moved: one page a swipe, however long,
//!   and up to five for a hard flick. They resist more the nearer the next
//!   page is, so fingers that go further aren't met by a stop. On a touchpad,
//!   fingers that stay down and keep going take page after page with them.
//!   Rows ([`PagerState::rows`]) scroll as any page does: they stay where they're
//!   left, and fling on.
//! - A page comes to rest on a spring. Let go, it goes on at the speed it had;
//!   gone to by a key or a button it gathers speed from rest, or keeps what it
//!   has from the one before.
//! - A finger on a touchscreen does the same, and one put down on pages still
//!   moving holds them.
//! - Of small pages, several in sight at once (days), a finger takes as many as it goes
//!   past, and a flick goes on by as many more as it's fast.
//! - A mouse wheel's notch along the pager's way is one page, or row.
//! - At the first or the last, the pages give a little under the fingers and
//!   spring back, and nothing sends them further, however hard.
//! - With animations off everything arrives at once.

use crate::motion;
use skaera::prelude::*;
use skaera::{
    Along, AnyElement, App, Axis, Bounds, Canvas, DispatchPhase, Div, EntityId, Haptic, Hitbox, HitboxBehavior,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollDelta, ScrollWheelEvent, SharedString, Spring, Stateful, TouchPhase, Window,
    canvas, div, point, px, relative,
};
use std::cell::RefCell;
use std::ops::RangeInclusive;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How far fingers go before it's plain which way, in points.
const DECIDED: f32 = 6.;
/// How far a mouse goes before it pulls rather than clicks, in points.
const SETS_OFF: f32 = 4.;
/// A pause this long ends a swipe whose end isn't told. Fingers may well rest
/// on the way, so it isn't short.
const PAUSE: Duration = Duration::from_millis(1000);
/// How long a swipe on a touchpad has gone on, in seconds, when the pages
/// begin to resist it less, and when they no longer do: longer than a flick.
const LOOSENS: f32 = 0.2;
const LOOSE: f32 = 0.4;
/// The stretch of a swipe its speed is taken over.
const SPEED_OVER: Duration = Duration::from_millis(100);
/// The slowest speed that turns a page by itself, in points a second.
const TURNS: f32 = 200.;
/// How fast fingers go, in points a second, for a flick to go on by a second
/// page, how much faster for each one more, and the most it goes.
const HARD: f32 = 5000.;
const HARDER: f32 = 2000.;
/// A finger on the screen moves things by as far as it goes, and on a touchpad
/// by several times that: what the first's speed counts for beside the other's.
const ON_SCREEN: f32 = 2.;
const MOST: f32 = 5.;
/// How long a flicked finger's speed carries small pages on, in seconds, and how far
/// short of the next page that may end, in pages, and still not go on to it: an
/// everyday swipe is one day on a phone, which shows two.
const CARRIES: f32 = 0.1;
const SPARE: f32 = 0.3;
/// The most the first or last page is pulled off its place, in pages: short of
/// the half that would turn it. And how much of the fingers' way it goes.
const GIVES: f32 = 0.25;
const GIVES_BY: f32 = 0.5;
/// How fast the spring is that a page comes to rest on ([`Spring::settle`]).
/// It gathers speed from rest, and goes on at the speed a page already has.
const SETTLE: f32 = 16.1;
/// How many times faster it may swing for a page that's nearly there and still
/// fast, which would go well past its place.
const FIRMER: f32 = 2.;
/// How fast flung rows slow: a little sooner than a page of content does.
const FLING: f32 = 4.;
/// The lines a wheel's notch counts as.
const NOTCH: f32 = 3.;
/// Nearer its place than this it's there, in pages, and in points for long
/// ones.
const THERE: f32 = 0.002;
const THERE_POINTS: f32 = 0.4;
/// And slower than this, in pages a second and in points.
const STILL: f32 = 0.03;
const STILL_POINTS: f32 = 6.;

type OnTurn = Rc<dyn Fn(&i32, &mut Window, &mut App)>;

/// Where a swipe has got to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Swipe {
    #[default]
    None,
    /// How far, before it's plain which way.
    Undecided(Point<f32>),
    Ours,
    /// Across the pager's way: for what's inside.
    Theirs,
}

/// What brings pages to where they're heading.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Pull {
    #[default]
    None,
    /// A spring, swinging this fast ([`SETTLE`], or slower to one further off).
    Spring(f32),
    /// Slowing as flung content does, by this rate a second.
    Slowing(f32),
}

impl Pull {
    /// Where something `left` short of its place, moving at `velocity`, is
    /// after `t` seconds, and its velocity then.
    fn after(self, left: f32, velocity: f32, t: f32) -> (f32, f32) {
        match self {
            Pull::None => (left, 0.),
            Pull::Slowing(rate) => {
                let left = left * (-rate * t).exp();
                (left, left * rate)
            }
            Pull::Spring(swings) => {
                let (at, speed) = Spring::settle(swings).after(-left, velocity, t);
                (-at, speed)
            }
        }
    }
}

/// How far off its place the current page is, and where that's heading.
#[derive(Default)]
struct Motion {
    /// In pages: at 0.25 a quarter of the next one shows.
    offset: f32,
    goal: Option<f32>,
    pull: Pull,
    /// In pages a second, as they come to rest: kept by what comes next.
    velocity: f32,
    /// Whether going past half a page makes the next one current: not when
    /// the app has already moved ([`PagerState::slide`]).
    turning: bool,
    last: Option<Instant>,
    swipe: Swipe,
    /// Where this swipe goes on or back from: the page
    /// that was current, or was on its way to be.
    home: f32,
    /// Where the pages were as it began.
    began: f32,
    since: Option<Instant>,
    /// The current page's number, counted from the first shown: so each
    /// page's elements are the same ones as it passes.
    page: i32,
    heard: Option<Instant>,
    /// A finger is on a touchscreen, whose lifting is always told: however
    /// long it's still, the swipe isn't over.
    held: bool,
    /// Where a mouse that pulls them is ([`PagerState::pulled_by_mouse`]).
    mouse: Option<Point<Pixels>>,
    /// The mouse's press set them off or caught them, so it clicks nothing.
    pulled: bool,
    /// How far the fingers went, and the pages with them.
    samples: Vec<(Instant, f32, f32)>,
    /// Wheel movement short of a notch.
    notches: f32,
    /// A page's length, as last drawn.
    extent: f32,
    /// Whether several pages are in sight at once, as last drawn.
    small: bool,
    /// How much of them nothing floats over, as last drawn, and how tall each is without
    /// what's between them: for a month ([`crate::MonthView`]).
    clear: Option<(f32, f32)>,
    rows: bool,
    /// Rows that come to rest on one of them, as a wheel's do.
    snaps: bool,
    /// How many pages there are back from the current one, and on from it,
    /// where there's an end ([`PagerState::ends`]).
    ends: [Option<i32>; 2],
    animate: bool,
    ticking: bool,
    on_turn: Option<OnTurn>,
}

impl Motion {
    /// Makes the page most in sight the current one: how many on that is.
    fn turn(&mut self) -> i32 {
        if !self.turning {
            return 0;
        }
        let by = self.within(self.offset.round());
        self.offset -= by;
        self.home -= by;
        self.began -= by;
        self.page += by as i32;
        self.goal = self.goal.map(|goal| goal - by);
        let [back, on] = &mut self.ends;
        *back = back.map(|back| back + by as i32);
        *on = on.map(|on| on - by as i32);
        by as i32
    }

    /// `at`, or the first or last page if that's nearer than it.
    fn within(&self, at: f32) -> f32 {
        let [back, on] = self.ends;
        let at = on.map_or(at, |on| at.min(on as f32));
        back.map_or(at, |back| at.max(-back as f32))
    }

    /// How a page comes to rest at `goal`, on a spring no slower than `swings`:
    /// firm enough that one that's fast and nearly there doesn't go well past.
    fn spring(&self, goal: f32, swings: f32) -> Pull {
        let left = goal - self.offset;
        if left * self.velocity <= 0. {
            return Pull::Spring(swings);
        }
        Pull::Spring((self.velocity / left).min(SETTLE * FIRMER).max(swings))
    }

    /// Heads for the first or last page if it was going past that.
    fn stop_at_ends(&mut self) {
        let Some(goal) = self.goal else {
            return;
        };
        let end = self.within(goal);
        if end != goal {
            (self.goal, self.pull) = (Some(end), self.spring(end, SETTLE));
        }
    }

    /// Sets off for `goal`, at the speed it has.
    fn head_for(&mut self, goal: f32, pull: Pull, now: Instant) {
        if self.animate {
            (self.goal, self.pull, self.last) = (Some(goal), pull, Some(now));
        } else {
            (self.offset, self.goal, self.velocity) = (goal, None, 0.);
        }
    }

    /// A swipe begins, over pages that may be on their way to `goal`.
    fn begin(&mut self, goal: Option<f32>, now: Instant) {
        self.since = Some(now);
        self.home = goal.unwrap_or(self.offset).round();
        self.began = self.offset;
        self.velocity = 0.;
        self.samples.clear();
    }

    /// Where fingers moving by `pages` take them: along with the fingers at
    /// first, and less and less towards the one page a swipe goes, unless it's
    /// `loose`. Back from there they keep to the fingers.
    fn followed(&self, pages: f32, loose: f32) -> f32 {
        let gone = self.offset - self.home;
        let to = if self.rows || self.small && self.held || gone * pages < 0. {
            self.offset + pages
        } else {
            let resisted = self.home + (gone.clamp(-0.999, 0.999).atanh() + pages).tanh();
            resisted + (self.offset + pages - resisted) * loose
        };
        // Past the first or last, and going further.
        let end = self.within(to);
        if (to - end) * pages <= 0. {
            return to;
        }
        let way = pages.signum();
        let past = ((self.offset - end) * way).max(0.);
        let further = (to - end) * way - past;
        let pulled = (past / GIVES).min(0.999).atanh() + further * GIVES_BY / GIVES;
        end + way * (GIVES * pulled.tanh()).max(past)
    }

    /// How little the pages resist by now, from 0 to 1.
    fn loose(&self, now: Instant) -> f32 {
        let since = self.since.filter(|_| !self.held);
        let long = since.map_or(0., |since| now.saturating_duration_since(since).as_secs_f32());
        ((long - LOOSENS) / (LOOSE - LOOSENS)).clamp(0., 1.)
    }

    /// Whether a swipe's fingers have been still so long that it's over.
    fn paused(&self, now: Instant) -> bool {
        let still = |heard| now.saturating_duration_since(heard) > PAUSE;
        !self.held && self.heard.is_none_or(still)
    }

    /// A finger went down on a touchscreen: whether it caught pages still
    /// moving, which then stay with it.
    fn touched(&mut self, now: Instant) -> bool {
        let goal = self.goal.take();
        let caught = goal.is_some();
        self.swipe = if caught { Swipe::Ours } else { Swipe::None };
        self.held = true;
        self.heard = Some(now);
        self.turning = true;
        self.begin(goal, now);
        caught
    }

    /// Fingers moving by `delta`: whether it's taken, and the pages turned.
    fn swiped(&mut self, delta: Point<f32>, axis: Axis, now: Instant) -> (bool, i32) {
        if self.paused(now) {
            self.swipe = Swipe::None;
        }
        self.heard = Some(now);
        let along = |delta: Point<f32>| match axis {
            Axis::Horizontal => (delta.x, delta.y),
            Axis::Vertical => (delta.y, delta.x),
        };
        let so_far = match self.swipe {
            Swipe::Theirs => return (false, 0),
            Swipe::Ours => along(delta).0,
            Swipe::None | Swipe::Undecided(_) => {
                let mut total = delta;
                if let Swipe::Undecided(before) = self.swipe {
                    total.x += before.x;
                    total.y += before.y;
                }
                let (ours, theirs) = along(total);
                // A finger on the screen has gone far enough before it's heard of
                // (`skaera::platform::touch`), and that way: any longer to be sure, and the
                // pages stayed behind and then jumped to it.
                let decided = if self.held { 0. } else { DECIDED };
                if ours.abs().max(theirs.abs()) <= decided {
                    self.swipe = Swipe::Undecided(total);
                    return (ours.abs() > theirs.abs(), 0);
                }
                if ours.abs() <= theirs.abs() {
                    self.swipe = Swipe::Theirs;
                    return (false, 0);
                }
                self.swipe = Swipe::Ours;
                self.begin(self.goal, now);
                ours
            }
        };
        // Content goes with the fingers, so the next page comes from
        // moving back.
        let pages = -so_far / self.extent.max(1.);
        let from = self.offset;
        self.goal = None;
        self.turning = true;
        // Back while they run on to one further off: from where they've got to.
        if (self.offset - self.home) * pages.signum() > 1.01 {
            self.home = self.offset.round();
        }
        let loose = self.loose(now);
        self.offset = self.followed(pages, loose);
        self.samples.push((now, pages, self.offset - from));
        // Taken past a page, it goes on from that one.
        let gone = self.offset - self.home;
        if loose > 0. && gone.abs() >= 1. && gone * pages > 0. {
            self.home += gone.trunc();
            self.began = self.home;
        }
        (true, self.turn())
    }

    /// The fingers lifted: whether the swipe was the pager's, and the pages
    /// turned.
    fn lifted(&mut self, now: Instant) -> (bool, i32) {
        let ours = std::mem::take(&mut self.swipe) == Swipe::Ours;
        let on_screen = std::mem::take(&mut self.held);
        self.heard = None;
        if !ours {
            return (false, 0);
        }
        if skaera::platform::touch::pan_cancelled() {
            self.samples.clear();
            self.velocity = 0.;
            // Return a page turn to its origin. A freely scrolled list stays
            // where it was interrupted, settling only to its nearest stop.
            let goal = match (self.rows, self.snaps) {
                (false, _) => self.began.round(),
                (true, true) => self.offset.round(),
                (true, false) => self.offset,
            };
            let end = self.within(goal);
            self.head_for(end, self.spring(end, SETTLE), now);
            return (true, self.turn());
        }
        let recent = |at: Instant| now.saturating_duration_since(at) <= SPEED_OVER;
        let recent = self.samples.iter().filter(|(at, ..)| recent(*at));
        let took = recent.clone().next().map_or(0., |(first, ..)| {
            now.saturating_duration_since(*first).as_secs_f32()
        });
        let moved = recent.fold((0., 0.), |sum, (_, fingers, pages)| {
            (sum.0 + fingers, sum.1 + pages)
        });
        let speed = moved.0 / took.max(0.016);
        // They resist the fingers, so go slower than those do by the end.
        self.velocity = moved.1 / took.max(0.016);
        self.samples.clear();
        let fast = speed.abs() * self.extent > TURNS;
        let (goal, pull) = match self.rows {
            true if self.snaps => {
                let on = if fast { speed / FLING } else { 0. };
                let goal = self.within((self.offset + on).round());
                // A short way slows too soon to be seen to land.
                match (goal - self.offset).abs() > 1.5 {
                    true => (goal, Pull::Slowing(FLING)),
                    false => (goal, Pull::Spring(SETTLE)),
                }
            }
            true if fast => (self.offset + speed / FLING, Pull::Slowing(FLING)),
            true => (self.offset, Pull::Slowing(FLING)),
            false if fast && self.small && on_screen => {
                let way = speed.signum();
                let on = speed * CARRIES;
                let to = (self.offset + on.clamp(-MOST, MOST) - SPARE * way).round();
                // One at least, the way it was flicked.
                let least = self.began.round() + way;
                let short = (self.offset - self.began) * way > 0. && (least - to) * way > 0.;
                let goal = self.within(if short { least } else { to });
                let by = (goal - self.offset).abs();
                (goal, Pull::Spring(SETTLE / by.max(1.).sqrt()))
            }
            // Flicked the way it went, or back to where it was.
            false if fast => {
                let on = (self.offset - self.began) * speed > 0.;
                let counts = if on_screen { ON_SCREEN } else { 1. };
                let harder = (speed.abs() * self.extent * counts - HARD) / HARDER;
                let by = if on { (harder.floor() + 2.).clamp(1., MOST) } else { 0. };
                let goal = self.within(self.home + by * speed.signum());
                let by = (goal - self.home).abs();
                // Longer on the way to one further off, to be followed by eye.
                (goal, Pull::Spring(SETTLE / by.max(1.).sqrt()))
            }
            _ => (self.offset.round(), Pull::Spring(SETTLE)),
        };
        // Pulled past the first or last, it goes no further.
        if self.within(self.offset) != self.offset {
            self.velocity = 0.;
        }
        let end = self.within(goal);
        let pull = match pull {
            Pull::Spring(swings) => self.spring(end, swings),
            _ if end != goal => self.spring(end, SETTLE),
            pull => pull,
        };
        let goal = end;
        self.head_for(goal, pull, now);
        (true, self.turn())
    }

    /// A wheel's movement along the pager's way, in lines.
    fn wheeled(&mut self, lines: f32, now: Instant) -> i32 {
        self.notches -= lines / NOTCH;
        let whole = self.notches.trunc();
        self.notches -= whole;
        if whole == 0. {
            return 0;
        }
        self.turning = true;
        let goal = self.within((self.goal.unwrap_or(self.offset) + whole).round());
        self.head_for(goal, Pull::Spring(SETTLE), now);
        self.turn()
    }

    /// On to `now`: the pages turned.
    fn step(&mut self, now: Instant) -> i32 {
        if self.swipe == Swipe::Ours && self.paused(now) {
            return self.lifted(now).1;
        }
        let Some(goal) = self.goal else {
            return 0;
        };
        // A frame that comes late goes no further than a slow one would.
        let since = self.last.map(|last| now.saturating_duration_since(last).as_secs_f32());
        let since = since.unwrap_or(0.).min(0.05);
        let (left, velocity) = self.pull.after(goal - self.offset, self.velocity, since);
        self.last = Some(now);
        let extent = self.extent.max(1.);
        // A spring may be going past its place, and isn't there yet.
        let slow = velocity.abs() < STILL.max(STILL_POINTS / extent);
        let slow = slow || matches!(self.pull, Pull::Slowing(_));
        if slow && left.abs() < THERE.min(THERE_POINTS / extent) {
            (self.offset, self.goal, self.velocity) = (goal, None, 0.);
        } else {
            (self.offset, self.velocity) = (goal - left, velocity);
        }
        self.turn()
    }

    fn moving(&self) -> bool {
        self.goal.is_some() || self.swipe == Swipe::Ours
    }
}

/// Where a pager's pages are: kept by the app from frame to frame, one for
/// each pager.
#[derive(Clone, Default)]
pub struct PagerState(Rc<RefCell<Motion>>);

impl PagerState {
    /// For rows one page of which shows several, such as a month's weeks: a
    /// swipe scrolls them, and they stay wherever it leaves them.
    pub fn rows() -> Self {
        let state = PagerState::default();
        state.0.borrow_mut().rows = true;
        state
    }

    /// For the rows of a wheel, one of which is chosen: they're flung as [`rows`](Self::rows)
    /// are, and come to rest with one in the middle.
    pub(crate) fn wheel() -> Self {
        let state = PagerState::rows();
        state.0.borrow_mut().snaps = true;
        state
    }

    /// How many pages there are `back` from the current one, and `on` from it:
    /// `Some(0)` for `on` at the last. A swipe stops at the end, and pulls it only a
    /// little past. `None` is for no end, or one the app doesn't know of yet.
    /// Say so each time the pages are drawn.
    pub fn ends(&self, back: Option<usize>, on: Option<usize>) {
        let count = |pages: usize| i32::try_from(pages).unwrap_or(i32::MAX / 2);
        let mut motion = self.0.borrow_mut();
        motion.ends = [back.map(count), on.map(count)];
        motion.stop_at_ends();
    }

    /// Slides from where things were to a page the app has just gone to, `by`
    /// on or back: for its own buttons and keys, so they move as a swipe
    /// does. A page further off than the next slides in as if it were next.
    pub fn slide(&self, by: i32) {
        let (rows, offset) = {
            let motion = self.0.borrow();
            (motion.rows, motion.offset)
        };
        let from = offset - by as f32;
        self.slide_from(if rows { from } else { from.clamp(-1., 1.) }, by);
    }

    /// [`slide`](Self::slide) through every page on the way, for small ones:
    /// days, of which several are in sight.
    pub fn slide_through(&self, by: i32) {
        self.slide_from(self.offset() - by as f32, by);
    }

    fn slide_from(&self, offset: f32, by: i32) {
        let mut motion = self.0.borrow_mut();
        motion.offset = offset;
        motion.turning = false;
        motion.page += by.signum();
        motion.head_for(0., Pull::Spring(SETTLE), motion::now());
    }

    /// Puts the current page in its place at once.
    pub fn rest(&self) {
        let mut motion = self.0.borrow_mut();
        (motion.offset, motion.goal, motion.swipe) = (0., None, Swipe::None);
        motion.velocity = 0.;
    }

    pub(crate) fn set_clear(&self, clear: f32, each: f32) {
        self.0.borrow_mut().clear = Some((clear, each));
    }

    pub(crate) fn clear(&self) -> Option<(f32, f32)> {
        self.0.borrow().clear
    }

    /// A page's length as last drawn, in points: nought before it has been.
    pub(crate) fn extent(&self) -> f32 {
        self.0.borrow().extent
    }

    /// How far on from the current page's place the view is, in pages.
    pub fn offset(&self) -> f32 {
        self.0.borrow().offset
    }

    /// Whether the pages are on their way somewhere.
    pub fn is_moving(&self) -> bool {
        self.0.borrow().moving()
    }

    /// The pages in sight where `count` fit, by how far each is from the
    /// current one: the ones to make.
    pub fn in_sight(&self, count: usize) -> RangeInclusive<i32> {
        // The current one is what a [`Pager`] is as tall as, in sight or not.
        let sight = self.passing(count);
        (*sight.start()).min(0)..=(*sight.end()).max(0)
    }

    /// [`in_sight`](Self::in_sight) without the current one, once it's out.
    pub(crate) fn passing(&self, count: usize) -> RangeInclusive<i32> {
        let offset = self.offset();
        offset.floor() as i32..=(offset + count as f32).ceil() as i32 - 1
    }

    /// Goes on by a frame, and again until it's at rest.
    fn tick(&self, view: EntityId, window: &Window) {
        {
            let mut motion = self.0.borrow_mut();
            if motion.ticking || !motion.moving() {
                return;
            }
            motion.ticking = true;
        }
        let state = self.clone();
        window.on_next_frame(move |window, cx| {
            let (before, turned) = {
                let mut motion = state.0.borrow_mut();
                motion.ticking = false;
                (motion.offset, motion.step(motion::now()))
            };
            window.set_moving();
            state.turned(turned, window, cx);
            if turned != 0 || state.offset() != before {
                cx.notify(view);
            }
            state.tick(view, window);
        });
    }

    fn turned(&self, by: i32, window: &mut Window, cx: &mut App) {
        let on_turn = self.0.borrow().on_turn.clone();
        if let Some(on_turn) = on_turn.filter(|_| by != 0) {
            // Rows that flow by stop nowhere, so there's nothing to feel, as in any scrolling.
            let flows = {
                let motion = self.0.borrow();
                motion.rows && !motion.snaps
            };
            if !flows {
                window.haptic(Haptic::Tick);
            }
            on_turn(&by, window, cx);
        }
    }

    /// Takes the swipes over its parent, each page (or row) being `extent`
    /// long there, or the one now at the start being, where they differ: put it first in the parent, so it hears them
    /// before what's inside does.
    pub fn listen(
        &self,
        axis: Axis,
        extent: impl Fn(Bounds<Pixels>) -> f32 + 'static,
        on_turn: impl Fn(&i32, &mut Window, &mut App) + 'static,
    ) -> Canvas<Hitbox> {
        self.0.borrow_mut().on_turn = Some(Rc::new(on_turn));
        let state = self.clone();
        let measured = self.clone();
        canvas(
            move |bounds, window, cx| {
                // Asked first: rows of different heights look at where it's got to.
                let extent = extent(bounds);
                let mut motion = measured.0.borrow_mut();
                let whole = f32::from(bounds.size.along(axis));
                (motion.extent, motion.small) = (extent, extent * 1.5 < whole);
                motion.animate = motion::animate(cx);
                window.insert_hitbox(bounds, HitboxBehavior::Normal)
            },
            move |_, hitbox, window, _| {
                let view = window.current_view();
                // The last tick may already have booked the next one.
                if state.is_moving() {
                    window.mark_animating();
                }
                state.tick(view, window);
                window.press_after_rest(hitbox.id);
                window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || !hitbox.should_handle_scroll(window) {
                        return;
                    }
                    let now = motion::now();
                    if event.touch_phase == TouchPhase::Started {
                        if state.0.borrow_mut().touched(now) {
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                        return;
                    }
                    // Along tabs, it slides their highlight.
                    if event.touch_phase == TouchPhase::Moved
                        && window.handles_slide(event.position)
                    {
                        return;
                    }
                    let was = state.0.borrow().swipe;
                    let (taken, turned) = {
                        let mut motion = state.0.borrow_mut();
                        match event.delta {
                            _ if event.touch_phase == TouchPhase::Ended => motion.lifted(now),
                            ScrollDelta::Pixels(delta) => {
                                motion.swiped(delta.map(f32::from), axis, now)
                            }
                            ScrollDelta::Lines(delta) => {
                                let lines = match axis {
                                    Axis::Vertical => delta.y,
                                    Axis::Horizontal if event.modifiers.shift => delta.x + delta.y,
                                    Axis::Horizontal => delta.x,
                                };
                                (lines != 0., motion.wheeled(lines, now))
                            }
                        }
                    };
                    if !taken {
                        return;
                    }
                    if was != Swipe::Ours && state.0.borrow().swipe == Swipe::Ours {
                        window.take_from_scrolling(cx);
                    }
                    cx.stop_propagation();
                    window.set_moving();
                    state.turned(turned, window, cx);
                    cx.notify(view);
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// Has a mouse pull them too, over its parent, as a finger does: for a wheel, that looks
    /// like something to take hold of. Beside [`listen`](Self::listen), under what it's over.
    pub(crate) fn pulled_by_mouse(&self, axis: Axis) -> Canvas<Hitbox> {
        let state = self.clone();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                let view = window.current_view();
                let pressed = state.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _| {
                    if phase != DispatchPhase::Capture || !hitbox.is_hovered(window) {
                        return;
                    }
                    let mut motion = pressed.0.borrow_mut();
                    motion.pulled = false;
                    // A finger's scrolling moves them already.
                    if event.button == MouseButton::Left && !window.pointer_is_finger() {
                        motion.mouse = Some(event.position);
                        motion.pulled = motion.moving() && motion.touched(motion::now());
                    }
                });
                let moved = state.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || event.pressed_button != Some(MouseButton::Left) {
                        return;
                    }
                    let turned = {
                        let mut motion = moved.0.borrow_mut();
                        let Some(was) = motion.mouse else { return };
                        let by = event.position - was;
                        if !motion.pulled {
                            if f32::from(by.along(axis)).abs() <= SETS_OFF {
                                return;
                            }
                            motion.touched(motion::now());
                            motion.pulled = true;
                        }
                        motion.mouse = Some(event.position);
                        // Along it alone, whatever way the hand goes.
                        let along = f32::from(by.along(axis));
                        let by = match axis {
                            Axis::Horizontal => point(along, 0.),
                            Axis::Vertical => point(0., along),
                        };
                        motion.swiped(by, axis, motion::now()).1
                    };
                    window.set_moving();
                    moved.turned(turned, window, cx);
                    cx.notify(view);
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || event.button != MouseButton::Left {
                        return;
                    }
                    let turned = {
                        let mut motion = state.0.borrow_mut();
                        if motion.mouse.take().is_none() || !motion.pulled {
                            return;
                        }
                        motion.lifted(motion::now()).1
                    };
                    state.turned(turned, window, cx);
                    cx.notify(view);
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// Whether the press that's just over pulled them, rather than clicking what's on them.
    pub(crate) fn was_pulled(&self) -> bool {
        self.0.borrow().pulled
    }
}

/// One page at a time of a run, turned sideways by a swipe. The run has no
/// ends unless [`PagerState::ends`] says so.
///
/// Make the pages in sight ([`PagerState::in_sight`]) and give each with how
/// far it is from the current one. The current one is laid out as itself,
/// so the pager is as tall as it is, or as its parent makes it. Give only
/// that one the keyboard (its focus handle and ring): the others are passing,
/// and screen readers don't hear them.
///
/// It takes no focus and has no buttons: give the page's own previous and
/// next buttons, and keys, which move with [`PagerState::slide`].
#[derive(IntoElement)]
pub struct Pager {
    id: SharedString,
    state: PagerState,
    pages: Vec<(i32, AnyElement)>,
    on_turn: Option<OnTurn>,
}

impl Pager {
    /// A pager called `id`, its pages where `state` has them.
    pub fn new(id: impl Into<SharedString>, state: &PagerState) -> Self {
        Pager {
            id: id.into(),
            state: state.clone(),
            pages: Vec::new(),
            on_turn: None,
        }
    }

    /// The page `at` from the current one (0).
    pub fn page(mut self, at: i32, page: impl IntoElement) -> Self {
        self.pages.push((at, page.into_any_element()));
        self
    }

    /// What a swipe to another page does: go on by that many (back, below
    /// nought), and nothing else; it's already in sight.
    pub fn on_turn(mut self, handler: impl Fn(&i32, &mut Window, &mut App) + 'static) -> Self {
        self.on_turn = Some(Rc::new(handler));
        self
    }

    /// The pager drawn.
    pub fn build(self, window: &Window) -> Stateful<Div> {
        let (offset, extent, page) = {
            let motion = self.state.0.borrow();
            (motion.offset, motion.extent, motion.page)
        };
        let number = move |at: i32| (page + at).rem_euclid(3) as usize;
        let scale = window.scale_factor();
        let on_turn = self.on_turn;
        let swipes = self.state.listen(
            Axis::Horizontal,
            |bounds| bounds.size.width.into(),
            move |by, window, cx| {
                if let Some(on_turn) = &on_turn {
                    on_turn(by, window, cx);
                }
            },
        );
        let selector = self.id.clone();
        div()
            .id(self.id)
            .debug_selector(move || selector.to_string())
            .relative()
            .size_full()
            .min_h_0()
            .overflow_hidden()
            .child(swipes)
            .children(self.pages.into_iter().map(|(at, page)| {
                // On whole pixels, so words and lines move together.
                let left = ((at as f32 - offset) * extent * scale).round() / scale;
                div()
                    .id(("page", number(at)))
                    .map(|place| match at {
                        0 => place.relative().size_full().left(px(left)),
                        _ => place
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .w(relative(1.))
                            .left(px(left))
                            .aria_hidden(true),
                    })
                    .child(page)
            }))
    }
}

impl RenderOnce for Pager {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        self.build(window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Style;
    use skaera::{Context, Render, TestAppContext, point, size};

    const WIDTH: f32 = 400.;

    fn motion(rows: bool) -> (Motion, Instant) {
        let motion = Motion {
            extent: WIDTH,
            rows,
            animate: true,
            ..Motion::default()
        };
        (motion, Instant::now())
    }

    /// Swipes `each` points an event, `events` times 8 ms apart: when it
    /// ended, and the pages turned.
    fn swipe(motion: &mut Motion, each: Point<f32>, events: u32, at: Instant) -> (Instant, i32) {
        let mut turned = 0;
        for event in 0..events {
            let now = at + Duration::from_millis(8) * event;
            turned += motion.swiped(each, Axis::Horizontal, now).1;
        }
        (at + Duration::from_millis(8) * events, turned)
    }

    fn settle(motion: &mut Motion, mut now: Instant) -> i32 {
        let mut turned = 0;
        for _ in 0..600 {
            now += Duration::from_millis(8);
            turned += motion.step(now);
        }
        assert!(!motion.moving(), "it comes to rest");
        // Rows stay wherever they were left.
        assert!(motion.rows || motion.offset == 0., "in its place: {}", motion.offset);
        turned
    }

    /// How far it goes in each of `frames` of 8 ms, in pages.
    fn steps(motion: &mut Motion, mut now: Instant, frames: u32) -> Vec<f32> {
        let mut step = || {
            let from = motion.offset;
            now += Duration::from_millis(8);
            let turned = motion.step(now);
            motion.offset + turned as f32 - from
        };
        (0..frames).map(|_| step()).collect()
    }

    /// They stayed behind for the first six points, and then jumped.
    #[test]
    fn pages_go_with_a_finger_from_the_first() {
        for rows in [false, true] {
            let (mut motion, now) = motion(rows);
            motion.touched(now);
            assert_eq!(motion.swiped(point(-1., 0.), Axis::Horizontal, now), (true, 0));
            assert!((motion.offset - 1. / WIDTH).abs() < 0.0001, "{}", motion.offset);
            motion.touched(now);
            assert_eq!(motion.swiped(point(0.5, 1.), Axis::Horizontal, now), (false, 0));
        }
        let (mut motion, now) = motion(false);
        motion.swiped(point(-1., 0.), Axis::Horizontal, now);
        assert_eq!(motion.offset, 0., "a touchpad's may yet go the other way");
    }

    #[test]
    fn an_interrupted_page_turn_returns_even_past_halfway() {
        use skaera::platform::touch::{Gesture, give};
        let position = point(px(20.), px(30.));
        give(Gesture::Cancel { position }, Default::default(), |event| {
            if let skaera::PlatformInput::ScrollWheel(_) = event {
                for each in [-70., 70.] {
                    let (mut motion, now) = motion(false);
                    motion.touched(now);
                    let (end, turned) = swipe(&mut motion, point(each, 0.), 5, now);
                    assert_ne!(turned, 0);
                    let (taken, released) = motion.lifted(end);
                    assert!(taken && !motion.held);
                    assert_eq!(turned + released + settle(&mut motion, end), 0);
                }
            }
            Default::default()
        });
    }

    #[test]
    fn a_key_gathers_speed_and_another_keeps_it() {
        let state = PagerState::default();
        (state.0.borrow_mut().animate, state.0.borrow_mut().extent) = (true, WIDTH);
        state.slide(1);
        let last = state.0.borrow().last.unwrap();
        let first = steps(&mut state.0.borrow_mut(), last, 8);
        assert!(first[0] < 0.01, "from rest: {first:?}");
        assert!(first.is_sorted(), "faster and faster: {first:?}");
        // The next is pressed as this one's at its fastest.
        state.slide(1);
        let last = state.0.borrow().last.unwrap();
        let next = steps(&mut state.0.borrow_mut(), last, 1);
        assert!((next[0] / first[7] - 1.).abs() < 0.25, "{} then {}", first[7], next[0]);
    }

    #[test]
    fn let_go_a_page_goes_on_at_the_speed_it_had() {
        for each in [-8., -20., -40., 14.] {
            let (mut motion, start) = motion(false);
            let (end, _) = swipe(&mut motion, point(each, 0.), 4, start);
            // The last of them, as far as it went on the screen.
            let had = motion.samples.last().unwrap().2;
            motion.lifted(end);
            let goes = steps(&mut motion, end, 1)[0];
            assert!((goes / had - 1.).abs() < 0.45, "{each}: {had} then {goes}");
        }
    }

    #[test]
    fn it_hardly_goes_past_its_place() {
        for each in (-60..=60).step_by(4).filter(|each| *each != 0) {
            for events in 1..20 {
                let (mut motion, start) = motion(false);
                let (end, _) = swipe(&mut motion, point(each as f32, 0.), events, start);
                motion.lifted(end);
                let Some(from) = motion.goal.map(|goal| goal - motion.offset) else {
                    continue;
                };
                let gone: f32 = steps(&mut motion, end, 200).iter().sum();
                assert!((gone - from).abs() < 0.01, "it comes to its place");
                let (mut motion, start) = self::motion(false);
                let (end, _) = swipe(&mut motion, point(each as f32, 0.), events, start);
                motion.lifted(end);
                let (mut gone, mut past) = (0., 0f32);
                for step in steps(&mut motion, end, 200) {
                    gone += step;
                    past = past.max((gone - from) * from.signum());
                }
                assert!(past < 0.015, "{each} by {events}: {past} past");
            }
        }
    }

    /// However far and fast, and without a stop on the way: each bit further
    /// moves them still, only less.
    #[test]
    fn a_long_swipe_goes_one_page_and_resists_going_further() {
        for each in [-20., -30., -120., 30., 120.] {
            let (mut motion, now) = motion(false);
            let mut turned = 0;
            let mut last = 0.;
            for event in 0..12 {
                let now = now + Duration::from_millis(8) * event;
                turned += motion.swiped(point(each, 0.), Axis::Horizontal, now).1;
                let gone = (motion.offset + turned as f32).abs();
                assert!(gone >= last && gone <= 1., "{gone} after {last}");
                last = gone;
            }
            // Held a moment, so that it's no flick.
            let end = now + Duration::from_millis(250);
            turned += motion.lifted(end).1;
            let way = if each < 0. { 1 } else { -1 };
            assert_eq!(turned + settle(&mut motion, end), way, "{each}");
        }
    }

    #[test]
    fn a_touchpad_takes_page_after_page_while_the_fingers_stay() {
        // As far as they go, less a little at first, and then as they lift.
        let taken = |on_screen: bool, still: u64| {
            let (mut motion, start) = motion(false);
            if on_screen {
                motion.touched(start);
            }
            let (end, turned) = swipe(&mut motion, point(-10., 0.), 200, start);
            let gone = turned as f32 + motion.offset;
            let end = end + Duration::from_millis(still);
            let turned = turned + motion.lifted(end).1;
            (gone, turned + settle(&mut motion, end))
        };
        let (gone, rests) = taken(false, 200);
        assert!((4.5..=5.).contains(&gone), "{gone} of 5 pages");
        assert_eq!(rests, 5);
        let (gone, rests) = taken(false, 0);
        assert_eq!(rests, gone.ceil() as i32, "still moving, on to the next");
        assert_eq!(taken(true, 200).1, 1, "a finger on the screen goes one");
        // Back again after several, and flicked: the way it went last.
        let (mut motion, start) = motion(false);
        let (end, turned) = swipe(&mut motion, point(-10., 0.), 150, start);
        let (end, back) = swipe(&mut motion, point(10., 0.), 30, end);
        let gone = (turned + back) as f32 + motion.offset;
        let turned = turned + back + motion.lifted(end).1;
        assert_eq!(turned + settle(&mut motion, end), gone.floor() as i32);
    }

    #[test]
    fn a_finger_takes_as_many_small_pages_as_it_goes_past() {
        let taken = |each: f32, events: u32, still: u64| {
            let (mut motion, start) = motion(false);
            (motion.extent, motion.small) = (170., true);
            motion.touched(start);
            let (end, turned) = swipe(&mut motion, point(each, 0.), events, start);
            let end = end + Duration::from_millis(still);
            let turned = turned + motion.lifted(end).1;
            turned + settle(&mut motion, end)
        };
        // Across most of a phone and held there: the days it went past.
        assert_eq!(taken(-6., 57, 200), 2);
        assert_eq!(taken(6., 57, 200), -2);
        // An everyday swipe is one, long or short, a brisk one two, and a hard one more.
        assert_eq!(taken(-8., 25, 0), 1);
        for (each, pages) in [(-3., 1), (-6., 1), (-12., 1), (-18., 2), (-30., 3), (18., -2)] {
            assert_eq!(taken(each, 8, 0), pages, "{each}");
        }
        // Not half way, and not flicked: back.
        assert_eq!(taken(-6., 10, 200), 0);
    }

    #[test]
    fn a_flick_soon_after_another_is_one_more() {
        for soon in [16, 60, 150] {
            let (mut motion, start) = motion(false);
            let (end, mut turned) = swipe(&mut motion, point(-20., 0.), 5, start);
            turned += motion.lifted(end).1;
            let mut now = end;
            while now < end + Duration::from_millis(soon) {
                now += Duration::from_millis(8);
                turned += motion.step(now);
            }
            let (end, more) = swipe(&mut motion, point(-20., 0.), 5, now);
            turned += more + motion.lifted(end).1;
            assert_eq!(turned + settle(&mut motion, end), 2, "{soon} ms after");
        }
    }

    #[test]
    fn a_flick_turns_one_page_a_hard_one_up_to_five_and_a_nudge_none() {
        let flicks = [(-8., 1), (8., -1), (-36., 1), (-42., 2), (58., -3), (-74., 4)];
        for (each, pages) in flicks.into_iter().chain([(-90., 5), (-400., 5), (400., -5)]) {
            let (mut motion, start) = motion(false);
            let (end, turned) = swipe(&mut motion, point(each, 0.), 8, start);
            let turned = turned + motion.lifted(end).1;
            assert_eq!(turned + settle(&mut motion, end), pages, "{each}");
        }
        // On a touchscreen half the speed does it.
        for (each, pages) in [(-18., 1), (-21., 2), (-45., 5)] {
            let (mut motion, start) = motion(false);
            motion.touched(start);
            let (end, turned) = swipe(&mut motion, point(each, 0.), 8, start);
            let turned = turned + motion.lifted(end).1;
            assert_eq!(turned + settle(&mut motion, end), pages, "{each} by finger");
        }
        // Slow, and not half way: back where it was.
        let (mut motion, start) = motion(false);
        let (end, turned) = swipe(&mut motion, point(-10., 0.), 8, start);
        let still = end + Duration::from_millis(200);
        assert_eq!(turned + motion.lifted(still).1 + settle(&mut motion, still), 0);
    }

    /// A wheel goes as far as it's flung, and always lands on a row.
    #[test]
    fn a_wheel_lands_on_a_row() {
        let landed = |each: f32, events: u32, still: u64| {
            let (mut motion, start) = motion(true);
            (motion.extent, motion.small, motion.snaps) = (36., true, true);
            motion.touched(start);
            let (end, turned) = swipe(&mut motion, point(each, 0.), events, start);
            let end = end + Duration::from_millis(still);
            let turned = turned + motion.lifted(end).1 + settle(&mut motion, end);
            assert_eq!(motion.offset, 0., "{each}: between two");
            turned
        };
        // Put where it's let go, or on the nearest.
        assert_eq!(landed(-6., 12, 200), 2);
        assert_eq!(landed(-5., 12, 200), 2);
        assert_eq!(landed(4., 12, 200), -1);
        // And flung, the harder the further.
        let (soft, hard) = (landed(-6., 8, 0), landed(-18., 8, 0));
        assert!(soft > 3 && hard > soft * 2, "{soft} then {hard}");
    }

    /// However hard it's flicked, or however many notches a wheel turns.
    #[test]
    fn nothing_goes_past_the_first_or_last() {
        for (left, each) in [(0, -400.), (0, -8.), (1, -400.), (2, -90.), (3, -400.), (9, -400.)] {
            for (way, on_screen) in [(1, false), (1, true), (-1, false)] {
                let (mut motion, start) = motion(false);
                motion.ends = [Some(left), Some(left)];
                if on_screen {
                    motion.touched(start);
                }
                let each = point(each * way as f32, 0.);
                let (end, turned) = swipe(&mut motion, each, 8, start);
                let mut turned = turned + motion.lifted(end).1;
                let (mut now, mut furthest) = (end, 0f32);
                for _ in 0..600 {
                    now += Duration::from_millis(8);
                    turned += motion.step(now);
                    furthest = furthest.max((turned as f32 + motion.offset) * way as f32);
                }
                assert_eq!(motion.offset, 0.);
                let most = left.min(if each.x.abs() < 9. { 1 } else { 5 });
                assert_eq!(turned * way, most, "{left} left, by {}", each.x);
                assert!(furthest < left as f32 + 0.3, "{furthest} of {left}");
                assert_eq!(motion.ends, [Some(left + turned), Some(left - turned)]);
            }
        }
        let (mut motion, now) = motion(false);
        motion.ends = [None, Some(2)];
        assert_eq!(motion.wheeled(-NOTCH * 6., now) + settle(&mut motion, now), 2);
        assert_eq!(motion.wheeled(NOTCH * 6., now) + settle(&mut motion, now), -6);
        // Rows flung stop there too.
        let (mut motion, start) = self::motion(true);
        motion.ends = [None, Some(2)];
        let (end, turned) = swipe(&mut motion, point(-300., 0.), 4, start);
        assert_eq!(turned + motion.lifted(end).1 + settle(&mut motion, end), 2);
    }

    #[test]
    fn the_last_page_gives_a_little_and_springs_back() {
        let (mut motion, start) = motion(false);
        motion.ends = [None, Some(0)];
        let mut last = 0.;
        for event in 0..60 {
            let now = start + Duration::from_millis(8) * event;
            assert_eq!(motion.swiped(point(-10., 0.), Axis::Horizontal, now), (true, 0));
            assert!(motion.offset >= last && motion.offset <= GIVES, "{}", motion.offset);
            last = motion.offset;
        }
        assert!(last > GIVES * 0.9, "{last}");
        let end = start + Duration::from_millis(8) * 60;
        // Back the other way, it keeps to the fingers.
        motion.swiped(point(10., 0.), Axis::Horizontal, end);
        assert!((last - motion.offset - 10. / WIDTH).abs() < 0.001);
        assert_eq!(motion.lifted(end).1, 0);
        let steps = steps(&mut motion, end, 60);
        assert!(steps.iter().all(|step| *step < 0.002), "straight back: {steps:?}");
    }

    /// An app may know of the end only once it's there.
    #[test]
    fn an_end_found_on_the_way_stops_them() {
        let state = PagerState::default();
        let (motion, start) = motion(false);
        *state.0.borrow_mut() = motion;
        let mut turned = 0;
        let end = {
            let mut motion = state.0.borrow_mut();
            let (end, by) = swipe(&mut motion, point(-400., 0.), 8, start);
            turned += by + motion.lifted(end).1;
            end
        };
        let mut now = end;
        let mut furthest = 0f32;
        for _ in 0..600 {
            state.ends(None, (turned >= 2).then_some(0));
            now += Duration::from_millis(8);
            turned += state.0.borrow_mut().step(now);
            furthest = furthest.max(turned as f32 + state.offset());
        }
        assert_eq!((turned, state.offset()), (2, 0.));
        assert!(furthest < 2.3, "{furthest}");
    }

    #[test]
    fn a_flick_back_turns_them_from_where_theyve_got_to() {
        let (mut motion, start) = motion(false);
        let (end, turned) = swipe(&mut motion, point(-100., 0.), 8, start);
        let mut turned = turned + motion.lifted(end).1;
        let mut now = end;
        for _ in 0..15 {
            now += Duration::from_millis(8);
            turned += motion.step(now);
        }
        let got_to = turned as f32 + motion.offset;
        assert!((1.5..4.).contains(&got_to), "still running: {got_to}");
        let (end, more) = swipe(&mut motion, point(8., 0.), 6, now);
        turned += more;
        assert!(turned as f32 + motion.offset < got_to, "it keeps to the fingers");
        turned += motion.lifted(end).1 + settle(&mut motion, end);
        assert!((got_to - 1.6..got_to).contains(&(turned as f32)), "{turned} from {got_to}");
    }

    #[test]
    fn a_swipe_across_is_left_alone_until_it_ends() {
        let (mut motion, start) = motion(false);
        let (end, _) = swipe(&mut motion, point(-1., -9.), 4, start);
        // Sideways now, but it began as a scroll.
        assert_eq!(motion.swiped(point(-90., 0.), Axis::Horizontal, end), (false, 0));
        assert_eq!(motion.lifted(end), (false, 0));
        assert_eq!(motion.offset, 0.);
        assert!(motion.swiped(point(-90., 0.), Axis::Horizontal, end).0);
    }

    #[test]
    fn rows_fling_on_and_stay_where_they_are_left() {
        let (mut motion, start) = motion(true);
        motion.extent = 100.;
        let (end, turned) = swipe(&mut motion, point(-30., 0.), 10, start);
        assert_eq!(turned, 3);
        let turned = motion.lifted(end).1 + settle(&mut motion, end);
        assert!(turned > 4, "flung on: {turned}");
        // Moved slowly: not on to a whole one.
        let (mut motion, start) = self::motion(true);
        motion.extent = 100.;
        let (end, turned) = swipe(&mut motion, point(-10., 0.), 13, start);
        let still = end + Duration::from_millis(200);
        assert_eq!(turned + motion.lifted(still).1 + settle(&mut motion, still), 1);
        assert!((motion.offset - 0.3).abs() < 0.01, "{}", motion.offset);
    }

    #[test]
    fn a_wheels_notch_is_one_whichever_way_its_told() {
        let (mut motion, start) = motion(true);
        let turned = motion.wheeled(-3., start) + settle(&mut motion, start);
        assert_eq!(turned, 1);
        // A wheel that tells of thirds of a notch.
        let turned: i32 = (0..3).map(|_| motion.wheeled(1.001, start)).sum();
        assert_eq!(turned + settle(&mut motion, start), -1);
    }

    #[test]
    fn a_slide_turns_nothing_and_a_pause_ends_a_swipe() {
        let state = PagerState::default();
        state.0.borrow_mut().animate = true;
        state.slide(4);
        assert_eq!(state.offset(), -1.);
        assert_eq!(state.passing(1), -1..=-1);
        let now = motion::now();
        assert_eq!(settle(&mut state.0.borrow_mut(), now), 0);
        assert_eq!(state.in_sight(1), 0..=0);
        // Some devices never say the fingers have lifted.
        let (mut motion, start) = self::motion(false);
        let (end, turned) = swipe(&mut motion, point(-30., 0.), 8, start);
        assert_eq!(turned, 1);
        assert_eq!(settle(&mut motion, end), 0);
    }

    #[test]
    fn a_finger_holds_what_it_catches_until_it_lifts() {
        let (mut motion, start) = motion(false);
        let (end, _) = swipe(&mut motion, point(-10., 0.), 8, start);
        motion.lifted(end);
        let now = end + Duration::from_millis(30);
        motion.step(now);
        assert!(motion.touched(now), "caught on its way");
        let at = motion.offset;
        let later = now + PAUSE * 4;
        assert_eq!(motion.step(later), 0);
        assert_eq!(motion.offset, at, "and held there");
        motion.lifted(later);
        settle(&mut motion, later);
        // Down on pages at rest it's a tap, or whatever it turns out to be.
        assert!(!motion.touched(later));
        assert!(!motion.moving());
    }

    #[test]
    fn with_animations_off_it_arrives_at_once() {
        let (mut motion, start) = motion(false);
        motion.animate = false;
        let (end, turned) = swipe(&mut motion, point(-10., 0.), 8, start);
        assert_eq!(turned + motion.lifted(end).1, 1);
        assert!(!motion.moving() && motion.offset == 0.);
    }

    /// Pages that are numbers, as an app keeps them.
    struct Book {
        current: i32,
        made: Vec<i32>,
        state: PagerState,
    }

    impl Render for Book {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.made = self.state.in_sight(1).map(|at| self.current + at).collect();
            let turn = cx.listener(|book: &mut Book, by: &i32, _, _| book.current += by);
            let pager = Pager::new("book", &self.state).on_turn(turn);
            self.state
                .in_sight(1)
                .fold(pager, |pager, at| pager.page(at, div().size_full()))
                .build(window)
        }
    }

    #[skaera::test]
    fn a_kept_pager_finishes_during_motion(cx: &mut TestAppContext) {
        struct Panel(PagerState, bool);
        impl Render for Panel {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                let state = self.0.clone();
                skaera::kept("panel", self.1, move |window, _| {
                    Pager::new("pages", &state)
                        .page(0, div().size_full().debug_selector(|| "current".into()))
                        .build(window)
                        .into_any_element()
                }).size_full()
            }
        }
        cx.disable_accessibility();
        cx.update(|cx| cx.set_animations_enabled(true));
        motion::freeze_clock(Some(motion::now()));
        let (panel, window) = cx.add_window_view(|_, _| Panel(PagerState::default(), false));
        window.simulate_resize(size(px(WIDTH), px(300.)));
        window.run_until_parked();
        panel.update(window, |panel, cx| {
            panel.1 = true;
            panel.0.slide(1);
            cx.notify();
        });
        window.run_until_parked();
        for _ in 0..60 {
            motion::advance(Duration::from_millis(16));
            window.update(|window, cx| window.run_next_frame(cx));
            window.run_until_parked();
        }
        motion::freeze_clock(None);
        assert_eq!(window.debug_bounds("current").unwrap().left(), px(0.));
    }

    #[skaera::test]
    fn only_the_pages_in_sight_are_made_and_it_rests(cx: &mut TestAppContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
            cx.set_animations_enabled(true);
        });
        let (book, window) = cx.add_window_view(|_, _| Book {
            current: 7,
            made: Vec::new(),
            state: PagerState::default(),
        });
        window.simulate_resize(size(px(WIDTH), px(300.)));
        window.run_until_parked();
        let made = |window: &mut skaera::VisualTestContext| {
            book.read_with(window, |book, _| (book.current, book.made.clone()))
        };
        assert_eq!(made(window), (7, vec![7]));
        let swipe = |window: &mut skaera::VisualTestContext, by: f32, touch_phase| {
            window.simulate_event(ScrollWheelEvent {
                position: point(px(200.), px(150.)),
                delta: ScrollDelta::Pixels(point(px(by), px(0.))),
                touch_phase,
                ..Default::default()
            });
            window.run_until_parked();
        };
        swipe(window, -80., TouchPhase::Moved);
        assert_eq!(made(window), (7, vec![7, 8]), "part way");
        swipe(window, -160., TouchPhase::Moved);
        assert_eq!(made(window), (8, vec![7, 8]), "past half way it's the next");
        swipe(window, 0., TouchPhase::Ended);
        book.update(window, |book, cx| {
            book.state.rest();
            cx.notify();
        });
        window.run_until_parked();
        assert_eq!(made(window), (8, vec![8]), "one again at rest");
        assert!(!book.read_with(window, |book, _| book.state.0.borrow().moving()));
    }
}
