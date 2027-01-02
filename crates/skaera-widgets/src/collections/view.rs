//! What [`crate::ListView`], [`crate::GridView`] and [`crate::ColumnView`]
//! share: windowing (only the rows on screen are built), each item's
//! fill, roles and states, selection by press and rubber band, the
//! keyboard, and the keyboard's place for screen readers.
//!
//! Windowing comes two ways. A view that scrolls itself is a core
//! `uniform_list`, every row the same height, built only for the rows in
//! view. A view in a page that scrolls as a whole (Cubby's library under
//! its header) builds its rows through [`LazyRows`], given the page's
//! scroll. Either way the pictures of items not built aren't asked for, so
//! the image loader never decodes them, and those scrolled away are
//! cancelled before they're decoded (`docs/images.md`).

use super::cell::{Cell, CellFill, Spoken, cell};
use super::dnd::drop_highlight_at;
use super::lazy::{LazyLayout, LazyRows};
use super::scrollbar::{Scrolled, autoscroll_speed};
use super::scrolled_window::{REVEAL_ROOM, reveal};
use super::selection::{KeyAction, SelectionChange, SelectionMode, Shape, TypeAhead, key_action};
use crate::focus::Ring;
use crate::motion::{self, ColourFade, Track};
use crate::press::{self, Fill};
use crate::style::Style;
use skaera::collections::FxHashMap;
use skaera::prelude::*;
use skaera::{
    AnyElement, App, BorderStyle, Bounds, DispatchPhase, Div, ElementId, FocusHandle, Hitbox,
    HitboxBehavior, Hsla, MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, ScrollHandle, SharedString, TouchHold, TouchHoldEvent,
    UniformListScrollHandle, Window,
    canvas, div, point, px, quad, size, transparent_black, uniform_list,
};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

/// How far the pointer moves from a press on empty space before it's a
/// rubber band.
const BAND_SLOP: f32 = 3.;
/// A rubber band's corners.
const BAND_RADIUS: f32 = crate::style::radius::CONTROL;

/// Where a view's items go: how many across, how big, and how far apart.
/// A list is one column of rows as wide as the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridLayout {
    /// How many items to a row.
    pub columns: usize,
    /// An item's width, or `None` for as wide as the view (a list's rows).
    pub cell_width: Option<f32>,
    /// An item's height.
    pub cell_height: f32,
    /// Each column's width; an item narrower than its lane sits in its
    /// middle.
    pub lane: f32,
    /// The room between columns.
    pub column_gap: f32,
    /// The room between rows.
    pub row_gap: f32,
}

impl GridLayout {
    /// Bring a page grid row into view, preserving the page's leading padding.
    pub fn reveal(&self, scroll: &ScrollHandle, index: usize, padding: f32) {
        let room = scroll.viewport();
        if room <= 0. { return; }
        let row = self.cell_y(index);
        let mut at = scroll.offset();
        let bottom = row + self.pitch() + padding;
        let shown = f32::from(at.y).clamp(-row, (room - bottom).max(-row)).min(0.);
        if at.y != px(shown) {
            at.y = px(shown);
            scroll.set_offset(at);
        }
    }

    /// A list of rows `height` tall.
    pub fn list(height: f32) -> GridLayout {
        GridLayout {
            columns: 1,
            cell_width: None,
            cell_height: height,
            lane: 0.,
            column_gap: 0.,
            row_gap: 0.,
        }
    }

    /// `columns` lanes of items `width` × `height`, `gap` apart each way.
    pub fn fixed(columns: usize, width: f32, height: f32, gap: f32) -> GridLayout {
        GridLayout {
            columns: columns.max(1),
            cell_width: Some(width),
            cell_height: height,
            lane: width,
            column_gap: gap,
            row_gap: gap,
        }
    }

    /// As many items `width` × `height` as fit across `room` with at least
    /// `min_gap` between them, the room to spare shared between the gaps,
    /// so the grid meets its padding on both sides (Cubby's library).
    pub fn spread_gaps(room: f32, width: f32, height: f32, min_gap: f32, row_gap: f32) -> Self {
        let columns = ((room + min_gap) / (width + min_gap)).floor().max(1.) as usize;
        let column_gap = if columns > 1 {
            ((room - columns as f32 * width) / (columns - 1) as f32).max(min_gap)
        } else {
            0.
        };
        GridLayout {
            columns,
            cell_width: Some(width),
            cell_height: height,
            lane: width,
            column_gap,
            row_gap,
        }
    }

    /// As many items `width` × `height` as fit across `room`, `gap` apart,
    /// the room to spare shared between the lanes, each item in its lane's
    /// middle (Jellyfiche's file grid).
    pub fn spread_lanes(room: f32, width: f32, height: f32, gap: f32, row_gap: f32) -> Self {
        let columns = ((room + gap) / (width + gap)).floor().max(1.) as usize;
        let lane = ((room - gap * (columns - 1) as f32) / columns as f32).max(width);
        GridLayout {
            columns,
            cell_width: Some(width),
            cell_height: height,
            lane,
            column_gap: gap,
            row_gap,
        }
    }

    /// How many rows `count` items take.
    pub fn rows(&self, count: usize) -> usize {
        count.div_ceil(self.columns.max(1))
    }

    /// From one row's top to the next.
    pub fn pitch(&self) -> f32 {
        self.cell_height + self.row_gap
    }

    /// Item `index`'s left edge and width (`None` as wide as the view),
    /// from the grid's left.
    pub fn cell_x(&self, index: usize) -> (f32, Option<f32>) {
        let column = index % self.columns.max(1);
        match self.cell_width {
            Some(width) => (
                column as f32 * (self.lane + self.column_gap) + (self.lane - width) / 2.,
                Some(width),
            ),
            None => (0., None),
        }
    }

    /// Item `index`'s top, from the grid's top.
    pub fn cell_y(&self, index: usize) -> f32 {
        (index / self.columns.max(1)) as f32 * self.pitch()
    }

    /// The items of `count` a rectangle touches (from the grid's top left,
    /// in points), in order. A list's rows are touched by height alone.
    pub fn items_in(&self, rect: Bounds<f32>, count: usize) -> Vec<usize> {
        let columns = self.columns.max(1);
        let pitch = self.pitch();
        let (top, bottom) = (rect.origin.y, rect.origin.y + rect.size.height);
        let (left, right) = (rect.origin.x, rect.origin.x + rect.size.width);
        if count == 0 || pitch <= 0. || bottom < 0. {
            return Vec::new();
        }
        let first = (top.max(0.) / pitch).floor() as usize;
        let last = ((bottom / pitch).floor() as usize).min(self.rows(count) - 1);
        let mut items = Vec::new();
        for row in first..=last {
            let row_top = row as f32 * pitch;
            if row_top > bottom || row_top + self.cell_height < top {
                continue;
            }
            for column in 0..columns {
                let index = row * columns + column;
                if index >= count {
                    break;
                }
                let touched = match self.cell_x(index) {
                    (x, Some(width)) => x <= right && x + width >= left,
                    (_, None) => true,
                };
                if touched {
                    items.push(index);
                }
            }
        }
        items
    }
}

/// One item as the app draws it, for a view to place: its content, what
/// screen readers call it, and its states.
pub struct Item {
    pub(crate) content: AnyElement,
    pub(crate) label: SharedString,
    pub(crate) selected: bool,
    pub(crate) dimmed: bool,
    pub(crate) drop_target: bool,
    pub(crate) current: bool,
    pub(crate) description: Option<SharedString>,
    /// A column view's cells, laid out by its columns.
    pub(crate) cells: Vec<AnyElement>,
}

impl Item {
    /// `content`, called `label` (a file's name, a game's title).
    pub fn new(label: impl Into<SharedString>, content: impl IntoElement) -> Item {
        Item {
            content: content.into_any_element(),
            label: label.into(),
            selected: false,
            dimmed: false,
            drop_target: false,
            current: false,
            description: None,
            cells: Vec::new(),
        }
    }

    /// A [`crate::ColumnView`]'s row, called `label` (its first column's
    /// words), holding a cell for each column, in order.
    pub fn row(
        label: impl Into<SharedString>,
        cells: impl IntoIterator<Item = impl IntoElement>,
    ) -> Item {
        Item {
            cells: cells
                .into_iter()
                .map(IntoElement::into_any_element)
                .collect(),
            ..Item::new(label, div())
        }
    }

    /// Whether it's selected: filled grey, and so heard.
    pub fn selected(mut self, selected: bool) -> Item {
        self.selected = selected;
        self
    }

    /// Drawn faded: a file that's been cut, waiting to be pasted.
    pub fn dimmed(mut self, dimmed: bool) -> Item {
        self.dimmed = dimmed;
        self
    }

    /// Whether a drag over it would drop into it (a folder): an accent
    /// ring and tint.
    pub fn drop_target(mut self, target: bool) -> Item {
        self.drop_target = target;
        self
    }

    /// Whether it's the current one, apart from what's selected (the
    /// wallpaper on the desktop, the song playing): a thin accent ring just
    /// outside it, at its corners, whatever the selection. Only the words
    /// say what current means, so give them with
    /// [`Item::description`] ("On your desktop"); screen readers hear them.
    pub fn current(mut self, current: bool) -> Item {
        self.current = current;
        self
    }

    /// What screen readers hear after its name (a size, a date).
    pub fn description(mut self, description: impl Into<SharedString>) -> Item {
        self.description = Some(description.into());
        self
    }
}

/// What kind of view: how its items are told to screen readers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A list of list items.
    List,
    /// A grid of rows of cells.
    Grid,
    /// A table of rows (each holding its cells), under a header row.
    Table { columns: usize },
}

/// How a view's rows are windowed: only those in view are built.
#[derive(Clone)]
pub enum Windowing {
    /// The view scrolls itself through this handle (the app keeps it, so
    /// the view holds its place), every row the same height.
    Own(UniformListScrollHandle),
    /// The view sits in a page that scrolls as a whole, through this
    /// handle; its rows are built in chunks near the screen ([`LazyRows`],
    /// which the app keeps).
    InPage(LazyRows, ScrollHandle),
}

impl Windowing {
    /// In a page scrolled by `scroll`, its rows windowed by `lazy`.
    pub fn in_page(lazy: &LazyRows, scroll: &ScrollHandle) -> Windowing {
        Windowing::InPage(lazy.clone(), scroll.clone())
    }
}

impl From<&UniformListScrollHandle> for Windowing {
    fn from(handle: &UniformListScrollHandle) -> Windowing {
        Windowing::Own(handle.clone())
    }
}

type ItemBuilder = Rc<dyn Fn(usize, &mut Window, &mut App) -> Item>;
type Names = Rc<dyn Fn(usize) -> SharedString>;
type OnSelect = Rc<dyn Fn(&SelectionChange, &mut Window, &mut App)>;
pub(crate) type OnIndex = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type OnRange = Rc<dyn Fn(Range<usize>, &mut Window, &mut App)>;

/// A view's settings, shared by the three builders.
#[derive(Clone)]
pub(crate) struct Config {
    pub id: SharedString,
    pub kind: Kind,
    pub count: usize,
    pub layout: GridLayout,
    pub windowing: Windowing,
    pub mode: SelectionMode,
    pub cursor: Option<usize>,
    /// Whether anything is selected: Escape clears it, or goes on.
    pub has_selection: bool,
    pub focus: Option<FocusHandle>,
    pub ring: Option<Ring>,
    pub label: Option<SharedString>,
    pub item: ItemBuilder,
    pub names: Option<Names>,
    pub on_select: Option<OnSelect>,
    pub on_activate: Option<OnIndex>,
    pub on_range: Option<OnRange>,
    pub single_click: bool,
    pub fill_radius: Option<f32>,
    pub rubber_band: bool,
    /// Whether a press on an item selects and opens it (the view's), or
    /// is left to the app's items.
    pub item_presses: bool,
    /// Whether the view answers the keyboard, or leaves it to the app.
    pub keys: bool,
    /// Room either side of the view, outside it, where a band can start
    /// and reach.
    pub band_margin: f32,
    /// Room round the items: top, sides, bottom.
    pub padding: (f32, f32, f32),
    /// A column view's columns, its rows' cells laid out by them.
    pub columns: Option<Rc<[super::column_view::Column]>>,
}

impl Config {
    pub fn new(
        id: SharedString,
        kind: Kind,
        count: usize,
        layout: GridLayout,
        windowing: Windowing,
        item: ItemBuilder,
    ) -> Config {
        Config {
            id,
            kind,
            count,
            layout,
            windowing,
            mode: SelectionMode::Single,
            cursor: None,
            has_selection: false,
            focus: None,
            ring: None,
            label: None,
            item,
            names: None,
            on_select: None,
            on_activate: None,
            on_range: None,
            single_click: false,
            fill_radius: Some(12.),
            rubber_band: true,
            item_presses: true,
            keys: true,
            band_margin: 0.,
            padding: (0., 0., 0.),
            columns: None,
        }
    }

    /// Whether a drag on empty space draws a rubber band.
    fn band(&self) -> bool {
        self.rubber_band && self.mode == SelectionMode::Multiple && self.on_select.is_some()
    }

    /// Whether a press sinks an item's picture. An app that takes the presses itself
    /// sinks its own.
    fn sinks(&self) -> bool {
        matches!(self.kind, Kind::Grid) && self.presses()
    }

    /// Whether presses on items are the view's to answer.
    fn presses(&self) -> bool {
        self.item_presses && (self.on_select.is_some() || self.on_activate.is_some())
    }
}

/// A rubber band being drawn, in the grid's own coordinates.
#[derive(Clone, Copy)]
struct Band {
    start: Point<f32>,
    end: Point<f32>,
    pointer: Point<Pixels>,
    active: bool,
    add: bool,
    last_frame: Instant,
}

/// An item's fill on its way to another colour, its resting colour last
/// frame (a change of that is a choice made or unmade, which fades), and
/// the frame it was last drawn in.
struct FillFade {
    colour: ColourFade,
    rest: Hsla,
    frame: u64,
}

/// What a view keeps between frames.
#[derive(Default)]
pub(crate) struct ViewState {
    typing: TypeAhead,
    band: Option<Band>,
    /// The grid's top left in the window, last frame.
    origin: Point<Pixels>,
    /// Where a band can reach (the view and its band margin), last frame.
    reach: Bounds<Pixels>,
    /// A press on a selected item, which selects only it when it's let go
    /// without a drag (a drag carries the whole selection).
    deferred: Option<usize>,
    /// The items drawn this frame: what's under the pointer.
    pub(crate) items: Vec<DrawnItem>,
    /// The item drawn lit under the pointer this frame.
    lit: Option<usize>,
    /// The item held pressed, drawn pressed.
    pressed: Option<usize>,
    /// The last one pressed, and when.
    pressed_at: Option<(usize, Instant)>,
    /// A press on an item the view answers, waiting for its release: the
    /// item, click count and origin.
    press: Option<(usize, usize, Point<Pixels>)>,
    /// Items' fills, by index, fading or at rest.
    fades: FxHashMap<usize, FillFade>,
    /// Items' marks, coming or going or there.
    marks: FxHashMap<(usize, Mark), Track>,
    /// Counts frames, so fills not drawn for one are forgotten.
    frame: u64,
    /// Whether the desktop's animations are on, this frame.
    animate: bool,
}

/// An item drawn this frame: its index, whether it's selected, and where
/// it takes the pointer.
pub(crate) struct DrawnItem {
    pub index: usize,
    pub selected: bool,
    pub hitbox: Hitbox,
}

impl ViewState {
    /// Whether item `index` is drawn pressed: while it's held, and for a
    /// moment however quick the press was.
    fn shows_pressed(&self, index: usize) -> bool {
        if self.waits(index) {
            return false;
        }
        self.pressed == Some(index)
            || self.animate
                && self
                    .pressed_at
                    .is_some_and(|(at, down)| at == index && press::shows_since(down))
    }

    /// Whether the finger on item `index` has yet to rest there for long enough
    /// ([`press::ROW_RESTS`]).
    fn waits(&self, index: usize) -> bool {
        self.pressed_at.is_some_and(|(at, down)| at == index && motion::now() < down)
    }

    /// Lets go of the item that's pressed, if one is. A press that never showed is
    /// forgotten.
    fn let_go(&mut self) -> bool {
        let pressed = self.pressed.take();
        if pressed.is_some_and(|index| self.waits(index)) {
            self.pressed_at = None;
        }
        pressed.is_some()
    }

    /// The item under the pointer, if it's over one.
    fn item_under_pointer(&self, window: &Window) -> Option<usize> {
        self.items
            .iter()
            .rev()
            .find(|item| item.hitbox.is_hovered(window))
            .map(|item| item.index)
    }
}

type Shared = Rc<RefCell<ViewState>>;
/// What an item's fill is drawn from: the view's pointer and fades.
pub(crate) type FillState = Shared;

/// The id of item `index`. A bare number, as its siblings are only the
/// other items (or a grid's rows' items): every id inside an item hashes
/// its whole path each frame, so a short one is cheaper to carry.
pub(crate) fn item_id(index: usize) -> ElementId {
    ElementId::Integer(index as u64)
}

/// The id of row `row` in a grid.
fn row_id(row: usize) -> ElementId {
    ElementId::Integer(row as u64)
}

/// Builds the view.
pub(crate) fn build(
    config: Config,
    header: Option<AnyElement>,
    style: &Style,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let state: Shared = window
        .use_keyed_state(
            ElementId::Name(format!("{}-collection", config.id).into()),
            cx,
            |_, _| Rc::new(RefCell::new(ViewState::default())),
        )
        .read(cx)
        .clone();
    {
        // A new frame: its items will say where they are, and fills not
        // drawn last frame (scrolled away) are forgotten.
        let mut state = state.borrow_mut();
        state.frame += 1;
        let frame = state.frame;
        state.items.clear();
        state.lit = None;
        state.fades.retain(|_, fade| fade.frame + 1 >= frame);
        state.animate = motion::animate(cx);
    }
    let mut config = config;
    if let Some(to) = arrive(&config, &state, window, cx) {
        // From this frame on: the app hears of it only after, and the ring
        // would be seen on the item it had before.
        config.cursor = Some(to);
    }
    let config = Rc::new(config);
    let style = style.clone();
    // As another column fits, the items go to their new places.
    let places = motion::Places::new(
        ElementId::Name(format!("{}-places", config.id).into()),
        config.layout.columns,
        window,
        cx,
    );
    let rows = config.layout.rows(config.count);
    let role = match config.kind {
        Kind::List => skaera::Role::List,
        Kind::Grid => skaera::Role::Grid,
        Kind::Table { .. } => skaera::Role::Table,
    };
    let active = config.cursor.filter(|at| *at < config.count).map(|at| {
        let row = at / config.layout.columns.max(1);
        match config.kind {
            Kind::Grid => vec![row_id(row), item_id(at)],
            _ => vec![item_id(at)],
        }
    });
    let build_row = {
        let (config, state, style) = (config.clone(), state.clone(), style.clone());
        Rc::new(move |row: usize, window: &mut Window, cx: &mut App| {
            row_element(&config, &state, &style, &places, row, window, cx)
        })
    };
    let (top, side, bottom) = config.padding;
    let body: AnyElement = match &config.windowing {
        Windowing::Own(handle) => {
            let (built, on_range, columns, count) = (
                build_row.clone(),
                config.on_range.clone(),
                config.layout.columns.max(1),
                config.count,
            );
            let list = uniform_list(
                ElementId::Name(config.id.clone()),
                rows,
                move |range: Range<usize>, window, cx| {
                    if let Some(on_range) = on_range.as_ref() {
                        let items = range.start * columns..(range.end * columns).min(count);
                        on_range(items, window, cx);
                    }
                    range.map(|row| built(row, window, cx)).collect::<Vec<_>>()
                },
            )
            .track_scroll(handle.clone())
            .size_full()
            .pt(px(top))
            .pb(px(bottom))
            .px(px(side));
            let list = decorate(list, &config, role, active, rows);
            keyboard(list, &config, &state).into_any_element()
        }
        Windowing::InPage(lazy, scroll) => {
            // Each row is a pitch tall, its gap under it (`build_row`), so
            // nothing more is put between rows or chunks: a gap there too
            // set built rows further apart than those standing in for them.
            // Two rows a chunk: each is exactly a pitch tall, so none
            // corrects the scroll, and scrolling into the grid builds a few
            // items at a time rather than dozens in one frame.
            let mut built: Vec<AnyElement> = lazy.rows_chunked(
                config.id.clone(),
                rows,
                LazyLayout {
                    estimate: config.layout.pitch(),
                    gap: 0.,
                    from_end: false,
                },
                2,
                scroll,
                |row| build_row(row, window, cx),
            );
            // Where the grid is, for the rubber band and the keyboard.
            let measured = state.clone();
            built.push(
                canvas(
                    move |bounds, _, _| measured.borrow_mut().origin = bounds.origin,
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .into_any_element(),
            );
            let grid = div()
                .id(ElementId::Name(config.id.clone()))
                .relative()
                .w_full()
                .flex()
                .flex_col()
                .children(built);
            let grid = decorate(grid, &config, role, active, rows);
            keyboard(grid, &config, &state).into_any_element()
        }
    };
    let pointer = pointer_events(&config, &state);
    let band = band_overlay(&config, &state, &style);
    let selector = config.id.clone();
    div()
        .id(ElementId::Name(format!("{}-view", config.id).into()))
        .debug_selector(move || selector.to_string())
        .relative()
        .flex()
        .flex_col()
        .when(matches!(config.windowing, Windowing::Own(_)), |view| {
            view.size_full().min_h_0()
        })
        .when(matches!(config.windowing, Windowing::InPage(..)), |view| {
            view.w_full()
        })
        .children(header)
        .child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .w_full()
                .children(pointer)
                .child(body)
                .children(band),
        )
        .into_any_element()
}

/// The container's role, states and keyboard place.
fn decorate<E: StatefulInteractiveElement>(
    element: E,
    config: &Config,
    role: skaera::Role,
    active: Option<Vec<ElementId>>,
    rows: usize,
) -> E {
    let mut element = element.role(role);
    if let Some(label) = config.label.clone() {
        element = element.aria_label(label);
    }
    if config.mode == SelectionMode::Multiple {
        element = element.aria_multiselectable(true);
    }
    match config.kind {
        Kind::Grid => {
            element = element
                .aria_row_count(rows)
                .aria_column_count(config.layout.columns);
        }
        Kind::Table { columns } => {
            // The header is the first row.
            element = element
                .aria_row_count(config.count + 1)
                .aria_column_count(columns);
        }
        Kind::List => {}
    }
    if let Some(focus) = config.focus.as_ref() {
        element = element.track_focus(focus);
        if let Some(path) = active {
            element = element.aria_active_descendant(path);
        }
    }
    element
}

/// The grid's top left in the window now, for the rubber band and the
/// keyboard: through the list's own scroll, or as last measured in a page.
fn origin(config: &Config, state: &Shared) -> Point<Pixels> {
    match &config.windowing {
        Windowing::Own(handle) => {
            let base = handle.0.borrow().base_handle.clone();
            let (top, side, _) = config.padding;
            base.bounds().origin + base.offset() + point(px(side), px(top))
        }
        Windowing::InPage(..) => state.borrow().origin,
    }
}

/// An arrow has just brought the focus to the view: its cursor goes to the
/// item in sight nearest where that came from, which is returned and the app
/// told of, and nothing selected changes.
fn arrive(config: &Config, state: &Shared, window: &mut Window, cx: &mut App) -> Option<usize> {
    let (focus, on_select) = (config.focus.as_ref()?, config.on_select.clone()?);
    if !config.keys {
        return None;
    }
    let arrival = window.take_focus_arrival(focus)?;
    let (layout, view) = (config.layout, scroll_of(config).bounds());
    let start = origin(config, state);
    let width = layout.cell_width.unwrap_or(f32::from(view.size.width));
    let items = (0..config.count).map(|index| {
        let at = point(px(layout.cell_x(index).0), px(layout.cell_y(index)));
        let bounds = Bounds::new(start + at, size(px(width), px(layout.cell_height)));
        (index, bounds)
    });
    let to = arrival.nearest(items.filter(|(_, at)| view.contains(&at.center())))?;
    if config.cursor != Some(to) {
        // Not while the app is drawing.
        window.defer(cx, move |window, cx| {
            on_select(&SelectionChange::Cursor(to), window, cx);
            window.refresh();
        });
    }
    Some(to)
}

/// The scroll the view moves through.
fn scroll_of(config: &Config) -> ScrollHandle {
    match &config.windowing {
        Windowing::Own(handle) => handle.0.borrow().base_handle.clone(),
        Windowing::InPage(_, scroll) => scroll.clone(),
    }
}

/// Scrolls item `index` into view, eased, with the room below the items
/// (left for something over the view's foot, as Jellyfiche's selection bar)
/// showing under it.
fn reveal_item(config: &Config, state: &Shared, index: usize) {
    let scroll = scroll_of(config);
    let top = config.layout.cell_y(index);
    // The grid's top within the scrolled content.
    let start = f32::from(origin(config, state).y - scroll.bounds().top() - scroll.offset().y);
    let (_, _, room) = config.padding;
    reveal(
        &scroll,
        start + top,
        // The ring's room is part of what's left below.
        start + top + config.layout.cell_height + (room - REVEAL_ROOM).max(0.),
    );
}

/// The keyboard and type-ahead on the view's container, and Escape
/// letting go of a rubber band (the band's, even where the keys are the
/// app's).
fn keyboard<E: InteractiveElement + 'static>(element: E, config: &Rc<Config>, state: &Shared) -> E {
    if config.focus.is_none() || !(config.keys || config.band()) {
        return element;
    }
    let (config, state) = (config.clone(), state.clone());
    element.on_key_down(move |event, window, cx| {
        let keystroke = &event.keystroke;
        if keystroke.key == "escape" && !keystroke.modifiers.modified() {
            // Escape lets go of a rubber band, back to what was selected
            // when it began: a band over nothing, added to that.
            let band = state.borrow_mut().band.take();
            if let Some(band) = band {
                cx.stop_propagation();
                if band.active
                    && let Some(on_select) = config.on_select.as_ref()
                {
                    let back = SelectionChange::Band {
                        items: Vec::new(),
                        add: true,
                        first: false,
                    };
                    on_select(&back, window, cx);
                }
                window.refresh();
                return;
            }
            // During a drag it's the drag's, to cancel.
            if cx.has_active_drag() {
                return;
            }
        }
        if !config.keys {
            return;
        }
        let shape = Shape {
            count: config.count,
            columns: config.layout.columns.max(1),
            page_rows: page_rows(&config),
        };
        let action = key_action(
            keystroke,
            config.cursor,
            shape,
            config.mode,
            config.has_selection,
        )
        // A space in the middle of a name being typed is a letter of it.
        .filter(|_| {
            keystroke.key != "space"
                || keystroke.modifiers.modified()
                || config.names.is_none()
                || !state.borrow().typing.typing(motion::now())
        });
        match action {
            // With no one to tell, the key goes on (the arrows to the
            // focus's next stop, Escape back).
            Some(KeyAction::Select(_)) if config.on_select.is_none() => {}
            Some(KeyAction::Select(change)) => {
                cx.stop_propagation();
                state.borrow_mut().typing.clear();
                if let Some(at) = change.cursor() {
                    reveal_item(&config, &state, at);
                }
                if let Some(on_select) = config.on_select.as_ref() {
                    on_select(&change, window, cx);
                }
                window.refresh();
            }
            Some(KeyAction::Activate(at)) => {
                if let Some(on_activate) = config.on_activate.as_ref() {
                    cx.stop_propagation();
                    // Opened once, not again as a held Enter repeats.
                    if !event.is_held {
                        on_activate(at, window, cx);
                    }
                }
            }
            None => {
                let Some(names) = config.names.as_ref() else {
                    return;
                };
                let modifiers = &keystroke.modifiers;
                if modifiers.control || modifiers.alt || modifiers.platform {
                    return;
                }
                let Some(text) = keystroke
                    .key_char
                    .as_deref()
                    .filter(|text| text.chars().all(|c| !c.is_control()) && !text.is_empty())
                    .filter(|text| *text != " " || !state.borrow().typing.typed().is_empty())
                else {
                    return;
                };
                cx.stop_propagation();
                let found = {
                    let mut state = state.borrow_mut();
                    state.typing.push(text, motion::now());
                    state
                        .typing
                        .find(config.cursor, config.count, |at| names(at))
                };
                if let Some(at) = found {
                    reveal_item(&config, &state, at);
                    let change = if config.mode == SelectionMode::None {
                        SelectionChange::Cursor(at)
                    } else {
                        SelectionChange::Only(at)
                    };
                    if let Some(on_select) = config.on_select.as_ref() {
                        on_select(&change, window, cx);
                    }
                    window.refresh();
                }
            }
        }
    })
}

/// How many rows a page key moves: as many as fit in view.
fn page_rows(config: &Config) -> usize {
    let viewport = scroll_of(config).viewport();
    ((viewport / config.layout.pitch().max(1.)).floor() as usize)
        .saturating_sub(1)
        .max(1)
}

/// Row `row`: its items, each in its place.
fn row_element(
    config: &Rc<Config>,
    state: &Shared,
    style: &Style,
    places: &motion::Places,
    row: usize,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let layout = config.layout;
    let columns = layout.columns.max(1);
    let first = row * columns;
    let end = (first + columns).min(config.count);
    match config.kind {
        Kind::Grid => {
            // Each item in the middle of its lane, by its margins.
            let inset = px((layout.lane - layout.cell_width.unwrap_or(layout.lane)).max(0.) / 2.);
            cell(row_id(row), skaera::Role::Row)
                .spoken(Spoken {
                    row: Some(row),
                    ..Spoken::default()
                })
                .flex()
                .flex_none()
                .w_full()
                .h(px(layout.pitch()))
                .pb(px(layout.row_gap))
                .gap(px(layout.column_gap))
                .children((first..end).map(|index| {
                    let item = item_element(config, state, style, index, row, window, cx);
                    motion::turns::tile(index, columns, places.holds(index, item.mx(inset)))
                }))
                .into_any_element()
        }
        // Rows without room between them are the items themselves.
        Kind::List | Kind::Table { .. } if layout.row_gap <= 0. => {
            motion::in_turn(item_element(config, state, style, first, row, window, cx)).into_any_element()
        }
        Kind::List | Kind::Table { .. } => div()
            .w_full()
            .h(px(layout.pitch()))
            .pb(px(layout.row_gap))
            .child(motion::in_turn(item_element(config, state, style, first, row, window, cx)))
            .into_any_element(),
    }
}

/// Item `index`, as the app draws it, with its fill and states.
fn item_element(
    config: &Rc<Config>,
    state: &Shared,
    style: &Style,
    index: usize,
    row: usize,
    window: &mut Window,
    cx: &mut App,
) -> Cell {
    let Item {
        content,
        label,
        selected,
        dimmed,
        drop_target,
        current,
        description,
        cells,
    } = (config.item)(index, window, cx);
    let content = match (&config.columns, cells.is_empty()) {
        (Some(columns), false) => super::column_view::cells(columns, cells),
        _ => content,
    };
    let layout = config.layout;
    let selectable = config.mode != SelectionMode::None;
    let (role, spoken) = match config.kind {
        Kind::List => (
            skaera::Role::ListItem,
            Spoken {
                position: Some((index + 1, config.count)),
                ..Spoken::default()
            },
        ),
        Kind::Grid => (
            skaera::Role::GridCell,
            Spoken {
                row: Some(row),
                column: Some(index % layout.columns.max(1)),
                ..Spoken::default()
            },
        ),
        // Below the header, the first row.
        Kind::Table { .. } => (
            skaera::Role::Row,
            Spoken {
                row: Some(index + 1),
                ..Spoken::default()
            },
        ),
    };
    let fill = config.fill_radius.map(|radius| CellFill {
        state: state.clone(),
        index,
        fill: Fill {
            rest: if selected {
                style.selected
            } else {
                style.hover.opacity(0.)
            },
            hover: if selected { style.pressed } else { style.hover },
            pressed: style.pressed,
            radius,
            spring: false,
        },
        // The keyboard on it lights it as the pointer does.
        keyboard: config.cursor == Some(index)
            && window.focus_visible()
            && config
                .focus
                .as_ref()
                .is_some_and(|focus| focus.is_focused(window)),
    });
    let presses = config.presses();
    let dropping = mark_strength(state, (index, Mark::Drop), drop_target, window);
    let playing = mark_strength(state, (index, Mark::Current), current, window);
    let sinking = config
        .sinks()
        .then(|| {
            if state.borrow().waits(index) {
                motion::next_frame(window);
            }
            let pressed = state.borrow().shows_pressed(index);
            mark_strength(state, (index, Mark::Press), pressed, window)
        })
        .flatten();
    let content = match sinking {
        Some(strength) => motion::layer(content).sink(strength).into_any_element(),
        None => content,
    };
    let item = cell(item_id(index), role)
        .spoken(Spoken {
            label: Some(label),
            description,
            selected: selectable.then_some(selected),
            ..spoken
        })
        .when(fill.is_some() || presses || config.band(), |item| {
            item.hit(state, index, selected)
        })
        .fill(fill)
        .dimmed(dimmed)
        .on_click(
            config
                .on_activate
                .clone()
                .filter(|_| presses)
                .map(|on_activate| (on_activate, index)),
        )
        .relative()
        .flex_none()
        .h(px(layout.cell_height))
        .map(|item| match layout.cell_width {
            Some(width) => item.w(px(width)),
            None => item.w_full(),
        })
        .child(content)
        .children(dropping.map(|strength| {
            drop_highlight_at(strength, config.fill_radius.unwrap_or(12.), style)
        }))
        .children(playing.map(|strength| {
            current_ring(config.fill_radius.unwrap_or(12.), style).opacity(strength)
        }));
    // Where the arrows set off from as they leave.
    let item = match config.focus.clone().filter(|_| config.cursor == Some(index)) {
        Some(focus) => item.child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| window.note_focused_item(&focus, bounds),
            )
            .absolute()
            .inset_0(),
        ),
        None => item,
    };
    match (config.ring.as_ref(), config.focus.as_ref()) {
        (Some(ring), Some(focus)) if config.cursor == Some(index) => item.child(ring.marker(
            // Each item's own, or the ring would think it never left the first.
            ElementId::NamedInteger(format!("{}-cursor", config.id).into(), index as u64),
            config.fill_radius.unwrap_or(12.),
            Some(focus.clone()),
        )),
        _ => item,
    }
}

/// What marks an item over its content, fading in and out.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Mark {
    /// Pressed: a grid's picture sinks.
    Press,
    Drop,
    Current,
}

/// How strongly an item's mark shows, `None` for not at all. Only items with
/// one, or losing one, are kept track of.
fn mark_strength(
    state: &Shared,
    key: (usize, Mark),
    shown: bool,
    window: &Window,
) -> Option<f32> {
    let mut state = state.borrow_mut();
    let animate = state.animate;
    if !shown && !state.marks.contains_key(&key) {
        return None;
    }
    let track = state
        .marks
        .entry(key)
        .or_insert_with(|| Track::new(motion::HOVER_IN, motion::HOVER_OUT, 0.));
    track.set(shown, animate);
    let (t, moving) = track.sample();
    if moving {
        motion::next_frame(window);
    } else if !shown {
        state.marks.remove(&key);
        return None;
    }
    Some(motion::ease_out(t))
}

/// How far outside its item the current item's ring sits: clear of its
/// edge, inside the focus ring (`crate::focus`), which is 3 points out.
pub(crate) const CURRENT_OFFSET: f32 = 1.;
/// The current item's ring's width.
pub(crate) const CURRENT_WIDTH: f32 = 2.;

/// The ring marking the current item ([`Item::current`]): the accent, just
/// outside its corners of `radius`, over its content.
pub(crate) fn current_ring(radius: f32, style: &Style) -> Div {
    let out = -(CURRENT_OFFSET + CURRENT_WIDTH);
    div()
        .debug_selector(|| "current-ring".into())
        .absolute()
        .top(px(out))
        .left(px(out))
        .right(px(out))
        .bottom(px(out))
        .rounded(px(radius - out))
        .border(px(CURRENT_WIDTH))
        .border_color(style.accent)
}

/// Paints an item's fill, under its content: lit under the pointer, darker
/// while pressed, grey while selected, easing between them as a button's
/// fill does (`crate::press`).
pub(crate) fn paint_fill(
    cell: &CellFill,
    bounds: Bounds<Pixels>,
    hitbox: Option<&Hitbox>,
    window: &mut Window,
) {
    let CellFill {
        state,
        index,
        fill,
        keyboard,
    } = cell;
    let (state, index, fill) = (state.clone(), *index, *fill);
    // A finger lights nothing by being there: only its press shows.
    let hovered = !window.pointer_is_finger() && hitbox.is_some_and(|hitbox| hitbox.is_hovered(window));
    if hovered {
        state.borrow_mut().lit = Some(index);
    }
    let by_keyboard = *keyboard && !hovered;
    let hovered = hovered || *keyboard;
    let radius = px(fill.radius)
        .min(bounds.size.width / 2.)
        .min(bounds.size.height / 2.);
    motion::paint_moving(window, move |shapes| {
        let mut state = state.borrow_mut();
        let pressed = state.shows_pressed(index);
        let waits = state.waits(index);
        let letting_go = pressed && state.pressed != Some(index);
        let target = if pressed {
            fill.pressed
        } else if hovered {
            fill.hover
        } else {
            fill.rest
        };
        let (frame, animate) = (state.frame, state.animate);
        let fade = state.fades.entry(index).or_insert_with(|| FillFade {
            colour: ColourFade::new(target),
            rest: fill.rest,
            frame,
        });
        let seconds = match animate {
            true => fill.seconds(target, &fade.colour, fade.rest, by_keyboard),
            false => 0.,
        };
        fade.colour.retarget_over(target, seconds);
        fade.rest = fill.rest;
        fade.frame = frame;
        let (colour, fading) = fade.colour.sample();
        if colour.a > 0. {
            shapes.paint_quad(quad(
                bounds,
                radius,
                colour,
                px(0.),
                transparent_black(),
                BorderStyle::default(),
            ));
        }
        fading || letting_go || waits
    });
}

/// The view's pointer, under its items: which item it's over (to light
/// it, and to press it), a press on an item (selecting, and opening on a
/// double click), and a press on empty space (a rubber band's start). One
/// for the whole view, where each item had its own; it reaches into the
/// band margin either side.
fn pointer_events(config: &Rc<Config>, state: &Shared) -> Option<AnyElement> {
    let fill = config.fill_radius.is_some();
    let presses = config.presses();
    let sinks = config.sinks();
    let band = config.band();
    if !fill && !presses && !band {
        return None;
    }
    let (config, state) = (config.clone(), state.clone());
    let margin = px(config.band_margin);
    Some(
        canvas(
            {
                let state = state.clone();
                move |bounds, window, _| {
                    state.borrow_mut().reach = bounds;
                    window.insert_hitbox(bounds, HitboxBehavior::Normal)
                }
            },
            move |_, area, window, _| {
                let moved = state.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let mut state = moved.borrow_mut();
                    // A drag can end on the original tile, even at its start.
                    if state.press.is_some_and(|(_, _, start)| dragged(start, event.position)) {
                        state.press = None;
                        state.deferred = None;
                    }
                    if fill && state.item_under_pointer(window) != state.lit {
                        window.refresh();
                    }
                });
                let left = state.clone();
                window.on_mouse_event(move |_: &MouseExitEvent, _, window, _| {
                    // Skaera unlights what the pointer was over itself; a
                    // press it won't hear released is let go.
                    let mut state = left.borrow_mut();
                    // Leaving to scroll cancels a pending press. A completed
                    // tap already released it and keeps its brief feedback.
                    if state.pressed.take().is_some() {
                        state.pressed_at = None;
                        window.refresh();
                    }
                    state.press = None;
                    state.deferred = None;
                    if fill && state.lit.is_some() {
                        window.refresh();
                    }
                });
                let held = state.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _| {
                    // A tap on a row is answered by what it opens. A picture sinks.
                    let finger = window.pointer_is_finger();
                    if fill
                        && phase == DispatchPhase::Capture
                        && event.button == MouseButton::Left
                        && (sinks || !finger)
                    {
                        let mut state = held.borrow_mut();
                        let item = state.item_under_pointer(window);
                        if finger && item.is_some_and(|at| state.pressed == item && !state.waits(at)) {
                            // It sank as the finger rested on it.
                            return;
                        }
                        state.pressed = item;
                        state.pressed_at = state.pressed.map(|item| (item, motion::now()));
                        if state.pressed.is_some() {
                            window.refresh();
                        }
                    }
                });
                // A finger resting on an item presses it too, before it clicks.
                let rested = state.clone();
                window.on_mouse_event(move |event: &TouchHoldEvent, phase, window, cx| {
                    if !fill || phase != DispatchPhase::Bubble {
                        return;
                    }
                    let mut state = rested.borrow_mut();
                    match event.phase {
                        TouchHold::Rested => {
                            state.pressed = state.item_under_pointer(window);
                            let shows = motion::now() + press::ROW_RESTS;
                            state.pressed_at = state.pressed.map(|item| (item, shows));
                            if state.pressed.is_some() {
                                cx.stop_propagation();
                                window.refresh();
                            }
                        }
                        TouchHold::Opened if state.let_go() => window.refresh(),
                        _ => {}
                    }
                });
                if presses || band {
                    let (config, state, area) = (config.clone(), state.clone(), area);
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble
                            || event.button != MouseButton::Left
                            || !area.is_hovered(window)
                        {
                            return;
                        }
                        let on_item = state.borrow().item_under_pointer(window);
                        match on_item {
                            Some(index) if presses => {
                                press_item(&config, &state, index, event, window, cx)
                            }
                            // An item's press is its own.
                            Some(_) => {}
                            None if band => start_band(&config, &state, event, window, cx),
                            None => {}
                        }
                    });
                }
                let released = state.clone();
                let config = config.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    match phase {
                        // Let go of anywhere, even where something else
                        // takes the release.
                        DispatchPhase::Capture => {
                            let mut state = released.borrow_mut();
                            if event.button == MouseButton::Left && state.let_go() {
                                window.refresh();
                            }
                        }
                        DispatchPhase::Bubble => {
                            let Some((index, clicks, start)) = released.borrow_mut().press.take() else {
                                return;
                            };
                            // A click, on the item pressed, not a drag.
                            let on = released.borrow().item_under_pointer(window);
                            if on != Some(index)
                                || dragged(start, event.position)
                                || cx.has_active_drag()
                                || event.button != MouseButton::Left
                            {
                                released.borrow_mut().deferred = None;
                                return;
                            }
                            click_item(&config, &released, index, clicks, window, cx);
                        }
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .bottom_0()
        .left(-margin)
        .right(-margin)
        .into_any_element(),
    )
}

fn dragged(start: Point<Pixels>, end: Point<Pixels>) -> bool {
    let by = end - start;
    by.x.abs().max(by.y.abs()) > px(6.)
}

/// A press on item `index`: it selects on the way down, so a drag carries
/// the selection; a plain press on a selected item waits for the release,
/// so dragging several keeps them.
fn press_item(
    config: &Rc<Config>,
    state: &Shared,
    index: usize,
    event: &MouseDownEvent,
    window: &mut Window,
    cx: &mut App,
) {
    state.borrow_mut().press = Some((index, event.click_count, event.position));
    let Some(select) = config.on_select.as_ref() else {
        return;
    };
    // Not the start of a rubber band, nor anything's round the view.
    cx.stop_propagation();
    if let Some(focus) = config.focus.as_ref() {
        focus.focus(window);
    }
    let plain = !event.modifiers.modified();
    let selected = state
        .borrow()
        .items
        .iter()
        .any(|item| item.index == index && item.selected);
    state.borrow_mut().deferred = None;
    if selected && plain {
        state.borrow_mut().deferred = Some(index);
        if config.cursor != Some(index) {
            select(&SelectionChange::Cursor(index), window, cx);
        }
        return;
    }
    let change = SelectionChange::press(index, &event.modifiers, config.mode)
        .unwrap_or(SelectionChange::Cursor(index));
    select(&change, window, cx);
}

/// A click on item `index` (`clicks` of them in a row): a press that waited
/// selects only it, and a double click (or a single one where the view says
/// so) opens it.
fn click_item(
    config: &Rc<Config>,
    state: &Shared,
    index: usize,
    clicks: usize,
    window: &mut Window,
    cx: &mut App,
) {
    if state.borrow_mut().deferred.take() == Some(index)
        && let Some(select) = config.on_select.as_ref()
    {
        select(&SelectionChange::Only(index), window, cx);
    }
    if let Some(on_activate) = config.on_activate.as_ref()
        && (config.single_click || clicks >= 2)
    {
        on_activate(index, window, cx);
    }
}

/// A press on empty space: a rubber band over nothing (selecting nothing,
/// or with Ctrl or Shift keeping what's there), drawn once it's dragged a
/// little.
fn start_band(
    config: &Rc<Config>,
    state: &Shared,
    event: &MouseDownEvent,
    window: &mut Window,
    cx: &mut App,
) {
    if let Some(focus) = config.focus.as_ref() {
        focus.focus(window);
    }
    let add = event.modifiers.control || event.modifiers.shift;
    if let Some(on_select) = config.on_select.as_ref() {
        let nothing = SelectionChange::Band {
            items: Vec::new(),
            add,
            first: true,
        };
        on_select(&nothing, window, cx);
    }
    let at = event.position - origin(config, state);
    let at = point(f32::from(at.x), f32::from(at.y));
    state.borrow_mut().band = Some(Band {
        start: at,
        end: at,
        pointer: event.position,
        active: false,
        add,
        last_frame: motion::now(),
    });
    window.refresh();
}

/// Where a band held at `pointer` ends, in the grid's coordinates: no
/// further than the view's visible part, and its band margin either side.
fn band_end(config: &Config, state: &Shared, pointer: Point<Pixels>) -> Point<f32> {
    let reach = state.borrow().reach;
    let viewport = scroll_of(config).bounds();
    let (top, bottom) = (
        viewport.top().max(reach.top()),
        viewport.bottom().min(reach.bottom()),
    );
    let pointer = if reach.size.width > px(0.) && bottom > top {
        point(
            pointer.x.clamp(reach.left(), reach.right()),
            pointer.y.clamp(top, bottom),
        )
    } else {
        pointer
    };
    let at = pointer - origin(config, state);
    point(f32::from(at.x), f32::from(at.y))
}

/// The rubber band, drawn over the items and their band margin, following
/// the pointer anywhere in the window and scrolling the view while it's
/// held near or past an edge.
fn band_overlay(config: &Rc<Config>, state: &Shared, style: &Style) -> Option<AnyElement> {
    if !config.band() {
        return None;
    }
    let on_select = config.on_select.clone()?;
    let (config, state) = (config.clone(), state.clone());
    // A light wash of the accent, edged in a lighter accent (a deeper one
    // on the light palette) and set off by a soft glow round it: edged in
    // the accent alone, it was lost over the accent's own folders.
    let edge = if style.light {
        Hsla {
            l: style.accent.l * 0.7,
            ..style.accent
        }
    } else {
        Hsla {
            l: style.accent.l + (1. - style.accent.l) * 0.45,
            ..style.accent
        }
    };
    let fill = edge.opacity(0.12);
    let glow = skaera::black().opacity(if style.light { 0.18 } else { 0.5 });
    let margin = px(config.band_margin);
    Some(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                paint_band(
                    &config,
                    &state,
                    &on_select,
                    bounds,
                    (fill, edge, glow),
                    window,
                    cx,
                )
            },
        )
        .absolute()
        .top_0()
        .bottom_0()
        .left(-margin)
        .right(-margin)
        .into_any_element(),
    )
}

fn paint_band(
    config: &Rc<Config>,
    state: &Shared,
    on_select: &OnSelect,
    bounds: Bounds<Pixels>,
    (fill, edge, glow): (Hsla, Hsla, Hsla),
    window: &mut Window,
    cx: &mut App,
) {
    let Some(mut band) = state.borrow().band else {
        return;
    };
    // Held near or past the top or foot, the view scrolls, and the band
    // grows with it.
    if band.active {
        let scroll = scroll_of(config);
        let viewport = scroll.bounds();
        let speed = autoscroll_speed(
            f32::from(band.pointer.y),
            f32::from(viewport.top()),
            f32::from(viewport.bottom()),
        );
        let now = motion::now();
        let dt = now
            .saturating_duration_since(band.last_frame)
            .as_secs_f32()
            .min(0.05);
        band.last_frame = now;
        if speed != 0. {
            let range = Scrolled::range(&scroll);
            let to = (Scrolled::offset(&scroll) + speed * dt).clamp(-range, 0.);
            Scrolled::set_offset(&scroll, to);
            band.end = band_end(config, state, band.pointer);
            state.borrow_mut().band = Some(band);
            let items = config.layout.items_in(band_rect(&band), config.count);
            on_select(
                &SelectionChange::Band {
                    items,
                    add: band.add,
                    first: false,
                },
                window,
                cx,
            );
            motion::next_frame(window);
        } else {
            state.borrow_mut().band = Some(band);
        }
        let grid = origin(config, state);
        let rect = band_rect(&band);
        let shown = Bounds::new(
            grid + point(px(rect.origin.x), px(rect.origin.y)),
            skaera::size(px(rect.size.width), px(rect.size.height)),
        );
        // On whole device pixels: between them, its thin rounded edge
        // shimmered as it moved (Jellyfiche's).
        let scale = window.scale_factor();
        let snap = |v: Pixels| px((f32::from(v) * scale).round() / scale);
        let clipped = shown.intersect(&bounds);
        let clipped = Bounds::from_corners(
            point(snap(clipped.left()), snap(clipped.top())),
            point(snap(clipped.right()), snap(clipped.bottom())),
        );
        if !clipped.is_empty() {
            let radius = px(BAND_RADIUS)
                .min(clipped.size.width / 2.)
                .min(clipped.size.height / 2.);
            // Drawn outside it only, as every shadow.
            window.paint_shadows(
                clipped,
                skaera::Corners::all(radius),
                &[skaera::BoxShadow {
                    color: glow,
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(10.),
                    spread_radius: px(0.),
                }],
            );
            window.paint_quad(quad(
                clipped,
                radius,
                fill,
                px(1.5),
                edge,
                BorderStyle::default(),
            ));
            window.insert_debug_bounds(&format!("{}-band", config.id), clipped);
        }
    }
    let (moved, released) = (state.clone(), state.clone());
    let (config_move, select_move) = (config.clone(), on_select.clone());
    window.on_mouse_event(move |event: &MouseMoveEvent, _, window, cx| {
        let Some(mut band) = moved.borrow().band else {
            return;
        };
        band.pointer = event.position;
        band.end = band_end(&config_move, &moved, event.position);
        let far = (band.end.x - band.start.x).hypot(band.end.y - band.start.y) > BAND_SLOP;
        band.active |= far;
        band.last_frame = motion::now();
        moved.borrow_mut().band = Some(band);
        if band.active {
            let items = config_move
                .layout
                .items_in(band_rect(&band), config_move.count);
            select_move(
                &SelectionChange::Band {
                    items,
                    add: band.add,
                    first: false,
                },
                window,
                cx,
            );
            window.refresh();
        }
    });
    window.on_mouse_event(move |_: &MouseUpEvent, _, window, _| {
        if released.borrow_mut().band.take().is_some() {
            window.refresh();
        }
    });
}

/// A band's rectangle, whichever way it was drawn.
fn band_rect(band: &Band) -> Bounds<f32> {
    let left = band.start.x.min(band.end.x);
    let top = band.start.y.min(band.end.y);
    Bounds::new(
        point(left, top),
        skaera::size(
            (band.start.x - band.end.x).abs(),
            (band.start.y - band.end.y).abs(),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_spreads_its_spare_room_between_gaps_or_lanes() {
        let gaps = GridLayout::spread_gaps(1000., 200., 300., 20., 30.);
        assert_eq!(gaps.columns, 4);
        assert!((gaps.column_gap - 200. / 3.).abs() < 0.01);
        assert_eq!(gaps.cell_x(3).0 + 200., 1000.);
        let lanes = GridLayout::spread_lanes(1000., 120., 150., 8., 8.);
        assert_eq!(lanes.columns, 7);
        assert!(lanes.lane > 120.);
        // Each item in its lane's middle.
        let (x, width) = lanes.cell_x(1);
        assert!((x - (lanes.lane + 8. + (lanes.lane - 120.) / 2.)).abs() < 0.01);
        assert_eq!(width, Some(120.));
        // Too narrow for one: one anyway.
        assert_eq!(
            GridLayout::spread_gaps(50., 200., 300., 20., 30.).columns,
            1
        );
    }

    #[test]
    fn a_band_touches_the_items_it_crosses() {
        let grid = GridLayout::fixed(4, 100., 100., 10.);
        let rect = |x, y, w, h| Bounds::new(point(x, y), skaera::size(w, h));
        // Across the first two items of the first two rows.
        assert_eq!(
            grid.items_in(rect(50., 50., 100., 100.), 20),
            vec![0, 1, 4, 5]
        );
        // In the gap between columns and rows: nothing.
        assert!(grid.items_in(rect(101., 101., 8., 8.), 20).is_empty());
        // Past the last item of a short last row.
        assert_eq!(grid.items_in(rect(0., 230., 500., 10.), 10), vec![8, 9]);
        // A list's rows by height alone.
        let list = GridLayout::list(40.);
        assert_eq!(list.items_in(rect(900., 30., 1., 60.), 10), vec![0, 1, 2]);
        assert!(list.items_in(rect(0., -50., 10., 10.), 10).is_empty());
    }
}
