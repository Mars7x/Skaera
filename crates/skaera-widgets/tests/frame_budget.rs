//! What a frame costs: allocations and time for each of a few views like
//! Cubby's and Jellyfiche's, redrawn as they are and scrolled, on the test
//! platform (no GPU, and text measured without shaping). The allocation
//! counts are exact and the same on every run, so each view has a budget a
//! change that makes frames allocate more trips; the times are printed
//! only (`cargo test -p skaera-widgets --release --test frame_budget --
//! --nocapture`). Accessibility is off, as when no screen reader listens,
//! except in one measure of what a screen reader's tree adds.
//!
//! It also checks that a window left alone draws nothing (no view is
//! notified and motion asks for no frames), and that work shown as moving
//! asks for frames only while it can be seen.

extern crate skaera_core as skaera;

use skaera::prelude::*;
use skaera::{
    Context, Entity, ScrollHandle, SharedString, TestAppContext, UniformListScrollHandle,
    VisualTestContext, Window, div, point, px,
};
use skaera_widgets::{
    ActionRow, Button, GridLayout, GridView, Item, LazyRows, ListView, PreferencesGroup, ScrollBar,
    ScrolledWindow, SelectionMode, Style, SwitchRow, Windowing, collections::press_in, motion,
    progress::sweep_fill, style::DEFAULT_ACCENT,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The system allocator, counting this thread's allocations (tests run on
/// threads of their own, so each counts only its own).
struct Counting;

thread_local! {
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn allocations() -> u64 {
    ALLOCATIONS.with(Cell::get)
}

fn install_style(cx: &mut TestAppContext, accessible: bool) {
    if !accessible {
        cx.disable_accessibility();
    }
    cx.update(|cx| {
        Style::for_scheme("Inter".into(), false, DEFAULT_ACCENT).install(cx);
        cx.set_animations_enabled(true);
    });
}

// Each budget is what the view took when it was set (December 2026), with
// about a fifth to spare: Skaera's own changes that add allocations to
// every frame trip it, while an app's views are free to differ.

/// Frames measured for each view, after one to warm caches.
const FRAMES: u32 = 20;

/// What frames of a view cost: allocations (exact) and time (the fastest).
struct Cost {
    allocations: u64,
    fastest: Duration,
}

/// Draws `frames` frames of the window, each after `step` changes
/// something, and what each cost.
fn measure(
    window: &mut VisualTestContext,
    mut step: impl FnMut(&mut VisualTestContext, u32),
) -> Cost {
    step(window, 0);
    window.run_until_parked();
    let mut fastest = Duration::MAX;
    let before = allocations();
    for frame in 1..=FRAMES {
        let started = Instant::now();
        step(window, frame);
        window.run_until_parked();
        fastest = fastest.min(started.elapsed());
    }
    Cost {
        allocations: (allocations() - before) / FRAMES as u64,
        fastest,
    }
}

/// Redraws the view as it is: what any notify costs.
fn redraw<V: 'static>(view: &Entity<V>) -> impl FnMut(&mut VisualTestContext, u32) + use<V> {
    let view = view.clone();
    move |window, _| view.update(window, |_, cx| cx.notify())
}

fn report(name: &str, what: &str, cost: &Cost, budget: u64) {
    println!(
        "{name}, {what}: {} allocations a frame (budget {budget}), fastest {:.2} ms",
        cost.allocations,
        cost.fastest.as_secs_f64() * 1000.
    );
    assert!(
        cost.allocations <= budget,
        "{name}, {what}: {} allocations a frame, over the budget of {budget}",
        cost.allocations
    );
}

/// After everything settled, the window asks for nothing: no frames from
/// motion and no redraws, however long it's left.
fn assert_idle<V: 'static>(
    window: &mut VisualTestContext,
    view: &Entity<V>,
    renders: &Rc<Cell<u32>>,
) {
    window.run_until_parked();
    // Long enough for every fade, glide and spring to have settled.
    motion::advance(Duration::from_secs(5));
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    let (frames, drawn) = (motion::frames_requested(), renders.get());
    for _ in 0..5 {
        motion::advance(Duration::from_secs(1));
        window.run_until_parked();
    }
    assert_eq!(
        motion::frames_requested(),
        frames,
        "motion asked for frames while idle"
    );
    assert_eq!(renders.get(), drawn, "the view was drawn again while idle");
    let _ = view;
}

/// A library of game covers in a page that scrolls as a whole, as Cubby's:
/// each cover lifts under the pointer.
struct Library {
    lazy: LazyRows,
    page: ScrollHandle,
    bar: ScrollBar,
    renders: Rc<Cell<u32>>,
}

impl Render for Library {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders.set(self.renders.get() + 1);
        let style = cx.global::<Style>().clone();
        let layout = GridLayout::spread_gaps(1232., 150., 230., 20., 24.);
        let covers = GridView::new(
            "library",
            Windowing::in_page(&self.lazy, &self.page),
            600,
            layout,
            move |index, _, _| {
                let title: SharedString = format!("Game {index}").into();
                Item::new(
                    title.clone(),
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(press_in(
                            ("press-in", index),
                            div()
                                .w(px(150.))
                                .h(px(200.))
                                .rounded(px(14.))
                                .bg(skaera::hsla(index as f32 * 0.071 % 1., 0.5, 0.5, 1.)),
                        ))
                        .child(div().truncate().child(title)),
                )
            },
        )
        .label("Library")
        .mode(SelectionMode::None)
        .single_click_activate(true)
        .fill(None)
        .build(&style, window, cx);
        ScrolledWindow::new("library-page", &self.page, &self.bar)
            .child(
                div()
                    .px(px(24.))
                    .pt(px(20.))
                    .flex()
                    .flex_col()
                    .gap(px(20.))
                    .child(div().text_size(px(22.)).child("Library"))
                    .child(covers),
            )
            .build(&style)
    }
}

/// A folder of 50,000 files in a list, as Jellyfiche's.
struct Files {
    names: Rc<Vec<SharedString>>,
    scroll: UniformListScrollHandle,
    bar: ScrollBar,
    focus: skaera::FocusHandle,
    renders: Rc<Cell<u32>>,
}

impl Render for Files {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders.set(self.renders.get() + 1);
        let style = cx.global::<Style>().clone();
        let names = self.names.clone();
        let base = self.scroll.0.borrow().base_handle.clone();
        let list = ListView::new("files", &self.scroll, names.len(), 44., {
            let names = names.clone();
            move |index, _, _| {
                let name = names[index].clone();
                Item::new(
                    name.clone(),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(12.))
                        .child(
                            div()
                                .size(px(28.))
                                .rounded(px(6.))
                                .bg(skaera::hsla(0.6, 0.4, 0.5, 1.)),
                        )
                        .child(div().flex_1().min_w_0().truncate().child(name))
                        .child(div().text_size(px(13.)).child("12 kB")),
                )
            }
        })
        .label("Files")
        .mode(SelectionMode::Multiple)
        .focus(&self.focus)
        .names(move |at| names[at].clone())
        .build(&style, window, cx);
        ScrolledWindow::new("area", &base, &self.bar)
            .list(list)
            .build(&style)
    }
}

/// A page of preferences with switches and rows, and buttons.
struct Preferences {
    renders: Rc<Cell<u32>>,
}

impl Render for Preferences {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders.set(self.renders.get() + 1);
        let style = cx.global::<Style>().clone();
        let group = |heading: &'static str| {
            PreferencesGroup::new()
                .heading(heading)
                .rows((0..6).map(|row| {
                    SwitchRow::new(
                        format!("{heading}-{row}"),
                        format!("Option {row}"),
                        row % 2 == 0,
                    )
                    .subtitle("What it does, in a line")
                    .build(&style)
                }))
                .row(
                    ActionRow::new(format!("{heading} action"))
                        .subtitle("Opens something")
                        .build(&style),
                )
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(24.))
            .p(px(24.))
            .child(
                div().flex().gap(px(12.)).children(
                    ["Play", "Install", "Settings", "Remove"]
                        .map(|name| Button::new(name).label(name).build(&style)),
                ),
            )
            .child(group("General").build(&style))
            .child(group("Graphics").build(&style))
            .child(group("Controller").build(&style))
    }
}

#[skaera::test]
fn library_of_covers(cx: &mut TestAppContext) {
    install_style(cx, false);
    let renders = Rc::new(Cell::new(0));
    let page = ScrollHandle::new();
    let (view, window) = cx.add_window_view({
        let (renders, page) = (renders.clone(), page.clone());
        |_, _| Library {
            lazy: LazyRows::default(),
            page,
            bar: ScrollBar::default(),
            renders,
        }
    });
    window.simulate_resize(skaera::size(px(1280.), px(800.)));
    window.run_until_parked();
    let cost = measure(window, redraw(&view));
    report("library", "redrawn", &cost, 950);
    let cost = measure(window, |window, frame| {
        // A notch of a wheel a frame, down the page.
        page.set_offset(point(px(0.), px(-40. * frame as f32)));
        window.update(|window, _| window.refresh());
    });
    report("library", "scrolled", &cost, 950);
    assert_idle(window, &view, &renders);
}

/// The files view in a window of 1280 by 800.
fn open_files(
    cx: &mut TestAppContext,
) -> (
    Entity<Files>,
    &mut VisualTestContext,
    UniformListScrollHandle,
    Rc<Cell<u32>>,
) {
    let renders = Rc::new(Cell::new(0));
    let scroll = UniformListScrollHandle::default();
    let (view, window) = cx.add_window_view({
        let (renders, scroll) = (renders.clone(), scroll.clone());
        |_, cx| Files {
            names: Rc::new(
                (0..50_000)
                    .map(|at| SharedString::from(format!("photo-{at:05}.jpg")))
                    .collect(),
            ),
            scroll,
            bar: ScrollBar::default(),
            focus: cx.focus_handle(),
            renders,
        }
    });
    window.simulate_resize(skaera::size(px(1280.), px(800.)));
    window.run_until_parked();
    (view, window, scroll, renders)
}

#[skaera::test]
fn list_of_fifty_thousand_files(cx: &mut TestAppContext) {
    install_style(cx, false);
    let (view, window, scroll, renders) = open_files(cx);
    let cost = measure(window, redraw(&view));
    report("files", "redrawn", &cost, 500);
    let base = scroll.0.borrow().base_handle.clone();
    let cost = measure(window, |window, frame| {
        base.set_offset(point(px(0.), px(-40. * frame as f32)));
        window.update(|window, _| window.refresh());
    });
    report("files", "scrolled", &cost, 900);
    assert_idle(window, &view, &renders);
}

#[skaera::test]
fn preferences_page(cx: &mut TestAppContext) {
    install_style(cx, false);
    let renders = Rc::new(Cell::new(0));
    let (view, window) = cx.add_window_view({
        let renders = renders.clone();
        |_, _| Preferences { renders }
    });
    window.simulate_resize(skaera::size(px(820.), px(900.)));
    window.run_until_parked();
    let cost = measure(window, redraw(&view));
    report("preferences", "redrawn", &cost, 940);
    assert_idle(window, &view, &renders);
}

#[skaera::test]
fn list_of_fifty_thousand_files_for_a_screen_reader(cx: &mut TestAppContext) {
    install_style(cx, true);
    let (view, window, _, _) = open_files(cx);
    let cost = measure(window, redraw(&view));
    report("files with a screen reader", "redrawn", &cost, 590);
}

/// A bar sweeping across for work of unknown length, in a box scrolled
/// `offset` down: shown at 0, scrolled out of view at 400.
struct Sweeping {
    offset: f32,
}

impl Render for Sweeping {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size(px(300.)).overflow_hidden().child(
            div()
                .relative()
                .top(px(-self.offset))
                .w(px(200.))
                .h(px(8.))
                .child(sweep_fill("sweep".into(), 8., skaera::hsla(0.6, 0.5, 0.5, 1.)).size_full()),
        )
    }
}

#[skaera::test]
fn a_sweep_moves_only_while_it_can_be_seen(cx: &mut TestAppContext) {
    install_style(cx, false);
    let (view, window) = cx.add_window_view(|_, _| Sweeping { offset: 0. });
    window.run_until_parked();
    let asked = |window: &mut VisualTestContext| {
        let before = motion::frames_requested();
        view.update(window, |_, cx| cx.notify());
        window.run_until_parked();
        motion::frames_requested() - before
    };
    assert!(asked(window) > 0, "a sweep in view moves");
    view.update(window, |view, cx| {
        view.offset = 400.;
        cx.notify();
    });
    window.run_until_parked();
    assert_eq!(asked(window), 0, "a sweep out of view asks for no frames");
}
