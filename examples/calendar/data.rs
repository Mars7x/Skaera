//! The made-up December: its calendars and events, held in memory, and the
//! sums the window does on them.

use skaera::SharedString;
use skaera::widgets::calendar::{Date, DateTime, Time};
use skaera::widgets::{CalendarColour, CalendarEvent, EventTime};

/// A calendar: its events are given its name and colour as they're drawn.
#[derive(Clone, PartialEq, Eq)]
pub struct Source {
    pub name: &'static str,
    pub colour: CalendarColour,
    pub shown: bool,
    /// Whether its events are ours to change.
    pub own: bool,
}

pub fn sources() -> Vec<Source> {
    let source = |name, accent, own| Source {
        name,
        colour: CalendarColour::Accent(accent),
        shown: true,
        own,
    };
    vec![
        source("Home", 8, true),
        source("Work", 0, true),
        source("Family", 3, true),
        source("Training", 5, true),
        source("UK holidays", 9, false),
    ]
}
pub const HOME: usize = 0;
const WORK: usize = 1;
const FAMILY: usize = 2;
const TRAINING: usize = 3;
const HOLIDAYS: usize = 4;

/// When to be told of an event, the first being never.
pub const ALERTS: [&str; 5] = [
    "None",
    "When it starts",
    "10 minutes before",
    "1 hour before",
    "1 day before",
];

/// An event. No place or notes are empty ones.
#[derive(Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: usize,
    pub calendar: usize,
    pub title: SharedString,
    pub time: EventTime,
    pub place: SharedString,
    pub notes: SharedString,
    pub alert: usize,
    pub tentative: bool,
}

impl Entry {
    /// As the calendar widgets draw it, in its calendar's colours.
    pub fn event(&self, sources: &[Source]) -> CalendarEvent {
        let source = &sources[self.calendar];
        let event = CalendarEvent::new(self.id.to_string(), self.title.clone(), self.time)
            .calendar(source.name, source.colour)
            .tentative(self.tentative);
        match self.place.is_empty() {
            true => event,
            false => event.place(self.place.clone()),
        }
    }

    /// Its first and last days.
    pub fn days(&self) -> (Date, Date) {
        CalendarEvent::new("", "", self.time).days()
    }

    /// Whether `words` are in its title or place, in any case.
    pub fn matches(&self, words: &str) -> bool {
        let words = words.to_lowercase();
        [&self.title, &self.place]
            .iter()
            .any(|text| text.to_lowercase().contains(&words))
    }

    /// Its order in a day: whole days first, then by when it starts.
    pub fn order(&self) -> (Option<DateTime>, usize) {
        match self.time {
            EventTime::AllDay { .. } => (None, self.id),
            EventTime::Timed { start, .. } => (Some(start), self.id),
        }
    }
}

/// `entries` by day, from `from` for `days` days: each on its first day, or
/// on `from` if it had begun by then.
pub fn agenda<'a>(
    entries: impl Iterator<Item = &'a Entry>,
    from: Date,
    days: i32,
) -> Vec<(Date, Vec<&'a Entry>)> {
    let until = from.saturating_add(jiff::Span::new().days(days));
    let mut listed: Vec<_> = entries
        .filter(|entry| entry.days().1 >= from && entry.days().0 < until)
        .map(|entry| (entry.days().0.max(from), entry))
        .collect();
    listed.sort_by_key(|(day, entry)| (*day, entry.order()));
    let mut agenda: Vec<(Date, Vec<&Entry>)> = Vec::new();
    for (day, entry) in listed {
        match agenda.last_mut() {
            Some((last, entries)) if *last == day => entries.push(entry),
            _ => agenda.push((day, vec![entry])),
        }
    }
    agenda
}

/// A time as people write one: "9", "9:30", "09.30", "0930".
pub fn parse_time(text: &str) -> Option<Time> {
    let text = text.trim();
    let (hour, minute) = match text.split_once([':', '.']) {
        Some((hour, minute)) if minute.len() == 2 => (hour, minute),
        Some(_) => return None,
        None if text.len() > 2 && text.is_ascii() => text.split_at(text.len() - 2),
        None => (text, "0"),
    };
    let number = |digits: &str| {
        let plain = digits.bytes().all(|digit| digit.is_ascii_digit());
        plain.then(|| digits.parse().ok()).flatten()
    };
    Time::new(number(hour)?, number(minute)?, 0, 0).ok()
}

pub fn clock(time: DateTime) -> String {
    time.strftime("%H:%M").to_string()
}

pub fn date(month: i8, day: i8) -> Date {
    Date::constant(if month == 1 { 2027 } else { 2026 }, month, day)
}

pub fn entries() -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut add = |calendar, title: &'static str, time, place: &'static str| {
        entries.push(Entry {
            id: entries.len(),
            calendar,
            title: title.into(),
            time,
            place: place.into(),
            notes: SharedString::default(),
            alert: 0,
            tentative: title == "Team drinks",
        });
    };
    let days = |first, last| EventTime::AllDay { first, last };
    // On a day in December, from one time to another (hours, minutes).
    let at = |day: i8, from: (i8, i8), to: (i8, i8)| EventTime::Timed {
        start: date(12, day).at(from.0, from.1, 0, 0),
        end: date(12, day).at(to.0, to.1, 0, 0),
    };
    for day in [1, 2, 3, 8, 9, 14, 16, 21, 22, 23] {
        add(WORK, "Stand-up", at(day, (9, 0), (9, 30)), "");
    }
    add(WORK, "Offsite in Leeds", days(date(12, 8), date(12, 10)), "");
    add(FAMILY, "Nadia visiting", days(date(12, 21), date(12, 23)), "");
    add(WORK, "Office closed", days(date(12, 24), date(12, 24)), "");
    add(HOLIDAYS, "Christmas Day", days(date(12, 25), date(12, 25)), "");
    add(HOLIDAYS, "Boxing Day", days(date(12, 26), date(12, 26)), "");
    add(HOME, "Annual leave", days(date(12, 28), date(12, 31)), "");
    add(HOLIDAYS, "New Year’s Day", days(date(1, 1), date(1, 1)), "");

    add(WORK, "Hiring sync", at(2, (14, 0), (15, 0)), "");
    add(TRAINING, "Swim", at(3, (12, 30), (13, 30)), "Lido");
    add(HOME, "Haircut", at(4, (17, 0), (18, 0)), "");
    add(HOME, "Parcel due", at(8, (11, 0), (12, 0)), "");
    add(FAMILY, "Parents’ evening", at(10, (18, 0), (19, 0)), "");
    add(TRAINING, "Long run", at(12, (10, 0), (12, 0)), "");
    add(WORK, "Demo day", at(15, (15, 0), (16, 0)), "");
    add(TRAINING, "Swim", at(16, (12, 30), (13, 30)), "Lido");
    add(WORK, "Retro", at(18, (16, 0), (17, 0)), "");
    add(HOME, "Cinema", at(18, (20, 0), (22, 0)), "");
    add(FAMILY, "Tree shopping", at(19, (11, 0), (12, 0)), "");

    add(WORK, "Roadmap review", at(21, (10, 0), (11, 30)), "Room 1");
    add(HOME, "Call the dentist", at(21, (10, 30), (11, 0)), "");
    add(WORK, "1:1 with Priya", at(21, (11, 0), (12, 0)), "Room 2");
    add(FAMILY, "Lunch with Nadia", at(21, (13, 0), (14, 0)), "Towpath");
    add(TRAINING, "Climbing", at(21, (17, 30), (18, 30)), "The Arch");
    add(WORK, "Design critique", at(22, (9, 30), (11, 30)), "Studio");
    add(WORK, "Release check", at(22, (10, 0), (11, 0)), "Online");
    add(HOME, "Boiler service", at(22, (10, 30), (12, 0)), "Kitchen");
    add(WORK, "Planning 2027", at(22, (14, 0), (15, 0)), "Room 4");
    add(TRAINING, "Swim", at(23, (12, 30), (13, 30)), "Lido");
    add(FAMILY, "Food shop", at(23, (15, 0), (16, 30)), "");
    add(WORK, "Team drinks", at(23, (16, 0), (18, 0)), "The Eagle");
    add(FAMILY, "Collect the turkey", at(24, (11, 0), (12, 0)), "Market");
    add(FAMILY, "Carol service", at(24, (18, 0), (19, 30)), "St Mark’s");
    add(FAMILY, "Christmas lunch", at(25, (13, 0), (16, 0)), "Mum’s");
    add(TRAINING, "Long run", at(26, (10, 0), (12, 0)), "Canal");
    add(HOME, "Film at the Rio", at(27, (15, 0), (16, 30)), "Screen 1");
    add(HOME, "Optician", at(29, (10, 30), (11, 0)), "");
    add(FAMILY, "New Year’s Eve", at(31, (20, 0), (23, 59)), "");

    if let Some(critique) = entries.iter_mut().find(|entry| entry.title == "Design critique") {
        critique.notes =
            "Bring the two booking flows. Sam presents first, then open discussion.".into();
        critique.alert = 2;
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_as_people_write_them() {
        let time = |hour, minute| Some(Time::constant(hour, minute, 0, 0));
        for text in ["9:30", "09:30", " 9.30 ", "0930", "930"] {
            assert_eq!(parse_time(text), time(9, 30), "{text}");
        }
        assert_eq!(parse_time("9"), time(9, 0));
        assert_eq!(parse_time("23"), time(23, 0));
        for text in ["", "24", "9:3", "9:60", "noon", "-9:30", "+9", "9:30 pm", "９:30"] {
            assert_eq!(parse_time(text), None, "{text}");
        }
    }

    #[test]
    fn an_agenda_has_each_event_once_and_whats_under_way_first() {
        let entries = entries();
        let titles = |day: &(Date, Vec<&Entry>)| {
            let titles = day.1.iter().map(|entry| entry.title.to_string());
            titles.collect::<Vec<_>>()
        };
        // From the middle of a visit: it's on the first day listed.
        let listed = agenda(entries.iter(), date(12, 22), 3);
        let days: Vec<Date> = listed.iter().map(|(day, _)| *day).collect();
        assert_eq!(days, [date(12, 22), date(12, 23), date(12, 24)]);
        assert_eq!(titles(&listed[0])[..2], ["Nadia visiting", "Stand-up"]);
        assert_eq!(
            titles(&listed[1]),
            ["Stand-up", "Swim", "Food shop", "Team drinks"]
        );
        // Days with nothing on aren't listed.
        let listed = agenda(entries.iter(), date(12, 4), 5);
        assert_eq!(listed.len(), 2);
    }
}
