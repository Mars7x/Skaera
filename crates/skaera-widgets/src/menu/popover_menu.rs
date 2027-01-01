//! A menu in a popover: built from a [`Menu`] model, drawn in the window
//! ([`PopoverMenu`]) or, for a context menu, in a native popup the compositor
//! places ([`PopoverMenu::open_popup`], [`MenuPopup`]).
//!
//! Rows are pills 34 points tall (44 to touch): an icon, a tick or a radio's
//! dot in a column at their start, the label (bold for the default action,
//! red for a destructive one), a quieter detail, and the shortcut as key
//! caps or a submenu's arrow at their end. The row under the pointer or
//! the keyboard is filled grey, in place. A menu opened under a pointer
//! that hasn't moved lights nothing until it moves, so a menu that opens
//! with a row under a still pointer doesn't seem to choose it.
//!
//! Screen readers hear a menu named by its `label`, of menu items (check
//! and radio items saying whether they're on), each with its place in the
//! menu, its shortcut, and whether it opens a submenu or is disabled. The
//! keyboard: Up and Down (going round, passing disabled items), Home and
//! End, typing an item's first letters, Enter and Space to choose, Right
//! to open a submenu and Left to go back from one, Escape and Tab to close.
//! The row the keyboard is on has the focus ring.
//!
//! It's solid whatever it's over, a step above the page.

use super::model::{Activate, ItemKind, Menu, MenuItem, Row, end, level_rows, step, type_ahead};
use super::placement::{self, Align};
use super::{Anchor, PADDING, RADIUS, on_surface, outside_closes};
use crate::collections::{REVEAL_ROOM, ScrollBar, Scrolled as _, reveal};
use crate::icons::icon;
use crate::motion::{self, Phase, Track};
use crate::shortcut_label::{self, ShortcutLabel};
use crate::style::{Style, text};
use skaera::prelude::*;
use skaera::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, Div, Entity, FocusHandle, Font, FontWeight,
    Haptic,
    KeyDownEvent, ObjectFit, Pixels, Point, ScrollHandle, SharedString, Stateful, TextRun, Window,
    WindowBackgroundAppearance, WindowBounds, WindowDecorations, WindowHandle, WindowKind,
    WindowOptions, div, img, px,
};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How long a submenu takes to slide in, or the menu it came from back.
const SLIDE: f32 = motion::MOVE;
/// How long typed letters are kept, to go on with.
const TYPE_AHEAD: Duration = Duration::from_millis(1000);
/// How far the pointer moves before rows light under it.
const STILL: f32 = 2.;
/// A row's height, to a pointer and to touch.
fn row_height(touch: bool) -> f32 {
    if touch {
        44.
    } else {
        (text::BODY.line_px().to_f64() as f32 + 14.).max(34.)
    }
}
/// How much taller a row is with a subtitle under its label: the
/// subtitle's line and a little room above it.
fn subtitle_height() -> f32 {
    text::CAPTION.line_px().to_f64() as f32 + 2.
}
/// An item's row height, with its subtitle if it has one.
fn item_height(item: &MenuItem, touch: bool) -> f32 {
    row_height(touch) + item.subtitle.as_ref().map_or(0., |_| subtitle_height())
}
/// A separator's height, its line and the room either side.
const SEPARATOR: f32 = 11.;
/// A section heading's height.
fn heading_height() -> f32 {
    text::CAPTION.line_px().to_f64() as f32 + 10.
}
/// A row's padding at either side, and the gap between its parts.
pub(super) const ROW_PADDING: f32 = 12.;
/// How far in from its edge a menu's rows fade, with more past it.
const SHADE: f32 = 26.;
const ROW_GAP: f32 = 10.;
/// The column for icons, ticks and dots.
const INDICATOR: f32 = 16.;
/// A picture's corners there.
const PICTURE_RADIUS: f32 = 4.;
/// The narrowest and widest a menu is drawn.
const MIN_WIDTH: f32 = 200.;
const MAX_WIDTH: f32 = 420.;

/// Closes the menu, then does what was chosen, if anything.
type Finish = Rc<dyn Fn(Option<Activate>, &mut Window, &mut App)>;
type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// What a menu keeps between frames: where the keyboard and pointer are,
/// the submenu it's in, and its fade.
pub(crate) struct MenuState {
    focus: FocusHandle,
    rows: Vec<FocusHandle>,
    /// The submenus open, each by its row in the menu above.
    path: Vec<usize>,
    highlight: Option<usize>,
    /// Whether the keyboard put the highlight where it is: then it has the
    /// focus ring.
    keyboard: bool,
    typed: String,
    typed_at: Option<Instant>,
    /// Where the pointer was first seen over the menu, and whether it has
    /// moved since.
    pointer: Option<Point<Pixels>>,
    moved: bool,
    /// A submenu sliding in (forward) or its menu coming back, since when.
    slide: Option<(Instant, bool)>,
    header: super::HeaderMotion,
    track: Track,
    open: bool,
    /// What had the focus before the menu opened, given back as it closes.
    restore: Option<FocusHandle>,
    scroll: ScrollHandle,
    /// Its scroll bar, where the menu is taller than the screen leaves it.
    bar: ScrollBar,
    /// Where each row of the level drawn starts and ends, down the rows'
    /// area.
    extents: Vec<(f32, f32)>,
    /// A row to have in view as its level is first drawn: before that, it
    /// isn't known where it is.
    showing: Option<usize>,
    /// Enter or Space went down in the menu: its release chooses. A
    /// release whose press opened the menu (an app's key handler) doesn't.
    armed: bool,
}

impl MenuState {
    pub(crate) fn new(cx: &mut App) -> Self {
        super::bind_escape(cx);
        MenuState {
            focus: cx.focus_handle(),
            rows: Vec::new(),
            path: Vec::new(),
            highlight: None,
            keyboard: false,
            typed: String::new(),
            typed_at: None,
            pointer: None,
            moved: false,
            slide: None,
            header: super::HeaderMotion::new(),
            track: Track::new(motion::SNAP, motion::EXIT, 0.),
            open: false,
            restore: None,
            scroll: ScrollHandle::new(),
            bar: ScrollBar::default(),
            extents: Vec::new(),
            showing: None,
            armed: false,
        }
    }

    /// Opened afresh: at the menu's top, nothing lit, unless it was opened
    /// from the keyboard, when its chosen item (or first) has the focus.
    /// The focus to take, after this frame.
    fn opened(&mut self, menu: &Menu, keyboard: bool, cx: &mut App) -> FocusHandle {
        self.path.clear();
        self.typed.clear();
        self.armed = false;
        self.pointer = None;
        self.moved = false;
        self.slide = None;
        self.keyboard = keyboard;
        self.highlight = None;
        if keyboard {
            let rows = level_rows(menu, None);
            // A menu of choices, one chosen (a sort order), opens on the
            // chosen one; any other on its first item.
            let chooser = rows.iter().all(|row| match row {
                Row::Item(item, _) => matches!(item.kind, ItemKind::Radio(_)),
                _ => true,
            });
            self.highlight = rows
                .iter()
                .position(|row| {
                    chooser
                        && matches!(row, Row::Item(item, _) if item.kind.is_on() && !item.disabled)
                })
                .or_else(|| end(&rows, false));
        }
        self.fresh_level(self.highlight);
        match self.highlight {
            Some(at) => self.row_focus(at, cx),
            None => self.focus.clone(),
        }
    }

    /// Another level is shown, from its top or as far down as row `at`,
    /// with its scroll bar seen for a moment if it has one.
    fn fresh_level(&mut self, at: Option<usize>) {
        self.scroll.set_offset(Point::default());
        self.extents.clear();
        self.showing = at;
        self.bar.flash();
    }

    /// Where the level's `rows` are, as it's drawn. The first the keyboard
    /// goes to takes in a heading above it, and the last a disabled item
    /// below, or they'd stay out of view.
    fn lay_out(&mut self, rows: &[Row<'_>], touch: bool) {
        let mut top = PADDING;
        self.extents = rows
            .iter()
            .map(|row| {
                let height = height_of(row, touch);
                let row = (top, top + height);
                top += height;
                row
            })
            .collect();
        if let Some(first) = end(rows, false) {
            self.extents[first].0 = 0.;
        }
        if let Some(last) = end(rows, true) {
            self.extents[last].1 = top + PADDING;
        }
        if let Some(&(top, bottom)) = self.showing.take().and_then(|at| self.extents.get(at))
        {
            // As little as shows it. The room there is and how far this
            // level scrolls aren't known until it's laid out, when the
            // offset is held to them.
            let room = self.scroll.viewport();
            let down = (bottom + REVEAL_ROOM - room).min(top - REVEAL_ROOM).max(0.);
            self.scroll.set_offset(skaera::point(px(0.), px(-down)));
        }
    }

    fn row_focus(&mut self, at: usize, cx: &mut App) -> FocusHandle {
        while self.rows.len() <= at {
            self.rows.push(cx.focus_handle().tab_stop(false));
        }
        self.rows[at].clone()
    }

    /// The level shown, and the item that opened it; the menu's top if the
    /// path no longer leads anywhere (the menu changed).
    fn level<'a>(&mut self, menu: &'a Menu) -> (&'a Menu, Option<&'a MenuItem>) {
        match menu.level(&self.path) {
            Some(level) => level,
            None => {
                self.path.clear();
                self.highlight = None;
                (menu, None)
            }
        }
    }

    /// Lights row `at` (or none), for the keyboard or the pointer, and
    /// gives it the focus.
    fn light(&mut self, at: Option<usize>, keyboard: bool, window: &mut Window, cx: &mut App) {
        self.highlight = at;
        self.keyboard = keyboard;
        let focus = match at {
            Some(at) => {
                if keyboard && let Some(&(top, bottom)) = self.extents.get(at) {
                    reveal(&self.scroll, top, bottom);
                }
                self.row_focus(at, cx)
            }
            None => self.focus.clone(),
        };
        window.focus(&focus);
    }

    /// Opens the submenu at row `at` of the level shown.
    fn enter(&mut self, menu: &Menu, at: usize, keyboard: bool, window: &mut Window, cx: &mut App) {
        let offset = if self.path.is_empty() { 0 } else { 2 };
        self.path.push(at - offset);
        let (level, opener) = self.level(menu);
        let rows = level_rows(level, opener);
        // The first of its own items, past the Back row.
        let first = step(&rows, Some(1), true);
        self.slide = motion::animate(cx).then(|| (motion::now(), true));
        self.fresh_level(first);
        self.light(first, keyboard, window, cx);
    }

    /// Back from a submenu to the menu it came from, on the row that
    /// opened it.
    fn back(&mut self, keyboard: bool, window: &mut Window, cx: &mut App) {
        let Some(at) = self.path.pop() else {
            return;
        };
        let offset = if self.path.is_empty() { 0 } else { 2 };
        self.slide = motion::animate(cx).then(|| (motion::now(), false));
        self.fresh_level(Some(at + offset));
        self.light(Some(at + offset), keyboard, window, cx);
    }

    /// The pointer is at `position`: whether it has moved since the menu
    /// opened, so rows light under it.
    fn pointer_at(&mut self, position: Point<Pixels>) -> bool {
        if self.moved {
            return true;
        }
        match self.pointer {
            None => self.pointer = Some(position),
            Some(at) => {
                let d = position - at;
                if d.x.abs().max(d.y.abs()) > px(STILL) {
                    self.moved = true;
                }
            }
        }
        self.moved
    }

    /// The level's slide: how far it has come (eased, 0 to 1), which way,
    /// and whether it's still moving.
    fn slide(&mut self) -> (f32, bool, bool) {
        match self.slide {
            Some((since, forward)) => {
                let (t, moving) = motion::progress(since, SLIDE);
                if !moving {
                    self.slide = None;
                }
                (t, forward, moving)
            }
            None => (1., true, false),
        }
    }
}

/// What a row does when chosen: a submenu opens, Back goes back, an item
/// closes the menu and does what it does.
fn choose(
    menu: &Menu,
    state: &Entity<MenuState>,
    at: usize,
    keyboard: bool,
    finish: &Finish,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(activate) = step_into(menu, state, at, keyboard, window, cx) {
        finish(activate, window, cx);
    }
}

/// Row `at` chosen: a submenu opens, or Back goes back, and `None` comes
/// back; an item gives what it does, for the menu to close and do.
fn step_into(
    menu: &Menu,
    state: &Entity<MenuState>,
    at: usize,
    keyboard: bool,
    window: &mut Window,
    cx: &mut App,
) -> Option<Option<Activate>> {
    enum Choice {
        Back,
        Enter,
        /// What it does, and whether that turns it on or off.
        Item(Option<Activate>, bool),
        Nothing,
    }
    let choice = state.update(cx, |state, _| {
        let (level, opener) = state.level(menu);
        match level_rows(level, opener).get(at) {
            Some(Row::Back(_)) => Choice::Back,
            Some(Row::Item(item, Some(_))) if !item.disabled => Choice::Enter,
            Some(Row::Item(item, None)) if !item.disabled => {
                let turns = matches!(item.kind, ItemKind::Check(_) | ItemKind::Radio(false));
                Choice::Item(item.on_activate.clone(), turns)
            }
            _ => Choice::Nothing,
        }
    });
    match choice {
        Choice::Back => state.update(cx, |state, cx| state.back(keyboard, window, cx)),
        Choice::Enter => state.update(cx, |state, cx| state.enter(menu, at, keyboard, window, cx)),
        Choice::Item(activate, turns) => {
            if turns {
                window.haptic(Haptic::Click);
            }
            return Some(activate);
        }
        Choice::Nothing => {}
    }
    None
}

/// A key pressed in the menu. Every unmodified key is the menu's.
fn key(
    menu: &Menu,
    state: &Entity<MenuState>,
    event: &KeyDownEvent,
    finish: &Finish,
    window: &mut Window,
    cx: &mut App,
) {
    let stroke = &event.keystroke;
    let modifiers = stroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform {
        return;
    }
    cx.stop_propagation();
    if stroke.key == "tab" {
        finish(None, window, cx);
        return;
    }
    let (rows_len, highlight, submenu_here, deeper) = state.update(cx, |state, _| {
        let highlight = state.highlight;
        let deeper = !state.path.is_empty();
        let (level, opener) = state.level(menu);
        let rows = level_rows(level, opener);
        let submenu_here = highlight
            .and_then(|at| rows.get(at))
            .is_some_and(|row| matches!(row, Row::Item(item, Some(_)) if !item.disabled));
        (rows.len(), highlight, submenu_here, deeper)
    });
    if rows_len == 0 {
        return;
    }
    let to = |state: &mut MenuState, find: &dyn Fn(&[Row<'_>], Option<usize>) -> Option<usize>| {
        let highlight = state.highlight;
        let (level, opener) = state.level(menu);
        find(&level_rows(level, opener), highlight)
    };
    let moved = match stroke.key.as_str() {
        "down" => state.update(cx, |state, _| to(state, &|rows, at| step(rows, at, true))),
        "up" => state.update(cx, |state, _| to(state, &|rows, at| step(rows, at, false))),
        "home" | "pageup" => state.update(cx, |state, _| to(state, &|rows, _| end(rows, false))),
        "end" | "pagedown" => state.update(cx, |state, _| to(state, &|rows, _| end(rows, true))),
        "right" if submenu_here => {
            if let Some(at) = highlight {
                choose(menu, state, at, true, finish, window, cx);
            }
            return;
        }
        "left" | "backspace" if deeper => {
            state.update(cx, |state, cx| state.back(true, window, cx));
            return;
        }
        // Chosen as they're let go, by the focused row's own click; with
        // no row lit, they light the first.
        "enter" | "space" if highlight.is_none() => {
            state.update(cx, |state, _| to(state, &|rows, _| end(rows, false)))
        }
        "enter" | "space" => {
            state.update(cx, |state, _| state.armed = true);
            return;
        }
        _ => {
            let Some(typed) = stroke.key_char.as_deref().filter(|c| {
                c.chars().count() == 1 && c.chars().all(|c| !c.is_control() && !c.is_whitespace())
            }) else {
                return;
            };
            let typed = typed.to_owned();
            state.update(cx, |state, _| {
                let now = motion::now();
                if state
                    .typed_at
                    .is_none_or(|at| now.saturating_duration_since(at) > TYPE_AHEAD)
                {
                    state.typed.clear();
                }
                state.typed_at = Some(now);
                state.typed.push_str(&typed);
                // One letter typed again and again steps through the items
                // it starts.
                let mut letters = state.typed.chars();
                let first = letters.next();
                let typed = if letters.all(|letter| Some(letter) == first) {
                    typed
                } else {
                    state.typed.clone()
                };
                to(state, &|rows, at| type_ahead(rows, at, &typed))
            })
        }
    };
    if let Some(at) = moved {
        state.update(cx, |state, cx| state.light(Some(at), true, window, cx));
    }
}

/// What a menu is drawn from, shared by the in-window menu and the native
/// popup.
#[derive(Clone)]
pub(crate) struct Config {
    pub(crate) id: SharedString,
    pub(crate) label: Option<SharedString>,
    pub(crate) menu: Rc<Menu>,
    pub(crate) touch: bool,
    pub(crate) min_width: f32,
}

/// How wide `text` is laid out in `size` and `weight`, in `style`'s face.
pub(crate) fn measure(
    text: &str,
    size: Pixels,
    weight: FontWeight,
    style: &Style,
    window: &Window,
) -> f32 {
    if text.is_empty() {
        return 0.;
    }
    let run = TextRun {
        len: text.len(),
        font: Font {
            weight,
            ..skaera::font(style.font.clone())
        },
        color: style.text,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line =
        window
            .text_system()
            .shape_line(SharedString::from(text.to_owned()), size, &[run], None);
    f32::from(line.width)
}

/// Whether any row of a level has something in the column at its start.
fn has_indicators(rows: &[Row<'_>]) -> bool {
    rows.iter().any(|row| match row {
        Row::Back(_) => true,
        Row::Item(item, _) => {
            item.icon.is_some() || item.picture.is_some() || item.kind != ItemKind::Plain
        }
        _ => false,
    })
}

/// The shortcut shown at an item's end: none where there are no keys to press it with.
fn shortcut_of<'a>(item: &'a MenuItem, window: &Window) -> Option<&'a SharedString> {
    item.shortcut.as_ref().filter(|_| !window.types_on_screen())
}

const FRAME: f32 = 2. * (ROW_PADDING + PADDING + 1.);

/// Measure the keys separately so a long shortcut never delays the label.
fn row_width(row: &Row<'_>, indicators: bool, style: &Style, window: &Window) -> (f32, f32) {
    let body = text::BODY.px();
    let caption = text::CAPTION.px();
    let start = if indicators { INDICATOR + ROW_GAP } else { 0. };
    let content = match row {
        Row::Back(item) => {
            start + measure(&item.label, body, FontWeight::SEMIBOLD, style, window)
        }
        Row::Heading(label) => {
            measure(label, caption, FontWeight::SEMIBOLD, style, window)
        }
        Row::Separator => 0.,
        Row::Item(item, sub) => {
            let weight = if item.default {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            };
            // The detail's box is always there, empty or
            // not, pushing what follows to the end: the gap
            // before it counts either way.
            // A subtitle sits under the label, so the
            // wider of the two counts.
            let label = measure(&item.label, body, weight, style, window);
            let subtitle = item.subtitle.as_ref().map_or(0., |subtitle| {
                measure(subtitle, caption, FontWeight::NORMAL, style, window)
            });
            start
                + label.max(subtitle)
                + ROW_GAP
                + item.detail.as_ref().map_or(0., |detail| {
                    measure(
                        detail,
                        text::SECONDARY.px(),
                        FontWeight::NORMAL,
                        style,
                        window,
                    )
                })
                + if sub.is_some() {
                    ROW_GAP + INDICATOR
                } else {
                    0.
                }
        }
    };
    let keys = match row {
        Row::Item(item, _) => shortcut_of(item, window).map_or(0., |shortcut| {
                    2. * ROW_GAP
                        + shortcut_label::width(shortcut, true, |key| {
                            measure(
                                key,
                                caption,
                                FontWeight::SEMIBOLD,
                                style,
                                window,
                            )
                        })
                }),
        _ => 0.,
    };
    (content, keys)
}

/// How wide the menu is: its widest row whole, at any level, so it keeps
/// its width as submenus slide in; within its least width and
/// [`MAX_WIDTH`].
pub(crate) fn width(config: &Config, style: &Style, window: &Window) -> f32 {
    let widest = config
        .menu
        .levels()
        .into_iter()
        .map(|(path, level)| {
            let opener = config.menu.level(&path).and_then(|(_, opener)| opener);
            let rows = level_rows(level, opener);
            let indicators = has_indicators(&rows);
            rows.iter()
                .map(|row| {
                    let (content, keys) = row_width(row, indicators, style, window);
                    content + keys
                })
                .fold(0., f32::max)
        })
        .fold(0., f32::max);
    // The rows' own padding, and the menu's room and outline either side.
    (FRAME + widest)
        .ceil()
        .clamp(config.min_width.min(MAX_WIDTH), MAX_WIDTH)
}

/// How tall a level of rows is, with the menu's room and outline.
fn level_height(rows: &[Row<'_>], touch: bool) -> f32 {
    rows.iter().map(|row| height_of(row, touch)).sum::<f32>() + 2. * (PADDING + 1.)
}

/// How tall a row is.
fn height_of(row: &Row<'_>, touch: bool) -> f32 {
    match row {
        Row::Separator => SEPARATOR,
        Row::Heading(_) => heading_height(),
        Row::Item(item, _) => item_height(item, touch),
        Row::Back(_) => row_height(touch),
    }
}

/// How tall the menu is at the level shown.
pub(crate) fn height(config: &Config, path: &[usize]) -> f32 {
    let (level, opener) = config.menu.level(path).unwrap_or((&config.menu, None));
    level_height(&level_rows(level, opener), config.touch)
}

/// Rows keep their final type size. Leave room for both ends of the
/// label, including the rounded corners, before fading the row in.
#[derive(Clone, Copy)]
struct Reveal {
    progress: f32,
    width: f32,
    missing_height: f32,
}

impl Reveal {
    fn opacity(self, index: usize, needed: f32, full: f32) -> f32 {
        let smooth = |x: f32| {
            let x = x.clamp(0., 1.);
            x * x * (3. - 2. * x)
        };
        let stagger = (index as f32 * 0.045).min(0.195);
        let time = smooth((self.progress - 0.59 - stagger) / 0.215);
        // The end padding leaves space for the seven point entrance.
        let fit = smooth((self.width - needed.min(full) + ROW_PADDING) / ROW_PADDING);
        time * fit
    }

    // A long label may need most of the final width. Later short labels
    // must never pass it, even when reversing mid-reveal.
    fn label(self, index: usize, needed: f32, full: f32, previous: f32) -> f32 {
        self.opacity(index, needed, full).min(previous)
    }

    fn shift(self, top: f32, span: f32, alpha: f32) -> Point<Pixels> {
        let fraction = (top / span.max(1.)).clamp(0., 1.);
        skaera::point(px(7. * (1. - alpha)), px(-fraction * self.missing_height))
    }
}

#[derive(Clone, Copy)]
struct HeaderLayout {
    width: f32,
    height: f32,
    reveal: Option<Reveal>,
}

/// The menu's panel: its rows in a column that scrolls, the keys, and the
/// pointer. `finish` closes it, doing what was chosen.
fn panel(
    header: Option<HeaderLayout>,
    config: &Config,
    state: &Entity<MenuState>,
    style: &Style,
    finish: Finish,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let menu = config.menu.clone();
    let (focus, highlight, keyboard, scroll, bar, slide, path_label) = state.update(cx, |state, _| {
        let slide = state.slide();
        let label = state.level(&menu).1.map(|opener| opener.label.clone());
        (
            state.focus.clone(),
            state.highlight,
            state.keyboard,
            state.scroll.clone(),
            state.bar.clone(),
            slide,
            label,
        )
    });
    let (eased, forward, sliding) = slide;
    if sliding {
        motion::next_frame(window);
    }
    let rows: Vec<AnyElement> = {
        let path = state.read(cx).path.clone();
        let (level, opener) = menu.level(&path).unwrap_or((&menu, None));
        let rows = level_rows(level, opener);
        state.update(cx, |state, _| {
            state.lay_out(&rows, config.touch)
        });
        let indicators = has_indicators(&rows);
        let items = rows
            .iter()
            .filter(|row| matches!(row, Row::Item(..)))
            .count();
        let mut position: usize = 0;
        let handles: Vec<FocusHandle> = (0..rows.len())
            .map(|at| state.update(cx, |state, cx| state.row_focus(at, cx)))
            .collect();
        let reveal = header.and_then(|h| h.reveal);
        let mut previous_alpha = 1.;
        let mut top = reveal.map_or(0., |_| f32::from(scroll.offset().y));
        rows.iter()
            .enumerate()
            .map(|(at, row)| {
                if matches!(row, Row::Item(..)) {
                    position += 1;
                }
                let lit = highlight == Some(at);
                let mut keys = Some((0., 1.));
                let mut movement = None;
                if let Some(layout) = header {
                    let (label, shortcut) = row_width(row, indicators, style, window);
                    let all = FRAME + label + shortcut;
                    if all.ceil() > layout.width {
                        keys = None;
                    }
                    if let Some(reveal) = reveal {
                        let height = height_of(row, config.touch);
                        let span = layout.height - 2. * (PADDING + 1.) - height;
                        let index = position.saturating_sub(1);
                        let alpha = reveal.label(index, FRAME + label, layout.width, previous_alpha);
                        previous_alpha = alpha;
                        let offset = reveal.shift(top, span, alpha);
                        movement = Some((offset, alpha));
                        if keys.is_some() {
                            keys = Some((
                                reveal.width - layout.width - f32::from(offset.x),
                                reveal.opacity(index, all, layout.width),
                            ));
                        }
                        top += height;
                    }
                }
                let drawn = draw_row(
                    config,
                    row,
                    at,
                    RowPlace {
                        position,
                        items,
                        lit,
                        ring: lit && keyboard,
                        indicators,
                        keys,
                        focus: handles[at].clone(),
                    },
                    state,
                    &finish,
                    style,
                    window,
                );
                if let Some((offset, alpha)) = movement {
                    motion::layer(drawn).shifted(offset).opacity(alpha).inert(alpha == 0.).into_any_element()
                } else {
                    drawn
                }
            })
            .collect()
    };
    let width_now = f32::from(window.viewport_size().width);
    let offset = (1. - eased) * width_now.min(MAX_WIDTH) * if forward { 1. } else { -1. };
    let label = path_label.or_else(|| config.label.clone());
    let keys_menu = menu.clone();
    let keys_state = state.clone();
    let (keys_finish, escape_finish) = (finish.clone(), finish.clone());
    let moves = state.clone();
    let part = |name: &str| SharedString::from(format!("{}-{name}", config.id));
    let shade = |name: &str, edge: skaera::ShadowEdge| {
        skaera::scroll_shadow(part(name), scroll.clone(), edge, style.surface)
            .absolute()
            .left_0()
            .right_0()
            .h(px(SHADE))
    };
    div()
        .id(config.id.clone())
        .debug_selector({
            let id = config.id.clone();
            move || id.to_string()
        })
        .role(skaera::Role::Menu)
        .when_some(label, |menu, label| menu.aria_label(label))
        .track_focus(&focus)
        .key_context(super::MENU_CONTEXT)
        .on_action(move |_: &super::CloseMenu, window, cx| escape_finish(None, window, cx))
        .occlude()
        .overflow_hidden()
        .flex()
        .flex_col()
        .rounded(px(RADIUS))
        .text_size(text::BODY.px())
        .line_height(text::BODY.line_px())
        .font_weight(FontWeight::MEDIUM)
        .text_color(style.text)
        .on_key_down(move |event, window, cx| {
            key(&keys_menu, &keys_state, event, &keys_finish, window, cx)
        })
        .on_mouse_move(move |event, _, cx| {
            moves.update(cx, |state, _| {
                state.pointer_at(event.position);
            });
        })
        .child(
            div()
                .relative()
                .left(px(offset))
                .opacity(eased)
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id(SharedString::from(format!("{}-rows", config.id)))
                        .track_scroll(&scroll)
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        // Scrolls with the rows, which go on to the menu's
                        // edge: round them, it cut them short of it.
                        .p(px(PADDING))
                        .children(rows),
                ),
        )
        // The rows fade into the menu where there are more past its edge.
        .child(shade("more-above", skaera::ShadowEdge::Top).top_0())
        .child(shade("more-below", skaera::ShadowEdge::Bottom).bottom_0())
        .children(bar.overlay(scroll, part("scrollbar"), style))
}

/// Where a row stands among its level's.
struct RowPlace {
    keys: Option<(f32, f32)>,
    position: usize,
    items: usize,
    lit: bool,
    ring: bool,
    indicators: bool,
    focus: FocusHandle,
}

/// One row, drawn and wired.
#[allow(clippy::too_many_arguments)]
fn draw_row(
    config: &Config,
    row: &Row<'_>,
    at: usize,
    place: RowPlace,
    state: &Entity<MenuState>,
    finish: &Finish,
    style: &Style,
    window: &Window,
) -> AnyElement {
    let height = match row {
        Row::Item(item, _) => item_height(item, config.touch),
        _ => row_height(config.touch),
    };
    match row {
        Row::Separator => div()
            .flex_none()
            .h(px(SEPARATOR))
            .px(px(10.))
            .flex()
            .items_center()
            .child(div().h(px(1.)).w_full().bg(style.border))
            .into_any_element(),
        Row::Heading(label) => div()
            .id(SharedString::from(format!("{}-heading-{at}", config.id)))
            .role(skaera::Role::Label)
            .aria_label(label.clone())
            .flex_none()
            .h(px(heading_height()))
            .px(px(ROW_PADDING))
            .pt(px(6.))
            .text_size(text::CAPTION.px())
            .line_height(text::CAPTION.line_px())
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(style.muted)
            .child(label.clone())
            .into_any_element(),
        Row::Back(opener) | Row::Item(opener, _) => {
            let back = matches!(row, Row::Back(_));
            let item = *opener;
            let submenu = matches!(row, Row::Item(_, Some(_)));
            let key = if back {
                format!("{}-back", config.id)
            } else {
                format!("{}-{}", config.id, item.id)
            };
            let selector = key.clone();
            let fill_id = format!("{key}-fill");
            let shortcut_selector = format!("{key}-shortcut");
            let shortcut = shortcut_of(item, window).cloned();
            let mut el = div()
                .id(SharedString::from(key))
                .debug_selector(move || selector)
                .track_focus(&place.focus)
                .relative()
                .flex_none()
                .h(px(height))
                .px(px(ROW_PADDING))
                .flex()
                .items_center()
                .gap(px(ROW_GAP))
                // Concentric with the menu's corners.
                .rounded(px(crate::style::radius::ROW))
                .child(crate::press::drawn_press_fill(
                    fill_id,
                    crate::press::Fill {
                        rest: style.hover.opacity(0.),
                        hover: style.hover,
                        pressed: if item.disabled { style.hover } else { style.pressed },
                        radius: crate::style::radius::ROW,
                        spring: false,
                    },
                    crate::press::Drawn {
                        lit: Some(place.lit),
                        ..Default::default()
                    },
                ));
            el = if back {
                el.role(skaera::Role::MenuItem)
                    .aria_label("Back")
                    .aria_description(item.label.clone())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon("go-previous", INDICATOR).text_color(style.text))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(item.label.clone()),
                    )
            } else {
                let role = match item.kind {
                    ItemKind::Plain => skaera::Role::MenuItem,
                    ItemKind::Check(_) => skaera::Role::MenuItemCheckBox,
                    ItemKind::Radio(_) => skaera::Role::MenuItemRadio,
                };
                let ink = if item.destructive {
                    style.error
                } else {
                    style.text
                };
                el.role(role)
                    .aria_label(item.label.clone())
                    .aria_position_in_set(place.position)
                    .aria_size_of_set(place.items)
                    .when(item.kind != ItemKind::Plain, |row| {
                        row.aria_toggled(if item.kind.is_on() {
                            skaera::Toggled::True
                        } else {
                            skaera::Toggled::False
                        })
                    })
                    .when_some(shortcut.clone(), |row, shortcut| {
                        row.aria_keyboard_shortcut(shortcut_label::spoken(&shortcut))
                    })
                    .when_some(
                        match (&item.detail, &item.subtitle) {
                            (Some(detail), Some(subtitle)) => {
                                Some(SharedString::from(format!("{detail}. {subtitle}")))
                            }
                            (detail, subtitle) => detail.clone().or_else(|| subtitle.clone()),
                        },
                        |row, description| row.aria_description(description),
                    )
                    .when(submenu, |row| {
                        row.aria_has_popup(skaera::HasPopup::Menu)
                            .aria_expanded(false)
                    })
                    .when(item.disabled, |row| row.aria_disabled(true).opacity(0.5))
                    .when(item.default, |row| row.font_weight(FontWeight::SEMIBOLD))
                    .text_color(ink)
                    .when(place.indicators, |row| {
                        row.child(indicator(item, ink, style))
                    })
                    .child(
                        div()
                            .flex_none()
                            .max_w_full()
                            .flex()
                            .flex_col()
                            .child(div().truncate().child(item.label.clone()))
                            .children(item.subtitle.clone().map(|subtitle| {
                                div()
                                    .truncate()
                                    .text_size(text::CAPTION.px())
                                    .line_height(text::CAPTION.line_px())
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(style.muted)
                                    .child(subtitle)
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(text::SECONDARY.px())
                            .font_weight(FontWeight::NORMAL)
                            .text_color(style.muted)
                            .children(item.detail.clone()),
                    )
                    .children(shortcut.zip(place.keys).map(|(shortcut, (x, alpha))| {
                        div().relative().left(px(x)).opacity(alpha).pl(px(ROW_GAP)).child(
                            ShortcutLabel::new(shortcut)
                                .compact(true)
                                .muted(true)
                                .build(style)
                                .debug_selector(move || shortcut_selector),
                        )
                    }))
                    .when(submenu, |row| {
                        row.child(icon("go-next", INDICATOR).text_color(style.muted))
                    })
            };
            if place.ring {
                el = el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(px(crate::style::radius::ROW))
                        // The focus ring's accent, inside the row: a menu's
                        // rows reach its edges, where one outside is cut off.
                        .border(px(crate::focus::LINE))
                        .border_color(style.accent),
                );
            }
            if !back && item.disabled {
                return el.into_any_element();
            }
            let hover_state = state.clone();
            let leave_state = state.clone();
            let click_state = state.clone();
            let menu = config.menu.clone();
            let finish = finish.clone();
            el.on_mouse_move(move |event, window, cx| {
                    hover_state.update(cx, |state, cx| {
                        if state.pointer_at(event.position)
                            && (state.highlight != Some(at) || state.keyboard)
                        {
                            state.light(Some(at), false, window, cx);
                            cx.notify();
                        }
                    });
                })
                .on_hover(move |inside, _, cx| {
                    if !*inside {
                        leave_state.update(cx, |state, cx| {
                            if state.highlight == Some(at) && !state.keyboard {
                                state.highlight = None;
                                cx.notify();
                            }
                        });
                    }
                })
                .on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    // From the keyboard, only a key pressed in the menu
                    // chooses: the release of the key that opened it
                    // (pressed before it took the focus) doesn't.
                    if event.is_keyboard()
                        && !click_state.update(cx, |state, _| std::mem::take(&mut state.armed))
                    {
                        return;
                    }
                    choose(
                        &menu,
                        &click_state,
                        at,
                        event.is_keyboard(),
                        &finish,
                        window,
                        cx,
                    );
                })
                .into_any_element()
        }
    }
}

/// What a row has at its start: its tick or dot when it's on, else its
/// picture or icon, else nothing (the column kept, so labels line up).
fn indicator(item: &MenuItem, ink: skaera::Hsla, style: &Style) -> Div {
    let column = div()
        .flex_none()
        .size(px(INDICATOR))
        .flex()
        .items_center()
        .justify_center();
    match (item.kind, &item.icon, &item.picture) {
        (ItemKind::Check(true), ..) => {
            column.child(icon("object-select", INDICATOR).text_color(ink))
        }
        (ItemKind::Radio(true), ..) => column.child(div().size(px(7.)).rounded_full().bg(ink)),
        (_, _, Some(picture)) => column.child(
            img(picture.clone())
                .debug_selector(|| "menu-picture".into())
                .size(px(INDICATOR))
                .rounded(px(PICTURE_RADIUS))
                .object_fit(ObjectFit::Cover),
        ),
        (ItemKind::Plain, Some(name), None) => column.child(
            icon(name.clone(), INDICATOR).text_color(if item.destructive {
                ink
            } else {
                style.text
            }),
        ),
        _ => column,
    }
}

/// A menu in a popover in the window, opening from a widget or a point:
/// `PopoverMenu::new(id, menu).anchor(bounds).open(open).on_close(..)`.
///
/// Draw it every frame, open or not, so it fades out as it closes and
/// gives the focus back. Its element id and debug selector are `id`, each
/// row's `{id}-{item id}` and the Back row's `{id}-back`; it keeps its
/// state between frames under `id`, which must be unique in the window.
#[derive(IntoElement)]
pub struct PopoverMenu {
    config: Config,
    anchor: Anchor,
    align: Align,
    open: bool,
    keyboard: bool,
    palette: Option<Style>,
    glass: bool,
    header_icon: Option<HeaderMark>,
    on_close: Option<Handler>,
    on_popup: Option<PopupHandler>,
}

enum HeaderMark {
    Context,
    Icon(SharedString),
    Picture(skaera::ImageSource, SharedString),
}

impl HeaderMark {
    fn draw(self, anchor: Bounds<Pixels>, x: Pixels, y: Pixels, style: &Style, alpha: f32) -> Div {
        let mark = div().absolute().flex().items_center().text_color(style.text)
            .left(anchor.left() - x).top(anchor.top() - y)
            .w(anchor.size.width).h(anchor.size.height).opacity(alpha);
        match self {
            Self::Context => mark,
            Self::Icon(name) => mark.justify_center().child(icon(name, 16.)),
            Self::Picture(image, label) => {
                use crate::button::{PICTURE, PICTURE_RADIUS};
                mark.pl((anchor.size.height - px(PICTURE)) * 0.5 + px(2.))
                    .pr(px(20.)).gap(px(8.)).text_size(text::BODY.px())
                    .font_weight(FontWeight::MEDIUM)
                    .child(img(image).size(px(PICTURE)).flex_none()
                        .rounded(px(PICTURE_RADIUS)).object_fit(ObjectFit::Cover))
                    .child(div().min_w_0().truncate().child(label))
                    .child(icon("pan-down", 14.).flex_none())
            }
        }
    }
}

type PopupHandler = Rc<dyn Fn(WindowHandle<MenuPopup>, &mut Window, &mut App)>;

impl PopoverMenu {
    /// The menu called `id`, holding `menu`.
    pub fn new(id: impl Into<SharedString>, menu: Menu) -> Self {
        PopoverMenu {
            config: Config {
                id: id.into(),
                label: None,
                menu: Rc::new(menu),
                touch: false,
                min_width: MIN_WIDTH,
            },
            anchor: Anchor::Point(Point::default()),
            align: Align::End,
            open: true,
            keyboard: false,
            palette: None,
            glass: true,
            header_icon: None,
            on_close: None,
            on_popup: None,
        }
    }

    /// Expand from a press, without impersonating a toolbar button.
    /// The anchor marks the press area. At rest the item is fully visible.
    pub fn expanding_context(mut self) -> Self {
        self.header_icon = Some(HeaderMark::Context);
        self
    }

    /// Replace a flat toolbar trigger. Pair with super::header_trigger_opacity.
    pub fn header_icon(mut self, icon: impl Into<SharedString>) -> Self {
        self.header_icon = Some(HeaderMark::Icon(icon.into()));
        self
    }

    pub(super) fn header_picture(mut self, picture: skaera::ImageSource, label: SharedString) -> Self {
        self.header_icon = Some(HeaderMark::Picture(picture, label));
        self
    }

    /// Opens from the widget drawn at `bounds`, below it.
    pub fn anchor(mut self, bounds: Bounds<Pixels>) -> Self {
        self.anchor = Anchor::Bounds(bounds);
        self
    }

    /// Opens at `point`, as a context menu at the pointer: from it on,
    /// down and towards the window's end, flipped back where there's no
    /// room.
    pub fn at(mut self, point: Point<Pixels>) -> Self {
        self.anchor = Anchor::Point(point);
        self.align = Align::Start;
        self
    }

    /// Which edges it lines up with along what it opens from.
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// Whether it's open. Closed, it fades out and draws nothing.
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Opened from the keyboard: its first item (in a menu of radio items,
    /// the chosen one) has the focus and the ring as it opens.
    pub fn keyboard(mut self, keyboard: bool) -> Self {
        self.keyboard = keyboard;
        self
    }

    /// Blur the page behind the panel when supported (on by default). A
    /// native popup stays solid, as it can't blur what's under it.
    pub fn glass(mut self, glass: bool) -> Self {
        self.glass = glass;
        self
    }

    /// What screen readers call it: "Menu", say.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.config.label = Some(label.into());
        self
    }

    /// Rows sized for a touchscreen.
    pub fn touch(mut self, touch: bool) -> Self {
        self.config.touch = touch;
        self
    }

    /// The least it's drawn wide (200 by default): it's as wide as its
    /// widest row, up to 420.
    pub fn min_width(mut self, width: f32) -> Self {
        self.config.min_width = width;
        self
    }

    /// Drawn in `style` rather than the window's [`Style`].
    pub fn palette(mut self, style: &Style) -> Self {
        self.palette = Some(style.clone());
        self
    }

    /// What closing it does: the app marks it closed. Called on Escape,
    /// Tab, a press or the wheel outside it, and as an item is chosen,
    /// before the item's own action.
    pub fn on_close(mut self, close: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(close));
        self
    }

    /// Told of the native popup once it's open ([`PopoverMenu::open_popup`]),
    /// at once or, where one was still closing, a frame later.
    pub fn on_popup(
        mut self,
        opened: impl Fn(WindowHandle<MenuPopup>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_popup = Some(Rc::new(opened));
        self
    }

    /// Opens it as a native popup instead, which the compositor places and
    /// which can pass the window's edge: for a context menu. It opens at
    /// the point or below the widget it opens from (end edges aligned; the
    /// compositor flips and slides it to stay on screen), as wide as its
    /// widest row and as tall as the level shown, resized as a submenu
    /// opens or closes; `align` doesn't apply, and it's always solid, as a
    /// popup can't blur what's under it.
    ///
    /// It needs the press or key that asked for it (Wayland's popups grab
    /// the pointer with that input's serial), so it's opened from that
    /// press's or key's handler; where it can't open (no such input, a
    /// test), it fails, and the app draws the menu in the window instead.
    pub fn open_popup(self, window: &mut Window, cx: &mut App) -> skaera::Result<()> {
        let style = self
            .palette
            .clone()
            .unwrap_or_else(|| cx.global::<Style>().clone())
            .menu();
        // Workaround: a popup whose window is still being taken down keeps
        // its grab, and the compositor dismisses a new grabbing popup that
        // isn't on top of it at once. Any left are removed, and this one
        // opens a frame later, once they've gone. It can go once the core
        // destroys a popup's surface as its window is removed.
        let leftover: Vec<WindowHandle<MenuPopup>> = cx
            .windows()
            .into_iter()
            .filter_map(|handle| handle.downcast::<MenuPopup>())
            .collect();
        if !leftover.is_empty() {
            for popup in leftover {
                let _ = popup.update(cx, |popup, window, cx| popup.dismiss(window, cx));
            }
            let parent = window.window_handle();
            let reopen = self;
            window
                .spawn(cx, async move |cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                    let _ = parent.update(cx, |_, window, cx| reopen.open_popup(window, cx));
                })
                .detach();
            return Ok(());
        }
        let width = width(&self.config, &style, window);
        let height = height(&self.config, &[]);
        let (origin, popup_anchor) = match self.anchor {
            Anchor::Point(at) => (at, None),
            Anchor::Bounds(bounds) => {
                let gap = skaera::point(px(0.), px(placement::GAP));
                (
                    bounds.origin,
                    Some(Bounds::from_corners(
                        bounds.origin - gap,
                        bounds.bottom_right() + gap,
                    )),
                )
            }
        };
        let parent = window.window_handle();
        let config = self.config.clone();
        let keyboard = self.keyboard;
        let on_close = self.on_close.clone();
        let on_popup = self.on_popup.clone();
        cx.open_window(
            WindowOptions {
                kind: WindowKind::PopUp,
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    origin,
                    skaera::size(px(width), px(height)),
                ))),
                titlebar: None,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                window_decorations: Some(WindowDecorations::Client),
                popup_anchor,
                ..Default::default()
            },
            move |window, cx| {
                cx.new(|cx| {
                    let state = cx.new(|cx| MenuState::new(cx));
                    let focus = state.update(cx, |state, cx| {
                        state.open = true;
                        state.opened(&config.menu, keyboard, cx)
                    });
                    window.focus(&focus);
                    cx.on_release(|popup: &mut MenuPopup, cx| {
                        if popup.closing {
                            return;
                        }
                        // Dismissed by the compositor (a press elsewhere on
                        // screen): the app marks it closed.
                        let parent = popup.parent;
                        if let Some(close) = popup.on_close.clone() {
                            cx.defer(move |cx| {
                                let _ = parent.update(cx, |_, window, cx| close(window, cx));
                            });
                        }
                    })
                    .detach();
                    MenuPopup {
                        config,
                        state,
                        parent,
                        on_close,
                        style,
                        closing: false,
                        sized_for: height,
                    }
                })
            },
        )
        .map(|popup| {
            if let Some(opened) = on_popup {
                opened(popup, window, cx);
            }
        })
    }
}

// The backdrop is sampled separately from foreground opacity. Let it
// settle with the tint, before handing the icon back to the flat toolbar.
fn header_radius(progress: f32) -> f32 {
    use crate::style::radius;
    // Hold the actual button corners throughout the trigger handoff.
    radius::BUTTON + (RADIUS - radius::BUTTON) * motion::ease_in_out((progress - 0.12) / 0.88)
}

fn header_surface(progress: f32) -> f32 {
    motion::ease_in_out(progress / 0.44)
}

impl RenderOnce for PopoverMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = self
            .palette
            .clone()
            .unwrap_or_else(|| cx.global::<Style>().clone());
        let glass = self.glass && window.allows_backdrop() && !style.high_contrast;
        let style = if glass { style.on_glass() } else { style.menu() };
        let state = window.use_keyed_state(self.config.id.clone(), cx, |_, cx| MenuState::new(cx));
        let animate = motion::animate(cx);
        let focused = window.focused(cx);
        let open = self.open;
        let menu = self.config.menu.clone();
        let keyboard = self.keyboard;
        let (take, give_back) = state.update(cx, |state, cx| {
            if open && !state.open {
                state.open = true;
                state.restore = focused.clone();
                state.track.set(true, animate);
                (Some(state.opened(&menu, keyboard, cx)), None)
            } else if !open && state.open {
                state.open = false;
                state.track.set(false, animate);
                state.highlight = None;
                (
                    None,
                    state
                        .restore
                        .take()
                        .map(|restore| (restore, state.focus.clone(), state.rows.clone())),
                )
            } else {
                (None, None)
            }
        });
        if let Some(focus) = take {
            window.defer(cx, move |window, _| window.focus(&focus));
        }
        // Closed by the app, not by choosing: the focus goes back to where
        // it was, if it's still in the menu.
        if let Some((restore, own, rows)) = give_back {
            window.defer(cx, move |window, cx| {
                let inside = own.contains_focused(window, cx)
                    || rows.iter().any(|row| row.is_focused(window))
                    || window.focused(cx).is_none();
                if inside {
                    window.focus(&restore);
                }
            });
        }
        // A dialog opened from it gives the focus back to what opened this.
        if open {
            window.return_focus_after(&state.read(cx).focus.clone());
        }
        let track = state.read(cx).track;
        let mut anchor = self.anchor.bounds();
        let header = self.header_icon.filter(|_| !anchor.is_empty());
        let context = matches!(header, Some(HeaderMark::Context));
        if context {
            // Presses have a location, but no underlying control to paint.
            let half = skaera::point(px(1.), px(1.));
            anchor = Bounds::new(anchor.center() - half, skaera::size(px(2.), px(2.)));
        }
        let (t, moving) = if header.is_some() {
            state.update(cx, |state, _| state.header.follow(open, animate))
        } else {
            track.sample()
        };
        if t == 0. && !open {
            return div().into_any_element();
        }
        // A phone's keyboard going down would take what this is over with it.
        window.hold_keyboard();

        let path = state.read(cx).path.clone();
        let area = placement::area(window);
        let mut width = width(&self.config, &style, window);
        if header.is_some() {
            // Keep the trigger's outside edge fixed beside window controls.
            let room = match self.align {
                Align::End => f32::from(anchor.right() - area.left()) - placement::MARGIN,
                Align::Start => f32::from(area.right() - anchor.left()) - placement::MARGIN,
                Align::Center => width,
            };
            width = width.min(room.max(160.));
        }
        let height = height(&self.config, &path);
        let mut start = anchor;
        if header.is_some() {
            start.size.height = px(0.);
        }
        let placed = placement::place(
            start,
            skaera::size(px(width), px(height)),
            area,
            self.align,
            if header.is_some() { 0. } else { self.anchor.gap() },
        );
        let corner = placed.corner(self.anchor.bounds());
        let on_close = self.on_close.clone();
        let finish_state = state.clone();
        let finish: Finish = Rc::new(move |activate, window, cx| {
            // The focus goes back now, before the item acts: what it opens
            // (a dialog) may take the focus in turn.
            let restore = finish_state.update(cx, |state, _| {
                state.highlight = None;
                state.restore.take()
            });
            if let Some(restore) = restore {
                window.focus(&restore);
            }
            if let Some(close) = &on_close {
                close(window, cx);
            }
            if let Some(activate) = activate {
                activate(window, cx);
            }
        });
        let leaving = !open;
        let dismiss = finish.clone();
        let to = placed.bounds;
        let between = |a: Pixels, b: Pixels| a + (b - a) * t;
        let width = between(anchor.size.width, to.size.width);
        let height = between(anchor.size.height, to.size.height);
        let layout = header.as_ref().map(|_| HeaderLayout {
            width: to.size.width.into(),
            height: to.size.height.into(),
            reveal: moving.then_some(Reveal {
                progress: t,
                width: width.into(),
                missing_height: (to.size.height - height).into(),
            }),
        });
        let panel = panel(layout, &self.config, &state, &style, finish, window, cx)
        .font_family(style.font.clone())
        .w(placed.bounds.size.width)
        .h(placed.bounds.size.height)
        .when(!leaving, |panel| {
            panel.child(outside_closes(Rc::new(move |window, cx| {
                dismiss(None, window, cx)
            })))
        });
        let (origin, body) = if let Some(name) = header {
            // Keep the layout stable while the rows travel with the glass.
            if moving {
                motion::next_frame(window);
            }
            let p = t;
            let x = between(anchor.left(), to.left());
            let y = between(anchor.top(), to.top());
            let radius = px(header_radius(p));
            let id = self.config.id.clone();
            // Fade the glass into the flat toolbar before removing it.
            // Keep the mark at full strength and outside the glass border,
            // so it hands off to the real button at the exact same position.
            let shown = if context { 1. } else { header_surface(p) };
            let backing = on_surface(div(), &style, glass)
                .absolute().inset_0().rounded(radius)
                .when(shown < 1. && glass && !style.high_contrast, |d| {
                    crate::style::frost(d, shown)
                })
                .opacity(shown);
            let surface = div()
                .debug_selector(move || format!("{id}-surface"))
                .relative()
                .occlude()
                .overflow_hidden()
                .rounded(radius)
                .w(width)
                .h(height)
                .child(backing)
                .child(panel.absolute().left_0().top_0())
                .when(context, |surface| surface.opacity(motion::ease_in_out((p / 0.70).min(1.))))
                .when(!context && p < 0.44, |surface| surface.child(
                    name.draw(anchor, x, y, &style, 1. - shown)
                ));
            (skaera::point(x, y), motion::layer(surface).inert(leaving))
        } else {
            let panel = on_surface(panel, &style, glass);
            (placed.bounds.origin, Phase::new(t, leaving).along(track).sprouting(corner, panel))
        };
        skaera::deferred(skaera::anchored().position(origin).child(body))
        .with_priority(1)
        .into_any_element()
    }
}

/// A panel on its surface, solid and outlined.
fn framed(panel: Stateful<Div>, style: &Style) -> Stateful<Div> {
    panel
        .font_family(style.font.clone())
        .bg(style.surface)
        .border_1()
        .border_color(style.edge)
}

/// A menu in a native popup ([`PopoverMenu::open_popup`]): the compositor
/// places it and closes it on a press elsewhere on screen. Its methods are
/// for the app (and tests) to close it, or choose as a click would.
pub struct MenuPopup {
    config: Config,
    state: Entity<MenuState>,
    parent: AnyWindowHandle,
    on_close: Option<Handler>,
    style: Style,
    /// Closing: its window goes, and input to it is ignored meanwhile.
    closing: bool,
    /// The height its window was last asked to be: the level shown's.
    sized_for: f32,
}

impl MenuPopup {
    /// Closes it, choosing nothing.
    pub fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish(None, window, cx);
    }

    /// Chooses the item called `id` at the level shown, as a click would:
    /// a submenu opens, an item closes the popup and does what it does.
    pub fn choose(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let menu = self.config.menu.clone();
        let at = self.state.update(cx, |state, _| {
            let (level, opener) = state.level(&menu);
            level_rows(level, opener)
                .iter()
                .position(|row| matches!(row, Row::Item(item, _) if item.id.as_ref() == id))
        });
        if let Some(at) = at
            && let Some(activate) = step_into(&menu, &self.state, at, false, window, cx)
        {
            self.finish(activate, window, cx);
        }
    }

    /// Whether it's closing.
    pub fn is_closing(&self) -> bool {
        self.closing
    }

    /// The popup menu open now, if any.
    pub fn find(cx: &App) -> Option<WindowHandle<MenuPopup>> {
        cx.windows()
            .into_iter()
            .filter_map(|handle| handle.downcast::<MenuPopup>())
            .find(|popup| popup.read(cx).is_ok_and(|popup| !popup.closing))
    }

    fn finisher(&self, cx: &mut Context<Self>) -> Finish {
        let this = cx.entity().downgrade();
        Rc::new(move |activate, window, cx| {
            let _ = this.update(cx, |popup, cx| popup.finish(activate, window, cx));
        })
    }

    /// Closes the popup at once, then tells the app and does what was chosen
    /// in the window it opened from.
    fn finish(&mut self, activate: Option<Activate>, window: &mut Window, cx: &mut Context<Self>) {
        if self.closing {
            return;
        }
        self.closing = true;
        window.remove_window();
        let parent = self.parent;
        let on_close = self.on_close.clone();
        cx.defer(move |cx| {
            let _ = parent.update(cx, |_, window, cx| {
                if let Some(close) = on_close {
                    close(window, cx);
                }
                if let Some(activate) = activate {
                    activate(window, cx);
                }
            });
        });
    }
}

impl Render for MenuPopup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // No motion of its own: it appears and goes at once, leaving any
        // animation to the desktop.
        let finish = self.finisher(cx);
        let dismiss = finish.clone();
        let style = self.style.clone();
        let path = self.state.read(cx).path.clone();
        let height = height(&self.config, &path);
        // The popup's window fits the level shown: resized (placed again by
        // the compositor) as a submenu opens or closes, so there's no empty
        // room under a shorter level.
        // Asked once per level: the compositor may make it shorter to fit
        // the screen, and that's kept.
        if self.sized_for != height {
            self.sized_for = height;
            let width = window.viewport_size().width;
            window.resize(skaera::size(width, px(height)));
        }
        framed(
            panel(None, &self.config, &self.state, &style, finish, window, cx),
            &style,
        )
        .w_full()
        .h(px(height))
        .max_h_full()
        // A press outside the panel while the window is still being
        // resized to a new level closes it, as a press outside would.
        .on_mouse_down_out(move |_, window, cx| dismiss(None, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[skaera::test]
    fn a_submenu_slides_all_the_way_in(cx: &mut skaera::TestAppContext) {
        motion::freeze_clock(Some(motion::now()));
        let state = cx.update(|cx| cx.new(|cx| MenuState::new(cx)));
        state.update(cx, |state, _| {
            state.slide = Some((motion::now(), true));
            let (from, _, moving) = state.slide();
            assert!(from < 0.01 && moving, "it has only set off");
            motion::advance(Duration::from_secs_f32(SLIDE / 2.));
            let (on, _, moving) = state.slide();
            assert!(on > from && on < 1. && moving, "on its way: {on}");
            motion::advance(Duration::from_secs_f32(SLIDE));
            let (there, _, moving) = state.slide();
            assert!(there == 1. && !moving);
        });
        motion::freeze_clock(None);
    }
}

#[cfg(test)]
mod reveal_tests {
    use super::*;

    #[test]
    fn flat_trigger_returns_without_a_patch_of_glass() {
        assert_eq!(header_surface(1.), 1.);
        assert_eq!(header_surface(0.), 0.);
        assert!(header_surface(0.1) < 0.1);
        assert!(header_surface(0.2) < 0.5);
        for i in 1..=100 {
            assert!(header_surface(i as f32 / 100.) >= header_surface((i - 1) as f32 / 100.));
        }
    }

    #[test]
    fn mixed_label_lengths_keep_their_order_and_return_to_button_corners() {
        assert_eq!(header_radius(1.), crate::style::radius::SURFACE);
        for step in (0..=100).chain((0..100).rev()) {
            let progress = step as f32 / 100.;
            if step <= 12 {
                assert_eq!(header_radius(progress), crate::style::radius::BUTTON);
            }
            let reveal = Reveal {
                progress,
                width: 44. + 224. * progress,
                missing_height: 156. * (1. - progress),
            };
            let mut previous = 1.;
            for (row, width) in [115., 268., 118., 162.].into_iter().enumerate() {
                let alpha = reveal.label(row, width, 268., previous);
                assert!(alpha <= previous);
                if step == 100 { assert_eq!(alpha, 1.); }
                previous = alpha;
            }
        }
    }

    #[test]
    fn labels_enter_in_sequence_before_shortcuts_and_leave_in_reverse() {
        for step in (0..=100).chain((0..100).rev()) {
            let progress = step as f32 / 100.;
            let reveal = Reveal {
                progress,
                width: 44. + 224. * progress,
                missing_height: 106. * (1. - progress),
            };
            let first = reveal.opacity(0, 112., 268.);
            let second = reveal.opacity(1, 190., 268.);
            let keys = reveal.opacity(1, 264., 268.);
            assert!(first >= second && second >= keys);
            if step == 70 {
                assert!(first > 0.5 && second > 0.15 && keys == 0.);
            }
            if keys > 0. {
                assert!(reveal.width > 264. - ROW_PADDING);
            }
            assert_eq!(reveal.shift(102., 102., first).y, px(-reveal.missing_height));
            if step == 100 {
                assert_eq!(keys, 1.);
            }
        }
    }
}
