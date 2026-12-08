//! A page with nothing to show, or that couldn't load, as libadwaita's
//! `AdwStatusPage`: a large plain icon, a title, a line saying what to do
//! next, and whatever the app puts under it (a button or two), centred.
//!
//! The title is a name, not a sentence ("Folder Is Empty", "Can't Reach
//! the Store"); the description is a sentence. Its words wrap in a column
//! at most [`DESCRIPTION_MAX`] wide, narrower on a phone.
//!
//! Screen readers hear a group named by its title, its description as its
//! description, with the title as a level 1 heading to jump to. It takes
//! no keyboard focus itself; what's under it is the app's.

use crate::icons::icon;
use crate::style::{Style, TextSize, text};
use skaero::prelude::*;
use skaero::{AnyElement, App, Div, FontWeight, SharedString, Stateful, Window, div, px};

/// The icon's size, drawn muted.
pub const ICON: f32 = 72.;
/// A compact page's icon.
pub const COMPACT_ICON: f32 = 40.;
/// The widest its description runs.
pub const DESCRIPTION_MAX: f32 = 360.;
/// Its title's size: between a dialog's title and a page's large title.
const TITLE: TextSize = TextSize {
    size: 20.,
    line: 26.,
};

/// A page saying how things stand:
/// `StatusPage::new("folder-empty", "Folder Is Empty").icon("folder")
/// .description("Drop files here, or paste with Ctrl+V.")`.
///
/// It fills what it's put in, its content centred both ways. Compact
/// ([`StatusPage::compact`]), it's smaller and sized to its content, for a
/// part of a page (a tab with nothing in it) rather than all of one.
#[derive(IntoElement)]
pub struct StatusPage {
    id: SharedString,
    title: SharedString,
    icon: Option<SharedString>,
    description: Option<SharedString>,
    compact: bool,
    narrow: bool,
    children: Vec<AnyElement>,
}

impl StatusPage {
    /// The page called `id` (its element id and debug selector), titled
    /// `title`.
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        StatusPage {
            id: id.into(),
            title: title.into(),
            icon: None,
            description: None,
            compact: false,
            narrow: false,
            children: Vec::new(),
        }
    }

    /// The icon above the title, by name.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// The line under the title: what to do next.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        let description = description.into();
        self.description = (!description.is_empty()).then_some(description);
        self
    }

    /// Smaller, and sized to its content rather than filling the page.
    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    /// At a phone's width (`navigation::Layout::Phone`): tighter round its
    /// edges.
    pub fn narrow(mut self, narrow: bool) -> Self {
        self.narrow = narrow;
        self
    }

    pub fn build(self, style: &Style) -> Stateful<Div> {
        let StatusPage {
            id,
            title,
            icon: symbol,
            description,
            compact,
            narrow,
            children,
        } = self;
        let selector = id.clone();
        let edge = if narrow { 16. } else { 24. };
        let title_size = if compact { text::TITLE } else { TITLE };
        div()
            .id(id.clone())
            .debug_selector(move || selector.to_string())
            .role(skaero::Role::Group)
            .aria_label(title.clone())
            .when_some(description.clone(), |page, description| {
                page.aria_description(description)
            })
            .when(!compact, |page| page.size_full())
            .w_full()
            .p(px(edge))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(if compact { 6. } else { 10. }))
            .text_center()
            .text_color(style.text)
            .font_family(style.font.clone())
            .children(symbol.map(|name| {
                let size = if compact { COMPACT_ICON } else { ICON };
                icon(name, size)
                    .mb(px(if compact { 4. } else { 8. }))
                    .text_color(style.muted)
                    .opacity(0.6)
            }))
            .child(
                div()
                    .id(skaero::ElementId::Name(format!("{id}-title").into()))
                    .role(skaero::Role::Heading)
                    .aria_level(1)
                    .aria_label(title.clone())
                    .max_w_full()
                    .text_size(title_size.px())
                    .line_height(title_size.line_px())
                    .font_weight(FontWeight::BOLD)
                    .child(title),
            )
            .children(description.map(|description| {
                div()
                    .max_w(px(DESCRIPTION_MAX))
                    .text_size(text::BODY.px())
                    .line_height(text::BODY.line_px())
                    .font_weight(FontWeight::NORMAL)
                    .text_color(style.muted)
                    .child(description)
            }))
            .when(!children.is_empty(), |page| {
                page.child(
                    div()
                        .mt(px(if compact { 8. } else { 14. }))
                        .flex()
                        .flex_wrap()
                        .justify_center()
                        .gap(px(8.))
                        .children(children),
                )
            })
    }
}

impl ParentElement for StatusPage {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for StatusPage {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.build(cx.global::<Style>())
    }
}
