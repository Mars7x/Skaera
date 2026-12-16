//! Search, GTK's `GtkSearchEntry` and `GtkSearchBar`.
//!
//! - [`SearchEntry`]: the app's [`TextInput`] in a filled pill with a
//!   search icon, a Clear button while it holds text, and an optional
//!   status at its end ("2 games", "No games" in red).
//! - [`SearchBar`]: a bar under a header that slides down open, holding
//!   the entry and whatever goes beside it (a filters button), and slides
//!   up closed. With animations off it opens and closes at once.
//!
//! As in GNOME's apps, search opens three ways, which the app wires up
//! from these helpers:
//!
//! - **Ctrl+F** opens the bar and puts the caret in its field; pressed
//!   again from inside the field (and only there: [`find_closes`]) it
//!   closes it.
//! - **Typing** over the view starts a search with what's typed
//!   ([`typed`], GTK's key capture): a plain printable key, with the focus
//!   anywhere in the view but a text field.
//! - The header's search button, lit while the bar is open.
//!
//! **Escape** empties the field, and closes the bar once it's empty
//! ([`escape`]).
//!
//! **Searching as it's typed** waits for a pause, as GTK's `search-changed`
//! does ([`SearchDelay`], 150 ms unless said): a fast typist's every letter
//! doesn't each run a search. Emptied, it's reported at once.
//!
//! Screen readers hear a search field named by its placeholder (or
//! label), its status as its description, and a "Clear search" button.

use super::entry::Field;
use crate::button::{Button, ButtonSize};
use crate::focus::Ring;
use crate::icons::icon;
use crate::motion;
use crate::style::{Style, text};
use crate::text_input::{TEXT_INPUT_CONTEXT, TextInput};
use skaera::prelude::*;
use skaera::{
    AnyElement, App, Context, Div, Entity, Focusable, KeyDownEvent, SharedString, Stateful, Task,
    Window, div, px,
};
use std::time::Duration;

/// The bar's height: the field and the room round it.
pub const BAR_HEIGHT: f32 = 56.;

/// How long a search waits after the last change before it runs, as
/// GTK's `search-delay`.
pub const SEARCH_DELAY: Duration = Duration::from_millis(150);

/// Waits for a pause in typing before a search runs, as GTK's search entry
/// reports `search-changed`: kept by the view, told of each change to the
/// field ([`SearchDelay::changed`]). A change while one waits starts the
/// wait again; emptying the field reports at once. Timed by the app's
/// executor, so a test moves it on with the executor's clock.
pub struct SearchDelay {
    delay: Duration,
    waiting: Option<Task<()>>,
}

impl Default for SearchDelay {
    fn default() -> Self {
        SearchDelay::new(SEARCH_DELAY)
    }
}

impl SearchDelay {
    /// Waits `delay` after the last change ([`SEARCH_DELAY`] by default).
    pub fn new(delay: Duration) -> Self {
        SearchDelay {
            delay,
            waiting: None,
        }
    }

    /// The field `field` changed: `search` runs on the view once typing
    /// pauses, or at once (on the next turn of the executor) when the
    /// field is empty. Call it from the view's subscription to the field's
    /// [`crate::TextInputEvent::Changed`].
    pub fn changed<V: 'static>(
        &mut self,
        field: &Entity<TextInput>,
        cx: &mut Context<V>,
        search: impl FnOnce(&mut V, &mut Context<V>) + 'static,
    ) {
        let wait = if field.read(cx).text().is_empty() {
            Duration::ZERO
        } else {
            self.delay
        };
        self.waiting = Some(cx.spawn(async move |view, cx| {
            if !wait.is_zero() {
                cx.background_executor().timer(wait).await;
            }
            view.update(cx, search).ok();
        }));
    }

    /// Drops a search waiting to run: the search closing, say.
    pub fn cancel(&mut self) {
        self.waiting = None;
    }
}

/// The text a key press starts a search with, if it's one that should:
/// a plain printable key (no Ctrl, Alt or Super; Shift is fine), while the
/// keyboard isn't in a text field. Call it from the view's own key handler
/// (`on_key_down` on its root, GTK's key capture widget) for keys nothing
/// else took, then open the bar with the text ([`TextInput::set_text`]).
pub fn typed(event: &KeyDownEvent, window: &Window) -> Option<SharedString> {
    let keys = &event.keystroke;
    let modifiers = keys.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform || modifiers.function {
        return None;
    }
    let text = keys
        .key_char
        .as_deref()
        .filter(|text| text.chars().all(|c| !c.is_control()) && !text.trim().is_empty())?;
    // Typing in a field is the field's. Every field's key context is on
    // the stack while it has the keyboard.
    let in_field = window
        .context_stack()
        .iter()
        .any(|context| context.contains(TEXT_INPUT_CONTEXT));
    (!in_field).then(|| SharedString::from(text.to_owned()))
}

/// Whether Ctrl+F closes the search: only from inside its field. Anywhere
/// else it opens it, or brings the caret back to it.
pub fn find_closes(field: &Entity<TextInput>, window: &Window, cx: &App) -> bool {
    field.read(cx).focus_handle(cx).is_focused(window)
}

/// What Escape in a search field does: empties it, or, empty already,
/// says the search should close (`true`). Call it on the field's
/// [`crate::TextInputEvent::Cancelled`].
pub fn escape(field: &Entity<TextInput>, cx: &mut App) -> bool {
    if field.read(cx).text().is_empty() {
        true
    } else {
        field.update(cx, |field, cx| field.clear(cx));
        false
    }
}

/// A search entry: the app's [`TextInput`] in a filled pill, a search icon
/// before it and a Clear button after it while it holds text.
#[derive(IntoElement)]
pub struct SearchEntry {
    id: SharedString,
    input: Entity<TextInput>,
    status: Option<(SharedString, bool)>,
    passive: bool,
    touch: bool,
    ring: Option<Ring>,
}

impl SearchEntry {
    /// The entry called `id`, showing `input` (its placeholder names it:
    /// "Search library").
    pub fn new(id: impl Into<SharedString>, input: Entity<TextInput>) -> Self {
        SearchEntry {
            id: id.into(),
            input,
            status: None,
            passive: false,
            touch: false,
            ring: None,
        }
    }

    /// A word on how the search went, at the entry's end: how many it
    /// found, muted; or (`error`) that it found none, in red.
    pub fn status(mut self, status: impl Into<SharedString>, error: bool) -> Self {
        self.status = Some((status.into(), error));
        self
    }

    /// Drawn as it stands, at full strength, taking no input, focus or
    /// pointer: for a search still showing as it fades out after closing.
    pub fn passive(mut self, passive: bool) -> Self {
        self.passive = passive;
        self
    }

    pub fn touch(mut self, touch: bool) -> Self {
        self.touch = touch;
        self
    }

    /// The window's focus ring, round the field while it has the keyboard.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// The entry drawn in `style`.
    pub fn build(self, style: &Style, cx: &mut App) -> Stateful<Div> {
        let SearchEntry {
            id,
            input,
            status,
            passive,
            touch,
            ring,
        } = self;
        input.update(cx, |field, _| {
            field.search = true;
            field.name_from_frame(None, None, status.clone().map(|(status, _)| status));
            field.set_tab_stop(!passive);
        });
        let empty = input.read(cx).text().is_empty();
        let mut ends: Vec<AnyElement> = Vec::new();
        if let Some((status, error)) = status {
            ends.push(
                div()
                    .text_size(text::CAPTION.px())
                    .whitespace_nowrap()
                    .text_color(if error { style.error } else { style.muted })
                    .child(status)
                    .into_any_element(),
            );
        }
        if !empty && !passive {
            let clear_id = SharedString::from(format!("{id}-clear"));
            let selector = clear_id.clone();
            let field = input.clone();
            ends.push(
                Button::new(clear_id)
                    .circular()
                    .size(ButtonSize::Small)
                    .icon("edit-clear")
                    .label("Clear search")
                    // Inside the field, as GTK's: Tab goes on past it.
                    .tab_stop(false)
                    .on_click(move |_, window, cx| {
                        field.update(cx, |field, cx| field.clear(cx));
                        let focus = field.read(cx).focus_handle(cx);
                        window.focus(&focus);
                    })
                    .build(style)
                    .size(px(26.))
                    .debug_selector(move || selector.to_string())
                    .into_any_element(),
            );
        }
        let mut field = Field::new(id.clone(), input);
        field.prefix = Some(
            icon("system-search", 16.)
                .text_color(style.muted)
                .into_any_element(),
        );
        field.suffix = ends;
        field.passive = passive;
        field.touch = touch;
        field.ring = ring;
        let selector = id.clone();
        div()
            .id(id)
            .debug_selector(move || selector.to_string())
            .flex_1()
            .min_w_0()
            .child(field.build(style, cx))
    }
}

impl RenderOnce for SearchEntry {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style, cx)
    }
}

/// A bar under a header that slides down open holding a [`SearchEntry`]
/// (and whatever goes beside it), and slides up closed: GTK's
/// `GtkSearchBar`. The app says whether it's `open`; the bar keeps its own
/// slide, under its id.
///
/// Closed and still, it draws nothing (an empty element with its id).
#[derive(IntoElement)]
pub struct SearchBar {
    id: SharedString,
    open: bool,
    entry: Option<AnyElement>,
    end: Vec<AnyElement>,
    inset: f32,
    progress: Option<f32>,
}

impl SearchBar {
    /// The bar called `id`, open or not.
    pub fn new(id: impl Into<SharedString>, open: bool) -> Self {
        SearchBar {
            id: id.into(),
            open,
            entry: None,
            end: Vec::new(),
            inset: 12.,
            progress: None,
        }
    }

    /// The entry across it.
    pub fn entry(mut self, entry: impl IntoElement) -> Self {
        self.entry = Some(entry.into_any_element());
        self
    }

    /// Something beside the entry, at the bar's end: a filters button.
    pub fn end(mut self, end: impl IntoElement) -> Self {
        self.end.push(end.into_any_element());
        self
    }

    /// How far open it is, 0 to 1, from the app's own slide, in place of
    /// the bar's: for an app that times the slide itself (holding it
    /// still during a drag, say) or reads where it is. Shaped as the app
    /// likes: a spring's ([`motion::snap`]) rebound past 1 is kept.
    pub fn progress(mut self, progress: f32) -> Self {
        self.progress = Some(progress.max(0.));
        self
    }

    /// The room at its sides, to line up with the page under it (12 by
    /// default).
    pub fn inset(mut self, inset: f32) -> Self {
        self.inset = inset;
        self
    }
}

/// A bar's slide between frames.
struct BarState {
    shown: motion::Track,
}

impl RenderOnce for SearchBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let SearchBar {
            id,
            open,
            entry,
            end,
            inset,
            progress,
        } = self;
        // How far open: the app's own, shaped as it likes; or Skaera's,
        // snapping open on the spring and closing quickly.
        let eased = match progress {
            Some(progress) => progress,
            None => {
                let animate = motion::animate(cx);
                let state = window.use_keyed_state(id.clone(), cx, |_, _| BarState {
                    // Open from the start, it's there at once.
                    // Snapping open over SNAP, closing over EXIT; even in
                    // time, the curve its own (below).
                    shown: motion::Track::new(
                        motion::SNAP,
                        motion::EXIT,
                        if open { 1. } else { 0. },
                    ),
                });
                state.update(cx, |state, _| state.shown.set(open, animate));
                let (shown, moving) = state.read(cx).shown.sample();
                if moving {
                    motion::next_frame(window);
                }
                if open {
                    motion::snap(shown)
                } else {
                    1. - motion::ease_out(1. - shown)
                }
            }
        };
        if eased <= 0. && !open {
            return div().id(id);
        }
        let selector = id.clone();
        // How much of it shows, on whole pixels, and its content moved up by
        // what doesn't: both by whole pixels together, so the field's text
        // keeps its place in the field as it slides (moved by fractions, the
        // text, drawn on whole pixels, jittered against it).
        let showing = crate::pixels::whole(px(BAR_HEIGHT * eased.max(0.)), window);
        // It takes a growing share of its height, the bar sliding down
        // into it from under the header, its field fading in as it comes.
        div()
            .id(id)
            .debug_selector(move || selector.to_string())
            .flex_none()
            .w_full()
            .h(showing)
            .overflow_hidden()
            .child(
                div()
                    .relative()
                    .top(showing - px(BAR_HEIGHT))
                    .h(px(BAR_HEIGHT))
                    .px(px(inset))
                    .pt(px(8.))
                    .pb(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .opacity(eased.min(1.))
                    .children(entry)
                    .children(end),
            )
    }
}
