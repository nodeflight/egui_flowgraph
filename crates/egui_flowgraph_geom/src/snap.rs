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
    /// are the blocks that do not move.
    ///
    /// Each axis snaps on its own. The edges and the centre of the rectangle
    /// align with the edges and centres of `others`, and the nearest alignment
    /// within the threshold wins. Without one, the top left corner snaps to the
    /// grid. The start is a target as well if it is nearer than the alignment
    /// or the grid line, so a block off the grid can move along one axis and
    /// return to its place.
    ///
    /// Rectangles that are not finite are ignored; if `start` is one, the
    /// returned offset is zero.
    pub fn moved(&self, start: Rect, offset: Vec2, others: &[Rect]) -> Snap {
        let rect = start.translated(offset);
        let (min, center, max) = (rect.min(), rect.center(), rect.max());
        self.snap(
            [&[min.x, center.x, max.x], &[min.y, center.y, max.y]],
            offset,
            others,
            |snap| rect.translated(snap),
        )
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
        self.snap([&[dragged.x], &[dragged.y]], offset, others, |snap| {
            Rect::from_corners(fixed, dragged + snap)
        })
    }

    /// Snaps a coordinate, such as the position of a dragged wire segment.
    ///
    /// `start` is the coordinate before the drag, and `offset` the movement of
    /// the pointer. Returns the movement to add, by the rules of
    /// [`moved`](Snapping::moved) with `others` as the alignments.
    pub fn line(&self, start: f32, offset: f32, others: &[f32]) -> f32 {
        let snap = self.snap_axis(&[start + offset], offset, others.iter().copied());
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
        lines: [&[f32]; 2],
        offset: Vec2,
        others: &[Rect],
        apply: impl Fn(Vec2) -> Rect,
    ) -> Snap {
        if !apply(Vec2::default()).is_finite() {
            return Snap::default();
        }
        let others: Vec<Rect> = others.iter().copied().filter(Rect::is_finite).collect();
        let [x, y] = [(Axis::X, offset.x), (Axis::Y, offset.y)].map(|(axis, offset)| {
            let targets = others.iter().flat_map(|other| axis.lines(other));
            self.snap_axis(lines[axis as usize], offset, targets)
        });
        let correction = Vec2::new(x.delta, y.delta);

        let snapped = apply(correction);
        let mut guides = vec![];
        for (axis, snap) in [(Axis::X, x), (Axis::Y, y)] {
            if snap.near_others {
                for line in lines[axis as usize] {
                    guides.extend(axis.guide(line + snap.delta, &snapped, &others));
                }
            }
        }
        Snap {
            offset: correction,
            guides,
        }
    }

    fn snap_axis(
        &self,
        lines: &[f32],
        offset: f32,
        targets: impl Iterator<Item = f32>,
    ) -> AxisSnap {
        let aligned = nearest(lines, targets, self.threshold);
        let target = aligned.or_else(|| self.grid_offset(lines[0]));
        let limit = target.map_or(self.threshold, f32::abs);
        let to_start = -offset;
        let delta = match target {
            // On a tie, the start wins, so that the drag changes nothing.
            _ if to_start.abs() <= limit => to_start,
            Some(delta) => delta,
            None => 0.0,
        };
        AxisSnap {
            delta,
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
}

/// Correction on one axis.
struct AxisSnap {
    delta: f32,
    /// An alignment with another rectangle is within the threshold.
    near_others: bool,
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
        // The offset rounds, so aligned positions differ in the last digits.
        let same = |other: f32| (other - line).abs() <= line.abs().max(1.0) * 1e-5;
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

/// Returns the smallest movement that puts one of `lines` on one of `targets`;
/// `None` if all are further away than `threshold`. The first of equally small
/// movements wins.
fn nearest(lines: &[f32], targets: impl Iterator<Item = f32>, threshold: f32) -> Option<f32> {
    targets
        .flat_map(|target| lines.iter().map(move |line| target - line))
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
        snapping.moved(rect.translated(offset * -1.0), offset, others)
    }

    /// Snaps `rect` after a drag of `corner` over a long distance.
    fn resized(snapping: &Snapping, rect: Rect, corner: Corner, others: &[Rect]) -> Snap {
        let fixed = rect.corner(corner.opposite());
        let dragged = rect.corner(corner);
        let start = Rect::from_corners(fixed, fixed + (dragged - fixed) * 32.0);
        snapping.resized(start, corner, dragged - start.corner(corner), others)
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
            offset + GRID.moved(start, offset, &[]).offset
        };
        assert_eq!(total(0.0, 0.0), Vec2::new(0.0, 0.0));
        assert_eq!(total(41.0, 0.5), Vec2::new(37.0, 0.0));
        assert_eq!(total(-2.0, 2.0), Vec2::new(-3.0, 2.0));
        let corner = GRID.resized(start, Corner::TopRight, Vec2::new(5.0, 1.0), &[]);
        assert_eq!(corner.offset, Vec2::new(-2.0, -1.0));

        // Another block is 1 further, so the nearer of the two wins.
        let others = [rect(14.0, 100.0, 60.0, 20.0)];
        let x = |x| x + GRID.moved(start, Vec2::new(x, 0.0), &others).offset.x;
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
