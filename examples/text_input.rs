//! Skaera's text fields, an `Entry` and a `PasswordEntry`, each showing a
//! `TextInput`: one line, a password, and several lines.
//!
//! Tab moves between them. Enter in either, or the button, shows what was
//! entered; Escape clears the field.
//!
//! `cargo run -p skaera-examples --example text_input`

use skaera::widgets::{Button, Entry, PasswordEntry, Style, TextInput, TextInputEvent};
use skaera::{
    App, Application, Bounds, Context, Entity, FocusHandle, Focusable, KeyBinding, SharedString,
    Subscription, Window, WindowBounds, WindowOptions, actions, div, prelude::*, px, size,
};

actions!(text_input_example, [FocusNext, FocusPrevious]);

struct Form {
    focus_handle: FocusHandle,
    name: Entity<TextInput>,
    password: Entity<TextInput>,
    notes: Entity<TextInput>,
    submitted: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl Form {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| TextInput::new("", "", cx));
        let password = cx.new(|cx| TextInput::new("", "", cx).secret());
        let notes = cx.new(|cx| TextInput::new("", "", cx).lines(3..=5));
        let subscriptions = [&name, &password]
            .into_iter()
            .map(|field| {
                cx.subscribe(field, |this, field, event, cx| match event {
                    TextInputEvent::Submitted => this.submit(cx),
                    TextInputEvent::Cancelled => {
                        field.update(cx, |field, cx| field.set_text("", cx));
                    }
                    TextInputEvent::Changed => {}
                })
            })
            .collect();
        window.focus(&name.focus_handle(cx));
        Self {
            focus_handle: cx.focus_handle(),
            name,
            password,
            notes,
            submitted: None,
            _subscriptions: subscriptions,
        }
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).text().to_string();
        let length = self.password.read(cx).text().chars().count();
        self.submitted = Some(format!("Name {name:?}, a password of {length} characters").into());
        cx.notify();
    }

    /// The keyboard to the field `by` after the one that has it.
    fn focus_beside(&self, by: usize, window: &mut Window, cx: &App) {
        let fields = [&self.name, &self.password, &self.notes].map(|field| field.focus_handle(cx));
        let at = fields.iter().position(|field| field.is_focused(window));
        window.focus(&fields[at.map_or(0, |at| (at + by) % fields.len())]);
    }
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        div()
            .track_focus(&self.focus_handle)
            .key_context("Form")
            .on_action(cx.listener(|this, _: &FocusNext, window, cx| {
                this.focus_beside(1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusPrevious, window, cx| {
                this.focus_beside(2, window, cx)
            }))
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .bg(style.main)
            .text_color(style.text)
            .text_size(px(15.))
            .child(
                div()
                    .w_full()
                    .max_w(px(360.))
                    .px(px(20.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .child(
                        Entry::new("name", self.name.clone())
                            .label("Name")
                            .build(&style, cx),
                    )
                    .child(
                        PasswordEntry::new("password", self.password.clone())
                            .label("Password")
                            .build(&style, window, cx),
                    )
                    .child(
                        Entry::new("notes", self.notes.clone())
                            .label("Notes")
                            .build(&style, cx),
                    ),
            )
            .child(
                Button::new("submit")
                    .label("Submit")
                    .primary()
                    .on_click(cx.listener(|this, _, _, cx| this.submit(cx)))
                    .build(&style),
            )
            .child(
                div()
                    .min_h(px(20.))
                    .max_w_full()
                    .px(px(20.))
                    .text_center()
                    .text_color(style.muted)
                    .children(self.submitted.clone()),
            )
    }
}

impl Focusable for Form {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn main() {
    skaera::sandbox::dispatch();
    env_logger::init();
    Application::new()
        .with_assets(skaera::widgets::icons::Assets)
        .run(|cx: &mut App| {
            skaera::widgets::init(cx, skaera::widgets::Desktop::read());
            cx.bind_keys([
                KeyBinding::new("tab", FocusNext, None),
                KeyBinding::new("shift-tab", FocusPrevious, None),
            ]);
            let bounds = Bounds::centered(None, size(px(480.), px(420.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |window, cx| cx.new(|cx| Form::new(window, cx)),
            )
            .unwrap();
            cx.activate(true);
        });
}
