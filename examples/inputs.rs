//! Widget group d, inputs: entries (with a label, an error, disabled), a
//! password entry (its eye, and the Caps Lock warning), a search bar that
//! slides down on Ctrl+F or as you type, checks and radios on their own and
//! in rows, a link, spin buttons and a spin row, a scale with marks, an
//! expander row with a switch, and circular buttons.
//!
//! Narrow the window to a phone's width: fields and the scale take the width
//! they're given, rows keep their controls at their end. Tab goes everywhere,
//! with the focus ring. Turn off animations in the desktop's settings and the
//! search bar and expander open and close at once.
//!
//! `cargo run -p skaera-examples --example inputs`

use skaera::widgets::input::search;
use skaera::widgets::navigation::breakpoints::{self, Layout};
use skaera::widgets::{
    Adjustment, Button, ButtonSize, CheckButton, CheckRow, CheckState, Clamp, Entry, EntryRow,
    ExpanderRow, LinkButton, PasswordEntry, PasswordEntryRow, PreferencesGroup, RadioRow, Scale,
    SearchBar, SearchEntry, SpinButton, SpinRow, Style, TextInput, TextInputEvent, focus::Ring,
};
use skaera::{
    App, Application, Bounds, Context, Entity, FocusHandle, Focusable, FontWeight, KeyBinding,
    SharedString, Subscription, Window, WindowBounds, WindowOptions, actions, div, prelude::*, px,
    size,
};

actions!(inputs, [Find]);

struct Gallery {
    focus: FocusHandle,
    name: Entity<TextInput>,
    folder: Entity<TextInput>,
    password: Entity<TextInput>,
    search: Entity<TextInput>,
    note: Entity<TextInput>,
    about: Entity<TextInput>,
    fixed: Entity<TextInput>,
    passphrase: Entity<TextInput>,
    searching: bool,
    hidden: bool,
    folders_first: CheckState,
    window_choice: usize,
    downloads: f64,
    volume: f64,
    limit: bool,
    limit_open: bool,
    most: f64,
    said: SharedString,
    ring: Ring,
    keyboard: bool,
    _subscriptions: Vec<Subscription>,
}

impl Gallery {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus);
        let name = cx.new(|cx| TextInput::new("Pictures/2026", "Folder name", cx));
        let folder = cx.new(|cx| TextInput::new("~/Games", "", cx));
        let password = cx.new(|cx| TextInput::new("", "", cx).secret());
        let search = cx.new(|cx| TextInput::new("", "Search library", cx));
        let note = cx.new(|cx| TextInput::new("", "For example, -dx12", cx));
        let about =
            cx.new(|cx| TextInput::new("", "Anything to remember", cx).lines(3..=8));
        let fixed = cx.new(|cx| TextInput::new("Set by your administrator", "", cx));
        let passphrase = cx.new(|cx| TextInput::new("", "", cx).secret());
        let subscriptions = vec![
            cx.subscribe_in(&search, window, |this, field, event, window, cx| {
                // Escape empties the search, then closes it.
                if *event == TextInputEvent::Cancelled && search::escape(field, cx) {
                    this.searching = false;
                    window.focus(&this.focus);
                }
                cx.notify();
            }),
            cx.observe(&name, |_, _, cx| cx.notify()),
        ];
        Gallery {
            focus,
            name,
            folder,
            password,
            search,
            note,
            about,
            fixed,
            passphrase,
            searching: false,
            hidden: false,
            folders_first: CheckState::Mixed,
            window_choice: 0,
            downloads: 3.,
            volume: 0.62,
            limit: true,
            limit_open: true,
            most: 20.,
            said: "nothing yet".into(),
            ring: Ring::default(),
            keyboard: false,
            _subscriptions: subscriptions,
        }
    }

    /// Opens search with the caret in it, or (from inside it) closes it.
    fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if search::find_closes(&self.search, window, cx) {
            self.searching = false;
            self.search.update(cx, |field, cx| field.set_text("", cx));
            window.focus(&self.focus);
        } else {
            self.searching = true;
            window.focus(&self.search.read(cx).focus_handle(cx));
        }
        cx.notify();
    }
}

/// A small heading over a part of the gallery.
fn heading(text: &'static str, style: &Style) -> impl IntoElement {
    div()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(style.muted)
        .child(text)
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ring.begin();
        let style = cx.global::<Style>().clone();
        let width = breakpoints::available_width(window);
        let narrow = Layout::of(width) == Layout::Phone;
        let ring = self.ring.clone();
        let entity = cx.entity().downgrade();
        let set = move |change: fn(&mut Gallery, f64)| {
            let entity = entity.clone();
            move |value: &f64, _: &mut Window, cx: &mut App| {
                let value = *value;
                let _ = entity.update(cx, |this, cx| {
                    change(this, value);
                    cx.notify();
                });
            }
        };
        let switched = cx.entity().downgrade();
        let flag = move |change: fn(&mut Gallery, bool)| {
            let entity = switched.clone();
            move |on: &bool, _: &mut Window, cx: &mut App| {
                let on = *on;
                let _ = entity.update(cx, |this, cx| {
                    change(this, on);
                    cx.notify();
                });
            }
        };

        let name_error = self
            .name
            .read(cx)
            .text()
            .contains('/')
            .then_some("A name can't contain \"/\"");
        let entries = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(heading("Entries", &style))
            .child(
                Entry::new("name", self.name.clone())
                    .label("Folder name")
                    .error(name_error)
                    .focus_ring(&ring)
                    .build(&style, cx),
            )
            .child(
                Entry::new("folder", self.folder.clone())
                    .label("Install folder")
                    .suffix(
                        Button::new("browse")
                            .size(ButtonSize::Small)
                            .label("Browse")
                            .build(&style)
                            .h(px(28.)),
                    )
                    .focus_ring(&ring)
                    .build(&style, cx),
            )
            .child(
                Entry::new("disabled", self.fixed.clone())
                    .label("Disabled")
                    .disabled(true)
                    .build(&style, cx),
            )
            .child(
                PasswordEntry::new("password", self.password.clone())
                    .label("Password")
                    .focus_ring(&ring)
                    .build(&style, window, cx),
            );

        let checks = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(heading("Checks and radios", &style))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(20.))
                    .child(
                        CheckButton::new("folders-first", self.folders_first)
                            .label("Sort folders first")
                            .focus_ring(&ring)
                            .on_toggle(flag(|this, on| this.folders_first = on.into()))
                            .build(&style, cx),
                    )
                    .child(
                        CheckButton::new("off", false)
                            .label("Disabled")
                            .disabled(true)
                            .build(&style, cx),
                    ),
            )
            .child({
                let choices = ["The same window", "A new tab", "A new window"];
                let mut group = PreferencesGroup::new().heading("View").row(
                    CheckRow::new("hidden", "Show hidden files", self.hidden)
                        .subtitle("Names that start with a dot")
                        .focus_ring(&ring)
                        .on_toggle(flag(|this, on| this.hidden = on))
                        .build(&style, cx),
                );
                for (index, title) in choices.iter().enumerate() {
                    let choose = set(|this, index| this.window_choice = index as usize);
                    group = group.row(
                        RadioRow::new(
                            SharedString::from(format!("open-in-{index}")),
                            *title,
                            self.window_choice == index,
                            index + 1,
                            choices.len(),
                        )
                        .when(index == 2, |row| {
                            row.subtitle("Turned off by your administrator")
                                .disabled(true)
                        })
                        .focus_ring(&ring)
                        .on_activate(move |_, window, cx| choose(&(index as f64), window, cx))
                        .build(&style, cx),
                    );
                }
                group.build(&style)
            });

        let numbers = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(heading("Numbers", &style))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(16.))
                    .child(
                        SpinButton::new("downloads-spin", Adjustment::new(self.downloads, 1., 8.))
                            .label("Downloads")
                            .focus_ring(&ring)
                            .on_change(set(|this, value| this.downloads = value))
                            .build(&style, window, cx),
                    )
                    .child(
                        SpinButton::new("disabled-spin", Adjustment::new(3., 1., 8.))
                            .label("Disabled")
                            .disabled(true)
                            .build(&style, window, cx),
                    ),
            )
            .child(
                div().max_w(px(320.)).child(
                    Scale::new(
                        "volume",
                        Adjustment::new(self.volume, 0., 1.)
                            .step(0.01)
                            .page(0.1)
                            .digits(2),
                    )
                    .label("Volume")
                    .format(|value| format!("{}%", (value * 100.).round()).into())
                    .mark(0., Some("Quiet"))
                    .mark(0.5, Some("Medium"))
                    .mark(1., Some("Loud"))
                    .focus_ring(&ring)
                    .on_change(set(|this, value| this.volume = value))
                    .build(&style, window, cx),
                ),
            )
            .child(
                PreferencesGroup::new()
                    .heading("Downloads")
                    .row(
                        SpinRow::new(
                            "at-once",
                            "Downloads at once",
                            Adjustment::new(self.downloads, 1., 8.),
                        )
                        .subtitle("More is faster on a fast connection")
                        .focus_ring(&ring)
                        .on_change(set(|this, value| this.downloads = value))
                        .build(&style, window, cx),
                    )
                    .row({
                        let most = SpinRow::new(
                            "most",
                            "Most per second",
                            Adjustment::new(self.most, 1., 1000.),
                        )
                        .format(|value| format!("{value} MB/s").into())
                        .focus_ring(&ring)
                        .on_change(set(|this, value| this.most = value))
                        .build(&style, window, cx);
                        ExpanderRow::new("limit", "Limit download speed", self.limit_open)
                            .subtitle("While a game is running")
                            .switch(
                                self.limit,
                                flag(|this, on| {
                                    this.limit = on;
                                    this.limit_open = on;
                                }),
                            )
                            .focus_ring(&ring)
                            .on_expand(flag(|this, open| this.limit_open = open))
                            .row(most)
                            .build(&style, window, cx)
                    })
                    .row(
                        EntryRow::new("launch", self.note.clone())
                            .title("Launch options")
                            .focus_ring(&ring)
                            .build(&style, cx),
                    )
                    .row(
                        EntryRow::new("about", self.about.clone())
                            .title("Notes")
                            .focus_ring(&ring)
                            .build(&style, cx),
                    )
                    .row(
                        PasswordEntryRow::new("passphrase", self.passphrase.clone())
                            .title("Passphrase")
                            .focus_ring(&ring)
                            .build(&style, window, cx),
                    )
                    .build(&style),
            );

        let said = |text: &'static str| {
            let entity = cx.entity().downgrade();
            move |_: &skaera::ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = entity.update(cx, |this, cx| {
                    this.said = text.into();
                    cx.notify();
                });
            }
        };
        let buttons = div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(heading("Links and circular buttons", &style))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        LinkButton::new("store", "https://gnome.org", "Store page")
                            .focus_ring(&ring)
                            .build(&style, cx),
                    )
                    .child(
                        ring.control(
                            Button::new("previous")
                                .circular()
                                .icon("go-previous")
                                .label("Previous screenshot")
                                .on_click(said("Previous"))
                                .build(&style),
                            "previous".into(),
                            999.,
                            cx,
                        ),
                    )
                    .child(
                        ring.control(
                            Button::new("next")
                                .circular()
                                .icon("go-next")
                                .label("Next screenshot")
                                .on_click(said("Next"))
                                .build(&style),
                            "next".into(),
                            999.,
                            cx,
                        ),
                    )
                    .child(
                        ring.control(
                            Button::new("play")
                                .circular()
                                .primary()
                                .icon("go-next")
                                .label("Play")
                                .on_click(said("Play"))
                                .build(&style),
                            "play".into(),
                            999.,
                            cx,
                        ),
                    ),
            );

        let header = div()
            .h(px(56.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().pl(px(6.)).child("Inputs"))
            .child(
                ring.control(
                    Button::new("find")
                        .flat()
                        .size(ButtonSize::Icon)
                        .icon("system-search")
                        .label("Search")
                        .chosen(self.searching)
                        .on_click(cx.listener(|this, _, window, cx| this.find(window, cx)))
                        .build(&style),
                    "find".into(),
                    999.,
                    cx,
                ),
            );
        let bar = SearchBar::new("search-bar", self.searching)
            .inset(12.)
            .entry(
                SearchEntry::new("search", self.search.clone())
                    .focus_ring(&ring)
                    .build(&style, cx),
            );

        div()
            .id("gallery")
            .key_context("Gallery")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(style.main)
            .text_color(style.text)
            .font_family(style.font.clone())
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .on_action(cx.listener(|this, _: &Find, window, cx| this.find(window, cx)))
            .child(header)
            .child(bar)
            .child(
                div().id("page").flex_1().overflow_y_scroll().child(
                    Clamp::new().within(width).maximum_size(720.).child(
                        div()
                            .py(px(16.))
                            .px(px(if narrow { 12. } else { 20. }))
                            .flex()
                            .flex_col()
                            .gap(px(28.))
                            .child(entries)
                            .child(checks)
                            .child(numbers)
                            .child(buttons)
                            .child(
                                div()
                                    .text_color(style.muted)
                                    .child(format!("Last: {}", self.said)),
                            ),
                    ),
                ),
            )
            .on_key_down(
                cx.listener(|this, event: &skaera::KeyDownEvent, window, cx| {
                    let stroke = &event.keystroke;
                    if stroke.key == "tab" && !stroke.modifiers.control && !stroke.modifiers.alt {
                        if stroke.modifiers.shift {
                            window.focus_prev();
                        } else {
                            window.focus_next();
                        }
                    }
                    // Typing anywhere but a field starts a search.
                    if let Some(text) = search::typed(event, window) {
                        this.searching = true;
                        this.search.update(cx, |field, cx| field.set_text(text, cx));
                        window.focus(&this.search.read(cx).focus_handle(cx));
                        cx.stop_propagation();
                    }
                    if !this.keyboard {
                        this.keyboard = true;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                skaera::MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.keyboard = false;
                    cx.notify();
                }),
            )
            .child(self.ring.overlay(self.keyboard, cx.animations_enabled()))
    }
}

fn main() {
    skaera::sandbox::dispatch();
    Application::new()
        .with_assets(skaera::widgets::icons::Assets)
        .run(|cx: &mut App| {
            skaera::widgets::init(cx, skaera::widgets::Desktop::read());
            cx.bind_keys([KeyBinding::new("ctrl-f", Find, None)]);
            let bounds = Bounds::centered(None, size(px(900.), px(760.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(320.), px(420.))),
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        cx.observe_window_appearance(window, |_, window, cx| {
                            Style::follow_window(window, cx);
                        })
                        .detach();
                        Gallery::new(window, cx)
                    })
                },
            )
            .unwrap();
        });
}
