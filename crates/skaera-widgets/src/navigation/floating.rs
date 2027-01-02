//! The bar that floats over a page's foot in a narrow window: its tabs, or what can be
//! done with what's picked. The page runs on under it.
//!
//! It is a pill, as nothing else sits beside it. In a wide window what floats keeps the
//! corners of the controls in it.

use super::Give;
use crate::motion;
use crate::style::{Style, radius, space};
use skaera::prelude::*;
use skaera::{
    AnyElement, App, BorderStyle, Bounds, BoxShadow, Corners, Div, Element, ElementId, Global,
    GlobalElementId, HitboxBehavior, LayoutId, Pixels, SharedString, Stateful, WeakEntity, Window,
    WindowId, canvas, div, point, px, quad,
};

/// How high a floating bar is, its edge included.
pub(crate) const HEIGHT: f32 = 50.;
/// The same, with icons over the tabs' labels.
pub(crate) const HEIGHT_WITH_ICONS: f32 = 56.;
/// The room round the controls in it, inside its edge.
pub(crate) const PADDING: f32 = 6.;
/// The room from it to the screen's foot.
const BELOW: f32 = 28.;
/// The widest it's ever drawn.
const WIDEST: f32 = 440.;

/// The room from a floating bar to the window's foot. Some of it may be the
/// system's already. A keyboard on the screen comes up over the bar, which stays where it
/// is: that's under the window's foot, and the room less than none.
fn below(window: &Window) -> f32 {
    // Behind a dialog the page is as if there were no keyboard.
    below_with(f32::from(window.kept_below() - window.under_keyboard()))
}

fn below_with(kept: f32) -> f32 {
    // Keep the same physical margin on a phone. At most the pill's
    // six points of padding extend below the safe area, never its tabs.
    BELOW - kept
}

/// How far up the window a bar reaches.
fn reach_with(below: f32) -> f32 {
    (below + HEIGHT_WITH_ICONS).max(0.)
}

/// The room a page keeps at the end of what scrolls under a floating bar, so the last of
/// it can be scrolled clear of the bar.
pub fn floating_room(window: &Window) -> f32 {
    reach_with(below(window)) + space::L
}

/// The palette of what's in a floating bar.
pub fn floating_palette(style: &Style) -> Style {
    let mut tabs = style.on(style.menu_over_dialog);
    if !style.high_contrast {
        let light = style.light;
        let tint: skaera::Hsla = skaera::rgb(if light { 0xfafafc } else { 0x26272a }).into();
        tabs.menu_over_dialog = tint;
        tabs.border = if light { skaera::black() } else { skaera::white() }.opacity(0.08);
        tabs.text = skaera::rgb(if light { 0x151515 } else { 0xffffff }).into();
        tabs.muted = skaera::rgb(if light { 0x414147 } else { 0xdedee2 }).into();
        // Keep hover and press translucent so the tab strip can
        // show the blurred page underneath.
        let ink = if light { skaera::black() } else { skaera::white() };
        tabs.hover = ink.opacity(if light { 0.045 } else { 0.055 });
        tabs.pressed = ink.opacity(if light { 0.08 } else { 0.09 });
        tabs.selected = skaera::white().opacity(if light { 0.48 } else { 0.15 });
        tabs.rim = Some(if light { skaera::black().opacity(0.047) } else { skaera::white().opacity(0.07) });
    }
    tabs
}

/// The pill itself, `height` high, for `bar` to begin with its [`surface`].
pub(crate) fn pill(bar: Stateful<Div>, height: f32) -> Stateful<Div> {
    bar.relative()
        .h(px(height))
        // Its edge is drawn, and takes no room.
        .px(px(PADDING + 1.))
        .rounded(px(radius::PILL))
}

/// What the pill called `id` is made of: first in it, for the rest to lie on. It gives as
/// it's pushed.
pub(crate) fn surface(id: String, style: &Style, give: Give) -> impl IntoElement + use<> {
    let palette = floating_palette(style);
    paint_surface(id, palette.menu_over_dialog, palette.border, give)
}

/// Only the tab strip samples the page. Adjacent actions keep the solid tint.
pub(crate) fn tab_tint(style: &Style) -> skaera::Hsla {
    let tint = style.menu_over_dialog;
    if style.high_contrast { tint } else { tint.opacity(if style.light { 0.76 } else { 0.80 }) }
}

pub(crate) fn tab_surface(style: &Style, give: Give) -> impl IntoElement + use<> {
    paint_surface("pill".into(), tab_tint(style), style.border, give)
}

fn paint_surface(id: String, colour: skaera::Hsla, edge: skaera::Hsla, give: Give) -> impl IntoElement + use<> {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, reach, window, cx| {
            give.listen(&id, reach, window);
            let glass = colour.a < 1. && window.allows_backdrop();
            let colour = if glass { colour } else { skaera::Hsla { a: 1., ..colour } };
            let animate = motion::animate(cx);
            motion::paint_moving(window, move |shapes| {
                let (edges, moving) = give.run(animate);
                let shape = edges.moved(bounds);
                let radius = shape.size.width.min(shape.size.height) / 2.;
                if glass {
                    shapes.paint_backdrop_blur(shape, Corners::all(radius), px(crate::style::FROST_BLUR), colour.a, crate::style::FROST_SATURATION);
                }
                shapes.paint_quad(quad(shape, radius, colour, px(1.), edge, BorderStyle::default()));
                moving
            });
        },
    )
    .absolute()
    .inset_0()
}

/// The shadow of a wide action bar. Mobile pills have none.
pub(crate) fn shadow(style: &Style) -> BoxShadow {
    BoxShadow {
        color: skaera::black().opacity(if style.light { 0.12 } else { 0.18 }),
        offset: point(px(0.), px(2.)),
        blur_radius: px(8.),
        spread_radius: px(0.),
    }
}

/// How far up the window each page's floating bar reaches, for a toast to come up over it.
/// Each is the page's own, and gone with it.
#[derive(Default)]
struct Reaches(Vec<(WindowId, WeakEntity<f32>)>);

impl Global for Reaches {}

/// How far up from the window's foot a floating bar reaches, where there's one.
pub(crate) fn reach(window: &Window, cx: &App) -> Option<f32> {
    let here = window.window_handle().window_id();
    cx.try_global::<Reaches>()?
        .0
        .iter()
        .filter(|(window, _)| *window == here)
        .filter_map(|(_, reach)| Some(*reach.upgrade()?.read(cx)))
        .reduce(f32::max)
}

/// A page's floating bar where it goes, over the page's foot.
#[derive(IntoElement)]
pub(super) struct Floating {
    pub(super) id: SharedString,
    pub(super) bar: AnyElement,
}

impl RenderOnce for Floating {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let below = below(window);
        let reach = reach_with(below);
        let here = window.window_handle().window_id();
        let kept = window.use_keyed_state(self.id.clone(), cx, |_, cx| {
            let reaches = cx.weak_entity();
            let all = &mut cx.default_global::<Reaches>().0;
            all.retain(|(_, reach)| reach.upgrade().is_some());
            all.push((here, reaches));
            reach
        });
        if *kept.read(cx) != reach {
            kept.update(cx, |kept, _| *kept = reach);
        }
        let selector = self.id.clone();
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(reach))
            .child(
                div()
                    .id(self.id)
                    .debug_selector(move || selector.to_string())
                    .absolute()
                    .left(px(space::L))
                    .right(px(space::L))
                    .bottom(px(below))
                    // What's under it isn't pressed through it. A wheel scrolls the page there
                    // all the same, and a finger pushes the bar.
                    .map(|bar| match window.touched() {
                        true => bar.occlude(),
                        false => bar.block_mouse_except_scroll(),
                    })
                    .focus_section()
                    // No wider than on a phone held upright, in the middle: lying on its side
                    // its tabs would be far apart.
                    .flex()
                    .justify_center()
                    .child(div().w_full().max_w(px(WIDEST)).child(self.bar)),
            )
    }
}

thread_local! {
    /// The room to keep in what's being laid out ([`over`]).
    static ROOM: std::cell::Cell<f32> = const { std::cell::Cell::new(0.) };
}

/// `child`, which a floating bar lies over: a [`FloatingRoom`] anywhere in it is as high as
/// the bar needs. It's built before the page knows whether it has a bar, as a preferences
/// dialog's is before that is a sheet.
pub(crate) fn over(child: AnyElement) -> Over {
    Over { child, room: true, through: true }
}

/// `child`, in which there's no room to leave: what's round it leaves that already.
pub(crate) fn clear(child: impl IntoElement) -> Over {
    Over { child: child.into_any_element(), room: false, through: false }
}

/// Paint through the home inset without reserving room for a floating bar.
pub(crate) fn through_home(child: impl IntoElement) -> Over {
    Over { child: child.into_any_element(), room: false, through: true }
}

pub(crate) struct Over {
    child: AnyElement,
    room: bool,
    through: bool,
}

impl Over {
    /// Lays `child` out with its room.
    fn with<R>(&mut self, window: &mut Window, lay: impl FnOnce(&mut AnyElement, &mut Window) -> R) -> R {
        let room = if self.room { floating_room(window) } else { 0. };
        let before = ROOM.replace(room);
        let laid = lay(&mut self.child, window);
        ROOM.set(before);
        laid
    }
}

impl IntoElement for Over {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Over {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.with(window, |child, window| child.request_layout(window, cx)), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // Some of it is only built now, once its size is known.
        if self.through {
            window.under_home_indicator(|window| {
                self.with(window, |child, window| child.prepaint(window, cx));
            });
        } else {
            self.with(window, |child, window| child.prepaint(window, cx));
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.through {
            window.under_home_indicator(|window| self.child.paint(window, cx));
        } else {
            self.child.paint(window, cx);
        }
    }
}

/// The bar itself, without the gap kept for the last row.
pub(crate) fn bar_reach() -> f32 {
    bar_reach_with(ROOM.get())
}

pub(crate) fn bar_reach_with(room: f32) -> f32 {
    (room - space::L).max(0.)
}

/// Room at the end of a page for the bar that floats over it, and none where no bar does:
/// the last child of an area the app scrolls itself. A [`ScrolledWindow`](crate::ScrolledWindow)
/// and a [`PreferencesPage`](crate::PreferencesPage) leave it by themselves.
#[derive(IntoElement)]
pub struct FloatingRoom;

impl RenderOnce for FloatingRoom {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div().flex_none().h(px(ROOM.get()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keyboard_comes_up_over_the_bar() {
        // Where nothing's kept, and over a home indicator.
        assert_eq!((below_with(0.), below_with(20.), below_with(34.)), (28., 8., -PADDING));
        // As a keyboard comes up the bar stays where it was on the screen.
        for kept in [35., 60., 300.] {
            assert_eq!(below_with(kept) + kept, BELOW);
        }
        assert_eq!(reach_with(below_with(300.)), 0.);
    }

    #[skaera::test]
    fn a_scrolling_page_can_paint_below_the_safe_edge(cx: &mut skaera::TestAppContext) {
        struct Page(bool);
        impl skaera::Render for Page {
            fn render(&mut self, _: &mut Window, _: &mut skaera::Context<Self>) -> impl IntoElement {
                let content = div().size_full().overflow_hidden().child(
                    div().absolute().top(px(403.)).size(px(9.)).bg(skaera::rgb(0x125634)),
                );
                if self.0 {
                    return div().size_full().child(over(content.into_any_element())).into_any_element();
                }
                super::super::ToolbarView::new("plain-scroll")
                    .scroll(&skaera::ScrollHandle::new())
                    .content(content)
                    .into_any_element()
            }
        }
        cx.update(|cx| cx.set_global(Style::for_scheme("Inter".into(), false, crate::style::DEFAULT_ACCENT)));
        for floating in [true, false] {
            let (_, window) = cx.add_window_view(|_, _| Page(floating));
            window.simulate_typing_on_screen();
            for kept in [34., 300., 0., 20.] {
                window.simulate_keyboard(px(kept), skaera::size(px(320.), px(400.)));
                window.update(|window, _| window.refresh());
                window.run_until_parked();
                let seen = window.update(|window, _| {
                    window.rendered_scene().fills().any(|(_, color)| color == skaera::rgb(0x125634).into())
                });
                assert_eq!(seen, kept == 34. || kept == 20., "kept {kept}");
            }
        }
    }
}
