//! A strip of tabs, each a page kept open: folders, documents. Unlike a
//! [`ViewSwitcher`](super::ViewSwitcher)'s, they come and go: each closes,
//! and more open beside them.
//!
//! A strip shows only with more than one tab, and takes no room with one: an
//! app builds it always, and it opens and closes by itself. A new tab grows
//! as the others make room, and a closed one shrinks away.
//!
//! The tabs share the strip's width. Once that would squeeze them past
//! [`TabBar::least`], they keep that width, lose their icons, and the strip
//! scrolls, its cut edges fading; a button then counts them, for the app to
//! list them all ([`TabBar::on_list`]). The one shown is always scrolled to.
//!
//! A tab closes by its button (shown on the tab shown, and under the
//! pointer), a middle click, or Delete.
//!
//! Dragged, a tab follows the pointer on a spring, stretching a little with its
//! speed, and the others step aside. It can be thrown along the strip, which
//! holds on to it for a moment before it comes off. Off it
//! ([`TabBarState::is_out`]), it's a [`DraggedTab`] that anything can take
//! ([`TabBar::on_adopt`] for another strip's), and let go outside the window
//! it becomes one of its own ([`TabBar::on_detach`]).
//!
//! Screen readers hear a tab list of tabs, each saying whether it's shown
//! and its place. Each is a Tab stop: Left and Right move along them, Home
//! and End to the first and last, and Enter or Space shows the one they're
//! on.

use super::tab_out::{self, Detach, Look};
use super::tab_spots::{Held, Spots, Wanted};
use crate::button::{Button, ButtonSize};
use crate::icons::icon;
use crate::motion;
use crate::press::{Fill, press_fill};
use crate::slide::Slide;
use crate::style::{Style, radius, size, text};
use skaera::prelude::*;
use skaera::{
    App, Context, Div, DragMoveEvent, FontWeight, Haptic, HasPopup, MouseButton, MouseUpEvent, Role,
    ScrollHandle, SharedString, Stateful, Window, WindowOptions, canvas, deferred, div, fill, linear_color_stop,
    linear_gradient, point, px, size as extent,
};
use std::cell::RefCell;
use std::rc::Rc;

/// The room round the tabs in their track, and between them.
pub(super) const INSET: f32 = 3.;
pub(super) const GAP: f32 = 2.;
/// How much of the tab beside the one shown stays in sight.
const PEEK: f32 = 30.;
/// How wide a cut edge's fade is.
const FADE: f32 = 26.;

type On<T> = Rc<dyn Fn(&T, &mut Window, &mut App) + 'static>;
type Do = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// One tab: a name that stays its own as it moves (its element id and debug
/// selector), its label, and an icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab {
    pub name: SharedString,
    pub label: SharedString,
    pub icon: Option<SharedString>,
}

impl Tab {
    pub fn new(name: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Tab {
            name: name.into(),
            label: label.into(),
            icon: None,
        }
    }

    /// The icon before its label, while there's room for one.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }
}

/// A tab being dragged: which strip it's from, and which it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraggedTab {
    pub bar: SharedString,
    pub tab: Tab,
}

/// What a drag shows by itself: nothing, as the strip draws the tab
/// ([`Lifted`](super::tab_spots::Lifted)).
struct Drawn;

impl Render for Drawn {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// What a strip keeps between frames: how far it's scrolled, the tab it last
/// scrolled to, and where its tabs are.
#[derive(Clone, Default)]
pub struct TabBarState(pub(super) Rc<RefCell<Kept>>);

impl TabBarState {
    /// Whether one of the strip's tabs is dragged off it, over its own window:
    /// not while the strip still holds on to it, and not once it has a window
    /// of its own. For what shows only then, such as a place to drop it.
    pub fn is_out(&self, cx: &App) -> bool {
        let kept = self.0.borrow();
        let off = kept.spots.held.as_ref().is_some_and(|held| held.out && !held.carried);
        off && cx.is_dragging::<DraggedTab>()
    }
}

#[derive(Default)]
pub(super) struct Kept {
    scroll: ScrollHandle,
    seen: Option<(SharedString, usize, usize)>,
    pub spots: Spots,
}

/// Which part of a strip [`TabBar::build_with`] is passing through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabPart {
    Tab(usize),
    /// The button that counts the tabs.
    List,
    /// The button that opens another.
    New,
}

/// How the tabs share the strip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Shares {
    pub tab: f32,
    /// The track's own width, and how far it scrolls.
    pub track: f32,
    pub range: f32,
}

impl Shares {
    /// For `count` tabs of at least `least` in a track `alone` wide, or
    /// `beside` with the count beside it.
    pub fn new(count: usize, least: f32, alone: f32, beside: f32) -> Shares {
        let n = count.max(1) as f32;
        let between = 2. * INSET + (n - 1.) * GAP;
        let share = (alone - between) / n;
        if share >= least || count < 2 {
            return Shares {
                tab: share.max(0.),
                track: alone,
                range: 0.,
            };
        }
        let tab = least.max((beside - between) / n);
        Shares {
            tab,
            track: beside,
            range: (between + n * tab - beside).max(0.),
        }
    }

    pub fn left(&self, index: usize) -> f32 {
        INSET + index as f32 * (self.tab + GAP)
    }

    /// How far `count` tabs reach, with the room round them.
    pub fn whole(&self, count: usize) -> f32 {
        self.left(count) - GAP + INSET
    }

    /// How far to scroll, from `now`, for tab `index` to be in sight with a
    /// little of the next.
    fn showing(&self, index: usize, now: f32) -> f32 {
        let left = self.left(index);
        let most = left - PEEK;
        let least = left + self.tab + PEEK - self.track;
        now.max(least).min(most).clamp(0., self.range)
    }

    /// Where a tab let go `x` along the tabs goes, among `count`.
    fn place(&self, x: f32, count: usize) -> usize {
        (((x - INSET) / (self.tab + GAP)).round().max(0.) as usize).min(count)
    }
}

/// A strip of tabs: `TabBar::new(id, &state, width).tab(..).active(..)`.
pub struct TabBar {
    id: SharedString,
    state: TabBarState,
    width: f32,
    label: SharedString,
    tabs: Vec<Tab>,
    active: usize,
    touch: bool,
    list_open: bool,
    below: f32,
    on_activate: Option<On<usize>>,
    on_close: Option<On<usize>>,
    on_move: Option<On<(usize, usize)>>,
    on_adopt: Option<On<(DraggedTab, usize)>>,
    on_detach: Option<Detach>,
    on_list: Option<Do>,
    on_new: Option<Do>,
}

impl TabBar {
    /// A strip called `id` (its element id and debug selector), `width`
    /// points wide, its buttons and all.
    pub fn new(id: impl Into<SharedString>, state: &TabBarState, width: f32) -> Self {
        TabBar {
            id: id.into(),
            state: state.clone(),
            width,
            label: "Tabs".into(),
            tabs: Vec::new(),
            active: 0,
            touch: false,
            list_open: false,
            below: 0.,
            on_activate: None,
            on_close: None,
            on_move: None,
            on_adopt: None,
            on_detach: None,
            on_list: None,
            on_new: None,
        }
    }

    /// The narrowest a tab gets.
    pub fn least(touch: bool) -> f32 {
        if touch { 128. } else { 104. }
    }

    /// What screen readers call the tabs; "Tabs" by default.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// Adds a tab, after any earlier one.
    pub fn tab(mut self, tab: Tab) -> Self {
        self.tabs.push(tab);
        self
    }

    /// Which tab is shown, counting from 0.
    pub fn active(mut self, index: usize) -> Self {
        self.active = index;
        self
    }

    /// Sized for a touchscreen.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// The menu [`TabBar::on_list`] opens is open: its button stays lit.
    pub fn list_open(mut self, open: bool) -> Self {
        self.list_open = open;
        self
    }

    /// Room under the strip, which comes and goes with it.
    pub fn below(mut self, room: f32) -> Self {
        self.below = room;
        self
    }

    /// Showing a tab, called with its index.
    pub fn on_activate(mut self, act: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_activate = Some(Rc::new(act));
        self
    }

    /// Closing a tab, called with its index. Without it, none closes.
    pub fn on_close(mut self, act: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(act));
        self
    }

    /// Moving a tab along the strip, called with where it was and where it
    /// goes, as it's dragged. Without it, none is dragged.
    pub fn on_move(
        mut self,
        act: impl Fn(&(usize, usize), &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_move = Some(Rc::new(act));
        self
    }

    /// Taking a tab dropped here from another strip, called with it and
    /// where it goes.
    pub fn on_adopt(
        mut self,
        act: impl Fn(&(DraggedTab, usize), &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_adopt = Some(Rc::new(act));
        self
    }

    /// Letting a tab go outside the window, which makes it one of its own. The
    /// window is opened as `options` say, for the tab; then `open` puts in it
    /// what belongs there ([`Window::replace_root`]), and closes the tab in
    /// this one. It's given the new window.
    ///
    /// Where the desktop can, that window goes with the pointer as soon as the
    /// tab is out, showing only the tab, and opens out from it once it's let
    /// go. Brought back before that, it's a tab again.
    pub fn on_detach(
        mut self,
        options: impl Fn(&DraggedTab, &App) -> WindowOptions + 'static,
        open: impl Fn(&DraggedTab, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_detach = Some(Detach {
            options: Rc::new(options),
            open: Rc::new(open),
        });
        self
    }

    /// Listing every tab, from the button that counts them.
    pub fn on_list(mut self, act: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_list = Some(Rc::new(act));
        self
    }

    /// Opening another tab, from the button at the strip's end.
    pub fn on_new(mut self, act: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_new = Some(Rc::new(act));
        self
    }

    /// The strip drawn in `style`.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        self.build_with(style, |_, part| part)
    }

    /// The strip drawn in `style`, each tab and button passed through
    /// `each` on its way in: for an app to give it a focus ring, or note
    /// where it is.
    pub fn build_with(
        self,
        style: &Style,
        mut each: impl FnMut(TabPart, Stateful<Div>) -> Stateful<Div>,
    ) -> Stateful<Div> {
        let TabBar {
            id,
            state,
            width,
            label,
            tabs,
            active,
            touch,
            list_open,
            below,
            on_activate,
            on_close,
            on_move,
            on_adopt,
            on_detach,
            on_list,
            on_new,
        } = self;
        let count = tabs.len();
        let height = size::control_height(touch);
        let beside = 4.;
        let counting = if touch { 72. } else { 60. };
        let alone = width - on_new.as_ref().map_or(0., |_| height + beside);
        // Off the strip, one takes no room in it.
        let out = usize::from(state.0.borrow().spots.is_out());
        let shares = Shares::new(
            count - out.min(count),
            Self::least(touch),
            alone,
            alone - on_list.as_ref().map_or(0., |_| counting + beside),
        );
        let over = shares.range > 0.;
        let scroll = state.0.borrow().scroll.clone();
        // Another tab shown, or room for more or fewer: to where it is.
        let seen = tabs
            .get(active)
            .map(|tab| (tab.name.clone(), active, shares.track as usize));
        if state.0.borrow().seen != seen {
            let first = state.0.borrow().seen.is_none();
            let to = point(px(-shares.showing(active, -f32::from(scroll.offset_now().x))), px(0.));
            match first {
                true => scroll.set_offset(to),
                false => scroll.glide_to(to),
            }
            state.0.borrow_mut().seen = seen;
        }
        let show = {
            let scroll = scroll.clone();
            move |index: usize| {
                let now = -f32::from(scroll.offset_now().x);
                scroll.glide_to(point(px(-shares.showing(index, now)), px(0.)));
            }
        };
        let corners = radius::highlight(height - 2. * INSET);
        let on_track = style.on(style.inset);
        // Where each is by now.
        let mut kept = state.0.borrow_mut();
        let sight = scroll.bounds();
        let wanted = Wanted {
            tabs: &tabs,
            shares,
            over,
            width,
            row: (sight.left() + scroll.offset().x).into(),
            sight: sight.left().into(),
            top: f32::from(sight.top()) + INSET,
        };
        kept.spots.run(&wanted, motion::now());
        let (open, icons) = (kept.spots.open.at, kept.spots.icons.at.clamp(0., 1.));
        let (track_width, reach) = (kept.spots.track.at, kept.spots.extent());
        // It scrolls as far as it will once they're all in their places, so
        // that the scroll to a new one isn't cut short.
        let closing_in = (track_width - shares.track).max(0.);
        let extent_now = reach.max(shares.whole(count - out.min(count)) + closing_in);
        let spots = kept.spots.all.clone();
        let held = tabs.iter().position(|tab| kept.spots.lifts(&tab.name));
        let carried = kept.spots.held.as_ref().is_some_and(|held| held.carried);
        let lifted = kept.spots.lifted.clone().filter(|_| !carried);
        drop(kept);
        let outer = {
            let selector = id.clone();
            let state = state.clone();
            // Another frame while they move, and a tab let go is let go.
            let drive = canvas(
                {
                    let state = state.clone();
                    move |_, window, cx| {
                        let mut kept = state.0.borrow_mut();
                        let spots = &mut kept.spots;
                        spots.animate = motion::animate(cx);
                        let dropped = spots.held.is_some() && !cx.is_dragging::<DraggedTab>();
                        if dropped {
                            spots.let_go(0.);
                        }
                        // Held at the strip's end, it scrolls under the tab.
                        let scrolls = over && spots.held.is_some() && !spots.is_out();
                        if spots.moving || dropped || scrolls {
                            motion::next_frame(window);
                        }
                    }
                },
                {
                    let (act, scroll, show) = (on_move.clone(), scroll.clone(), show.clone());
                    let (bar, tabs, detach) = (id.clone(), tabs.clone(), on_detach.clone());
                    move |_, (), window, _| {
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                            if !phase.capture() || event.button != MouseButton::Left {
                                return;
                            }
                            let mut kept = state.0.borrow_mut();
                            let spots = &mut kept.spots;
                            let Some(held) = spots.held.clone() else {
                                return;
                            };
                            let from = spots.order.iter().position(|name| *name == held.name);
                            let Some(from) = from else {
                                return;
                            };
                            if held.out {
                                drop(kept);
                                let tab = tabs.iter().find(|tab| tab.name == held.name);
                                if let Some((detach, tab)) = detach.clone().zip(tab.cloned())
                                    && tab_out::is_outside(event.position, window)
                                {
                                    let bar = bar.clone();
                                    tab_out::open(&detach, DraggedTab { bar, tab }, cx);
                                }
                                return;
                            }
                            // Still held on to, it's not for what's under
                            // the pointer.
                            cx.stop_active_drag(window);
                            let row = scroll.bounds().left() + scroll.offset().x;
                            let Some(left) = spots.let_go(row.into()) else {
                                return;
                            };
                            let to = shares.place(left, count.saturating_sub(1));
                            if let Some(act) = act.as_ref().filter(|_| to != from) {
                                let name = spots.order.remove(from);
                                spots.order.insert(to, name);
                                drop(kept);
                                act(&(from, to), window, cx);
                                show(to);
                            }
                        });
                    }
                },
            );
            div()
                .id(id.clone())
                .debug_selector(move || selector.to_string())
                .relative()
                .flex_none()
                .w(px(width))
                .h(px((height + below) * open))
                .child(drive.absolute().size_0())
        };
        if open <= 0. {
            return outer;
        }

        let chosen = tabs.get(active).map(|tab| tab.name.clone());
        let place_of = |name: &SharedString| spots.iter().position(|spot| spot.tab.name == *name);
        let slide = Slide::keyed(
            spots.len(),
            chosen.as_ref().and_then(place_of).unwrap_or(usize::MAX),
            chosen.unwrap_or_default(),
        );
        let filled = slide.fill(format!("{id}-slide"), on_track.selected, corners, style.rim);
        let closes = if touch { 32. } else { 22. };
        // A tab's icon and words, wherever it is, and what closes it.
        let words = |place: usize, close: Option<Stateful<Div>>| {
            let spot = &spots[place];
            let Tab { name, label, icon: symbol } = spot.tab.clone();
            div()
                .relative()
                .flex_none()
                .w(px(spot.whole.unwrap_or(spot.width.at)))
                .h_full()
                .pl(px(10.))
                .pr(px(if on_close.is_some() { 4. } else { 10. }))
                .flex()
                .items_center()
                .opacity(spot.opacity())
                .children(symbol.filter(|_| icons > 0.).map(|symbol| {
                    // Their room goes with them.
                    slide.ink(
                        place,
                        name.to_string(),
                        style.muted,
                        style.text,
                        div()
                            .relative()
                            .flex_none()
                            .w(px(22. * icons))
                            .overflow_hidden()
                            .opacity((icons * 2. - 1.).max(0.))
                            .child(icon(symbol, 16.)),
                    )
                }))
                .child(
                    div().relative().flex_1().min_w_0().child(slide.ink(
                        place,
                        name.to_string(),
                        style.muted,
                        style.text,
                        div().w_full().text_center().truncate().child(label),
                    )),
                )
                .child(div().flex_none().w(px(if on_close.is_some() { 6. } else { 0. })))
                .children(match (close, on_close.is_some()) {
                    (None, true) => Some(div().flex_none().size(px(closes)).into_any_element()),
                    (close, _) => close.map(IntoElement::into_any_element),
                })
        };
        let look = |index: usize| Look {
            tab: tabs[index].clone(),
            chosen: index == active,
            icons,
            closes: if on_close.is_some() { closes } else { 0. },
            height: height - 2. * INSET,
        };
        let overlay = lifted.zip(held).map(|(lifted, index)| {
            let look = look(index);
            let shape = (lifted.width.at, lifted.stretch.at);
            let left = lifted.left.at - f32::from(sight.left());
            let top = lifted.top.at - f32::from(sight.top());
            let lit = (lifted.lit.at, lifted.off.at);
            let tab = tab_out::tab(&look, shape, lit, style);
            let tab = tab.absolute().left(px(left)).top(px(top));
            let tab = tab.when(out > 0, |tab| tab.debug_selector(|| "dragged-tab".into()));
            // Over everything, and not cut off at the strip's edge.
            deferred(tab).with_priority(1)
        });
        let looks: Vec<Look> = (0..count).map(look).collect();
        let boxed = |place: usize| {
            let spot = &spots[place];
            div()
                .absolute()
                .top(px(INSET))
                .bottom(px(INSET))
                .left(px(spot.left.at))
                .w(px(spot.width.at.max(0.)))
                .rounded(px(corners))
                .when(spot.whole.is_some(), |tab| tab.overflow_hidden())
                .text_size(text::SECONDARY.px())
                .font_weight(FontWeight::SEMIBOLD)
                .child(slide.place(place))
        };
        let leaving: Vec<Div> = (0..spots.len())
            .filter(|place| spots[*place].leaving)
            .map(|place| boxed(place).child(words(place, None)))
            .collect();
        let tabs = tabs.iter().enumerate().map(|(index, tab)| {
            let place = place_of(&tab.name).expect("every tab has its place");
            let Tab {
                name,
                label,
                icon: _,
            } = tab.clone();
            let chosen = index == active;
            let selector = name.clone();
            let group = name.clone();
            let close = on_close.clone().map(|close| {
                let id = SharedString::from(format!("{name}-close"));
                let selector = id.clone();
                let button = div()
                    .id(id.clone())
                    .debug_selector(move || selector.to_string())
                    .role(Role::Button)
                    .aria_label(format!("Close {label}"))
                    .absolute()
                    .inset_0()
                    .rounded_full()
                    .when(!chosen, |close| {
                        close
                            .invisible()
                            .group_hover(group.clone(), |close| close.visible())
                    })
                    .child(press_fill(
                        id.to_string(),
                        Fill {
                            rest: on_track.pressed.opacity(0.),
                            hover: on_track.pressed,
                            pressed: on_track.pressed,
                            radius: closes / 2.,
                            spring: true,
                        },
                    ))
                    // Pressed, it isn't the tab that is.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        close(&index, window, cx)
                    });
                // Its cross comes and goes with the tab's light.
                let rest = style.text.opacity(if chosen { 1. } else { 0. });
                let cross = icon("window-close", 12.).relative();
                div()
                    .id(SharedString::from(format!("{name}-cross")))
                    .relative()
                    .flex_none()
                    .size(px(closes))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(button)
                    .child(crate::press::ink(name.to_string(), rest, style.text, cross))
            });
            let element = boxed(place)
                .id(name.clone())
                .debug_selector(move || selector.to_string())
                .group(group)
                .role(Role::Tab)
                .aria_label(label)
                .aria_selected(chosen)
                .aria_position_in_set(index + 1)
                .aria_size_of_set(count)
                .tab_index(0)
                // Drawn over the rest while it's dragged; those it passes aren't
                // lit by the pointer.
                .when(held == Some(index), |tab| tab.occlude().opacity(0.))
                .child(slide.item(
                    place,
                    name.to_string(),
                    on_track.hover,
                    corners,
                ))
                .child(words(place, close))
                .when_some(on_activate.clone(), |tab, activate| {
                    tab.on_click(move |_, window, cx| activate(&index, window, cx))
                })
                .when_some(on_close.clone(), |tab, close| {
                    tab.on_mouse_up(MouseButton::Middle, move |_, window, cx| {
                        cx.stop_propagation();
                        close(&index, window, cx)
                    })
                })
                .on_key_down({
                    let (close, show) = (on_close.clone(), show.clone());
                    move |event, window, cx| {
                        if event.keystroke.modifiers.modified() {
                            return;
                        }
                        let to = match event.keystroke.key.as_str() {
                            "left" if index > 0 => index - 1,
                            "right" if index + 1 < count => index + 1,
                            "home" => 0,
                            "end" => count - 1,
                            "delete" => {
                                if let Some(close) = close.as_ref().filter(|_| !event.is_held) {
                                    cx.stop_propagation();
                                    close(&index, window, cx);
                                }
                                return;
                            }
                            _ => return,
                        };
                        cx.stop_propagation();
                        super::move_focus(index, to, window);
                        show(to);
                    }
                })
                .when(on_move.is_some(), |el| {
                    let dragged = DraggedTab {
                        bar: id.clone(),
                        tab: tab.clone(),
                    };
                    let (state, wide) = (state.clone(), spots[place].width.at);
                    el.on_drag(dragged, move |dragged, grabbed, window, cx| {
                        let at = window.mouse_position();
                        state.0.borrow_mut().spots.held = Some(Held::new(
                            dragged.tab.name.clone(),
                            (grabbed.x.into(), grabbed.y.into()),
                            wide,
                            (at.x.into(), at.y.into()),
                        ));
                        cx.new(|_| Drawn)
                    })
                });
            each(TabPart::Tab(index), element)
        });
        let edges = {
            let (scroll, colour) = (scroll.clone(), style.inset);
            canvas(
                |_, _, _| {},
                move |track, _, window, _| {
                    let at = -f32::from(scroll.offset().x);
                    let wide = extent(px(FADE), track.size.height);
                    let clear = colour.opacity(0.);
                    // Coming in with what's cut off there.
                    let mut fade = |corner, angle, cut: f32| {
                        let colour = colour.opacity((cut / FADE).clamp(0., 1.));
                        window.paint_quad(fill(
                            skaera::Bounds::new(corner, wide),
                            linear_gradient(
                                angle,
                                linear_color_stop(colour, 0.),
                                linear_color_stop(clear, 1.),
                            ),
                        ));
                    };
                    if at > 0.5 {
                        fade(track.origin, 90., at);
                    }
                    let past = reach - f32::from(track.size.width) - at;
                    if past > 0.5 {
                        fade(point(track.right() - px(FADE), track.top()), 270., past);
                    }
                },
            )
            .absolute()
            .inset_0()
        };
        let mut tabs = tabs.collect::<Vec<_>>();
        // The one that's dragged goes over the rest, and has its own fill.
        let filled = (held != Some(active)).then_some(filled);
        let held = held.map(|held| tabs.remove(held));
        let row = div()
            .id(SharedString::from(format!("{id}-scroll")))
            .size_full()
            .when(over || extent_now > track_width + 0.5, |row| row.overflow_x_scroll())
            .track_scroll(&scroll)
            .flex()
            .child(
                div()
                    .id(SharedString::from(format!("{id}-tabs")))
                    .role(Role::TabList)
                    .aria_label(label)
                    .relative()
                    .flex_none()
                    .w(px(extent_now))
                    .h_full()
                    .children(filled)
                    .children(leaving)
                    .children(tabs)
                    .children(held),
            );
        let track = div()
            .id(SharedString::from(format!("{id}-track")))
            .relative()
            .flex_none()
            .w(px(track_width))
            .h_full()
            .rounded(px(corners + INSET))
            .overflow_hidden()
            .bg(style.inset)
            .map(|track| crate::button::rim(track, style))
            .child(row)
            .when(over, |track| track.child(edges))
            .when_some(on_move, |track, act| {
                let (bar, scroll) = (id.clone(), scroll.clone());
                track.on_drag_move(move |event: &DragMoveEvent<DraggedTab>, window, cx| {
                    if event.drag(cx).bar != bar {
                        return;
                    }
                    let at = event.event.position;
                    let mut kept = state.0.borrow_mut();
                    let spots = &mut kept.spots;
                    let Some(held) = spots.held.as_mut() else {
                        return;
                    };
                    let bounds = event.bounds;
                    let track = (bounds.left(), bounds.top(), bounds.right(), bounds.bottom());
                    let track = (track.0.into(), track.1.into(), track.2.into(), track.3.into());
                    held.moved((at.x.into(), at.y.into()), track, motion::now());
                    if held.out {
                        let held = held.clone();
                        drop(kept);
                        if let Some(detach) = &on_detach
                            && !held.carried
                            && tab_out::is_outside(at, window)
                            && let Some(look) = looks.iter().find(|look| look.tab.name == held.name)
                        {
                            let dragged = event.drag(cx).clone();
                            tab_out::carry(&state, detach, (dragged, look), &held, window, cx);
                        }
                        return;
                    }
                    let along = scroll.bounds().left() + scroll.offset().x;
                    let grabbed = held.grabbed.0 * shares.tab / held.wide.max(1.);
                    let left = held.pointer.0 - grabbed - f32::from(along);
                    let to = shares.place(left, count.saturating_sub(1));
                    let from = spots.order.iter().position(|name| *name == held.name);
                    // Half way over another, it takes its place.
                    if let Some(from) = from.filter(|from| *from != to) {
                        let name = spots.order.remove(from);
                        spots.order.insert(to, name);
                        drop(kept);
                        window.haptic(Haptic::Tick);
                        act(&(from, to), window, cx);
                        show(to);
                    }
                })
            })
            .when_some(on_adopt, |track, adopt| {
                let bar = id.clone();
                track
                    .can_drop(move |dragged, _, _| {
                        dragged
                            .downcast_ref::<DraggedTab>()
                            .is_some_and(|dragged| dragged.bar != bar)
                    })
                    .on_drop(move |dragged: &DraggedTab, window, cx| {
                        let from = scroll.bounds().left() + scroll.offset().x;
                        let along = f32::from(window.mouse_position().x - from);
                        adopt(&(dragged.clone(), shares.place(along, count)), window, cx);
                    })
            });
        let list_room = (alone - track_width).max(0.);
        let list = on_list.filter(|_| over || list_room > 0.5).map(|list| {
            let selector = format!("{id}-list");
            let button = Button::new(selector.clone())
                .flat()
                .size(ButtonSize::Medium)
                .label(format!("{count}"))
                .chevron(true)
                .popup(HasPopup::Menu, list_open)
                .touch(touch)
                .on_click(move |_, window, cx| list(window, cx))
                .build(style)
                .debug_selector(move || selector)
                .aria_label(format!("All {count} tabs"))
                .flex_none()
                .w(px(counting))
                .px(px(8.));
            // Uncovered as the track makes room.
            div()
                .flex_none()
                .w(px(list_room))
                .h_full()
                .when(list_room < counting + beside - 0.5, |room| room.overflow_hidden())
                .child(div().ml(px(beside)).child(each(TabPart::List, button)))
        });
        let new = on_new.map(|new| {
            let selector = format!("{id}-new");
            let button = Button::new(selector.clone())
                .flat()
                .size(ButtonSize::Icon)
                .icon("list-add")
                .label("New tab")
                .shortcut("ctrl-t")
                .touch(touch)
                .on_click(move |_, window, cx| new(window, cx))
                .build(style)
                .debug_selector(move || selector)
                .aria_label("New tab")
                .flex_none()
                .ml(px(beside));
            each(TabPart::New, button)
        });
        outer.when(open < 1., |outer| outer.overflow_hidden()).child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(below))
                .h(px(height))
                .flex()
                .child(track)
                .children(list)
                .children(new)
                .children(overlay)
                // Closing, with one tab left, it takes no more presses.
                .when(count < 2, |strip| {
                    strip.child(div().absolute().inset_0().occlude())
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_share_the_strip_until_they_would_be_too_narrow() {
        let few = Shares::new(3, 100., 400., 340.);
        assert_eq!((few.tab, few.track, few.range), (130., 400., 0.));
        let many = Shares::new(10, 100., 400., 340.);
        assert_eq!((many.tab, many.track, many.range), (100., 340., 684.));
        // One more than fits: the count's room makes it scroll.
        let edge = Shares::new(4, 100., 400., 340.);
        assert_eq!((edge.tab, edge.track), (100., 340.));
        assert!(edge.range > 0.);
        // However narrow the strip, one tab is only as wide.
        assert_eq!(Shares::new(1, 100., 60., 0.).tab, 54.);
    }

    #[test]
    fn a_tab_is_shown_with_a_little_of_the_next() {
        let many = Shares::new(10, 100., 400., 340.);
        assert_eq!(many.showing(0, 0.), 0.);
        assert_eq!(many.showing(0, 500.), 0.);
        assert_eq!(many.showing(9, 0.), many.range);
        // In sight already, nothing moves.
        assert_eq!(many.showing(5, 400.), 400.);
        // Out past the end, only as far as it takes.
        assert_eq!(many.showing(5, 0.), many.left(5) + 100. + PEEK - 340.);
    }

    #[test]
    fn a_tab_let_go_lands_between_the_nearest_two() {
        let few = Shares::new(3, 100., 400., 340.);
        assert_eq!(few.place(-50., 3), 0);
        assert_eq!(few.place(140., 3), 1);
        assert_eq!(few.place(4000., 3), 3);
    }
}
