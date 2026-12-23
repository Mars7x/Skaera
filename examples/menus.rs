//! Widget group b, menus and popovers: a header with a main menu (items
//! with icons and shortcuts, a check, radios under a heading, a submenu
//! that slides in place, a disabled item), a sort menu, a split button,
//! an account card, and a file area whose context menu opens on a right
//! click, the Menu key or Ctrl+M, or a long press: as a native popup
//! where one can open, in the window otherwise.
//!
//! Narrow the window to a phone's width and the menus still fit it. Tab
//! and the arrows go everywhere, with the focus ring; Escape closes a
//! menu and gives its button the focus back.
//!
//! `cargo run -p skaera-examples --example menus`

use skaera::widgets::menu::ContextRequest;
use skaera::widgets::{
    ContextMenuArea, Menu, MenuButton, MenuItem, Popover, PopoverMenu, ShortcutLabel, SplitButton,
    Style, Toggle, ToggleGroup, focus::Ring,
};
use skaera::{
    App, Application, Bounds, Context, FontWeight, SharedString, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, size,
};

const SORTS: [&str; 3] = ["Name", "Modified", "Size"];
const SIZES: [&str; 3] = ["Small", "Medium", "Large"];
const STATUSES: [&str; 3] = ["Online", "Away", "Invisible"];
const FILES: [&str; 4] = [
    "Lofoten trip",
    "harbour-dawn.jpg",
    "ferry-times.pdf",
    "packing-list.md",
];

struct Gallery {
    hidden: bool,
    folders_first: bool,
    sort: usize,
    icon_size: usize,
    drive: usize,
    status: usize,
    account: bool,
    context: Option<ContextRequest>,
    said: SharedString,
    ring: Ring,
    keyboard: bool,
}

impl Gallery {
    /// Says what was chosen, at the window's foot.
    fn say(cx: &Context<Self>, what: &'static str) -> impl Fn(&mut Window, &mut App) + 'static {
        let this = cx.entity().downgrade();
        move |_, cx| {
            let _ = this.update(cx, |this, cx| {
                this.said = what.into();
                cx.notify();
            });
        }
    }

    fn set(
        cx: &Context<Self>,
        change: impl Fn(&mut Gallery) + 'static,
    ) -> impl Fn(&mut Window, &mut App) + 'static {
        let this = cx.entity().downgrade();
        move |_, cx| {
            let _ = this.update(cx, |this, cx| {
                change(this);
                cx.notify();
            });
        }
    }

    fn main_menu(&self, cx: &mut Context<Self>) -> Menu {
        let sorts = SORTS.iter().enumerate().map(|(index, name)| {
            MenuItem::radio(name.to_lowercase(), *name, self.sort == index)
                .on_activate(Self::set(cx, move |this| this.sort = index))
        });
        let sizes = SIZES.iter().enumerate().map(|(index, name)| {
            MenuItem::radio(name.to_lowercase(), *name, self.icon_size == index)
                .on_activate(Self::set(cx, move |this| this.icon_size = index))
        });
        Menu::new()
            .item(
                MenuItem::new("new-window", "New Window")
                    .icon("go-next")
                    .shortcut("ctrl-n")
                    .on_activate(Self::say(cx, "New Window")),
            )
            .item(
                MenuItem::new("new-tab", "New Tab")
                    .shortcut("ctrl-t")
                    .on_activate(Self::say(cx, "New Tab")),
            )
            .section(
                None::<&str>,
                Menu::new()
                    .item(
                        MenuItem::check("hidden", "Show Hidden Files", self.hidden)
                            .shortcut("ctrl-h")
                            .on_activate(Self::set(cx, |this| this.hidden = !this.hidden)),
                    )
                    .item(
                        MenuItem::check("folders-first", "Sort Folders First", self.folders_first)
                            .on_activate(Self::set(cx, |this| {
                                this.folders_first = !this.folders_first
                            })),
                    ),
            )
            .section(Some("Sort by"), Menu::new().items(sorts))
            .section(
                None::<&str>,
                Menu::new()
                    .submenu(
                        MenuItem::new("icon-size", "Icon Size"),
                        Menu::new().items(sizes),
                    )
                    .item(
                        MenuItem::new("undo", "Undo Move")
                            .icon("view-refresh")
                            .shortcut("ctrl-z")
                            .disabled(true),
                    ),
            )
            .section(
                None::<&str>,
                Menu::new()
                    .item(
                        MenuItem::new("shortcuts", "Keyboard shortcuts")
                            .shortcut("ctrl-?")
                            .on_activate(Self::say(cx, "Keyboard shortcuts")),
                    )
                    .item(
                        MenuItem::new("about", "About Gallery")
                            .icon("help-about")
                            .on_activate(Self::say(cx, "About Gallery")),
                    ),
            )
    }

    fn file_menu(&self, cx: &mut Context<Self>) -> Menu {
        Menu::new()
            .item(
                MenuItem::new("open", "Open")
                    .icon("go-next")
                    .default(true)
                    .shortcut("enter")
                    .on_activate(Self::say(cx, "Open")),
            )
            .submenu(
                MenuItem::new("open-with", "Open With"),
                Menu::new()
                    .item(
                        MenuItem::new("viewer", "Image Viewer")
                            .on_activate(Self::say(cx, "Image Viewer")),
                    )
                    .item(MenuItem::new("gimp", "GIMP").on_activate(Self::say(cx, "GIMP")))
                    .section(
                        None::<&str>,
                        Menu::new().item(
                            MenuItem::new("other", "Other App...")
                                .on_activate(Self::say(cx, "Other App")),
                        ),
                    ),
            )
            .section(
                None::<&str>,
                Menu::new()
                    .item(
                        MenuItem::new("copy", "Copy")
                            .icon("edit-copy")
                            .shortcut("ctrl-c")
                            .on_activate(Self::say(cx, "Copy")),
                    )
                    .item(
                        MenuItem::new("rename", "Rename")
                            .shortcut("ctrl-r")
                            .on_activate(Self::say(cx, "Rename")),
                    ),
            )
            .section(
                None::<&str>,
                Menu::new().item(
                    MenuItem::new("trash", "Move to Trash")
                        .icon("window-close")
                        .destructive(true)
                        .shortcut("delete")
                        .on_activate(Self::say(cx, "Move to Trash")),
                ),
            )
    }

    fn account_card(&self, style: &Style, cx: &mut Context<Self>) -> Popover {
        let statuses = STATUSES
            .iter()
            .fold(ToggleGroup::new("status").label("Status"), |group, name| {
                group.toggle(Toggle::new(
                    format!("status-{}", name.to_lowercase()),
                    *name,
                ))
            })
            .active(self.status)
            .on_activate(cx.listener(|this, index: &usize, _, cx| {
                this.status = *index;
                cx.notify();
            }));
        let ring = self.ring.clone();
        Popover::new("account-card")
            .label("Account")
            .width(300.)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .child("harbourlight"),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(style.muted)
                            .child(STATUSES[self.status]),
                    ),
            )
            .child(statuses.build_with(style, |index, toggle| {
                ring.control(
                    toggle,
                    skaera::ElementId::Name(format!("status-{index}").into()),
                    9999.,
                    cx,
                )
            }))
    }
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ring.begin();
        self.ring.follow_focus(true);
        let style = cx.global::<Style>().clone();
        let main_menu = self.main_menu(cx);
        let sort = MenuButton::new("sort")
            .label(SORTS[self.sort])
            .menu_label("Sort")
            .align(skaera::widgets::menu::Align::Start)
            .menu(
                Menu::new().items(SORTS.iter().enumerate().map(|(index, name)| {
                    MenuItem::radio(name.to_lowercase(), *name, self.sort == index)
                        .on_activate(Self::set(cx, move |this| this.sort = index))
                })),
            );
        let drives = ["Games drive", "Home"];
        let free = ["412 GB free", "88 GB free"];
        let split = SplitButton::new("install")
            .label("Install")
            .menu_label("Install options")
            .on_click({
                let say = Self::say(cx, "Install");
                move |_, window, cx| say(window, cx)
            })
            .menu(Menu::new().section(
                Some("Install to"),
                Menu::new().items(drives.iter().enumerate().map(|(index, name)| {
                    MenuItem::radio(format!("drive-{index}"), *name, self.drive == index)
                        .detail(free[index])
                        .on_activate(Self::set(cx, move |this| this.drive = index))
                })),
            ));
        let account = MenuButton::new("account")
            .icon("system-users")
            .label("Your profile")
            .open(self.account)
            .on_toggle(cx.listener(|this, open: &bool, _, cx| {
                this.account = *open;
                cx.notify();
            }))
            .popover(self.account_card(&style, cx));
        let header = div()
            .h(px(56.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .child(sort)
            .child(split)
            .child(div().flex_1())
            .child(account)
            .child(
                MenuButton::new("main")
                    .icon("open-menu")
                    .label("Menu")
                    .menu(main_menu),
            );
        let request = cx.listener(|this, request: &ContextRequest, window, cx| {
            // A native popup, free to pass the window's edge, where one
            // can open; the menu in the window otherwise.
            let menu = this.file_menu(cx);
            let this_entity = cx.entity().downgrade();
            let opened = PopoverMenu::new("file-popup", menu)
                .label("File")
                .at(request.position)
                .keyboard(request.keyboard)
                .on_close(move |_, cx| {
                    let _ = this_entity.update(cx, |_, cx| cx.notify());
                })
                .open_popup(window, cx);
            if opened.is_err() {
                this.context = Some(*request);
            }
            cx.notify();
        });
        let files = FILES.iter().enumerate().map(|(index, name)| {
            div()
                .id(("file", index))
                .tab_index(0)
                .role(skaera::Role::ListItem)
                .aria_label(*name)
                .w(px(120.))
                .h(px(96.))
                .p(px(10.))
                .flex()
                .flex_col()
                .items_center()
                .justify_end()
                .rounded(px(16.))
                .bg(style.sidebar)
                .child(*name)
        });
        let this = cx.entity().downgrade();
        let context_menu = PopoverMenu::new("file-menu", self.file_menu(cx))
            .label("File")
            .at(self.context.map_or(Default::default(), |at| at.position))
            .keyboard(self.context.is_some_and(|at| at.keyboard))
            .open(self.context.is_some())
            .on_close(move |_, cx| {
                let _ = this.update(cx, |this, cx| {
                    this.context = None;
                    cx.notify();
                });
            });
        let shortcuts = ["ctrl-shift-n", "Ctrl+Q", "alt-enter", "ctrl-r"]
            .into_iter()
            .map(|keys| ShortcutLabel::new(keys).id(SharedString::from(format!("keys-{keys}"))));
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
            .child(
                ContextMenuArea::new("files")
                    .long_press(true)
                    .on_request(request)
                    .flex_1()
                    .p(px(20.))
                    .flex()
                    .flex_wrap()
                    .content_start()
                    .gap(px(8.))
                    .children(files),
            )
            .child(
                div()
                    .p(px(16.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(16.))
                    .children(shortcuts)
                    .child(
                        div()
                            .text_color(style.muted)
                            .child(format!("Chosen: {}", self.said)),
                    ),
            )
            .child(context_menu)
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
            let bounds = Bounds::centered(None, size(px(900.), px(620.)), cx);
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
                            hidden: true,
                            folders_first: false,
                            sort: 0,
                            icon_size: 1,
                            drive: 0,
                            status: 0,
                            account: false,
                            context: None,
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
