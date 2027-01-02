//! A navigation view: pages pushed on one another, each filling the view, with
//! Back to the one before.
//!
//! The app keeps the stack (it knows what each page shows) and hands the view
//! the page on top ([`NavigationView::page`]) and how deep it is
//! ([`NavigationView::depth`]). As the top page changes, the view moves
//! between them: a deeper page slides in from the end over the one before,
//! which stays where it is and dims; going back, the top page slides away,
//! uncovering the one under it. A page that's neither deeper nor shallower
//! fades in where it is. With the desktop's animations off, pages change at
//! once. A page can grow out of a picture on the one before instead
//! ([`NavigationView::grows`]). The page being left is drawn only if the app hands it over
//! ([`NavigationView::leaving`]); otherwise the new page moves alone.
//!
//! Each page has a header bar ([`NavigationPage`]): its title centred, and
//! Back, an icon alone, at its start on every page but the first.
//! Back, Alt+Left, the mouse's back button and (unless
//! [`NavigationView::pop_on_escape`] is off) Escape go back
//! ([`NavigationView::on_pop`]); the mouse's forward button and Alt+Right go
//! forward where the app has somewhere to ([`NavigationView::on_forward`]).
//! So do swipes, where the app keeps a [`SwipeState`] for them
//! ([`NavigationView::swipe`]).
//!
//! Screen readers hear the page's title as a heading and Back as a button
//! named "Back".

use super::grow::{GrowEnd, grown_stack};
use super::swipe::SwipeState;
use super::toolbar_view::ToolbarView;
use crate::button::{Button, ButtonSize};
use crate::focus::Ring;
use crate::motion;
use crate::pixels::{Snapped, snapped};
use crate::style::{Style, radius, text};
use crate::{HeaderBar, TEXT_INPUT_CONTEXT};
use skaera::prelude::*;
use skaera::{
    AnyElement, App, Bounds, Div, ElementId, Float, FontWeight, Hsla, KeyContext, KeyDownEvent,
    Keystroke, MouseButton, NavigationDirection, Pixels, ScrollHandle, SharedString, Stateful,
    Window, canvas, div, point, px, relative,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub(super) type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// How far the page underneath dims as another covers it.
pub const DIM: f32 = 0.5;
/// How far it does in the light style, where a little dark goes a long way.
const DIM_LIGHT: f32 = 0.16;

/// `layer`, holding the whole page underneath, dimmed as another covers
/// `covered` of it, 0 to 1.
///
/// The page is drawn as it is, under one film of black, which only takes
/// light away. Faded, or under a film of the window's colour, each shade is
/// the sum of two that the GPU rounds apart: swiped slowly, a card went a
/// shade lighter and darker by turns, and the page flickered.
pub(crate) fn dimmed(layer: Div, covered: f32, style: &Style) -> Div {
    let dim = if style.light { DIM_LIGHT } else { DIM };
    layer.child(
        div()
            .absolute()
            .inset_0()
            .bg(skaera::black().opacity(dim * covered)),
    )
}

/// How far the shadow a page casts on the one under it reaches.
const SHADOW: f32 = 36.;
/// How many strips it's drawn in.
const STRIPS: usize = 9;

/// What says one page is over another as it slides: a soft shadow on the one
/// under, up to the edge at `1 - covered` of the width, and on a page too
/// dark to show one, a hairline down the page's own edge. There's neither as
/// the page sets off, nor as it arrives. Drawn over both pages.
pub(crate) fn page_edge(covered: f32, style: &Style) -> Snapped {
    page_edge_at(1. - covered, edge_strength(covered), style)
}

/// How much of a page's edge there is, with `covered` of the width under it.
fn edge_strength(covered: f32) -> f32 {
    (3. * (1. - (1. - 2. * covered).abs())).min(1.)
}

/// A page's edge at `left` of the width, `whole` of it there.
fn page_edge_at(left: f32, whole: f32, style: &Style) -> Snapped {
    let strength = if style.light { 0.16 } else { 0.5 } * whole;
    let dark = !style.light && style.main.l < 0.04;
    // One curve, faint from afar and deepening to the edge, in strips each
    // straight: enough of them that it has no corners to see.
    let strip = SHADOW / STRIPS as f32;
    let at = |n: usize| {
        let near = n as f32 / STRIPS as f32;
        skaera::black().opacity(strength * near * near)
    };
    let strips = (0..STRIPS).map(|n| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(n as f32 * strip - SHADOW))
            .w(px(strip))
            .bg(skaera::linear_gradient(
                90.,
                skaera::linear_color_stop(at(n), 0.),
                skaera::linear_color_stop(at(n + 1), 1.),
            )
            .dithered_over(style.main))
    });
    // On the same whole pixel as the page's own edge.
    snapped(
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(relative(left))
            .w(px(0.))
            .children(strips)
            .when(dark, |edge| {
                // On the page's own first point, lightening whatever colour
                // it has there: a clear page shows a window's art. Beside
                // it, a picture on the page under showed through the line.
                edge.child(
                    div()
                        .debug_selector(|| "page-edge-line".into())
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .w(px(1.))
                        .bg(style.edge.opacity(whole)),
                )
            }),
    )
}

/// Whether `keystroke` goes back: Alt+Left, as in browsers. For an app whose
/// keyboard focus sits outside its navigation view, to pass the key on.
pub fn is_back_key(keystroke: &Keystroke) -> bool {
    let m = keystroke.modifiers;
    keystroke.key == "left" && m.alt && !(m.control || m.platform || m.shift)
}

/// Whether `keystroke` goes forward: Alt+Right.
pub fn is_forward_key(keystroke: &Keystroke) -> bool {
    let m = keystroke.modifiers;
    keystroke.key == "right" && m.alt && !(m.control || m.platform || m.shift)
}

/// A page coming in over, or out from, another: `side` 1 pushing, -1
/// popping, 0 replacing; `progress` 0 to 1, eased.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageTransition {
    pub side: f32,
    pub progress: f32,
}

/// What heads a page.
enum Header {
    /// A header bar the view draws: the title, Back, and the page's
    /// start and end content.
    Bar,
    /// The page's own header.
    Custom(AnyElement),
    /// None: the page is all content.
    Hidden,
}

/// A page: its tag (which page it is), its title, its header's content and the
/// content under it.
pub struct NavigationPage {
    pub(super) tag: SharedString,
    pub(super) title: SharedString,
    start: Vec<AnyElement>,
    end: Vec<AnyElement>,
    content: Option<AnyElement>,
    bottom: Vec<AnyElement>,
    floating: Option<AnyElement>,
    header: Header,
    scroll: Option<ScrollHandle>,
    frosted: bool,
    pub(super) background: Option<Hsla>,
}

impl NavigationPage {
    /// A page tagged `tag` (unique among the view's pages, it tells them
    /// apart), its header titled `title`.
    pub fn new(tag: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        NavigationPage {
            tag: tag.into(),
            title: title.into(),
            start: Vec::new(),
            end: Vec::new(),
            content: None,
            bottom: Vec::new(),
            floating: None,
            header: Header::Bar,
            scroll: None,
            frosted: false,
            background: None,
        }
    }

    /// Adds `child` to the header's start, after Back.
    pub fn start(mut self, child: impl IntoElement) -> Self {
        self.start.push(child.into_any_element());
        self
    }

    /// Adds `child` to the header's end.
    pub fn end(mut self, child: impl IntoElement) -> Self {
        self.end.push(child.into_any_element());
        self
    }

    /// What the page shows under its header.
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_any_element());
        self
    }

    /// Adds a bar along the page's foot.
    pub fn bottom_bar(mut self, bar: impl IntoElement) -> Self {
        self.bottom.push(bar.into_any_element());
        self
    }

    /// The bar that floats over the page's foot ([`ToolbarView::floating_bar`]).
    pub fn floating_bar(mut self, bar: impl IntoElement) -> Self {
        self.floating = Some(bar.into_any_element());
        self
    }

    /// The page's own header in place of the view's: for one with more in
    /// it than a title and buttons (a path bar, a search field). It puts
    /// Back in itself ([`back_button`]).
    pub fn header(mut self, header: impl IntoElement) -> Self {
        self.header = Header::Custom(header.into_any_element());
        self
    }

    /// No header: the content is the whole page.
    pub fn no_header(mut self) -> Self {
        self.header = Header::Hidden;
        self
    }

    /// The content's scroll, for the shadow under the header
    /// ([`ToolbarView::scroll`]).
    pub fn scroll(mut self, scroll: &ScrollHandle) -> Self {
        self.scroll = Some(scroll.clone());
        self
    }

    /// Frosts the header over the content ([`ToolbarView::frosted`]).
    pub fn frosted(mut self, frosted: bool) -> Self {
        self.frosted = frosted;
        self
    }

    /// The page's colour; clear unless given, but filled with the window's
    /// while it moves, so the page under it doesn't show through.
    pub fn background(mut self, colour: impl Into<Hsla>) -> Self {
        self.background = Some(colour.into());
        self
    }

    /// The page as drawn: its header (Back in it when `back` is given, the
    /// window buttons on the `buttons` sides) over its content.
    pub(super) fn build(
        self,
        view: &str,
        back: Option<Handler>,
        buttons: (bool, bool),
        look: &Look,
        cx: &App,
    ) -> AnyElement {
        let NavigationPage {
            tag,
            title,
            start,
            end,
            content,
            bottom,
            floating,
            header,
            scroll,
            frosted,
            background,
        } = self;
        let style = &look.style;
        let header = match header {
            Header::Hidden => None,
            Header::Custom(header) => Some(header),
            Header::Bar => {
                let back = back.map(|pop| {
                    back_button(
                        format!("{view}-back"),
                        look.ring.as_ref(),
                        &look.back_icon,
                        look.touch,
                        style,
                        cx,
                    )
                    .on_click(move |_, window, cx| pop(window, cx))
                    .into_any_element()
                });
                Some(
                    HeaderBar::new(format!("{view}-{tag}-header"))
                        .palette(style)
                        .touch(look.touch)
                        .start_buttons(buttons.0)
                        .end_buttons(buttons.1)
                        .gap(px(4.))
                        .when_some(back, |bar, back| bar.back(back))
                        .children_start(start)
                        .title(page_title(format!("{view}-{tag}-title"), title, style))
                        .children_end(end)
                        .into_any_element(),
                )
            }
        };
        ToolbarView::new(format!("{view}-{tag}"))
            .palette(style)
            .frosted(frosted)
            .when_some(scroll.as_ref(), |page, scroll| page.scroll(scroll))
            .when_some(background, |page, colour| page.background(colour))
            .when_some(header, |page, header| page.top_bar(header))
            .when_some(content, |page, content| page.content(content))
            .children_bottom(bottom)
            .when_some(floating, |page, bar| page.floating_bar(bar))
            .build(style)
            .into_any_element()
    }
}

impl HeaderBar {
    fn children_start(mut self, children: impl IntoIterator<Item = AnyElement>) -> Self {
        for child in children {
            self = self.start(child);
        }
        self
    }

    fn children_end(mut self, children: impl IntoIterator<Item = AnyElement>) -> Self {
        for child in children {
            self = self.end(child);
        }
        self
    }
}

impl ToolbarView {
    fn children_bottom(mut self, bars: impl IntoIterator<Item = AnyElement>) -> Self {
        for bar in bars {
            self = self.bottom_bar(bar);
        }
        self
    }
}

/// A page's title, centred in its header: the room between the header's
/// start and end, the title in the middle of it, cut short where it's long.
/// Screen readers hear it as the page's heading.
pub fn page_title(
    id: impl Into<SharedString>,
    title: impl Into<SharedString>,
    style: &Style,
) -> Stateful<Div> {
    let title: SharedString = title.into();
    let id: SharedString = id.into();
    let selector = id.clone();
    div()
        .id(ElementId::Name(id))
        .debug_selector(move || selector.to_string())
        .role(skaera::Role::Heading)
        .aria_level(1)
        .aria_label(title.clone())
        .min_w_0()
        .flex()
        .justify_center()
        .text_size(text::BODY.px())
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(style.text)
        .child(div().min_w_0().truncate().child(title))
}

/// Back, as every page's header has it: an icon alone, named "Back" for
/// screen readers, a Tab stop that Enter and Space press, sized for a
/// touchscreen with `touch`. With `ring`, it takes the focus ring. Give it
/// its `on_click`.
pub fn back_button(
    id: impl Into<SharedString>,
    ring: Option<&Ring>,
    icon: &str,
    touch: bool,
    style: &Style,
    cx: &App,
) -> Stateful<Div> {
    let id: SharedString = id.into();
    let selector = id.clone();
    let button = Button::new(id.clone())
        .flat()
        .size(ButtonSize::Icon)
        .icon(SharedString::from(icon.to_owned()))
        .label("Back")
        .shortcut("alt-left")
        .touch(touch)
        .build(style)
        .debug_selector(move || selector.to_string());
    match ring {
        Some(ring) => ring.control(button, ElementId::Name(id), radius::control_highlight(touch), cx),
        None => button,
    }
}

/// How the view's pages are drawn: in what colours, sized for what, and
/// with what Back.
pub(super) struct Look {
    pub(super) style: Style,
    pub(super) touch: bool,
    pub(super) ring: Option<Ring>,
    pub(super) back_icon: SharedString,
}

/// A view's memory between frames: the page it last showed, how deep, and
/// the move to the one it shows now.
#[derive(Default)]
pub(super) struct Moves {
    tag: Option<SharedString>,
    depth: usize,
    moving: Option<Move>,
}

/// A move from one page to another.
#[derive(Clone, Copy, Debug)]
pub(super) struct Move {
    /// When the page changed.
    since: Instant,
    /// When it would have set off to be where it is: earlier than that, for
    /// one turned round part way, which goes on from there.
    start: Instant,
    side: f32,
}

/// When a page that has come `progress` of the way by now set off.
fn set_off(progress: f32) -> Instant {
    let now = motion::now();
    let ago = |seconds: f32| {
        now.checked_sub(Duration::from_secs_f32(seconds))
            .unwrap_or(now)
    };
    let (mut least, mut most) = (0., motion::PAGE);
    for _ in 0..16 {
        let middle = (least + most) / 2.;
        match motion::page_progress(ago(middle)).0 < progress {
            true => least = middle,
            false => most = middle,
        }
    }
    ago(least)
}

impl Moves {
    /// Notes the page shown now, starting a move from the last when it's
    /// another (and `animate`): the transition to draw, if one's under way.
    pub(super) fn follow(
        &mut self,
        tag: &SharedString,
        depth: usize,
        animate: bool,
    ) -> Option<PageTransition> {
        if self.tag.as_ref() != Some(tag) {
            if self.tag.is_some() && animate {
                let side = match depth.cmp(&self.depth) {
                    std::cmp::Ordering::Greater => 1.,
                    std::cmp::Ordering::Less => -1.,
                    std::cmp::Ordering::Equal => 0.,
                };
                let since = motion::now();
                // Back again before it had arrived.
                let turned = self.moving.filter(|was| was.side * side < 0.);
                let start = turned.map_or(since, |was| {
                    set_off(1. - motion::page_progress(was.start).0)
                });
                self.moving = Some(Move { since, start, side });
            } else {
                self.moving = None;
            }
            self.tag = Some(tag.clone());
            self.depth = depth;
        }
        let Move { start, side, .. } = self.moving?;
        let (progress, moving) = motion::page_progress(start);
        if !moving || !animate {
            self.moving = None;
            return None;
        }
        Some(PageTransition { side, progress })
    }
}

/// The page shown under a swipe, `offset` of its width to the right, and what
/// it uncovers there, which was there all along. That's cut off at the page's
/// edge, so a clear page never shows it through; both keep their own colours.
/// Swiped left with a page to come in `over` it, that one follows the fingers
/// and the page shown is the one that stays.
pub(super) fn swiped(
    id: &str,
    page: AnyElement,
    under: Option<AnyElement>,
    over: Option<AnyElement>,
    offset: f32,
    style: &Style,
) -> Div {
    let layer = |name: &'static str| {
        let selector = format!("{id}-{name}");
        div()
            .debug_selector(move || selector)
            .absolute()
            .top_0()
            .bottom_0()
            .flex()
            .flex_col()
    };
    let stack = div().relative().size_full().overflow_hidden();
    if let Some(over) = over.filter(|_| offset < 0.) {
        let covered = -offset;
        // What's left of the page shown, holding it at its full width.
        let left = (1. - covered).max(0.001);
        return stack
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left_0()
                    .w(relative(left))
                    .overflow_hidden()
                    .child(snapped(dimmed(
                        layer("page").w(relative(1. / left)).left_0().child(page),
                        covered,
                        style,
                    ))),
            )
            .child(snapped(
                layer("over")
                    .w_full()
                    .left(relative(1. - covered))
                    .child(over),
            ))
            .when(covered < 1., |stack| stack.child(page_edge(covered, style)));
    }
    let under = under.filter(|_| offset > 0.).map(|under| {
        // As wide as what's uncovered, holding the page at its full width.
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .w(relative(offset))
            .overflow_hidden()
            .child(snapped(dimmed(
                layer("under")
                    .w(relative(1. / offset))
                    .left_0()
                    .child(under),
                1. - offset,
                style,
            )))
    });
    stack
        .children(under)
        .child(snapped(
            layer("page").w_full().left(relative(offset)).child(page),
        ))
        .when(offset > 0., |stack| {
            stack.child(page_edge(1. - offset, style))
        })
}

/// The page shown, and while one is coming in, the page it replaces,
/// placed as the move has them, clipped to the view, each on whole pixels
/// so that all of it moves together. Pages moving are
/// filled with the window's colour, so the one under doesn't show through.
pub(super) fn stack(
    id: &str,
    page: AnyElement,
    leaving: Option<AnyElement>,
    transition: Option<PageTransition>,
    style: &Style,
) -> Div {
    let backing = style.main;
    let layer = |x: f32, name: &'static str| {
        let selector = format!("{id}-{name}");
        div()
            .debug_selector(move || selector)
            .absolute()
            .top_0()
            .bottom_0()
            .w_full()
            .left(relative(x))
            .flex()
            .flex_col()
    };
    let stack = div().relative().size_full().overflow_hidden();
    let Some(PageTransition { side, progress: k }) = transition else {
        let page = skaera::shown(shown_name(id), page);
        return stack.child(layer(0., "page").child(page));
    };
    // While it moves, the page shown is the one coming in.
    let moving = |layer: Div| layer.bg(backing);
    match leaving {
        Some(old) if side > 0. => stack
            .child(snapped(dimmed(
                moving(layer(0., "leaving")).child(old),
                k,
                style,
            )))
            .child(snapped(moving(layer(1. - k, "coming")).child(page)))
            .child(page_edge(k, style)),
        Some(old) if side < 0. => stack
            .child(snapped(dimmed(
                moving(layer(0., "coming")).child(page),
                1. - k,
                style,
            )))
            .child(snapped(moving(layer(k, "leaving")).child(old)))
            .child(page_edge(1. - k, style)),
        Some(old) => stack
            .child(moving(layer(0., "leaving")).child(old))
            .child(moving(layer(0., "coming")).opacity(k).child(page)),
        // With nothing to leave, the new page moves alone, over nothing:
        // it keeps its own colour (clear, over a window's art).
        None if side > 0. => stack.child(snapped(layer(1. - k, "coming").child(page))),
        None if side < 0. => stack.child(snapped(
            layer(0., "coming").opacity(1. - DIM * (1. - k)).child(page),
        )),
        None => stack.child(layer(0., "coming").opacity(k).child(page)),
    }
}

/// What a view's page at rest is noted as, for when it leaves.
fn shown_name(id: &str) -> SharedString {
    format!("{id}-shown").into()
}

/// [`stack`], the pages moving by themselves since `start`: each is made and
/// laid out once, and the frames until they arrive only move what it painted
/// ([`Window::paint_floating`]). The page shown takes the pointer where it
/// will be.
fn carried_stack(
    id: &str,
    page: AnyElement,
    leaving: Option<AnyElement>,
    Move { since, start, side }: Move,
    grows: Option<(GrowEnd, GrowEnd)>,
    style: &Style,
) -> Div {
    let wide = Rc::new(Cell::new(px(0.)));
    let float = |now: fn(f32, Pixels) -> Float| {
        let wide = wide.clone();
        Rc::new(move || {
            let (k, moving) = motion::page_progress(start);
            Float {
                moving,
                ..now(k, wide.get())
            }
        })
    };
    let measured = wide.clone();
    let measure = canvas(
        move |bounds: Bounds<Pixels>, _, _| measured.set(bounds.size.width),
        |_, _, _, _| {},
    );
    let layer = |name: &'static str| {
        let selector = format!("{id}-{name}");
        div()
            .debug_selector(move || selector)
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
    };
    let (backing, clear) = (style.main, leaving.is_none());
    let filled = |layer: Div| if clear { layer } else { layer.bg(backing) };
    let still = |_: f32, _: Pixels| Float::REST;
    let coming = filled(layer("coming")).child(page);
    // As it was in the last frame, rather than made again.
    let leaving = leaving.map(|old| {
        let old = skaera::last_shown(shown_name(id), since, old);
        filled(layer("leaving")).child(old)
    });
    if let Some(ends) = grows.filter(|_| side != 0.) {
        return grown_stack(coming, leaving, (start, side > 0.), ends, style);
    }
    let dim = if style.light { DIM_LIGHT } else { DIM };
    let dim = div().absolute().inset_0().bg(skaera::black().opacity(dim));
    // Its shadow whole, as it is half way.
    let edge = div()
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .w_full()
        .child(page_edge_at(0., 1., style));
    let stack = div()
        .relative()
        .size_full()
        .overflow_hidden()
        .child(measure.absolute().inset_0());
    let carried = |child: Div, now| motion::layer(child).carried(now);
    match leaving {
        Some(old) if side > 0. => stack
            .child(carried(old, float(still)))
            .child(carried(dim, float(|k, _| faded_to(k))))
            .child(carried(coming, float(|k, wide| moved_to(1. - k, wide))))
            .child(carried(edge, float(|k, wide| edge_at(1. - k, wide)))),
        Some(old) if side < 0. => stack
            .child(carried(coming, float(still)))
            .child(carried(dim, float(|k, _| faded_to(1. - k))))
            .child(carried(old, float(|k, wide| moved_to(k, wide))).inert(true))
            .child(carried(edge, float(|k, wide| edge_at(k, wide)))),
        Some(old) => stack
            .child(carried(old, float(still)).inert(true))
            .child(carried(coming, float(|k, _| faded_to(k)))),
        None if side > 0. => stack.child(carried(coming, float(|k, wide| moved_to(1. - k, wide)))),
        None if side < 0. => {
            stack.child(carried(coming, float(|k, _| faded_to(1. - DIM * (1. - k)))))
        }
        None => stack.child(carried(coming, float(|k, _| faded_to(k)))),
    }
}

/// Moved `by` of the width to the right: one moved all of it is out of sight,
/// in the frame it's then drawn at rest in too.
fn moved_to(by: f32, wide: Pixels) -> Float {
    Float {
        offset: point(wide * by, px(0.)),
        opacity: if by < 1. { 1. } else { 0. },
        ..Float::REST
    }
}

fn faded_to(opacity: f32) -> Float {
    Float {
        opacity,
        ..Float::REST
    }
}

/// [`page_edge`] with the page's edge `by` of the width to the right.
fn edge_at(by: f32, wide: Pixels) -> Float {
    Float {
        opacity: edge_strength(by),
        ..moved_to(by, wide)
    }
}

/// A navigation view: `NavigationView::new(id).page(..).depth(..).on_pop(..)`.
#[derive(IntoElement)]
pub struct NavigationView {
    id: SharedString,
    page: Option<NavigationPage>,
    depth: usize,
    leaving: Option<AnyElement>,
    grows: Option<(GrowEnd, GrowEnd)>,
    transition: Option<Option<PageTransition>>,
    on_pop: Option<Handler>,
    on_forward: Option<Handler>,
    pop_on_escape: bool,
    swipe: Option<SwipeState>,
    under: Option<NavigationPage>,
    forward_follows: bool,
    over: Option<NavigationPage>,
    buttons: (bool, bool),
    touch: bool,
    ring: Option<Ring>,
    back_icon: SharedString,
    palette: Option<Style>,
}

impl NavigationView {
    /// A view called `id`: its element id and debug selector. Its page's
    /// layer is `{id}-page`; while pages move, `{id}-coming` and
    /// `{id}-leaving`.
    pub fn new(id: impl Into<SharedString>) -> Self {
        NavigationView {
            id: id.into(),
            page: None,
            depth: 0,
            leaving: None,
            grows: None,
            transition: None,
            on_pop: None,
            on_forward: None,
            pop_on_escape: true,
            swipe: None,
            under: None,
            forward_follows: false,
            over: None,
            buttons: (true, true),
            touch: false,
            ring: None,
            back_icon: "go-previous".into(),
            palette: None,
        }
    }

    /// The page on top of the stack: the one shown.
    pub fn page(mut self, page: NavigationPage) -> Self {
        self.page = Some(page);
        self
    }

    /// How deep the page shown is: 0 for the first, which has no Back.
    pub fn depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }

    /// What the page being left showed, drawn as the new one moves in.
    pub fn leaving(mut self, page: impl IntoElement) -> Self {
        self.leaving = Some(page.into_any_element());
        self
    }

    /// Has the page grow out of a picture on the one before, or going back,
    /// into it: from `card`, the smaller one there, to `page`, the same thing
    /// on the page itself. Given while they move, as
    /// [`NavigationView::leaving`] is, whichever way that goes. If either
    /// isn't drawn, the pages only fade.
    pub fn grows(mut self, card: GrowEnd, page: GrowEnd) -> Self {
        self.grows = Some((card, page));
        self
    }

    /// Where the move between pages is, for an app that times it itself;
    /// `None` for none. Without this, the view times its own.
    pub fn transition(mut self, transition: Option<PageTransition>) -> Self {
        self.transition = Some(transition);
        self
    }

    /// What going back does: the app pops its stack.
    pub fn on_pop(mut self, pop: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_pop = Some(Rc::new(pop));
        self
    }

    /// What going forward does, where the app keeps pages to go forward to.
    pub fn on_forward(mut self, forward: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_forward = Some(Rc::new(forward));
        self
    }

    /// Whether Escape goes back.
    pub fn pop_on_escape(mut self, pop: bool) -> Self {
        self.pop_on_escape = pop;
        self
    }

    /// Lets swipes go back ([`NavigationView::on_pop`]) and forward
    /// ([`NavigationView::on_forward`]), the page following the fingers.
    pub fn swipe(mut self, state: &SwipeState) -> Self {
        self.swipe = Some(state.clone());
        self
    }

    /// The page the one on top was pushed over, for a swipe to uncover:
    /// needed only while it does ([`SwipeState::uncovered`]). Without it
    /// there's nothing under the page as it goes.
    pub fn under(mut self, page: NavigationPage) -> Self {
        self.under = Some(page);
        self
    }

    /// Whether a swipe forward brings its page in with the fingers, for an app
    /// that can draw that page (`over`) before going to it. Otherwise the page
    /// shown is pulled a little, and forward is gone to on letting go.
    pub fn forward_follows(mut self, follows: bool) -> Self {
        self.forward_follows = follows;
        self
    }

    /// The page forward leads to, coming in over the one on top: needed only
    /// while a swipe brings it ([`SwipeState::covered`]).
    pub fn over(mut self, page: NavigationPage) -> Self {
        self.over = Some(page);
        self
    }

    /// Which window buttons the pages' header bars show: those the desktop
    /// puts at the start, and at the end. Both, by default.
    pub fn window_buttons(mut self, start: bool, end: bool) -> Self {
        self.buttons = (start, end);
        self
    }

    /// Sized for a touchscreen.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// The window's focus ring, for Back and the window buttons.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// The icon Back shows; `go-previous` by default.
    pub fn back_icon(mut self, icon: impl Into<SharedString>) -> Self {
        self.back_icon = icon.into();
        self
    }

    /// The palette to draw in, where the view has its own.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }
}

/// The keys and buttons every navigation view takes: back and forward, on
/// `root`. Escape goes back when `escape`, unless a text field has the
/// keyboard (it takes Escape itself).
pub(super) fn navigation_keys(
    root: Stateful<Div>,
    pop: Option<Handler>,
    forward: Option<Handler>,
    escape: bool,
) -> Stateful<Div> {
    let keys_pop = pop.clone();
    let keys_forward = forward.clone();
    root.on_key_down(move |event: &KeyDownEvent, window, cx| {
        let keys = &event.keystroke;
        // An open menu on the page has the keyboard.
        let in_menu = |context: &KeyContext| context.contains(crate::menu::MENU_CONTEXT);
        if window.context_stack().iter().any(in_menu) {
            return;
        }
        let to = if is_back_key(keys) {
            keys_pop.as_ref()
        } else if is_forward_key(keys) {
            keys_forward.as_ref()
        } else if escape
            && keys.key == "escape"
            && !keys.modifiers.modified()
            && !window
                .context_stack()
                .iter()
                .any(|context| context.contains(TEXT_INPUT_CONTEXT))
        {
            keys_pop.as_ref()
        } else {
            None
        };
        if let Some(to) = to {
            cx.stop_propagation();
            to(window, cx);
        }
    })
    .when_some(pop, |root, pop| {
        root.on_mouse_down(
            MouseButton::Navigate(NavigationDirection::Back),
            move |_, window, cx| {
                cx.stop_propagation();
                pop(window, cx)
            },
        )
    })
    .when_some(forward, |root, forward| {
        root.on_mouse_down(
            MouseButton::Navigate(NavigationDirection::Forward),
            move |_, window, cx| {
                cx.stop_propagation();
                forward(window, cx)
            },
        )
    })
}

impl RenderOnce for NavigationView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let NavigationView {
            id,
            page,
            depth,
            leaving,
            grows,
            transition,
            on_pop,
            on_forward,
            pop_on_escape,
            swipe,
            under,
            forward_follows,
            over,
            buttons,
            touch,
            ring,
            back_icon,
            palette,
        } = self;
        let style = palette.unwrap_or_else(|| cx.global::<Style>().clone());
        let look = Look {
            style,
            touch,
            ring,
            back_icon,
        };
        let animate = motion::animate(cx);
        let tag = page
            .as_ref()
            .map(|page| page.tag.clone())
            .unwrap_or_default();
        let moves =
            window.use_keyed_state(ElementId::Name(format!("{id}-moves").into()), cx, |_, _| {
                Moves::default()
            });
        // A page a swipe uncovered is in its place already.
        let there = swipe.as_ref().is_some_and(|swipe| swipe.follow(&tag));
        let own = moves.update(cx, |moves, _| moves.follow(&tag, depth, animate && !there));
        // The view's own moves go on by themselves.
        let carried = own
            .and(moves.read(cx).moving)
            .filter(|_| transition.is_none());
        let transition = transition.unwrap_or(own);
        if transition.is_some() && carried.is_none() {
            motion::next_frame(window);
        }
        let pop = on_pop.filter(|_| depth > 0);
        let shown = page
            .map(|page| page.build(&id, pop.clone(), buttons, &look, cx))
            .unwrap_or_else(|| div().into_any_element());
        let leaving = leaving.filter(|_| transition.is_some());
        let selector = id.clone();
        let root = div()
            .id(ElementId::Name(id.clone()))
            .debug_selector(move || selector.to_string())
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0();
        // A carried picture paints above both pages. Return it to its
        // normal scroll clip before the destination starts moving underneath.
        let root = root.when(grows.is_some() && carried.is_some(), |root| {
            root.capture_scroll_wheel(move |event, window, cx| {
                if event.touch_phase == skaera::TouchPhase::Moved
                    && event.delta.pixel_delta(px(1.)) != Default::default()
                    && moves.read(cx).moving.is_some()
                {
                    moves.update(cx, |state, _| state.moving = None);
                    window.refresh();
                }
            })
        });
        let offset = swipe.as_ref().map_or(0., SwipeState::offset);
        let listen =
            swipe.map(|swipe| swipe.listen(pop.clone(), on_forward.clone(), forward_follows));
        let pages = if let (Some(moving), true) = (carried, offset == 0.) {
            carried_stack(&id, shown, leaving, moving, grows, &look.style)
        } else if offset == 0. {
            stack(&id, shown, leaving, transition, &look.style)
        } else {
            let under = under.map(|under| {
                let pop = pop.clone().filter(|_| depth > 1);
                under.build(&id, pop, buttons, &look, cx)
            });
            // It shows the Back it will have, which does nothing on the way.
            let over = forward_follows.then(|| match over {
                Some(over) => over.build(&id, Some(Rc::new(|_, _| {})), buttons, &look, cx),
                None => div().into_any_element(),
            });
            swiped(&id, shown, under, over, offset, &look.style)
        };
        navigation_keys(root, pop, on_forward, pop_on_escape)
            .children(listen)
            .child(pages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_turned_round_goes_on_from_where_it_is() {
        motion::freeze_clock(Some(motion::now()));
        let mut moves = Moves::default();
        let (home, page) = (SharedString::from("home"), SharedString::from("page"));
        moves.follow(&home, 0, true);
        moves.follow(&page, 1, true);
        motion::advance(Duration::from_millis(80));
        let there = moves.follow(&page, 1, true).unwrap().progress;
        assert!(there > 0.1 && there < 0.9, "{there}");
        let back = moves.follow(&home, 0, true).unwrap();
        assert_eq!(back.side, -1.);
        assert!((back.progress - (1. - there)).abs() < 0.01, "{back:?}");
        motion::freeze_clock(None);
    }
}
