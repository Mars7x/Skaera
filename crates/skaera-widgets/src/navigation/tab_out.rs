//! A tab off its strip: how it's drawn as it's dragged, and the window it
//! becomes outside the one it's from. That window is there as soon as the tab
//! is out, see-through but for the tab, and goes with the pointer; let go, it
//! opens out from the tab. Where the compositor can't have a window follow the
//! pointer, it opens once the tab is let go.

use super::tab_bar::{DraggedTab, Tab, TabBarState};
use super::tab_spots::Held;
use crate::icons::icon;
use crate::motion::mix;
use crate::style::{Style, radius, size, text};
use skaera::prelude::*;
use skaera::{
    AnyWindowHandle, App, Bounds, Context, Div, FontWeight, Pixels, Point, Window,
    WindowBackgroundAppearance, WindowDecorations, WindowDrag, WindowOptions, div, point, px,
};
use std::cell::RefCell;
use std::rc::Rc;

/// How a tab that's let go outside gets a window
/// ([`TabBar::on_detach`](super::TabBar::on_detach)).
#[derive(Clone)]
pub(super) struct Detach {
    pub options: Rc<dyn Fn(&DraggedTab, &App) -> WindowOptions>,
    pub open: Rc<dyn Fn(&DraggedTab, &mut Window, &mut App)>,
}

/// What a dragged tab looks like.
#[derive(Clone)]
pub(super) struct Look {
    pub tab: Tab,
    pub chosen: bool,
    /// How much of its icon's room there is.
    pub icons: f32,
    /// The room its × has, which isn't drawn.
    pub closes: f32,
    pub height: f32,
}

/// A dragged tab, `width` wide, longer and thinner by `stretch`. It's `lit` as
/// the tab that's shown is, and `off` the strip it's a surface of its own, each
/// from 0 to 1.
pub(super) fn tab(
    look: &Look,
    (width, stretch): (f32, f32),
    (lit, off): (f32, f32),
    style: &Style,
) -> Div {
    let (longer, thinner) = (width * stretch / 2., look.height * stretch * 0.65);
    let lit = if look.chosen { 1. } else { lit.clamp(0., 1.) };
    let off = off.clamp(0., 1.);
    let fill = mix(style.inset, style.on(style.inset).selected, lit);
    let fill = mix(fill, style.surface.blend(style.selected), off);
    let words = mix(style.muted, style.text, lit);
    let mut shadows = crate::menu::shadows(style);
    for shadow in &mut shadows {
        shadow.color = shadow.color.opacity(off);
    }
    let back = div()
        .absolute()
        .left(px(-longer))
        .right(px(-longer))
        .top(px(thinner))
        .bottom(px(thinner))
        .rounded(px(radius::highlight(look.height)))
        .bg(fill)
        .when(off > 0., |back| back.shadow(shadows));
    div()
        .w(px(width.max(0.)))
        .h(px(look.height))
        .child(crate::button::rim(back, style))
        .child(
            div()
                .relative()
                .size_full()
                .overflow_hidden()
                .pl(px(10.))
                .pr(px(if look.closes > 0. { 10. + look.closes } else { 10. }))
                .flex()
                .items_center()
                .font_family(style.font.clone())
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(text::SECONDARY.px())
                .text_color(words)
                .children(look.tab.icon.clone().filter(|_| look.icons > 0.).map(|symbol| {
                    div()
                        .flex_none()
                        .w(px(22. * look.icons))
                        .overflow_hidden()
                        .opacity((look.icons * 2. - 1.).max(0.))
                        .child(icon(symbol, 16.))
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().w_full().text_center().truncate().child(look.tab.label.clone())),
                ),
        )
}

/// Whether `at` is past the edge of `window`, as it's seen: the room round it for
/// its shadow is outside.
pub(super) fn is_outside(at: Point<Pixels>, window: &Window) -> bool {
    let (inset, whole) = (window.client_inset().unwrap_or_default(), window.viewport_size());
    let along = |at: Pixels, whole: Pixels| at >= inset && at < whole - inset;
    !(along(at.x, whole.width) && along(at.y, whole.height))
}

/// How far the tab is from the edges of the window that carries it.
const PAD: f32 = 12.;

/// The window that goes with the pointer: the tab, and nothing round it.
struct Carrier {
    look: Look,
    place: Bounds<Pixels>,
}

impl Render for Carrier {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let style = cx.global::<Style>();
        // As the app's own frame has it, so that it stays where it is.
        crate::window::set_inset(crate::window::floating(window), window);
        div().size_full().relative().child(placed(&self.look, self.place, style))
    }
}

fn placed(look: &Look, place: Bounds<Pixels>, style: &Style) -> Div {
    tab(look, (place.size.width.into(), 0.), (1., 1.), style)
        .absolute()
        .left(place.left())
        .top(place.top())
        .debug_selector(|| "carried-tab".into())
}

/// The dragged tab has gone out of `window`: a window goes on with it, if the
/// compositor can have one follow the pointer.
pub(super) fn carry(
    state: &TabBarState,
    detach: &Detach,
    (dragged, look): (DraggedTab, &Look),
    held: &Held,
    window: &mut Window,
    cx: &mut App,
) {
    let source = window.window_handle();
    let carrier: Rc<RefCell<Option<AnyWindowHandle>>> = Rc::default();
    let show = {
        let (carrier, detach, dragged) = (carrier.clone(), detach.clone(), dragged.clone());
        let (look, wide, grabbed) = (look.clone(), held.wide, held.grabbed);
        let extent = skaera::size(px(wide), px(look.height));
        move |cx: &mut App| -> Bounds<Pixels> {
            let mut options = (detach.options)(&dragged, cx);
            let whole = options.window_bounds.map_or(px(800.), |bounds| {
                bounds.get_bounds().size.width - px(2. * size::RESIZE_INSET)
            });
            // As far along the window as the pointer is along the tab.
            let along = (grabbed.0 / wide.max(1.)).clamp(0., 1.);
            let left = PAD + (f32::from(whole) - 2. * PAD - wide).max(0.) * along;
            let place = Bounds::new(
                point(px(left + size::RESIZE_INSET), px(PAD + size::RESIZE_INSET)),
                extent,
            );
            if carrier.borrow().is_none() {
                options.carried = Some(point(px(left + grabbed.0), px(PAD + grabbed.1)));
                options.window_background = WindowBackgroundAppearance::Transparent;
                options.window_decorations = Some(WindowDecorations::Client);
                let look = look.clone();
                let opened = cx.open_window(options, |_, cx| cx.new(|_| Carrier { look, place }));
                *carrier.borrow_mut() = opened.ok().map(Into::into);
            }
            place
        }
    };
    let set = {
        let state = state.clone();
        move |carried: bool, cx: &mut App| {
            if let Some(held) = state.0.borrow_mut().spots.held.as_mut() {
                held.carried = carried;
            }
            let _ = source.update(cx, |_, window, _| window.refresh());
        }
    };
    let first = show.clone();
    let (open, look) = (detach.open.clone(), look.clone());
    let close = move |carrier: &RefCell<Option<AnyWindowHandle>>, cx: &mut App| {
        if let Some(carrier) = carrier.take() {
            let _ = carrier.update(cx, |_, window, _| window.remove_window());
        }
    };
    let end = move |cx: &mut App| {
        let _ = source.update(cx, |_, window, cx| cx.stop_active_drag(window));
    };
    let set_out = set.clone();
    let started = window.start_window_drag(cx, move |event, cx| match event {
        WindowDrag::Out => {
            set(true, cx);
            show(cx);
        }
        WindowDrag::In => {
            close(&carrier, cx);
            set(false, cx);
        }
        WindowDrag::Cancelled => {
            close(&carrier, cx);
            set(false, cx);
            end(cx);
        }
        WindowDrag::Dropped => {
            let place = show(cx);
            end(cx);
            let Some(carrier) = carrier.take() else {
                return;
            };
            let (look, dragged, open) = (look.clone(), dragged.clone(), open.clone());
            let _ = carrier.update(cx, |_, window, cx| {
                let style = cx.global::<Style>().clone();
                let corners = radius::highlight(look.height);
                let cover = move |at: f32| {
                    let left = (1. - at * 1.6).clamp(0., 1.);
                    placed(&look, place, &style).opacity(left).into_any_element()
                };
                window.open_out(place, px(corners), cover, cx);
                open(&dragged, window, cx);
                window.activate_window();
            });
        }
    });
    if started {
        if let Some(held) = state.0.borrow_mut().spots.held.as_mut() {
            held.carried = true;
        }
        cx.defer(move |cx| {
            first(cx);
            set_out(true, cx);
        });
    }
}

/// The dragged tab was let go outside the window, with nothing to carry it.
pub(super) fn open(detach: &Detach, dragged: DraggedTab, cx: &mut App) {
    let detach = detach.clone();
    cx.defer(move |cx| {
        let options = (detach.options)(&dragged, cx);
        let opened = cx.open_window(options, |_, cx| cx.new(|_| Empty));
        if let Ok(opened) = opened {
            let _ = AnyWindowHandle::from(opened)
                .update(cx, |_, window, cx| (detach.open)(&dragged, window, cx));
        }
    });
}

struct Empty;

impl Render for Empty {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
