//! A row that opens to show more rows under it, libadwaita's
//! `AdwExpanderRow`.
//!
//! Its header is a row of its own: an optional icon, its title and
//! subtitle, an optional switch (`switch`, libadwaita's
//! `show-enable-switch`), and a chevron. A press on the header (or Enter
//! or Space on it) opens or closes it. The rows under it slide open as
//! their height grows, on the pane colour a step below the card, and slide
//! closed; with animations off they come and go at once.
//!
//! With a switch, the rows under it take part only while it's on: turning
//! it off closes the row, and it doesn't open while off.
//!
//! Screen readers hear the header as a button named by its title, its
//! subtitle as its description, saying whether it's expanded; the switch
//! as a switch named by the title too.

use crate::focus::Ring;
use crate::icons::icon;
use crate::motion::{self, Track};
use crate::preferences::CARD_PADDING;
use crate::preferences::rows::{end, frame, title_block};
use crate::press::hover_fill;
use crate::style::Style;
use crate::switch::Switch;
use skaera::prelude::*;
use skaera::{AnyElement, App, Div, SharedString, Stateful, Window, canvas, div, px};
use std::cell::Cell;
use std::rc::Rc;

type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App) + 'static>;

/// An expander row's slide and its rows' height between frames.
struct ExpanderState {
    track: Track,
    expanded: bool,
    height: Rc<Cell<Option<f32>>>,
}

/// A row opening to more rows.
#[derive(IntoElement)]
pub struct ExpanderRow {
    palette: Option<Style>,
    id: SharedString,
    title: SharedString,
    subtitle: Option<SharedString>,
    icon: Option<SharedString>,
    expanded: bool,
    switch: Option<(bool, ToggleHandler)>,
    rows: Vec<AnyElement>,
    ring: Option<Ring>,
    on_expand: Option<ToggleHandler>,
}

impl ExpanderRow {
    /// Drawn in `style` rather than the window's [`Style`], where it's
    /// used as an element.
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// The row called `id` (its debug selector too; the header's is
    /// `{id}-header`), titled `title`, open or closed.
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        expanded: bool,
    ) -> Self {
        ExpanderRow {
            palette: None,
            id: id.into(),
            title: title.into(),
            subtitle: None,
            icon: None,
            expanded,
            switch: None,
            rows: Vec::new(),
            ring: None,
            on_expand: None,
        }
    }

    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// An icon before the title, muted.
    pub fn icon(mut self, name: impl Into<SharedString>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// A switch in the header, on or off, and what turning it over does:
    /// the rows under it take part only while it's on.
    pub fn switch(
        mut self,
        on: bool,
        handler: impl Fn(&bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.switch = Some((on, Rc::new(handler)));
        self
    }

    /// One more row under it.
    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_any_element());
        self
    }

    /// More rows under it.
    pub fn rows(mut self, rows: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.rows
            .extend(rows.into_iter().map(IntoElement::into_any_element));
        self
    }

    /// The window's focus ring, round the header (and the switch) while
    /// they have the keyboard.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// What opening or closing it does: called with whether it's now open.
    pub fn on_expand(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_expand = Some(Rc::new(handler));
        self
    }

    /// The row drawn in `style`.
    pub fn build(self, style: &Style, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let ExpanderRow {
            id,
            title,
            subtitle,
            icon: symbol,
            expanded,
            switch,
            rows,
            ring,
            on_expand,
            ..
        } = self;
        let enabled = switch.as_ref().is_none_or(|(on, _)| *on);
        let open = expanded && enabled;
        let animate = motion::animate(cx);
        let state =
            window.use_keyed_state(SharedString::from(format!("{id}-expander")), cx, |_, _| {
                ExpanderState {
                    // Open from the start, it's open at once.
                    track: Track::new(motion::MOVE, motion::MOVE, if open { 1. } else { 0. }),
                    expanded: open,
                    height: Rc::default(),
                }
            });
        state.update(cx, |state, _| {
            if state.expanded != open {
                state.expanded = open;
                state.track.set(open, animate);
            }
        });
        let (t, moving) = state.read(cx).track.sample();
        if moving {
            motion::next_frame(window);
        }
        let measured = state.read(cx).height.clone();
        let header_id = SharedString::from(format!("{id}-header"));
        let header_selector = header_id.clone();
        let description = subtitle.clone().filter(|subtitle| !subtitle.is_empty());
        let switch = switch.map(|(on, toggle)| {
            let switch_id = SharedString::from(format!("{id}-switch"));
            let selector = switch_id.clone();
            let built = Switch::new(switch_id.clone(), on)
                .label(title.clone())
                .on_toggle(move |on, window, cx| toggle(on, window, cx))
                .build(style)
                .debug_selector(move || selector.to_string());
            match &ring {
                Some(ring) => ring.control(built, switch_id.into(), 999., cx),
                None => built,
            }
        });
        let lit = div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(px(-CARD_PADDING))
            .right(px(-CARD_PADDING))
            .child(hover_fill(format!("{header_id}-hover"), style.fill, 0.));
        let chevron = icon(if open { "pan-up" } else { "pan-down" }, 16.).text_color(style.muted);
        let mut header = frame()
            .id(header_id.clone())
            .debug_selector(move || header_selector.to_string())
            .relative()
            .when(enabled, |header| header.child(lit))
            .children(symbol.map(|name| icon(name, 16.).relative().text_color(style.muted)))
            .child(title_block(title.clone(), subtitle, style.muted).relative())
            .child(end().relative().children(switch).child(chevron))
            .role(skaera::Role::Button)
            .aria_label(title)
            .aria_expanded(open)
            .when_some(description, |header, description| {
                header.aria_description(description)
            });
        if enabled {
            header = header.tab_index(0).cursor_pointer();
            if let Some(expand) = on_expand {
                header = header.on_click(move |_, window, cx| expand(&!expanded, window, cx));
            }
        } else {
            header = header.aria_disabled(true);
        }
        let header = match &ring {
            Some(ring) if enabled => ring.control(header, header_id.into(), 0., cx),
            _ => header,
        };
        let selector = id.clone();
        let mut row = div()
            .id(id.clone())
            .debug_selector(move || selector.to_string())
            .w_full()
            .flex()
            .flex_col()
            .child(header);
        if t > 0. || open {
            let noted = measured.clone();
            let body = div()
                .flex_none()
                .mx(px(-CARD_PADDING))
                .px(px(CARD_PADDING))
                .bg(style.pane)
                .flex()
                .flex_col()
                .children(
                    rows.into_iter()
                        .map(|row| div().border_t_1().border_color(style.rule).child(row)),
                )
                .child(
                    canvas(
                        move |bounds, _, _| noted.set(Some(f32::from(bounds.size.height))),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .relative();
            let eased = motion::ease_out(t);
            row = if t < 1. {
                // Its rows take a growing share of their height, clipped.
                let full = measured.get().unwrap_or(0.);
                row.child(
                    div()
                        .id(SharedString::from(format!("{id}-rows")))
                        .h(px(full * eased))
                        .overflow_hidden()
                        .opacity(eased)
                        .aria_hidden(!open)
                        .child(body),
                )
            } else {
                row.child(body)
            };
        }
        row
    }
}

impl RenderOnce for ExpanderRow {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = self
            .palette
            .take()
            .unwrap_or_else(|| cx.global::<Style>().clone());
        self.build(&style, window, cx)
    }
}
