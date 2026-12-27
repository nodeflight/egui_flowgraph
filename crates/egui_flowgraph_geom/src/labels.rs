//! Placement of labels beside wires.

use std::cmp::Ordering;
use std::hash::Hash;
use std::ops::Range;

use crate::junctions::{Split, by_output};
use crate::{
    Diagram, PORT_MARK_LENGTH, Path, Point, Rect, Routes, Scene, TextAlign, TextDirection,
    TextPlace, Vec2,
};

/// Distance between a horizontal section and the label above it. Relative to the
/// text size, as all distances here. Exceeds the radius of junction dots.
const GAP_ABOVE: f32 = 0.3;

/// Distance between a vertical section and the label beside it.
const GAP_BESIDE: f32 = 0.4;

/// Distance between a label and everything except its own section.
const CLEARANCE: f32 = 0.2;

/// Upper bound for the height of block names. The widget and the SVG export draw
/// labels smaller than block names, whose height defines the length of port marks.
const BLOCK_NAME_SIZE: f32 = 1.0 / 0.75;

/// Length of arrowheads.
const ARROW_LENGTH: f32 = 0.65 * BLOCK_NAME_SIZE;

/// Half of the width reserved for arrowheads. Less than [`GAP_ABOVE`], so that a
/// label keeps the full length of its own section.
const ARROW_HALF_WIDTH: f32 = 0.29;

/// Largest part of a label that exceeds a short horizontal section.
const MAX_OVERHANG: f32 = 0.5;

/// Places of the labels of all wires, from [`place_wire_labels`].
///
/// Wires without a label or without a path are in neither list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WireLabels {
    /// Labels to draw, in the order of their first wires.
    pub placed: Vec<WireLabel>,
    /// Indices in [`Scene::wires`] of the wires whose label has no free place, in
    /// ascending order.
    pub left_out: Vec<usize>,
}

/// Label with its place on the canvas.
#[derive(Debug, Clone, PartialEq)]
pub struct WireLabel {
    /// Indices in [`Scene::wires`] of the wires that the label describes, in
    /// ascending order. Contains at least one. All of them have the same output and
    /// the same [`label`](crate::Wire::label).
    pub wires: Vec<usize>,
    /// Place of the text on the canvas.
    pub place: TextPlace,
}

/// Places the labels of the wires on free areas beside them.
///
/// `routes` belongs to `scene`. `size` is the height of labels and of port names in
/// canvas units, and `width` returns the width of a text at the size `1.0`, as for
/// [`Block::place_port_names`](crate::Block::place_port_names). `occupied` lists
/// further areas to keep clear of, such as block names outside their blocks.
///
/// - A label stands above the middle of the longest horizontal section of its wire.
///   If something is in the way, it takes the nearest free place along the section,
///   and then the next shorter section. Without a free place above a horizontal
///   section, it stands beside a vertical one, on the right or else on the left.
/// - A free place covers no block, port name, mark of an open port, arrowhead,
///   occupied area or other label, and no part of the own wire. A place that no wire
///   crosses is preferred. Next comes a place above a horizontal section where
///   vertical sections of other wires cross the text. A place that lies along
///   another wire is never used.
/// - If no section has the length of the text, the label can project over both ends
///   of a horizontal section of at least half its length.
/// - Wires of one output with equal labels share one label on the trunk that only
///   they use. If the trunk has no free place, the label stands on the line that
///   continues it straight on, and then on any branch. Equal
///   labels on branches that separate from a wire with another label or without one
///   are placed for each branch.
/// - A label among wires with other labels stands beside the part that its wire has
///   alone.
/// - A label without a free place is [left out](WireLabels::left_out). The same
///   applies to a wire that others cover completely, unless all of them have the same
///   label.
///
/// Short wires choose first. The places depend neither on the order in which the
/// diagram lists blocks and wires nor on their ids. All labels are level, and the
/// places stay the same at every zoom if `width` does not depend on the zoom.
///
/// # Example
///
/// ```
/// # use egui_flowgraph_geom::*;
/// fn labels<D: Diagram>(scene: &Scene<'_, D>, routes: &Routes<D::WireId>) {
///     let labels = place_wire_labels(scene, routes, 9.0, svg_text_width, &[]);
///     for label in &labels.placed {
///         let wire = &scene.wires()[label.wires[0]];
///         println!("{:?} at {:?}", wire.label(), label.place.position);
///     }
/// }
/// ```
pub fn place_wire_labels<D: Diagram>(
    scene: &Scene<'_, D>,
    routes: &Routes<D::WireId>,
    size: f32,
    width: impl Fn(&str) -> f32,
    occupied: &[Rect],
) -> WireLabels
where
    D::WireId: Clone + Eq + Hash,
{
    let mut labels = WireLabels::default();
    if scene.wires().iter().all(|wire| wire.label().is_none()) {
        return labels;
    }
    let mut obstacles = solid_obstacles(scene, routes, size, &width, occupied);
    let mut groups = vec![];
    for (output, wires) in by_output(scene, routes).iter().enumerate() {
        let label = |wire: usize| scene.wires()[wire].label();
        Branches::new(output, wires).walk(label, &mut groups, &mut obstacles);
    }
    let mut groups: Vec<(f32, Group<'_>)> = groups
        .into_iter()
        .map(|mut group| {
            group.sort_sections();
            (group.length(), group)
        })
        .collect();
    groups.sort_by(|(a, first), (b, second)| {
        a.total_cmp(b).then_with(|| first.position_order(second))
    });

    let mut free = FreePlaces {
        obstacles: Index::new(obstacles),
        placed: vec![],
        size,
    };
    for (_, group) in groups {
        match free.place(&group, width(group.text) * size) {
            Some(place) => labels.placed.push(WireLabel {
                wires: group.wires,
                place,
            }),
            None => labels.left_out.extend(group.wires),
        }
    }
    labels.placed.sort_by_key(|label| label.wires[0]);
    labels.left_out.sort_unstable();
    labels
}

/// Returns the areas that no label covers, each with its clearance.
fn solid_obstacles<D: Diagram>(
    scene: &Scene<'_, D>,
    routes: &Routes<D::WireId>,
    size: f32,
    width: &impl Fn(&str) -> f32,
    occupied: &[Rect],
) -> Vec<Obstacle> {
    let clearance = size * CLEARANCE;
    let mut rects: Vec<Rect> = vec![];
    for block in scene.blocks().iter().filter(|b| b.rect.is_finite()) {
        rects.push(block.rect);
        let names = block.place_port_names(size, width).into_iter();
        let names = names.map(|name| name.place.rect());
        rects.extend(names.filter(|name| !block.rect.contains_rect(name)));
    }
    for port in scene.open_ports().filter(|p| p.block.rect.is_finite()) {
        let [a, tip, b] = port.mark(size * BLOCK_NAME_SIZE * PORT_MARK_LENGTH);
        rects.push(Rect::from_corners(a, b).union(&Rect::from_corners(tip, tip)));
    }
    rects.extend(occupied);
    let arrowheads = routes.iter().map(|(_, path)| {
        let target = path.target();
        let along = target.normal();
        let across = Vec2::new(along.y, along.x) * (size * ARROW_HALF_WIDTH);
        let base = target.position + along * (size * ARROW_LENGTH);
        Rect::from_corners(target.position + across, base + across * -1.0)
    });
    let rects = rects.into_iter().map(|rect| rect.expanded(clearance));
    let rects = rects.chain(arrowheads).filter(Rect::is_finite);
    rects
        .map(|rect| Obstacle {
            rect,
            kind: Kind::Solid,
        })
        .collect()
}

/// Wires of one output with the same label, which is drawn once.
struct Group<'a> {
    text: &'a str,
    /// Number of the output.
    output: usize,
    /// Positions of the wires among those of the output.
    members: Range<usize>,
    /// Indices of the wires, in ascending order.
    wires: Vec<usize>,
    /// Sections that all wires of the group have in common.
    trunk: Vec<Section>,
    /// End of the trunk together with the section of a branch that continues it
    /// straight on. The label is then still at the trunk.
    continued: Vec<Section>,
    /// Sections of some wires of the group.
    branches: Vec<Section>,
}

impl Group<'_> {
    fn sort_sections(&mut self) {
        self.trunk.sort_by(Section::order);
        self.continued.sort_by(Section::order);
        self.branches.sort_by(Section::order);
    }

    /// Adds a section of a branch that begins at `start`, after the sections of the
    /// trunk.
    fn add_to_branch(&mut self, section: Section, start: Point) {
        self.branches.push(section);
        if let Some(end) = self.trunk.last()
            && end.is_horizontal() == section.is_horizontal()
            && end.0.contains(start)
            && section.0.contains(start)
        {
            self.continued.push(Section(end.0.union(&section.0)));
        }
    }

    fn sections(&self) -> impl Iterator<Item = &Section> {
        self.trunk.iter().chain(&self.branches)
    }

    fn length(&self) -> f32 {
        rounded(self.sections().map(Section::length).sum())
    }

    /// Compares by position and text. Only groups that look the same are left to the
    /// order of the wires.
    fn position_order(&self, other: &Self) -> Ordering {
        let mut pairs = self.sections().zip(other.sections());
        let unequal = pairs.find_map(|(a, b)| {
            let order = a.position_order(b);
            order.is_ne().then_some(order)
        });
        unequal
            .unwrap_or(Ordering::Equal)
            .then_with(|| self.text.cmp(other.text))
            .then_with(|| self.wires.cmp(&other.wires))
    }
}

/// Straight piece of a wire, stored as a rectangle without height or width.
#[derive(Debug, Clone, Copy)]
struct Section(Rect);

impl Section {
    fn is_horizontal(&self) -> bool {
        self.0.min().y == self.0.max().y
    }

    fn length(&self) -> f32 {
        let size = self.0.size();
        size.x + size.y
    }

    /// Puts horizontal sections before vertical ones, and long ones before short
    /// ones.
    fn order(&self, other: &Self) -> Ordering {
        let is_horizontal = other.is_horizontal().cmp(&self.is_horizontal());
        let length = rounded(other.length()).total_cmp(&rounded(self.length()));
        is_horizontal
            .then(length)
            .then_with(|| self.position_order(other))
    }

    fn position_order(&self, other: &Self) -> Ordering {
        let coordinates = |section: &Self| {
            let (min, max) = (section.0.min(), section.0.max());
            [min.y, min.x, max.y, max.x]
        };
        let pairs = coordinates(self).into_iter().zip(coordinates(other));
        let orders = pairs.map(|(a, b)| a.total_cmp(&b));
        orders.fold(Ordering::Equal, Ordering::then)
    }
}

/// Removes the rounding errors by which the lengths in a moved diagram vary, so that
/// equal lengths stay equal.
fn rounded(length: f32) -> f32 {
    (length * 64.0).round() / 64.0
}

/// Wires of one output as a tree, which branches where they separate.
struct Branches<'a> {
    output: usize,
    wires: &'a [(usize, &'a Path)],
    /// End of the common part of each wire and the next one.
    splits: Vec<Cut>,
}

/// Point that divides a path.
#[derive(Debug, Clone, Copy)]
struct Cut {
    at: Point,
    /// Index of the first point of the path at or after `at`.
    corner: usize,
    /// Distance from the output along the path.
    distance: f32,
}

impl Cut {
    fn new(path: &Path, at: Point, corner: usize) -> Self {
        let mut distance = 0.0;
        let mut last = path.points()[0];
        for &point in path.points()[..corner].iter().chain([&at]) {
            let step = point - last;
            distance += step.x.abs() + step.y.abs();
            last = point;
        }
        Self {
            at,
            corner,
            distance,
        }
    }
}

impl<'a> Branches<'a> {
    fn new(output: usize, wires: &'a [(usize, &'a Path)]) -> Self {
        let splits = wires.windows(2).map(|pair| {
            let split = Split::new(pair[0].1, pair[1].1);
            Cut::new(pair[1].1, split.at, split.corner)
        });
        Self {
            output,
            wires,
            splits: splits.collect(),
        }
    }

    /// Adds every section of the tree once to `obstacles`, and the largest subtrees
    /// whose wires all have the same label to `groups`.
    fn walk<'t>(
        &self,
        label: impl Fn(usize) -> Option<&'t str>,
        groups: &mut Vec<Group<'t>>,
        obstacles: &mut Vec<Obstacle>,
    ) {
        let root = Cut::new(self.wires[0].1, self.wires[0].1.points()[0], 0);
        // Wires with a common part, the start of the part that no other wire has, and
        // the group that contains them. A stack, because the depth has no limit.
        let mut parts = vec![(0..self.wires.len(), root, None)];
        while let Some((members, start, parent)) = parts.pop() {
            let path = self.wires[members.start].1;
            let splits = &self.splits[members.start..members.end - 1];
            let nearest = splits
                .iter()
                .min_by(|a, b| a.distance.total_cmp(&b.distance));
            let end = nearest.copied().unwrap_or_else(|| {
                let last = path.points().len() - 1;
                Cut::new(path, path.points()[last], last)
            });
            let group = parent.or_else(|| {
                let group = self.group(&members, &label)?;
                groups.push(group);
                Some(groups.len() - 1)
            });
            for section in sections(path, start, end) {
                obstacles.push(Obstacle {
                    rect: section.0,
                    kind: Kind::Wire {
                        output: self.output,
                        members: members.clone(),
                    },
                });
                match (group, parent) {
                    (None, _) => {}
                    (Some(group), None) => groups[group].trunk.push(section),
                    (Some(group), Some(_)) => groups[group].add_to_branch(section, start.at),
                }
            }
            if nearest.is_some() {
                let mut first = members.start;
                for i in members.clone() {
                    let is_last = i + 1 == members.end;
                    if is_last || self.splits[i].distance <= end.distance {
                        parts.push((first..i + 1, end, group));
                        first = i + 1;
                    }
                }
            }
        }
    }

    /// Returns the group of some wires without its sections; `None` if they do not
    /// have the same label.
    fn group<'t>(
        &self,
        members: &Range<usize>,
        label: impl Fn(usize) -> Option<&'t str>,
    ) -> Option<Group<'t>> {
        let wires = self.wires[members.clone()].iter();
        let mut wires: Vec<usize> = wires.map(|(wire, _)| *wire).collect();
        let text = label(wires[0])?;
        if wires.iter().any(|&wire| label(wire) != Some(text)) {
            return None;
        }
        wires.sort_unstable();
        Some(Group {
            text,
            output: self.output,
            members: members.clone(),
            wires,
            trunk: vec![],
            continued: vec![],
            branches: vec![],
        })
    }
}

/// Returns the straight pieces of a path between two points on it.
fn sections(path: &Path, start: Cut, end: Cut) -> impl Iterator<Item = Section> {
    let between = path.points().get(start.corner..end.corner);
    let points = between.unwrap_or_default().iter().copied().chain([end.at]);
    let pieces = points.scan(start.at, |last, point| {
        Some((std::mem::replace(last, point), point))
    });
    pieces
        .filter(|(from, to)| from != to)
        .map(|(from, to)| Section(Rect::from_corners(from, to)))
}

/// Area that a label avoids.
struct Obstacle {
    rect: Rect,
    kind: Kind,
}

enum Kind {
    /// Block, text, mark or arrowhead.
    Solid,
    /// Section of the wires at the positions `members` of an output.
    Wire {
        output: usize,
        members: Range<usize>,
    },
}

/// Bounding boxes of the obstacles as a balanced tree, which finds those near an area
/// without a search through all.
struct Index {
    obstacles: Vec<Obstacle>,
    nodes: Vec<Node>,
}

/// Node of the tree, followed by the nodes below it.
struct Node {
    bounds: Rect,
    /// Obstacles of a leaf; empty for other nodes.
    leaf: Range<usize>,
    /// Index of the first node that is not below this one.
    next: usize,
}

impl Index {
    const LEAF_SIZE: usize = 4;

    fn new(mut obstacles: Vec<Obstacle>) -> Self {
        let mut nodes = vec![];
        Self::add(&mut obstacles, 0, &mut nodes);
        Self { obstacles, nodes }
    }

    /// Adds the node for a part of the obstacles, which begins at `first`.
    fn add(part: &mut [Obstacle], first: usize, nodes: &mut Vec<Node>) {
        let rects = part.iter().map(|obstacle| obstacle.rect);
        let Some(bounds) = rects.reduce(|a, b| a.union(&b)) else {
            return;
        };
        let index = nodes.len();
        let is_leaf = part.len() <= Self::LEAF_SIZE;
        nodes.push(Node {
            bounds,
            leaf: if is_leaf {
                first..first + part.len()
            } else {
                0..0
            },
            next: 0,
        });
        if !is_leaf {
            // The bounds of long lines hide where the lines are.
            let centers = part.iter().map(|obstacle| obstacle.rect.center());
            let centers = centers.map(|center| Rect::from_corners(center, center));
            let extent = centers.reduce(|a, b| a.union(&b)).unwrap_or(bounds).size();
            let position = |obstacle: &Obstacle| {
                let center = obstacle.rect.center();
                if extent.x > extent.y {
                    center.x
                } else {
                    center.y
                }
            };
            let middle = part.len() / 2;
            part.select_nth_unstable_by(middle, |a, b| position(a).total_cmp(&position(b)));
            let (left, right) = part.split_at_mut(middle);
            Self::add(left, first, nodes);
            Self::add(right, first + middle, nodes);
        }
        nodes[index].next = nodes.len();
    }

    /// Calls `visit` for a superset of the obstacles that overlap `area`.
    fn near<'a>(&'a self, area: &Rect, mut visit: impl FnMut(&'a Obstacle)) {
        let mut i = 0;
        while let Some(node) = self.nodes.get(i) {
            if node.bounds.overlaps(area) {
                self.obstacles[node.leaf.clone()]
                    .iter()
                    .for_each(&mut visit);
                i += 1;
            } else {
                i = node.next;
            }
        }
    }
}

/// Side of a section on which a label stands.
#[derive(Clone, Copy, PartialEq)]
enum Position {
    /// Above a horizontal section.
    Above,
    /// To the right of a vertical section.
    Right,
    /// To the left of a vertical section.
    Left,
}

/// What a place has to fulfil, in the order in which a label tries it.
#[derive(Clone, Copy, PartialEq)]
enum Demand {
    /// Lies within the length of the section, and no wire crosses it.
    Clear,
    /// Lies within the length of a horizontal section. Other wires can cross it.
    Crossed,
    /// Projects over both ends of a horizontal section, and no wire crosses it.
    Overhanging,
}

/// Search for places that nothing covers.
struct FreePlaces {
    obstacles: Index,
    /// Labels that have their places, each with its clearance.
    placed: Vec<Rect>,
    size: f32,
}

impl FreePlaces {
    /// Returns the best place for the label of a group and occupies it.
    fn place(&mut self, group: &Group<'_>, width: f32) -> Option<TextPlace> {
        if !(self.size.is_finite() && self.size > 0.0 && width.is_finite()) {
            return None;
        }
        let place = [&group.trunk, &group.continued, &group.branches]
            .into_iter()
            .find_map(|sections| {
                [Demand::Clear, Demand::Crossed, Demand::Overhanging]
                    .into_iter()
                    .find_map(|demand| {
                        sections
                            .iter()
                            .find_map(|section| self.beside(group, section, width, demand))
                    })
            })?;
        let covered = place.rect().expanded(self.size * CLEARANCE);
        self.placed.push(covered);
        Some(place)
    }

    fn beside(
        &self,
        group: &Group<'_>,
        section: &Section,
        width: f32,
        demand: Demand,
    ) -> Option<TextPlace> {
        let positions: &[Position] = match (section.is_horizontal(), demand) {
            (true, _) => &[Position::Above],
            (false, Demand::Clear) => &[Position::Right, Position::Left],
            // A crossing wire would run along the section.
            (false, Demand::Crossed | Demand::Overhanging) => &[],
        };
        positions
            .iter()
            .find_map(|&position| self.along(group, section, width, demand, position))
    }

    /// Returns the free place on one side of a section that is nearest to its middle.
    fn along(
        &self,
        group: &Group<'_>,
        section: &Section,
        width: f32,
        demand: Demand,
        position: Position,
    ) -> Option<TextPlace> {
        let (min, max) = (section.0.min(), section.0.max());
        // Range of the middle of the text along the section.
        let (from, to, half) = match position {
            Position::Above => (min.x, max.x, width * 0.5),
            Position::Right | Position::Left => (min.y, max.y, self.size * 0.5),
        };
        let middle = from + (to - from) * 0.5;
        let range = match demand {
            Demand::Clear | Demand::Crossed => (from + half, to - half),
            Demand::Overhanging if to - from >= width * MAX_OVERHANG => (middle, middle),
            Demand::Overhanging => return None,
        };
        if range.0.partial_cmp(&range.1).is_none_or(Ordering::is_gt) {
            return None;
        }

        let at = |along: f32| {
            let (align, x, y) = match position {
                Position::Above => {
                    let y = min.y - self.size * (GAP_ABOVE + 0.5);
                    (TextAlign::Middle, along, y)
                }
                Position::Right => {
                    let x = min.x + self.size * GAP_BESIDE;
                    (TextAlign::Start, x, along)
                }
                Position::Left => {
                    let x = min.x - self.size * GAP_BESIDE;
                    (TextAlign::End, x, along)
                }
            };
            TextPlace {
                position: Point::new(x, y),
                align,
                direction: TextDirection::Level,
                size: self.size,
                width,
            }
        };
        let swept = at(range.0).rect().union(&at(range.1).rect());
        let mut blocked = vec![];
        let mut block = |rect: Rect| {
            if rect.overlaps(&swept) {
                blocked.push(match position {
                    Position::Above => (rect.min().x - half, rect.max().x + half),
                    Position::Right | Position::Left => (rect.min().y - half, rect.max().y + half),
                });
            }
        };
        self.obstacles
            .near(&swept.expanded(self.size * GAP_BESIDE), |obstacle| {
                if let Some(clearance) = self.clearance(obstacle, group, demand, position) {
                    block(obstacle.rect.expanded(clearance));
                }
            });
        self.placed.iter().copied().for_each(&mut block);
        nearest_free(range, middle, &mut blocked).map(at)
    }

    /// Returns the distance that a label keeps from an obstacle beyond its rectangle;
    /// `None` if the label can cover it.
    fn clearance(
        &self,
        obstacle: &Obstacle,
        group: &Group<'_>,
        demand: Demand,
        position: Position,
    ) -> Option<f32> {
        // The section of the label itself is farther away than each of these
        // distances.
        let is_above = position == Position::Above;
        let relative = match &obstacle.kind {
            Kind::Solid => 0.0,
            Kind::Wire { output, members }
                if *output == group.output
                    && members.start < group.members.end
                    && group.members.start < members.end =>
            {
                CLEARANCE
            }
            Kind::Wire { .. } if is_above && !Section(obstacle.rect).is_horizontal() => {
                match demand {
                    Demand::Crossed => return None,
                    Demand::Clear | Demand::Overhanging => CLEARANCE,
                }
            }
            // Next to a second parallel wire, the label would belong to either.
            Kind::Wire { .. } if is_above => GAP_ABOVE * 0.95,
            Kind::Wire { .. } => GAP_BESIDE * 0.95,
        };
        Some(self.size * relative)
    }
}

/// Returns the value in `range` nearest to `wanted` that lies inside none of the
/// intervals; the smaller one of two at the same distance.
fn nearest_free(range: (f32, f32), wanted: f32, blocked: &mut [(f32, f32)]) -> Option<f32> {
    blocked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut start, end) = range;
    let mut best: Option<f32> = None;
    for &(from, to) in blocked.iter().chain([&(f32::INFINITY, f32::INFINITY)]) {
        if from >= start {
            let nearest = wanted.clamp(start, from.min(end).max(start));
            let distance = |at: f32| (at - wanted).abs();
            if best.is_none_or(|best| distance(nearest) < distance(best)) {
                best = Some(nearest);
            }
        }
        start = start.max(to);
        if start > end {
            break;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Rng, TestDiagram, rect};
    use crate::{MazeRouter, Router, SimpleRouter, bounds};

    /// Text height in the tests, where a character is 5 wide.
    const SIZE: f32 = 10.0;

    fn width(text: &str) -> f32 {
        text.chars().count() as f32 * 0.5
    }

    fn place_beside(
        diagram: &TestDiagram,
        router: &dyn Router,
        occupied: &[Rect],
    ) -> (Routes<u32>, WireLabels) {
        let scene = Scene::new(diagram);
        let mut routes = Routes::new();
        routes.update(&scene, router);
        let labels = place_wire_labels(&scene, &routes, SIZE, width, occupied);
        (routes, labels)
    }

    fn place(diagram: &TestDiagram, occupied: &[Rect]) -> WireLabels {
        place_beside(diagram, &SimpleRouter::default(), occupied).1
    }

    /// Returns the wires and the area of the only label.
    #[track_caller]
    fn only(labels: &WireLabels) -> (&[usize], Rect) {
        assert!(labels.left_out.is_empty(), "{labels:?}");
        let [label] = &labels.placed[..] else {
            panic!("{labels:?}");
        };
        (&label.wires, label.place.rect())
    }

    /// Two blocks with a straight wire at y = 10, from x = 40 to `x`.
    fn pair(x: f32, label: &str) -> TestDiagram {
        let mut diagram = TestDiagram::default();
        let (a, b) = (diagram.block(0.0, 0.0), diagram.block(x, 0.0));
        diagram.labelled_wire(a, b, label);
        diagram
    }

    /// Adds a wire from a new block far above to one far below, vertical at `x`.
    fn add_vertical(diagram: &mut TestDiagram, x: f32) -> u32 {
        let a = diagram.block(x - 100.0, -200.0);
        let b = diagram.block(x + 100.0, 200.0);
        let wire = diagram.wire(a, b);
        let bends = vec![Point::new(x, -190.0), Point::new(x, 210.0)];
        diagram.wires.last_mut().unwrap().bends = bends;
        wire
    }

    #[test]
    fn label_stands_above_the_middle_of_a_horizontal_wire() {
        let diagram = pair(140.0, "speed");
        let labels = place(&diagram, &[]);
        assert_eq!(only(&labels), (&[0][..], rect(77.5, -3.0, 25.0, 10.0)));
        assert_eq!(labels.placed[0].place.direction, TextDirection::Level);
    }

    #[test]
    fn longest_horizontal_section_wins() {
        let mut diagram = pair(300.0, "speed");
        diagram.move_block(1, Vec2::new(0.0, 100.0));
        diagram.wires[0].bends = vec![Point::new(100.0, 10.0), Point::new(100.0, 110.0)];
        let labels = place(&diagram, &[]);
        // From 100 to 300.
        assert_eq!(only(&labels).1, rect(187.5, 97.0, 25.0, 10.0));
    }

    #[test]
    fn label_of_a_vertical_wire_stands_beside_it() {
        let mut diagram = pair(60.0, "speed");
        diagram.move_block(1, Vec2::new(0.0, 200.0));
        diagram.wires[0].bends = vec![Point::new(50.0, 10.0), Point::new(50.0, 210.0)];
        let right = rect(54.0, 105.0, 25.0, 10.0);
        assert_eq!(only(&place(&diagram, &[])).1, right);
        // Slides past an obstacle, whose clearance is 2.
        let small = rect(60.0, 100.0, 10.0, 10.0);
        assert_eq!(
            only(&place(&diagram, &[small])).1,
            rect(54.0, 112.0, 25.0, 10.0)
        );
        let whole = rect(60.0, 0.0, 10.0, 300.0);
        let left = rect(21.0, 105.0, 25.0, 10.0);
        assert_eq!(only(&place(&diagram, &[whole])).1, left);
    }

    #[test]
    fn label_slides_to_the_nearest_free_place() {
        let diagram = pair(240.0, "speed");
        let taken = rect(140.0, -5.0, 10.0, 10.0);
        // The middle is at 140. To the left, the way is shorter.
        assert_eq!(
            only(&place(&diagram, &[taken])).1,
            rect(113.0, -3.0, 25.0, 10.0)
        );
        // The smaller coordinate wins at the same distance.
        let centred = rect(135.0, -5.0, 10.0, 10.0);
        assert_eq!(
            only(&place(&diagram, &[centred])).1,
            rect(108.0, -3.0, 25.0, 10.0)
        );
    }

    #[test]
    fn blocks_marks_and_port_names_are_obstacles() {
        let mut diagram = pair(240.0, "speed");
        // Ends 5 above the wire, and has an open input at the bottom.
        diagram.block(120.0, -20.0);
        let above = only(&place(&diagram, &[])).1;
        assert!(
            !above.overlaps(&rect(120.0, -20.0, 40.0, 20.0)),
            "{above:?}"
        );

        // The mark at the bottom of the block reaches into the strip of the label.
        let mut diagram = pair(240.0, "speed");
        diagram.block(120.0, -25.0);
        diagram.blocks[2].rect = rect(120.0, -25.0, 40.0, 20.0);
        let label = only(&place(&diagram, &[])).1;
        let scene = Scene::new(&diagram);
        let names = scene.blocks()[2].place_port_names(SIZE, width);
        for name in names {
            assert!(!label.overlaps(&name.place.rect()));
        }
        let trim = scene.port(&crate::Endpoint::new(2, "trim")).unwrap();
        for corner in trim.mark(6.0) {
            assert!(!label.contains(corner), "{label:?} {corner:?}");
        }
    }

    #[test]
    fn labels_keep_clear_of_each_other() {
        // The labels of both wires fit only side by side.
        let mut diagram = pair(240.0, "first");
        let (a, b) = (diagram.block(60.0, -12.0), diagram.block(160.0, -12.0));
        diagram.blocks[2].rect = rect(60.0, -24.0, 40.0, 20.0);
        diagram.blocks[3].rect = rect(180.0, -24.0, 40.0, 20.0);
        diagram.labelled_wire(a, b, "second");
        let labels = place(&diagram, &[]);
        assert!(labels.left_out.is_empty(), "{labels:?}");
        let [first, second] = &labels.placed[..] else {
            panic!("{labels:?}");
        };
        assert!(!first.place.rect().overlaps(&second.place.rect()));
    }

    #[test]
    fn place_without_a_crossing_wire_is_preferred() {
        let mut diagram = pair(240.0, "speed");
        add_vertical(&mut diagram, 140.0);
        let label = only(&place(&diagram, &[])).1;
        assert_eq!(label, rect(113.0, -3.0, 25.0, 10.0));

        // Without room beside the crossing, the label covers it.
        let mut diagram = pair(80.0, "speed");
        add_vertical(&mut diagram, 60.0);
        let label = only(&place(&diagram, &[])).1;
        assert_eq!(label, rect(47.5, -3.0, 25.0, 10.0));
    }

    #[test]
    fn label_does_not_lie_along_another_wire() {
        let mut diagram = pair(240.0, "speed");
        let (a, b) = (diagram.block(-100.0, -60.0), diagram.block(340.0, -60.0));
        diagram.wire(a, b);
        // The other wire runs through the whole strip above the label's own wire.
        let bends = [(-50.0, -50.0), (-50.0, 4.0), (330.0, 4.0), (330.0, -50.0)];
        diagram.wires[1].bends = crate::testing::points(&bends);
        let labels = place(&diagram, &[]);
        assert_eq!(labels.placed, []);
        assert_eq!(labels.left_out, [0]);
    }

    #[test]
    fn long_text_projects_over_a_short_section() {
        // The section is 40 long, and the text 50. The blocks are in the way.
        let diagram = pair(80.0, "0123456789");
        assert_eq!(place(&diagram, &[]).left_out, [0]);
        // Above the blocks, both ends are free.
        let mut diagram = pair(80.0, "0123456789");
        diagram.wires[0].bends = crate::testing::points(&[(45.0, -40.0), (75.0, -40.0)]);
        // Leaves no place beside the vertical sections.
        let beside = [
            rect(-100.0, -30.0, 140.0, 30.0),
            rect(80.0, -30.0, 100.0, 30.0),
        ];
        let label = only(&place(&diagram, &beside)).1;
        assert_eq!(label, rect(35.0, -53.0, 50.0, 10.0));
        // A section of less than half the text does not carry it.
        diagram.wires[0].label = "0123456789abcdef".to_owned();
        assert_eq!(place(&diagram, &beside).left_out, [0]);
    }

    /// One output with wires to three blocks, which separate after a trunk to x = 140.
    fn fan(labels: [&str; 3]) -> TestDiagram {
        let mut diagram = TestDiagram::default();
        let source = diagram.block(0.0, 0.0);
        for (y, label) in [-100.0, 0.0, 100.0].into_iter().zip(labels) {
            let target = diagram.block(300.0, y);
            diagram.labelled_wire(source, target, label);
            if y != 0.0 {
                let bends = [Point::new(140.0, 10.0), Point::new(140.0, y + 10.0)];
                diagram.wires.last_mut().unwrap().bends = bends.to_vec();
            }
        }
        diagram
    }

    #[test]
    fn equal_labels_are_drawn_once_on_the_trunk() {
        let labels = place(&fan(["speed"; 3]), &[]);
        assert_eq!(
            only(&labels),
            (&[0, 1, 2][..], rect(77.5, -3.0, 25.0, 10.0))
        );
        // A trunk of 10 is too short. The label moves along the straight line to the
        // middle block.
        let mut diagram = fan(["speed"; 3]);
        for wire in &mut diagram.wires {
            wire.bends.iter_mut().for_each(|bend| bend.x = 50.0);
        }
        let labels = place(&diagram, &[]);
        assert_eq!(only(&labels).1, rect(157.5, -3.0, 25.0, 10.0));
        // Without room on the trunk, one of the branches has the label.
        let trunk = rect(40.0, -100.0, 95.0, 200.0);
        let labels = place(&fan(["speed"; 3]), &[trunk]);
        let (wires, place) = only(&labels);
        assert_eq!(wires, [0, 1, 2]);
        assert!(place.min().x > 140.0, "{place:?}");
    }

    #[test]
    fn different_labels_stand_on_the_own_parts() {
        let labels = place(&fan(["a", "b", "c"]), &[]);
        assert!(labels.left_out.is_empty(), "{labels:?}");
        for (i, label) in labels.placed.iter().enumerate() {
            assert_eq!(label.wires, [i]);
            let place = label.place.rect();
            assert!(place.min().x > 140.0, "{place:?}");
            assert_eq!(place.max().y, i as f32 * 100.0 - 93.0);
        }
        assert_eq!(labels.placed.len(), 3);
    }

    #[test]
    fn a_wire_without_a_label_keeps_labels_off_the_trunk() {
        let labels = place(&fan(["speed", "", "speed"]), &[]);
        assert!(labels.left_out.is_empty(), "{labels:?}");
        let wires: Vec<_> = labels.placed.iter().map(|label| &label.wires).collect();
        assert_eq!(wires, [&[0], &[2]]);
        for label in &labels.placed {
            assert!(label.place.rect().min().x > 140.0, "{label:?}");
        }
    }

    #[test]
    fn covered_wire_with_another_label_is_left_out() {
        let mut diagram = pair(140.0, "a");
        diagram.labelled_wire(0, 1, "b");
        let labels = place(&diagram, &[]);
        assert_eq!(
            (labels.placed.len(), &labels.left_out[..]),
            (0, &[0, 1][..])
        );
        diagram.wires[1].label = "a".to_owned();
        assert_eq!(only(&place(&diagram, &[])).0, [0, 1]);
    }

    #[test]
    fn unusable_input_places_nothing() {
        assert_eq!(place(&pair(140.0, ""), &[]), WireLabels::default());
        let diagram = pair(140.0, "speed");
        let scene = Scene::new(&diagram);
        let mut routes = Routes::new();
        // No path belongs to neither list.
        let labels = |routes: &Routes<u32>, size: f32, width: f32| {
            place_wire_labels(&scene, routes, size, |_| width, &[])
        };
        assert_eq!(labels(&routes, SIZE, 1.0), WireLabels::default());
        routes.update(&scene, &SimpleRouter::default());
        for (size, width) in [
            (0.0, 1.0),
            (-1.0, 1.0),
            (f32::NAN, 1.0),
            (f32::INFINITY, 1.0),
            (SIZE, f32::NAN),
            (SIZE, f32::INFINITY),
        ] {
            assert_eq!(labels(&routes, size, width).left_out, [0], "{size} {width}");
        }
        let far = [f32::NAN, f32::INFINITY, f32::MAX].map(|at| rect(0.0, 0.0, at, at));
        assert_eq!(place(&diagram, &far).left_out, [0]);
        let mut diagram = pair(f32::MAX / 4.0, "speed");
        diagram.move_block(0, Vec2::new(f32::MIN / 4.0, 0.0));
        place(&diagram, &[]);
    }

    /// Returns a random diagram in which most wires have a label.
    fn random(rng: &mut Rng) -> TestDiagram {
        let blocks = 4 + rng.below(20);
        let mut diagram = TestDiagram::random(rng, blocks, blocks * 3 / 2);
        for wire in &mut diagram.wires {
            wire.label = ["", "a", "speed", "speed", "temperature"][rng.below(5)].to_owned();
        }
        diagram
    }

    #[test]
    fn labels_in_random_diagrams_cover_nothing() {
        let mut rng = Rng::new(11);
        let (mut placed, mut left_out) = (0, 0);
        for i in 0..200 {
            let diagram = random(&mut rng);
            let router: &dyn Router = if i % 2 == 0 {
                &MazeRouter::default()
            } else {
                &SimpleRouter::default()
            };
            let (routes, labels) = place_beside(&diagram, router, &[]);
            let scene = Scene::new(&diagram);
            let mut solid: Vec<Rect> = vec![];
            for block in scene.blocks() {
                solid.push(block.rect);
                let names = block.place_port_names(SIZE, width).into_iter();
                solid.extend(names.map(|name| name.place.rect()));
            }
            for port in scene.open_ports() {
                let [a, tip, b] = port.mark(SIZE * 0.6);
                solid.push(Rect::from_corners(a, b).union(&Rect::from_corners(tip, tip)));
            }
            for (n, label) in labels.placed.iter().enumerate() {
                let area = label.place.rect();
                assert!(
                    !solid.iter().any(|other| other.overlaps(&area)),
                    "{label:?}"
                );
                let others = &labels.placed[..n];
                assert!(!others.iter().any(|b| b.place.rect().overlaps(&area)));
                for (wire, path) in routes.iter() {
                    let is_own = label.wires.contains(&wire);
                    for (a, b) in path.segments() {
                        let touches = Rect::from_corners(a, b).overlaps(&area);
                        assert!(!touches || (!is_own && a.x == b.x), "{label:?} {a:?} {b:?}");
                    }
                }
            }
            // Every wire with a label and a path is in one of the lists.
            let mut listed: Vec<usize> = labels.left_out.clone();
            listed.extend(labels.placed.iter().flat_map(|label| &label.wires));
            listed.sort_unstable();
            let labelled = routes.iter().map(|(wire, _)| wire);
            let labelled = labelled.filter(|&wire| scene.wires()[wire].label().is_some());
            assert_eq!(listed, labelled.collect::<Vec<_>>());
            placed += labels.placed.len();
            left_out += labels.left_out.len();
        }
        // The diagrams test both outcomes.
        assert!(placed > left_out && left_out > 0, "{placed} {left_out}");
    }

    /// Returns the texts with their places, sorted by position.
    fn drawn(diagram: &TestDiagram, labels: &WireLabels) -> Vec<(String, TextPlace)> {
        let label = |label: &WireLabel| (diagram.wires[label.wires[0]].label.clone(), label.place);
        let mut drawn: Vec<_> = labels.placed.iter().map(label).collect();
        drawn.sort_by(|(_, a), (_, b)| {
            let (a, b) = (a.position, b.position);
            a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y))
        });
        drawn
    }

    #[test]
    fn order_and_ids_do_not_matter() {
        let mut rng = Rng::new(13);
        let mut compared = 0;
        for _ in 0..200 {
            let mut diagram = random(&mut rng);
            // Returns the labels, and the paths in an order that ignores the ids.
            let result = |diagram: &TestDiagram| {
                let (routes, labels) = place_beside(diagram, &SimpleRouter::default(), &[]);
                let paths = routes.iter().map(|(_, path)| format!("{path:?}"));
                let mut paths: Vec<_> = paths.collect();
                paths.sort_unstable();
                (drawn(diagram, &labels), paths)
            };
            let (before, paths) = result(&diagram);
            rng.shuffle(&mut diagram.blocks);
            rng.shuffle(&mut diagram.wires);
            for (id, wire) in diagram.wires.iter_mut().enumerate() {
                wire.id = id as u32;
            }
            let (after, new_paths) = result(&diagram);
            // The router picks one of several equally good shapes by the order of the
            // blocks.
            if new_paths == paths {
                assert_eq!(after, before);
                compared += 1;
            }
        }
        assert!(compared > 150, "{compared}");
    }

    #[test]
    fn position_of_the_diagram_does_not_matter() {
        let mut rng = Rng::new(17);
        for _ in 0..100 {
            let mut diagram = random(&mut rng);
            let router = SimpleRouter::default();
            let (routes, before) = place_beside(&diagram, &router, &[]);
            let corner = bounds(&Scene::new(&diagram), &routes).unwrap().min();
            // Exact in f32, so that the router finds the same shapes.
            let step = Vec2::new(4096.0, -2048.0);
            for id in 0..diagram.blocks.len() as u32 {
                diagram.move_block(id, step);
            }
            let (_, after) = place_beside(&diagram, &router, &[]);
            assert_eq!(before.left_out, after.left_out, "{corner:?}");
            for (a, b) in before.placed.iter().zip(&after.placed) {
                let moved = b.place.position - (a.place.position + step);
                assert!(moved.x.abs() < 0.01 && moved.y.abs() < 0.01, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn index_finds_all_obstacles_near_an_area() {
        let mut rng = Rng::new(19);
        for count in [0, 1, 8, 9, 200] {
            let area = |rng: &mut Rng| {
                let (at, extent) = (rng.point(50), rng.point(8));
                Rect::from_min_size(at, Vec2::new(extent.x, extent.y))
            };
            let rects: Vec<Rect> = (0..count).map(|_| area(&mut rng)).collect();
            let obstacles = rects.iter().map(|&rect| Obstacle {
                rect,
                kind: Kind::Solid,
            });
            let index = Index::new(obstacles.collect());
            for _ in 0..50 {
                let area = area(&mut rng).expanded(1.0);
                let mut found = 0;
                index.near(&area, |obstacle| {
                    found += usize::from(obstacle.rect.overlaps(&area));
                });
                let expected = rects.iter().filter(|rect| rect.overlaps(&area)).count();
                assert_eq!(found, expected);
            }
        }
    }

    #[test]
    fn nearest_free_value_avoids_all_intervals() {
        let free = |blocked: &[(f32, f32)]| nearest_free((0.0, 10.0), 5.0, &mut blocked.to_vec());
        assert_eq!(free(&[]), Some(5.0));
        assert_eq!(free(&[(4.0, 7.0)]), Some(4.0));
        assert_eq!(free(&[(3.0, 6.0), (1.0, 4.0)]), Some(6.0));
        assert_eq!(free(&[(4.0, 6.0)]), Some(4.0));
        assert_eq!(free(&[(-1.0, 8.0), (8.0, 11.0)]), Some(8.0));
        assert_eq!(free(&[(-1.0, 8.0), (7.0, 11.0)]), None);
        assert_eq!(free(&[(f32::NEG_INFINITY, f32::INFINITY)]), None);
    }
}
