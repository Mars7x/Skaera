//! Selecting with a finger. There are no handles: a finger takes hold near
//! either end of what's selected, or of the caret, and pulls it. The few
//! letters there grow while it's held, as the finger is over them.

use super::rows::Rows;
use super::{Copy, Cut, DragUnit, Paste, TextInput};
use crate::button::{Button, ButtonSize};
use crate::menu::{on_surface, placement};
use crate::motion::{self, Glide, Phase, Track};
use crate::style::Style;
use skaera::prelude::*;
use skaera::{
    AnyElement, App, Bounds, Context, DispatchPhase, Entity, Focusable, Haptic, Hitbox, MouseButton,
    MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollWheelEvent,
    ShapedLine, Spring, TouchHold, TouchHoldEvent, TouchPhase, Window, canvas, div, point, px,
};
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

/// How near an end a finger takes hold of it as it lands. Held, it does
/// anywhere on what's selected.
pub(super) const REACH: f32 = 28.;
/// How much larger the letters right at the edge are drawn, and how far from
/// it, in points, they're still about a third of that.
const GROW: f32 = 0.42;
const WIDE: f32 = 24.;
/// How the edge goes from letter to letter: at once, nearly, but not in jumps.
const FOLLOW: Spring = Spring::settle(47.);
/// How much wider and taller the line at the edge is while it's held.
const THICKER: f32 = 1.5;
const TALLER: f32 = 2.;
/// Further off than this, a touch was taken away: it's not where a finger is.
const AWAY: Pixels = px(-5000.);
/// The menu's padding, and its gap from the text.
const MENU_PADDING: f32 = 4.;
const MENU_GAP: f32 = 8.;

/// What a finger has hold of.
#[derive(Clone, std::marker::Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    Start,
    End,
    Caret,
}

/// The finger that's on the field.
#[derive(Clone, std::marker::Copy, Debug, Default)]
struct Finger {
    end: Option<End>,
    /// From the finger to the middle of what it holds, which it keeps to.
    offset: Point<Pixels>,
    /// It has rested, so it's no tap in passing: the letters grow.
    rested: bool,
    /// It has been held: lifting it isn't a tap.
    held: bool,
    /// It has set off.
    pulls: bool,
}

/// What the menu has, and where it is.
#[derive(Clone, std::marker::Copy, Debug, Default, PartialEq)]
pub(super) struct Offer {
    /// Something's selected, to cut or copy.
    pub selected: bool,
    /// Nothing's selected, of some text.
    pub all: bool,
    place: Point<Pixels>,
    /// It's over the text, rather than under it.
    above: bool,
}

pub(super) struct Touch {
    finger: Option<Finger>,
    /// What's selected was selected by touch, and shows its ends.
    pub by_touch: bool,
    /// The menu's open.
    pub menu: bool,
    track: Track,
    menu_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// What it offers and where, as last open: it goes out as it was.
    pub offer: Offer,
    /// The end that's held, or was last, and how far it's grown.
    end: End,
    grown: Glide,
    /// Where it's drawn along its row, and which row that is.
    edge: Glide,
    edge_row: Option<usize>,
    /// The part of the window the field was last seen in.
    pub seen: Bounds<Pixels>,
}

impl Default for Touch {
    fn default() -> Self {
        Touch {
            finger: None,
            by_touch: false,
            menu: false,
            track: Track::new(motion::SNAP, motion::EXIT, 0.),
            menu_bounds: Rc::default(),
            offer: Offer::default(),
            end: End::Caret,
            grown: Glide::new(0.),
            edge: Glide::on(0., FOLLOW),
            edge_row: None,
            seen: Bounds::default(),
        }
    }
}

impl Touch {
    /// Whether a finger is on the field, rather than a pointer.
    pub fn on(&self) -> bool {
        self.finger.is_some()
    }

    /// From where the finger is to what it's pulling.
    pub fn offset(&self) -> Point<Pixels> {
        self.finger.map_or(Point::default(), |finger| finger.offset)
    }
}

/// A row with the letters at one place in it grown: those take more of it and
/// the others a little less, so its ends stay where they are. A short row
/// takes some of the empty space after it.
#[derive(Clone, std::marker::Copy, Debug, PartialEq)]
pub(super) struct Swell {
    pub row: usize,
    /// Which end of the selection it's at.
    pub end: End,
    /// How far along the row, and how far grown, 0 to 1.
    pub at: f32,
    pub grown: f32,
    width: f32,
    fit: f32,
}

impl Swell {
    fn new(row: usize, end: End, at: f32, grown: f32, width: f32, room: f32) -> Swell {
        let mut swell = Swell { row, end, at, grown, width, fit: 1. };
        let whole = width + swell.taken(width) - swell.taken(0.);
        if whole > 0. {
            swell.fit = whole.min(room.max(width)) / whole;
        }
        swell
    }

    /// How much more room the letters between the edge and `x` take.
    fn taken(&self, x: f32) -> f32 {
        let from = x - self.at;
        GROW * WIDE * self.grown * from / from.hypot(WIDE)
    }

    /// Where `x` along `row` goes.
    pub fn across(&self, row: usize, x: Pixels) -> Pixels {
        if row != self.row {
            return x;
        }
        let x = f32::from(x);
        let within = x.clamp(0., self.width);
        px((within + self.taken(within) - self.taken(0.)) * self.fit + (x - within))
    }

    /// How large the letter there is drawn.
    pub fn size(&self, row: usize, x: Pixels) -> f32 {
        if row != self.row {
            return 1.;
        }
        let share = WIDE / (f32::from(x) - self.at).hypot(WIDE);
        (1. + GROW * self.grown * share.powi(3)) * self.fit
    }

    /// How much wider the line at `end` is drawn, and how much further it goes
    /// at its top and bottom.
    pub fn bar(this: Option<Swell>, end: End) -> (Pixels, Pixels) {
        let grown = this.filter(|swell| swell.end == end).map_or(0., |swell| swell.grown);
        (px(THICKER * grown), px(TALLER * grown))
    }
}

/// Listens for a finger on `input`, drawn within reach of `hitbox`.
pub(super) fn listen(input: &Entity<TextInput>, hitbox: &Hitbox, window: &mut Window) {
    let (field, near) = (input.clone(), hitbox.clone());
    // As it lands: the first that's said of it.
    window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture || event.touch_phase != TouchPhase::Started {
            return;
        }
        let over = near.is_hovered(window);
        let focused = field.read(cx).focus_handle.is_focused(window);
        field.update(cx, |field, _| {
            let finger = over.then(|| field.finger_at(event.position, focused));
            // Round the field it reaches only the ends: what's there may be
            // another's.
            let within = field.last_bounds.is_some_and(|bounds| bounds.contains(&event.position));
            field.touch.finger = finger.filter(|finger| within || finger.end.is_some());
            if field.touch.finger.is_some_and(|finger| finger.end.is_some()) {
                window.take_finger();
            }
        });
    });
    let (field, near) = (input.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &TouchHoldEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble || !field.read(cx).touch.on() {
            return;
        }
        match event.phase {
            TouchHold::Rested => field.update(cx, |field, cx| field.finger_rests(cx)),
            TouchHold::Held if near.is_hovered(window) => {
                let took = field.update(cx, |field, cx| field.finger_holds(event.position, cx));
                if took {
                    window.focus(&field.focus_handle(cx));
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }
            TouchHold::Pulled => field.update(cx, |field, _| {
                if let Some(finger) = &mut field.touch.finger {
                    finger.pulls = finger.end.is_some();
                }
            }),
            _ => {}
        }
    });
    let (field, near) = (input.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase != DispatchPhase::Capture {
            return;
        }
        let over = near.is_hovered(window);
        field.update(cx, |field, cx| {
            let Some(finger) = field.touch.finger else {
                // A press anywhere else puts the menu away.
                if field.touch.menu
                    && !over
                    && !field.touch.menu_bounds.get().contains(&event.position)
                {
                    field.touch.menu = false;
                    cx.notify();
                }
                return;
            };
            if event.button != MouseButton::Left {
                // Held longer, it would open a menu under what it has.
                if finger.held || finger.end.is_some() {
                    cx.stop_propagation();
                }
                return;
            }
            if finger.pulls {
                field.finger_pulls(event.position, cx);
                cx.stop_propagation();
            } else if finger.held {
                // Held and lifted, it did what it was to do.
                field.finger_lifts(cx);
                cx.stop_propagation();
            }
        });
    });
    let field = input.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
        let pulls = field.read(cx).touch.finger.is_some_and(|finger| finger.pulls);
        if phase == DispatchPhase::Capture && pulls && event.pressed_button.is_some() {
            // It came with the finger.
            window.prevent_default();
            let went = field.update(cx, |field, cx| {
                let before = field.selected_range.clone();
                field.drag_to(event.position, cx);
                field.selected_range != before
            });
            // A letter gone by.
            if went {
                window.haptic_of(Haptic::Tick, 0.7);
            }
        }
    });
    let field = input.clone();
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        let left = event.button == MouseButton::Left;
        if phase == DispatchPhase::Capture && left && field.read(cx).touch.on() {
            field.update(cx, |field, cx| {
                if field.dragging.is_some() {
                    field.end_drag();
                    field.share_selection(cx);
                }
                field.finger_lifts(cx);
            });
        }
    });
    let field = input.clone();
    window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && field.read(cx).touch.on() {
            field.update(cx, |field, cx| {
                // Lifted after a long hold, this is all that's said of it.
                if field.touch.finger.is_some_and(|finger| finger.held) {
                    field.finger_lifts(cx);
                }
                // A pull that ends with no more than this is over too, or it
                // would go on with whatever pointer moves next.
                if field.touch.finger.take().is_some() {
                    field.end_drag();
                }
                cx.notify();
            });
        }
    });
}

impl TextInput {
    /// The row that `end` is on, and how far along it, before what's scrolled.
    fn spot(&self, end: End) -> (usize, Pixels) {
        let at = match end {
            End::Start => self.selected_range.start,
            End::End => self.selected_range.end,
            End::Caret => self.cursor_offset(),
        };
        match (&self.last_rows, &self.last_layout) {
            _ if self.content.is_empty() => (0, px(0.)),
            (Some(rows), _) => rows.edge(at, end == End::End),
            (None, Some(line)) => (0, line.x_for_index(self.shown(at))),
            _ => (0, px(0.)),
        }
    }

    /// The box round `end` in the window: no wider than nothing, and as tall as
    /// its row.
    fn spot_bounds(&self, end: End) -> Option<Bounds<Pixels>> {
        let bounds = self.last_bounds?;
        let height = self.last_rows.as_ref().map_or(bounds.size.height, |rows| rows.height);
        let (row, x) = self.spot(end);
        let from = point(x - self.scroll_x, height * row as f32 - self.scroll_y);
        Some(Bounds::new(bounds.origin + from, skaera::size(px(0.), height)))
    }

    /// Whichever end is nearest `position`, how far off it is, and from there
    /// to its middle.
    fn nearest_end(&self, position: Point<Pixels>) -> Option<(End, f32, Point<Pixels>)> {
        let ends: &[End] = match self.selected_range.is_empty() {
            true => &[End::Caret],
            false => &[End::Start, End::End],
        };
        let away = |end: &End| {
            let offset = self.spot_bounds(*end)?.center() - position;
            let (x, y) = (f32::from(offset.x), f32::from(offset.y));
            Some((*end, x.hypot(y), offset))
        };
        ends.iter().filter_map(away).min_by(|a, b| a.1.total_cmp(&b.1))
    }

    fn finger_at(&self, position: Point<Pixels>, focused: bool) -> Finger {
        let near = self.nearest_end(position).filter(|(_, away, _)| focused && *away <= REACH);
        match near {
            Some((end, _, offset)) => Finger {
                end: Some(end),
                offset,
                ..Finger::default()
            },
            None => Finger::default(),
        }
    }

    fn finger_rests(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(finger) = &mut self.touch.finger {
            finger.rested = true;
            cx.notify();
        }
    }

    /// Held a while, a finger takes the nearest end if it's on what's selected,
    /// and otherwise selects the word it's on. Whether it's to pull that.
    fn finger_holds(&mut self, position: Point<Pixels>, cx: &mut Context<'_, Self>) -> bool {
        let Some(mut finger) = self.touch.finger else {
            return false;
        };
        (finger.held, finger.rested) = (true, true);
        if finger.end.is_none() && !self.content.is_empty() {
            let under = self.index_under_pointer(position);
            if !self.selected_range.contains(&under) {
                let word = self.word_range_at(under);
                self.move_to(word.start, cx);
                self.select_to(word.end, cx);
            }
            if let Some((end, _, offset)) = self.nearest_end(position) {
                (finger.end, finger.offset) = (Some(end), offset);
            }
        }
        self.touch.finger = Some(finger);
        self.touch.by_touch = true;
        cx.notify();
        true
    }

    fn finger_pulls(&mut self, position: Point<Pixels>, cx: &mut Context<'_, Self>) {
        let Some(end) = self.touch.finger.and_then(|finger| finger.end) else {
            return;
        };
        self.start_drag(DragUnit::End(end), position + self.touch.offset());
        (self.touch.by_touch, self.touch.menu) = (true, false);
        cx.notify();
    }

    /// The finger lifted: what it left selected has its menu, and so has where
    /// it was held.
    fn finger_lifts(&mut self, cx: &mut Context<'_, Self>) {
        let held = self.touch.finger.take().is_some_and(|finger| finger.held && !finger.pulls);
        self.touch.menu = self.touch.by_touch && (held || !self.selected_range.is_empty());
        cx.notify();
    }

    /// Something else moves the caret: a finger on the field lets go of it.
    pub(super) fn finger_loses(&mut self) {
        if self.touch.finger.take().is_some() {
            self.end_drag();
        }
        self.touch.menu = false;
    }

    /// Whether a drag at `position` is a finger's that was taken away.
    pub(super) fn taken_away(&self, position: Point<Pixels>) -> bool {
        self.touch.on() && position.x < AWAY
    }

    /// Pulls `end` to `index`. One letter always stays selected, so an end
    /// stops at the other.
    pub(super) fn pull_end(&mut self, end: End, index: usize, cx: &mut Context<'_, Self>) {
        let Range { start, end: last } = self.selected_range.clone();
        let (range, reversed) = match end {
            End::Caret => (index..index, false),
            End::Start => (index.min(self.previous_boundary(last))..last, true),
            End::End => (start..index.max(self.next_boundary(start)), false),
        };
        if range == self.selected_range {
            return;
        }
        (self.selected_range, self.selection_reversed) = (range, reversed);
        self.last_edit = None;
        self.restart_blink();
        cx.notify();
    }

    /// The letters grown at the end a finger holds, as it's drawn now, and
    /// whether that's still changing. `room` is how wide a row may be.
    pub(super) fn swell(
        &mut self,
        line: Option<&ShapedLine>,
        rows: Option<&Rows>,
        room: Pixels,
        animate: bool,
    ) -> (Option<Swell>, bool) {
        let finger = self.touch.finger.filter(|finger| finger.rested || finger.pulls);
        // Its line under it stays with text that's being composed.
        let held = finger.and_then(|finger| finger.end).filter(|_| self.marked_range.is_none());
        if let Some(end) = held {
            if self.touch.grown.target() == 0. || self.touch.end != end {
                self.touch.edge_row = None;
            }
            self.touch.end = end;
        }
        let now = motion::now();
        self.touch.grown.head_for(if held.is_some() { 1. } else { 0. }, animate);
        let (grown, growing) = self.touch.grown.sample(now);
        if grown <= 0. && held.is_none() {
            self.touch.edge_row = None;
            return (None, false);
        }
        let end = match self.selected_range.is_empty() {
            true => End::Caret,
            false => self.touch.end,
        };
        let at = match end {
            End::Start => self.selected_range.start,
            End::End => self.selected_range.end,
            End::Caret => self.cursor_offset(),
        };
        let ((row, x), width) = match (rows, line) {
            (Some(rows), _) => {
                let spot = rows.edge(at, end == End::End);
                (spot, rows.width(spot.0))
            }
            (None, Some(line)) => ((0, line.x_for_index(self.shown(at))), line.width),
            _ => return (None, false),
        };
        // It goes along a row, and is at once on another.
        let along = animate && self.touch.edge_row == Some(row);
        self.touch.edge_row = Some(row);
        self.touch.edge.head_for(x.into(), along);
        let (at, moving) = self.touch.edge.sample(now);
        let swell = Swell::new(row, end, at, grown, width.into(), room.into());
        (Some(swell), growing || moving)
    }

    /// Where that menu is, while it's open.
    pub(super) fn open_menu(&self) -> Option<Bounds<Pixels>> {
        self.touch.menu.then(|| self.touch.menu_bounds.get())
    }

    /// Cut, Copy and Paste over what's selected by touch, once the finger lifts,
    /// or Select all and Paste over the caret.
    pub(super) fn touch_menu(&mut self, window: &Window, cx: &mut Context<'_, Self>) -> Option<AnyElement> {
        let style = cx.try_global::<Style>()?.menu();
        let selected = !self.selected_range.is_empty();
        let (first, last) = match selected {
            true => (End::Start, End::End),
            false => (End::Caret, End::Caret),
        };
        let (first, last) = (self.spot_bounds(first)?, self.spot_bounds(last)?);
        let field = self.last_bounds?;
        // Scrolled out of sight, what it's over takes it along.
        let seen = field.intersect(&self.touch.seen);
        let shown = seen.size.height > px(0.) && first.top() < seen.bottom() && last.bottom() > seen.top();
        let open = self.touch.menu && shown && !self.touch.on() && self.focus_handle.is_focused(window);
        self.touch.track.set(open, motion::animate(cx));
        let t = self.touch.track.sample().0;
        if t == 0. && !open {
            return None;
        }
        let (top, bottom) = (first.top().max(seen.top()), last.bottom().min(seen.bottom()));
        let right = match first.top() == last.top() {
            true => last.left(),
            // Over the end of the first row.
            false => {
                let rows = self.last_rows.as_ref()?;
                field.left() + rows.width(self.spot(End::Start).0)
            }
        };
        let size = self.touch.menu_bounds.get().size;
        let area = placement::area(window);
        let above = top - px(MENU_GAP) - size.height;
        let fits = above >= area.top() + px(placement::MARGIN);
        let y = match fits {
            true => above,
            false => bottom + px(MENU_GAP),
        };
        let least = area.left() + px(placement::MARGIN);
        let most = (area.right() - px(placement::MARGIN) - size.width).max(least);
        let x = ((first.left() + right.max(first.left()) - size.width) / 2.).clamp(least, most);
        if open {
            self.touch.offer = Offer {
                // A password is never copied.
                selected: selected && !self.secret,
                all: !selected && !self.content.is_empty(),
                place: point(x, y),
                above: fits,
            };
        }
        let offer = self.touch.offer;

        let button = |id: &'static str, label: &'static str| {
            Button::new(id).flat().size(ButtonSize::Small).touch(true).tab_stop(false).label(label)
        };
        let on = |act: fn(&mut TextInput, &mut Window, &mut Context<'_, TextInput>)| {
            let field = cx.entity().downgrade();
            move |_: &skaera::ClickEvent, window: &mut Window, cx: &mut App| {
                field
                    .update(cx, |field, cx| {
                        field.touch.menu = false;
                        act(field, window, cx);
                        cx.notify();
                    })
                    .ok();
            }
        };
        let cut = button("text-cut", "Cut").on_click(on(|field, window, cx| field.cut(&Cut, window, cx)));
        let copy = button("text-copy", "Copy").on_click(on(|field, window, cx| field.copy(&Copy, window, cx)));
        let paste =
            button("text-paste", "Paste").on_click(on(|field, window, cx| field.paste(&Paste, window, cx)));
        let all = button("text-select-all", "Select all").on_click(on(|field, _, cx| {
            field.select_all(cx);
            (field.touch.by_touch, field.touch.menu) = (true, true);
        }));
        let measured = self.touch.menu_bounds.clone();
        let panel = on_surface(div(), &style, false)
            .id("text-menu")
            .debug_selector(|| "text-menu".into())
            .role(skaera::Role::Toolbar)
            .aria_label("Selected text")
            .occlude()
            .relative()
            .flex()
            .p(px(MENU_PADDING))
            .rounded(px(crate::style::radius::STRIP))
            .text_color(style.text)
            .font_family(style.font.clone())
            .line_height(crate::style::text::BODY.line_px())
            .child(
                canvas(
                    move |bounds, window, _| {
                        if measured.get().size != bounds.size {
                            motion::next_frame(window);
                        }
                        measured.set(bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .when(offer.selected, |menu| {
                menu.child(cut.build(&style).debug_selector(|| "text-cut".into()))
                    .child(copy.build(&style))
            })
            .when(offer.all, |menu| {
                menu.child(all.build(&style).debug_selector(|| "text-select-all".into()))
            })
            .child(paste.build(&style));
        let from = if offer.above { 1. } else { 0. };
        Some(
            skaera::deferred(
                skaera::anchored().position(offer.place).child(
                    Phase::new(t, !open)
                        .along(self.touch.track)
                        .sprouting(point(0.5, from), panel),
                ),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
