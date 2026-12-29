//! A month of events: [`MonthView`].

use super::layout::{Bar, DaySlots, bars, days_between, fit, month_weeks, on_day, week_start};
use super::picker::date_key;
use super::*;
use crate::focus::Ring;
use crate::island::measured;
use crate::motion::Places;
use crate::navigation::PagerState;
use skaera::{Axis, ElementId, FocusHandle, Role, StatefulInteractiveElement, kept};

/// A month of events, a week to a row, filling the room it's given.
///
/// Events across whole days are bars, unbroken from day to day; a timed one
/// is its mark, title and (where a day is wide enough) time. A day with more
/// than fits says how many more, which opens like an event: show the day.
/// In a window too low for any, a day with events has a dot.
/// At a phone's width events are their titles alone, and `open_days` opens
/// a day at a click.
///
/// With [`MonthView::scrolling`] it's one of a run of months with no end, each
/// a block of its own with its name over its first day: a swipe or the wheel
/// goes through them, and only the weeks in sight are made.
///
/// One Tab stop. The arrows move by day, on into the next month; Home and
/// End go to the week's ends; Page Up and Page Down move by month (by year
/// with Shift). Enter goes in to a day's events, where Up and Down move
/// between them, Enter opens one and Escape comes back out; on a day with
/// none it opens the day. Screen readers hear a grid of days, each with how
/// many events it has and any that go on from other days.
#[derive(IntoElement)]
pub struct MonthView {
    id: SharedString,
    events: Rc<[CalendarEvent]>,
    cursor: CalendarCursor,
    today: Option<Date>,
    week_starts: Weekday,
    clock: CalendarClock,
    focus: Option<FocusHandle>,
    ring: Option<Ring>,
    on_cursor: Option<OnCursor>,
    on_activate: Option<OnOpened>,
    open_days: bool,
    weekdays: bool,
    scrolling: Option<Scrolling>,
    room_below: f32,
    /// Where what the keyboard is on is drawn.
    drawn: Drawn,
}

/// Months with no end: the first row shown, and where they've got to.
struct Scrolling {
    first: Date,
    state: PagerState,
    on_turn: Rc<dyn Fn(&i32, &mut Window, &mut App)>,
}

/// The rows a page of months that scroll has room for: as many weeks as any
/// month touches.
const WEEKS: usize = 6;

/// A row of days: a week, or in months that scroll the part of one that's in
/// its month.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Row {
    first: Date,
    /// The column its first day is in.
    column: usize,
    days: usize,
}

impl Row {
    /// The part of `date`'s week in its month.
    fn of(date: Date, week_starts: Weekday) -> Row {
        let week = week_start(date, week_starts);
        let first = week.max(date.first_of_month());
        let last = add_days(week, 6).min(date.last_of_month());
        Row {
            first,
            column: days_between(week, first) as usize,
            days: days_between(first, last) as usize + 1,
        }
    }

    /// The one `by` rows on, or back.
    fn on(self, by: i32, week_starts: Weekday) -> Row {
        (0..by.abs()).fold(self, |row, _| {
            let beside = if by > 0 { row.days as i32 } else { -1 };
            Row::of(add_days(row.first, beside), week_starts)
        })
    }

    fn starts_month(self) -> bool {
        self.first.day() == 1
    }
}

/// The room over a month's first row, for its name.
fn name_height() -> f32 {
    f32::from(text::TITLE_4.line_px()) + space::M
}

/// What a day holds, in the order the keyboard goes through it.
type Stops = Vec<Vec<CalendarPlace>>;

/// A week worked out: its bars, and each day's timed events and slots.
struct Week {
    bars: Vec<Bar>,
    shown: Vec<bool>,
    timed: Vec<Vec<usize>>,
    slots: Vec<DaySlots>,
}

impl Week {
    fn new(events: &[CalendarEvent], row: Row, rows: usize) -> Week {
        let (start, days) = (row.first, row.days);
        let bars = bars(
            events
                .iter()
                .enumerate()
                .filter(|(_, event)| event.is_bar())
                .map(|(at, event)| {
                    let (first, last) = event.days();
                    (at, first, last)
                }),
            start,
            days,
        );
        let mut timed = vec![Vec::new(); days];
        for (at, event) in events.iter().enumerate() {
            // One going past midnight is on the day it starts.
            let day = days_between(start, event.days().0);
            if !event.is_bar() && (0..days as i32).contains(&day) {
                timed[day as usize].push(at);
            }
        }
        for day in &mut timed {
            day.sort_by_key(|&at| events[at].start());
        }
        let counts: Vec<usize> = timed.iter().map(Vec::len).collect();
        let (shown, slots) = match rows {
            // Its days have a dot each in place of them.
            0 => (vec![false; bars.len()], vec![DaySlots::default(); days]),
            _ => fit(&bars, &counts, rows),
        };
        Week {
            bars,
            shown,
            timed,
            slots,
        }
    }

    fn stops(&self, events: &[CalendarEvent], day: usize) -> Vec<CalendarPlace> {
        let mut rows: Vec<(usize, usize)> = on_day(&self.bars, day)
            .filter(|(at, _)| self.shown[*at])
            .map(|(_, bar)| (bar.lane, bar.event))
            .chain(
                self.slots[day]
                    .timed
                    .iter()
                    .map(|&(nth, row)| (row, self.timed[day][nth])),
            )
            .collect();
        rows.sort_unstable();
        let mut stops: Vec<_> = rows
            .into_iter()
            .map(|(_, event)| CalendarPlace::Event(events[event].id.clone()))
            .collect();
        if self.slots[day].hidden > 0 {
            stops.push(CalendarPlace::More);
        }
        stops
    }
}

impl MonthView {
    /// The month holding `cursor`, with `events`: at least those from the
    /// first day shown to the last, which are in the months either side.
    pub fn new(
        id: impl Into<SharedString>,
        cursor: &CalendarCursor,
        events: Rc<[CalendarEvent]>,
    ) -> Self {
        MonthView {
            id: id.into(),
            events,
            cursor: cursor.clone(),
            today: None,
            week_starts: Weekday::Monday,
            clock: CalendarClock::default(),
            focus: None,
            ring: None,
            on_cursor: None,
            on_activate: None,
            open_days: false,
            weekdays: true,
            scrolling: None,
            room_below: 0.,
            drawn: Drawn::default(),
        }
    }

    /// The first and last days a page of the month holding `date` shows:
    /// what to fetch events for.
    pub fn range(date: Date, week_starts: Weekday) -> (Date, Date) {
        let (start, weeks) = month_weeks(date, week_starts);
        (start, add_days(start, weeks as i32 * 7 - 1))
    }

    /// Room kept clear at its foot, for a bar floating there
    /// ([`floating_room`](crate::navigation::floating_room)). The month stands over it, and
    /// the next goes by under it.
    pub fn room_below(mut self, room: f32) -> Self {
        self.room_below = room;
        self
    }

    /// Today, its number red.
    pub fn today(mut self, date: Date) -> Self {
        self.today = Some(date);
        self
    }

    /// The day weeks start on; Monday, unless said.
    pub fn week_starts(mut self, day: Weekday) -> Self {
        self.week_starts = day;
        self
    }

    /// How times are written; by twenty-four hours, unless said.
    pub fn clock(mut self, clock: CalendarClock) -> Self {
        self.clock = clock;
        self
    }

    /// The keyboard: with it the month is a Tab stop.
    pub fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// The window's focus ring, round the day or event the keyboard is on.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// What moving the cursor does (a key, or a click): keep it, to be given
    /// back.
    pub fn on_cursor(
        mut self,
        handler: impl Fn(&CalendarCursor, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_cursor = Some(Rc::new(handler));
        self
    }

    /// What opening something does: an event, a day (Enter on an empty one,
    /// or a double click), or the rest of a full day's events.
    pub fn on_activate(
        mut self,
        handler: impl Fn(&CalendarOpened, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_activate = Some(Rc::new(handler));
        self
    }

    /// Whether a click on a day opens it, as Enter does: where days are too
    /// small to be worked in. Otherwise a double click does.
    pub fn open_days(mut self, open: bool) -> Self {
        self.open_days = open;
        self
    }

    /// Whether the weekdays' names are over it: not where the app has
    /// [`weekday_letters`](super::Calendar::weekday_letters) there, which stay still as it
    /// goes from this to another view under them.
    pub fn weekdays(mut self, shown: bool) -> Self {
        self.weekdays = shown;
        self
    }

    /// The room the weekdays take.
    fn heading(&self) -> f32 {
        if self.weekdays { line() + space::M } else { 0. }
    }

    /// Shows the months from the row starting on `first` (the first of a
    /// month, or of a week in one), whatever month the cursor is in, with
    /// those before and after a swipe or a turn of the wheel away. `state` (a
    /// [`PagerState::rows`]) has where they've got to; `on_turn` is given how
    /// many rows to go on by ([`MonthView::row_on`]).
    pub fn scrolling(
        mut self,
        first: Date,
        state: &PagerState,
        on_turn: impl Fn(&i32, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.scrolling = Some(Scrolling {
            first,
            state: state.clone(),
            on_turn: Rc::new(on_turn),
        });
        self
    }

    /// The first day of the row `by` rows on from the one starting on `first`
    /// (or back, below nought), in months that scroll: a week that two months
    /// share is a row in each.
    pub fn row_on(first: Date, by: i32, week_starts: Weekday) -> Date {
        Row::of(first, week_starts).on(by, week_starts).first
    }

    /// How many rows on `to`'s is from `from`'s, in months that scroll: no
    /// more than a page either way.
    pub fn rows_between(from: Date, to: Date, week_starts: Weekday) -> i32 {
        let (mut row, to) = (Row::of(from, week_starts), Row::of(to, week_starts));
        let way = if to.first < row.first { -1 } else { 1 };
        let mut rows = 0;
        while row != to && rows < WEEKS as i32 {
            row = row.on(way, week_starts);
            rows += 1;
        }
        rows * way
    }

    /// The month most of the rows from the one starting on `first` are in:
    /// what to call them. Gives a day in it.
    pub fn month_from(first: Date, week_starts: Weekday) -> Date {
        Self::row_on(first, 2, week_starts)
    }

    /// Whether the rows from the one starting on `first` show all of `date`.
    pub fn shows(first: Date, date: Date, week_starts: Weekday) -> bool {
        let rows = rows_shown(first, week_starts);
        (first..Self::row_on(first, rows as i32, week_starts)).contains(&date)
    }

    /// [`shows`](Self::shows), or the row partly in sight at either end with `state` left
    /// part way through one: a day pressed there is in sight already.
    pub fn in_sight(first: Date, state: &PagerState, date: Date, week_starts: Weekday) -> bool {
        let past = match state.offset() {
            at if at > 0.05 => 1,
            at if at < -0.05 => -1,
            _ => 0,
        };
        [0, past].into_iter().any(|by| {
            Self::shows(Self::row_on(first, by, week_starts), date, week_starts)
        })
    }

    /// The first row to show for all of `date` to be in sight, clear of what floats over the
    /// page: `first`, or as few on from it as it takes. As the months were last drawn with
    /// `state`: before they have been, `first`.
    pub fn first_with(first: Date, state: &PagerState, date: Date, week_starts: Weekday) -> Date {
        let Some((clear, each)) = state.clear() else {
            return first;
        };
        let (mut row, to) = (Row::of(first, week_starts), Row::of(date, week_starts));
        let mut down = 0.;
        let mut at = row;
        for _ in 0..WEEKS {
            if at == to {
                break;
            }
            down += each + room_after(at, week_starts);
            at = at.on(1, week_starts);
        }
        // Half a point short is none.
        while at == to && row != to && down + each > clear + 0.5 {
            down -= each + room_after(row, week_starts);
            row = row.on(1, week_starts);
        }
        row.first
    }

    /// The first day of the row `date` is in.
    fn row_of(&self, date: Date) -> Date {
        match self.scrolling {
            Some(_) => Row::of(date, self.week_starts).first,
            None => week_start(date, self.week_starts),
        }
    }

    /// The month drawn in `style`.
    pub fn build(self, style: &Style, window: &Window) -> Stateful<Div> {
        let week_starts = self.week_starts;
        let (start, weeks) = match &self.scrolling {
            Some(scrolling) => (scrolling.first, rows_shown(scrolling.first, week_starts)),
            None => month_weeks(self.cursor.date, week_starts),
        };
        let month = match &self.scrolling {
            Some(_) => Self::month_from(start, week_starts),
            None => self.cursor.date,
        };
        let lit = self
            .focus
            .as_ref()
            .is_some_and(|focus| focus.is_focused(window) && window.focus_visible());
        let selector = self.id.clone();
        let shown = match &self.scrolling {
            Some(_) => Self::shows(start, self.cursor.date, week_starts),
            None => true,
        };
        let swipes = self.scrolling.as_ref().map(|scrolling| {
            let (on_turn, state) = (scrolling.on_turn.clone(), scrolling.state.clone());
            let taken = self.room_below + self.heading();
            let first = Row::of(start, week_starts);
            let least = least_height(window);
            let row = move |bounds: Bounds<Pixels>| {
                let height = row_height(f32::from(bounds.size.height) - taken, WEEKS).max(least);
                let at = first.on(state.offset().floor() as i32, week_starts);
                height + room_after(at, week_starts)
            };
            scrolling.state.listen(Axis::Vertical, row, move |by, window, cx| {
                on_turn(by, window, cx)
            })
        });
        // What the keyboard goes through, told by what was drawn.
        let stops: Rc<std::cell::RefCell<Stops>> = Rc::default();
        let grid = div()
            .id(self.id.clone())
            .debug_selector(move || selector.to_string())
            .role(Role::Grid)
            .aria_label(month_title(month))
            .relative()
            .aria_row_count(weeks + 1)
            .aria_column_count(7)
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .when_some(self.focus.clone(), |grid, focus| {
                grid.track_focus(&focus.tab_stop(true))
                    .when(shown, |grid| grid.aria_active_descendant(self.path()))
            })
            .map(|grid| self.keys(grid, start, stops.clone()))
            .children(swipes);
        let style = style.clone();
        grid.child(measured(move |size, window, _| {
            let heading = self.heading();
            let width = f32::from(size.width) / 7.;
            let scrolls = self.scrolling.is_some();
            let clear = f32::from(size.height) - self.room_below - heading;
            let height = match scrolls {
                true => row_height(clear, WEEKS).max(least_height(window)),
                false => row_height(clear, weeks),
            };
            if let Some(scrolling) = &self.scrolling {
                scrolling.state.set_clear(clear, height);
            }
            let (over, line) = lines(height);
            let rows = ((height - over + GAP) / (line + GAP)).floor();
            let rows = rows.max(0.) as usize;
            // Letters the app has over it are in the middle of their days.
            let narrow = width < NAME_WIDTH * text::scale() || !self.weekdays;
            let page = MonthPage {
                view: Rc::new(self),
                style: Rc::new(style),
                lit,
                width,
                rows,
                over,
                line,
                narrow,
                month: month.first_of_month(),
            };
            // On whole pixels, so words and lines move together.
            let scale = window.scale_factor();
            let place = |y: f32| px((y * scale).round() / scale);
            let mut all_stops = Vec::new();
            let mut drawn = Vec::new();
            let mut draw = |row: Row, y: f32, passing: bool| {
                let week = Week::new(&page.view.events, row, rows);
                if !passing {
                    all_stops.extend((0..row.days).map(|day| week.stops(&page.view.events, day)));
                }
                let top = place(y);
                if scrolls && row.starts_month() {
                    let above = top - px(name_height());
                    drawn.push(page.name(row).top(above).into_any_element());
                }
                let (left, across) = (px(width * row.column as f32), px(width * row.days as f32));
                let shown = page.shown(&week, row);
                let this = page.clone();
                drawn.push(
                    kept(row_id(row.first), shown, move |_, _| {
                        let week = this.week(&week, row);
                        week.when(passing, |week| week.aria_hidden(true)).into_any_element()
                    })
                    .live(lit)
                    .absolute()
                    .top(top)
                    .left(left)
                    .w(across)
                    .h(px(height))
                    .into_any_element(),
                );
                // The weekdays' own line is there already.
                if !scrolls || top.abs() >= px(1.) {
                    let line = div().absolute().top(top).left(left).w(across).h(px(1.));
                    drawn.push(line.bg(page.style.divider).into_any_element());
                }
                if !scrolls || page.narrow {
                    return;
                }
                // A month's days are closed boxes, where no others go on
                // beside or under them.
                let line = |left: Pixels, top: Pixels| {
                    div().absolute().left(left).top(top).bg(page.style.divider)
                };
                let bottom = place(y + height);
                let down = bottom - top;
                if row.column > 0 {
                    drawn.push(line(left, top).w(px(1.)).h(down).into_any_element());
                }
                if row.column + row.days < 7 {
                    drawn.push(line(left + across, top).w(px(1.)).h(down).into_any_element());
                }
                let open = open_below(row, week_starts);
                if !open.is_empty() && bottom.abs() >= px(1.) {
                    let from = left + px(width * open.start as f32);
                    // And the corner.
                    let wide = px(width * open.len() as f32 + 1.);
                    drawn.push(line(from, bottom).w(wide).h(px(1.)).into_any_element());
                }
            };
            match &page.view.scrolling {
                Some(scrolling) => {
                    let offset = scrolling.state.offset();
                    let mut at = offset.floor() as i32;
                    let mut row = Row::of(start, week_starts).on(at, week_starts);
                    let mut y = -(offset - offset.floor())
                        * (height + room_after(row, week_starts));
                    let end = f32::from(size.height) - heading - 0.5;
                    // A month's name is over its row: in sight before it is.
                    let above = |row: Row| if row.starts_month() { name_height() } else { 0. };
                    while height > 0. && y - above(row) < end {
                        draw(row, y, !(0..weeks as i32).contains(&at));
                        y += height + room_after(row, week_starts);
                        row = row.on(1, week_starts);
                        at += 1;
                    }
                }
                None => {
                    for at in 0..weeks {
                        let row = Row {
                            first: add_days(start, at as i32 * 7),
                            column: 0,
                            days: 7,
                        };
                        draw(row, at as f32 * height, false);
                    }
                }
            }
            *stops.borrow_mut() = all_stops;
            div()
                .w(size.width)
                .h(size.height)
                .overflow_hidden()
                .flex()
                .flex_col()
                .children((heading > 0.).then(|| {
                    page.headings(week_start(start, week_starts))
                        .flex_none()
                        .h(px(heading))
                }))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .overflow_hidden()
                        .children(drawn)
                        .when(scrolls, |rows| {
                            rows.child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .right_0()
                                    .h(px(1.))
                                    .bg(page.style.divider),
                            )
                        }),
                )
                .into_any_element()
        })
        .flex_1()
        .min_h_0()
        .w_full())
    }

    /// The way to what the keyboard is on, for screen readers.
    fn path(&self) -> Vec<ElementId> {
        let date = self.cursor.date;
        let mut day = date;
        let first = self.row_of(date);
        let place = match &self.cursor.place {
            CalendarPlace::Day => None,
            CalendarPlace::More => Some(more_id(date)),
            CalendarPlace::Event(id) => {
                // A bar is drawn from its first day in the week.
                if let Some(event) = self.events.iter().find(|event| event.id == *id)
                    && event.is_bar()
                {
                    day = event.days().0.max(first);
                }
                Some(id.clone())
            }
        };
        let mut path = vec![row_id(first).into(), week_id(first).into(), ElementId::Name(day_id(day))];
        path.extend(place.map(ElementId::Name));
        path
    }

    fn keys(
        &self,
        grid: Stateful<Div>,
        start: Date,
        stops: Rc<std::cell::RefCell<Stops>>,
    ) -> Stateful<Div> {
        let (cursor, week_starts) = (self.cursor.clone(), self.week_starts);
        let (on_cursor, on_activate) = (self.on_cursor.clone(), self.on_activate.clone());
        let drawn = self.drawn.clone();
        grid.on_key_down(move |event, window, cx| {
            let keys = &event.keystroke;
            let modifiers = keys.modifiers;
            if modifiers.control || modifiers.alt || modifiers.platform {
                return;
            }
            let (key, shift) = (keys.key.as_str(), modifiers.shift);
            let date = cursor.date;
            let day = days_between(start, date) as usize;
            let stops = stops.borrow().get(day).cloned().unwrap_or_default();
            let inside = stops.iter().position(|stop| *stop == cursor.place);
            let to = match (key, inside) {
                ("enter" | "space", None) if !shift && !stops.is_empty() => {
                    Some(stops[0].clone())
                }
                ("enter" | "space", _) if !shift => {
                    if let Some(on_activate) = &on_activate {
                        cx.stop_propagation();
                        if !event.is_held {
                            let opened = CalendarOpened {
                                at: cursor.clone(),
                                bounds: drawn.get(),
                                clicked: false,
                            };
                            on_activate(&opened, window, cx);
                        }
                    }
                    return;
                }
                ("escape", Some(_)) => Some(CalendarPlace::Day),
                // Through the day's events, stopping at either end.
                ("up", Some(at)) => Some(stops[at.saturating_sub(1)].clone()),
                ("down", Some(at)) => Some(stops[(at + 1).min(stops.len() - 1)].clone()),
                _ => None,
            };
            let to = match to {
                Some(place) => CalendarCursor { date, place },
                None => match date_key(key, shift, date, week_starts) {
                    Some(date) => CalendarCursor::day(date),
                    None => return,
                },
            };
            if let Some(on_cursor) = &on_cursor {
                cx.stop_propagation();
                // At the first or last of the day's events.
                if to == cursor
                    && !event.is_held
                    && let Some(direction) = skaera::FocusDirection::from_key(key)
                {
                    window.stop_focus(direction);
                }
                on_cursor(&to, window, cx);
            }
        })
    }
}

/// The room a day's number takes, over its events.
const NUMBER_ROOM: f32 = 38.;
/// Between one event and the next under it.
const GAP: f32 = 2.;
/// The same in a row with no height to spare: the number's own, and no more.
const TIGHT_ROOM: f32 = 34.;
/// How many lines a day has room for if they can be made low enough: of more events than
/// that, the last says how many more.
const EVENTS: f32 = 3.;
/// How wide a day is before its timed events say when they are: enough that
/// titles don't pay for it.
const TIME_WIDTH: f32 = 180.;
/// How wide a day is before weekdays are written out, and events have more
/// than their titles.
const NAME_WIDTH: f32 = 90.;
/// How narrow a day is before the months' names over them are cut short.
const SHORT_WIDTH: f32 = 120.;

fn week_id(first: Date) -> SharedString {
    format!("week-{first}").into()
}

fn row_id(first: Date) -> SharedString {
    format!("row-{first}").into()
}

/// What a row of the month shows, all of it but its size.
#[derive(PartialEq)]
struct Shown {
    row: Row,
    /// How many events fit a day, and how tall each is.
    rows: usize,
    line: f32,
    month: Date,
    scrolls: bool,
    clock: CalendarClock,
    /// Its own events, so others coming into the range change nothing.
    events: Vec<CalendarEvent>,
    today: Option<Date>,
    /// Shown chosen, if it's in the row.
    chosen: Option<Date>,
    style: Rc<Style>,
    /// The desktop's large text.
    scale: f32,
}

/// The month at the size it's been given.
#[derive(Clone)]
struct MonthPage {
    view: Rc<MonthView>,
    style: Rc<Style>,
    /// Whether the keyboard is on it, and shows.
    lit: bool,
    /// A day's width.
    width: f32,
    /// How many events fit a day: none in a low window, where a day with any has a dot.
    rows: usize,
    /// The room over them, and how tall each is.
    over: f32,
    line: f32,
    /// Whether a day has room for a title and no more.
    narrow: bool,
    /// The first of the month being shown.
    month: Date,
}

/// How tall each of `rows` rows is in `height`, under the weekdays.
fn row_height(height: f32, rows: usize) -> f32 {
    (height / rows as f32).max(0.)
}

/// The room over a day's events, and how tall each is, in a row this tall. A month is seen
/// whole and has three of a day's events: where they'd not fit at their full height they're
/// lower, down to their words' own.
fn lines(height: f32) -> (f32, f32) {
    let low = ((height - 1. - TIGHT_ROOM) / EVENTS - GAP).floor();
    let full = NUMBER_ROOM + EVENTS * (line_height() + GAP) - GAP <= height;
    match !full && low >= line() {
        true => (TIGHT_ROOM, low.min(line_height())),
        false => (NUMBER_ROOM, line_height()),
    }
}

/// The least height of a row of months that scroll, on a phone: room for a day's number and
/// three lines under it. Upright that's all of a month; lying on its side it's fewer weeks. A
/// keyboard goes by the weeks there are in sight, so elsewhere there's always a month.
fn least_height(window: &Window) -> f32 {
    match window.types_on_screen() {
        true => 1. + TIGHT_ROOM + EVENTS * (line() + GAP),
        false => 0.,
    }
}

/// The room between `row` and the next: for the next month's name.
fn room_after(row: Row, week_starts: Weekday) -> f32 {
    match row.on(1, week_starts).starts_month() {
        true => name_height(),
        false => 0.,
    }
}

/// Which of `row`'s days have none of their month's under them: all of its
/// last week's, and those before that its last week doesn't reach.
fn open_below(row: Row, week_starts: Weekday) -> std::ops::Range<usize> {
    let next = row.on(1, week_starts);
    match next.starts_month() {
        true => 0..row.days,
        false => next.days.min(row.days)..row.days,
    }
}

/// How many of the rows from `first` a page shows whole: one fewer where
/// there's a month's name among them.
fn rows_shown(first: Date, week_starts: Weekday) -> usize {
    let first = Row::of(first, week_starts);
    let named = (1..WEEKS as i32).any(|by| first.on(by, week_starts).starts_month());
    if named { WEEKS - 1 } else { WEEKS }
}

impl MonthPage {
    /// Between an event and its day's edges.
    fn edge(&self) -> f32 {
        if self.narrow { 2. } else { 4. }
    }

    fn shown(&self, week: &Week, row: Row) -> Shown {
        let view = &self.view;
        let last = add_days(row.first, row.days as i32 - 1);
        let bars = week.bars.iter().map(|bar| bar.event);
        let events = bars.chain(week.timed.iter().flatten().copied());
        Shown {
            row,
            rows: self.rows,
            line: self.line,
            month: self.month,
            scrolls: view.scrolling.is_some(),
            clock: view.clock,
            events: events.map(|at| view.events[at].clone()).collect(),
            today: view.today.filter(|today| (row.first..=last).contains(today)),
            chosen: Some(view.cursor.date).filter(|date| (row.first..=last).contains(date)),
            style: self.style.clone(),
            scale: text::scale(),
        }
    }

    fn headings(&self, start: Date) -> Stateful<Div> {
        div()
            .id("weekdays")
            .role(Role::Row)
            .flex()
            .children((0..7).map(|column| {
                let date = add_days(start, column);
                let name = day_name(date.weekday());
                div()
                    .id(name)
                    .role(Role::ColumnHeader)
                    .aria_label(name)
                    .w(px(self.width))
                    .map(|heading| match self.narrow {
                        true => heading.text_center(),
                        false => heading.px(px(space::M)),
                    })
                    .text_size(text::CAPTION.px())
                    .line_height(text::CAPTION.line_px())
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(plain_day(date, true, &self.style))
                    .child(if self.narrow { &name[..1] } else { name })
            }))
    }

    /// A month's name, over its first day. Each day says its month to screen
    /// readers.
    fn name(&self, row: Row) -> Stateful<Div> {
        let name = month_name(row.first);
        let short = self.width < SHORT_WIDTH * text::scale();
        div()
            .id(SharedString::from(format!("month-{}", row.first)))
            .absolute()
            .left(px(self.width * row.column as f32))
            .w(px(self.width))
            .h(px(name_height()))
            .pb(px(space::XS))
            .flex()
            .items_end()
            .map(|place| match self.narrow {
                true => place.justify_center(),
                false => place.px(px(space::M)),
            })
            .whitespace_nowrap()
            .text_size(text::TITLE_4.px())
            .line_height(text::TITLE_4.line_px())
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.style.text)
            .aria_hidden(true)
            .child(if short { &name[..3] } else { name })
    }

    fn week(&self, week: &Week, row: Row) -> Stateful<Div> {
        let style = &self.style;
        let Row { first, days, .. } = row;
        div()
            .id(week_id(first))
            .role(Role::Row)
            .relative()
            .size_full()
            // A bar going on into the next row runs off this one's end.
            .overflow_hidden()
            // Its line's room.
            .pt(px(1.))
            // A line before each day but the first.
            .children((1..days).filter(|_| !self.narrow).map(|day| {
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(self.width * day as f32))
                    .w(px(1.))
                    .bg(style.divider)
            }))
            // Every day's ground first: a bar runs on over the days after its
            // own, and they mustn't cover it.
            .children((0..days).map(|day| {
                let date = add_days(first, day as i32);
                let chosen_day = self.view.cursor == CalendarCursor::day(date);
                pressed(
                    div()
                        .id(("day-fill", day))
                        .absolute()
                        .debug_selector(move || format!("ground-{date}"))
                        // To the lines between days, for a press beside one to count too.
                        .left(px(self.width * day as f32))
                        .w(px(self.width))
                        .top_0()
                        .bottom_0()
                        .child(div().absolute().inset(px(2.)).child(press_fill(
                            format!("day-fill-{day}-press"),
                            Fill {
                                rest: self.style.hover.opacity(0.),
                                hover: self.style.hover.opacity(0.),
                                pressed: self.style.pressed,
                                radius: radius::CONTROL,
                                spring: false,
                            },
                        ))),
                    CalendarCursor::day(date),
                    self.view.open_days,
                    chosen_day.then_some(&self.view.drawn),
                    self.view.on_cursor.clone(),
                    self.view.on_activate.clone(),
                )
            }))
            // An event that's moved goes to its new day, and a new one grows in.
            .child({
                let places = Places::within();
                let at = |event: usize| &self.view.events[event];
                let layout: Vec<_> = week
                    .bars
                    .iter()
                    .map(|bar| bar.event)
                    .chain(week.timed.iter().flatten().copied())
                    .map(|event| (at(event).id.clone(), format!("{:?}", at(event).time)))
                    .collect();
                let days = (0..days).map(|day| self.day(week, row, day, &places));
                let days = div().absolute().inset_0().children(days);
                places.clone().arranges("events", layout, days)
            })
    }

    fn day(&self, week: &Week, row: Row, day: usize, places: &Places) -> Stateful<Div> {
        let (view, style) = (&self.view, &self.style);
        let date = add_days(row.first, day as i32);
        // Months that scroll are all as much shown as each other.
        let inside = view.scrolling.is_some() || date.first_of_month() == self.month;
        let count = on_day(&week.bars, day).count() + week.timed[day].len();
        // A bar's element is in its first day: on the others it's said.
        let going_on: Vec<String> = on_day(&week.bars, day)
            .filter(|(_, bar)| bar.days.start < day || bar.before)
            .map(|(_, bar)| {
                let event = &view.events[bar.event];
                let (from, to) = event.days();
                format!(
                    "{}, day {} of {}",
                    event.title,
                    days_between(from, date) + 1,
                    days_between(from, to) + 1
                )
            })
            .collect();
        let id = day_id(date);
        let selector = id.clone();
        let number = if date.day() == 1 && view.scrolling.is_none() {
            format!("{} 1", &month_name(date)[..3])
        } else {
            date.day().to_string()
        };
        let to = CalendarCursor::day(date);
        let drawn = Drawn::default();
        let bounds = drawn.clone();
        let (on_cursor, on_activate) = (view.on_cursor.clone(), view.on_activate.clone());
        let bars = week.bars.iter().enumerate().filter_map(|(at, bar)| {
            let shown = week.shown[at] && bar.days.start == day;
            shown.then(|| {
                // One going on past the row runs off its end.
                let on = radius::CONTROL;
                let edges = [bar.before, bar.after].map(|past| if past { -on } else { self.edge() });
                let width = self.width * bar.days.len() as f32 - edges[0] - edges[1];
                let element = self
                    .event(bar.event, date, bar.lane, true)
                    .left(px(edges[0]))
                    .w(px(width))
                    .when(bar.before, |bar| bar.pl(px(on)));
                places.holds(view.events[bar.event].id.clone(), element)
            })
        });
        let slots = &week.slots[day];
        let timed = slots.timed.iter().map(|&(nth, row)| {
            let event = week.timed[day][nth];
            let element = self
                .event(event, date, row, false)
                .left(px(self.edge()))
                .w(px(self.width - self.edge() * 2.));
            places.holds(view.events[event].id.clone(), element)
        });
        div()
            .id(id.clone())
            .debug_selector(move || selector.to_string())
            .role(Role::GridCell)
            .aria_label(spoken_day(date, view.today, count))
            .aria_selected(view.cursor.date == date)
            .aria_column_index(row.column + day)
            .when(!going_on.is_empty(), |cell| {
                cell.aria_description(going_on.join(", "))
            })
            .child(remember(&drawn))
            .on_a11y_action(skaera::AccessibleAction::Click, move |_, window, cx| {
                if let Some(on_cursor) = &on_cursor {
                    on_cursor(&to, window, cx);
                }
                if let Some(on_activate) = &on_activate {
                    let opened = CalendarOpened {
                        at: to.clone(),
                        bounds: bounds.get(),
                        clicked: false,
                    };
                    on_activate(&opened, window, cx);
                }
            })
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(self.width * day as f32))
            .w(px(self.width))
            .child(
                div()
                    .absolute()
                    .top(px(6.))
                    .map(|number| match self.narrow {
                        true => number.left_0().right_0().flex().justify_center(),
                        false => number.left(px(5.)),
                    })
                    .child(
                        day_number(
                            format!("number-{date}"),
                            number,
                            view.today == Some(date),
                            view.cursor.date == date,
                            plain_day(date, inside, style),
                            style,
                        )
                        .when(self.rows == 0 && count > 0, |number| {
                            number.child(
                                div()
                                    .debug_selector(move || format!("dot-{date}"))
                                    .absolute()
                                    .top_full()
                                    .left_0()
                                    .right_0()
                                    .pt(px(2.))
                                    .flex()
                                    .justify_center()
                                    .child(div().size(px(4.)).rounded_full().bg(style.muted)),
                            )
                        }),
                    ),
            )
            .children(bars)
            .children(timed)
            .when(slots.hidden > 0, |cell| {
                let to = CalendarCursor::more(date);
                let on_it = self.lit && view.cursor == to;
                let more = self.placed(
                    more_box(date, slots.hidden, self.narrow, on_it, style),
                    self.rows - 1,
                    to,
                    more_id(date),
                );
                cell.child(more.left(px(self.edge())).w(px(self.width - self.edge() * 2.)))
            })
            .when(self.lit && view.cursor == CalendarCursor::day(date), |cell| {
                // Inset, so the ring clears the days beside it.
                cell.when_some(view.ring.clone(), |cell, ring| {
                    cell.child(
                        div()
                            .absolute()
                            .inset(px(4.))
                            .child(ring.marker(id.into(), radius::CONTROL, view.focus.clone())),
                    )
                })
            })
    }

    fn event(&self, at: usize, date: Date, row: usize, filled: bool) -> Stateful<Div> {
        let event = &self.view.events[at];
        let to = CalendarCursor::event(date, event.id.clone());
        // On any of a bar's days the keyboard is on the whole bar.
        let on_it = self.lit
            && self.view.cursor.place == to.place
            && (self.view.cursor.date == date
                || filled && (event.days().0..=event.days().1).contains(&self.view.cursor.date)
                    && self.view.row_of(date) == self.view.row_of(self.view.cursor.date)
                    && self.view.cursor.date >= date);
        let note = event
            .start()
            .filter(|_| !filled && self.width >= TIME_WIDTH * text::scale())
            .map(|start| self.view.clock.words(start.time()).into());
        let look = match (self.narrow, filled) {
            (true, _) => Look::Chip,
            (_, true) => Look::Bar,
            _ => Look::Line,
        };
        let element = event_box(event, look, note, on_it, self.view.clock, &self.style).role(Role::Button);
        let id = format!("{}-{date}", event.id).into();
        self.placed(element, row, to, id)
    }

    /// `element` in row `row` of its day, opened by a click, with the ring
    /// on it (called `ring`) while it's the cursor.
    fn placed(
        &self,
        element: Stateful<Div>,
        row: usize,
        to: CalendarCursor,
        ring: SharedString,
    ) -> Stateful<Div> {
        let view = &self.view;
        let selector = ring.clone();
        let here = view.cursor.place == to.place
            && view.cursor.date >= to.date
            && view.row_of(to.date) == view.row_of(view.cursor.date);
        let on_it = self.lit && here;
        let element = element
            .debug_selector(move || selector.to_string())
            .absolute()
            .top(px(self.over + row as f32 * (self.line + GAP)))
            .h(px(self.line))
            .when_some(view.ring.clone().filter(|_| on_it), |element, marker| {
                element.child(marker.marker(ring.into(), radius::CONTROL, view.focus.clone()))
            });
        pressed(
            element,
            to,
            true,
            here.then_some(&view.drawn),
            view.on_cursor.clone(),
            view.on_activate.clone(),
        )
        // The day behind it isn't pressed.
        .block_mouse_except_scroll()
    }
}

impl RenderOnce for MonthView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style, window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_months_last_days_are_closed_underneath() {
        let below = |month, day| {
            let row = Row::of(Date::constant(2026, month, day), Weekday::Monday);
            open_below(row, Weekday::Monday)
        };
        // Thursday 31 December: the week before has three days past it.
        assert_eq!(below(12, 28), 0..4);
        assert_eq!(below(12, 21), 4..7);
        assert!(below(12, 14).is_empty());
        // May ends with a Sunday, and starts with a Friday.
        assert_eq!(below(5, 25), 0..7);
        assert!(below(5, 18).is_empty());
        assert!(below(5, 1).is_empty());
    }
}
