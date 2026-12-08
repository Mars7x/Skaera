//! Preferences: a page of groups holding each kind of row, and a dialog of
//! pages with their list down its side (a sheet with tabs, in a narrow
//! window).
//!
//! `cargo run -p skaero-widgets --example preferences`

// The macros generate `skaero::...` paths, as apps see them through the
// `skaero` crate; here they reach the core directly.
extern crate skaero_core as skaero;

use skaero::{
    App, Application, Bounds, Context, Entity, Pixels, SharedString, TextInput, Window,
    WindowBounds, WindowOptions, div, prelude::*, px, size,
};
use skaero_widgets::motion::{self, Presence};
use skaero_widgets::preferences::PageTab;
use skaero_widgets::{
    ActionRow, ButtonRole, ButtonRow, ComboRow, EntryRow, Footnote, PreferencesDialog,
    PreferencesGroup, PreferencesPage, Style, SwitchRow,
};

/// The speed limits the chooser goes through, as a menu would offer them.
const LIMITS: [&str; 4] = ["No limit", "5 MB/s", "10 MB/s", "25 MB/s"];

struct Example {
    overlay: bool,
    gamemode: bool,
    limit: usize,
    said: SharedString,
    arguments: Entity<TextInput>,
    dialog: bool,
    shown: Presence<()>,
    page: usize,
}

impl Example {
    fn say(&mut self, said: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.said = said.into();
        cx.notify();
    }
}

impl Render for Example {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        if self.shown.sync(self.dialog.then_some(()).as_ref(), motion::animate(cx)) {
            motion::next_frame(window);
        }
        let width = f32::from(window.viewport_size().width);
        let view = cx.entity().downgrade();
        let switch = |id: &'static str, title: &'static str, detail: &'static str, on: bool| {
            let view = view.clone();
            SwitchRow::new(id, title, on)
                .subtitle(detail)
                .on_toggle(move |&on, _, cx| {
                    view.update(cx, |this, cx| {
                        match id {
                            "overlay" => this.overlay = on,
                            _ => this.gamemode = on,
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .build(&style)
        };
        // A menu is the app's own: this one just moves on to the next
        // limit, and says where its menu would have opened.
        let opened = cx.listener(|this, bounds: &Bounds<Pixels>, _, cx| {
            this.limit = (this.limit + 1) % LIMITS.len();
            let at = format!("A menu would open at {:?}", bounds.origin);
            this.say(at, cx);
        });
        let page = PreferencesPage::new("preferences", width)
            .group(
                PreferencesGroup::new()
                    .heading("New games start with")
                    .row(switch("overlay", "Frame rate overlay", "MangoHud", self.overlay))
                    .row(switch(
                        "gamemode",
                        "Full speed while playing",
                        "GameMode",
                        self.gamemode,
                    )),
            )
            .group(
                PreferencesGroup::new()
                    .heading("Games")
                    .description("Where games go, and how fast they come")
                    .row(ActionRow::new("Install new games to").value("~/Games").build(&style))
                    .row(
                        ComboRow::new("speed-limit", "Download speed", LIMITS[self.limit])
                            .subtitle("For installs and updates")
                            .on_open(opened)
                            .build(&style),
                    )
                    .row(
                        ButtonRow::new("open-dialog", "Every setting", "Open")
                            .subtitle("The dialog, with its pages down its side")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.dialog = true;
                                this.page = 0;
                                cx.notify();
                            }))
                            .build(&style),
                    ),
            )
            .group(
                PreferencesGroup::new()
                    .heading("Launch options")
                    .row(
                        EntryRow::new("arguments", self.arguments.clone())
                            .subtitle("Added to the game's command line when it starts.")
                            .build(&style, cx),
                    )
                    .row(
                        ActionRow::new("Store page")
                            .subtitle("Opens in a click")
                            .on_click(cx.listener(|this, _, _, cx| this.say("Clicked Store page", cx)))
                            .build(&style),
                    )
                    .row(
                        ButtonRow::new("forget", "Forget this computer", "Forget")
                            .role(ButtonRole::Destructive)
                            .on_click(cx.listener(|this, _, _, cx| this.say("Clicked Forget", cx)))
                            .build(&style),
                    ),
            )
            .footnote(Footnote::new(self.said.clone()))
            .build(&style);

        let dialog = self.shown.shown().map(|(_, phase)| {
            let pages = [
                ("general", "General", "view-refresh"),
                ("games", "Games", "input-gaming"),
                ("warnings", "Warnings", "dialog-warning"),
            ];
            let content = div()
                .id("dialog-page")
                .size_full()
                .overflow_y_scroll()
                .px(px(20.))
                .pb(px(20.))
                .child(
                    PreferencesGroup::new()
                        .heading(pages[self.page].1)
                        .row(switch("overlay", "Frame rate overlay", "MangoHud", self.overlay))
                        .row(ActionRow::new("Shown page").value(pages[self.page].1).build(&style))
                        .build(&style),
                );
            PreferencesDialog::new("settings", "Settings")
                .pages(pages.map(|(id, title, icon)| PageTab::new(id, title, icon)))
                .shown(self.page)
                .sheet(width < 500.)
                .phase(phase)
                .content(content)
                .on_page(cx.listener(|this, page: &usize, _, cx| {
                    this.page = *page;
                    cx.notify();
                }))
                .on_close({
                    let view = view.clone();
                    move |_, cx| {
                        view.update(cx, |this, cx| {
                            this.dialog = false;
                            cx.notify();
                        })
                        .ok();
                    }
                })
        });

        div()
            .size_full()
            .relative()
            .bg(style.main)
            .text_color(style.text)
            .font_family(style.font.clone())
            .text_size(px(14.))
            .child(page)
            .children(dialog)
    }
}

fn main() {
    Application::new()
        .with_assets(skaero_widgets::icons::Assets)
        .run(|cx: &mut App| {
            skaero_widgets::init(cx, skaero_widgets::Desktop::read());
            let bounds = Bounds::centered(None, size(px(820.), px(720.)), cx);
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
                            overlay: true,
                            gamemode: false,
                            limit: 0,
                            said: "Press a row.".into(),
                            arguments: cx.new(|cx| TextInput::new("", "-novid", cx)),
                            dialog: false,
                            shown: Presence::new(),
                            page: 0,
                        }
                    })
                },
            )
            .unwrap();
        });
}
