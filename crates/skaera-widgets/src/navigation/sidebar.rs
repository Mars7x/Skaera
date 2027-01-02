//! A sidebar: places to go, in sections under headings, each a row with an
//! icon, a title and, at its end, a count or a note.
//!
//! The row you're on is filled grey; choosing another, the fill fades out
//! of the old row and into the new one, each where it is: nothing slides
//! between rows. A row lights under the pointer and darkens as it's
//! pressed. A disabled row is drawn faded and can't be chosen. Sections can
//! sit at the sidebar's foot ([`Sidebar::footer_section`]), as Settings
//! does in Cubby's, with anything the app puts just above them
//! ([`Sidebar::footer`]).
//!
//! Screen readers hear a navigation landmark (named by its `label`) holding
//! a list per section, named by its heading, which is a heading too, to
//! jump between sections by. Each row is a list item named by its title,
//! saying whether it's selected, its place in its section, and its count or
//! note as its description. Each row is a Tab stop that Enter and Space
//! choose; Up and Down move between rows, Home and End to the first and
//! last.
//!
//! The sidebar is its rows: it doesn't scroll itself. Put it in the
//! sidebar page's scrolled content.

use crate::feedback::Badge;
use crate::icons::icon;
use crate::press::{Drawn, Fill, drawn_press_fill};
use crate::style::{Style, size, text};
use skaera::prelude::*;
use skaera::{
    AnyElement, App, ClickEvent, Div, ElementId, FontWeight, SharedString, Stateful, Window, div,
    px,
};
use std::rc::Rc;

type Handler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// An icon's edge, and a logo's.
const ICON: f32 = 16.;
const LOGO: f32 = 20.;

/// A row: where it goes and how it reads.
pub struct SidebarItem {
    id: ElementId,
    title: SharedString,
    icon: Option<SharedString>,
    logo: bool,
    suffix: Option<SharedString>,
    count: Option<usize>,
    end: Option<AnyElement>,
    under: Option<AnyElement>,
    selected: bool,
    swiped: Option<f32>,
    disabled: bool,
    dimmed: bool,
    on_activate: Option<Handler>,
}

impl SidebarItem {
    /// A row with element id `id` (unique in the window: it keeps the row's
    /// hover and press between frames), titled `title`.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        SidebarItem {
            id: id.into(),
            title: title.into(),
            icon: None,
            logo: false,
            suffix: None,
            count: None,
            end: None,
            under: None,
            selected: false,
            swiped: None,
            disabled: false,
            dimmed: false,
            on_activate: None,
        }
    }

    /// Its element id.
    pub fn id(&self) -> &ElementId {
        &self.id
    }

    /// The icon before its title.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self.logo = false;
        self
    }

    /// A service's logo in the icon's place, drawn larger (20 points to an
    /// icon's 16) about the same centre: its lettering needs the room, and
    /// the titles stay in line.
    pub fn logo(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self.logo = true;
        self
    }

    /// A count or a note at its end, muted: how many it holds, or "Offline".
    pub fn suffix(mut self, suffix: impl Into<SharedString>) -> Self {
        self.suffix = Some(suffix.into());
        self
    }

    /// A count at its end in a neutral pill ([`crate::Badge`]), while it's
    /// more than none: what waits there. Screen readers hear it as the
    /// row's description; its debug selector is `{id}-count`.
    pub fn count(mut self, count: usize) -> Self {
        self.count = (count > 0).then_some(count);
        self
    }

    /// Something of the app's at its end, after any suffix and count.
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end = Some(end.into_any_element());
        self
    }

    /// Something of the app's under its icon and title, over its fill, to
    /// fill the row: what says a drag over it would be taken
    /// ([`crate::collections::spring_fill`]). As a child added to the built
    /// row it would be drawn over them.
    pub fn under(mut self, under: impl IntoElement) -> Self {
        self.under = Some(under.into_any_element());
        self
    }

    /// Whether it's the row you're on.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// How far a swipe has brought its place in, or left of it on the way
    /// out, 0 to 1: its fill is that strong, at once, so the rows either
    /// side of a swipe fade across with the fingers. `None`, its own state,
    /// is as [`SidebarItem::selected`] has it.
    pub fn swiped(mut self, part: Option<f32>) -> Self {
        self.swiped = part.map(|part| part.clamp(0., 1.));
        self
    }

    /// Drawn faded, taking no clicks or focus.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Drawn muted, brightening under the pointer, but still chosen as any
    /// row: a place that's there but not open, such as a drive that isn't
    /// mounted.
    pub fn dimmed(mut self, dimmed: bool) -> Self {
        self.dimmed = dimmed;
        self
    }

    /// What choosing it does: a click, or Enter or Space. Taken with the
    /// click, so `cx.listener` makes one.
    pub fn on_activate(
        mut self,
        activate: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_activate = Some(Rc::new(activate));
        self
    }
}

/// Rows under an optional heading.
#[derive(Default)]
pub struct SidebarSection {
    title: Option<SharedString>,
    items: Vec<SidebarItem>,
}

impl SidebarSection {
    pub fn new() -> Self {
        SidebarSection::default()
    }

    /// A section headed `title`.
    pub fn titled(title: impl Into<SharedString>) -> Self {
        SidebarSection {
            title: Some(title.into()),
            items: Vec::new(),
        }
    }

    /// Adds a row, after any earlier one.
    pub fn item(mut self, item: SidebarItem) -> Self {
        self.items.push(item);
        self
    }

    /// Adds rows, after any earlier ones.
    pub fn items(mut self, items: impl IntoIterator<Item = SidebarItem>) -> Self {
        self.items.extend(items);
        self
    }

    /// Whether it has no rows.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// A sidebar: `Sidebar::new(id).label(..).section(..)`.
#[derive(IntoElement)]
pub struct Sidebar {
    id: SharedString,
    label: Option<SharedString>,
    sections: Vec<SidebarSection>,
    footer: Option<AnyElement>,
    footer_sections: Vec<SidebarSection>,
    touch: bool,
}

/// A row's place among the rows that take the focus, and how many there are.
struct Rank {
    at: usize,
    of: usize,
}

impl Sidebar {
    /// A sidebar called `id`: its element id and debug selector.
    pub fn new(id: impl Into<SharedString>) -> Self {
        Sidebar {
            id: id.into(),
            label: None,
            sections: Vec::new(),
            footer: None,
            footer_sections: Vec::new(),
            touch: false,
        }
    }

    /// What screen readers call it: "Places", say.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Adds a section, after any earlier one.
    pub fn section(mut self, section: SidebarSection) -> Self {
        self.sections.push(section);
        self
    }

    /// Something of the app's at the sidebar's foot, above its footer
    /// sections: the download under way, say.
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }

    /// Adds a section at the sidebar's foot, kept there by the room above
    /// while everything fits.
    pub fn footer_section(mut self, section: SidebarSection) -> Self {
        self.footer_sections.push(section);
        self
    }

    /// Sized for a touchscreen.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// The sidebar drawn in `style`.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        self.build_with(style, |_, row| row)
    }

    /// The sidebar drawn in `style`, each row passed through `each` (with
    /// its element id) on its way in: for an app to give it a focus ring
    /// ([`crate::focus::Ring::control`]), a debug selector, a drop target
    /// or a menu.
    pub fn build_with(
        self,
        style: &Style,
        mut each: impl FnMut(&ElementId, Stateful<Div>) -> Stateful<Div>,
    ) -> Stateful<Div> {
        let Sidebar {
            id,
            label,
            sections,
            footer,
            footer_sections,
            touch,
        } = self;
        let of = sections
            .iter()
            .chain(&footer_sections)
            .flat_map(|section| &section.items)
            .filter(|item| !item.disabled)
            .count();
        let mut at = 0;
        let mut section = |index: usize, section: SidebarSection| {
            let SidebarSection { title, items } = section;
            let count = items.len();
            let rows: Vec<Stateful<Div>> = items
                .into_iter()
                .enumerate()
                .map(|(position, item)| {
                    let rank = Rank { at, of };
                    if !item.disabled {
                        at += 1;
                    }
                    let item_id = item.id.clone();
                    each(&item_id, row(item, position, count, rank, touch, style))
                })
                .collect();
            let list = div()
                .id(ElementId::Name(format!("{id}-section-{index}").into()))
                .role(skaera::Role::List)
                .when_some(title.clone(), |list, title| list.aria_label(title))
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(rows.into_iter().map(crate::motion::in_turn));
            div()
                .flex_none()
                .flex()
                .flex_col()
                .children(title.map(|title| crate::motion::turns::heading(heading(&id, index, title, style))))
                .child(list)
        };
        let body: Vec<Div> = sections
            .into_iter()
            .enumerate()
            .map(|(index, s)| section(index, s))
            .collect();
        let start = body.len();
        let foot: Vec<Div> = footer_sections
            .into_iter()
            .enumerate()
            .map(|(index, s)| section(start + index, s))
            .collect();
        let has_foot = footer.is_some() || !foot.is_empty();
        let selector = id.clone();
        div()
            .id(id)
            .debug_selector(move || selector.to_string())
            .role(skaera::Role::Navigation)
            .when_some(label, |sidebar, label| sidebar.aria_label(label))
            // As tall as its rows, or with a footer the room it's given, so
            // the footer keeps to the foot while everything fits.
            .flex_shrink_0()
            .when(has_foot, |sidebar| sidebar.flex_grow())
            .flex()
            .flex_col()
            .gap(px(4.))
            .children(body)
            .when(has_foot, |sidebar| {
                sidebar.child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .gap(px(8.))
                        .pt(px(8.))
                        .children(footer)
                        .children(foot),
                )
            })
    }
}

impl RenderOnce for Sidebar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style)
    }
}

/// A section's heading: small, bold and muted, and a heading to screen
/// readers.
fn heading(id: &str, index: usize, title: SharedString, style: &Style) -> Stateful<Div> {
    div()
        .id(ElementId::Name(format!("{id}-heading-{index}").into()))
        .role(skaera::Role::Heading)
        .aria_level(2)
        .aria_label(title.clone())
        .flex_none()
        .px(px(12.))
        .pt(px(12.))
        .pb(px(6.))
        .text_size(text::CAPTION.px())
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(style.muted)
        .child(title)
}

/// A row's fill. One fill all through, swiped or not: with another for the
/// swipe, its own would still be where it was before and fade over again as
/// the page landed.
fn row_fill(
    id: String,
    selected: bool,
    swiped: Option<f32>,
    disabled: bool,
    touch: bool,
    style: &Style,
) -> impl IntoElement {
    let style = &style.on(style.sidebar);
    let clear = style.hover.opacity(0.);
    let chosen = |rest| Fill {
        rest,
        hover: rest,
        pressed: rest,
        radius: crate::style::radius::control_highlight(touch),
        spring: false,
    };
    let fill = match swiped {
        Some(part) => chosen(style.selected.opacity(part)),
        None => Fill {
            hover: match (disabled, selected) {
                (true, _) => clear,
                (false, true) => style.pressed,
                (false, false) => style.hover,
            },
            pressed: if disabled { clear } else { style.pressed },
            ..chosen(if selected { style.selected } else { clear })
        },
    };
    drawn_press_fill(
        id,
        fill,
        Drawn {
            follows: swiped.map(|_| style.sidebar),
            ..Drawn::default()
        },
    )
}

/// A row as drawn: its fill, icon, title and end.
fn row(
    item: SidebarItem,
    position: usize,
    count: usize,
    rank: Rank,
    touch: bool,
    style: &Style,
) -> Stateful<Div> {
    let SidebarItem {
        id,
        title,
        icon: symbol,
        logo,
        suffix,
        count: waiting,
        end,
        under,
        selected,
        swiped,
        disabled,
        dimmed,
        on_activate,
    } = item;
    let description = suffix.clone().or_else(|| waiting.map(Badge::text));
    let count_id = id.to_string();
    let ink = if dimmed { style.muted } else { style.text };
    let fill_id = format!("sidebar-row-{id:?}");
    // A dimmed row's words and icon brighten with its fill.
    let bright = if disabled { ink } else { style.text };
    let inked = |child: Div| crate::press::ink(fill_id.clone(), ink, bright, child);
    let mut row = div()
        .id(id)
        .role(skaera::Role::ListItem)
        .aria_label(title.clone())
        .aria_selected(selected)
        .aria_position_in_set(position + 1)
        .aria_size_of_set(count)
        .when_some(description, |row, description| {
            row.aria_description(description)
        })
        .relative()
        .flex_none()
        .h(px(size::control_height(touch)))
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(12.))
        // Concentric with the window's corners, as a group's rows are.
        .rounded(px(crate::style::radius::control_highlight(touch)))
        .text_size(text::BODY.px())
        .font_weight(FontWeight::MEDIUM)
        .text_color(ink)
        // Filled when it's the row you're on, lit under the pointer: a
        // choice made or unmade fades, with no spring and no slide. Part way
        // through a swipe it's as far as the swipe is, with no fade to lag
        // behind it.
        .child(
            div()
                .absolute()
                .inset_0()
                .when(swiped.is_some(), |fill| {
                    let selector = format!("{count_id}-swiped");
                    fill.debug_selector(move || selector)
                })
                .child(row_fill(fill_id.clone(), selected, swiped, disabled, touch, style)),
        )
        .children(under.map(|under| div().absolute().inset_0().child(under)))
        .children(symbol.map(|name| {
            // A dimmed row's icon takes its text's colour, brightening with
            // it under the pointer.
            let edge = if logo { LOGO } else { ICON };
            let icon = icon(name, edge)
                .relative()
                .mx(px((ICON - edge) / 2.))
                .debug_selector(|| format!("{count_id}-icon"));
            inked(if dimmed {
                icon
            } else {
                icon.text_color(style.muted)
            })
        }))
        .child(inked(div().relative().flex_1().min_w_0().truncate().child(title)))
        .children(suffix.map(|suffix| {
            div()
                .relative()
                .flex_none()
                .text_size(text::CAPTION.px())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(style.muted)
                .child(suffix)
        }))
        .children(waiting.map(|waiting| {
            let selector = format!("{count_id}-count");
            let row = style.on(style.sidebar).selected;
            Badge::new(waiting)
                .on_fill(selected)
                .build(&if selected { style.on(row) } else { style.clone() })
                .debug_selector(move || selector)
        }))
        .children(end.map(|end| div().relative().flex_none().child(end)));
    if disabled {
        return row.opacity(0.5).aria_disabled(true);
    }
    row = row.tab_index(0).on_key_down(move |event, window, cx| {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let last = rank.of.saturating_sub(1);
        let to = match event.keystroke.key.as_str() {
            "up" if rank.at > 0 => rank.at - 1,
            "down" if rank.at < last => rank.at + 1,
            "home" => 0,
            "end" => last,
            _ => return,
        };
        cx.stop_propagation();
        super::move_focus(rank.at, to, window);
    });
    match on_activate {
        Some(activate) => row.on_click(move |event, window, cx| activate(event, window, cx)),
        None => row,
    }
}
