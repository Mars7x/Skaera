//! Preferences pages with centred title bar tabs on desktop and floating
//! tabs at the foot of a phone sheet. Left and Right, Home and End move
//! focus along the tabs. Enter or Space selects one. Escape closes the dialog.

use crate::navigation::{ViewSwitcher, ViewSwitcherBar, ViewSwitcherItem};
use crate::dialog::{Dialog, SHEET_GAP};
use crate::focus::Ring;
use crate::motion::{self, Phase};
use crate::style::{Style, radius, size, text};
use crate::window::{DIALOG_CLOSE_INSET, Look, close_button};
use skaera::prelude::*;
use skaera::{
    AnyElement, App, Div, FontWeight, SharedString, Stateful, Window, div, px,
};
use std::rc::Rc;

/// How wide the dialog is, where the window has room.
pub const WIDTH: f32 = 720.;
// Still available to callers that also support older versions of the dialog.
pub const SIDE_WIDTH: f32 = 0.;
pub const SIDE_WIDTH_COMPACT: f32 = 0.;
pub const COMPACT_BELOW: f32 = 560.;
const TAB_PAD: f32 = 9.;
const END_ROOM: f32 = 92.;
/// How far the dialog keeps from the window's sides.
const MARGIN: f32 = 12.;

/// How wide the dialog is in a window `width` wide.
pub fn width(window: f32) -> f32 {
    (window - 2. * MARGIN).min(WIDTH)
}

/// The page spans the whole dialog or sheet.
pub fn content_width(window: f32, sheet: bool) -> f32 {
    if sheet { window } else { width(window) }
}

/// A hint for custom dialog bodies. The standard dialog measures its labels.
pub fn compact(window: f32) -> bool {
    width(window) < COMPACT_BELOW
}

/// Height of the title bar including the close button and its insets.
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
/// sheet's page fills it, its tabs floating over its foot.
pub fn page_height(window: f32, sheet: bool, touch: bool) -> f32 {
    if sheet {
        (sheet_height(window) - header_height(touch)).max(96.)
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

/// Settings tabs above the page, or over its foot on a phone sheet.
/// The application provides the scrolling page and keeps its controls.
/// Selectors include the dialog id followed by `-nav`, `-title` (desktop)
/// or `-page-title` (sheet), and each tab's own id.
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
    /// The dialog called `id`, titled `title` in its title bar.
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

    /// Show just the tab icons ([`compact`]). An element works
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

    /// The pages as a sheet's tabs, in a pill that floats over its foot as every page's do.
    fn tabs(
        &mut self,
        style: &Style,
        mut wrap: impl FnMut(usize, Stateful<Div>) -> Stateful<Div>,
    ) -> Stateful<Div> {
        let ids: Vec<_> = self.pages.iter().map(|page| page.id.clone()).collect();
        let bar = ViewSwitcherBar::new(format!("{}-nav", self.id))
            .label(self.title.clone())
            .touch(self.touch)
            .active(self.shown);
        let bar = self.pages.iter().fold(bar, |bar, page| {
            bar.item(ViewSwitcherItem::new(page.id.clone(), page.title.clone()).icon(page.icon.clone()))
        });
        let bar = match self.on_page.clone() {
            Some(on_page) => bar.on_activate(move |index, window, cx| on_page(index, window, cx)),
            None => bar,
        };
        bar.build_with(style, |index, tab| {
            let selector = ids[index].clone();
            wrap(index, tab.debug_selector(move || selector.to_string()))
        })
    }

    /// Desktop uses the same focus, drag and sliding highlight as window tabs.
    fn title_bar(
        &self,
        style: &Style,
        mut wrap: impl FnMut(usize, Stateful<Div>) -> Stateful<Div>,
    ) -> Div {
        let bar = ViewSwitcher::new(format!("{}-nav", self.id))
            .label(self.title.clone())
            .active(self.shown)
            .touch(self.touch)
            .in_dialog(self.compact, self.keyboard);
        let mut bar = self.pages.iter().fold(bar, |bar, page| {
            bar.item(ViewSwitcherItem::new(page.id.clone(), page.title.clone()).icon(page.icon.clone()))
        });
        if let Some(on_page) = self.on_page.clone() {
            bar = bar.on_activate(move |at, window, cx| on_page(at, window, cx));
        }
        let tabs = bar.build_with(style, |at, tab| {
            let selector = self.pages[at].id.clone();
            let tab = tab.debug_selector(move || selector.to_string())
                .text_size(text::SECONDARY.px()).px(px(TAB_PAD));
            let tab = if self.compact {
                crate::feedback::Tooltip::new(self.pages[at].title.clone()).attach(tab.w(px(44.)))
            } else { tab };
            wrap(at, tab)
        });
        let title = crate::navigation::page_title(format!("{}-title", self.id), self.title.clone(), style);
        div().flex_none().flex().items_center().h(px(header_height(self.touch)))
            .px(px(16.))
            .child(div().flex_1().min_w_0().flex().child(title))
            .child(tabs.flex_none())
            .child(div().flex_1())
    }

    /// Wrap each tab for the application's focus ring. The close button
    /// is supplied separately by the dialog.
    pub fn build_body_with(
        mut self,
        style: &Style,
        wrap: impl FnMut(usize, Stateful<Div>) -> Stateful<Div>,
    ) -> Div {
        let header = header_height(self.touch);
        let id = self.id.clone();
        let height = self.height;
        let shown = self.shown;
        let axis = skaera::Axis::Horizontal;
        let (page_header, bottom) = if self.sheet {
            let name = self.pages.get(shown).map(|page| page.title.clone()).unwrap_or_default();
            let title = div().size_full().flex().items_center().justify_center().child(
                crate::navigation::page_title(format!("{id}-page-title"), name, style),
            );
            let title = motion::crossfade(format!("{id}-title-comes"), shown, style.main, title)
                .along(shown, axis).title();
            let head = div().flex_none().h(px(header))
                .px(px(size::control_height(self.touch) + DIALOG_CLOSE_INSET)).child(title);
            (head, Some(self.tabs(style, wrap)))
        } else {
            (self.title_bar(style, wrap), None)
        };
        let mut toolbar = crate::navigation::ToolbarView::new(format!("{id}-page"))
            .palette(style)
            .top_bar(page_header);
        if let Some(scroll) = &self.scroll {
            toolbar = toolbar.scroll(scroll);
        }
        if let Some(content) = self.content.take() {
            let content = motion::crossfade(format!("{id}-page-comes"), shown, style.main, content)
                .along(shown, axis);
            toolbar = toolbar.content(content);
        }
        if let Some(bottom) = bottom {
            toolbar = toolbar.floating_bar(bottom);
        }
        div().relative().flex().flex_col().min_h_0()
            .when_some(height, |body, height| body.h(px(height + header)))
            .child(toolbar.build(style).flex_1().min_h_0())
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
        if !self.sheet {
            // Reserve matching ends to keep the tabs centred even when
            // Settings is wider than Close. Leave room for pixel rounding.
            let measure = |label: &str, size| crate::menu::popover_menu::measure(
                label, size, FontWeight::SEMIBOLD, &style, window,
            ).ceil();
            let ends = END_ROOM.max(24. + measure(&self.title, text::BODY.px()));
            let tabs: f32 = self.pages.iter().map(|page| {
                measure(&page.title, text::SECONDARY.px()) + 24. + 2. * TAB_PAD + 4.
            }).sum();
            self.compact |= width(across) < tabs + 2. * ends;
        }
        if self.height.is_none() {
            self.height = Some(page_height(tall, self.sheet, self.touch));
        }
        let (id, sheet, phase, touch) = (self.id.clone(), self.sheet, self.phase, self.touch);
        let dialog_title = self.title.clone();
        let ring = self.ring.take();
        let on_close = self.on_close.clone();
        let close = on_close.clone();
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
        let ids: Vec<SharedString> = self.pages.iter().map(|page| page.id.clone()).collect();
        let corners = if sheet { radius::PILL } else { radius::control_highlight(touch) };
        let body = self
            .build_body_with(&style, |index, entry| match &ring {
                Some(ring) => ring.control(entry, ids[index].clone().into(), corners, cx),
                None => entry,
            })
            // A sheet is swiped down instead. Never focused (`window::round_button`): no ring.
            .children((!sheet).then(|| {
                div()
                    .absolute()
                    .top(px(DIALOG_CLOSE_INSET))
                    .right(px(DIALOG_CLOSE_INSET))
                    .child(close_button)
            }));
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
