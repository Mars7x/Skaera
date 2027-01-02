//! A month of days, one to be chosen: [`Calendar`].

use super::wheel::{self, Wheel};
use super::layout::{add_days, add_months, days_between, month_weeks, week_start};
use super::*;
use crate::button::{Button, ButtonSize};
use crate::focus::Ring;
use crate::navigation::PagerState;
use crate::press::{Drawn, drawn_press_fill};
use skaera::{AnyElement, FocusHandle, Haptic, Role, relative};

type OnDate = Rc<dyn Fn(&Date, &mut Window, &mut App)>;
type HasEvents = Rc<dyn Fn(Date) -> bool>;

/// Whether a [`Calendar`]'s month and year are being turned to, and where their wheels have
/// got to: kept by the app from frame to frame.
#[derive(Clone)]
pub struct CalendarWheels {
    open: Rc<Cell<bool>>,
    months: PagerState,
    years: PagerState,
    /// The day they're turned to, which may be ahead of the one drawn.
    now: Rc<Cell<Date>>,
}

impl Default for CalendarWheels {
    fn default() -> Self {
        CalendarWheels {
            open: Rc::default(),
            months: PagerState::wheel(),
            years: PagerState::wheel(),
            now: Rc::default(),
        }
    }
}

impl CalendarWheels {
    /// Back to the days, with the wheels in their places: for when the calendar's opened.
    pub fn close(&self) {
        self.open.set(false);
        self.months.rest();
        self.years.rest();
    }
}

/// The years there are to turn to.
const YEARS: std::ops::RangeInclusive<i16> = 1..=9999;

/// `date` with its month turned `months` on, round and round one year, and its year `years`.
/// A day the month hasn't got is its last.
fn turned(date: Date, months: i32, years: i32) -> Date {
    let month = (i32::from(date.month()) - 1 + months).rem_euclid(12) as i8 + 1;
    let year = (i32::from(date.year()) + years).clamp((*YEARS.start()).into(), (*YEARS.end()).into());
    let first = Date::constant(year as i16, month, 1);
    add_days(first, i32::from(date.day().min(first.days_in_month())) - 1)
}

/// A month of days, one chosen: in a sidebar, or in a [`crate::Popover`] under
/// a date.
///
/// It shows the month its cursor is in, and no other's days: the arrows by the month's name move
/// the cursor by a month, and the keyboard by days. Choosing a day is
/// another matter ([`Calendar::on_select`]), so looking through the months
/// chooses nothing.
///
/// One Tab stop: the arrows move by day and on into the next month, Home and
/// End to the week's ends, Page Up and Page Down by month (by year with
/// Shift), and Enter or Space chooses. Screen readers hear a grid named by its
/// month, weekdays heading its columns.
///
/// A swipe turns it a month on or back, as the arrows do.
#[derive(Clone, IntoElement)]
pub struct Calendar {
    id: SharedString,
    cursor: Date,
    selected: Option<Date>,
    today: Option<Date>,
    week_starts: Weekday,
    day_size: f32,
    touch: bool,
    heading: bool,
    years: bool,
    wheels: Option<CalendarWheels>,
    week_numbers: bool,
    showing: Option<(Date, Date)>,
    one_week: bool,
    has_events: Option<HasEvents>,
    weekdays: bool,
    going: f32,
    sliding: bool,
    focus: Option<FocusHandle>,
    ring: Option<Ring>,
    on_cursor: Option<OnDate>,
    on_select: Option<OnDate>,
}

impl Calendar {
    /// The month holding `cursor`, the day the keyboard is on.
    pub fn new(id: impl Into<SharedString>, cursor: Date) -> Self {
        Calendar {
            id: id.into(),
            cursor,
            selected: None,
            today: None,
            week_starts: Weekday::Monday,
            day_size: 34.,
            touch: false,
            heading: true,
            years: false,
            wheels: None,
            week_numbers: false,
            showing: None,
            one_week: false,
            has_events: None,
            weekdays: true,
            going: 0.,
            sliding: false,
            focus: None,
            ring: None,
            on_cursor: None,
            on_select: None,
        }
    }

    /// The day chosen, filled.
    pub fn selected(mut self, date: Option<Date>) -> Self {
        self.selected = date;
        self
    }

    /// Today, its number red, or its fill where it's selected.
    pub fn today(mut self, date: Date) -> Self {
        self.today = Some(date);
        self
    }

    /// The day weeks start on; Monday, unless said.
    pub fn week_starts(mut self, day: Weekday) -> Self {
        self.week_starts = day;
        self
    }

    /// How tall and wide a day is at most: 34 points, or more to touch.
    pub fn day_size(mut self, size: f32) -> Self {
        self.day_size = size;
        self
    }

    /// The arrows sized for a touchscreen. The days are as
    /// [`Calendar::day_size`] says.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// Whether the month's name and its arrows are over the days, as they
    /// are unless said: not where the page says the month and has arrows of
    /// its own.
    pub fn heading(mut self, heading: bool) -> Self {
        self.heading = heading;
        self
    }

    /// Whether the year has arrows of its own beside the month's, for going
    /// far.
    pub fn year_arrows(mut self, arrows: bool) -> Self {
        self.years = arrows;
        self
    }

    /// Makes the month's name a button that turns the days into wheels for the month and the
    /// year, and back: for a day that may be far off, such as a birthday.
    pub fn wheels(mut self, wheels: &CalendarWheels) -> Self {
        self.wheels = Some(wheels.clone());
        self
    }

    /// Whether each week's number, as ISO 8601 counts them, is before it.
    pub fn week_numbers(mut self, numbers: bool) -> Self {
        self.week_numbers = numbers;
        self
    }

    /// Whether only the cursor's week shows: a strip of days, for over a
    /// [`WeekView`] of a day or two on a phone.
    pub fn one_week(mut self, one: bool) -> Self {
        self.one_week = one;
        self
    }

    /// Whether the weekdays' letters are over the days, as they are unless
    /// said: not where [`weekday_letters`](Self::weekday_letters) are over
    /// weeks that slide by under them.
    pub fn weekdays(mut self, shown: bool) -> Self {
        self.weekdays = shown;
        self
    }

    /// The weekdays' letters by themselves, for weeks starting on `start`.
    /// Each day says its own to a screen reader, so these aren't read out.
    pub fn weekday_letters(start: Weekday, style: &Style) -> Stateful<Div> {
        let day = |column| add_days(week_start(Date::constant(2024, 1, 7), start), column);
        letters((0..7).map(day), style).id("weekday-letters").aria_hidden(true)
    }

    /// How many days on from where they are the fill and the band are drawn:
    /// going along with a swipe over the days shown elsewhere. The band
    /// slides, and the fill goes from one day as it comes to the next.
    pub fn going(mut self, days: f32) -> Self {
        self.going = days;
        self
    }

    /// Whether the days are sliding by: none lights up then, for the pointer
    /// they pass under.
    pub fn sliding(mut self, sliding: bool) -> Self {
        self.sliding = sliding;
        self
    }

    /// The `count` days from `first` with a band behind them: those a
    /// [`WeekView`] beside it shows.
    pub fn showing(mut self, first: Date, count: usize) -> Self {
        self.showing = Some((first, add_days(first, count as i32 - 1)));
        self
    }

    /// Which days have events: each has a dot under its number.
    pub fn has_events(mut self, has: impl Fn(Date) -> bool + 'static) -> Self {
        self.has_events = Some(Rc::new(has));
        self
    }

    /// The keyboard: with it the days are a Tab stop, their arrows moving
    /// the cursor.
    pub fn focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// The window's focus ring, round the day the keyboard is on and the
    /// month's arrows.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// What moving the cursor does: keep the date, to be given back.
    pub fn on_cursor(mut self, handler: impl Fn(&Date, &mut Window, &mut App) + 'static) -> Self {
        self.on_cursor = Some(Rc::new(handler));
        self
    }

    /// What choosing a day does (a click, Enter or Space). The cursor moves
    /// to it first.
    pub fn on_select(mut self, handler: impl Fn(&Date, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }

    /// The calendar drawn in `style`.
    pub fn build(self, style: &Style, window: &Window, cx: &App) -> Div {
        let header = self.heading.then(|| self.header(style, cx));
        let Some(wheels) = self.wheels.clone() else {
            let days = self.month(style, window);
            return div().w_full().flex().flex_col().children(header).child(days);
        };
        // As tall either way, so the card they're in stays as it is.
        let weeks = if self.one_week { 1. } else { 6. };
        let letters = if self.weekdays { line() + space::S } else { 0. };
        let tall = self.row_height() * weeks + letters;
        let (id, open) = (format!("{}-turns", self.id), wheels.open.get());
        let days = match open {
            true => self.turning(&wheels, style, cx).into_any_element(),
            false => self.month(style, window),
        };
        let days = crate::motion::crossfade(id, open, style.main, days);
        let days = div().relative().w_full().h(px(tall)).child(days);
        div().w_full().flex().flex_col().children(header).child(days)
    }

    /// The days, which a swipe turns to another month's where they can be.
    fn month(self, style: &Style, window: &Window) -> AnyElement {
        if self.one_week || self.on_cursor.is_none() {
            return self.days(style, window).into_any_element();
        }
        let style = style.clone();
        Months { calendar: self, style }.into_any_element()
    }

    /// The wheels for the month and the year.
    fn turning(&self, wheels: &CalendarWheels, style: &Style, cx: &App) -> Div {
        wheels.now.set(self.cursor);
        let wheel = |name: &str, label, state, width, by: fn(Date, i32) -> Date, says: fn(Date) -> SharedString| {
            let (now, on_cursor) = (wheels.now.clone(), self.on_cursor.clone());
            let year = self.cursor.year();
            let ends = name == "year";
            Wheel {
                id: format!("{}-{name}", self.id).into(),
                label,
                state,
                back: ends.then(|| (year - YEARS.start()).max(0) as usize),
                on: ends.then(|| (YEARS.end() - year).max(0) as usize),
                width,
                words: &|on| says(by(self.cursor, on)),
                turn: Rc::new(move |on, window, cx| {
                    now.set(by(now.get(), on));
                    if let Some(on_cursor) = &on_cursor {
                        on_cursor(&now.get(), window, cx);
                    }
                }),
                ring: self.ring.as_ref(),
            }
            .build(style, cx)
        };
        let month = wheel(
            "month",
            "Month",
            &wheels.months,
            124.,
            |date, on| turned(date, on, 0),
            |date| month_name(date).into(),
        );
        let year = wheel(
            "year",
            "Year",
            &wheels.years,
            72.,
            |date, on| turned(date, 0, on),
            |date| date.year().to_string().into(),
        );
        let wheels = wheel::side_by_side(style).child(month).child(year);
        div().size_full().flex().items_center().child(wheels)
    }

    /// The month's name, as a button for its wheels.
    fn title(&self, wheels: &CalendarWheels, style: &Style, cx: &App) -> Stateful<Div> {
        let id = SharedString::from(format!("{}-title", self.id));
        let (selector, open) = (id.clone(), wheels.open.clone());
        let turning = wheels.clone();
        let button = Button::new(id.clone())
            .flat()
            .size(ButtonSize::Small)
            .touch(self.touch)
            .label(month_title(self.cursor))
            .chevron(true)
            .chosen(open.get())
            .on_click(move |_, window, _| {
                let to = !open.get();
                turning.close();
                open.set(to);
                window.refresh();
            })
            .build(style)
            .debug_selector(move || selector.to_string());
        match &self.ring {
            Some(ring) => ring.control(button, id.into(), radius::HIGHLIGHT, cx),
            None => button,
        }
    }

    fn header(&self, style: &Style, cx: &App) -> Div {
        let arrow = |name: &str, icon: &'static str, label: &'static str, months: i32| {
            let id = SharedString::from(format!("{}-{name}", self.id));
            let to = add_months(self.cursor, months);
            let button = Button::new(id.clone())
                .flat()
                .size(ButtonSize::Icon)
                .touch(self.touch)
                .icon(icon)
                .label(label)
                .when_some(self.on_cursor.clone(), |button, on_cursor| {
                    button.on_click(move |_, window, cx| on_cursor(&to, window, cx))
                })
                .build(style)
                .debug_selector({
                    let id = id.clone();
                    move || id.to_string()
                });
            match &self.ring {
                Some(ring) => ring.control(button, id.into(), radius::HIGHLIGHT, cx),
                None => button,
            }
        };
        let named = |words: String| {
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_center()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(text::BODY.px())
                .text_color(style.text)
                .child(words)
        };
        if self.years {
            let pair = || div().min_w_0().flex().items_center();
            return div()
                .flex()
                .items_center()
                .pb(px(space::XS))
                .child(
                    pair()
                        .flex_1()
                        .child(arrow("previous", "go-previous", "Previous month", -1))
                        .child(named(month_name(self.cursor).to_string()))
                        .child(arrow("next", "go-next", "Next month", 1)),
                )
                .child(
                    pair()
                        .child(arrow("previous-year", "go-previous", "Previous year", -12))
                        .child(named(self.cursor.year().to_string()).px(px(space::XS)))
                        .child(arrow("next-year", "go-next", "Next year", 12)),
                );
        }
        if let Some(wheels) = &self.wheels {
            return div()
                .flex()
                .items_center()
                .pb(px(space::XS))
                .child(self.title(wheels, style, cx))
                .child(div().flex_1())
                .child(arrow("previous", "go-previous", "Previous month", -1))
                .child(arrow("next", "go-next", "Next month", 1));
        }
        div()
            .flex()
            .items_center()
            .pl(px(space::S))
            .pb(px(space::XS))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(text::BODY.px())
                    .text_color(style.text)
                    .child(month_title(self.cursor)),
            )
            .child(arrow("previous", "go-previous", "Previous month", -1))
            .child(arrow("next", "go-next", "Next month", 1))
    }

    fn days(self, style: &Style, window: &Window) -> Stateful<Div> {
        let (start, weeks) = match self.one_week {
            true => (super::WeekView::start(self.cursor, self.week_starts), 1),
            // Six weeks of every month, so what's under it stays put.
            false => (month_weeks(self.cursor, self.week_starts).0, 6),
        };
        let keyboard = self
            .focus
            .as_ref()
            .is_some_and(|focus| focus.is_focused(window) && window.focus_visible());
        let week_id = |week: usize| SharedString::from(format!("{}-week-{week}", self.id));
        let headings = self.weekdays.then(|| {
            letters((0..7).map(|column| add_days(start, column)), style)
                .id(SharedString::from(format!("{}-weekdays", self.id)))
                .role(Role::Row)
        });
        let rows = (0..weeks).map(|week| {
            let first = add_days(start, week as i32 * 7);
            div()
                .id(week_id(week))
                .role(Role::Row)
                .relative()
                .flex()
                .children(self.band(first, style))
                .when(self.week_numbers, |row| {
                    row.child(self.week_number(first, week_id(week), style))
                })
                .children((0..7).map(|column| {
                    let date = add_days(start, (week * 7 + column) as i32);
                    self.day(date, column, keyboard, style)
                }))
        });
        let at = layout::days_between(start, self.cursor) as usize;
        let selector = self.id.clone();
        div()
            .id(self.id.clone())
            .debug_selector(move || selector.to_string())
            .role(Role::Grid)
            .aria_label(month_title(self.cursor))
            .aria_row_count(weeks + usize::from(self.weekdays))
            .aria_column_count(7)
            .flex()
            .flex_col()
            .children(headings)
            .children(rows)
            .when_some(self.focus.clone(), |grid, focus| {
                grid.track_focus(&focus.tab_stop(true))
                    .aria_active_descendant([
                        week_id(at / 7).into(),
                        skaera::ElementId::Name(day_id(self.cursor)),
                    ])
            })
            .on_key_down(move |event, window, cx| {
                let keys = &event.keystroke;
                let modifiers = keys.modifiers;
                if modifiers.control || modifiers.alt || modifiers.platform {
                    return;
                }
                if let ("enter" | "space", false) = (keys.key.as_str(), modifiers.shift) {
                    if let Some(on_select) = &self.on_select {
                        cx.stop_propagation();
                        if !event.is_held {
                            on_select(&self.cursor, window, cx);
                        }
                    }
                } else if let (Some(to), Some(on_cursor)) = (
                    date_key(&keys.key, modifiers.shift, self.cursor, self.week_starts),
                    &self.on_cursor,
                ) {
                    cx.stop_propagation();
                    on_cursor(&to, window, cx);
                }
            })
    }

    /// The number of the week from `first`: its Thursday's, which is in the
    /// same ISO week whichever day weeks start on.
    fn week_number(&self, first: Date, week: SharedString, style: &Style) -> Stateful<Div> {
        let thursday = (0..7)
            .map(|day| add_days(first, day))
            .find(|day| day.weekday() == Weekday::Thursday)
            .unwrap_or(first);
        let number = thursday.iso_week_date().week();
        div()
            .id(SharedString::from(format!("{week}-number")))
            .role(Role::RowHeader)
            .aria_label(format!("Week {number}"))
            .relative()
            .flex_1()
            .min_w_0()
            .h(px(self.day_size))
            .flex()
            .items_center()
            .justify_center()
            .text_size(text::CAPTION.px())
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(style.muted)
            .child(number.to_string())
    }

    /// Whether `date` shows: a month has its own days and no others.
    fn shows(&self, date: Date) -> bool {
        self.one_week || date.first_of_month() == self.cursor.first_of_month()
    }

    /// The band behind the days being shown, in the week from `first`: round
    /// wherever it stops. A strip's runs on past its end, onto the next.
    fn band(&self, first: Date, style: &Style) -> Option<Div> {
        let (from, to) = self.showing?;
        let from = days_between(first, from) as f32 + self.going;
        let to = days_between(first, to) as f32 + self.going;
        let (from, to) = match self.one_week {
            // Each week it's partly over draws its part.
            true => (to > -1. && from < 7.).then_some((from, to))?,
            false => {
                let inside = |column: &i32| self.shows(add_days(first, *column));
                let first = (0..7).find(inside)?;
                let last = (0..7).rev().find(inside)?;
                (from.max(first as f32), to.min(last as f32))
            }
        };
        if from > to {
            return None;
        }
        let round = px(self.day_size / 2.);
        // The week's number, where there is one, is as wide as a day.
        let before = if self.week_numbers { 1. } else { 0. };
        let middle = |column: f32| (column + before + 0.5) / (7. + before);
        let band = div()
            .absolute()
            .top_0()
            .h(px(self.day_size))
            .left(relative(middle(from)))
            .ml(-round)
            .right(relative(1. - middle(to)))
            .mr(-round)
            .rounded(px(radius::HIGHLIGHT))
            .bg(style.selected);
        Some(div().absolute().inset_0().overflow_hidden().child(band))
    }

    /// How tall a week is.
    fn row_height(&self) -> f32 {
        // The dots are under the days. Without them, the focus ring round one
        // day still stands clear of the days over and under it.
        self.day_size + if self.has_events.is_some() { 10. } else { crate::focus::REACH + 1.5 }
    }

    fn day(&self, date: Date, column: usize, keyboard: bool, style: &Style) -> Stateful<Div> {
        if !self.shows(date) {
            return div()
                .id(("no-day", column))
                .flex_1()
                .min_w_0()
                .h(px(self.row_height()));
        }
        let id = day_id(date);
        let selected = self.selected == Some(date);
        let on_it = keyboard && date == self.cursor;
        let today = self.today == Some(date);
        let plain = plain_day(date, true, style);
        // How much of the fill is on it: all, unless it's on its way.
        let near = self.selected.map_or(0_f32, |selected| {
            let away = days_between(selected, date) as f32 - self.going;
            (1. - away.abs()).max(0.)
        });
        let (_, rest) = super::day_colours(today, false, plain, style);
        let (chosen, ink) = super::day_colours(today, true, plain, style);
        let ink = crate::motion::mix(rest, ink, near);
        let chosen = chosen.unwrap_or(style.selected);
        let events = self.has_events.as_ref().is_some_and(|has| has(date));
        let mut spoken = spoken_day(date, self.today, 0);
        if events {
            spoken.push_str(", has events");
        }
        let selector = id.clone();
        let (on_cursor, on_select) = (self.on_cursor.clone(), self.on_select.clone());
        // Chosen by a press or a key, its circle pops in and its ink fades. On its way with a
        // swipe, both go as the fingers do.
        let swiped = self.sliding || self.going != 0.;
        let circle = if swiped {
            let size = self.day_size * near;
            let circle = div()
                .absolute()
                .top(px((self.day_size - size) / 2.))
                .left(relative(0.5))
                .ml(px(-size / 2.))
                .size(px(size))
                .rounded(px(radius::HIGHLIGHT * near))
                .bg(chosen.opacity((near * 2.).min(1.)));
            (near > 0.).then(|| circle.into_any_element())
        } else {
            let circle = div()
                .absolute()
                .top_0()
                .left(relative(0.5))
                .ml(px(-self.day_size / 2.))
                .size(px(self.day_size))
                .rounded(px(radius::HIGHLIGHT))
                .bg(chosen);
            let chosen = SharedString::from(format!("{id}-chosen"));
            Some(crate::motion::reveal_still(chosen, selected, circle).pops().into_any_element())
        };
        let number = div().relative().child(date.day().to_string());
        // Swiped, it's still the ink that's told, so that it doesn't fade from what it was before
        // the swipe once that's over: the number was gone for a moment.
        let number = crate::press::ink(format!("{id}-fill"), ink, ink, number).at_once(swiped);
        div()
            .id(id.clone())
            .debug_selector(move || selector.to_string())
            .role(Role::GridCell)
            .aria_label(spoken)
            .aria_selected(selected)
            .aria_column_index(column)
            .flex_1()
            .min_w_0()
            .relative()
            .h(px(self.row_height()))
            .flex()
            .justify_center()
            .on_click(move |_, window, cx| {
                if !selected {
                    window.haptic(Haptic::Click);
                }
                if let Some(on_cursor) = &on_cursor {
                    on_cursor(&date, window, cx);
                }
                if let Some(on_select) = &on_select {
                    on_select(&date, window, cx);
                }
            })
            .child(
                div()
                    .relative()
                    .w_full()
                    .max_w(px(self.day_size))
                    .h(px(self.day_size))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(drawn_press_fill(
                        format!("{id}-fill"),
                        Fill {
                            rest: if on_it { style.hover } else { style.hover.opacity(0.) },
                            hover: match self.sliding {
                                true => style.hover.opacity(0.),
                                false => style.hover,
                            },
                            pressed: style.pressed,
                            radius: radius::HIGHLIGHT,
                            spring: false,
                        },
                        // What's felt is its circle coming.
                        Drawn { unfelt: true, ..Drawn::default() },
                    ))
                    // Over it, so it goes with the number and not after it.
                    .children(circle)
                    .child(
                        div()
                            .relative()
                            .text_size(text::SECONDARY.px())
                            .font_weight(if selected || today {
                                FontWeight::SEMIBOLD
                            } else {
                                FontWeight::MEDIUM
                            })
                            .child(number),
                    )
                    .when(events, |day| {
                        day.child(
                            div()
                                .absolute()
                                .top(px(self.day_size + 2.))
                                .size(px(4.))
                                .rounded_full()
                                .bg(style.muted),
                        )
                    })
                    .when(on_it, |day| {
                        day.when_some(self.ring.clone(), |day, ring| {
                            day.child(ring.marker(
                                id.clone().into(),
                                radius::HIGHLIGHT,
                                self.focus.clone(),
                            ))
                        })
                    }),
            )
    }
}

/// A calendar's days, with the months before and after a swipe away.
#[derive(IntoElement)]
struct Months {
    calendar: Calendar,
    style: Style,
}

/// Where its months are, and the one last drawn.
#[derive(Default)]
struct Turning {
    pages: PagerState,
    month: Rc<Cell<Option<Date>>>,
}

impl RenderOnce for Months {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Months { calendar, style } = self;
        let id = SharedString::from(format!("{}-months", calendar.id));
        let turning = window.use_keyed_state(id.clone(), cx, |_, _| Turning::default());
        let (pages, month) = {
            let turning = turning.read(cx);
            (turning.pages.clone(), turning.month.clone())
        };
        let now = calendar.cursor.first_of_month();
        // The arrows and keys turn it as a swipe does.
        if let Some(before) = month.replace(Some(now)).filter(|before| *before != now)
            && crate::motion::animate(cx)
        {
            pages.slide(if now > before { 1 } else { -1 });
        }
        let start = week_start(calendar.cursor, calendar.week_starts);
        let headings = calendar.weekdays.then(|| {
            let dates = (0..7).map(|column| add_days(start, column));
            // Each day says its own to a screen reader.
            letters(dates, &style)
                .id(SharedString::from(format!("{}-weekdays", calendar.id)))
                .aria_hidden(true)
                .when(calendar.week_numbers, |row| row.pl(relative(1. / 8.)))
        });
        /// Room over the first week for the focus ring round a day of it.
        const ROOM: f32 = crate::focus::REACH + 1.;
        let tall = calendar.row_height() * 6. + ROOM;
        let turns = calendar.on_cursor.clone();
        let cursor = calendar.cursor;
        let mut pager = crate::navigation::Pager::new(id, &pages).on_turn(move |by, window, cx| {
            let to = add_months(cursor, *by);
            month.set(Some(to.first_of_month()));
            if let Some(turns) = &turns {
                turns(&to, window, cx);
            }
        });
        for at in pages.in_sight(1) {
            let mut days = calendar.clone().weekdays(false);
            if at != 0 {
                // Only the one that's staying has the keyboard.
                days.cursor = add_months(now, at);
                (days.focus, days.ring) = (None, None);
            }
            pager = pager.page(at, div().pt(px(ROOM)).child(days.days(&style, window)));
        }
        let pager = div().w_full().h(px(tall)).mt(px(-ROOM)).child(pager.build(window));
        div().w_full().flex().flex_col().children(headings).child(pager)
    }
}

/// The letters of the weekdays of `dates`, over them.
fn letters(dates: impl Iterator<Item = Date>, style: &Style) -> Div {
    div().flex().children(dates.map(|date| {
        let name = day_name(date.weekday());
        div()
            .id(name)
            .role(Role::ColumnHeader)
            .aria_label(name)
            .flex_1()
            .min_w_0()
            .text_center()
            .text_size(text::CAPTION.px())
            .line_height(px(line() + space::S))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(plain_day(date, true, style))
            .child(&name[..1])
    }))
}

/// Where a key moves a cursor going by days: `None` for a key that doesn't.
pub(super) fn date_key(key: &str, shift: bool, at: Date, week: Weekday) -> Option<Date> {
    Some(match (key, shift) {
        ("left", false) => add_days(at, -1),
        ("right", false) => add_days(at, 1),
        ("up", false) => add_days(at, -7),
        ("down", false) => add_days(at, 7),
        ("home", false) => week_start(at, week),
        ("end", false) => add_days(week_start(at, week), 6),
        ("pageup", false) => add_months(at, -1),
        ("pagedown", false) => add_months(at, 1),
        ("pageup", true) => add_months(at, -12),
        ("pagedown", true) => add_months(at, 12),
        _ => return None,
    })
}

impl RenderOnce for Calendar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A month's turned to within its year, and a year with the month and day kept.
    #[test]
    fn a_far_off_month_is_turned_to() {
        let day = Date::constant;
        assert_eq!(turned(day(2026, 12, 21), 1, 0), day(2026, 1, 21));
        assert_eq!(turned(day(2026, 1, 21), -1, 0), day(2026, 12, 21));
        assert_eq!(turned(day(2026, 12, 21), 0, -36), day(1990, 12, 21));
        assert_eq!(turned(day(2024, 2, 29), 0, 1), day(2025, 2, 28));
        assert_eq!(turned(day(2026, 12, 21), 0, 9000), day(9999, 12, 21));
    }

    /// A strip with this day of January chosen, so far along its way there.
    struct Strip(i8, f32);

    impl skaera::Render for Strip {
        fn render(&mut self, window: &mut Window, cx: &mut skaera::Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let day = Date::constant(2027, 1, self.0);
            let strip = Calendar::new("days", day)
                .selected(Some(day))
                .going(self.1)
                .day_size(34.)
                .heading(false)
                .weekdays(false)
                .one_week(true);
            div().w(px(420.)).child(strip.build(&style, window, cx))
        }
    }

    /// The number of the day a swipe ends on has its circle's ink from the first frame there.
    #[skaera::test]
    fn a_day_a_swipe_ends_on_keeps_its_number(cx: &mut skaera::TestAppContext) {
        let accent = crate::style::DEFAULT_ACCENT;
        cx.update(|cx| {
            cx.set_animations_enabled(true);
            cx.set_global(Style::for_scheme("Inter".into(), false, accent));
        });
        crate::motion::freeze_clock(Some(crate::motion::now()));
        let (strip, window) = cx.add_window_view(|_, _| Strip(5, 0.));
        let mut ink = |day, going| {
            strip.update(window, |strip, cx| {
                *strip = Strip(day, going);
                cx.notify();
            });
            window.run_until_parked();
            let day = format!("{}-fill", day_id(Date::constant(2027, 1, day)));
            crate::press::INKED.with_borrow(|inked| inked[&day].l)
        };
        let there = ink(5, 0.);
        assert!(ink(6, 0.) > there + 0.3, "pressed, it fades to it");
        assert!(ink(7, -0.5) > there + 0.2, "on its way");
        ink(7, -0.01);
        assert!((ink(7, 0.) - there).abs() < 0.02, "it's there");
        crate::motion::freeze_clock(None);
    }

    #[test]
    fn the_ring_round_a_day_is_clear_of_the_days_over_and_under_it() {
        let calendar = Calendar::new("calendar", Date::constant(2026, 12, 12));
        let apart = calendar.row_height() - calendar.day_size;
        assert!(apart > crate::focus::REACH + 1., "{apart}");
    }
}
