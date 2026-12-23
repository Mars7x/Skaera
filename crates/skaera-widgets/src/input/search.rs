//! Search.
//!
//! - [`SearchEntry`]: the app's [`TextInput`] in a filled pill with a
//!   search icon, a Clear button while it holds text, and an optional
//!   status at its end ("2 games", "No games" in red).
//! - [`SearchBar`]: a bar under a header, holding the entry and whatever
//!   goes beside it (a filters button). The page glides down to make room
//!   and the entry settles in. With animations off it's at once.
//!
//! Search opens three ways, which the app wires up from these helpers:
//!
//! - **Ctrl+F** opens the bar and puts the caret in its field; pressed
//!   again from inside the field (and only there: [`find_closes`]) it
//!   closes it.
//! - **Typing** over the view starts a search with what's typed ([`typed`]): a
//!   plain printable key, with the focus anywhere in the view but a text
//!   field.
//! - The header's search button, lit while the bar is open.
//!
//! **Escape** empties the field, and closes the bar once it's empty
//! ([`escape`]).
//!
//! **Searching as it's typed** waits for a pause ([`SearchDelay`], 150 ms
//! unless said): a fast typist's every letter doesn't each run a search.
//! Emptied, it's reported at once.
//!
//! Screen readers hear a search field named by its placeholder (or
//! label), its status as its description, and a "Clear search" button.

use super::entry::Field;
use crate::button::{Button, ButtonSize};
use crate::focus::Ring;
use crate::icons::icon;
use crate::motion::{self, Phase};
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

/// How long a search waits after the last change before it runs.
pub const SEARCH_DELAY: Duration = Duration::from_millis(150);

/// Waits for a pause in typing before a search runs: kept by the view, told of
/// each change to the field ([`SearchDelay::changed`]). A change while one
/// waits starts the wait again; emptying the field reports at once. Timed by
/// the app's executor, so a test moves it on with the executor's clock.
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

/// The text a key press starts a search with, if it's one that should: a plain
/// printable key (no Ctrl, Alt or Super; Shift is fine), while the keyboard
/// isn't in a text field. Call it from the view's own key handler
/// (`on_key_down` on its root) for keys nothing else took, then open the bar
/// with the text ([`TextInput::set_text`]).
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
                    // Inside the field: Tab goes on past it.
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

/// How long after the page starts making room the field comes in.
const LATE: f32 = 0.05;

/// How far open a [`SearchBar`] is. The page glides down to make room, with
/// no bounce, as everything under the bar moves with it; the field, which is
/// small, drops the last of the way in on the spring once there's room, its
/// words stopping as they arrive ([`motion::steady`]).
/// Closing, the field goes first and the page glides back.
///
/// The bar keeps one of its own. An app keeps it instead
/// ([`SearchBar::slide`]) to hold it still ([`SearchSlide::hold`]), or to
/// know how far it is.
#[derive(Clone, Copy, Debug)]
pub struct SearchSlide {
    room: motion::Glide,
    field: motion::Track,
    /// How much room it had when last sampled, and so drawn, and whether it
    /// was moving.
    drawn: (f32, bool),
}

impl SearchSlide {
    /// At rest, open or closed.
    pub fn new(open: bool) -> Self {
        let at = if open { 1. } else { 0. };
        SearchSlide {
            room: motion::Glide::new(at),
            field: motion::Track::new(LATE + motion::SNAP, motion::EXIT, at),
            drawn: (at, false),
        }
    }

    /// Heads open or closed from wherever it is: at once without `animate`.
    pub fn head_for(&mut self, open: bool, animate: bool) {
        self.room.head_for(if open { 1. } else { 0. }, animate);
        self.field.set(open, animate);
    }

    /// Keeps the page where it was last drawn, until told where to head
    /// again: a drag that starts on it must not see it move.
    pub fn hold(&mut self) {
        self.room.head_for(self.drawn.0, false);
    }

    /// How much of its room it has now, 0 to 1, and whether anything of it
    /// is still moving. An app keeping its own samples it once a frame, and
    /// the bar draws that.
    pub fn sample(&mut self) -> (f32, bool) {
        let (room, gliding) = self.room.sample(motion::now());
        self.drawn = (room, gliding || self.field.sample().1);
        self.drawn
    }

    /// The field's own coming or going.
    fn field(&self) -> Phase {
        let t = self.field.sample().0;
        match self.field.leaving() {
            true => Phase { t, leaving: true },
            false => Phase {
                t: ((t * (LATE + motion::SNAP) - LATE) / motion::SNAP).max(0.),
                leaving: false,
            },
        }
    }
}

/// A bar under a header holding a [`SearchEntry`] (and whatever goes beside
/// it): the page makes room for it, and it settles in ([`SearchSlide`]). The
/// app says whether it's `open`; the bar keeps its own slide, under its id.
///
/// Closed and still, it draws nothing (an empty element with its id).
#[derive(IntoElement)]
pub struct SearchBar {
    id: SharedString,
    open: bool,
    entry: Option<AnyElement>,
    end: Vec<AnyElement>,
    inset: f32,
    slide: Option<SearchSlide>,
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
            slide: None,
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

    /// Where it is, from the app's own slide in place of the bar's. The app
    /// tells it where to head, and asks for frames while it moves.
    pub fn slide(mut self, slide: SearchSlide) -> Self {
        self.slide = Some(slide);
        self
    }

    /// The room at its sides, to line up with the page under it (12 by
    /// default).
    pub fn inset(mut self, inset: f32) -> Self {
        self.inset = inset;
        self
    }
}

impl RenderOnce for SearchBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let SearchBar {
            id,
            open,
            entry,
            end,
            inset,
            slide,
        } = self;
        let slide = match slide {
            Some(slide) => slide,
            None => {
                let animate = motion::animate(cx);
                let state = window.use_keyed_state(id.clone(), cx, |_, _| SearchSlide::new(open));
                let slide = state.update(cx, |slide, _| {
                    slide.head_for(open, animate);
                    slide.sample();
                    *slide
                });
                if slide.drawn.1 {
                    motion::next_frame(window);
                }
                slide
            }
        };
        let (room, moving) = slide.drawn;
        if room <= 0. && !open {
            return div().id(id);
        }
        let selector = id.clone();
        let field = slide.field().settling(
            div()
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h(px(BAR_HEIGHT))
                .px(px(inset))
                .pt(px(8.))
                .pb(px(12.))
                .flex()
                .items_center()
                .gap(px(8.))
                .children(entry)
                .children(end),
        );
        div()
            .id(id)
            .debug_selector(move || selector.to_string())
            .flex_none()
            .relative()
            .w_full()
            // On whole pixels, so the page's text keeps its place in it.
            .h(crate::pixels::whole(px(BAR_HEIGHT * room), window))
            .child(match moving {
                // Whole, over the page still making room for it.
                true => skaera::deferred(field).into_any_element(),
                false => field.into_any_element(),
            })
    }
}
