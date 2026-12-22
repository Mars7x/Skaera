//! View switchers: tabs choosing which of a few views a page shows.
//!
//! Each tab is its icon and label in a pill. The one shown is filled in
//! place, the fill fading in where it is: nothing slides from tab to tab.
//! A tab lights under the pointer and darkens as it's pressed. A tab can
//! carry a count ([`ViewSwitcherItem::badge`]), a neutral pill after its
//! label.
//!
//! - [`ViewSwitcher`]: in a header bar, the tabs side by side.
//! - [`ViewSwitcherBar`]: along the window's foot, the tabs sharing its
//!   width, shown on narrow windows in place of the header's switcher
//!   ([`ViewSwitcherBar::reveal`], from [`super::breakpoints`]).
//! - [`InlineViewSwitcher`]: inside a page, the tabs in a rounded track, as
//!   a [`ToggleGroup`](crate::ToggleGroup) is drawn.
//!
//! Screen readers hear a tab list (named by its `label`) of tabs, each
//! saying whether it's the one shown, its place among them, and its count
//! as its description. Each tab is a Tab stop. With `on_activate`, Left
//! and Right move to the tab before or after (past either end, on to
//! what's beside the tabs, as every arrow that's not taken), Home and End
//! to the first and last, and show it; Enter and Space show the focused
//! tab. Disabled tabs are passed over.

use crate::feedback::Badge;
use crate::icons::icon;
use crate::press::{Fill, rimmed_press_fill};
use crate::style::{Style, radius, size, text};
use skaera::prelude::*;
use skaera::{App, Div, FontWeight, SharedString, Stateful, Window, div, px, transparent_black};
use std::rc::Rc;

type ActivateHandler = Rc<dyn Fn(&usize, &mut Window, &mut App) + 'static>;

/// One tab: its name (element id and debug selector), its label, and
/// optionally an icon, a count and whether it can be chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewSwitcherItem {
    pub name: SharedString,
    pub label: SharedString,
    pub icon: Option<SharedString>,
    pub badge: Option<usize>,
    pub disabled: bool,
}

impl ViewSwitcherItem {
    pub fn new(name: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        ViewSwitcherItem {
            name: name.into(),
            label: label.into(),
            icon: None,
            badge: None,
            disabled: false,
        }
    }

    /// The icon before its label.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// A count after its label, while it's more than none: what waits there.
    pub fn badge(mut self, count: usize) -> Self {
        self.badge = (count > 0).then_some(count);
        self
    }

    /// Drawn faded, taking no clicks or focus.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// The room round the tabs along a window's foot, and a settings sheet's.
pub(crate) const BAR_INSET: f32 = 4.;

/// How a switcher is laid out.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Header,
    Bar,
    Inline,
}

/// What the three switchers share.
struct Switcher {
    id: SharedString,
    label: Option<SharedString>,
    items: Vec<ViewSwitcherItem>,
    active: usize,
    on_activate: Option<ActivateHandler>,
    touch: bool,
}

impl Switcher {
    fn new(id: SharedString) -> Self {
        Switcher {
            id,
            label: None,
            items: Vec::new(),
            active: 0,
            on_activate: None,
            touch: false,
        }
    }

    fn build(
        self,
        look: Look,
        style: &Style,
        mut each: impl FnMut(usize, Stateful<Div>) -> Stateful<Div>,
    ) -> Stateful<Div> {
        let Switcher {
            id,
            label,
            items,
            active,
            on_activate,
            touch,
        } = self;
        let count = items.len();
        // Where each tab is among those that take the focus, for the arrows.
        let enabled: Vec<usize> = (0..count).filter(|&i| !items[i].disabled).collect();
        let height = match look {
            Look::Inline => {
                if touch {
                    40.
                } else {
                    30.
                }
            }
            // Along the foot, all of the bar but 4 points round it: an icon
            // over a label needs the room above and below them.
            Look::Bar => size::header_height(touch) - 2. * BAR_INSET,
            Look::Header => size::control_height(touch),
        };
        let tabs = items.into_iter().enumerate().map(|(index, item)| {
            let ViewSwitcherItem {
                name,
                label,
                icon: symbol,
                badge,
                disabled,
            } = item;
            let chosen = index == active;
            let ink = if chosen { style.text } else { style.muted };
            // Along the foot: the icon over a smaller label, so many tabs
            // share a narrow window's width.
            let stacked = look == Look::Bar && symbol.is_some();
            // Inline, concentric with the track round it, inside its 3
            // points.
            let corners = match look {
                Look::Inline => radius::BUTTON - 3.,
                // And along the foot, with the window's corners.
                Look::Bar => radius::SURFACE - BAR_INSET,
                Look::Header => radius::BUTTON,
            };
            let mut tab = div()
                .id(name.clone())
                .role(skaera::Role::Tab)
                .aria_label(label.clone())
                .aria_selected(chosen)
                .aria_position_in_set(index + 1)
                .aria_size_of_set(count)
                .when_some(badge, |tab, n| tab.aria_description(format!("{n}")))
                .relative()
                .h(px(height))
                .px(px(match look {
                    Look::Inline => 14.,
                    _ if stacked => 2.,
                    _ => 16.,
                }))
                .flex()
                .when(stacked, |tab| tab.flex_col())
                .items_center()
                .justify_center()
                .gap(px(if stacked { 3. } else { 8. }))
                .rounded(px(corners))
                // Under its icon, a label small enough that five tabs' words
                // fit a phone's width.
                .text_size(if stacked {
                    text::CAPTION.px()
                } else if look == Look::Inline {
                    text::SECONDARY.px()
                } else {
                    text::BODY.px()
                })
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ink)
                .map(|tab| match look {
                    // Along the foot, the tabs share the bar's width: each
                    // from its label's own, then the room left shared out,
                    // so "Achievements" isn't cut short beside "News".
                    Look::Bar => tab.flex_auto().min_w_0(),
                    _ => tab.flex_none(),
                })
                .child(rimmed_press_fill(
                    name.to_string(),
                    Fill {
                        rest: if chosen {
                            style.selected
                        } else {
                            transparent_black()
                        },
                        hover: if chosen { style.selected } else { style.fill },
                        pressed: style.window_button_hover,
                        radius: corners,
                        // Tabs spring on a press, as a toggle group's do.
                        spring: true,
                    },
                    style.rim.filter(|_| chosen),
                ))
                .children(symbol.map(|name| {
                    let symbol = icon(name, 16.).relative().text_color(ink);
                    // Over a label there's no room after it for a count: it
                    // goes beside the icon.
                    let count = badge.filter(|_| stacked).map(|n| {
                        let count = Badge::new(n).on_fill(chosen).build(style);
                        div().absolute().left(px(20.)).top(px(-2.)).child(count)
                    });
                    div().relative().flex_none().child(symbol).children(count)
                }))
                .child(
                    div()
                        .relative()
                        .min_w_0()
                        .when(stacked, |label| {
                            let name = name.clone();
                            label
                                .max_w_full()
                                .line_height(px(16.))
                                .debug_selector(move || format!("{name}-under"))
                        })
                        .truncate()
                        .child(label),
                )
                .children(
                    badge
                        .filter(|_| !stacked)
                        .map(|n| Badge::new(n).on_fill(chosen).build(style)),
                );
            if disabled {
                tab = tab.opacity(0.5).aria_disabled(true);
            } else {
                tab = tab.tab_index(0);
                if let Some(activate) = on_activate.clone() {
                    let keys = activate.clone();
                    let rank = enabled.iter().position(|&i| i == index).unwrap_or(0);
                    let enabled = enabled.clone();
                    tab = tab
                        .on_click(move |_, window, cx| activate(&index, window, cx))
                        .on_key_down(move |event, window, cx| {
                            if event.keystroke.modifiers.modified() {
                                return;
                            }
                            let last = enabled.len().saturating_sub(1);
                            // Past either end the arrow goes on, to what's
                            // beside the tabs (`Window::focus_toward`).
                            let to = match event.keystroke.key.as_str() {
                                "left" if rank > 0 => rank - 1,
                                "right" if rank < last => rank + 1,
                                "home" => 0,
                                "end" => last,
                                _ => return,
                            };
                            cx.stop_propagation();
                            super::move_focus(rank, to, window);
                            keys(&enabled[to], window, cx);
                        });
                }
            }
            each(index, tab)
        });
        let selector = id.clone();
        let list = div()
            .id(id)
            .debug_selector(move || selector.to_string())
            .role(skaera::Role::TabList)
            .when_some(label, |list, label| list.aria_label(label))
            .flex()
            .items_center()
            .min_w_0();
        match look {
            Look::Header => list.gap(px(4.)).children(tabs.collect::<Vec<_>>()),
            Look::Bar => list
                .flex_none()
                .w_full()
                .h(px(size::header_height(touch)))
                .px(px(BAR_INSET))
                .gap(px(2.))
                .children(tabs.collect::<Vec<_>>()),
            Look::Inline => list
                .flex_none()
                .p(px(3.))
                .gap(px(2.))
                .rounded(px(radius::BUTTON))
                .bg(style.inset)
                .map(|track| crate::button::rim(track, style))
                .children(tabs.collect::<Vec<_>>()),
        }
    }
}

macro_rules! switcher {
    ($(#[$doc:meta])* $name:ident, $look:expr) => {
        $(#[$doc])*
        #[derive(IntoElement)]
        pub struct $name {
            switcher: Switcher,
            reveal: bool,
        }

        impl $name {
            /// A switcher called `id`: its element id and debug selector.
            pub fn new(id: impl Into<SharedString>) -> Self {
                $name {
                    switcher: Switcher::new(id.into()),
                    reveal: true,
                }
            }

            /// Adds a tab, after any earlier one.
            pub fn item(mut self, item: ViewSwitcherItem) -> Self {
                self.switcher.items.push(item);
                self
            }

            /// What screen readers call the tabs: what's being chosen.
            pub fn label(mut self, label: impl Into<SharedString>) -> Self {
                self.switcher.label = Some(label.into());
                self
            }

            /// Which tab is shown, counting from 0; past the last, none is.
            pub fn active(mut self, index: usize) -> Self {
                self.switcher.active = index;
                self
            }

            /// What showing a tab does (a click, Enter or Space, or an
            /// arrow key moving to it): called with its index.
            pub fn on_activate(
                mut self,
                handler: impl Fn(&usize, &mut Window, &mut App) + 'static,
            ) -> Self {
                self.switcher.on_activate = Some(Rc::new(handler));
                self
            }

            /// Sized for a touchscreen.
            pub fn touch(mut self, touch: bool) -> Self {
                self.switcher.touch = touch;
                self
            }

            /// The switcher drawn in `style`.
            pub fn build(self, style: &Style) -> Stateful<Div> {
                self.build_with(style, |_, tab| tab)
            }

            /// The switcher drawn in `style`, each tab passed through
            /// `each` (with its index) on its way in: for an app to give it
            /// a focus ring ([`crate::focus::Ring::control`]) or a debug
            /// selector.
            pub fn build_with(
                self,
                style: &Style,
                each: impl FnMut(usize, Stateful<Div>) -> Stateful<Div>,
            ) -> Stateful<Div> {
                if !self.reveal {
                    return div().id(self.switcher.id);
                }
                self.switcher.build($look, style, each)
            }
        }

        impl RenderOnce for $name {
            fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
                let style = cx.global::<Style>().clone();
                self.build(&style)
            }
        }
    };
}

switcher!(
    /// The tabs side by side in a header bar.
    ViewSwitcher,
    Look::Header
);

switcher!(
    /// The tabs along a window's foot, sharing its width: for narrow windows,
    /// in place of the header's [`ViewSwitcher`].
    ViewSwitcherBar,
    Look::Bar
);

switcher!(
    /// The tabs in a rounded track inside a page.
    InlineViewSwitcher,
    Look::Inline
);

impl ViewSwitcherBar {
    /// Whether the bar shows: on narrow windows
    /// ([`super::breakpoints::switcher_at_foot`]). Hidden, it's nothing.
    pub fn reveal(mut self, reveal: bool) -> Self {
        self.reveal = reveal;
        self
    }
}
