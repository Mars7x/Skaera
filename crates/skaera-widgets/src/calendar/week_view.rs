//! Days of events side by side: [`WeekView`].

use super::layout::{Across, Bar, bars, cascade, days_between, on_day};
use super::*;
use crate::collections::{ScrollBar, ScrolledWindow, reveal};
use crate::focus::Ring;
use crate::island::island;
use crate::motion::Places;
use crate::navigation::{PagerState, floating};
use skaera::{Axis, DefiniteLength, ElementId, FocusHandle, Role, ScrollHandle, kept, relative};
use std::cell::OnceCell;

/// A week (or fewer days) on lines an hour apart, each event a block from
/// when it starts to when it ends, and those across whole days bars over the
/// columns. An event that starts during another is set in over it, clear of
/// its title; ones starting together share the width. Today's column has a
/// line at the time now.
///
/// One Tab stop. Up and Down go through a day's events, from its heading;
/// Left and Right to the event nearest the same time in the day beside it
/// (its heading, if it has none); Home and End to the day's first and last;
/// Page Up and Page Down by week. Enter opens an event, or the day on its
/// heading. Screen readers hear a list for each day, each event saying when
/// it overlaps others.
///
/// The whole day scrolls: [`WeekView::scroll_to`] sets where it starts. With
/// [`WeekView::scrolling`] the days go on without end sideways too, under
/// hours that stay where they are.
#[derive(IntoElement)]
pub struct WeekView {
    id: SharedString,
    first: Date,
    days: usize,
    events: Rc<[CalendarEvent]>,
    cursor: CalendarCursor,
    now: Option<DateTime>,
    clock: CalendarClock,
    scroll: ScrollHandle,
    bar: ScrollBar,
    focus: Option<FocusHandle>,
    ring: Option<Ring>,
    on_cursor: Option<OnCursor>,
    on_activate: Option<OnOpened>,
    on_create: Option<OnSlot>,
    adding: Option<CalendarEvent>,
    scrolling: Option<Scrolling>,
    room_below: f32,
    /// Where what the keyboard is on is drawn.
    drawn: Drawn,
}

/// Days with no end: where they've got to.
struct Scrolling {
    state: PagerState,
    on_turn: Rc<dyn Fn(&i32, &mut Window, &mut App)>,
}

/// What a click on an empty time does.
type OnSlot = Rc<dyn Fn(&CalendarSlot, &mut Window, &mut App)>;

/// Half the room between one column and the next.
const GUTTER: f32 = 2.;
/// The line down a day's left edge, which a block's clear edge stops short of.
const LINE: f32 = 1.;
/// Between one all-day event and the next under it.
const GAP: f32 = 4.;
/// The page's edge round a block.
const HALO: f32 = 2.;
/// How far an event is set in over the one it starts during, and the most
/// times over: past that there'd be no width left for a title.
const STEP: f32 = 14.;
const STEPS: usize = 4;
/// The least time an event is drawn as taking: a line of text's worth.
const LEAST: i32 = 30;
const DAY: i32 = 24 * 60;
/// The most days whose headings are whole dates.
const FEW: usize = 3;
/// Room after the last column, so its events clear the page's edge. The
/// hours' lines run on through it.
const END: f32 = 8.;
/// The least of an event across days that's in sight as it comes and goes:
/// room for its mark.
const SLIVER: f32 = 28.;

/// How tall an hour is: 48 points, or more with larger text, so half an hour
/// always has room for a line.
fn hour() -> f32 {
    (line_height() * 2. + 4.).max(48.)
}

/// How wide the hours are, beside the first column.
fn hours_width() -> f32 {
    (line() * 3.5).max(56.)
}

/// How far down a day `minutes` past midnight is.
fn down(minutes: i32) -> f32 {
    minutes as f32 / 60. * hour()
}

fn minutes(time: Time) -> i32 {
    i32::from(time.hour()) * 60 + i32::from(time.minute())
}

/// A timed event's share of a day, in minutes from midnight, as it's drawn.
struct Span {
    event: usize,
    from: i32,
    to: i32,
    across: Across,
}

/// The timed `events` on `date`, in order. One going past midnight is on
/// both its days.
fn spans(events: &[CalendarEvent], date: Date) -> Vec<Span> {
    let midnight = date.at(0, 0, 0, 0);
    let mut spans: Vec<Span> = events
        .iter()
        .enumerate()
        .filter(|(_, event)| !event.is_bar())
        .filter_map(|(at, event)| {
            let EventTime::Timed { start, end } = event.time else {
                return None;
            };
            let (first, last) = event.days();
            if !(first..=last).contains(&date) {
                return None;
            }
            let past = |time: DateTime| midnight.duration_until(time).as_mins() as i32;
            // The last half hour's start, for one starting after it.
            let from = past(start).clamp(0, DAY - LEAST);
            Some(Span {
                event: at,
                from,
                to: past(end).min(DAY).max(from + LEAST),
                across: Across::default(),
            })
        })
        .collect();
    // The longer first of two starting together, so it's the one under.
    spans.sort_by_key(|span| (span.from, -span.to));
    let drawn: Vec<_> = spans.iter().map(|span| (span.from, span.to)).collect();
    for (span, across) in spans.iter_mut().zip(cascade(&drawn)) {
        span.across = across;
    }
    spans
}

/// What each day holds, as indices into the events.
struct Days {
    bars: Vec<Bar>,
    events: Rc<[CalendarEvent]>,
    first: Date,
    count: usize,
    /// Each day's timed ones, worked out when they're first asked for.
    timed: OnceCell<Vec<Vec<Span>>>,
}

impl Days {
    fn new(events: &Rc<[CalendarEvent]>, first: Date, count: usize) -> Days {
        let across = events.iter().enumerate().filter(|(_, event)| event.is_bar());
        let across = across.map(|(at, event)| {
            let (first, last) = event.days();
            (at, first, last)
        });
        let mut bars = bars(across, first, count);
        bars.sort_by_key(|bar| bar.lane);
        Days {
            bars,
            events: events.clone(),
            first,
            count,
            timed: OnceCell::new(),
        }
    }

    fn timed(&self, day: usize) -> &[Span] {
        let on = |day: usize| spans(&self.events, add_days(self.first, day as i32));
        &self.timed.get_or_init(|| (0..self.count).map(on).collect())[day]
    }

    fn count(&self, day: usize) -> usize {
        on_day(&self.bars, day).count() + self.timed(day).len()
    }

    /// A day's stops for the keyboard, each event by its index: its
    /// heading, its all-day events, then the timed ones.
    fn stops(&self, day: usize) -> Vec<Option<usize>> {
        let bars = on_day(&self.bars, day).map(|(_, bar)| Some(bar.event));
        let timed = self.timed(day).iter().map(|span| Some(span.event));
        std::iter::once(None).chain(bars).chain(timed).collect()
    }
}

/// Where a key takes `cursor`, among `days` shown from `first`: `None` for a
/// key that isn't the view's, or an arrow with nothing further that way.
fn key_to(
    days: &Days,
    events: &[CalendarEvent],
    key: &str,
    cursor: &CalendarCursor,
    first: Date,
) -> Option<CalendarCursor> {
    let count = days.count as i32;
    let day = days_between(first, cursor.date);
    let on = |date: Date, stop: Option<usize>| match stop {
        Some(event) => CalendarCursor::event(date, events[event].id.clone()),
        None => CalendarCursor::day(date),
    };
    let by = |by: i32| add_days(cursor.date, by);
    // Of a day that isn't shown (as the week turns), what starts then.
    let stops_on = |day: i32| match (0..count).contains(&day) {
        true => days.stops(day as usize),
        false => {
            let date = add_days(first, day);
            let starts = |event: &CalendarEvent| event.start().is_some_and(|at| at.date() == date);
            let there = (0..events.len()).filter(|&at| starts(&events[at]));
            std::iter::once(None).chain(there.map(Some)).collect()
        }
    };
    let stops = stops_on(day);
    let at = stops
        .iter()
        .position(|&stop| on(cursor.date, stop) == *cursor)
        .unwrap_or(0);
    let last = stops.len() - 1;
    match key {
        "up" if at > 0 => Some(on(cursor.date, stops[at - 1])),
        "down" if at < last => Some(on(cursor.date, stops[at + 1])),
        "home" => Some(on(cursor.date, stops[1.min(last)])),
        "end" => Some(on(cursor.date, stops[last])),
        // Back to the day, as in a month.
        "escape" if at > 0 => Some(CalendarCursor::day(cursor.date)),
        "pageup" => Some(CalendarCursor::day(by(-count))),
        "pagedown" => Some(CalendarCursor::day(by(count))),
        "left" | "right" => {
            let step = if key == "left" { -1 } else { 1 };
            let beside = stops_on(day + step);
            let time = |stop: Option<usize>| Some(events[stop?].start()?.time());
            let nearest = time(stops[at]).and_then(|from| {
                let timed = beside.iter().filter_map(|&stop| Some((stop, time(stop)?)));
                timed.min_by_key(|(_, at)| from.duration_until(*at).abs())
            });
            Some(on(by(step), nearest.and_then(|(stop, _)| stop)))
        }
        _ => None,
    }
}

impl WeekView {
    /// Minimum displayed duration in minutes, including in calendar previews.
    pub const MIN_EVENT_MINUTES: i32 = LEAST;

    /// Seven days from `first`, with `events` (at least those on them) and
    /// the keyboard on `cursor`. The view keeps `scroll` and `bar`, for the
    /// day being taller than its window.
    pub fn new(
        id: impl Into<SharedString>,
        first: Date,
        cursor: &CalendarCursor,
        events: Rc<[CalendarEvent]>,
        scroll: &ScrollHandle,
        bar: &ScrollBar,
    ) -> Self {
        WeekView {
            id: id.into(),
            first,
            days: 7,
            events,
            cursor: cursor.clone(),
            now: None,
            clock: CalendarClock::default(),
            scroll: scroll.clone(),
            bar: bar.clone(),
            focus: None,
            ring: None,
            on_cursor: None,
            on_activate: None,
            on_create: None,
            adding: None,
            scrolling: None,
            room_below: 0.,
            drawn: Drawn::default(),
        }
    }

    /// The first day of the week holding `date`.
    pub fn start(date: Date, week_starts: Weekday) -> Date {
        layout::week_start(date, week_starts)
    }

    /// How many days to show, from one to seven.
    pub fn days(mut self, days: usize) -> Self {
        self.days = days.clamp(1, 7);
        self
    }

    /// Scrolls a week drawn with `scroll` so the day shows from `time`, its
    /// line and hour at the top: once, as a window opens, say.
    pub fn scroll_to(scroll: &ScrollHandle, time: Time) {
        // Past its line: there's one over the hours already.
        let top = down(minutes(time)) + 1.;
        scroll.set_offset(point(px(0.), px(-top)));
    }

    /// Room kept clear at its foot, for a bar floating there
    /// ([`floating_room`](crate::navigation::floating_room)). The hours scroll clear of it.
    pub fn room_below(mut self, room: f32) -> Self {
        self.room_below = room;
        self
    }

    /// The time now: a line across today, whose date is red.
    pub fn now(mut self, now: DateTime) -> Self {
        self.now = Some(now);
        self
    }

    /// How times are written; by twenty-four hours, unless said.
    pub fn clock(mut self, clock: CalendarClock) -> Self {
        self.clock = clock;
        self
    }

    /// The keyboard: with it the week is a Tab stop.
    pub fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// The window's focus ring, round the event or heading the keyboard is
    /// on.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// What moving the cursor does (a key, or a click): keep it, and show
    /// the week that holds it.
    pub fn on_cursor(
        mut self,
        handler: impl Fn(&CalendarCursor, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_cursor = Some(Rc::new(handler));
        self
    }

    /// What opening something does: an event, or a day by its heading.
    pub fn on_activate(
        mut self,
        handler: impl Fn(&CalendarOpened, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_activate = Some(Rc::new(handler));
        self
    }

    /// What a click on an empty time does: start an event there. Give the
    /// keyboard its own way to: a button, or Enter on a day.
    pub fn on_create(
        mut self,
        handler: impl Fn(&CalendarSlot, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_create = Some(Rc::new(handler));
        self
    }

    /// An event being added, drawn where it will go until it's one of the
    /// events: lit, over any there, and outlined in its calendar's colour.
    pub fn adding(mut self, event: CalendarEvent) -> Self {
        self.adding = Some(event);
        self
    }

    /// Goes on sideways without end from where `state` has got to
    /// ([`PagerState`]), under hours that stay put: a day at a time
    /// where few are shown, or else a week. `on_turn` is told how many days on
    /// the first has become (back, below nought); it's already in its place.
    pub fn scrolling(
        mut self,
        state: &PagerState,
        on_turn: impl Fn(&i32, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.scrolling = Some(Scrolling {
            state: state.clone(),
            on_turn: Rc::new(on_turn),
        });
        self
    }

    /// How many days go by at a time.
    fn step(&self) -> usize {
        match self.scrolling {
            Some(_) if self.days <= FEW => 1,
            _ => self.days,
        }
    }

    /// The week drawn in `style`.
    pub fn build(self, style: &Style, window: &Window) -> Stateful<Div> {
        let days = Rc::new(Days::new(&self.events, self.first, self.days));
        let lit = self
            .focus
            .as_ref()
            .is_some_and(|focus| focus.is_focused(window) && window.focus_visible());
        let selector = self.id.clone();
        let path = self.path(&days);
        let view = Rc::new(self);
        let scale = window.scale_factor();
        let week = Week::new(&view, &Rc::new(style.clone()), lit);
        let swipes = view.scrolling.as_ref().map(|scrolling| {
            let on_turn = scrolling.on_turn.clone();
            let (step, days) = (view.step() as i32, view.days as f32);
            scrolling.state.listen(
                Axis::Horizontal,
                move |bounds| {
                    (f32::from(bounds.size.width) - hours_width()) * step as f32 / days
                },
                move |by, window, cx| on_turn(&(by * step), window, cx),
            )
        });
        let root = div()
            .id(view.id.clone())
            .debug_selector(move || selector.to_string())
            .role(Role::Group)
            .aria_label(format!(
                "{} to {}",
                spoken_date(view.first),
                spoken_date(add_days(view.first, view.days as i32 - 1))
            ))
            .relative()
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .children(swipes)
            .when_some(view.focus.clone(), |root, focus| {
                root.track_focus(&focus.tab_stop(true))
                    .aria_active_descendant(path)
            })
            .child(week.over(scale))
            .child(week.hours(scale));
        view.keys(root, days)
    }

    /// The way to what the keyboard is on, for screen readers.
    fn path(&self, days: &Days) -> Vec<ElementId> {
        let date = self.cursor.date;
        let scroll = scroll_id(&self.id);
        // Its own part, then what it scrolls (`ScrolledWindow::new`).
        let content = SharedString::from(format!("{scroll}-content"));
        // The days it's drawn with: a page of them.
        let step = self.step() as i32;
        let page = days_between(self.first, date).div_euclid(step) * step;
        let page = add_days(self.first, page);
        let in_column = |id: SharedString| {
            let days = "days".into();
            let way = [scroll, content, page_id("hours", page), days, column_id(date), id];
            way.map(ElementId::Name).to_vec()
        };
        match &self.cursor.place {
            CalendarPlace::Event(id) => {
                let across = days.bars.iter().any(|bar| self.events[bar.event].id == *id);
                match across {
                    true => vec!["over".into(), "all-day".into(), id.clone().into()],
                    false => in_column(id.clone()),
                }
            }
            _ => vec![
                "over".into(),
                "headings".into(),
                page_id("heads", page).into(),
                "days".into(),
                day_id(date).into(),
            ],
        }
    }

    fn keys(self: Rc<Self>, root: Stateful<Div>, days: Rc<Days>) -> Stateful<Div> {
        root.on_key_down(move |event, window, cx| {
            let keys = &event.keystroke;
            if keys.modifiers.modified() {
                return;
            }
            let key = keys.key.as_str();
            if let "enter" | "space" = key {
                if let Some(on_activate) = &self.on_activate {
                    cx.stop_propagation();
                    if !event.is_held {
                        let opened = CalendarOpened {
                            at: self.cursor.clone(),
                            bounds: self.drawn.get(),
                            clicked: false,
                        };
                        on_activate(&opened, window, cx);
                    }
                }
            } else if let (Some(on_cursor), Some(to)) = (
                &self.on_cursor,
                key_to(&days, &self.events, key, &self.cursor, self.first),
            ) {
                cx.stop_propagation();
                on_cursor(&to, window, cx);
            }
        })
    }
}

fn scroll_id(view: &str) -> SharedString {
    format!("{view}-events").into()
}

fn column_id(date: Date) -> SharedString {
    format!("column-{date}").into()
}

fn page_id(part: &str, first: Date) -> SharedString {
    format!("{part}-{first}").into()
}

/// The week as it's being drawn: hours that stay put, and beside them the
/// pages of days in sight, a day or a week each.
struct Week {
    view: Rc<WeekView>,
    style: Rc<Style>,
    lit: bool,
    pages: Vec<(i32, WeekPage)>,
    /// How far on the days have got, in pages, how many are shown at rest,
    /// and how wide one was last drawn.
    offset: f32,
    count: f32,
    extent: f32,
    /// The events across days, on days counted from `from` the first.
    bars: Vec<Bar>,
    from: i32,
}

impl Week {
    fn new(view: &Rc<WeekView>, style: &Rc<Style>, lit: bool) -> Week {
        let step = view.step();
        let count = view.days / step;
        let page = |at: i32| {
            let first = add_days(view.first, at * step as i32);
            let page = WeekPage {
                view: view.clone(),
                days: Rc::new(Days::new(&view.events, first, step)),
                style: style.clone(),
                lit,
                first,
            };
            (at, page)
        };
        let (offset, extent, sight) = match &view.scrolling {
            Some(Scrolling { state, .. }) => {
                (state.offset(), state.extent(), state.passing(count))
            }
            None => (0., 0., 0..=0),
        };
        // Those a week either side too, so an event keeps its row as others
        // come into sight.
        let beside = if view.scrolling.is_some() { 7 } else { 0 };
        let from = sight.start() * step as i32 - beside;
        let to = (sight.end() + 1) * step as i32 + beside;
        let across = Days::new(
            &view.events,
            add_days(view.first, from),
            (to - from) as usize,
        );
        Week {
            view: view.clone(),
            style: style.clone(),
            lit,
            pages: sight.map(page).collect(),
            offset,
            count: count as f32,
            extent,
            bars: across.bars,
            from,
        }
    }

    /// The room after a page's last day.
    fn end(&self) -> f32 {
        if self.view.step() == self.view.days { END } else { 0. }
    }

    /// Where the page `at` from the first is, from the left of the days. At
    /// rest it's a share of them, whatever width they're given; on the way
    /// it's on whole pixels, so words and lines move together.
    fn left(&self, at: i32, scale: f32) -> DefiniteLength {
        match self.offset == 0. || self.extent == 0. {
            true => relative(at as f32 / self.count),
            false => {
                let left = (at as f32 - self.offset) * self.extent;
                px((left * scale).round() / scale).into()
            }
        }
    }

    /// The days beside the hours, each page's `part` made by `make`. What
    /// goes under the hours is cut off there.
    fn pages<E: IntoElement>(
        &self,
        part: &'static str,
        scale: f32,
        make: impl Fn(&WeekPage) -> E,
    ) -> Vec<Stateful<Div>> {
        let shown = 0..self.count as i32;
        let pages = self.pages.iter().map(|(at, page)| {
            div()
                .id(page_id(part, page.first))
                .absolute()
                .top_0()
                .bottom_0()
                .left(self.left(*at, scale))
                .w(relative(1. / self.count))
                // Those only passing aren't read out.
                .aria_hidden(!shown.contains(at))
                .child(make(page))
        });
        pages.collect()
    }

    /// How tall the events across days are together: those over the days
    /// shown, and on the way from some days to others, on the way.
    fn across_height(&self) -> f32 {
        let step = self.view.step() as i32;
        let rows = |page: f32| {
            let first = page as i32 * step - self.from;
            let days = first..first + self.view.days as i32;
            let over = self.bars.iter().filter(|bar| {
                (bar.days.start as i32) < days.end && days.start < bar.days.end as i32
            });
            // A row even with none, so the hours stay put from week to week.
            over.map(|bar| bar.lane + 1).max().unwrap_or(1) as f32
        };
        let (before, after) = (rows(self.offset.floor()), rows(self.offset.ceil()));
        let rows = before + (after - before) * (self.offset - self.offset.floor());
        rows * (line_height() + GAP) + space::S
    }

    /// The line between the hours and the days, which stays with the hours.
    fn edge(&self) -> Div {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(hours_width()))
            .w(px(1.))
            .bg(self.style.divider)
    }

    /// What stays put over the hours as they scroll: the days, and the events
    /// across them, with a line under.
    fn over(&self, scale: f32) -> Stateful<Div> {
        let few = self.view.days <= FEW;
        let line = f32::from;
        let heading = match few {
            true => line(text::BODY.line_px()),
            false => line(text::CAPTION.line_px()) + line(text::TITLE_4.line_px()),
        };
        let heading = heading + space::XS * 2.;
        let end = self.end();
        let days = |page: &WeekPage| {
            let shown = page.clone();
            let heads = kept("days", page.shown(), move |_, _| {
                shown.headings(end).into_any_element()
            });
            div()
                .relative()
                .size_full()
                .child(page.rules(end))
                .child(heads.live(self.lit).w_full().h(px(heading)))
        };
        let across = self.across_height();
        div()
            .id("over")
            .flex_none()
            .relative()
            .w_full()
            .h(px(heading + space::XS + across + if few { 2. } else { 1. }))
            // Few enough days have a strip of their week over them.
            .when(few, |over| over.border_t_1())
            .border_b_1()
            .border_color(self.style.divider)
            .child(
                div()
                    .id("headings")
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(hours_width()))
                    .right_0()
                    .overflow_hidden()
                    .children(self.pages("heads", scale, days)),
            )
            .child(self.edge())
            .child(
                div()
                    .absolute()
                    .top(px(heading + space::XS))
                    .left_0()
                    .h(px(line_height()))
                    .flex()
                    .items_center()
                    .child(beside("All day", &self.style)),
            )
            .child(self.across().top(px(heading + space::XS)).h(px(across)))
    }

    /// The events across days, over the columns. Each is as long as what's in
    /// sight of it, so its title stays as it goes by.
    fn across(&self) -> Stateful<Div> {
        let (step, end) = (self.view.step() as i32, self.end());
        let pitch = line_height() + GAP;
        // The room for the days shown, one page's and all there is, as last
        // drawn; shares of the first are what's laid out.
        let page = self.extent.max(1.);
        let room = page * self.count - end;
        let turn = match self.extent == 0. {
            true => 1. / self.count,
            false => page / room,
        };
        let day = 1. / self.view.days as f32;
        let place = |to: i32| {
            let (at, past) = (to.div_euclid(step), to.rem_euclid(step));
            (at as f32 - self.offset) * turn + past as f32 * day
        };
        let sliver = SLIVER / room.max(SLIVER);
        let bars = self.bars.iter().filter_map(|bar| {
            let first = self.from + bar.days.start as i32;
            let last = self.from + bar.days.end as i32 - 1;
            // To its last day's end, not past the page's own.
            let (from, to) = (place(first), place(last) + day);
            // On the way, the next page starts past this one's end.
            let past = if self.offset == 0. { 1. } else { 1. + end / room };
            if to <= 0. || from >= past {
                return None;
            }
            let left = from.max((to - sliver).min(0.));
            let right = to.min((from + sliver).max(1.));
            Some(
                div()
                    .absolute()
                    .top(px(bar.lane as f32 * pitch))
                    .left(relative(left))
                    .w(relative(right - left))
                    .h(px(pitch))
                    .child(self.bar(bar).absolute().left(px(GUTTER)).right(px(GUTTER))),
            )
        });
        let bars: Vec<_> = bars.collect();
        div()
            .id("all-day")
            .when(!bars.is_empty(), |list| {
                list.role(Role::List).aria_label("All day")
            })
            .absolute()
            .left(px(hours_width()))
            .right_0()
            .overflow_hidden()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .right(px(end))
                    .children(bars),
            )
    }

    /// An event across days: ringed on any of its days, being one bar.
    fn bar(&self, bar: &Bar) -> Stateful<Div> {
        let event = &self.view.events[bar.event];
        let (first, last) = event.days();
        // Going by its days, the cursor stays on the one it's on; a click is
        // on the first of them that shows.
        let cursor = self.view.cursor.date;
        let here = (first..=last).contains(&cursor);
        let on = if here { cursor } else { first.max(self.view.first) };
        let page = &self.pages[0].1;
        let on_it = self.lit
            && here
            && self.view.cursor.place == CalendarPlace::Event(event.id.clone());
        let element = event_box(event, Look::Bar, None, on_it, self.view.clock, &self.style)
            .role(Role::ListItem)
            .h(px(line_height()));
        page.stop(
            element,
            CalendarCursor::event(on, event.id.clone()),
            format!("{}-{first}", event.id).into(),
            radius::CONTROL,
            on_it,
        )
    }

    /// The hours and each day's events on them, scrolled.
    fn hours(&self, scale: f32) -> Div {
        let end = self.end();
        // The time now goes with its day.
        let now = self.view.now.map(|now| {
            let step = self.view.step() as i32;
            let page = days_between(self.view.first, now.date()).div_euclid(step) as f32;
            let on = page - self.offset;
            // Gone by half way, when the hour it's over comes back.
            let shown = ((on + 1.).min(self.count - on) * 2. - 1.).clamp(0., 1.);
            (now, down(minutes(now.time())), shown)
        });
        let hidden = now.filter(|(_, _, shown)| *shown > 0.).map(|(_, at, _)| at);
        let lines = {
            let style = self.style.clone();
            let clock = self.view.clock;
            let key = (hidden, clock, style.clone(), text::scale());
            kept("hours", key, move |_, _| {
                hour_lines(style, hidden, clock).into_any_element()
            })
        };
        let now = now.filter(|(_, _, shown)| *shown > 0.).map(|(now, top, shown)| {
            // Its middle on the line, and all of it there at midnight.
            let tall = f32::from(text::CAPTION.line_px()) + 2.;
            let top = (top - tall / 2.).clamp(0., down(DAY) - tall);
            let (_, fill) = super::today_reds(&self.style);
            div()
                .absolute()
                .top(px(top))
                .left_0()
                .w(px(hours_width()))
                .opacity(shown)
                .flex()
                .justify_end()
                .child(
                    div()
                        .px(px(6.))
                        .py(px(1.))
                        .rounded_full()
                        .bg(fill)
                        .text_size(text::CAPTION.px())
                        .line_height(text::CAPTION.line_px())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(skaera::white())
                        .child(self.view.clock.now(now.time())),
                )
        });
        let days = |page: &WeekPage| {
            let shown = page.clone();
            kept("days", page.shown(), move |_, _| {
                shown.day(end).into_any_element()
            })
            .live(self.lit)
            .size_full()
        };
        let content = div()
            .flex_none()
            .relative()
            .w_full()
            .h(px(down(DAY)))
            .child(div().absolute().inset_0().child(lines.size_full()))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(hours_width()))
                    .right_0()
                    .overflow_hidden()
                    .children(self.pages("hours", scale, days)),
            )
            .child(self.edge())
            .children(now);
        self.view.bar.leave(self.view.room_below);
        let hours =
            ScrolledWindow::new(scroll_id(&self.view.id), &self.view.scroll, &self.view.bar)
                .shadows(true, self.view.room_below == 0.)
                .child(content)
                .child(div().flex_none().h(px(self.view.room_below)))
                .build(&self.style)
                .size_full();
        div().flex_1().min_h_0().child(floating::clear(island(hours).size_full()))
    }
}

/// Words beside the days: an hour, or what a row is.
fn beside(words: impl Into<SharedString>, style: &Style) -> Div {
    div()
        .flex_none()
        .w(px(hours_width()))
        .pr(px(space::S))
        .text_right()
        .whitespace_nowrap()
        .text_size(text::CAPTION.px())
        .line_height(text::CAPTION.line_px())
        .text_color(style.muted)
        .child(words.into())
}

/// The hours' lines and their words, painted as one: each hour's under its
/// line, level with the title of an event starting then. Those near `now`
/// have no words, for the time there to be read.
fn hour_lines(
    style: Rc<Style>,
    now: Option<f32>,
    clock: CalendarClock,
) -> impl IntoElement + use<> {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, cx| {
            let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            let (first, width) = (hours_width(), f32::from(bounds.size.width));
            let (size, height) = (text::CAPTION.px(), text::CAPTION.line_px());
            let mut words = window.text_style();
            words.color = style.muted;
            for hour in 0..24 {
                let top = down(hour * 60);
                let middle = top + 1. + line_height() / 2.;
                let line = skaera::size(px(width - first), px(1.));
                // What's over the hours has a line of its own under it.
                if hour > 0 {
                    let line = Bounds::new(at(first, top), line);
                    window.paint_quad(fill(line, style.divider));
                }
                // They'd run into the time now's.
                if now.is_some_and(|now| (now - middle).abs() <= f32::from(height) + 1.) {
                    continue;
                }
                let name = SharedString::from(clock.hour(hour as i8));
                let run = [words.to_run(name.len())];
                let name = window.text_system().shape_line(name, size, &run, None);
                let from = at(first - space::S - f32::from(name.width), middle - f32::from(height) / 2.);
                let _ = name.paint(from, height, window, cx);
            }
        },
    )
    .size_full()
}

/// A page of the days, as it's being drawn.
#[derive(Clone)]
struct WeekPage {
    view: Rc<WeekView>,
    /// Its own days and what's on them.
    days: Rc<Days>,
    first: Date,
    style: Rc<Style>,
    /// Whether the keyboard is on it, and shows.
    lit: bool,
}

/// What a week's page shows, all of it.
#[derive(PartialEq)]
struct Shown {
    first: Date,
    days: usize,
    /// How many are shown in all, which says how they're headed.
    of: usize,
    events: Rc<[CalendarEvent]>,
    now: Option<DateTime>,
    clock: CalendarClock,
    adding: Option<CalendarEvent>,
    style: Rc<Style>,
    /// The desktop's large text.
    scale: f32,
}

impl WeekPage {
    fn shown(&self) -> Shown {
        Shown {
            first: self.first,
            days: self.days.count,
            of: self.view.days,
            events: self.view.events.clone(),
            now: self.view.now,
            clock: self.view.clock,
            adding: self.view.adding.clone(),
            style: self.style.clone(),
            scale: text::scale(),
        }
    }

    fn date(&self, day: usize) -> Date {
        add_days(self.first, day as i32)
    }

    fn today(&self) -> Option<Date> {
        self.view.now.map(DateTime::date)
    }

    /// `element` opened by a click, with the ring on it (called `ring`)
    /// while it's `on_it`.
    fn stop(
        &self,
        element: Stateful<Div>,
        to: CalendarCursor,
        ring: SharedString,
        corners: f32,
        on_it: bool,
    ) -> Stateful<Div> {
        let view = &*self.view;
        let here = view.cursor == to;
        let selector = ring.clone();
        let element = element
            .relative()
            .debug_selector(move || selector.to_string())
            .when_some(view.ring.clone().filter(|_| on_it), |element, marker| {
                element.child(marker.marker(ring.into(), corners, view.focus.clone()))
            });
        pressed(
            element,
            to,
            true,
            here.then_some(&view.drawn),
            view.on_cursor.clone(),
            view.on_activate.clone(),
        )
    }

    fn heading(&self, day: usize) -> Stateful<Div> {
        let style = &*self.style;
        let date = self.date(day);
        let to = CalendarCursor::day(date);
        let on_it = self.lit && self.view.cursor == to;
        let id = day_id(date);
        let today = self.today() == Some(date);
        let red = super::today_reds(style).0;
        // A few days have room for the whole date on one line.
        let few = self.view.days <= FEW;
        let name = match self.view.days {
            1 => day_name(date.weekday()).to_owned(),
            _ => day_name(date.weekday())[..3].to_owned(),
        };
        let number = match self.view.days {
            1 => format!("{} {}", month_name(date), date.day()),
            _ if few => format!("{} {}", &month_name(date)[..3], date.day()),
            _ => date.day().to_string(),
        };
        let size = if few { text::BODY } else { text::TITLE_4 };
        let quiet = plain_day(date, true, style);
        let heading = div()
            .id(id.clone())
            .role(Role::Button)
            .aria_label(spoken_day(date, self.today(), self.days.count(day)))
            .flex_none()
            .px(px(space::S))
            .py(px(space::XS))
            .flex()
            .map(|heading| match few {
                true => heading.items_center().gap(px(space::XS)),
                false => heading.flex_col().items_start(),
            })
            .child(press_fill(
                format!("{id}-fill"),
                Fill {
                    rest: if on_it {
                        style.hover
                    } else {
                        style.hover.opacity(0.)
                    },
                    hover: style.hover,
                    pressed: style.pressed,
                    radius: radius::HIGHLIGHT,
                    spring: false,
                },
            ))
            .child(
                div()
                    .relative()
                    .text_size(if few { size.px() } else { text::CAPTION.px() })
                    .line_height(if few { size.line_px() } else { text::CAPTION.line_px() })
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if today { red } else if few { quiet } else { style.muted })
                    .child(name),
            )
            .child(
                div()
                    .relative()
                    .text_size(size.px())
                    .line_height(size.line_px())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(if today { red } else { quiet })
                    .child(number),
            );
        self.stop(heading, to, id, radius::HIGHLIGHT, on_it)
    }

    /// Its days, headed, with `end` after the last.
    fn headings(&self, end: f32) -> Div {
        let few = self.view.days <= FEW;
        let headings = (0..self.days.count).map(|day| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .px(px(GUTTER))
                .when(few, |place| place.justify_center())
                .child(self.heading(day))
        });
        div().w_full().pr(px(end)).flex().children(headings)
    }

    /// The lines down the page, before each day.
    fn rules(&self, end: f32) -> Div {
        let rule = || div().flex_1().border_l_1().border_color(self.style.divider);
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right(px(end))
            .flex()
            .children((0..self.days.count).map(|_| rule()))
    }

    /// Each day's events.
    fn day(&self, end: f32) -> Div {
        div().relative().size_full().child(self.rules(end)).child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right(px(end))
                .h(px(down(DAY)))
                .flex()
                .children((0..self.days.count).map(|day| self.column(day))),
        )
    }

    /// A day's events, and the empty time round them.
    fn column(&self, day: usize) -> Stateful<Div> {
        let date = self.date(day);
        let timed = self.days.timed(day);
        // An event that's moved goes to its new time, and a new one grows in.
        let places = Places::within();
        let id = |event: usize| self.view.events[event].id.clone();
        let blocks = (0..timed.len()).map(|nth| {
            let block = self.block(day, nth);
            places.holds(id(timed[nth].event), block)
        });
        let adding = self.adding(date).map(|block| places.holds("adding", block));
        let new = self.view.adding.as_ref().filter(|_| adding.is_some());
        let layout: Vec<_> = timed
            .iter()
            .map(|span| (id(span.event), span.from, span.to))
            .collect();
        let layout = (layout, new.map(|event| format!("{:?}", event.time)));
        let blocks = div().absolute().inset_0().children(blocks).children(adding);
        let blocks = places.clone().arranges("events", layout, blocks);
        let now = self.view.now.filter(|now| now.date() == date).map(|now| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(px(down(minutes(now.time())) - 1.))
                .h(px(2.))
                .rounded_full()
                .bg(super::today_reds(&self.style).0)
        });
        div()
            .id(column_id(date))
            .debug_selector(move || column_id(date).to_string())
            .when(!timed.is_empty(), |list| {
                list.role(Role::List)
                    .aria_label(spoken_day(date, self.today(), timed.len()))
            })
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .when_some(self.view.on_create.clone(), |column, on_create| {
                // All of it, scrolled out of sight or not.
                let drawn = Drawn::default();
                let bounds = drawn.clone();
                column
                    .child(
                        canvas(move |bounds, _, _| drawn.set(bounds), |_, _, _, _| {})
                            .absolute()
                            .inset_0(),
                    )
                    .on_click(move |event, window, cx| {
                        let column = bounds.get();
                        let past = f32::from(event.position().y - column.top()) / hour();
                        let half = ((past * 2.) as i32).clamp(0, 47);
                        let start = date.at((half / 2) as i8, (half % 2 * 30) as i8, 0, 0);
                        let top = column.top() + px(down(half * 30));
                        let slot = CalendarSlot {
                            start,
                            bounds: Bounds::new(
                                point(column.left(), top),
                                skaera::size(column.size.width, px(down(30))),
                            ),
                        };
                        on_create(&slot, window, cx);
                    })
            })
            .child(blocks)
            .children(now)
    }

    /// Where a block goes down its column, for a time drawn `from` and `to`.
    fn placed(&self, element: Div, from: i32, to: i32) -> Div {
        element
            .absolute()
            .top(px(down(from) + 1.))
            .h(px(down(to - from) - 2.))
    }

    /// An edge of the page's colour, behind a block, so ones over others
    /// stand clear of them, and all of them of the lines.
    fn halo(&self) -> Div {
        div()
            .absolute()
            .inset(px(-HALO))
            .rounded(px(radius::CONTROL + HALO))
            .bg(self.style.main)
    }

    /// The event being added, over any there.
    fn adding(&self, date: Date) -> Option<Div> {
        let event = self.view.adding.as_ref()?;
        let when = self.view.clock.words(event.start()?.time());
        let span = spans(std::slice::from_ref(event), date).pop()?;
        let look = Look::Block(((down(span.to - span.from) - 10.) / line()) as usize);
        let block = event_box(event, look, Some(when.into()), true, self.view.clock, &self.style)
            .debug_selector(|| "adding".into())
            .relative()
            .size_full()
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(radius::CONTROL))
                    .border_1()
                    .border_color(event.colour.colour(&self.style)),
            );
        let place = self.placed(div(), span.from, span.to);
        Some(place.left(px(LINE + GUTTER)).right(px(GUTTER)).child(self.halo()).child(block))
    }

    fn block(&self, day: usize, nth: usize) -> Div {
        let (events, timed) = (&self.view.events, self.days.timed(day));
        let span = &timed[nth];
        let event = &events[span.event];
        let date = self.date(day);
        let to = CalendarCursor::event(date, event.id.clone());
        let on_it = self.lit && self.view.cursor == to;
        let when = event.start().map(|start| self.view.clock.words(start.time()));
        let when = when.unwrap_or_default();
        let note = match &event.place {
            Some(place) => format!("{when}, {place}"),
            None => when,
        };
        let overlaps = timed
            .iter()
            .filter(|other| other.event != span.event && event.overlaps(&events[other.event]))
            .count();
        // As far as the first one over it.
        let over = timed[nth + 1..]
            .iter()
            .filter(|other| other.across.level > span.across.level)
            .map(|other| other.from);
        let clear = over.min().unwrap_or(span.to).min(span.to);
        let room = down(clear - span.from) - 2. - 8.;
        let look = Look::Block((room / line()) as usize);
        let element = event_box(event, look, Some(note.into()), on_it, self.view.clock, &self.style)
            .role(Role::ListItem)
            .aria_position_in_set(nth + 1)
            .aria_size_of_set(timed.len())
            .when(overlaps > 0, |block| {
                let s = if overlaps == 1 { "" } else { "s" };
                block.aria_description(format!("Overlaps {overlaps} other{s}"))
            })
            .when(on_it, |block| block.child(self.reveal(&to)))
            .size_full();
        let element = self.stop(
            element,
            to,
            format!("{}-{date}", event.id).into(),
            radius::CONTROL,
            on_it,
        );
        let Across { level, nth, of } = span.across;
        let share = 1. / of as f32;
        let place = self
            .placed(div(), span.from, span.to)
            .left(px(LINE + GUTTER + level.min(STEPS) as f32 * STEP))
            .right(px(GUTTER));
        let on = |place: Div| {
            place
                // Nothing under it lights with it.
                .block_mouse_except_scroll()
                .child(self.halo())
                .child(element)
        };
        if of == 1 {
            return on(place);
        }
        place.child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(relative(nth as f32 * share))
                .w(relative(share))
                .when(nth + 1 < of, |place| place.pr(px(GUTTER)))
                .child(on(div().relative().size_full())),
        )
    }

    /// Scrolls the block it's in into view, once, when the keyboard gets
    /// there: after that the wheel can go anywhere.
    fn reveal(&self, cursor: &CalendarCursor) -> impl IntoElement + use<> {
        let (cursor, scroll) = (cursor.clone(), self.view.scroll.clone());
        let id = SharedString::from(format!("{}-revealed", self.view.id));
        canvas(
            move |bounds, window, cx| {
                let revealed = window.use_keyed_state(id, cx, |_, _| None);
                if revealed.read(cx).as_ref() == Some(&cursor) {
                    return;
                }
                revealed.update(cx, |revealed, _| *revealed = Some(cursor));
                let top = f32::from(bounds.top() - scroll.bounds().top() - scroll.offset().y);
                let bottom = top + f32::from(bounds.size.height);
                reveal(&scroll, top, bottom);
                crate::motion::next_frame(window);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }
}

impl RenderOnce for WeekView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style, window)
    }
}
