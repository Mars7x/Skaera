use std::fmt::Debug;

use crate::collections::FxHashMap;
use crate::sum_tree::Bias;
use crate::sum_tree::SumTree;

use super::spatial::{self, FocusDirection, StopPlace};
use crate::window::keyboard::Scrolling;
use crate::{Bounds, FocusHandle, FocusId, Pixels, px};

/// Represents a collection of focus handles using the tab-index APIs.
#[derive(Debug)]
pub(crate) struct TabStopMap {
    current_path: TabStopPath,
    pub(crate) insertion_history: Vec<TabStopOperation>,
    by_id: FxHashMap<FocusId, TabStopNode>,
    order: SumTree<TabStopNode>,
}

#[derive(Debug, Clone)]
pub enum TabStopOperation {
    /// A focus handle, and where its element was painted if it says.
    Insert(FocusHandle, Option<StopPlace>),
    Group(TabIndex),
    GroupEnd,
    /// A focus section begins painting: Tab goes through sections in the
    /// order they're painted.
    Section(u64),
    /// A scroll area begins painting.
    Pane(ScrollPane),
    /// The item the keyboard is on, of those a focus handle holds.
    Part(FocusId, Bounds<Pixels>),
}

/// A scroll area as it was painted, for the keys that scroll it.
#[derive(Clone, Debug)]
pub struct ScrollPane {
    pub id: usize,
    /// The area it's in.
    pub parent: Option<usize>,
    pub bounds: Bounds<Pixels>,
    /// What its ancestors clipped it to.
    pub clip: Bounds<Pixels>,
    pub scroll: Scrolling,
    /// How far down it scrolls.
    pub most: Pixels,
}

impl ScrollPane {
    /// How much is above what's shown.
    pub fn room_up(&self) -> Pixels {
        (-self.scroll.offset.borrow().y).clamp(px(0.), self.most)
    }

    /// How much is below what's shown.
    pub fn room_down(&self) -> Pixels {
        self.most - self.room_up()
    }
}

impl TabStopOperation {
    fn focus_handle(&self) -> Option<&FocusHandle> {
        match self {
            TabStopOperation::Insert(focus_handle, _) => Some(focus_handle),
            _ => None,
        }
    }
}

type TabIndex = isize;

#[derive(Debug, Default, PartialEq, Eq, Clone, Ord, PartialOrd)]
struct TabStopPath(smallvec::SmallVec<[TabIndex; 6]>);

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct TabStopNode {
    /// Path to access the node in the tree
    /// The final node in the list is a leaf node corresponding to an actual focus handle,
    /// all other nodes are group nodes
    path: TabStopPath,
    /// index into the backing array of nodes. Corresponds to insertion order
    node_insertion_index: usize,

    /// Whether this node is a tab stop
    tab_stop: bool,
}

impl Ord for TabStopNode {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.path
            .cmp(&other.path)
            .then(self.node_insertion_index.cmp(&other.node_insertion_index))
    }
}

impl PartialOrd for TabStopNode {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(&other))
    }
}

impl Default for TabStopMap {
    fn default() -> Self {
        Self {
            current_path: TabStopPath::default(),
            insertion_history: Vec::new(),
            by_id: FxHashMap::default(),
            order: SumTree::new(()),
        }
    }
}

impl TabStopMap {
    #[cfg(test)]
    pub fn insert(&mut self, focus_handle: &FocusHandle) {
        self.insert_at(focus_handle, None);
    }

    /// Inserts a focus handle painted at `place`, for moving focus by where
    /// things are ([`TabStopMap::toward`]).
    pub fn insert_at(&mut self, focus_handle: &FocusHandle, place: Option<StopPlace>) {
        self.insertion_history
            .push(TabStopOperation::Insert(focus_handle.clone(), place));
        let mut path = self.current_path.clone();
        path.0.push(focus_handle.tab_index);
        let order = TabStopNode {
            node_insertion_index: self.insertion_history.len() - 1,
            tab_stop: focus_handle.tab_stop,
            path,
        };
        self.by_id.insert(focus_handle.id, order.clone());
        self.order.insert_or_replace(order, ());
    }

    pub fn begin_group(&mut self, tab_index: isize) {
        self.insertion_history
            .push(TabStopOperation::Group(tab_index));
        self.current_path.0.push(tab_index);
    }

    /// Notes a focus section, with this id, beginning to paint.
    pub fn begin_section(&mut self, section: u64) {
        self.insertion_history
            .push(TabStopOperation::Section(section));
    }

    /// Notes a scroll area beginning to paint.
    pub fn insert_pane(&mut self, pane: ScrollPane) {
        self.insertion_history.push(TabStopOperation::Pane(pane));
    }

    /// Notes the item at `bounds` as the one the keyboard is on, of those
    /// `focus` holds.
    pub fn insert_part(&mut self, focus: FocusId, bounds: Bounds<Pixels>) {
        self.insertion_history
            .push(TabStopOperation::Part(focus, bounds));
    }

    /// The item the keyboard is on, of those `focus` holds, if one was
    /// painted.
    pub fn part(&self, focus: &FocusId) -> Option<Bounds<Pixels>> {
        self.insertion_history
            .iter()
            .rev()
            .find_map(|operation| match operation {
                TabStopOperation::Part(id, bounds) if id == focus => Some(*bounds),
                _ => None,
            })
    }

    /// Where an arrow sets off from with `focus` focused: the item in it the
    /// keyboard is on, else all of it.
    pub fn origin(&self, focus: &FocusId) -> Option<StopPlace> {
        let place = self.place(focus)?;
        let bounds = self.part(focus).unwrap_or(place.bounds);
        Some(StopPlace { bounds, ..place })
    }

    /// The scroll areas painted.
    pub fn panes(&self) -> impl Iterator<Item = &ScrollPane> {
        self.insertion_history
            .iter()
            .filter_map(|operation| match operation {
                TabStopOperation::Pane(pane) => Some(pane),
                _ => None,
            })
    }

    pub fn pane(&self, id: usize) -> Option<&ScrollPane> {
        self.panes().find(|pane| pane.id == id)
    }

    /// Whether `place` is in the scroll area `id`, or in one inside it.
    pub fn in_pane(&self, place: &StopPlace, id: usize) -> bool {
        let mut around = place.area.map(|(id, _)| id);
        while let Some(at) = around {
            if at == id {
                return true;
            }
            around = self.pane(at).and_then(|pane| pane.parent);
        }
        false
    }

    pub fn end_group(&mut self) {
        self.insertion_history.push(TabStopOperation::GroupEnd);
        self.current_path.0.pop();
    }

    /// Empties the map for the next frame, keeping its allocations.
    pub fn clear(&mut self) {
        self.current_path.0.clear();
        self.insertion_history.clear();
        self.by_id.clear();
        self.order = SumTree::new(());
    }

    pub fn next(&self, focused_id: Option<&FocusId>) -> Option<FocusHandle> {
        let Some(focused_id) = focused_id else {
            let first = self.order.first()?;
            if first.tab_stop {
                return self.focus_handle_for_order(first);
            } else {
                return self
                    .next_inner(first)
                    .and_then(|order| self.focus_handle_for_order(order));
            }
        };

        let Some(node) = self.tab_node_for_focus_id(focused_id) else {
            return self.next(None);
        };
        let item = self.next_inner(node);

        if let Some(item) = item {
            self.focus_handle_for_order(&item)
        } else {
            self.next(None)
        }
    }

    fn next_inner(&self, node: &TabStopNode) -> Option<&TabStopNode> {
        let mut cursor = self.order.cursor::<TabStopNode>(());
        cursor.seek(&node, Bias::Left);
        cursor.next();
        while let Some(item) = cursor.item()
            && !item.tab_stop
        {
            cursor.next();
        }

        cursor.item()
    }

    pub fn prev(&self, focused_id: Option<&FocusId>) -> Option<FocusHandle> {
        let Some(focused_id) = focused_id else {
            let last = self.order.last()?;
            if last.tab_stop {
                return self.focus_handle_for_order(last);
            } else {
                return self
                    .prev_inner(last)
                    .and_then(|order| self.focus_handle_for_order(order));
            }
        };

        let Some(node) = self.tab_node_for_focus_id(focused_id) else {
            return self.prev(None);
        };
        let item = self.prev_inner(node);

        if let Some(item) = item {
            self.focus_handle_for_order(&item)
        } else {
            self.prev(None)
        }
    }

    fn prev_inner(&self, node: &TabStopNode) -> Option<&TabStopNode> {
        let mut cursor = self.order.cursor::<TabStopNode>(());
        cursor.seek(&node, Bias::Left);
        cursor.prev();
        while let Some(item) = cursor.item()
            && !item.tab_stop
        {
            cursor.prev();
        }

        cursor.item()
    }

    pub fn replay(&mut self, nodes: &[TabStopOperation]) {
        for node in nodes {
            match node {
                TabStopOperation::Insert(focus_handle, place) => {
                    self.insert_at(focus_handle, *place)
                }
                TabStopOperation::Group(tab_index) => self.begin_group(*tab_index),
                TabStopOperation::GroupEnd => self.end_group(),
                TabStopOperation::Section(section) => self.begin_section(*section),
                TabStopOperation::Pane(pane) => self.insert_pane(pane.clone()),
                TabStopOperation::Part(focus, bounds) => self.insert_part(*focus, *bounds),
            }
        }
    }

    /// Where `focus` was painted this frame, if it's a stop that said.
    pub fn place(&self, focus: &FocusId) -> Option<StopPlace> {
        let node = self.by_id.get(focus)?;
        match &self.insertion_history[node.node_insertion_index] {
            TabStopOperation::Insert(_, place) => *place,
            _ => None,
        }
    }

    /// The tab stops that can take the focus from the arrows: painted
    /// somewhere reachable ([`StopPlace::reachable`]).
    pub fn reachable(&self) -> impl Iterator<Item = (&FocusHandle, StopPlace)> {
        self.insertion_history
            .iter()
            .filter_map(|operation| match operation {
                TabStopOperation::Insert(handle, Some(place))
                    if handle.tab_stop && place.reachable() =>
                {
                    Some((handle, *place))
                }
                _ => None,
            })
    }

    /// The stop to move to from `focused` toward `direction`, keeping to
    /// `line` across (see [`spatial::choose`]); the one nearest the top left
    /// when nothing has the focus or the focused one wasn't painted. Only
    /// stops to `keep` are gone to.
    pub fn toward(
        &self,
        focused: Option<&FocusId>,
        direction: FocusDirection,
        line: Option<Pixels>,
        keep: impl Fn(&FocusHandle) -> bool,
    ) -> Option<FocusHandle> {
        let reachable = self.reachable().filter(|(handle, _)| keep(handle));
        let from = focused.and_then(|focus| Some((*focus, self.origin(focus)?)));
        let chosen = match from {
            Some((focus, place)) => {
                // What's scrolled out of a pane's sight is up or down only
                // from in that pane, or where the pane itself is that way:
                // what's hidden above a list isn't above the list's header.
                let that_way = |stop: &StopPlace| {
                    let Some((pane, view)) = stop.area.filter(|_| direction.vertical()) else {
                        return true;
                    };
                    let (pane_at, at) = (view.center().y, place.bounds.center().y);
                    let toward_pane = match direction {
                        FocusDirection::Up => pane_at < at,
                        _ => pane_at > at,
                    };
                    toward_pane || stop.bounds.intersects(&view) || self.in_pane(&place, pane)
                };
                let stops: Vec<_> = reachable
                    .filter(|(handle, stop)| handle.id != focus && that_way(stop))
                    .collect();
                spatial::toward(place, direction, line, &stops)
            }
            None => spatial::first(reachable.map(|(handle, place)| (handle, place.bounds))),
        };
        chosen.cloned()
    }

    /// Whether `focus` was painted this frame.
    pub fn has(&self, focus: &FocusId) -> bool {
        self.by_id.contains_key(focus)
    }

    /// Whether `focus` is no stop itself but has some inside it: a page, or
    /// the window.
    pub fn holds_stops(&self, focus: &FocusId, inside: impl Fn(&FocusHandle) -> bool) -> bool {
        self.by_id.get(focus).is_some_and(|node| !node.tab_stop)
            && self.reachable().any(|(stop, _)| inside(stop))
    }

    /// The stop nearest `place` to `keep`: in the same section, if any is.
    pub fn nearest(
        &self,
        place: StopPlace,
        keep: impl Fn(&FocusHandle) -> bool,
    ) -> Option<FocusHandle> {
        let gap = |a: Bounds<Pixels>, b: Bounds<Pixels>| {
            let across = (a.left() - b.right()).max(b.left() - a.right()).max(px(0.));
            let along = (a.top() - b.bottom()).max(b.top() - a.bottom()).max(px(0.));
            f32::from(across) + f32::from(along)
        };
        let between = |stop: &StopPlace| {
            let to = stop.bounds.center() - place.bounds.center();
            (
                stop.section != place.section,
                gap(stop.bounds, place.bounds),
                f32::from(to.x).abs() + f32::from(to.y).abs(),
            )
        };
        self.reachable()
            .filter(|(handle, _)| keep(handle))
            .map(|(handle, stop)| (handle, between(&stop)))
            .min_by(|(_, a), (_, b)| {
                (a.0.cmp(&b.0))
                    .then(a.1.total_cmp(&b.1))
                    .then(a.2.total_cmp(&b.2))
            })
            .map(|(handle, _)| handle.clone())
    }

    /// The first stop to `keep`, reading down the page, or the `last`.
    pub fn end_of(
        &self,
        last: bool,
        keep: impl Fn(&FocusHandle, &StopPlace) -> bool,
    ) -> Option<FocusHandle> {
        let mut stops: Vec<_> = self
            .reachable()
            .filter(|(handle, place)| keep(handle, place))
            .collect();
        stops.sort_by(|(_, a), (_, b)| {
            let at = |place: &StopPlace| (place.bounds.top(), place.bounds.left());
            let ((a, across_a), (b, across_b)) = (at(a), at(b));
            a.0.total_cmp(&b.0).then(across_a.0.total_cmp(&across_b.0))
        });
        let end = if last { stops.last() } else { stops.first() };
        end.map(|(handle, _)| (*handle).clone())
    }

    /// The stop Tab (or, `back`, Shift+Tab) moves to from `focused`: where
    /// the next focus section is entered, the sections in the order they're
    /// painted (a stop in none where it is), round from the last to the
    /// first. A section is
    /// entered at `remembered(section)` if that's still a stop in it, else
    /// at its first stop on screen. A stop in no section is a section of
    /// its own. None when there's no other. With `focused` gone, on from the
    /// section it was in, `left`.
    pub fn next_section(
        &self,
        focused: Option<&FocusId>,
        left: Option<u64>,
        back: bool,
        remembered: impl Fn(u64) -> Option<FocusId>,
    ) -> Option<FocusHandle> {
        /// A section, or a stop in none.
        #[derive(Clone, Copy, PartialEq)]
        enum Unit {
            Section(u64),
            Lone(FocusId),
        }
        // Each with where it begins painting, and its first stop.
        let mut units: Vec<(Unit, usize, FocusHandle)> = Vec::new();
        for node in self.order.iter().filter(|node| node.tab_stop) {
            let Some(handle) = self.focus_handle_for_order(node) else {
                continue;
            };
            let Some(place) = self.place(&handle.id).filter(StopPlace::reachable) else {
                continue;
            };
            let unit = place.section.map_or(Unit::Lone(handle.id), Unit::Section);
            if units.iter().any(|(seen, ..)| *seen == unit) {
                continue;
            }
            let begins = place
                .section
                .and_then(|section| {
                    self.insertion_history.iter().position(|operation| {
                        matches!(operation, TabStopOperation::Section(id) if *id == section)
                    })
                })
                .unwrap_or(node.node_insertion_index);
            units.push((unit, begins, handle));
        }
        units.sort_by_key(|(_, begins, _)| *begins);
        let here = focused.map(|id| {
            let left = left.filter(|_| !self.has(id));
            self.section(id)
                .or(left)
                .map_or(Unit::Lone(*id), Unit::Section)
        });
        let count = units.len();
        let next = match here.and_then(|here| units.iter().position(|(unit, ..)| *unit == here)) {
            Some(_) if count < 2 => return None,
            Some(index) if back => (index + count - 1) % count,
            Some(index) => (index + 1) % count,
            None if back => count.checked_sub(1)?,
            None => 0,
        };
        let (unit, _, first) = units.get(next)?.clone();
        Some(match unit {
            Unit::Section(section) => self.entry(section, remembered(section)).unwrap_or(first),
            Unit::Lone(_) => first,
        })
    }

    /// Where focus enters `section`: `remembered` if it's still a stop in
    /// it, else its stop on screen nearest the top left, else its first in
    /// tab order.
    fn entry(&self, section: u64, remembered: Option<FocusId>) -> Option<FocusHandle> {
        let inside = |place: &StopPlace| place.section == Some(section) && place.reachable();
        if let Some(id) = remembered
            && self.place(&id).is_some_and(|place| inside(&place))
        {
            return self
                .by_id
                .get(&id)
                .and_then(|node| self.focus_handle_for_order(node));
        }
        let stops: Vec<_> = self
            .order
            .iter()
            .filter(|node| node.tab_stop)
            .filter_map(|node| {
                let handle = self.focus_handle_for_order(node)?;
                let place = self.place(&handle.id).filter(inside)?;
                Some((handle, place))
            })
            .collect();
        spatial::first(
            stops
                .iter()
                .filter(|(_, place)| place.bounds.intersects(&place.clip))
                .map(|(handle, place)| (handle, place.bounds)),
        )
        .or_else(|| stops.first().map(|(handle, _)| handle))
        .cloned()
    }

    /// The focus section `focus` is in, innermost.
    pub fn section(&self, focus: &FocusId) -> Option<u64> {
        self.place(focus).and_then(|place| place.section)
    }

    /// The focus sections that began painting this frame.
    pub fn sections(&self) -> impl Iterator<Item = u64> + '_ {
        self.insertion_history
            .iter()
            .filter_map(|operation| match operation {
                TabStopOperation::Section(section) => Some(*section),
                _ => None,
            })
    }

    pub fn paint_index(&self) -> usize {
        self.insertion_history.len()
    }

    fn focus_handle_for_order(&self, order: &TabStopNode) -> Option<FocusHandle> {
        let handle = self.insertion_history[order.node_insertion_index].focus_handle();
        debug_assert!(
            handle.is_some(),
            "The order node did not correspond to an element, this is a Skaera bug"
        );
        handle.cloned()
    }

    fn tab_node_for_focus_id(&self, focused_id: &FocusId) -> Option<&TabStopNode> {
        let Some(order) = self.by_id.get(focused_id) else {
            return None;
        };
        Some(order)
    }
}

mod sum_tree_impl {
    use crate::sum_tree::SeekTarget;

    use super::{TabStopNode, TabStopPath};

    #[derive(Clone, Debug)]
    pub struct TabStopOrderNodeSummary {
        max_index: usize,
        max_path: TabStopPath,
        pub tab_stops: usize,
    }

    pub type TabStopCount = usize;

    impl crate::sum_tree::ContextLessSummary for TabStopOrderNodeSummary {
        fn zero() -> Self {
            TabStopOrderNodeSummary {
                max_index: 0,
                max_path: TabStopPath::default(),
                tab_stops: 0,
            }
        }

        fn add_summary(&mut self, summary: &Self) {
            self.max_index = summary.max_index;
            self.max_path = summary.max_path.clone();
            self.tab_stops += summary.tab_stops;
        }
    }

    impl crate::sum_tree::KeyedItem for TabStopNode {
        type Key = Self;

        fn key(&self) -> Self::Key {
            self.clone()
        }
    }

    impl crate::sum_tree::Item for TabStopNode {
        type Summary = TabStopOrderNodeSummary;

        fn summary(
            &self,
            _cx: <Self::Summary as crate::sum_tree::Summary>::Context<'_>,
        ) -> Self::Summary {
            TabStopOrderNodeSummary {
                max_index: self.node_insertion_index,
                max_path: self.path.clone(),
                tab_stops: if self.tab_stop { 1 } else { 0 },
            }
        }
    }

    impl<'a> crate::sum_tree::Dimension<'a, TabStopOrderNodeSummary> for TabStopCount {
        fn zero(_: <TabStopOrderNodeSummary as crate::sum_tree::Summary>::Context<'_>) -> Self {
            0
        }

        fn add_summary(
            &mut self,
            summary: &'a TabStopOrderNodeSummary,
            _: <TabStopOrderNodeSummary as crate::sum_tree::Summary>::Context<'_>,
        ) {
            *self += summary.tab_stops;
        }
    }

    impl<'a> crate::sum_tree::Dimension<'a, TabStopOrderNodeSummary> for TabStopNode {
        fn zero(_: <TabStopOrderNodeSummary as crate::sum_tree::Summary>::Context<'_>) -> Self {
            TabStopNode::default()
        }

        fn add_summary(
            &mut self,
            summary: &'a TabStopOrderNodeSummary,
            _: <TabStopOrderNodeSummary as crate::sum_tree::Summary>::Context<'_>,
        ) {
            self.node_insertion_index = summary.max_index;
            self.path = summary.max_path.clone();
        }
    }

    impl<'a, 'b> SeekTarget<'a, TabStopOrderNodeSummary, TabStopNode> for &'b TabStopNode {
        fn cmp(
            &self,
            cursor_location: &TabStopNode,
            _: <TabStopOrderNodeSummary as crate::sum_tree::Summary>::Context<'_>,
        ) -> std::cmp::Ordering {
            Iterator::cmp(self.path.0.iter(), cursor_location.path.0.iter()).then(
                <usize as Ord>::cmp(
                    &self.node_insertion_index,
                    &cursor_location.node_insertion_index,
                ),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use itertools::Itertools as _;

    use crate::{FocusHandle, FocusId, FocusMap, TabStopMap};
    use std::sync::Arc;

    /// A sidebar of three rows (section 1), a header's two buttons
    /// (section 2), a lone button in no section, then a grid of three
    /// covers (section 3) whose first is scrolled out of view; a third
    /// header button, right of the others, comes first in tab order, as a
    /// path bar can.
    fn sections() -> (Vec<FocusHandle>, TabStopMap) {
        use crate::{Bounds, StopPlace, point, px, size};
        let focus_map = Arc::new(FocusMap::default());
        let mut map = TabStopMap::default();
        let screen = Bounds::new(point(px(0.), px(0.)), size(px(800.), px(600.)));
        let sections = [1, 1, 1, 2, 2, 0, 3, 3, 3];
        let handles: Vec<_> = (0..=sections.len())
            .map(|_| FocusHandle::new(&focus_map).tab_stop(true).tab_index(0))
            .collect();
        let place = |x: f32, y: f32, section: u64| StopPlace {
            bounds: Bounds::new(point(px(x), px(y)), size(px(30.), px(30.))),
            clip: screen,
            area: (section == 3).then_some((9, screen)),
            section: (section != 0).then_some(section),
        };
        map.insert_at(&handles[9], Some(place(100., 100., 2)));
        let mut painting = 0;
        for (index, (handle, section)) in handles.iter().zip(sections).enumerate() {
            if section != 0 && section != painting {
                map.begin_section(section);
                painting = section;
            }
            let top = if index == 6 {
                -200.
            } else {
                index as f32 * 40.
            };
            map.insert_at(handle, Some(place(0., top, section)));
        }
        (handles, map)
    }

    #[test]
    fn tab_moves_between_sections() {
        let (handles, map) = sections();
        let id = |index: usize| Some(handles[index].id);
        let step = |from: usize, back: bool, remembered: Option<FocusId>| {
            let next = map.next_section(id(from).as_ref(), None, back, |_| remembered)?;
            handles.iter().position(|handle| handle.id == next.id)
        };
        // From any sidebar row to the header's top left button (though
        // another comes first in tab order), then the lone one, then the
        // grid's first cover on screen (not the one above).
        assert_eq!(step(1, false, None), Some(3));
        assert_eq!(step(3, false, None), Some(5));
        assert_eq!(step(5, false, None), Some(7));
        // Round from the grid to the sidebar's first row, and from the
        // header's other button on as from its first.
        assert_eq!(step(8, false, None), Some(0));
        assert_eq!(step(9, false, None), Some(5));
        // Back from the lone button: the header, at its first.
        assert_eq!(step(5, true, None), Some(3));
        // Into a section where the focus was last: there again.
        assert_eq!(step(5, false, id(8)), Some(8));
        // A remembered stop that isn't in the section is passed over.
        assert_eq!(step(5, false, id(1)), Some(7));
    }

    #[test]
    fn test_tab_handles() {
        let focus_map = Arc::new(FocusMap::default());
        let mut tab_index_map = TabStopMap::default();

        let focus_handles = [
            FocusHandle::new(&focus_map).tab_stop(true).tab_index(0),
            FocusHandle::new(&focus_map).tab_stop(true).tab_index(1),
            FocusHandle::new(&focus_map).tab_stop(true).tab_index(1),
            FocusHandle::new(&focus_map),
            FocusHandle::new(&focus_map).tab_index(2),
            FocusHandle::new(&focus_map).tab_stop(true).tab_index(0),
            FocusHandle::new(&focus_map).tab_stop(true).tab_index(2),
        ];

        for handle in focus_handles.iter() {
            tab_index_map.insert(handle);
        }
        let expected = [
            focus_handles[0].clone(),
            focus_handles[5].clone(),
            focus_handles[1].clone(),
            focus_handles[2].clone(),
            focus_handles[6].clone(),
        ];

        let mut prev = None;
        let mut found = vec![];
        for _ in 0..expected.len() {
            let handle = tab_index_map.next(prev.as_ref()).unwrap();
            prev = Some(handle.id);
            found.push(handle.id);
        }

        assert_eq!(
            found,
            expected.iter().map(|handle| handle.id).collect::<Vec<_>>()
        );

        // Select first tab index if no handle is currently focused.
        assert_eq!(tab_index_map.next(None), Some(expected[0].clone()));
        // Select last tab index if no handle is currently focused.
        assert_eq!(tab_index_map.prev(None), expected.last().cloned(),);

        assert_eq!(
            tab_index_map.next(Some(&expected[0].id)),
            Some(expected[1].clone())
        );
        assert_eq!(
            tab_index_map.next(Some(&expected[1].id)),
            Some(expected[2].clone())
        );
        assert_eq!(
            tab_index_map.next(Some(&expected[2].id)),
            Some(expected[3].clone())
        );
        assert_eq!(
            tab_index_map.next(Some(&expected[3].id)),
            Some(expected[4].clone())
        );
        assert_eq!(
            tab_index_map.next(Some(&expected[4].id)),
            Some(expected[0].clone())
        );

        // prev
        assert_eq!(tab_index_map.prev(None), Some(expected[4].clone()));
        assert_eq!(
            tab_index_map.prev(Some(&expected[0].id)),
            Some(expected[4].clone())
        );
        assert_eq!(
            tab_index_map.prev(Some(&expected[1].id)),
            Some(expected[0].clone())
        );
        assert_eq!(
            tab_index_map.prev(Some(&expected[2].id)),
            Some(expected[1].clone())
        );
        assert_eq!(
            tab_index_map.prev(Some(&expected[3].id)),
            Some(expected[2].clone())
        );
        assert_eq!(
            tab_index_map.prev(Some(&expected[4].id)),
            Some(expected[3].clone())
        );
    }

    #[test]
    fn test_tab_non_stop_filtering() {
        let focus_map = Arc::new(FocusMap::default());
        let mut tab_index_map = TabStopMap::default();

        // Check that we can query next from a non-stop tab
        let tab_non_stop_1 = FocusHandle::new(&focus_map).tab_stop(false).tab_index(1);
        let tab_stop_2 = FocusHandle::new(&focus_map).tab_stop(true).tab_index(2);
        tab_index_map.insert(&tab_non_stop_1);
        tab_index_map.insert(&tab_stop_2);
        let result = tab_index_map.next(Some(&tab_non_stop_1.id)).unwrap();
        assert_eq!(result.id, tab_stop_2.id);

        // Check that we skip over non-stop tabs
        let tab_stop_0 = FocusHandle::new(&focus_map).tab_stop(true).tab_index(0);
        let tab_non_stop_0 = FocusHandle::new(&focus_map).tab_stop(false).tab_index(0);
        tab_index_map.insert(&tab_stop_0);
        tab_index_map.insert(&tab_non_stop_0);
        let result = tab_index_map.next(Some(&tab_stop_0.id)).unwrap();
        assert_eq!(result.id, tab_stop_2.id);
    }

    #[must_use]
    struct TabStopMapTest {
        tab_map: TabStopMap,
        focus_map: Arc<FocusMap>,
        expected: Vec<(usize, FocusId)>,
    }

    impl TabStopMapTest {
        #[must_use]
        fn new() -> Self {
            Self {
                tab_map: TabStopMap::default(),
                focus_map: Arc::new(FocusMap::default()),
                expected: Vec::default(),
            }
        }

        #[must_use]
        fn tab_non_stop(mut self, index: isize) -> Self {
            let handle = FocusHandle::new(&self.focus_map)
                .tab_stop(false)
                .tab_index(index);
            self.tab_map.insert(&handle);
            self
        }

        #[must_use]
        fn tab_stop(mut self, index: isize, expected: usize) -> Self {
            let handle = FocusHandle::new(&self.focus_map)
                .tab_stop(true)
                .tab_index(index);
            self.tab_map.insert(&handle);
            self.expected.push((expected, handle.id));
            self.expected.sort_by_key(|(expected, _)| *expected);
            self
        }

        #[must_use]
        fn tab_group(mut self, tab_index: isize, children: impl FnOnce(Self) -> Self) -> Self {
            self.tab_map.begin_group(tab_index);
            self = children(self);
            self.tab_map.end_group();
            self
        }

        fn traverse_tab_map(
            &self,
            traverse: impl Fn(&TabStopMap, Option<&FocusId>) -> Option<FocusHandle>,
        ) -> Vec<FocusId> {
            let mut last_focus_id = None;
            let mut found = vec![];
            for _ in 0..self.expected.len() {
                let handle = traverse(&self.tab_map, last_focus_id.as_ref()).unwrap();
                last_focus_id = Some(handle.id);
                found.push(handle.id);
            }
            found
        }

        fn assert(self) {
            let mut expected = self.expected.iter().map(|(_, id)| *id).collect_vec();

            // Check next order
            let forward_found = self.traverse_tab_map(|tab_map, prev| tab_map.next(prev));
            assert_eq!(forward_found, expected);

            // Test overflow. Last to first
            assert_eq!(
                self.tab_map
                    .next(forward_found.last())
                    .map(|handle| handle.id),
                expected.first().cloned()
            );

            // Check previous order
            let reversed_found = self.traverse_tab_map(|tab_map, prev| tab_map.prev(prev));
            expected.reverse();
            assert_eq!(reversed_found, expected);

            // Test overflow. First to last
            assert_eq!(
                self.tab_map
                    .prev(reversed_found.last())
                    .map(|handle| handle.id),
                expected.first().cloned(),
            );
        }
    }

    #[test]
    fn test_with_disabled_tab_stop() {
        TabStopMapTest::new()
            .tab_stop(0, 0)
            .tab_non_stop(1)
            .tab_stop(2, 1)
            .tab_stop(3, 2)
            .assert();
    }

    #[test]
    fn test_with_multiple_disabled_tab_stops() {
        TabStopMapTest::new()
            .tab_non_stop(0)
            .tab_stop(1, 0)
            .tab_non_stop(3)
            .tab_stop(3, 1)
            .tab_non_stop(4)
            .assert();
    }

    #[test]
    fn test_tab_group_functionality() {
        TabStopMapTest::new()
            .tab_stop(0, 0)
            .tab_stop(0, 1)
            .tab_group(2, |t| t.tab_stop(0, 2).tab_stop(1, 3))
            .tab_stop(3, 4)
            .tab_stop(4, 5)
            .assert()
    }

    #[test]
    fn test_sibling_groups() {
        TabStopMapTest::new()
            .tab_stop(0, 0)
            .tab_stop(1, 1)
            .tab_group(2, |test| test.tab_stop(0, 2).tab_stop(1, 3))
            .tab_stop(3, 4)
            .tab_stop(4, 5)
            .tab_group(6, |test| test.tab_stop(0, 6).tab_stop(1, 7))
            .tab_stop(7, 8)
            .tab_stop(8, 9)
            .assert();
    }

    #[test]
    fn test_nested_group() {
        TabStopMapTest::new()
            .tab_stop(0, 0)
            .tab_stop(1, 1)
            .tab_group(2, |t| {
                t.tab_group(0, |t| t.tab_stop(0, 2).tab_stop(1, 3))
                    .tab_stop(1, 4)
            })
            .tab_stop(3, 5)
            .tab_stop(4, 6)
            .assert();
    }

    #[test]
    fn test_sibling_nested_groups() {
        TabStopMapTest::new()
            .tab_stop(0, 0)
            .tab_stop(1, 1)
            .tab_group(2, |builder| {
                builder
                    .tab_stop(0, 2)
                    .tab_stop(2, 5)
                    .tab_group(1, |builder| builder.tab_stop(0, 3).tab_stop(1, 4))
                    .tab_group(3, |builder| builder.tab_stop(0, 6).tab_stop(1, 7))
            })
            .tab_stop(3, 8)
            .tab_stop(4, 9)
            .assert();
    }

    #[test]
    fn test_sibling_nested_groups_out_of_order() {
        TabStopMapTest::new()
            .tab_stop(9, 9)
            .tab_stop(8, 8)
            .tab_group(7, |builder| {
                builder
                    .tab_stop(0, 2)
                    .tab_stop(2, 5)
                    .tab_group(3, |builder| builder.tab_stop(1, 7).tab_stop(0, 6))
                    .tab_group(1, |builder| builder.tab_stop(0, 3).tab_stop(1, 4))
            })
            .tab_stop(3, 0)
            .tab_stop(4, 1)
            .assert();
    }
}
