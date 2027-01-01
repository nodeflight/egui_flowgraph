//! Router that searches a grid of lines around blocks and wires.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};

use crate::path::{direction, is_horizontal, midpoint, positive_stub, push_simplified};
use crate::router::{enters, fitting_stub};
use crate::{
    Anchor, DEFAULT_STUB, Path, Point, Rect, RouteRequest, Router, Side, SimpleRouter, Vec2,
};

/// Router that finds its way between blocks and keeps wires of different outputs
/// apart.
///
/// The router searches for the wire with the lowest cost. In descending weight,
/// the cost counts:
///
/// 1. blocks that the wire passes through,
/// 2. sections on top of a wire from another output, or closer to it than
///    [`spacing`](MazeRouter::spacing),
/// 3. sections through a [text](RouteRequest::texts) outside the blocks,
/// 4. sections closer to a block than half a [`stub`](MazeRouter::stub),
/// 5. crossings and bends, with more for a crossing of the arrow at another port,
/// 6. length.
///
/// The wire passes through a block only if no free way exists. The other terms are
/// weighed against each other: a wire takes a long detour rather than lying on top
/// of another one, and a short detour rather than crossing one.
///
/// A wire from an output that already has wires branches off where the
/// additional line is cheapest, so wires from the same output share a trunk.
///
/// Wires are routed one after another and never revise an earlier one. Each keeps
/// clear of the space in front of the [`pending`](RouteRequest::pending) ports. The
/// result is therefore good and not optimal.
///
/// During a drag, a wire keeps the shape of its
/// [previous path](RouteRequest::previous) while that shape is clear of blocks and
/// costs at most about twice as much as the cheapest one. Where every way leads
/// through a block, the limit on the cost alone decides.
///
/// Every finite coordinate is valid. Where the cost exceeds the range of the search,
/// from a length of about 2^24 stubs on, or where the diagram has too many lines to
/// search, the wire gets the shape of a [`SimpleRouter`] or passes through a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MazeRouter {
    /// Preferred length of the straight piece at each port, and preferred distance
    /// from blocks. Both shrink where the space is narrow. A value that is not
    /// positive and finite counts as `1.0`.
    pub stub: f32,
    /// Distance between parallel wires from different outputs. A value that is not
    /// positive and finite counts as `1.0`.
    pub spacing: f32,
}

impl MazeRouter {
    /// Creates a router. The spacing is half of `stub`.
    pub const fn new(stub: f32) -> Self {
        Self {
            stub,
            spacing: stub * 0.5,
        }
    }

    /// Returns the points of the best wire during a drag.
    fn follow(&self, request: &RouteRequest<'_>, previous: &Path) -> Option<Vec<Point>> {
        // The section between two corners moves along with the ports. The search
        // without the previous path finds its place, which the wire also has after
        // the drag.
        if previous.corners().len() <= 2 {
            let fresh = RouteRequest {
                previous: None,
                ..*request
            };
            let search = Search::new(&fresh, self)?;
            if let Some(near) = search.near()
                && follows(&near.points, previous, positive_stub(self.stub))
                && !search.enters_block(&near.points)
            {
                return Some(near.points);
            }
        }
        let previous = stretched(previous, request, positive_stub(self.stub));
        let request = RouteRequest {
            previous: previous.as_ref(),
            ..*request
        };
        let search = Search::new(&request, self)?;
        let Some(previous) = &previous else {
            return search.run();
        };
        let grid = Grid::new(&search, Scope::Near);
        let near = grid.as_ref().and_then(|grid| grid.search(&search));
        let kept = grid.as_ref().and_then(|grid| grid.cost(&search, previous));
        let is_acceptable = near.as_ref().zip(kept).is_some_and(|(near, kept)| {
            let limit = near.cost.saturating_mul(KEPT_FACTOR);
            kept <= limit.saturating_add(KEPT_MARGIN)
        });
        let is_free = !search.enters_block(previous.points());
        if is_acceptable && is_free {
            return Some(previous.points().to_vec());
        }
        let best = search.beyond(near)?;
        if is_acceptable && search.enters_block(&best) {
            return Some(previous.points().to_vec());
        }
        Some(best)
    }
}

impl Default for MazeRouter {
    fn default() -> Self {
        Self::new(DEFAULT_STUB)
    }
}

impl Router for MazeRouter {
    fn route(&self, request: &RouteRequest<'_>) -> Vec<Point> {
        let points = match request.previous {
            None => Search::new(request, self).and_then(|search| search.run()),
            Some(previous) => self.follow(request, previous),
        };
        points.map_or_else(|| SimpleRouter { stub: self.stub }.route(request), corners)
    }

    fn stub(&self) -> f32 {
        self.stub
    }

    fn cache_key(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        std::any::type_name::<Self>().hash(&mut hasher);
        self.spacing.to_bits().hash(&mut hasher);
        hasher.finish()
    }
}

/// Cost of a wire. Integers add up to the same sum in every order, so the result
/// does not depend on the order of blocks and wires.
///
/// Sums saturate at [`CLOSED`], from a length of 2^24 stubs on. A port that far from
/// the origin has no room for a stub in `f32`, so only wires with high additional
/// costs or with ends far from each other get there. The search does not take a wire
/// of that cost, and the caller falls back to a simpler one.
type Cost = u32;

/// Cost of a length of one stub.
const STUB: Cost = 256;

/// Additional cost of a line far from the middle between the ports, as a fraction
/// of the length. Decides between shapes of equal length.
const OFF_MIDDLE: f32 = 1.0 / 16.0;

const BEND: Cost = STUB * 5 / 2;

/// Additional cost of a bend at half a stub from a port, before the preferred
/// distance.
const EARLY_BEND: Cost = STUB * 5 / 4;

const CROSSING: Cost = STUB * 4;

/// Length of the straight piece at a port that a mark such as an arrow covers, as a
/// fraction of a stub.
const MARKED: f32 = 3.0 / 4.0;

/// Additional cost of crossing that piece of another port.
const CROSSING_MARK: Cost = STUB * 4;

/// Distance from texts, as a fraction of a stub.
const TEXT_DISTANCE: f32 = 1.0 / 8.0;

/// Additional costs relative to the length.
const IN_BLOCK: f32 = 1000.0;
const ON_WIRE: f32 = 60.0;
const NEAR_WIRE: f32 = 10.0;
/// Within a text outside the blocks.
const IN_TEXT: f32 = 10.0;
/// Closer to a block than half a stub.
const NEAR_BLOCK: f32 = 6.0;
/// Closer to a block than a stub.
const BESIDE_BLOCK: f32 = 0.3;

/// Limit on the cost of the shape from the previous frame of a drag, relative to the
/// cheapest wire. The costs of closeness change with every step of a block, by more
/// than a fixed cost for a new shape could outweigh. A higher factor keeps detours
/// when a much shorter way is free.
const KEPT_FACTOR: Cost = 2;

/// Added to the limit, so that short wires tolerate an additional bend as well.
const KEPT_MARGIN: Cost = STUB * 4;

/// Fraction of the cost that a wire pays for the trunk that it shares.
const SHARED: Cost = 4;

/// Edge that no wire takes, and cost of a state that no wire reaches.
const CLOSED: Cost = Cost::MAX;

/// Largest cost of an edge that a wire can take.
const MAX_OPEN: Cost = CLOSED - 1;

/// Number of lines per axis above which a grid keeps them further apart than the spacing.
const MAX_LINES: f32 = 64.0;

/// Number of corners of other wires from which a grid leaves out lines at close
/// corners. Corners at `n` different places add up to `n * n` nodes.
const MANY_CORNERS: usize = 1000;

/// Largest number of nodes of a grid. Limits the memory, and keeps the numbers of
/// states and queue entries within `u32`.
const MAX_NODES: usize = 1 << 22;

/// Visits per state of a grid after which a search takes the states in the exact
/// order of their costs. Searches between blocks need up to 6.
const FAST_VISITS: usize = 8;

/// Visits per state of a grid after which a search gives up.
const MAX_VISITS: usize = 16;

/// Region that a search covers, and the lines that it uses.
#[derive(Clone, Copy, PartialEq)]
enum Scope {
    /// Surroundings of the ports, with lines at the preferred distances.
    Near,
    /// Surroundings of the ports, with a line through every gap between blocks.
    Gaps,
    /// The whole diagram, with a line through every gap between blocks.
    All,
}

/// Free ways between the ends of a wire within a region.
enum Connection {
    /// A way exists.
    Free,
    /// Blocks enclose one of the ends.
    Enclosed,
    /// A way can only exist outside the region.
    Beyond,
}

struct Search<'a> {
    request: &'a RouteRequest<'a>,
    /// Preferred distance from ports and blocks.
    stub: f32,
    spacing: f32,
    /// Cost of a length of `1.0`.
    scale: f32,
    source: Exit,
    target: Exit,
}

/// Straight piece at a port.
#[derive(Clone, Copy)]
struct Exit {
    port: Anchor,
    /// Nearest point at which the wire can turn.
    end: Point,
    /// Preferred distance of the first turn from the port.
    length: f32,
}

impl Exit {
    fn new(port: Anchor, length: f32, obstacles: &[Rect]) -> Self {
        // A block in front of the port leaves less room.
        let normal = port.normal();
        let ahead = Rect::from_corners(port.position, port.position + normal * length * 2.0);
        // A block that touches or covers the port leaves no room at all, so a
        // shorter piece does not help.
        let blocking = obstacles
            .iter()
            .filter(|rect| rect.overlaps(&ahead) && !rect.contains(port.position));
        let distances = blocking.map(|rect| {
            let side = rect.point_on_side(port.side.opposite(), 0.5);
            let offset = side - port.position;
            offset.x * normal.x + offset.y * normal.y
        });
        let length = distances.fold(length, |length, distance| length.min(distance * 0.5));
        Self {
            port,
            end: port.position + normal * (length * 0.5),
            length,
        }
    }

    /// Returns the preferred point for the first turn.
    fn turn(&self) -> Point {
        self.port.position + self.port.normal() * self.length
    }
}

impl<'a> Search<'a> {
    /// Returns `None` if the coordinates are too large for the stub.
    fn new(request: &'a RouteRequest<'a>, router: &MazeRouter) -> Option<Self> {
        let stub = positive_stub(router.stub);
        let length = fitting_stub(request.source, request.target, stub);
        let search = Self {
            request,
            stub,
            scale: STUB as f32 / stub,
            spacing: positive_stub(router.spacing),
            source: Exit::new(request.source, length, request.obstacles),
            target: Exit::new(request.target, length, request.obstacles),
        };
        [search.source, search.target]
            .iter()
            .all(|exit| exit.end.is_finite() && exit.end != exit.port.position)
            .then_some(search)
    }

    /// Returns the points of the best wire; `None` if no search finds one.
    fn run(&self) -> Option<Vec<Point>> {
        self.beyond(self.near())
    }

    /// Returns the points of the best wire in the surroundings of the ports, even if
    /// it passes through a block.
    fn near(&self) -> Option<Found> {
        Grid::new(self, Scope::Near)?.search(self)
    }

    /// Returns the points of `near` if it is clear of blocks, and of the best wire
    /// from a wider search otherwise.
    fn beyond(&self, near: Option<Found>) -> Option<Vec<Point>> {
        let near = near.map(|found| found.points);
        if near
            .as_ref()
            .is_some_and(|points| !self.enters_block(points))
        {
            return near;
        }
        let is_covered = |exit: &Exit| {
            let end = Rect::from_corners(exit.end, exit.end);
            let mut obstacles = self.request.obstacles.iter();
            obstacles.any(|rect| rect.overlaps(&end))
        };
        if [self.source, self.target].iter().any(is_covered) {
            return near;
        }
        for scope in [Scope::Gaps, Scope::All] {
            let Some(grid) = Grid::new(self, scope) else {
                return near;
            };
            match grid.connection(self)? {
                Connection::Free => {
                    let found = grid.search(self).map(|found| found.points);
                    return found.or(near);
                }
                Connection::Enclosed => break,
                Connection::Beyond => {}
            }
        }
        near
    }

    fn enters_block(&self, points: &[Point]) -> bool {
        let mut segments = points.windows(2);
        segments.any(|pair| {
            let mut obstacles = self.request.obstacles.iter();
            obstacles.any(|rect| enters(pair[0], pair[1], rect))
        })
    }

    /// Returns the rectangle that the search covers.
    fn region(&self, scope: Scope) -> Rect {
        let ends = Rect::from_corners(self.source.turn(), self.target.turn());
        let own = self.request.obstacles.iter().filter(|rect| {
            rect.contains(self.source.port.position) || rect.contains(self.target.port.position)
        });
        let ends = own.fold(ends, |region, rect| region.union(rect));
        let ends = self
            .previous_corners()
            .iter()
            .fold(ends, |region, &corner| {
                region.union(&Rect::from_corners(corner, corner))
            });
        match scope {
            Scope::Near | Scope::Gaps => {
                let distance = self.stub * 1.5;
                let near_ports = [self.source, self.target].map(|exit| {
                    let port = exit.port.position;
                    Rect::from_corners(port, port).expanded(distance)
                });
                // The way past a text beside a port can lead outside.
                let texts = self.request.texts.iter();
                texts
                    .filter(|rect| near_ports.iter().any(|near| near.overlaps(rect)))
                    .map(|rect| rect.expanded(self.stub * TEXT_DISTANCE * 2.0))
                    .fold(ends.expanded(distance), |region, rect| region.union(&rect))
            }
            Scope::All => {
                let blocks = self.request.obstacles.iter();
                blocks
                    .fold(ends, |region, rect| region.union(rect))
                    .expanded(self.stub * 2.0)
            }
        }
    }

    /// Returns the preferred distance from a block. A port with little room in
    /// front of it reduces the distance from its own block.
    fn distance(&self, rect: &Rect) -> f32 {
        let exits = [self.source, self.target].into_iter();
        exits
            .filter(|exit| rect.contains(exit.port.position))
            .fold(self.stub, |distance, exit| distance.min(exit.length))
    }

    /// Returns the corners from the previous frame of a drag.
    fn previous_corners(&self) -> &'a [Point] {
        self.request.previous.map_or(&[], Path::corners)
    }

    /// Returns the wires that start at the same output.
    fn siblings(&self) -> impl Iterator<Item = &'a Path> {
        let source = self.request.source;
        let wires = self.request.wires.iter();
        wires.filter(move |path| path.source() == source)
    }

    /// Returns the cost of a length. A length alone does not close an edge.
    fn cost(&self, length: f32) -> Cost {
        // The conversion rounds down and limits values out of range.
        ((length * self.scale + 0.5) as Cost).min(MAX_OPEN)
    }
}

/// Returns whether a wire has the shape of its previous path, with corners that
/// moved no further than the ports.
fn follows(points: &[Point], previous: &Path, stub: f32) -> bool {
    let old = previous.points();
    let turns = |points: &[Point]| -> Vec<Option<Side>> {
        let segments = points.windows(2);
        segments.map(|pair| direction(pair[0], pair[1])).collect()
    };
    let distance = |i: usize| {
        let step = points[i] - old[i];
        step.x.abs().max(step.y.abs())
    };
    if turns(points) != turns(old) {
        return false;
    }
    let last = points.len() - 1;
    // The additional length tolerates rounding.
    let limit = distance(0).max(distance(last)) + stub * 0.01;
    (1..last).all(|i| distance(i) <= limit)
}

/// Connects the corners of a path to ports that moved. A section beside a port, up
/// to `stub` away, keeps its distance from it.
fn stretched(path: &Path, request: &RouteRequest<'_>, stub: f32) -> Option<Path> {
    let (source, target) = (request.source, request.target);
    let mut corners = path.corners().to_vec();
    let last = corners.len().saturating_sub(1);
    // With two corners, both ends share the section between them.
    if last > 1 {
        for (old, new, near, far) in [
            (path.source(), source, 0, 1),
            (path.target(), target, last, last - 1),
        ] {
            let distance = corners[near] - old.position;
            // The factor tolerates rounding.
            if distance.x.abs() + distance.y.abs() <= stub * 1.01 {
                let step = new.position - old.position;
                let step = if is_horizontal(old.side) {
                    Vec2::new(step.x, 0.0)
                } else {
                    Vec2::new(0.0, step.y)
                };
                corners[near] = corners[near] + step;
                corners[far] = corners[far] + step;
            }
        }
    }
    Path::through(source, target, &corners, stub)
}

/// Takes the ends off a line.
fn corners(mut points: Vec<Point>) -> Vec<Point> {
    points.pop();
    if !points.is_empty() {
        points.remove(0);
    }
    points
}

/// Coordinates of the lines on one axis, ascending.
struct Lines(Vec<f32>);

/// Importance of a line. Lines close to a more important one are left out.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    /// Never left out.
    Fixed,
    Block,
    Wire,
}

/// Returns a number with the same order as the finite value, which sorts faster.
fn ordered(value: f32) -> u32 {
    // Both zeros are the same line.
    let bits = (value + 0.0).to_bits();
    if bits >> 31 == 0 {
        bits | 1 << 31
    } else {
        !bits
    }
}

impl Lines {
    fn new(mut candidates: Vec<(f32, Rank)>, distance: f32) -> Self {
        candidates.sort_unstable_by_key(|&(at, rank)| (u64::from(ordered(at)) << 2) | rank as u64);
        let mut kept: Vec<(f32, Rank)> = Vec::with_capacity(candidates.len());
        for (at, rank) in candidates {
            let mut is_kept = true;
            while let Some(&(last, last_rank)) = kept.last() {
                let is_close = at - last < distance;
                if at == last || (is_close && last_rank <= rank && rank != Rank::Fixed) {
                    is_kept = false;
                    break;
                }
                if !is_close || last_rank == Rank::Fixed {
                    break;
                }
                kept.pop();
            }
            if is_kept {
                kept.push((at, rank));
            }
        }
        Self(kept.into_iter().map(|(at, _)| at).collect())
    }

    fn len(&self) -> usize {
        self.0.len()
    }

    /// Returns the index of a line; `None` if there is none at `at`.
    fn find(&self, at: f32) -> Option<usize> {
        let index = self.0.partition_point(|&line| line < at);
        (self.0.get(index) == Some(&at)).then_some(index)
    }

    /// Returns the range of the lines strictly between two coordinates.
    fn between(&self, from: f32, to: f32) -> std::ops::Range<usize> {
        let start = self.0.partition_point(|&line| line <= from);
        start..self.0.partition_point(|&line| line < to).max(start)
    }

    /// Returns the range of the lines from one coordinate to another.
    fn within(&self, from: f32, to: f32) -> std::ops::Range<usize> {
        let start = self.0.partition_point(|&line| line < from);
        start..self.0.partition_point(|&line| line <= to).max(start)
    }

    /// Calls `add` for every gap between two lines that overlaps a range, with
    /// the length of the overlap.
    fn for_gaps(&self, from: f32, to: f32, mut add: impl FnMut(usize, f32)) {
        let first = self.0.partition_point(|&line| line <= from).max(1) - 1;
        for i in first..self.len().saturating_sub(1) {
            let (start, end) = (self.0[i], self.0[i + 1]);
            if start >= to {
                break;
            }
            let overlap = end.min(to) - start.max(from);
            if overlap > 0.0 {
                add(i, overlap);
            }
        }
    }
}

/// Nodes at the crossings of the lines. A state is a node together with the axis
/// on which the wire arrives: `2 * node` for horizontal and `2 * node + 1` for
/// vertical.
struct Grid {
    xs: Lines,
    ys: Lines,
    /// Cost of the edge to the next node to the right, by node.
    right: Vec<Cost>,
    /// Cost of the edge to the next node below, by node.
    down: Vec<Cost>,
}

impl Grid {
    /// Returns `None` if the grid lacks an end of the wire or is too large.
    fn new(search: &Search<'_>, scope: Scope) -> Option<Self> {
        let surroundings = Surroundings::new(search, scope);
        let corners = search.siblings().map(|path| path.corners().len());
        let corners = corners.sum::<usize>() + search.previous_corners().len();
        let rank = if corners < MANY_CORNERS {
            Rank::Fixed
        } else {
            Rank::Wire
        };
        let (xs, ys) = surroundings.lines(search, scope, rank);
        let nodes = xs.len().saturating_mul(ys.len());
        if nodes > MAX_NODES {
            return None;
        }
        let mut grid = Self {
            right: vec![0; nodes],
            down: vec![0; nodes],
            xs,
            ys,
        };
        grid.add_lengths(search);
        for rect in &surroundings.blocks {
            grid.add_block(search, scope, rect);
        }
        for rect in &surroundings.texts {
            grid.add_text(search, rect);
        }
        for segment in &surroundings.segments {
            grid.add_segment(search, segment);
        }
        for rect in &surroundings.marks {
            grid.add_crossing(rect, CROSSING_MARK);
        }
        for exit in [search.source, search.target] {
            grid.close_exit(exit)?;
        }
        Some(grid)
    }

    const fn node(&self, x: usize, y: usize) -> usize {
        y * self.xs.0.len() + x
    }

    fn node_at(&self, point: Point) -> Option<usize> {
        Some(self.node(self.xs.find(point.x)?, self.ys.find(point.y)?))
    }

    fn point(&self, node: usize) -> Point {
        let width = self.xs.len();
        Point::new(self.xs.0[node % width], self.ys.0[node / width])
    }

    fn add_lengths(&mut self, search: &Search<'_>) {
        let middle = midpoint(search.source.end, search.target.end);
        let weights = |lines: &Lines, middle: f32| -> Vec<f32> {
            let extent = lines.0[lines.len() - 1] - lines.0[0];
            let weight = |at: &f32| 1.0 + OFF_MIDDLE * (at - middle).abs() / extent;
            lines.0.iter().map(weight).collect()
        };
        let (wx, wy) = (weights(&self.xs, middle.x), weights(&self.ys, middle.y));
        let lengths = |lines: &Lines| -> Vec<f32> {
            lines.0.windows(2).map(|pair| pair[1] - pair[0]).collect()
        };
        let (dx, dy) = (lengths(&self.xs), lengths(&self.ys));
        for (y, wy) in wy.iter().enumerate() {
            for (x, wx) in wx.iter().enumerate() {
                let node = self.node(x, y);
                self.right[node] = dx
                    .get(x)
                    .map_or(CLOSED, |length| search.cost(length * wy).max(1));
                self.down[node] = dy
                    .get(y)
                    .map_or(CLOSED, |length| search.cost(length * wx).max(1));
            }
        }
    }

    fn add_block(&mut self, search: &Search<'_>, scope: Scope, rect: &Rect) {
        let width = self.xs.len();
        let zones = Zones::new(search, scope, rect);
        zones.add(
            &self.xs,
            &self.ys,
            |point| point,
            |x, y, cost| {
                add(&mut self.right[y * width + x], cost);
            },
        );
        let swap = |point: Point| Point::new(point.y, point.x);
        zones.add(&self.ys, &self.xs, swap, |y, x, cost| {
            add(&mut self.down[y * width + x], cost);
        });
    }

    /// Adds the cost of passing through a text.
    fn add_text(&mut self, search: &Search<'_>, rect: &Rect) {
        let width = self.xs.len();
        let (min, max) = (rect.min(), rect.max());
        let cost = |overlap: f32| search.cost(overlap * IN_TEXT).max(1);
        let rows = self.ys.between(min.y, max.y);
        self.xs.for_gaps(min.x, max.x, |x, overlap| {
            for y in rows.clone() {
                add(&mut self.right[y * width + x], cost(overlap));
            }
        });
        let columns = self.xs.between(min.x, max.x);
        self.ys.for_gaps(min.y, max.y, |y, overlap| {
            for x in columns.clone() {
                add(&mut self.down[y * width + x], cost(overlap));
            }
        });
    }

    /// Adds the cost of crossing a segment of another wire and of running beside
    /// it.
    fn add_segment(&mut self, search: &Search<'_>, segment: &Segment) {
        let width = self.xs.len();
        let spacing = search.spacing;
        let (min, max) = (segment.rect.min(), segment.rect.max());
        let horizontal = min.y == max.y;
        // Solved for a horizontal segment. For a vertical one, the axes are
        // swapped: `along` is the axis of the segment.
        let (along, across, at, from, to) = if horizontal {
            (&self.xs, &self.ys, min.y, min.x, max.x)
        } else {
            (&self.ys, &self.xs, min.x, min.y, max.y)
        };
        let (step_along, step_across) = if horizontal { (1, width) } else { (width, 1) };
        let index = |along: usize, across: usize| along * step_along + across * step_across;
        let parallel = if horizontal {
            &mut self.right
        } else {
            &mut self.down
        };

        // Rounding does not make lines at the exact spacing too close.
        let close = spacing * 0.98;
        let lines = across.between(at - close, at + close);
        if !lines.is_empty() {
            // Wires that follow each other on one line look like one wire. A
            // branch may go on where the trunk turns.
            let beyond = if segment.is_sibling { 0.0 } else { close };
            // Line, start and end of the straight pieces at the own ports.
            let exits = [search.source, search.target].map(|exit| {
                let (end, turn) = (exit.end, exit.turn());
                (is_horizontal(exit.port.side) == horizontal).then(|| {
                    if horizontal {
                        (end.y, end.x.min(turn.x), end.x.max(turn.x))
                    } else {
                        (end.x, end.y.min(turn.y), end.y.max(turn.y))
                    }
                })
            });
            along.for_gaps(from - beyond, to + beyond, |i, overlap| {
                let costs = [ON_WIRE, NEAR_WIRE].map(|cost| search.cost(overlap * cost).max(1));
                for j in lines.clone() {
                    let is_beside = (across.0[j] - at).abs() >= spacing * 0.25;
                    // The port gives the place of this piece. With a cost, a wire to one of
                    // several close ports would turn early, over the arrows of the others.
                    let is_exit = exits.iter().flatten().any(|&(line, from, to)| {
                        across.0[j] == line && along.0[i] >= from && along.0[i + 1] <= to
                    });
                    if is_beside && is_exit {
                        continue;
                    }
                    add(&mut parallel[index(i, j)], costs[usize::from(is_beside)]);
                }
            });
        }

        // A trunk is left without a crossing. A wire that meets it again would
        // rather have branched off there.
        if segment.is_sibling {
            return;
        }
        self.add_crossing(&segment.rect, CROSSING);
    }

    /// Adds the cost of crossing a horizontal or vertical segment.
    fn add_crossing(&mut self, segment: &Rect, cost: Cost) {
        let width = self.xs.len();
        let (min, max) = (segment.min(), segment.max());
        let horizontal = min.y == max.y;
        let (along, across, at, from, to) = if horizontal {
            (&self.xs, &self.ys, min.y, min.x, max.x)
        } else {
            (&self.ys, &self.xs, min.x, min.y, max.y)
        };
        let (step_along, step_across) = if horizontal { (1, width) } else { (width, 1) };
        let index = |along: usize, across: usize| along * step_along + across * step_across;
        let crossing = if horizontal {
            &mut self.down
        } else {
            &mut self.right
        };
        // On a line, the crossing is at a node, and each of its two edges has
        // half of the cost.
        let before = across.0.partition_point(|&line| line < at);
        let on_line = across.0.get(before) == Some(&at);
        for i in along.within(from, to) {
            if on_line {
                add(&mut crossing[index(i, before)], cost / 2);
            }
            if before > 0 {
                let cost = if on_line { cost / 2 } else { cost };
                add(&mut crossing[index(i, before - 1)], cost);
            }
        }
    }

    /// Closes the edge from the end of a stub back to the port. `None` if the grid
    /// lacks the end.
    fn close_exit(&mut self, exit: Exit) -> Option<()> {
        let node = self.node_at(exit.end)?;
        let width = self.xs.len();
        let column = node % width;
        match exit.port.side {
            Side::Left => self.right[node] = CLOSED,
            Side::Right if column > 0 => self.right[node - 1] = CLOSED,
            Side::Top => self.down[node] = CLOSED,
            Side::Bottom if node >= width => self.down[node - width] = CLOSED,
            Side::Right | Side::Bottom => {}
        }
        Some(())
    }

    /// Returns whether a way leads from one end to the other. `None` if the grid
    /// lacks an end.
    fn connection(&self, search: &Search<'_>) -> Option<Connection> {
        let ends = (
            self.node_at(search.source.end)?,
            self.node_at(search.target.end)?,
        );
        let (width, height) = (self.xs.len(), self.ys.len());
        // Returns whether `from` is connected to `to`, and to the border.
        let flood = |from: usize, to: usize| {
            let mut is_seen = vec![false; self.right.len()];
            is_seen[from] = true;
            let mut stack = vec![from];
            let mut reaches_border = false;
            while let Some(node) = stack.pop() {
                if node == to {
                    return (true, reaches_border);
                }
                let (x, y) = (node % width, node / width);
                reaches_border |= x == 0 || y == 0 || x == width - 1 || y == height - 1;
                let left = (x > 0 && self.right[node - 1] != CLOSED).then(|| node - 1);
                let up = (y > 0 && self.down[node - width] != CLOSED).then(|| node - width);
                let right = (self.right[node] != CLOSED).then_some(node + 1);
                let down = (self.down[node] != CLOSED).then_some(node + width);
                for next in [left, up, right, down].into_iter().flatten() {
                    if !is_seen[next] {
                        is_seen[next] = true;
                        stack.push(next);
                    }
                }
            }
            (false, reaches_border)
        };
        Some(match flood(ends.1, ends.0) {
            (true, _) => Connection::Free,
            (false, true) if flood(ends.0, ends.1).1 => Connection::Beyond,
            _ => Connection::Enclosed,
        })
    }

    /// Returns the cheapest wire. `None` if there is none, or if the search takes too
    /// long.
    fn search(&self, search: &Search<'_>) -> Option<Found> {
        let found = self.find(search, self.states() * FAST_VISITS)?;
        debug_assert!(found.visits <= self.states() * MAX_VISITS);
        Some(found)
    }

    const fn states(&self) -> usize {
        2 * self.right.len()
    }

    /// Searches in the exact order of the costs after `fast_visits` visits.
    fn find(&self, search: &Search<'_>, fast_visits: usize) -> Option<Found> {
        let width = self.xs.len();
        let (start, goal) = (
            self.node_at(search.source.end)?,
            self.node_at(search.target.end)?,
        );
        let goal_axis = usize::from(!is_horizontal(search.target.port.side));
        let start_axis = usize::from(!is_horizontal(search.source.port.side));
        let goal_state = 2 * goal + goal_axis;
        let states = self.states();
        // Lower limits of the cost from each state to the goal.
        let mut estimates: Vec<Cost> = Vec::with_capacity(states);
        let distances = |lines: &Lines, goal: f32| -> Vec<Cost> {
            let lines = lines.0.iter();
            let distance = |line: &f32| search.cost((line - goal).abs());
            // Every edge rounds its length.
            lines.map(distance).map(|d| d - d / 64).collect()
        };
        let (dx, dy) = (
            distances(&self.xs, search.target.end.x),
            distances(&self.ys, search.target.end.y),
        );
        for (y, dy) in dy.iter().enumerate() {
            for (x, dx) in dx.iter().enumerate() {
                let is_ahead = if goal_axis == 0 {
                    y == goal / width
                } else {
                    x == goal % width
                };
                let length = dx.saturating_add(*dy);
                let straight = length.saturating_add(if is_ahead { 0 } else { 2 * BEND });
                let turned = length.saturating_add(BEND);
                if goal_axis == 0 {
                    estimates.extend([straight, turned]);
                } else {
                    estimates.extend([turned, straight]);
                }
            }
        }

        let mut costs = vec![CLOSED; states];
        // State from which the wire arrives, or `states` plus the index of a
        // section of a trunk.
        let mut parents = vec![0_u32; states];
        let mut queue = Queue::new(estimates[2 * start + start_axis]);
        let mut trunks: Vec<&[Point]> = vec![&[]];

        let mut open =
            |costs: &mut Vec<Cost>, queue: &mut Queue, state: usize, cost: Cost, parent: usize| {
                if cost < costs[state] {
                    costs[state] = cost;
                    parents[state] = parent as u32;
                    queue.push(state, cost.saturating_add(estimates[state]));
                }
            };

        open(&mut costs, &mut queue, 2 * start + start_axis, 0, states);
        for path in search.siblings() {
            self.branches(search, path, |state, cost, trunk| {
                open(&mut costs, &mut queue, state, cost, states + trunks.len());
                if costs[state] == cost {
                    trunks.push(trunk);
                }
            });
        }

        let mut visits = 0;
        loop {
            if visits == fast_visits {
                queue.sort();
            }
            let Some((state, total)) = queue.pop() else {
                break;
            };
            visits += 1;
            // In the exact order, nothing after a complete wire improves it. At the
            // limit, a wire that was found is good enough.
            let is_done = matches!(queue, Queue::Sorted(_)) && total >= costs[goal_state];
            if is_done || visits == states * MAX_VISITS {
                break;
            }
            let cost = costs[state];
            if total > cost.saturating_add(estimates[state]) {
                continue;
            }
            if state == goal_state {
                // Entries of the same list can still improve the wire.
                if let Queue::Lists(lists) = &mut queue {
                    lists.is_last = true;
                }
                continue;
            }
            let (node, axis) = (state / 2, state % 2);
            let early = if node == start || node == goal {
                EARLY_BEND
            } else {
                0
            };
            open(
                &mut costs,
                &mut queue,
                state ^ 1,
                cost.saturating_add(BEND + early),
                state,
            );
            let (edges, step) = if axis == 0 {
                (&self.right, 1)
            } else {
                (&self.down, width)
            };
            // The last edge of each row and column is closed.
            if edges[node] != CLOSED {
                let next = 2 * (node + step) + axis;
                open(
                    &mut costs,
                    &mut queue,
                    next,
                    cost.saturating_add(edges[node]),
                    state,
                );
            }
            if node >= step && edges[node - step] != CLOSED {
                let next = 2 * (node - step) + axis;
                open(
                    &mut costs,
                    &mut queue,
                    next,
                    cost.saturating_add(edges[node - step]),
                    state,
                );
            }
        }
        if costs[goal_state] == CLOSED {
            return None;
        }

        let mut nodes = vec![];
        let mut state = goal_state;
        while state < states {
            nodes.push(state / 2);
            state = parents[state] as usize;
        }
        let mut points = vec![search.source.port.position];
        for &point in trunks[state - states] {
            push_simplified(&mut points, point);
        }
        for &node in nodes.iter().rev() {
            push_simplified(&mut points, self.point(node));
        }
        push_simplified(&mut points, search.target.port.position);
        Some(Found {
            points,
            cost: costs[goal_state],
            visits,
        })
    }

    /// Returns the cost that a search gives to `path`; `None` if the path does not
    /// follow the lines and stubs of the grid.
    fn cost(&self, search: &Search<'_>, path: &Path) -> Option<Cost> {
        let mut branches = HashMap::new();
        for sibling in search.siblings() {
            self.branches(search, sibling, |state, cost, _| {
                let lowest = branches.entry(state).or_insert(cost);
                *lowest = cost.min(*lowest);
            });
        }
        let (start, goal) = (search.source.end, search.target.end);
        // The search starts and ends at the stubs.
        let mut points = path.points().to_vec();
        let last = points.len() - 1;
        (points[0], points[last]) = (start, goal);
        // A first corner before the end of the stub would make the wire turn back.
        let is_beyond = |exit: &Exit, corner: Point| {
            corner == exit.end || direction(exit.end, corner) == Some(exit.port.side)
        };
        let is_valid =
            is_beyond(&search.source, points[1]) && is_beyond(&search.target, points[last - 1]);
        if !is_valid {
            return None;
        }

        let mut cost: Cost = 0;
        for (i, (from, to)) in path.segments().enumerate() {
            // The length between the stubs can be zero, so the direction comes from
            // the complete path.
            let (axis, step, edges) = if from.y == to.y {
                (0, 1, &self.right)
            } else {
                (1, self.xs.len(), &self.down)
            };
            if i > 0 {
                let is_early = points[i] == start || points[i] == goal;
                cost = cost.saturating_add(BEND + if is_early { EARLY_BEND } else { 0 });
            }
            let (mut node, end) = (self.node_at(points[i])?, self.node_at(points[i + 1])?);
            loop {
                if let Some(&branch) = branches.get(&(2 * node + axis)) {
                    cost = cost.min(branch);
                }
                if node == end {
                    break;
                }
                let next = if end > node { node + step } else { node - step };
                cost = cost.saturating_add(edges[node.min(next)]);
                node = next;
            }
        }
        (cost != CLOSED).then_some(cost)
    }

    /// Calls `add` with every state in which a new wire can leave `path`, the
    /// cost up to there, and the points of the path before it.
    fn branches<'p>(
        &self,
        search: &Search<'_>,
        path: &'p Path,
        mut add: impl FnMut(usize, Cost, &'p [Point]),
    ) {
        let cost = |a: Point, b: Point| search.cost((b.x - a.x).abs() + (b.y - a.y).abs());
        let points = path.points();
        let exit = cost(search.source.port.position, search.source.end);
        // The last piece belongs to the other input.
        let lengths = path.segments().map(|(a, b)| cost(a, b));
        let end = lengths.fold(0, Cost::saturating_add).saturating_sub(exit);
        let mut before: Cost = 0;
        for (i, (a, b)) in path.segments().enumerate() {
            let segment = Rect::from_corners(a, b);
            let (min, max) = (segment.min(), segment.max());
            let axis = usize::from(min.x == max.x);
            let bends = Cost::try_from(i).map_or(CLOSED, |i| i.saturating_mul(BEND / 2));
            for y in self.ys.within(min.y, max.y) {
                for x in self.xs.within(min.x, max.x) {
                    let node = self.node(x, y);
                    let length = before.saturating_add(cost(a, self.point(node)));
                    if length >= exit && length <= end {
                        let cost = (length / SHARED).saturating_add(bends);
                        add(2 * node + axis, cost, &points[..=i]);
                    }
                }
            }
            before = before.saturating_add(cost(a, b));
        }
    }
}

/// Result of a search.
struct Found {
    /// Complete points of the wire.
    points: Vec<Point>,
    cost: Cost,
    /// Number of queue entries that the search took.
    visits: usize,
}

/// Priority queue of states with their total costs.
enum Queue {
    /// Fast while few states have similar costs.
    Lists(CostLists),
    /// Takes the entries in the exact order of their costs, so that the search
    /// hardly visits a state twice.
    Sorted(BinaryHeap<Reverse<(Cost, u32)>>),
}

impl Queue {
    /// `lowest` is the lowest cost of an entry.
    fn new(lowest: Cost) -> Self {
        Self::Lists(CostLists::new(lowest))
    }

    fn push(&mut self, state: usize, total: Cost) {
        match self {
            Self::Lists(lists) => lists.push(state as u32, total),
            Self::Sorted(heap) => heap.push(Reverse((total, state as u32))),
        }
    }

    fn pop(&mut self) -> Option<(usize, Cost)> {
        let (state, total) = match self {
            Self::Lists(lists) => lists.pop()?,
            Self::Sorted(heap) => {
                let Reverse((total, state)) = heap.pop()?;
                (state, total)
            }
        };
        Some((state as usize, total))
    }

    /// Continues in the exact order of the costs.
    fn sort(&mut self) {
        if let Self::Lists(lists) = self {
            let entries = lists
                .remaining()
                .map(|(state, total)| Reverse((total, state)));
            *self = Self::Sorted(entries.collect());
        }
    }
}

/// List of entries for each range of costs. Takes entries of the same range in any
/// order, which is faster than a heap. The search corrects the costs of states that
/// it visits too early.
struct CostLists {
    /// Index of the first entry of each list.
    heads: Vec<u32>,
    entries: Vec<Entry>,
    /// Index of the first entry that is not in use.
    free: u32,
    /// Lowest cost of the first list.
    base: Cost,
    /// List with the lowest cost.
    current: usize,
    /// The search ends after the current list.
    is_last: bool,
}

struct Entry {
    state: u32,
    total: Cost,
    /// Index of the next entry in the list.
    next: u32,
}

impl CostLists {
    /// Costs in one list.
    const WIDTH: Cost = STUB / 4;
    const COUNT: usize = 256;
    /// Marks the end of a list.
    const END: u32 = u32::MAX;

    fn new(lowest: Cost) -> Self {
        Self {
            heads: vec![Self::END; Self::COUNT],
            entries: Vec::with_capacity(1024),
            free: Self::END,
            base: lowest,
            current: 0,
            is_last: false,
        }
    }

    fn push(&mut self, state: u32, total: Cost) {
        let list = (total.saturating_sub(self.base) / Self::WIDTH) as usize;
        // The last list holds everything beyond the range.
        let list = list.clamp(self.current, Self::COUNT - 1);
        let entry = Entry {
            state,
            total,
            next: self.heads[list],
        };
        if let Some(free) = self.entries.get_mut(self.free as usize) {
            self.heads[list] = self.free;
            self.free = free.next;
            *free = entry;
        } else {
            self.heads[list] = self.entries.len() as u32;
            self.entries.push(entry);
        }
    }

    fn pop(&mut self) -> Option<(u32, Cost)> {
        loop {
            let head = self.heads[self.current];
            if head != Self::END {
                let entry = &mut self.entries[head as usize];
                self.heads[self.current] = std::mem::replace(&mut entry.next, self.free);
                self.free = head;
                return Some((entry.state, entry.total));
            }
            if self.is_last {
                return None;
            }
            self.current += 1;
            if self.current == Self::COUNT - 1 {
                self.spread()?;
            }
        }
    }

    /// Returns the entries that the search can still take.
    fn remaining(&self) -> impl Iterator<Item = (u32, Cost)> {
        let end = if self.is_last {
            self.current + 1
        } else {
            Self::COUNT
        };
        self.heads[self.current..end]
            .iter()
            .flat_map(|&head| self.list(head))
    }

    fn list(&self, head: u32) -> impl Iterator<Item = (u32, Cost)> {
        let first = self.entries.get(head as usize);
        let entries = std::iter::successors(first, |entry| self.entries.get(entry.next as usize));
        entries.map(|entry| (entry.state, entry.total))
    }

    /// Spreads the entries of the last list over all lists; `None` if there are
    /// none.
    fn spread(&mut self) -> Option<()> {
        let head = std::mem::replace(&mut self.heads[Self::COUNT - 1], Self::END);
        let rest: Vec<_> = self.list(head).collect();
        self.entries.clear();
        self.free = Self::END;
        self.current = 0;
        self.base = rest.iter().map(|(_, total)| *total).min()?;
        for (state, total) in rest {
            self.push(state, total);
        }
        Some(())
    }
}

fn add(cost: &mut Cost, more: Cost) {
    *cost = match (*cost, more) {
        (CLOSED, _) | (_, CLOSED) => CLOSED,
        // An edge does not close by its cost.
        (cost, more) => cost.saturating_add(more).min(MAX_OPEN),
    };
}

/// Rectangles around a block, from the block outwards, each with the additional
/// cost relative to the length.
struct Zones<'a> {
    search: &'a Search<'a>,
    zones: [(Rect, f32); 3],
    /// No wire passes through the block.
    is_closed: bool,
}

impl<'a> Zones<'a> {
    fn new(search: &'a Search<'a>, scope: Scope, rect: &Rect) -> Self {
        let distance = search.distance(rect);
        Self {
            search,
            zones: [
                (*rect, IN_BLOCK),
                (rect.expanded(distance * 0.5), NEAR_BLOCK),
                (rect.expanded(distance), BESIDE_BLOCK),
            ],
            is_closed: scope != Scope::Near,
        }
    }

    /// Calls `add` with the cost of every edge along the lines `across`, by the
    /// index of the edge on its line and the index of the line. `axes` puts the
    /// axis of the edges first.
    fn add(
        &self,
        along: &Lines,
        across: &Lines,
        axes: impl Fn(Point) -> Point,
        mut add: impl FnMut(usize, usize, Cost),
    ) {
        let zones = self
            .zones
            .map(|(rect, cost)| (axes(rect.min()), axes(rect.max()), cost));
        let lines = zones.map(|(min, max, _)| across.between(min.y, max.y));
        let [_, _, (min, max, _)] = zones;
        along.for_gaps(min.x, max.x, |i, _| {
            let mut costs = [0; 3];
            let mut total = 0;
            for (k, (min, max, cost)) in zones.iter().enumerate().rev() {
                let overlap = along.0[i + 1].min(max.x) - along.0[i].max(min.x);
                if overlap > 0.0 {
                    total = if k == 0 && self.is_closed {
                        CLOSED
                    } else {
                        self.search
                            .cost(overlap * cost)
                            .max(1)
                            .saturating_add(total)
                            .min(MAX_OPEN)
                    };
                }
                costs[k] = total;
            }
            let [block, near, beside] = &lines;
            for (range, cost) in [
                (beside.start..near.start, costs[2]),
                (near.start..block.start, costs[1]),
                (block.clone(), costs[0]),
                (block.end..near.end, costs[1]),
                (near.end..beside.end, costs[2]),
            ] {
                for j in range {
                    add(i, j, cost);
                }
            }
        });
    }
}

/// Section of another wire.
struct Segment {
    /// Rectangle without width or height.
    rect: Rect,
    /// The wire comes from the same output.
    is_sibling: bool,
}

/// Blocks and wires in the region of a search.
struct Surroundings {
    region: Rect,
    blocks: Vec<Rect>,
    texts: Vec<Rect>,
    segments: Vec<Segment>,
    /// Pieces at the ports of other wires that a mark such as an arrow covers, without width or
    /// height.
    marks: Vec<Rect>,
}

impl Surroundings {
    fn new(search: &Search<'_>, scope: Scope) -> Self {
        let region = search.region(scope);
        let within = |rects: &[Rect]| -> Vec<Rect> {
            let rects = rects.iter().filter(|rect| rect.overlaps(&region));
            rects.copied().collect()
        };
        // Also a wire beside the region keeps its distance.
        let reach = region.expanded(search.spacing);
        let mut segments = Vec::with_capacity(128);
        for path in search.request.wires {
            let is_sibling = path.source() == search.request.source;
            let rects = path.segments().map(|(a, b)| Rect::from_corners(a, b));
            let near = rects.filter(|rect| rect.overlaps(&reach));
            segments.extend(near.map(|rect| Segment { rect, is_sibling }));
        }
        // A wire in front of a port would leave no way for the one that gets its
        // path later.
        let own = [search.source.port, search.target.port];
        let others = search.request.pending.iter();
        let exits = others
            .filter(|port| !own.contains(port))
            .map(|port| Segment {
                rect: Rect::from_corners(
                    port.position,
                    port.position + port.normal() * search.stub,
                ),
                is_sibling: false,
            });
        segments.extend(exits.filter(|exit| exit.rect.overlaps(&reach)));
        let placed = search.request.wires.iter();
        let ports = placed
            .flat_map(|path| [path.source(), path.target()])
            .chain(search.request.pending.iter().copied())
            .filter(|port| !own.contains(port));
        let mut marks = vec![];
        for port in ports {
            let end = port.position + port.normal() * (search.stub * MARKED);
            let mark = Rect::from_corners(port.position, end);
            // Several wires can have the same port.
            if mark.overlaps(&region) && !marks.contains(&mark) {
                marks.push(mark);
            }
        }
        Self {
            region,
            blocks: within(search.request.obstacles),
            texts: within(search.request.texts),
            segments,
            marks,
        }
    }

    /// Collects the vertical and horizontal lines that a wire can follow. `corners` is
    /// the rank of lines through corners of siblings and of the previous path.
    fn lines(&self, search: &Search<'_>, scope: Scope, corners: Rank) -> (Lines, Lines) {
        let (min, max) = (self.region.min(), self.region.max());
        let mut xs = Candidates::new(min.x, max.x);
        let mut ys = Candidates::new(min.y, max.y);
        let mut add = |point: Point, rank: Rank| {
            xs.add(point.x, rank);
            ys.add(point.y, rank);
        };
        let (source, target) = (search.source, search.target);
        add(source.end, Rank::Fixed);
        add(target.end, Rank::Fixed);
        // Also in a large region, where close lines are left out: the wire would turn at the
        // end of the straight piece, too close to the block.
        add(source.turn(), Rank::Fixed);
        add(target.turn(), Rank::Fixed);
        add(midpoint(source.end, target.end), Rank::Fixed);
        add(min, Rank::Block);
        add(max, Rank::Block);
        for path in search.siblings() {
            for &corner in path.corners() {
                add(corner, corners);
            }
        }
        for &corner in search.previous_corners() {
            add(corner, corners);
        }

        for rect in &self.blocks {
            let (min, max) = (rect.min(), rect.max());
            let distance = search.distance(rect);
            for distance in [distance, distance * 0.5] {
                xs.add(min.x - distance, Rank::Block);
                xs.add(max.x + distance, Rank::Block);
                ys.add(min.y - distance, Rank::Block);
                ys.add(max.y + distance, Rank::Block);
            }
        }
        for rect in &self.texts {
            let around = rect.expanded(search.stub * TEXT_DISTANCE);
            for corner in [around.min(), around.max()] {
                xs.add(corner.x, Rank::Block);
                ys.add(corner.y, Rank::Block);
            }
        }
        if scope != Scope::Near {
            let edges = |axis: fn(Point) -> f32| {
                let rects = self.blocks.iter().chain([&self.region]);
                rects
                    .flat_map(|rect| [axis(rect.min()), axis(rect.max())])
                    .collect()
            };
            xs.add_gaps(edges(|point| point.x));
            ys.add_gaps(edges(|point| point.y));
        }

        // A wire has no reason to run beside another one from the same output.
        for Segment { rect, .. } in self.segments.iter().filter(|s| !s.is_sibling) {
            let (min, max) = (rect.min(), rect.max());
            for offset in [-search.spacing, search.spacing] {
                if min.x == max.x {
                    xs.add(min.x + offset, Rank::Wire);
                } else {
                    ys.add(min.y + offset, Rank::Wire);
                }
            }
        }
        (
            xs.lines(search.stub, search.spacing),
            ys.lines(search.stub, search.spacing),
        )
    }
}

/// Lines to choose from on one axis.
struct Candidates {
    min: f32,
    max: f32,
    lines: Vec<(f32, Rank)>,
}

impl Candidates {
    fn new(min: f32, max: f32) -> Self {
        Self {
            min,
            max,
            lines: Vec::with_capacity(256),
        }
    }

    fn add(&mut self, at: f32, rank: Rank) {
        if at >= self.min && at <= self.max {
            self.lines.push((at, rank));
        }
    }

    /// Adds the middle between any two successive edges of blocks. A free way
    /// leads through such gaps, so it also exists along their middles.
    fn add_gaps(&mut self, mut edges: Vec<f32>) {
        edges.sort_unstable_by(f32::total_cmp);
        for pair in edges.windows(2) {
            self.add(pair[0] * 0.5 + pair[1] * 0.5, Rank::Fixed);
        }
    }

    fn lines(self, stub: f32, spacing: f32) -> Lines {
        let distance = (stub / 4.0).max((self.max - self.min) / MAX_LINES);
        // Rounding does not make lines at the exact spacing too close.
        let limit = spacing * 0.98;
        if distance > limit {
            // Without the lines at the spacing from a wire or a block, the next wire has only
            // places that are too close or far away.
            let lines = Lines::new(self.lines.clone(), limit);
            if lines.len() as f32 <= MAX_LINES {
                return lines;
            }
        }
        Lines::new(self.lines, distance)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::testing::{Rng, TestDiagram, anchor, assert_path, points, rect};
    use crate::{Orientation, Routes, Scene, Side, Vec2};

    fn route(source: Anchor, target: Anchor, obstacles: &[Rect], wires: &[Path]) -> Path {
        let request = RouteRequest {
            source,
            target,
            obstacles,
            texts: &[],
            wires,
            pending: &[],
            previous: None,
        };
        let router = MazeRouter::default();
        let path = request.path(&router).unwrap();
        assert_path(&path, source, target);
        // The router itself gives a valid path, without repairs.
        assert_eq!(path.corners(), router.route(&request));
        path
    }

    fn crosses(path: &Path, blocks: &[Rect]) -> bool {
        let crossed = |r: &Rect| path.segments().any(|(a, b)| enters(a, b, r));
        blocks.iter().any(crossed)
    }

    /// Returns the length on which two wires run closer to each other than
    /// `distance`.
    fn beside(a: &Path, b: &Path, distance: f32) -> f32 {
        let mut total = 0.0;
        for (a, b) in a.segments().flat_map(|a| b.segments().map(move |b| (a, b))) {
            let (first, second) = (Rect::from_corners(a.0, a.1), Rect::from_corners(b.0, b.1));
            let common = |a: (f32, f32), b: (f32, f32)| a.1.min(b.1) - a.0.max(b.0);
            let x = common(
                (first.min().x, first.max().x),
                (second.min().x, second.max().x),
            );
            let y = common(
                (first.min().y, first.max().y),
                (second.min().y, second.max().y),
            );
            let (along, apart) = match (a.0.y == a.1.y, b.0.y == b.1.y) {
                (true, true) => (x, -y),
                (false, false) => (y, -x),
                _ => continue,
            };
            if along > 0.0 && apart < distance {
                total += along;
            }
        }
        total
    }

    fn paths(diagram: &TestDiagram) -> Vec<(u32, Path)> {
        let scene = Scene::new(diagram);
        let mut routes = Routes::new();
        routes.update(&scene, &MazeRouter::default());
        let mut paths: Vec<_> = routes
            .iter()
            .map(|(i, path)| (scene.wires()[i].id, path.clone()))
            .collect();
        paths.sort_by_key(|(id, _)| *id);
        paths
    }

    #[test]
    fn simple_wires_have_simple_shapes() {
        let blocks = [rect(0.0, 0.0, 40.0, 20.0), rect(140.0, 50.0, 40.0, 20.0)];
        let (out, below) = (
            anchor(40.0, 10.0, Side::Right),
            anchor(20.0, 20.0, Side::Bottom),
        );
        let level = [blocks[0], rect(140.0, 0.0, 40.0, 20.0)];
        let straight = route(out, anchor(140.0, 10.0, Side::Left), &level, &[]);
        assert!(straight.corners().is_empty());
        let z = route(out, anchor(140.0, 60.0, Side::Left), &blocks, &[]);
        assert_eq!(z.corners(), points(&[(90.0, 10.0), (90.0, 60.0)]));
        let l = route(anchor(140.0, 60.0, Side::Left), below, &blocks, &[]);
        assert_eq!(l.corners(), points(&[(20.0, 60.0)]));
        let near = route(
            out,
            anchor(44.0, 60.0, Side::Left),
            &[blocks[0], rect(44.0, 50.0, 40.0, 20.0)],
            &[],
        );
        assert_eq!(near.corners(), points(&[(42.0, 10.0), (42.0, 60.0)]));
    }

    #[test]
    fn feedback_passes_around_both_blocks() {
        let blocks = [rect(0.0, 0.0, 40.0, 20.0), rect(100.0, 0.0, 40.0, 40.0)];
        let (from, to) = (
            anchor(140.0, 20.0, Side::Right),
            anchor(0.0, 10.0, Side::Left),
        );
        let path = route(from, to, &blocks, &[]);
        assert_eq!(
            path.corners(),
            points(&[(156.0, 20.0), (156.0, -16.0), (-16.0, -16.0), (-16.0, 10.0)])
        );
    }

    #[test]
    fn wires_of_different_outputs_run_beside_each_other() {
        let blocks = [
            rect(0.0, 0.0, 40.0, 20.0),
            rect(0.0, 40.0, 40.0, 20.0),
            rect(140.0, 100.0, 40.0, 20.0),
            rect(140.0, 140.0, 40.0, 20.0),
        ];
        let ends = |i: usize| {
            (
                anchor(40.0, blocks[i].center().y, Side::Right),
                anchor(140.0, blocks[i + 2].center().y, Side::Left),
            )
        };
        let first = route(ends(0).0, ends(0).1, &blocks, &[]);
        let second = route(ends(1).0, ends(1).1, &blocks, std::slice::from_ref(&first));
        assert_eq!(first.corners().len(), 2);
        assert_eq!(second.corners().len(), 2);
        let apart = (first.corners()[0].x - second.corners()[0].x).abs();
        assert!((8.0..=16.0).contains(&apart), "{apart}");
    }

    #[test]
    fn wires_of_one_output_share_a_trunk() {
        let blocks = [
            rect(0.0, 0.0, 40.0, 20.0),
            rect(200.0, 50.0, 40.0, 20.0),
            rect(200.0, 100.0, 40.0, 20.0),
        ];
        let out = anchor(40.0, 10.0, Side::Right);
        let first = route(out, anchor(200.0, 60.0, Side::Left), &blocks, &[]);
        let second = route(
            out,
            anchor(200.0, 110.0, Side::Left),
            &blocks,
            std::slice::from_ref(&first),
        );
        let x = first.corners()[0].x;
        assert_eq!(second.corners(), points(&[(x, 10.0), (x, 110.0)]));
    }

    /// A long wire has fewer lines to choose from, but turns where a short one does.
    #[test]
    fn a_branch_of_a_long_wire_turns_a_stub_before_the_port() {
        for x in [300.0, 860.0, 2000.0, 10_000.0] {
            let blocks = [
                rect(0.0, 0.0, 40.0, 20.0),
                rect(x, 0.0, 120.0, 100.0),
                rect(x, -200.0, 120.0, 100.0),
            ];
            let out = anchor(40.0, 10.0, Side::Right);
            let first = route(out, anchor(x, 10.0, Side::Left), &blocks, &[]);
            let second = route(
                out,
                anchor(x, -140.0, Side::Left),
                &blocks,
                std::slice::from_ref(&first),
            );
            let turn = x - DEFAULT_STUB;
            assert_eq!(second.corners(), points(&[(turn, 10.0), (turn, -140.0)]));
        }
    }

    /// The passage between a wall and the target has room for both wires.
    #[test]
    fn a_long_wire_keeps_the_spacing_in_a_passage() {
        for x in [300.0, 900.0, 2000.0, 10_000.0] {
            let blocks = [
                rect(0.0, 140.0, 40.0, 20.0),
                rect(0.0, 240.0, 40.0, 20.0),
                rect(80.0, -400.0, x - 120.0, 530.0),
                rect(x, 0.0, 120.0, 100.0),
            ];
            let turn = x - DEFAULT_STUB;
            let first = Path::through(
                anchor(40.0, 150.0, Side::Right),
                anchor(x, 80.0, Side::Left),
                &points(&[(turn, 150.0), (turn, 80.0)]),
                DEFAULT_STUB,
            )
            .unwrap();
            let second = anchor(40.0, 250.0, Side::Right);
            let target = anchor(x, 20.0, Side::Left);
            let second = route(second, target, &blocks, std::slice::from_ref(&first));
            let turn = turn - DEFAULT_STUB / 2.0;
            assert_eq!(second.corners().last(), Some(&Point::new(turn, 20.0)));
        }
    }

    #[test]
    fn long_detours_around_walls_are_found() {
        // Walls around the target leave a gap of 6 on the side away from the
        // source, outside the surroundings of the ports.
        let blocks = [
            rect(0.0, 0.0, 40.0, 20.0),
            rect(200.0, 0.0, 40.0, 20.0),
            rect(120.0, -300.0, 10.0, 600.0),
            rect(120.0, -310.0, 400.0, 10.0),
            rect(120.0, 300.0, 400.0, 10.0),
            rect(520.0, -310.0, 10.0, 400.0),
            rect(520.0, 96.0, 10.0, 214.0),
        ];
        let path = route(
            anchor(40.0, 10.0, Side::Right),
            anchor(200.0, 10.0, Side::Left),
            &blocks,
            &[],
        );
        assert!(!crosses(&path, &blocks), "{path:?}");
    }

    /// Returns whether a way with some distance from all blocks exists. The
    /// coordinates of blocks are multiples of 10, so points 5 apart reach every
    /// gap.
    fn way_exists(source: Anchor, target: Anchor, blocks: &[Rect]) -> bool {
        let lattice = |anchor: Anchor| {
            let point = anchor.position + anchor.normal() * 5.0;
            ((point.x / 5.0) as i32, (point.y / 5.0) as i32)
        };
        let is_free = |(x, y): (i32, i32)| {
            let point = Point::new(x as f32 * 5.0, y as f32 * 5.0);
            !blocks.iter().any(|block| block.contains(point))
        };
        let (start, goal) = (lattice(source), lattice(target));
        if !is_free(start) || !is_free(goal) {
            return false;
        }
        let mut seen = HashSet::from([start]);
        let mut stack = vec![start];
        while let Some((x, y)) = stack.pop() {
            if (x, y) == goal {
                return true;
            }
            for next in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                let inside = (-10..70).contains(&next.0) && (-10..70).contains(&next.1);
                if inside && is_free(next) && seen.insert(next) {
                    stack.push(next);
                }
            }
        }
        false
    }

    #[test]
    fn free_ways_are_found() {
        let mut rng = Rng::new(21);
        let (mut free, mut enclosed) = (0, 0);
        for _ in 0..1_000 {
            let blocks: Vec<Rect> = (0..2 + rng.below(18))
                .map(|_| Rect::from_min_size(rng.point(24), Vec2::new(40.0, 30.0)))
                .collect();
            let mut port = |i: usize| {
                let side = Side::ALL[rng.below(4)];
                Anchor {
                    position: blocks[i].point_on_side(side, 0.5),
                    side,
                }
            };
            let (source, target) = (port(0), port(1));
            let path = route(source, target, &blocks, &[]);
            if way_exists(source, target, &blocks) {
                free += 1;
                assert!(!crosses(&path, &blocks), "{blocks:?} {path:?}");
            } else {
                enclosed += 1;
            }
        }
        assert!(free > 150 && enclosed > 150, "{free} {enclosed}");
    }

    /// Diagram with room for wires between the blocks, and one wire per input.
    fn roomy(rng: &mut Rng) -> TestDiagram {
        let mut diagram = TestDiagram::default();
        for i in 0..16_usize {
            let jitter = rng.point(3);
            let (x, y) = ((i % 4) as f32 * 200.0, (i / 4) as f32 * 150.0);
            let id = diagram.block(x + jitter.x, y + jitter.y);
            diagram.blocks[id as usize].orientation = Orientation::ALL[rng.below(4)];
        }
        let mut targets: Vec<(u32, &'static str)> =
            (0..16).flat_map(|id| [(id, "in"), (id, "trim")]).collect();
        rng.shuffle(&mut targets);
        for &(target, port) in &targets[..20] {
            let id = diagram.wire(rng.below(16) as u32, target);
            diagram.wires[id as usize].target.port = port;
        }
        diagram
    }

    #[test]
    fn different_outputs_stay_apart_where_there_is_room() {
        let mut rng = Rng::new(22);
        let mut close = 0;
        for round in 0..150 {
            let diagram = roomy(&mut rng);
            let blocks: Vec<Rect> = diagram.blocks.iter().map(|block| block.rect).collect();
            let paths = paths(&diagram);
            for (i, (_, a)) in paths.iter().enumerate() {
                assert!(!crosses(a, &blocks), "{round}: {a:?}");
                for (_, b) in &paths[..i] {
                    if a.source() != b.source() {
                        assert_eq!(beside(a, b, 0.5), 0.0, "{round}: {a:?} {b:?}");
                        close += usize::from(beside(a, b, 7.5) > 0.0);
                    }
                }
            }
        }
        // Wires never revise earlier ones, so a rare wire finds no other way.
        assert!(close <= 2, "{close}");
    }

    #[test]
    fn listing_order_does_not_matter() {
        let mut rng = Rng::new(23);
        for _ in 0..60 {
            let mut diagram = TestDiagram::random(&mut rng, 20, 35);
            diagram.wires[3].bends = vec![rng.point(60)];
            let expected = paths(&diagram);
            for _ in 0..3 {
                rng.shuffle(&mut diagram.wires);
                rng.shuffle(&mut diagram.blocks);
                assert_eq!(paths(&diagram), expected);
            }
        }
    }

    /// Routes past a text that covers the middle between the ports.
    fn past_text(obstacles: &[Rect], text: Rect) -> Path {
        let request = RouteRequest {
            source: anchor(40.0, 10.0, Side::Right),
            target: anchor(140.0, 110.0, Side::Left),
            obstacles,
            texts: &[text],
            wires: &[],
            pending: &[],
            previous: None,
        };
        let path = request.path(&MazeRouter::default()).unwrap();
        assert_path(&path, request.source, request.target);
        path
    }

    #[test]
    fn wires_pass_around_texts() {
        let blocks = [rect(0.0, 0.0, 40.0, 20.0), rect(140.0, 100.0, 40.0, 20.0)];
        let text = rect(70.0, 50.0, 40.0, 12.0);
        let far = past_text(&blocks, rect(500.0, 500.0, 40.0, 12.0));
        assert_eq!(far.corners(), points(&[(90.0, 10.0), (90.0, 110.0)]));
        let path = past_text(&blocks, text);
        assert!(!crosses(&path, &[text]), "{path:?}");
        assert_eq!(path.corners().len(), 2);
    }

    #[test]
    fn wires_cross_a_text_rather_than_a_block() {
        // The text fills the only gap in a long wall.
        let text = rect(70.0, 40.0, 40.0, 20.0);
        let blocks = [
            rect(0.0, 0.0, 40.0, 20.0),
            rect(140.0, 100.0, 40.0, 20.0),
            rect(-2000.0, 40.0, 2070.0, 20.0),
            rect(110.0, 40.0, 2000.0, 20.0),
        ];
        let path = past_text(&blocks, text);
        assert!(crosses(&path, &[text]));
        assert!(!crosses(&path, &blocks), "{path:?}");
    }

    #[test]
    fn wire_at_the_bottom_passes_beside_a_name() {
        // The name starts beside the wire, closer than the distance from blocks.
        let port = anchor(130.0, 40.0, Side::Bottom);
        let others = [
            (130.0, 200.0, Side::Top),
            (60.0, 200.0, Side::Top),
            (220.0, 200.0, Side::Top),
            (260.0, 150.0, Side::Left),
            (260.0, 150.0, Side::Bottom),
            (20.0, 150.0, Side::Right),
            // At the height of the names.
            (20.0, 56.0, Side::Right),
            (260.0, 56.0, Side::Left),
            (260.0, 75.0, Side::Left),
            (260.0, 95.0, Side::Top),
            // Above them.
            (260.0, 20.0, Side::Left),
        ];
        let mut around = 0;
        for (x, y, side) in others {
            let other = anchor(x, y, side);
            let corner = other.position + other.normal() * -20.0 + Vec2::new(-20.0, -20.0);
            let blocks = [
                rect(100.0, 0.0, 60.0, 40.0),
                Rect::from_min_size(corner, Vec2::new(40.0, 40.0)),
            ];
            for (source, target) in [(port, other), (other, port)] {
                let route = |texts: &[Rect]| {
                    let request = RouteRequest {
                        source,
                        target,
                        obstacles: &blocks,
                        texts,
                        wires: &[],
                        pending: &[],
                        previous: None,
                    };
                    request.path(&MazeRouter::default()).unwrap()
                };
                let without = route(&[]);
                for (gap, height) in [1.0, 4.0, 11.0]
                    .into_iter()
                    .flat_map(|gap| [12.0, 26.0, 40.0].map(|height| (gap, height)))
                {
                    let name = rect(130.0 + gap, 42.0, 70.0, height);
                    let path = route(&[name]);
                    assert!(!crosses(&path, &[name]), "{name:?} {path:?}");
                    if crosses(&without, &[name]) {
                        // Straight down past the name.
                        let turn = path.corners().iter().find(|corner| corner.x == 130.0);
                        assert!(turn.unwrap().y > name.max().y, "{name:?} {path:?}");
                        around += 1;
                    } else {
                        assert_eq!(path, without, "{name:?}");
                    }
                }
            }
        }
        assert!(around > 0);
    }

    #[test]
    fn random_diagrams_give_valid_paths() {
        let mut rng = Rng::new(24);
        for _ in 0..150 {
            let diagram = TestDiagram::random(&mut rng, 12, 30);
            let scene = Scene::new(&diagram);
            for (id, path) in paths(&diagram) {
                let wire = scene.wire(&id).unwrap();
                let source = scene.anchor(&wire.source).unwrap();
                assert_path(&path, source, scene.anchor(&wire.target).unwrap());
            }
        }
    }

    /// Routes from (40, 10) to (200, `y`) past a block between them.
    fn past_block(y: f32, previous: Option<&Path>) -> Path {
        let blocks = [
            rect(0.0, 0.0, 40.0, 20.0),
            rect(100.0, -40.0, 40.0, 100.0),
            rect(200.0, y - 10.0, 40.0, 20.0),
        ];
        let request = RouteRequest {
            source: anchor(40.0, 10.0, Side::Right),
            target: anchor(200.0, y, Side::Left),
            obstacles: &blocks,
            texts: &[],
            wires: &[],
            pending: &[],
            previous,
        };
        let path = request.path(&MazeRouter::default()).unwrap();
        assert_path(&path, request.source, request.target);
        assert!(!crosses(&path, &blocks), "{path:?}");
        path
    }

    #[test]
    fn a_drag_does_not_jump_between_similar_ways() {
        let is_below = |path: &Path| path.corners().iter().any(|corner| corner.y > 60.0);
        // The ways above and below the block are equally long for a target at 10.
        let (above, below) = (past_block(-10.0, None), past_block(30.0, None));
        assert!(!is_below(&above) && is_below(&below));
        for start in [above, below] {
            let expected = is_below(&start);
            let mut path = start;
            for y in [8.0, 12.0, 6.0, 14.0, 9.0, 11.0] {
                path = past_block(y, Some(&path));
                assert_eq!(is_below(&path), expected, "{y}: {path:?}");
            }
            // A much shorter way wins.
            assert!(is_below(&past_block(200.0, Some(&path))));
            assert!(!is_below(&past_block(-200.0, Some(&path))));
        }
    }

    #[test]
    fn wire_beside_a_moving_block_keeps_its_shape() {
        let (source, target) = (
            anchor(40.0, 10.0, Side::Right),
            anchor(200.0, 10.0, Side::Left),
        );
        let start = past_block(30.0, None);
        let mut path = Path::through(source, target, start.corners(), DEFAULT_STUB).unwrap();
        let start = path.clone();
        let mut route = |top: f32| {
            let blocks = [
                rect(0.0, 0.0, 40.0, 20.0),
                rect(100.0, -40.0, 40.0, 100.0),
                rect(200.0, 0.0, 40.0, 20.0),
                rect(100.0, top, 40.0, 40.0),
            ];
            let request = RouteRequest {
                source,
                target,
                obstacles: &blocks,
                texts: &[],
                wires: &[],
                pending: &[],
                previous: Some(&path),
            };
            path = request.path(&MazeRouter::default()).unwrap();
            assert!(!crosses(&path, &blocks), "{top}: {path:?}");
            path.clone()
        };
        let bottom = start
            .corners()
            .iter()
            .fold(0.0, |y: f32, corner| y.max(corner.y));
        for step in 0..20 {
            let top = bottom + 40.0 - 2.0 * step as f32;
            assert_eq!(route(top), start, "{top}");
        }
        // The block reaches the wire.
        assert_ne!(route(bottom - 4.0), start);
    }

    #[test]
    fn shapes_rarely_change_during_a_drag() {
        const DRAGS: usize = 40;
        let shape = |path: &Path| -> Vec<Option<Side>> {
            path.segments().map(|(a, b)| direction(a, b)).collect()
        };
        let mut rng = Rng::new(31);
        let router = MazeRouter::default();
        let mut switches = 0;
        for _ in 0..DRAGS {
            let mut diagram = roomy(&mut rng);
            let block = rng.below(16) as u32;
            let step = rng.point(3) - Point::new(10.0, 10.0);
            let step = Vec2::new(step.x * 0.4, step.y * 0.3);
            let mut routes = Routes::new();
            routes.update(&Scene::new(&diagram), &router);
            for _ in 0..75 {
                let before: Vec<_> = routes.iter().map(|(_, path)| shape(path)).collect();
                diagram.move_block(block, step);
                routes.update_during_drag(&Scene::new(&diagram), &router);
                let after = routes.iter().map(|(_, path)| shape(path));
                switches += before.iter().zip(after).filter(|(a, b)| **a != *b).count();
            }
        }
        // Switches that a block forces remain.
        assert!(switches <= 8 * DRAGS, "{switches}");
    }

    #[test]
    fn section_between_ports_follows_a_drag() {
        let mut path = route(
            anchor(0.0, 0.0, Side::Right),
            anchor(100.0, 80.0, Side::Left),
            &[],
            &[],
        );
        for x in [110.0, 150.0, 220.0, 90.0] {
            let request = RouteRequest {
                source: anchor(0.0, 0.0, Side::Right),
                target: anchor(x, 80.0, Side::Left),
                obstacles: &[],
                texts: &[],
                wires: &[],
                pending: &[],
                previous: Some(&path),
            };
            let next = request.path(&MazeRouter::default()).unwrap();
            assert_eq!(next.corners(), points(&[(x / 2.0, 0.0), (x / 2.0, 80.0)]));
            path = next;
        }
    }

    #[test]
    fn extreme_values_terminate() {
        for value in [1e4, 1e6, 1e9, 1e30, f32::MAX] {
            for stub in [16.0, 1e-3, 1e9, 0.0, f32::NAN] {
                let request = RouteRequest {
                    source: anchor(value, 0.0, Side::Right),
                    target: anchor(-value, value, Side::Left),
                    obstacles: &[rect(-value, -value, value, value)],
                    texts: &[],
                    wires: &[],
                    pending: &[],
                    previous: None,
                };
                let path = request.path(&MazeRouter::new(stub));
                if let Some(path) = path {
                    assert_path(&path, request.source, request.target);
                }
            }
        }
    }

    /// Routes a second wire from the output of a wire with the bends `corners`.
    fn beside_manual(corners: &[Point]) -> Path {
        let source = anchor(0.0, 0.0, Side::Right);
        let first = anchor(400.0, 200.0, Side::Left);
        let first = Path::through(source, first, corners, DEFAULT_STUB).unwrap();
        assert!(first.corners().len() >= corners.len());
        let target = anchor(400.0, 60.0, Side::Left);
        route(source, target, &[], std::slice::from_ref(&first))
    }

    #[test]
    fn far_bends_do_not_overflow_the_cost() {
        // Costs of a u32 end at 2^28 units with the default stub.
        for far in [1e7, 1e8, 3e8, 1e12, 1e30, f32::MAX] {
            let path = beside_manual(&points(&[(100.0, 0.0), (100.0, far), (300.0, far)]));
            assert!(path.length() < 1_000.0, "{far}: {path:?}");
        }
    }

    #[test]
    fn many_bends_do_not_overflow_the_cost() {
        let square = points(&[(1e4, 0.0), (1e4, 1e4), (50.0, 1e4), (50.0, 0.0)]);
        let corners: Vec<Point> = square.iter().copied().cycle().take(40_000).collect();
        let path = beside_manual(&corners);
        assert!(path.length() < 1_000.0, "{path:?}");
    }

    #[test]
    fn far_blocks_do_not_overflow_the_cost() {
        for far in [1e6, 1e8, 2e8, 1e12, 1e30] {
            let size = Vec2::new(40.0, 20.0);
            let blocks = [
                rect(0.0, 0.0, 40.0, 20.0),
                rect(100.0, -40.0, 40.0, 100.0),
                Rect::from_min_size(Point::new(far, far), size),
            ];
            let source = anchor(40.0, 10.0, Side::Right);
            let near = route(source, anchor(200.0, 10.0, Side::Left), &blocks, &[]);
            assert!(!crosses(&near, &blocks), "{far}: {near:?}");
            // A stub does not move a port further away.
            if far < 2.5e8 {
                let target = anchor(far, far, Side::Left);
                let wire = route(source, target, &blocks, std::slice::from_ref(&near));
                let back = anchor(0.0, 10.0, Side::Left);
                let from = anchor(far + 40.0, far, Side::Right);
                route(from, back, &blocks, &[near, wire]);
            }
        }
    }

    #[test]
    fn many_different_bends_do_not_exhaust_memory() {
        // Steps down and up again, with corners at different places.
        let steps = |i: usize| i as f32 * 0.02;
        let corners: Vec<Point> = (0..20_000_usize)
            .map(|i| {
                Point::new(
                    100.0 + steps(i.div_ceil(2)),
                    if i % 2 == 0 { 0.0 } else { 100.0 } + steps(i / 2),
                )
            })
            .collect();
        let path = beside_manual(&corners);
        assert!(path.length() < 2_000.0, "{path:?}");
    }

    /// Returns the visits and states of the search for a wire beside `wires`.
    fn visits(source: Anchor, target: Anchor, wires: &[Path]) -> (usize, usize) {
        let request = RouteRequest {
            source,
            target,
            obstacles: &[],
            texts: &[],
            wires,
            pending: &[],
            previous: None,
        };
        let search = Search::new(&request, &MazeRouter::default()).unwrap();
        let grid = Grid::new(&search, Scope::Near).unwrap();
        let found = grid.find(&search, grid.states() * FAST_VISITS).unwrap();
        (found.visits, grid.states())
    }

    #[test]
    fn trunk_with_many_bends_does_not_repeat_visits() {
        let source = anchor(0.0, 0.0, Side::Right);
        // Number of bends, length of a step, and largest number of states. The steps
        // have a line for every second bend on each axis, and the ports a few more.
        for (bends, step, limit) in [
            (500, 10.0, 2 * 260 * 260),
            (500, 1000.0, 2 * 260 * 260),
            (4000, 10.0, 20_000),
        ] {
            let corners: Vec<Point> = (1..=bends)
                .map(|i: usize| {
                    Point::new(100.0 + i.div_ceil(2) as f32 * step, (i / 2) as f32 * step)
                })
                .collect();
            let end = *corners.last().unwrap();
            let first = anchor(end.x + 200.0, end.y, Side::Left);
            let trunk = Path::through(source, first, &corners, DEFAULT_STUB).unwrap();
            for y in [0.0, end.y * 0.5, end.y - 100.0] {
                let target = anchor(end.x + 200.0, y, Side::Left);
                let (visits, states) = visits(source, target, std::slice::from_ref(&trunk));
                assert!(states <= limit, "{bends} {step}: {states}");
                assert!(visits <= states * 11, "{bends} {step}: {visits} {states}");
            }
        }
    }

    #[test]
    fn the_order_can_change_at_every_visit() {
        let blocks = [rect(60.0, -40.0, 30.0, 60.0), rect(130.0, 10.0, 30.0, 70.0)];
        let request = RouteRequest {
            source: anchor(0.0, 0.0, Side::Right),
            target: anchor(220.0, 33.0, Side::Left),
            obstacles: &blocks,
            texts: &[],
            wires: &[],
            pending: &[],
            previous: None,
        };
        let search = Search::new(&request, &MazeRouter::default()).unwrap();
        let grid = Grid::new(&search, Scope::Near).unwrap();
        let fast = grid.find(&search, usize::MAX).unwrap();
        for fast_visits in 0..=fast.visits {
            let found = grid.find(&search, fast_visits).unwrap();
            assert_eq!(found.points, fast.points, "{fast_visits}");
            // The rest of the grid does not improve a complete wire.
            assert!(
                found.visits <= fast.visits,
                "{fast_visits}: {} {}",
                found.visits,
                fast.visits
            );
        }
    }

    #[test]
    fn queue_takes_every_entry_in_both_orders() {
        let mut rng = Rng::new(26);
        for sort_after in [0, 1, 500, usize::MAX] {
            let mut queue = Queue::new(100);
            let mut expected: Vec<(usize, Cost)> = vec![];
            let mut taken = vec![];
            for i in 0..2_000 {
                if i == sort_after {
                    queue.sort();
                }
                let entry = (i, 100 + rng.below(1 << 18) as Cost);
                queue.push(entry.0, entry.1);
                expected.push(entry);
                if i % 3 == 0 {
                    taken.extend(queue.pop());
                }
            }
            let rest = taken.len();
            taken.extend(std::iter::from_fn(|| queue.pop()));
            if sort_after < 2_000 {
                assert!(taken[rest..].is_sorted_by_key(|&(_, total)| total));
            }
            taken.sort_unstable();
            assert_eq!(taken, expected);
        }
    }

    /// Routes wires to close ports one after another, the nearest first as in a diagram, and
    /// checks that none crosses the arrow of another.
    #[test]
    fn wires_to_close_ports_turn_before_the_arrows() {
        // Long enough for the arrow of every drawing in this workspace.
        let arrow = 11.0;
        let sources = [
            anchor(40.0, 265.0, Side::Right),
            anchor(40.0, 315.0, Side::Right),
        ];
        for side in Side::ALL {
            for (pitch, nets) in [(6.5, 1), (20.0, 1), (20.0, 2)] {
                let length = pitch * 16.0;
                let block = if is_horizontal(side) {
                    rect(300.0, 300.0, 60.0, length)
                } else {
                    rect(300.0, 300.0, length, 60.0)
                };
                let mut wires: Vec<[Anchor; 2]> = (0..15)
                    .map(|i| {
                        let along = (i + 1) as f32 / 16.0;
                        let position = block.point_on_side(side, along);
                        [sources[i % nets], Anchor { position, side }]
                    })
                    .collect();
                wires.sort_by(|a, b| {
                    let distance = |wire: &[Anchor; 2]| {
                        let offset = wire[1].position - wire[0].position;
                        offset.x.abs() + offset.y.abs()
                    };
                    distance(a).total_cmp(&distance(b))
                });
                let mut paths: Vec<Path> = vec![];
                for (i, &[source, target]) in wires.iter().enumerate() {
                    let pending: Vec<Anchor> = wires[i + 1..].concat();
                    let request = RouteRequest {
                        source,
                        target,
                        obstacles: &[block],
                        texts: &[],
                        wires: &paths,
                        pending: &pending,
                        previous: None,
                    };
                    let path = request.path(&MazeRouter::default());
                    paths.push(path.expect("wire has a path"));
                }
                for path in &paths {
                    for &[_, other] in wires.iter().filter(|wire| wire[1] != path.target()) {
                        let end = other.position + other.normal() * arrow;
                        let arrow = Rect::from_corners(other.position, end);
                        assert!(
                            !path
                                .segments()
                                .any(|(a, b)| Rect::from_corners(a, b).overlaps(&arrow)),
                            "{side:?}, {pitch} apart, {nets} sources: {path:?} over {other:?}",
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn any_finite_coordinates_terminate() {
        let mut rng = Rng::new(25);
        for round in 0..3_000 {
            // Ordinary numbers beside arbitrary ones, so that wires meet.
            let number = |rng: &mut Rng| loop {
                let value = match rng.below(6) {
                    0 => f32::from_bits((rng.below(1 << 16) << 16 | rng.below(1 << 16)) as u32),
                    1 => [f32::MAX, f32::MIN, 1e30, -1e30, 3e8, -3e8, 1e6, 0.0][rng.below(8)],
                    _ => rng.below(60) as f32 * 10.0,
                };
                if value.is_finite() {
                    break value;
                }
            };
            let point = |rng: &mut Rng| Point::new(number(rng), number(rng));
            let port = |rng: &mut Rng| Anchor {
                position: point(rng),
                side: Side::ALL[rng.below(4)],
            };
            let source = port(&mut rng);
            let ports: Vec<Anchor> = (0..6).map(|_| port(&mut rng)).collect();
            let obstacles: Vec<Rect> = (0..rng.below(6))
                .map(|_| Rect::from_corners(port(&mut rng).position, port(&mut rng).position))
                .collect();
            let stub = [16.0, 1e-3, 1e-40, 1e9, f32::MAX][rng.below(5)];
            let router = MazeRouter {
                stub,
                spacing: [8.0, 1e-40, f32::MAX][rng.below(3)],
            };
            let mut wires: Vec<Path> = vec![];
            for &target in &ports[..3] {
                let from = [source, ports[5]][rng.below(2)];
                let bends: Vec<Point> =
                    (0..rng.below(8)).map(|_| port(&mut rng).position).collect();
                wires.extend(Path::through(from, target, &bends, DEFAULT_STUB));
            }
            let previous = wires.pop();
            let request = RouteRequest {
                source,
                target: ports[3],
                obstacles: &obstacles,
                texts: &obstacles[..obstacles.len() / 2],
                wires: &wires,
                pending: &ports[4..],
                previous: previous.as_ref().filter(|_| round % 2 == 0),
            };
            if let Some(path) = request.path(&router) {
                assert_path(&path, request.source, request.target);
            }
        }
    }
}
