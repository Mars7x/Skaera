//! The element a view draws each of its items as, and each row of a grid:
//! placed by the view, telling screen readers its role and states, and
//! painting the item's fill under its content, with no state of its own
//! between frames.
//!
//! A `div` with an id looks its state up three times a frame, and an item
//! drawn as divs (a lane round it, the item, a canvas for its fill, a box
//! round its content) was four elements where an app's own grid had one.
//! Item by item, that made the keyboard in Aera's folder of 50,000 files 15%
//! slower (each key draws the window). A cell is one element, and what
//! carries over between frames (the pointer, a press, a fill's fade) is
//! kept once for the whole view ([`super::view`]).

use super::view::{DrawnItem, FillState, OnIndex, paint_fill};
use crate::press::Fill;
use skaero::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, HitboxBehavior,
    InspectorElementId, IntoElement, LayoutId, Pixels, Refineable, Role, Style, StyleRefinement,
    Styled, Window, accesskit,
};
use std::panic::Location;

/// What screen readers hear of a cell, besides its role.
#[derive(Default)]
pub(crate) struct Spoken {
    pub label: Option<skaero::SharedString>,
    pub description: Option<skaero::SharedString>,
    pub selected: Option<bool>,
    /// Its place in a list and the list's length, counting from one.
    pub position: Option<(usize, usize)>,
    pub row: Option<usize>,
    pub column: Option<usize>,
}

/// An item's fill, painted under its content from the view's pointer and
/// fades: the item's index, and its colours.
pub(crate) struct CellFill {
    pub state: FillState,
    pub index: usize,
    pub fill: Fill,
}

/// An item, or a grid's row: `cell(id, role)`, styled as a div is, holding
/// the item's content and anything over it.
pub(crate) struct Cell {
    id: ElementId,
    role: Role,
    style: StyleRefinement,
    spoken: Spoken,
    /// Its index, when it takes presses: its hitbox goes to the view's
    /// pointer, which finds the item under it from them.
    hit: Option<(FillState, usize, bool)>,
    fill: Option<CellFill>,
    /// Drawn faded (a cut file): its content at half opacity, its fill not.
    dimmed: bool,
    /// What a screen reader's click does (opens it), if anything: the
    /// view's `on_activate`, and this item's index.
    on_click: Option<(OnIndex, usize)>,
    children: Vec<AnyElement>,
}

/// A cell called `id` (an item's place, or a row's), in `role`.
pub(crate) fn cell(id: ElementId, role: Role) -> Cell {
    Cell {
        id,
        role,
        style: StyleRefinement::default(),
        spoken: Spoken::default(),
        hit: None,
        fill: None,
        dimmed: false,
        on_click: None,
        children: Vec::new(),
    }
}

impl Cell {
    /// What screen readers hear of it.
    pub fn spoken(mut self, spoken: Spoken) -> Self {
        self.spoken = spoken;
        self
    }

    /// Its hitbox goes to the view as item `index`'s, `selected` or not.
    pub fn hit(mut self, state: &FillState, index: usize, selected: bool) -> Self {
        self.hit = Some((state.clone(), index, selected));
        self
    }

    /// Its fill, under its content.
    pub fn fill(mut self, fill: Option<CellFill>) -> Self {
        self.fill = fill;
        self
    }

    /// Its content (the first child) faded.
    pub fn dimmed(mut self, dimmed: bool) -> Self {
        self.dimmed = dimmed;
        self
    }

    /// What a screen reader's click on it does: `on_click(index)`.
    pub fn on_click(mut self, on_click: Option<(OnIndex, usize)>) -> Self {
        self.on_click = on_click;
        self
    }

    /// Adds `child`, after (over) those already there.
    pub fn child(mut self, child: impl IntoElement) -> Self {
        self.children.push(child.into_any_element());
        self
    }

    /// Adds `children`, after (over) those already there.
    pub fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.children
            .extend(children.into_iter().map(IntoElement::into_any_element));
        self
    }
}

impl Styled for Cell {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl IntoElement for Cell {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Cell {
    type RequestLayoutState = ();
    type PrepaintState = Option<skaero::Hitbox>;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn a11y_role(&self) -> Option<accesskit::Role> {
        Some(self.role)
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        let spoken = &self.spoken;
        if let Some(label) = &spoken.label {
            node.set_label(label.to_string());
        }
        if let Some(description) = &spoken.description {
            node.set_description(description.to_string());
        }
        if let Some(selected) = spoken.selected {
            node.set_selected(selected);
        }
        if let Some((position, size)) = spoken.position {
            node.set_position_in_set(position);
            node.set_size_of_set(size);
        }
        if let Some(row) = spoken.row {
            node.set_row_index(row);
        }
        if let Some(column) = spoken.column {
            node.set_column_index(column);
        }
        if self.on_click.is_some() {
            node.add_action(accesskit::Action::Click);
        }
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let children: Vec<LayoutId> = self
            .children
            .iter_mut()
            .map(|child| child.request_layout(window, cx))
            .collect();
        let mut style = Style::default();
        style.refine(&self.style);
        (window.request_layout(style, children, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<skaero::Hitbox> {
        let hitbox = self.hit.as_ref().map(|(state, index, selected)| {
            let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            state.borrow_mut().items.push(DrawnItem {
                index: *index,
                selected: *selected,
                hitbox: hitbox.clone(),
            });
            hitbox
        });
        for child in &mut self.children {
            child.prepaint(window, cx);
        }
        hitbox
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        hitbox: &mut Option<skaero::Hitbox>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(fill) = self.fill.as_ref() {
            paint_fill(fill, bounds, hitbox.as_ref(), window);
        }
        if let (Some((on_click, index)), Some(id)) = (self.on_click.take(), id)
            && window.accessibility_active()
        {
            window.on_a11y_action(
                id.accesskit_node_id(),
                accesskit::Action::Click,
                move |_, window, cx| on_click(index, window, cx),
            );
        }
        let mut children = self.children.iter_mut();
        if let Some(content) = children.next() {
            let opacity = self.dimmed.then_some(0.5);
            window.with_element_opacity(opacity, |window| content.paint(window, cx));
        }
        for child in children {
            child.paint(window, cx);
        }
    }
}
