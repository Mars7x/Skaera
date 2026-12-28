//! Where a strip's tabs are as they come, go and are dragged. Each keeps its
//! own place and width by its name, on a spring to where it belongs, so a
//! new one grows as the others make room and a closed one shrinks away.
//!
//! The one that's dragged is lifted: drawn over everything, on a spring to the
//! pointer, and on its way home once it's let go ([`Lifted`]).

use super::tab_bar::{GAP, INSET, Shares, Tab};
use crate::motion;
use crate::slide::Sprung;
use skaera::SharedString;
use std::mem;
use std::time::Instant;

/// The tabs' spring, and the strip's: how fast, and damped with no bounce.
const SPRING: (f32, f32) = (24., 1.);
/// The same as they step aside for one that's dragged, and as that goes home:
/// barely past their places, as a few tabs that swing at once are too much.
const ASIDE: (f32, f32) = (24., 0.8);
/// The dragged one's to the pointer, along the strip and down it.
const FOLLOWS: ((f32, f32), (f32, f32)) = ((46., 0.9), (46., 0.8));
/// How it takes its stretch, with no bounce, or it would wobble as the pointer
/// changes pace; and the most of that, at how many points a second.
const STRETCHES: (f32, f32) = (34., 1.);
const STRETCH: f32 = 0.04;
const STRETCHED_AT: f32 = 900.;
/// How far it gives as it's pulled up or down, or past the strip's end.
const GIVES: f32 = 26.;
const SQUASHES: f32 = 26.;
/// How far from the strip it's still held on to, the same every way, and how
/// near it's taken back.
const HOLDS: f32 = 60.;
const TAKES: f32 = 6.;
/// Thrown, how far on it goes of a second's movement, the fastest that
/// counts, and how long a pointer rests before it's no throw.
const CARRIES: f32 = 0.13;
const FASTEST: f32 = 2600.;
const STILL: f32 = 0.06;
/// How near counts as there, in points, and for what goes from 0 to 1.
const NEAR: f32 = 0.15;
const NEARLY: f32 = 0.003;

/// One tab's place, or one's that was closed and is still shrinking.
#[derive(Clone, Debug)]
pub(super) struct Spot {
    pub tab: Tab,
    pub left: Sprung,
    pub width: Sprung,
    /// Where it belongs: its left and its width.
    to: (f32, f32),
    pub leaving: bool,
    /// How wide its label is laid out while it comes or goes, so that the
    /// words keep still in it.
    pub whole: Option<f32>,
}

impl Spot {
    fn right(&self) -> f32 {
        self.left.at + self.width.at
    }

    /// How far in its label is: only once there's room for it.
    pub fn opacity(&self) -> f32 {
        self.whole.map_or(1., |whole| {
            ((self.width.at / whole.max(1.) - 0.25) / 0.6).clamp(0., 1.)
        })
    }
}

/// The tab being dragged, by the pointer. Places are the window's.
#[derive(Clone, Debug)]
pub(super) struct Held {
    pub name: SharedString,
    /// How far along and down it the pointer took it, and how wide it was.
    pub grabbed: (f32, f32),
    pub wide: f32,
    /// Where the pointer took it, and where it is now.
    pub from: (f32, f32),
    pub pointer: (f32, f32),
    /// How fast it goes along, and when that was heard.
    speed: f32,
    heard: Instant,
    /// Off the strip, which has closed up without it.
    pub out: bool,
    /// A window of its own carries it, outside this one.
    pub carried: bool,
}

impl Held {
    pub fn new(name: SharedString, grabbed: (f32, f32), wide: f32, at: (f32, f32)) -> Held {
        Held {
            name,
            grabbed,
            wide,
            from: at,
            pointer: at,
            speed: 0.,
            heard: motion::now(),
            out: false,
            carried: false,
        }
    }

    /// The pointer is at `to`, with the strip's tabs in `track`: its left,
    /// top, right and bottom. The strip holds on for a moment before it lets
    /// go.
    pub fn moved(&mut self, to: (f32, f32), track: (f32, f32, f32, f32), now: Instant) {
        let took = now.saturating_duration_since(self.heard).as_secs_f32().max(0.004);
        self.speed = self.speed * 0.6 + 0.4 * (to.0 - self.pointer.0) / took;
        (self.pointer, self.heard) = (to, now);
        let past = |at: f32, from: f32, to: f32| (from - at).max(at - to).max(0.);
        let away = past(to.1, track.1, track.3).max(past(to.0, track.0, track.2));
        self.out = away > if self.out { TAKES } else { HOLDS };
    }

    /// How fast it's let go, if that throws it.
    pub fn thrown(&self, now: Instant) -> f32 {
        match now.saturating_duration_since(self.heard).as_secs_f32() < STILL {
            true => self.speed.clamp(-FASTEST, FASTEST),
            false => 0.,
        }
    }
}

/// The tab that's dragged, or on its way home from that: where its box is in
/// the window.
#[derive(Clone, Debug)]
pub(super) struct Lifted {
    pub name: SharedString,
    pub left: Sprung,
    pub top: Sprung,
    pub width: Sprung,
    /// How much longer and thinner it is for its speed.
    pub stretch: Sprung,
    /// How far it has the fill of the tab that's shown, 0 to 1, and how far
    /// the look of a surface of its own, off the strip.
    pub lit: Sprung,
    pub off: Sprung,
}

/// `by`, but giving less the further it goes, and never as far as `most`.
fn soft(by: f32, most: f32) -> f32 {
    by.signum() * most * (1. - 1. / (by.abs() / most * 0.55 + 1.))
}

/// What a strip is drawn for.
pub(super) struct Wanted<'a> {
    pub tabs: &'a [Tab],
    pub shares: Shares,
    /// Whether they're too many to all show, so have no icons.
    pub over: bool,
    /// The strip's own width.
    pub width: f32,
    /// Where the tabs' row and the part of it in sight begin across the
    /// window, and the top of the tabs.
    pub row: f32,
    pub sight: f32,
    pub top: f32,
}

/// See the module's notes.
pub(super) struct Spots {
    pub all: Vec<Spot>,
    /// How far open the strip is, 0 to 1.
    pub open: Sprung,
    /// How much of the icons' room there is, 0 to 1.
    pub icons: Sprung,
    pub track: Sprung,
    pub held: Option<Held>,
    pub lifted: Option<Lifted>,
    /// The tabs' names in order, moved as a drag asks for it: two moves of
    /// the pointer can come before the app is drawn again.
    pub order: Vec<SharedString>,
    pub animate: bool,
    pub moving: bool,
    drawn: bool,
    width: f32,
    last: Instant,
}

impl Default for Spots {
    fn default() -> Self {
        Spots {
            all: Vec::new(),
            open: Sprung::rest(0.),
            icons: Sprung::rest(1.),
            track: Sprung::rest(0.),
            held: None,
            lifted: None,
            order: Vec::new(),
            animate: true,
            moving: false,
            drawn: false,
            width: 0.,
            last: motion::now(),
        }
    }
}

impl Spots {
    /// On to `now`, for the tabs there are.
    pub fn run(&mut self, wanted: &Wanted, now: Instant) {
        let Wanted {
            tabs,
            shares,
            over,
            width,
            row,
            sight,
            top,
        } = wanted;
        let seconds = now.saturating_duration_since(self.last).as_secs_f32();
        let seconds = seconds.min(1. / 30.);
        self.last = now;
        let same = self.order.len() == tabs.len()
            && self.order.iter().zip(*tabs).all(|(name, tab)| *name == tab.name);
        let resized = mem::replace(&mut self.width, *width) != *width;
        self.take(tabs, shares);

        let open = if tabs.len() > 1 { 1. } else { 0. };
        let icons = if *over { 0. } else { 1. };
        let out = self.held.as_ref().filter(|held| held.out).map(|held| held.name.clone());
        let mut index = 0;
        for spot in &mut self.all {
            let was = spot.to;
            // The others close up without the one that's off the strip.
            let gone = spot.leaving || out.as_ref() == Some(&spot.tab.name);
            spot.to = match gone {
                true => (shares.left(index), 0.),
                false => (shares.left(index), shares.tab),
            };
            if !gone {
                index += 1;
                spot.whole = spot.whole.map(|_| shares.tab);
            }
            // The window's edge is followed, not chased.
            if resized && same {
                spot.left.at += spot.to.0 - was.0;
                spot.width.at = (spot.width.at + spot.to.1 - was.1).max(0.);
            }
        }
        if resized && same {
            self.track = Sprung::rest(shares.track);
        }

        // Out of sight, or with animations off, they're simply there.
        let still = !self.drawn || !self.animate || (open == 0. && self.open.at == 0.);
        self.drawn = true;
        self.moving = false;
        let mut go = |value: &mut Sprung, to: f32, spring: (f32, f32), near: f32| match still {
            true => *value = Sprung::rest(to),
            false => self.moving |= value.run(to, spring, seconds, near),
        };
        go(&mut self.open, open, SPRING, NEARLY);
        go(&mut self.icons, icons, SPRING, NEARLY);
        go(&mut self.track, shares.track, SPRING, NEAR);
        let aside = match self.held.is_some() || self.lifted.is_some() {
            true => ASIDE,
            false => SPRING,
        };
        // The dragged one's place goes with it ([`Spots::carry`]).
        let carried = match (&self.held, &self.lifted) {
            (Some(held), _) => (!held.out).then(|| held.name.clone()),
            (None, lifted) => lifted.as_ref().map(|lifted| lifted.name.clone()),
        };
        for spot in &mut self.all {
            go(&mut spot.width, spot.to.1, SPRING, NEAR);
            if spot.leaving || carried.as_ref() != Some(&spot.tab.name) {
                go(&mut spot.left, spot.to.0, aside, NEAR);
            }
            if !spot.leaving && spot.width.at == spot.to.1 {
                spot.whole = None;
            }
        }
        self.lift(seconds, still, (*row, *sight, *top), shares.track);
        self.all.retain(|spot| !spot.leaving || spot.width.at >= 1.);
    }

    /// Moves the tab that's dragged on to where the pointer has it, or home.
    fn lift(&mut self, seconds: f32, still: bool, (row, sight, top): (f32, f32, f32), track: f32) {
        let name = match (&self.held, &self.lifted) {
            (Some(held), _) => held.name.clone(),
            (None, Some(lifted)) => lifted.name.clone(),
            (None, None) => return,
        };
        let spot = self.all.iter().find(|spot| spot.tab.name == name && !spot.leaving);
        let Some(spot) = spot else {
            // Closed meanwhile, or taken somewhere else.
            (self.held, self.lifted) = (None, None);
            return;
        };
        let held = self.held.as_ref();
        let lifted = self.lifted.get_or_insert_with(|| Lifted {
            name,
            left: Sprung::rest(row + spot.left.at),
            top: Sprung::rest(top),
            width: Sprung::rest(spot.width.at),
            stretch: Sprung::rest(0.),
            lit: Sprung::rest(0.),
            off: Sprung::rest(0.),
        });
        let to = |yes: bool| if yes { 1. } else { 0. };
        let (lit, off) = (to(held.is_some()), to(held.is_some_and(|held| held.out)));
        let (left, down, wide) = match held {
            Some(held) if held.out => {
                let corner = (held.pointer.0 - held.grabbed.0, held.pointer.1 - held.grabbed.1);
                (corner.0, corner.1, held.wide)
            }
            Some(held) => {
                // As far along it as it was taken, however wide it is now.
                let wide = spot.to.1;
                let left = held.pointer.0 - held.grabbed.0 * wide / held.wide.max(1.);
                let (first, last) = (sight + INSET, sight + track - INSET - wide);
                // Pushed past an end, it squashes against that.
                let past = soft((first - left).max(left - last).max(0.), SQUASHES);
                let left = if left > last { last + past } else { left.max(first) };
                (left, top + soft(held.pointer.1 - held.from.1, GIVES), wide - past)
            }
            None => (row + spot.to.0, top, spot.to.1),
        };
        if still {
            lifted.left = Sprung::rest(left);
            lifted.top = Sprung::rest(match held.is_some_and(|held| held.out) {
                true => down,
                false => top,
            });
            lifted.width = Sprung::rest(wide);
            lifted.stretch = Sprung::rest(0.);
            (lifted.lit, lifted.off) = (Sprung::rest(lit), Sprung::rest(off));
        } else {
            let (along, up) = if held.is_some() { FOLLOWS } else { (ASIDE, ASIDE) };
            let mut moving = lifted.left.run(left, along, seconds, NEAR);
            moving |= lifted.top.run(down, up, seconds, NEAR);
            moving |= lifted.width.run(wide, SPRING, seconds, NEAR);
            let speed = lifted.left.speed.abs() / STRETCHED_AT * STRETCH;
            let stretch = speed.min(STRETCH);
            moving |= lifted.stretch.run(stretch, STRETCHES, seconds, NEARLY);
            moving |= lifted.lit.run(lit, SPRING, seconds, NEARLY);
            moving |= lifted.off.run(off, SPRING, seconds, NEARLY);
            self.moving |= moving;
            if moving {
                self.carry(row);
                return;
            }
        }
        self.carry(row);
        if self.held.is_none() {
            self.lifted = None;
        }
    }

    /// The dragged tab's own place in the strip goes with it, while it's in.
    fn carry(&mut self, row: f32) {
        let out = self.is_out();
        let Some(lifted) = self.lifted.as_ref().filter(|_| !out) else {
            return;
        };
        if let Some(spot) = self.all.iter_mut().find(|spot| spot.tab.name == lifted.name) {
            spot.left = Sprung {
                at: lifted.left.at - row,
                speed: lifted.left.speed,
            };
        }
    }

    /// The dragged tab is let go: how far along the row its left would come
    /// to, if it was thrown in the strip. It goes home from there.
    pub fn let_go(&mut self, row: f32) -> Option<f32> {
        let held = self.held.take()?;
        self.moving = true;
        let lifted = self.lifted.as_mut().filter(|_| !held.out)?;
        let thrown = held.thrown(motion::now());
        if thrown == 0. || !self.animate {
            return None;
        }
        lifted.left.speed = thrown;
        Some(lifted.left.at - row + thrown * CARRIES)
    }

    /// The tabs there are in their order, with those just closed among them
    /// where they were, and new ones ready to grow.
    fn take(&mut self, tabs: &[Tab], shares: &Shares) {
        self.order = tabs.iter().map(|tab| tab.name.clone()).collect();
        let mut old = mem::take(&mut self.all);
        let before: Vec<SharedString> = old.iter().map(|spot| spot.tab.name.clone()).collect();
        for tab in tabs {
            let at = old.iter().position(|spot| spot.tab.name == tab.name);
            let spot = match at.map(|at| old.remove(at)) {
                // One that was leaving and came back grows again.
                Some(spot) => Spot {
                    tab: tab.clone(),
                    leaving: false,
                    ..spot
                },
                None => Spot {
                    tab: tab.clone(),
                    left: Sprung::rest(self.all.last().map_or(INSET, |spot| spot.right() + GAP)),
                    width: Sprung::rest(0.),
                    to: (0., 0.),
                    leaving: false,
                    whole: Some(shares.tab),
                },
            };
            self.all.push(spot);
        }
        for mut spot in old {
            spot.leaving = true;
            spot.whole.get_or_insert(spot.width.at);
            let place = before.iter().position(|name| *name == spot.tab.name);
            let after = place.and_then(|place| place.checked_sub(1)).and_then(|place| {
                let name = &before[place];
                self.all.iter().position(|spot| spot.tab.name == *name)
            });
            self.all.insert(after.map_or(0, |after| after + 1), spot);
        }
    }

    /// How far along the last of them reaches, the room after it and all.
    pub fn extent(&self) -> f32 {
        let last = self.all.iter().map(Spot::right).fold(0., f32::max);
        last + INSET
    }

    /// Whether the one that's dragged is off the strip.
    pub fn is_out(&self) -> bool {
        self.held.as_ref().is_some_and(|held| held.out)
    }

    /// Whether the tab called `name` is dragged, or on its way home from that.
    pub fn lifts(&self, name: &SharedString) -> bool {
        self.held.as_ref().is_some_and(|held| held.name == *name)
            || self.lifted.as_ref().is_some_and(|lifted| lifted.name == *name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    struct Strip(Spots, Instant, f32);

    impl Strip {
        fn new(names: &[&str]) -> Strip {
            let mut strip = Strip(Spots::default(), motion::now(), 406.);
            strip.frame(names);
            strip
        }

        fn frame(&mut self, names: &[&str]) {
            self.run(names);
        }

        fn run(&mut self, names: &[&str]) {
            let tab = |name: &&str| Tab::new(name.to_string(), name.to_string());
            let tabs: Vec<Tab> = names.iter().map(tab).collect();
            self.1 += Duration::from_millis(16);
            let out = usize::from(self.0.is_out());
            let wanted = Wanted {
                tabs: &tabs,
                shares: Shares::new(tabs.len() - out, 50., self.2, self.2),
                over: false,
                width: self.2,
                row: 10.,
                sight: 10.,
                top: 3.,
            };
            self.0.run(&wanted, self.1);
        }

        /// Until it's still; how many frames that took.
        fn settle(&mut self, names: &[&str]) -> usize {
            (1..200)
                .find(|_| {
                    self.frame(names);
                    !self.0.moving
                })
                .expect("it comes to rest")
        }

        fn at(&self, name: &str) -> (f32, f32) {
            let spot = self.0.all.iter().find(|spot| spot.tab.name == name);
            let spot = spot.expect("it's there");
            (spot.left.at, spot.width.at)
        }
    }

    #[test]
    fn a_new_tab_grows_as_the_others_make_room() {
        let mut strip = Strip::new(&["a", "b"]);
        assert_eq!(strip.at("b"), (204., 199.));
        strip.frame(&["a", "b", "c"]);
        let (_, first) = strip.at("c");
        assert!(first < 20., "{first}");
        assert!(strip.at("a").1 > 180.);
        let mut widths = vec![first];
        for _ in 0..60 {
            strip.frame(&["a", "b", "c"]);
            widths.push(strip.at("c").1);
        }
        assert!(widths.is_sorted(), "it never goes past: {widths:?}");
        assert!(!strip.0.moving);
        assert_eq!(strip.at("c").1, strip.at("a").1);
        assert!(strip.0.all.iter().all(|spot| spot.whole.is_none()));
    }

    #[test]
    fn a_closed_tab_shrinks_where_it_was() {
        let mut strip = Strip::new(&["a", "b", "c"]);
        strip.frame(&["a", "c"]);
        let names: Vec<_> = strip.0.all.iter().map(|spot| spot.tab.name.to_string()).collect();
        assert_eq!(names, ["a", "b", "c"]);
        assert!(strip.0.all[1].leaving);
        assert!(strip.at("b").1 > 80.);
        assert!(strip.settle(&["a", "c"]) < 40);
        assert_eq!(strip.0.all.len(), 2);
        assert_eq!(strip.at("c"), (204., 199.));
    }

    /// The strip's tabs, as [`Held::moved`] takes them.
    const TRACK: (f32, f32, f32, f32) = (10., 0., 416., 36.);

    /// Takes hold of a strip's "a", 20 along it and 15 down.
    fn hold(strip: &mut Strip) -> f32 {
        let (left, wide) = strip.at("a");
        let at = (10. + left + 20., 18.);
        strip.0.held = Some(Held::new("a".into(), (20., 15.), wide, at));
        wide
    }

    fn pull(strip: &mut Strip, to: (f32, f32)) {
        let now = strip.1;
        strip.0.held.as_mut().expect("it's held").moved(to, TRACK, now);
    }

    #[test]
    fn a_dragged_tab_follows_on_a_spring_as_the_others_step_aside() {
        let mut strip = Strip::new(&["a", "b", "c"]);
        let (home, _) = strip.at("a");
        let wide = hold(&mut strip);
        let names = ["b", "a", "c"];
        pull(&mut strip, (170., 20.));
        strip.frame(&names);
        let lifted = strip.0.lifted.clone().expect("it's lifted");
        assert!(lifted.left.at > 20. && lifted.left.at < 100., "{lifted:?}");
        let (mut stretched, mut least) = (0f32, f32::MAX);
        for _ in 0..60 {
            strip.frame(&names);
            stretched = stretched.max(strip.0.lifted.as_ref().unwrap().stretch.at);
            least = least.min(strip.at("b").0);
        }
        assert!(stretched > 0.01 && stretched <= STRETCH, "{stretched}");
        let past = home - least;
        assert!(past > 0.5 && past < 3., "it goes only a little past, and back: {past}");
        assert_eq!(strip.0.lifted.as_ref().unwrap().left.at, 150.);
        // Its own place in the strip is where it is.
        assert_eq!(strip.at("a").0, 140.);
        // Past the end, it squashes against that.
        pull(&mut strip, (460., 20.));
        strip.settle(&names);
        let lifted = strip.0.lifted.clone().unwrap();
        assert!(lifted.width.at < wide - 5., "{lifted:?}");
        assert!((lifted.left.at + lifted.width.at - 413.).abs() < 0.5, "{lifted:?}");
        // Let go after a rest, it isn't thrown, and goes home.
        strip.0.held.as_mut().unwrap().speed = 0.;
        assert_eq!(strip.0.let_go(10.), None);
        strip.settle(&names);
        assert!(strip.0.lifted.is_none());
        assert!((strip.at("a").0 - (home + wide + GAP)).abs() < 0.01);
    }

    #[test]
    fn the_strip_holds_on_before_a_tab_comes_off() {
        let mut strip = Strip::new(&["a", "b", "c"]);
        let wide = hold(&mut strip);
        let out = |strip: &Strip| strip.0.held.as_ref().unwrap().out;
        for (down, off) in [(94., false), (98., true), (50., true), (40., false), (120., true)] {
            pull(&mut strip, (60., down));
            assert_eq!(out(&strip), off, "{down}");
        }
        let names = ["a", "b", "c"];
        strip.settle(&names);
        assert_eq!(strip.at("a").1, 0., "the others have closed up");
        let lifted = strip.0.lifted.clone().unwrap();
        assert_eq!((lifted.left.at, lifted.top.at, lifted.width.at), (40., 105., wide));
        // Nobody took it: it goes back.
        assert_eq!(strip.0.let_go(10.), None);
        strip.settle(&names);
        assert_eq!(strip.at("a"), (INSET, wide));
    }

    #[test]
    fn a_dragged_tabs_look_comes_and_goes_with_no_jump() {
        let mut strip = Strip::new(&["a", "b", "c"]);
        hold(&mut strip);
        let names = ["a", "b", "c"];
        let look = |strip: &Strip| {
            let lifted = strip.0.lifted.as_ref().expect("it's lifted");
            (lifted.lit.at, lifted.off.at)
        };
        let part = |at: f32| at > 0. && at < 0.5;
        strip.frame(&names);
        assert!(part(look(&strip).0) && look(&strip).1 == 0., "{:?}", look(&strip));
        strip.settle(&names);
        assert_eq!(look(&strip), (1., 0.), "held, it has the fill");
        pull(&mut strip, (60., 120.));
        strip.frame(&names);
        assert!(look(&strip).0 == 1. && part(look(&strip).1), "{:?}", look(&strip));
        strip.settle(&names);
        assert_eq!(look(&strip), (1., 1.), "and off it, the surface");
        strip.0.let_go(10.);
        strip.frame(&names);
        let (lit, off) = look(&strip);
        assert!(part(1. - lit) && part(1. - off), "{lit} {off}");
        // Its own box takes over only once none of it is left.
        while let Some(lifted) = strip.0.lifted.clone() {
            strip.frame(&names);
            if strip.0.lifted.is_none() {
                assert!(lifted.lit.at < 0.05 && lifted.off.at < 0.05, "{lifted:?}");
            }
        }
        // With animations off, it's all there at once.
        strip.0.animate = false;
        hold(&mut strip);
        strip.frame(&names);
        assert_eq!(look(&strip), (1., 0.));
    }

    #[test]
    fn a_thrown_tab_goes_on_and_one_that_rested_doesnt() {
        let mut strip = Strip::new(&["a", "b", "c"]);
        for (rest, thrown) in [(0, true), (200, false)] {
            hold(&mut strip);
            let begins = motion::now();
            let held = strip.0.held.as_mut().unwrap();
            for step in 1..=5u64 {
                let at = begins + Duration::from_millis(8 * step);
                held.moved((40. + 16. * step as f32, 18.), TRACK, at);
            }
            let last = begins + Duration::from_millis(40 + rest);
            assert_eq!(held.thrown(last) > 1000., thrown);
            assert!(held.thrown(last) <= FASTEST);
        }
    }

    #[test]
    fn the_strip_opens_and_closes_with_the_second_tab() {
        let mut strip = Strip::new(&["a"]);
        assert_eq!(strip.0.open.at, 0.);
        strip.frame(&["a", "b"]);
        assert!(strip.0.open.at > 0. && strip.0.open.at < 0.3);
        strip.settle(&["a", "b"]);
        assert_eq!(strip.0.open.at, 1.);
        strip.frame(&["a"]);
        assert!(strip.0.open.at < 1. && strip.0.all.len() == 2);
        strip.settle(&["a"]);
        assert_eq!((strip.0.open.at, strip.0.all.len()), (0., 1));
    }

    #[test]
    fn it_all_happens_at_once_with_animations_off_and_as_the_window_grows() {
        let mut strip = Strip::new(&["a", "b"]);
        strip.2 = 606.;
        strip.frame(&["a", "b"]);
        assert_eq!(strip.at("b"), (304., 299.));
        assert!(!strip.0.moving);
        strip.0.animate = false;
        strip.frame(&["a", "b", "c"]);
        assert_eq!(strip.at("c").1, strip.at("a").1);
        strip.frame(&["c"]);
        assert_eq!((strip.0.open.at, strip.0.all.len()), (0., 1));
        assert!(!strip.0.moving);
    }
}
