//! Toasts and dialogs: a toast with a button and a progress line, an alert
//! with a tick box, and one whose action can't be taken back.
//!
//! `cargo run -p skaero-widgets --example dialogs`

// The macros generate `skaero::...` paths, as apps see them through the
// `skaero` crate; here they reach the core directly.
extern crate skaero_core as skaero;

use skaero::{
    App, Application, Bounds, Context, Entity, SharedString, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, size,
};
use std::time::Duration;
use skaero_widgets::dialog::Choice;
use skaero_widgets::motion::{self, Presence};
use skaero_widgets::{AlertDialog, Button, ButtonRole, Style, Toast, ToastOverlay, Toasts};

/// Which alert is open.
#[derive(Clone, Copy, PartialEq)]
enum Alert {
    Uninstall,
    Forget,
}

struct Example {
    toasts: Entity<Toasts>,
    alert: Option<Alert>,
    shown: Presence<Alert>,
    also_cache: bool,
    progress: f32,
}

impl Example {
    fn close(&mut self, cx: &mut Context<Self>) {
        self.alert = None;
        cx.notify();
    }

    fn answered(&mut self, id: &SharedString, cx: &mut Context<Self>) {
        let alert = self.alert.take();
        let said = match (alert, id.as_ref()) {
            (Some(Alert::Uninstall), "uninstall") if self.also_cache => {
                "Uninstalled, with its shader cache"
            }
            (Some(Alert::Uninstall), "uninstall") => "Uninstalled",
            (Some(Alert::Forget), "forget") => "Forgot the account",
            _ => "Cancelled",
        };
        self.toasts
            .update(cx, |toasts, cx| toasts.push(Toast::new(said).succeeded(), cx));
        cx.notify();
    }
}

impl Render for Example {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        if self.shown.sync(self.alert.as_ref(), motion::animate(cx)) {
            motion::next_frame(window);
        }
        let open = |alert: Alert| {
            cx.listener(move |this: &mut Example, _: &skaero::ClickEvent, _, cx| {
                this.alert = Some(alert);
                cx.notify();
            })
        };
        let copying = cx.listener(|this: &mut Example, _: &skaero::ClickEvent, _, cx| {
            this.progress = (this.progress + 0.2) % 1.;
            let toast = Toast::new("Copying 12 items to Games")
                .detail("Celeste, 1.2 GB of 4.1 GB")
                .progress(this.progress)
                .action("cancel-copy", "Cancel")
                .drain(true);
            this.toasts.update(cx, |toasts, cx| toasts.push(toast, cx));
        });
        let alert = self.shown.shown().map(|(alert, phase)| {
            let view = cx.entity().downgrade();
            let closing = view.clone();
            let ticking = view.clone();
            let dialog = match alert {
                Alert::Uninstall => AlertDialog::new("uninstall-alert", "Uninstall Celeste?")
                    .body("Its saves stay on this computer and in the cloud.")
                    .choice(Choice {
                        label: "Also remove its shader cache".into(),
                        detail: Some("412 MB more".into()),
                        on: self.also_cache,
                    })
                    .on_choice(move |on, _, cx| {
                        let on = *on;
                        ticking
                            .update(cx, |this, cx| {
                                this.also_cache = on;
                                cx.notify();
                            })
                            .ok();
                    })
                    .response("cancel", "Cancel", ButtonRole::Neutral)
                    .response("uninstall", "Uninstall", ButtonRole::Primary)
                    .default_response("uninstall"),
                Alert::Forget => AlertDialog::new("forget-alert", "Forget this account?")
                    .body("Its games leave the library until you sign in again.")
                    .response("cancel", "Cancel", ButtonRole::Neutral)
                    .response("forget", "Forget", ButtonRole::Destructive),
            };
            dialog
                .phase(phase)
                .on_response(move |id, _, cx| {
                    view.update(cx, |this, cx| this.answered(id, cx)).ok();
                })
                .on_close(move |_, cx| {
                    closing.update(cx, |this, cx| this.close(cx)).ok();
                })
        });
        div()
            .size_full()
            .relative()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .bg(style.main)
            .text_color(style.text)
            .font_family(style.font.clone())
            .text_size(px(14.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(12.))
                    .child(
                        Button::new("show-toast")
                            .label("Show a toast")
                            .on_click(copying)
                            .build(&style),
                    )
                    .child(
                        Button::new("show-alert")
                            .label("Ask to uninstall")
                            .on_click(open(Alert::Uninstall))
                            .build(&style),
                    )
                    .child(
                        Button::new("show-destructive")
                            .destructive()
                            .label("Ask to forget")
                            .on_click(open(Alert::Forget))
                            .build(&style),
                    ),
            )
            .child(
                div()
                    .text_color(style.muted)
                    .child("A toast stays while the pointer is on it."),
            )
            .child(ToastOverlay::new(&self.toasts).on_action({
                let toasts = self.toasts.clone();
                move |action, _, cx| {
                    let said = format!("Pressed {}", action.action);
                    toasts.update(cx, |toasts, cx| toasts.push(Toast::new(said), cx));
                }
            }))
            .children(alert)
    }
}

fn main() {
    Application::new()
        .with_assets(skaero_widgets::icons::Assets)
        .run(|cx: &mut App| {
            skaero_widgets::init(cx, skaero_widgets::Desktop::read());
            let bounds = Bounds::centered(None, size(px(720.), px(560.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        cx.observe_window_appearance(window, |_, window, cx| {
                            Style::follow_window(window, cx);
                        })
                        .detach();
                        Example {
                            toasts: cx.new(|_| Toasts::new(Duration::from_secs(6))),
                            alert: None,
                            shown: Presence::new(),
                            also_cache: false,
                            progress: 0.,
                        }
                    })
                },
            )
            .unwrap();
        });
}
