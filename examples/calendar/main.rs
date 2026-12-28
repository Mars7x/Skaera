//! A calendar round a made-up December, with a sidebar with a small month over
//! the calendars, beside a month, a week or an agenda (`MonthView`,
//! `WeekView`, rows), and a foot to go through them.
//!
//! Click an event to see it, change it or delete it; click an empty time to
//! add one (or, from the keyboard, Enter on its day). The sidebar is a flap,
//! put away and brought back from the header; the end of a calendar's row in it opens
//! its colour. Nothing is kept: it's all in memory.
//!
//! Everything goes on without end: swipe sideways through the weeks, or up
//! and down through the months (`Pager`). At a phone's width the week is two
//! days' hours under a strip of the days round them, a tap on a day of the
//! month opens it there, and calendars and events open as sheets.
//!
//! `cargo run -p skaera-examples --example calendar` (`-- month` or
//! `-- agenda` opens on that)

mod cards;
mod data;
mod draft;

use data::{Entry, Source, agenda, clock, entries, sources};
use draft::Draft;
use skaera::widgets::calendar::{Date, DateTime, Time, Weekday};
use skaera::widgets::dialog::content_palette;
use skaera::widgets::icons::icon;
use skaera::widgets::menu::Align;
use skaera::widgets::motion::{self, OpeningRows, Presence};
use skaera::widgets::navigation::{breakpoints, floating_room, page_title};
use skaera::widgets::style::{radius, space, text};
use skaera::widgets::{
    ActionRow, Button, ButtonSize, Calendar, CalendarColour, CalendarCursor, CalendarEvent,
    CalendarOpened, CalendarPlace, CalendarSlot, CheckButton, EventTime, HeaderBar, Menu,
    MenuButton, MenuItem, MonthView, NavigationPage, OverlaySplitView, Pager, PagerState, Popover, PreferencesGroup,
    ScrollBar, ScrolledWindow, SearchBar, SearchEntry, StatusIndicator, StatusPage, Style,
    TextInput, TextInputEvent, ViewSwitcher, ViewSwitcherBar, ViewSwitcherItem, WeekView,
    focus::Ring, input::search, window,
};
use skaera::{
    ElementId, AnyElement, App, Application, AssetSource, Bounds, Context, Div, Entity, FocusHandle,
    Focusable, FontWeight, Hsla, KeyDownEvent, Pixels, ScrollHandle, SharedString, Stateful,
    Window, WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowOptions, canvas, kept, Kept,
    div, prelude::*, px, rgb, size,
};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// When it is, in the sample.
const NOW: DateTime = DateTime::constant(2026, 12, 21, 16, 15, 0, 0);

#[derive(Clone, Copy, PartialEq)]
enum View {
    Month,
    Week,
    Agenda,
}

/// The highest a window is that has little room for more than its page.
const LOW: f32 = 480.;

const VIEWS: [(View, &str, &str); 3] = [
    (View::Month, "Month", "view-month"),
    (View::Week, "Week", "view-week"),
    (View::Agenda, "Agenda", "view-agenda"),
];

/// How the window lays out, by its width.
#[derive(Clone, Copy, PartialEq)]
enum Room {
    /// One thing at a time, the calendars a sheet.
    Phone,
    /// The sidebar put away until it's asked for, so a week has the width.
    Narrow,
    Wide,
}

impl Room {
    fn of(width: f32) -> Room {
        match width {
            ..700. => Room::Phone,
            ..940. => Room::Narrow,
            _ => Room::Wide,
        }
    }
}

/// The card that's open over the page, beside what it's about.
#[derive(Clone, Copy, PartialEq)]
enum Card {
    Event(usize),
    Add,
}

/// The dialog that's open.
#[derive(Clone, Copy, PartialEq)]
enum Open {
    Edit,
    Delete(usize),
    /// The calendars, where there's no sidebar for them.
    Calendars,
    /// An event, where there's no room for a card beside it.
    Event(usize),
    Shortcuts,
}

/// What a swipe has moved.
#[derive(Clone, Copy, PartialEq)]
enum Swiped {
    Hours,
    Strip,
}

/// What a chooser's menu chooses.
#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Calendar,
    Alert,
}

/// Something open or closed, and where it opens from: kept once closed, to
/// be drawn as it fades.
struct Shown<T> {
    what: Option<T>,
    from: Bounds<Pixels>,
    open: bool,
}

impl<T> Shown<T> {
    fn new() -> Self {
        Shown {
            what: None,
            from: Bounds::default(),
            open: false,
        }
    }

    fn show(&mut self, what: T, from: Bounds<Pixels>) {
        *self = Shown {
            what: Some(what),
            from,
            open: true,
        };
    }
}

/// The events and the calendars they're in, which say how they look.
type Listed = (Rc<Vec<Entry>>, Vec<Source>);

struct Diary {
    sources: Vec<Source>,
    /// Shared with what was drawn from them, so changing one makes a new
    /// list, told apart at a glance.
    entries: Rc<Vec<Entry>>,
    /// Them as the views draw them, and what they were made from.
    events: RefCell<Option<(Listed, Rc<[CalendarEvent]>)>>,
    now: DateTime,
    /// Where the keyboard is in the events, and with it what's shown.
    cursor: CalendarCursor,
    view: View,
    /// Whether the sidebar is out, once that's been said: until then it's
    /// out where there's room.
    flap: Option<bool>,
    /// Whether the window is a phone's width, as last drawn.
    phone: bool,
    /// Whether it's no higher than a phone lying on its side.
    low: bool,
    /// The first of the two days a phone shows, and the first row of the
    /// months'.
    from: Date,
    top: Date,
    /// Where the swipes have got to: through weeks, a phone's strip of
    /// days, and a month's rows.
    hours: PagerState,
    strip: PagerState,
    rows: PagerState,
    /// The month the sidebar's days have got to, looking ahead of what the
    /// events show.
    browsing: Option<Date>,
    card: Shown<Card>,
    /// The event being added in its card, and the one in the dialog.
    quick: Option<Draft>,
    editing: Option<Draft>,
    open: Option<Open>,
    dialog: Presence<Open>,
    choosing: Shown<Choice>,
    /// The day being picked in the dialog: whether it's the last one, and
    /// where its month has got to.
    picking: Shown<bool>,
    picked: Date,
    /// The calendar whose colour card is open, the colour as the sliders
    /// have it, and whether they're out.
    colouring: Option<usize>,
    colour: Hsla,
    mixing: bool,
    searching: bool,
    search: Entity<TextInput>,
    scroll: ScrollHandle,
    bar: ScrollBar,
    list_scroll: ScrollHandle,
    list_bar: ScrollBar,
    side_scroll: ScrollHandle,
    side_bar: ScrollBar,
    page: FocusHandle,
    days: FocusHandle,
    /// What gets the keyboard back when a dialog closes.
    back: Option<FocusHandle>,
    ring: Ring,
}

/// `element`, keeping where it's drawn in `bounds`.
fn noted(element: Stateful<Div>, bounds: &Rc<Cell<Bounds<Pixels>>>) -> Stateful<Div> {
    let bounds = bounds.clone();
    element.relative().child(
        canvas(move |drawn, _, _| bounds.set(drawn), |_, _, _, _| {})
            .absolute()
            .inset_0(),
    )
}

/// A bar in a calendar's `colour`, as tall as what it's beside.
fn bar(colour: CalendarColour, style: &Style) -> Div {
    div()
        .flex_none()
        .w(px(4.))
        .rounded_full()
        .bg(colour.colour(style))
}

fn plus(date: Date, days: i32) -> Date {
    date.saturating_add(jiff::Span::new().days(days))
}

/// How many days on from `from` `to` is.
fn days_on(from: Date, to: Date) -> i32 {
    from.duration_until(to).as_hours() as i32 / 24
}

/// The Monday `date`'s week starts on.
fn monday(date: Date) -> Date {
    WeekView::start(date, Weekday::Monday)
}

/// "Monday, December 21", with "Today" or "Tomorrow" where it is.
fn day_title(date: Date, today: Date) -> String {
    let day = date.strftime("%A, %B %-d");
    match date {
        _ if date == today => format!("Today, {day}"),
        _ if date == plus(today, 1) => format!("Tomorrow, {day}"),
        _ => day.to_string(),
    }
}

impl Diary {
    fn new(view: View, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page = cx.focus_handle();
        page.focus(window);
        let search = cx.new(|cx| TextInput::new("", "Search events", cx));
        cx.subscribe_in(&search, window, |diary, field, event, window, cx| {
            // Escape empties the search, then closes it.
            if *event == TextInputEvent::Cancelled && search::escape(field, cx) {
                diary.searching = false;
                window.focus(&diary.page);
            }
            cx.notify();
        })
        .detach();
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        // Its keyboard put away with nothing to find, on a phone.
        cx.on_blur(&search.focus_handle(cx), window, |diary, window, cx| {
            let empty = diary.search.read(cx).text().is_empty();
            if window.types_on_screen() && empty && diary.open.is_none() {
                diary.leave_search(window, cx);
                cx.notify();
            }
        })
        .detach();
        let scroll = ScrollHandle::new();
        WeekView::scroll_to(&scroll, Time::constant(7, 0, 0, 0));
        let ring = Ring::default();
        ring.follow_focus(true);
        Diary {
            sources: sources(),
            entries: Rc::new(entries()),
            events: RefCell::default(),
            now: NOW,
            cursor: CalendarCursor::day(NOW.date()),
            view,
            flap: None,
            phone: false,
            low: false,
            from: NOW.date(),
            top: NOW.date().first_of_month(),
            hours: PagerState::default(),
            strip: PagerState::default(),
            rows: PagerState::rows(),
            browsing: None,
            card: Shown::new(),
            quick: None,
            editing: None,
            open: None,
            dialog: Presence::default(),
            choosing: Shown::new(),
            picking: Shown::new(),
            picked: NOW.date(),
            colouring: None,
            colour: Hsla::default(),
            mixing: false,
            searching: false,
            search,
            scroll,
            bar: ScrollBar::default(),
            list_scroll: ScrollHandle::new(),
            list_bar: ScrollBar::default(),
            side_scroll: ScrollHandle::new(),
            side_bar: ScrollBar::default(),
            page,
            days: cx.focus_handle(),
            back: None,
            ring,
        }
    }

    /// A handler that changes the diary.
    fn on<E: 'static, F: Fn(&mut Diary, &E) + 'static>(
        cx: &Context<Self>,
        change: F,
    ) -> impl Fn(&E, &mut Window, &mut App) + use<E, F> + 'static {
        let diary = cx.entity().downgrade();
        move |event, _, cx| {
            let _ = diary.update(cx, |diary, cx| {
                change(diary, event);
                cx.notify();
            });
        }
    }

    /// One that needs the window too, given nothing.
    fn act<F: Fn(&mut Diary, &mut Window, &mut Context<Diary>) + 'static>(
        cx: &Context<Self>,
        act: F,
    ) -> impl Fn(&mut Window, &mut App) + use<F> + 'static {
        let diary = cx.entity().downgrade();
        move |window, cx| {
            let _ = diary.update(cx, |diary, cx| {
                act(diary, window, cx);
                cx.notify();
            });
        }
    }

    fn today(&self) -> Date {
        self.now.date()
    }

    /// Moves the cursor, and what's shown to where it is, sliding there.
    fn move_to(&mut self, at: &CalendarCursor) {
        let from = match (self.from..=plus(self.from, 1)).contains(&at.date) {
            true => self.from,
            false => at.date,
        };
        self.place(at, from, self.top_for(at.date), None);
    }

    /// Puts the cursor `at` a day, with a phone's two days `from` another.
    /// What was `swiped` there is in its place already: the rest slides.
    fn place(&mut self, at: &CalendarCursor, from: Date, top: Date, swiped: Option<Swiped>) {
        let (old, old_from, old_top) = (self.cursor.date, self.from, self.top);
        self.cursor = at.clone();
        self.from = from;
        self.browsing = None;
        self.top = top;
        // Further off than a week it's a week they slide by: enough to say
        // which way.
        let hours = match self.phone {
            true => days_on(old_from, from).clamp(-7, 7),
            false => days_on(monday(old), monday(at.date)).signum(),
        };
        let strip = days_on(monday(old_from), monday(from)).signum();
        let rows = MonthView::rows_between(old_top, self.top, Weekday::Monday);
        if hours != 0 && swiped != Some(Swiped::Hours) {
            self.hours.slide_through(hours);
        }
        if strip != 0 && swiped != Some(Swiped::Strip) {
            self.strip.slide(strip);
        }
        if rows != 0 {
            self.rows.slide(rows);
        }
    }

    /// Goes on by a swipe over the hours: by weeks, or on a phone by days.
    fn turn_hours(&mut self, days: i32) {
        let (date, from) = (plus(self.cursor.date, days), plus(self.from, days));
        let from = if self.phone { from } else { date };
        let top = self.top_for(date);
        self.place(&CalendarCursor::day(date), from, top, Some(Swiped::Hours));
    }

    /// Goes on by a swipe over a phone's strip: a week.
    fn turn_strip(&mut self, by: i32) {
        let (date, from) = (plus(self.cursor.date, by * 7), plus(self.from, by * 7));
        let top = self.top_for(date);
        self.place(&CalendarCursor::day(date), from, top, Some(Swiped::Strip));
    }

    /// The first row a month shows with `date` in sight: the one it does
    /// already, or its month's.
    fn top_for(&self, date: Date) -> Date {
        match MonthView::in_sight(self.top, &self.rows, date, Weekday::Monday) {
            true => self.top_with(self.top, date),
            false => self.top_with(date.first_of_month(), date),
        }
    }

    /// `top`, or as far on from it as has all of `date`'s week clear of the tabs.
    fn top_with(&self, top: Date, date: Date) -> Date {
        MonthView::first_with(top, &self.rows, date, Weekday::Monday)
    }

    /// To a day, and its month: chosen from outside what's shown.
    fn go_to(&mut self, date: Date) {
        let top = self.top_with(date.first_of_month(), date);
        let there = self.top == top;
        self.place(&CalendarCursor::day(date), date, top, None);
        if there {
            // It may have been left part way through a week.
            self.rows.slide(0);
        }
        self.list_scroll.set_offset(skaera::point(px(0.), px(0.)));
    }

    fn show_view(&mut self, view: View) {
        // From a month looked through without choosing a day, that month.
        let date = match self.view {
            View::Month
                if !MonthView::in_sight(self.top, &self.rows, self.cursor.date, Weekday::Monday) =>
            {
                MonthView::month_from(self.top, Weekday::Monday).first_of_month()
            }
            _ => self.cursor.date,
        };
        self.open_view(view, date);
    }

    /// Another view, chosen from the bar or by its key: what was found makes way for it.
    fn choose_view(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_search(window, cx);
        self.show_view(view);
    }

    /// Closes the search, if it's open.
    fn leave_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.searching {
            self.set_searching(false, window, cx);
        }
    }

    /// Another view, in its place at once: it fades in, so there's nothing to slide from.
    fn open_view(&mut self, view: View, date: Date) {
        self.view = view;
        self.go_to(date);
        for pager in [&self.hours, &self.strip, &self.rows] {
            pager.rest();
        }
    }

    /// Goes on or back by what's shown: a month, or a week's days.
    fn step(&mut self, by: i32) {
        let date = self.cursor.date;
        self.go_to(match self.view {
            View::Week => plus(date, by * 7),
            View::Month => MonthView::month_from(self.top, Weekday::Monday)
                .first_of_month()
                .saturating_add(jiff::Span::new().months(by)),
            View::Agenda => date
                .first_of_month()
                .saturating_add(jiff::Span::new().months(by)),
        });
    }

    /// The days a week view shows: a phone has the width for two.
    fn week(&self, room: Room) -> (Date, usize) {
        match room {
            Room::Phone => (self.from, 2),
            _ => (monday(self.cursor.date), 7),
        }
    }

    fn flap_out(&self, room: Room) -> bool {
        self.flap.unwrap_or(room == Room::Wide)
    }

    fn entry(&self, id: usize) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    fn listed_from(&self) -> Listed {
        (self.entries.clone(), self.sources.clone())
    }

    /// The events shown, as the views draw them.
    fn events(&self) -> Rc<[CalendarEvent]> {
        let from = self.listed_from();
        let mut made = self.events.borrow_mut();
        if let Some((before, events)) = &*made
            && *before == from
        {
            return events.clone();
        }
        let events = self.shown().map(|entry| entry.event(&self.sources)).collect();
        let (_, events) = made.insert((from, events));
        events.clone()
    }

    /// A part of the window that `key` says all about, but for the style: not
    /// made again while things only move.
    fn still<K: PartialEq + 'static>(
        id: &'static str,
        key: K,
        style: &Style,
        cx: &Context<Self>,
        build: impl FnOnce(&Diary, &Style, &mut Window, &mut Context<Diary>) -> AnyElement + 'static,
    ) -> Kept<(K, Style, f32)> {
        let diary = cx.entity();
        kept(id, (key, style.clone(), text::scale()), move |window, cx| {
            diary.update(cx, |diary, cx| {
                let style = cx.global::<Style>().clone();
                build(diary, &style, window, cx)
            })
        })
    }

    /// The events of the calendars that are shown.
    fn shown(&self) -> impl Iterator<Item = &Entry> {
        self.entries
            .iter()
            .filter(|entry| self.sources[entry.calendar].shown)
    }

    fn see(&mut self, id: usize, from: Bounds<Pixels>) {
        match self.phone {
            true => self.show_dialog(Open::Event(id)),
            false => self.card.show(Card::Event(id), from),
        }
    }

    /// Starts adding an event at `start`, in a card by `from`.
    fn add(
        &mut self,
        start: DateTime,
        from: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let calendar = self.quick.as_ref().map_or(data::HOME, |draft| draft.calendar);
        let draft = Draft::new(start, calendar, cx);
        self.watch(&draft, window, cx);
        self.quick = Some(draft);
        self.card.show(Card::Add, from);
        cx.notify();
    }

    /// Adds one on the day the cursor is on: the next hour today, else the
    /// morning.
    fn add_that_day(
        &mut self,
        from: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let date = self.cursor.date;
        let hour = match date == self.today() {
            true => (self.now.hour() + 1).min(23),
            false => 9,
        };
        self.add(date.at(hour, 0, 0, 0), from, window, cx);
    }

    /// Draws again as `draft` is typed, and saves it on Enter in its title
    /// or place.
    fn watch(&self, draft: &Draft, window: &mut Window, cx: &mut Context<Self>) {
        for field in [&draft.title, &draft.place, &draft.from, &draft.to] {
            cx.observe(field, |_, _, cx| cx.notify()).detach();
            cx.subscribe_in(field, window, |diary, _, event, window, cx| {
                if *event == TextInputEvent::Submitted {
                    diary.save(window, cx);
                }
            })
            .detach();
        }
    }

    /// Changes an event, or carries on in full with one being added.
    fn edit(&mut self, id: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let draft = match id.and_then(|id| self.entry(id)) {
            Some(entry) => Draft::of(entry, cx),
            None => match &self.quick {
                Some(quick) => quick.again(cx),
                None => return,
            },
        };
        self.watch(&draft, window, cx);
        self.editing = Some(draft);
        self.show_dialog(Open::Edit);
    }

    fn show_dialog(&mut self, open: Open) {
        self.back = Some(self.page.clone());
        self.card.open = false;
        self.open = Some(open);
    }

    fn close_dialog(&mut self, window: &mut Window) {
        self.open = None;
        self.choosing.open = false;
        self.picking.open = false;
        if let Some(back) = self.back.take() {
            window.focus(&back);
        }
    }

    /// The draft being written, in the dialog or its card.
    fn draft(&mut self) -> Option<&mut Draft> {
        match self.open {
            Some(Open::Edit) => self.editing.as_mut(),
            _ => self.quick.as_mut(),
        }
    }

    /// Keeps the draft, once it makes sense, and goes to it.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = self.entries.iter().map(|entry| entry.id + 1).max();
        let Some(draft) = self.draft() else {
            return;
        };
        let Ok(time) = draft.time(cx) else {
            return;
        };
        let changed = draft.id;
        let id = changed.or(next).unwrap_or(0);
        let (title, calendar, alert) = (draft.name(cx), draft.calendar, draft.alert);
        let place = draft.place.read(cx).text().trim().to_owned().into();
        let old = Rc::make_mut(&mut self.entries).iter_mut().find(|entry| entry.id == id);
        let entry = Entry {
            id,
            calendar,
            title,
            time,
            place,
            notes: old.as_ref().map(|old| old.notes.clone()).unwrap_or_default(),
            alert,
            tentative: old.as_ref().is_some_and(|old| old.tentative),
        };
        // One in a calendar that's hidden would seem to be lost.
        self.sources[calendar].shown = true;
        let at = CalendarCursor::event(entry.days().0, id.to_string());
        match old {
            Some(old) => *old = entry,
            None => Rc::make_mut(&mut self.entries).push(entry),
        }
        self.move_to(&at);
        self.card.open = false;
        if self.open.is_some() {
            self.close_dialog(window);
        }
        cx.notify();
    }

    fn delete(&mut self, id: usize) {
        Rc::make_mut(&mut self.entries).retain(|entry| entry.id != id);
        self.cursor.place = CalendarPlace::Day;
    }

    /// Opens an event, or on a day: from the month its week, from the week
    /// a new event.
    fn activate(
        &mut self,
        opened: &CalendarOpened,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &opened.at.place {
            CalendarPlace::Event(id) => {
                if let Ok(id) = id.parse() {
                    self.see(id, opened.bounds);
                }
            }
            // Enter on a day; the pointer clicks the time instead.
            _ if self.view == View::Week => {
                if window.focus_visible() {
                    self.add_that_day(opened.bounds, window, cx);
                }
            }
            _ => {
                self.open_view(View::Week, opened.at.date);
            }
        }
        cx.notify();
    }

    fn keys(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        let modifiers = keys.modifiers;
        if !modifiers.control || modifiers.alt || self.open.is_some() {
            return;
        }
        match keys.key.as_str() {
            "f" => self.find(window, cx),
            "b" => {
                let room = Room::of(breakpoints::available_width(window));
                self.flap = Some(!self.flap_out(room));
            }
            "t" => self.go_to(self.today()),
            "1" => self.choose_view(View::Month, window, cx),
            "2" => self.choose_view(View::Week, window, cx),
            "3" => self.choose_view(View::Agenda, window, cx),
            "?" | "/" => self.show_dialog(Open::Shortcuts),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Ctrl+F: opens the search, or closes it from its own field.
    fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let closes = self.searching && search::find_closes(&self.search, window, cx);
        self.set_searching(!closes, window, cx);
    }

    /// The search button: a press has taken the keyboard from the field, so
    /// it goes by whether the search is open.
    fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_searching(!self.searching, window, cx);
    }

    fn set_searching(&mut self, searching: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.searching = searching;
        if searching {
            window.focus(&self.search.focus_handle(cx));
        } else {
            self.search.update(cx, TextInput::clear);
            window.focus(&self.page);
        }
    }

    /// An icon alone in a header.
    fn icon_button(
        &self,
        id: &'static str,
        icon: &'static str,
        label: &'static str,
        style: &Style,
        cx: &Context<Self>,
        act: impl Fn(&mut Diary, &mut Window, &mut Context<Diary>) + 'static,
    ) -> Stateful<Div> {
        let act = Self::act(cx, act);
        let button = Button::new(id)
            .flat()
            .size(ButtonSize::Icon)
            .icon(icon)
            .label(label)
            .on_click(move |_, window, cx| act(window, cx))
            .build(style);
        self.ring.control(button, id.into(), radius::BUTTON, cx)
    }

    /// Back or on by what's shown.
    fn step_button(&self, by: i32, style: &Style, cx: &Context<Self>) -> Stateful<Div> {
        let week = self.view == View::Week;
        let (id, icon, label) = match (by < 0, week) {
            (true, true) => ("previous", "go-previous", "Previous week"),
            (true, false) => ("previous", "go-previous", "Previous month"),
            (false, true) => ("next", "go-next", "Next week"),
            (false, false) => ("next", "go-next", "Next month"),
        };
        self.icon_button(id, icon, label, style, cx, move |diary, _, _| diary.step(by))
    }

    /// A day in the month being shown.
    fn month_shown(&self) -> Date {
        match self.view {
            View::Month => MonthView::month_from(self.top, Weekday::Monday),
            View::Week => self.from,
            View::Agenda => self.cursor.date,
        }
    }

    /// What's shown: "December 2026", "December 21 to 27, 2026".
    fn title(&self, room: Room) -> String {
        if self.view != View::Week || room == Room::Phone {
            return self.month_shown().strftime("%B %Y").to_string();
        }
        let (first, days) = self.week(room);
        let last = plus(first, days as i32 - 1);
        let from = match first.year() == last.year() {
            true => "%B %-d",
            false => "%B %-d, %Y",
        };
        let to = match first.month() == last.month() {
            true => "%-d, %Y",
            false => "%B %-d, %Y",
        };
        format!("{} to {}", first.strftime(from), last.strftime(to))
    }

    fn header(
        &self,
        room: Room,
        style: &Style,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> HeaderBar {
        let search = self.icon_button("find", "system-search", "Search", style, cx, Self::toggle_search);
        let header = HeaderBar::new("header").gap(px(space::S));
        if room == Room::Phone {
            // The month is said under it, large.
            // The calendars are where a wider window has its sidebar.
            let calendars = |diary: &mut Diary, _: &mut Window, _: &mut Context<Diary>| {
                diary.show_dialog(Open::Calendars);
            };
            return header
                .start_buttons(true)
                .start(self.icon_button("calendars", "calendars", "Calendars", style, cx, calendars))
                .title(div())
                .end(search)
                .when(!window.types_on_screen(), |header| {
                    header.end(self.main_menu(style, window, cx))
                });
        }
        let out = self.flap_out(room);
        let act = Self::act(cx, move |diary, _, _| diary.flap = Some(!out));
        // Lit while the sidebar's out. Pressed or not says the rest, so its
        // name stays the same.
        let flap = Button::new("sidebar")
            .flat()
            .size(ButtonSize::Icon)
            .icon("sidebar-show")
            .label("Sidebar")
            .tooltip(if out { "Hide sidebar" } else { "Show sidebar" })
            .shortcut("ctrl-b")
            .chosen(out)
            .on_click(move |_, window, cx| act(window, cx))
            .build(style);
        let flap = self.ring.control(flap, "sidebar".into(), radius::BUTTON, cx);
        header
            .start_buttons(!out)
            .start(flap)
            .title(page_title("title", self.title(room), style))
            .end(search)
    }

    /// Along the foot: today, with the way back and on beside it, and the views. Where
    /// it floats, as on a phone, the days are swiped, or a phone's arrows are over them.
    fn view_bar(&self, room: Room, style: &Style, cx: &Context<Self>) -> Stateful<Div> {
        let days = room == Room::Phone;
        let shown = VIEWS.iter().position(|view| view.0 == self.view).unwrap_or(0);
        let items = VIEWS.iter().map(|&(view, name, icon)| {
            // Two days of a week, on a phone.
            let name = if days && view == View::Week { "Days" } else { name };
            ViewSwitcherItem::new(format!("view-{name}"), name).icon(icon)
        });
        let choose = cx.listener(|diary, &at: &usize, window, cx| {
            diary.choose_view(VIEWS[at].0, window, cx);
            cx.notify();
        });
        let go = Self::act(cx, |diary, window, cx| {
            diary.leave_search(window, cx);
            diary.go_to(diary.today());
        });
        if self.floats() {
            let today = ViewSwitcherItem::new("today", "Today").icon("today");
            return items
                .fold(ViewSwitcherBar::new("views").label("View"), ViewSwitcherBar::item)
                .action(today, go)
                .active(shown)
                .on_activate(choose)
                .build_with(style, |at, tab| {
                    let id = match at < VIEWS.len() {
                        true => ("view", at).into(),
                        false => "today".into(),
                    };
                    self.ring.control(tab, id, radius::PILL, cx)
                });
        }
        let today = Button::new("today")
            .flat()
            .label("Today")
            .on_click(move |_, window, cx| go(window, cx))
            .build(style);
        let today = self.ring.control(today, "today".into(), radius::BUTTON, cx);
        let views = items
            .fold(ViewSwitcher::new("views").label("View"), ViewSwitcher::item)
            .active(shown)
            .on_activate(choose)
            .build_with(style, |at, tab| {
                self.ring
                    .control(tab, ("view", at).into(), radius::BUTTON, cx)
            });
        div()
            .id("foot-section")
            .flex_none()
            .w_full()
            .px(px(space::S))
            .py(px(space::S))
            .border_t_1()
            .border_color(style.divider)
            .flex()
            .items_center()
            .gap(px(space::XS))
            .child(self.step_button(-1, style, cx))
            .child(today)
            .child(self.step_button(1, style, cx))
            .child(div().flex_1())
            .child(views)
            .focus_section()
    }

    /// Whether the bar with the views floats over the page's foot: on a phone, and lying on
    /// its side too, where a bar of its own would take much of the height.
    fn floats(&self) -> bool {
        self.phone || self.low
    }

    fn main_menu(
        &self,
        style: &Style,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let menu = Menu::new().item(
            MenuItem::new("menu-shortcuts", "Keyboard shortcuts")
                .shortcut("ctrl-?")
                .on_activate(Self::act(cx, |diary, _, _| {
                    diary.show_dialog(Open::Shortcuts)
                })),
        );
        MenuButton::new("main-menu")
            .icon("open-menu")
            .label("Menu")
            .menu(menu)
            .focus_ring(&self.ring)
            .build(style, window, cx)
    }

    /// The calendars, under headings for whose they are.
    fn calendars(&self, style: &Style, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let mut list = div().flex().flex_col();
        for (words, own) in [("My calendars", true), ("Subscribed", false)] {
            list = list.child(
                div()
                    .id(words)
                    .role(skaera::Role::Heading)
                    .aria_label(words)
                    .pt(px(space::XL))
                    .pb(px(space::XS))
                    .px(px(space::M))
                    .font_weight(FontWeight::BOLD)
                    .child(words),
            );
            for at in 0..self.sources.len() {
                if self.sources[at].own == own {
                    list = list.child(self.source(at, style, window, cx));
                }
            }
        }
        list
    }

    /// The small month, over the calendars.
    fn side(&self, style: &Style, window: &mut Window, cx: &mut Context<Self>) -> NavigationPage {
        // The same while the events move beside it, or it slides itself.
        let shown = (
            (self.cursor.date, self.browsing, self.month_shown().first_of_month()),
            (self.view, self.today(), self.colouring, self.low),
            self.sources.clone(),
        );
        let content = Self::still("side", shown, style, cx, |diary, style, window, cx| {
            diary.side_content(style, window, cx).into_any_element()
        });
        NavigationPage::new("calendars", "Calendar")
            .end(self.main_menu(style, window, cx))
            .content(content.live_under_pointer().size_full())
    }

    fn side_content(
        &self,
        style: &Style,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let date = self.cursor.date;
        // The month scrolled to, unless it's the chosen day's.
        let scrolled = self.month_shown().first_of_month();
        let beside = match self.view {
            View::Month if scrolled != date.first_of_month() => scrolled,
            _ => date,
        };
        let month = Calendar::new("small-month", self.browsing.unwrap_or(beside))
            .today(self.today())
            .selected(Some(date))
            .when(self.view == View::Week, |month| {
                month.showing(WeekView::start(date, Weekday::Monday), 7)
            })
            .year_arrows(true)
            .day_size(28.)
            .focus(&self.days)
            .focus_ring(&self.ring)
            // Looking through the months leaves the events where they are.
            .on_cursor(Self::on(cx, |diary, &date| diary.browsing = Some(date)))
            .on_select(Self::on(cx, |diary, &date| diary.go_to(date)))
            .build(style, window, cx);
        let content = div()
            .px(px(space::M))
            .pb(px(space::M))
            .flex()
            .flex_col()
            .child(month)
            .child(self.calendars(style, window, cx));
        let status = div().flex_none().px(px(space::M * 2.)).py(px(space::L)).child(
            StatusIndicator::new("status", "Sample events, not synced")
                .colour(style.muted)
                .muted(true)
                .build(style),
        );
        // Always in sight, unless that leaves the calendars too little.
        let (within, under) = match self.low {
            true => (Some(status), None),
            false => (None, Some(status)),
        };
        div()
            .id("sidebar-section")
            .size_full()
            .flex()
            .flex_col()
            .child(
                div().flex_1().min_h_0().child(
                    ScrolledWindow::new("sidebar-scroll", &self.side_scroll, &self.side_bar)
                        .child(div().child(content).children(within))
                        .build(style)
                        .size_full(),
                ),
            )
            .children(under)
            .focus_section()
    }

    /// A calendar: whether it's shown, and at its end what opens its colour.
    fn source(
        &self,
        at: usize,
        style: &Style,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let source = &self.sources[at];
        let raised = content_palette(style);
        let open = self.colouring == Some(at);
        let colour = Popover::new(format!("colour-card-{at}"))
            .label(format!("Colour of {}", source.name))
            .width(320.);
        let colour = match open {
            true => colour.child(self.colour_card(at, &raised, window, cx)),
            false => colour,
        };
        let colour = MenuButton::new(format!("colour-{at}"))
            .child(icon("info", 18.).text_color(style.muted))
            .label(format!("Colour of {}", source.name))
            .align(Align::End)
            .focus_ring(&self.ring)
            .open(open)
            .on_toggle(cx.listener(move |diary, &open: &bool, _, cx| {
                diary.colouring = open.then_some(at);
                // The sliders start from the colour it has.
                let style = cx.global::<Style>();
                (diary.colour, diary.mixing) = match diary.sources[at].colour {
                    CalendarColour::Custom(own) => (rgb(own).into(), true),
                    accent => (accent.colour(style), false),
                };
                cx.notify();
            }))
            .popover(colour)
            .build(style, window, cx);
        // Over the row's end, a control of its own: there while the pointer or
        // the keyboard is, and always where there's no pointer.
        let group = SharedString::from(format!("calendar-{at}"));
        let button = self.ring.existing(&ElementId::Name(format!("colour-{at}").into()));
        let on_it = window.focus_visible() && button.is_some_and(|button| button.is_focused(window));
        let seen = self.phone || open || on_it;
        div()
            .relative()
            .group(group.clone())
            .child(
                CheckButton::new(format!("show-{at}"), source.shown)
                    .label(source.name)
                    .flat(source.colour.colour(style), 44.)
                    .focus_ring(&self.ring)
                    .on_toggle(Self::on(cx, move |diary, &on| {
                        diary.sources[at].shown = on;
                    }))
                    .build(style, cx),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .flex()
                    .items_center()
                    .text_color(style.muted)
                    .when(!seen, |end| {
                        end.opacity(0.).group_hover(group, |end| end.opacity(1.))
                    })
                    .child(colour),
            )
    }

    fn month(
        &self,
        events: Rc<[CalendarEvent]>,
        phone: bool,
        style: &Style,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        MonthView::new("month", &self.cursor, events)
            .scrolling(self.top, &self.rows, Self::on(cx, |diary, &by: &i32| {
                diary.top = MonthView::row_on(diary.top, by, Weekday::Monday);
                diary.browsing = None;
            }))
            .today(self.today())
            .open_days(phone)
            // A phone has them over the page.
            .weekdays(!phone)
            .when(self.floats(), |month| month.room_below(floating_room(window)))
            .focus(&self.page)
            .focus_ring(&self.ring)
            .on_cursor(Self::on(cx, |diary, at: &CalendarCursor| {
                diary.move_to(at)
            }))
            .on_activate(cx.listener(|diary, opened, window, cx| {
                diary.activate(opened, window, cx)
            }))
            .build(style, window)
    }

    /// A phone's strip: the week its two days start in, to choose others
    /// from. What's marked on it is what the hours show, wherever a swipe or
    /// a slide has them, so the two go together.
    fn days(&self, style: &Style, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let marked: Rc<[(Date, Date)]> = self.shown().map(Entry::days).collect();
        let mut strip = Pager::new("strip", &self.strip)
            .on_turn(Self::on(cx, |diary, &by: &i32| diary.turn_strip(by)));
        for at in self.strip.in_sight(1) {
            let marked = marked.clone();
            let week = Calendar::new("days", plus(self.from, at * 7))
                .week_starts(Weekday::Monday)
                .weekdays(false)
                .today(self.today())
                .selected(Some(self.from))
                .showing(self.from, 2)
                .going(self.hours.offset())
                .sliding(self.strip.is_moving())
                .day_size(34.)
                .heading(false)
                .one_week(true)
                .has_events(move |date| {
                    marked.iter().any(|(first, last)| (first..=last).contains(&&date))
                })
                .on_cursor(Self::on(cx, |diary, &date| diary.go_to(date)))
                .on_select(Self::on(cx, |diary, &date| diary.go_to(date)))
                // Only the one that's staying has the keyboard.
                .when(at == 0, |week| week.focus(&self.days).focus_ring(&self.ring))
                .build(style, window, cx);
            strip = strip.page(at, div().pb(px(space::S)).child(week));
        }
        div()
            .id("days-section")
            .flex_none()
            .child(strip.build(window))
            .focus_section()
    }

    /// The hours of a week, or of a phone's two days, with others a swipe
    /// away.
    fn hours(
        &self,
        room: Room,
        events: Rc<[CalendarEvent]>,
        style: &Style,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (first, days) = self.week(room);
        let adding = self.quick.as_ref().filter(|_| {
            self.card.open && self.card.what == Some(Card::Add)
        });
        let adding = adding.and_then(|draft| match draft.time(cx) {
            Ok(time @ EventTime::Timed { .. }) => {
                Some(CalendarEvent::new("adding", draft.name(cx), time))
            }
            _ => None,
        });
        WeekView::new("week", first, &self.cursor, events, &self.scroll, &self.bar)
            .days(days)
            .scrolling(&self.hours, Self::on(cx, |diary, &days: &i32| diary.turn_hours(days)))
            .now(self.now)
            .when(self.floats(), |week| week.room_below(floating_room(window)))
            .when_some(adding, WeekView::adding)
            .focus(&self.page)
            .focus_ring(&self.ring)
            .on_cursor(Self::on(cx, |diary, at: &CalendarCursor| diary.move_to(at)))
            .on_activate(cx.listener(|diary, opened, window, cx| {
                diary.activate(opened, window, cx)
            }))
            .on_create(cx.listener(|diary, slot: &CalendarSlot, window, cx| {
                diary.move_to(&CalendarCursor::day(slot.start.date()));
                diary.add(slot.start, slot.bounds, window, cx);
            }))
            .build(style, window)
    }

    /// The events a day from the cursor's on, or those a search found.
    fn agenda(
        &self,
        words: &str,
        phone: bool,
        style: &Style,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let days = self.agenda_days(words);
        if days.is_empty() {
            let (title, line) = match words.is_empty() {
                true => (
                    "Nothing coming up",
                    "Your calendars have no events in the month from here.",
                ),
                false => ("Nothing found", "No event’s title or place has those words."),
            };
            return StatusPage::new("nothing", title)
                .icon("view-agenda")
                .description(line)
                .build(style)
                .into_any_element();
        }
        let shown = (
            (self.cursor.date, words.to_owned(), phone),
            (self.today(), self.listed_from()),
        );
        let words = words.to_owned();
        let groups = Self::still("days-listed", shown, style, cx, move |diary, style, _, cx| {
            let days = diary.agenda_days(&words);
            let groups = days.iter();
            let groups = groups.map(|(day, entries)| diary.group(*day, entries, phone, style, cx));
            div()
                .flex()
                .flex_col()
                .gap(px(space::XL))
                .children(groups)
                .into_any_element()
        });
        let below = if self.floats() { floating_room(window) } else { space::XL };
        self.listed(groups.fits().w_full(), below, style).into_any_element()
    }

    /// A month's events from the cursor's day on, or those a search found.
    fn agenda_days(&self, words: &str) -> Vec<(Date, Vec<&Entry>)> {
        match words.is_empty() {
            true => agenda(self.shown(), self.cursor.date, 31),
            false => {
                let found = self.shown().filter(|entry| entry.matches(words));
                agenda(found, Date::MIN, i32::from(i16::MAX) * 200)
            }
        }
    }

    /// Rows down the middle of the page, scrolled.
    fn listed(&self, rows: impl IntoElement, below: f32, style: &Style) -> Stateful<Div> {
        let column = div()
            .w_full()
            .max_w(px(632.))
            .mx_auto()
            .px(px(space::L))
            .pt(px(space::S))
            .pb(px(below))
            .child(rows);
        div()
            .id("list-section")
            .size_full()
            .child(
                ScrolledWindow::new("list", &self.list_scroll, &self.list_bar)
                    .child(column)
                    .build(style)
                    .size_full(),
            )
            .focus_section()
    }

    /// A day's events, as rows.
    fn group(
        &self,
        day: Date,
        entries: &[&Entry],
        phone: bool,
        style: &Style,
        cx: &Context<Self>,
    ) -> Div {
        let rows = entries.iter().map(|entry| self.row(day, entry, phone, style, cx));
        PreferencesGroup::new()
            .heading(day_title(day, self.today()))
            .rows(rows)
            .build(style)
    }

    /// An event: on a phone its times are one over the other, to leave its
    /// title the width.
    fn row(
        &self,
        day: Date,
        entry: &Entry,
        phone: bool,
        style: &Style,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let source = &self.sources[entry.calendar];
        let when = match entry.time {
            EventTime::AllDay { .. } => "All day".to_owned(),
            EventTime::Timed { start, end } => format!("{} to {}", clock(start), clock(end)),
        };
        let times = match entry.time {
            EventTime::Timed { start, end } if phone => vec![clock(start), clock(end)],
            _ => vec![when.clone()],
        };
        let times = times.into_iter().map(|time| div().child(time));
        let mut under = source.name.to_owned();
        if !entry.place.is_empty() {
            under.push_str(&format!(", {}", entry.place));
        }
        let last = entry.days().1;
        if last > day {
            under.push_str(&format!(", until {}", last.strftime("%a, %b %-d")));
        }
        let from = Rc::new(Cell::new(Bounds::default()));
        let (id, bounds) = (entry.id, from.clone());
        let row = ActionRow::new(entry.title.clone())
            .id(format!("row-{id}-{day}"))
            .subtitle(under)
            .prefix(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::M))
                    .child(
                        div()
                            .w(px(if phone { 48. } else { 100. } * text::scale()))
                            .text_size(text::SECONDARY.px())
                            .text_color(style.muted)
                            .children(times),
                    )
                    .child(bar(source.colour, style).h(px(32. * text::scale()))),
            )
            .on_click(Self::on(cx, move |diary, _| diary.see(id, bounds.get())))
            .build(style)
            .aria_label(format!("{}, {when}", entry.title));
        noted(row, &from)
    }

    fn events_page(
        &self,
        room: Room,
        style: &Style,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> NavigationPage {
        let phone = room == Room::Phone;
        let shown = (
            (self.title(room), self.flap_out(room), self.searching),
            (room, window.is_window_active(), window.is_maximized()),
        );
        let header = Self::still("header-kept", shown, style, cx, move |diary, style, window, cx| {
            diary.header(room, style, window, cx).into_any_element()
        });
        let foot = Self::still("foot", (room, self.floats(), self.view), style, cx, move |diary, style, _, cx| {
            diary.view_bar(room, style, cx).into_any_element()
        });
        let words = self.search.read(cx).text().trim().to_owned();
        // A phone lists what's coming until there's something to find: its keyboard leaves
        // no room for a month.
        let found = self.searching && (phone || !words.is_empty());
        let section = |view: Stateful<Div>| {
            div()
                .id("events-section")
                .size_full()
                .child(view)
                .focus_section()
                .into_any_element()
        };
        let page = match self.view {
            _ if found => self.agenda(&words, phone, style, window, cx),
            View::Agenda => self.agenda("", phone, style, window, cx),
            View::Week => section(self.hours(room, self.events(), style, window, cx)),
            View::Month => section(self.month(self.events(), phone, style, window, cx)),
        };
        let bar = SearchBar::new("search-bar", self.searching).entry(
            SearchEntry::new("search", self.search.clone())
                .build(style, cx),
        );
        let steps = (phone && !found).then(|| {
            let of = self.month_shown();
            let month = div()
                .flex()
                .items_baseline()
                .gap(px(space::S))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .child(of.strftime("%B").to_string()),
                )
                .child(
                    div()
                        .font_weight(FontWeight::NORMAL)
                        .text_color(style.muted)
                        .child(of.year().to_string()),
                );
            // The next one's name fades in as its days go by.
            let key = (of.year(), of.month());
            let month = motion::crossfade("month-comes", key, style.main, month);
            div()
                .id("steps-section")
                .flex_none()
                .pl(px(space::L))
                .pr(px(space::S))
                .pb(px(space::S))
                .flex()
                .items_center()
                .child(
                    div()
                        .id("shown")
                        .role(skaera::Role::Heading)
                        .aria_label(self.title(room))
                        .flex_1()
                        .min_w_0()
                        .h(text::LARGE_TITLE.line_px())
                        .text_size(text::LARGE_TITLE.px())
                        .line_height(text::LARGE_TITLE.line_px())
                        .child(month),
                )
                .child(self.step_button(-1, style, cx))
                .child(self.step_button(1, style, cx))
                .focus_section()
        });
        // What's the same in one view as in the next is over them, and stays still.
        let lettered = phone && !found && self.view != View::Agenda;
        let letters = lettered.then(|| Calendar::weekday_letters(Weekday::Monday, style));
        let over = OpeningRows::new("over-view");
        let over = match steps {
            Some(steps) => over.row("steps", steps),
            None => over,
        };
        let over = match letters {
            Some(letters) => over.row("letters", letters),
            None => over,
        };
        let days =
            (phone && !found && self.view == View::Week).then(|| self.days(style, window, cx));
        let view = div()
            .size_full()
            .flex()
            .flex_col()
            .children(days)
            .child(div().flex_1().min_h_0().child(page));
        // Another view fades in over the last, and so do other days that are listed.
        let listed = self.view == View::Agenda || found;
        let from = (listed && words.is_empty()).then_some(self.cursor.date);
        // A month is seen from further off than its days.
        let near = i32::from(self.view != View::Month || found);
        let view = motion::crossfade("view-comes", (self.view as u8, found, from), style.main, view).near(near);
        let content = div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().id("search-section").flex_none().child(bar).focus_section())
            .child(div().flex_none().child(over))
            .child(div().flex_1().min_h_0().child(view));
        let events = NavigationPage::new("events", self.title(room))
            .header(
                div()
                    .id("header-section")
                    .child(header.fits().live_under_pointer().w_full())
                    .focus_section(),
            )
            .content(content);
        let foot = foot.fits().live_under_pointer().flex_none().w_full();
        match self.floats() {
            true => events.floating_bar(foot),
            false => events.bottom_bar(foot),
        }
    }
}

impl Render for Diary {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ring.begin();
        let style = cx.global::<Style>().clone();
        let floating = window::floating(window);
        window::set_inset(floating, window);
        self.dialog.sync(self.open.as_ref(), motion::animate(cx));
        let room = Room::of(breakpoints::available_width(window));
        let phone = room == Room::Phone;
        self.phone = phone;
        self.low = window.viewport_size().height < px(LOW);
        // Widened, the window has its sidebar for them.
        if !phone && self.open == Some(Open::Calendars) {
            self.close_dialog(window);
        }
        let side = (!phone).then(|| self.side(&style, window, cx));
        let events = self.events_page(room, &style, window, cx);
        let split = OverlaySplitView::new("split")
            .when_some(side, OverlaySplitView::sidebar)
            .content(events)
            // Room for the longest month's name between its arrows.
            .sidebar_width(300. * text::scale().max(1.))
            .collapsed(phone)
            .show_sidebar(!phone && self.flap_out(room))
            .focus_ring(&self.ring);
        let raised = content_palette(&style);
        let card = self.card(&raised, cx);
        let shown = self.dialog.shown().map(|(open, phase)| (*open, phase));
        let dialog = shown.map(|(open, phase)| self.dialog(open, phase, &raised, window, cx));
        let picker = self.picker(&raised, window, cx);
        let menu = self.menu(window, cx);
        let surface: Stateful<Div> = div()
            .id("surface")
            .relative()
            .size_full()
            .bg(style.main)
            .text_color(style.text)
            .font_family(style.font.clone())
            .text_size(text::BODY.px())
            .font_weight(FontWeight::MEDIUM)
            .on_key_down(cx.listener(Self::keys))
            .child(split)
            .children(card)
            .children(dialog)
            .children(picker)
            .children(menu)
            .child(
                self.ring
                    .overlay(window.focus_visible(), cx.animations_enabled()),
            );
        window::frame(window::surface(surface, floating, &style), floating, &style)
    }
}

/// Skaera's icons, some by the calendar's own names.
struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> skaera::Result<Option<Cow<'static, [u8]>>> {
        skaera::widgets::icons::Assets.load(match path {
            "clock" => "document-open-recent",
            "document-edit" => "pencil",
            "info" => "help-about",
            "sidebar-show" => "sidebar",
            "user-trash" => "trash",
            "view-agenda" => "list",
            path => path,
        })
    }

    fn list(&self, _: &str) -> skaera::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

fn main() {
    skaera::sandbox::dispatch();
    let view = std::env::args().find_map(|arg| match arg.as_str() {
        "month" => Some(View::Month),
        "agenda" => Some(View::Agenda),
        _ => None,
    });
    // Asked for first, to be answered while the GPU starts.
    let desktop = skaera::widgets::Desktop::request();
    Application::new().with_assets(Icons).run(move |cx: &mut App| {
        skaera::widgets::init(cx, desktop.wait());
        let bounds = Bounds::centered(None, size(px(1240.), px(800.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(360.), px(420.))),
                window_background: WindowBackgroundAppearance::Transparent,
                window_decorations: Some(WindowDecorations::Client),
                ..Default::default()
            },
            |window, cx| {
                cx.new(|cx| {
                    cx.observe_window_appearance(window, |_, window, cx| {
                        Style::follow_window(window, cx);
                    })
                    .detach();
                    Diary::new(view.unwrap_or(View::Week), window, cx)
                })
            },
        )
        .unwrap();
    });
}
