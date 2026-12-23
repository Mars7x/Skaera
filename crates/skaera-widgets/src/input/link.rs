//! A link: words in the accent that open a web page (or any URI), underlined
//! under the pointer.
//!
//! It opens through the toolkit's [`App::open_url`], which hands the URI
//! to the desktop's OpenURI portal: inside Flatpak's sandbox there's no
//! browser to start ourselves.
//!
//! Screen readers hear a link named by its words, the URI as its value. It
//! is a Tab stop; Enter (and Space) open it.

use crate::focus::Ring;
use crate::icons::icon;
use crate::style::{Style, text};
use skaera::prelude::*;
use skaera::{App, ClickEvent, Div, FontWeight, SharedString, Stateful, Window, div, px};
use std::rc::Rc;

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// A link to `uri`, saying `label`.
#[derive(IntoElement)]
pub struct LinkButton {
    id: SharedString,
    uri: SharedString,
    label: SharedString,
    external: bool,
    disabled: bool,
    ring: Option<Ring>,
    on_click: Option<ClickHandler>,
}

impl LinkButton {
    /// The link called `id`, opening `uri`, saying `label`.
    pub fn new(
        id: impl Into<SharedString>,
        uri: impl Into<SharedString>,
        label: impl Into<SharedString>,
    ) -> Self {
        LinkButton {
            id: id.into(),
            uri: uri.into(),
            label: label.into(),
            external: true,
            disabled: false,
            ring: None,
            on_click: None,
        }
    }

    /// Whether a small arrow after the words says it leaves the app (on
    /// by default).
    pub fn external(mut self, external: bool) -> Self {
        self.external = external;
        self
    }

    /// Drawn muted, opening nothing and taking no focus.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The window's focus ring, round it while it has the keyboard.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// What a click does in place of opening the URI: for a link the app
    /// handles itself (an in-app store page).
    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// The link drawn in `style`.
    pub fn build(self, style: &Style, cx: &App) -> Stateful<Div> {
        let LinkButton {
            id,
            uri,
            label,
            external,
            disabled,
            ring,
            on_click,
        } = self;
        let selector = id.clone();
        let ink = if disabled {
            style.muted
        } else {
            accent_text(style)
        };
        let clear = skaera::transparent_black();
        let line = if disabled { clear } else { ink };
        let fill_id = format!("{id}-fill");
        let link = div()
            .id(id.clone())
            .debug_selector(move || selector.to_string())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .px(px(4.))
            .mx(px(-4.))
            .rounded(px(6.))
            .text_size(text::BODY.px())
            .line_height(text::BODY.line_px())
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(ink)
            // Under the pointer, a line comes in under it.
            .child(crate::press::hover_fill(fill_id.clone(), clear, 0.))
            .child(crate::press::ink(fill_id, clear, line, div().child(label.clone())).underline())
            .when(external, |link| {
                link.child(icon("external-link", 14.).text_color(ink))
            })
            .role(skaera::Role::Link)
            .aria_label(label)
            // An in-app link (`on_click`) may have no URI to read out.
            .when(!uri.is_empty(), |link| link.aria_value(uri.clone()));
        if disabled {
            return link.aria_disabled(true).opacity(0.7);
        }
        let link = link
            .tab_index(0)
            // Only links show the hand: every other control (buttons, rows,
            // switches, checks, sliders) keeps the arrow.
            .cursor_pointer()
            .on_click(move |event, window, cx| match &on_click {
                Some(handler) => handler(event, window, cx),
                None => cx.open_url(&uri),
            });
        match ring {
            Some(ring) => ring.control(link, id.into(), 6., cx),
            None => link,
        }
    }
}

impl RenderOnce for LinkButton {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style, cx)
    }
}

/// The accent as text: lighter on the dark palette, darker on the light,
/// so it reads on the page as a link should.
pub fn accent_text(style: &Style) -> skaera::Hsla {
    let mut ink = style.accent;
    ink.l = if style.light {
        (ink.l - 0.08).max(0.25)
    } else {
        (ink.l + 0.12).min(0.8)
    };
    ink
}
