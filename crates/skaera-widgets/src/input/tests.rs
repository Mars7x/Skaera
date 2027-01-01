//! The input widgets' tests: layout, callbacks, keys, what screen readers
//! hear, motion, and a phone's width.

use super::*;
use crate::a11y_tests::{all, find, focused};
use crate::style::Style;
use crate::text_input::TextInput;
use crate::{Button, ButtonSize, EntryRow, PasswordEntryRow, PreferencesGroup};
use skaera::prelude::*;
use skaera::{
    Context, Entity, Focusable, Modifiers, Render, Role, TestAppContext, Toggled,
    Pixels, VisualTestContext, Window, div, point, px, size,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

fn style(cx: &mut TestAppContext, animations: bool) {
    cx.update(|cx| {
        cx.set_global(Style::for_scheme(
            "Inter".into(),
            false,
            crate::style::DEFAULT_ACCENT,
        ));
        cx.set_animations_enabled(animations);
    });
}

/// A window `width` points wide holding `view`.
fn open<V: Render + 'static>(
    cx: &mut TestAppContext,
    width: f32,
    animations: bool,
    view: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) -> (Entity<V>, &mut VisualTestContext) {
    style(cx, animations);
    let (view, window) = cx.add_window_view(view);
    window.simulate_resize(size(px(width), px(1100.)));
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

/// Draws again, as the next frame would.
fn redraw(window: &mut VisualTestContext) {
    window.update(|window, _| window.refresh());
    window.run_until_parked();
}

/// Moves the keyboard focus on, Tab by Tab, to the node with `role` called
/// `label`.
fn focus_on(window: &mut VisualTestContext, role: Role, label: &str) {
    for _ in 0..40 {
        if focused(window) == Some((role, label.to_owned())) {
            return;
        }
        window.update(|window, _| window.focus_next());
        window.run_until_parked();
    }
    panic!("no {role:?} called {label:?} to focus");
}

/// Every control a test reads, and what each was told.
struct Form {
    folder: Entity<TextInput>,
    password: Entity<TextInput>,
    search: Entity<TextInput>,
    note: Entity<TextInput>,
    secret_row: Entity<TextInput>,
    folder_error: Option<&'static str>,
    disabled_entry: bool,
    hidden_files: CheckState,
    window_choice: usize,
    downloads: f64,
    volume: f64,
    expanded: bool,
    limit: bool,
    heard: Rc<RefCell<Vec<String>>>,
}

impl Form {
    fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Form {
            folder: cx.new(|cx| TextInput::new("~/Games", "Folder", cx)),
            password: cx.new(|cx| TextInput::new("", "Password", cx).secret()),
            search: cx.new(|cx| TextInput::new("", "Search library", cx)),
            note: cx.new(|cx| TextInput::new("", "Note", cx)),
            secret_row: cx.new(|cx| TextInput::new("", "Passphrase", cx).secret()),
            folder_error: None,
            disabled_entry: false,
            hidden_files: CheckState::Unchecked,
            window_choice: 0,
            downloads: 3.,
            volume: 0.5,
            expanded: false,
            limit: true,
            heard: Rc::default(),
        }
    }
}

/// A handler setting part of the form from a number.
fn setter(
    cx: &Context<Form>,
    change: fn(&mut Form, f64),
) -> impl Fn(&f64, &mut Window, &mut skaera::App) + Clone + 'static {
    let view = cx.entity().downgrade();
    move |value, _, cx| {
        let value = *value;
        view.update(cx, |form, cx| {
            change(form, value);
            cx.notify();
        })
        .ok();
    }
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let entry = Entry::new("folder", self.folder.clone())
            .label("Install folder")
            .error(self.folder_error)
            .disabled(self.disabled_entry)
            .build(&style, cx);
        let password = PasswordEntry::new("password", self.password.clone())
            .label("Password")
            .build(&style, window, cx);
        let search = SearchEntry::new("form-search", self.search.clone())
            .status("2 games", false)
            .build(&style, cx);
        let windows = ["The same window", "A new tab", "A new window"];
        let radios: Vec<_> = windows
            .iter()
            .enumerate()
            .map(|(index, title)| {
                let choose = setter(cx, |form, index| form.window_choice = index as usize);
                RadioRow::new(
                    format!("window-{index}"),
                    *title,
                    self.window_choice == index,
                    index + 1,
                    windows.len(),
                )
                .disabled(index == 2)
                .on_activate(move |_, window, cx| choose(&(index as f64), window, cx))
                .build(&style, cx)
            })
            .collect();
        let toggled = setter(cx, |form, on| form.hidden_files = (on > 0.).into());
        let checks = PreferencesGroup::new()
            .heading("View")
            .row(
                CheckRow::new("hidden", "Show hidden files", self.hidden_files)
                    .subtitle("Names that start with a dot")
                    .on_toggle(move |on, window, cx| toggled(&f64::from(u8::from(*on)), window, cx))
                    .build(&style, cx),
            )
            .rows(radios)
            .build(&style);
        let expand = setter(cx, |form, open| form.expanded = open > 0.);
        let limit = setter(cx, |form, on| form.limit = on > 0.);
        let expander = ExpanderRow::new("speed", "Limit download speed", self.expanded)
            .subtitle("While a game is running")
            .switch(self.limit, move |on, window, cx| {
                limit(&f64::from(u8::from(*on)), window, cx)
            })
            .on_expand(move |open, window, cx| expand(&f64::from(u8::from(*open)), window, cx))
            .row(
                div()
                    .debug_selector(|| "speed-inner".into())
                    .h(px(52.))
                    .child("Most per second"),
            )
            .build(&style, window, cx);
        let spin = SpinRow::new(
            "downloads",
            "Downloads at once",
            Adjustment::new(self.downloads, 1., 8.).page(4.),
        )
        .subtitle("More is faster on a fast connection")
        .on_change(setter(cx, |form, value| form.downloads = value))
        .build(&style, window, cx);
        let rows = PreferencesGroup::new()
            .row(expander)
            .row(spin)
            .row(
                EntryRow::new("note", self.note.clone())
                    .title("Note")
                    .build(&style, cx),
            )
            .row(
                PasswordEntryRow::new("passphrase", self.secret_row.clone())
                    .title("Passphrase")
                    .build(&style, window, cx),
            )
            .build(&style);
        let heard = self.heard.clone();
        let mixed = CheckButton::new("all", CheckState::Mixed)
            .label("Select all")
            .on_toggle(move |on, _, _| heard.borrow_mut().push(format!("all {on}")))
            .build(&style, cx);
        let scale = Scale::new(
            "volume",
            Adjustment::new(self.volume, 0., 1.)
                .step(0.25)
                .page(0.25)
                .digits(2),
        )
        .label("Volume")
        .format(|value| format!("{}%", (value * 100.).round()).into())
        .mark(0.5, Some("Medium"))
        .on_change(setter(cx, |form, value| form.volume = value))
        .build(&style, window, cx);
        let heard = self.heard.clone();
        div()
            .w_full()
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(search)
            .child(entry)
            .child(password)
            .child(mixed)
            .child(
                LinkButton::new("store", "https://example.com/store", "Store page")
                    .build(&style, cx),
            )
            .child(div().w(px(200.)).child(scale))
            .child(
                Button::new("next")
                    .circular()
                    .size(ButtonSize::Small)
                    .icon("go-next")
                    .label("Next screenshot")
                    .on_click(move |_, _, _| heard.borrow_mut().push("next".into()))
                    .build(&style)
                    .debug_selector(|| "next".into()),
            )
            .child(
                Button::new("play")
                    .circular()
                    .primary()
                    .icon("go-next")
                    .label("Play")
                    .build(&style)
                    .debug_selector(|| "play".into()),
            )
            .child(checks)
            .child(rows)
    }
}

fn form(
    cx: &mut TestAppContext,
    width: f32,
    animations: bool,
) -> (Entity<Form>, &mut VisualTestContext) {
    open(cx, width, animations, Form::new)
}

// Entry and PasswordEntry.

#[skaera::test]
fn an_entry_puts_its_label_above_and_names_its_field(cx: &mut TestAppContext) {
    let (view, window) = form(cx, 600., false);
    let field = window.debug_bounds("folder-field").unwrap();
    let whole = window.debug_bounds("folder").unwrap();
    assert_eq!(field.size.height, px(36.));
    assert!(
        field.top() > whole.top() + px(10.),
        "the label sits above the field"
    );
    let nodes = window.a11y_tree();
    let input = find(&nodes, Role::TextInput, "Install folder");
    assert_eq!(input.value(), Some("~/Games"));
    assert!(input.invalid().is_none());
    // A press on the frame puts the caret in the field.
    click(window, "folder-field");
    assert_eq!(
        focused(window),
        Some((Role::TextInput, "Install folder".into()))
    );
    // An error rings it and is its description.
    view.update(window, |form, cx| {
        form.folder_error = Some("A name can't contain \"/\"");
        cx.notify();
    });
    window.run_until_parked();
    let nodes = window.a11y_tree();
    let input = find(&nodes, Role::TextInput, "Install folder");
    assert_eq!(input.description(), Some("A name can't contain \"/\""));
    assert!(input.invalid().is_some());
    // It's said as it comes, too.
    let error = find(&nodes, Role::Alert, "A name can't contain \"/\"");
    assert_eq!(error.live(), Some(skaera::Live::Assertive));
}

#[skaera::test]
fn an_entry_is_a_tab_stop_until_its_disabled(cx: &mut TestAppContext) {
    let (view, window) = form(cx, 600., false);
    focus_on(window, Role::TextInput, "Install folder");
    view.update(window, |form, cx| {
        form.disabled_entry = true;
        cx.notify();
    });
    window.update(|window, _| window.blur());
    window.run_until_parked();
    // Its text is drawn, but the field is out of the tree and the Tab
    // order.
    assert!(
        window
            .a11y_tree()
            .iter()
            .all(|node| node.label() != Some("Install folder"))
    );
    for _ in 0..30 {
        window.update(|window, _| window.focus_next());
        window.run_until_parked();
        assert_ne!(
            focused(window),
            Some((Role::TextInput, "Install folder".into()))
        );
    }
}

#[skaera::test]
fn a_password_entry_shows_and_hides_and_warns_of_caps_lock(cx: &mut TestAppContext) {
    let (view, window) = form(cx, 600., false);
    window.update(|window, cx| {
        let field = view.read(cx).password.clone();
        field.update(cx, |field, cx| field.set_text("harbour", cx));
        window.focus(&field.read(cx).focus_handle(cx));
    });
    window.run_until_parked();
    let nodes = window.a11y_tree();
    let field = find(&nodes, Role::PasswordInput, "Password");
    assert_eq!(field.value(), Some("•••••••"));
    assert!(field.description().is_none());
    let eye = find(&nodes, Role::Button, "Show password");
    assert_eq!(eye.toggled(), Some(Toggled::False));
    click(window, "password-reveal");
    assert!(view.read_with(window, |form, cx| form.password.read(cx).is_revealed()));
    let nodes = window.a11y_tree();
    assert_eq!(
        find(&nodes, Role::Button, "Hide password").toggled(),
        Some(Toggled::True)
    );
    // The caret stays in the field.
    assert_eq!(
        focused(window),
        Some((Role::PasswordInput, "Password".into()))
    );
    // Caps Lock warns while the field has the keyboard.
    window.simulate_capslock_change(true);
    window.run_until_parked();
    let nodes = window.a11y_tree();
    assert_eq!(
        find(&nodes, Role::PasswordInput, "Password").description(),
        Some(entry::CAPS_LOCK)
    );
    window.simulate_capslock_change(false);
    window.run_until_parked();
    let nodes = window.a11y_tree();
    assert!(
        find(&nodes, Role::PasswordInput, "Password")
            .description()
            .is_none()
    );
}

#[skaera::test]
fn entry_rows_name_their_fields_and_the_password_row_has_an_eye(cx: &mut TestAppContext) {
    let (_, window) = form(cx, 600., false);
    let nodes = window.a11y_tree();
    find(&nodes, Role::Group, "Note");
    find(&nodes, Role::TextInput, "Note");
    find(&nodes, Role::PasswordInput, "Passphrase");
    assert_eq!(
        all(&nodes, Role::Button)
            .iter()
            .filter(|node| node.label() == Some("Show password"))
            .count(),
        2
    );
    // The eye isn't a Tab stop: Tab goes from the field to what's next.
    focus_on(window, Role::PasswordInput, "Passphrase");
    window.update(|window, _| window.focus_next());
    assert_ne!(
        focused(window),
        Some((Role::Button, "Show password".into()))
    );
}

// SearchEntry and SearchBar.

/// A library that starts a search as typing starts, as Cubby's does.
struct Library {
    focus: skaera::FocusHandle,
    search: Entity<TextInput>,
    open: bool,
    query: String,
    other: Entity<TextInput>,
    _subscription: skaera::Subscription,
}

impl Library {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextInput::new("", "Search library", cx));
        let other = cx.new(|cx| TextInput::new("", "Other", cx));
        let subscription = cx.subscribe_in(&search, window, |library, field, event, window, cx| {
            match event {
                crate::TextInputEvent::Changed => library.query = field.read(cx).text().to_owned(),
                crate::TextInputEvent::Cancelled => {
                    if search::escape(field, cx) {
                        library.open = false;
                        window.focus(&library.focus);
                    }
                }
                crate::TextInputEvent::Submitted => {}
            }
            cx.notify();
        });
        let focus = cx.focus_handle();
        window.focus(&focus);
        Library {
            focus,
            search,
            open: false,
            query: String::new(),
            other,
            _subscription: subscription,
        }
    }
}

impl Render for Library {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        div()
            .id("library")
            .key_context("Library")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .on_key_down(cx.listener(|library, event, window, cx| {
                if let Some(text) = search::typed(event, window) {
                    library.open = true;
                    let field = library.search.clone();
                    field.update(cx, |field, cx| field.set_text(text, cx));
                    window.focus(&field.read(cx).focus_handle(cx));
                    cx.stop_propagation();
                }
            }))
            .child(
                SearchBar::new("bar", self.open)
                    .entry(SearchEntry::new("search", self.search.clone()).build(&style, cx)),
            )
            .child(div().h(px(36.)).child(self.other.clone()))
    }
}

#[skaera::test]
fn typing_opens_search_and_escape_empties_then_closes_it(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 600., false, Library::new);
    assert!(
        window.debug_bounds("search-field").is_none(),
        "closed, it draws nothing"
    );
    window.simulate_keystrokes("l->l");
    view.read_with(window, |library, _| {
        assert!(library.open);
        assert_eq!(library.query, "l");
    });
    assert_eq!(
        window.debug_bounds("bar").unwrap().size.height,
        px(search::BAR_HEIGHT)
    );
    let nodes = window.a11y_tree();
    let field = find(&nodes, Role::SearchInput, "Search library");
    assert_eq!(field.value(), Some("l"));
    // Typing in the field is the field's, not another search.
    window.simulate_input("a");
    view.read_with(window, |library, _| assert_eq!(library.query, "la"));
    // Escape empties it, then closes it.
    window.simulate_keystrokes("escape");
    view.read_with(window, |library, _| {
        assert!(library.open);
        assert_eq!(library.query, "");
    });
    window.simulate_keystrokes("escape");
    view.read_with(window, |library, _| assert!(!library.open));
    window.run_until_parked();
    assert!(window.debug_bounds("search-field").is_none());
}

#[skaera::test]
fn typing_in_another_field_starts_no_search(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 600., false, Library::new);
    window.update(|window, cx| {
        let other = view.read(cx).other.clone();
        window.focus(&other.read(cx).focus_handle(cx));
    });
    window.run_until_parked();
    window.simulate_input("x");
    window.simulate_keystrokes("ctrl-a");
    view.read_with(window, |library, cx| {
        assert!(!library.open);
        assert_eq!(library.other.read(cx).text(), "x");
    });
}

#[skaera::test]
fn ctrl_f_closes_search_only_from_its_field(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 600., false, Library::new);
    let search = view.read_with(window, |library, _| library.search.clone());
    window.update(|window, cx| assert!(!search::find_closes(&search, window, cx)));
    window.update(|window, cx| window.focus(&search.read(cx).focus_handle(cx)));
    window.run_until_parked();
    window.update(|window, cx| assert!(search::find_closes(&search, window, cx)));
}

#[skaera::test]
fn a_search_entry_is_a_search_field_with_its_status(cx: &mut TestAppContext) {
    let (_, window) = form(cx, 600., false);
    let nodes = window.a11y_tree();
    let field = find(&nodes, Role::SearchInput, "Search library");
    assert_eq!(field.description(), Some("2 games"));
}

// CheckButton, CheckRow and RadioRow.

#[skaera::test]
fn checks_and_radios_say_how_they_stand(cx: &mut TestAppContext) {
    let (view, window) = form(cx, 600., false);
    let nodes = window.a11y_tree();
    let hidden = find(&nodes, Role::CheckBox, "Show hidden files");
    assert_eq!(hidden.toggled(), Some(Toggled::False));
    assert_eq!(hidden.description(), Some("Names that start with a dot"));
    assert_eq!(
        find(&nodes, Role::CheckBox, "Select all").toggled(),
        Some(Toggled::Mixed)
    );
    assert_eq!(all(&nodes, Role::RadioButton).len(), 3);
    let first = find(&nodes, Role::RadioButton, "The same window");
    assert_eq!(first.toggled(), Some(Toggled::True));
    assert_eq!(
        (first.position_in_set(), first.size_of_set()),
        (Some(1), Some(3))
    );
    assert!(find(&nodes, Role::RadioButton, "A new window").is_disabled());
    // The whole row toggles.
    click(window, "hidden");
    view.read_with(window, |form, _| {
        assert_eq!(form.hidden_files, CheckState::Checked)
    });
    click(window, "window-1");
    view.read_with(window, |form, _| assert_eq!(form.window_choice, 1));
    // A disabled one doesn't.
    click(window, "window-2");
    view.read_with(window, |form, _| assert_eq!(form.window_choice, 1));
    // Toggling a mixed check ticks it.
    click(window, "all");
    view.read_with(window, |form, _| {
        assert_eq!(form.heard.borrow().as_slice(), ["all true"])
    });
}

/// In a sidebar sliding out, which moves as it was first drawn, ticks that
/// faded in were missing until it stopped.
#[skaera::test]
fn a_tick_is_there_when_first_drawn_and_fades_in_when_ticked(cx: &mut TestAppContext) {
    struct Ticks(CheckState);
    impl Render for Ticks {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            CheckButton::new("tick", self.0).label("Home").build(&style, cx)
        }
    }
    style(cx, true);
    let before = crate::motion::frames_requested();
    let (view, window) = cx.add_window_view(|_, _| Ticks(CheckState::Checked));
    window.run_until_parked();
    assert_eq!(crate::motion::frames_requested(), before, "simply ticked");
    for state in [CheckState::Unchecked, CheckState::Checked] {
        view.update(window, |view, cx| {
            view.0 = state;
            cx.notify();
        });
        window.run_until_parked();
    }
    assert!(crate::motion::frames_requested() > before, "ticked, it fades in");
}

#[skaera::test]
fn the_keyboard_toggles_checks_and_moves_between_radios(cx: &mut TestAppContext) {
    let (view, window) = form(cx, 600., false);
    focus_on(window, Role::CheckBox, "Show hidden files");
    window.simulate_keystrokes("space");
    view.read_with(window, |form, _| {
        assert_eq!(form.hidden_files, CheckState::Checked)
    });
    window.simulate_keystrokes("enter");
    view.read_with(window, |form, _| {
        assert_eq!(form.hidden_files, CheckState::Unchecked)
    });
    focus_on(window, Role::RadioButton, "The same window");
    window.simulate_keystrokes("down");
    assert_eq!(
        focused(window),
        Some((Role::RadioButton, "A new tab".into()))
    );
    window.simulate_keystrokes("space");
    view.read_with(window, |form, _| assert_eq!(form.window_choice, 1));
    window.simulate_keystrokes("up");
    assert_eq!(
        focused(window),
        Some((Role::RadioButton, "The same window".into()))
    );
    // Within the group, not round it: down to the last (disabled, but in
    // the group), and down from there goes on to what's below the group.
    window.simulate_keystrokes("down");
    window.simulate_keystrokes("down");
    assert_eq!(
        focused(window),
        Some((Role::RadioButton, "A new window".into()))
    );
    window.simulate_keystrokes("space");
    view.read_with(window, |form, _| assert_eq!(form.window_choice, 1));
    window.simulate_keystrokes("down");
    assert_ne!(
        focused(window),
        Some((Role::RadioButton, "A new window".into())),
        "past the group's end the arrow moved on"
    );
}

#[skaera::test]
fn a_check_is_its_box_and_label_and_a_row_a_rows_height(cx: &mut TestAppContext) {
    let (_, window) = form(cx, 600., false);
    let all = window.debug_bounds("all").unwrap();
    assert_eq!(all.size.height, px(check::SIZE));
    assert!(
        all.size.width > px(check::SIZE + 40.),
        "its label follows the box"
    );
    assert!(window.debug_bounds("window-0").unwrap().size.height >= px(60.));
}

// LinkButton.

#[skaera::test]
fn a_link_opens_through_the_portal(cx: &mut TestAppContext) {
    let (_, window) = form(cx, 600., false);
    let nodes = window.a11y_tree();
    let link = find(&nodes, Role::Link, "Store page");
    assert_eq!(link.value(), Some("https://example.com/store"));
    click(window, "store");
    assert_eq!(
        window.opened_url().as_deref(),
        Some("https://example.com/store")
    );
    focus_on(window, Role::Link, "Store page");
    window.simulate_keystrokes("enter");
    assert_eq!(
        window.opened_url().as_deref(),
        Some("https://example.com/store")
    );
}

// SpinButton and SpinRow.

#[skaera::test]
fn a_spin_button_steps_with_its_buttons_and_stops_at_its_limits(cx: &mut TestAppContext) {
    let (view, window) = form(cx, 600., false);
    let nodes = window.a11y_tree();
    let spin = find(&nodes, Role::SpinButton, "Downloads at once");
    assert_eq!(spin.numeric_value(), Some(3.));
    assert_eq!(spin.min_numeric_value(), Some(1.));
    assert_eq!(spin.max_numeric_value(), Some(8.));
    assert_eq!(spin.numeric_value_step(), Some(1.));
    assert_eq!(spin.value(), Some("3"));
    assert_eq!(
        spin.description(),
        Some("More is faster on a fast connection")
    );
    click(window, "downloads-spin-up");
    view.read_with(window, |form, _| assert_eq!(form.downloads, 4.));
    for _ in 0..4 {
        click(window, "downloads-spin-down");
    }
    view.read_with(window, |form, _| assert_eq!(form.downloads, 1.));
    let nodes = window.a11y_tree();
    assert!(find(&nodes, Role::Button, "Decrease").is_disabled());
    // Minus, the number and plus, in a pill.
    let pill = window.debug_bounds("downloads-spin").unwrap();
    assert_eq!(pill.size.height, px(36.));
    let minus = window.debug_bounds("downloads-spin-down").unwrap();
    let plus = window.debug_bounds("downloads-spin-up").unwrap();
    assert!(minus.right() + px(40.) <= plus.left());
}

#[skaera::test]
fn a_spin_button_takes_keys_typing_and_the_wheel(cx: &mut TestAppContext) {
    let (view, window) = form(cx, 600., false);
    focus_on(window, Role::SpinButton, "Downloads at once");
    window.simulate_keystrokes("up");
    view.read_with(window, |form, _| assert_eq!(form.downloads, 4.));
    window.simulate_keystrokes("pagedown");
    view.read_with(window, |form, _| assert_eq!(form.downloads, 1.));
    window.simulate_keystrokes("end");
    view.read_with(window, |form, _| assert_eq!(form.downloads, 8.));
    // Typing a number sets it on Enter, kept in range.
    window.simulate_keystrokes("1 2 enter");
    view.read_with(window, |form, _| assert_eq!(form.downloads, 8.));
    window.simulate_keystrokes("5 enter");
    view.read_with(window, |form, _| assert_eq!(form.downloads, 5.));
    // Escape leaves it as it was.
    window.simulate_keystrokes("2 escape");
    view.read_with(window, |form, _| assert_eq!(form.downloads, 5.));
    // The wheel steps it, now it has the keyboard.
    let at = window.debug_bounds("downloads-spin").unwrap().center();
    window.simulate_event(skaera::ScrollWheelEvent {
        position: at,
        delta: skaera::ScrollDelta::Lines(point(0., 1.)),
        ..Default::default()
    });
    window.run_until_parked();
    view.read_with(window, |form, _| assert_eq!(form.downloads, 6.));
}

/// A number typed is set on leaving, as on Enter; Enter on what isn't a
/// number keeps it, marked invalid, and leaving puts the value back.
#[skaera::test]
fn a_spin_button_sets_what_was_typed_on_leaving(cx: &mut TestAppContext) {
    let (view, window) = form(cx, 600., false);
    focus_on(window, Role::SpinButton, "Downloads at once");
    window.simulate_keystrokes("6");
    window.update(|window, _| window.blur());
    window.run_until_parked();
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    view.read_with(window, |form, _| assert_eq!(form.downloads, 6.));
    focus_on(window, Role::SpinButton, "Downloads at once");
    window.simulate_keystrokes("- . enter");
    let nodes = window.a11y_tree();
    assert!(find(&nodes, Role::SpinButton, "Downloads at once").invalid().is_some());
    view.read_with(window, |form, _| assert_eq!(form.downloads, 6.));
    window.update(|window, _| window.blur());
    window.run_until_parked();
    window.update(|window, _| window.refresh());
    window.run_until_parked();
    view.read_with(window, |form, _| assert_eq!(form.downloads, 6.));
    let nodes = window.a11y_tree();
    let spin = find(&nodes, Role::SpinButton, "Downloads at once");
    assert!(spin.invalid().is_none());
    assert_eq!(spin.value(), Some("6"));
}

/// A step goes on from the number being typed, not the one before it.
#[skaera::test]
fn a_spin_button_steps_from_what_was_typed(cx: &mut TestAppContext) {
    let (view, window) = form(cx, 600., false);
    focus_on(window, Role::SpinButton, "Downloads at once");
    window.simulate_keystrokes("6 up");
    view.read_with(window, |form, _| assert_eq!(form.downloads, 7.));
    window.simulate_keystrokes("2");
    click(window, "downloads-spin-up");
    view.read_with(window, |form, _| assert_eq!(form.downloads, 3.));
}

#[skaera::test]
fn the_wheel_leaves_a_spin_button_without_the_keyboard_alone(cx: &mut TestAppContext) {
    let (view, window) = form(cx, 600., false);
    let at = window.debug_bounds("downloads-spin").unwrap().center();
    window.simulate_event(skaera::ScrollWheelEvent {
        position: at,
        delta: skaera::ScrollDelta::Lines(point(0., 1.)),
        ..Default::default()
    });
    window.run_until_parked();
    view.read_with(window, |form, _| assert_eq!(form.downloads, 3.));
}

#[test]
fn an_adjustment_keeps_to_its_range_steps_and_places() {
    let adjustment = Adjustment::new(0.5, 0., 1.).step(0.25).page(0.5).digits(2);
    assert_eq!(adjustment.moved(1.), 1.);
    assert_eq!(adjustment.clamp(0.333), 0.33);
    assert_eq!(adjustment.at_fraction(0.6), 0.5);
    assert_eq!(adjustment.at_fraction(0.65), 0.75);
    assert_eq!(adjustment.for_key("pageup", false), Some(1.));
    assert_eq!(adjustment.for_key("right", false), None);
    assert_eq!(adjustment.for_key("right", true), Some(0.75));
    assert_eq!(adjustment.format(0.5), "0.50");
    assert_eq!(adjustment.fraction(), 0.5);
}

// Scale.

/// A finger along a scale sets it; one that goes down the page leaves it be.
#[skaera::test]
fn a_finger_slides_a_scale(cx: &mut TestAppContext) {
    use skaera::{ScrollDelta, ScrollWheelEvent, TouchPhase};
    let (view, window) = form(cx, 600., false);
    let track = window.debug_bounds("volume").unwrap();
    let from = point(track.center().x, track.top() + px(scale::HEIGHT / 2.));
    let finger = |window: &mut VisualTestContext, touch_phase, x, y| {
        window.simulate_event(ScrollWheelEvent {
            position: from,
            delta: ScrollDelta::Pixels(point(x, y)),
            modifiers: Modifiers::default(),
            touch_phase,
        });
        // As a touchscreen's scroll does, so that what goes by under it doesn't light.
        if touch_phase == TouchPhase::Moved {
            window.simulate_event(skaera::MouseExitEvent {
                position: from,
                pressed_button: None,
                modifiers: Modifiers::default(),
            });
        }
        window.run_until_parked();
    };
    window.simulate_mouse_move(from, None, Modifiers::default());
    finger(window, TouchPhase::Started, px(0.), px(0.));
    finger(window, TouchPhase::Moved, px(0.), px(20.));
    finger(window, TouchPhase::Moved, track.size.width / 2., px(0.));
    view.read_with(window, |form, _| assert_eq!(form.volume, 0.5));
    assert!(!window.update(|w, _| w.handles_slide(from)));
    finger(window, TouchPhase::Ended, px(0.), px(0.));
    finger(window, TouchPhase::Started, px(0.), px(0.));
    finger(window, TouchPhase::Moved, track.size.width / 4., px(2.));
    view.read_with(window, |form, _| assert_eq!(form.volume, 0.75));
    assert!(window.update(|w, _| w.handles_slide(from)));
    finger(window, TouchPhase::Moved, track.size.width / 4., px(0.));
    finger(window, TouchPhase::Ended, px(0.), px(0.));
    view.read_with(window, |form, _| assert_eq!(form.volume, 1.));
    assert!(!window.update(|w, _| w.handles_slide(from)));
}

/// Held, the track thickens and the fill springs to where it's pressed. Pulled past its end it
/// stretches that way, and let go it all springs back.
#[skaera::test]
fn a_scale_stretches_as_its_pulled(cx: &mut TestAppContext) {
    use crate::motion::{advance, freeze_clock, now};
    let (_, window) = form(cx, 600., false);
    window.update(|_, cx| cx.set_animations_enabled(true));
    freeze_clock(Some(now()));
    let frames = |window: &mut VisualTestContext, count: usize| {
        for _ in 0..count {
            advance(std::time::Duration::from_millis(16));
            window.update(|window, _| window.refresh());
            window.run_until_parked();
        }
    };
    frames(window, 2);
    let track = window.debug_bounds("volume").unwrap();
    let fill = |window: &mut VisualTestContext| window.debug_bounds("volume-fill").unwrap().size;
    let rest = fill(window);
    assert_eq!((rest.width, rest.height), (track.size.width / 2., px(scale::TRACK)));
    let at = point(track.right(), track.top() + px(scale::HEIGHT / 2.));
    window.simulate_mouse_down(at - point(px(1.), px(0.)), skaera::MouseButton::Left, Modifiers::default());
    window.run_until_parked();
    frames(window, 2);
    let going = fill(window);
    assert!(going.width > rest.width && going.width < track.size.width, "{going:?}");
    assert!(going.height > rest.height, "{going:?}");
    frames(window, 40);
    let held = fill(window);
    assert!((held.width - track.size.width).abs() < px(0.5), "{held:?}");
    assert!(held.height > rest.height + px(5.) && held.height <= px(scale::HEIGHT), "{held:?}");
    // What's under it stays where it was.
    assert_eq!(window.debug_bounds("volume").unwrap(), track);
    let far = at + point(px(90.), px(0.));
    window.simulate_mouse_move(far, Some(skaera::MouseButton::Left), Modifiers::default());
    window.run_until_parked();
    frames(window, 40);
    let pulled = fill(window);
    assert!(pulled.width > held.width + px(12.) && pulled.width < held.width + px(26.), "{pulled:?}");
    assert!(pulled.height < held.height, "{pulled:?}");
    assert_eq!(window.debug_bounds("volume").unwrap(), track);
    window.simulate_mouse_up(far, skaera::MouseButton::Left, Modifiers::default());
    window.run_until_parked();
    frames(window, 60);
    let back = fill(window);
    assert_eq!((back.width, back.height), (track.size.width, rest.height));
    freeze_clock(None);
}

#[skaera::test]
fn a_scale_is_set_by_a_press_a_drag_and_the_keys(cx: &mut TestAppContext) {
    let (view, window) = form(cx, 600., false);
    let nodes = window.a11y_tree();
    let slider = find(&nodes, Role::Slider, "Volume");
    assert_eq!(slider.numeric_value(), Some(0.5));
    assert_eq!(slider.value(), Some("50%"));
    let track = window.debug_bounds("volume").unwrap();
    let y = track.top() + px(scale::HEIGHT / 2.);
    // A press three quarters along sets it there.
    let at = point(track.left() + track.size.width * 0.75, y);
    window.simulate_mouse_down(at, skaera::MouseButton::Left, Modifiers::default());
    window.run_until_parked();
    view.read_with(window, |form, _| assert_eq!(form.volume, 0.75));
    // A drag carries on setting it, past the end too.
    let past = point(track.right() + px(40.), y);
    window.simulate_mouse_move(past, Some(skaera::MouseButton::Left), Modifiers::default());
    window.run_until_parked();
    view.read_with(window, |form, _| assert_eq!(form.volume, 1.));
    window.simulate_mouse_up(past, skaera::MouseButton::Left, Modifiers::default());
    window.run_until_parked();
    // Let go, moving the pointer leaves it be.
    window.simulate_mouse_move(at, None, Modifiers::default());
    window.run_until_parked();
    view.read_with(window, |form, _| assert_eq!(form.volume, 1.));
    // The keys, now it has the keyboard.
    assert_eq!(focused(window), Some((Role::Slider, "Volume".into())));
    window.simulate_keystrokes("left");
    view.read_with(window, |form, _| assert_eq!(form.volume, 0.75));
    window.simulate_keystrokes("home");
    view.read_with(window, |form, _| assert_eq!(form.volume, 0.));
    window.simulate_keystrokes("pageup");
    view.read_with(window, |form, _| assert_eq!(form.volume, 0.25));
}

/// An arrow at a scale's or a number's end changes nothing, and the focus
/// ring is told, to move a little that way.
#[skaera::test]
fn an_arrow_at_a_values_end_says_so(cx: &mut TestAppContext) {
    let (view, window) = form(cx, 600., false);
    let press = |window: &mut VisualTestContext, keys: &str| {
        window.update(|window, _| window.take_focus_stopped());
        window.simulate_keystrokes(keys);
        window.update(|window, _| window.take_focus_stopped())
    };
    let track = window.debug_bounds("volume").unwrap();
    let start = point(track.left(), track.top() + px(scale::HEIGHT / 2.));
    window.simulate_click(start, Modifiers::default());
    window.simulate_keystrokes("home");
    assert_eq!(press(window, "right"), None, "it moved");
    window.simulate_keystrokes("end");
    assert_eq!(press(window, "right"), Some(skaera::FocusDirection::Right));
    view.read_with(window, |form, _| assert_eq!(form.volume, 1.));
    let spin = window.debug_bounds("downloads-spin").unwrap();
    window.simulate_click(spin.center(), Modifiers::default());
    window.simulate_keystrokes("end");
    assert_eq!(press(window, "down"), None, "it moved");
    window.simulate_keystrokes("end");
    assert_eq!(press(window, "up"), Some(skaera::FocusDirection::Up));
    view.read_with(window, |form, _| assert_eq!(form.downloads, 8.));
}

#[skaera::test]
fn links_and_controls_keep_the_arrow(cx: &mut TestAppContext) {
    let (_, window) = form(cx, 600., false);
    window.simulate_window_hover(true);
    let over = |window: &mut VisualTestContext, selector: &'static str| {
        let at = window.debug_bounds(selector).unwrap().center();
        window.simulate_mouse_move(at, None, Modifiers::default());
        window.run_until_parked();
        window.cursor_style()
    };
    for control in ["volume", "speed-header", "all"] {
        assert_eq!(
            over(window, control),
            skaera::CursorStyle::Arrow,
            "{control}"
        );
    }
    assert_eq!(over(window, "store"), skaera::CursorStyle::Arrow);
}

// ExpanderRow.

#[skaera::test]
fn an_expander_row_opens_and_its_switch_holds_it_shut(cx: &mut TestAppContext) {
    let (view, window) = form(cx, 600., false);
    assert!(window.debug_bounds("speed-inner").is_none());
    let nodes = window.a11y_tree();
    let header = find(&nodes, Role::Button, "Limit download speed");
    assert_eq!(header.is_expanded(), Some(false));
    assert_eq!(header.description(), Some("While a game is running"));
    find(&nodes, Role::Switch, "Limit download speed");
    click(window, "speed-header");
    view.read_with(window, |form, _| assert!(form.expanded));
    // With animations off, its rows are there at once.
    assert!(window.debug_bounds("speed-inner").is_some());
    assert_eq!(
        find(&window.a11y_tree(), Role::Button, "Limit download speed").is_expanded(),
        Some(true)
    );
    // From the keyboard.
    focus_on(window, Role::Button, "Limit download speed");
    window.simulate_keystrokes("space");
    view.read_with(window, |form, _| assert!(!form.expanded));
    window.simulate_keystrokes("enter");
    view.read_with(window, |form, _| assert!(form.expanded));
    // Its switch off, the rows go, and the header doesn't open them.
    click(window, "speed-switch");
    view.read_with(window, |form, _| assert!(!form.limit));
    assert!(window.debug_bounds("speed-inner").is_none());
    let nodes = window.a11y_tree();
    let header = find(&nodes, Role::Button, "Limit download speed");
    assert_eq!(header.is_expanded(), Some(false));
    assert!(header.is_disabled());
}

#[skaera::test]
fn an_expander_row_slides_open(cx: &mut TestAppContext) {
    crate::motion::freeze_clock(Some(std::time::Instant::now()));
    let (view, window) = form(cx, 600., true);
    view.update(window, |form, cx| {
        form.expanded = true;
        cx.notify();
    });
    window.run_until_parked();
    // The first frame measures the rows; the next grows toward them.
    crate::motion::advance(Duration::from_millis(60));
    redraw(window);
    let header = window.debug_bounds("speed-header").unwrap();
    let opened = window.debug_bounds("speed").unwrap().size.height - header.size.height;
    assert!(opened > px(0.) && opened < px(52.), "part open: {opened:?}");
    crate::motion::advance(Duration::from_millis(1000));
    redraw(window);
    let opened = window.debug_bounds("speed").unwrap().size.height - header.size.height;
    assert!(opened >= px(52.), "open: {opened:?}");
    crate::motion::freeze_clock(None);
}

// Button's circular style.

#[skaera::test]
fn a_circular_button_is_a_flat_circle_its_label_its_tooltip(cx: &mut TestAppContext) {
    let (view, window) = form(cx, 600., false);
    assert_eq!(
        window.debug_bounds("next").unwrap().size,
        size(px(34.), px(34.))
    );
    assert_eq!(
        window.debug_bounds("play").unwrap().size,
        size(px(40.), px(40.))
    );
    // Its label is its tooltip, once the pointer rests on it.
    let at = window.debug_bounds("next").unwrap().center();
    window.simulate_mouse_move(at + point(px(1.), px(0.)), None, Modifiers::default());
    window.run_until_parked();
    window
        .executor()
        .advance_clock(crate::feedback::tooltip::DELAY * 2);
    window.run_until_parked();
    find(&window.a11y_tree(), Role::Tooltip, "Next screenshot");
    let nodes = window.a11y_tree();
    find(&nodes, Role::Button, "Next screenshot");
    click(window, "next");
    view.read_with(window, |form, _| {
        assert_eq!(form.heard.borrow().as_slice(), ["next"])
    });
}

// A phone's width.

#[skaera::test]
fn inputs_fit_a_phone(cx: &mut TestAppContext) {
    let (_, window) = form(cx, 360., false);
    for selector in [
        "folder-field",
        "password-field",
        "form-search-field",
        "downloads-spin",
        "window-0",
        "speed-header",
        "passphrase-field",
    ] {
        let bounds = window.debug_bounds(selector).unwrap();
        assert!(
            bounds.right() <= px(360.),
            "{selector} runs off a phone: {bounds:?}"
        );
    }
}

/// A check box lands half a pixel down beside a label (or in a dialog
/// sliding into place); it's drawn on whole pixels all the same, so its
/// edge is one sharp row top and bottom alike.
struct HalfPixelCheck;

impl Render for HalfPixelCheck {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        div().pt(px(16.3)).pl(px(16.3)).child(
            CheckButton::new("half", CheckState::Unchecked)
                .label("Also remove its files")
                .build(&style, cx),
        )
    }
}

#[skaera::test]
fn a_check_box_half_a_pixel_off_is_drawn_on_whole_pixels(cx: &mut TestAppContext) {
    let (_, window) = open(cx, 400., false, |_, _| HalfPixelCheck);
    let check = window.debug_bounds("half-box").unwrap();
    let scale = window.update(|window, _| window.scale_factor());
    let whole = |v: Pixels| {
        let device = f32::from(v) * scale;
        (device - device.round()).abs() < 0.001
    };
    assert!(whole(check.origin.x) && whole(check.origin.y), "{check:?}");
}

/// A search waits for a pause in typing, then runs once; emptying the
/// field runs it at once.
#[skaera::test]
fn a_search_waits_for_a_pause_in_typing(cx: &mut TestAppContext) {
    struct Searching {
        field: Entity<crate::TextInput>,
        delay: super::SearchDelay,
        searched: Vec<String>,
        _changes: skaera::Subscription,
    }
    impl Render for Searching {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(300.)).h(px(36.)).child(self.field.clone())
        }
    }
    let (view, window) = cx.add_window_view(|_, cx| {
        let field = cx.new(|cx| crate::TextInput::new("", "Search", cx));
        let changes = cx.subscribe(&field, |view: &mut Searching, field, event, cx| {
            if matches!(event, crate::TextInputEvent::Changed) {
                view.delay.changed(&field, cx, |view, cx| {
                    let text = view.field.read(cx).text().to_string();
                    view.searched.push(text);
                });
            }
        });
        Searching {
            field,
            delay: super::SearchDelay::default(),
            searched: Vec::new(),
            _changes: changes,
        }
    });
    let field = view.read_with(window, |view, _| view.field.clone());
    window.update(|window, cx| window.focus(&field.read(cx).focus_handle(cx)));
    window.run_until_parked();
    let searched = |window: &mut VisualTestContext| view.read_with(window, |view, _| view.searched.clone());
    window.simulate_input("c");
    window.executor().advance_clock(std::time::Duration::from_millis(100));
    window.simulate_input("e");
    window.executor().advance_clock(std::time::Duration::from_millis(100));
    window.run_until_parked();
    assert!(searched(window).is_empty(), "still typing");
    window.executor().advance_clock(super::search::SEARCH_DELAY);
    window.run_until_parked();
    assert_eq!(searched(window), ["ce"]);
    window.update(|_, cx| field.update(cx, |field, cx| field.clear(cx)));
    window.run_until_parked();
    assert_eq!(searched(window), ["ce", ""]);
}

/// A text field and a number field, sharing the window's ring.
struct Ringed {
    ring: crate::focus::Ring,
    text: Entity<TextInput>,
}

impl Render for Ringed {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.ring.begin();
        let text = Entry::new("text", self.text.clone())
            .focus_ring(&self.ring)
            .build(&style, cx);
        let number = SpinButton::new("number", Adjustment::new(1., 0., 9.))
            .focus_ring(&self.ring);
        div().size_full().child(text).child(number)
    }
}

/// The ring follows the field, including when the height limits its corners.
#[skaera::test]
fn a_fields_ring_has_its_corners(cx: &mut TestAppContext) {
    let (view, window) = open(cx, 400., false, |_, cx| Ringed {
        ring: Default::default(),
        text: cx.new(|cx| TextInput::new("10:00", "", cx)),
    });
    use crate::style::radius;
    for (field, corners) in [("text-field", radius::FIELD), ("number", radius::BUTTON)] {
        click(window, field);
        redraw(window);
        let size = window.debug_bounds(field).unwrap().size;
        let limit = f32::from(size.height.min(size.width)) / 2.;
        view.read_with(window, |view, _| {
            assert_eq!(view.ring.corners(), Some(corners.min(limit)));
        });
    }
}

#[skaera::test]
fn text_password_and_search_fields_paint_twelve_point_corners(cx: &mut TestAppContext) {
    let (_, window) = form(cx, 600., false);
    for id in ["folder-field", "password-field", "form-search-field"] {
        let bounds = window.debug_bounds(id).unwrap();
        window.update(|window, _| {
            let scale = window.scale_factor();
            let frame = bounds.scale(scale);
            assert!(window.rendered_scene().quads().iter().any(|q| {
                q.bounds == frame && (q.corner_radii.top_left.0 / scale - 12.).abs() < 0.01
            }), "{id} should paint the field radius");
        });
    }
}

/// A flat check: as wide as it's given, a tick at its end only while on.
#[skaera::test]
fn a_flat_check_toggles_from_anywhere_along_it(cx: &mut TestAppContext) {
    struct Flat(bool);
    impl Render for Flat {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let toggle = cx.listener(|flat: &mut Flat, &on: &bool, _, cx| {
                flat.0 = on;
                cx.notify();
            });
            div().w(px(240.)).child(
                CheckButton::new("home", self.0)
                    .label("Home")
                    .flat(skaera::red(), 44.)
                    .on_toggle(toggle)
                    .build(&style, cx),
            )
        }
    }
    cx.update(|cx| {
        cx.set_global(Style::for_scheme("Inter".into(), true, crate::style::DEFAULT_ACCENT));
        cx.set_animations_enabled(false);
    });
    let (flat, window) = cx.add_window_view(|_, _| Flat(true));
    let row = window.debug_bounds("home").unwrap();
    assert_eq!(row.size.width, px(240.));
    for on in [false, true] {
        window.simulate_click(skaera::point(row.right() - px(4.), row.center().y), Default::default());
        flat.read_with(window, |flat, _| assert_eq!(flat.0, on));
        window.run_until_parked();
    }
}

/// Drawn over the page (as a search field is while its bar opens), text is
/// laid in lines as tall as it would be in its place: it sat lower there,
/// then jumped up as the bar came to rest.
#[skaera::test]
fn text_drawn_over_the_page_keeps_its_line_height(cx: &mut TestAppContext) {
    use skaera::{Context, Pixels, Render, canvas, deferred, div, prelude::*};
    use std::{cell::Cell, rc::Rc};
    struct Both([Rc<Cell<Pixels>>; 2]);
    impl Render for Both {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let [here, over] = self.0.clone().map(|seen| {
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| seen.set(window.line_height()),
                )
                .size(px(10.))
            });
            div()
                .text_size(px(14.))
                .line_height(px(20.))
                .child(here)
                .child(deferred(div().child(over)))
        }
    }
    let seen = [Rc::default(), Rc::default()];
    let (_, window) = cx.add_window_view(|_, _| Both(seen.clone()));
    window.run_until_parked();
    assert_eq!(seen.map(|seen| seen.get()), [px(20.), px(20.)]);
}

#[skaera::test]
fn a_closing_top_search_reuses_the_keyboard_slide_and_releases_its_editor(cx: &mut TestAppContext) {
    use crate::motion;
    struct Page(bool);
    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let room = motion::Room::default();
            div().size_full().flex().flex_col().child(
                SearchBar::new("bar", self.0).making_room(&room)
                    .entry(div().debug_selector(|| "editor".into()).size_full()),
            )
        }
    }
    motion::freeze_clock(Some(motion::now()));
    let (page, window) = open(cx, 390., true, |_, _| Page(true));
    window.simulate_typing_on_screen();
    window.simulate_keyboard(px(300.), size(px(390.), px(540.)));
    window.run_until_parked();
    assert!(!window.simulate_keyboard_slide(None));
    page.update(window, |page, cx| {
        page.0 = false;
        cx.notify();
    });
    window.run_until_parked();
    assert!(window.simulate_keyboard_slide(None));
    assert!(window.debug_bounds("editor").is_some());
    motion::advance(Duration::from_millis(160));
    redraw(window);
    assert!(window.debug_bounds("editor").is_none());
    assert!(window.debug_bounds("bar").is_some());
    page.update(window, |page, cx| {
        page.0 = true;
        cx.notify();
    });
    window.run_until_parked();
    assert!(window.debug_bounds("editor").is_some());
    assert!(!window.simulate_keyboard_slide(None));
    motion::freeze_clock(None);
}
