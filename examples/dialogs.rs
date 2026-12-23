//! Toasts and dialogs: a toast with a button and a progress line; a form
//! dialog with Cancel and Rename in its header; an alert whose action can't
//! be taken back; a file conflict comparing two files, with a tick box; and
//! the keyboard shortcuts dialog (Ctrl+? opens it too). Narrow the window
//! to a phone's width and the form and shortcuts become bottom sheets.
//!
//! `cargo run -p skaera-examples --example dialogs`

use skaera::widgets::dialog::Choice;
use skaera::widgets::motion::{self, Presence};
use skaera::widgets::{
    AlertDialog, Button, ComparedFile, Dialog, Entry, ResponseAppearance, ShortcutsDialog,
    ShortcutsItem, ShortcutsSection, Style, TextInput, Toast, ToastOverlay, Toasts,
};
use skaera::{
    App, Application, Bounds, Context, Entity, Focusable, KeyBinding, SharedString, Window,
    WindowBounds, WindowOptions, actions, div, prelude::*, px, size,
};
use std::time::Duration;

actions!(dialogs_example, [ShowShortcuts]);

/// Which dialog is open.
#[derive(Clone, Copy, PartialEq)]
enum Open {
    Rename,
    EmptyTrash,
    Conflict,
    Shortcuts,
}

struct Example {
    toasts: Entity<Toasts>,
    open: Option<Open>,
    shown: Presence<Open>,
    name: Entity<TextInput>,
    same_for_all: bool,
    progress: f32,
}

/// The names already in the folder: Rename waits while the name is one.
const TAKEN: [&str; 2] = ["aurora-01.jpg", "reine-sunset.jpg"];

fn sections() -> Vec<ShortcutsSection> {
    vec![
        ShortcutsSection::new("Navigation")
            .item(ShortcutsItem::new("Back", "Alt+Left"))
            .item(ShortcutsItem::new("Forward", "Alt+Right"))
            .item(ShortcutsItem::new("Parent folder", "Alt+Up"))
            .item(ShortcutsItem::new("Type a location", "Ctrl+L")),
        ShortcutsSection::new("Files")
            .item(ShortcutsItem::new("New folder", "Ctrl+Shift+N"))
            .item(ShortcutsItem::new("Rename", "Ctrl+R"))
            .item(ShortcutsItem::new("Move to Trash", "Delete"))
            .item(ShortcutsItem::new("Properties", "Alt+Enter")),
        ShortcutsSection::new("View")
            .item(ShortcutsItem::new("Show hidden files", "Ctrl+H"))
            .item(ShortcutsItem::new("Search", "Ctrl+F"))
            .item(ShortcutsItem::new("Zoom in", "Ctrl+Plus").or("Ctrl+scroll up"))
            .item(ShortcutsItem::new("Zoom out", "Ctrl+Minus")),
        ShortcutsSection::new("General")
            .item(ShortcutsItem::new("New window", "Ctrl+N"))
            .item(ShortcutsItem::new("Preferences", "Ctrl+,"))
            .item(ShortcutsItem::new("Keyboard shortcuts", "Ctrl+?"))
            .item(ShortcutsItem::new("Quit", "Ctrl+Q")),
    ]
}

impl Example {
    fn close(&mut self, cx: &mut Context<Self>) {
        self.open = None;
        cx.notify();
    }

    fn said(&mut self, said: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.open = None;
        let said = said.into();
        self.toasts.update(cx, |toasts, cx| {
            toasts.push(Toast::new(said).succeeded(), cx)
        });
        cx.notify();
    }

    fn show(&mut self, open: Open, window: &mut Window, cx: &mut Context<Self>) {
        self.open = Some(open);
        if open == Open::Rename {
            self.name
                .update(cx, |name, cx| name.set_text("harbour-dawn.jpg", cx));
            let focus = self.name.read(cx).focus_handle(cx);
            window.focus(&focus);
        }
        cx.notify();
    }
}

impl Render for Example {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        if self.shown.sync(self.open.as_ref(), motion::animate(cx)) {
            motion::next_frame(window);
        }
        let copying = cx.listener(|this: &mut Example, _: &skaera::ClickEvent, _, cx| {
            this.progress = (this.progress + 0.2) % 1.;
            let toast = Toast::new("Copying 12 items to Games")
                .detail("Celeste, 1.2 GB of 4.1 GB")
                .progress(this.progress)
                .action("cancel-copy", "Cancel")
                .drain(true);
            this.toasts.update(cx, |toasts, cx| toasts.push(toast, cx));
        });
        let name = self.name.read(cx).text().trim().to_owned();
        let taken = TAKEN.contains(&name.as_str());
        let shown = self.shown.shown().map(|(open, phase)| (*open, phase));
        let dialog = shown.map(|(open, phase)| {
            let view = cx.entity().downgrade();
            let closing = view.clone();
            match open {
                Open::Rename => {
                    let renaming = view;
                    let field = Entry::new("rename-name", self.name.clone())
                        .error(taken.then_some("A file with this name is already here"))
                        .build(&style, cx);
                    Dialog::new("rename")
                        .title("Rename File")
                        .cancel("Cancel")
                        .action("rename-action", "Rename", ResponseAppearance::Suggested)
                        .action_enabled(!taken && !name.is_empty())
                        .phase(phase)
                        .on_action(move |_, cx| {
                            renaming
                                .update(cx, |this, cx| this.said("Renamed", cx))
                                .ok();
                        })
                        .on_close(move |_, cx| {
                            closing.update(cx, |this, cx| this.close(cx)).ok();
                        })
                        .child(field)
                        .into_any_element()
                }
                Open::EmptyTrash => AlertDialog::new("empty-trash", "Empty Trash?")
                    .icon("dialog-warning")
                    .body("12 items will be deleted for good. This can't be undone.")
                    .response("cancel", "Cancel", ResponseAppearance::Default)
                    .response("empty", "Empty Trash", ResponseAppearance::Destructive)
                    .phase(phase)
                    .on_response(move |id, _, cx| {
                        let said = if id == "empty" {
                            "Emptied the Trash"
                        } else {
                            "Kept"
                        };
                        view.update(cx, |this, cx| this.said(said, cx)).ok();
                    })
                    .on_close(move |_, cx| {
                        closing.update(cx, |this, cx| this.close(cx)).ok();
                    })
                    .into_any_element(),
                Open::Conflict => {
                    let ticking = view.clone();
                    AlertDialog::new("conflict", "Replace \u{201c}harbour-dawn.jpg\u{201d}?")
                        .body("A file with this name is already in Lofoten trip.")
                        .compare(
                            ComparedFile::new("Already there", "4.1 MB", "Today, 08:14")
                                .icon("image-x-generic"),
                            ComparedFile::new("Pasting, newer", "4.3 MB", "Yesterday, 19:02")
                                .icon("image-x-generic")
                                .newer(true),
                        )
                        .choice(Choice {
                            label: "Do the same for the other 2 files".into(),
                            detail: None,
                            on: self.same_for_all,
                        })
                        .on_choice(move |on, _, cx| {
                            let on = *on;
                            ticking
                                .update(cx, |this, cx| {
                                    this.same_for_all = on;
                                    cx.notify();
                                })
                                .ok();
                        })
                        .response("skip", "Skip", ResponseAppearance::Default)
                        .response("keep", "Keep Both", ResponseAppearance::Default)
                        .response("replace", "Replace", ResponseAppearance::Suggested)
                        .default_response("replace")
                        .phase(phase)
                        .on_response(move |id, _, cx| {
                            let said = match id.as_ref() {
                                "replace" => "Replaced",
                                "keep" => {
                                    "Kept both, the copy as \u{201c}harbour-dawn (2).jpg\u{201d}"
                                }
                                _ => "Skipped",
                            };
                            view.update(cx, |this, cx| this.said(said, cx)).ok();
                        })
                        .on_close(move |_, cx| {
                            closing.update(cx, |this, cx| this.close(cx)).ok();
                        })
                        .into_any_element()
                }
                Open::Shortcuts => ShortcutsDialog::new("shortcuts")
                    .sections(sections())
                    .phase(phase)
                    .on_close(move |_, cx| {
                        closing.update(cx, |this, cx| this.close(cx)).ok();
                    })
                    .into_any_element(),
            }
        });
        let open = |open: Open| {
            cx.listener(
                move |this: &mut Example, _: &skaera::ClickEvent, window, cx| {
                    this.show(open, window, cx)
                },
            )
        };
        let button = |id: &'static str, label: &'static str| Button::new(id).label(label);
        div()
            .size_full()
            .relative()
            .key_context("DialogsExample")
            .on_action(cx.listener(|this, _: &ShowShortcuts, window, cx| {
                this.show(Open::Shortcuts, window, cx)
            }))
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
                        button("show-toast", "Show a toast")
                            .on_click(copying)
                            .build(&style),
                    )
                    .child(
                        button("show-rename", "Rename a file")
                            .on_click(open(Open::Rename))
                            .build(&style),
                    )
                    .child(
                        button("show-empty", "Empty the Trash")
                            .destructive()
                            .on_click(open(Open::EmptyTrash))
                            .build(&style),
                    )
                    .child(
                        button("show-conflict", "Paste over a file")
                            .on_click(open(Open::Conflict))
                            .build(&style),
                    )
                    .child(
                        button("show-shortcuts", "Keyboard shortcuts")
                            .on_click(open(Open::Shortcuts))
                            .build(&style),
                    ),
            )
            .child(div().text_color(style.muted).child(
                "Rename waits while the name is taken: try aurora-01.jpg. Ctrl+? shows the shortcuts.",
            ))
            .child(ToastOverlay::new(&self.toasts).on_action({
                let toasts = self.toasts.clone();
                move |action, _, cx| {
                    let said = format!("Pressed {}", action.action);
                    toasts.update(cx, |toasts, cx| toasts.push(Toast::new(said), cx));
                }
            }))
            .children(dialog)
    }
}

fn main() {
    skaera::sandbox::dispatch();
    Application::new()
        .with_assets(skaera::widgets::icons::Assets)
        .run(|cx: &mut App| {
            skaera::widgets::init(cx, skaera::widgets::Desktop::read());
            // Ctrl+?, which arrives as Ctrl+Shift+/ on most layouts.
            cx.bind_keys([
                KeyBinding::new("ctrl-?", ShowShortcuts, Some("DialogsExample")),
                KeyBinding::new("ctrl-shift-/", ShowShortcuts, Some("DialogsExample")),
            ]);
            let bounds = Bounds::centered(None, size(px(900.), px(640.)), cx);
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
                            open: None,
                            shown: Presence::new(),
                            name: cx.new(|cx| {
                                TextInput::new("harbour-dawn.jpg", "Name", cx)
                                    .label("Name")
                                    .pass_enter_and_escape()
                            }),
                            same_for_all: false,
                            progress: 0.,
                        }
                    })
                },
            )
            .unwrap();
        });
}
