//! A table: a header of column titles over a list whose rows hold a cell for
//! each column.
//!
//! The header ([`ColumnViewHeader`], also usable alone over rows an app
//! lays out itself) is plain labels in small semibold type, muted; the
//! column the rows are sorted by is in the text colour with an arrow (up
//! ascending, down descending). A title lights under the pointer; a press
//! sorts by it, and on the sorted one reverses it ([`ColumnViewHeader::on_sort`]:
//! the app sorts). Columns are a set width, or fill what's left; columns
//! of numbers sit at their end. Columns don't resize: an app hides the
//! ones that don't fit a narrow window (Jellyfiche's list keeps its name and
//! type at a phone's width).
//!
//! The rows are [`crate::ListView`]'s, selected and moved through alike.
//!
//! Screen readers hear a table, its header a row of column headers (each
//! a button, the sorted one saying which way), each row a row named by the
//! app, saying whether it's selected, its cells cells. Each title is a Tab
//! stop that Enter and Space sort by.

use super::list_view::collection_methods;
use super::selection::{SelectionChange, SelectionMode};
use super::view::{Config, GridLayout, Item, Kind, Windowing, build};
use crate::focus::Ring;
use crate::icons::icon;
use crate::press::{Fill, press_fill};
use crate::style::{Style, text};
use skaera::prelude::*;
use skaera::{
    AnyElement, App, Div, ElementId, FocusHandle, FontWeight, SharedString, Stateful, Window, div,
    px,
};
use std::ops::Range;
use std::rc::Rc;

/// The header's height.
pub const HEADER_HEIGHT: f32 = 36.;
/// The room between columns.
pub const COLUMN_GAP: f32 = 8.;

/// A column: its title, and how wide it is.
#[derive(Clone, Debug)]
pub struct Column {
    id: SharedString,
    title: SharedString,
    width: Option<f32>,
    end: bool,
    sortable: bool,
}

impl Column {
    /// The column called `id` (its title's element id and debug
    /// selector), titled `title`, filling the room the others leave.
    pub fn new(id: impl Into<SharedString>, title: impl Into<SharedString>) -> Column {
        Column {
            id: id.into(),
            title: title.into(),
            width: None,
            end: false,
            sortable: true,
        }
    }

    /// A set width, in points.
    pub fn width(mut self, width: f32) -> Column {
        self.width = Some(width);
        self
    }

    /// Its title and cells at its end: a column of numbers.
    pub fn end(mut self) -> Column {
        self.end = true;
        self
    }

    /// Whether the rows can be sorted by it (yes unless said).
    pub fn sortable(mut self, sortable: bool) -> Column {
        self.sortable = sortable;
        self
    }

    fn sized<E: Styled>(&self, element: E) -> E {
        match self.width {
            Some(width) => element.w(px(width)).flex_none(),
            None => element.flex_1().min_w_0(),
        }
    }
}

/// Which way the rows are sorted by a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortOrder {
    Ascending,
    Descending,
}

type OnSort = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// A column view's header: `ColumnViewHeader::new(id, columns)`.
#[derive(IntoElement)]
pub struct ColumnViewHeader {
    id: SharedString,
    columns: Rc<[Column]>,
    sorted: Option<(usize, SortOrder)>,
    inset: (f32, f32),
    on_sort: Option<OnSort>,
    ring: Option<Ring>,
}

impl ColumnViewHeader {
    /// The header called `id`, of `columns`.
    pub fn new(id: impl Into<SharedString>, columns: impl IntoIterator<Item = Column>) -> Self {
        ColumnViewHeader {
            id: id.into(),
            columns: columns.into_iter().collect(),
            sorted: None,
            inset: (8., 8.),
            on_sort: None,
            ring: None,
        }
    }

    /// The column the rows are sorted by, and which way.
    pub fn sorted(mut self, sorted: Option<(usize, SortOrder)>) -> Self {
        self.sorted = sorted;
        self
    }

    /// The room before the first column and after the last, to line up
    /// with the rows' cells.
    pub fn inset(mut self, start: f32, end: f32) -> Self {
        self.inset = (start, end);
        self
    }

    /// What a press on a sortable title does, given its column: the app
    /// sorts by it, or reverses the sort if it's the sorted one.
    pub fn on_sort(mut self, on_sort: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_sort = Some(Rc::new(on_sort));
        self
    }

    /// The window's focus ring, round the title the keyboard is on.
    pub fn focus_ring(mut self, ring: &Ring) -> Self {
        self.ring = Some(ring.clone());
        self
    }

    /// The header drawn in `style`.
    pub fn build(self, style: &Style) -> Stateful<Div> {
        let ColumnViewHeader {
            id,
            columns,
            sorted,
            inset: (start, end),
            on_sort,
            ring,
        } = self;
        let selector = id.clone();
        div()
            .id(ElementId::Name(id))
            .debug_selector(move || selector.to_string())
            .role(skaera::Role::Row)
            .aria_row_index(0)
            // Presses here are for the titles, not a rubber band.
            .on_mouse_down(skaera::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .flex_none()
            .flex()
            .items_center()
            .gap(px(COLUMN_GAP))
            .h(px(HEADER_HEIGHT))
            .pl(px(start))
            .pr(px(end))
            .text_size(text::CAPTION.px())
            .font_weight(FontWeight::SEMIBOLD)
            .children(columns.iter().enumerate().map(|(index, column)| {
                let order = sorted
                    .filter(|(at, _)| *at == index)
                    .map(|(_, order)| order);
                title(column, index, order, on_sort.clone(), ring.clone(), style)
            }))
    }
}

impl RenderOnce for ColumnViewHeader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style)
    }
}

/// A column's title: plain words, the sorted one with its arrow.
fn title(
    column: &Column,
    index: usize,
    order: Option<SortOrder>,
    on_sort: Option<OnSort>,
    ring: Option<Ring>,
    style: &Style,
) -> Div {
    let sortable = column.sortable && on_sort.is_some();
    let selector = column.id.clone();
    let mut label = div()
        .id(ElementId::Name(column.id.clone()))
        .debug_selector(move || selector.to_string())
        .role(skaera::Role::ColumnHeader)
        .aria_label(column.title.clone())
        .aria_column_index(index)
        .relative()
        .h(px(28.))
        .px(px(8.))
        .flex()
        .items_center()
        .gap(px(4.))
        .rounded(px(crate::style::radius::HIGHLIGHT))
        .text_color(if order.is_some() {
            style.text
        } else {
            style.muted
        })
        .when(column.end, |label| label.justify_end())
        .when_some(order, |label, order| {
            label.aria_sort(match order {
                SortOrder::Ascending => skaera::accesskit::SortDirection::Ascending,
                SortOrder::Descending => skaera::accesskit::SortDirection::Descending,
            })
        })
        .when(sortable, |label| {
            label.child(press_fill(
                "fill",
                Fill {
                    rest: style.hover.opacity(0.),
                    hover: style.hover,
                    pressed: style.pressed,
                    radius: crate::style::radius::HIGHLIGHT,
                    spring: false,
                },
            ))
        })
        .child(div().relative().truncate().child(column.title.clone()))
        .children(order.map(|order| {
            icon(
                match order {
                    SortOrder::Ascending => "pan-up",
                    SortOrder::Descending => "pan-down",
                },
                14.,
            )
            .relative()
        }));
    if sortable && let Some(on_sort) = on_sort {
        label = label
            .tab_index(0)
            .on_click(move |_, window, cx| on_sort(index, window, cx));
    }
    // The title's pill is as wide as its words; its column, as the cells'.
    column.sized(
        div()
            .flex()
            .when(column.end, |cell| cell.justify_end())
            .child(Title { id: column.id.clone(), label, ring: ring.filter(|_| sortable) }),
    )
}

/// A title, with the focus ring once there's an app to ask for its focus.
#[derive(IntoElement)]
struct Title {
    id: SharedString,
    label: Stateful<Div>,
    ring: Option<Ring>,
}

impl RenderOnce for Title {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        match self.ring {
            Some(ring) => {
                ring.control(self.label, self.id.into(), crate::style::radius::HIGHLIGHT, cx)
            }
            None => self.label,
        }
    }
}

/// A row's cells, laid out by `columns`.
pub(crate) fn cells(columns: &[Column], cells: Vec<AnyElement>) -> AnyElement {
    div()
        .size_full()
        .flex()
        .items_center()
        .gap(px(COLUMN_GAP))
        .px(px(8.))
        .children(
            cells
                .into_iter()
                .zip(columns)
                .enumerate()
                .map(|(index, (cell, column))| {
                    column.sized(
                        div()
                            .id(ElementId::named_usize("cell", index))
                            .role(skaera::Role::Cell)
                            .aria_column_index(index)
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .px(px(8.))
                            .overflow_hidden()
                            .when(column.end, |cell| cell.justify_end())
                            .child(cell),
                    )
                }),
        )
        .into_any_element()
}

/// A table: `ColumnView::new(id, &scroll, count, row_height, columns,
/// |index, window, cx| Item::row(name, cells))`.
#[derive(IntoElement)]
pub struct ColumnView {
    config: Config,
    header: ColumnViewHeader,
}

impl ColumnView {
    /// The table called `id`, windowed through `windowing`, of `count`
    /// rows `row_height` tall under a header of `columns`, each row drawn by
    /// `row` ([`Item::row`], a cell a column).
    pub fn new(
        id: impl Into<SharedString>,
        windowing: impl Into<Windowing>,
        count: usize,
        row_height: f32,
        columns: impl IntoIterator<Item = Column>,
        row: impl Fn(usize, &mut Window, &mut App) -> Item + 'static,
    ) -> Self {
        let id = id.into();
        let header = ColumnViewHeader::new(format!("{id}-header"), columns).inset(12., 12.);
        let mut config = Config::new(
            id,
            Kind::Table {
                columns: header.columns.len(),
            },
            count,
            GridLayout::list(row_height),
            windowing.into(),
            Rc::new(row),
        );
        config.columns = Some(header.columns.clone());
        config.padding = (4., 4., 8.);
        ColumnView { config, header }
    }

    /// The column the rows are sorted by, and which way.
    pub fn sorted(mut self, sorted: Option<(usize, SortOrder)>) -> Self {
        self.header = self.header.sorted(sorted);
        self
    }

    /// What a press on a column's title does ([`ColumnViewHeader::on_sort`]).
    pub fn on_sort(mut self, on_sort: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.header = self.header.on_sort(on_sort);
        self
    }

    collection_methods!();

    /// The table drawn in `style`.
    pub fn build(self, style: &Style, window: &mut Window, cx: &mut App) -> AnyElement {
        let mut header = self.header;
        header.ring = header.ring.or(self.config.ring.clone());
        let header = header.build(style).into_any_element();
        build(self.config, Some(header), style, window, cx)
    }
}

impl RenderOnce for ColumnView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = cx.global::<Style>().clone();
        self.build(&style, window, cx)
    }
}
