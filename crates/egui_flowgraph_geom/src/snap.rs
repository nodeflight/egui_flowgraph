//! Snapping of moved and resized rectangles to a grid and to other blocks.

use crate::{Corner, Point, Rect, Vec2};

/// Correction of a dragged rectangle.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Snap {
    /// Movement to add to the dragged rectangle or corner. Zero on an axis
    /// without a snap.
    pub offset: Vec2,
    /// Lines to draw while the rectangle is aligned with other blocks. A snap
    /// to the grid has none.
    pub guides: Vec<Guide>,
}

/// Horizontal or vertical line through aligned edges and centres. Spans the
/// dragged rectangle and all blocks aligned on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Guide {
    /// Top or left end.
    pub from: Point,
    /// Bottom or right end.
    pub to: Point,
}

/// Segment of a wire that a moved port can line up with, from
/// [`Scene::segment_lines`](crate::Scene::segment_lines).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SegmentLine {
    /// Position of the port before the drag.
    pub port: Point,
    /// Coordinate that the port and the segment share when they are in line.
    pub axis: Axis,
    /// End of the segment that is further along the wire, as seen from the port.
    pub end: Point,
}

impl SegmentLine {
    /// Returns the movement that puts the port in line after `offset`.
    fn delta(&self, offset: Vec2) -> f32 {
        self.axis.of(self.end) - self.axis.of(self.port + offset)
    }

    fn guide(&self, offset: Vec2) -> Guide {
        let port = self.port + offset;
        let (from, to) = if self.axis.other().of(port) <= self.axis.other().of(self.end) {
            (port, self.end)
        } else {
            (self.end, port)
        };
        Guide { from, to }
    }
}

/// Snap settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Snapping {
    /// Distance between grid lines; `None` without a grid. Grid lines pass
    /// through the canvas origin. A value that is not positive and finite
    /// counts as `None`.
    pub grid: Option<f32>,
    /// Largest distance to an alignment, in canvas units. A widget divides its
    /// distance in screen units by the zoom factor. The grid has no limit: a
    /// position without an alignment always moves to the nearest grid line.
    pub threshold: f32,
}

impl Snapping {
    /// Snaps a moved rectangle.
    ///
    /// `start` is the rectangle before the drag, or the rectangle around
    /// several moved blocks, and `offset` the movement of the pointer. `others`
    /// are the blocks that do not move, and `segments` the wire segments that ports of
    /// the moved blocks can line up with.
    ///
    /// Each axis snaps on its own. The edges and the centre of the rectangle
    /// align with the edges and centres of `others`, its ports with `segments`, and the
    /// nearest alignment within the threshold wins. Without one, the top left corner snaps to the
    /// grid. The start is a target as well if it is nearer than the alignment
    /// or the grid line, so a block off the grid can move along one axis and
    /// return to its place.
    ///
    /// Rectangles that are not finite are ignored; if `start` is one, the
    /// returned offset is zero.
    pub fn moved(
        &self,
        start: Rect,
        offset: Vec2,
        others: &[Rect],
        segments: &[SegmentLine],
    ) -> Snap {
        self.snap_rect(Alignments::All, start, offset, others, segments)
    }

    /// Snaps a moved rectangle whose top left corner stays on the grid, such as a block
    /// with its [corner on the grid](crate::Block::with_corner_on_grid).
    ///
    /// The arguments and the alignments are those of [`moved`](Snapping::moved), without
    /// the alignments that leave the corner beside a grid line. The start is a target only
    /// as a whole, if it is nearer than the others on both axes. A rectangle off the grid
    /// that moves along one axis thus gets on the grid on the other axis too. Without a
    /// grid, all alignments count.
    pub fn moved_on_grid(
        &self,
        start: Rect,
        offset: Vec2,
        others: &[Rect],
        segments: &[SegmentLine],
    ) -> Snap {
        self.snap_rect(Alignments::OnGrid, start, offset, others, segments)
    }

    fn snap_rect(
        &self,
        alignments: Alignments,
        start: Rect,
        offset: Vec2,
        others: &[Rect],
        segments: &[SegmentLine],
    ) -> Snap {
        let rect = start.translated(offset);
        let (min, center, max) = (rect.min(), rect.center(), rect.max());
        self.snap(
            alignments,
            [&[min.x, center.x, max.x], &[min.y, center.y, max.y]],
            offset,
            others,
            segments,
            |snap| rect.translated(snap),
        )
    }

    /// Snaps a moved point, such as the port of a block with a
    /// [snap port](crate::Block::with_snap_port).
    ///
    /// `start` is the point before the drag, and `offset` the movement of the pointer.
    /// `others` are the points to align with, such as the ports of the blocks that do
    /// not move, and `segments` the wire segments that ports of the moved blocks can line
    /// up with.
    ///
    /// Each axis snaps on its own to the nearest of `others` and `segments` within the
    /// threshold, and without one to the grid. A [`Guide`] leads from the point to those that it is
    /// aligned with. The start is a target only as a whole, if it is nearer than the
    /// others on both axes. A point off the grid that moves along one axis thus gets on
    /// the grid on the other axis too, unlike a rectangle in [`moved`](Snapping::moved).
    ///
    /// Points that are not finite are ignored; if `start` is one, the returned offset
    /// is zero.
    pub fn point(
        &self,
        start: Point,
        offset: Vec2,
        others: &[Point],
        segments: &[SegmentLine],
    ) -> Snap {
        let point = start + offset;
        if !point.is_finite() {
            return Snap::default();
        }
        let others = others.iter().filter(|other| other.is_finite());
        let others: Vec<Rect> = others.map(|&at| Rect::from_corners(at, at)).collect();
        let targets = |axis: Axis| {
            let targets = others.iter().map(move |other| axis.of(other.min()));
            let segments = deltas(segments, axis, offset);
            self.target(Alignments::All, &[axis.of(point)], targets, segments)
        };
        let snaps = [targets(Axis::X), targets(Axis::Y)];
        let snaps = or_start(snaps, offset);
        let [x, y] = &snaps;
        let correction = Vec2::new(x.delta, y.delta);
        let snapped = point + correction;
        let lines = [&[snapped.x][..], &[snapped.y]];
        let rect = Rect::from_corners(snapped, snapped);
        let mut guides = guides(lines, &snaps, &rect, &others);
        guides.extend(segment_guides(segments, &snaps, offset + correction));
        Snap {
            offset: correction,
            guides,
        }
    }

    /// Snaps the corner of a resized rectangle.
    ///
    /// `start` is the rectangle before the drag, `corner` the dragged corner,
    /// and `offset` the movement of the pointer. The opposite corner stays. The
    /// rules of [`moved`](Snapping::moved) apply to the two edges at the
    /// corner.
    pub fn resized(&self, start: Rect, corner: Corner, offset: Vec2, others: &[Rect]) -> Snap {
        let dragged = start.corner(corner) + offset;
        let fixed = start.corner(corner.opposite());
        let lines = [&[dragged.x][..], &[dragged.y]];
        self.snap(Alignments::All, lines, offset, others, &[], |snap| {
            Rect::from_corners(fixed, dragged + snap)
        })
    }

    /// Snaps a coordinate, such as the position of a dragged wire segment.
    ///
    /// `start` is the coordinate before the drag, and `offset` the movement of
    /// the pointer. Returns the movement to add, by the rules of
    /// [`moved`](Snapping::moved) with `others` as the alignments.
    pub fn line(&self, start: f32, offset: f32, others: &[f32]) -> f32 {
        let others = others.iter().copied();
        let none = std::iter::empty();
        let snap = self.target(Alignments::All, &[start + offset], others, none);
        let snap = snap.or_start(offset);
        if snap.delta.is_finite() {
            snap.delta
        } else {
            0.0
        }
    }

    /// `lines` are the positions that may align, per axis; the first one snaps
    /// to the grid. `apply` returns the rectangle with a correction.
    fn snap(
        &self,
        alignments: Alignments,
        lines: [&[f32]; 2],
        offset: Vec2,
        others: &[Rect],
        segments: &[SegmentLine],
        apply: impl Fn(Vec2) -> Rect,
    ) -> Snap {
        if !apply(Vec2::default()).is_finite() {
            return Snap::default();
        }
        let others: Vec<Rect> = others.iter().copied().filter(Rect::is_finite).collect();
        let snaps = [Axis::X, Axis::Y].map(|axis| {
            let targets = others.iter().flat_map(|other| axis.lines(other));
            let segments = deltas(segments, axis, offset);
            self.target(alignments, lines[axis as usize], targets, segments)
        });
        let snaps = match alignments {
            Alignments::All => {
                let [x, y] = snaps;
                [x.or_start(offset.x), y.or_start(offset.y)]
            }
            Alignments::OnGrid => or_start(snaps, offset),
        };
        let [x, y] = &snaps;
        let correction = Vec2::new(x.delta, y.delta);

        let moved = |lines: &[f32], delta: f32| -> Vec<f32> {
            lines.iter().map(|line| line + delta).collect()
        };
        let lines = [moved(lines[0], x.delta), moved(lines[1], y.delta)];
        let rect = apply(correction);
        let mut guides = guides([&lines[0], &lines[1]], &snaps, &rect, &others);
        guides.extend(segment_guides(segments, &snaps, offset + correction));
        Snap {
            offset: correction,
            guides,
        }
    }

    /// Snaps to an alignment or the grid, regardless of the start. `segments` are the
    /// movements that put a port in line with a wire segment.
    fn target(
        &self,
        alignments: Alignments,
        lines: &[f32],
        targets: impl Iterator<Item = f32>,
        segments: impl Iterator<Item = f32>,
    ) -> AxisSnap {
        let targets = targets.flat_map(|target| lines.iter().map(move |line| target - line));
        let movements = targets.chain(segments);
        let aligned = match alignments {
            Alignments::All => nearest(movements, self.threshold),
            Alignments::OnGrid => {
                let on_grid = movements.filter(|delta| self.is_on_grid(lines[0] + delta));
                nearest(on_grid, self.threshold)
            }
        };
        let target = aligned.or_else(|| self.grid_offset(lines[0]));
        AxisSnap {
            delta: target.unwrap_or(0.0),
            limit: target.map_or(self.threshold, f32::abs),
            near_others: aligned.is_some(),
        }
    }

    /// Returns the movement to the nearest grid line; `None` without a grid.
    fn grid_offset(&self, position: f32) -> Option<f32> {
        let grid = self.grid.filter(|grid| grid.is_finite() && *grid > 0.0)?;
        let offset = (position / grid).round() * grid - position;
        // The division overflows for a very small grid.
        offset.is_finite().then_some(offset)
    }

    /// Returns whether a position is on a grid line; `true` without a grid.
    fn is_on_grid(&self, position: f32) -> bool {
        let offset = self.grid_offset(position);
        offset.is_none_or(|offset| is_same(offset, 0.0, position))
    }
}

/// Alignments that a moved rectangle can take.
#[derive(Debug, Clone, Copy)]
enum Alignments {
    All,
    /// Those that leave the first line on the grid.
    OnGrid,
}

/// Correction on one axis.
struct AxisSnap {
    delta: f32,
    /// Largest distance at which the start wins.
    limit: f32,
    /// An alignment with another rectangle is within the threshold.
    near_others: bool,
}

impl AxisSnap {
    /// Returns whether the start is as near as the target. On a tie, the start wins, so
    /// that the drag changes nothing.
    fn is_at_start(&self, offset: f32) -> bool {
        offset.abs() <= self.limit
    }

    fn at_start(self, offset: f32) -> Self {
        Self {
            delta: -offset,
            ..self
        }
    }

    fn or_start(self, offset: f32) -> Self {
        if self.is_at_start(offset) {
            self.at_start(offset)
        } else {
            self
        }
    }
}

/// Goes back to the start only when it is near on both axes.
fn or_start([x, y]: [AxisSnap; 2], offset: Vec2) -> [AxisSnap; 2] {
    if x.is_at_start(offset.x) && y.is_at_start(offset.y) {
        [x.at_start(offset.x), y.at_start(offset.y)]
    } else {
        [x, y]
    }
}

/// Returns the guides at `lines`, the positions per axis of the snapped `rect` that may
/// align.
fn guides(lines: [&[f32]; 2], snaps: &[AxisSnap; 2], rect: &Rect, others: &[Rect]) -> Vec<Guide> {
    let axes = [Axis::X, Axis::Y].into_iter().zip(lines).zip(snaps);
    axes.filter(|(_, snap)| snap.near_others)
        .flat_map(|((axis, lines), _)| lines.iter().map(move |&line| (axis, line)))
        .filter_map(|(axis, line)| axis.guide(line, rect, others))
        .collect()
}

/// Axis of the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Axis {
    /// Horizontal, from left to right.
    X,
    /// Vertical, from top to bottom.
    Y,
}

impl Axis {
    pub(crate) const fn other(self) -> Axis {
        match self {
            Axis::X => Axis::Y,
            Axis::Y => Axis::X,
        }
    }

    pub(crate) const fn of(self, point: Point) -> f32 {
        match self {
            Axis::X => point.x,
            Axis::Y => point.y,
        }
    }

    fn lines(self, rect: &Rect) -> [f32; 3] {
        [rect.min(), rect.center(), rect.max()].map(|point| self.of(point))
    }

    /// Returns the guide at `line`; `None` if no other rectangle is aligned
    /// with it.
    fn guide(self, line: f32, rect: &Rect, others: &[Rect]) -> Option<Guide> {
        let same = |other: f32| is_same(other, line, line);
        let across = self.other();
        let mut aligned = others
            .iter()
            .filter(|other| self.lines(other).into_iter().any(same))
            .peekable();
        aligned.peek()?;
        let (from, to) =
            aligned
                .chain([rect])
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(from, to), rect| {
                    (
                        from.min(across.of(rect.min())),
                        to.max(across.of(rect.max())),
                    )
                });
        Some(match self {
            Axis::X => Guide {
                from: Point::new(line, from),
                to: Point::new(line, to),
            },
            Axis::Y => Guide {
                from: Point::new(from, line),
                to: Point::new(to, line),
            },
        })
    }
}

/// Returns the movements along `axis` that put a port in line after `offset`.
fn deltas(segments: &[SegmentLine], axis: Axis, offset: Vec2) -> impl Iterator<Item = f32> {
    let segments = segments.iter().filter(move |line| line.axis == axis);
    segments.map(move |line| line.delta(offset))
}

/// Returns the guides along the segments that are in line after `offset`.
fn segment_guides(
    segments: &[SegmentLine],
    snaps: &[AxisSnap; 2],
    offset: Vec2,
) -> impl Iterator<Item = Guide> {
    let segments = segments.iter().filter(move |line| {
        let near = snaps[line.axis as usize].near_others;
        near && is_same(line.delta(offset), 0.0, line.axis.of(line.end))
    });
    segments.map(move |line| line.guide(offset))
}

/// Returns whether two positions of about the size `size` are the same. An offset
/// rounds, so aligned positions differ in the last digits.
fn is_same(a: f32, b: f32, size: f32) -> bool {
    (a - b).abs() <= size.abs().max(1.0) * 1e-5
}

/// Returns the smallest of `movements`; `None` if all are longer than `threshold`. The
/// first of equally small movements wins.
fn nearest(movements: impl Iterator<Item = f32>, threshold: f32) -> Option<f32> {
    movements
        .filter(|delta| delta.abs() <= threshold)
        .min_by(|a, b| a.abs().total_cmp(&b.abs()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::rect;

    const GRID: Snapping = Snapping {
        grid: Some(10.0),
        threshold: 4.0,
    };
    const FREE: Snapping = Snapping {
        grid: None,
        threshold: 4.0,
    };

    fn guide(from: (f32, f32), to: (f32, f32)) -> Guide {
        Guide {
            from: Point::new(from.0, from.1),
            to: Point::new(to.0, to.1),
        }
    }

    /// Snaps `rect` after a drag from a place far away.
    fn moved(snapping: &Snapping, rect: Rect, others: &[Rect]) -> Snap {
        let offset = Vec2::new(1000.0, 1000.0);
        snapping.moved(rect.translated(offset * -1.0), offset, others, &[])
    }

    /// Snaps `rect` after a drag of `corner` over a long distance.
    fn resized(snapping: &Snapping, rect: Rect, corner: Corner, others: &[Rect]) -> Snap {
        let fixed = rect.corner(corner.opposite());
        let dragged = rect.corner(corner);
        let start = Rect::from_corners(fixed, fixed + (dragged - fixed) * 32.0);
        snapping.resized(start, corner, dragged - start.corner(corner), others)
    }

    fn at(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn a_corner_on_the_grid_aligns_only_where_it_stays_there() {
        let on_grid = |rect: Rect, others: &[Rect]| {
            let offset = Vec2::new(1000.0, 1000.0);
            GRID.moved_on_grid(rect.translated(offset * -1.0), offset, others, &[])
        };
        // The neighbour is beside the grid on both axes.
        let beside = [rect(203.0, 7.0, 40.0, 40.0)];
        let note = rect(202.0, 104.0, 47.0, 23.0);
        assert_eq!(moved(&GRID, note, &beside).offset.x, 1.0);
        let snap = on_grid(note, &beside);
        assert_eq!(snap.offset, Vec2::new(-2.0, -4.0));
        assert!(snap.guides.is_empty());

        // The right edges of the two are in line with the corner at 196, beside the grid.
        let above = [rect(203.0, 0.0, 40.0, 40.0), rect(200.0, 50.0, 60.0, 20.0)];
        let note = rect(197.0, 104.0, 47.0, 23.0);
        assert_eq!(moved(&GRID, note, &above[..1]).offset.x, -1.0);
        // The left edge of the second one is on the grid, and has a guide.
        let snap = on_grid(note, &above);
        assert_eq!(snap.offset, Vec2::new(3.0, -4.0));
        assert_eq!(snap.guides, [guide((200.0, 50.0), (200.0, 123.0))]);

        // Without a grid, every alignment counts.
        let free = FREE.moved_on_grid(note, Vec2::new(50.0, 50.0), &[], &[]);
        assert_eq!(free, Snap::default());
        let offset = Vec2::new(1000.0, 1000.0);
        let start = note.translated(offset * -1.0);
        let free = FREE.moved_on_grid(start, offset, &above[..1], &[]);
        assert_eq!(free, FREE.moved(start, offset, &above[..1], &[]));
    }

    #[test]
    fn a_corner_beside_the_grid_gets_on_it_or_stays_as_a_whole() {
        let start = rect(3.0, 4.0, 47.0, 23.0);
        let end = |x, y| {
            let offset = Vec2::new(x, y);
            let snap = GRID.moved_on_grid(start, offset, &[], &[]);
            start.translated(offset + snap.offset).min()
        };
        assert_eq!(end(30.0, 0.0), at(30.0, 0.0));
        assert_eq!(end(1.0, 1.0), start.min());
    }

    #[test]
    fn a_point_snaps_to_points_and_then_to_the_grid() {
        let others = [at(100.0, 13.0), at(f32::NAN, 41.0)];
        let snap = GRID.point(at(0.0, 0.0), Vec2::new(52.0, 11.0), &others, &[]);
        // The grid line at 10 is nearer than the other point.
        assert_eq!(snap.offset, Vec2::new(-2.0, 2.0));
        assert_eq!(snap.guides, [guide((50.0, 13.0), (100.0, 13.0))]);

        let snap = GRID.point(at(0.0, 0.0), Vec2::new(52.0, 41.0), &others, &[]);
        assert_eq!(snap.offset, Vec2::new(-2.0, -1.0));
        assert!(snap.guides.is_empty());
        let free = FREE.point(at(0.0, 0.0), Vec2::new(52.0, 41.0), &others, &[]);
        assert_eq!(free, Snap::default());
        let lost = GRID.point(at(f32::NAN, 0.0), Vec2::new(52.0, 41.0), &others, &[]);
        assert_eq!(lost, Snap::default());
    }

    #[test]
    fn the_start_of_a_point_counts_only_as_a_whole() {
        let start = at(20.0, 6.0);
        let moved = |x, y| {
            let offset = Vec2::new(x, y);
            offset + GRID.point(start, offset, &[], &[]).offset
        };
        assert_eq!(moved(3.0, 1.0), Vec2::default());
        // Along one axis, the point gets on the grid on the other one too.
        assert_eq!(moved(9.0, 0.0), Vec2::new(10.0, 4.0));
        assert_eq!(moved(0.0, 3.0), Vec2::new(0.0, 4.0));
    }

    #[test]
    fn free_position_snaps_to_the_grid() {
        let snap = moved(&GRID, rect(12.0, 28.0, 33.0, 17.0), &[]);
        assert_eq!(snap.offset, Vec2::new(-2.0, 2.0));
        assert!(snap.guides.is_empty());
        assert_eq!(
            moved(&FREE, rect(12.0, 28.0, 33.0, 17.0), &[]),
            Snap::default()
        );
    }

    #[test]
    fn alignment_wins_over_the_grid() {
        let others = [rect(13.0, 100.0, 60.0, 20.0)];
        let snap = moved(&GRID, rect(11.0, 28.0, 34.0, 17.0), &others);
        // The left edges align at 13, although the grid line at 10 is nearer.
        assert_eq!(snap.offset, Vec2::new(2.0, 2.0));
        assert_eq!(snap.guides, [guide((13.0, 30.0), (13.0, 120.0))]);
    }

    #[test]
    fn centres_align() {
        let others = [rect(0.0, 0.0, 40.0, 40.0)];
        let snap = moved(&FREE, rect(100.0, 13.0, 40.0, 10.0), &others);
        assert_eq!(snap.offset, Vec2::new(0.0, 2.0));
        assert_eq!(snap.guides, [guide((0.0, 20.0), (140.0, 20.0))]);
    }

    #[test]
    fn nearest_alignment_wins_and_every_aligned_line_has_a_guide() {
        let others = [
            rect(0.0, 0.0, 40.0, 20.0),
            rect(200.0, 3.0, 40.0, 20.0),
            rect(300.0, 0.0, 40.0, 20.0),
        ];
        let snap = moved(&FREE, rect(100.0, 1.0, 40.0, 20.0), &others);
        assert_eq!(snap.offset, Vec2::new(0.0, -1.0));
        let lines = [0.0, 10.0, 20.0].map(|y| guide((0.0, y), (340.0, y)));
        assert_eq!(snap.guides, lines);
    }

    #[test]
    fn threshold_limits_alignment() {
        let others = [rect(0.0, 0.0, 40.0, 40.0)];
        let at = |y| moved(&FREE, rect(100.0, y, 7.0, 7.0), &others).offset.y;
        assert_eq!(at(44.0), -4.0);
        assert_eq!(at(44.5), 0.0);
    }

    #[test]
    fn resize_moves_the_dragged_corner_only() {
        let others = [rect(0.0, 100.0, 63.0, 20.0)];
        let resized_rect = rect(0.0, 0.0, 61.0, 47.0);
        let snap = resized(&GRID, resized_rect, Corner::BottomRight, &others);
        assert_eq!(snap.offset, Vec2::new(2.0, 3.0));
        assert_eq!(snap.guides, [guide((63.0, 0.0), (63.0, 120.0))]);
        // The left edge is aligned with the other block and not dragged.
        let snap = resized(&FREE, rect(0.0, 0.0, 50.0, 47.0), Corner::TopRight, &others);
        assert_eq!(snap, Snap::default());
    }

    #[test]
    fn start_is_a_target() {
        // Off the grid and away from other blocks.
        let start = rect(13.0, 28.0, 34.0, 17.0);
        let total = |x: f32, y: f32| {
            let offset = Vec2::new(x, y);
            offset + GRID.moved(start, offset, &[], &[]).offset
        };
        assert_eq!(total(0.0, 0.0), Vec2::new(0.0, 0.0));
        assert_eq!(total(41.0, 0.5), Vec2::new(37.0, 0.0));
        assert_eq!(total(-2.0, 2.0), Vec2::new(-3.0, 2.0));
        let corner = GRID.resized(start, Corner::TopRight, Vec2::new(5.0, 1.0), &[]);
        assert_eq!(corner.offset, Vec2::new(-2.0, -1.0));

        // Another block is 1 further, so the nearer of the two wins.
        let others = [rect(14.0, 100.0, 60.0, 20.0)];
        let x = |x| x + GRID.moved(start, Vec2::new(x, 0.0), &others, &[]).offset.x;
        assert_eq!(x(0.25), 0.0);
        assert_eq!(x(0.75), 1.0);
    }

    #[test]
    fn lines_snap_to_start_others_and_grid() {
        let to = |offset: f32| 13.0 + offset + GRID.line(13.0, offset, &[31.0]);
        assert_eq!(to(1.0), 13.0);
        assert_eq!(to(6.0), 20.0);
        assert_eq!(to(15.0), 31.0);
        assert_eq!(to(30.0), 40.0);
        assert_eq!(FREE.line(13.0, 6.0, &[31.0]), 0.0);
        assert_eq!(GRID.line(13.0, f32::NAN, &[31.0]), 0.0);
    }

    #[test]
    fn non_finite_input_has_no_effect() {
        let nan = rect(f32::NAN, 0.0, f32::NAN, 1.0);
        let block = rect(1.0, 1.0, 5.0, 5.0);
        assert_eq!(moved(&GRID, nan, &[block]), Snap::default());
        assert_eq!(moved(&FREE, block, &[nan]), Snap::default());
        for value in [0.0, -1.0, f32::NAN, f32::INFINITY, f32::MIN_POSITIVE] {
            let snapping = Snapping {
                grid: Some(value),
                threshold: f32::NAN,
            };
            assert_eq!(moved(&snapping, block, &[block]), Snap::default());
        }
    }
}
