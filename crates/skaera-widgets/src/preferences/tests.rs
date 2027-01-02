use super::*;
use crate::text_input::TextInput;
use skaera::{
    Bounds, Context, Entity, Focusable, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent,
    Pixels, Point, Render, TestAppContext, VisualTestContext, point, size,
};
use std::cell::RefCell;
use std::rc::Rc;

/// What the rows were told.
#[derive(Default)]
struct Heard {
    toggled: Vec<bool>,
    opened: Vec<Bounds<Pixels>>,
    clicks: usize,
    cleared: usize,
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
        let cleared = self.heard.clone();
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
                        .detail(
                            div()
                                .id("store-detail")
                                .debug_selector(|| "store-detail".into())
                                .h(px(8.))
                                .w_full(),
                        )
                        .on_click(move |_, _, _| clicked.borrow_mut().clicks += 1)
                        .build(&style),
                )
                .row(
                    EntryRow::new("arguments", self.input.clone())
                        .subtitle("Added to the command line")
                        .build(&style, cx),
                )
                .row(ActionRow::new("Version").value("1.2").build(&style))
                .row(
                    ButtonRow::new("clear", "Shader cache", "Clear")
                        .subtitle("2 GB")
                        .on_click(move |_, _, _| cleared.borrow_mut().cleared += 1)
                        .build(&style),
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

#[skaera::test]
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

#[skaera::test]
fn a_combo_row_opens_at_its_chooser(cx: &mut TestAppContext) {
    let (heard, _, window) = open(cx);
    let chooser = window.debug_bounds("speed-button").unwrap();
    // A press on the title opens the menu, at the chooser, as it's let go.
    let title = on_title(window, "speed");
    window.simulate_mouse_down(title, skaera::MouseButton::Left, Modifiers::default());
    window.run_until_parked();
    assert!(heard.borrow().opened.is_empty());
    window.simulate_mouse_up(title, skaera::MouseButton::Left, Modifiers::default());
    window.run_until_parked();
    press(window, chooser.center());
    assert_eq!(heard.borrow().opened, [chooser, chooser]);
}

#[skaera::test]
fn chooser_hover_stays_local_but_the_title_still_presses_it(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_animations_enabled(false));
    let (_, _, window) = open(cx);
    let chooser = window.debug_bounds("speed-button").unwrap();
    let title = on_title(window, "speed");
    let check = |window: &mut VisualTestContext, bounds: Bounds<Pixels>, colour: skaera::Hsla| {
        window.run_until_parked();
        window.update(|w, _| {
            let bounds = bounds.scale(w.scale_factor());
            assert!(w.rendered_scene().fills().any(|(b, c)| {
                b.contains(&bounds.center()) && (b.size.width.0 - bounds.size.width.0).abs() <= 1.
                    && (c.l - colour.l).abs() < 0.001 && c.a == 1.
            }), "expected {colour:?} at {bounds:?}");
        });
    };
    for light in [false, true] {
        let base = Style::for_scheme("Inter".into(), light, crate::style::DEFAULT_ACCENT);
        for style in [base.clone(), base.raised()] {
            window.update(|w, cx| {
                cx.set_global(style.clone());
                w.refresh();
            });
            window.simulate_mouse_move(title, None, Modifiers::default());
            check(window, chooser, style.row_button);
            let clear = window.debug_bounds("clear").unwrap();
            check(window, clear, style.row_button);
            assert!((style.row_button.l - style.card.l).abs() >= 0.08);
            window.simulate_mouse_move(chooser.center(), None, Modifiers::default());
            check(window, chooser, style.row_button_hover);
            window.simulate_mouse_move(title, None, Modifiers::default());
            check(window, chooser, style.row_button);
        }
    }
    window.simulate_mouse_down(title, MouseButton::Left, Modifiers::default());
    let pressed = window.update(|_, cx| cx.global::<Style>().on_card_button().window_button_pressed);
    check(window, chooser, pressed);
    window.simulate_mouse_up(title, MouseButton::Left, Modifiers::default());
}

#[skaera::test]
fn an_action_row_clicks(cx: &mut TestAppContext) {
    let (heard, _, window) = open(cx);
    let detail = window.debug_bounds("store-detail").unwrap();
    assert!(
        window
            .debug_bounds("Store page")
            .unwrap()
            .contains(&detail.center())
    );
    press(window, detail.center());
    assert_eq!(heard.borrow().clicks, 1);
    heard.borrow_mut().clicks = 0;
    let title = on_title(window, "Store page");
    press(window, title);
    assert_eq!(heard.borrow().clicks, 1);
}

/// Three rows of one card, the second ticked.
struct Ticked;

impl Render for Ticked {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let row = |title: &'static str| ActionRow::new(title).on_click(|_, _, _| {});
        div().w(px(600.)).child(
            PreferencesGroup::new()
                .row(row("Name").ticked(false).build(&style).id("name"))
                .row(row("Date").ticked(true).build(&style).id("date"))
                .row(row("More").build(&style).id("more"))
                .build(&style),
        )
    }
}

/// The one picked is told from the others, and none of them seem to lead
/// anywhere.
#[skaera::test]
fn a_ticked_row_is_a_radio_button(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let accent = crate::style::DEFAULT_ACCENT;
        cx.set_global(Style::for_scheme("Inter".into(), false, accent));
    });
    let (_, window) = cx.add_window_view(|_, _| Ticked);
    window.run_until_parked();
    let nodes = window.a11y_tree();
    use skaera::{Role, Toggled};
    let ticked = |name| crate::a11y_tests::find(&nodes, Role::RadioButton, name).toggled();
    assert_eq!(ticked("Name"), Some(Toggled::False));
    assert_eq!(ticked("Date"), Some(Toggled::True));
    crate::a11y_tests::find(&nodes, Role::Button, "More");
}

#[skaera::test]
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

#[skaera::test]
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

#[skaera::test]
fn grouped_highlights_share_the_cards_corner_centres(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
        cx.set_animations_enabled(false);
    });
    let (_, window) = cx.add_window_view(|_, _| Ticked);
    window.run_until_parked();
    let card = window.debug_bounds("group-").unwrap();
    let row = window.debug_bounds("Name").unwrap();
    window.simulate_mouse_move(row.center(), None, Default::default());
    window.run_until_parked();
    window.update(|w, cx| {
        let style = cx.global::<Style>();
        let scale = w.scale_factor();
        let scene = w.rendered_scene();
        let bounds = card.scale(scale);
        assert!(scene.fills().any(|(b, c)| b == bounds && c == style.card));
        let outer = scene.quads().iter().find(|q| q.bounds == bounds).unwrap();
        let (lit, tint) = scene.fills()
            .find(|(b, c)| b.size.width.0 == bounds.size.width.0 - 12. * scale && c.a > 0.)
            .expect("highlight on the first action row");
        assert!((tint.l - style.on(style.card).hover.l).abs() < 0.001, "{tint:?}");
        let inner = scene.quads().iter().find(|q| q.bounds == lit).unwrap();
        let gap = outer.corner_radii.top_left.0 - inner.corner_radii.top_left.0;
        assert_eq!(gap, 6. * scale);
        assert_eq!(lit.left().0 - bounds.left().0, gap);
        assert_eq!(lit.top().0 - bounds.top().0, gap);
        assert_eq!(bounds.right().0 - lit.right().0, gap);
    });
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

#[skaera::test]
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

#[skaera::test]
fn screen_readers_hear_each_row_for_what_it_is(cx: &mut TestAppContext) {
    use crate::a11y_tests::find;
    use skaera::{HasPopup, Role, Toggled};
    let (_, _, window) = open(cx);
    let nodes = window.a11y_tree();
    find(&nodes, Role::List, "Rows");
    assert_eq!(find(&nodes, Role::Heading, "Rows").level(), Some(2));
    let wifi = find(&nodes, Role::Switch, "Wi-Fi");
    assert_eq!(wifi.toggled(), Some(Toggled::False));
    assert_eq!(wifi.description(), Some("Join networks you know"));
    let speed = find(&nodes, Role::ComboBox, "Download speed");
    assert_eq!(speed.value(), Some("No limit"));
    assert_eq!(speed.is_expanded(), Some(false));
    assert_eq!(speed.has_popup(), Some(HasPopup::Listbox));
    find(&nodes, Role::Button, "Store page");
    assert_eq!(find(&nodes, Role::ListItem, "Version").value(), Some("1.2"));
    find(&nodes, Role::Group, "Added to the command line");
    find(&nodes, Role::ListItem, "Shader cache");
    assert_eq!(
        find(&nodes, Role::Button, "Clear").description(),
        Some("Shader cache, 2 GB")
    );
}

#[skaera::test]
fn the_keyboard_works_each_row(cx: &mut TestAppContext) {
    use crate::a11y_tests::focused;
    use skaera::Role;
    let (heard, _, window) = open(cx);
    let next = |window: &mut VisualTestContext| {
        window.update(|window, _| window.focus_next());
        focused(window)
    };
    assert_eq!(next(window), Some((Role::Switch, "Wi-Fi".into())));
    window.simulate_keystrokes("space");
    assert_eq!(heard.borrow().toggled, [true]);
    assert_eq!(
        next(window),
        Some((Role::ComboBox, "Download speed".into()))
    );
    window.simulate_keystrokes("enter");
    assert_eq!(heard.borrow().opened.len(), 1);
    assert_eq!(next(window), Some((Role::Button, "Store page".into())));
    window.simulate_keystrokes("enter");
    assert_eq!(heard.borrow().clicks, 1);
    // The entry row's field is a Tab stop, named by the row.
    assert_eq!(
        next(window),
        Some((Role::TextInput, "Added to the command line".into()))
    );
    // The value row has nothing to do, so isn't a stop.
    assert_eq!(next(window), Some((Role::Button, "Clear".into())));
    window.simulate_keystrokes("space");
    assert_eq!(heard.borrow().cleared, 1);
}

struct Dialogue {
    sheet: bool,
    shown: usize,
    closes: usize,
    scroll: ScrollHandle,
}

impl Render for Dialogue {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let closing = view.clone();
        div().size_full().child(
            PreferencesDialog::new("settings", "Settings")
                .pages([
                    PageTab::new("general", "General", "preferences-system"),
                    PageTab::new("display", "Display", "video-display"),
                    PageTab::new("sorting", "Sorting", "view-sort-ascending"),
                ])
                .shown(self.shown)
                .sheet(self.sheet)
                .content(
                    PreferencesPage::new("page", 400.)
                        .child(div().id("tall").debug_selector(|| "tall".into()).h(px(900.)).flex_none())
                        .track_scroll(&self.scroll)
                        .build(&cx.global::<Style>().clone()),
                )
                .on_page(move |&index, _, cx| {
                    view.update(cx, |dialogue, cx| {
                        dialogue.shown = index;
                        cx.notify();
                    })
                    .ok();
                })
                .on_close(move |_, cx| {
                    closing
                        .update(cx, |dialogue, cx| {
                            dialogue.closes += 1;
                            cx.notify();
                        })
                        .ok();
                }),
        )
    }
}

#[skaera::test]
fn a_preferences_dialogs_pages_are_tabs_the_arrows_move_between(cx: &mut TestAppContext) {
    use crate::a11y_tests::{all, find, focused};
    use skaera::Role;
    cx.update(|cx| {
        cx.set_global(Style::for_scheme(
            "Inter".into(),
            false,
            crate::style::DEFAULT_ACCENT,
        ));
        cx.set_animations_enabled(false);
    });
    let (view, window) = cx.add_window_view(|_, _| Dialogue {
        sheet: false,
        shown: 0,
        closes: 0,
        scroll: ScrollHandle::new(),
    });
    window.run_until_parked();
    let nodes = window.a11y_tree();
    assert!(find(&nodes, Role::Dialog, "Settings").is_modal());
    find(&nodes, Role::TabList, "Settings");
    assert_eq!(all(&nodes, Role::Tab).len(), 3);
    let general = find(&nodes, Role::Tab, "General");
    assert_eq!(general.is_selected(), Some(true));
    assert_eq!(
        (general.position_in_set(), general.size_of_set()),
        (Some(1), Some(3))
    );
    assert_eq!(
        find(&nodes, Role::Tab, "Display").is_selected(),
        Some(false)
    );
    find(&nodes, Role::Button, "Close");

    // Tab reaches the pages; the arrows move along the title bar, and Enter shows
    // one.
    window.simulate_keystrokes("tab");
    assert_eq!(focused(window), Some((Role::Tab, "General".into())));
    window.simulate_keystrokes("right");
    assert_eq!(view.read_with(window, |d, _| d.shown), 0);
    assert_eq!(focused(window), Some((Role::Tab, "Display".into())));
    window.simulate_keystrokes("enter");
    assert_eq!(view.read_with(window, |d, _| d.shown), 1);
    window.simulate_keystrokes("end enter");
    assert_eq!(view.read_with(window, |d, _| d.shown), 2);
    window.simulate_keystrokes("left enter");
    assert_eq!(view.read_with(window, |d, _| d.shown), 1);
    window.simulate_keystrokes("home enter");
    assert_eq!(view.read_with(window, |d, _| d.shown), 0);
    let nodes = window.a11y_tree();
    assert_eq!(find(&nodes, Role::Tab, "General").is_selected(), Some(true));
    window.simulate_keystrokes("escape");
    assert_eq!(view.read_with(window, |d, _| d.closes), 1);
}

#[skaera::test]
fn settings_tabs_stay_centred_and_clear_of_both_ends(cx: &mut TestAppContext) {
    for dark in [false, true] {
        cx.update(|cx| {
            cx.set_global(Style::for_scheme("Inter".into(), dark, crate::style::DEFAULT_ACCENT));
            cx.set_animations_enabled(false);
        });
        let (_, window) = cx.add_window_view(|_, _| Dialogue {
            sheet: false,
            shown: 0,
            closes: 0,
            scroll: ScrollHandle::new(),
        });
        for width in [450., 550., 1100.] {
            window.simulate_resize(skaera::size(px(width), px(700.)));
            window.run_until_parked();
            let dialog = window.debug_bounds("settings").unwrap();
            let title = window.debug_bounds("settings-title").unwrap();
            let tabs = window.debug_bounds("settings-nav").unwrap();
            let close = window.debug_bounds("settings-close").unwrap();
            assert!(title.right() <= tabs.left() && tabs.right() <= close.left(),
                "{title:?} {tabs:?} {close:?}");
            assert!((tabs.center().x - dialog.center().x).abs() <= px(1.), "{tabs:?} {dialog:?}");
            assert!(tabs.top() <= title.center().y && title.center().y <= tabs.bottom());
        }
    }
}

#[skaera::test]
fn a_sheets_tabs_float_over_a_page_that_scrolls_clear_of_them(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
        cx.set_animations_enabled(false);
    });
    let scroll = ScrollHandle::new();
    let kept = scroll.clone();
    let (view, window) = cx.add_window_view(move |_, _| Dialogue {
        sheet: true,
        shown: 0,
        closes: 0,
        scroll: kept,
    });
    window.simulate_resize(skaera::size(px(390.), px(800.)));
    window.run_until_parked();
    let sheet = window.debug_bounds("settings").unwrap();
    let bar = window.debug_bounds("settings-nav").unwrap();
    assert!(bar.left() > sheet.left() && bar.right() < sheet.right(), "{bar:?}");
    assert!(bar.bottom() < sheet.bottom(), "{bar:?} in {sheet:?}");
    assert!(window.debug_bounds("settings-close").is_none());
    // The page runs on under them, and its end comes out above.
    scroll.set_offset(skaera::point(px(0.), px(-5000.)));
    view.update(window, |_, cx| cx.notify());
    window.run_until_parked();
    let end = window.debug_bounds("tall").unwrap();
    assert!(end.bottom() < bar.top(), "{end:?} under {bar:?}");
    let tab = window.debug_bounds("display").unwrap();
    window.simulate_click(tab.center(), Default::default());
    assert_eq!(view.read_with(window, |d, _| d.shown), 1);
}

/// A narrow column of an entry row whose subtitle wraps, and a list's
/// chosen row.
struct Narrow {
    input: Entity<TextInput>,
}

impl Render for Narrow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        div().w(px(280.)).child(
            PreferencesGroup::new()
                .row(
                    EntryRow::new("narrow-arguments", self.input.clone())
                        .subtitle("Added to the game's command line when it starts.")
                        .build(&style, cx),
                )
                .row(
                    ActionRow::new("Wren")
                        .selected(true)
                        .on_click(|_, _, _| {})
                        .build(&style),
                )
                .row(ActionRow::new("Fen").on_click(|_, _, _| {}).build(&style))
                .build(&style),
        )
    }
}

#[skaera::test]
fn a_narrow_entry_rows_field_spans_its_row_under_a_wrapped_subtitle(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme(
            "Inter".into(),
            false,
            crate::style::DEFAULT_ACCENT,
        ))
    });
    let (_, window) = cx.add_window_view(|_, cx| Narrow {
        input: cx.new(|cx| TextInput::new("", "", cx)),
    });
    window.run_until_parked();
    let row = window.debug_bounds("narrow-arguments").unwrap();
    let field = window.debug_bounds("narrow-arguments-field").unwrap();
    assert!(
        field.size.width > row.size.width - px(1.),
        "the field is squeezed: {field:?} in {row:?}"
    );
}

#[skaera::test]
fn a_selected_row_is_heard_as_selected(cx: &mut TestAppContext) {
    use crate::a11y_tests::find;
    use skaera::Role;
    cx.update(|cx| {
        cx.set_global(Style::for_scheme(
            "Inter".into(),
            false,
            crate::style::DEFAULT_ACCENT,
        ))
    });
    let (_, window) = cx.add_window_view(|_, cx| Narrow {
        input: cx.new(|cx| TextInput::new("", "", cx)),
    });
    window.run_until_parked();
    let nodes = window.a11y_tree();
    assert_eq!(find(&nodes, Role::Button, "Wren").is_selected(), Some(true));
    assert_eq!(find(&nodes, Role::Button, "Fen").is_selected(), None);
}

/// A choice too wide to leave its row's title room, on a phone.
struct Choice;

impl Render for Choice {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        div().w(px(260.)).child(
            ActionRow::new("Open items with")
                .id("choice-row")
                .stacked(true)
                .suffix(div().debug_selector(|| "choice".into()).w_full().h(px(32.)))
                .build(&style),
        )
    }
}

#[skaera::test]
fn a_stacked_rows_choice_is_as_wide_as_it_under_its_title(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT))
    });
    let (_, window) = cx.add_window_view(|_, _| Choice);
    window.run_until_parked();
    let row = window.debug_bounds("choice-row").unwrap();
    let choice = window.debug_bounds("choice").unwrap();
    assert_eq!(choice.size.width, row.size.width);
    // Under one line of title, inside the row.
    let line = crate::style::text::BODY.line_px();
    assert!(choice.top() >= row.top() + line, "{choice:?} in {row:?}");
    assert!(choice.top() < row.top() + line * 2., "{choice:?} in {row:?}");
    assert!(choice.bottom() < row.bottom());
}

/// Rows in an order of their own.
struct Order {
    names: Vec<&'static str>,
    moves: Vec<(usize, usize)>,
    clicks: usize,
}

impl Render for Order {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let rows = self.names.iter().fold(OrderedRows::new("order"), |rows, name| {
            let click = cx.listener(|page, _, _, _| page.clicks += 1);
            let row = ActionRow::new(*name).prefix(row_grip(&style)).on_click(click);
            rows.row(*name, *name, row.build(&style))
        });
        let rows = rows
            .on_move(cx.listener(|page, &(from, to): &(usize, usize), _, cx| {
                page.moves.push((from, to));
                let name = page.names.remove(from);
                page.names.insert(to, name);
                cx.notify();
            }))
            .build(&style, window, cx);
        div().w(px(400.)).p(px(20.)).child(PreferencesGroup::new().row(rows).build(&style))
    }
}

fn order(cx: &mut TestAppContext) -> (Entity<Order>, &mut VisualTestContext) {
    cx.update(|cx| {
        let accent = crate::style::DEFAULT_ACCENT;
        cx.set_global(Style::for_scheme("Inter".into(), false, accent));
    });
    let names = vec!["one", "two", "three"];
    let (page, cx) = cx.add_window_view(|_, _| Order { names, moves: Vec::new(), clicks: 0 });
    cx.run_until_parked();
    (page, cx)
}

#[skaera::test]
fn a_row_is_dragged_to_its_place(cx: &mut TestAppContext) {
    let (page, cx) = order(cx);
    let middle = |cx: &mut VisualTestContext, name| cx.debug_bounds(name).unwrap().center();
    let (one, two, three) = (middle(cx, "one"), middle(cx, "two"), middle(cx, "three"));
    let left = Some(MouseButton::Left);
    let step = two.y - one.y;
    cx.simulate_mouse_down(one, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(one + point(px(0.), px(8.)), left, Modifiers::default());
    cx.run_until_parked();
    // It's under the pointer, and the next is still in its place.
    cx.simulate_mouse_move(one + point(px(0.), px(20.)), left, Modifiers::default());
    cx.run_until_parked();
    let at = middle(cx, "one").y - one.y;
    assert!((at - px(12.)).abs() < px(1.), "{at:?}");
    // Most of the way over the last, that and the one between make room.
    cx.simulate_mouse_move(three + point(px(0.), px(4.)), left, Modifiers::default());
    cx.run_until_parked();
    page.read_with(cx, |page, _| {
        assert!(page.moves.is_empty(), "not till it's let go")
    });
    cx.simulate_mouse_up(three, MouseButton::Left, Modifiers::default());
    cx.run_until_parked();
    page.read_with(cx, |page, _| {
        assert_eq!(page.moves, [(0, 2)]);
        assert_eq!(page.names, ["two", "three", "one"]);
        assert_eq!(page.clicks, 0, "a drag isn't a click");
    });
    crate::motion::freeze_clock(Some(crate::motion::now()));
    for _ in 0..90 {
        crate::motion::advance(std::time::Duration::from_millis(16));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    crate::motion::freeze_clock(None);
    assert!((middle(cx, "one").y - three.y).abs() < px(0.5));
    assert!((middle(cx, "two").y - one.y).abs() < px(0.5));
    assert!((middle(cx, "three").y - middle(cx, "two").y - step).abs() < px(0.5));
}

/// Escape is the row's while it's held: the page hears the next one.
#[skaera::test]
fn escape_puts_a_held_row_back(cx: &mut TestAppContext) {
    let (page, cx) = order(cx);
    let heard = std::rc::Rc::new(std::cell::Cell::new(0));
    let hears = heard.clone();
    let _keys = cx.update(|_, cx| cx.observe_keystrokes(move |_, _, _| hears.set(hears.get() + 1)));
    let middle = |cx: &mut VisualTestContext, name| cx.debug_bounds(name).unwrap().center();
    let (one, three) = (middle(cx, "one"), middle(cx, "three"));
    let left = Some(MouseButton::Left);
    cx.simulate_mouse_down(one, MouseButton::Left, Modifiers::default());
    for down in [8., 20.] {
        cx.simulate_mouse_move(one + point(px(0.), px(down)), left, Modifiers::default());
        cx.run_until_parked();
    }
    cx.simulate_mouse_move(three, left, Modifiers::default());
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(heard.get(), 0, "it's the row's");
    // The button is down still: it isn't picked up again.
    for up in [10., 30.] {
        cx.simulate_mouse_move(three - point(px(0.), px(up)), left, Modifiers::default());
        cx.run_until_parked();
    }
    cx.update(|_, cx| assert!(!cx.has_active_drag()));
    cx.simulate_mouse_up(three, MouseButton::Left, Modifiers::default());
    crate::motion::freeze_clock(Some(crate::motion::now()));
    for _ in 0..120 {
        crate::motion::advance(std::time::Duration::from_millis(16));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    crate::motion::freeze_clock(None);
    page.read_with(cx, |page, _| {
        assert_eq!(page.names, ["one", "two", "three"]);
        assert!(page.moves.is_empty());
        assert_eq!(page.clicks, 0, "nor is it a click");
    });
    assert!((middle(cx, "one").y - one.y).abs() < px(0.5));
    assert!((middle(cx, "three").y - three.y).abs() < px(0.5));
    cx.simulate_keystrokes("escape");
    assert_eq!(heard.get(), 1, "with nothing held it's the page's");
}

/// The others go barely past their places, and it all comes to rest.
#[skaera::test]
fn rows_spring_into_place_and_come_to_rest(cx: &mut TestAppContext) {
    let (page, cx) = order(cx);
    crate::motion::freeze_clock(Some(crate::motion::now()));
    let top = |cx: &mut VisualTestContext, name| f32::from(cx.debug_bounds(name).unwrap().top());
    let (first, second) = (top(cx, "one"), top(cx, "two"));
    cx.update(|window, _| window.focus_next());
    cx.simulate_keystrokes("alt-down");
    let mut seen = Vec::new();
    for _ in 0..150 {
        crate::motion::advance(std::time::Duration::from_millis(11));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        seen.push((top(cx, "one"), top(cx, "two")));
    }
    assert!(seen[1].0 > first && seen[1].0 < second, "on its way, not there at once");
    let past = seen.iter().map(|(one, two)| (one - second).max(first - two)).fold(0f32, f32::max);
    assert!(past > 0.2 && past < 2., "only a little past, and back: {past}");
    let (one, two) = seen[149];
    assert!((one - second).abs() < 0.1 && (two - first).abs() < 0.1, "{one} {two}");
    let asked = crate::motion::frames_requested();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(crate::motion::frames_requested(), asked, "at rest it asks for nothing");
    // One that comes fades in as they make room, and one that goes is closed up.
    for names in [vec!["new", "two", "one", "three"], vec!["two", "three"]] {
        page.update(cx, |page, cx| {
            page.names = names.clone();
            cx.notify();
        });
        cx.run_until_parked();
        let start = top(cx, "three");
        for _ in 0..150 {
            crate::motion::advance(std::time::Duration::from_millis(11));
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
        }
        let end = top(cx, "three");
        let step = second - first;
        let to = first + step * (names.len() - 1) as f32;
        assert!((end - to).abs() < 0.1 && (start - end).abs() > step / 2., "{start} {end} {to}");
    }
    crate::motion::freeze_clock(None);
}

#[skaera::test]
fn a_row_is_moved_with_the_keyboard(cx: &mut TestAppContext) {
    let (page, cx) = order(cx);
    cx.update(|window, _| window.focus_next());
    cx.simulate_keystrokes("alt-up alt-down alt-down alt-down");
    cx.run_until_parked();
    // It has the focus still, and stops at either end.
    page.read_with(cx, |page, _| {
        assert_eq!(page.moves, [(0, 1), (1, 2)]);
        assert_eq!(page.names, ["two", "three", "one"]);
    });
    cx.simulate_keystrokes("enter");
    page.read_with(cx, |page, _| assert_eq!(page.clicks, 1));
}

/// The controls that have a size for touch, in it or not.
struct Fingers {
    touch: bool,
    input: Entity<TextInput>,
}

impl Render for Fingers {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use crate::{Banner, Calendar, CheckButton, Toggle, ToggleGroup};
        let style = cx.global::<Style>().clone();
        let touch = self.touch;
        let check = CheckButton::new("check", true).label("Check").touch(touch);
        let flat = CheckButton::new("flat", true).flat(style.accent, 0.).touch(touch);
        let banner = Banner::new("news", "News").button("Retry", |_, _, _| {});
        let kinds = ToggleGroup::new("kinds").toggle(Toggle::new("one", "One")).touch(touch);
        let month = Calendar::new("month", jiff::civil::Date::constant(2026, 12, 12)).touch(touch);
        div()
            .w(px(500.))
            .flex()
            .flex_col()
            .child(check.build(&style, cx))
            .child(flat.build(&style, cx))
            .child(EntryRow::new("entry", self.input.clone()).touch(touch))
            .child(banner.on_dismiss(|_, _, _| {}).touch(touch))
            .child(kinds.build(&style).debug_selector(|| "kinds".into()))
            .child(month.build(&style, window, cx))
    }
}

#[skaera::test]
fn controls_grow_to_be_touched(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT));
    });
    let (fingers, cx) = cx.add_window_view(|_, cx| Fingers {
        touch: false,
        input: cx.new(|cx| TextInput::new("", "", cx)),
    });
    let names = [
        "check",
        "flat",
        "entry-field",
        "news-button",
        "news-dismiss",
        "kinds",
        "month-next",
    ];
    for (touch, tall) in [
        (false, [20., 36., 36., 34., 30., 34., 36.]),
        (true, [44., 48., 40., 40., 40., 40., 48.]),
    ] {
        fingers.update(cx, |fingers, cx| {
            fingers.touch = touch;
            cx.notify();
        });
        cx.run_until_parked();
        for (name, tall) in names.into_iter().zip(tall) {
            let height = cx.debug_bounds(name).expect(name).size.height;
            assert_eq!(height, px(tall), "{name}, touch {touch}");
        }
    }
}

/// Short values, as wide as the row leaves.
struct Short;

impl Render for Short {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let end = |id: &'static str| div().debug_selector(move || id.into()).child("None");
        div().size_full().p(px(16.)).flex().flex_col().child(
            PreferencesGroup::new()
                .row(ActionRow::new("Calendar").value("UK holidays").build(&style))
                .row(ActionRow::new("Alert").suffix(end("none")).build(&style))
                .build(&style),
        )
    }
}

#[skaera::test]
fn a_value_stays_at_its_rows_end_at_any_scale(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT))
    });
    let (_, window) = cx.add_window_view(|_, _| Short);
    let mut short = Vec::new();
    for hundredths in 100..400 {
        let scale = hundredths as f32 / 100.;
        window.simulate_scale(scale, size(px(360.), px(700.)));
        window.run_until_parked();
        let row = window.debug_bounds("Alert").unwrap();
        let none = window.debug_bounds("none").unwrap();
        if (row.right() - none.right()).abs() > px(1.) || row.size.width < px(200.) {
            short.push((scale, row, none));
        }
    }
    assert!(short.is_empty(), "{}: {:?}", short.len(), &short[..short.len().min(3)]);
}

/// A value far longer than its row.
struct LongValue;

impl Render for LongValue {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let value = "Every Monday, Tuesday and Wednesday until the 14th of January, 2027";
        div().size_full().p(px(16.)).flex().flex_col().child(
            PreferencesGroup::new()
                .row(ActionRow::new("Repeat").value(value).build(&style))
                .row(ActionRow::new("Next").build(&style))
                .row(ComboRow::new("into", "Calendar", value).build(&style))
                .build(&style),
        )
    }
}

#[skaera::test]
fn a_long_value_wraps_and_leaves_the_title_its_room(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT))
    });
    let (_, window) = cx.add_window_view(|_, _| LongValue);
    window.simulate_resize(size(px(360.), px(700.)));
    window.run_until_parked();
    let row = window.debug_bounds("Repeat").unwrap();
    let value = window.debug_bounds("row-value").unwrap();
    assert!((row.right() - value.right()).abs() <= px(1.), "{row:?} {value:?}");
    assert!(value.left() - row.left() >= row.size.width * 0.35, "{row:?} {value:?}");
    // On lines of its own, the row grown to hold them.
    assert!(value.size.height >= px(40.) && value.size.height < px(140.), "{value:?}");
    assert!(row.size.height >= value.size.height, "{row:?} {value:?}");
    assert!(window.debug_bounds("Next").unwrap().top() >= row.bottom());
    // A chooser is one line, its words cut short.
    let row = window.debug_bounds("into").unwrap();
    let chooser = window.debug_bounds("into-button").unwrap();
    assert!((row.right() - chooser.right()).abs() <= px(1.), "{row:?} {chooser:?}");
    assert!(chooser.left() - row.left() >= row.size.width * 0.35, "{row:?} {chooser:?}");
}
