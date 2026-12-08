use super::*;
use crate::text_input::TextInput;
use skaero::{
    Bounds, Context, Entity, Focusable, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent,
    Pixels, Point, Render, TestAppContext, VisualTestContext, point,
};
use std::cell::RefCell;
use std::rc::Rc;

/// What the rows were told.
#[derive(Default)]
struct Heard {
    toggled: Vec<bool>,
    opened: Vec<Bounds<Pixels>>,
    clicks: usize,
}

struct Page {
    heard: Rc<RefCell<Heard>>,
    on: bool,
    input: Entity<TextInput>,
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let (toggled, opened, clicked) = (self.heard.clone(), self.heard.clone(), self.heard.clone());
        let view = cx.entity().downgrade();
        div().w(px(600.)).p(px(20.)).child(
            PreferencesGroup::new()
                .heading("Rows")
                .row(
                    SwitchRow::new("wifi", "Wi-Fi", self.on)
                        .subtitle("Join networks you know")
                        .on_toggle(move |&on, _, cx| {
                            toggled.borrow_mut().toggled.push(on);
                            view.update(cx, |page, cx| {
                                page.on = on;
                                cx.notify();
                            })
                            .ok();
                        })
                        .build(&style),
                )
                .row(
                    ComboRow::new("speed", "Download speed", "No limit")
                        .on_open(move |bounds, _, _| opened.borrow_mut().opened.push(*bounds))
                        .build(&style),
                )
                .row(
                    ActionRow::new("Store page")
                        .on_click(move |_, _, _| clicked.borrow_mut().clicks += 1)
                        .build(&style),
                )
                .row(
                    EntryRow::new("arguments", self.input.clone())
                        .subtitle("Added to the command line")
                        .build(&style, cx),
                )
                .build(&style),
        )
    }
}

fn open(cx: &mut TestAppContext) -> (Rc<RefCell<Heard>>, Entity<Page>, &mut VisualTestContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme(
            "Inter".into(),
            false,
            crate::style::DEFAULT_ACCENT,
        ))
    });
    let heard = Rc::new(RefCell::new(Heard::default()));
    let kept = heard.clone();
    let (page, window) = cx.add_window_view(move |_, cx| Page {
        heard: kept,
        on: false,
        input: cx.new(|cx| TextInput::new("", "", cx)),
    });
    window.run_until_parked();
    (heard, page, window)
}

fn press(window: &mut VisualTestContext, at: Point<Pixels>) {
    window.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::default(),
        click_count: 1,
        first_mouse: false,
    });
    window.simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::default(),
        click_count: 1,
    });
    window.run_until_parked();
}

/// A point near a row's start, on its title, away from what it holds.
fn on_title(window: &mut VisualTestContext, selector: &'static str) -> Point<Pixels> {
    let row = window.debug_bounds(selector).unwrap();
    point(row.left() + px(10.), row.center().y)
}

#[skaero::test]
fn a_switch_row_toggles_from_a_press_anywhere_on_it(cx: &mut TestAppContext) {
    let (heard, page, window) = open(cx);
    let row = window.debug_bounds("wifi").unwrap();
    assert!(row.size.height >= px(ROW_HEIGHT));
    let title = on_title(window, "wifi");
    press(window, title);
    press(window, point(row.center().x, row.top() + px(4.)));
    assert_eq!(heard.borrow().toggled, [true, false]);
    page.read_with(window, |page, _| assert!(!page.on));
}

#[skaero::test]
fn a_combo_row_opens_at_its_chooser(cx: &mut TestAppContext) {
    let (heard, _, window) = open(cx);
    let chooser = window.debug_bounds("speed-button").unwrap();
    // A press on the title opens the menu, at the chooser.
    let title = on_title(window, "speed");
    press(window, title);
    press(window, chooser.center());
    assert_eq!(heard.borrow().opened, [chooser, chooser]);
}

#[skaero::test]
fn an_action_row_clicks(cx: &mut TestAppContext) {
    let (heard, _, window) = open(cx);
    let title = on_title(window, "Store page");
    press(window, title);
    assert_eq!(heard.borrow().clicks, 1);
}

#[skaero::test]
fn an_entry_rows_field_takes_the_focus_on_a_press(cx: &mut TestAppContext) {
    let (_, page, window) = open(cx);
    let field = window.debug_bounds("arguments-field").unwrap();
    // At its very edge, past the text input inside it.
    press(window, point(field.left() + px(4.), field.center().y));
    let input = page.read_with(window, |page, _| page.input.clone());
    window.update(|window, cx| {
        assert!(input.read(cx).focus_handle(cx).is_focused(window));
    });
}

#[skaero::test]
fn a_groups_rows_are_parted_by_hairlines_on_its_card(cx: &mut TestAppContext) {
    let (_, _, window) = open(cx);
    let card = window.debug_bounds("group-Rows").unwrap();
    let (first, second) = (
        window.debug_bounds("wifi").unwrap(),
        window.debug_bounds("speed").unwrap(),
    );
    assert_eq!(first.left() - card.left(), px(CARD_PADDING));
    // The second row starts a hairline below the first.
    assert_eq!(second.top() - first.bottom(), px(1.));
}

#[test]
fn a_page_column_keeps_to_its_widest() {
    assert_eq!(column_width(400.), 360.);
    assert_eq!(column_width(800.), 736.);
    assert_eq!(column_width(3000.), CONTENT_MAX);
    assert_eq!(column_inset(3000.), (3000. - CONTENT_MAX) / 2.);
}

struct Long;

impl Render for Long {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        div().w(px(440.)).child(
            PreferencesGroup::new()
                .row(
                    ComboRow::new("order", "Default sort order", "Automatic")
                        .subtitle("Automatic sorts Downloads by date and other folders by name")
                        .build(&style),
                )
                .row(
                    ActionRow::new("Custom folder orders")
                        .subtitle("6 folders use their own sort order")
                        .build(&style),
                )
                .build(&style),
        )
    }
}

#[skaero::test]
fn a_long_subtitle_wraps_and_keeps_the_chooser_on_its_row(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme(
            "Inter".into(),
            false,
            crate::style::DEFAULT_ACCENT,
        ))
    });
    let (_, window) = cx.add_window_view(|_, _| Long);
    window.run_until_parked();
    let row = window.debug_bounds("order").unwrap();
    let chooser = window.debug_bounds("order-button").unwrap();
    let next = window.debug_bounds("Custom folder orders").unwrap();
    assert!(chooser.top() >= row.top() && chooser.bottom() <= row.bottom(), "{chooser:?} out of {row:?}");
    assert!(row.bottom() <= next.top(), "{row:?} over {next:?}");
    // On the row's own line, beside the title, not under it.
    assert!((chooser.center().y - row.center().y).abs() < px(1.));
}
