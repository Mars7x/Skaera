//! A toolbar view: bars along the top (a [`HeaderBar`](crate::HeaderBar), a
//! search bar) and the foot (a [`ViewSwitcherBar`](super::ViewSwitcherBar), an
//! action bar) round the content between them.
//!
//! Content scrolled under the top bar gives it a soft shadow, and content
//! running on below the bottom bar casts one up over it, each easing in and
//! out with the scroll ([`ToolbarView::scroll`]). Where the view already
//! lies on blur, such as Cubby's game page over its art, the top bar can be
//! frosted instead ([`ToolbarView::frosted`]): the content runs on under it
//! and shows through, blurred.
//!
//! A view whose content doesn't scroll by one [`ScrollHandle`] it can
//! watch (pages that scroll their own way, rows under a header outside
//! the view) gives each edge's shadow its source itself
//! ([`ToolbarView::top_shadow`], [`ToolbarView::bottom_shadow`]): the same
//! 14-point feather, its strength from a scroll or worked out by the app.
//! Apps never place shadows of their own.
//!
//! The view itself isn't heard by screen readers: its bars and content
//! are, in their order, top to bottom. It has no keys of its own; its top
//! bars, content and bottom bars are each a focus section, a stop for Tab
//! ([`skaera::InteractiveElement::focus_section`]).

use super::floating::Floating;
use super::grow::Cast;
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    AnyElement, Bounds, Div, ElementId, Hsla, ScrollHandle, SharedString, Stateful, div, px,
};

/// How far a frosted top bar blurs what's under it.
pub use crate::style::FROST_BLUR;
/// How much of the bar's colour a frosted bar keeps over the blur.
const FROST_TINT: f32 = 0.62;
/// How tall the shadows under the top bars and over the bottom ones are.
pub const SHADOW_HEIGHT: f32 = 14.;

/// What sets the strength of the shadow along one edge of a toolbar view's
/// content ([`ToolbarView::top_shadow`], [`ToolbarView::bottom_shadow`]).
#[derive(Clone)]
pub enum EdgeShadow {
    /// A scroll the view watches, as [`ToolbarView::scroll`]'s: the shadow
    /// eases in and out by itself as the content scrolls past the edge.
    Scroll(ScrollHandle),
    /// A strength the app works out and eases itself, from none (0) to
    /// whole (1), for content that scrolls its own way; none draws nothing.
    Strength(f32),
}

/// A toolbar view: `ToolbarView::new(id).top_bar(..).content(..)`.
#[derive(IntoElement)]
pub struct ToolbarView {
    id: SharedString,
    top: Vec<AnyElement>,
    bottom: Vec<AnyElement>,
    floating: Option<AnyElement>,
    content: Option<AnyElement>,
    scroll: Option<ScrollHandle>,
    top_shadow: Option<EdgeShadow>,
    bottom_shadow: Option<EdgeShadow>,
    shadow_colour: Option<Hsla>,
    shadow_inset: f32,
    content_top: f32,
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
            floating: None,
            content: None,
            scroll: None,
            top_shadow: None,
            bottom_shadow: None,
            shadow_colour: None,
            shadow_inset: 0.,
            content_top: 0.,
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

    /// The bar that floats over the content's foot, as a phone's tabs do
    /// ([`ViewSwitcherBar`](super::ViewSwitcherBar), or an [`ActionBar`](super::ActionBar)
    /// that is a [`pill`](super::ActionBar::pill)). The content runs on under it and
    /// fades away. What scrolls leaves room for it at its end ([`FloatingRoom`](super::FloatingRoom)).
    pub fn floating_bar(mut self, bar: impl IntoElement) -> Self {
        self.floating = Some(bar.into_any_element());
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

    /// The shadow under the top bars, set by `shadow` in place of
    /// [`ToolbarView::scroll`]'s. Given, it's drawn along the content's top
    /// whether or not the view has top bars of its own: a view under a
    /// header outside it (a page sliding under a fixed header) shows it
    /// there.
    pub fn top_shadow(mut self, shadow: EdgeShadow) -> Self {
        self.top_shadow = Some(shadow);
        self
    }

    /// The shadow over the bottom bars, set by `shadow` in place of
    /// [`ToolbarView::scroll`]'s. Only ever under a bottom bar: content
    /// running on past the window's own foot casts none (it read as a stray
    /// shadow with no bar to cast it).
    pub fn bottom_shadow(mut self, shadow: EdgeShadow) -> Self {
        self.bottom_shadow = Some(shadow);
        self
    }

    /// The shadows' colour at their darkest, where the app's look has its
    /// own; otherwise the standard one (black, 5%, or 19% dark).
    pub fn shadow_colour(mut self, colour: impl Into<Hsla>) -> Self {
        self.shadow_colour = Some(colour.into());
        self
    }

    /// Keeps the shadows `inset` points clear of the content's sides, where
    /// the app keeps them off an outline there; by default they run right
    /// to both sides.
    pub fn shadow_inset(mut self, inset: f32) -> Self {
        self.shadow_inset = inset;
        self
    }

    /// Where the content keeps a strip of its own fixed at its top, `height`
    /// points tall (a list's column titles), the top shadow falls below it,
    /// over the rows that scroll under it.
    pub fn content_top(mut self, height: f32) -> Self {
        self.content_top = height;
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
            floating,
            content,
            scroll,
            top_shadow,
            bottom_shadow,
            shadow_colour,
            shadow_inset,
            content_top,
            frosted,
            background,
            palette,
        } = self;
        let style = palette.as_ref().unwrap_or(style);
        let shadow = shadow_colour.unwrap_or_else(|| crate::window::shadow_colour(style));
        let part = |name: &str| SharedString::from(format!("{id}-{name}"));
        let has_top = !top.is_empty();
        let has_bottom = !bottom.is_empty();
        let top_bars = |bars: Vec<AnyElement>| {
            let selector = part("top");
            div()
                .id(ElementId::Name(selector.clone()))
                .debug_selector(move || selector.to_string())
                .focus_section()
                .flex_none()
                .flex()
                .flex_col()
                .children(bars)
        };
        let mut body = div()
            .id(ElementId::Name(part("content")))
            .focus_section()
            .debug_selector({
                let selector = part("content");
                move || selector.to_string()
            })
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col();
        // A frosted bar lies over the content, which runs on under it.
        let (over, above) = if frosted && has_top {
            let bar = top_bars(top)
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .map(|bar| match style.high_contrast {
                    true => bar.bg(style.main),
                    false => crate::style::frost(bar, 1.).bg(style.main.opacity(FROST_TINT)),
                });
            (Some(bar), None)
        } else {
            (None, has_top.then(|| top_bars(top)))
        };
        // Each edge's shadow from its own source where the app gave one,
        // else from the content's scroll where there are bars to cast it.
        let top_shadow = top_shadow.or_else(|| {
            scroll
                .clone()
                .filter(|_| above.is_some())
                .map(EdgeShadow::Scroll)
        });
        // A picture on its way from here to another page goes with it.
        let cast = match &top_shadow {
            Some(EdgeShadow::Scroll(scroll)) => Some(Cast {
                scroll: scroll.clone(),
                colour: shadow,
                at: Bounds::default(),
            }),
            _ => None,
        };
        let within = |mark: skaera::Canvas<()>| mark.absolute().inset_0();
        body = body
            .child(within(Cast::over_what_follows(cast, content_top)))
            .children(content.map(|content| match floating {
                Some(_) => super::floating::over(content).into_any_element(),
                None => content,
            }))
            .child(within(Cast::ends()));
        let bottom_shadow = bottom_shadow
            .or_else(|| scroll.map(EdgeShadow::Scroll))
            .filter(|_| has_bottom);
        let edge = |source: EdgeShadow, edge: skaera::ShadowEdge| {
            let name = part(match edge {
                skaera::ShadowEdge::Top => "top-shadow",
                skaera::ShadowEdge::Bottom => "bottom-shadow",
            });
            let place = |shadow: Div| {
                let selector = name.clone();
                let shadow = shadow
                    .absolute()
                    .left(px(shadow_inset))
                    .right(px(shadow_inset))
                    .h(px(SHADOW_HEIGHT))
                    .debug_selector(move || selector.to_string());
                match edge {
                    skaera::ShadowEdge::Top => shadow.top(px(content_top)),
                    skaera::ShadowEdge::Bottom => shadow.bottom_0(),
                }
            };
            match source {
                EdgeShadow::Scroll(scroll) => Some(
                    place(div()).child(
                        skaera::scroll_shadow(ElementId::Name(name.clone()), scroll, edge, shadow)
                            .size_full(),
                    ),
                ),
                EdgeShadow::Strength(strength) if strength > 0. => {
                    Some(place(div()).bg(edge_gradient(edge, shadow, strength)))
                }
                EdgeShadow::Strength(_) => None,
            }
        };
        body = body
            .children(top_shadow.and_then(|source| edge(source, skaera::ShadowEdge::Top)))
            .children(bottom_shadow.and_then(|source| edge(source, skaera::ShadowEdge::Bottom)));
        let body = body.children(over).children(floating.map(|bar| Floating {
            id: part("floating"),
            bar,
            page: background.unwrap_or(style.main),
            high_contrast: style.high_contrast,
        }));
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
                        .focus_section()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .children(bottom),
                )
            })
    }
}

/// A shadow's feather at `strength`: `colour`, so far, at `edge`, fading to
/// clear across it, as [`skaera::scroll_shadow`] paints its own.
pub(super) fn edge_gradient(edge: skaera::ShadowEdge, colour: Hsla, strength: f32) -> skaera::Background {
    let darkest = Hsla {
        a: colour.a * strength.clamp(0., 1.),
        ..colour
    };
    skaera::linear_gradient(
        if edge == skaera::ShadowEdge::Top { 180. } else { 0. },
        skaera::linear_color_stop(darkest, 0.),
        skaera::linear_color_stop(Hsla { a: 0., ..colour }, 1.),
    )
}

impl RenderOnce for ToolbarView {
    fn render(self, _: &mut skaera::Window, cx: &mut skaera::App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style)
    }
}
