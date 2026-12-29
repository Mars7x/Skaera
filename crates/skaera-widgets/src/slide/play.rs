//! How a view switcher's highlight, and a toggle group's, moves ("Playful", chosen from mockups).
//! It can be held and slid along the tabs, thrown, and pushed into an end:
//!
//! - Held, its edge in front keeps close to the pointer and the one behind
//!   trails. Let go, it goes to the nearest tab, or as far as it was thrown.
//! - Pushed past the last tab, it squashes against the end. Thrown into it,
//!   it bounces.
//! - It thins with its speed, and pops a little as it lands, by how fast it came.
//! - An icon it runs into is knocked, and rocks back: as hard as the edge that hit it was
//!   going, so hardly at all if that was slow. One it's already on, or leaves, stays still,
//!   as names do. It's less if it's only passed on the way to another, and less again while
//!   it's held.
//!
//! With animations off it's under the pointer while it's held, and nothing
//! springs.

use super::{STEP, Sprung, Travel};
use skaera::{Haptic, Pixels, Point, Spring, Subscription};
use std::mem;
use std::time::{Duration, Instant};

/// How far the pointer goes before it's sliding, not a tap, in points.
const SLIDES: f32 = 6.;
/// How far past an end it's pushed before that's felt.
const PUSHED: f32 = 6.;
/// The springs of the edge in front and the one behind, held and let go.
const HELD: [Spring; 2] = [Spring::settle(85.), Spring::lively(25.)];
const FREE: [Spring; 2] = [Spring::lively(36.), Spring::lively(21.)];
/// How much of its height it loses at full speed, and full speed, held and
/// let go, in points a second.
const THINS: f32 = 0.34;
const FULL_SPEED: [f32; 2] = [1100., 700.];
/// Its height's spring, thinning and filling back out: it pops as it lands,
/// by a point or two.
const THINNING: Spring = Spring::bouncy(48.);
const FILLING: Spring = Spring::bouncy(32.);
/// How far the pointer goes past an end for most of the squash.
const SHOVED: f32 = 70.;
/// How far the highlight goes past the tabs at an end.
const GIVES: f32 = 3.;
/// Slower than this, in points a second, letting go isn't a throw.
const THROWN: f32 = 400.;
const FASTEST: f32 = 2400.;
/// How far ahead a throw looks for its tab, in seconds.
const CARRIES: f32 = 0.17;
/// A pointer this long still isn't throwing.
const STILL: Duration = Duration::from_millis(70);
/// The press's spring, held and let go.
const GRIPS: [Spring; 2] = [Spring::settle(50.), Spring::settle(24.)];
/// How fast an edge goes that knocks an icon the hardest, in points a second.
const HARDEST: f32 = 900.;
/// An icon's springs once it's knocked: turned, aside and its size.
const TURNS: Spring = Spring::bouncy(21.);
const SHIFTS: Spring = Spring::bouncy(24.);
const SWELLS: Spring = Spring::bouncy(23.);
/// How much of a knock an icon takes that's only passed, on the way to another.
const PASSED: f32 = 0.45;
/// And one that's hit while the highlight is held.
const HANDLED: f32 = 0.3;

/// Where an item is along the track: its left and right.
pub(super) type Place = Option<(f32, f32)>;

/// What has hold of the highlight, or of a tab it may turn out to slide from.
struct Grab {
    /// A finger, told of as it scrolls, rather than a pointer.
    finger: bool,
    start: Point<Pixels>,
    /// How far it has gone from there.
    gone: Point<Pixels>,
    /// On the tab that's shown.
    on_it: bool,
    sliding: bool,
    /// Where along the track it was pressed, where it is now, and how fast
    /// it goes.
    from: f32,
    at: f32,
    speed: f32,
    last: Instant,
}

/// What came of the pointer moving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Followed {
    /// It has hold of nothing here.
    Nothing,
    /// It hasn't gone far enough to tell.
    Waits,
    /// It went up or down: not a slide.
    Leaves,
    /// It slides, from just now.
    Begins,
    Slides,
}

/// How far a passing highlight has knocked an icon.
#[derive(Clone, Copy, Debug)]
pub(super) struct Knock {
    pub turn: Sprung,
    pub aside: Sprung,
    /// How much larger it is.
    pub swell: Sprung,
}

impl Knock {
    const NONE: Knock = {
        let none = Sprung { at: 0., speed: 0. };
        Knock {
            turn: none,
            aside: none,
            swell: none,
        }
    };

    fn step(&mut self, dt: f32) {
        self.turn.step(0., TURNS, dt);
        self.aside.step(0., SHIFTS, dt);
        self.swell.step(0., SWELLS, dt);
    }

    fn settle(&mut self) -> bool {
        let there = self.turn.settled(0., 0.006)
            && self.aside.settled(0., 0.1)
            && self.swell.settled(0., 0.004);
        if there {
            *self = Knock::NONE;
        }
        there
    }
}

pub(super) struct Play {
    grab: Option<Grab>,
    /// The tab it was over when last felt, and whether it was pushed past an end.
    felt: Option<(usize, bool)>,
    /// While it's slid, Escape puts the highlight back.
    pub escape: Option<Subscription>,
    /// The press now ending slid the highlight, so it clicks nothing.
    pub spent: bool,
    /// How far a press has gone in, 0 to 1.
    pub grip: Sprung,
    pub knocks: Vec<Knock>,
    /// What it's in gives at its ends, so it doesn't squash against them.
    pub gives: bool,
    /// On its way to a tab, for it to pop once it's there.
    landing: bool,
    /// The fastest it has gone on its way there, 0 to 1.
    came: f32,
    /// Where each tab's icon is along the track, once that's known.
    pub icons: Vec<Place>,
}

impl Default for Play {
    fn default() -> Self {
        Play {
            grab: None,
            felt: None,
            escape: None,
            spent: false,
            grip: Sprung::rest(0.),
            knocks: Vec::new(),
            gives: false,
            landing: false,
            came: 0.,
            icons: Vec::new(),
        }
    }
}

/// The middles and widths of the tabs that can be shown, with which each is.
fn stops<'a>(
    places: &'a [Place],
    enabled: &'a [bool],
) -> impl DoubleEndedIterator<Item = (usize, f32, f32)> + 'a {
    let shown = places.iter().zip(enabled).enumerate();
    shown.filter_map(|(index, (place, enabled))| {
        let (left, right) = place.filter(|_| *enabled)?;
        Some((index, (left + right) / 2., right - left))
    })
}

/// The tab nearest to `at`.
fn nearest(places: &[Place], enabled: &[bool], at: f32) -> Option<usize> {
    let far = |(_, middle, _): &(usize, f32, f32)| (middle - at).abs();
    stops(places, enabled)
        .min_by(|a, b| far(a).total_cmp(&far(b)))
        .map(|(index, ..)| index)
}

/// Where the highlight is held by a pointer that's `at`: its middle, its
/// width, and how far past the end the pointer is.
fn held(places: &[Place], enabled: &[bool], at: f32) -> Option<(f32, f32, f32)> {
    let (_, first, _) = stops(places, enabled).next()?;
    let (_, last, _) = stops(places, enabled).next_back()?;
    let middle = at.clamp(first, last);
    // Between two tabs, its width is on its way from the one's to the other's.
    let before = stops(places, enabled).rfind(|(_, stop, _)| *stop <= middle)?;
    let after = stops(places, enabled).find(|(_, stop, _)| *stop >= middle)?;
    let between = after.1 - before.1;
    let along = if between > 0. { (middle - before.1) / between } else { 0. };
    let width = before.2 + (after.2 - before.2) * along;
    Some((middle, width, at - middle))
}

impl Play {
    /// Something pressed, `at` along the track; `on_it`, on the tab shown.
    pub fn press(
        &mut self,
        start: Point<Pixels>,
        at: f32,
        (finger, on_it): (bool, bool),
        now: Instant,
    ) {
        self.felt = None;
        self.grab = Some(Grab {
            finger,
            start,
            gone: Point::default(),
            on_it,
            sliding: false,
            from: at,
            at,
            speed: 0.,
            last: now,
        });
    }

    pub fn grabbed(&self, finger: bool) -> bool {
        self.grab.as_ref().is_some_and(|grab| grab.finger == finger)
    }

    pub fn sliding(&self) -> bool {
        self.grab.as_ref().is_some_and(|grab| grab.sliding)
    }

    /// Where along the track it's slid to.
    pub fn slid_to(&self) -> Option<f32> {
        self.grab.as_ref().filter(|grab| grab.sliding).map(|grab| grab.at)
    }

    /// What a finger that slides it feels, now that it's got this far: `passed` as the tab
    /// it's over changes, or an end it's pushed against.
    pub fn feels(&mut self, places: &[Place], enabled: &[bool], passed: Haptic) -> Option<Haptic> {
        let (middle, _, over) = held(places, enabled, self.slid_to()?)?;
        let now = (nearest(places, enabled, middle)?, over.abs() > PUSHED);
        let (tab, pushed) = self.felt.replace(now)?;
        match now {
            (at, _) if at != tab => Some(passed),
            (_, true) if !pushed => Some(Haptic::Stop),
            _ => None,
        }
    }

    /// How far a pointer now at `position` has gone.
    pub fn gone_to(&self, position: Point<Pixels>) -> Point<Pixels> {
        let start = self.grab.as_ref().map_or(position, |grab| grab.start);
        position - start
    }

    /// How far a finger has gone, `by` further on.
    pub fn gone_by(&self, by: Point<Pixels>) -> Point<Pixels> {
        self.grab.as_ref().map_or(by, |grab| grab.gone + by)
    }

    /// Whether it's slid, or on its way back or to another tab.
    pub fn away(&self) -> bool {
        self.sliding() || self.landing
    }

    /// It's now `by` from where it went down.
    pub fn follow(&mut self, by: Point<Pixels>, now: Instant) -> Followed {
        let Some(grab) = self.grab.as_mut() else {
            return Followed::Nothing;
        };
        let (x, y) = (f32::from(by.x), f32::from(by.y));
        grab.gone = by;
        let begins = !grab.sliding;
        if begins {
            if x.hypot(y) < SLIDES {
                return Followed::Waits;
            }
            if y.abs() > x.abs() {
                self.grab = None;
                return Followed::Leaves;
            }
            grab.sliding = true;
            self.landing = false;
        }
        let to = grab.from + x;
        let took = now.saturating_duration_since(grab.last).as_secs_f32();
        if took > 0. && !begins {
            let speed = (to - grab.at) / took;
            grab.speed += (speed - grab.speed) * (1. - (-45. * took).exp());
        }
        (grab.at, grab.last) = (to, now);
        match begins {
            true => Followed::Begins,
            false => Followed::Slides,
        }
    }

    /// Nothing has hold of it any more, and it goes back where it was.
    /// Whether it was sliding.
    pub fn cancel(&mut self) -> bool {
        let slid = self.grab.take().is_some_and(|grab| grab.sliding);
        self.landing |= slid;
        slid
    }

    /// It's let go: which tab it goes to, if it was slid.
    pub fn release(
        &mut self,
        travel: &mut Option<Travel>,
        places: &[Place],
        enabled: &[bool],
        now: Instant,
    ) -> Option<usize> {
        let grab = self.grab.take().filter(|grab| grab.sliding)?;
        self.landing = true;
        let (middle, ..) = held(places, enabled, grab.at)?;
        let still = now.saturating_duration_since(grab.last) > STILL;
        let speed = if still { 0. } else { grab.speed };
        let thrown = (speed.abs() - THROWN).clamp(0., FASTEST).copysign(speed);
        if let Some(travel) = travel.as_mut().filter(|_| thrown != 0.) {
            for edge in [&mut travel.left, &mut travel.right] {
                edge.speed += (thrown - edge.speed) * 0.7;
            }
        }
        nearest(places, enabled, middle + thrown * CARRIES)
    }

    /// `seconds` on. `travel` is where the highlight is, `chosen` the tab
    /// it's for, and `turned` whether that has just changed. Whether anything
    /// still moves.
    pub fn run(
        &mut self,
        travel: &mut Travel,
        (places, enabled): (&[Place], &[bool]),
        (chosen, turned): (usize, bool),
        seconds: f32,
        animate: bool,
    ) -> bool {
        self.knocks.resize(places.len(), Knock::NONE);
        self.landing |= turned;
        let Some(home) = places.get(chosen).copied().flatten() else {
            return false;
        };
        let sliding = self.grab.as_ref().filter(|grab| grab.sliding);
        let hand = sliding.and_then(|grab| held(places, enabled, grab.at));
        let hand = hand.map(|(middle, width, over)| (middle, width, if self.gives { 0. } else { over }));
        let gripped = self.grab.as_ref().is_some_and(|grab| grab.sliding || grab.on_it);
        if !animate {
            let (left, right) = hand.map_or(home, |(middle, width, _)| {
                (middle - width / 2., middle + width / 2.)
            });
            *travel = Travel::rest(left, right);
            self.knocks.fill(Knock::NONE);
            self.grip = Sprung::rest(if gripped { 1. } else { 0. });
            (self.landing, self.came) = (false, 0.);
            return false;
        }
        let mut left_over = seconds;
        while left_over > 0. {
            let dt = left_over.min(STEP);
            left_over -= dt;
            self.step(travel, places, (chosen, home), hand, gripped, dt);
        }
        let (left, right, squash) = aim(home, hand);
        let there = travel.left.settled(left, 0.1) && travel.right.settled(right, 0.1);
        if there {
            (travel.left, travel.right) = (Sprung::rest(left), Sprung::rest(right));
        }
        let full = 1. + squash;
        let filled = there && travel.height.settled(full, 0.003);
        if filled {
            travel.height = Sprung::rest(full);
        }
        let grip = if gripped { 1. } else { 0. };
        let pressed = !self.grip.settled(grip, 0.01);
        if !pressed {
            self.grip = Sprung::rest(grip);
        }
        let mut knocked = false;
        for knock in &mut self.knocks {
            knocked |= !knock.settle();
        }
        !filled || pressed || knocked || self.landing
    }

    fn step(
        &mut self,
        travel: &mut Travel,
        places: &[Place],
        (chosen, home): (usize, (f32, f32)),
        hand: Option<(f32, f32, f32)>,
        gripped: bool,
        dt: f32,
    ) {
        let free = usize::from(hand.is_none());
        let (left, right, squash) = aim(home, hand);
        self.grip
            .step(f32::from(u8::from(gripped)), GRIPS[usize::from(!gripped)], dt);
        let [front, behind] = [HELD, FREE][free];
        let rightward = left + right > travel.left.at + travel.right.at;
        let (on_left, on_right) = match rightward {
            true => (behind, front),
            false => (front, behind),
        };
        let was = (travel.left.at, travel.right.at);
        travel.left.step(left, on_left, dt);
        travel.right.step(right, on_right, dt);
        if hand.is_none() {
            hit_ends(travel, places, home);
        }
        let speed = (travel.left.speed + travel.right.speed) / 2.;
        let fast = (speed.abs() / FULL_SPEED[free]).min(1.);
        let height = 1. - THINS * fast * (2. - fast) + squash;
        let spring = match height < travel.height.at {
            true => THINNING,
            false => FILLING,
        };
        travel.height.step(height, spring, dt);
        let near = (left + right - travel.left.at - travel.right.at).abs() < 14.;
        self.came = if self.landing { self.came.max(fast) } else { 0. };
        if hand.is_none() && self.landing && near && travel.height.at > 0.92 {
            self.landing = false;
            let came = mem::take(&mut self.came);
            travel.height.speed += 3.4 * came;
            if let Some(knock) = self.knocks.get_mut(chosen) {
                knock.swell.speed += 1.8 * came;
            }
        }
        for (index, (knock, place)) in self.knocks.iter_mut().zip(places).enumerate() {
            // Without an icon's own place, the middle of its tab.
            let icon = self.icons.get(index).copied().flatten();
            let middle = || place.map(|(left, right)| (left + right) / 2.);
            let icon = icon.or_else(|| middle().map(|at| (at, at)));
            if let Some((near, far)) = icon {
                // Only an edge on its way over it hits it, not one that leaves.
                let hit = if was.1 < near && travel.right.at >= near {
                    travel.right.speed.max(0.)
                } else if was.0 > far && travel.left.at <= far {
                    travel.left.speed.min(0.)
                } else {
                    0.
                };
                let hard = match hand {
                    Some(_) => HANDLED,
                    None if index == chosen => 1.,
                    None => PASSED,
                };
                let hit = (hit / HARDEST).clamp(-1., 1.) * hard;
                // One that still rocks from the last isn't rocked harder for it.
                let knocked = |spring: &mut Sprung, speed: f32| {
                    if speed.abs() > spring.speed.abs() {
                        spring.speed = speed;
                    }
                };
                knocked(&mut knock.turn, 5.6 * hit);
                knocked(&mut knock.aside, 63. * hit);
                knocked(&mut knock.swell, 3.2 * hit.abs());
            }
            knock.step(dt);
        }
    }
}

/// Where the highlight's edges are heading, and how much taller a push past
/// an end makes it.
fn aim(home: (f32, f32), hand: Option<(f32, f32, f32)>) -> (f32, f32, f32) {
    let Some((middle, width, over)) = hand else {
        return (home.0, home.1, 0.);
    };
    let (mut left, mut right) = (middle - width / 2., middle + width / 2.);
    let shove = 1. - (-over.abs() / SHOVED).exp();
    let squeezed = (width * 0.24).min(16.) * shove;
    if over > 0. {
        (left, right) = (left + squeezed, right + GIVES * shove);
    } else if over < 0. {
        (left, right) = (left - GIVES * shove, right - squeezed);
    }
    (left, right, 0.15 * shove)
}

/// Stops the highlight at either end of the tabs, squashed by how hard it
/// hit.
fn hit_ends(travel: &mut Travel, places: &[Place], home: (f32, f32)) {
    let mut there = places.iter().flatten();
    let Some(first) = there.next() else {
        return;
    };
    let last = there.next_back().unwrap_or(first);
    let (start, end) = (first.0 - GIVES, last.1 + GIVES);
    for (edge, at, outward) in [(&mut travel.right, end, 1.), (&mut travel.left, start, -1.)] {
        let into = edge.speed * outward;
        if (edge.at - at) * outward > 0. && into > 0. {
            travel.height.speed += (into / 260.).min(5.);
            *edge = Sprung {
                at,
                speed: edge.speed * -0.2,
            };
        }
    }
    let least = (home.1 - home.0) / 2.;
    if travel.right.at - travel.left.at < least {
        let speed = (travel.left.speed + travel.right.speed) / 2.;
        let left = (travel.left.at + travel.right.at - least) / 2.;
        let left = left.clamp(start, (end - least).max(start));
        travel.left = Sprung { at: left, speed };
        travel.right = Sprung {
            at: left + least,
            speed,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skaera::{point, px};

    const PLACES: [Place; 4] = [
        Some((6., 74.)),
        Some((76., 144.)),
        Some((146., 214.)),
        Some((216., 284.)),
    ];
    const ALL: [bool; 4] = [true; 4];

    /// A highlight on the first tab, and the time.
    struct Try {
        play: Play,
        travel: Option<Travel>,
        now: Instant,
        chosen: usize,
        turned: bool,
        enabled: [bool; 4],
    }

    impl Try {
        fn new() -> Try {
            Try {
                play: Play {
                    // Before each tab's name, as they're drawn.
                    icons: PLACES.map(|tab| tab.map(|(at, _)| (at + 14., at + 30.))).to_vec(),
                    ..Play::default()
                },
                travel: Some(Travel::rest(6., 74.)),
                now: Instant::now(),
                chosen: 0,
                turned: false,
                enabled: ALL,
            }
        }

        /// A frame on: whether anything moves.
        fn frame(&mut self) -> bool {
            self.now += Duration::from_millis(16);
            let turned = std::mem::take(&mut self.turned);
            let tabs = (&PLACES[..], &self.enabled[..]);
            let travel = self.travel.as_mut().unwrap();
            self.play.run(travel, tabs, (self.chosen, turned), 0.016, true)
        }

        fn settle(&mut self) {
            for _ in 0..200 {
                if !self.frame() {
                    return;
                }
            }
            panic!("still moving after three seconds");
        }

        fn press(&mut self, at: f32) {
            self.play.press(Point::default(), at, (false, true), self.now);
        }

        fn drag(&mut self, by: f32) -> Followed {
            self.play.follow(point(px(by), px(0.)), self.now)
        }

        fn let_go(&mut self) -> Option<usize> {
            let to = self.play.release(&mut self.travel, &PLACES, &self.enabled, self.now);
            if let Some(to) = to {
                self.turned = to != self.chosen;
                self.chosen = to;
            }
            to
        }

        fn edges(&self) -> (f32, f32) {
            let travel = self.travel.unwrap();
            (travel.left.at, travel.right.at)
        }
    }

    #[test]
    fn it_goes_with_the_pointer_and_to_the_nearest_tab() {
        let mut fill = Try::new();
        fill.press(40.);
        assert_eq!(fill.drag(4.), Followed::Waits);
        assert_eq!(fill.drag(8.), Followed::Begins);
        let mut widest = 0f32;
        for by in 1..=10 {
            assert_eq!(fill.drag(8. + by as f32 * 10.), Followed::Slides);
            fill.frame();
            let (left, right) = fill.edges();
            widest = widest.max(right - left);
        }
        assert!(widest > 76., "the edge behind trails: {widest}");
        // Held still, it's under the pointer, and asks for no more frames.
        fill.settle();
        assert_eq!(fill.edges(), (114., 182.));
        assert_eq!(fill.let_go(), Some(2));
        fill.settle();
        assert_eq!(fill.edges(), (146., 214.));
        assert_eq!(fill.travel.unwrap().height.at, 1.);
    }

    #[test]
    fn up_or_down_is_no_slide() {
        let mut fill = Try::new();
        fill.press(40.);
        let down = point(px(3.), px(9.));
        assert_eq!(fill.play.follow(down, fill.now), Followed::Leaves);
        assert_eq!(fill.drag(60.), Followed::Nothing);
        assert_eq!(fill.let_go(), None);
    }

    #[test]
    fn a_throw_goes_further_than_where_its_let_go() {
        let mut fill = Try::new();
        fill.press(40.);
        for by in 1..=4 {
            fill.drag(by as f32 * 16.);
            fill.frame();
        }
        assert_eq!(fill.let_go(), Some(2));
        fill.settle();
        // As far as that, but stopped first, it isn't thrown.
        let mut fill = Try::new();
        fill.press(40.);
        for by in 1..=4 {
            fill.drag(by as f32 * 16.);
            fill.frame();
        }
        fill.now += Duration::from_millis(200);
        assert_eq!(fill.let_go(), Some(1));
    }

    #[test]
    fn it_squashes_against_an_end() {
        let mut fill = Try::new();
        fill.press(40.);
        fill.drag(-10.);
        fill.drag(-200.);
        fill.settle();
        let ((left, right), height) = (fill.edges(), fill.travel.unwrap().height.at);
        assert!((3. ..6.).contains(&left), "{left}");
        assert!(right < 64., "{right}");
        assert!(height > 1.1, "{height}");
        assert_eq!(fill.let_go(), Some(0));
        fill.settle();
        assert_eq!(fill.edges(), (6., 74.));
    }

    #[test]
    fn a_throw_into_an_end_never_leaves_the_tabs() {
        let mut fill = Try::new();
        fill.press(40.);
        for by in 1..=6 {
            fill.drag(by as f32 * 38.);
            fill.frame();
        }
        assert_eq!(fill.let_go(), Some(3));
        let mut tallest = 0f32;
        while fill.frame() {
            let (left, right) = fill.edges();
            assert!(left >= 3. && right <= 287.01, "{left} {right}");
            assert!(right - left >= 33.9, "{left} {right}");
            tallest = tallest.max(fill.travel.unwrap().height.at);
        }
        assert!(tallest > 1.02, "it bounces: {tallest}");
    }

    #[test]
    fn it_never_stops_on_a_disabled_tab() {
        let mut fill = Try::new();
        fill.enabled = [true, true, false, false];
        fill.press(40.);
        fill.drag(10.);
        fill.drag(200.);
        fill.settle();
        assert!(fill.edges().1 < 148., "{:?}", fill.edges());
        fill.now += Duration::from_millis(200);
        assert_eq!(fill.let_go(), Some(1));
    }

    /// Only what it goes over is knocked, the way it went, and gently.
    #[test]
    fn icons_it_goes_over_rock_and_come_to_rest() {
        let mut fill = Try::new();
        fill.frame();
        (fill.chosen, fill.turned) = (2, true);
        let mut most = [0f32; 4];
        while fill.frame() {
            for (most, knock) in most.iter_mut().zip(&fill.play.knocks) {
                *most = most.max(knock.turn.at);
            }
        }
        assert!((0.02..0.12).contains(&most[1]), "{most:?}");
        assert_eq!((most[0], most[3]), (0., 0.));
        for knock in &fill.play.knocks {
            assert_eq!((knock.turn.at, knock.aside.at, knock.swell.at), (0., 0., 0.));
        }
    }

    /// The most each icon turned, moved aside (in points) and swelled over some frames
    /// with the highlight pulled `by` from where it was pressed, at each.
    fn rocked(fill: &mut Try, by: impl Iterator<Item = f32>) -> [f32; 4] {
        let mut most = [0f32; 4];
        for by in by {
            fill.drag(by);
            fill.frame();
            for (most, knock) in most.iter_mut().zip(&fill.play.knocks) {
                let swell = knock.swell.at.abs();
                *most = most.max(knock.turn.at.abs()).max(knock.aside.at.abs() / 11.).max(swell);
            }
        }
        most
    }

    /// Slid back and forth, no icon rocks harder than one at an end that's run into.
    #[test]
    fn slid_back_and_forth_it_knocks_icons_alike() {
        let mut fill = Try::new();
        fill.press(40.);
        // Over and back in 0.6 seconds, a little past either end.
        let turns = |frame: i32| frame as f32 * 0.016 / 0.6 * std::f32::consts::TAU;
        let along = |frame: i32| 0.5 - 0.5 * turns(frame).cos();
        let most = rocked(&mut fill, (0..180).map(|frame| along(frame) * 220. - 5.));
        let end = most[3];
        assert!(end > 0.02 && most[1].max(most[2]) < end * 1.4, "{most:?}");
        assert!(most.iter().all(|most| *most < 0.08), "{most:?}");
    }

    /// Only being run into rocks an icon: not a slow pass, nor being left.
    #[test]
    fn an_icon_only_rocks_as_hard_as_its_hit() {
        // At 60 points a second, over them all.
        let mut fill = Try::new();
        fill.press(40.);
        let most = rocked(&mut fill, (0..220).map(|frame| frame as f32 * 0.96));
        assert!(most.iter().all(|most| *most < 0.006), "{most:?}");
        // Let go beside its place, it's there with no pop.
        assert_eq!(fill.let_go(), Some(3));
        while fill.frame() {
            let swell = fill.play.knocks[3].swell.at;
            assert!(swell.abs() < 0.02, "{swell}");
        }
        // Pulled off the icon it was on, however fast, that one stays still.
        let mut fill = Try::new();
        fill.press(40.);
        let most = rocked(&mut fill, (0..12).map(|frame| (frame as f32 * 24.).min(140.)));
        assert!(most[0] == 0. && most[1] > 0.02, "{most:?}");
    }

    #[test]
    fn with_animations_off_it_only_follows() {
        let mut fill = Try::new();
        fill.press(40.);
        fill.drag(10.);
        fill.drag(50.);
        let tabs = (&PLACES[..], &ALL[..]);
        let travel = fill.travel.as_mut().unwrap();
        assert!(!fill.play.run(travel, tabs, (0, false), 0.016, false));
        assert_eq!(fill.edges(), (56., 124.));
        assert_eq!(fill.let_go(), Some(1));
        let travel = fill.travel.as_mut().unwrap();
        assert!(!fill.play.run(travel, tabs, (1, true), 0.016, false));
        assert_eq!(fill.edges(), (76., 144.));
    }
}
