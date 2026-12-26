//! A dialog of preference pages: their list down its side, the chosen page's
//! title and groups beside it. At phone width it's a sheet, its pages as tabs
//! along its foot.
//!
//! Screen readers hear a modal dialog called by its title, holding a tab
//! list (its pages, each saying whether it's shown and its place among
//! them) beside the shown page. Each page in the list is a Tab stop; Enter
//! and Space show it, and the arrow keys (up and down the side list, left
//! and right along the tabs), Home and End move to another and show it.
//! Escape closes the dialog.

use crate::navigation::view_switcher::{BAR_INSET, slid_colour};
use crate::dialog::{Dialog, SHEET_GAP};
use crate::focus::Ring;
use crate::icons::icon;
use crate::motion::Phase;
use crate::press::{Fill, press_fill};
use crate::slide::Slide;
use crate::style::{Style, radius, size, space, text};
use crate::window::{DIALOG_CLOSE_INSET, Look, close_button};
use skaera::prelude::*;
use skaera::{
    AnyElement, App, ClickEvent, Div, SharedString, Stateful, Window, div, px,
};
use std::rc::Rc;

/// How wide the dialog is, where the window has room.
pub const WIDTH: f32 = 720.;
/// The side list's width; narrow, it shows its pages' icons alone, this
/// wide.
pub const SIDE_WIDTH: f32 = 200.;
pub const SIDE_WIDTH_COMPACT: f32 = 56.;
/// A dialog narrower than this has the narrow side list.
pub const COMPACT_BELOW: f32 = 560.;
/// How far the dialog keeps from the window's sides.
const MARGIN: f32 = 12.;

/// How wide the dialog is in a window `width` wide.
pub fn width(window: f32) -> f32 {
    (window - 2. * MARGIN).min(WIDTH)
}

/// How wide a page's content is in a window `window` wide: the dialog's
/// width less its side list, or the whole window for a sheet. An app's
/// [`PreferencesPage`](super::PreferencesPage) inside it is given this.
pub fn content_width(window: f32, sheet: bool) -> f32 {
    if sheet {
        window
    } else if compact(window) {
        width(window) - SIDE_WIDTH_COMPACT
    } else {
        width(window) - SIDE_WIDTH
    }
}

/// Whether the dialog, in a window `width` wide, has the narrow side list.
pub fn compact(window: f32) -> bool {
    width(window) < COMPACT_BELOW
}

/// The header both the side list and the page start with: as tall as the
/// close button and its inset, so their titles sit level with it.
pub fn header_height(touch: bool) -> f32 {
    DIALOG_CLOSE_INSET * 2. + size::control_height(touch)
}

/// How tall a sheet is in a window `window` tall: three fifths of it, its
/// pages scrolling within, but never so short their rows don't show, nor
/// taller than leaves [`SHEET_GAP`] of the window above it.
pub fn sheet_height(window: f32) -> f32 {
    (window * 0.6).max(380.).min(window - SHEET_GAP)
}

/// How tall a page is under its header, in a window `window` tall: one
/// height for every page, so the dialog holds still as they change. A
/// sheet's page fills it, over the tabs along its foot.
pub fn page_height(window: f32, sheet: bool, touch: bool) -> f32 {
    if sheet {
        (sheet_height(window) - header_height(touch) - size::header_height(touch)).max(96.)
    } else {
        (window - 108.).clamp(96., 520.)
    }
}

/// The band along a dialog's head (as tall as [`header_height`]) that
/// moves the window, as a header bar does: under the dialog's content, so
/// what's in the head (titles, Back, the close button) keeps its presses.
/// Its debug selector is `id`.
pub fn header_drag_area(id: impl Into<SharedString>, touch: bool) -> Div {
    let id = id.into();
    let selector = id.clone();
    div()
        .debug_selector(move || selector.to_string())
        .absolute()
        .top_0()
        .left_0()
        .right_0()
        .h(px(header_height(touch)))
        .child(crate::window::drag_area(id))
}

/// One of the dialog's pages, as its list shows it: an id (its entry's
/// element id and debug selector), its title, and its icon.
#[derive(Clone, Debug)]
pub struct PageTab {
    pub id: SharedString,
    pub title: SharedString,
    pub icon: SharedString,
}

impl PageTab {
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        icon: impl Into<SharedString>,
    ) -> Self {
        PageTab {
            id: id.into(),
            title: title.into(),
            icon: icon.into(),
        }
    }
}

type PageHandler = Rc<dyn Fn(&usize, &mut Window, &mut App) + 'static>;
type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// A dialog of preference pages, [`WIDTH`] wide: the pages listed down its
/// side in [`Style::sidebar`], the shown one filled, and beside them its
/// title and content ([`PreferencesDialog::content`]: the app's groups, in
/// whatever scrolls them). At phone width ([`PreferencesDialog::sheet`]) a
/// sheet, its pages as tabs along its foot.
///
/// As an element it's a [`Dialog`] over the dimmed window, with a close
/// button in its corner. An app with a dialog of its own puts
/// [`PreferencesDialog::build_body`] in it instead.
///
/// Debug selectors, for an `id` of `settings`: `settings-side` (the side
/// list), `settings-nav` (the list of pages, or the tabs),
/// `settings-page-title`, and each page's own id.
#[derive(IntoElement)]
pub struct PreferencesDialog {
    id: SharedString,
    title: SharedString,
    pages: Vec<PageTab>,
    shown: usize,
    content: Option<AnyElement>,
    sheet: bool,
    compact: bool,
    touch: bool,
    keyboard: bool,
    height: Option<f32>,
    phase: Phase,
    on_page: Option<PageHandler>,
    on_close: Option<Handler>,
    ring: Option<Ring>,
    palette: Option<Style>,
    scroll: Option<skaera::ScrollHandle>,
}

impl PreferencesDialog {
    /// The dialog called `id`, titled `title` at the head of its side list.
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        PreferencesDialog {
            id: id.into(),
            title: title.into(),
            pages: Vec::new(),
            shown: 0,
            content: None,
            sheet: false,
            compact: false,
            touch: false,
            keyboard: true,
            height: None,
            phase: Phase::SHOWN,
            on_page: None,
            on_close: None,
            ring: None,
            palette: None,
            scroll: None,
        }
    }

    /// The window's focus ring, round its pages in the list and its close
    /// button while they have the keyboard focus. (An app putting
    /// [`PreferencesDialog::build_body_with`] in its own dialog rings them
    /// itself.)
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// One more page in the list.
    /// The shown page's scroll: its header casts the standard shadow once
    /// the page has scrolled under it, as every page's does.
    pub fn scroll(mut self, scroll: &skaera::ScrollHandle) -> Self {
        self.scroll = Some(scroll.clone());
        self
    }

    /// Draws it in `style` rather than the app's.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    pub fn page(mut self, page: PageTab) -> Self {
        self.pages.push(page);
        self
    }

    /// The pages in the list.
    pub fn pages(mut self, pages: impl IntoIterator<Item = PageTab>) -> Self {
        self.pages.extend(pages);
        self
    }

    /// Which page is shown, by its place in the list.
    pub fn shown(mut self, index: usize) -> Self {
        self.shown = index;
        self
    }

    /// The shown page's content, under its title: it fills the room there,
    /// and scrolls itself.
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_any_element());
        self
    }

    /// A sheet with tabs along its foot, at phone width.
    pub fn sheet(mut self, sheet: bool) -> Self {
        self.sheet = sheet;
        self
    }

    /// The narrow side list, icons alone ([`compact`]). An element works
    /// this out from the window itself.
    pub fn compact(mut self, compact: bool) -> Self {
        self.compact = compact;
        self
    }

    /// Sized for a touchscreen.
    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// Whether Enter and Space on a focused page in the list show it, as
    /// they do unless an app's own keys already handle its focused
    /// controls.
    pub fn keyboard(mut self, keyboard: bool) -> Self {
        self.keyboard = keyboard;
        self
    }

    /// How tall a page is under its header ([`page_height`]); an element
    /// works this out from the window itself.
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// How far through opening or closing it is ([`Dialog::phase`]).
    pub fn phase(mut self, phase: Phase) -> Self {
        self.phase = phase;
        self
    }

    /// What choosing a page does, given its place in the list.
    pub fn on_page(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_page = Some(Rc::new(handler));
        self
    }

    /// What the close button, Escape and a press on the scrim do.
    pub fn on_close(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }

    /// An entry for each page: in the side list, or (`tab`) along the
    /// sheet's foot. Each is passed through `wrap` (for an app's focus
    /// ring) with its place in the list.
    fn entries(
        &self,
        tab: bool,
        slide: &Slide,
        style: &Style,
        mut wrap: impl FnMut(usize, Stateful<Div>) -> Stateful<Div>,
    ) -> Vec<Stateful<Div>> {
        let (touch, compact, keyboard) = (self.touch, self.compact, self.keyboard);
        let count = self.pages.len();
        // The side list lies on the sidebar's shade.
        let style = &if tab { style.clone() } else { style.on(style.sidebar) };
        // In the side list, rows concentric with the dialog's corners, as a
        // sidebar's; along the foot, tabs, rounded as every tab.
        // As a view switcher bar's.
        let corners = if tab {
            radius::SURFACE - BAR_INSET
        } else {
            radius::ROW
        };
        self.pages
            .iter()
            .enumerate()
            .map(|(index, page)| {
                let chosen = index == self.shown;
                let selector = page.id.clone();
                // The shown page filled, fading as it's chosen; others lit
                // under the pointer. It fills where it is; only the tabs'
                // slides, as every tab's does.
                let fill = Fill {
                    rest: if chosen {
                        style.selected
                    } else {
                        style.selected.opacity(0.)
                    },
                    hover: if chosen { style.pressed } else { style.hover },
                    pressed: style.pressed,
                    radius: corners,
                    spring: false,
                };
                let fill_id = format!("{}-fill", page.id);
                let inked = |child: Div| {
                    if tab {
                        slide
                            .ink(index, fill_id.clone(), style.muted, style.text, child)
                            .into_any_element()
                    } else {
                        child.text_color(style.text).into_any_element()
                    }
                };
                let mut entry = div()
                    .id(page.id.clone())
                    .debug_selector(move || selector.to_string())
                    .role(skaera::Role::Tab)
                    .aria_label(page.title.clone())
                    .aria_selected(chosen)
                    .aria_position_in_set(index + 1)
                    .aria_size_of_set(count)
                    .relative()
                    .flex()
                    .items_center()
                    .rounded(px(corners))
                    .map(|entry| match tab {
                        true => entry.child(slide.place(index)).child(slide.item(
                            index,
                            fill_id.clone(),
                            style.hover,
                            style.pressed,
                            corners,
                        )),
                        false => entry.child(press_fill(fill_id.clone(), fill)),
                    })
                    .child({
                        let icon = icon(page.icon.clone(), if tab { 16. } else { 18. }).relative();
                        match tab {
                            true => {
                                let id = fill_id.clone();
                                slide
                                    .icon_ink(index, id, style.muted, style.text, icon)
                                    .into_any_element()
                            }
                            false => inked(icon),
                        }
                    });
                entry = if tab {
                    entry
                        .flex_1()
                        .min_w_0()
                        .h(px(size::header_height(touch) - 2. * BAR_INSET))
                        .flex_col()
                        .justify_center()
                        .gap(px(3.))
                        .text_size(text::CAPTION.px())
                        .line_height(text::CAPTION.line_px())
                        .child(inked(
                            div()
                                .relative()
                                .max_w_full()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(page.title.clone()),
                        ))
                } else {
                    entry
                        .h(px(size::control_height(touch)))
                        .gap(px(space::S))
                        .px(px(if compact { 11. } else { space::S }))
                        .when(!compact, |entry| {
                            entry.child(
                                div()
                                    .relative()
                                    .text_size(text::BODY.px())
                                    .child(page.title.clone()),
                            )
                        })
                };
                if let Some(on_page) = self.on_page.clone() {
                    let keys = on_page.clone();
                    let slide = slide.clone();
                    entry = entry.on_click(move |event: &ClickEvent, window, cx| {
                        cx.stop_propagation();
                        let clicked = !tab || slide.clicked(index, event);
                        if clicked && (keyboard || !event.is_keyboard()) {
                            on_page(&index, window, cx)
                        }
                    });
                    if keyboard {
                        entry = entry.tab_index(0).on_key_down(move |event, window, cx| {
                            if event.keystroke.modifiers.modified() {
                                return;
                            }
                            let last = count.saturating_sub(1);
                            // Down the side list, or along the tabs.
                            let (back, on) = if tab {
                                ("left", "right")
                            } else {
                                ("up", "down")
                            };
                            let key = event.keystroke.key.as_str();
                            let to = if key == back {
                                index.saturating_sub(1)
                            } else if key == on {
                                (index + 1).min(last)
                            } else if key == "home" {
                                0
                            } else if key == "end" {
                                last
                            } else {
                                return;
                            };
                            // At an end the arrow goes on, to what's beside
                            // the list (`Window::focus_toward`).
                            if to == index {
                                return;
                            }
                            cx.stop_propagation();
                            // The pages are Tab stops one after another.
                            if to > index {
                                (index..to).for_each(|_| window.focus_next());
                            } else {
                                (to..index).for_each(|_| window.focus_prev());
                            }
                            keys(&to, window, cx);
                        });
                    }
                }
                wrap(index, entry)
            })
            .collect()
    }

    /// What goes inside the dialog's card: the side list (or the tabs) and
    /// the shown page, its header room on the right kept for a close
    /// button. Each page's entry is passed through `wrap` (for an app's
    /// focus ring) with its place in the list.
    pub fn build_body_with(
        mut self,
        style: &Style,
        wrap: impl FnMut(usize, Stateful<Div>) -> Stateful<Div>,
    ) -> Div {
        let header = header_height(self.touch);
        let close = size::control_height(self.touch);
        let id = self.id.clone();
        let height = self.height;
        let page_title = self
            .pages
            .get(self.shown)
            .map(|page| page.title.clone())
            .unwrap_or_default();
        let slide = Slide::tabs(vec![true; self.pages.len()], self.shown);
        let mut entries = self.entries(self.sheet, &slide, style, wrap);
        // The page's header as every header: its title centred, the same
        // room each side (the close button's), and the standard shadow
        // over the page once it's scrolled under it (`ToolbarView`).
        let page_header = div()
            .flex_none()
            .h(px(header))
            .flex()
            .items_center()
            .justify_center()
            .px(px(close + DIALOG_CLOSE_INSET))
            .child(crate::navigation::page_title(
                format!("{id}-page-title"),
                page_title,
                style,
            ));
        let nav_selector = format!("{id}-nav");
        let mut toolbar = crate::navigation::ToolbarView::new(format!("{id}-page"))
            .palette(style)
            .top_bar(page_header);
        if let Some(scroll) = &self.scroll {
            toolbar = toolbar.scroll(scroll);
        }
        if let Some(content) = self.content.take() {
            toolbar = toolbar.content(content);
        }
        if self.sheet {
            // At phone width the tabs are the page's bottom bar: the page
            // casts the standard shadow over them while there's more beneath.
            let selector = nav_selector.clone();
            toolbar = toolbar.bottom_bar(
                div()
                    .id(SharedString::from(nav_selector.clone()))
                    .debug_selector(move || selector)
                    .role(skaera::Role::TabList)
                    .aria_label(self.title.clone())
                    .aria_orientation(skaera::Orientation::Horizontal)
                    .flex_none()
                    .h(px(size::header_height(self.touch)))
                    .px(px(BAR_INSET))
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .relative()
                    .child(
                        slide
                            .fill(
                                format!("{id}-slide"),
                                style.selected,
                                radius::SURFACE - BAR_INSET,
                                style.rim,
                            )
                            .on_slide(slid_colour(style), self.on_page.clone()),
                    )
                    .children(std::mem::take(&mut entries)),
            );
        }
        let page = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .when(!self.sheet, |page| page.h_full())
            .flex()
            .flex_col()
            .child(toolbar.build(style).flex_1().min_h_0());
        if self.sheet {
            return div()
                .relative()
                .flex()
                .flex_col()
                .min_h_0()
                .when_some(height, |body, height| {
                    body.h(px(height + header + size::header_height(self.touch)))
                })
                .child(page);
        }
        let list = div()
            .id(SharedString::from(nav_selector.clone()))
            .debug_selector(move || nav_selector)
            .role(skaera::Role::TabList)
            .aria_label(self.title.clone())
            .aria_orientation(skaera::Orientation::Vertical)
            .flex()
            .flex_col()
            .gap(px(2.))
            .children(entries);
        let side_selector = format!("{id}-side");
        let side = div()
            .debug_selector(move || side_selector)
            .flex_none()
            .w(px(if self.compact {
                SIDE_WIDTH_COMPACT
            } else {
                SIDE_WIDTH
            }))
            .h_full()
            .bg(style.sidebar)
            .rounded_l(px(radius::SURFACE))
            .px(px(space::S))
            .flex()
            .flex_col()
            .child(
                // The side list's header as every sidebar's: its title
                // centred, as the page's is.
                div()
                    .flex_none()
                    .h(px(header))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(!self.compact, |head| {
                        head.child(crate::navigation::page_title(
                            format!("{id}-title"),
                            self.title.clone(),
                            style,
                        ))
                    }),
            )
            .child(list);
        div()
            .relative()
            .flex()
            .min_h_0()
            .when_some(height, |body, height| body.h(px(height + header)))
            .child(side)
            .child(page)
    }

    /// [`PreferencesDialog::build_body_with`], its entries as they are.
    pub fn build_body(self, style: &Style) -> Div {
        self.build_body_with(style, |_, entry| entry)
    }
}

impl RenderOnce for PreferencesDialog {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = self
            .palette
            .take()
            .unwrap_or_else(|| cx.global::<Style>().clone());
        // Frosted over a view that blurs: its rows in the glass palette.
        let style = crate::dialog::content_palette(&palette);
        let viewport = window.viewport_size();
        let inset = window.client_inset().map_or(0., f32::from);
        let (across, tall) = (
            f32::from(viewport.width) - 2. * inset,
            f32::from(viewport.height) - 2. * inset,
        );
        self.compact = compact(across);
        if self.height.is_none() {
            self.height = Some(page_height(tall, self.sheet, self.touch));
        }
        let (id, sheet, phase, touch) = (self.id.clone(), self.sheet, self.phase, self.touch);
        let dialog_title = self.title.clone();
        let ring = self.ring.take();
        let on_close = self.on_close.clone();
        let close = on_close.clone();
        let close_id = SharedString::from(format!("{id}-close"));
        let close_button = close_button(
            SharedString::from(format!("{id}-close")),
            Look {
                touch,
                lit: true,
                still: false,
            },
            &style,
        )
        .on_click(move |_, window, cx| {
            if let Some(close) = &close {
                close(window, cx)
            }
        });
        // Never focused (`window::round_button`): no ring.
        let _ = close_id;
        let ids: Vec<SharedString> = self.pages.iter().map(|page| page.id.clone()).collect();
        let body = self
            .build_body_with(&style, |index, entry| match &ring {
                Some(ring) => ring.control(entry, ids[index].clone().into(), radius::ROW, cx),
                None => entry,
            })
            .child(
                div()
                    .absolute()
                    .top(px(DIALOG_CLOSE_INSET))
                    .right(px(DIALOG_CLOSE_INSET))
                    .child(close_button),
            );
        let drag = header_drag_area(format!("{id}-header-drag"), touch);
        let mut dialog = Dialog::new(id)
            .palette(&palette)
            .label(dialog_title)
            .sheet(sheet)
            .phase(phase)
            .p_0()
            .gap_0()
            .when(!sheet, |dialog| dialog.w(px(width(across))))
            .child(drag)
            .child(body);
        if let Some(close) = on_close {
            dialog = dialog.on_close(move |window, cx| close(window, cx));
        }
        dialog
    }
}
