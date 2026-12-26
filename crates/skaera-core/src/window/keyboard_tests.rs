//! Where the keyboard's focus goes when nothing on the page takes a key, and
//! when what had it goes away.

use crate::{
    self as skaera, Context, FocusHandle, InteractiveElement, IntoElement, ParentElement, Pixels,
    Render, ScrollHandle, StatefulInteractiveElement, Styled, TestAppContext, VisualTestContext,
    Window, div, prelude::FluentBuilder, px,
};

/// A header with a button, over a page of 100-point rows that scrolls, with
/// text under the last row, and a dialog over it all.
struct Page {
    root: FocusHandle,
    header: FocusHandle,
    rows: Vec<FocusHandle>,
    shown: Vec<bool>,
    /// Whether only the rows in sight are drawn, as a list does.
    lazy: bool,
    /// Whether the header is beside the rows, as a sidebar is, not over them.
    beside: bool,
    /// One stop round the whole page, as a grid of files has.
    whole: Option<FocusHandle>,
    text: Pixels,
    scroll: ScrollHandle,
    dialog: Option<[FocusHandle; 2]>,
    /// What each press of a button named.
    pressed: Vec<String>,
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let button = |name: String, focus: &FocusHandle, cx: &mut Context<Self>| {
            div()
                .id(skaera::SharedString::from(name.clone()))
                .track_focus(focus)
                .h(px(40.))
                .w(px(200.))
                .on_click(cx.listener(move |page, _, _, cx| {
                    page.pressed.push(name.clone());
                    cx.notify();
                }))
        };
        let top = -f32::from(self.scroll.offset().y);
        let rows: Vec<_> = (0..self.rows.len())
            .filter(|&row| self.shown[row])
            .map(|row| {
                let at = row as f32 * 100.;
                if self.lazy && (at + 100. < top || at > top + 400.) {
                    return div().h(px(100.)).flex_none();
                }
                let focus = self.rows[row].clone();
                div()
                    .h(px(100.))
                    .flex_none()
                    .child(button(format!("row {row}"), &focus, cx))
            })
            .collect();
        let dialog = self.dialog.clone().map(|[own, answer]| {
            window.return_focus_after(&own);
            div()
                .absolute()
                .inset_0()
                .track_focus(&own)
                .child(button("answer".into(), &answer, cx))
        });
        div()
            .track_focus(&self.root)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("header")
                    .focus_section()
                    .h(px(50.))
                    .flex_none()
                    .child(button("header".into(), &self.header, cx)),
            )
            .child(
                div()
                    .id("round")
                    .flex_none()
                    .when_some(self.whole.as_ref(), |el, whole| el.track_focus(whole))
                    .child(
                        div()
                            .id("page")
                            .focus_section()
                            .h(px(400.))
                            .ml(px(if self.beside { 300. } else { 0. }))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .overflow_y_scroll()
                            .track_scroll(&self.scroll)
                            .children(rows)
                            .child(div().flex_none().h(self.text)),
                    ),
            )
            .children(dialog)
    }
}

fn page(
    cx: &mut TestAppContext,
    rows: usize,
    text: f32,
) -> (skaera::Entity<Page>, &mut VisualTestContext) {
    cx.update(|cx| cx.set_animations_enabled(false));
    let (page, cx) = cx.add_window_view(|_, cx| {
        let stop = |cx: &mut Context<Page>| cx.focus_handle().tab_stop(true).tab_index(0);
        Page {
            root: cx.focus_handle(),
            header: stop(cx),
            rows: (0..rows).map(|_| stop(cx)).collect(),
            shown: vec![true; rows],
            lazy: false,
            beside: false,
            whole: None,
            text: px(text),
            scroll: ScrollHandle::new(),
            dialog: None,
            pressed: Vec::new(),
        }
    });
    cx.simulate_resize(skaera::size(px(600.), px(450.)));
    cx.run_until_parked();
    (page, cx)
}

/// What has the focus, by name.
fn focused(page: &skaera::Entity<Page>, cx: &mut VisualTestContext) -> String {
    cx.run_until_parked();
    cx.update(|window, cx| {
        let page = page.read(cx);
        let row = page.rows.iter().position(|row| row.is_focused(window));
        match row {
            Some(row) => format!("row {row}"),
            None if page.header.is_focused(window) => "header".into(),
            None if page.root.is_focused(window) => "window".into(),
            None if page.dialog.iter().flatten().any(|own| own.is_focused(window)) => {
                "dialog".into()
            }
            None => "nothing".into(),
        }
    })
}

fn focus_row(page: &skaera::Entity<Page>, row: usize, cx: &mut VisualTestContext) {
    let focus = page.read_with(cx, |page, _| page.rows[row].clone());
    cx.update(|window, _| window.focus(&focus));
    cx.run_until_parked();
}

fn scrolled(page: &skaera::Entity<Page>, cx: &mut VisualTestContext) -> f32 {
    cx.run_until_parked();
    page.read_with(cx, |page, _| -f32::from(page.scroll.offset().y))
}

#[skaera::test]
fn the_first_arrow_goes_to_the_first_control(cx: &mut TestAppContext) {
    let (page, cx) = page(cx, 3, 0.);
    let root = page.read_with(cx, |page, _| page.root.clone());
    cx.update(|window, _| window.focus(&root));
    cx.simulate_keystrokes("down");
    assert_eq!(focused(&page, cx), "header");
}

#[skaera::test]
fn tab_goes_between_sections_by_itself(cx: &mut TestAppContext) {
    let (page, cx) = page(cx, 3, 0.);
    focus_row(&page, 1, cx);
    cx.simulate_keystrokes("tab");
    assert_eq!(focused(&page, cx), "header");
    // Back where it was in the page.
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(focused(&page, cx), "row 1");
}

#[skaera::test]
fn an_arrow_goes_on_from_where_a_control_went(cx: &mut TestAppContext) {
    let (page, cx) = page(cx, 4, 0.);
    focus_row(&page, 3, cx);
    page.update(cx, |page, cx| {
        page.shown[3] = false;
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("down");
    assert_eq!(focused(&page, cx), "row 2");
}

#[skaera::test]
fn what_takes_a_controls_place_takes_the_focus(cx: &mut TestAppContext) {
    let (page, cx) = page(cx, 4, 0.);
    // With the keyboard in use.
    cx.simulate_keystrokes("down");
    focus_row(&page, 1, cx);
    page.update(cx, |page, cx| {
        page.shown[1] = false;
        cx.notify();
    });
    assert_eq!(focused(&page, cx), "row 2");
}

#[skaera::test]
fn arrows_scroll_text_before_leaving_it(cx: &mut TestAppContext) {
    // 500 points of text under the only row: 200 more than shows.
    let (page, cx) = page(cx, 1, 500.);
    focus_row(&page, 0, cx);
    cx.simulate_keystrokes("down");
    assert_eq!(scrolled(&page, cx), 120.);
    assert_eq!(focused(&page, cx), "row 0");
    // The last of it, less than a quarter of the page.
    cx.simulate_keystrokes("down");
    assert_eq!(scrolled(&page, cx), 200.);
    cx.simulate_keystrokes("down");
    assert_eq!(scrolled(&page, cx), 200.);
    assert_eq!(focused(&page, cx), "row 0");
}

#[skaera::test]
fn a_page_only_to_read_scrolls_from_the_header(cx: &mut TestAppContext) {
    let (page, cx) = page(cx, 0, 900.);
    let header = page.read_with(cx, |page, _| page.header.clone());
    cx.update(|window, _| window.focus(&header));
    cx.simulate_keystrokes("down");
    assert_eq!(scrolled(&page, cx), 120.);
    cx.simulate_keystrokes("pagedown");
    assert_eq!(scrolled(&page, cx), 480.);
    cx.simulate_keystrokes("home");
    assert_eq!(scrolled(&page, cx), 0.);
    cx.simulate_keystrokes("end");
    assert_eq!(scrolled(&page, cx), 500.);
    assert_eq!(focused(&page, cx), "header");
}

#[skaera::test]
fn paging_takes_the_focus_along(cx: &mut TestAppContext) {
    // Twenty rows, four to a view.
    let (page, cx) = page(cx, 20, 0.);
    focus_row(&page, 1, cx);
    cx.simulate_keystrokes("pagedown");
    // 360 points on, the row nearest where row 1 was.
    assert_eq!(scrolled(&page, cx), 360.);
    assert_eq!(focused(&page, cx), "row 5");
    cx.simulate_keystrokes("pageup");
    assert_eq!(scrolled(&page, cx), 0.);
    assert_eq!(focused(&page, cx), "row 1");
    // At the end already, to the first.
    cx.simulate_keystrokes("pageup");
    assert_eq!(focused(&page, cx), "row 0");
    cx.simulate_keystrokes("end");
    assert_eq!(scrolled(&page, cx), 1600.);
    assert_eq!(focused(&page, cx), "row 19");
    cx.simulate_keystrokes("home");
    assert_eq!(focused(&page, cx), "row 0");
}

#[skaera::test]
fn home_and_end_reach_rows_that_werent_drawn(cx: &mut TestAppContext) {
    let (page, cx) = page(cx, 20, 0.);
    page.update(cx, |page, cx| {
        page.lazy = true;
        cx.notify();
    });
    focus_row(&page, 1, cx);
    cx.simulate_keystrokes("end");
    assert_eq!(scrolled(&page, cx), 1600.);
    assert_eq!(focused(&page, cx), "row 19");
    cx.simulate_keystrokes("home");
    assert_eq!(scrolled(&page, cx), 0.);
    assert_eq!(focused(&page, cx), "row 0");
}

#[skaera::test]
fn a_dialog_keeps_the_keyboard_when_a_pressed_control_goes(cx: &mut TestAppContext) {
    let (page, cx) = page(cx, 2, 0.);
    open_dialog(&page, cx);
    let own = page.update(cx, |page, cx| {
        let next = cx.focus_handle().tab_stop(true).tab_index(0);
        let [own, answer] = page.dialog.as_mut().unwrap();
        *answer = next;
        cx.notify();
        own.clone()
    });
    cx.run_until_parked();
    // It's let go of with the frame that last drew it.
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!(cx.update(|window, _| own.is_focused(window)));
}

/// Opens the dialog as an app does, its answer focused at once.
fn open_dialog(page: &skaera::Entity<Page>, cx: &mut VisualTestContext) {
    page.update_in(cx, |page, window, cx| {
        let own = cx.focus_handle();
        let answer = cx.focus_handle().tab_stop(true).tab_index(0);
        window.focus(&answer);
        page.dialog = Some([own, answer]);
        cx.notify();
    });
    cx.run_until_parked();
}

fn close_dialog(page: &skaera::Entity<Page>, cx: &mut VisualTestContext) {
    page.update(cx, |page, cx| {
        page.dialog = None;
        cx.notify();
    });
    cx.run_until_parked();
}

#[skaera::test]
fn a_dialog_gives_the_focus_back_to_what_opened_it(cx: &mut TestAppContext) {
    let (page, cx) = page(cx, 4, 0.);
    focus_row(&page, 2, cx);
    open_dialog(&page, cx);
    assert_eq!(focused(&page, cx), "dialog");
    close_dialog(&page, cx);
    assert_eq!(focused(&page, cx), "row 2");
    // The dialog having removed it: to what's nearest there.
    open_dialog(&page, cx);
    page.update(cx, |page, _| page.shown[2] = false);
    close_dialog(&page, cx);
    assert_eq!(focused(&page, cx), "row 3");
}

#[skaera::test]
fn a_dialog_leaves_the_focus_where_the_app_put_it(cx: &mut TestAppContext) {
    let (page, cx) = page(cx, 4, 0.);
    focus_row(&page, 2, cx);
    open_dialog(&page, cx);
    page.update_in(cx, |page, window, cx| {
        page.dialog = None;
        window.focus(&page.rows[0]);
        cx.notify();
    });
    assert_eq!(focused(&page, cx), "row 0");
}

#[skaera::test]
fn letting_enter_go_presses_only_what_it_was_pressed_on(cx: &mut TestAppContext) {
    let (page, cx) = page(cx, 2, 0.);
    focus_row(&page, 0, cx);
    let enter = skaera::Keystroke::parse("enter").unwrap();
    // Enter goes down on the row, which opens a dialog at once (as a list
    // does), and comes up on its answer.
    let window = cx.update(|window, _| window.window_handle());
    cx.cx.dispatch_keystroke(window, enter.clone());
    open_dialog(&page, cx);
    cx.simulate_event(skaera::KeyUpEvent {
        keystroke: enter,
        keycode: None,
    });
    assert!(page.read_with(cx, |page, _| page.pressed.is_empty()));
    cx.simulate_keystrokes("enter");
    assert_eq!(
        page.read_with(cx, |page, _| page.pressed.clone()),
        ["answer"]
    );
}

/// In a sidebar beside a page, or over a list, an arrow with nowhere to go
/// leaves what's scrolled there where it is.
#[skaera::test]
fn an_arrow_scrolls_nothing_it_isnt_over(cx: &mut TestAppContext) {
    for (rows, text, beside) in [(0, 900., true), (9, 0., false), (9, 0., true)] {
        let (page, cx) = page(cx, rows, text);
        page.update(cx, |page, cx| {
            page.beside = beside;
            page.scroll.set_offset(skaera::point(px(0.), px(-200.)));
            cx.notify();
        });
        let header = page.read_with(cx, |page, _| page.header.clone());
        cx.update(|window, _| window.focus(&header));
        cx.run_until_parked();
        cx.simulate_keystrokes("up");
        assert_eq!(scrolled(&page, cx), 200.);
        assert_eq!(focused(&page, cx), "header");
        assert_eq!(
            cx.update(|window, _| window.take_focus_stopped()),
            Some(crate::FocusDirection::Up)
        );
    }
}

/// Up from a header stops there, over files one focus goes through as over
/// a page already at its top.
#[skaera::test]
fn up_from_the_header_stops(cx: &mut TestAppContext) {
    for (whole, from) in [(true, 200.), (false, 0.)] {
        let (page, cx) = page(cx, 0, 900.);
        page.update(cx, |page, cx| {
            page.whole = whole.then(|| cx.focus_handle().tab_stop(true).tab_index(0));
            page.scroll.set_offset(skaera::point(px(0.), px(-from)));
            cx.notify();
        });
        let header = page.read_with(cx, |page, _| page.header.clone());
        cx.update(|window, _| window.focus(&header));
        cx.run_until_parked();
        cx.simulate_keystrokes("up");
        assert_eq!(scrolled(&page, cx), from);
        assert_eq!(
            cx.update(|window, _| window.take_focus_stopped()),
            Some(crate::FocusDirection::Up)
        );
    }
}

#[skaera::test]
fn an_arrow_with_nowhere_to_go_says_so_once(cx: &mut TestAppContext) {
    let (page, cx) = page(cx, 2, 0.);
    let stopped = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.take_focus_stopped())
    };
    focus_row(&page, 0, cx);
    cx.simulate_keystrokes("down");
    assert_eq!(focused(&page, cx), "row 1");
    assert_eq!(stopped(cx), None, "it moved");
    cx.simulate_keystrokes("down");
    assert_eq!(focused(&page, cx), "row 1");
    assert_eq!(stopped(cx), Some(crate::FocusDirection::Down));
    assert_eq!(stopped(cx), None);
    // Not while it's held.
    cx.simulate_event(skaera::KeyDownEvent {
        keystroke: skaera::Keystroke::parse("down").unwrap(),
        is_held: true,
        keycode: None,
    });
    assert_eq!(stopped(cx), None);
}

/// Three seconds with no key hide the ring. The focus stays where it is, and
/// the next key carries on from there.
#[skaera::test]
fn an_idle_keyboard_hides_the_ring_and_keeps_the_focus(cx: &mut TestAppContext) {
    let (page, cx) = page(cx, 4, 0.);
    let seen = |cx: &mut VisualTestContext| cx.update(|window, _| window.focus_visible());
    let wait = |cx: &mut VisualTestContext, ms| {
        cx.executor().advance_clock(std::time::Duration::from_millis(ms));
        cx.run_until_parked();
    };
    focus_row(&page, 0, cx);
    cx.simulate_keystrokes("down");
    wait(cx, 2900);
    assert!(seen(cx));
    // Each key starts the wait again.
    cx.simulate_keystrokes("down");
    wait(cx, 2900);
    assert!(seen(cx));
    wait(cx, 200);
    assert!(!seen(cx));
    assert_eq!(focused(&page, cx), "row 2");
    // A control that goes still hands its focus to the one in its place.
    page.update(cx, |page, cx| {
        page.shown[2] = false;
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(focused(&page, cx), "row 3");
    cx.simulate_keystrokes("up");
    assert!(seen(cx));
    assert!(cx.update(|window, _| window.focus_was_visible()));
    // A controller's input counts as a key does.
    wait(cx, 2900);
    cx.update(|window, _| window.set_focus_visible(true));
    wait(cx, 2900);
    assert!(seen(cx));
    wait(cx, 200);
    assert!(!seen(cx));
}

/// A row that's a stop by itself, on a page another takes the place of.
struct Rows {
    shown: bool,
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let row = |id: &'static str| {
            div().id(id).role(skaera::Role::Button).aria_label(id).tab_index(0).h(px(30.))
        };
        div().size_full().map(|page| match self.shown {
            true => page.child(row("one")).child(row("two")),
            false => page.child(row("other")),
        })
    }
}

#[skaera::test]
fn a_page_shown_again_gives_the_focus_back(cx: &mut TestAppContext) {
    let (rows, cx) = cx.add_window_view(|_, _| Rows { shown: true });
    let show = |cx: &mut VisualTestContext, shown: bool| {
        rows.update(cx, |rows, cx| {
            rows.shown = shown;
            cx.notify();
        });
        cx.run_until_parked();
    };
    let focused = |cx: &mut VisualTestContext| {
        cx.a11y_focused().and_then(|node| node.label().map(str::to_owned))
    };
    cx.update(|window, _| {
        window.focus_next();
        window.focus_next();
    });
    cx.run_until_parked();
    assert_eq!(focused(cx).as_deref(), Some("two"));
    let kept = cx.update(|window, cx| window.keep_focus(cx)).unwrap();
    show(cx, false);
    cx.update(|window, _| window.focus_next());
    show(cx, true);
    assert_ne!(focused(cx).as_deref(), Some("two"), "not by itself");
    show(cx, false);
    cx.update(|window, _| window.return_focus(&kept));
    show(cx, true);
    assert_eq!(focused(cx).as_deref(), Some("two"));
}
