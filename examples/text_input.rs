//! Skaera's text fields, an `Entry` and a `PasswordEntry`, each showing a
//! `TextInput`.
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
    submitted: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl Form {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| TextInput::new("", "", cx));
        let password = cx.new(|cx| TextInput::new("", "", cx).secret());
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

    fn focus_other(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let next = if self.name.focus_handle(cx).is_focused(window) {
            &self.password
        } else {
            &self.name
        };
        window.focus(&next.focus_handle(cx));
    }
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        div()
            .track_focus(&self.focus_handle)
            .key_context("Form")
            .on_action(cx.listener(|this, _: &FocusNext, window, cx| this.focus_other(window, cx)))
            .on_action(cx.listener(|this, _: &FocusPrevious, window, cx| {
                this.focus_other(window, cx)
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
            let bounds = Bounds::centered(None, size(px(480.), px(320.)), cx);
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
