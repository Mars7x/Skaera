//! Where a calendar's days and events go, worked out from dates alone:
//! which weeks a month shows, which row an event across several days takes,
//! and what's left out of a full day. No drawing here, so each case is
//! tested as sums.

use jiff::{
    ToSpan,
    civil::{Date, Weekday},
};
use std::ops::Range;

/// `date` moved by `days`, stopping at the first and last dates there are.
pub(crate) fn add_days(date: Date, days: i32) -> Date {
    date.saturating_add(days.days())
}

/// `date` moved by `months`, keeping its day of the month where the month
/// has it, or its last day (31 January to 28 February).
pub(crate) fn add_months(date: Date, months: i32) -> Date {
    date.saturating_add(months.months())
}

/// How many days `to` is after `from`.
pub(crate) fn days_between(from: Date, to: Date) -> i32 {
    from.duration_until(to).as_hours() as i32 / 24
}

/// The first day of the week holding `date`, for weeks starting on `first`.
pub(crate) fn week_start(date: Date, first: Weekday) -> Date {
    add_days(date, -i32::from(date.weekday().since(first)))
}

/// The first day a page of `month` shows and how many weeks it takes: four
/// (a February starting with the week) to six.
pub(crate) fn month_weeks(month: Date, first: Weekday) -> (Date, usize) {
    let start = week_start(month.first_of_month(), first);
    let days = days_between(start, month.last_of_month()) + 1;
    (start, (days as usize).div_ceil(7))
}

/// An event across days, as a bar in one week (or any run of days).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Bar {
    /// Its index among the events.
    pub event: usize,
    /// The columns it covers.
    pub days: Range<usize>,
    /// Its row, from the top.
    pub lane: usize,
    /// Whether it began before these days, or goes on after them.
    pub before: bool,
    pub after: bool,
}

/// Lays the events given as (index, first day, last day) in rows over
/// `count` days from `start`. Earlier ones go nearer the top, the longer
/// first of two starting together, each in the first row with room.
pub(crate) fn bars(
    events: impl IntoIterator<Item = (usize, Date, Date)>,
    start: Date,
    count: usize,
) -> Vec<Bar> {
    let mut shown: Vec<_> = events
        .into_iter()
        .map(|(event, first, last)| {
            let (first, last) = (days_between(start, first), days_between(start, last));
            (event, first, last.max(first))
        })
        .filter(|&(_, first, last)| last >= 0 && first < count as i32)
        .collect();
    shown.sort_by_key(|&(event, first, last)| (first, -last, event));
    // Each row's first free day.
    let mut rows: Vec<usize> = Vec::new();
    shown
        .into_iter()
        .map(|(event, first, last)| {
            let days = first.max(0) as usize..(last as usize + 1).min(count);
            let lane = rows
                .iter()
                .position(|&free| free <= days.start)
                .unwrap_or_else(|| {
                    rows.push(0);
                    rows.len() - 1
                });
            rows[lane] = days.end;
            Bar {
                event,
                days,
                lane,
                before: first < 0,
                after: last >= count as i32,
            }
        })
        .collect()
}

/// One day's share of a week's rows, once what doesn't fit is left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DaySlots {
    /// Timed events (by their place in the day) and the row each takes.
    pub timed: Vec<(usize, usize)>,
    /// How many of the day's events there's no room for, bars included.
    pub hidden: usize,
}

/// Fits `bars`, and the `timed` number of events under them each day, into
/// `rows` rows. Where a day has more, its last row is left for saying how
/// many. Returns whether each bar shows, and each day's slots.
pub(crate) fn fit(bars: &[Bar], timed: &[usize], rows: usize) -> (Vec<bool>, Vec<DaySlots>) {
    let rows = rows.max(1);
    let over: Vec<bool> = (0..timed.len())
        .map(|day| {
            let lanes: Vec<usize> = on_day(bars, day).map(|(_, bar)| bar.lane + 1).collect();
            let need = lanes.iter().copied().max().unwrap_or(0);
            need.max(lanes.len() + timed[day]) > rows
        })
        .collect();
    let shown: Vec<bool> = bars
        .iter()
        .map(|bar| {
            bar.lane + 1 < rows || (bar.lane < rows && !bar.days.clone().any(|day| over[day]))
        })
        .collect();
    let slots = timed
        .iter()
        .enumerate()
        .map(|(day, &count)| {
            let missing = on_day(bars, day).filter(|(at, _)| !shown[*at]).count();
            let room = if over[day] || missing > 0 {
                rows - 1
            } else {
                rows
            };
            let free = (0..room)
                .filter(|&row| !on_day(bars, day).any(|(at, bar)| shown[at] && bar.lane == row));
            let timed: Vec<_> = (0..count).zip(free).collect();
            DaySlots {
                hidden: missing + count - timed.len(),
                timed,
            }
        })
        .collect();
    (shown, slots)
}

/// The bars covering `day`, with their indices.
pub(crate) fn on_day(bars: &[Bar], day: usize) -> impl Iterator<Item = (usize, &Bar)> {
    bars.iter()
        .enumerate()
        .filter(move |(_, bar)| bar.days.contains(&day))
}

/// Where a timed event goes across its day's column: set in by `level`
/// steps, over the events it starts during, and sharing the width left with
/// the `of` events starting about when it does, `nth` among them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Across {
    pub level: usize,
    pub nth: usize,
    pub of: usize,
}

/// Events starting less than this many minutes apart sit side by side, as
/// one over the other would cover its title.
const TOGETHER: i32 = 30;

/// Places one day's timed events, given as the minutes each is drawn from
/// and to, in order of their start.
pub(crate) fn cascade(events: &[(i32, i32)]) -> Vec<Across> {
    let mut placed: Vec<Across> = Vec::with_capacity(events.len());
    let mut from = 0;
    while from < events.len() {
        // The run that starts together, each next to the one before.
        let run = 1 + events[from..]
            .windows(2)
            .take_while(|pair| pair[1].0 - pair[0].0 < TOGETHER)
            .count();
        let run = from..from + run;
        let start = events[from].0;
        let under = (0..from).filter(|&at| events[at].1 > start);
        let level = under.map(|at| placed[at].level + 1).max().unwrap_or(0);
        // When each place across is free again.
        let mut free: Vec<i32> = Vec::new();
        for &(start, end) in &events[run.clone()] {
            let nth = free.iter().position(|&free| free <= start);
            let nth = nth.unwrap_or_else(|| {
                free.push(0);
                free.len() - 1
            });
            free[nth] = end;
            placed.push(Across { level, nth, of: 0 });
        }
        for across in &mut placed[run.clone()] {
            across.of = free.len();
        }
        from = run.end;
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn a_month_shows_whole_weeks() {
        let monday = Weekday::Monday;
        assert_eq!(
            month_weeks(date(2026, 12, 21), monday),
            (date(2026, 11, 30), 5)
        );
        // Four weeks exactly, and six.
        assert_eq!(
            month_weeks(date(2027, 2, 9), monday),
            (date(2027, 2, 1), 4)
        );
        assert_eq!(
            month_weeks(date(2026, 8, 1), monday),
            (date(2026, 7, 27), 6)
        );
        // Weeks from Sunday start a day sooner.
        assert_eq!(
            month_weeks(date(2026, 12, 1), Weekday::Sunday),
            (date(2026, 11, 29), 5)
        );
    }

    #[test]
    fn moving_by_month_keeps_to_the_months_days() {
        assert_eq!(add_months(date(2027, 1, 31), 1), date(2027, 2, 28));
        assert_eq!(add_months(date(2028, 1, 31), 1), date(2028, 2, 29));
        assert_eq!(add_months(date(2028, 2, 29), 12), date(2029, 2, 28));
        assert_eq!(add_days(Date::MAX, 1), Date::MAX);
        assert_eq!(days_between(date(2026, 12, 31), date(2027, 1, 1)), 1);
    }

    #[test]
    fn bars_take_the_first_row_with_room() {
        let start = date(2026, 12, 21);
        let day = |n| add_days(start, n);
        let laid = bars(
            [
                (0, day(3), day(3)),
                (1, day(-2), day(1)),
                (2, day(1), day(9)),
                (3, day(20), day(21)),
            ],
            start,
            7,
        );
        let of = |event| laid.iter().find(|bar| bar.event == event).unwrap();
        assert_eq!(laid.len(), 3);
        assert_eq!((of(1).days.clone(), of(1).lane), (0..2, 0));
        assert!(of(1).before && !of(1).after);
        assert_eq!((of(2).days.clone(), of(2).lane), (1..7, 1));
        assert!(!of(2).before && of(2).after);
        // Room again over the second, once the first has ended.
        assert_eq!((of(0).days.clone(), of(0).lane), (3..4, 0));
    }

    #[test]
    fn a_full_day_says_how_many_more() {
        let bar = |days, lane| Bar {
            event: 0,
            days,
            lane,
            before: false,
            after: false,
        };
        // Everything fits, timed events filling the rows bars leave.
        let (shown, days) = fit(&[bar(0..2, 0), bar(1..2, 1)], &[2, 1], 3);
        assert_eq!(shown, [true, true]);
        assert_eq!(days[0].timed, [(0, 1), (1, 2)]);
        assert_eq!(days[1].timed, [(0, 2)]);
        assert_eq!((days[0].hidden, days[1].hidden), (0, 0));
        // One too many: the last row is given up to the count.
        let (_, days) = fit(&[bar(0..1, 0)], &[3], 3);
        assert_eq!((days[0].timed.len(), days[0].hidden), (1, 2));
        // A bar with no room on one day is left out, and counted, on all.
        let (shown, days) = fit(&[bar(0..2, 0), bar(0..2, 1)], &[1, 0], 2);
        assert_eq!(shown, [true, false]);
        assert_eq!((days[0].hidden, days[1].hidden), (2, 1));
        // Even one row says how many.
        let (shown, days) = fit(&[bar(0..1, 0)], &[1], 0);
        assert_eq!((shown[0], days[0].hidden), (false, 2));
    }

    #[test]
    fn later_events_are_set_in_over_the_ones_they_start_during() {
        let hours = |events: &[(f32, f32)]| {
            let minutes = events.iter().map(|&(from, to)| {
                ((from * 60.) as i32, (to * 60.) as i32)
            });
            let placed = cascade(&minutes.collect::<Vec<_>>());
            let placed = placed.iter().map(|at| (at.level, at.nth, at.of));
            placed.collect::<Vec<_>>()
        };
        assert_eq!(hours(&[]), []);
        // One after another, touching: none is over another.
        assert_eq!(hours(&[(9., 10.), (10., 11.)]), [(0, 0, 1), (0, 0, 1)]);
        // Each during the one before.
        assert_eq!(
            hours(&[(9.5, 11.5), (10., 11.), (10.5, 12.)]),
            [(0, 0, 1), (1, 0, 1), (2, 0, 1)]
        );
        // Back a step once the one between has ended.
        assert_eq!(
            hours(&[(10., 13.), (10.5, 11.), (11., 12.)]),
            [(0, 0, 1), (1, 0, 1), (1, 0, 1)]
        );
        // Together, they share the width; what's later goes over both.
        assert_eq!(
            hours(&[(9., 11.), (9.25, 10.), (10., 11.)]),
            [(0, 0, 2), (0, 1, 2), (1, 0, 1)]
        );
        // A run of short ones takes up the places left free.
        assert_eq!(
            hours(&[(9., 9.25), (9.25, 9.75), (9.5, 10.)]),
            [(0, 0, 2), (0, 0, 2), (0, 1, 2)]
        );
    }
}
