//! Widget group c, feedback and identity: a banner under the header (with
//! a button, dismissible, revealed again from the header), icon buttons
//! with tooltips, avatars with their status dots, badges and tags, status
//! indicators, buttons showing their progress, a drive's level bar, a
//! boxed list of progress rows in each state, and a status page.
//!
//! Narrow the window to a phone's width: the banner's buttons go under its
//! words and the rows' details under their titles. Tab and the arrows go
//! everywhere, with the focus ring; a tooltip shows on keyboard focus, and
//! Escape hides it. Turn off animations in the desktop's settings and the
//! banner and tooltips come and go at once, the indeterminate bar standing
//! still.
//!
//! `cargo run -p skaera-examples --example feedback`

use skaera::widgets::navigation::breakpoints::{self, Layout};
use skaera::widgets::{
    Avatar, Badge, Banner, Button, ButtonSize, Clamp, LevelBar, LevelSegment, LevelTone,
    PreferencesGroup, Presence, ProgressRow, ProgressState, StatusIndicator, StatusPage, Style,
    Tag, TagTone, Tooltip, focus::Ring,
};
use skaera::{
    App, Application, Bounds, Context, FontWeight, SharedString, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, size,
};

const PEOPLE: [(&str, Presence); 4] = [
    ("Harbour Light", Presence::Online),
    ("mara vale", Presence::Away),
    ("juno", Presence::InGame),
    ("rook", Presence::Offline),
];

struct Gallery {
    banner: bool,
    paused: bool,
    empty: bool,
    said: SharedString,
    ring: Ring,
    keyboard: bool,
}

impl Gallery {
    fn set(
        cx: &Context<Self>,
        change: impl Fn(&mut Gallery) + 'static,
    ) -> impl Fn(&skaera::ClickEvent, &mut Window, &mut App) + 'static {
        let this = cx.entity().downgrade();
        move |_, _, cx| {
            let _ = this.update(cx, |this, cx| {
                change(this);
                cx.notify();
            });
        }
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ring.begin();
        let style = cx.global::<Style>().clone();
        let width = breakpoints::available_width(window);
        let narrow = Layout::of(width) == Layout::Phone;
        let ring = self.ring.clone();
        let icon_button = |id: &'static str, icon: &'static str, label: &'static str| {
            let button = Button::new(id)
                .flat()
                .size(ButtonSize::Icon)
                .icon(icon)
                .label(label);
            let button = match label {
                "Refresh" => button.tooltip(Tooltip::new(label).shortcut("ctrl-r")),
                _ => button.tooltip(label),
            };
            ring.control(button.build(&style), id.into(), 999., cx)
        };
        let header = div()
            .h(px(56.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(4.))
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::BOLD)
                    .child("Library"),
            )
            .child(
                icon_button("refresh", "view-refresh", "Refresh").on_click(Self::set(cx, |this| {
                    this.banner = true;
                    this.said = "Refreshed".into();
                })),
            )
            .child(icon_button("more", "view-more", "More Options"))
            .child(icon_button("about", "help-about", "About"));

        let banner = Banner::new(
            "offline",
            "Steam is offline. Games still start; friends and achievements sync later.",
        )
        .revealed(self.banner)
        .narrow(narrow)
        .focus_ring(&self.ring)
        .button("Retry", Self::set(cx, |this| this.said = "Retried".into()))
        .on_dismiss(Self::set(cx, |this| this.banner = false));

        let avatars = div()
            .flex()
            .flex_wrap()
            .items_end()
            .gap(px(16.))
            .children(PEOPLE.iter().enumerate().map(|(index, (name, presence))| {
                Avatar::new(SharedString::from(format!("person-{index}")), *name, 44.)
                    .presence(*presence)
                    .cutout(style.main)
                    .build(&style)
            }))
            .children([64., 36., 24.].into_iter().map(|edge| {
                Avatar::new(
                    SharedString::from(format!("size-{edge}")),
                    "Kit Okafor",
                    edge,
                )
                .build(&style)
            }));
        let marks = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child("Downloads")
            .child(Badge::new(3).build(&style))
            .child(div().w(px(12.)))
            .child("Tidebreaker")
            .child(Tag::sale("-40%").id("sale").build(&style))
            .child("€14.99")
            .child(div().w(px(12.)))
            .children(
                ["pdf", "jpg", "zip", "txt"]
                    .into_iter()
                    .map(|kind| Tag::file_type(kind).build(&style)),
            )
            .child(
                Tag::new("Installed")
                    .tone(TagTone::Success)
                    .icon("object-select")
                    .build(&style),
            )
            .child(Tag::new("Update ready").tone(TagTone::Accent).build(&style));

        // Status dots before words; buttons whose fill is their work; a
        // drive's used space and a game's share.
        let status = div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(16.))
                    .child(
                        Button::new("own-status")
                            .size(ButtonSize::Small)
                            .label("Online")
                            .indicator(style.success)
                            .chevron(true)
                            .build(&style),
                    )
                    .child(
                        StatusIndicator::new("juno-status", "In game")
                            .presence(Presence::InGame)
                            .build(&style),
                    )
                    .child(
                        StatusIndicator::new("chat-status", "Not connected")
                            .presence(Presence::Offline)
                            .muted(true)
                            .build(&style),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(12.))
                    .child(
                        Button::new("starfall-progress")
                            .label(if self.paused {
                                "Paused at 36%"
                            } else {
                                "Downloading 36%"
                            })
                            .progress(Some(0.36))
                            .on_click(Self::set(cx, |this| this.paused = !this.paused))
                            .build(&style)
                            .w(px(200.)),
                    )
                    .child(
                        Button::new("tidebreaker-progress")
                            .label("Preparing")
                            .progress(None)
                            .build(&style)
                            .w(px(200.)),
                    ),
            )
            .child(
                LevelBar::new("home-drive")
                    .label("Home, 1 TB")
                    .segment(LevelSegment::new("Used", 0.62))
                    .segment(
                        LevelSegment::new("Starfall Drift", 0.12).tone(if self.paused {
                            LevelTone::Error
                        } else {
                            LevelTone::Accent
                        }),
                    )
                    .build(&style),
            );

        let paused = self.paused;
        let rows = PreferencesGroup::new()
            .heading("Downloads")
            .row(
                ProgressRow::new("starfall", "Starfall Drift")
                    .detail(if paused {
                        "Paused at 4.2 GB of 11.8 GB"
                    } else {
                        "4.2 GB of 11.8 GB, 28 MB/s, about 5 minutes left"
                    })
                    .state(if paused {
                        ProgressState::Paused(0.36)
                    } else {
                        ProgressState::Running(0.36)
                    })
                    .narrow(narrow)
                    .focus_ring(&self.ring)
                    .icon_action(
                        "pause-starfall",
                        if paused { "go-next" } else { "process-working" },
                        if paused { "Resume" } else { "Pause" },
                        Self::set(cx, |this| this.paused = !this.paused),
                    )
                    .build(&style, cx),
            )
            .row(
                ProgressRow::new("tidebreaker", "Tidebreaker")
                    .detail("Verifying files")
                    .state(ProgressState::Indeterminate)
                    .narrow(narrow)
                    .build(&style, cx),
            )
            .row(
                ProgressRow::new("ironvale", "Ironvale")
                    .detail("Stopped: the games drive is full")
                    .state(ProgressState::Failed(0.72))
                    .narrow(narrow)
                    .suffix(
                        Button::new("free-space")
                            .size(ButtonSize::Small)
                            .label("Free Up Space")
                            .build(&style),
                    )
                    .build(&style, cx),
            )
            .row(
                ProgressRow::new("lanterns", "Lanterns of Vell")
                    .detail("Installed, 22.6 GB")
                    .state(ProgressState::Done)
                    .narrow(narrow)
                    .suffix(
                        Button::new("play")
                            .primary()
                            .size(ButtonSize::Small)
                            .label("Play")
                            .build(&style),
                    )
                    .build(&style, cx),
            )
            .build(&style);

        let empty = StatusPage::new("empty", "Folder Is Empty")
            .icon("document-open-recent")
            .description("Drop files here, or paste with Ctrl+V.")
            .compact(true)
            .narrow(narrow)
            .child(
                Button::new("fill")
                    .size(ButtonSize::Small)
                    .label(if self.empty {
                        "Show Files"
                    } else {
                        "Hide Files"
                    })
                    .on_click(Self::set(cx, |this| this.empty = !this.empty))
                    .build(&style),
            );

        div()
            .id("gallery")
            .size_full()
            .flex()
            .flex_col()
            .bg(style.main)
            .text_color(style.text)
            .font_family(style.font.clone())
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .child(header)
            .child(banner)
            .child(
                div().id("page").flex_1().overflow_y_scroll().child(
                    Clamp::new().within(width).maximum_size(720.).child(
                        div()
                            .py(px(16.))
                            .px(px(if narrow { 12. } else { 20. }))
                            .flex()
                            .flex_col()
                            .gap(px(24.))
                            .child(avatars)
                            .child(marks)
                            .child(status)
                            .child(rows)
                            .child(empty)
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
            let bounds = Bounds::centered(None, size(px(900.), px(720.)), cx);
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
                        Gallery {
                            banner: true,
                            paused: false,
                            empty: false,
                            said: "nothing yet".into(),
                            ring: Ring::default(),
                            keyboard: false,
                        }
                    })
                },
            )
            .unwrap();
        });
}
