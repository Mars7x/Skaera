//! View switchers: tabs choosing which of a few views a page shows.
//!
//! Each tab is its icon and label in a pill. The fill of the one shown
//! slides from one to the next (`crate::slide`), and can be slid along by
//! hand: held, thrown and pushed into either end. The tab it's let go on is
//! shown then, and not those it goes over. Escape puts it back. A tab lights under the
//! pointer and darkens as it's pressed. A tab can carry a count
//! ([`ViewSwitcherItem::badge`]), a plain number after its label: in a pill
//! of its own it got in the way of the fill as that went by. Over its icon,
//! along the window's foot, it's a [`Badge`].
//!
//! - [`ViewSwitcher`]: in a header bar, the tabs side by side.
//! - [`ViewSwitcherBar`]: a pill over the window's foot, the tabs sharing its
//!   width, shown on narrow windows in place of the header's switcher
//!   ([`ViewSwitcherBar::reveal`], from [`super::breakpoints`]).
//! - [`InlineViewSwitcher`]: inside a page, a size smaller. No track is
//!   behind them, as there is a [`ToggleGroup`](crate::ToggleGroup)'s, which
//!   is one control: the fill stands out more on the page itself.
//!
//! Screen readers hear a tab list (named by its `label`) of tabs, each
//! saying whether it's the one shown, its place among them, and its count
//! as its description. Each tab is a Tab stop. With `on_activate`, Left
//! and Right move to the tab before or after (past either end, on to
//! what's beside the tabs, as every arrow that's not taken), Home and End
//! to the first and last; only Enter and Space show the focused tab. Disabled tabs are passed over.

use super::Give;
use super::floating::{self, HEIGHT, HEIGHT_WITH_ICONS, PADDING};
use crate::feedback::Badge;
use crate::fitting::Tuck;
use crate::icons::icon;
use crate::motion;
use crate::press::{Drawn, Fill, drawn_press_fill};
use crate::slide::Slide;
use crate::style::{Style, radius, size, space, text};
use skaera::prelude::*;
use skaera::{App, Div, FontWeight, Haptic, Hsla, SharedString, Stateful, Window, div, px};
use std::rc::Rc;

type ActivateHandler = Rc<dyn Fn(&usize, &mut Window, &mut App) + 'static>;
type ActionHandler = Box<dyn Fn(&mut Window, &mut App) + 'static>;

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

/// The fill of the tab shown while it's held: a little nearer to the text's
/// colour.
pub(crate) fn slid_colour(style: &Style) -> Hsla {
    motion::mix(style.selected, style.text, 0.04)
}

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
    action: Option<(ViewSwitcherItem, ActionHandler)>,
    icons_only: bool,
    keyboard: bool,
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
            action: None,
            icons_only: false,
            keyboard: true,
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
            action,
            icons_only,
            keyboard,
        } = self;
        let floating = (look == Look::Bar).then(|| floating::floating_palette(style));
        let style = floating.as_ref().unwrap_or(style);
        let count = items.len();
        // Where each tab is among those that take the focus, for the arrows.
        let enabled: Vec<usize> = (0..count).filter(|&i| !items[i].disabled).collect();
        let bar = match items.iter().any(|item| item.icon.is_some()) {
            true => HEIGHT_WITH_ICONS,
            false => HEIGHT,
        };
        // The room round tabs in a floating bar, and its edge.
        let inset = 2. * PADDING;
        let height = match look {
            Look::Inline => {
                if touch {
                    40.
                } else {
                    32.
                }
            }
            // All of the bar but the room round them and its edge.
            Look::Bar => (bar - inset).max(44.),
            Look::Header => size::control_height(touch),
        };
        let corners = match look == Look::Bar {
            // Concentric with the pill they're in.
            true => height / 2.,
            false => radius::TAB,
        };
        // The shown tab's fill slides from one to the next.
        let painted = match look {
            Look::Bar => None,
            Look::Header => Some(size::control_height(false)),
            Look::Inline => Some(32.),
        };
        let slide = Slide::tabs(items.iter().map(|item| !item.disabled).collect(), active, painted);
        let filled = slide
            .fill(format!("{id}-slide"), style.selected, corners, style.rim)
            .on_slide(slid_colour(style), on_activate.clone());
        let give = Give::default();
        let filled = match look {
            Look::Bar => filled.gives(give.clone()),
            _ => filled,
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
            // Along the foot: the icon over a smaller label, so many tabs
            // share a narrow window's width.
            let stacked = look == Look::Bar && symbol.is_some();
            let inked =
                |child: Div| slide.ink(index, name.to_string(), style.muted, style.text, child);
            // Beside the label, the icon and the count shrink away as they're
            // let go of for want of room, and grow back.
            let (rest, lit) = (style.muted, style.text);
            let beside = (look != Look::Bar).then(|| {
                let (inks, named) = (slide.clone(), name.to_string());
                Tuck::before(
                    SharedString::from(format!("{name}-icon")),
                    symbol.clone(),
                    if icons_only { 0. } else { 8. },
                    move |symbol| {
                        let symbol = icon(symbol, 16.).relative();
                        inks.icon_ink(index, named, rest, lit, symbol)
                            .into_any_element()
                    },
                )
            });
            let counted = (!stacked).then(|| {
                let (inks, named) = (slide.clone(), name.to_string());
                Tuck::after(
                    SharedString::from(format!("{name}-count")),
                    badge,
                    8.,
                    move |n| {
                        let count = div().relative().flex_none().child(Badge::text(n));
                        inks.ink(index, named, rest, lit, count).into_any_element()
                    },
                )
            });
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
                .when(stacked, |tab| tab.gap(px(2.)))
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
                .map(|tab| match look {
                    // Along the foot, the tabs share the bar's width: each
                    // from its label's own, then the room left shared out,
                    // so "Achievements" isn't cut short beside "News".
                    Look::Bar => tab.flex_auto().min_w_0(),
                    _ => tab.flex_none(),
                })
                .child(slide.place(index))
                // Tabs spring on a press, as a toggle group's do.
                .child(slide.item(index, name.to_string(), style.hover, corners))
                .children(beside)
                .children(symbol.filter(|_| look == Look::Bar).map(|symbol| {
                    let symbol = if chosen {
                        match symbol.as_ref() {
                            "clock" | "document-open-recent" => "document-open-recent-filled".into(),
                            "folder" => "folder-filled".into(),
                            "view-month" => "view-month-filled".into(),
                            "view-week" => "view-week-filled".into(),
                            _ => symbol,
                        }
                    } else {
                        symbol
                    };
                    let symbol = icon(symbol, 16.).relative();
                    let symbol =
                        slide.icon_ink(index, name.to_string(), style.muted, style.text, symbol);
                    // Over a label there's no room after it for a count: it
                    // goes beside the icon.
                    let count = badge.filter(|_| stacked).map(|n| {
                        let count = Badge::new(n).on_fill(chosen).build(style);
                        div().absolute().left(px(20.)).top(px(-2.)).child(count)
                    });
                    div().relative().flex_none().child(symbol).children(count)
                }))
                .when(!icons_only, |tab| tab.child(inked(
                    div()
                        .relative()
                        .min_w_0()
                        .when(stacked, |label| {
                            let name = name.clone();
                            label
                                .max_w_full()
                                .line_height(text::CAPTION.line_px())
                                .debug_selector(move || format!("{name}-under"))
                        })
                        // Only along the foot is there less room than it needs.
                        // Elsewhere a fraction of a pixel would cut it short as
                        // what's beside it shrinks.
                        .map(|label| match look {
                            Look::Bar => label.truncate(),
                            _ => label.flex_none().whitespace_nowrap(),
                        })
                        .child(label),
                )))
                .children(counted);
            if disabled {
                tab = tab.opacity(0.5).aria_disabled(true);
            } else {
                if keyboard { tab = tab.tab_index(0); }
                if let Some(activate) = on_activate.clone() {
                    let slide = slide.clone();
                    let rank = enabled.iter().position(|&i| i == index).unwrap_or(0);
                    let last = enabled.len().saturating_sub(1);
                    tab = tab
                        .on_click(move |event, window, cx| {
                            if (keyboard || !event.is_keyboard()) && slide.clicked(event) {
                                if !slide.is_on(index) {
                                    window.haptic(Haptic::Click);
                                }
                                activate(&index, window, cx);
                            }
                        })
                        .on_key_down(move |event, window, cx| {
                            // They move along the tabs, and Enter or Space
                            // opens the one they're on: passing one by would
                            // turn the page under it.
                            if !keyboard || event.keystroke.modifiers.modified() {
                                return;
                            }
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
                        });
                }
            }
            each(index, tab)
        });
        let (selector, row) = (id.clone(), id.clone());
        let list = div()
            .id(id)
            .debug_selector(move || selector.to_string())
            .role(skaera::Role::TabList)
            .aria_orientation(skaera::Orientation::Horizontal)
            .when_some(label, |list, label| list.aria_label(label))
            .relative()
            .flex()
            .items_center()
            .min_w_0()
            .when(look == Look::Bar, |list| list.child(floating::surface("pill".into(), style, give)))
            .child(filled);
        match look {
            Look::Header => list.gap(px(4.)).children(tabs.collect::<Vec<_>>()),
            Look::Inline => list
                .flex_none()
                .gap(px(4.))
                .children(tabs.collect::<Vec<_>>()),
            Look::Bar => {
                let list = floating::pill(list, bar)
                    .gap(px(2.))
                    .children(tabs.collect::<Vec<_>>());
                let Some((item, act)) = action else {
                    return list.flex_none().w_full();
                };
                let button = beside_tabs(item, act, bar, style);
                let name = SharedString::from(format!("{row}-row"));
                div()
                    .id(name)
                    .flex_none()
                    .w_full()
                    .flex()
                    .gap(px(space::S))
                    .child(each(count, button.flex_none()))
                    .child(list.flex_1())
            }
        }
    }
}

/// The action in a pill of its own beside a bar's tabs, laid out as they are: its icon
/// over its label. It is the pill, so a press lights and shrinks all of it, edge too:
/// a highlight that moved inside a pill which stayed still was a button inside a button.
fn beside_tabs(
    item: ViewSwitcherItem,
    act: ActionHandler,
    height: f32,
    style: &Style,
) -> Stateful<Div> {
    let ViewSwitcherItem { name, label, icon: symbol, disabled, .. } = item;
    // This action is its own surface. Tint it in place so that hover and
    // press keep the same amount of the blurred page as at rest.
    let tinted = |overlay| {
        if style.high_contrast { overlay } else { style.menu_over_dialog.blend(overlay) }
    };
    let selector = name.clone();
    let corners = height / 2.;
    let stacked = symbol.is_some();
    let button = div()
        .id(name.clone())
        .debug_selector(move || selector.to_string())
        .role(skaera::Role::Button)
        .aria_label(label.clone())
        .relative()
        .h(px(height))
        .min_w(px(height))
        .px(px(15. + floating::PADDING))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(2.))
        .rounded(px(corners))
        .text_size(if stacked { text::CAPTION.px() } else { text::BODY.px() })
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(style.muted)
        .child(drawn_press_fill(
            format!("{name}-press"),
            Fill {
                rest: style.menu_over_dialog,
                hover: tinted(style.hover),
                pressed: tinted(style.pressed),
                radius: corners,
                spring: true,
            },
            Drawn {
                rim: Some(style.border),
                frosted: !style.high_contrast,
                give: Some(Give::default()),
                ..Drawn::default()
            },
        ))
        .children(symbol.map(|symbol| icon(symbol, 16.).relative().text_color(style.muted)))
        .child(
            div()
                .relative()
                .whitespace_nowrap()
                .when(stacked, |label| label.line_height(text::CAPTION.line_px()))
                .child(label),
        );
    match disabled {
        true => button.opacity(0.5).aria_disabled(true),
        false => button.tab_index(0).on_click(move |_, window, cx| act(window, cx)),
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

            /// What showing a tab does (a click, a slide let go on it, Enter
            /// or Space): called with its index.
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
    /// The tabs in a pill over the window's foot, sharing its width: for narrow windows, in
    /// place of the header's [`ViewSwitcher`]. It goes in the page's
    /// [`floating_bar`](super::NavigationPage::floating_bar).
    ViewSwitcherBar,
    Look::Bar
);

switcher!(
    /// The tabs inside a page.
    InlineViewSwitcher,
    Look::Inline
);

impl ViewSwitcher {
    pub(crate) fn in_dialog(mut self, icons_only: bool, keyboard: bool) -> Self {
        self.switcher.icons_only = icons_only;
        self.switcher.keyboard = keyboard;
        self
    }
}

impl ViewSwitcherBar {
    /// Something to do from any of the views, such as going to today: `item` in a pill of
    /// its own before the tabs, which it isn't one of. An app's `each`
    /// ([`Self::build_with`]) is given it last, numbered as the tab after them.
    pub fn action(
        mut self,
        item: ViewSwitcherItem,
        act: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        self.switcher.action = Some((item, Box::new(act)));
        self
    }

    /// Whether the bar shows: on narrow windows
    /// ([`super::breakpoints::switcher_at_foot`]). Hidden, it's nothing.
    pub fn reveal(mut self, reveal: bool) -> Self {
        self.reveal = reveal;
        self
    }
}
