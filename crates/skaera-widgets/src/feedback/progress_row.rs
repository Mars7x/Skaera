//! Work under way, as a row in a boxed list: a download, a copy, a game
//! starting. [`ProgressRow`] holds a title, a detail (how much of how
//! much, how fast, how long left), a thin bar under the words, and what
//! the app puts at its end (Pause, Resume, Cancel, Play).
//!
//! Its states ([`ProgressState`]): running (the bar in the accent),
//! paused (the bar greys), indeterminate (a sliver sweeps the track, still
//! with animations off), failed (the bar and detail in red, saying why),
//! done (no bar; the detail ticked, in green) and waiting (queued: no bar
//! yet).
//!
//! At a phone's width ([`ProgressRow::narrow`]) its detail goes under its
//! title, wrapping, rather than beside it.
//!
//! Screen readers hear a list item named by its title, its detail as its
//! description, holding a progress indicator named by the title too: how
//! far it's got (0 to 100), "Paused" or "Failed" as its description, busy
//! while indeterminate. Its buttons are the app's, or icon buttons
//! ([`ProgressRow::icon_action`]) named by their label, with a tooltip
//! saying it. With [`ProgressRow::on_activate`] the row is a button, a Tab
//! stop that Enter and Space press.

use crate::button::{Button, ButtonSize};
use crate::focus::Ring;
use crate::icons::icon;
use crate::motion;
use crate::preferences::{INSET_ROW_PADDING, INSET_ROW_RADIUS};
use crate::press::{Fill, press_fill};
use crate::progress::ProgressBar;
use crate::style::{Style, text};
use skaera::prelude::*;
use skaera::{
    AnimationExt, AnyElement, App, ClickEvent, Div, FontWeight, Hsla, SharedString, Stateful,
    Window, div, px, relative,
};
use std::rc::Rc;
use std::time::Duration;

type Handler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// How high the bar is.
pub const BAR: f32 = 4.;
/// How much of the track an indeterminate bar's sliver covers.
const SLIVER: f32 = 0.28;
/// How long the sliver takes to sweep the track.
const SWEEP: f32 = 1.4;

/// How the work stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProgressState {
    /// Under way, this far (0 to 1).
    Running(f32),
    /// Stopped for now, this far.
    Paused(f32),
    /// Under way, how far not known.
    Indeterminate,
    /// Stopped by a failure, this far; the detail says why.
    Failed(f32),
    /// Finished: no bar.
    Done,
    /// Not begun: queued behind other work. No bar yet.
    Waiting,
}

impl ProgressState {
    /// How far it's got, where that's known.
    pub fn fraction(self) -> Option<f32> {
        match self {
            ProgressState::Running(at) | ProgressState::Paused(at) | ProgressState::Failed(at) => {
                Some(at.clamp(0., 1.))
            }
            ProgressState::Indeterminate | ProgressState::Waiting => None,
            ProgressState::Done => Some(1.),
        }
    }

    /// What screen readers are told of it beside how far: "Paused".
    fn words(self) -> Option<&'static str> {
        match self {
            ProgressState::Paused(_) => Some("Paused"),
            ProgressState::Failed(_) => Some("Failed"),
            _ => None,
        }
    }
}

/// A row of work under way:
/// `ProgressRow::new("download-starfall", "Starfall Drift")
/// .detail("4.2 GB of 11.8 GB, 28 MB/s, about 5 minutes left")
/// .state(ProgressState::Running(0.36))
/// .icon_action("pause", "media-playback-pause", "Pause", ..)`.
///
/// Put rows in a `PreferencesGroup` for the boxed list. Its element id
/// and debug selector are `id`; an icon action's are its own id.
#[derive(IntoElement)]
pub struct ProgressRow {
    id: SharedString,
    title: SharedString,
    detail: Option<SharedString>,
    state: ProgressState,
    prefix: Option<AnyElement>,
    suffixes: Vec<AnyElement>,
    icon_actions: Vec<(SharedString, SharedString, SharedString, Handler)>,
    narrow: bool,
    on_activate: Option<Handler>,
    ring: Option<Ring>,
}

impl ProgressRow {
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Self {
        ProgressRow {
            id: id.into(),
            title: title.into(),
            detail: None,
            state: ProgressState::Indeterminate,
            prefix: None,
            suffixes: Vec::new(),
            icon_actions: Vec::new(),
            narrow: false,
            on_activate: None,
            ring: None,
        }
    }

    /// The line beside the title (under it, narrow): how much of how much,
    /// how fast, how long left; why it failed; how big it is, done.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        let detail = detail.into();
        self.detail = (!detail.is_empty()).then_some(detail);
        self
    }

    pub fn state(mut self, state: ProgressState) -> Self {
        self.state = state;
        self
    }

    /// Something at its start: a game's art, a file's icon.
    pub fn prefix(mut self, prefix: impl IntoElement) -> Self {
        self.prefix = Some(prefix.into_any_element());
        self
    }

    /// Something of the app's at its end, after any before: a button.
    pub fn suffix(mut self, suffix: impl IntoElement) -> Self {
        self.suffixes.push(suffix.into_any_element());
        self
    }

    /// A round icon button at its end, after any suffixes: `icon` alone,
    /// named `label` for screen readers and in its tooltip.
    pub fn icon_action(
        mut self,
        id: impl Into<SharedString>,
        icon: impl Into<SharedString>,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.icon_actions
            .push((id.into(), icon.into(), label.into(), Rc::new(handler)));
        self
    }

    /// At a phone's width: the detail under the title.
    pub fn narrow(mut self, narrow: bool) -> Self {
        self.narrow = narrow;
        self
    }

    /// The row is a button: a press anywhere on it (but its buttons) does
    /// this.
    pub fn on_activate(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_activate = Some(Rc::new(handler));
        self
    }

    /// The window's focus ring, round its icon actions while they have the
    /// keyboard focus.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// The row drawn in `style`.
    pub fn build(self, style: &Style, cx: &App) -> Stateful<Div> {
        let ProgressRow {
            id,
            title,
            detail,
            state,
            prefix,
            suffixes,
            icon_actions,
            narrow,
            on_activate,
            ring,
        } = self;
        let selector = id.clone();
        let done = state == ProgressState::Done;
        // The detail beside the title while the bar runs; under it narrow,
        // done, waiting, or saying why it failed (which may be long).
        let stacked = narrow
            || matches!(
                state,
                ProgressState::Done | ProgressState::Waiting | ProgressState::Failed(_)
            );
        let detail_colour = match state {
            ProgressState::Failed(_) => style.error,
            ProgressState::Done => super::success_text(style),
            _ => style.muted,
        };
        let detail_line = detail.clone().map(|detail| {
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .min_w_0()
                .text_size(text::CAPTION.px())
                .line_height(text::CAPTION.line_px())
                .font_weight(FontWeight::NORMAL)
                .text_color(detail_colour)
                .when(!stacked, |line| line.flex_none())
                .when(done, |line| line.child(icon("object-select", 13.)))
                .child(
                    div()
                        .min_w_0()
                        // One line while it runs, whatever it says: the row
                        // keeps its height as the numbers change.
                        .when(!matches!(state, ProgressState::Failed(_)), |line| line.truncate())
                        .child(detail),
                )
        });
        let title_line = div()
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .child(title.clone());
        let words = if stacked {
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(title_line)
                .children(detail_line)
        } else {
            div()
                .flex()
                .items_baseline()
                .justify_between()
                .gap(px(12.))
                .child(title_line.flex_1())
                .children(detail_line)
        };
        let on_card = style.on(style.sidebar);
        let animate = motion::animate(cx);
        let bar = (!done && state != ProgressState::Waiting)
            .then(|| bar(&id, &title, state, animate, style));
        let actions = icon_actions
            .into_iter()
            .map(|(action, symbol, label, handler)| {
                let selector = action.clone();
                let button = Button::new(action.clone())
                    .flat()
                    .size(ButtonSize::Icon)
                    .icon(symbol)
                    .label(label)
                    .on_click(move |event, window, cx| handler(event, window, cx))
                    .build(&on_card)
                    .debug_selector(move || selector.to_string());
                match &ring {
                    Some(ring) => ring.control(button, action.into(), crate::style::radius::HIGHLIGHT, cx),
                    None => button,
                }
            });
        let fill_id = format!("{id}-row-fill");
        let ring_id = id.clone();
        let row = div()
            .id(id)
            .debug_selector(move || selector.to_string())
            .aria_label(title)
            .when_some(detail, |row, detail| row.aria_description(detail))
            .relative()
            .children(on_activate.is_some().then(|| {
                press_fill(
                    fill_id,
                    Fill {
                        rest: on_card.hover.opacity(0.),
                        hover: on_card.hover,
                        pressed: on_card.pressed,
                        radius: INSET_ROW_RADIUS,
                        spring: false,
                    },
                )
            }))
            .w_full()
            .rounded(px(INSET_ROW_RADIUS))
            .py(px(12.))
            // One that opens something lights to its edges, in an inset group. Another
            // lines up with the rows round it.
            .when(on_activate.is_some(), |row| row.px(px(INSET_ROW_PADDING)))
            .flex()
            .items_center()
            .gap(px(14.))
            .text_color(style.text)
            .text_size(text::BODY.px())
            .line_height(text::BODY.line_px())
            .children(prefix.map(|prefix| div().relative().flex_none().child(prefix)))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(words)
                    .children(bar),
            )
            .children(
                suffixes
                    .into_iter()
                    .map(|suffix| div().relative().flex_none().child(suffix)),
            )
            .children(actions);
        match on_activate {
            None => row.role(skaera::Role::ListItem),
            Some(activate) => {
                let row = row
                    .role(skaera::Role::Button)
                    .tab_index(0)
                    .on_click(move |event, window, cx| activate(event, window, cx));
                match &ring {
                    Some(ring) => ring.control(row, ring_id.into(), INSET_ROW_RADIUS, cx),
                    None => row,
                }
            }
        }
    }
}

impl RenderOnce for ProgressRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style, cx)
    }
}

/// The bar under the words, a node of its own for screen readers.
fn bar(
    id: &SharedString,
    title: &SharedString,
    state: ProgressState,
    animate: bool,
    style: &Style,
) -> AnyElement {
    let fill: Hsla = match state {
        ProgressState::Paused(_) => style.muted,
        ProgressState::Failed(_) => style.error,
        _ => style.accent,
    };
    match state.fraction() {
        // The bar is its own node for screen readers, gliding under its id.
        Some(fraction) => {
            let bar = ProgressBar::new(fraction)
                .height(BAR)
                .track(style.fill)
                .fill(fill)
                .glide(SharedString::from(format!("{id}-progress")))
                .label(title.clone());
            match state.words() {
                Some(words) => bar.description(words),
                None => bar,
            }
            .build(style)
            .into_any_element()
        }
        None => div()
            .id(SharedString::from(format!("{id}-progress")))
            .role(skaera::Role::ProgressIndicator)
            .aria_label(title.clone())
            .aria_busy(true)
            .relative()
            .w_full()
            .h(px(BAR))
            .rounded_full()
            .overflow_hidden()
            .bg(style.fill)
            .child(sliver(id, fill, animate))
            .into_any_element(),
    }
}

/// An indeterminate bar's sliver, sweeping the track; still, a third of
/// the way in, with animations off.
fn sliver(id: &SharedString, fill: Hsla, animate: bool) -> AnyElement {
    let sliver = div()
        .absolute()
        .top_0()
        .bottom_0()
        .w(relative(SLIVER))
        .left(relative(0.34))
        .rounded_full()
        .bg(fill);
    if !animate {
        return sliver.into_any_element();
    }
    sliver
        .with_animation(
            SharedString::from(format!("{id}-sweep")),
            skaera::Animation::new(Duration::from_secs_f32(SWEEP))
                .repeat()
                .with_easing(motion::ease_in_out),
            |sliver, t| sliver.left(relative(-SLIVER + t * (1. + SLIVER))),
        )
        .into_any_element()
}
