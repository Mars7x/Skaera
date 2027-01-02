//! The bar across the top of a window or pane: content at its start, a title,
//! content at its end, and the window buttons where the desktop puts them.
//! Dragging it moves the window; a double click does what the desktop does
//! with one on a title bar, and a right click shows the window menu
//! ([`crate::window::drag_area`]).
//!
//! Screen readers hear a title bar holding its content and the window
//! buttons, each a button named for what it does (Minimize, Maximize or
//! Restore, Close). They're for the pointer, never Tab stops
//! ([`window::round_button`]).

use crate::style::{Style, size};
use crate::window::{self, ButtonLayout, Look, WindowButton, perform};
use skaera::prelude::*;
use skaera::{AnyElement, App, Div, SharedString, Stateful, StyleRefinement, Window, div, px};
use std::rc::Rc;

/// The room at a header bar's either end: as much as above and below its
/// buttons, so Close sits square in the window's corner, as far from the top
/// as from the side; and in the same place in every header of every app.
pub const fn padding(touch: bool) -> f32 {
    (size::header_height(touch) - size::control_height(touch)) / 2.
}

/// What a header's Close does instead of closing the window.
type OnClose = Rc<dyn Fn(&mut Window, &mut App)>;

/// A header bar: `HeaderBar::new(id).start(..).title(..).end(..)`.
///
/// It's a row [`size::header_height`] tall, its children centred on its middle
/// line: at the start, the window buttons the desktop puts there,
/// [`HeaderBar::back`] and the start content; the title, centred on the whole
/// bar (it moves off the middle only where one side's content leaves it no
/// room, and is cut short before either side is); at the end, the end content,
/// [`HeaderBar::trailing`] and the window buttons the desktop puts there. A
/// title is [`page_title`](crate::navigation::page_title), the same in every
/// header: an app's name over its sidebar, a page's name over the page. The
/// row's padding is the app's to set, as on any element (it's [`Styled`]), but
/// for its padding beside the window buttons and Back: six points, in every
/// header, so they don't move between pages. Its gap is the least room between
/// the title and either side.
///
/// A window split into panes, each with its own header (a sidebar's and a
/// page's), shows the start buttons in the first and the end buttons in the
/// last: [`HeaderBar::start_buttons`] and [`HeaderBar::end_buttons`].
///
/// Close removes the window, unless the app closes it its own way
/// ([`HeaderBar::on_close`]). The shadow it casts over content scrolled
/// under it is its [`crate::ToolbarView`]'s, as a top bar there.
#[derive(IntoElement)]
pub struct HeaderBar {
    id: SharedString,
    base: Stateful<Div>,
    back: Option<AnyElement>,
    start: Vec<AnyElement>,
    title: Option<AnyElement>,
    end: Vec<AnyElement>,
    trailing: Option<AnyElement>,
    touch: bool,
    lit: bool,
    start_buttons: bool,
    end_buttons: bool,
    palette: Option<Style>,
    on_close: Option<OnClose>,
}

impl HeaderBar {
    /// Spacing between adjacent controls on each side of a desktop header.
    pub const SIDE_GAP: f32 = 6.;

    /// Flat neighbours in the page header. Each action draws its own feedback.
    pub fn actions(id: impl Into<SharedString>, buttons: impl IntoIterator<Item = AnyElement>) -> Stateful<Div> {
        let id = id.into();
        div().id(id.clone())
            .debug_selector(move || id.to_string())
            .flex_none()
            .flex()
            .items_center()
            .gap(px(2.))
            .children(buttons)
    }

    /// A header bar called `id`, its element id and debug selector. It
    /// keeps its press between frames under it, so it must be unique in the
    /// window.
    pub fn new(id: impl Into<SharedString>) -> Self {
        let id: SharedString = id.into();
        let selector = id.clone();
        HeaderBar {
            base: div()
                .id(id.clone())
                .debug_selector(move || selector.to_string())
                .role(skaera::Role::TitleBar)
                .relative()
                .flex_none()
                .h(px(size::header_height(false)))
                .flex()
                .items_center(),
            id,
            back: None,
            start: Vec::new(),
            title: None,
            end: Vec::new(),
            trailing: None,
            touch: false,
            lit: false,
            start_buttons: true,
            end_buttons: true,
            palette: None,
            on_close: None,
        }
    }

    /// Back ([`crate::navigation::back_button`]), first at the start: at
    /// the same place in every header, six points from the bar's start
    /// edge (eight points after any start window buttons), whatever the
    /// bar's own padding, so it doesn't move as pages change. The start
    /// content follows it.
    pub fn back(mut self, button: impl IntoElement) -> Self {
        self.back = Some(button.into_any_element());
        self
    }

    /// Adds `child` to the start, after any earlier one.
    pub fn start(mut self, child: impl IntoElement) -> Self {
        self.start.push(child.into_any_element());
        self
    }

    /// The title, centred on the bar: a [`page_title`](crate::navigation::page_title)
    /// for text, or a widget such as a [`ViewSwitcher`](crate::ViewSwitcher).
    pub fn title(mut self, child: impl IntoElement) -> Self {
        self.title = Some(child.into_any_element());
        self
    }

    /// Adds `child` to the end, after any earlier one.
    pub fn end(mut self, child: impl IntoElement) -> Self {
        self.end.push(child.into_any_element());
        self
    }

    /// Something kept beside the end's window buttons, at the same distance
    /// from them in every header, so neither moves between pages whatever
    /// comes before them.
    pub fn trailing(mut self, child: impl IntoElement) -> Self {
        self.trailing = Some(child.into_any_element());
        self
    }

    /// Sized for a touchscreen: a taller bar and window buttons a finger
    /// can take. Set it before the bar's own height, if any.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self.base = self.base.h(px(size::header_height(touch)));
        self
    }

    /// Keeps the window buttons lit while the window isn't active, because
    /// one of its own popups has the focus.
    pub fn lit(mut self, lit: bool) -> Self {
        self.lit = lit;
        self
    }

    /// Whether this bar shows the buttons the desktop puts at the window's
    /// start.
    pub fn start_buttons(mut self, show: bool) -> Self {
        self.start_buttons = show;
        self
    }

    /// Whether this bar shows the buttons the desktop puts at the window's
    /// end.
    pub fn end_buttons(mut self, show: bool) -> Self {
        self.end_buttons = show;
        self
    }

    /// The colours to draw the window buttons in, where the bar is drawn in
    /// a palette of its own; otherwise the [`Style`] global's.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// What Close does, in place of removing the window.
    pub fn on_close(mut self, close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(close));
        self
    }
}

impl Styled for HeaderBar {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl RenderOnce for HeaderBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = match self.palette {
            Some(style) => style,
            None => cx.global::<Style>().clone(),
        };
        let layout = cx.try_global::<ButtonLayout>().cloned().unwrap_or_default();
        let controls = window.window_controls();
        let maximized = window.is_maximized();
        let look = Look {
            touch: self.touch,
            lit: self.lit,
            still: false,
        };
        let on_close = self.on_close;
        let buttons = |side: &[WindowButton]| -> Vec<AnyElement> {
            side.iter()
                .filter(|button| button.allowed(&controls))
                .map(|&button| {
                    let close = on_close.clone();
                    let element = window::window_button(button, maximized, look, &style).on_click(
                        move |_, window, cx| match (&close, button) {
                            (Some(close), WindowButton::Close) => close(window, cx),
                            _ => perform(button.action(), window, cx),
                        },
                    );
                    // Never focused (`window::round_button`): no ring.
                    element.into_any_element()
                })
                .collect()
        };
        let start = if self.start_buttons {
            buttons(&layout.start)
        } else {
            Vec::new()
        };
        let end = if self.end_buttons {
            buttons(&layout.end)
        } else {
            Vec::new()
        };
        let group = |children: Vec<AnyElement>| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(4.))
                .children(children)
        };
        // The window's, not the page's this is the header of: they stay as
        // one page goes and another comes.
        let windows = |buttons: Vec<AnyElement>| {
            let any = !buttons.is_empty();
            any.then(|| skaera::staying(group(buttons)).into_any_element())
        };
        let has_end = !end.is_empty() || self.trailing.is_some();
        // Back eight points after the start buttons, as the trailing
        // element is before the end's: the group's gap and its own margin.
        let has_buttons = !start.is_empty();
        let back = self.back.map(|back| {
            div()
                .flex_none()
                .when(has_buttons, |back| back.ml(px(4.)))
                .child(back)
                .into_any_element()
        });
        let start: Vec<AnyElement> = windows(start).into_iter().chain(back).collect();
        // The two sides share the room the title leaves equally (from no
        // width, never under their content's), so the title sits on the bar's
        // middle.
        let side = || div().flex_1().flex().items_center().gap(px(HeaderBar::SIDE_GAP));
        let start_side = side()
            .when(!start.is_empty(), |side| side.child(group(start)))
            .children(self.start);
        let end_side = side()
            .justify_end()
            .children(self.end)
            .when(has_end, |side| {
                // The trailing element eight points from the first button:
                // the group's gap and its own margin.
                let trailing = self.trailing.map(|trailing| {
                    div()
                        .flex_none()
                        .mr(px(4.))
                        .child(trailing)
                        .into_any_element()
                });
                side.child(group(trailing.into_iter().chain(windows(end)).collect()))
            });
        let title = div()
            .flex_shrink()
            .min_w_0()
            .flex()
            .items_center()
            .justify_center()
            .children(self.title);
        // Its ends `padding` from its edges, whatever the app asked: Back
        // and the window buttons in the same place in every header.
        let padding = px(padding(self.touch));
        self.base
            .pl(padding)
            .pr(padding)
            .child(window::drag_area(self.id))
            .child(start_side)
            .child(title)
            .child(end_side)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{Menu, MenuButton, MenuItem};
    use crate::window::{TitlebarAction, WindowAction, record_actions, recorded_actions};
    use skaera::{
        Context, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
        Point, Render, TestAppContext, VisualTestContext, point,
    };

    thread_local! {
        /// How many times Back was clicked.
        static BACK_CLICKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    /// A window that's all header: Back at its start, a title, and the
    /// window's buttons.
    struct Header;

    impl Render for Header {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(
                HeaderBar::new("header")
                    .px(px(12.))
                    .gap(px(8.))
                    .start(
                        div()
                            .id("back")
                            .debug_selector(|| "back".into())
                            .size(px(34.))
                            // As most controls do, its click goes no further.
                            .on_click(|_, _, cx| {
                                cx.stop_propagation();
                                BACK_CLICKS.with(|n| n.set(n.get() + 1))
                            }),
                    )
                    .title(div().flex_1().child("Title")),
            )
        }
    }

    /// A header as apps have them, with nothing set but its title.
    struct Plain;

    impl Render for Plain {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(HeaderBar::new("header").title(div().child("Title")))
        }
    }

    #[skaera::test]
    fn close_sits_square_in_the_windows_corner(cx: &mut TestAppContext) {
        open(cx, "appmenu:close");
        let (_, window) = cx.add_window_view(|_, _| Plain);
        window.run_until_parked();
        let header = window.debug_bounds("header").unwrap();
        let close = window.debug_bounds(WindowButton::Close.id()).unwrap();
        // As far from the side as from the top.
        assert_eq!(header.right() - close.right(), close.top() - header.top());
    }

    fn open<'a>(cx: &'a mut TestAppContext, layout: &str) -> &'a mut VisualTestContext {
        let layout = ButtonLayout::parse(layout);
        cx.update(|cx| {
            cx.set_global(Style::for_scheme(
                "Inter".into(),
                false,
                crate::style::DEFAULT_ACCENT,
            ));
            cx.set_global(layout);
            record_actions(cx);
        });
        let (_, window) = cx.add_window_view(|_, _| Header);
        window.run_until_parked();
        window
    }

    fn press(window: &mut VisualTestContext, at: Point<Pixels>, count: usize) {
        window.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: count,
            first_mouse: false,
        });
    }

    fn release(window: &mut VisualTestContext, at: Point<Pixels>, count: usize) {
        window.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count: count,
        });
    }

    fn double_click(window: &mut VisualTestContext, at: Point<Pixels>) {
        for count in 1..=2 {
            press(window, at, count);
            release(window, at, count);
        }
        window.run_until_parked();
    }

    fn drag(window: &mut VisualTestContext, from: Point<Pixels>) {
        press(window, from, 1);
        // A frame drawn between the press and the drag keeps the press.
        window.update(|window, _| window.refresh());
        window.run_until_parked();
        window.simulate_event(MouseMoveEvent {
            position: from + point(px(12.), px(0.)),
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        });
        release(window, from + point(px(12.), px(0.)), 1);
        window.run_until_parked();
    }

    #[skaera::test]
    fn only_close_is_circular_at_rest_on_hover_and_when_pressed(cx: &mut TestAppContext) {
        struct Controls(bool);
        impl Render for Controls {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let style = cx.global::<Style>();
                let look = window::Look { touch: self.0, ..Default::default() };
                div().flex()
                    .child(window::window_button(window::WindowButton::Close, false, look, style))
                    .child(window::close_button("dialog-close", look, style))
                    .child(window::window_button(window::WindowButton::Maximize, false, look, style))
            }
        }
        open(cx, "appmenu:close");
        cx.update(|cx| cx.set_animations_enabled(false));
        for touch in [false, true] {
            let (_, window) = cx.add_window_view(|_, _| Controls(touch));
            window.run_until_parked();
            for (id, radius) in [("close-window", 12.), ("dialog-close", 12.), ("maximize-window", 8.)] {
                let target = window.debug_bounds(id).unwrap();
                assert_eq!(target.size.width, px(if touch { 48. } else { 36. }));
                for state in 0..3 {
                    match state {
                        1 => window.simulate_mouse_move(target.center(), None, Modifiers::default()),
                        2 => press(window, target.center(), 1),
                        _ => {}
                    }
                    window.run_until_parked();
                    window.update(|w, _| {
                        let scale = w.scale_factor();
                        let tile = target.inset((target.size.width - px(24.)) / 2.).scale(scale);
                        let quad = w.rendered_scene().quads().iter().find(|q| q.bounds == tile)
                            .expect("centred 24-point tile");
                        assert_eq!(quad.corner_radii, skaera::Corners::all(px(radius).scale(scale)));
                    });
                }
                release(window, target.center(), 1);
            }
        }
    }

    #[skaera::test]
    fn mobile_header_actions_are_flat_and_keep_their_targets(cx: &mut TestAppContext) {
        struct Mobile(bool);
        impl Render for Mobile {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let add = crate::Button::new("add").mobile_header().touch(self.0)
                    .size(crate::ButtonSize::Icon).icon("list-add").label("Add")
                    .build(cx.global::<Style>()).debug_selector(|| "add".into());
                let menu = MenuButton::new("more").mobile_header().touch(self.0)
                    .icon("open-menu").label("Menu").menu(Menu::new());
                HeaderBar::new("header").touch(self.0).end(HeaderBar::actions(
                    "actions", [add.into_any_element(), menu.into_any_element()],
                ))
            }
        }
        open(cx, "appmenu:close");
        for touch in [false, true] {
            let (_, window) = cx.add_window_view(|_, _| Mobile(touch));
            window.run_until_parked();
            let add = window.debug_bounds("add").unwrap();
            let menu = window.debug_bounds("more").unwrap();
            assert_eq!(add.size, menu.size);
            assert!(add.size.width >= px(if touch { 54. } else { 44. }));
            assert!(add.right() < menu.left());
            assert!(menu.right() < window.debug_bounds("close-window").unwrap().left());
            // Check actual paints, including the steady hold with motion disabled.
            for light in [true, false] {
                let style = Style::for_scheme("Inter".into(), light, crate::style::DEFAULT_ACCENT);
                window.update(|window, cx| {
                    cx.set_animations_enabled(false);
                    cx.set_global(style.clone());
                    window.refresh();
                });
                let check = |window: &mut VisualTestContext, expected: skaera::Hsla| {
                    window.run_until_parked();
                    window.update(|window, _| {
                        // The inner highlight stays centred even when the wider
                        // hit target is pressed at its edge.
                        let inset = (add.size.width - px(36.)) / 2.;
                        assert!(inset > px(0.));
                        let target = add.inset(inset).scale(window.scale_factor());
                        let mut fills = window.rendered_scene().fills().filter(|(bounds, colour)| {
                            bounds == &target && colour.a > 0.
                        });
                        assert_eq!(fills.next().map(|(_, colour)| colour), Some(expected));
                        assert!(fills.next().is_none());
                    });
                };
                let edge = point(add.left() + px(1.), add.center().y);
                window.simulate_mouse_move(edge, None, Modifiers::default());
                check(window, style.hover);
                press(window, edge, 1);
                check(window, style.pressed);
                release(window, edge, 1);
                check(window, style.hover);
            }
            window.update(|window, _| {
                assert!(!window.rendered_scene().batches().any(|batch|
                    matches!(batch, skaera::platform::PrimitiveBatch::Backdrops(_))));
            });
        }
    }

    /// A phone's header, with what floats over the page in it.
    struct Floats;

    impl Render for Floats {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            use crate::{Button, ButtonPill, ButtonSize};
            let style = cx.global::<Style>().clone();
            let button = |id: &'static str| Button::new(id).size(ButtonSize::Icon).icon("list-add").label(id);
            let alone = button("alone").floating().build(&style).debug_selector(|| "alone".into());
            let shared = ButtonPill::new("shared").button(button("add").in_pill().build(&style));
            div().size_full().child(
                HeaderBar::new("header")
                    .start(alone)
                    .title(div())
                    .end(MenuButton::new("menu").floating().icon("open-menu").label("Menu").menu(Menu::new()))
                    .end(shared.build(&style)),
            )
        }
    }

    /// A menu's button floats with an icon alone, or with words and its arrow, as high as the
    /// pill beside it.
    #[skaera::test]
    fn a_floating_menu_button_is_as_high_as_the_pill_beside_it(cx: &mut TestAppContext) {
        struct Menus(bool);
        impl Render for Menus {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                use crate::{Button, ButtonPill, ButtonSize};
                let style = cx.global::<Style>().clone();
                let add = Button::new("add").size(ButtonSize::Icon).touch(self.0).icon("list-add").label("Add");
                let menu = |id: &'static str| MenuButton::new(id).touch(self.0).floating().menu(Menu::new());
                div().size_full().child(
                    HeaderBar::new("header")
                        .start(menu("words").label("Somebody"))
                        .title(div())
                        .end(menu("icon").icon("open-menu").label("Menu"))
                        .end(ButtonPill::new("shared").button(add.in_pill().build(&style)).build(&style)),
                )
            }
        }
        open(cx, "appmenu:close");
        for touch in [false, true] {
            let (_, window) = cx.add_window_view(|_, _| Menus(touch));
            window.run_until_parked();
            let size = |window: &mut VisualTestContext, id| window.debug_bounds(id).unwrap().size;
            let shared = size(window, "shared");
            let (words, icon) = (size(window, "words"), size(window, "icon"));
            assert_eq!((words.height, icon.height), (shared.height, shared.height), "touch {touch}");
            assert_eq!(icon.width, icon.height, "a circle");
            assert!(words.width > words.height, "its words are kept");
        }
    }

    /// Pushed, a floating pill stretches: the window stays where it is.
    #[skaera::test]
    fn pushing_a_floating_pill_moves_no_window(cx: &mut TestAppContext) {
        open(cx, "appmenu:close");
        let (_, window) = cx.add_window_view(|_, _| Floats);
        window.run_until_parked();
        for pill in ["alone", "menu", "shared"] {
            let at = window.debug_bounds(pill).unwrap().center();
            drag(window, at);
            assert!(actions(window).is_empty(), "{pill}");
        }
        // Between the two.
        let at = window.debug_bounds("header").unwrap().center();
        drag(window, at);
        assert_eq!(actions(window), [WindowAction::Move]);
    }

    /// The header's empty space, right of its title.
    fn empty(window: &mut VisualTestContext) -> Point<Pixels> {
        let header = window.debug_bounds("header").unwrap();
        let close = window.debug_bounds("close-window").unwrap();
        point(close.left() - px(20.), header.center().y)
    }

    fn actions(window: &mut VisualTestContext) -> Vec<WindowAction> {
        window.update(|_, cx| recorded_actions(cx))
    }

    #[skaera::test]
    fn a_double_click_does_what_gnome_is_set_to(cx: &mut TestAppContext) {
        let window = open(cx, "appmenu:close");
        let at = empty(window);
        // Without the setting, it maximizes.
        double_click(window, at);
        assert_eq!(actions(window), [WindowAction::ToggleMaximize]);
        for (setting, done) in [
            ("'minimize'", Some(WindowAction::Minimize)),
            ("'menu'", Some(WindowAction::Menu(at))),
            ("'none'", None),
        ] {
            window.update(|_, cx| {
                record_actions(cx);
                cx.set_global(TitlebarAction::parse(setting));
            });
            double_click(window, at);
            assert_eq!(
                actions(window),
                done.into_iter().collect::<Vec<_>>(),
                "{setting}"
            );
        }
    }

    #[skaera::test]
    fn a_click_after_a_move_is_not_a_double_click(cx: &mut TestAppContext) {
        let window = open(cx, "appmenu:close");
        let at = empty(window);
        drag(window, at);
        assert_eq!(actions(window), [WindowAction::Move]);
        // Skaera counts this as a second click: the window moved along, and
        // the pointer is where it was in it.
        press(window, at, 2);
        release(window, at, 2);
        window.run_until_parked();
        assert_eq!(actions(window), [WindowAction::Move]);
    }

    #[skaera::test]
    fn a_control_in_the_header_moves_the_window_but_never_double_clicks(cx: &mut TestAppContext) {
        let window = open(cx, "appmenu:close");
        let back = window.debug_bounds("back").unwrap().center();
        double_click(window, back);
        assert!(actions(window).is_empty(), "two clicks on Back");
        drag(window, back);
        assert_eq!(actions(window), [WindowAction::Move]);
    }

    #[skaera::test]
    fn a_drag_from_a_control_moves_the_window_and_never_clicks_it(cx: &mut TestAppContext) {
        let window = open(cx, "appmenu:close");
        BACK_CLICKS.with(|n| n.set(0));
        let back = window.debug_bounds("back").unwrap().center();
        // Let go where it was pressed, as a compositor that hands the
        // release back after the move does: still no click.
        press(window, back, 1);
        window.update(|window, _| window.refresh());
        window.run_until_parked();
        window.simulate_event(MouseMoveEvent {
            position: back + point(px(12.), px(0.)),
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        });
        release(window, back, 1);
        window.run_until_parked();
        assert_eq!(actions(window), [WindowAction::Move]);
        assert_eq!(BACK_CLICKS.with(|n| n.get()), 0, "Back was clicked");
        // The next press is a click again.
        press(window, back, 1);
        release(window, back, 1);
        window.run_until_parked();
        assert_eq!(BACK_CLICKS.with(|n| n.get()), 1);
        // And leaves no press behind for a drag that never pressed here.
        window.simulate_event(MouseMoveEvent {
            position: back + point(px(12.), px(0.)),
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        });
        window.run_until_parked();
        assert_eq!(actions(window), [WindowAction::Move]);
    }

    #[skaera::test]
    fn a_drag_from_a_window_button_moves_the_window_and_never_presses_it(
        cx: &mut TestAppContext,
    ) {
        let window = open(cx, "appmenu:close");
        let close = window.debug_bounds("close-window").unwrap().center();
        drag(window, close);
        assert_eq!(actions(window), [WindowAction::Move]);
        // Clicked where it's let go, it closes the window.
        record_actions_in(window);
        press(window, close, 1);
        assert!(actions(window).is_empty());
        release(window, close, 1);
        window.run_until_parked();
        assert_eq!(actions(window), [WindowAction::Close]);
    }

    struct WithMenu;

    impl Render for WithMenu {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let style = cx.global::<Style>().clone();
            let menu = Menu::new().item(MenuItem::new("about", "About"));
            let button = MenuButton::new("main-menu")
                .icon("open-menu")
                .label("Menu")
                .menu(menu)
                .build(&style, window, cx);
            div().size_full().child(HeaderBar::new("header").end(button))
        }
    }

    #[skaera::test]
    fn a_menu_button_opens_as_its_let_go_and_drags_the_window(cx: &mut TestAppContext) {
        open(cx, "appmenu:close");
        let (_, window) = cx.add_window_view(|_, _| WithMenu);
        window.run_until_parked();
        let at = window.debug_bounds("main-menu").unwrap().center();
        let shown = |window: &mut VisualTestContext| {
            window.run_until_parked();
            window.debug_bounds("main-menu-menu-about").is_some()
        };
        drag(window, at);
        assert_eq!(actions(window), [WindowAction::Move]);
        assert!(!shown(window), "a drag opened the menu");
        press(window, at, 1);
        assert!(!shown(window), "the press opened the menu");
        release(window, at, 1);
        assert!(shown(window), "the click didn't");
    }

    fn record_actions_in(window: &mut VisualTestContext) {
        window.update(|_, cx| record_actions(cx));
    }

    #[skaera::test]
    fn a_right_click_shows_the_window_menu(cx: &mut TestAppContext) {
        let window = open(cx, "appmenu:close");
        let at = empty(window);
        window.simulate_event(MouseDownEvent {
            button: MouseButton::Right,
            position: at,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        });
        assert_eq!(actions(window), [WindowAction::Menu(at)]);
    }

    #[skaera::test]
    fn the_window_buttons_go_where_gnome_puts_them(cx: &mut TestAppContext) {
        let window = open(cx, "close,minimize:maximize");
        let header = window.debug_bounds("header").unwrap();
        let back = window.debug_bounds("back").unwrap();
        let close = window.debug_bounds("close-window").unwrap();
        let minimize = window.debug_bounds("minimize-window").unwrap();
        let maximize = window.debug_bounds("maximize-window").unwrap();
        assert!(close.right() <= minimize.left());
        assert!(minimize.right() <= back.left());
        assert!(maximize.left() > back.right());
        assert_eq!(header.size.height, px(size::header_height(false)));
        // Each does what it says.
        for (at, done) in [
            (minimize.center(), WindowAction::Minimize),
            (maximize.center(), WindowAction::ToggleMaximize),
        ] {
            record_actions_in(window);
            press(window, at, 1);
            release(window, at, 1);
            window.run_until_parked();
            assert_eq!(actions(window), [done]);
        }
    }

    #[skaera::test]
    fn screen_readers_hear_a_title_bar_whose_buttons_are_never_focused(cx: &mut TestAppContext) {
        use crate::a11y_tests::{all, find, focused};
        use skaera::Role;
        let window = open(cx, ":minimize,maximize,close");
        let nodes = window.a11y_tree();
        let bar = all(&nodes, Role::TitleBar);
        assert_eq!(bar.len(), 1);
        assert_eq!(bar[0].children().len(), 3, "the window buttons are in it");
        for name in ["Minimize", "Maximize", "Close"] {
            find(&nodes, Role::Button, name);
        }
        // The window buttons are for the pointer: Tab never lands on them,
        // so no focus ring is ever drawn round Close.
        window.update(|window, _| window.focus_next());
        assert_eq!(focused(window), None);
    }

    /// A header as an app's pages have them, each padded its own way: Back,
    /// a short title as plain text, and the window's buttons.
    struct Page {
        padding: f32,
    }

    impl Render for Page {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(
                HeaderBar::new("header")
                    .px(px(self.padding))
                    .gap(px(self.padding))
                    .back(
                        div()
                            .id("back")
                            .debug_selector(|| "back".into())
                            .size(px(36.)),
                    )
                    .title(crate::navigation::page_title(
                        "title",
                        "Library",
                        cx.global::<Style>(),
                    ))
                    .end(div().id("search").size(px(36.)))
                    .end(div().id("sort").size(px(36.)))
                    .end(div().id("add").size(px(36.))),
            )
        }
    }

    /// Back and the window's buttons sit where they do in every header,
    /// whatever its padding, and a short title leaves the buttons at the
    /// end.
    #[skaera::test]
    fn back_and_the_window_buttons_keep_to_the_bars_edges(cx: &mut TestAppContext) {
        let mut placed = Vec::new();
        for padding in [12., 28.] {
            let mut cx = cx.new_app();
            cx.update(|cx| {
                cx.set_global(Style::for_scheme(
                    "Inter".into(),
                    false,
                    crate::style::DEFAULT_ACCENT,
                ));
                cx.set_global(ButtonLayout::parse("appmenu:close"));
            });
            let (_, window) = cx.add_window_view(|_, _| Page { padding });
            window.run_until_parked();
            let bar = window.debug_bounds("header").unwrap();
            let back = window.debug_bounds("back").unwrap();
            let close = window.debug_bounds("close-window").unwrap();
            let edge = px(super::padding(false));
            assert_eq!(back.left() - bar.left(), edge, "{padding}");
            assert_eq!(bar.right() - close.right(), edge, "{padding}");
            // The title on the bar's middle, though more is at its end
            // than at its start.
            let title = window.debug_bounds("title").unwrap();
            assert!(
                (f32::from(title.center().x) - f32::from(bar.center().x)).abs() < 1.,
                "{title:?} in {bar:?}"
            );
            placed.push((back, close));
        }
        assert_eq!(placed[0], placed[1]);
    }
}
