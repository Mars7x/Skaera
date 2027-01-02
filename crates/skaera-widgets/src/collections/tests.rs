//! The collections' tests: windowing, selection by press, key and rubber
//! band, the keyboard and type-ahead, what screen readers hear, scrolling,
//! the column header, and what a drag looks like.

use super::*;
use crate::a11y_tests::{all, find};
use crate::focus::Ring;
use crate::input::CheckButton;
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    Context, Entity, FocusHandle, Modifiers, MouseButton, Render, Role, ScrollHandle, SharedString,
    TestAppContext, UniformListScrollHandle, VisualTestContext, Window, div, point, px, size,
};
use std::cell::RefCell;
use std::rc::Rc;

/// How the test view shows its items.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    List,
    Grid,
    Table,
}

/// A view of `count` named items, keeping a selection as an app would.
struct Files {
    shown: Shown,
    names: Rc<Vec<SharedString>>,
    keys: Vec<usize>,
    selection: Selection<usize>,
    scroll: UniformListScrollHandle,
    bar: ScrollBar,
    focus: FocusHandle,
    ring: Ring,
    built: Rc<RefCell<Vec<usize>>>,
    activated: Vec<usize>,
    sorted: Option<(usize, SortOrder)>,
    /// Whether presses on items are the view's.
    presses: bool,
    /// Whether the view is told of selection changes.
    selects: bool,
    /// Keys that went on past the view.
    passed: Rc<RefCell<Vec<String>>>,
}

const ROW: f32 = 40.;
const CELL: f32 = 100.;
const GAP: f32 = 10.;

fn name(index: usize) -> SharedString {
    let fruit = ["apple", "banana", "cherry", "damson", "elder"];
    format!("{}-{index:03}", fruit[index % fruit.len()]).into()
}

impl Files {
    fn new(shown: Shown, count: usize, cx: &mut Context<Self>) -> Self {
        Files {
            shown,
            names: Rc::new((0..count).map(name).collect()),
            keys: (0..count).collect(),
            selection: Selection::new(SelectionMode::Multiple),
            scroll: UniformListScrollHandle::default(),
            bar: ScrollBar::default(),
            focus: cx.focus_handle(),
            ring: Ring::default(),
            built: Rc::default(),
            activated: Vec::new(),
            sorted: Some((0, SortOrder::Ascending)),
            presses: true,
            selects: true,
            passed: Rc::default(),
        }
    }

    fn chosen(&self) -> Vec<usize> {
        let mut chosen: Vec<usize> = self.selection.selected().copied().collect();
        chosen.sort();
        chosen
    }
}

impl Render for Files {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.built.borrow_mut().clear();
        let count = self.keys.len();
        let built = self.built.clone();
        let item = cx.processor(move |files: &mut Files, index: usize, _, _| {
            built.borrow_mut().push(index);
            let label = files.names[index].clone();
            let selected = files.selection.is_selected(&files.keys[index]);
            match files.shown {
                Shown::Table => Item::row(
                    label.clone(),
                    [
                        div().child(label).into_any_element(),
                        div().child("2 kB").into_any_element(),
                    ],
                )
                .selected(selected),
                // The third is current, whatever's selected.
                _ => Item::new(label.clone(), div().child(label))
                    .selected(selected)
                    .current(index == 2),
            }
        });
        let names = self.names.clone();
        let on_select = cx.listener(|files, change: &SelectionChange, _, cx| {
            files.selection.apply(change, &files.keys);
            cx.notify();
        });

        let me = cx.entity().downgrade();
        let on_activate = move |index: usize, _: &mut Window, cx: &mut skaera::App| {
            me.update(cx, |files, cx| {
                files.activated.push(index);
                cx.notify();
            })
            .ok();
        };
        let on_sort = cx.listener(|files, column: &usize, _, cx| {
            files.sorted = match files.sorted {
                Some((at, SortOrder::Ascending)) if at == *column => {
                    Some((at, SortOrder::Descending))
                }
                _ => Some((*column, SortOrder::Ascending)),
            };
            cx.notify();
        });
        let cursor = self.selection.cursor_index(&self.keys);
        let view = match self.shown {
            Shown::List => {
                let list = ListView::new("files", &self.scroll, count, ROW, item)
                    .label("Files")
                    .mode(SelectionMode::Multiple)
                    .cursor(cursor)
                    .has_selection(!self.selection.is_empty())
                    .focus(&self.focus)
                    .focus_ring(&self.ring)
                    .names(move |at| names[at].clone())
                    .on_activate(on_activate);
                let list = if self.selects {
                    list.on_select(on_select)
                } else {
                    list
                };
                list.build(&style, window, cx)
            }
            Shown::Grid => GridView::new(
                "files",
                &self.scroll,
                count,
                GridLayout::fixed(4, CELL, CELL, GAP),
                item,
            )
            .label("Files")
            .mode(SelectionMode::Multiple)
            .cursor(cursor)
            .has_selection(!self.selection.is_empty())
            .focus(&self.focus)
            .focus_ring(&self.ring)
            .names(move |at| names[at].clone())
            .on_select(on_select)
            .on_activate(on_activate)
            .item_presses(self.presses)
            .build(&style, window, cx),
            Shown::Table => ColumnView::new(
                "files",
                &self.scroll,
                count,
                ROW,
                [
                    Column::new("name", "Name"),
                    Column::new("size", "Size").width(90.).end(),
                ],
                item,
            )
            .label("Files")
            .mode(SelectionMode::Multiple)
            .cursor(cursor)
            .has_selection(!self.selection.is_empty())
            .focus(&self.focus)
            .focus_ring(&self.ring)
            .sorted(self.sorted)
            .on_sort(move |column, window, cx| on_sort(&column, window, cx))
            .on_select(on_select)
            .on_activate(on_activate)
            .build(&style, window, cx),
        };
        let base = self.scroll.0.borrow().base_handle.clone();
        let passed = self.passed.clone();
        div()
            .size_full()
            .on_key_down(move |event, _, _| {
                passed.borrow_mut().push(event.keystroke.key.clone());
            })
            .child(
            ScrolledWindow::new("area", &base, &self.bar)
                .list(view)
                .build(&style),
        )
    }
}

fn set_style(cx: &mut TestAppContext, light: bool, animations: bool) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme(
            "Inter".into(),
            light,
            crate::style::DEFAULT_ACCENT,
        ));
        cx.set_animations_enabled(animations);
    });
}

/// Draws again, as the next frame would.
fn redraw(window: &mut VisualTestContext) {
    window.update(|window, _| window.refresh());
    window.run_until_parked();
}

fn open(
    cx: &mut TestAppContext,
    shown: Shown,
    count: usize,
    animations: bool,
) -> (Entity<Files>, &mut VisualTestContext) {
    set_style(cx, false, animations);
    let (view, window) = cx.add_window_view(|_, cx| Files::new(shown, count, cx));
    window.simulate_resize(size(px(460.), px(400.)));
    window.run_until_parked();
    // Uniform lists measure their rows as they're first drawn.
    redraw(window);
    (view, window)
}

/// The middle of item `index`'s place, in the window.
fn item_at(
    window: &mut VisualTestContext,
    files: &Entity<Files>,
    index: usize,
) -> skaera::Point<skaera::Pixels> {
    let view = window.debug_bounds("files").expect("the view");
    let (shown, offset) = files.read_with(window, |files, _| {
        (files.shown, files.scroll.0.borrow().base_handle.offset())
    });
    let at = match shown {
        Shown::Grid => point(
            px((index % 4) as f32 * (CELL + GAP) + CELL / 2.),
            px((index / 4) as f32 * (CELL + GAP) + CELL / 2.),
        ),
        // A table's rows are under its header, and its padding.
        Shown::Table => point(
            px(100.),
            px(column_view::HEADER_HEIGHT + 4. + index as f32 * ROW + ROW / 2.),
        ),
        Shown::List => point(px(100.), px(index as f32 * ROW + ROW / 2.)),
    };
    view.origin + at + offset
}

fn click_item(
    window: &mut VisualTestContext,
    files: &Entity<Files>,
    index: usize,
    modifiers: Modifiers,
) {
    let at = item_at(window, files, index);
    window.simulate_click(at, modifiers);
    window.run_until_parked();
}

fn chosen(window: &mut VisualTestContext, files: &Entity<Files>) -> Vec<usize> {
    files.read_with(window, |files, _| files.chosen())
}

// Windowing.

#[skaera::test]
fn a_long_list_builds_only_the_rows_in_view(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::List, 5000, false);
    let built = files.read_with(window, |files, _| files.built.borrow().clone());
    assert!(!built.is_empty() && built.len() < 20, "{}", built.len());
    assert_eq!(built[0], 0);
    // Scrolled far down, the rows there are built, and none from the top.
    files.update(window, |files, _| {
        files
            .scroll
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.), px(-100_000.)))
    });
    redraw(window);
    let built = files.read_with(window, |files, _| files.built.borrow().clone());
    assert!(built.len() < 20, "{}", built.len());
    // (The first row is built each frame too, alone, for the uniform list
    // to measure a row by.)
    assert!(
        built.iter().all(|at| *at == 0 || (2490..2520).contains(at)),
        "{built:?}"
    );
    assert!(built.iter().any(|at| (2490..2520).contains(at)));
}

#[skaera::test]
fn a_grid_builds_only_the_rows_in_view(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::Grid, 4000, false);
    let built = files.read_with(window, |files, _| files.built.borrow().clone());
    // Four rows of four in 400 points, and a little over.
    assert!(built.len() <= 24 && built.len() >= 12, "{}", built.len());
}

/// A list with room under its last row, for a bar over its foot.
struct WithRoom {
    room: f32,
    scroll: UniformListScrollHandle,
    built: Rc<RefCell<Vec<usize>>>,
}

impl Render for WithRoom {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.built.borrow_mut().clear();
        let built = self.built.clone();
        let list = ListView::new("rows", &self.scroll, 200, ROW, move |at, _, _| {
            built.borrow_mut().push(at);
            Item::new(format!("Row {at}"), div())
        })
        .padding(0., 0., self.room)
        .build(&style, window, cx);
        div().size_full().child(list)
    }
}

#[skaera::test]
fn rows_show_through_the_room_under_the_last(cx: &mut TestAppContext) {
    set_style(cx, false, false);
    let (view, window) = cx.add_window_view(|_, _| WithRoom {
        room: 0.,
        scroll: Default::default(),
        built: Rc::default(),
    });
    window.simulate_resize(skaera::size(px(400.), px(400.)));
    window.run_until_parked();
    let last = |window: &mut VisualTestContext| {
        view.read_with(window, |view, _| view.built.borrow().iter().max().copied())
    };
    let without = last(window);
    assert!(without > Some(3));
    view.update(window, |view, cx| {
        view.room = 100.;
        cx.notify();
    });
    window.run_until_parked();
    assert_eq!(last(window), without);
}

struct Page {
    lazy: LazyRows,
    scroll: ScrollHandle,
    built: Rc<RefCell<Vec<usize>>>,
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let built = self.built.clone();
        built.borrow_mut().clear();
        let grid = GridView::new(
            "covers",
            Windowing::in_page(&self.lazy, &self.scroll),
            3000,
            GridLayout::fixed(3, 100., 150., 20.),
            move |index, _, _| {
                built.borrow_mut().push(index);
                Item::new(
                    format!("Game {index}"),
                    div()
                        .size_full()
                        .debug_selector(move || format!("cover-{index}")),
                )
            },
        )
        .mode(SelectionMode::None)
        .fill(None)
        .build(&style, window, cx);
        div()
            .id("page")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(div().h(px(300.)).child("Header"))
            .child(grid)
    }
}

#[skaera::test]
fn rows_in_a_page_are_built_near_the_screen(cx: &mut TestAppContext) {
    set_style(cx, false, false);
    let (page, window) = cx.add_window_view(|_, _| Page {
        lazy: LazyRows::default(),
        scroll: ScrollHandle::new(),
        built: Rc::default(),
    });
    window.simulate_resize(size(px(400.), px(600.)));
    window.run_until_parked();
    redraw(window);
    let built = page.read_with(window, |page, _| page.built.borrow().len());
    // A couple of chunks of eight rows of three, not a thousand rows.
    assert!(built > 0 && built <= 3 * 8 * 3, "{built}");
}

/// Rows in a page are a pitch apart (a cover and the gap under it), within
/// a chunk and from one chunk to the next, as the space standing in for
/// rows not built reckons them.
#[skaera::test]
fn rows_in_a_page_are_a_pitch_apart(cx: &mut TestAppContext) {
    set_style(cx, false, false);
    let (_, window) = cx.add_window_view(|_, _| Page {
        lazy: LazyRows::default(),
        scroll: ScrollHandle::new(),
        built: Rc::default(),
    });
    window.simulate_resize(size(px(400.), px(2000.)));
    window.run_until_parked();
    redraw(window);
    let top = |window: &mut VisualTestContext, index: usize| {
        let selector: &'static str = Box::leak(format!("cover-{index}").into_boxed_str());
        window.debug_bounds(selector).unwrap().top()
    };
    let first = top(window, 0);
    // The second row, and the first of the second chunk of eight rows.
    assert_eq!(top(window, 3) - first, px(170.));
    assert_eq!(top(window, 24) - first, px(8. * 170.));
}

// Selection.

#[skaera::test]
fn presses_select_toggle_and_extend(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::List, 50, false);
    click_item(window, &files, 2, Modifiers::default());
    assert_eq!(chosen(window, &files), [2]);
    click_item(window, &files, 4, Modifiers::control());
    assert_eq!(chosen(window, &files), [2, 4]);
    click_item(window, &files, 6, Modifiers::shift());
    assert_eq!(chosen(window, &files), [4, 5, 6]);
    // A plain press on one of several selected keeps them all until it's
    // let go, then selects only it.
    click_item(window, &files, 5, Modifiers::default());
    assert_eq!(chosen(window, &files), [5]);
}

#[skaera::test]
fn a_double_click_activates(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::List, 50, false);
    let at = item_at(window, &files, 3);
    window.simulate_click(at, Modifiers::default());
    window.simulate_event(skaera::MouseDownEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::default(),
        click_count: 2,
        first_mouse: false,
    });
    window.simulate_event(skaera::MouseUpEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::default(),
        click_count: 2,
    });
    window.run_until_parked();
    files.read_with(window, |files, _| assert_eq!(files.activated, [3]));
}

#[skaera::test]
fn a_rubber_band_selects_what_it_touches(cx: &mut TestAppContext) {
    // Six items in a grid of four: the room under the second row is empty.
    let (files, window) = open(cx, Shown::Grid, 6, false);
    let view = window.debug_bounds("files").unwrap();
    let start = view.origin + point(px(390.), px(300.));
    window.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    redraw(window);
    // Up and left over items 1, 2 and 3, and 5 (the second row's second).
    let end = view.origin + point(px(150.), px(50.));
    window.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
    window.run_until_parked();
    assert_eq!(chosen(window, &files), [1, 2, 3, 5]);
    window.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    window.run_until_parked();
    // A press on empty space selects nothing.
    window.simulate_click(start, Modifiers::default());
    window.run_until_parked();
    assert_eq!(chosen(window, &files), Vec::<usize>::new());
}

#[skaera::test]
fn an_app_can_keep_item_presses_and_escape_lets_go_of_a_band(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::Grid, 6, false);
    files.update_in(window, |files, window, cx| {
        files.presses = false;
        files.focus.focus(window);
        cx.notify();
    });
    redraw(window);
    // A press on an item is the app's: the view doesn't select it, nor
    // start a band from it.
    click_item(window, &files, 1, Modifiers::default());
    assert_eq!(chosen(window, &files), Vec::<usize>::new());
    // The keys are still the view's.
    window.simulate_keystrokes("right right");
    assert_eq!(chosen(window, &files), [1]);
    // A band from empty space still selects, and Escape lets go of it,
    // back to what was selected before.
    let view = window.debug_bounds("files").unwrap();
    let start = view.origin + point(px(390.), px(300.));
    window.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    redraw(window);
    let end = view.origin + point(px(150.), px(50.));
    window.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
    window.run_until_parked();
    assert_eq!(chosen(window, &files), [1, 2, 3, 5]);
    assert!(
        window.debug_bounds("files-band").is_some(),
        "the band shows"
    );
    window.simulate_keystrokes("escape");
    assert_eq!(chosen(window, &files), [1]);
    window.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    redraw(window);
    assert_eq!(chosen(window, &files), [1]);
    assert!(window.debug_bounds("files-band").is_none(), "and it's gone");
}

// The keyboard.

/// Escape clears a selection, and with nothing selected goes on past the
/// view (back, a dialog closing).
#[skaera::test]
fn escape_goes_on_with_nothing_selected(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::List, 40, false);
    files.update_in(window, |files, window, _| files.focus.focus(window));
    let passed = files.read_with(window, |files, _| files.passed.clone());
    window.simulate_keystrokes("escape");
    assert_eq!(*passed.borrow(), ["escape"]);
    window.simulate_keystrokes("down");
    assert_eq!(chosen(window, &files), [0]);
    passed.borrow_mut().clear();
    window.simulate_keystrokes("escape");
    assert!(chosen(window, &files).is_empty());
    assert!(passed.borrow().is_empty(), "clearing took it");
}

/// A view no one hears selections from lets the arrows and Space go on.
#[skaera::test]
fn keys_go_on_past_a_view_without_on_select(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::List, 40, false);
    files.update_in(window, |files, window, cx| {
        files.selects = false;
        files.focus.focus(window);
        cx.notify();
    });
    let passed = files.read_with(window, |files, _| files.passed.clone());
    window.simulate_keystrokes("down space");
    assert!(passed.borrow().iter().any(|key| key == "down"), "{:?}", passed.borrow());
}

#[skaera::test]
fn the_keyboard_moves_selects_and_activates(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::Grid, 40, false);
    files.update_in(window, |files, window, _| files.focus.focus(window));
    window.simulate_keystrokes("right");
    assert_eq!(chosen(window, &files), [0]);
    window.simulate_keystrokes("down");
    assert_eq!(chosen(window, &files), [4]);
    window.simulate_keystrokes("shift-right shift-right");
    assert_eq!(chosen(window, &files), [4, 5, 6]);
    window.simulate_keystrokes("ctrl-down ctrl-space");
    assert_eq!(chosen(window, &files), [4, 5, 6, 10]);
    window.simulate_keystrokes("end");
    assert_eq!(chosen(window, &files), [39]);
    redraw(window);
    // Far down, it scrolled to show it.
    let offset = files.read_with(window, |files, _| {
        files.scroll.0.borrow().base_handle.offset().y
    });
    assert!(offset < px(-500.), "{offset:?}");
    window.simulate_keystrokes("enter");
    files.read_with(window, |files, _| assert_eq!(files.activated, [39]));
    window.simulate_keystrokes("ctrl-a");
    assert_eq!(chosen(window, &files).len(), 40);
    window.simulate_keystrokes("escape");
    assert!(chosen(window, &files).is_empty());
}

/// Files, and the focus ring over them.
struct Ringed(Entity<Files>);

impl Render for Ringed {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ring = self.0.read(cx).ring.clone();
        ring.begin();
        div().size_full().child(self.0.clone()).child(ring.overlay(true, true))
    }
}

/// From one item to the next the ring opens round the one and fades on the
/// other, as between any two controls.
#[skaera::test]
fn the_ring_moves_from_item_to_item(cx: &mut TestAppContext) {
    use crate::motion;
    set_style(cx, false, false);
    motion::freeze_clock(Some(motion::now()));
    for shown in [Shown::Grid, Shown::List] {
        let (page, window) =
            cx.add_window_view(|_, cx| Ringed(cx.new(|cx| Files::new(shown, 40, cx))));
        let files = page.read_with(window, |page, _| page.0.clone());
        let (focus, ring) = files.read_with(window, |f, _| (f.focus.clone(), f.ring.clone()));
        window.update(|window, _| window.focus(&focus));
        window.run_until_parked();
        window.simulate_keystrokes("down");
        window.run_until_parked();
        for _ in 0..30 {
            motion::advance(std::time::Duration::from_millis(16));
            window.update(|window, cx| window.run_next_frame(cx));
        }
        let (now, there) = ring.trajectory().expect("a ring");
        assert_eq!((now, ring.leaving()), (there, None), "at rest");
        window.simulate_keystrokes("down");
        window.run_until_parked();
        let (now, there) = ring.trajectory().expect("a ring");
        assert!(now.size.height < there.size.height, "its gap opens");
        let left = ring.leaving().expect("the one before fades");
        assert!(left.center().y < now.center().y);
    }
    motion::freeze_clock(None);
}

/// How tall the bar at the foot of [`Footed`] is.
const FOOT: f32 = 60.;

/// Files between a header and a bar at the foot, as on a phone, and the ring
/// over it all.
struct Footed(Entity<Files>);

impl Render for Footed {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ring = self.0.read(cx).ring.clone();
        ring.begin();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().h(px(40.)).flex_none())
            .child(div().flex_1().min_h_0().child(self.0.clone()))
            .child(div().h(px(FOOT)).flex_none())
            .child(ring.overlay(true, true))
    }
}

/// Down and Up through a grid that scrolls to follow, pressed again before it
/// has got there: each frame the ring is round its item, and it's never over
/// the bar at the foot or the header.
#[skaera::test]
fn the_ring_keeps_to_its_item_as_the_page_follows_the_keyboard(cx: &mut TestAppContext) {
    // Nothing slides by itself while a screen reader listens.
    cx.disable_accessibility();
    for shown in [Shown::Grid, Shown::List] {
        set_style(cx, false, true);
        let (page, window) =
            cx.add_window_view(|_, cx| Footed(cx.new(|cx| Files::new(shown, 200, cx))));
        window.simulate_resize(size(px(460.), px(400.)));
        window.run_until_parked();
        redraw(window);
        let files = page.read_with(window, |page, _| page.0.clone());
        let (focus, ring, scroll) = files.read_with(window, |files, _| {
            let scroll = files.scroll.0.borrow().base_handle.clone();
            (files.focus.clone(), files.ring.clone(), scroll)
        });
        window.update(|window, _| {
            window.focus(&focus);
            window.set_focus_visible(true);
        });
        window.simulate_keystrokes("down");
        window.run_until_parked();
        let (mut scrolled, mut before) = (0, scroll.offset_now().y);
        let mut wrong = Vec::new();
        let keys = std::iter::repeat_n("down", 12).chain(std::iter::repeat_n("up", 12));
        for key in keys {
            window.simulate_keystrokes(key);
            window.run_until_parked();
            for _ in 0..7 {
                std::thread::sleep(std::time::Duration::from_millis(8));
                window.update(|window, cx| window.run_next_frame(cx));
                window.run_until_parked();
                let view = window.debug_bounds("files").expect("the view");
                let at = files.read_with(window, |files, _| {
                    files.selection.cursor_index(&files.keys).expect("an item")
                });
                let offset = scroll.offset_now().y;
                scrolled += usize::from(offset != before);
                before = offset;
                let (pitch, tall) = match shown {
                    Shown::Grid => (CELL + GAP, CELL),
                    _ => (ROW, ROW),
                };
                let row = if shown == Shown::Grid { at / 4 } else { at };
                let middle = view.top() + offset + px(row as f32 * pitch + tall / 2.);
                let area = scroll.bounds();
                assert_eq!(area.bottom(), px(400. - FOOT));
                // Out of sight, it has none to be round.
                let Some((item, clip)) = ring.drawn() else {
                    continue;
                };
                let off = item.center().y - middle;
                // Past the top edge only as far as nothing is out of sight there.
                let room = (px(skaera::RING_ROOM) + offset).max(px(0.));
                let over_header = offset < px(0.) && clip.top() < area.top() - room - px(0.1);
                if off.abs() >= px(1.) || clip.bottom() > area.bottom() + px(0.1) || over_header {
                    wrong.push(format!("{key} to {at}, at {offset:?}: {off:?} off, in {clip:?}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{} frames:\n{}", wrong.len(), wrong.join("\n"));
        assert!(scrolled > 20, "it scrolled by itself: {scrolled}");
    }
}

/// Places down the left, one to each 60 points, and files beside them.
struct Beside {
    files: Entity<Files>,
    places: Vec<FocusHandle>,
    /// Where the focus ring was, each frame it was drawn.
    rings: Rc<RefCell<Vec<skaera::Bounds<skaera::Pixels>>>>,
}

impl Render for Beside {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ring = self.files.read(cx).ring.clone();
        ring.begin();
        let (rings, seen) = (self.rings.clone(), ring.clone());
        let places = self.places.iter().map(|place| {
            div().track_focus(place).h(px(60.)).w_full().flex_none()
        });
        div()
            .size_full()
            .flex()
            .child(div().w(px(100.)).h_full().flex().flex_col().children(places))
            .child(div().flex_1().h_full().child(self.files.clone()))
            .child(ring.overlay(true, false))
            .child(skaera::deferred(skaera::canvas(|_, _, _| {}, move |_, _, _, _| {
                rings.borrow_mut().extend(seen.trajectory().map(|(now, _)| now));
            })).with_priority(2))
    }
}

#[skaera::test]
fn arrows_come_and_go_level_with_the_item(cx: &mut TestAppContext) {
    set_style(cx, false, false);
    let (page, window) = cx.add_window_view(|_, cx| Beside {
        files: cx.new(|cx| {
            let mut files = Files::new(Shown::Grid, 400, cx);
            files.focus = files.focus.clone().tab_stop(true).tab_index(0);
            files
        }),
        places: (0..8).map(|_| cx.focus_handle().tab_stop(true).tab_index(0)).collect(),
        rings: Rc::default(),
    });
    window.simulate_resize(size(px(700.), px(500.)));
    window.run_until_parked();
    let files = page.read_with(window, |page, _| page.files.clone());
    let place = |window: &mut VisualTestContext| {
        window.run_until_parked();
        window.update(|window, cx| {
            page.read(cx).places.iter().position(|at| at.is_focused(window))
        })
    };
    let cursor = |window: &mut VisualTestContext| {
        redraw(window);
        files.read_with(window, |files, _| files.selection.cursor_index(&files.keys))
    };
    files.update_in(window, |files, window, _| files.focus.focus(window));
    window.simulate_keystrokes("home");
    // Rows are 110 points apart, places 60: each row has its own.
    for (row, beside) in [(0, 0), (1, 2), (2, 4), (3, 6)] {
        assert_eq!(cursor(window), Some(row * 4));
        window.update(|window, _| window.focus_toward(skaera::FocusDirection::Left));
        assert_eq!(place(window), Some(beside), "row {row}");
        window.update(|window, _| window.focus_toward(skaera::FocusDirection::Right));
        assert_eq!(cursor(window), Some(row * 4), "and back");
        window.simulate_keystrokes("down");
    }
    // From another place, it's the item level with that one; what's
    // selected stays, and so does the scroll.
    let selected = chosen(window, &files);
    page.update_in(window, |page, window, _| page.places[2].focus(window));
    window.run_until_parked();
    window.update(|window, _| window.focus_toward(skaera::FocusDirection::Right));
    assert_eq!(cursor(window), Some(4));
    assert_eq!(chosen(window, &files), selected);
    // Its ring is on that item from its first frame, never on the one the
    // keyboard was on here last.
    let rings = page.read_with(window, |page, _| page.rings.clone());
    page.update_in(window, |page, window, _| page.places[0].focus(window));
    window.run_until_parked();
    rings.borrow_mut().clear();
    window.update(|window, _| window.focus_toward(skaera::FocusDirection::Right));
    let to = cursor(window).unwrap();
    assert_ne!(to, 4);
    let rings = rings.borrow();
    let middle = item_at(window, &files, to);
    assert!(rings.len() > 1 && rings.iter().all(|ring| ring.contains(&middle)), "{rings:?}");
}

#[skaera::test]
fn typing_a_name_goes_to_it(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::List, 40, false);
    files.update_in(window, |files, window, _| files.focus.focus(window));
    window.simulate_keystrokes("c");
    assert_eq!(chosen(window, &files), [2]);
    // Again: the next that starts so.
    window.simulate_keystrokes("c");
    assert_eq!(chosen(window, &files), [7]);
}

// What screen readers hear.

#[skaera::test]
fn a_list_says_its_items_their_places_and_whats_selected(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::List, 300, false);
    click_item(window, &files, 1, Modifiers::default());
    files.update_in(window, |files, window, _| files.focus.focus(window));
    window.simulate_keystrokes("shift-down");
    redraw(window);
    let nodes = window.a11y_tree_with_ids();
    let list = nodes
        .iter()
        .find(|(_, node)| node.role() == Role::List)
        .map(|(_, node)| node.clone())
        .expect("a list");
    assert_eq!(list.label(), Some("Files"));
    assert!(list.is_multiselectable());
    let items: Vec<_> = nodes
        .iter()
        .filter(|(_, node)| node.role() == Role::ListItem)
        .collect();
    assert!(items.len() < 20, "only what's drawn: {}", items.len());
    let label = |index: usize| name(index).to_string();
    let (second, node) = items
        .iter()
        .find(|(_, node)| node.label() == Some(label(2).as_str()))
        .unwrap();
    assert_eq!(node.is_selected(), Some(true));
    assert_eq!(node.position_in_set(), Some(3));
    assert_eq!(node.size_of_set(), Some(300));
    let unselected = items
        .iter()
        .find(|(_, node)| node.label() == Some(label(5).as_str()))
        .unwrap();
    assert_eq!(unselected.1.is_selected(), Some(false));
    // The keyboard's place is the list's current item.
    assert_eq!(list.active_descendant(), Some(*second));
    assert_eq!(
        window.a11y_focused().map(|node| node.role()),
        Some(Role::List)
    );
}

#[skaera::test]
fn a_grid_says_its_rows_and_cells(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::Grid, 10, false);
    click_item(window, &files, 5, Modifiers::default());
    let nodes = window.a11y_tree();
    let grid = all(&nodes, Role::Grid);
    assert_eq!(grid.len(), 1);
    assert_eq!(grid[0].row_count(), Some(3));
    assert_eq!(grid[0].column_count(), Some(4));
    assert_eq!(all(&nodes, Role::Row).len(), 3);
    let cell = find(&nodes, Role::GridCell, &name(5));
    assert_eq!(cell.row_index(), Some(1));
    assert_eq!(cell.column_index(), Some(1));
    assert_eq!(cell.is_selected(), Some(true));
    // Its current cell is the one the keyboard is on, in its row.
    let nodes = window.a11y_tree_with_ids();
    let (_, grid) = nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Grid)
        .unwrap();
    let (fifth, _) = nodes
        .iter()
        .find(|(_, node)| node.role() == Role::GridCell && node.label() == Some(&*name(5)))
        .unwrap();
    assert_eq!(grid.active_descendant(), Some(*fifth));
}

#[skaera::test]
fn a_table_says_its_header_rows_and_cells(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::Table, 20, false);
    let nodes = window.a11y_tree();
    let table = all(&nodes, Role::Table);
    assert_eq!(table[0].row_count(), Some(21));
    assert_eq!(table[0].column_count(), Some(2));
    let name_column = find(&nodes, Role::ColumnHeader, "Name");
    assert_eq!(
        name_column.sort_direction(),
        Some(skaera::accesskit::SortDirection::Ascending)
    );
    assert!(
        find(&nodes, Role::ColumnHeader, "Size")
            .sort_direction()
            .is_none()
    );
    find(&nodes, Role::Row, &name(3));
    assert!(all(&nodes, Role::Cell).len() >= 2 * 8);
    // A press on the sorted column reverses it; on another, sorts by it.
    let name_at = window.debug_bounds("name").unwrap().center();
    window.simulate_click(name_at, Modifiers::default());
    window.run_until_parked();
    files.read_with(window, |files, _| {
        assert_eq!(files.sorted, Some((0, SortOrder::Descending)))
    });
    let size_at = window.debug_bounds("size").unwrap().center();
    window.simulate_click(size_at, Modifiers::default());
    window.run_until_parked();
    files.read_with(window, |files, _| {
        assert_eq!(files.sorted, Some((1, SortOrder::Ascending)))
    });
    // A row is selected by a press below the header.
    click_item(window, &files, 2, Modifiers::default());
    assert_eq!(chosen(window, &files), [2]);
}

// Scrolling.

/// A bar made for an area already scrolled (a folder put back where it
/// was) stays hidden: where the area starts isn't scrolling.
#[skaera::test]
fn a_new_scrollbar_over_a_scrolled_area_stays_hidden(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::List, 500, false);
    let strip = window.debug_bounds("area-scrollbar").expect("a scrollbar");
    window.simulate_event(skaera::ScrollWheelEvent {
        position: strip.center() - point(px(100.), px(0.)),
        delta: skaera::ScrollDelta::Pixels(point(px(0.), px(-400.))),
        ..Default::default()
    });
    redraw(window);
    let fresh = files.update(window, |files, _| {
        files.bar = scrollbar::ScrollBar::default();
        files.bar.clone()
    });
    redraw(window);
    assert_eq!(fresh.opacity(), 0., "put back where it was: hidden");
}

#[skaera::test]
fn the_scrollbar_shows_while_scrolling_and_its_track_takes_the_area_there(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::List, 500, false);
    let bar = files.read_with(window, |files, _| files.bar.clone());
    let strip = window.debug_bounds("area-scrollbar").expect("a scrollbar");
    assert_eq!(strip.size.width, px(scrollbar::HIT_WIDTH));
    assert_eq!(bar.opacity(), 0., "still: hidden");
    window.simulate_event(skaera::ScrollWheelEvent {
        position: strip.center() - point(px(100.), px(0.)),
        delta: skaera::ScrollDelta::Pixels(point(px(0.), px(-120.))),
        ..Default::default()
    });
    redraw(window);
    assert!(bar.opacity() > 0., "scrolling shows it");
    // A press low on the track takes the area most of the way down.
    let low = point(strip.center().x, strip.bottom() - px(4.));
    window.simulate_mouse_move(low, None, Modifiers::default());
    window.simulate_mouse_down(low, MouseButton::Left, Modifiers::default());
    redraw(window);
    assert!(bar.is_wide(), "under the pointer and dragged, it widens");
    // Escape lets go of the thumb, before the list hears it.
    let before = chosen(window, &files);
    window.simulate_keystrokes("escape");
    assert!(!bar.is_dragging(), "Escape lets go of the thumb");
    assert_eq!(chosen(window, &files), before);
    window.simulate_mouse_up(low, MouseButton::Left, Modifiers::default());
    redraw(window);
    let offset = files.read_with(window, |files, _| {
        files.scroll.0.borrow().base_handle.offset().y
    });
    assert!(offset < px(-15_000.), "{offset:?}");
}

/// A finger held on the thumb drags it, and beneath it nothing's touched. One
/// that taps or scrolls there is the list's.
#[skaera::test]
fn a_finger_held_on_the_scrollbar_drags_it(cx: &mut TestAppContext) {
    use skaera::{MouseExitEvent, ScrollDelta, ScrollWheelEvent};
    use skaera::{TouchHold, TouchHoldEvent, TouchPhase};
    let (files, window) = open(cx, Shown::List, 500, false);
    let bar = files.read_with(window, |files, _| files.bar.clone());
    let strip = window.debug_bounds("area-scrollbar").expect("a scrollbar");
    // Beside the thumb, over the rows: a finger isn't exact.
    let at = point(strip.right() - px(38.), strip.top() + px(20.));
    let none = Modifiers::default();
    let scroll = |window: &mut VisualTestContext, touch_phase, dy: f32| {
        window.simulate_event(ScrollWheelEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
            modifiers: none,
            touch_phase,
        });
        redraw(window);
    };
    let hold = |window: &mut VisualTestContext, phase| {
        window.simulate_event(TouchHoldEvent { position: at, phase });
        let taken = window.update(|window, _| window.default_prevented());
        redraw(window);
        taken
    };
    let offset = |window: &mut VisualTestContext| {
        files.read_with(window, |files, _| {
            files.scroll.0.borrow().base_handle.offset().y
        })
    };
    // Hidden, there's nothing to take hold of.
    scroll(window, TouchPhase::Started, 0.);
    assert!(!hold(window, TouchHold::Held));
    window.simulate_event(MouseExitEvent::default());
    scroll(window, TouchPhase::Moved, -40.);
    assert!(bar.opacity() > 0., "scrolling shows it");

    // A tap is the row's.
    std::thread::sleep(std::time::Duration::from_millis(80));
    scroll(window, TouchPhase::Started, 0.);
    window.simulate_click(at, none);
    window.simulate_event(MouseExitEvent::default());
    let tapped = chosen(window, &files);
    assert_eq!(tapped.len(), 1, "the row beneath took it");
    // So is a finger that scrolls before it has hold.
    scroll(window, TouchPhase::Started, 0.);
    scroll(window, TouchPhase::Moved, -10.);
    assert!(!hold(window, TouchHold::Held));
    window.simulate_event(MouseExitEvent::default());

    // Held, it widens. Held on, no menu opens, and it can still be dragged.
    let before = offset(window);
    scroll(window, TouchPhase::Started, 0.);
    assert!(hold(window, TouchHold::Rested), "a stationary finger grabs at rest");
    assert!(bar.is_wide(), "no long-press delay beside the thumb");
    assert!(!hold(window, TouchHold::Held), "already held at rest");
    assert!(bar.is_wide());
    window.simulate_mouse_down(at, MouseButton::Right, none);
    window.simulate_mouse_up(at, MouseButton::Right, none);
    assert!(hold(window, TouchHold::Pulled));
    window.simulate_mouse_down(at, MouseButton::Left, none);
    let drag = |window: &mut VisualTestContext, dy: f32| {
        let to = at + point(px(-60.), px(dy));
        window.simulate_mouse_move(to, MouseButton::Left, none);
        assert!(window.update(|window, _| window.default_prevented()));
        redraw(window);
    };
    drag(window, 10.);
    assert_eq!(offset(window), before, "it sets off without a jump");
    drag(window, 60.);
    let far = offset(window);
    assert!(far < before - px(1000.), "{far:?}");
    drag(window, 10.);
    assert_eq!(offset(window), before);
    drag(window, 5000.);
    window.simulate_mouse_up(at, MouseButton::Left, none);
    window.simulate_event(MouseExitEvent::default());
    redraw(window);
    assert!(!bar.is_wide() && !bar.is_dragging());
    assert_eq!(chosen(window, &files), tapped, "nothing beneath was touched");
    files.read_with(window, |files, _| assert!(files.activated.is_empty()));
}

/// Right on the thumb a finger has it as it lands, without waiting. A tap there is still
/// the row's.
#[skaera::test]
fn a_finger_right_on_the_scrollbar_drags_it_at_once(cx: &mut TestAppContext) {
    use skaera::{MouseExitEvent, ScrollDelta, ScrollWheelEvent};
    use skaera::{TouchHold, TouchHoldEvent, TouchPhase};
    let (files, window) = open(cx, Shown::List, 500, false);
    let strip = window.debug_bounds("area-scrollbar").expect("a scrollbar");
    let at = point(strip.right() - px(28.), strip.top() + px(20.));
    let none = Modifiers::default();
    let touch = |window: &mut VisualTestContext, touch_phase, dy: f32| {
        window.simulate_event(ScrollWheelEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
            modifiers: none,
            touch_phase,
        });
        redraw(window);
    };
    let hold = |window: &mut VisualTestContext, phase| {
        window.simulate_event(TouchHoldEvent { position: at, phase });
        let taken = window.update(|window, _| window.default_prevented());
        redraw(window);
        taken
    };
    let offset = |window: &mut VisualTestContext| {
        files.read_with(window, |files, _| {
            files.scroll.0.borrow().base_handle.offset().y
        })
    };
    // Hidden, there's nothing to take hold of.
    touch(window, TouchPhase::Started, 0.);
    assert!(!hold(window, TouchHold::Touched));
    touch(window, TouchPhase::Moved, -40.);
    window.simulate_event(MouseExitEvent::default());
    std::thread::sleep(std::time::Duration::from_millis(80));

    touch(window, TouchPhase::Started, 0.);
    assert!(hold(window, TouchHold::Touched), "it has it as it lands");
    let bar = files.read_with(window, |files, _| files.bar.clone());
    assert!(bar.is_wide(), "wide on the first frame, before the rest timer");
    assert!(window.haptics().is_empty(), "no buzz just for touching");
    window.simulate_click(at, none);
    window.simulate_event(MouseExitEvent::default());
    assert_eq!(chosen(window, &files).len(), 1, "a tap is the row's");

    window.haptics();
    touch(window, TouchPhase::Started, 0.);
    assert!(hold(window, TouchHold::Touched));
    hold(window, TouchHold::Rested);
    assert_eq!(window.haptics(), [skaera::Haptic::Lift]);
    // Space events beyond the haptic coalescing interval.
    std::thread::sleep(std::time::Duration::from_millis(45));
    hold(window, TouchHold::Held);
    hold(window, TouchHold::Opened);
    assert!(window.haptics().is_empty());
    window.simulate_event(MouseExitEvent::default());

    let before = offset(window);
    touch(window, TouchPhase::Started, 0.);
    assert!(hold(window, TouchHold::Touched));
    assert!(hold(window, TouchHold::Pulled));
    window.simulate_mouse_down(at, MouseButton::Left, none);
    window.simulate_mouse_move(at + point(px(0.), px(60.)), MouseButton::Left, none);
    redraw(window);
    assert_eq!(window.haptics(), [skaera::Haptic::Lift]);
    assert!(offset(window) < before - px(1000.));
    let moved = offset(window);
    // Ordinary travel outside the track still counts.
    window.simulate_mouse_move(point(px(-40.), at.y + px(80.)), MouseButton::Left, none);
    redraw(window);
    let held = offset(window);
    assert!(held < moved);
    window.update(|window, cx| {
        use skaera::platform::touch::{Gesture, give};
        let target = std::cell::RefCell::new((window, cx));
        give(Gesture::Abandon, none, |event| {
            let (window, cx) = &mut *target.borrow_mut();
            window.dispatch_event(event, cx)
        });
    });
    redraw(window);
    assert_eq!(offset(window), held);
    assert!(!bar.is_dragging());
}

/// Put down on the thumb of a list that's flinging, a finger stops it, and can
/// still take hold.
#[skaera::test]
fn a_finger_takes_hold_of_a_moving_scrollbar(cx: &mut TestAppContext) {
    use skaera::{MouseExitEvent, ScrollDelta, ScrollWheelEvent};
    use skaera::{TouchHold, TouchHoldEvent, TouchPhase};
    let (files, window) = open(cx, Shown::List, 500, true);
    let strip = window.debug_bounds("area-scrollbar").expect("a scrollbar");
    let at = point(strip.right() - px(24.), strip.top() + px(20.));
    let touch = |window: &mut VisualTestContext, touch_phase, dy: f32| {
        window.simulate_event(ScrollWheelEvent {
            position: at,
            delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
            modifiers: Modifiers::default(),
            touch_phase,
        });
    };
    let offset = |window: &mut VisualTestContext| {
        files.read_with(window, |files, _| {
            files.scroll.0.borrow().base_handle.offset().y
        })
    };
    let wait = |window: &mut VisualTestContext| {
        std::thread::sleep(std::time::Duration::from_millis(20));
        redraw(window);
    };
    let fling = |window: &mut VisualTestContext| {
        for _ in 0..5 {
            touch(window, TouchPhase::Moved, -20.);
        }
        touch(window, TouchPhase::Ended, 0.);
        let lifted = offset(window);
        wait(window);
        wait(window);
        assert!(offset(window) < lifted, "it flings");
    };
    fling(window);
    touch(window, TouchPhase::Started, 0.);
    assert!(
        !window.update(|window, _| window.default_prevented()),
        "the finger isn't spent on stopping it"
    );
    window.simulate_event(TouchHoldEvent { position: at, phase: TouchHold::Touched });
    assert!(window.update(|window, _| window.default_prevented()), "grab during a fling");
    redraw(window);
    let stopped = offset(window);
    wait(window);
    assert_eq!(offset(window), stopped);
    window.simulate_event(TouchHoldEvent {
        position: at,
        phase: TouchHold::Held,
    });
    assert!(window.update(|window, _| window.default_prevented()));
    window.simulate_event(MouseExitEvent::default());

    // Lifted at once, it only stopped it: no row takes a tap.
    fling(window);
    touch(window, TouchPhase::Started, 0.);
    window.simulate_click(at, Modifiers::default());
    window.simulate_event(MouseExitEvent::default());
    assert!(chosen(window, &files).is_empty());
}

/// A bar shown by scrolling waits to fade without drawing: no frames while
/// it waits, one wake when the wait is over.
#[skaera::test]
fn a_still_scrollbar_waits_to_fade_without_asking_for_frames(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::List, 500, false);
    crate::motion::freeze_clock(Some(std::time::Instant::now()));
    let bar = files.read_with(window, |files, _| files.bar.clone());
    let strip = window.debug_bounds("area-scrollbar").expect("a scrollbar");
    window.simulate_event(skaera::ScrollWheelEvent {
        position: strip.center() - point(px(100.), px(0.)),
        delta: skaera::ScrollDelta::Pixels(point(px(0.), px(-120.))),
        ..Default::default()
    });
    redraw(window);
    assert!(bar.opacity() > 0., "scrolling shows it");
    let before = crate::motion::frames_requested();
    redraw(window);
    redraw(window);
    assert_eq!(crate::motion::frames_requested(), before, "waiting, still");
    // The wait over, the wake draws it gone.
    crate::motion::advance(scrollbar::ACTIVE);
    window.executor().advance_clock(scrollbar::ACTIVE);
    window.run_until_parked();
    assert_eq!(bar.opacity(), 0., "faded once the wait was over");
    assert_eq!(crate::motion::frames_requested(), before);
    crate::motion::freeze_clock(None);
}

#[skaera::test]
fn a_glide_eases_with_animations_and_jumps_without(cx: &mut TestAppContext) {
    for animations in [false, true] {
        let (files, window) = open(cx, Shown::List, 500, animations);
        let handle = files.read_with(window, |files, _| {
            files.scroll.0.borrow().base_handle.clone()
        });
        handle.glide_by(point(px(0.), px(-400.)));
        window.update(|window, _| window.refresh());
        window.run_until_parked();
        let first = handle.offset().y;
        if animations {
            assert!(first > px(-400.) && first < px(0.), "{first:?}");
        } else {
            assert_eq!(first, px(-400.));
        }
    }
}

/// A page of text, with nothing to move to, scrolled by the keyboard.
struct Reading {
    scroll: ScrollHandle,
    bar: ScrollBar,
    focus: FocusHandle,
}

impl Render for Reading {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        div().size_full().child(
            ScrolledWindow::new("page", &self.scroll, &self.bar)
                .keyboard(&self.focus)
                .child(div().h(px(3000.)).child("A long read"))
                .build(&style),
        )
    }
}

#[skaera::test]
fn the_keyboard_scrolls_an_area_with_nothing_to_move_to(cx: &mut TestAppContext) {
    set_style(cx, false, false);
    let (page, window) = cx.add_window_view(|_, cx| Reading {
        scroll: ScrollHandle::new(),
        bar: ScrollBar::default(),
        focus: cx.focus_handle(),
    });
    window.simulate_resize(size(px(400.), px(500.)));
    window.run_until_parked();
    page.update_in(window, |page, window, _| page.focus.focus(window));
    let offset = |window: &mut VisualTestContext| {
        page.read_with(window, |page, _| f32::from(page.scroll.offset().y))
    };
    window.simulate_keystrokes("down");
    redraw(window);
    assert_eq!(offset(window), -scrolled_window::ARROW_STEP);
    window.simulate_keystrokes("pagedown");
    redraw(window);
    assert_eq!(offset(window), -scrolled_window::ARROW_STEP - 450.);
    window.simulate_keystrokes("end");
    redraw(window);
    assert_eq!(offset(window), -2500.);
    window.simulate_keystrokes("home");
    redraw(window);
    assert_eq!(offset(window), 0.);
    // At the top, Up goes on.
    assert_eq!(scrolled_window::key_offset("up", 0., 500., 2500.), None);
}

// Checks over pictures, and drags.

struct Picked(bool);

impl Render for Picked {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let toggle = cx.listener(|picked, on: &bool, _, cx| {
            picked.0 = *on;
            cx.notify();
        });
        div().size_full().child(
            CheckButton::new("pick", self.0)
                .over_picture(true)
                .size(22.)
                .label("Select harbour-dawn.jpg")
                .on_toggle(toggle)
                .build(&style, cx),
        )
    }
}

#[skaera::test]
fn a_check_over_a_picture_is_still_a_check_box(cx: &mut TestAppContext) {
    set_style(cx, true, false);
    let (picked, window) = cx.add_window_view(|_, _| Picked(false));
    window.run_until_parked();
    let at = window.debug_bounds("pick").unwrap();
    assert_eq!(at.size.height, px(22.));
    window.simulate_click(at.origin + point(px(11.), px(11.)), Modifiers::default());
    window.run_until_parked();
    picked.read_with(window, |picked, _| assert!(picked.0));
    let nodes = window.a11y_tree();
    let check = find(&nodes, Role::CheckBox, "Select harbour-dawn.jpg");
    assert_eq!(check.toggled(), Some(skaera::Toggled::True));
}

struct Dragging;

impl Render for Dragging {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        div()
            .size_full()
            .p(px(40.))
            .child(
                DragIcon::new(div().size_full().bg(style.accent), (52., 64.))
                    .behind([div(), div(), div()])
                    .count(3)
                    .copying(true)
                    .label("Copy to Trips")
                    .build(&style),
            )
            .child(
                div()
                    .relative()
                    .w(px(300.))
                    .h(px(100.))
                    .child(DropZone::new("Drop to copy into Empty folder").build(&style)),
            )
    }
}

#[skaera::test]
fn a_drag_icon_shows_its_count_copy_mark_and_label(cx: &mut TestAppContext) {
    set_style(cx, false, false);
    let (_, window) = cx.add_window_view(|_, _| Dragging);
    window.run_until_parked();
    for part in [
        "drag-icon",
        "drag-count",
        "drag-copy",
        "drag-label",
        "drop-zone",
    ] {
        assert!(window.debug_bounds(part).is_some(), "no {part}");
    }
    let icon = window.debug_bounds("drag-icon").unwrap();
    assert_eq!(icon.size, size(px(52.), px(64.)));
}

#[skaera::test]
fn a_touchpad_swipe_flings_on_after_the_fingers_lift(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::List, 500, true);
    let view = window.debug_bounds("files").unwrap().center();
    let swipe = |phase: skaera::TouchPhase, dy: f32| skaera::ScrollWheelEvent {
        position: view,
        delta: skaera::ScrollDelta::Pixels(point(px(0.), px(dy))),
        modifiers: Modifiers::default(),
        touch_phase: phase,
    };
    for _ in 0..5 {
        window.simulate_event(swipe(skaera::TouchPhase::Moved, -20.));
    }
    window.run_until_parked();
    let offset = |window: &mut VisualTestContext| {
        files.read_with(window, |files, _| {
            files.scroll.0.borrow().base_handle.offset().y
        })
    };
    let lifted = offset(window);
    assert_eq!(lifted, px(-100.));
    window.simulate_event(swipe(skaera::TouchPhase::Ended, 0.));
    std::thread::sleep(std::time::Duration::from_millis(20));
    redraw(window);
    assert!(
        offset(window) < lifted,
        "it carried on: {:?}",
        offset(window)
    );

    // A finger put down on it stops it, and isn't a tap as well.
    window.simulate_event(swipe(skaera::TouchPhase::Started, 0.));
    assert!(window.update(|window, _| window.default_prevented()));
    let stopped = offset(window);
    std::thread::sleep(std::time::Duration::from_millis(20));
    redraw(window);
    assert_eq!(offset(window), stopped);
    // On what's still it stops nothing.
    window.simulate_event(swipe(skaera::TouchPhase::Started, 0.));
    assert!(!window.update(|window, _| window.default_prevented()));
}

#[skaera::test]
fn the_keyboards_place_is_dropped_while_scrolled_out_of_view(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::List, 500, false);
    click_item(window, &files, 1, Modifiers::default());
    files.update_in(window, |files, window, _| files.focus.focus(window));
    redraw(window);
    let list = |window: &mut VisualTestContext| {
        window
            .a11y_tree()
            .into_iter()
            .find(|node| node.role() == Role::List)
            .unwrap()
    };
    assert!(list(window).active_descendant().is_some());
    files.update(window, |files, _| {
        files
            .scroll
            .0
            .borrow()
            .base_handle
            .set_offset(point(px(0.), px(-10_000.)))
    });
    redraw(window);
    assert_eq!(list(window).active_descendant(), None);
}

/// A page holding a lazy list whose rows aren't the height guessed for
/// them (a friends list's headings among its rows), in chunks of `chunk`.
struct Uneven {
    lazy: LazyRows,
    scroll: ScrollHandle,
    chunk: usize,
    /// How many elements the list was last frame.
    elements: Rc<std::cell::Cell<usize>>,
}

impl Render for Uneven {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let rows = self.lazy.rows_chunked(
            "uneven",
            300,
            LazyLayout::rows(48.),
            self.chunk,
            &self.scroll,
            |index| {
                // Every fifth a tall heading; the rest shorter than guessed.
                let height = if index % 5 == 0 { 90. } else { 40. };
                div()
                    .h(px(height))
                    .debug_selector(move || format!("uneven-{index}"))
                    .into_any_element()
            },
        );
        self.elements.set(rows.len());
        // As a pane lays it out: the list in a column the page's height,
        // whose children flex would shrink to fit.
        div()
            .id("uneven-page")
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(rows)
    }
}

/// The first row at least partly on screen.
fn first_shown(window: &mut VisualTestContext) -> usize {
    (0..300)
        .find(|index| {
            let selector: &'static str = Box::leak(format!("uneven-{index}").into_boxed_str());
            window
                .debug_bounds(selector)
                .is_some_and(|bounds| bounds.bottom() > px(0.))
        })
        .unwrap()
}

/// Scrolled down steadily, a lazy list whose rows measure unlike their
/// guess only ever moves forward: the scroll's corrections for chunks
/// measured above the screen never send it back.
fn scrolls_steadily(cx: &mut TestAppContext, chunk: usize) -> Result<(), String> {
    set_style(cx, false, false);
    let (page, window) = cx.add_window_view(|_, _| Uneven {
        lazy: LazyRows::default(),
        scroll: ScrollHandle::new(),
        chunk,
        elements: Rc::default(),
    });
    window.simulate_resize(size(px(400.), px(600.)));
    window.run_until_parked();
    redraw(window);
    let mut last = first_shown(window);
    for step in 0..200 {
        page.update(window, |page, _| {
            let mut at = page.scroll.offset();
            at.y -= px(30.);
            page.scroll.set_offset(at);
        });
        redraw(window);
        let now = first_shown(window);
        if now < last {
            return Err(format!("step {step}: back from row {last} to {now}"));
        }
        last = now;
    }
    Ok(())
}

#[skaera::test]
fn an_uneven_lazy_list_scrolls_steadily(cx: &mut TestAppContext) {
    scrolls_steadily(cx, 8).unwrap();
}

#[skaera::test]
fn an_uneven_lazy_list_in_small_chunks_scrolls_steadily(cx: &mut TestAppContext) {
    scrolls_steadily(cx, 2).unwrap();
}

/// The chunks not built either side of those that are stand in as one
/// space each: a long list in small chunks is a handful of elements, not
/// one a chunk.
#[skaera::test]
fn chunks_not_built_stand_in_as_one_space(cx: &mut TestAppContext) {
    set_style(cx, false, false);
    let elements = Rc::new(std::cell::Cell::new(0));
    let (page, window) = cx.add_window_view({
        let elements = elements.clone();
        |_, _| Uneven {
            lazy: LazyRows::default(),
            scroll: ScrollHandle::new(),
            chunk: 2,
            elements,
        }
    });
    window.simulate_resize(size(px(400.), px(600.)));
    window.run_until_parked();
    redraw(window);
    // Rows in two-row chunks near the screen, and one space below them.
    assert!(elements.get() < 20, "{}", elements.get());
    page.update(window, |page, _| page.scroll.set_offset(point(px(0.), px(-6000.))));
    redraw(window);
    redraw(window);
    // Spaces above and below.
    assert!(elements.get() < 20, "{}", elements.get());
    let shown = first_shown(window);
    assert!((60..200).contains(&shown), "{shown}");
}

#[skaera::test]
fn the_current_item_is_ringed_whatever_is_selected(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::Grid, 8, false);
    let ring = window
        .debug_bounds("current-ring")
        .expect("the current item's ring");
    let middle = item_at(window, &files, 2);
    assert!(ring.contains(&middle), "{ring:?} round {middle:?}");
    // Just outside the item: a cell and a little more.
    let out = view::CURRENT_OFFSET + view::CURRENT_WIDTH;
    assert!(
        (ring.size.width.to_f64() as f32 - (CELL + 2. * out)).abs() < 0.5,
        "{ring:?}"
    );
    // Selecting another leaves it where it was.
    click_item(window, &files, 5, Modifiers::default());
    assert_eq!(chosen(window, &files), vec![5]);
    assert_eq!(window.debug_bounds("current-ring"), Some(ring));
}

/// A long page, rows in a list of their own beside it.
struct Bouncy {
    page: ScrollHandle,
    rows: UniformListScrollHandle,
}

impl Render for Bouncy {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let rows = skaera::uniform_list("rows", 40, |range, _, _| {
            range
                .map(|row| {
                    div()
                        .h(px(30.))
                        .debug_selector(move || format!("row-{row}"))
                })
                .collect()
        });
        let page = div()
            .id("page")
            .debug_selector(|| "page".into())
            .w(px(200.))
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&self.page)
            .child(div().h(px(1000.)).debug_selector(|| "inside".into()));
        div()
            .size_full()
            .flex()
            .child(page)
            .child(rows.w(px(200.)).h_full().track_scroll(self.rows.clone()))
    }
}

/// Pulled past an end, a page follows the fingers part of the way and springs
/// back as they lift, its offset never out of range.
#[skaera::test]
fn what_scrolls_bounces_at_its_ends(cx: &mut TestAppContext) {
    use skaera::{ScrollDelta, ScrollWheelEvent, TouchPhase};
    skaera::clock::freeze_clock(Some(std::time::Instant::now()));
    let (view, window) = cx.add_window_view(|_, _| Bouncy {
        page: ScrollHandle::new(),
        rows: UniformListScrollHandle::default(),
    });
    window.simulate_resize(size(px(400.), px(300.)));
    window.run_until_parked();
    let scroll = |window: &mut VisualTestContext, x: f32, by: f32, touch_phase| {
        window.simulate_event(ScrollWheelEvent {
            position: point(px(x), px(150.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(by))),
            touch_phase,
            ..Default::default()
        });
        window.run_until_parked();
    };
    let rest = |window: &mut VisualTestContext| {
        for _ in 0..80 {
            skaera::clock::advance(std::time::Duration::from_millis(16));
            window.update(|window, _| window.refresh());
            window.run_until_parked();
        }
    };
    for (x, first, last, end) in [
        (100., "inside", "inside", px(-700.)),
        (300., "row-0", "row-39", px(-900.)),
    ] {
        let offset = |window: &mut VisualTestContext| {
            window.update(|_, cx| {
                let view = view.read(cx);
                match x < 200. {
                    true => view.page.offset().y,
                    false => view.rows.0.borrow().base_handle.offset().y,
                }
            })
        };
        let stretch = |window: &mut VisualTestContext| {
            window.update(|_, cx| {
                let view = view.read(cx);
                match x < 200. {
                    true => view.page.stretch().y,
                    false => view.rows.0.borrow().base_handle.stretch().y,
                }
            })
        };
        assert_eq!(stretch(window), px(0.));
        // Down from the top, further than it follows.
        scroll(window, x, 60., TouchPhase::Moved);
        let top = window.debug_bounds(first).unwrap().top();
        assert!(top > px(15.) && top < px(40.), "{first} at {top:?}");
        assert_eq!(offset(window), px(0.));
        assert_eq!(stretch(window), top);
        // The fingers lifted elsewhere, still.
        skaera::clock::advance(std::time::Duration::from_millis(200));
        scroll(window, 400. - x, 0., TouchPhase::Ended);
        rest(window);
        assert_eq!(window.debug_bounds(first).unwrap().top(), px(0.));
        assert_eq!(stretch(window), px(0.));
        // Past the end, as far as it goes and more.
        scroll(window, x, -2000., TouchPhase::Moved);
        assert_eq!(offset(window), end);
        let foot = window.debug_bounds(last).unwrap().bottom();
        assert!(foot < px(260.) && foot > px(0.), "{last} ends at {foot:?}");
        assert!((stretch(window) - (foot - px(300.))).abs() < px(0.1), "{:?}", stretch(window));
        skaera::clock::advance(std::time::Duration::from_millis(200));
        scroll(window, x, 0., TouchPhase::Ended);
        rest(window);
        assert_eq!(window.debug_bounds(last).unwrap().bottom(), px(300.));
        assert_eq!(offset(window), end);
        assert_eq!(stretch(window), px(0.));
        // A wheel's notches stop there.
        window.simulate_event(ScrollWheelEvent {
            position: point(px(x), px(150.)),
            delta: ScrollDelta::Lines(point(0., -3.)),
            ..Default::default()
        });
        rest(window);
        assert_eq!(window.debug_bounds(last).unwrap().bottom(), px(300.));
    }
    // One that fits stays still.
    window.simulate_resize(size(px(400.), px(1100.)));
    window.run_until_parked();
    for by in [60., 60., -60., -60.] {
        scroll(window, 100., by, TouchPhase::Moved);
        assert_eq!(window.debug_bounds("inside").unwrap().top(), px(0.), "{by}");
    }
    scroll(window, 100., 0., TouchPhase::Ended);
    rest(window);
    assert_eq!(window.debug_bounds("inside").unwrap().top(), px(0.));
    window.simulate_resize(size(px(400.), px(300.)));
    window.run_until_parked();
    scroll(window, 100., -2000., TouchPhase::Moved);
    scroll(window, 100., 0., TouchPhase::Ended);
    rest(window);
    // With motion off nothing moves past its end.
    window.update(|_, cx| cx.set_animations_enabled(false));
    scroll(window, 100., -60., TouchPhase::Moved);
    assert_eq!(window.debug_bounds("inside").unwrap().bottom(), px(300.));
}

/// A tap sinks a grid's picture as a click does, and one that rested there has sunk before it
/// lifts. A tap on a list's row shows nothing: what it opens is its answer.
#[skaera::test]
fn a_tap_sinks_a_grids_picture_and_no_row(cx: &mut TestAppContext) {
    use crate::motion::{self, advance, freeze_clock};
    use skaera::{MouseExitEvent, ScrollWheelEvent, TouchHold, TouchHoldEvent, TouchPhase};
    use std::time::{Duration, Instant};

    /// Red squares to choose in place, in a grid or a list.
    struct Skins(bool, UniformListScrollHandle);
    impl Render for Skins {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let red = skaera::hsla(0., 1., 0.5, 1.);
            let item = move |_, _: &mut Window, _: &mut skaera::App| {
                Item::new("skin", div().size(px(CELL)).bg(red))
            };
            let view = if self.0 {
                GridView::new("skins", &self.1, 1, GridLayout::fixed(1, CELL, CELL, GAP), item)
                    .mode(SelectionMode::None)
                    .single_click_activate(true)
                    .on_activate(|_, _, _| {})
                    .build(&style, window, cx)
            } else {
                ListView::new("skins", &self.1, 1, CELL, item)
                    .mode(SelectionMode::None)
                    .single_click_activate(true)
                    .on_activate(|_, _, _| {})
                    .build(&style, window, cx)
            };
            div().size_full().child(view)
        }
    }

    set_style(cx, false, true);
    let at = point(px(CELL / 2.), px(CELL / 2.));
    for grid in [true, false] {
        freeze_clock(Some(Instant::now()));
        let (_, window) = cx.add_window_view(|_, _| Skins(grid, Default::default()));
        // Frames `ms` later: how wide the square is drawn.
        let after = |window: &mut VisualTestContext, ms: u64| {
            for _ in 0..ms / 10 {
                advance(Duration::from_millis(10));
                redraw(window);
            }
            window.update(|window, _| {
                let mut fills = window.rendered_scene().fills();
                let red = fills.find(|(_, colour)| colour.s == 1. && colour.l == 0.5);
                red.expect("the square").0.size.width.0
            })
        };
        let lands = |window: &mut VisualTestContext| {
            window.simulate_event(ScrollWheelEvent {
                position: at,
                touch_phase: TouchPhase::Started,
                ..Default::default()
            });
        };
        let lifts = |window: &mut VisualTestContext| {
            window.simulate_click(at, Modifiers::default());
            window.simulate_event(MouseExitEvent {
                position: point(px(-10000.), px(-10000.)),
                pressed_button: None,
                modifiers: Modifiers::default(),
            });
        };
        redraw(window);
        let rests = after(window, 20);

        lands(window);
        lifts(window);
        let tapped = after(window, 50);
        assert_eq!(tapped < rests - 1., grid, "a tap: {tapped} of {rests}");
        assert_eq!(after(window, 600), rests, "and back");

        lands(window);
        window.simulate_event(TouchHoldEvent {
            position: at,
            phase: TouchHold::Rested,
        });
        assert_eq!(after(window, 50), rests, "no flash before a swipe");
        window.simulate_event(ScrollWheelEvent {
            position: at,
            delta: skaera::ScrollDelta::Pixels(point(px(0.), px(-15.))),
            touch_phase: TouchPhase::Moved,
            ..Default::default()
        });
        window.simulate_event(MouseExitEvent::default());
        assert_eq!(after(window, 100), rests, "no delayed press after scrolling");

        lands(window);
        window.simulate_event(TouchHoldEvent {
            position: at,
            phase: TouchHold::Rested,
        });
        let held = after(window, 140);
        assert_eq!(held < rests - 1., grid, "a finger resting: {held} of {rests}");
        lifts(window);
        assert_eq!(after(window, 600), rests, "and back");
        let before = motion::frames_requested();
        redraw(window);
        assert_eq!(motion::frames_requested(), before, "then still");
        freeze_clock(None);
    }
}

#[skaera::test]
fn dragging_within_a_row_and_back_never_activates_it(cx: &mut TestAppContext) {
    let (files, window) = open(cx, Shown::List, 50, false);
    let at = item_at(window, &files, 3);
    window.simulate_event(skaera::MouseDownEvent {
        button: MouseButton::Left,
        position: at,
        click_count: 2,
        ..Default::default()
    });
    for position in [at + skaera::point(px(22.), px(0.)), at] {
        window.simulate_mouse_move(position, Some(MouseButton::Left), Modifiers::default());
    }
    window.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    window.run_until_parked();
    files.read_with(window, |files, _| assert!(files.activated.is_empty()));
}

#[skaera::test]
fn dragging_the_thumb_by_touch_shares_scroll_momentum_and_edge_pull(cx: &mut TestAppContext) {
    use crate::motion::{advance, freeze_clock};
    use skaera::{ScrollWheelEvent, TouchHold, TouchHoldEvent, TouchPhase};
    use std::time::{Duration, Instant};

    freeze_clock(Some(Instant::now()));
    let (files, window) = open(cx, Shown::List, 500, true);
    let (bar, scroll) = files.read_with(window, |f, _| (f.bar.clone(), f.scroll.0.borrow().base_handle.clone()));
    let strip = window.debug_bounds("area-scrollbar").unwrap();
    let at = point(strip.right() - px(16.), strip.top() + px(18.));
    let frame = |window: &mut VisualTestContext| {
        advance(Duration::from_millis(10));
        redraw(window);
    };
    let grab = |window: &mut VisualTestContext| {
        bar.flash();
        redraw(window);
        frame(window);
        window.simulate_event(ScrollWheelEvent {
            position: at, touch_phase: TouchPhase::Started, ..Default::default()
        });
        assert!(bar.is_wide());
        for phase in [TouchHold::Touched, TouchHold::Rested, TouchHold::Pulled] {
            window.simulate_event(TouchHoldEvent { position: at, phase });
        }
        window.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    };
    let drag = |window: &mut VisualTestContext, y| {
        window.simulate_mouse_move(at + point(px(0.), px(y)), MouseButton::Left, Modifiers::default());
        frame(window);
    };
    // Cancelling a fast drag must not commit its velocity.
    grab(window);
    drag(window, 14.);
    drag(window, 20.);
    let cancelled = scroll.offset_now();
    window.simulate_mouse_up(point(px(-10000.), px(-10000.)), MouseButton::Left, Modifiers::default());
    window.simulate_event(skaera::MouseExitEvent::default());
    frame(window);
    assert_eq!(scroll.offset_now(), cancelled);
    scroll.set_offset(Default::default());
    frame(window);
    grab(window);
    drag(window, -20.);
    assert!(scroll.stretch().y > px(0.), "the start gives under the held thumb");
    for _ in 0..40 { frame(window); }
    assert!(scroll.stretch().y > px(0.), "the spring waits for release");
    drag(window, -10.);
    assert_eq!(scroll.stretch().y, px(0.));
    drag(window, 500.);
    assert!(scroll.stretch().y < px(0.), "the bottom gives too");
    window.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    window.simulate_event(skaera::MouseExitEvent::default());
    for _ in 0..150 {
        frame(window);
    }
    assert_eq!(scroll.stretch().y, px(0.), "release springs back");
    scroll.set_offset(Default::default());
    frame(window);
    grab(window);
    drag(window, 14.);
    drag(window, 20.);
    let before = scroll.offset_now().y;
    window.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    frame(window);
    assert!(scroll.offset_now().y < before, "a fast release flings");
    freeze_clock(None);
}

#[skaera::test]
fn bounded_scroll_areas_fit_then_scroll_and_measure_their_trigger(cx: &mut TestAppContext) {
    struct Areas(ScrollHandle, Rc<std::cell::Cell<skaera::Bounds<skaera::Pixels>>>);
    impl Render for Areas {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>();
            let short_scroll = ScrollHandle::new();
            let make = |name: &'static str, h| ScrolledWindow::new(name, if name == "short" { &short_scroll } else { &self.0 }, &ScrollBar::default())
                .max_height(100.)
                .child(div().h(px(h)).flex_none())
                .build(style);
            div().w(px(240.))
                .child(crate::menu::measured_anchor(make("short", 40.), &self.1))
                .child(make("tall", 400.))
        }
    }
    set_style(cx, false, false);
    let measured = Rc::new(std::cell::Cell::new(Default::default()));
    let handle = ScrollHandle::new();
    let (_, window) = cx.add_window_view(|_, _| Areas(handle.clone(), measured.clone()));
    redraw(window);
    let short = window.debug_bounds("short").unwrap();
    assert_eq!(short.size.height, px(40.));
    assert_eq!(short, measured.get());
    assert_eq!(window.debug_bounds("tall").unwrap().size.height, px(100.));
    let layout = GridLayout::fixed(2, 100., 40., 10.);
    layout.reveal(&handle, 5, 10.);
    assert_eq!(handle.offset().y, px(-60.));
    layout.reveal(&handle, 3, 10.);
    assert_eq!(handle.offset().y, px(-50.));
    layout.reveal(&handle, 2, 10.);
    assert_eq!(handle.offset().y, px(-50.));
    layout.reveal(&handle, 0, 10.);
    assert_eq!(handle.offset().y, px(0.));
}
