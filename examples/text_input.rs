//! A page of text fields: a line, a password, and several lines.
//!
//! Tab moves between them. Enter in the first two, or the button, shows what
//! was entered; Escape clears the field.
//!
//! `cargo run -p skaera-examples --example text_input`

use skaera::widgets::focus::Ring;
use skaera::widgets::{
    ButtonRow, EntryRow, Footnote, HeaderBar, PasswordEntryRow, PreferencesGroup, PreferencesPage,
    Style, TextInput, TextInputEvent,
};
use skaera::{
    App, Application, Bounds, Context, Entity, Focusable, KeyDownEvent, SharedString, Subscription,
    Window, WindowBounds, WindowOptions, div, prelude::*, px, size,
};

struct Form {
    name: Entity<TextInput>,
    password: Entity<TextInput>,
    notes: Entity<TextInput>,
    entered: Option<SharedString>,
    ring: Ring,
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
                    TextInputEvent::Submitted => this.show(cx),
                    TextInputEvent::Cancelled => {
                        field.update(cx, |field, cx| field.set_text("", cx));
                    }
                    TextInputEvent::Changed => {}
                })
            })
            .collect();
        window.focus(&name.focus_handle(cx));
        cx.observe_window_appearance(window, |_, window, cx| Style::follow_window(window, cx))
            .detach();
        Self {
            name,
            password,
            notes,
            entered: None,
            ring: Ring::default(),
            _subscriptions: subscriptions,
        }
    }

    fn show(&mut self, cx: &mut Context<Self>) {
        let name = self.name.read(cx).text().to_string();
        let length = self.password.read(cx).text().chars().count();
        self.entered = Some(format!("Name {name:?}, a password of {length} characters").into());
        cx.notify();
    }
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.ring.begin();
        let width = f32::from(window.viewport_size().width);
        let fields = PreferencesGroup::new()
            .row(
                EntryRow::new("name", self.name.clone())
                    .title("Name")
                    .focus_ring(&self.ring)
                    .build(&style, cx),
            )
            .row(
                PasswordEntryRow::new("password", self.password.clone())
                    .title("Password")
                    .focus_ring(&self.ring)
                    .build(&style, window, cx),
            )
            .row(
                EntryRow::new("notes", self.notes.clone())
                    .title("Notes")
                    .focus_ring(&self.ring)
                    .build(&style, cx),
            )
            .row(
                ButtonRow::new("show", "What was entered", "Show")
                    .on_click(cx.listener(|this, _, _, cx| this.show(cx)))
                    .build(&style),
            );
        let mut page = PreferencesPage::new("fields", width).group(fields);
        if let Some(entered) = &self.entered {
            page = page.footnote(Footnote::new(entered.clone()));
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(style.main)
            .text_color(style.text)
            .font_family(style.font.clone())
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "tab" {
                    match event.keystroke.modifiers.shift {
                        true => window.focus_prev(),
                        false => window.focus_next(),
                    }
                    cx.notify();
                }
            }))
            .child(HeaderBar::new("header").title("Text fields"))
            .child(div().flex_1().min_h_0().child(page.build(&style)))
            .child(self.ring.overlay(window.focus_visible(), cx.animations_enabled()))
    }
}

fn main() {
    skaera::sandbox::dispatch();
    env_logger::init();
    Application::new()
        .with_assets(skaera::widgets::icons::Assets)
        .run(|cx: &mut App| {
            skaera::widgets::init(cx, skaera::widgets::Desktop::read());
            let bounds = Bounds::centered(None, size(px(480.), px(560.)), cx);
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
