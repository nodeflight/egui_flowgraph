//! Search for a free place for blocks that are not in the diagram yet.

use std::cmp::Ordering;
use std::f64::consts::TAU;
use std::ops::Range;

use crate::{Diagram, Point, Rect, Scene, Vec2};

impl<D: Diagram> Scene<'_, D> {
    /// Returns the movement that brings `rects` to the free place nearest to
    /// `near`, for pasted, duplicated and new blocks.
    ///
    /// All rectangles move by the same offset, so the layout of the group stays.
    /// The preferred place has the centre of the rectangle around the group at
    /// `near`. A place is free if every rectangle keeps the distance `clearance`,
    /// horizontally or vertically, from every block of the scene. Only the single
    /// rectangles count, so a block of the scene can lie in a gap of the group. A
    /// free place always exists, if necessary beside all blocks.
    ///
    /// With a `grid`, the top left corner of the rectangle around the group lies
    /// on grid lines, as in [`Snapping::grid`](crate::Snapping::grid). Of equally
    /// near places, the first one clockwise wins, starting on the right: right,
    /// down, left, up. The order of blocks and rectangles has no effect.
    ///
    /// Positions are exact up to the rounding of `f32`. The time grows with
    /// `n log n`, where `n` is the number of blocks times the number of
    /// rectangles.
    ///
    /// Rectangles and blocks that are not finite are ignored. A clearance that is
    /// not positive and finite counts as zero, and such a grid as `None`. The
    /// offset is zero if no rectangle remains, if `near` is not finite, or if the
    /// offset exceeds the range of `f32`.
    ///
    /// ```
    /// use egui_flowgraph_geom::*;
    ///
    /// # struct Model(Vec<Rect>);
    /// #
    /// # impl Diagram for Model {
    /// #     type BlockId = usize;
    /// #     type PortId = u8;
    /// #     type WireId = u8;
    /// #     type PortType = ();
    /// #
    /// #     fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
    /// #         let blocks = self.0.iter().enumerate();
    /// #         blocks.map(|(id, &rect)| Block::new(id, "", rect, Orientation::Right, []))
    /// #     }
    /// #
    /// #     fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
    /// #         std::iter::empty()
    /// #     }
    /// #
    /// #     fn can_connect(
    /// #         &self,
    /// #         _: PortRefOf<'_, Self>,
    /// #         _: PortRefOf<'_, Self>,
    /// #         _: Option<&u8>,
    /// #     ) -> CanConnect {
    /// #         CanConnect::No
    /// #     }
    /// # }
    /// #
    /// let block = Rect::from_min_size(Point::new(0.0, 0.0), Vec2::new(80.0, 40.0));
    /// let model = Model(vec![block]);
    ///
    /// // A copy of the block goes below it, since the way to the side is longer.
    /// let offset = Scene::new(&model).free_offset(&[block], block.center(), 20.0, Some(10.0));
    /// assert_eq!(offset, Vec2::new(0.0, 60.0));
    /// ```
    pub fn free_offset(
        &self,
        rects: &[Rect],
        near: Point,
        clearance: f32,
        grid: Option<f32>,
    ) -> Vec2 {
        let rects: Vec<Rect> = rects.iter().copied().filter(Rect::is_finite).collect();
        let Some(bounds) = rects.iter().copied().reduce(|a, b| a.union(&b)) else {
            return Vec2::default();
        };
        if !near.is_finite() {
            return Vec2::default();
        }
        let positive = |value: &f32| value.is_finite() && *value > 0.0;
        let clearance = f64::from(Some(clearance).filter(positive).unwrap_or(0.0));
        let grid = grid.filter(positive).map(f64::from);

        // A place is the position of the top left corner of `bounds`. The
        // arguments are the edges on one axis. `f64` keeps the sums of `f32`
        // exact, so that equal distances compare as equal.
        let preferred = |near: f32, min: f32, max: f32| {
            f64::from(near) - (f64::from(max) - f64::from(min)) / 2.0
        };
        let forbidden = |block: [f32; 2], rect: [f32; 2], min: f32| {
            let ([from, to], [left, right]) = (block.map(f64::from), rect.map(f64::from));
            let min = f64::from(min);
            let zone = [
                from - clearance - (right - min),
                to + clearance - (left - min),
            ];
            outwards(zone, grid)
        };
        let (min, max) = (bounds.min(), bounds.max());
        let mut zones = vec![];
        for block in self.obstacles() {
            for rect in &rects {
                let (from, to) = (block.min(), block.max());
                let (left_top, right_bottom) = (rect.min(), rect.max());
                let x = forbidden([from.x, to.x], [left_top.x, right_bottom.x], min.x);
                let y = forbidden([from.y, to.y], [left_top.y, right_bottom.y], min.y);
                if x[0] < x[1] && y[0] < y[1] {
                    zones.push(Zone { x, y });
                }
            }
        }
        let target = [
            preferred(near.x, min.x, max.x),
            preferred(near.y, min.y, max.y),
        ];
        let [x, y] = nearest_free(&zones, target, grid);
        let offset = Vec2::new((x - f64::from(min.x)) as f32, (y - f64::from(min.y)) as f32);
        if offset.x.is_finite() && offset.y.is_finite() {
            offset
        } else {
            Vec2::default()
        }
    }
}

/// Places at which a rectangle of the group is too close to a block. The edges
/// are allowed.
struct Zone {
    x: [f64; 2],
    y: [f64; 2],
}

/// Rounds the ends of an interval outwards to grid lines. The lines strictly
/// between the ends stay the same.
fn outwards([from, to]: [f64; 2], grid: Option<f64>) -> [f64; 2] {
    let Some(grid) = grid else {
        return [from, to];
    };
    let line = |position: f64, round: fn(f64) -> f64| {
        let index = position / grid;
        // In `f32`, a position on a grid such as 2.54 is a little off the line.
        let tolerance = (index.abs() * 4.0 * f64::from(f32::EPSILON)).min(1e-3);
        let nearest = index.round();
        let is_on_line = (index - nearest).abs() <= tolerance;
        grid * if is_on_line { nearest } else { round(index) }
    };
    [line(from, f64::floor), line(to, f64::ceil)]
}

/// Returns the place outside all zones that is nearest to `target`, on the grid
/// if there is one.
///
/// In a column of places with the same `x`, the nearest one is level with the
/// target or on an edge of a zone. The column itself passes through the target or
/// an edge, because the free places of a column between two edges are also free
/// in the columns beside it. A sweep over these columns from left to right keeps
/// the zones that cover the current one. On a grid, the same holds for the lines
/// around the target, since [`outwards`] puts the edges on grid lines.
fn nearest_free(zones: &[Zone], target: [f64; 2], grid: Option<f64>) -> [f64; 2] {
    let [start_x, start_y] = target.map(|target| outwards([target, target], grid));
    let columns = sorted(zones.iter().flat_map(|zone| zone.x).chain(start_x));
    let rows = sorted(zones.iter().flat_map(|zone| zone.y).chain(start_y));
    let row = |y: f64| rows.partition_point(|&other| other < y);
    let [above, below] = start_y.map(row);

    let covered = |zone: &Zone| row(zone.y[0]) + 1..row(zone.y[1]);
    let by_edge = |edge: usize| {
        let mut edges: Vec<(f64, Range<usize>)> = zones
            .iter()
            .map(|zone| (zone.x[edge], covered(zone)))
            .collect();
        edges.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        edges.into_iter().peekable()
    };
    let (mut starts, mut ends) = (by_edge(0), by_edge(1));

    let mut cover = Cover::new(rows.len());
    let mut best = None;
    for x in columns {
        while let Some((_, rows)) = ends.next_if(|(end, _)| *end <= x) {
            cover.add(rows, -1);
        }
        let distance = x - target[0];
        let is_near = best.is_none_or(|best: Place| distance * distance <= best.distance);
        if is_near {
            let free = [cover.last_free(above), cover.first_free(below)];
            for row in free.into_iter().flatten() {
                let place = Place::new([x, rows[row]], target);
                if best.is_none_or(|best| place.compare(&best).is_lt()) {
                    best = Some(place);
                }
            }
        } else if distance > 0.0 {
            break;
        }
        while let Some((_, rows)) = starts.next_if(|(start, _)| *start <= x) {
            cover.add(rows, 1);
        }
    }
    best.map_or(target, |best| best.position)
}

fn sorted(values: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut values: Vec<f64> = values.collect();
    values.sort_unstable_by(f64::total_cmp);
    values.dedup();
    values
}

/// Free place with its rank.
#[derive(Clone, Copy)]
struct Place {
    position: [f64; 2],
    /// Square of the distance to the target.
    distance: f64,
    /// Clockwise angle from the right, from zero to a full turn.
    angle: f64,
}

impl Place {
    fn new(position: [f64; 2], target: [f64; 2]) -> Self {
        let (x, y) = (position[0] - target[0], position[1] - target[1]);
        let angle = y.atan2(x);
        Self {
            position,
            distance: x * x + y * y,
            angle: if angle < 0.0 { angle + TAU } else { angle },
        }
    }

    fn compare(&self, other: &Self) -> Ordering {
        let by_distance = self.distance.total_cmp(&other.distance);
        by_distance.then(self.angle.total_cmp(&other.angle))
    }
}

/// Number of zones over each row, as a binary tree in an array: node 1 is the
/// root, and the children of node `i` are `2 * i` and `2 * i + 1`.
///
/// The number at a row is the sum on the way from the root to its leaf. One child
/// of every node is zero, so a node contains a free row exactly if the sum down to
/// it is zero.
struct Cover {
    nodes: Vec<i32>,
}

impl Cover {
    fn new(rows: usize) -> Self {
        Self {
            nodes: vec![0; 2 * rows.next_power_of_two()],
        }
    }

    /// Returns the index of the first leaf.
    fn leaves(&self) -> usize {
        self.nodes.len() / 2
    }

    fn add(&mut self, rows: Range<usize>, change: i32) {
        if rows.is_empty() {
            return;
        }
        let ends = [rows.start, rows.end - 1].map(|row| row + self.leaves());
        let (mut from, mut to) = (ends[0], ends[1] + 1);
        while from < to {
            if from % 2 == 1 {
                self.nodes[from] += change;
                from += 1;
            }
            if to % 2 == 1 {
                to -= 1;
                self.nodes[to] += change;
            }
            from /= 2;
            to /= 2;
        }
        for end in ends {
            let mut node = end / 2;
            while node > 0 {
                let common = self.nodes[2 * node].min(self.nodes[2 * node + 1]);
                self.nodes[2 * node] -= common;
                self.nodes[2 * node + 1] -= common;
                self.nodes[node] += common;
                node /= 2;
            }
        }
    }

    /// Returns the first free row from `row` on.
    fn first_free(&self, row: usize) -> Option<usize> {
        self.find(1, 0..self.leaves(), &(row..self.leaves()), [0, 1])
    }

    /// Returns the last free row up to `row`.
    fn last_free(&self, row: usize) -> Option<usize> {
        self.find(1, 0..self.leaves(), &(0..row + 1), [1, 0])
    }

    /// Returns a free row in `wanted` below `node`, which spans `rows`. `order`
    /// tells which child comes first.
    fn find(
        &self,
        node: usize,
        rows: Range<usize>,
        wanted: &Range<usize>,
        order: [usize; 2],
    ) -> Option<usize> {
        if self.nodes[node] > 0 || rows.end <= wanted.start || wanted.end <= rows.start {
            return None;
        }
        if rows.len() == 1 {
            return Some(rows.start);
        }
        let middle = rows.start + rows.len() / 2;
        let halves = [rows.start..middle, middle..rows.end];
        order
            .into_iter()
            .find_map(|half| self.find(2 * node + half, halves[half].clone(), wanted, order))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Rng, TestDiagram, rect};

    fn diagram(rects: &[Rect]) -> TestDiagram {
        let mut diagram = TestDiagram::default();
        for &rect in rects {
            let id = diagram.block(0.0, 0.0);
            diagram.blocks[id as usize].rect = rect;
        }
        diagram
    }

    fn free_offset(
        blocks: &[Rect],
        rects: &[Rect],
        near: (f32, f32),
        clearance: f32,
        grid: Option<f32>,
    ) -> Vec2 {
        let near = Point::new(near.0, near.1);
        Scene::new(&diagram(blocks)).free_offset(rects, near, clearance, grid)
    }

    fn is_free(blocks: &[Rect], rects: &[Rect], offset: Vec2, clearance: f32) -> bool {
        let moved = |rect: &Rect| rect.translated(offset).expanded(clearance);
        rects
            .iter()
            .all(|rect| !blocks.iter().any(|block| block.overlaps(&moved(rect))))
    }

    fn around(rects: &[Rect]) -> Rect {
        rects.iter().copied().reduce(|a, b| a.union(&b)).unwrap()
    }

    /// Tries all places on lines with the distance `step`.
    fn brute_force(
        blocks: &[Rect],
        rects: &[Rect],
        near: Point,
        clearance: f32,
        step: i16,
    ) -> Vec2 {
        let bounds = around(rects);
        let lines = || (-64 / step..=64 / step).map(|i| f32::from(i * step));
        let places = lines().flat_map(|x| lines().map(move |y| Point::new(x, y)));
        places
            .map(|place| place - bounds.min())
            .filter(|&offset| is_free(blocks, rects, offset, clearance))
            .min_by_key(|&offset| {
                let way = bounds.center() + offset - near;
                let (x, y) = (way.x as i32, way.y as i32);
                let turn = f64::from(y).atan2(f64::from(x)).rem_euclid(TAU);
                (x * x + y * y, (turn * 1e6) as i64)
            })
            .unwrap()
    }

    /// Returns up to `limit` rectangles with even coordinates, so that the centre
    /// of a group has integral ones.
    fn random_rects(rng: &mut Rng, limit: usize) -> Vec<Rect> {
        let mut below = |limit| rng.below(limit) as f32;
        (0..1 + below(limit) as usize)
            .map(|_| {
                let (x, y) = (2.0 * below(20), 2.0 * below(20));
                rect(x, y, 2.0 * below(10), 2.0 * below(10))
            })
            .collect()
    }

    #[test]
    fn result_equals_a_brute_force_search() {
        let mut rng = Rng::new(1);
        let mut displaced = 0;
        for case in 0..100 {
            let mut blocks = random_rects(&mut rng, 9);
            let mut rects = random_rects(&mut rng, 4);
            let near = Point::new(rng.below(40) as f32, rng.below(40) as f32);
            let clearance = rng.below(4) as f32;
            for (grid, step) in [(None, 1), (Some(1.0), 1), (Some(4.0), 4), (Some(7.0), 7)] {
                let expected = brute_force(&blocks, &rects, near, clearance, step);
                let at = (near.x, near.y);
                let result = free_offset(&blocks, &rects, at, clearance, grid);
                assert_eq!(result, expected, "case {case}, grid {grid:?}");
                displaced += usize::from(around(&rects).center() + result != near);

                rng.shuffle(&mut blocks);
                rng.shuffle(&mut rects);
                let shuffled = free_offset(&blocks, &rects, at, clearance, grid);
                assert_eq!(shuffled, expected, "case {case}, grid {grid:?}");
            }
        }
        assert!(displaced > 100, "{displaced}");
    }

    #[test]
    fn free_place_is_used_as_it_is() {
        let block = rect(100.0, 100.0, 40.0, 40.0);
        let group = [rect(3.0, 5.0, 10.0, 10.0), rect(23.0, 5.0, 11.0, 10.0)];
        let offset = free_offset(&[block], &group, (50.0, 50.0), 5.0, None);
        assert_eq!(offset, Vec2::new(31.5, 40.0));
        // The top left corner goes from (34.5, 45) to the nearest grid lines.
        let offset = free_offset(&[], &group, (50.0, 51.0), 5.0, Some(10.0));
        assert_eq!(offset, Vec2::new(27.0, 45.0));
    }

    #[test]
    fn ties_go_right_down_left_up() {
        let block = rect(-10.0, -10.0, 20.0, 20.0);
        let right = rect(10.0, -10.0, 20.0, 20.0);
        let below = rect(-10.0, 10.0, 20.0, 20.0);
        let left = rect(-30.0, -10.0, 20.0, 20.0);
        let mut blocks = vec![block];
        for (expected, next) in [
            ((20.0, 0.0), right),
            ((0.0, 20.0), below),
            ((-20.0, 0.0), left),
            ((0.0, -20.0), block),
        ] {
            for grid in [None, Some(10.0)] {
                let offset = free_offset(&blocks, &[block], (0.0, 0.0), 0.0, grid);
                assert_eq!(offset, Vec2::new(expected.0, expected.1), "{grid:?}");
            }
            blocks.push(next);
        }
        // The preferred corner is in the middle between four grid points.
        let offset = free_offset(&[], &[block], (15.0, 15.0), 0.0, Some(10.0));
        assert_eq!(offset, Vec2::new(20.0, 20.0));
    }

    #[test]
    fn block_fits_into_a_gap_of_the_group() {
        // A frame with a hole of 40 by 40.
        let frame = [
            rect(0.0, 0.0, 60.0, 10.0),
            rect(0.0, 50.0, 60.0, 10.0),
            rect(0.0, 10.0, 10.0, 40.0),
            rect(50.0, 10.0, 10.0, 40.0),
        ];
        let block = rect(100.0, 100.0, 20.0, 20.0);
        let offset = |clearance| free_offset(&[block], &frame, (113.0, 110.0), clearance, None);
        assert_eq!(offset(5.0), Vec2::new(83.0, 80.0));
        assert_eq!(offset(10.0), Vec2::new(80.0, 80.0));
        // Too narrow by 1 on each side.
        assert_eq!(offset(11.0), Vec2::new(131.0, 80.0));
    }

    #[test]
    fn grid_lines_match_in_spite_of_rounding() {
        let grid = 2.54;
        let size = 4.0 * grid;
        for i in 0..200 {
            let x = i as f32 * grid;
            let block = rect(x, 0.0, size, 100.0 * size);
            let near = (block.max().x, 50.0 * size);
            let offset = free_offset(
                &[block],
                &[rect(0.0, 0.0, size, size)],
                near,
                grid,
                Some(grid),
            );
            let expected = (i + 5) as f32 * grid;
            assert!((offset.x - expected).abs() < 1e-3, "{i}: {offset:?}");
        }
    }

    #[test]
    fn special_values_are_defined() {
        let block = rect(0.0, 0.0, 20.0, 20.0);
        let nan = rect(f32::NAN, 0.0, 1.0, 1.0);
        let center = (10.0, 10.0);
        let right = Vec2::new(20.0, 0.0);
        let zero = Vec2::default();
        assert_eq!(free_offset(&[block], &[], center, 0.0, None), zero);
        assert_eq!(free_offset(&[block], &[nan], center, 0.0, None), zero);
        for value in [f32::NAN, f32::INFINITY] {
            let offset = free_offset(&[block], &[block], (value, 0.0), 0.0, None);
            assert_eq!(offset, zero);
        }
        let blocks = [nan, block];
        assert_eq!(
            free_offset(&blocks, &[block, nan], center, 0.0, None),
            right
        );
        for value in [-5.0, 0.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let offset = free_offset(&[block], &[block], center, value, Some(value));
            assert_eq!(offset, right, "{value}");
        }
    }

    #[test]
    fn extreme_values_do_not_panic() {
        let values = [0.0, 1.0, -1.0, f32::MIN_POSITIVE, f32::MAX, f32::MIN];
        let mut rng = Rng::new(3);
        let mut value = || values[rng.below(values.len())];
        for _ in 0..2000 {
            let mut corner = || Point::new(value(), value());
            let blocks = [(); 3].map(|()| Rect::from_corners(corner(), corner()));
            let rects = [(); 2].map(|()| Rect::from_corners(corner(), corner()));
            let near = corner();
            let (clearance, grid) = (value(), Some(value()));
            let offset = free_offset(&blocks, &rects, (near.x, near.y), clearance, grid);
            assert!(offset.x.is_finite() && offset.y.is_finite());
        }
    }
}
