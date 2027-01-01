//! The menus and popovers tests: layout and placement, callbacks, keys,
//! what screen readers hear, and phone widths.

use super::*;
use crate::a11y_tests::{find, focused};
use crate::TextInput;
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    Bounds, Context, Entity, FocusHandle, Focusable, HasPopup, Image, ImageFormat, Modifiers, MouseButton, Pixels, Point,
    Render, Role,
    ScrollWheelEvent, TestAppContext, Toggled, TouchPhase, VisualTestContext, Window, div, point, px, size,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

fn style(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme(
            "Inter".into(),
            false,
            crate::style::DEFAULT_ACCENT,
        ));
        // Menus come and go at once unless a test says otherwise.
        cx.set_animations_enabled(false);
    });
}

/// A window `width` by `height` holding `view`.
fn open<V: Render + 'static>(
    cx: &mut TestAppContext,
    width: f32,
    height: f32,
    view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) -> (skaera::Entity<V>, &mut VisualTestContext) {
    style(cx);
    let (view, window) = cx.add_window_view(view);
    window.simulate_resize(size(px(width), px(height)));
    window.run_until_parked();
    (view, window)
}

fn click(window: &mut VisualTestContext, selector: &'static str) {
    let at = window
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("no {selector}"))
        .center();
    window.simulate_click(at, Modifiers::default());
    window.run_until_parked();
}

fn click_at(window: &mut VisualTestContext, at: skaera::Point<skaera::Pixels>) {
    window.simulate_click(at, Modifiers::default());
    window.run_until_parked();
}

/// Moves the keyboard focus on, Tab by Tab, to the node with `role` called
/// `label`.
fn focus_on(window: &mut VisualTestContext, role: Role, label: &str) {
    for _ in 0..30 {
        if focused(window) == Some((role, label.to_owned())) {
            return;
        }
        window.update(|window, _| window.focus_next());
        window.run_until_parked();
    }
    panic!("no {role:?} called {label:?} to focus");
}

/// What's been chosen, in order.
type Log = Rc<RefCell<Vec<String>>>;

fn chosen(log: &Log, id: &'static str) -> impl Fn(&mut Window, &mut skaera::App) + 'static {
    let log = log.clone();
    move |_, _| log.borrow_mut().push(id.to_owned())
}

/// The gallery's main menu: plain items with shortcuts, a check, radios
/// under a heading, a submenu, and a disabled item.
fn main_menu(log: &Log) -> Menu {
    Menu::new()
        .item(
            MenuItem::new("new-window", "New Window")
                .shortcut("ctrl-n")
                .on_activate(chosen(log, "new-window")),
        )
        .item(
            MenuItem::new("new-tab", "New Tab")
                .shortcut("Ctrl+T")
                .on_activate(chosen(log, "new-tab")),
        )
        .section(
            None::<&str>,
            Menu::new().item(
                MenuItem::check("hidden", "Show Hidden Files", true)
                    .on_activate(chosen(log, "hidden")),
            ),
        )
        .section(
            Some("Sort by"),
            Menu::new()
                .item(MenuItem::radio("name", "Name", true).on_activate(chosen(log, "name")))
                .item(MenuItem::radio("size", "Size", false).on_activate(chosen(log, "size"))),
        )
        .submenu(
            MenuItem::new("icon-size", "Icon Size"),
            Menu::new()
                .item(MenuItem::radio("small", "Small", false).on_activate(chosen(log, "small")))
                .item(MenuItem::radio("large", "Large", true).on_activate(chosen(log, "large"))),
        )
        .item(
            MenuItem::new("undo", "Undo Move")
                .disabled(true)
                .on_activate(chosen(log, "undo")),
        )
}

/// A header with a main menu button at its end, `top` down, and a button
/// elsewhere that counts presses.
struct Header {
    log: Log,
    top: f32,
    pressed: usize,
}

impl Render for Header {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let feedback = self.log.clone();
        let touch_probe = canvas(|_, _, _| {}, move |_, _, window, _| {
            window.on_mouse_event(move |event: &TouchHoldEvent, phase, _, _| {
                if phase.bubble() {
                    feedback.borrow_mut().push(format!("{:?}", event.phase));
                }
            });
        });
        let count = cx.listener(|header: &mut Header, _, _, cx| {
            header.pressed += 1;
            cx.notify();
        });
        div()
            .size_full()
            .relative()
            .child(
                div()
                    .id("other")
                    .debug_selector(|| "other".into())
                    .absolute()
                    .left(px(20.))
                    .top(px(300.))
                    .size(px(40.))
                    .child(touch_probe)
                    .on_click(count),
            )
            .child(
                div().absolute().right(px(20.)).top(px(self.top)).child(
                    MenuButton::new("main")
                        .icon("open-menu")
                        .label("Menu")
                        .menu(main_menu(&self.log)),
                ),
            )
    }
}

fn header(
    cx: &mut TestAppContext,
    width: f32,
    top: f32,
) -> (skaera::Entity<Header>, Log, &mut VisualTestContext) {
    let log = Log::default();
    let kept = log.clone();
    let (view, window) = open(cx, width, 600., move |_, _| Header {
        log: kept,
        top,
        pressed: 0,
    });
    (view, log, window)
}

#[skaera::test]
fn a_menu_button_drops_its_menu_just_below_end_edges_aligned(cx: &mut TestAppContext) {
    let (_, _, window) = header(cx, 800., 20.);
    assert!(window.debug_bounds("main-menu").is_none(), "closed");
    click(window, "main");
    let button = window.debug_bounds("main").unwrap();
    let menu = window.debug_bounds("main-menu").expect("the menu opened");
    assert_eq!(menu.top(), button.bottom() + px(placement::GAP));
    assert_eq!(menu.right(), button.right());
    // Rows one below another, a section set apart.
    let first = window.debug_bounds("main-menu-new-window").unwrap();
    let second = window.debug_bounds("main-menu-new-tab").unwrap();
    assert_eq!(first.size.height, px(34.));
    assert_eq!(second.top(), first.bottom());
    assert!(window.debug_bounds("main-menu-hidden").unwrap().top() > second.bottom());
}

#[skaera::test]
fn a_menus_shortcuts_fit_inside_it(cx: &mut TestAppContext) {
    let (_, _, window) = header(cx, 800., 20.);
    click(window, "main");
    let menu = window.debug_bounds("main-menu").unwrap();
    for caps in [
        "main-menu-new-window-shortcut",
        "main-menu-new-tab-shortcut",
    ] {
        let at = window.debug_bounds(caps).expect("its shortcut");
        // Inside the menu, the row's padding short of its edge.
        let edge = menu.right() - px(popover_menu::ROW_PADDING);
        assert!(at.right() <= edge, "{caps}: {at:?} in {menu:?}");
    }
}

#[skaera::test]
fn a_menu_flips_above_its_button_at_the_windows_foot(cx: &mut TestAppContext) {
    let (_, _, window) = header(cx, 800., 540.);
    click(window, "main");
    let button = window.debug_bounds("main").unwrap();
    let menu = window.debug_bounds("main-menu").unwrap();
    assert_eq!(menu.bottom(), button.top() - px(placement::GAP));
}

#[skaera::test]
fn at_a_phones_width_a_menu_fits_the_window(cx: &mut TestAppContext) {
    let (_, _, window) = header(cx, 240., 20.);
    click(window, "main");
    let menu = window.debug_bounds("main-menu").unwrap();
    assert!(menu.left() >= px(placement::MARGIN), "{menu:?}");
    assert!(menu.right() <= px(240. - placement::MARGIN), "{menu:?}");
}

#[skaera::test]
fn in_window_menus_blur_the_page_unless_contrast_is_high(cx: &mut TestAppContext) {
    let (_, _, window) = header(cx, 390., 20.);
    click(window, "main");
    for light in [false, true] {
        for contrast in [false, true] {
            window.update(|window, cx| {
                let style = Style::for_scheme("Inter".into(), light, crate::style::DEFAULT_ACCENT);
                cx.set_global(style.with_high_contrast(contrast));
                window.refresh();
            });
            window.run_until_parked();
            window.update(|window, _| {
                let blurred = window.rendered_scene().batches().any(|batch| {
                    matches!(batch, skaera::platform::PrimitiveBatch::Backdrops(_))
                });
                assert_eq!(blurred, !contrast);
            });
        }
    }
}

#[skaera::test]
fn choosing_an_item_closes_the_menu_and_does_it(cx: &mut TestAppContext) {
    let (_, log, window) = header(cx, 800., 20.);
    click(window, "main");
    click(window, "main-menu-size");
    assert_eq!(*log.borrow(), ["size"]);
    assert!(window.debug_bounds("main-menu").is_none(), "closed");
    // A disabled item does nothing, and the menu stays.
    click(window, "main");
    click(window, "main-menu-undo");
    assert_eq!(*log.borrow(), ["size"]);
    assert!(window.debug_bounds("main-menu").is_some());
}

#[skaera::test]
fn a_dismissal_touch_never_reaches_press_feedback(cx: &mut TestAppContext) {
    let (_, log, window) = header(cx, 390., 20.);
    let position = window.debug_bounds("other").unwrap().center();
    let touch = |window: &mut VisualTestContext| {
        for phase in [TouchHold::Touched, TouchHold::Rested, TouchHold::Held] {
            window.simulate_event(TouchHoldEvent { position, phase });
        }
    };
    click(window, "main");
    touch(window);
    assert!(log.borrow().is_empty(), "{log:?}");
    click(window, "other");
    touch(window);
    assert_eq!(&*log.borrow(), &["Touched", "Rested", "Held"]);
}

#[skaera::test]
fn a_press_outside_only_closes_the_menu(cx: &mut TestAppContext) {
    let (view, _, window) = header(cx, 800., 20.);
    click(window, "main");
    click(window, "other");
    assert!(window.debug_bounds("main-menu").is_none(), "closed");
    view.read_with(window, |header, _| {
        assert_eq!(header.pressed, 0, "the press went nowhere else")
    });
    click(window, "other");
    view.read_with(window, |header, _| assert_eq!(header.pressed, 1));
    // The button pressed again while its menu is open closes it.
    click(window, "main");
    click(window, "main");
    assert!(window.debug_bounds("main-menu").is_none());
    // A finger tapping outside: its going down leaves the menu to the tap,
    // which then goes nowhere else.
    click(window, "main");
    let other = window.debug_bounds("other").unwrap().center();
    window.simulate_event(skaera::ScrollWheelEvent {
        position: other,
        touch_phase: skaera::TouchPhase::Started,
        ..Default::default()
    });
    window.run_until_parked();
    assert!(window.debug_bounds("main-menu").is_some(), "still open");
    click(window, "other");
    assert!(window.debug_bounds("main-menu").is_none());
    view.read_with(window, |header, _| assert_eq!(header.pressed, 1));
}

#[skaera::test]
fn screen_readers_hear_the_button_the_menu_and_its_items(cx: &mut TestAppContext) {
    let (_, _, window) = header(cx, 800., 20.);
    let nodes = window.a11y_tree();
    let button = find(&nodes, Role::Button, "Menu");
    assert_eq!(button.has_popup(), Some(HasPopup::Menu));
    assert_eq!(button.is_expanded(), Some(false));
    assert!(button.toggled().is_none(), "not a toggle button");
    click(window, "main");
    let nodes = window.a11y_tree();
    assert_eq!(
        find(&nodes, Role::Button, "Menu").is_expanded(),
        Some(true)
    );
    find(&nodes, Role::Menu, "Menu");
    let new = find(&nodes, Role::MenuItem, "New Window");
    assert_eq!(new.keyboard_shortcut(), Some("Ctrl+N"));
    assert_eq!(
        (new.position_in_set(), new.size_of_set()),
        (Some(1), Some(7))
    );
    assert_eq!(
        find(&nodes, Role::MenuItem, "New Tab").keyboard_shortcut(),
        Some("Ctrl+T")
    );
    let hidden = find(&nodes, Role::MenuItemCheckBox, "Show Hidden Files");
    assert_eq!(hidden.toggled(), Some(Toggled::True));
    assert_eq!(
        find(&nodes, Role::MenuItemRadio, "Name").toggled(),
        Some(Toggled::True)
    );
    assert_eq!(
        find(&nodes, Role::MenuItemRadio, "Size").toggled(),
        Some(Toggled::False)
    );
    let submenu = find(&nodes, Role::MenuItem, "Icon Size");
    assert_eq!(submenu.has_popup(), Some(HasPopup::Menu));
    assert_eq!(submenu.is_expanded(), Some(false));
    assert!(find(&nodes, Role::MenuItem, "Undo Move").is_disabled());
    find(&nodes, Role::Label, "Sort by");
}

#[skaera::test]
fn the_keyboard_opens_walks_and_closes_a_menu(cx: &mut TestAppContext) {
    let (_, log, window) = header(cx, 800., 20.);
    focus_on(window, Role::Button, "Menu");
    window.simulate_keystrokes("enter");
    // Opened from the keyboard, its first item has the focus.
    assert_eq!(focused(window), Some((Role::MenuItem, "New Window".into())));
    window.simulate_keystrokes("down");
    assert_eq!(focused(window), Some((Role::MenuItem, "New Tab".into())));
    // Past the separator.
    window.simulate_keystrokes("down");
    assert_eq!(
        focused(window),
        Some((Role::MenuItemCheckBox, "Show Hidden Files".into()))
    );
    // End passes the disabled item; Down goes round.
    window.simulate_keystrokes("end");
    assert_eq!(focused(window), Some((Role::MenuItem, "Icon Size".into())));
    window.simulate_keystrokes("down");
    assert_eq!(focused(window), Some((Role::MenuItem, "New Window".into())));
    window.simulate_keystrokes("up");
    assert_eq!(focused(window), Some((Role::MenuItem, "Icon Size".into())));
    window.simulate_keystrokes("home");
    assert_eq!(focused(window), Some((Role::MenuItem, "New Window".into())));
    // Typing goes to the item it starts.
    window.simulate_keystrokes("s");
    assert_eq!(
        focused(window),
        Some((Role::MenuItemCheckBox, "Show Hidden Files".into()))
    );
    window.simulate_keystrokes("s");
    assert_eq!(focused(window), Some((Role::MenuItemRadio, "Size".into())));
    // Escape closes it, choosing nothing, and the button has the focus.
    window.simulate_keystrokes("escape");
    assert!(window.debug_bounds("main-menu").is_none());
    assert_eq!(focused(window), Some((Role::Button, "Menu".into())));
    assert!(log.borrow().is_empty());
    // Enter chooses.
    window.simulate_keystrokes("space");
    window.simulate_keystrokes("down");
    window.simulate_keystrokes("enter");
    assert_eq!(*log.borrow(), ["new-tab"]);
    assert!(window.debug_bounds("main-menu").is_none());
    assert_eq!(focused(window), Some((Role::Button, "Menu".into())));
}

#[skaera::test]
fn a_submenu_slides_in_in_place_with_a_back_row(cx: &mut TestAppContext) {
    let (_, log, window) = header(cx, 800., 20.);
    focus_on(window, Role::Button, "Menu");
    window.simulate_keystrokes("enter");
    window.simulate_keystrokes("end");
    let menu = window.debug_bounds("main-menu").unwrap();
    // Right opens it, in the menu's place, on its first item.
    window.simulate_keystrokes("right");
    assert_eq!(focused(window), Some((Role::MenuItemRadio, "Small".into())));
    let nodes = window.a11y_tree();
    find(&nodes, Role::Menu, "Icon Size");
    let back = find(&nodes, Role::MenuItem, "Back");
    assert_eq!(back.description(), Some("Icon Size"));
    assert!(window.debug_bounds("main-menu-new-window").is_none());
    let sub = window.debug_bounds("main-menu").unwrap();
    assert_eq!(sub.top(), menu.top());
    assert_eq!(sub.right(), menu.right());
    assert!(sub.size.height < menu.size.height);
    // Left goes back, onto the item that opened it.
    window.simulate_keystrokes("left");
    assert_eq!(focused(window), Some((Role::MenuItem, "Icon Size".into())));
    // By pointer: the item opens it, Back goes back, and an item in it is
    // chosen.
    click(window, "main-menu-icon-size");
    click(window, "main-menu-back");
    assert!(window.debug_bounds("main-menu-new-window").is_some());
    click(window, "main-menu-icon-size");
    click(window, "main-menu-small");
    assert_eq!(*log.borrow(), ["small"]);
    // Opened again, it's at its top.
    click(window, "main");
    assert!(window.debug_bounds("main-menu-new-window").is_some());
}

#[skaera::test]
fn a_menu_taller_than_the_window_scrolls_to_its_edges(cx: &mut TestAppContext) {
    let (_, _, window) = header(cx, 800., 20.);
    window.update(|_, cx| cx.set_animations_enabled(false));
    click(window, "main");
    // All of it fits: no bar.
    assert!(window.debug_bounds("main-menu-scrollbar").is_none());
    let whole = window.debug_bounds("main-menu").unwrap().size.height;
    window.simulate_resize(size(px(800.), px(180.)));
    window.run_until_parked();
    let menu = window.debug_bounds("main-menu").unwrap();
    assert!(menu.size.height < whole, "{menu:?}");
    // The frame that finds it too tall asks for the one with the bar.
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    assert!(window.debug_bounds("main-menu-scrollbar").is_some());
    let row = |window: &mut VisualTestContext, name| window.debug_bounds(name).unwrap();
    // The room round the rows and the outline: whole at either end, for
    // the keyboard and the wheel, and scrolled away with them between.
    let room = px(super::PADDING + 1.);
    assert_eq!(row(window, "main-menu-new-window").top(), menu.top() + room);
    window.simulate_keystrokes("end");
    window.run_until_parked();
    // A disabled item is last: the keyboard passes it, but it's in view.
    let last = row(window, "main-menu-undo");
    assert!((last.bottom() - (menu.bottom() - room)).abs() < px(0.6), "{last:?} {menu:?}");
    assert!(row(window, "main-menu-new-window").top() < menu.top());
    // A submenu opens at its top, and back is onto its item, in view.
    window.simulate_keystrokes("right");
    window.run_until_parked();
    let menu = window.debug_bounds("main-menu").unwrap();
    assert_eq!(row(window, "main-menu-back").top(), menu.top() + room);
    window.simulate_keystrokes("left");
    window.run_until_parked();
    let menu = window.debug_bounds("main-menu").unwrap();
    let opener = row(window, "main-menu-icon-size");
    assert!(opener.top() > menu.top() && opener.bottom() < menu.bottom(), "{opener:?} {menu:?}");
    window.simulate_keystrokes("home");
    window.run_until_parked();
    assert_eq!(row(window, "main-menu-new-window").top(), menu.top() + room);
}

#[skaera::test]
fn rows_light_only_once_the_pointer_moves(cx: &mut TestAppContext) {
    let (_, _, window) = header(cx, 800., 20.);
    click(window, "main");
    let row = window.debug_bounds("main-menu-new-tab").unwrap().center();
    // Under a still pointer, nothing lights: the focus stays on the menu.
    window.simulate_mouse_move(row, None, Modifiers::default());
    window.run_until_parked();
    assert_eq!(focused(window), Some((Role::Menu, "Menu".into())));
    window.simulate_mouse_move(row + point(px(0.), px(6.)), None, Modifiers::default());
    window.run_until_parked();
    assert_eq!(focused(window), Some((Role::MenuItem, "New Tab".into())));
}

// Context menus.

struct Files {
    log: Log,
    at: Option<context::ContextRequest>,
}

impl Render for Files {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let request = cx.listener(
            |files: &mut Files, request: &context::ContextRequest, _, cx| {
                files.at = Some(*request);
                cx.notify();
            },
        );
        let entity = cx.entity().downgrade();
        let menu = Menu::new()
            .item(
                MenuItem::new("open", "Open")
                    .default(true)
                    .shortcut("enter")
                    .on_activate(chosen(&self.log, "open")),
            )
            .item(
                MenuItem::new("trash", "Move to Trash")
                    .icon("user-trash")
                    .destructive(true)
                    .on_activate(chosen(&self.log, "trash")),
            );
        div()
            .size_full()
            .child(
                ContextMenuArea::new("files")
                    .size_full()
                    .on_request(request)
                    .child(
                        div()
                            .id("file")
                            .debug_selector(|| "file".into())
                            .tab_index(0)
                            .role(Role::ListItem)
                            .aria_label("harbour.jpg")
                            .size(px(100.)),
                    ),
            )
            .child(
                PopoverMenu::new("file-menu", menu)
                    .label("File")
                    .at(self.at.map_or(skaera::Point::default(), |at| at.position))
                    .keyboard(self.at.is_some_and(|at| at.keyboard))
                    .open(self.at.is_some())
                    .on_close(move |_, cx| {
                        let _ = entity.update(cx, |files, cx| {
                            files.at = None;
                            cx.notify();
                        });
                    }),
            )
    }
}

#[skaera::test]
fn a_right_click_opens_a_context_menu_at_the_pointer(cx: &mut TestAppContext) {
    let log = Log::default();
    let kept = log.clone();
    let (view, window) = open(cx, 800., 600., move |_, _| Files {
        log: kept,
        at: None,
    });
    let at = point(px(300.), px(200.));
    window.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    window.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    window.run_until_parked();
    view.read_with(window, |files, _| {
        assert_eq!(
            files.at.map(|at| (at.position, at.keyboard)),
            Some((at, false))
        )
    });
    let menu = window.debug_bounds("file-menu").expect("open");
    assert_eq!(menu.origin, at);
    find(&window.a11y_tree(), Role::Menu, "File");
    click(window, "file-menu-trash");
    assert_eq!(*log.borrow(), ["trash"]);
    view.read_with(window, |files, _| assert!(files.at.is_none()));
    // Near the window's corner, it opens back and up from the pointer.
    let corner = point(px(790.), px(590.));
    window.simulate_mouse_down(corner, MouseButton::Right, Modifiers::default());
    window.run_until_parked();
    let menu = window.debug_bounds("file-menu").unwrap();
    assert_eq!(menu.bottom_right(), corner);
}

#[skaera::test]
fn the_menu_key_and_ctrl_m_open_a_context_menu(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 800., 600., |_, _| Files {
        log: Log::default(),
        at: None,
    });
    focus_on(window, Role::ListItem, "harbour.jpg");
    window.simulate_keystrokes("menu");
    window.run_until_parked();
    view.read_with(window, |files, _| {
        assert!(files.at.is_some_and(|at| at.keyboard))
    });
    // From the keyboard, its first item has the focus.
    assert_eq!(focused(window), Some((Role::MenuItem, "Open".into())));
    // The release of a key pressed before the menu opened (an app that
    // opens it on Enter's press) chooses nothing.
    let keystroke = skaera::Keystroke::parse("enter").unwrap();
    window.simulate_event(skaera::KeyUpEvent {
        keystroke,
        keycode: None,
    });
    window.run_until_parked();
    view.read_with(window, |files, _| assert!(files.at.is_some(), "still open"));
    window.simulate_keystrokes("escape");
    view.read_with(window, |files, _| assert!(files.at.is_none()));
    assert_eq!(
        focused(window),
        Some((Role::ListItem, "harbour.jpg".into()))
    );
    window.simulate_keystrokes("ctrl-m");
    window.run_until_parked();
    view.read_with(window, |files, _| assert!(files.at.is_some()));
}

#[test]
fn menu_keys_are_the_menu_key_and_ctrl_m() {
    let key = |source: &str| context::is_menu_key(&skaera::Keystroke::parse(source).unwrap());
    assert!(key("menu"));
    assert!(key("ctrl-m"));
    assert!(!key("m"));
    assert!(!key("ctrl-menu"));
}

// The split button.

struct Install {
    log: Log,
}

impl Render for Install {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let log = self.log.clone();
        div().p(px(40.)).child(
            SplitButton::new("install")
                .label("Install")
                .menu_label("Install options")
                .on_click(move |_, _, _| log.borrow_mut().push("install".into()))
                .menu(
                    Menu::new().section(
                        Some("Install to"),
                        Menu::new()
                            .item(
                                MenuItem::radio("games", "Games drive", true)
                                    .detail("412 GB free")
                                    .on_activate(chosen(&self.log, "games")),
                            )
                            .item(
                                MenuItem::radio("home", "Home", false)
                                    .detail("88 GB free")
                                    .on_activate(chosen(&self.log, "home")),
                            ),
                    ),
                ),
        )
    }
}

#[skaera::test]
fn a_split_buttons_halves_act_and_open_its_menu(cx: &mut TestAppContext) {
    let log = Log::default();
    let kept = log.clone();
    let (_, window) = open(cx, 800., 600., move |_, _| Install { log: kept });
    let main = window.debug_bounds("install-main").unwrap();
    let arrow = window.debug_bounds("install-arrow").unwrap();
    // One pill: the halves meet.
    assert_eq!(main.right(), arrow.left());
    assert_eq!(main.size.height, arrow.size.height);
    let nodes = window.a11y_tree();
    find(&nodes, Role::Button, "Install");
    let options = find(&nodes, Role::Button, "Install options");
    assert_eq!(options.has_popup(), Some(HasPopup::Menu));
    assert_eq!(options.is_expanded(), Some(false));
    click(window, "install-main");
    assert_eq!(*log.borrow(), ["install"]);
    click(window, "install-arrow");
    let nodes = window.a11y_tree();
    assert_eq!(
        find(&nodes, Role::Button, "Install options").is_expanded(),
        Some(true)
    );
    assert_eq!(
        find(&nodes, Role::MenuItemRadio, "Games drive").description(),
        Some("412 GB free")
    );
    let menu = window.debug_bounds("install-menu").unwrap();
    assert_eq!(menu.top(), arrow.bottom() + px(placement::GAP));
    click(window, "install-menu-home");
    assert_eq!(*log.borrow(), ["install", "home"]);
    // From the keyboard: the arrow opens it on its chosen item, and Escape
    // gives the arrow back the focus.
    focus_on(window, Role::Button, "Install options");
    window.simulate_keystrokes("enter");
    assert_eq!(
        focused(window),
        Some((Role::MenuItemRadio, "Games drive".into()))
    );
    window.simulate_keystrokes("escape");
    assert_eq!(
        focused(window),
        Some((Role::Button, "Install options".into()))
    );
}

// Pictures.

struct Players(Arc<Image>, bool);

impl Render for Players {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let menu = Menu::new()
            .item(MenuItem::new("alex", "Alex").picture(self.0.clone()))
            .item(MenuItem::new("add", "Add an account").icon("list-add"))
            .item(MenuItem::new("help", "Help"));
        let button = MenuButton::new("players").label("Players").picture(self.0.clone()).menu(menu);
        let button = if self.1 { button.mobile_header().align(Align::Start) } else { button };
        div().size_full().flex().items_start().child(button)
    }
}

#[skaera::test]
fn a_mobile_picture_menu_grows_from_the_whole_button(cx: &mut TestAppContext) {
    use crate::motion;
    let face = Arc::new(Image::from_bytes(ImageFormat::Png, Vec::new()));
    let (_, window) = open(cx, 360., 600., |_, _| Players(face, true));
    window.update(|_, cx| cx.set_animations_enabled(true));
    motion::freeze_clock(Some(motion::now()));
    let button = window.debug_bounds("players").unwrap();
    click(window, "players");
    let first = window.debug_bounds("players-menu-surface").unwrap();
    assert_eq!(first.size, button.size);
    assert!((first.left() - button.left()).abs() <= px(0.5));
    assert!((first.top() - button.top()).abs() <= px(0.5));
    for ms in [120, 180] {
        motion::advance(std::time::Duration::from_millis(ms));
        window.update(|window, _| window.refresh());
        window.run_until_parked();
        let surface = window.debug_bounds("players-menu-surface").unwrap();
        assert!(surface.contains(&button.center()));
        assert!(surface.size.height > button.size.height);
    }
    window.simulate_keystrokes("escape");
    motion::advance(std::time::Duration::from_millis(210));
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    let end = window.debug_bounds("players-menu-surface").unwrap();
    assert!((end.size.height - button.size.height).abs() <= px(1.));
    motion::freeze_clock(None);
}

/// A picture takes the icon's place and room, so labels line up, and the
/// item is chosen and heard as any other.
#[skaera::test]
fn an_items_picture_goes_where_its_icon_would(cx: &mut TestAppContext) {
    let face = Arc::new(Image::from_bytes(ImageFormat::Png, Vec::new()));
    let (_, window) = open(cx, 800., 600., |_, _| Players(face, false));
    // The button's own is inside it, clear of its edges.
    let button = window.debug_bounds("players").expect("a button");
    let face = window.debug_bounds("button-picture").expect("drawn");
    assert_eq!(face.size, size(px(22.), px(22.)));
    assert_eq!(face.center().y, button.center().y);
    assert_eq!(face.left() - button.left(), px(8.));
    click(window, "players");
    let picture = window.debug_bounds("menu-picture").expect("drawn");
    assert_eq!(picture.size, size(px(16.), px(16.)));
    let row = |window: &mut VisualTestContext, id: &'static str| {
        window.debug_bounds(id).expect("a row")
    };
    let (with, without) = (
        row(window, "players-menu-alex"),
        row(window, "players-menu-help"),
    );
    assert_eq!(with.size, without.size);
    assert_eq!(picture.center().y, with.center().y);
    find(&window.a11y_tree(), Role::MenuItem, "Alex");
}

// The popover card.

struct Account {
    open: bool,
}

impl Render for Account {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let toggle = cx.listener(|account: &mut Account, open: &bool, _, cx| {
            account.open = *open;
            cx.notify();
        });
        div().size_full().child(
            div().absolute().right(px(16.)).top(px(10.)).child(
                MenuButton::new("account")
                    .icon("system-users")
                    .label("Your profile")
                    .open(self.open)
                    .on_toggle(toggle)
                    .popover(
                        Popover::new("account-card")
                            .label("Account")
                            .width(280.)
                            .child(
                                div()
                                    .id("status")
                                    .tab_index(0)
                                    .role(Role::Button)
                                    .aria_label("Online")
                                    .h(px(36.)),
                            )
                            .child(
                                div()
                                    .id("sign-out")
                                    .tab_index(0)
                                    .role(Role::Button)
                                    .aria_label("Sign Out of All")
                                    .h(px(36.)),
                            ),
                    ),
            ),
        )
    }
}

#[skaera::test]
fn a_popover_card_opens_below_its_button_and_keeps_the_keyboard(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 800., 600., |_, _| Account { open: false });
    assert_eq!(
        find(&window.a11y_tree(), Role::Button, "Your profile").has_popup(),
        Some(HasPopup::Dialog)
    );
    click(window, "account");
    view.read_with(window, |account, _| assert!(account.open));
    let button = window.debug_bounds("account").unwrap();
    let card = window.debug_bounds("account-card").expect("open");
    assert_eq!(card.top(), button.bottom() + px(placement::GAP));
    assert_eq!(card.right(), button.right());
    assert_eq!(card.size.width, px(280.));
    find(&window.a11y_tree(), Role::Dialog, "Account");
    // It has the focus; Tab goes round inside it.
    assert_eq!(focused(window), Some((Role::Dialog, "Account".into())));
    window.simulate_keystrokes("tab");
    assert_eq!(focused(window), Some((Role::Button, "Online".into())));
    window.simulate_keystrokes("tab");
    window.simulate_keystrokes("tab");
    assert_eq!(focused(window), Some((Role::Button, "Online".into())));
    // Escape closes it, and its button has the focus back.
    window.simulate_keystrokes("escape");
    view.read_with(window, |account, _| assert!(!account.open));
    assert!(window.debug_bounds("account-card").is_none());
    assert_eq!(focused(window), Some((Role::Button, "Your profile".into())));
    // A press outside closes it too.
    click(window, "account");
    view.read_with(window, |account, _| assert!(account.open));
    click_at(window, point(px(100.), px(400.)));
    view.read_with(window, |account, _| assert!(!account.open));
}

/// A card with a field to type in, opened from a plain button.
struct Naming {
    open: bool,
    button: FocusHandle,
    name: Entity<TextInput>,
}

impl Render for Naming {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        div()
            .size_full()
            .child(
                div()
                    .id("name-it")
                    .track_focus(&self.button)
                    .role(Role::Button)
                    .aria_label("Name it")
                    .size(px(36.)),
            )
            .child(
                Popover::new("naming")
                    .label("Name")
                    .open(self.open)
                    .initial_focus(&self.name.focus_handle(cx))
                    .on_close(move |_, cx| {
                        let _ = this.update(cx, |naming, cx| {
                            naming.open = false;
                            cx.notify();
                        });
                    })
                    .child(self.name.clone()),
            )
    }
}

#[skaera::test]
fn a_popover_opens_on_its_field_and_one_escape_closes_it(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 800., 600., |window, cx| {
        let button = cx.focus_handle();
        window.focus(&button);
        Naming {
            open: false,
            button,
            name: cx.new(|cx| TextInput::new("", "Name", cx)),
        }
    });
    window.run_until_parked();
    view.update(window, |naming, cx| {
        naming.open = true;
        cx.notify();
    });
    window.run_until_parked();
    let field = view.read_with(window, |naming, cx| naming.name.focus_handle(cx));
    window.update(|window, _| assert!(field.is_focused(window)));
    window.simulate_keystrokes("escape");
    view.read_with(window, |naming, _| assert!(!naming.open));
    // The button has the focus back.
    let button = view.read_with(window, |naming, _| naming.button.clone());
    window.update(|window, _| assert!(button.is_focused(window)));

    window.simulate_typing_on_screen();
    view.update(window, |naming, cx| {
        naming.open = true;
        cx.notify();
    });
    window.run_until_parked();
    window.update(|window, _| assert!(!field.is_focused(window)));
}

#[skaera::test]
fn the_arrows_move_inside_a_popover_and_never_behind_it(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 800., 600., |_, _| Account { open: false });
    click(window, "account");
    assert_eq!(focused(window), Some((Role::Dialog, "Account".into())));
    for (key, label) in [
        ("down", "Online"),
        // Its button is just above, behind it.
        ("up", "Online"),
        ("down", "Sign Out of All"),
        ("down", "Sign Out of All"),
        ("right", "Sign Out of All"),
        ("up", "Online"),
    ] {
        window.simulate_keystrokes(key);
        assert_eq!(focused(window), Some((Role::Button, label.into())), "{key}");
    }
}

/// A menu opened with the pointer and closed with Escape gives its button
/// the focus back unlit; Tab lights it, and Escape then leaves it lit.
#[skaera::test]
fn escape_lights_nothing_the_pointer_opened(cx: &mut TestAppContext) {
    let (_, _, window) = header(cx, 800., 20.);
    click(window, "main");
    window.simulate_keystrokes("escape");
    window.update(|window, _| assert!(!window.focus_visible()));
    window.simulate_keystrokes("tab escape");
    window.update(|window, _| assert!(window.focus_visible()));
}

/// A menu opening asks for frames through motion, and none once it's
/// settled.
#[skaera::test]
fn an_opening_menu_asks_for_frames_only_while_it_moves(cx: &mut TestAppContext) {
    let (_, _, window) = header(cx, 800., 20.);
    window.update(|_, cx| cx.set_animations_enabled(true));
    crate::motion::freeze_clock(Some(crate::motion::now()));
    let before = crate::motion::frames_requested();
    click(window, "main");
    assert!(crate::motion::frames_requested() > before, "opening");
    // Its button's release is seen in one frame and fades in those after.
    for _ in 0..2 {
        crate::motion::advance(std::time::Duration::from_millis(600));
        window.update(|window, _| window.refresh());
        window.run_until_parked();
    }
    let settled = crate::motion::frames_requested();
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    assert_eq!(crate::motion::frames_requested(), settled, "open, still");
    crate::motion::freeze_clock(None);
}

#[skaera::test]
fn with_animations_on_a_menu_fades_out_as_it_closes(cx: &mut TestAppContext) {
    let (_, _, window) = header(cx, 800., 20.);
    window.update(|_, cx| cx.set_animations_enabled(true));
    crate::motion::freeze_clock(Some(crate::motion::now()));
    click(window, "main");
    crate::motion::advance(std::time::Duration::from_millis(400));
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    window.simulate_keystrokes("escape");
    // Still drawn as it fades.
    assert!(window.debug_bounds("main-menu").is_some());
    crate::motion::advance(std::time::Duration::from_millis(400));
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    assert!(window.debug_bounds("main-menu").is_none());
    crate::motion::freeze_clock(None);
}

#[skaera::test]
fn a_context_menu_opens_as_a_native_popup_and_acts_in_its_window(cx: &mut TestAppContext) {
    let log = Log::default();
    let kept = log.clone();
    let (view, window) = open(cx, 800., 600., move |_, _| Files {
        log: kept,
        at: None,
    });
    let closed = Rc::new(std::cell::Cell::new(0));
    let open_popup = |window: &mut VisualTestContext, closed: &Rc<std::cell::Cell<u32>>| {
        let menu = Menu::new()
            .item(MenuItem::new("open", "Open").on_activate(chosen(&log, "open")))
            .submenu(
                MenuItem::new("open-with", "Open With"),
                Menu::new().item(
                    MenuItem::new("viewer", "Image Viewer").on_activate(chosen(&log, "viewer")),
                ),
            );
        let closed = closed.clone();
        window.update(|window, cx| {
            PopoverMenu::new("popup", menu)
                .label("File")
                .at(point(px(200.), px(150.)))
                .on_close(move |_, _| closed.set(closed.get() + 1))
                .open_popup(window, cx)
                .expect("a popup");
        });
        window.run_until_parked();
    };
    open_popup(window, &closed);
    let popup = window.update(|_, cx| MenuPopup::find(cx)).expect("open");
    // A submenu opens in it, and its item acts in the window the menu was
    // for, the popup gone first.
    window.update(|_, cx| {
        popup
            .update(cx, |popup, window, cx| {
                popup.choose("open-with", window, cx);
                popup.choose("viewer", window, cx);
            })
            .unwrap()
    });
    window.run_until_parked();
    assert_eq!(*log.borrow(), ["viewer"]);
    assert_eq!(closed.get(), 1);
    assert!(window.update(|_, cx| MenuPopup::find(cx)).is_none());
    // Dismissed, it chooses nothing.
    open_popup(window, &closed);
    let popup = window.update(|_, cx| MenuPopup::find(cx)).expect("open");
    window.update(|_, cx| {
        popup
            .update(cx, |popup, window, cx| popup.dismiss(window, cx))
            .unwrap()
    });
    window.run_until_parked();
    assert_eq!(closed.get(), 2);
    assert_eq!(*log.borrow(), ["viewer"]);
    let _ = view;
}

// A native popup's size. The test platform opens no popups
// (`PopoverMenu::open_popup` fails there), so what's tested is the size
// its window is given for each level: the level shown's, not the tallest.

#[test]
fn a_native_popup_is_sized_to_the_level_shown() {
    let menu = Menu::new()
        .items((0..6).map(|n| MenuItem::new(format!("item-{n}"), format!("Item {n}"))))
        .submenu(
            MenuItem::new("more", "More"),
            Menu::new().item(MenuItem::new("one", "Only one")),
        );
    let config = popover_menu::Config {
        id: "menu".into(),
        label: None,
        menu: Rc::new(menu),
        touch: false,
        min_width: 200.,
    };
    let root = popover_menu::height(&config, &[]);
    let sub = popover_menu::height(&config, &[6]);
    // The submenu (its Back row and one item) is shorter than the menu
    // it opens from, so its popup shrinks with it.
    assert!(sub < root, "{sub} {root}");
    assert!(sub > 0.);
}

#[test]
fn a_subtitle_makes_its_item_taller_and_only_its_item() {
    let config = |subtitled: bool| popover_menu::Config {
        id: "menu".into(),
        label: None,
        menu: Rc::new(
            Menu::new()
                .item(MenuItem::new("hide", "Hide from results"))
                .item(if subtitled {
                    MenuItem::new("unsubscribe", "Unsubscribe…").subtitle("Steam deletes its files")
                } else {
                    MenuItem::new("unsubscribe", "Unsubscribe…")
                }),
        ),
        touch: false,
        min_width: 200.,
    };
    let plain = popover_menu::height(&config(false), &[]);
    let subtitled = popover_menu::height(&config(true), &[]);
    // One caption line more, and no more: the plain item keeps its height.
    let line = crate::style::text::CAPTION.line_px().to_f64() as f32;
    assert!(
        (subtitled - plain - (line + 2.)).abs() < 0.5,
        "{plain} {subtitled}"
    );
    // An empty subtitle is none.
    assert!(
        MenuItem::new("a", "A")
            .subtitle("")
            .subtitle_text()
            .is_none()
    );
}

/// A window whose own Escape is a key binding, and a dialog that a menu item
/// opens.
struct Bound {
    menu: Header,
    back: Rc<RefCell<usize>>,
    dialog: Rc<RefCell<bool>>,
}

skaera::actions!(menu_tests, [Back]);

impl Render for Bound {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (back, open) = (self.back.clone(), self.dialog.clone());
        let view = cx.entity();
        let menu = Menu::new().item(MenuItem::new("about", "About").on_activate({
            let open = open.clone();
            move |_, cx| {
                *open.borrow_mut() = true;
                view.update(cx, |_, cx| cx.notify());
            }
        }));
        let _ = (&self.menu, window);
        div()
            .size_full()
            .key_context("App")
            .on_action(move |_: &Back, _, _| *back.borrow_mut() += 1)
            .child(MenuButton::new("main").icon("open-menu").menu_label("Main menu").menu(menu))
            .child(crate::Button::new("other").label("Other").build(cx.global::<Style>()))
            .when(*open.borrow(), |page| {
                page.child(crate::Dialog::new("about").title("About"))
            })
    }
}

fn bound(cx: &mut TestAppContext) -> (skaera::Entity<Bound>, &mut VisualTestContext) {
    let (view, window) = open(cx, 800., 600., |_, _| Bound {
        menu: Header {
            log: Log::default(),
            top: 0.,
            pressed: 0,
        },
        back: Rc::default(),
        dialog: Rc::default(),
    });
    window.update(|_, cx| {
        cx.bind_keys([skaera::KeyBinding::new("escape", Back, Some("App"))]);
    });
    (view, window)
}

#[skaera::test]
fn escape_closes_a_menu_before_the_apps_own_escape(cx: &mut TestAppContext) {
    let (view, window) = bound(cx);
    window.simulate_keystrokes("down enter");
    assert!(window.debug_bounds("main-menu").is_some(), "opened");
    window.simulate_keystrokes("escape");
    window.run_until_parked();
    assert!(window.debug_bounds("main-menu").is_none(), "closed");
    let back = view.read_with(window, |view, _| view.back.clone());
    assert_eq!(*back.borrow(), 0);
    window.simulate_keystrokes("escape");
    assert_eq!(*back.borrow(), 1);
}

#[skaera::test]
fn a_dialog_from_a_menu_gives_the_focus_back_to_the_menus_button(cx: &mut TestAppContext) {
    let (view, window) = bound(cx);
    window.simulate_keystrokes("down");
    let button = window.update(|window, cx| window.focused(cx)).expect("the button");
    window.simulate_keystrokes("enter enter");
    window.run_until_parked();
    let on_button = |window: &mut VisualTestContext| {
        window.update(|window, _| button.is_focused(window))
    };
    assert!(window.debug_bounds("about").is_some(), "the dialog");
    assert!(!on_button(window));
    view.update(window, |view, cx| {
        *view.dialog.borrow_mut() = false;
        cx.notify();
    });
    window.run_until_parked();
    assert!(on_button(window));
}

#[skaera::test]
fn a_dialog_from_a_clicked_menu_gives_the_focus_back_to_its_button(cx: &mut TestAppContext) {
    let (view, window) = bound(cx);
    window.simulate_keystrokes("down");
    let button = window.update(|window, cx| window.focused(cx)).expect("the button");
    // From somewhere else, which isn't where the focus belongs after.
    focus_on(window, Role::Button, "Other");
    click(window, "main");
    window.run_until_parked();
    click(window, "main-menu");
    window.run_until_parked();
    assert!(window.debug_bounds("about").is_some(), "the dialog");
    view.update(window, |view, cx| {
        *view.dialog.borrow_mut() = false;
        cx.notify();
    });
    window.run_until_parked();
    assert!(window.update(|window, _| button.is_focused(window)));
}

/// A file whose menu opens from where it's asked for, held by a finger or
/// not.
struct Held {
    open: bool,
    from: Option<Bounds<Pixels>>,
}

impl Render for Held {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let file = div()
            .id("photo")
            .debug_selector(|| "photo".into())
            .size(px(100.))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|held: &mut Held, _, _, cx| {
                    held.open = true;
                    held.from = Lift::anchor(cx);
                    cx.notify();
                }),
            );
        let entity = cx.entity().downgrade();
        div()
            .size_full()
            .p(px(50.))
            .child(Lift::new("lift", file).radius(12.).open(self.open))
            .child(
                PopoverMenu::new("photo-menu", Menu::new().item(MenuItem::new("copy", "Copy")))
                    .anchor(self.from.unwrap_or_default())
                    .align(Align::Start)
                    .open(self.open)
                    .on_close(move |_, cx| {
                        let _ = entity.update(cx, |held, cx| {
                            held.open = false;
                            cx.notify();
                        });
                    }),
            )
    }
}

fn finger(window: &mut VisualTestContext, at: Point<Pixels>, touch_phase: TouchPhase) {
    window.simulate_event(ScrollWheelEvent {
        position: at,
        delta: skaera::ScrollDelta::Pixels(Point::default()),
        modifiers: Modifiers::default(),
        touch_phase,
    });
}

#[skaera::test]
fn a_held_item_lifts_with_its_menu_beside_it(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 800., 600., |_, _| Held {
        open: false,
        from: None,
    });
    let at = point(px(90.), px(90.));
    // The mouse's right press: from the pointer, nothing lifted.
    window.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    window.run_until_parked();
    view.read_with(window, |held, _| assert_eq!((held.open, held.from), (true, None)));
    window.simulate_keystrokes("escape");
    // A finger: down, resting, and held long enough.
    finger(window, at, TouchPhase::Started);
    window.simulate_mouse_move(at, None, Modifiers::default());
    window.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    window.run_until_parked();
    let item = window.debug_bounds("photo").unwrap();
    assert_eq!(item.origin, point(px(50.), px(50.)), "its place stays");
    let menu = window.debug_bounds("photo-menu").expect("open");
    // Clear of the item, grown by 3 points on each side.
    assert_eq!(menu.top(), item.bottom() + px(3. + placement::GAP));
    assert_eq!(menu.left(), item.left() - px(3.));
    // A finger lifting leaves it open; a menu from the mouse after it is
    // at the pointer again.
    window.simulate_event(skaera::MouseExitEvent::default());
    assert!(window.debug_bounds("photo-menu").is_some());
    window.simulate_keystrokes("escape");
    assert!(window.debug_bounds("photo-menu").is_none());
    window.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    view.read_with(window, |held, _| assert_eq!((held.open, held.from), (true, None)));
    window.simulate_keystrokes("escape");
    // So it is if the menu closed before the finger lifted.
    finger(window, at, TouchPhase::Started);
    window.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    view.read_with(window, |held, _| assert!(held.from.is_some()));
    window.simulate_keystrokes("escape");
    window.simulate_event(skaera::MouseExitEvent::default());
    window.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    view.read_with(window, |held, _| assert_eq!((held.open, held.from), (true, None)));
}

/// A tile that can be dragged, with a menu, as a file is.
struct Tile {
    open: bool,
    dragged: bool,
}

struct Ghost;

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl Render for Tile {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entity = cx.entity().downgrade();
        let dragged = entity.clone();
        let file = div()
            .id("tile")
            .size(px(80.))
            .on_drag((), move |_, _, _, cx| {
                let _ = dragged.update(cx, |tile, _| tile.dragged = true);
                cx.new(|_| Ghost)
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|tile: &mut Tile, _, _, cx| {
                    tile.open = true;
                    cx.notify();
                }),
            );
        div()
            .size_full()
            .p(px(50.))
            .child(Lift::new("lift", file).open(self.open))
            .child(
                PopoverMenu::new("tile-menu", Menu::new().item(MenuItem::new("copy", "Copy")))
                    .anchor(Bounds::new(point(px(50.), px(50.)), size(px(80.), px(80.))))
                    .open(self.open)
                    .on_close(move |_, cx| {
                        let _ = entity.update(cx, |tile, cx| {
                            tile.open = false;
                            cx.notify();
                        });
                    }),
            )
    }
}

/// Held, an item is there to be dragged, before its menu comes and after:
/// the menu goes, and the press beneath it reaches the item.
#[skaera::test]
fn a_held_item_drags_and_its_menu_goes(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 800., 600., |_, _| Tile {
        open: false,
        dragged: false,
    });
    let at = point(px(90.), px(90.));
    for menu in [false, true] {
        finger(window, at, TouchPhase::Started);
        window.simulate_mouse_move(at, None, Modifiers::default());
        let hold = |phase| skaera::TouchHoldEvent {
            position: at,
            phase,
        };
        window.simulate_event(hold(skaera::TouchHold::Held));
        assert!(
            window.update(|window, _| window.default_prevented()),
            "it can be dragged, so the finger won't scroll"
        );
        if menu {
            window.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
            assert!(window.debug_bounds("tile-menu").is_some());
        }
        window.simulate_event(hold(skaera::TouchHold::Pulled));
        view.read_with(window, |tile, _| assert!(!tile.open, "the menu goes"));
        let left = Modifiers::default();
        window.simulate_mouse_move(at, None, left);
        window.simulate_mouse_down(at, MouseButton::Left, left);
        let on = at + point(px(12.), px(0.));
        window.simulate_mouse_move(on, MouseButton::Left, left);
        assert!(window.update(|window, _| window.default_prevented()), "it came");
        view.read_with(window, |tile, _| assert!(tile.dragged));
        window.simulate_mouse_up(on, MouseButton::Left, left);
        window.simulate_event(skaera::MouseExitEvent::default());
        view.update(window, |tile, _| tile.dragged = false);
    }
    // Nothing to drag beside it: the finger scrolls.
    let beside = point(px(400.), px(400.));
    window.simulate_mouse_move(beside, None, Modifiers::default());
    window.simulate_event(skaera::TouchHoldEvent {
        position: beside,
        phase: skaera::TouchHold::Held,
    });
    assert!(!window.update(|window, _| window.default_prevented()));
}

/// An item with something over it that may take a finger's hold, as a
/// scrollbar does.
struct Covered(bool);

impl Render for Covered {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let takes = self.0;
        let cover = skaera::canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.on_mouse_event(move |_: &skaera::TouchHoldEvent, phase, _, cx| {
                    if takes && phase.capture() {
                        cx.stop_propagation();
                    }
                });
            },
        );
        div()
            .size_full()
            .p(px(50.))
            .child(Lift::new("lift", div().id("photo").size(px(100.))))
            .child(cover)
    }
}

#[skaera::test]
fn an_item_does_not_lift_for_a_hold_taken_over_it(cx: &mut TestAppContext) {
    for takes in [false, true] {
        let (_, window) = open(cx, 800., 600., |_, _| Covered(takes));
        window.update(|_, cx| cx.set_animations_enabled(true));
        let at = point(px(90.), px(90.));
        finger(window, at, TouchPhase::Started);
        window.run_until_parked();
        let before = crate::motion::frames_requested();
        window.simulate_event(skaera::TouchHoldEvent {
            position: at,
            phase: skaera::TouchHold::Held,
        });
        window.run_until_parked();
        let lifts = crate::motion::frames_requested() > before;
        assert_eq!(lifts, !takes);
        window.simulate_event(skaera::MouseExitEvent::default());
    }
}

#[skaera::test]
fn a_finger_that_scrolls_lifts_nothing(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 800., 600., |_, _| Held {
        open: false,
        from: None,
    });
    let at = point(px(90.), px(90.));
    finger(window, at, TouchPhase::Started);
    finger(window, at, TouchPhase::Moved);
    window.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    view.read_with(window, |held, _| assert_eq!(held.from, None));
}

/// A menu longer than the window.
struct Long {
    open: bool,
    drawn: usize,
}

impl Render for Long {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.drawn += 1;
        let items = (0..40).map(|at| {
            MenuItem::radio(format!("zone-{at}"), format!("Zone {at}"), at == 0)
        });
        div().size_full().child(
            PopoverMenu::new("zones", Menu::new().items(items))
                .anchor(Bounds::new(point(px(20.), px(20.)), size(px(80.), px(30.))))
                .open(self.open),
        )
    }
}

/// All of it was drawn again for each step, and the page behind it.
#[skaera::test]
fn a_long_menu_scrolls_without_the_window_being_drawn(cx: &mut TestAppContext) {
    cx.disable_accessibility();
    let (view, window) = open(cx, 360., 700., |_, _| Long { open: true, drawn: 0 });
    window.update(|_, cx| cx.set_animations_enabled(true));
    let at = window.debug_bounds("zones").unwrap().center();
    let scroll = |window: &mut VisualTestContext| {
        window.simulate_event(ScrollWheelEvent {
            position: at,
            delta: skaera::ScrollDelta::Pixels(point(px(0.), px(-7.))),
            ..Default::default()
        });
        window.update(|window, cx| window.run_next_frame(cx));
        window.run_until_parked();
    };
    (0..3).for_each(|_| scroll(window));
    let before = view.read_with(window, |view, _| view.drawn);
    (0..12).for_each(|_| scroll(window));
    let drawn = view.read_with(window, |view, _| view.drawn) - before;
    assert_eq!(drawn, 0);
}

/// The keyboard went as a menu opened, and the sheet under the menu with it.
#[skaera::test]
fn the_keyboard_stays_for_a_menu(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 360., 700., |_, _| Long { open: false, drawn: 0 });
    assert!(!window.keyboard_is_held());
    for open in [true, false] {
        view.update(window, |view, cx| {
            view.open = open;
            cx.notify();
        });
        window.run_until_parked();
        assert_eq!(window.keyboard_is_held(), open);
    }
}

#[skaera::test]
fn header_glass_follows_the_button_both_ways(cx: &mut TestAppContext) {
    for narrow in [false, true] {
        check_header_frames(cx, narrow);
    }
}

fn check_header_frames(cx: &mut TestAppContext, narrow: bool) {
    use crate::motion;
    struct Mobile(bool);
    impl Render for Mobile {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let menu = if self.0 {
                Menu::new()
                    .item(MenuItem::new("list", "List view").icon("view-list"))
                    .item(MenuItem::new("keys", "Keyboard shortcuts").shortcut("ctrl-?"))
                    .item(MenuItem::new("about", "About Jellyfiche"))
                    .item(MenuItem::new("settings", "Settings").shortcut("ctrl-,"))
            } else {
                main_menu(&Log::default())
            };
            div().size_full().child(div().absolute().right(px(48.)).top(px(6.)).child(
                MenuButton::new("more").mobile_header().icon("open-menu").label("More")
                    .min_width(300.).menu(menu),
            ))
        }
    }
    let (_, window) = open(cx, if narrow { 316. } else { 390. }, 600., |_, _| Mobile(narrow));
    window.update(|_, cx| cx.set_animations_enabled(true));
    motion::freeze_clock(Some(motion::now()));
    let button = window.debug_bounds("more").unwrap();
    click(window, "more");
    let mut last = button;
    let mut layout = None;
    for opening in [true, false] {
        if !opening {
            window.simulate_keystrokes("escape");
        }
        for frame in 0..=if opening { 19 } else { 13 } {
            if frame > 0 {
                motion::advance(std::time::Duration::from_millis(16));
            }
            window.update(|window, _| window.refresh());
            window.run_until_parked();
            let surface = window.debug_bounds("more-menu-surface").unwrap();
            let menu = window.debug_bounds("more-menu").unwrap();
            assert_eq!(*layout.get_or_insert(menu.size), menu.size);
            assert!(surface.contains(&button.center()));
            assert!((surface.right() - button.right()).abs() <= px(1.));
            assert!((menu.left() - surface.left()).abs() <= px(1.));
            if narrow && opening && frame == 19 {
                assert!(window.debug_bounds("more-menu-settings-shortcut").is_some());
            }
            if opening {
                assert!(surface.size.width >= last.size.width);
                if frame == 0 { assert_eq!(surface, button); }
            } else {
                assert!(surface.size.width <= last.size.width);
            }
            window.update(|w, _| {
                let mut panes = w.rendered_scene().batches().filter_map(|batch| match batch {
                    skaera::platform::PrimitiveBatch::Backdrops(panes) => Some(panes),
                    _ => None,
                }).flatten();
                if opening && frame == 0 {
                    assert!(panes.all(|pane| pane.opacity == 0.));
                    return;
                }
                let pane = panes.next().expect("blur throughout transition");
                assert!(panes.next().is_none());
                assert!((pane.bounds.size.width.0 / w.scale_factor() - f32::from(surface.size.width)).abs() <= 1.);
                if !opening && frame == 12 {
                    assert!(pane.opacity < 0.1, "the glass should fade before handoff");
                }
                let start = crate::style::radius::BUTTON;
                let radius = pane.corner_radii.top_left.0 / w.scale_factor();
                assert!((start - 0.01..=RADIUS + 0.01).contains(&radius));
                if !opening && frame == 12 { assert!((radius - start).abs() < 0.01); }
                if !opening && frame == 0 { assert!((radius - RADIUS).abs() < 0.01); }
            });
            last = surface;
        }
    }
    motion::advance(std::time::Duration::from_millis(20));
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    assert!(window.debug_bounds("more-menu-surface").is_none());
    motion::freeze_clock(None);
}

#[skaera::test]
fn a_context_menu_starts_at_the_press_without_a_button(cx: &mut TestAppContext) {
    use crate::motion;
    struct Tile(bool);
    impl Render for Tile {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let menu = Menu::new().item(MenuItem::new("remove", "Remove"));
            PopoverMenu::new("context", menu)
                .anchor(skaera::Bounds::new(skaera::point(px(100.), px(100.)), size(px(44.), px(44.))))
                .expanding_context()
                .open(self.0)
        }
    }
    let (tile, window) = open(cx, 390., 600., |_, _| Tile(false));
    window.update(|_, cx| cx.set_animations_enabled(true));
    motion::freeze_clock(Some(motion::now()));
    for opening in [true, false] {
        window.update(|_, cx| tile.update(cx, |tile, cx| { tile.0 = opening; cx.notify(); }));
        window.run_until_parked();
        let surface = window.debug_bounds("context-surface").unwrap();
        if opening {
            assert_eq!(surface.size, size(px(2.), px(2.)));
            assert_eq!(surface.center(), skaera::point(px(122.), px(122.)));
        } else {
            assert!(surface.size.width > px(100.));
        }
        motion::advance(std::time::Duration::from_millis(320));
        window.update(|window, _| window.refresh());
        window.run_until_parked();
    }
    assert!(window.debug_bounds("context-surface").is_none());
    motion::freeze_clock(None);
}
