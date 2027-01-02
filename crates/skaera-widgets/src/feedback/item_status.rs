//! What the chosen item of a page is, said in the corner of the page:
//! [`ItemStatus`], a file's name in full and its size.
//!
//! On a page of many things (files, pictures) names are cut short to fit.
//! This gives one in full, for the item that's selected or that the keyboard
//! is on, in a pill at the foot of the page, at its end, [`INSET`] in. Where
//! that's over the item itself ([`ItemStatus::clear_of`]) it's at the start
//! instead, or above the item if it's too long for that. It's as long as its
//! words, up to the page's width; a longer name fades out, and the fact after
//! it stays whole.
//!
//! It's solid, as a tooltip is, and over the page's focus ring.
//!
//! It grows out of the page's corner on the spring that opens dialogs, and
//! shrinks back into it. From one item to the next it stays, gliding to the
//! new name's length as the words change over; where the next is on its side
//! of the page, it grows again from the other. All of that goes on by itself,
//! drawing nothing else of the window again: it changes with every arrow key,
//! while the focus ring and the page have motion of their own.
//!
//! It keeps a tooltip's time: it shows once an item has been chosen for
//! [`super::tooltip::DELAY`], follows from one to the next while it's up, and
//! goes when nothing has been chosen for [`LINGER`]. It takes no presses, and
//! screen readers don't hear it: the item says the same for itself.

use super::tooltip::{self, DELAY};
use crate::motion::{self, Fade, Phase, Track};
use crate::style::text;
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    App, BorderStyle, Bounds, Context, Corners, Div, Float, FontWeight, Pixels, SharedString, Task,
    Window, canvas, deferred, div, point, px, quad, relative, transparent_black,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The room between the pill and the page's edges.
pub const INSET: f32 = 8.;
/// How long it stays once nothing is chosen.
pub const LINGER: Duration = Duration::from_millis(250);

/// How long it keeps to the last item while the next one's fact is on its
/// way, rather than show a name alone and at once grow.
const PATIENCE: Duration = Duration::from_millis(150);

/// The room between the name and what goes after it.
const GAP: f32 = 5.;
/// How long the words take to change over, in seconds, and the shares of it
/// by which the old ones have gone and from which the new ones come. Both
/// ease in and out: on a curve that sets off fast, as things that move do, a
/// name was half there in its first frames, and seemed to pop in.
const CHANGE: f32 = 0.3;
const GONE_BY: f32 = 0.5;
const COMES_FROM: f32 = 0.25;

/// The pill's words: a name, faded where it doesn't fit, and what goes
/// after it, always whole.
type Words = (SharedString, Option<SharedString>);

/// `ItemStatus::new("status").about("Beach.jpg").detail("131.7 kB")`,
/// over a page: a child of its `relative` element, drawn every frame,
/// with nothing to say or something.
#[derive(IntoElement)]
pub struct ItemStatus {
    id: SharedString,
    about: Option<SharedString>,
    detail: Option<SharedString>,
    coming: bool,
    away: bool,
    clear_of: Option<Bounds<Pixels>>,
}

impl ItemStatus {
    pub fn new(id: impl Into<SharedString>) -> Self {
        ItemStatus {
            id: id.into(),
            about: None,
            detail: None,
            coming: false,
            away: false,
            clear_of: None,
        }
    }

    /// The item, by name.
    pub fn about(mut self, name: impl Into<SharedString>) -> Self {
        self.about = Some(name.into());
        self
    }

    /// A fact about it, in brackets after its name: a size, a count. It can
    /// come later than the name.
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// Its detail is being found, and comes in a later frame.
    pub fn detail_coming(mut self) -> Self {
        self.coming = true;
        self
    }

    /// Something has opened over the page (a menu, a dialog), so it goes at
    /// once: it would lie over what opens while it lingered.
    pub fn away(mut self) -> Self {
        self.away = true;
        self
    }

    /// Where the item is in the window, for the pill to keep off it.
    pub fn clear_of(mut self, item: Bounds<Pixels>) -> Self {
        self.clear_of = Some(item);
        self
    }
}

struct State {
    /// What's chosen now.
    wanted: Option<Words>,
    /// What the pill says: the last it was told while it goes.
    says: Words,
    shown: bool,
    track: Track,
    /// Until it shows, or goes.
    timer: Option<Task<()>>,
    place: Place,
    page: Rc<Cell<Bounds<Pixels>>>,
    /// How long the pill is, on its way to its words' length.
    length: Fade,
    /// The words before these, and their length, while they change over.
    before: Option<(Words, f32)>,
    /// When the words began to come: with the pill, or in place of others.
    came: Option<Instant>,
}

/// Where the pill is, at the page's foot.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    End,
    /// The item is at the end.
    Start,
    /// There's no room beside the item: this far up, over it.
    Above(Pixels),
}

impl State {
    fn new() -> Self {
        State {
            wanted: None,
            says: Default::default(),
            shown: false,
            track: Track::new(motion::SNAP, motion::EXIT, 0.),
            timer: None,
            place: Place::End,
            page: Rc::default(),
            length: Fade::new(motion::MOVE, 0.),
            before: None,
            came: None,
        }
    }

    fn tell(&mut self, wanted: Option<Words>, coming: bool, cx: &mut Context<Self>) {
        if self.wanted == wanted {
            return;
        }
        let same = matches!((&self.wanted, &wanted), (Some(was), Some(now)) if was.0 == now.0);
        self.wanted = wanted;
        let up = self.shown || self.track.sample().0 > 0.;
        match &self.wanted {
            Some(_) if up && coming => self.after(PATIENCE, cx),
            Some(words) if up => {
                self.say(words.clone(), cx);
                self.timer = None;
                self.show(true, cx);
            }
            // Its size, come during the wait.
            Some(_) if same => {}
            Some(_) => self.after(DELAY, cx),
            None if self.shown => self.after(LINGER, cx),
            None => self.timer = None,
        }
    }

    /// Goes at once.
    fn go(&mut self, cx: &App) {
        (self.wanted, self.timer) = (None, None);
        self.show(false, cx);
    }

    /// Shows what's wanted `wait` from now, or goes.
    fn after(&mut self, wait: Duration, cx: &mut Context<Self>) {
        self.timer = Some(cx.spawn(async move |state, cx| {
            cx.background_executor().timer(wait).await;
            let _ = state.update(cx, |state, cx| {
                if let Some(words) = state.wanted.clone() {
                    state.say(words, cx);
                }
                state.show(state.wanted.is_some(), cx);
                cx.notify();
            });
        }));
    }

    /// Changes over to `words`, from the last if they can be seen.
    fn say(&mut self, words: Words, cx: &App) {
        if self.says == words {
            return;
        }
        let was = std::mem::replace(&mut self.says, words);
        self.before = None;
        if self.track.sample().0 > 0. && motion::animate(cx) {
            self.before = Some((was, self.length.to()));
            self.came = Some(motion::now());
        }
    }

    /// Moves to `place`: out of its corner again if that's another.
    fn move_to(&mut self, place: Place, cx: &App) {
        let corner = std::mem::discriminant(&place) != std::mem::discriminant(&self.place);
        self.place = place;
        if corner && self.shown && motion::animate(cx) {
            self.track = Track::new(motion::SNAP, motion::EXIT, 0.);
            self.track.set(true, true);
            self.before = None;
            self.came = Some(motion::now());
        }
    }

    fn show(&mut self, shown: bool, cx: &App) {
        if self.shown != shown {
            // Back before it had gone, its words are there already.
            if shown && self.track.sample().0 == 0. {
                self.came = motion::animate(cx).then(motion::now);
                self.before = None;
            }
            self.shown = shown;
            self.track.set(shown, motion::animate(cx));
        }
    }

    /// Where the pill, this long, is clear of `item`: at the end, if it can
    /// be.
    fn place(&self, item: Option<Bounds<Pixels>>, length: f32) -> Place {
        let page = self.page.get();
        let foot = page.bottom() - px(tooltip::HEIGHT + 2. * INSET);
        let Some(item) = item.filter(|item| item.bottom() > foot && item.top() < page.bottom())
        else {
            return Place::End;
        };
        let reach = px(length + 2. * INSET);
        if item.right() <= page.right() - reach {
            Place::End
        } else if item.left() >= page.left() + reach {
            Place::Start
        } else {
            Place::Above(page.bottom() - item.top())
        }
    }
}

impl RenderOnce for ItemStatus {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| State::new());
        let wanted = self.about.map(|name| (name, self.detail));
        let track = state.update(cx, |state, cx| {
            match self.away {
                true => state.go(cx),
                false => state.tell(wanted, self.coming, cx),
            }
            let length = state.fit(length(&state.says, &style, window));
            // Coming out of its corner it's its whole length from the start:
            // it glides only from other words.
            let glides = state.before.is_some() && motion::animate(cx);
            state.length.head_for(length, glides);
            // Waiting for the next one's fact, it stays where it is.
            if state.wanted.as_ref() == Some(&state.says) {
                let place = state.place(self.clear_of, length);
                if place != state.place {
                    state.move_to(place, cx);
                }
            }
            state.track
        });
        let t = track.sample().0;
        let state = state.read(cx);
        let (shown, place, page) = (state.shown, state.place, state.page.clone());
        let selector = self.id;
        let pill = (shown || t > 0.).then(|| {
            let pill = state
                .pill(&style)
                .debug_selector(move || selector.to_string());
            let phase = Phase::new(t, !shown).along(track);
            let corner = match place {
                Place::Start => point(0., 1.),
                Place::End | Place::Above(_) => point(1., 1.),
            };
            div()
                .relative()
                .max_w(relative(1.))
                .child(phase.sprouting(corner, pill))
        });
        let page = div()
            .absolute()
            .inset_0()
            .p(px(INSET))
            .flex()
            .items_end()
            .when(place != Place::Start, |page| page.justify_end())
            .map(|page| match place {
                Place::Above(up) => page.pb(up + px(INSET)),
                _ => page,
            })
            .child(
                canvas(move |bounds, _, _| page.set(bounds), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .children(pill);
        // Over the focus ring, which is drawn last; going, it's under what
        // opens over the page.
        match shown {
            true => deferred(page).into_any_element(),
            false => page.into_any_element(),
        }
    }
}

impl State {
    /// The pill: its words, or while they change over or it's on its way to
    /// their length, both, each laid out at its own length. It's laid out as
    /// long as it will be, and drawn as long as it is by then.
    fn pill(&self, style: &Style) -> Div {
        let pill = tooltip::card(style);
        let change = Change {
            length: self.length,
            came: self.came,
            start: self.place == Place::Start,
            whole: Rc::default(),
        };
        if !change.moving() {
            return pill.gap(px(GAP)).children(words(&self.says));
        }
        // From the pill's still side, so the words don't slide as it glides.
        let set = |said: &Words, length: f32, opacity: fn(f32) -> f32| {
            let set = div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(px(length - AROUND))
                .flex()
                .items_center()
                .gap(px(GAP))
                .children(words(said));
            let set = match self.place {
                Place::Start => set.left(px(tooltip::PAD)),
                Place::End | Place::Above(_) => set.right(px(tooltip::PAD)),
            };
            let change = change.clone();
            motion::layer(set).carried(Rc::new(move || Float {
                opacity: opacity(change.coming()),
                clip: Some(change.bounds().dilate(px(-EDGE))),
                moving: change.moving(),
                ..Float::REST
            }))
        };
        let before = self.before.as_ref().filter(|_| change.coming() < GONE_BY);
        let before = before.map(|(said, length)| set(said, *length, departure));
        pill.w(px(self.length.to()))
            .bg(transparent_black())
            .border_color(transparent_black())
            .shadow(Vec::new())
            .child(change.clone().card(style))
            .children(before)
            .child(set(&self.says, self.length.to(), arrival))
    }

    /// `length`, or the page's if that's shorter.
    fn fit(&self, length: f32) -> f32 {
        let page = f32::from(self.page.get().size.width) - 2. * INSET;
        if page > AROUND { length.min(page) } else { length }
    }
}

/// The pill on its way from one item's words to the next's.
#[derive(Clone)]
struct Change {
    length: Fade,
    came: Option<Instant>,
    /// Its start stays put, not its end.
    start: bool,
    /// Where it will be, once laid out.
    whole: Rc<Cell<Bounds<Pixels>>>,
}

impl Change {
    /// How far through coming the words are, 0 to 1, in time.
    fn coming(&self) -> f32 {
        self.came
            .map_or(1., |came| (motion::elapsed(came).as_secs_f32() / CHANGE).min(1.))
    }

    fn moving(&self) -> bool {
        self.length.sample().1 || self.coming() < 1.
    }

    /// Where the pill is now.
    fn bounds(&self) -> Bounds<Pixels> {
        let mut bounds = self.whole.get();
        let length = px(self.length.sample().0);
        if !self.start {
            bounds.origin.x = bounds.right() - length;
        }
        bounds.size.width = length;
        bounds
    }

    /// What the words are on: [`tooltip::card`]'s, as long as it is by now.
    fn card(self, style: &Style) -> impl IntoElement + use<> {
        let (fill, edge) = (style.menu().surface, style.edge);
        let shadows = crate::menu::shadows(style);
        let laid_out = self.whole.clone();
        canvas(
            // Inside the pill's edge.
            move |bounds, _, _| laid_out.set(bounds.dilate(px(EDGE))),
            move |_, _, window, _| {
                let scale = window.scale_factor();
                motion::paint_moving(window, move |shapes| {
                    let mut bounds = self.bounds();
                    let right = bounds.right();
                    bounds.size.width = crate::pixels::whole_at(bounds.size.width, scale);
                    if !self.start {
                        bounds.origin.x = right - bounds.size.width;
                    }
                    let corners = Corners::all(px(crate::style::radius::COMPACT));
                    shapes.paint_shadows(bounds, corners, &shadows);
                    let edges = px(EDGE);
                    shapes.paint_quad(quad(bounds, corners, fill, edges, edge, BorderStyle::Solid));
                    self.moving()
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

/// How much of itself the name before shows, `change` of the way through the
/// next one's coming.
fn departure(change: f32) -> f32 {
    1. - motion::ease_in_out((change / GONE_BY).min(1.))
}

/// How much of itself a name shows, `change` of the way through coming.
fn arrival(change: f32) -> f32 {
    motion::ease_in_out((change - COMES_FROM) / (1. - COMES_FROM))
}

/// What the pill is longer than its words by: the room round them and its
/// edge.
const AROUND: f32 = 2. * (tooltip::PAD + EDGE);
/// How thick its edge is.
const EDGE: f32 = 1.;

/// How long the pill is with these words whole.
fn length((name, detail): &Words, style: &Style, window: &Window) -> f32 {
    let measure = |words: &str| {
        let size = text::SECONDARY.px();
        crate::menu::popover_menu::measure(words, size, FontWeight::MEDIUM, style, window).ceil()
    };
    let detail = detail
        .as_ref()
        .map_or(0., |detail| GAP + measure(&bracketed(detail)));
    measure(name) + detail + AROUND
}

fn words((name, detail): &Words) -> impl Iterator<Item = Div> {
    let name = div().min_w_0().text_fade().child(name.clone());
    let detail = detail.as_ref();
    let detail = detail.map(|detail| div().flex_none().child(bracketed(detail)));
    std::iter::once(name).chain(detail)
}

fn bracketed(detail: &SharedString) -> String {
    format!("({detail})")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name comes in gently: hardly there in its first frames, and never
    /// more than a small step from one frame to the next.
    #[test]
    fn a_name_eases_in() {
        let frame = 1. / (60. * CHANGE);
        assert!(arrival(COMES_FROM + 2. * frame) < 0.05);
        let frames = (1. / frame).ceil() as usize;
        for n in 0..frames {
            let step = arrival((n + 1) as f32 * frame) - arrival(n as f32 * frame);
            assert!((0. ..0.16).contains(&step), "{step} at {n}");
        }
        assert_eq!(arrival(1.), 1.);
    }
}
