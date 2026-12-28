//! The calendar widgets' tests: keys, clicks, what screen readers hear, and
//! colours.

use super::*;
use crate::a11y_tests::{all, find};
use crate::collections::ScrollBar;
use crate::navigation::PagerState;
use skaera::{
    Context, Entity, FocusHandle, Modifiers, Role, ScrollDelta, ScrollHandle, ScrollWheelEvent, TouchPhase,
    TestAppContext,
    VisualTestContext, size,
};

fn date(month: i8, day: i8) -> Date {
    Date::constant(2026, month, day)
}

fn timed(id: &'static str, day: i8, from: (i8, i8), to: (i8, i8)) -> CalendarEvent {
    let at = |(hour, minute)| date(12, day).at(hour, minute, 0, 0);
    let time = EventTime::Timed {
        start: at(from),
        end: at(to),
    };
    CalendarEvent::new(id, id, time).calendar("Work", CalendarColour::default())
}

fn all_day(id: &'static str, first: i8, last: i8) -> CalendarEvent {
    let time = EventTime::AllDay {
        first: date(12, first),
        last: date(12, last),
    };
    CalendarEvent::new(id, id, time)
}

/// Monday, December 21 2026's week: two overlapping on Tuesday, and a visit
/// from Monday to Wednesday. Given out of order, as a store may.
fn events() -> Rc<[CalendarEvent]> {
    Rc::new([
        timed("Critique", 22, (9, 30), (11, 0)),
        timed("Lunch", 21, (13, 0), (14, 0)),
        timed("Stand-up", 21, (9, 0), (9, 30)),
        timed("Release", 22, (10, 0), (11, 0)).place("Online"),
        timed("Planning", 22, (14, 0), (15, 0)).tentative(true),
        all_day("Visit", 21, 23),
    ])
}

#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Picker,
    /// Its days alone.
    Days,
    /// With the year's arrows and the weeks' numbers, as in a sidebar.
    Numbered,
    /// One week's days alone.
    Strip,
    Month,
    /// Its weeks without end.
    Endless,
    Week,
    /// With an event being added on Thursday.
    Adding,
    /// Two days without end.
    Running,
}

/// A view keeping the cursor as an app would.
struct Diary {
    shown: Shown,
    cursor: CalendarCursor,
    events: Rc<[CalendarEvent]>,
    opened: Vec<CalendarOpened>,
    created: Vec<CalendarSlot>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    bar: ScrollBar,
    top: Date,
    rows: PagerState,
}

impl Render for Diary {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let moved = cx.listener(|diary: &mut Diary, to: &CalendarCursor, _, cx| {
            diary.cursor = to.clone();
            cx.notify();
        });
        let opened = cx.listener(|diary: &mut Diary, opened: &CalendarOpened, _, cx| {
            diary.opened.push(opened.clone());
            cx.notify();
        });
        let created = cx.listener(|diary: &mut Diary, slot: &CalendarSlot, _, cx| {
            diary.created.push(*slot);
            cx.notify();
        });
        let view = match self.shown {
            Shown::Picker | Shown::Days | Shown::Numbered | Shown::Strip => Calendar::new("calendar", self.cursor.date)
                .heading(matches!(self.shown, Shown::Picker | Shown::Numbered))
                .year_arrows(self.shown == Shown::Numbered)
                .week_numbers(self.shown == Shown::Numbered)
                .one_week(self.shown == Shown::Strip)
                .today(date(12, 21))
                .has_events(|day| day == date(12, 22))
                .focus(&self.focus)
                .on_cursor(move |&date, window, cx| {
                    moved(&CalendarCursor::day(date), window, cx)
                })
                .on_select(move |&date, window, cx| {
                    let opening = CalendarOpened {
                        at: CalendarCursor::day(date),
                        bounds: Bounds::default(),
                        clicked: false,
                    };
                    opened(&opening, window, cx)
                })
                .build(&style, window, cx)
                .into_any_element(),
            Shown::Month => MonthView::new("calendar", &self.cursor, self.events.clone())
                .today(date(12, 21))
                .focus(&self.focus)
                .on_cursor(moved)
                .on_activate(opened)
                .build(&style, window)
                .into_any_element(),
            Shown::Endless => MonthView::new("calendar", &self.cursor, self.events.clone())
                .scrolling(
                    self.top,
                    &self.rows,
                    cx.listener(|diary: &mut Diary, by: &i32, _, cx| {
                        diary.top = MonthView::row_on(diary.top, *by, Weekday::Monday);
                        cx.notify();
                    }),
                )
                .focus(&self.focus)
                .on_cursor(moved)
                .on_activate(opened)
                .build(&style, window)
                .into_any_element(),
            Shown::Running => WeekView::new(
                "calendar",
                self.cursor.date,
                &self.cursor,
                self.events.clone(),
                &self.scroll,
                &self.bar,
            )
            .days(2)
            .scrolling(
                &self.rows,
                cx.listener(|diary: &mut Diary, by: &i32, _, cx| {
                    diary.cursor = CalendarCursor::day(add_days(diary.cursor.date, *by));
                    cx.notify();
                }),
            )
            .focus(&self.focus)
            .on_cursor(moved)
            .build(&style, window)
            .into_any_element(),
            Shown::Week | Shown::Adding => WeekView::new(
                "calendar",
                WeekView::start(self.cursor.date, Weekday::Monday),
                &self.cursor,
                self.events.clone(),
                &self.scroll,
                &self.bar,
            )
            .now(date(12, 21).at(12, 0, 0, 0))
            .focus(&self.focus)
            .on_cursor(moved)
            .on_activate(opened)
            .on_create(created)
            .when_some(
                (self.shown == Shown::Adding).then(|| timed("Dinner", 24, (10, 0), (12, 0))),
                WeekView::adding,
            )
            .build(&style, window)
            .into_any_element(),
        };
        div().size_full().child(view)
    }
}

fn open(cx: &mut TestAppContext, shown: Shown) -> (Entity<Diary>, &mut VisualTestContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, style::DEFAULT_ACCENT));
        cx.set_animations_enabled(false);
    });
    let (diary, window) = cx.add_window_view(|window, cx| {
        let focus = cx.focus_handle();
        focus.focus(window);
        Diary {
            shown,
            cursor: CalendarCursor::day(date(12, 21)),
            events: events(),
            opened: Vec::new(),
            created: Vec::new(),
            focus,
            scroll: ScrollHandle::new(),
            bar: ScrollBar::default(),
            top: date(12, 1),
            rows: PagerState::rows(),
        }
    });
    window.simulate_resize(size(px(1200.), px(900.)));
    window.run_until_parked();
    (diary, window)
}

/// The cursor after `keys`.
fn press(
    diary: &Entity<Diary>,
    window: &mut VisualTestContext,
    keys: &str,
) -> CalendarCursor {
    window.simulate_keystrokes(keys);
    window.run_until_parked();
    diary.read_with(window, |diary, _| diary.cursor.clone())
}

/// What a screen reader reads as the focus: the item the focused view says
/// the keyboard is on.
fn focused(window: &mut VisualTestContext) -> (Role, String) {
    let view = window.a11y_focused().expect("a focus");
    let at = view.active_descendant().expect("an item in it");
    let nodes = window.a11y_tree_with_ids();
    let (_, node) = nodes.iter().find(|(id, _)| *id == at).expect("its node");
    (node.role(), node.label().unwrap_or_default().to_owned())
}

fn on(day: i8, event: &'static str) -> CalendarCursor {
    CalendarCursor::event(date(12, day), event)
}

#[skaera::test]
fn a_weeks_arrows_go_through_a_day_in_order_and_across_by_time(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Week);
    assert_eq!(press(&diary, window, "down"), on(21, "Visit"));
    assert_eq!(press(&diary, window, "down"), on(21, "Stand-up"));
    assert_eq!(press(&diary, window, "down"), on(21, "Lunch"));
    assert_eq!(press(&diary, window, "down"), on(21, "Lunch"), "the last");
    // Planning at 14:00 is nearer 13:00 than Release at 10:00.
    assert_eq!(press(&diary, window, "right"), on(22, "Planning"));
    assert_eq!(press(&diary, window, "home"), on(22, "Visit"));
    assert_eq!(press(&diary, window, "end"), on(22, "Planning"));
    // Escape goes back to the day, as in a month.
    assert_eq!(press(&diary, window, "escape"), CalendarCursor::day(date(12, 22)));
    assert_eq!(press(&diary, window, "end"), on(22, "Planning"));
    // Nothing with a time on Wednesday: its heading.
    let wednesday = CalendarCursor::day(date(12, 23));
    assert_eq!(press(&diary, window, "right"), wednesday);
    let next = CalendarCursor::day(date(12, 30));
    assert_eq!(press(&diary, window, "pagedown"), next);
}

#[skaera::test]
fn a_week_goes_on_past_its_ends(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Week);
    let sunday = CalendarCursor::day(date(12, 20));
    assert_eq!(press(&diary, window, "left"), sunday);
    let monday = CalendarCursor::day(date(12, 21));
    assert_eq!(press(&diary, window, "right"), monday);
}

#[skaera::test]
fn a_week_is_heard_as_lists_of_events(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Week);
    let nodes = window.a11y_tree();
    find(&nodes, Role::Group, "Monday, December 21 to Sunday, December 27");
    find(&nodes, Role::Button, "Monday, December 21, today, 3 events");
    find(&nodes, Role::List, "All day");
    find(&nodes, Role::List, "Tuesday, December 22, 3 events");
    find(
        &nodes,
        Role::ListItem,
        "Visit, Monday, December 21 to Wednesday, December 23",
    );
    let release = "Release, 10:00 to 11:00, Work, Online";
    let release = find(&nodes, Role::ListItem, release);
    assert_eq!(release.description(), Some("Overlaps 1 other"));
    assert_eq!(release.position_in_set(), Some(2));
    let planning = "Planning, 14:00 to 15:00, Work, tentative";
    let planning = find(&nodes, Role::ListItem, planning);
    assert_eq!(planning.description(), None);

    // What the arrows reach is what's focused, all the way down.
    press(&diary, window, "down");
    let visit = "Visit, Monday, December 21 to Wednesday, December 23";
    assert_eq!(focused(window), (Role::ListItem, visit.into()));
    press(&diary, window, "down");
    let stand_up = "Stand-up, 09:00 to 09:30, Work";
    assert_eq!(focused(window), (Role::ListItem, stand_up.into()));
}

#[skaera::test]
fn a_screen_reader_opens_a_days_heading_as_enter_does(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Week);
    let nodes = window.a11y_tree_with_ids();
    let heading = |node: &skaera::accesskit::Node| {
        let day = |label: &str| label.starts_with("Tuesday, December 22");
        node.role() == Role::Button && node.label().is_some_and(day)
    };
    let (target_node, _) = nodes.iter().find(|(_, node)| heading(node)).unwrap();
    window.a11y_action(skaera::accesskit::ActionRequest {
        action: skaera::AccessibleAction::Click,
        target_tree: skaera::accesskit::TreeId::ROOT,
        target_node: *target_node,
        data: None,
    });
    let opened = diary.update(window, |diary, _| diary.opened.clone());
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].at, CalendarCursor::day(date(12, 22)));
    assert!(!opened[0].clicked && opened[0].bounds.size.width > px(0.));
}

/// Where a week's block or slot is drawn.
fn drawn(window: &mut VisualTestContext, id: &'static str) -> Bounds<Pixels> {
    window.debug_bounds(id).unwrap_or_else(|| panic!("{id} isn't drawn"))
}

#[skaera::test]
fn enter_and_a_click_open_an_event_from_where_its_drawn(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Week);
    press(&diary, window, "down down enter");
    let stand_up = drawn(window, "Stand-up-2026-12-21");
    let critique = drawn(window, "Critique-2026-12-22");
    window.simulate_click(critique.origin + point(px(20.), px(8.)), Modifiers::default());
    window.run_until_parked();
    diary.read_with(window, |diary, _| {
        let opened: Vec<_> = diary.opened.iter().map(|opened| opened.at.clone()).collect();
        assert_eq!(opened, [on(21, "Stand-up"), on(22, "Critique")]);
        assert_eq!(diary.opened[0].bounds, stand_up);
        assert_eq!(diary.cursor, on(22, "Critique"));
        assert_eq!(diary.created, [], "a click on an event isn't on its hour");
    });
}

#[skaera::test]
fn blocks_are_as_long_as_their_events_and_clear_of_titles(cx: &mut TestAppContext) {
    let (_, window) = open(cx, Shown::Week);
    let stand_up = drawn(window, "Stand-up-2026-12-21");
    let lunch = drawn(window, "Lunch-2026-12-21");
    let near = |a: Pixels, b: f32| (f32::from(a) - b).abs() < 1.;
    // 09:00 to 13:00, and half an hour against an hour.
    assert!(near(lunch.top() - stand_up.top(), 4. * 48.));
    assert!(near(stand_up.size.height, 22.) && near(lunch.size.height, 46.));
    let critique = drawn(window, "Critique-2026-12-22");
    let release = drawn(window, "Release-2026-12-22");
    assert!(release.left() > critique.left(), "set in over it");
    assert_eq!(release.right(), critique.right());
    assert!(f32::from(release.top() - critique.top()) > line_height() - 1.);
    // The page's edge round a block stops short of the line down its day's
    // left, which used to break beside every event.
    let monday = drawn(window, "column-2026-12-21");
    assert!(stand_up.left() - monday.left() >= px(3.), "{stand_up:?} {monday:?}");
    assert!(monday.right() - stand_up.right() >= px(2.));
}

#[skaera::test]
fn a_click_on_an_empty_time_starts_an_event_there(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Week);
    let friday = drawn(window, "column-2026-12-25");
    // Ten to three.
    let at = friday.origin + point(px(30.), px(14.85 * 48.));
    window.simulate_click(at, Modifiers::default());
    window.run_until_parked();
    diary.read_with(window, |diary, _| {
        let [slot] = diary.created[..] else {
            panic!("{:?}", diary.created)
        };
        assert_eq!(slot.start, date(12, 25).at(14, 30, 0, 0));
        assert!(slot.bounds.contains(&at));
        assert_eq!(slot.bounds.size.height, px(24.));
        assert_eq!(diary.opened, []);
    });
}

#[skaera::test]
fn an_event_past_midnight_is_on_both_days(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Week);
    diary.update(window, |diary, cx| {
        let time = EventTime::Timed {
            start: date(12, 24).at(23, 0, 0, 0),
            end: date(12, 25).at(1, 30, 0, 0),
        };
        diary.events = Rc::new([CalendarEvent::new("Mass", "Mass", time)]);
        diary.cursor = CalendarCursor::day(date(12, 24));
        cx.notify();
    });
    assert_eq!(press(&diary, window, "down"), on(24, "Mass"));
    // The keyboard brings it into view.
    crate::motion::advance(std::time::Duration::from_secs(1));
    diary.update(window, |_, cx| cx.notify());
    window.run_until_parked();
    let (eve, view) = (drawn(window, "Mass-2026-12-24"), drawn(window, "calendar"));
    assert!(eve.bottom() <= view.bottom() && eve.top() > view.top(), "{eve:?} in {view:?}");
    assert_eq!(press(&diary, window, "right"), on(25, "Mass"));
    assert_eq!(drawn(window, "Mass-2026-12-25").size.height, px(1.5 * 48. - 2.));
}

#[skaera::test]
fn a_months_arrows_move_by_day_and_enter_goes_into_one(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Month);
    let day = |month, day| CalendarCursor::day(date(month, day));
    assert_eq!(press(&diary, window, "right"), day(12, 22));
    assert_eq!(press(&diary, window, "up"), day(12, 15));
    assert_eq!(press(&diary, window, "pageup"), day(11, 15));
    press(&diary, window, "pagedown down");
    assert_eq!(press(&diary, window, "enter"), on(22, "Visit"));
    // Up from the day's first event stays, and the focus ring is told.
    window.update(|window, _| window.take_focus_stopped());
    assert_eq!(press(&diary, window, "up"), on(22, "Visit"));
    let stopped = window.update(|window, _| window.take_focus_stopped());
    assert_eq!(stopped, Some(skaera::FocusDirection::Up));
    assert_eq!(press(&diary, window, "down"), on(22, "Critique"));
    assert_eq!(window.update(|window, _| window.take_focus_stopped()), None);
    assert_eq!(press(&diary, window, "escape"), day(12, 22));
    let nodes = window.a11y_tree();
    find(&nodes, Role::Grid, "December 2026");
    find(&nodes, Role::GridCell, "Tuesday, December 22, 4 events");
    // One title row and the weeks from 30 November to 3 January.
    assert_eq!(all(&nodes, Role::Row).len(), 6);
}

#[skaera::test]
fn a_date_is_picked_by_key(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Picker);
    press(&diary, window, "right enter");
    let picked = diary.read_with(window, |diary, _| diary.opened[0].at.clone());
    assert_eq!(picked, CalendarCursor::day(date(12, 22)));
    let (role, label) = focused(window);
    assert_eq!(role, Role::GridCell);
    assert!(label.starts_with("Tuesday, December 22"), "{label}");
}

/// A month shows its own days and no other's.
#[skaera::test]
fn a_month_leaves_out_the_days_either_side(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Picker);
    assert_eq!(all(&window.a11y_tree(), Role::GridCell).len(), 31);
    // The keyboard still goes on into the next.
    press(&diary, window, "end down");
    press(&diary, window, "down");
    find(&window.a11y_tree(), Role::Grid, "January 2027");
    assert_eq!(all(&window.a11y_tree(), Role::GridCell).len(), 31);
}

/// Without its heading a month has no arrows of its own, and is still named
/// and still goes by key.
#[skaera::test]
fn a_month_without_its_heading_is_still_named(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Days);
    let nodes = window.a11y_tree();
    assert!(all(&nodes, Role::Button).is_empty());
    find(&nodes, Role::Grid, "December 2026");
    press(&diary, window, "pagedown");
    find(&window.a11y_tree(), Role::Grid, "January 2027");
}

/// Weeks are numbered as ISO 8601 has them, and the year has its arrows.
#[skaera::test]
fn a_months_weeks_are_numbered_and_its_year_steps(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Numbered);
    assert_eq!(all(&window.a11y_tree(), Role::RowHeader).len(), 6);
    find(&window.a11y_tree(), Role::RowHeader, "Week 49");
    find(&window.a11y_tree(), Role::RowHeader, "Week 53");
    let next = window.debug_bounds("calendar-next-year").unwrap().center();
    window.simulate_click(next, Default::default());
    diary.read_with(window, |diary, _| assert_eq!(diary.cursor.date.year(), 2027));
    find(&window.a11y_tree(), Role::Grid, "December 2027");
}

/// No strip between two days is nobody's.
#[skaera::test]
fn a_day_is_pressed_by_its_very_edge(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Month);
    let eighth = window.debug_bounds("ground-2026-12-08").unwrap();
    for (at, day) in [(eighth.left() + px(1.), 8), (eighth.left() - px(1.), 7)] {
        window.simulate_click(point(at, eighth.bottom() - px(1.)), Modifiers::default());
        window.run_until_parked();
        diary.read_with(window, |diary, _| assert_eq!(diary.cursor.date, date(12, day)));
    }
}

/// Rows with no room for an event say with a dot which days have any, and draw no part of one.
#[skaera::test]
fn a_low_months_busy_days_have_a_dot(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Month);
    let (id, busy) = diary.read_with(window, |diary, _| {
        let event = &diary.events[0];
        (event.id.clone(), event.days().0)
    });
    let named = |name: String| -> &'static str { name.leak() };
    let (event, dot) = (named(format!("{id}-{busy}")), named(format!("dot-{busy}")));
    assert!(window.debug_bounds(event).is_some());
    assert!(window.debug_bounds(dot).is_none());
    window.simulate_resize(size(px(1200.), px(320.)));
    window.run_until_parked();
    assert!(window.debug_bounds(event).is_none());
    let dot = window.debug_bounds(dot).unwrap();
    let ground = window.debug_bounds(named(format!("ground-{busy}"))).unwrap();
    assert!(dot.top() > ground.top() && dot.bottom() <= ground.bottom(), "{dot:?} {ground:?}");
}

/// On a phone, a month is seen whole with three of a day's events: as many weeks as it has,
/// and three events or two and how many more there are. Lying on its side it's fewer weeks.
#[skaera::test]
fn a_phones_month_is_seen_whole_with_three_events_a_day(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Endless);
    window.simulate_typing_on_screen();
    let shown = |window: &mut VisualTestContext| {
        ["a", "b", "c", "d"].map(|id| {
            let id: &'static str = format!("{id}-2026-12-22").leak();
            window.debug_bounds(id).is_some()
        })
    };
    let show = |window: &mut VisualTestContext, top: Date, events: &[&'static str]| {
        let day = |id: &&'static str| timed(id, 22, (9, 0), (10, 0));
        let events: Rc<[CalendarEvent]> = events.iter().map(day).collect();
        diary.update(window, |diary, cx| {
            (diary.top, diary.events) = (top, events);
            cx.notify();
        });
        window.run_until_parked();
    };
    for (tall, whole) in [(360., false), (560., true)] {
        window.simulate_resize(size(px(360.), px(tall)));
        show(window, date(12, 21), &["a", "b", "c"]);
        assert_eq!(shown(window), [true, true, true, false], "{tall}");
        show(window, date(12, 21), &["a", "b", "c", "d"]);
        assert_eq!(shown(window), [true, true, false, false], "{tall}");
        assert!(window.debug_bounds("more-2026-12-22").is_some());
        let (from, rows) = diary.read_with(window, |diary, _| (date(12, 1), diary.rows.clone()));
        let first = MonthView::first_with(from, &rows, date(12, 31), Weekday::Monday);
        assert_eq!(first == from, whole, "{tall}: {first}");
        show(window, first, &["a"]);
        let page = window.debug_bounds("calendar").unwrap();
        let last = window.debug_bounds("ground-2026-12-31").unwrap();
        assert!(last.bottom() <= page.bottom() + px(1.), "{tall}: {last:?} {page:?}");
    }
}

/// Today and the day chosen are told apart, and a number is read on both.
#[test]
fn todays_red_and_the_chosen_fill_are_told_apart() {
    for dark in [true, false] {
        let style = Style::for_scheme("Inter".into(), dark, style::DEFAULT_ACCENT);
        let look = |today, selected| day_colours(today, selected, style.text, &style);
        let red = today_reds(&style);
        assert_eq!(look(false, false), (None, style.text));
        assert_eq!(look(true, false), (None, red.0));
        assert_eq!(look(true, true), (Some(red.1), skaera::white()));
        assert_eq!(look(false, true), (Some(style.text), style.main));
    }
}

/// A week's strip has its seven days, and the arrows go on to the next.
#[skaera::test]
fn a_strip_of_one_week_goes_by_key(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Strip);
    assert_eq!(all(&window.a11y_tree(), Role::GridCell).len(), 7);
    let before = diary.read_with(window, |diary, _| diary.cursor.date);
    press(&diary, window, "down");
    let after = diary.read_with(window, |diary, _| diary.cursor.date);
    assert_eq!(after, layout::add_days(before, 7));
    assert_eq!(all(&window.a11y_tree(), Role::GridCell).len(), 7);
}

#[test]
fn accents_follow_the_palette_and_own_colours_stay_their_own() {
    let [dark, light] = [true, false].map(|dark| {
        Style::for_scheme("Inter".into(), dark, style::DEFAULT_ACCENT)
    });
    let (dark, light) = if dark.light { (light, dark) } else { (dark, light) };
    let rose = CalendarColour::Accent(3);
    assert_eq!(rose.rgb(&dark), style::ACCENTS[3].dark);
    assert_eq!(rose.rgb(&light), style::ACCENTS[3].light);
    // One that's seen on either page isn't touched.
    let orange = CalendarColour::Custom(0xc8743a);
    assert_eq!(orange.rgb(&dark), 0xc8743a);
    assert_eq!(orange.rgb(&light), 0xc8743a);
    // What a colour row gives back is the choice it was.
    for style in [&dark, &light] {
        for at in 0..style::ACCENTS.len() {
            let accent = CalendarColour::Accent(at);
            assert_eq!(CalendarColour::of(accent.colour(style), style), accent);
        }
        assert_eq!(CalendarColour::of(orange.colour(style), style), orange);
    }
}

#[test]
fn a_colour_that_would_be_lost_against_the_page_is_moved_until_seen() {
    for scheme in [true, false] {
        let style = Style::for_scheme("Inter".into(), scheme, style::DEFAULT_ACCENT);
        let page = Colours::of(style.light).main;
        let seen = if style.light { 55. } else { 32. };
        for own in [0x000000, 0xffffff, 0x10104a, 0xffff66, 0x808080] {
            let drawn = CalendarColour::Custom(own).rgb(&style);
            assert!(style::apca(drawn, page).abs() >= seen, "{own:06x}");
        }
    }
}

#[skaera::test]
fn an_endless_months_wheel_goes_by_weeks_and_never_ends(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Endless);
    let named = |window: &mut VisualTestContext, label: &str| {
        !all(&window.a11y_tree(), Role::Grid)
            .iter()
            .any(|grid| grid.label() != Some(label))
    };
    assert!(named(window, "December 2026"));
    let notch = |window: &mut VisualTestContext, lines: f32| {
        window.simulate_event(ScrollWheelEvent {
            position: skaera::point(px(600.), px(400.)),
            delta: ScrollDelta::Lines(skaera::point(0., lines)),
            ..Default::default()
        });
        window.run_until_parked();
    };
    notch(window, -3.);
    diary.read_with(window, |diary, _| assert_eq!(diary.top, date(12, 7)));
    // The week December and January share is a row in each.
    for _ in 0..4 {
        notch(window, -3.);
    }
    assert!(named(window, "January 2027"));
    diary.read_with(window, |diary, _| {
        assert_eq!(diary.top, Date::constant(2027, 1, 1))
    });
    for _ in 0..60 {
        notch(window, -3.);
    }
    diary.read_with(window, |diary, _| {
        assert!(diary.top > Date::constant(2027, 10, 1), "{}", diary.top)
    });
    // The cursor stays where it was, and the keys go on from there.
    assert_eq!(press(&diary, window, "right"), CalendarCursor::day(date(12, 22)));
    for _ in 0..65 {
        notch(window, 3.);
    }
    assert!(named(window, "December 2026"));
    diary.read_with(window, |diary, _| assert_eq!(diary.top, date(12, 1)));
    // Only the weeks in sight are made: December's five, January's first, and
    // the weekdays.
    assert_eq!(all(&window.a11y_tree(), Role::Row).len(), 7);
}

#[test]
fn months_that_scroll_are_blocks_of_their_own() {
    let on = |first, by| MonthView::row_on(first, by, Weekday::Monday);
    let jan = |day| Date::constant(2027, 1, day);
    // December 2026 begins on a Tuesday, January 2027 on a Friday.
    assert_eq!(on(date(12, 1), 1), date(12, 7));
    assert_eq!(on(date(12, 28), 1), jan(1));
    assert_eq!(on(jan(1), 1), jan(4));
    assert_eq!(on(jan(4), -2), date(12, 28));
    assert_eq!(on(date(12, 1), 5), jan(1));
    let between = |from, to| MonthView::rows_between(from, to, Weekday::Monday);
    assert_eq!(between(date(12, 1), jan(3)), 5);
    assert_eq!(between(jan(1), date(12, 30)), -1);
    assert_eq!(between(date(1, 1), date(12, 1)), 6, "no more than a page");
    // December's five rows, and no more: January's are under its name.
    let shows = |first, day| MonthView::shows(first, day, Weekday::Monday);
    assert!(shows(date(12, 1), date(12, 31)));
    assert!(!shows(date(12, 1), jan(1)) && !shows(date(12, 7), date(12, 6)));
    // August 2026 takes six.
    assert!(shows(date(8, 1), date(8, 31)));
}

#[skaera::test]
fn a_flick_through_the_months_stops_wherever_it_ends(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Endless);
    let swipe = |window: &mut VisualTestContext, by: f32, touch_phase| {
        window.simulate_event(ScrollWheelEvent {
            position: skaera::point(px(600.), px(400.)),
            delta: ScrollDelta::Pixels(skaera::point(px(0.), px(by))),
            touch_phase,
            ..Default::default()
        });
        window.run_until_parked();
    };
    for _ in 0..4 {
        swipe(window, -60., skaera::TouchPhase::Moved);
    }
    swipe(window, 0., skaera::TouchPhase::Ended);
    diary.read_with(window, |diary, _| {
        assert!(diary.top.day() > 1, "not drawn to a month's start: {}", diary.top);
        assert!(diary.top > date(12, 1));
    });
}

#[skaera::test]
fn days_without_end_go_by_under_a_swipe_a_whole_one_at_rest(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Running);
    diary.update(window, |diary, cx| {
        diary.rows = PagerState::default();
        cx.notify();
    });
    window.run_until_parked();
    let monday = drawn(window, "column-2026-12-21");
    let day = f32::from(monday.size.width);
    let swipe = |window: &mut VisualTestContext, by: f32, phase: TouchPhase| {
        window.simulate_event(ScrollWheelEvent {
            position: skaera::point(px(600.), px(400.)),
            delta: ScrollDelta::Pixels(skaera::point(px(by), px(0.))),
            touch_phase: phase,
            ..Default::default()
        });
        window.run_until_parked();
    };
    swipe(window, -day * 0.25, TouchPhase::Moved);
    let on = drawn(window, "column-2026-12-21").left();
    assert!((f32::from(monday.left() - on) - day * 0.25).abs() < 8.);
    // The third day comes in as the first goes, and only those in sight are
    // there.
    drawn(window, "column-2026-12-23");
    assert!(window.debug_bounds("column-2026-12-24").is_none());
    // Fingers going on for days: it's one on all the same, a whole one.
    for _ in 0..8 {
        swipe(window, -day * 0.25, TouchPhase::Moved);
    }
    crate::motion::advance(std::time::Duration::from_secs(1));
    swipe(window, 0., TouchPhase::Ended);
    diary.read_with(window, |diary, _| assert_eq!(diary.cursor.date, date(12, 22)));
    assert_eq!(drawn(window, "column-2026-12-22"), monday);
    let nodes = window.a11y_tree();
    find(&nodes, Role::Group, "Tuesday, December 22 to Wednesday, December 23");
}

#[skaera::test]
fn hours_start_right_under_whats_over_them(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Week);
    // Nothing over the first hour to look like a short one.
    let column = drawn(window, "column-2026-12-21");
    diary.read_with(window, |diary, _| {
        assert_eq!(column.top(), diary.scroll.bounds().top() + diary.scroll.offset().y);
        assert_eq!(column.size.height, px(24. * 48.));
    });
}

#[test]
fn times_are_written_by_either_clock() {
    use CalendarClock::{Twelve, TwentyFour};
    let at = |hour, minute| Time::constant(hour, minute, 0, 0);
    let both = |time| [TwentyFour.words(time), Twelve.words(time)];
    assert_eq!(both(at(0, 5)), ["00:05", "12:05 am"]);
    assert_eq!(both(at(9, 30)), ["09:30", "9:30 am"]);
    assert_eq!(both(at(12, 0)), ["12:00", "12:00 pm"]);
    assert_eq!(both(at(23, 59)), ["23:59", "11:59 pm"]);
    let hours = [0, 11, 12, 13].map(|hour| Twelve.hour(hour));
    assert_eq!(hours, ["12 am", "11 am", "12 pm", "1 pm"]);
    let lunch = timed("Lunch", 21, (13, 0), (14, 0));
    assert_eq!(lunch.spoken(Twelve), "Lunch, 1:00 pm to 2:00 pm, Work");
}

#[test]
fn an_events_words_say_whose_it_is() {
    for dark in [true, false] {
        let mut style = Style::for_scheme("Inter".into(), dark, style::DEFAULT_ACCENT);
        let ink = |at, style: &Style| CalendarColour::Accent(at).ink(style);
        assert_ne!(ink(0, &style), ink(3, &style));
        assert_ne!(ink(0, &style), style.text);
        style.high_contrast = true;
        assert_eq!(ink(0, &style), style.text);
    }
}

#[skaera::test]
fn an_event_being_added_is_drawn_at_its_time(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Adding);
    let adding = window.debug_bounds("adding").expect("it's drawn");
    // On Thursday, the fourth of seven days, and two hours tall.
    let hour = window.debug_bounds("adding").map(|at| at.size.height / 2.).unwrap();
    assert!(adding.origin.x > px(1200. * 3. / 7.) && adding.right() < px(1200. * 5. / 7.));
    assert!(hour > px(30.));
    // It isn't one of the week's events: the keyboard passes it by.
    let thursday = CalendarCursor::day(date(12, 24));
    assert_eq!(press(&diary, window, "right right right"), thursday);
    assert_eq!(press(&diary, window, "down"), thursday);
}

/// Only its arrows turned it, which on a phone are small and far from the thumb.
#[skaera::test]
fn a_swipe_turns_a_pickers_month(cx: &mut TestAppContext) {
    let (diary, window) = open(cx, Shown::Picker);
    let at = drawn(window, "calendar").center();
    let swipe = |window: &mut VisualTestContext, by: f32, phase: TouchPhase| {
        window.simulate_event(ScrollWheelEvent {
            position: at,
            delta: ScrollDelta::Pixels(skaera::point(px(by), px(0.))),
            touch_phase: phase,
            ..Default::default()
        });
        window.run_until_parked();
    };
    let wide = f32::from(drawn(window, "calendar").size.width);
    for (way, month) in [(-1., 1), (1., 12), (1., 11)] {
        (0..4).for_each(|_| swipe(window, way * wide * 0.2, TouchPhase::Moved));
        crate::motion::advance(std::time::Duration::from_secs(1));
        swipe(window, 0., TouchPhase::Ended);
        diary.read_with(window, |diary, _| assert_eq!(diary.cursor.date.month(), month));
    }
    // Only looked through: no day was chosen.
    diary.read_with(window, |diary, _| assert!(diary.opened.is_empty()));
}
