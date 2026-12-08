//! What [`crate::ListView`], [`crate::GridView`] and [`crate::ColumnView`]
//! share: windowing (only the rows on screen are built), each item's
//! fill, roles and states, selection by press and rubber band, the
//! keyboard, and the keyboard's place for screen readers.
//!
//! Windowing comes two ways. A view that scrolls itself is a core
//! `uniform_list`, every row the same height, built only for the rows in
//! view. A view in a page that scrolls as a whole (Skiff's library under
//! its header) builds its rows through [`LazyRows`], given the page's
//! scroll. Either way the pictures of items not built aren't asked for, so
//! the image loader never decodes them, and those scrolled away are
//! cancelled before they're decoded (`docs/images.md`).

use super::dnd::drop_highlight;
use super::lazy::{LazyLayout, LazyRows};
use super::scrollbar::{Scrolled, autoscroll_speed};
use super::scrolled_window::reveal;
use super::selection::{KeyAction, SelectionChange, SelectionMode, Shape, TypeAhead, key_action};
use crate::focus::Ring;
use crate::motion;
use crate::press::{Fill, press_fill};
use crate::style::Style;
use skaero::prelude::*;
use skaero::{
    AnyElement, App, BorderStyle, Bounds, ClickEvent, Div, ElementId, FocusHandle, Hsla,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollHandle,
    SharedString, Stateful, UniformListScrollHandle, Window, canvas, div, point, px, quad,
    uniform_list,
};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

/// How far the pointer moves from a press on empty space before it's a
/// rubber band.
const BAND_SLOP: f32 = 3.;
/// A rubber band's corners.
const BAND_RADIUS: f32 = 10.;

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
    /// so the grid meets its padding on both sides (Skiff's library).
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
    /// middle (Aera's file grid).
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
type OnIndex = Rc<dyn Fn(usize, &mut Window, &mut App)>;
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
            padding: (0., 0., 0.),
            columns: None,
        }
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

/// What a view keeps between frames.
#[derive(Default)]
struct ViewState {
    typing: TypeAhead,
    band: Option<Band>,
    /// The grid's top left in the window, last frame.
    origin: Point<Pixels>,
    /// A press on a selected item, which selects only it when it's let go
    /// without a drag (a drag carries the whole selection).
    deferred: Option<usize>,
}

type Shared = Rc<RefCell<ViewState>>;

/// The id of item `index`.
pub(crate) fn item_id(index: usize) -> ElementId {
    ElementId::named_usize("item", index)
}

/// The id of row `row` in a grid.
fn row_id(row: usize) -> ElementId {
    ElementId::named_usize("row", row)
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
    let config = Rc::new(config);
    let style = style.clone();
    let rows = config.layout.rows(config.count);
    let role = match config.kind {
        Kind::List => skaero::Role::List,
        Kind::Grid => skaero::Role::Grid,
        Kind::Table { .. } => skaero::Role::Table,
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
            row_element(&config, &state, &style, row, window, cx)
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
            container_events(list, &config, &state).into_any_element()
        }
        Windowing::InPage(lazy, scroll) => {
            let mut built: Vec<AnyElement> = lazy.rows(
                config.id.clone(),
                rows,
                LazyLayout {
                    estimate: config.layout.pitch(),
                    gap: config.layout.row_gap,
                    from_end: false,
                },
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
                .gap(px(config.layout.row_gap))
                .children(built);
            let grid = decorate(grid, &config, role, active, rows);
            container_events(grid, &config, &state).into_any_element()
        }
    };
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
                .child(body)
                .children(band),
        )
        .into_any_element()
}

/// The container's role, states and keyboard place.
fn decorate<E: StatefulInteractiveElement>(
    element: E,
    config: &Config,
    role: skaero::Role,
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

/// The scroll the view moves through.
fn scroll_of(config: &Config) -> ScrollHandle {
    match &config.windowing {
        Windowing::Own(handle) => handle.0.borrow().base_handle.clone(),
        Windowing::InPage(_, scroll) => scroll.clone(),
    }
}

/// Scrolls item `index` into view, eased.
fn reveal_item(config: &Config, state: &Shared, index: usize) {
    let scroll = scroll_of(config);
    let top = config.layout.cell_y(index);
    // The grid's top within the scrolled content.
    let start = f32::from(origin(config, state).y - scroll.bounds().top() - scroll.offset().y);
    reveal(
        &scroll,
        start + top,
        start + top + config.layout.cell_height,
    );
}

/// The rubber band, the keyboard and type-ahead on the view's container.
fn container_events<E: InteractiveElement + 'static>(
    element: E,
    config: &Rc<Config>,
    state: &Shared,
) -> E {
    let mut element = element;
    if config.rubber_band
        && config.mode == SelectionMode::Multiple
        && let Some(on_select) = config.on_select.clone()
    {
        let (config, state) = (config.clone(), state.clone());
        drop(on_select);
        element = element.on_mouse_down(
            MouseButton::Left,
            move |event: &MouseDownEvent, window, _| {
                if let Some(focus) = config.focus.as_ref() {
                    focus.focus(window);
                }
                let at = event.position - origin(&config, &state);
                let at = point(f32::from(at.x), f32::from(at.y));
                state.borrow_mut().band = Some(Band {
                    start: at,
                    end: at,
                    pointer: event.position,
                    active: false,
                    add: event.modifiers.control || event.modifiers.shift,
                    last_frame: motion::now(),
                });
                window.refresh();
            },
        );
    }
    if config.focus.is_some() {
        let (config, state) = (config.clone(), state.clone());
        element = element.on_key_down(move |event, window, cx| {
            let shape = Shape {
                count: config.count,
                columns: config.layout.columns.max(1),
                page_rows: page_rows(&config),
            };
            let keystroke = &event.keystroke;
            match key_action(keystroke, config.cursor, shape, config.mode) {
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
                        on_activate(at, window, cx);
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
                        state.typing.push(text, Instant::now());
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
        });
    }
    element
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
    row: usize,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let layout = config.layout;
    let columns = layout.columns.max(1);
    let first = row * columns;
    let end = (first + columns).min(config.count);
    match config.kind {
        Kind::Grid => div()
            .id(row_id(row))
            .role(skaero::Role::Row)
            .aria_row_index(row)
            .flex()
            .flex_none()
            .w_full()
            .h(px(layout.pitch()))
            .pb(px(layout.row_gap))
            .gap(px(layout.column_gap))
            .children((first..end).map(|index| {
                div()
                    .w(px(layout.lane))
                    .h(px(layout.cell_height))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(item_element(config, state, style, index, row, window, cx))
            }))
            .into_any_element(),
        Kind::List | Kind::Table { .. } => div()
            .w_full()
            .h(px(layout.pitch()))
            .pb(px(layout.row_gap))
            .child(item_element(config, state, style, first, row, window, cx))
            .into_any_element(),
    }
}

/// Item `index`, as the app draws it, with its fill, states and presses.
fn item_element(
    config: &Rc<Config>,
    state: &Shared,
    style: &Style,
    index: usize,
    row: usize,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let Item {
        content,
        label,
        selected,
        dimmed,
        drop_target,
        description,
        cells,
    } = (config.item)(index, window, cx);
    let content = match (&config.columns, cells.is_empty()) {
        (Some(columns), false) => super::column_view::cells(columns, cells),
        _ => content,
    };
    let layout = config.layout;
    let selectable = config.mode != SelectionMode::None;
    let mut item = div()
        .id(item_id(index))
        .relative()
        .flex_none()
        .h(px(layout.cell_height))
        .map(|item| match layout.cell_width {
            Some(width) => item.w(px(width)),
            None => item.w_full(),
        })
        .aria_label(label)
        .when_some(description, |item, description| {
            item.aria_description(description)
        })
        .when(selectable, |item| item.aria_selected(selected));
    item = match config.kind {
        Kind::List => item
            .role(skaero::Role::ListItem)
            .aria_position_in_set(index + 1)
            .aria_size_of_set(config.count),
        Kind::Grid => item
            .role(skaero::Role::GridCell)
            .aria_row_index(row)
            .aria_column_index(index % layout.columns.max(1)),
        // Below the header, the first row.
        Kind::Table { .. } => item.role(skaero::Role::Row).aria_row_index(index + 1),
    };
    if let Some(radius) = config.fill_radius {
        item = item.child(press_fill(
            "fill",
            Fill {
                rest: if selected {
                    style.selected
                } else {
                    style.fill.opacity(0.)
                },
                hover: if selected { style.selected } else { style.fill },
                pressed: style.window_button_hover,
                radius,
                spring: false,
            },
        ));
    }
    if drop_target {
        item = item.child(drop_highlight(config.fill_radius.unwrap_or(12.), style));
    }
    item = item.child(
        div()
            .relative()
            .size_full()
            .when(dimmed, |content| content.opacity(0.5))
            .child(content),
    );
    if config.cursor == Some(index)
        && let (Some(ring), Some(focus)) = (config.ring.as_ref(), config.focus.as_ref())
    {
        item = item.child(ring.marker(
            ElementId::Name(format!("{}-cursor", config.id).into()),
            config.fill_radius.unwrap_or(12.),
            Some(focus.clone()),
        ));
    }
    item_presses(item, config, state, index, selected)
}

/// A press selects (on the way down, so a drag carries the selection; a
/// plain press on a selected item waits for the release, so dragging
/// several keeps them); a double click, or a single one where the view
/// says so, activates.
fn item_presses(
    item: Stateful<Div>,
    config: &Rc<Config>,
    state: &Shared,
    index: usize,
    selected: bool,
) -> Stateful<Div> {
    let mut item = item;
    if let Some(on_select) = config.on_select.clone() {
        let (config_down, state_down) = (config.clone(), state.clone());
        let select = on_select.clone();
        item = item.on_mouse_down(
            MouseButton::Left,
            move |event: &MouseDownEvent, window, cx| {
                // Not the start of a rubber band.
                cx.stop_propagation();
                if let Some(focus) = config_down.focus.as_ref() {
                    focus.focus(window);
                }
                let plain = !event.modifiers.modified();
                state_down.borrow_mut().deferred = None;
                if selected && plain {
                    state_down.borrow_mut().deferred = Some(index);
                    if config_down.cursor != Some(index) {
                        select(&SelectionChange::Cursor(index), window, cx);
                    }
                    return;
                }
                let change = SelectionChange::press(index, &event.modifiers, config_down.mode)
                    .unwrap_or(SelectionChange::Cursor(index));
                select(&change, window, cx);
            },
        );
        let state_click = state.clone();
        item = item.on_click(move |_: &ClickEvent, window, cx| {
            if state_click.borrow_mut().deferred.take() == Some(index) {
                on_select(&SelectionChange::Only(index), window, cx);
            }
        });
    }
    if let Some(on_activate) = config.on_activate.clone() {
        let single = config.single_click;
        item = item.on_click(move |event: &ClickEvent, window, cx| {
            let count = match event {
                ClickEvent::Mouse(mouse) => mouse.down.click_count,
                // Enter or Space on it, or a screen reader's click.
                _ => 2,
            };
            if single || count >= 2 {
                on_activate(index, window, cx);
            }
        });
    }
    item
}

/// The rubber band, drawn over the items, following the pointer anywhere
/// in the window and scrolling the view while it's held near or past an
/// edge.
fn band_overlay(config: &Rc<Config>, state: &Shared, style: &Style) -> Option<AnyElement> {
    let on_select = config.on_select.clone()?;
    if !config.rubber_band || config.mode != SelectionMode::Multiple {
        return None;
    }
    let (config, state) = (config.clone(), state.clone());
    let (fill, edge) = (style.accent.opacity(0.18), style.accent);
    Some(
        canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                paint_band(&config, &state, &on_select, bounds, fill, edge, window, cx)
            },
        )
        .absolute()
        .inset_0()
        .into_any_element(),
    )
}

#[allow(clippy::too_many_arguments)]
fn paint_band(
    config: &Rc<Config>,
    state: &Shared,
    on_select: &OnSelect,
    bounds: Bounds<Pixels>,
    fill: Hsla,
    edge: Hsla,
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
            let at = band.pointer - origin(config, state);
            band.end = point(f32::from(at.x), f32::from(at.y));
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
            skaero::size(px(rect.size.width), px(rect.size.height)),
        );
        let clipped = shown.intersect(&bounds);
        if !clipped.is_empty() {
            let radius = px(BAND_RADIUS)
                .min(clipped.size.width / 2.)
                .min(clipped.size.height / 2.);
            window.paint_quad(quad(
                clipped,
                radius,
                fill,
                px(1.5),
                edge,
                BorderStyle::default(),
            ));
        }
    }
    let (moved, released) = (state.clone(), state.clone());
    let (config_move, select_move) = (config.clone(), on_select.clone());
    let select_up = on_select.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, _, window, cx| {
        let Some(mut band) = moved.borrow().band else {
            return;
        };
        band.pointer = event.position;
        let at = event.position - origin(&config_move, &moved);
        band.end = point(f32::from(at.x), f32::from(at.y));
        let far = (band.end.x - band.start.x).hypot(band.end.y - band.start.y) > BAND_SLOP;
        let first = far && !band.active;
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
                    first,
                },
                window,
                cx,
            );
            window.refresh();
        }
    });
    window.on_mouse_event(move |_: &MouseUpEvent, _, window, cx| {
        let Some(band) = released.borrow_mut().band.take() else {
            return;
        };
        // A press on empty space that didn't become a band selects
        // nothing (with Ctrl or Shift, it keeps what's there).
        if !band.active && !band.add {
            select_up(&SelectionChange::Clear, window, cx);
        }
        window.refresh();
    });
}

/// A band's rectangle, whichever way it was drawn.
fn band_rect(band: &Band) -> Bounds<f32> {
    let left = band.start.x.min(band.end.x);
    let top = band.start.y.min(band.end.y);
    Bounds::new(
        point(left, top),
        skaero::size(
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
        let rect = |x, y, w, h| Bounds::new(point(x, y), skaero::size(w, h));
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
