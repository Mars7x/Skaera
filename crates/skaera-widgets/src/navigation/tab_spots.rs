//! Where a strip's tabs are as they come, go and are dragged. Each keeps its
//! own place and width by its name, on a spring to where it belongs, so a
//! new one grows as the others make room and a closed one shrinks away.

use super::tab_bar::{GAP, INSET, Shares, Tab};
use crate::motion;
use crate::slide::Sprung;
use skaera::SharedString;
use std::mem;
use std::time::Instant;

/// The tabs' spring, and the strip's: how fast, and damped with no bounce.
const SPRING: (f32, f32) = (24., 1.);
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

/// The tab being dragged.
#[derive(Clone, Debug)]
pub(super) struct Held {
    pub name: SharedString,
    /// How far along it the pointer took it.
    pub grabbed: f32,
    /// Where the pointer is across the window.
    pub pointer: f32,
    /// Whether the pointer's in the strip, where the tab follows it.
    pub inside: bool,
}

/// What a strip is drawn for.
pub(super) struct Wanted<'a> {
    pub tabs: &'a [Tab],
    pub shares: Shares,
    /// Whether they're too many to all show, so have no icons.
    pub over: bool,
    /// The strip's own width.
    pub width: f32,
    /// Where the tab that's held is pulled to.
    pub pulled: Option<f32>,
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
            pulled,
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
        let mut index = 0;
        for spot in &mut self.all {
            let was = spot.to;
            spot.to = match spot.leaving {
                true => (shares.left(index), 0.),
                false => (shares.left(index), shares.tab),
            };
            if !spot.leaving {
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
        let mut go = |value: &mut Sprung, to: f32, near: f32| match still {
            true => *value = Sprung::rest(to),
            false => self.moving |= value.run(to, SPRING, seconds, near),
        };
        go(&mut self.open, open, NEARLY);
        go(&mut self.icons, icons, NEARLY);
        go(&mut self.track, shares.track, NEAR);
        let held = self.held.as_ref().map(|held| &held.name);
        for spot in &mut self.all {
            go(&mut spot.width, spot.to.1, NEAR);
            match pulled.filter(|_| held == Some(&spot.tab.name) && !spot.leaving) {
                Some(left) => {
                    let most = shares.whole(tabs.len()) - INSET - spot.width.at;
                    spot.left = Sprung::rest(left.min(most).max(INSET));
                }
                None => go(&mut spot.left, spot.to.0, NEAR),
            }
            if !spot.leaving && spot.width.at == spot.to.1 {
                spot.whole = None;
            }
        }
        self.all.retain(|spot| !spot.leaving || spot.width.at >= 1.);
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

    /// Whether the tab being dragged is in the strip.
    pub fn holds(&self, name: &SharedString) -> bool {
        self.held
            .as_ref()
            .is_some_and(|held| held.inside && held.name == *name)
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
            self.pull(names, None);
        }

        fn pull(&mut self, names: &[&str], pulled: Option<f32>) {
            let tab = |name: &&str| Tab::new(name.to_string(), name.to_string());
            let tabs: Vec<Tab> = names.iter().map(tab).collect();
            self.1 += Duration::from_millis(16);
            let wanted = Wanted {
                tabs: &tabs,
                shares: Shares::new(tabs.len(), 50., self.2, self.2),
                over: false,
                width: self.2,
                pulled,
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

    #[test]
    fn a_tab_that_moves_goes_there_and_one_held_follows() {
        let mut strip = Strip::new(&["a", "b", "c"]);
        let (home, wide) = strip.at("a");
        strip.0.held = Some(Held {
            name: "a".into(),
            grabbed: 0.,
            pointer: 0.,
            inside: true,
        });
        strip.pull(&["b", "a", "c"], Some(100.));
        assert_eq!(strip.at("a").0, 100.);
        assert!(strip.at("b").0 > home + wide / 2., "it's on its way, not there");
        // No further than the strip's end.
        strip.pull(&["b", "a", "c"], Some(9000.));
        assert!((strip.at("a").0 + wide - 403.).abs() < 0.01);
        strip.0.held = None;
        strip.settle(&["b", "a", "c"]);
        assert_eq!(strip.at("b").0, home);
        assert!((strip.at("a").0 - (home + wide + GAP)).abs() < 0.01);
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
