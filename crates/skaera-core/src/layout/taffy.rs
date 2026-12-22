use crate::collections::{FxHashMap, FxHashSet};
use crate::{
    AbsoluteLength, App, Bounds, DefiniteLength, Edges, Length, Pixels, Point, Size, Style, Window,
    point, size,
};
use smallvec::SmallVec;
use std::{any::Any, fmt::Debug, ops::Range, rc::Rc};
use taffy::{
    TaffyTree, TraversePartialTree as _,
    geometry::{Point as TaffyPoint, Rect as TaffyRect, Size as TaffySize},
    style::AvailableSpace as TaffyAvailableSpace,
    tree::NodeId,
};

type NodeMeasureFn = Box<
    dyn FnMut(
        Size<Option<Pixels>>,
        Size<AvailableSpace>,
        &mut Window,
        &mut App,
    ) -> Size<Pixels>,
>;

struct NodeContext {
    measure: NodeMeasureFn,
    /// What the measure depends on, if its element says: the same node is
    /// measured alike in a later frame.
    key: Option<Box<dyn LayoutKey>>,
    /// What the element kept of its measurement, handed to the element that
    /// reuses the node in a later frame.
    kept: Option<Rc<dyn Any>>,
}

/// What a measured element's size depends on (its text and font, say),
/// compared with what an earlier frame's had.
pub trait LayoutKey: Any {
    /// Whether `other` is this same key.
    fn same_as(&self, other: &dyn LayoutKey) -> bool;
    /// Itself, to compare by type.
    fn as_any(&self) -> &dyn Any;
}

impl<T: Any + PartialEq> LayoutKey for T {
    fn same_as(&self, other: &dyn LayoutKey) -> bool {
        other.as_any().downcast_ref::<T>() == Some(self)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Layout nodes live from one frame to the next. The n-th node a frame
/// requests reuses the previous frame's n-th when it's built the same (the
/// same style and children, or a measured leaf with the same key), so what
/// Taffy cached for it and everything under it still holds: a frame that
/// changes no layout (scrolling, hovering, an animation's colour) computes
/// almost none, where rebuilding the tree each frame computed it all. A node
/// built differently is made anew, so an element added or removed costs only
/// reuse, never correctness.
pub struct TaffyLayoutEngine {
    taffy: TaffyTree<NodeContext>,
    absolute_layout_bounds: FxHashMap<LayoutId, Bounds<Pixels>>,
    computed_layouts: FxHashSet<LayoutId>,
    /// This frame's nodes, in the order they were requested.
    requested: Vec<NodeId>,
    /// The previous frame's, in the same order: those this frame doesn't
    /// reuse are removed as the next begins.
    previous: Vec<NodeId>,
    /// Each node's parent this frame. Taffy's own links aren't used: removing
    /// a node no longer used clears the link of a child that was reused
    /// under a new parent.
    parents: FxHashMap<NodeId, NodeId>,
    /// The nodes kept this frame whose layout Taffy cached is cleared (a
    /// leaf measuring something new): a node kept over one clears its own
    /// as it's requested, and so on up. Taffy clears up its own parent
    /// links too, but those aren't kept (see `parents`).
    relaid: FxHashSet<NodeId>,
    /// The scale factor the kept nodes were laid out at. Taffy works in
    /// device pixels, so what it cached at another scale is in other units:
    /// the first frame at a new scale reuses nothing (`fresh`).
    scale_factor: Option<f32>,
    /// This frame is at a new scale: no node from the last is reused.
    fresh: bool,
}

const EXPECT_MESSAGE: &str = "we should avoid taffy layout errors by construction if possible";

impl TaffyLayoutEngine {
    pub fn new() -> Self {
        let mut taffy = TaffyTree::new();
        taffy.disable_rounding(); // Preserve symmetric press geometry; primitives handle rasterization.
        TaffyLayoutEngine {
            taffy,
            absolute_layout_bounds: FxHashMap::default(),
            computed_layouts: FxHashSet::default(),
            requested: Vec::new(),
            previous: Vec::new(),
            parents: FxHashMap::default(),
            relaid: FxHashSet::default(),
            scale_factor: None,
            fresh: false,
        }
    }

    /// Begins a frame: the last frame's nodes are there to be reused; those
    /// from the frame before that it didn't reuse go.
    pub fn clear(&mut self) {
        // A node is only ever reused at its own place in the order, so one
        // kept is the one this frame requested at that place.
        // Parents first (they were requested after their children): Taffy
        // clears a removed node's children's links, which must still exist.
        for (place, node) in self.previous.drain(..).enumerate().rev() {
            if self.requested.get(place) != Some(&node) {
                self.taffy.remove(node).expect(EXPECT_MESSAGE);
            }
        }
        std::mem::swap(&mut self.previous, &mut self.requested);
        self.parents.clear();
        self.relaid.clear();
        self.absolute_layout_bounds.clear();
        self.computed_layouts.clear();
        self.fresh = false;
    }

    /// Notes the scale this frame lays out at: at a new one (a window
    /// moved to another display, or told its scale after opening, as a
    /// popup is), nothing laid out at the old one is reused.
    fn at_scale(&mut self, scale_factor: f32) {
        if self.scale_factor != Some(scale_factor) {
            self.fresh = self.scale_factor.is_some();
            self.scale_factor = Some(scale_factor);
        }
    }

    /// The previous frame's node at this one's place in the order, if it was
    /// built with `style` and `children`, and (for a measured leaf) `key`.
    fn reusable(
        &self,
        style: &taffy::style::Style,
        children: &[LayoutId],
        key: Option<&dyn LayoutKey>,
    ) -> Option<NodeId> {
        if self.fresh {
            return None;
        }
        let node = *self.previous.get(self.requested.len())?;
        let same_measure = match (self.taffy.get_node_context(node), key) {
            (None, None) => true,
            (Some(context), Some(key)) => {
                context.key.as_deref().is_some_and(|kept| kept.same_as(key))
            }
            _ => false,
        };
        let same_children = self.taffy.child_count(node) == children.len()
            && children
                .iter()
                .enumerate()
                .all(|(index, child)| self.taffy.child_at_index(node, index).ok() == Some(child.0));
        (same_measure && same_children && self.taffy.style(node).ok() == Some(style))
            .then_some(node)
    }

    /// The previous frame's node at this one's place in the order, if it
    /// was a measured leaf with `style`, measuring anything.
    fn remeasured(&self, style: &taffy::style::Style) -> Option<NodeId> {
        if self.fresh {
            return None;
        }
        let node = *self.previous.get(self.requested.len())?;
        (self.taffy.get_node_context(node).is_some()
            && self.taffy.child_count(node) == 0
            && self.taffy.style(node).ok() == Some(style))
        .then_some(node)
    }

    /// Notes `node` as this frame's next, the parent of `children`.
    fn requested(&mut self, node: NodeId, children: &[LayoutId]) -> LayoutId {
        self.requested.push(node);
        for child in children {
            self.parents.insert(child.0, node);
        }
        node.into()
    }

    pub fn request_layout(
        &mut self,
        style: Style,
        rem_size: Pixels,
        scale_factor: f32,
        children: &[LayoutId],
    ) -> LayoutId {
        self.at_scale(scale_factor);
        let taffy_style = style.to_taffy(rem_size, scale_factor);
        if let Some(node) = self.reusable(&taffy_style, children, None) {
            if !self.relaid.is_empty() && children.iter().any(|child| self.relaid.contains(&child.0)) {
                self.taffy.mark_dirty(node).expect(EXPECT_MESSAGE);
                self.relaid.insert(node);
            }
            return self.requested(node, children);
        }

        let node = if children.is_empty() {
            self.taffy.new_leaf(taffy_style).expect(EXPECT_MESSAGE)
        } else {
            let node = self
                .taffy
                // This is safe because LayoutId is repr(transparent) to taffy::tree::NodeId.
                .new_with_children(taffy_style, LayoutId::to_taffy_slice(children))
                .expect(EXPECT_MESSAGE);
            // A child reused under a new parent may be given other room: it
            // lays out afresh, while what's under it keeps what it cached.
            for child in children {
                self.taffy.mark_dirty(child.0).expect(EXPECT_MESSAGE);
            }
            node
        };
        self.requested(node, children)
    }

    /// A leaf measured by `measure`. With a `key` (what the measure depends
    /// on), a leaf measured alike last frame is reused, and what its element
    /// `kept` then is returned with the layout, for this one to take on.
    pub fn request_measured_layout(
        &mut self,
        style: Style,
        rem_size: Pixels,
        scale_factor: f32,
        key: Option<Box<dyn LayoutKey>>,
        kept: Option<Rc<dyn Any>>,
        measure: impl FnMut(
            Size<Option<Pixels>>,
            Size<AvailableSpace>,
            &mut Window,
            &mut App,
        ) -> Size<Pixels>
        + 'static,
    ) -> (LayoutId, Option<Rc<dyn Any>>) {
        self.at_scale(scale_factor);
        let taffy_style = style.to_taffy(rem_size, scale_factor);
        let context = NodeContext {
            measure: Box::new(measure),
            key,
            kept,
        };
        if let Some(node) = self.reusable(&taffy_style, &[], context.key.as_deref()) {
            // Measured again (other room), it measures with this frame's
            // element; set directly, not through Taffy, which would clear
            // what it cached.
            let previous = self
                .taffy
                .get_node_context_mut(node)
                .map(|old| std::mem::replace(old, context))
                .and_then(|old| old.kept);
            return (self.requested(node, &[]), previous);
        }
        if let Some(node) = self.remeasured(&taffy_style) {
            // The same leaf measuring something else (a text changed): kept,
            // with what Taffy cached for it and its ancestors cleared, so
            // they're the same nodes too and only their path relays out,
            // rather than each being made anew for a new child, up to the
            // root. What it kept of its last measure isn't this one's.
            if let Some(old) = self.taffy.get_node_context_mut(node) {
                *old = context;
            }
            self.taffy.mark_dirty(node).expect(EXPECT_MESSAGE);
            self.relaid.insert(node);
            return (self.requested(node, &[]), None);
        }
        let node = self
            .taffy
            .new_leaf_with_context(taffy_style, context)
            .expect(EXPECT_MESSAGE);
        (self.requested(node, &[]), None)
    }

    pub fn compute_layout(
        &mut self,
        id: LayoutId,
        available_space: Size<AvailableSpace>,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Leaving this here until we have a better instrumentation approach.
        // println!("Laying out {} children", self.count_all_children(id)?);
        // println!("Max layout depth: {}", self.max_depth(0, id)?);

        // Output the edges (branches) of the tree in Mermaid format for visualization.
        // println!("Edges:");
        // for (a, b) in self.get_edges(id)? {
        //     println!("N{} --> N{}", u64::from(a), u64::from(b));
        // }
        //

        if !self.computed_layouts.insert(id) {
            let mut stack = SmallVec::<[LayoutId; 64]>::new();
            stack.push(id);
            while let Some(id) = stack.pop() {
                self.absolute_layout_bounds.remove(&id);
                stack.extend(
                    self.taffy
                        .children(id.into())
                        .expect(EXPECT_MESSAGE)
                        .into_iter()
                        .map(Into::into),
                );
            }
        }

        let scale_factor = window.scale_factor();

        let transform = |v: AvailableSpace| match v {
            AvailableSpace::Definite(pixels) => {
                AvailableSpace::Definite(Pixels(pixels.0 * scale_factor))
            }
            AvailableSpace::MinContent => AvailableSpace::MinContent,
            AvailableSpace::MaxContent => AvailableSpace::MaxContent,
        };
        let available_space = size(
            transform(available_space.width),
            transform(available_space.height),
        );

        self.taffy
            .compute_layout_with_measure(
                id.into(),
                available_space.into(),
                |known_dimensions, available_space, _id, node_context, _style| {
                    let Some(node_context) = node_context else {
                        return taffy::geometry::Size::default();
                    };

                    let known_dimensions = Size {
                        width: known_dimensions.width.map(|e| Pixels(e / scale_factor)),
                        height: known_dimensions.height.map(|e| Pixels(e / scale_factor)),
                    };

                    let available_space: Size<AvailableSpace> = available_space.into();
                    let untransform = |ev: AvailableSpace| match ev {
                        AvailableSpace::Definite(pixels) => {
                            AvailableSpace::Definite(Pixels(pixels.0 / scale_factor))
                        }
                        AvailableSpace::MinContent => AvailableSpace::MinContent,
                        AvailableSpace::MaxContent => AvailableSpace::MaxContent,
                    };
                    let available_space = size(
                        untransform(available_space.width),
                        untransform(available_space.height),
                    );

                    let a: Size<Pixels> =
                        (node_context.measure)(known_dimensions, available_space, window, cx);
                    size(a.width.0 * scale_factor, a.height.0 * scale_factor).into()
                },
            )
            .expect(EXPECT_MESSAGE);
    }

    pub fn layout_bounds(&mut self, id: LayoutId, scale_factor: f32) -> Bounds<Pixels> {
        if let Some(layout) = self.absolute_layout_bounds.get(&id).cloned() {
            return layout;
        }

        let layout = self.taffy.layout(id.into()).expect(EXPECT_MESSAGE);
        let mut bounds = Bounds {
            origin: point(
                Pixels(layout.location.x / scale_factor),
                Pixels(layout.location.y / scale_factor),
            ),
            size: size(
                Pixels(layout.size.width / scale_factor),
                Pixels(layout.size.height / scale_factor),
            ),
        };

        if let Some(&parent_id) = self.parents.get(&id.0) {
            let parent_bounds = self.layout_bounds(parent_id.into(), scale_factor);
            bounds.origin += parent_bounds.origin;
        }
        self.absolute_layout_bounds.insert(id, bounds);

        bounds
    }
}

/// A unique identifier for a layout node, generated when requesting a layout from Taffy
#[derive(Copy, Clone, Eq, PartialEq, Debug)]
#[repr(transparent)]
pub struct LayoutId(NodeId);

impl LayoutId {
    fn to_taffy_slice(node_ids: &[Self]) -> &[taffy::NodeId] {
        // SAFETY: LayoutId is repr(transparent) to taffy::tree::NodeId.
        unsafe { std::mem::transmute::<&[LayoutId], &[taffy::NodeId]>(node_ids) }
    }
}

impl std::hash::Hash for LayoutId {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        u64::from(self.0).hash(state);
    }
}

impl From<NodeId> for LayoutId {
    fn from(node_id: NodeId) -> Self {
        Self(node_id)
    }
}

impl From<LayoutId> for NodeId {
    fn from(layout_id: LayoutId) -> NodeId {
        layout_id.0
    }
}

trait ToTaffy<Output> {
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> Output;
}

impl ToTaffy<taffy::style::Style> for Style {
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> taffy::style::Style {
        use taffy::style_helpers::{fr, length, minmax, repeat};

        fn to_grid_line(
            placement: &Range<crate::GridPlacement>,
        ) -> taffy::Line<taffy::GridPlacement> {
            taffy::Line {
                start: placement.start.into(),
                end: placement.end.into(),
            }
        }

        fn to_grid_repeat<T: taffy::style::CheapCloneStr>(
            unit: &Option<u16>,
        ) -> Vec<taffy::GridTemplateComponent<T>> {
            // grid-template-columns: repeat(<number>, minmax(0, 1fr));
            unit.map(|count| vec![repeat(count, vec![minmax(length(0.0_f32), fr(1.0_f32))])])
                .unwrap_or_default()
        }

        taffy::style::Style {
            display: self.display.into(),
            overflow: self.overflow.into(),
            scrollbar_width: self.scrollbar_width.to_taffy(rem_size, scale_factor),
            position: self.position.into(),
            inset: self.inset.to_taffy(rem_size, scale_factor),
            size: self.size.to_taffy(rem_size, scale_factor),
            min_size: self.min_size.to_taffy(rem_size, scale_factor),
            max_size: self.max_size.to_taffy(rem_size, scale_factor),
            aspect_ratio: self.aspect_ratio,
            margin: self.margin.to_taffy(rem_size, scale_factor),
            padding: self.padding.to_taffy(rem_size, scale_factor),
            border: self.border_widths.to_taffy(rem_size, scale_factor),
            align_items: self.align_items.map(|x| x.into()),
            align_self: self.align_self.map(|x| x.into()),
            align_content: self.align_content.map(|x| x.into()),
            justify_content: self.justify_content.map(|x| x.into()),
            gap: self.gap.to_taffy(rem_size, scale_factor),
            flex_direction: self.flex_direction.into(),
            flex_wrap: self.flex_wrap.into(),
            flex_basis: self.flex_basis.to_taffy(rem_size, scale_factor),
            flex_grow: self.flex_grow,
            flex_shrink: self.flex_shrink,
            grid_template_rows: to_grid_repeat(&self.grid_rows),
            grid_template_columns: to_grid_repeat(&self.grid_cols),
            grid_row: self
                .grid_location
                .as_ref()
                .map(|location| to_grid_line(&location.row))
                .unwrap_or_default(),
            grid_column: self
                .grid_location
                .as_ref()
                .map(|location| to_grid_line(&location.column))
                .unwrap_or_default(),
            ..Default::default()
        }
    }
}

impl ToTaffy<f32> for AbsoluteLength {
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> f32 {
        match self {
            AbsoluteLength::Pixels(pixels) => {
                let pixels: f32 = pixels.into();
                pixels * scale_factor
            }
            AbsoluteLength::Rems(rems) => {
                let pixels: f32 = (*rems * rem_size).into();
                pixels * scale_factor
            }
        }
    }
}

impl ToTaffy<taffy::style::LengthPercentageAuto> for Length {
    fn to_taffy(
        &self,
        rem_size: Pixels,
        scale_factor: f32,
    ) -> taffy::prelude::LengthPercentageAuto {
        match self {
            Length::Definite(length) => length.to_taffy(rem_size, scale_factor),
            Length::Auto => taffy::prelude::LengthPercentageAuto::auto(),
        }
    }
}

impl ToTaffy<taffy::style::Dimension> for Length {
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> taffy::prelude::Dimension {
        match self {
            Length::Definite(length) => length.to_taffy(rem_size, scale_factor),
            Length::Auto => taffy::prelude::Dimension::auto(),
        }
    }
}

impl ToTaffy<taffy::style::LengthPercentage> for DefiniteLength {
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> taffy::style::LengthPercentage {
        match self {
            DefiniteLength::Absolute(length) => match length {
                AbsoluteLength::Pixels(pixels) => {
                    let pixels: f32 = pixels.into();
                    taffy::style::LengthPercentage::length(pixels * scale_factor)
                }
                AbsoluteLength::Rems(rems) => {
                    let pixels: f32 = (*rems * rem_size).into();
                    taffy::style::LengthPercentage::length(pixels * scale_factor)
                }
            },
            DefiniteLength::Fraction(fraction) => {
                taffy::style::LengthPercentage::percent(*fraction)
            }
        }
    }
}

impl ToTaffy<taffy::style::LengthPercentageAuto> for DefiniteLength {
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> taffy::style::LengthPercentageAuto {
        match self {
            DefiniteLength::Absolute(length) => match length {
                AbsoluteLength::Pixels(pixels) => {
                    let pixels: f32 = pixels.into();
                    taffy::style::LengthPercentageAuto::length(pixels * scale_factor)
                }
                AbsoluteLength::Rems(rems) => {
                    let pixels: f32 = (*rems * rem_size).into();
                    taffy::style::LengthPercentageAuto::length(pixels * scale_factor)
                }
            },
            DefiniteLength::Fraction(fraction) => {
                taffy::style::LengthPercentageAuto::percent(*fraction)
            }
        }
    }
}

impl ToTaffy<taffy::style::Dimension> for DefiniteLength {
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> taffy::style::Dimension {
        match self {
            DefiniteLength::Absolute(length) => match length {
                AbsoluteLength::Pixels(pixels) => {
                    let pixels: f32 = pixels.into();
                    taffy::style::Dimension::length(pixels * scale_factor)
                }
                AbsoluteLength::Rems(rems) => {
                    taffy::style::Dimension::length((*rems * rem_size * scale_factor).into())
                }
            },
            DefiniteLength::Fraction(fraction) => taffy::style::Dimension::percent(*fraction),
        }
    }
}

impl ToTaffy<taffy::style::LengthPercentage> for AbsoluteLength {
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> taffy::style::LengthPercentage {
        match self {
            AbsoluteLength::Pixels(pixels) => {
                let pixels: f32 = pixels.into();
                taffy::style::LengthPercentage::length(pixels * scale_factor)
            }
            AbsoluteLength::Rems(rems) => {
                let pixels: f32 = (*rems * rem_size).into();
                taffy::style::LengthPercentage::length(pixels * scale_factor)
            }
        }
    }
}

impl<T, T2> From<TaffyPoint<T>> for Point<T2>
where
    T: Into<T2>,
    T2: Clone + Debug + Default + PartialEq,
{
    fn from(point: TaffyPoint<T>) -> Point<T2> {
        Point {
            x: point.x.into(),
            y: point.y.into(),
        }
    }
}

impl<T, T2> From<Point<T>> for TaffyPoint<T2>
where
    T: Into<T2> + Clone + Debug + Default + PartialEq,
{
    fn from(val: Point<T>) -> Self {
        TaffyPoint {
            x: val.x.into(),
            y: val.y.into(),
        }
    }
}

impl<T, U> ToTaffy<TaffySize<U>> for Size<T>
where
    T: ToTaffy<U> + Clone + Debug + Default + PartialEq,
{
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> TaffySize<U> {
        TaffySize {
            width: self.width.to_taffy(rem_size, scale_factor),
            height: self.height.to_taffy(rem_size, scale_factor),
        }
    }
}

impl<T, U> ToTaffy<TaffyRect<U>> for Edges<T>
where
    T: ToTaffy<U> + Clone + Debug + Default + PartialEq,
{
    fn to_taffy(&self, rem_size: Pixels, scale_factor: f32) -> TaffyRect<U> {
        TaffyRect {
            top: self.top.to_taffy(rem_size, scale_factor),
            right: self.right.to_taffy(rem_size, scale_factor),
            bottom: self.bottom.to_taffy(rem_size, scale_factor),
            left: self.left.to_taffy(rem_size, scale_factor),
        }
    }
}

impl<T, U> From<TaffySize<T>> for Size<U>
where
    T: Into<U>,
    U: Clone + Debug + Default + PartialEq,
{
    fn from(taffy_size: TaffySize<T>) -> Self {
        Size {
            width: taffy_size.width.into(),
            height: taffy_size.height.into(),
        }
    }
}

impl<T, U> From<Size<T>> for TaffySize<U>
where
    T: Into<U> + Clone + Debug + Default + PartialEq,
{
    fn from(size: Size<T>) -> Self {
        TaffySize {
            width: size.width.into(),
            height: size.height.into(),
        }
    }
}

/// The space available for an element to be laid out in
#[derive(Copy, Clone, Default, Debug, Eq, PartialEq)]
pub enum AvailableSpace {
    /// The amount of space available is the specified number of pixels
    Definite(Pixels),
    /// The amount of space available is indefinite and the node should be laid out under a min-content constraint
    #[default]
    MinContent,
    /// The amount of space available is indefinite and the node should be laid out under a max-content constraint
    MaxContent,
}

impl AvailableSpace {
    /// Returns a `Size` with both width and height set to `AvailableSpace::MinContent`.
    ///
    /// This function is useful when you want to create a `Size` with the minimum content constraints
    /// for both dimensions.
    ///
    /// # Examples
    ///
    /// ```
    /// use skaera::AvailableSpace;
    /// let min_content_size = AvailableSpace::min_size();
    /// assert_eq!(min_content_size.width, AvailableSpace::MinContent);
    /// assert_eq!(min_content_size.height, AvailableSpace::MinContent);
    /// ```
    pub const fn min_size() -> Size<Self> {
        Size {
            width: Self::MinContent,
            height: Self::MinContent,
        }
    }
}

impl From<AvailableSpace> for TaffyAvailableSpace {
    fn from(space: AvailableSpace) -> TaffyAvailableSpace {
        match space {
            AvailableSpace::Definite(Pixels(value)) => TaffyAvailableSpace::Definite(value),
            AvailableSpace::MinContent => TaffyAvailableSpace::MinContent,
            AvailableSpace::MaxContent => TaffyAvailableSpace::MaxContent,
        }
    }
}

impl From<TaffyAvailableSpace> for AvailableSpace {
    fn from(space: TaffyAvailableSpace) -> AvailableSpace {
        match space {
            TaffyAvailableSpace::Definite(value) => AvailableSpace::Definite(Pixels(value)),
            TaffyAvailableSpace::MinContent => AvailableSpace::MinContent,
            TaffyAvailableSpace::MaxContent => AvailableSpace::MaxContent,
        }
    }
}

impl From<Pixels> for AvailableSpace {
    fn from(pixels: Pixels) -> Self {
        AvailableSpace::Definite(pixels)
    }
}

impl From<Size<Pixels>> for Size<AvailableSpace> {
    fn from(size: Size<Pixels>) -> Self {
        Size {
            width: AvailableSpace::Definite(size.width),
            height: AvailableSpace::Definite(size.height),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::util::FluentBuilder as _;
    use crate::{
        self as skaera, Context, InteractiveElement, IntoElement, ParentElement, Render,
        StatefulInteractiveElement, Styled, TestAppContext, Window, div, px,
    };

    /// A row: a text in a box sized by it, then a marker after it; under
    /// them, a box of a given width holding a long text that wraps.
    struct Changing {
        label: &'static str,
        padding: f32,
        width: f32,
    }

    impl Render for Changing {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .child(
                            div()
                                .debug_selector(|| "label".into())
                                .px(px(self.padding))
                                .child(self.label),
                        )
                        .child(div().debug_selector(|| "after".into()).size(px(10.))),
                )
                .child(
                    div()
                        .debug_selector(|| "wrapped".into())
                        .w(px(self.width))
                        .child("a long line of words that wraps when its box is narrow"),
                )
        }
    }

    #[skaera::test]
    fn layout_reused_between_frames_follows_what_changed(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, _| Changing {
            label: "short",
            padding: 4.,
            width: 600.,
        });
        let mut frame = |change: &dyn Fn(&mut Changing)| {
            view.update(cx, |view, cx| {
                change(view);
                cx.notify();
            });
            cx.run_until_parked();
            (
                cx.debug_bounds("after").unwrap().origin.x,
                cx.debug_bounds("wrapped").unwrap().size.height,
            )
        };
        let (short, one_line) = frame(&|_| {});
        // The same frame again: the same layout, from what was kept.
        assert_eq!(frame(&|_| {}), (short, one_line));
        // A longer text pushes what follows it along; back, it returns.
        let (long, _) = frame(&|view| view.label = "a much longer label");
        assert!(long > short, "{long:?} after {short:?}");
        assert_eq!(frame(&|view| view.label = "short").0, short);
        // A style change moves it too.
        assert_eq!(frame(&|view| view.padding = 24.).0, short + px(40.));
        // The wrapping text, given less room, takes more lines, and fewer
        // again given more.
        let (_, narrow) = frame(&|view| view.width = 80.);
        assert!(narrow > one_line * 2., "{narrow:?} against {one_line:?}");
        assert_eq!(frame(&|view| view.width = 600.).1, one_line);
    }

    /// Something measured, counting how often it's asked.
    struct Asked(std::rc::Rc<std::cell::Cell<u32>>);

    impl IntoElement for Asked {
        type Element = Self;

        fn into_element(self) -> Self {
            self
        }
    }

    impl crate::Element for Asked {
        type RequestLayoutState = ();
        type PrepaintState = ();

        fn id(&self) -> Option<crate::ElementId> {
            None
        }

        fn request_layout(
            &mut self,
            _: Option<&crate::GlobalElementId>,
            window: &mut Window,
            _: &mut crate::App,
        ) -> (crate::LayoutId, ()) {
            let asked = self.0.clone();
            let layout = window.request_measured_layout(Default::default(), move |_, _, _, _| {
                asked.set(asked.get() + 1);
                crate::size(px(40.), px(20.))
            });
            (layout, ())
        }

        fn prepaint(
            &mut self,
            _: Option<&crate::GlobalElementId>,
            _: crate::Bounds<crate::Pixels>,
            _: &mut (),
            _: &mut Window,
            _: &mut crate::App,
        ) {
        }

        fn paint(
            &mut self,
            _: Option<&crate::GlobalElementId>,
            _: crate::Bounds<crate::Pixels>,
            _: &mut (),
            _: &mut (),
            _: &mut Window,
            _: &mut crate::App,
        ) {
        }
    }

    struct Deep(std::rc::Rc<std::cell::Cell<u32>>);

    impl Render for Deep {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            // As pages are: a bar over a body, beside a sidebar, and so on.
            let inside = div().child(Asked(self.0.clone())).into_any_element();
            let bar = || div().flex_none().size(px(4.));
            let nested = (0..6).fold(inside, |inside, _| {
                let body = div().flex_1().child(inside);
                let page = div().size_full().flex().flex_col().child(bar()).child(body);
                let page = div().flex_1().child(page);
                div().size_full().flex().child(bar()).child(page).into_any_element()
            });
            div().size_full().child(nested)
        }
    }

    /// Boxes in boxes are measured a few times each, not twice as often for
    /// each one they're in: a frame's cost, in a window of any depth.
    #[skaera::test]
    fn whats_deep_in_nested_boxes_isnt_measured_over_and_over(cx: &mut TestAppContext) {
        let asked = std::rc::Rc::new(std::cell::Cell::new(0));
        let (_, cx) = cx.add_window_view(|_, _| Deep(asked.clone()));
        cx.run_until_parked();
        assert!((1..=100).contains(&asked.get()), "asked {} times", asked.get());
    }

    #[skaera::test]
    fn a_changed_text_keeps_every_layout_node(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, _| Changing {
            label: "short",
            padding: 4.,
            width: 600.,
        });
        cx.run_until_parked();
        let nodes = |cx: &mut crate::VisualTestContext| {
            cx.update(|window, _| window.layout_engine.as_ref().unwrap().previous.clone())
        };
        let before = nodes(cx);
        let short = cx.debug_bounds("after").unwrap().origin.x;
        view.update(cx, |view, cx| {
            view.label = "a much longer label";
            cx.notify();
        });
        cx.run_until_parked();
        // The text's leaf measures the new text, and what it's in lays out
        // again, but none is made anew.
        assert_eq!(nodes(cx), before);
        let long = cx.debug_bounds("after").unwrap().origin.x;
        assert!(long > short);

        // Its box made anew (Taffy then forgets the text's parent as the old
        // box goes), then the text changed back: it still moves what's
        // after it.
        view.update(cx, |view, cx| {
            view.padding = 24.;
            cx.notify();
        });
        cx.run_until_parked();
        view.update(cx, |_, cx| cx.notify());
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("after").unwrap().origin.x, long + px(40.));
        view.update(cx, |view, cx| {
            view.label = "short";
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("after").unwrap().origin.x, short + px(40.));
    }

    /// A column with only a maximum width, holding a row of a text that
    /// grows and a box after it, and a row that wraps its items.
    struct Bounded;

    impl Render for Bounded {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(
                div()
                    .debug_selector(|| "column".into())
                    .max_w(px(400.))
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .child(
                                div()
                                    .debug_selector(|| "text".into())
                                    .flex_1()
                                    .child("a long line of words that wraps inside the column rather than running on past its edge"),
                            )
                            .child(div().debug_selector(|| "end".into()).size(px(20.))),
                    )
                    .child(
                        div()
                            .debug_selector(|| "wrapping".into())
                            .flex()
                            .flex_wrap()
                            .children((0..12).map(|i| div().px(px(12.)).child(format!("item {i}")))),
                    ),
            )
        }
    }

    #[skaera::test]
    fn text_and_wrapping_rows_stay_within_a_columns_maximum_width(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Bounded);
        cx.run_until_parked();
        let column = cx.debug_bounds("column").unwrap();
        assert_eq!(column.size.width, px(400.));
        // The text wraps to the room the box after it leaves, which ends
        // at the column's edge.
        let text = cx.debug_bounds("text").unwrap();
        let end = cx.debug_bounds("end").unwrap();
        assert_eq!(text.size.width, px(380.));
        assert!(text.size.height > px(40.), "one line: {text:?}");
        assert_eq!(end.right(), column.right());
        // The wrapping row is the column's width, its items over lines.
        let wrapping = cx.debug_bounds("wrapping").unwrap();
        assert_eq!(wrapping.size.width, px(400.));
        assert!(wrapping.size.height > px(40.), "one line: {wrapping:?}");
    }

    /// A flex column holding a block holding a full-width column of a
    /// wrapped text and a full-width field: a preferences group's card and
    /// an entry row.
    struct Nested;

    impl Render for Nested {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let field = div()
                .debug_selector(|| "field".into())
                .w_full()
                .h(px(36.))
                .px(px(14.))
                .flex()
                .items_center()
                .child(div().flex_1().min_w_0().child("x"));
            let row = div()
                .debug_selector(|| "row".into())
                .w_full()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(div().child("Added to the game's command line when it starts."))
                .child(field);
            div()
                .w(px(280.))
                .child(div().px(px(20.)).flex().flex_col().child(div().child(row)))
        }
    }

    #[skaera::test]
    fn a_full_width_child_keeps_its_width_in_a_block_under_a_flex_column(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Nested);
        cx.run_until_parked();
        let row = cx.debug_bounds("row").unwrap();
        assert_eq!(row.size.width, px(240.));
        assert_eq!(cx.debug_bounds("field").unwrap().size.width, px(240.));
    }

    /// A split view's sidebar, as Skiff's: a pane of a set width holding a
    /// page, its header over a block holding a scrolled full-size column of
    /// rows, a footer row kept at the foot by the room above it; beside the
    /// pane, the content, and after it a box while `extra`.
    struct Sidebar {
        extra: bool,
    }

    impl Render for Sidebar {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let row = |name: &'static str| {
                div()
                    .debug_selector(move || name.into())
                    .h(px(36.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .child(div().flex_1().min_w_0().child(name))
                    .child("123")
            };
            let rows = div()
                .debug_selector(|| "rows".into())
                .flex_shrink_0()
                .flex_grow()
                .flex()
                .flex_col()
                .child(row("first"))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .justify_end()
                        .child(row("last")),
                );
            let scrolled = div().flex_1().min_h_0().relative().child(
                div()
                    .id("scrolled")
                    .size_full()
                    .overflow_y_scroll()
                    .px(px(8.))
                    .flex()
                    .flex_col()
                    .child(rows),
            );
            let page = div()
                .relative()
                .size_full()
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .child(div().h(px(56.)).flex().px(px(28.)).child("Library"))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(scrolled)
                        .child(div().absolute().top_0().left_0().w_full().h(px(14.))),
                );
            // As a split view in a window: a row holding the split's row.
            let split = div()
                .debug_selector(|| "split".into())
                .size_full()
                .min_w_0()
                .min_h_0()
                .flex()
                .child(
                    div()
                        .flex_none()
                        .w(px(248.))
                        .h_full()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .border_r_1()
                        .child(page),
                )
                .child(div().flex_1().min_w_0().h_full().flex().flex_col())
                .when(self.extra, |split| split.child(div().size(px(10.))));
            div()
                .size_full()
                .child(div().size_full().flex().child(split))
        }
    }

    #[test]
    fn nothing_is_reused_across_a_change_of_scale() {
        use super::TaffyLayoutEngine;
        let mut engine = TaffyLayoutEngine::new();
        let frame = |engine: &mut TaffyLayoutEngine, scale: f32| {
            engine.clear();
            let style = crate::Style::default();
            let leaf = engine.request_layout(style.clone(), px(16.), scale, &[]);
            let root = engine.request_layout(style, px(16.), scale, &[leaf]);
            (leaf, root)
        };
        let first = frame(&mut engine, 1.);
        assert_eq!(frame(&mut engine, 1.), first, "the same scale: kept");
        // Taffy's sizes are device pixels: at a new scale, what it cached
        // (a popup's text measured before it learned its scale) is in other
        // units, so the nodes are made anew, and kept again after.
        let rescaled = frame(&mut engine, 2.);
        assert_ne!(rescaled.0, first.0);
        assert_ne!(rescaled.1, first.1);
        assert_eq!(frame(&mut engine, 2.), rescaled);
    }

    #[skaera::test]
    fn a_sidebars_rows_keep_their_width_when_the_next_frame_measures_them(cx: &mut TestAppContext) {
        let (view, cx) = cx.add_window_view(|_, _| Sidebar { extra: false });
        cx.run_until_parked();
        let check = |cx: &mut crate::VisualTestContext, when: &str| {
            let rows = cx.debug_bounds("rows").unwrap();
            assert_eq!(rows.size.width, px(231.), "{when}: {rows:?}");
            let last = cx.debug_bounds("last").unwrap();
            let bottom = cx.debug_bounds("split").unwrap().bottom();
            assert_eq!(last.bottom(), bottom, "{when}: the footer row at {last:?}");
        };
        check(cx, "first frame");
        // The split changes: the pane is reused under it, laid out afresh,
        // and measured first, its page at no width and then at its own.
        // Each measurement lays the rows out again (the block holding them
        // lays them out to learn its height), the page's measurements
        // sharing one place in its cache, so each is worked out anew. The
        // page's final layout from the frame before mustn't be reused over
        // rows laid out for a measurement.
        view.update(cx, |view, cx| {
            view.extra = true;
            cx.notify();
        });
        cx.run_until_parked();
        check(cx, "next frame");
    }
}
