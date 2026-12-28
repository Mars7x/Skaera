//! Split views: a sidebar beside the content.
//!
//! On a desktop the sidebar runs the window's full height, flush with its
//! edge, set apart from the content by its own colour alone: no line is
//! drawn between them. Its edge keeps a clear point of border, so an app
//! that shows a faint line there (over art, where both sides share one
//! colour) can fade one in without moving anything.
//! It never floats as an inset card, and never slides over the content on
//! a scrim. Below a breakpoint ([`super::breakpoints`]) the app collapses
//! the view, and it becomes a [`NavigationView`](super::NavigationView) of
//! two pages: the sidebar fills the window, and choosing in it pushes the
//! content full screen, with Back in its header.
//!
//! The two differ. In a `NavigationSplitView` the sidebar is where you start:
//! collapsed, it's the first page and the content the pushed one. An
//! `OverlaySplitView`'s sidebar can be hidden and shown
//! ([`OverlaySplitView::show_sidebar`]) and can sit at either side; collapsed,
//! the content is the first page and the sidebar the one pushed over it. A
//! sidebar shown or hidden on a desktop slides at its edge, and the content
//! gives or takes the room.
//!
//! As either collapses, the page that stays grows to fill the window and the
//! other gives up its room, and back again as it's widened: the app only says
//! `collapsed`.
//!
//! Neither is heard by screen readers itself: its pages are, the sidebar
//! first. Collapsed, the keys are a navigation view's: Back, Alt+Left, the
//! mouse's back button and Escape go back to the first page.

use super::breakpoints::SPLIT;
use super::navigation_view::{
    Handler, Look, Moves, NavigationPage, navigation_keys, stack, swiped,
};
use super::swipe::SwipeState;
use crate::focus::Ring;
use crate::island::island;
use crate::motion::{self, Glide};
use crate::style::Style;
use skaera::prelude::*;
use skaera::{App, Div, ElementId, Entity, Hsla, SharedString, Stateful, Window, div, px};
use std::rc::Rc;

/// A sidebar's width when the app gives none: the mockups' 224 points.
pub const SIDEBAR_WIDTH: f32 = 224.;

/// Which side of the content an [`OverlaySplitView`]'s sidebar is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SidebarPosition {
    #[default]
    Start,
    End,
}

/// How far a split view is from side by side, as it collapses.
#[derive(Clone, Copy)]
enum Beside {
    /// This much of the sidebar shows, from its edge of the window.
    Sidebar(f32),
    /// The sidebar has this much of the content's room too.
    Grown(f32),
}

/// What both split views share: their pages, their look, and their
/// sidebar's.
struct Split {
    id: SharedString,
    sidebar: Option<NavigationPage>,
    content: Option<NavigationPage>,
    collapsed: bool,
    width: f32,
    sidebar_background: Option<Hsla>,
    divider: Option<Hsla>,
    touch: bool,
    ring: Option<Ring>,
    back_icon: SharedString,
    palette: Option<Style>,
    swipe: Option<SwipeState>,
}

impl Split {
    fn new(id: SharedString) -> Self {
        Split {
            id,
            sidebar: None,
            content: None,
            collapsed: false,
            width: SIDEBAR_WIDTH,
            sidebar_background: None,
            divider: None,
            touch: false,
            ring: None,
            back_icon: "go-previous".into(),
            palette: None,
            swipe: None,
        }
    }

    fn look(&mut self, cx: &App) -> Look {
        Look {
            style: self
                .palette
                .take()
                .unwrap_or_else(|| cx.global::<Style>().clone()),
            touch: self.touch,
            ring: self.ring.clone(),
            back_icon: self.back_icon.clone(),
        }
    }

    /// How far it's collapsed, 0 to 1, on its way there or back.
    fn collapse(&self, window: &mut Window, cx: &mut App) -> f32 {
        let (animate, to) = (motion::animate(cx), f32::from(self.collapsed));
        let key = ElementId::Name(format!("{}-collapse", self.id).into());
        let glide = window.use_keyed_state(key, cx, |_, _| Glide::new(to));
        let (at, moving) = glide.update(cx, |glide, _| {
            glide.head_for(to, animate);
            glide.sample(motion::now())
        });
        if moving {
            motion::next_frame(window);
        }
        if at < 1. {
            // Whichever page it collapses to next is there already.
            self.moves(window, cx)
                .update(cx, |moves, _| *moves = Moves::default());
        }
        at.clamp(0., 1.)
    }

    /// The moves between its pages, collapsed.
    fn moves(&self, window: &mut Window, cx: &mut App) -> Entity<Moves> {
        let key = ElementId::Name(format!("{}-moves", self.id).into());
        window.use_keyed_state(key, cx, |_, _| Moves::default())
    }

    /// Side by side: the sidebar (at `end` or the start) full height on its
    /// colour, with a clear edge on its content side, and the content beside
    /// it, `beside` saying how much of each there is. The window buttons go to
    /// the header at each edge.
    ///
    /// What's `leaving` takes neither the pointer nor the keyboard: the page
    /// that stays may have the same things in it.
    fn wide(
        &mut self,
        look: &Look,
        (beside, leaving): (Beside, bool),
        end: bool,
        cx: &App,
    ) -> Stateful<Div> {
        let (sidebar_shown, grown) = match beside {
            Beside::Sidebar(shown) => (shown, 0.),
            Beside::Grown(grown) => (1., grown),
        };
        let id = self.id.clone();
        let style = &look.style;
        let sidebar = self.sidebar.take().filter(|_| sidebar_shown > 0.);
        let has_sidebar = sidebar.is_some();
        let sidebar = sidebar.map(|page| {
            let selector = format!("{id}-sidebar");
            // Nearly all of the window's, it has the buttons at both edges.
            let all = grown > 0.95;
            let buttons = (!end || all, end || all);
            // Collapsed, it's in the window's colour, as any page.
            let whole = page.background.unwrap_or(style.main);
            let colour = self.sidebar_background.unwrap_or(style.sidebar);
            let pane = div()
                .id(ElementId::Name(selector.clone().into()))
                .debug_selector(move || selector)
                .flex_none()
                .w(px(self.width))
                .when(grown > 0., |mut pane| {
                    pane.style().flex_grow = Some(grown);
                    pane
                })
                .h_full()
                .min_h_0()
                .flex()
                .flex_col()
                .bg(colour.blend(whole.opacity(grown)))
                .map(|pane| {
                    // Clear unless the app asks for a line: the two colours
                    // already part the sidebar from the content.
                    let divider = self.divider.unwrap_or(skaera::transparent_black());
                    if end {
                        pane.border_l_1().border_color(divider)
                    } else {
                        pane.border_r_1().border_color(divider)
                    }
                })
                .child(
                    motion::layer(island(page.build(&id, None, buttons, look, cx)).size_full())
                        .inert(leaving && sidebar_shown < 1.),
                );
            if sidebar_shown >= 1. {
                return pane.into_any_element();
            }
            // Part way, its content edge leads and the rest is off the
            // window, at its full width, so nothing in it lays out anew.
            div()
                .flex_none()
                .w(px(self.width * sidebar_shown))
                .h_full()
                .min_h_0()
                .overflow_hidden()
                // The pane's edge is off the window, so on a phone lying on its side its
                // colour wouldn't go on to the screen's edge (`Scene::spread`).
                .bg(colour)
                .flex()
                .when(!end, |clip| clip.justify_end())
                .child(pane)
                .into_any_element()
        });
        let buttons = match (has_sidebar, end) {
            (false, _) => (true, true),
            (true, false) => (false, true),
            (true, true) => (true, false),
        };
        // As wide as it was before it gave up its room: it's covered, rather
        // than its words wrapped anew.
        let least = (SPLIT - self.width).max(0.);
        let content = self.content.take().map(|page| {
            let selector = format!("{id}-content");
            div()
                .id(ElementId::Name(selector.clone().into()))
                .debug_selector(move || selector)
                .flex_1()
                .when(grown > 0., |mut pane| {
                    pane.style().flex_grow = Some(1. - grown);
                    // From its far edge, where the window's buttons stay.
                    let pane = pane.overflow_hidden();
                    if end { pane.items_start() } else { pane.items_end() }
                })
                .min_w_0()
                .h_full()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    motion::layer(
                        island(page.build(&id, None, buttons, look, cx))
                            .size_full()
                            .when(grown > 0., |page| page.min_w(px(least))),
                    )
                    .inert(leaving && grown > 0.),
                )
        });
        let selector = id.clone();
        let root = div()
            .id(ElementId::Name(id))
            .debug_selector(move || selector.to_string())
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex();
        if end {
            root.children(content).children(sidebar)
        } else {
            root.children(sidebar).children(content)
        }
    }

    /// One page at a time: `pushed` shows the second page over the first,
    /// with Back (`pop`) in its header.
    fn collapsed(
        &mut self,
        look: &Look,
        sidebar_first: bool,
        pushed: bool,
        pop: Option<Handler>,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let id = self.id.clone();
        let (first, second) = if sidebar_first {
            (self.sidebar.take(), self.content.take())
        } else {
            (self.content.take(), self.sidebar.take())
        };
        let (shown, under) = if pushed {
            (second, first)
        } else {
            (first, second)
        };
        let tag = shown
            .as_ref()
            .map(|page| page.tag.clone())
            .unwrap_or_default();
        let depth = usize::from(pushed);
        let animate = motion::animate(cx);
        let moves = self.moves(window, cx);
        let swipe = self.swipe.take();
        // A page a swipe uncovered is in its place already.
        let there = swipe.as_ref().is_some_and(|swipe| swipe.follow(&tag));
        let offset = swipe.as_ref().map_or(0., SwipeState::offset);
        let transition =
            moves.update(cx, |moves, _| moves.follow(&tag, depth, animate && !there));
        if transition.is_some() {
            motion::next_frame(window);
        }
        let pop = pop.filter(|_| pushed);
        // Full screen, a sidebar takes the window's colour, as any page;
        // a page with a colour of its own keeps it (clear, say, over a
        // picture the app draws behind the whole view).
        let page = |page: NavigationPage, back: Option<Handler>, cx: &App| {
            let colour = page.background.unwrap_or(look.style.main);
            page.background(colour)
                .build(&id, back, (true, true), look, cx)
        };
        let shown = shown
            .map(|shown| page(shown, pop.clone(), cx))
            .unwrap_or_else(|| div().into_any_element());
        // The other page is drawn only while a move or a swipe shows it.
        let leaving = under
            .filter(|_| transition.is_some() || offset > 0.)
            .map(|under| page(under, None, cx));
        let selector = id.clone();
        let root = div()
            .id(ElementId::Name(id.clone()))
            .debug_selector(move || selector.to_string())
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0();
        let listen = swipe.map(|swipe| swipe.listen(pop.clone(), None, false));
        let pages = if offset > 0. {
            swiped(&id, shown, leaving, None, offset, &look.style)
        } else {
            stack(&id, shown, leaving, transition, &look.style)
        };
        navigation_keys(root, pop, None, true)
            .children(listen)
            .child(pages)
    }
}

macro_rules! split_builders {
    () => {
        /// The sidebar's page.
        pub fn sidebar(mut self, page: NavigationPage) -> Self {
            self.split.sidebar = Some(page);
            self
        }

        /// The content's page.
        pub fn content(mut self, page: NavigationPage) -> Self {
            self.split.content = Some(page);
            self
        }

        /// One page at a time, as on a phone: set it from a breakpoint
        /// ([`super::breakpoints::Layout::collapsed`]).
        pub fn collapsed(mut self, collapsed: bool) -> Self {
            self.split.collapsed = collapsed;
            self
        }

        /// The sidebar's width beside the content, in points.
        pub fn sidebar_width(mut self, width: f32) -> Self {
            self.split.width = width;
            self
        }

        /// The sidebar's colour beside the content, in place of the
        /// palette's `sidebar`: a panel over art, say.
        pub fn sidebar_background(mut self, colour: impl Into<Hsla>) -> Self {
            self.split.sidebar_background = Some(colour.into());
            self
        }

        /// A line between the sidebar and the content, in place of the clear
        /// edge: for where both sides share a colour, such as over art.
        pub fn divider(mut self, colour: impl Into<Hsla>) -> Self {
            self.split.divider = Some(colour.into());
            self
        }

        /// Sized for a touchscreen.
        pub fn touch(mut self, touch: bool) -> Self {
            self.split.touch = touch;
            self
        }

        /// The window's focus ring, for Back and the window buttons.
        pub fn focus_ring(mut self, ring: &Ring) -> Self {
            self.split.ring = Some(ring.clone());
            self
        }

        /// The icon Back shows; `go-previous` by default.
        pub fn back_icon(mut self, icon: impl Into<SharedString>) -> Self {
            self.split.back_icon = icon.into();
            self
        }

        /// Collapsed, lets a swipe go back to the first page, the one
        /// pushed over it following the fingers.
        pub fn swipe(mut self, state: &SwipeState) -> Self {
            self.split.swipe = Some(state.clone());
            self
        }

        /// The palette to draw in, where the view has its own.
        pub fn palette(mut self, style: &Style) -> Self {
            self.split.palette = Some(style.clone());
            self
        }
    };
}

/// A navigation split view: `NavigationSplitView::new(id).sidebar(..)
/// .content(..).collapsed(..).show_content(..)`.
#[derive(IntoElement)]
pub struct NavigationSplitView {
    split: Split,
    show_content: bool,
    on_show_sidebar: Option<Handler>,
}

impl NavigationSplitView {
    /// A split view called `id`: its element id and debug selector. Its
    /// panes are `{id}-sidebar` and `{id}-content` side by side; collapsed,
    /// its page is `{id}-page`.
    pub fn new(id: impl Into<SharedString>) -> Self {
        NavigationSplitView {
            split: Split::new(id.into()),
            show_content: false,
            on_show_sidebar: None,
        }
    }

    split_builders!();

    /// Collapsed, whether the content shows (pushed over the sidebar)
    /// rather than the sidebar: set as a row in the sidebar is activated.
    pub fn show_content(mut self, show: bool) -> Self {
        self.show_content = show;
        self
    }

    /// What going back from the content does, collapsed: the app shows the
    /// sidebar again (`show_content(false)`).
    pub fn on_show_sidebar(mut self, back: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_show_sidebar = Some(Rc::new(back));
        self
    }
}

impl RenderOnce for NavigationSplitView {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = self.split.look(cx);
        let away = self.split.collapse(window, cx);
        if self.split.collapsed && away >= 1. {
            self.split.collapsed(
                &look,
                true,
                self.show_content,
                self.on_show_sidebar,
                window,
                cx,
            )
        } else {
            let beside = match self.show_content {
                true => Beside::Sidebar(1. - away),
                false => Beside::Grown(away),
            };
            let leaving = self.split.collapsed;
            self.split.wide(&look, (beside, leaving), false, cx)
        }
    }
}

/// An overlay split view: `OverlaySplitView::new(id).sidebar(..)
/// .content(..).show_sidebar(..)`.
#[derive(IntoElement)]
pub struct OverlaySplitView {
    split: Split,
    show_sidebar: bool,
    position: SidebarPosition,
    on_close_sidebar: Option<Handler>,
}

impl OverlaySplitView {
    /// A split view called `id`, as [`NavigationSplitView::new`].
    pub fn new(id: impl Into<SharedString>) -> Self {
        OverlaySplitView {
            split: Split::new(id.into()),
            show_sidebar: true,
            position: SidebarPosition::Start,
            on_close_sidebar: None,
        }
    }

    split_builders!();

    /// Whether the sidebar shows: beside the content on a desktop, or,
    /// collapsed, as a page pushed over it. Shown by default.
    pub fn show_sidebar(mut self, show: bool) -> Self {
        self.show_sidebar = show;
        self
    }

    /// Which side of the content the sidebar is on.
    pub fn sidebar_position(mut self, position: SidebarPosition) -> Self {
        self.position = position;
        self
    }

    /// What going back from the sidebar does, collapsed: the app hides it
    /// (`show_sidebar(false)`).
    pub fn on_close_sidebar(mut self, close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close_sidebar = Some(Rc::new(close));
        self
    }
}

impl RenderOnce for OverlaySplitView {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let look = self.split.look(cx);
        let away = self.split.collapse(window, cx);
        let target = f32::from(self.show_sidebar);
        let slide = window.use_keyed_state(
            ElementId::Name(format!("{}-sidebar-slide", self.split.id).into()),
            cx,
            move |_, _| Glide::new(target),
        );
        if self.split.collapsed && away >= 1. {
            // Widened again, it's as it is now.
            slide.update(cx, |slide, _| slide.head_for(target, false));
            return self.split.collapsed(
                &look,
                false,
                self.show_sidebar,
                self.on_close_sidebar,
                window,
                cx,
            );
        }
        // On a desktop, a sidebar shown or hidden slides, as a flap, and the
        // content takes or gives up the room as it goes.
        let animate = motion::animate(cx);
        let (shown, moving) = slide.update(cx, |slide, _| {
            slide.head_for(target, animate);
            slide.sample(motion::now())
        });
        if moving {
            // What's in the sidebar only moves.
            window.set_moving();
            motion::next_frame(window);
        }
        let beside = match self.show_sidebar && shown >= 1. {
            true => (Beside::Grown(away), self.split.collapsed),
            false => (Beside::Sidebar(shown), !self.show_sidebar),
        };
        self.split
            .wide(&look, beside, self.position == SidebarPosition::End, cx)
    }
}
