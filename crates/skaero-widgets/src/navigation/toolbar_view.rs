//! A toolbar view, as libadwaita's `AdwToolbarView`: bars along the top
//! (a [`HeaderBar`](crate::HeaderBar), a search bar) and the foot (a
//! [`ViewSwitcherBar`](super::ViewSwitcherBar), an action bar) round the
//! content between them.
//!
//! Content scrolled under the top bar gives it a soft shadow, and content
//! running on below the bottom bar casts one up over it, each easing in and
//! out with the scroll ([`ToolbarView::scroll`]). Where the view already
//! lies on blur, such as Skiff's game page over its art, the top bar can be
//! frosted instead ([`ToolbarView::frosted`]): the content runs on under it
//! and shows through, blurred.
//!
//! The view itself isn't heard by screen readers: its bars and content
//! are, in their order, top to bottom. It has no keys of its own.

use crate::style::Style;
use skaero::prelude::*;
use skaero::{AnyElement, Div, ElementId, Hsla, ScrollHandle, SharedString, Stateful, div, px};

/// How far a frosted top bar blurs what's under it.
pub const FROST_BLUR: f32 = 18.;
/// How much of the bar's colour a frosted bar keeps over the blur.
const FROST_TINT: f32 = 0.62;

/// A toolbar view: `ToolbarView::new(id).top_bar(..).content(..)`.
#[derive(IntoElement)]
pub struct ToolbarView {
    id: SharedString,
    top: Vec<AnyElement>,
    bottom: Vec<AnyElement>,
    content: Option<AnyElement>,
    scroll: Option<ScrollHandle>,
    frosted: bool,
    background: Option<Hsla>,
    palette: Option<Style>,
}

impl ToolbarView {
    /// A toolbar view called `id`: its element id and debug selector, and
    /// the start of its parts' (`{id}-content`, `{id}-top`, `{id}-bottom`).
    pub fn new(id: impl Into<SharedString>) -> Self {
        ToolbarView {
            id: id.into(),
            top: Vec::new(),
            bottom: Vec::new(),
            content: None,
            scroll: None,
            frosted: false,
            background: None,
            palette: None,
        }
    }

    /// Adds a bar along the top, under any earlier one.
    pub fn top_bar(mut self, bar: impl IntoElement) -> Self {
        self.top.push(bar.into_any_element());
        self
    }

    /// Adds a bar along the foot, under any earlier one.
    pub fn bottom_bar(mut self, bar: impl IntoElement) -> Self {
        self.bottom.push(bar.into_any_element());
        self
    }

    /// What lies between the bars. It fills the room they leave.
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_any_element());
        self
    }

    /// The content's scroll: the top bar has a shadow while it's scrolled
    /// down, and the bottom bars one while there's more beneath.
    pub fn scroll(mut self, scroll: &ScrollHandle) -> Self {
        self.scroll = Some(scroll.clone());
        self
    }

    /// Frosts the top bars: the content runs on under them, blurred, in
    /// place of the shadow. Only for a view that's already on blur, such
    /// as a page over art; elsewhere the bars stay solid. The content
    /// starts under the bars, so it keeps its own room for them at its top
    /// (the header's height, [`crate::style::size::header_height`]).
    pub fn frosted(mut self, frosted: bool) -> Self {
        self.frosted = frosted;
        self
    }

    /// The view's colour, behind its bars and content; clear by default.
    pub fn background(mut self, colour: impl Into<Hsla>) -> Self {
        self.background = Some(colour.into());
        self
    }

    /// The palette to draw in, where the view has its own; otherwise the
    /// [`Style`] global's.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// The view drawn in `style`.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        let ToolbarView {
            id,
            top,
            bottom,
            content,
            scroll,
            frosted,
            background,
            palette,
        } = self;
        let style = palette.as_ref().unwrap_or(style);
        let shadow = crate::window::shadow_colour(style);
        let part = |name: &str| SharedString::from(format!("{id}-{name}"));
        let has_top = !top.is_empty();
        let has_bottom = !bottom.is_empty();
        let top_bars = |bars: Vec<AnyElement>| {
            let selector = part("top");
            div()
                .id(ElementId::Name(selector.clone()))
                .debug_selector(move || selector.to_string())
                .flex_none()
                .flex()
                .flex_col()
                .children(bars)
        };
        let mut body = div()
            .id(ElementId::Name(part("content")))
            .debug_selector({
                let selector = part("content");
                move || selector.to_string()
            })
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .children(content);
        // A frosted bar lies over the content, which runs on under it.
        let (over, above) = if frosted && has_top {
            let bar = top_bars(top)
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .backdrop_blur(px(FROST_BLUR))
                .bg(style.main.opacity(FROST_TINT));
            (Some(bar), None)
        } else {
            (None, has_top.then(|| top_bars(top)))
        };
        if let Some(scroll) = scroll {
            if above.is_some() {
                body = body.child(
                    skaero::scroll_shadow(
                        part("top-shadow"),
                        scroll.clone(),
                        skaero::ShadowEdge::Top,
                        shadow,
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(14.)),
                );
            }
            if has_bottom {
                body = body.child(
                    skaero::scroll_shadow(
                        part("bottom-shadow"),
                        scroll,
                        skaero::ShadowEdge::Bottom,
                        shadow,
                    )
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(14.)),
                );
            }
        }
        let body = body.children(over);
        let selector = id.clone();
        div()
            .id(ElementId::Name(id.clone()))
            .debug_selector(move || selector.to_string())
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .when_some(background, |view, colour| view.bg(colour))
            .children(above)
            .child(body)
            .when(has_bottom, |view| {
                let selector = part("bottom");
                view.child(
                    div()
                        .id(ElementId::Name(selector.clone()))
                        .debug_selector(move || selector.to_string())
                        .flex_none()
                        .flex()
                        .flex_col()
                        .children(bottom),
                )
            })
    }
}

impl RenderOnce for ToolbarView {
    fn render(self, _: &mut skaero::Window, cx: &mut skaero::App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style)
    }
}
