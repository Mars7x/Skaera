//! Where the keyboard's focus goes: with the keys nothing on the page took
//! (the arrows, Tab, Page Up and Page Down, Home and End), and when what had
//! it goes away.
//!
//! - An arrow moves to the nearest stop that way (`input/spatial.rs`). Where
//!   the page holds only text that way, it scrolls instead.
//! - Page Up and Page Down scroll the page and keep the focus at the same
//!   height; Home and End go to its ends.
//! - A control that goes, or a dialog that closes, leaves the focus where a
//!   person would look for it: on what took the control's place, or on what
//!   opened the dialog.

use smallvec::SmallVec;
use std::rc::Rc;

use super::Window;
use crate::input::tab_stop::ScrollPane;
use crate::{
    App, Bounds, FocusArrival, FocusDirection, FocusHandle, FocusId, Keystroke, Pixels, Point, StopPlace, point,
    px,
};

/// How far an arrow scrolls a page with only text that way, at most.
const TEXT_STEP: Pixels = px(120.);

/// How much of a view Page Down moves by: a little of it stays, to read on
/// from.
const PAGE: f32 = 0.9;

/// Something over the page that takes the keyboard while it's open, and
/// where the focus goes back to: what had it, then what had it before the
/// menu that was chosen from.
#[derive(Debug)]
pub(crate) struct FocusKeeper {
    area: FocusId,
    openers: SmallVec<[(FocusId, Option<StopPlace>); 2]>,
}

/// A press of a key, and what had the focus as it went down.
#[derive(Debug)]
pub(crate) struct KeyPress {
    key: String,
    focus: Option<FocusId>,
}

impl Window {
    /// Gives the focus back when `area` closes: a dialog or a popover, whose
    /// focus handle this is, calls it as it's drawn. The first time notes
    /// what had the focus. Once `area` is no longer drawn (or is only fading
    /// away, `Window::with_inert`), and the app gave the focus to nothing
    /// else, that has it again.
    pub fn return_focus_after(&mut self, area: &FocusHandle) {
        if self.is_inert() || self.focus_keepers.iter().any(|keeper| keeper.area == area.id) {
            return;
        }
        // What had the focus in the last frame: the app has often moved it
        // to `area` by now, or into it. If it's on something else that was
        // there, that was pressed since, to open this.
        let path = self.rendered_frame.focus_path();
        let drawn = |focus: &FocusId| {
            let tree = &self.rendered_frame.dispatch_tree;
            tree.focusable_node_id(*focus).is_some()
        };
        let mut openers = SmallVec::new();
        let opener = self.focus.filter(drawn).or(path.last().copied());
        if let Some(opener) = opener.filter(|&opener| opener != area.id) {
            openers.push((opener, self.rendered_frame.tab_stops.place(&opener)));
        }
        // Chosen from a menu, which has closed by the time this does: then
        // what opened the menu.
        if let Some(around) = self
            .focus_keepers
            .iter()
            .rev()
            .find(|keeper| path.contains(&keeper.area))
        {
            openers.extend(around.openers.iter().copied());
        }
        self.focus_keepers.push(FocusKeeper {
            area: area.id,
            openers,
        });
    }

    /// Notes what `keystroke`, going down, was pressed on.
    pub(super) fn note_key_press(&mut self, keystroke: &Keystroke, held: bool) {
        self.heading_to_end = None;
        if !held {
            self.key_press = Some(KeyPress {
                key: keystroke.key.clone(),
                focus: self.focus,
            });
        }
    }

    /// Whether the key now let go went down on `focus`: Enter pressed on one
    /// control doesn't press another its press moved the focus to.
    pub(crate) fn key_pressed_on(&self, key: &str, focus: FocusId) -> bool {
        self.key_press
            .as_ref()
            .is_some_and(|press| press.key == key && press.focus == Some(focus))
    }

    /// After a frame: the focus goes back from what closed, or on from a
    /// control that went, and where it is now is noted for next time.
    /// Whether it moved.
    pub(super) fn settle_focus(&mut self, cx: &mut App) -> bool {
        // Parts painted from a recording don't list their stops.
        if self.recordings.painted > 0 {
            return false;
        }
        let drawn = |window: &Self, id: FocusId| {
            window.rendered_frame.tab_stops.has(&id)
        };
        let mut closed: SmallVec<[(FocusId, Option<StopPlace>); 2]> = SmallVec::new();
        let mut any_closed = false;
        let mut index = 0;
        while index < self.focus_keepers.len() {
            if drawn(self, self.focus_keepers[index].area) {
                index += 1;
            } else {
                // The lowest one's openers last: they're on the page.
                let keeper = self.focus_keepers.remove(index);
                closed.extend(keeper.openers);
                any_closed = true;
            }
        }
        // On its way to the end of a list: what had the focus may be out of
        // sight before that's there.
        if let Some((pane, down)) = self.heading_to_end {
            let stops = &self.rendered_frame.tab_stops;
            let room = stops.pane(pane).map(|pane| match down {
                true => pane.room_down(),
                false => pane.room_up(),
            });
            if room.is_some_and(|room| room >= px(1.)) {
                return false;
            }
            self.heading_to_end = None;
            let end = stops.end_of(down, |_, place| stops.in_pane(place, pane));
            // It's in sight there, so there's nothing to scroll to.
            if let Some(end) = end.filter(|end| Some(end.id) != self.focus) {
                self.focus(&end);
                self.focus_line = None;
                return true;
            }
        }
        let focus_drawn = self.focus.is_some_and(|focus| drawn(self, focus));
        if focus_drawn || !self.focus_enabled {
            if let Some(focus) = self.focus
                && let Some(place) = self.rendered_frame.tab_stops.place(&focus)
            {
                self.last_stop = Some((focus, place));
            }
            return false;
        }
        if any_closed {
            let back = closed
                .iter()
                .find(|(id, _)| drawn(self, *id))
                .and_then(|(id, _)| FocusHandle::for_id(*id, &cx.focus_handles));
            if let Some(back) = back {
                self.focus(&back);
                return true;
            }
            // It has gone meanwhile (the row a dialog deleted): on from
            // where it was.
            if let Some((id, place)) = closed
                .iter()
                .find_map(|(id, place)| place.map(|place| (*id, place)))
            {
                self.last_stop = Some((id, place));
                let next = self.stop_instead_of(place, true);
                if let Some(next) = &next {
                    self.focus(next);
                }
                return next.is_some();
            }
        }
        // A control that went from under the keyboard: Play that became
        // Stop, a row that was removed.
        if self.focus_by_keys
            && let Some((id, place)) = self.last_stop
            && self.focus == Some(id)
            && let Some(next) = self.stop_instead_of(place, false)
        {
            self.focus(&next);
            return true;
        }
        false
    }

    /// The control with the focus was dropped: what's still drawn around it
    /// has it, so a dialog whose pressed button went still takes Escape.
    pub(crate) fn focus_around_dropped(&mut self, cx: &App) {
        let tree = &self.rendered_frame.dispatch_tree;
        let around = self.drawn_focus_path.iter().rev().find_map(|&around| {
            tree.focusable_node_id(around)?;
            FocusHandle::for_id(around, &cx.focus_handles)
        });
        match around {
            Some(around) => self.focus(&around),
            None => self.blur(),
        }
    }

    /// The stop now where one that went was, at `place`: over at least half
    /// of the smaller of the two; or, `near`, the nearest in its section.
    fn stop_instead_of(&self, place: StopPlace, near: bool) -> Option<FocusHandle> {
        let stops = &self.rendered_frame.tab_stops;
        let area = |bounds: Bounds<Pixels>| {
            f32::from(bounds.size.width).max(0.) * f32::from(bounds.size.height).max(0.)
        };
        let over = stops
            .reachable()
            .filter(|(_, stop)| {
                stop.section == place.section
                    && stop.area.map(|(id, _)| id) == place.area.map(|(id, _)| id)
            })
            .map(|(handle, stop)| {
                let shared = area(stop.bounds.intersect(&place.bounds));
                (handle, shared / area(stop.bounds).min(area(place.bounds)).max(1.))
            })
            .filter(|(_, shared)| *shared >= 0.5)
            .max_by(|(_, a), (_, b)| a.total_cmp(b))
            .map(|(handle, _)| handle.clone());
        over.or_else(|| near.then(|| stops.nearest(place, |_| true))?)
    }

    /// Moves the focus to the nearest stop toward `direction`, among those in
    /// `area` if there's one. From something with no place of its own on the
    /// page, to where it was last, or the first.
    pub(super) fn step_toward(
        &mut self,
        direction: FocusDirection,
        area: Option<&FocusHandle>,
    ) -> bool {
        if !self.focus_enabled {
            return false;
        }
        let stops = &self.rendered_frame.tab_stops;
        let line = match self.focus_line {
            Some((focus, vertical, at))
                if Some(focus) == self.focus && vertical == direction.vertical() =>
            {
                Some(at)
            }
            _ => None,
        };
        let own = area.map(|area| area.id);
        let from = self.focus.filter(|focus| Some(*focus) != own);
        let inside = |stop: &FocusHandle| {
            area.is_none_or(|area| stop.id != area.id && area.contains(stop, self))
        };
        // Straight back the way it came: to what it left, if that's in sight.
        // Not from what holds many items, which may be on another since.
        let back = self
            .focus_back
            .filter(|(at, way, _)| {
                Some(*at) == from && *way == direction && stops.part(at).is_none()
            })
            .and_then(|(_, _, to)| {
                stops.reachable().find(|(stop, place)| {
                    stop.id == to
                        && inside(stop)
                        && place
                            .area
                            .is_none_or(|(_, view)| place.bounds.intersects(&view))
                })
            })
            .map(|(stop, _)| stop.clone());
        let next = back.or_else(|| match from {
            // The window or a page itself has it: into it.
            Some(focus) if stops.holds_stops(&focus, |stop| focus.contains(stop.id, self)) => {
                let within =
                    |stop: &FocusHandle| inside(stop) && focus.contains(stop.id, self);
                self.last_stop
                    .filter(|(id, place)| {
                        *id != focus
                            && focus.contains(*id, self)
                            && stops.place(id).is_some()
                            && place.section.is_some()
                    })
                    .and_then(|(_, place)| stops.nearest(place, within))
                    .or_else(|| stops.toward(None, direction, None, within))
            }
            // What had it has gone: on from where that was.
            Some(focus) if stops.place(&focus).is_none() => self
                .last_stop
                .and_then(|(_, place)| stops.nearest(place, inside))
                .or_else(|| stops.toward(None, direction, None, inside)),
            _ => stops.toward(from.as_ref(), direction, line, inside),
        });
        let Some(handle) = next else {
            return false;
        };
        self.focus_by_arrow(&handle, direction);
        true
    }

    /// Moves the focus to `handle` as an arrow toward `direction` does, for
    /// an app that says itself where one goes: moves on from there keep to
    /// the line it came along, and what holds many items hears where from
    /// ([`Window::take_focus_arrival`]).
    pub fn focus_by_arrow(&mut self, handle: &FocusHandle, direction: FocusDirection) {
        if !self.focus_enabled {
            return;
        }
        let line = self
            .focus_line
            .filter(|(focus, vertical, _)| {
                Some(*focus) == self.focus && *vertical == direction.vertical()
            })
            .map(|(_, _, at)| at);
        self.remember_section();
        let stops = &self.rendered_frame.tab_stops;
        let line = line.or_else(|| {
            let centre = stops.origin(self.focus.as_ref()?)?.bounds.center();
            Some(if direction.vertical() {
                centre.x
            } else {
                centre.y
            })
        });
        let from = self.focus.and_then(|focus| stops.origin(&focus));
        // Not out of a bar into what's in it: on from there is the next in it.
        let apart = stops.origin(&handle.id).zip(from).is_some_and(|(to, from)| {
            !to.bounds.intersects(&from.bounds)
        });
        self.focus_back = self
            .focus
            .filter(|_| apart)
            .map(|left| (handle.id, direction.opposite(), left));
        self.focus(handle);
        self.reveal_focus = true;
        self.focus_line = line.map(|at| (handle.id, direction.vertical(), at));
        self.focus_arrival = from.map(|from| {
            let arrival = FocusArrival {
                direction,
                from: from.bounds,
                line,
            };
            (handle.id, arrival)
        });
    }

    /// Notes the item at `bounds` as the one the keyboard is on, of those
    /// `focus` holds: a grid or list with one focus handle for all its items
    /// calls it as it paints that item. An arrow that leaves goes on from
    /// there, rather than from the middle of them all.
    pub fn note_focused_item(&mut self, focus: &FocusHandle, bounds: Bounds<Pixels>) {
        if self.is_inert() || self.focus != Some(focus.id) {
            return;
        }
        // On another item since: the arrows keep to that one's line.
        let before = self.rendered_frame.tab_stops.part(&focus.id);
        if before.is_some_and(|before| before != bounds) {
            self.focus_line = None;
        }
        self.next_frame.tab_stops.insert_part(focus.id, bounds);
    }

    /// How an arrow just brought the focus to `focus`, once: for what holds
    /// many items under it to go to the one the arrow leads to
    /// ([`FocusArrival::nearest`]). None where it came another way (Tab, a
    /// press, the app), which finds the item it was on last.
    pub fn take_focus_arrival(&mut self, focus: &FocusHandle) -> Option<FocusArrival> {
        let (id, _) = self.focus_arrival?;
        if id != focus.id {
            return None;
        }
        self.focus_arrival.take().map(|(_, arrival)| arrival)
    }

    /// The arrow just pressed that had nowhere to go, once: nothing took it,
    /// moved or scrolled. Not one held down. The focus ring moves a little
    /// that way for it.
    pub fn take_focus_stopped(&mut self) -> Option<FocusDirection> {
        self.focus_stopped.take()
    }

    /// Says an arrow toward `direction` had nowhere to go, for what takes
    /// the arrows itself and stops at an end: the ring moves a little that
    /// way, as it does for an arrow nothing takes. Not for one held down.
    pub fn stop_focus(&mut self, direction: FocusDirection) {
        self.focus_stopped = Some(direction);
        self.refresh();
    }

    /// Takes a key nothing on the page did, moving the focus or scrolling;
    /// inside `area` only, if there's one. Whether it was one of ours.
    pub(super) fn move_focus_by_key(
        &mut self,
        keystroke: &Keystroke,
        held: bool,
        area: Option<&FocusHandle>,
        cx: &mut App,
    ) -> bool {
        let modifiers = keystroke.modifiers;
        if keystroke.key == "tab" && !modifiers.control && !modifiers.alt && !modifiers.platform {
            if area.is_some() {
                return false;
            }
            self.step_section(modifiers.shift);
            return true;
        }
        if modifiers.modified() {
            return false;
        }
        if let Some(direction) = FocusDirection::from_key(&keystroke.key) {
            let went = self.scroll_text_toward(direction, area, cx)
                || self.step_toward(direction, area)
                || self.scroll_page_toward(direction, area, cx);
            if !went && !held {
                self.stop_focus(direction);
            }
            return went || area.is_some();
        }
        let (down, to_end) = match keystroke.key.as_str() {
            "pageup" => (false, false),
            "pagedown" => (true, false),
            "home" => (false, true),
            "end" => (true, true),
            _ => return false,
        };
        self.page(down, to_end, area, cx)
    }

    /// The scroll area up and down the focus is in, outward past any that
    /// only go across.
    fn pane_of_focus(&self) -> Option<ScrollPane> {
        let stops = &self.rendered_frame.tab_stops;
        let mut id = stops.place(self.focus.as_ref()?)?.area?.0;
        loop {
            let pane = stops.pane(id)?;
            if pane.room_down() > px(0.) || pane.room_up() > px(0.) {
                return Some(pane.clone());
            }
            id = pane.parent?;
        }
    }

    /// The largest scroll area with somewhere to go, in `area` if there's
    /// one: the page.
    fn main_pane(&self, area: Option<&FocusHandle>) -> Option<ScrollPane> {
        let stops = &self.rendered_frame.tab_stops;
        let within = match area {
            Some(area) => Some(stops.place(&area.id)?.bounds),
            None => None,
        };
        let size = |pane: &ScrollPane| {
            let shown = pane.bounds.intersect(&pane.clip);
            f32::from(shown.size.width).max(0.) * f32::from(shown.size.height).max(0.)
        };
        stops
            .panes()
            .filter(|pane| pane.room_down() > px(0.) || pane.room_up() > px(0.))
            .filter(|pane| within.is_none_or(|within| within.contains(&pane.bounds.center())))
            .filter(|pane| size(pane) > 0.)
            .max_by(|a, b| size(a).total_cmp(&size(b)))
            .cloned()
    }

    /// Scrolls the page the focus is in when only text is left that way in
    /// it, or for more than a view, rather than leaving it unread. What's
    /// left being a sliver, it's shown and the arrow goes on.
    fn scroll_text_toward(
        &mut self,
        direction: FocusDirection,
        area: Option<&FocusHandle>,
        cx: &mut App,
    ) -> bool {
        if !direction.vertical() {
            return false;
        }
        let Some(pane) = self.pane_of_focus() else {
            return false;
        };
        let down = direction == FocusDirection::Down;
        let room = if down { pane.room_down() } else { pane.room_up() };
        if room <= px(0.) {
            return false;
        }
        let stops = &self.rendered_frame.tab_stops;
        let next = stops.toward(self.focus.as_ref(), direction, None, |stop| {
            area.is_none_or(|area| area.contains(stop, self))
                && stops
                    .place(&stop.id)
                    .is_some_and(|place| stops.in_pane(&place, pane.id))
        });
        let view = pane.bounds;
        if let Some(place) = next.and_then(|next| stops.place(&next.id)) {
            let beyond = if down {
                place.bounds.top() - view.bottom()
            } else {
                view.top() - place.bounds.bottom()
            };
            if beyond <= view.size.height / 2. {
                return false;
            }
        } else if room <= view.size.height / 4. {
            self.glide(&pane, if down { -room } else { room }, cx);
            return false;
        }
        let by = room.min(TEXT_STEP).min(view.size.height / 2.);
        self.glide(&pane, if down { -by } else { by }, cx);
        true
    }

    /// Scrolls a page only to read, from the header over it. Not from beside
    /// it (a sidebar), nor one with anything on it to go to, or that's what
    /// one stop goes through (a grid of files, with one focus for them all):
    /// the arrows go through that, and at the end of their way stop. Nor one
    /// already at its end that way.
    fn scroll_page_toward(
        &mut self,
        direction: FocusDirection,
        area: Option<&FocusHandle>,
        cx: &mut App,
    ) -> bool {
        if !direction.vertical() || self.pane_of_focus().is_some() {
            return false;
        }
        let Some(pane) = self.main_pane(area) else {
            return false;
        };
        let stops = &self.rendered_frame.tab_stops;
        let place = self.focus.and_then(|focus| stops.place(&focus));
        let beside = place.is_some_and(|place| {
            place.bounds.right() <= pane.bounds.left() || place.bounds.left() >= pane.bounds.right()
        });
        let middle = pane.bounds.intersect(&pane.clip).center();
        let goes_through =
            |stop: &StopPlace| stops.in_pane(stop, pane.id) || stop.bounds.contains(&middle);
        if beside || stops.reachable().any(|(_, stop)| goes_through(&stop)) {
            return false;
        }
        let down = direction == FocusDirection::Down;
        let room = if down { pane.room_down() } else { pane.room_up() };
        if room <= px(0.) {
            return false;
        }
        let by = TEXT_STEP.min(pane.bounds.size.height / 2.).min(room);
        self.glide(&pane, if down { -by } else { by }, cx);
        true
    }

    /// Page Up and Page Down, Home and End: scrolls the page the focus is in
    /// (or the window's largest) and moves the focus with it, unless it's in
    /// a text field.
    fn page(
        &mut self,
        down: bool,
        to_end: bool,
        area: Option<&FocusHandle>,
        cx: &mut App,
    ) -> bool {
        let own = self.pane_of_focus();
        let in_page = own.is_some();
        let pane = own.or_else(|| self.main_pane(area));
        let typing = self.platform_window.take_input_handler();
        let in_field = typing.is_some();
        if let Some(typing) = typing {
            self.platform_window.set_input_handler(typing);
        }
        let Some(pane) = pane else {
            // Nothing scrolls: to the first or last of the section.
            if in_field || !to_end || !self.focus_enabled {
                return false;
            }
            let stops = &self.rendered_frame.tab_stops;
            let Some(here) = self.focus.and_then(|focus| stops.place(&focus)) else {
                return false;
            };
            let end = stops.end_of(down, |stop, place| {
                place.section == here.section && area.is_none_or(|area| area.contains(stop, self))
            });
            return self.move_to(end);
        };
        let view = pane.bounds;
        let room = if down { pane.room_down() } else { pane.room_up() };
        let by = if to_end {
            room
        } else {
            room.min(view.size.height * PAGE)
        };
        let shift = if down { -by } else { by };
        let stops = &self.rendered_frame.tab_stops;
        let next = if in_field || !in_page {
            None
        } else if to_end || by <= px(0.) {
            stops.end_of(down, |stop, place| {
                stops.in_pane(place, pane.id) && area.is_none_or(|area| area.contains(stop, self))
            })
        } else {
            // What will be where the focus is now.
            let here = self
                .focus
                .and_then(|focus| stops.place(&focus))
                .map(|place| place.bounds.center())
                .filter(|at| view.contains(at))
                .unwrap_or(view.center());
            let then = Bounds::new(
                point(view.left(), view.top() - shift),
                view.size,
            );
            stops
                .reachable()
                .filter(|(_, place)| stops.in_pane(place, pane.id))
                .filter(|(_, place)| then.contains(&place.bounds.center()))
                .map(|(stop, place)| {
                    let to = place.bounds.center() - point(px(0.), -shift) - here;
                    (stop, f32::from(to.y).abs() * 2. + f32::from(to.x).abs())
                })
                .min_by(|(_, a), (_, b)| a.total_cmp(b))
                .map(|(stop, _)| stop.clone())
        };
        self.glide(&pane, shift, cx);
        let moved = next.is_some_and(|next| {
            self.remember_section();
            self.focus(&next);
            self.focus_line = None;
            if to_end && by > px(0.) {
                self.heading_to_end = Some((pane.id, down));
            }
            true
        });
        moved || by > px(0.) || in_page
    }

    /// A scroll area begins painting: what's in it can be scrolled into
    /// view by the keyboard, and it by the keys that page.
    pub(crate) fn enter_scroll_area(
        &mut self,
        bounds: Bounds<Pixels>,
        offset: &Rc<std::cell::RefCell<Point<Pixels>>>,
        motion: Option<&Rc<std::cell::RefCell<crate::element::wheel_motion::WheelMotion>>>,
        most: crate::Size<Pixels>,
    ) {
        let area = super::ScrollArea {
            bounds,
            scroll: Scrolling {
                offset: offset.clone(),
                motion: motion.cloned(),
            },
            most,
        };
        if !self.is_inert() {
            let pane = ScrollPane {
                id: area.id(),
                parent: self.scroll_areas.last().map(|around| around.id()),
                bounds,
                clip: self.content_mask().bounds,
                scroll: area.scroll.clone(),
                most: most.height,
            };
            self.next_frame.tab_stops.insert_pane(pane);
        }
        self.scroll_areas.push(area);
    }

    fn move_to(&mut self, stop: Option<FocusHandle>) -> bool {
        let Some(stop) = stop else {
            return false;
        };
        self.remember_section();
        self.focus(&stop);
        self.reveal_focus = true;
        self.focus_line = None;
        true
    }

    /// Moves `pane`'s contents by `by` down the window, gliding there as the
    /// wheel does.
    fn glide(&mut self, pane: &ScrollPane, by: Pixels, cx: &App) {
        if by == px(0.) {
            return;
        }
        glide(&pane.scroll, point(px(0.), by), cx);
        self.refresh();
    }
}

/// A scroll area's offset, and the glide the wheel gives it.
#[derive(Clone)]
pub(crate) struct Scrolling {
    pub offset: Rc<std::cell::RefCell<Point<Pixels>>>,
    pub motion: Option<Rc<std::cell::RefCell<crate::element::wheel_motion::WheelMotion>>>,
}

impl std::fmt::Debug for Scrolling {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Scrolling").field(&self.offset).finish()
    }
}

/// Scrolls by `by`, over the next frames where animations are on; the frame
/// after keeps it within the contents.
pub(crate) fn glide(scroll: &Scrolling, by: Point<Pixels>, cx: &App) {
    let now = match &scroll.motion {
        Some(motion) if cx.animations_enabled() => {
            motion.borrow_mut().input(by, crate::clock::now())
        }
        _ => by,
    };
    let mut offset = scroll.offset.borrow_mut();
    offset.x += now.x;
    offset.y += now.y;
}
