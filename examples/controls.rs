//! Every button, the switch, the spinner, a progress bar and a toggle
//! group, in the desktop's colour scheme and accent. Click them, or use them
//! from the keyboard (Tab and Shift+Tab, Enter and Space, the arrow keys in
//! the toggle group) with the focus ring, or with a screen reader.
//!
//! `cargo run -p skaera-examples --example controls`

use skaera::widgets::{
    Button, ButtonRole, ButtonSize, ProgressBar, Spinner, Style, Switch, Toggle, ToggleGroup,
    focus::Ring,
};
use skaera::{
    App, Application, Bounds, Context, FontWeight, SharedString, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, size,
};

struct Controls {
    switch: bool,
    tab: usize,
    searching: bool,
    progress: f32,
    clicked: SharedString,
    /// The window's focus ring, shown while the keyboard is in use.
    ring: Ring,
    keyboard: bool,
}

impl Controls {
    fn said(&mut self, what: &str, cx: &mut Context<Self>) {
        self.clicked = format!("Clicked {what}").into();
        self.progress = (self.progress + 0.15) % 1.;
        cx.notify();
    }
}

fn heading(text: &'static str) -> impl IntoElement {
    div()
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

fn row() -> skaera::Div {
    div().flex().flex_wrap().items_center().gap(px(12.))
}

impl Render for Controls {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ring.begin();
        let ring = self.ring.clone();
        let style = cx.global::<Style>().clone();
        let view = cx.entity().downgrade();
        let click = |what: &'static str, _: &mut Context<Self>| {
            let view = view.clone();
            move |_: &skaera::ClickEvent, _: &mut Window, cx: &mut App| {
                view.update(cx, |this, cx| this.said(what, cx)).ok();
            }
        };
        let roles = [
            (ButtonRole::Primary, "Primary"),
            (ButtonRole::Neutral, "Neutral"),
            (ButtonRole::Destructive, "Destructive"),
            (ButtonRole::Flat, "Flat"),
        ];
        let large = row().children(roles.map(|(role, name)| {
            Button::new(SharedString::from(format!("large-{name}")))
                .role(role)
                .label(name)
                .on_click(click(name, cx))
                .build(&style)
        }));
        let with_icons = row()
            .child(
                Button::new("refresh")
                    .primary()
                    .icon("view-refresh")
                    .label("Refresh")
                    .on_click(click("Refresh", cx))
                    .build(&style),
            )
            .child(Button::new("busy").busy(true).label("Starting").build(&style))
            .child(Button::new("off").primary().label("Disabled").disabled(true).build(&style));
        let tabs = row().children(["Library", "Store", "Friends"].into_iter().enumerate().map(
            |(index, name)| {
                Button::new(SharedString::from(format!("tab-{name}")))
                    .flat()
                    .size(ButtonSize::Medium)
                    .label(name)
                    .chosen(self.tab == index)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tab = index;
                        cx.notify();
                    }))
                    .build(&style)
            },
        ));
        let small = row()
            .child(
                Button::new("open")
                    .size(ButtonSize::Small)
                    .label("Open")
                    .on_click(click("Open", cx))
                    .build(&style),
            )
            .child(
                Button::new("proton")
                    .size(ButtonSize::Small)
                    .label("GE-Proton10-25")
                    .chevron(true)
                    .on_click(click("the chooser", cx))
                    .build(&style),
            )
            .child(
                Button::new("forget")
                    .destructive()
                    .size(ButtonSize::Small)
                    .label("Forget")
                    .on_click(click("Forget", cx))
                    .build(&style),
            );
        let icons = row()
            .child(
                Button::new("close")
                    .flat()
                    .size(ButtonSize::Icon)
                    .icon("window-close")
                    .label("Close")
                    .on_click(click("Close", cx))
                    .build(&style),
            )
            .child(
                Button::new("search")
                    .flat()
                    .size(ButtonSize::Icon)
                    .icon("view-refresh")
                    .label("Toggle")
                    .chosen(self.searching)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.searching = !this.searching;
                        cx.notify();
                    }))
                    .build(&style),
            )
            .child(
                Button::new("touch")
                    .flat()
                    .size(ButtonSize::Icon)
                    .touch(true)
                    .icon("input-gaming")
                    .label("Touch sized")
                    .build(&style),
            );
        let switch = Switch::new("switch", self.switch)
            .label("Example")
            .on_toggle(cx.listener(|this, on: &bool, _, cx| {
                this.switch = *on;
                cx.notify();
            }))
            .build(&style);
        let switch = row()
            .child(ring.control(switch, "switch".into(), 14., cx))
            .child(if self.switch { "On" } else { "Off" })
            .child(Spinner::new("spinner", 18., style.muted).label("Example work"));
        let names = ["one", "two", "three"];
        let toggles = ToggleGroup::new("toggles")
            .label("Open items with")
            .toggle(Toggle::new("one", "Single click"))
            .toggle(Toggle::new("two", "Double click"))
            .toggle(Toggle::new("three", "Never"))
            .active(self.tab)
            .on_activate(cx.listener(|this, index: &usize, _, cx| {
                this.tab = *index;
                cx.notify();
            }))
            .build_with(&style, |index, toggle| {
                ring.control(toggle, names[index].into(), 14., cx)
            })
            .w(px(360.));
        let progress = div()
            .w(px(360.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(
                ProgressBar::new(self.progress)
                    .id("progress")
                    .label("Example progress")
                    .build(&style),
            )
            .child(
                ProgressBar::new(self.progress)
                    .height(6.)
                    .track(style.selected)
                    .fill(style.accent)
                    .glide("glide")
                    .build(&style),
            );
        div()
            .size_full()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .bg(style.main)
            .text_color(style.text)
            .font_family(style.font.clone())
            .text_size(px(14.))
            .child(heading("Large buttons, by role"))
            .child(large)
            .child(with_icons)
            .child(heading("Chips and tabs"))
            .child(tabs)
            .child(heading("Small buttons and a chooser"))
            .child(small)
            .child(heading("Icon buttons"))
            .child(icons)
            .child(heading("Switch and spinner"))
            .child(switch)
            .child(heading("Toggle group"))
            .child(toggles)
            .child(heading("Progress (each click moves it on)"))
            .child(progress)
            .child(div().text_color(style.muted).child(self.clicked.clone()))
            // Tab and Shift+Tab move the focus, and show the ring; a press
            // hides it.
            .on_key_down(cx.listener(|this, event: &skaera::KeyDownEvent, window, cx| {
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
            }))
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
            let bounds = Bounds::centered(None, size(px(720.), px(760.)), cx);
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
                        Controls {
                            switch: false,
                            tab: 0,
                            searching: false,
                            progress: 0.3,
                            clicked: "Nothing clicked yet".into(),
                            ring: Ring::default(),
                            keyboard: false,
                        }
                    })
                },
            )
            .unwrap();
        });
}
