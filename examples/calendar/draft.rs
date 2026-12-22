//! An event being added or changed: what's typed so far, and whether it
//! makes sense yet.

use crate::data::{Entry, clock, parse_time};
use skaera::widgets::calendar::{Date, DateTime};
use skaera::widgets::{EventTime, TextInput};
use skaera::{App, Entity, SharedString, prelude::*};

pub struct Draft {
    /// The event being changed; none for a new one.
    pub id: Option<usize>,
    pub title: Entity<TextInput>,
    pub place: Entity<TextInput>,
    pub from: Entity<TextInput>,
    pub to: Entity<TextInput>,
    pub first: Date,
    pub last: Date,
    pub all_day: bool,
    pub calendar: usize,
    pub alert: usize,
}

fn field(text: impl Into<SharedString>, hint: &'static str, label: &'static str, cx: &mut App) -> Entity<TextInput> {
    let text = text.into();
    cx.new(|cx| TextInput::new(text, hint, cx).label(label))
}

impl Draft {
    /// A new event, an hour from `start`.
    pub fn new(start: DateTime, calendar: usize, cx: &mut App) -> Self {
        let end = start.saturating_add(jiff::Span::new().hours(1));
        Draft {
            id: None,
            title: field("", "New event", "Title", cx),
            place: field("", "Where it is", "Location", cx),
            from: field(clock(start), "09:00", "Start time", cx),
            to: field(clock(end), "10:00", "End time", cx),
            first: start.date(),
            last: end.date(),
            all_day: false,
            calendar,
            alert: 0,
        }
    }

    pub fn of(entry: &Entry, cx: &mut App) -> Self {
        // Were it to have times, office hours do to start from.
        let nine = |date: Date| date.at(9, 0, 0, 0);
        let (start, end) = match entry.time {
            EventTime::Timed { start, end } => (start, end),
            EventTime::AllDay { first, last } => {
                (nine(first), last.at(10, 0, 0, 0))
            }
        };
        Draft {
            id: Some(entry.id),
            title: field(entry.title.clone(), "New event", "Title", cx),
            place: field(entry.place.clone(), "Where it is", "Location", cx),
            from: field(clock(start), "09:00", "Start time", cx),
            to: field(clock(end), "10:00", "End time", cx),
            first: start.date(),
            last: end.date(),
            all_day: matches!(entry.time, EventTime::AllDay { .. }),
            calendar: entry.calendar,
            alert: entry.alert,
        }
    }

    /// The same so far in fields of its own, to carry on with elsewhere
    /// while the first fades out.
    pub fn again(&self, cx: &mut App) -> Self {
        let text = |field: &Entity<TextInput>, cx: &App| field.read(cx).text().to_owned();
        let (title, place) = (text(&self.title, cx), text(&self.place, cx));
        let (from, to) = (text(&self.from, cx), text(&self.to, cx));
        Draft {
            title: field(title, "New event", "Title", cx),
            place: field(place, "Where it is", "Location", cx),
            from: field(from, "09:00", "Start time", cx),
            to: field(to, "10:00", "End time", cx),
            ..*self
        }
    }

    /// Moves the day it starts, and with it the day it ends.
    pub fn start_on(&mut self, date: Date) {
        let long = self.first.duration_until(self.last);
        self.first = date;
        self.last = date.saturating_add(long);
    }

    /// What it's called: "New event" until it has a title.
    pub fn name(&self, cx: &App) -> SharedString {
        match self.title.read(cx).text().trim() {
            "" => "New event".into(),
            title => title.to_owned().into(),
        }
    }

    /// When it is, or what's wrong with that.
    pub fn time(&self, cx: &App) -> Result<EventTime, &'static str> {
        const BACKWARDS: &str = "It ends before it starts";
        if self.all_day {
            let (first, last) = (self.first, self.last);
            return match first <= last {
                true => Ok(EventTime::AllDay { first, last }),
                false => Err(BACKWARDS),
            };
        }
        let time = |field: &Entity<TextInput>| parse_time(field.read(cx).text());
        let (Some(from), Some(to)) = (time(&self.from), time(&self.to)) else {
            return Err("Write a time as 09:30");
        };
        let (start, end) = (self.first.to_datetime(from), self.last.to_datetime(to));
        match start <= end {
            true => Ok(EventTime::Timed { start, end }),
            false => Err(BACKWARDS),
        }
    }
}
