//! A time of day, chosen by turning wheels.

use super::wheel::{self, Wheel};
use super::{CalendarClock, Time};
use crate::focus::Ring;
use crate::navigation::PagerState;
use crate::style::Style;
use skaera::prelude::*;
use skaera::{App, Div, SharedString, Stateful, Window};
use std::cell::Cell;
use std::rc::Rc;

type OnChange = Rc<dyn Fn(&Time, &mut Window, &mut App)>;

/// Where a [`TimeWheel`]'s wheels have got to: kept by the app from frame to frame.
#[derive(Clone)]
pub struct TimeWheelState {
    hours: PagerState,
    minutes: PagerState,
    halves: PagerState,
    /// The time they're turned to, which may be ahead of the one drawn.
    now: Rc<Cell<Time>>,
}

impl Default for TimeWheelState {
    fn default() -> Self {
        TimeWheelState {
            hours: PagerState::wheel(),
            minutes: PagerState::wheel(),
            halves: PagerState::wheel(),
            now: Rc::default(),
        }
    }
}

impl TimeWheelState {
    /// Puts the wheels in their places at once: for another time than they were turned to.
    pub fn rest(&self) {
        for wheel in [&self.hours, &self.minutes, &self.halves] {
            wheel.rest();
        }
    }
}

/// A time chosen by turning an hour wheel and a minute wheel, and one for am and pm on a
/// twelve-hour clock. For where typing is done on the screen: with a keyboard, a field a
/// time is typed in is quicker.
///
/// The time changes as a wheel turns. Hours and minutes go round without end, and neither
/// moves the other, but past noon and midnight am and pm follow.
#[derive(Clone, IntoElement)]
pub struct TimeWheel {
    id: SharedString,
    time: Time,
    state: TimeWheelState,
    clock: CalendarClock,
    every: i8,
    ring: Option<Ring>,
    on_change: Option<OnChange>,
}

/// One of its wheels.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Hour,
    Minute,
    Half,
}

/// The minute `on` rows from `minute`, where there's one `every` so many. One that isn't
/// on a row, such as 9:32 of every five, has a row of its own until it's turned from.
fn minute_on(minute: i8, on: i32, every: i8) -> i8 {
    let (minute, every) = (i32::from(minute), i32::from(every));
    let row = match on {
        0 => return minute as i8,
        _ if minute % every != 0 && on < 0 => minute / every + 1 + on,
        _ => minute / every + on,
    };
    (row * every).rem_euclid(60) as i8
}

impl TimeWheel {
    /// Wheels called `id` at `time`, turned as far as `state` says.
    pub fn new(id: impl Into<SharedString>, time: Time, state: &TimeWheelState) -> Self {
        TimeWheel {
            id: id.into(),
            time,
            state: state.clone(),
            clock: CalendarClock::default(),
            every: 1,
            ring: None,
            on_change: None,
        }
    }

    /// How the time's written.
    pub fn clock(mut self, clock: CalendarClock) -> Self {
        self.clock = clock;
        self
    }

    /// How many minutes there are from one row to the next, which goes into an hour evenly.
    pub fn every(mut self, minutes: i8) -> Self {
        self.every = minutes.clamp(1, 30);
        self
    }

    /// The window's focus ring, round the wheel that has the keyboard.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// What turning a wheel does, given the time it's turned to.
    pub fn on_change(mut self, handler: impl Fn(&Time, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }

    fn wheel(&self, part: Part) -> &PagerState {
        match part {
            Part::Hour => &self.state.hours,
            Part::Minute => &self.state.minutes,
            Part::Half => &self.state.halves,
        }
    }

    /// `time` with `part` turned `on` by so many rows.
    fn turned(&self, time: Time, part: Part, on: i32) -> Time {
        let (hour, minute) = (time.hour(), time.minute());
        let (hour, minute) = match part {
            Part::Hour => ((i32::from(hour) + on).rem_euclid(24) as i8, minute),
            Part::Minute => (hour, minute_on(minute, on, self.every)),
            Part::Half => ((hour + 12 * on as i8).rem_euclid(24), minute),
        };
        Time::constant(hour, minute, 0, 0)
    }

    fn words(&self, part: Part, time: Time) -> SharedString {
        match (part, self.clock) {
            (Part::Hour, CalendarClock::TwentyFour) => format!("{:02}", time.hour()).into(),
            (Part::Hour, CalendarClock::Twelve) => {
                CalendarClock::twelve(time.hour()).0.to_string().into()
            }
            (Part::Minute, _) => format!("{:02}", time.minute()).into(),
            (Part::Half, _) => CalendarClock::twelve(time.hour()).1.into(),
        }
    }

    /// Tells the app of `part` turned `on`.
    fn turn(&self, part: Part, on: i32, window: &mut Window, cx: &mut App) {
        // Fingers may turn it twice before it's drawn again.
        let was = self.state.now.get();
        let to = self.turned(was, part, on);
        self.state.now.set(to);
        // Am and pm follow the hours past noon and midnight.
        let half = |time: Time| i32::from(time.hour() >= 12);
        if part == Part::Hour && half(to) != half(was) {
            self.state.halves.slide_through(half(to) - half(was));
        }
        if let Some(on_change) = &self.on_change {
            on_change(&to, window, cx);
        }
    }

    fn part(&self, part: Part, name: &'static str, style: &Style, cx: &App) -> Stateful<Div> {
        let after = self.time.hour() >= 12;
        let this = self.clone();
        Wheel {
            id: format!("{}-{name}", self.id).into(),
            label: match part {
                Part::Hour => "Hour",
                Part::Minute => "Minute",
                Part::Half => "Morning or afternoon",
            },
            state: self.wheel(part),
            // Only am and pm have ends.
            back: (part == Part::Half).then_some(usize::from(after)),
            on: (part == Part::Half).then_some(usize::from(!after)),
            width: 64.,
            words: &|on| self.words(part, self.turned(self.time, part, on)),
            turn: Rc::new(move |on, window, cx| this.turn(part, on, window, cx)),
            ring: self.ring.as_ref(),
        }
        .build(style, cx)
    }

    /// The wheels drawn in `style`.
    pub fn build(self, style: &Style, cx: &App) -> Stateful<Div> {
        self.state.now.set(self.time);
        let twelve = self.clock == CalendarClock::Twelve;
        let selector = self.id.clone();
        wheel::side_by_side(style)
            .id(self.id.clone())
            .debug_selector(move || selector.to_string())
            .child(self.part(Part::Hour, "hour", style, cx))
            .child(self.part(Part::Minute, "minute", style, cx))
            .when(twelve, |wheels| wheels.child(self.part(Part::Half, "half", style, cx)))
    }
}

impl RenderOnce for TimeWheel {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::super::wheel::ROW;
    use super::*;
    use skaera::{Context, Modifiers, Render, TestAppContext, VisualTestContext, div, px};

    struct Alarm {
        time: Time,
        clock: CalendarClock,
        state: TimeWheelState,
    }

    impl Render for Alarm {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let wheel = TimeWheel::new("alarm", self.time, &self.state)
                .clock(self.clock)
                .every(5)
                .on_change(cx.listener(|alarm: &mut Alarm, &time, _, cx| {
                    alarm.time = time;
                    cx.notify();
                }));
            div().w(px(220.)).child(wheel.build(&style, cx))
        }
    }

    fn open(
        cx: &mut TestAppContext,
        time: Time,
        clock: CalendarClock,
    ) -> (skaera::Entity<Alarm>, &mut VisualTestContext) {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
            cx.set_animations_enabled(false);
        });
        let (alarm, window) = cx.add_window_view(|_, _| Alarm {
            time,
            clock,
            state: TimeWheelState::default(),
        });
        window.run_until_parked();
        (alarm, window)
    }

    #[test]
    fn an_odd_minute_is_kept_until_its_turned_from() {
        let row = |minute| [-2, -1, 0, 1, 2].map(|on| minute_on(minute, on, 5));
        assert_eq!(row(30), [20, 25, 30, 35, 40]);
        assert_eq!(row(32), [25, 30, 32, 35, 40]);
        assert_eq!(row(0), [50, 55, 0, 5, 10]);
        assert_eq!(row(58), [50, 55, 58, 0, 5]);
    }

    /// A tap on a row turns to it, and the other wheels stay.
    #[skaera::test]
    fn a_row_is_tapped_to(cx: &mut TestAppContext) {
        let (alarm, window) = open(cx, Time::constant(23, 0, 0, 0), CalendarClock::TwentyFour);
        for (wheel, time) in [("alarm-hour", (0, 0)), ("alarm-minute", (0, 5))] {
            let wheel = window.debug_bounds(wheel).unwrap();
            let next = wheel.center() + skaera::point(px(0.), px(ROW));
            window.simulate_click(next, Modifiers::default());
            window.run_until_parked();
            let time = Time::constant(time.0, time.1, 0, 0);
            assert_eq!(alarm.read_with(window, |alarm, _| alarm.time), time);
        }
    }

    /// A mouse takes hold of a wheel and turns it, and clicks nothing as it lets go.
    #[skaera::test]
    fn a_mouse_pulls_a_wheel_round(cx: &mut TestAppContext) {
        use skaera::MouseButton::Left;
        let (alarm, window) = open(cx, Time::constant(9, 0, 0, 0), CalendarClock::TwentyFour);
        let from = window.debug_bounds("alarm-hour").unwrap().center();
        let none = Modifiers::default();
        crate::motion::freeze_clock(Some(std::time::Instant::now()));
        window.simulate_mouse_move(from, None, none);
        window.simulate_mouse_down(from, Left, none);
        for step in 1..=18 {
            crate::motion::advance(std::time::Duration::from_millis(40));
            let to = from - skaera::point(px(0.), px(4. * step as f32));
            window.simulate_mouse_move(to, Left, none);
        }
        // Held still a moment, it isn't flung.
        crate::motion::advance(std::time::Duration::from_millis(300));
        window.simulate_mouse_up(from - skaera::point(px(0.), px(72.)), Left, none);
        for _ in 0..90 {
            crate::motion::advance(std::time::Duration::from_millis(16));
            window.update(|window, cx| window.run_next_frame(cx));
            window.run_until_parked();
        }
        assert_eq!(alarm.read_with(window, |alarm, _| alarm.time), Time::constant(11, 0, 0, 0));
        // Let go, it goes with the mouse no more.
        window.simulate_mouse_move(from, None, none);
        window.run_until_parked();
        assert_eq!(alarm.read_with(window, |alarm, _| alarm.time), Time::constant(11, 0, 0, 0));
        window.simulate_click(from + skaera::point(px(0.), px(ROW)), none);
        window.run_until_parked();
        crate::motion::freeze_clock(None);
        assert_eq!(alarm.read_with(window, |alarm, _| alarm.time), Time::constant(12, 0, 0, 0));
    }

    /// Past noon the hours take am and pm with them, and those turn only between the two.
    #[skaera::test]
    fn am_and_pm_follow_the_hours(cx: &mut TestAppContext) {
        let (alarm, window) = open(cx, Time::constant(11, 30, 0, 0), CalendarClock::Twelve);
        let half = |window: &mut VisualTestContext| {
            let nodes = window.a11y_tree();
            let half = nodes.iter().find(|node| node.label() == Some("Morning or afternoon"));
            half.and_then(|node| node.value().map(str::to_owned)).unwrap()
        };
        assert_eq!(half(window), "am");
        window.update(|window, _| window.focus_next());
        window.simulate_keystrokes("down");
        window.run_until_parked();
        assert_eq!(alarm.read_with(window, |alarm, _| alarm.time), Time::constant(12, 30, 0, 0));
        assert_eq!(half(window), "pm");
        window.update(|window, _| {
            window.focus_next();
            window.focus_next();
        });
        window.simulate_keystrokes("down");
        window.run_until_parked();
        assert_eq!(alarm.read_with(window, |alarm, _| alarm.time), Time::constant(12, 30, 0, 0));
        window.simulate_keystrokes("up");
        window.run_until_parked();
        assert_eq!(alarm.read_with(window, |alarm, _| alarm.time), Time::constant(0, 30, 0, 0));
    }
}
