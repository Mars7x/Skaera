//! Calendars: [`Calendar`], a month of days to pick one from, and two views of
//! events, [`MonthView`] and [`WeekView`].
//!
//! They draw what they're given and say what was asked for. The app keeps
//! the date (or [`CalendarCursor`]) the keyboard is on and moves the page by
//! moving it: the month or week shown is whatever holds it.
//!
//! An event ([`CalendarEvent`]) has its times on the clock of the time zone
//! being shown, worked out by the app. Its calendar's colour
//! ([`CalendarColour`]) is one of Skaera's accents or any other. Screen
//! readers hear the calendar's name.
//!
//! Only events across whole days are filled bars in a month; a timed one is
//! its title and time in that colour, so a busy month stays quiet to read. In a week
//! each is a block as long as it lasts, on lines an hour apart; one that
//! starts during another is set in over it, clear of its title.

mod layout;
mod month_view;
mod picker;
mod time_wheel;
mod wheel;
#[cfg(test)]
mod tests;
mod week_view;

pub use jiff::civil::{Date, DateTime, Time, Weekday};
pub use month_view::MonthView;
pub use picker::{Calendar, CalendarWheels};
pub use time_wheel::{TimeWheel, TimeWheelState};
pub use week_view::WeekView;

use crate::press::{Fill, press_fill};
use crate::style::{self, Colours, Style, radius, space, text};
use layout::add_days;
use skaera::prelude::*;
use skaera::{
    App, Bounds, Div, FontWeight, Hsla, Pixels, SharedString, Stateful,
    TextOverflow, Window, canvas, div, fill, point, px, rgb,
};
use std::cell::Cell;
use std::rc::Rc;

/// A calendar's colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarColour {
    /// One of Skaera's own ([`style::ACCENTS`], by its place there), in the
    /// shade for the palette. What an app gives calendars it makes.
    Accent(usize),
    /// Any other, 0xRRGGBB: one somebody mixed, or a server's. Drawn as it
    /// is, or where it would be lost against the page, only as much lighter
    /// or darker as it takes to be seen.
    Custom(u32),
}

impl Default for CalendarColour {
    fn default() -> Self {
        CalendarColour::Accent(0)
    }
}

impl CalendarColour {
    /// The colour to draw in `style`, 0xRRGGBB.
    pub fn rgb(self, style: &Style) -> u32 {
        match self {
            CalendarColour::Accent(at) => {
                let family = style::ACCENTS[at.min(style::ACCENTS.len() - 1)];
                if style.light { family.light } else { family.dark }
            }
            CalendarColour::Custom(rgb) => {
                let Colours { main, text, .. } = *Colours::of(style.light);
                // As far from the page as the accents all are (APCA).
                let seen = if style.light { 55. } else { 32. };
                (0..=20)
                    .map(|step| style::blend(rgb, text, step as f32 / 20.))
                    .find(|&shade| style::apca(shade, main).abs() >= seen)
                    .unwrap_or(text)
            }
        }
    }

    /// The one a [`crate::ColourRow`] gave back: an accent if it's one of
    /// `style`'s, else a colour of somebody's own.
    pub fn of(colour: Hsla, style: &Style) -> CalendarColour {
        // To the nearest step: a colour through hue and back is a hair off.
        let colour = skaera::Rgba::from(colour);
        let rgb = [colour.r, colour.g, colour.b]
            .into_iter()
            .fold(0, |rgb, part| (rgb << 8) | (part * 255.).round() as u32);
        (0..style::ACCENTS.len())
            .map(CalendarColour::Accent)
            .find(|accent| accent.rgb(style) == rgb)
            .unwrap_or(CalendarColour::Custom(rgb))
    }

    /// The colour to draw in `style`: a swatch's in a [`crate::ColourRow`].
    pub fn colour(self, style: &Style) -> Hsla {
        rgb(self.rgb(style)).into()
    }

    /// It for an event's words: far enough toward the page's text to read,
    /// and with high contrast all the way. On a month's timed events it's
    /// all there is to say whose they are.
    fn ink(self, style: &Style) -> Hsla {
        let toward = match (style.high_contrast, style.light) {
            (true, _) => return style.text,
            (_, true) => 0.5,
            (_, false) => 0.35,
        };
        crate::motion::mix(self.colour(style), style.text, toward)
    }

    /// It mixed into the page, `share` of the way, for what's behind text.
    /// Mixed rather than see-through, so nothing under it shows.
    fn tint(self, share: f32, style: &Style) -> Hsla {
        let page = Colours::of(style.light).main;
        rgb(style::blend(page, self.rgb(style), share)).into()
    }
}

/// When an event is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventTime {
    /// Whole days, from the first to the last, both included.
    AllDay { first: Date, last: Date },
    /// From one time to another, on the clock of the zone being shown. An
    /// end before its start (an event over the hour clocks go back) is drawn
    /// as short as one can be.
    Timed { start: DateTime, end: DateTime },
}

/// An event, as the calendar views draw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarEvent {
    id: SharedString,
    title: SharedString,
    time: EventTime,
    calendar: SharedString,
    colour: CalendarColour,
    place: Option<SharedString>,
    tentative: bool,
}

impl CalendarEvent {
    /// An event called `title`, its `id` unique among those in the view: a
    /// repeating event's occurrences each need their own.
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        time: EventTime,
    ) -> Self {
        CalendarEvent {
            id: id.into(),
            title: title.into(),
            time,
            calendar: SharedString::default(),
            colour: CalendarColour::default(),
            place: None,
            tentative: false,
        }
    }

    /// The calendar it's in: its name (for screen readers) and colour.
    pub fn calendar(
        mut self,
        name: impl Into<SharedString>,
        colour: CalendarColour,
    ) -> Self {
        self.calendar = name.into();
        self.colour = colour;
        self
    }

    /// Where it is, said after its time where there's room.
    pub fn place(mut self, place: impl Into<SharedString>) -> Self {
        self.place = Some(place.into());
        self
    }

    /// Whether it may not happen (or hasn't been accepted): outlined with
    /// dashes rather than filled.
    pub fn tentative(mut self, tentative: bool) -> Self {
        self.tentative = tentative;
        self
    }

    pub fn id(&self) -> &SharedString {
        &self.id
    }

    /// Its first and last days. One ending at midnight isn't on the day
    /// that starts then.
    pub fn days(&self) -> (Date, Date) {
        match self.time {
            EventTime::AllDay { first, last } => (first, last.max(first)),
            EventTime::Timed { start, end } => {
                let last = if end.time() == Time::midnight() {
                    add_days(end.date(), -1)
                } else {
                    end.date()
                };
                (start.date(), last.max(start.date()))
            }
        }
    }

    /// Whether it's drawn as a bar across days: whole days, or a day long
    /// and more.
    fn is_bar(&self) -> bool {
        match self.time {
            EventTime::AllDay { .. } => true,
            EventTime::Timed { start, end } => start.duration_until(end).as_hours() >= 24,
        }
    }

    /// When it starts, if it has a time.
    fn start(&self) -> Option<DateTime> {
        match self.time {
            EventTime::Timed { start, .. } => Some(start),
            EventTime::AllDay { .. } => None,
        }
    }

    /// Whether it and `other` both have times, and share some.
    fn overlaps(&self, other: &CalendarEvent) -> bool {
        match (self.time, other.time) {
            (EventTime::Timed { start: a, end: b }, EventTime::Timed { start: c, end: d }) => {
                a < d && c < b
            }
            _ => false,
        }
    }

    /// What screen readers call it: "Release check, 10:00 to 11:00, Work,
    /// Room 2".
    fn spoken(&self, clock: CalendarClock) -> String {
        let clock = |at: DateTime| clock.words(at.time());
        let when = match self.time {
            EventTime::AllDay { first, last } if last <= first => "all day".to_owned(),
            EventTime::AllDay { first, last } => {
                format!("{} to {}", spoken_date(first), spoken_date(last))
            }
            EventTime::Timed { start, end } if start.date() == end.date() => {
                format!("{} to {}", clock(start), clock(end))
            }
            EventTime::Timed { start, end } => format!(
                "{} {} to {} {}",
                spoken_date(start.date()),
                clock(start),
                spoken_date(end.date()),
                clock(end)
            ),
        };
        let mut spoken = format!("{}, {when}", self.title);
        let tentative = self.tentative.then(|| SharedString::from("tentative"));
        let calendar = (!self.calendar.is_empty()).then(|| self.calendar.clone());
        for part in [calendar, self.place.clone(), tentative]
            .into_iter()
            .flatten()
        {
            spoken.push_str(", ");
            spoken.push_str(&part);
        }
        spoken
    }
}

/// What the keyboard is on in a day of a [`MonthView`] or [`WeekView`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum CalendarPlace {
    /// The day itself.
    #[default]
    Day,
    /// The event with this id.
    Event(SharedString),
    /// The line saying how many more events the day has.
    More,
}

/// Where the keyboard is in a [`MonthView`] or [`WeekView`], and with it
/// which month or week is shown: a day, and what in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarCursor {
    pub date: Date,
    pub place: CalendarPlace,
}

impl CalendarCursor {
    /// On the day itself.
    pub fn day(date: Date) -> Self {
        CalendarCursor {
            date,
            place: CalendarPlace::Day,
        }
    }

    /// On an event that day.
    pub fn event(date: Date, id: impl Into<SharedString>) -> Self {
        CalendarCursor {
            date,
            place: CalendarPlace::Event(id.into()),
        }
    }

    /// On the day's line saying how many more events it has.
    pub fn more(date: Date) -> Self {
        CalendarCursor {
            date,
            place: CalendarPlace::More,
        }
    }
}

/// What was opened in a [`MonthView`] or [`WeekView`], and where it's drawn
/// in the window: what a popover about it opens from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarOpened {
    pub at: CalendarCursor,
    pub bounds: Bounds<Pixels>,
    /// Whether by the pointer or a finger, rather than a key or a screen
    /// reader.
    pub clicked: bool,
}

/// An empty time clicked in a [`WeekView`], to the half hour, and where that
/// half hour is drawn in the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalendarSlot {
    pub start: DateTime,
    pub bounds: Bounds<Pixels>,
}

/// What moving to a place does.
type OnCursor = Rc<dyn Fn(&CalendarCursor, &mut Window, &mut App)>;
/// What opening one does.
type OnOpened = Rc<dyn Fn(&CalendarOpened, &mut Window, &mut App)>;
/// Where something was last drawn.
type Drawn = Rc<Cell<Bounds<Pixels>>>;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

fn month_name(date: Date) -> &'static str {
    MONTHS[date.month() as usize - 1]
}

fn day_name(day: Weekday) -> &'static str {
    DAYS[day.to_monday_zero_offset() as usize]
}

/// "December 2026".
fn month_title(date: Date) -> String {
    format!("{} {}", month_name(date), date.year())
}

/// "Tuesday, December 22".
fn spoken_date(date: Date) -> String {
    format!(
        "{}, {} {}",
        day_name(date.weekday()),
        month_name(date),
        date.day()
    )
}

/// "Tuesday, December 22, 5 events", with "today" where it is.
fn spoken_day(date: Date, today: Option<Date>, events: usize) -> String {
    let mut spoken = spoken_date(date);
    if today == Some(date) {
        spoken.push_str(", today");
    }
    match events {
        0 => {}
        1 => spoken.push_str(", 1 event"),
        n => spoken.push_str(&format!(", {n} events")),
    }
    spoken
}

/// How times are written: in the hours the calendar's views show, on their
/// events, and by an app beside them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CalendarClock {
    /// "09:30" and "21:00".
    #[default]
    TwentyFour,
    /// "9:30 am" and "9:00 pm".
    Twelve,
}

impl CalendarClock {
    /// `time` in words.
    pub fn words(self, time: Time) -> String {
        let (hour, minute) = (time.hour(), time.minute());
        match self {
            CalendarClock::TwentyFour => format!("{hour:02}:{minute:02}"),
            CalendarClock::Twelve => {
                let (hour, half) = Self::twelve(hour);
                format!("{hour}:{minute:02} {half}")
            }
        }
    }

    /// An hour of the day, as down the side of a week: "09:00" or "9 am".
    fn hour(self, hour: i8) -> String {
        match self {
            CalendarClock::TwentyFour => format!("{hour:02}:00"),
            CalendarClock::Twelve => {
                let (hour, half) = Self::twelve(hour);
                format!("{hour} {half}")
            }
        }
    }

    /// The time now, among the hours: they say which half of the day it is.
    fn now(self, time: Time) -> String {
        match self {
            CalendarClock::TwentyFour => self.words(time),
            CalendarClock::Twelve => {
                format!("{}:{:02}", Self::twelve(time.hour()).0, time.minute())
            }
        }
    }

    fn twelve(hour: i8) -> (i8, &'static str) {
        let half = if hour < 12 { "am" } else { "pm" };
        ((hour + 11) % 12 + 1, half)
    }
}

/// A day's element id, the same in every view.
fn day_id(date: Date) -> SharedString {
    format!("day-{date}").into()
}

/// How tall a line of an event's text is, following the desktop's text size.
fn line() -> f32 {
    f32::from(text::CAPTION.line_px())
}

/// An event one line high: a bar, or a month's timed event.
fn line_height() -> f32 {
    line() + 6.
}

/// How an event is drawn.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    /// Plain until the pointer or the keyboard is on it: a month's timed
    /// event, one line high.
    Line,
    /// Filled, one line high: an event across days.
    Bar,
    /// Filled, one line high, its title alone and cut off where the room
    /// ends: any event in a month's narrow day.
    Chip,
    /// Filled, with room for this many lines, what's under its title among
    /// them: a week's timed event.
    Block(usize),
}

/// An event's element, to be given its place, `lit` when the keyboard is on
/// it: `note` at the end of its line, or under a block's title.
fn event_box(
    event: &CalendarEvent,
    look: Look,
    note: Option<SharedString>,
    lit: bool,
    clock: CalendarClock,
    style: &Style,
) -> Stateful<Div> {
    let tint = |share| event.colour.tint(share, style);
    let (rest, hover) = match (look, event.tentative) {
        (Look::Line, _) => (style.hover.opacity(0.), style.hover),
        (_, true) => (tint(0.), tint(0.14)),
        (_, false) => (tint(0.28), tint(0.4)),
    };
    let outlined = look != Look::Line && (event.tentative || style.high_contrast);
    let lines = match look {
        Look::Block(lines) => lines,
        _ => 1,
    };
    let small = |words: Div| {
        words
            .text_size(text::CAPTION.px())
            .line_height(text::CAPTION.line_px())
    };
    let ink = event.colour.ink(style);
    let chip = look == Look::Chip;
    let title = small(div())
        .font_weight(FontWeight::MEDIUM)
        .text_color(ink)
        .map(|title| match lines > 2 {
            // A long one takes a second line.
            true => title
                .overflow_hidden()
                .line_clamp(2)
                .text_overflow(TextOverflow::Fade),
            false => title.text_fade(),
        })
        .child(event.title.clone());
    let note = note.map(|note| {
        small(div())
            .font_weight(FontWeight::NORMAL)
            .text_color(if style.high_contrast { ink } else { ink.opacity(0.8) })
            .child(note)
    });
    let (under, beside) = match look {
        Look::Block(_) => (note.filter(|_| lines > 1).map(|note| note.text_fade()), None),
        _ => (None, note.map(|note| note.flex_none())),
    };
    let block = matches!(look, Look::Block(_));
    div()
        .id(event.id.clone())
        .aria_label(event.spoken(clock))
        .rounded(px(radius::CONTROL))
        .overflow_hidden()
        .child(press_fill(
            format!("{}-fill", event.id),
            Fill {
                rest: if lit { hover } else { rest },
                hover,
                // A step further from the page than under the pointer.
                pressed: crate::motion::mix(hover, style.text, 0.1),
                radius: radius::CONTROL,
                spring: false,
            },
        ))
        .when(outlined, |element| {
            element.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(radius::CONTROL))
                    .border_1()
                    .border_color(event.colour.colour(style))
                    .when(event.tentative, |line| line.border_dashed()),
            )
        })
        .child(
            div()
                .relative()
                .px(px(if chip { 4. } else { 6. }))
                .map(|row| match block {
                    true => row.py(px(3.)).items_start(),
                    false => row.h_full().items_center(),
                })
                .flex()
                .gap(px(6.))
                .child(div().flex_1().min_w_0().child(title).children(under))
                .children(beside),
        )
}

/// The line saying how many more events a day has.
fn more_box(date: Date, hidden: usize, narrow: bool, lit: bool, style: &Style) -> Stateful<Div> {
    let id = more_id(date);
    div()
        .id(id.clone())
        .role(skaera::Role::Button)
        .aria_label(format!("{hidden} more on {}", spoken_date(date)))
        .child(press_fill(
            format!("{id}-fill"),
            Fill {
                rest: if lit {
                    style.hover
                } else {
                    style.hover.opacity(0.)
                },
                hover: style.hover,
                pressed: style.pressed,
                radius: radius::CONTROL,
                spring: false,
            },
        ))
        .child(
            div()
                .relative()
                .h_full()
                .px(px(6.))
                .flex()
                .flex_col()
                .justify_center()
                .text_size(text::CAPTION.px())
                .line_height(text::CAPTION.line_px())
                .text_color(style.muted)
                .child(div().truncate().map(|more| match narrow {
                    true => more.text_center().child(format!("+{hidden}")),
                    false => more.child(format!("{hidden} more")),
                })),
        )
}

fn more_id(date: Date) -> SharedString {
    format!("more-{date}").into()
}

/// Today's red as words and lines, and as a fill under white ones. It isn't
/// the accent, which is the keyboard's here and may be any colour, nor an
/// error's.
fn today_reds(style: &Style) -> (Hsla, Hsla) {
    let (ink, fill) = match style.light {
        true => (0xc9252d, 0xd12c34),
        false => (0xff5c5c, 0xdb343c),
    };
    (rgb(ink).into(), rgb(fill).into())
}

/// The colour of an ordinary day's number, and a weekend's, which is quieter:
/// quieter still outside the month being shown.
fn plain_day(date: Date, inside: bool, style: &Style) -> Hsla {
    match date.weekday() {
        _ if !inside && !style.high_contrast => style.muted.opacity(0.55),
        _ if !inside => style.muted,
        Weekday::Saturday | Weekday::Sunday => style.muted,
        _ => style.text,
    }
}

/// How a day's number is drawn, the same in every view: red says it's
/// today, a fill says it's the day chosen, and both are both. Gives the
/// fill, if it has one, and the number's colour.
fn day_colours(today: bool, selected: bool, plain: Hsla, style: &Style) -> (Option<Hsla>, Hsla) {
    let (ink, fill) = today_reds(style);
    match (today, selected) {
        (true, true) => (Some(fill), skaera::white()),
        (true, false) => (None, ink),
        (false, true) => (Some(style.text), style.main),
        (false, false) => (None, plain),
    }
}

/// A day's number in a page of them.
fn day_number(
    id: String,
    label: impl Into<SharedString>,
    today: bool,
    selected: bool,
    plain: Hsla,
    style: &Style,
) -> Div {
    let (fill, ink) = day_colours(today, selected, plain, style);
    // Its fill pops in as it's chosen, and its ink fades.
    let filled = crate::motion::reveal_still(
        SharedString::from(format!("{id}-chosen")),
        fill.is_some(),
        div()
            .absolute()
            .inset_0()
            .rounded(px(radius::SMALL))
            .bg(fill.unwrap_or(style.text)),
    )
    .pops();
    div()
        .relative()
        .child(filled)
        .min_w(text::SECONDARY.line_px() + px(8.))
        .px(px(5.))
        .py(px(4.))
        .text_center()
        .whitespace_nowrap()
        .text_size(text::SECONDARY.px())
        .line_height(text::SECONDARY.line_px())
        .font_weight(match today || selected {
            true => FontWeight::SEMIBOLD,
            false => FontWeight::MEDIUM,
        })
        .child(crate::press::ink(id, ink, ink, div().relative().child(label.into())))
}

/// Keeps in `drawn` the part of its (relative) parent that shows.
fn remember(drawn: &Drawn) -> impl IntoElement + use<> {
    let drawn = drawn.clone();
    canvas(
        move |bounds, window, _| drawn.set(bounds.intersect(&window.content_mask().bounds)),
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// `element` moving the cursor to `to` on a click, and opening it too with
/// `open` (or on a double click without). Where it's drawn is kept in
/// `drawn` too, given for what the keyboard is on: a key opens it from there.
fn pressed(
    element: Stateful<Div>,
    to: CalendarCursor,
    open: bool,
    drawn: Option<&Drawn>,
    on_cursor: Option<OnCursor>,
    on_activate: Option<OnOpened>,
) -> Stateful<Div> {
    if on_cursor.is_none() && on_activate.is_none() {
        return element;
    }
    let bounds = drawn.cloned().unwrap_or_default();
    let element = element.child(remember(&bounds));
    let press = Rc::new(
        move |open: bool, clicked: bool, window: &mut Window, cx: &mut App| {
            if let Some(on_cursor) = &on_cursor {
                on_cursor(&to, window, cx);
            }
            if let Some(on_activate) = on_activate.as_ref().filter(|_| open) {
                let opened = CalendarOpened {
                    at: to.clone(),
                    bounds: bounds.get(),
                    clicked,
                };
                on_activate(&opened, window, cx);
            }
        },
    );
    element
        // A screen reader has no second click to open it with.
        .on_a11y_action(skaera::AccessibleAction::Click, {
            let press = press.clone();
            move |_, window, cx| press(true, false, window, cx)
        })
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            press(open || event.click_count() == 2, true, window, cx);
        })
}
