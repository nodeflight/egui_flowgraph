//! Resolved orthogonal wire geometry, manual bends and segment dragging.

use crate::{Anchor, Bends, Point, Side, router};

/// Orthogonal line of a wire from its output to its input.
///
/// Every path has these properties:
///
/// - All points are finite. There are at least two.
/// - Horizontal and vertical segments alternate, and none has length zero.
/// - The first segment leaves the source along its normal, and the last one
///   enters the target against its normal.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    points: Vec<Point>,
}

/// Point on a [`Path`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathPoint {
    /// Position on the canvas.
    pub position: Point,
    /// Direction in which the wire runs at the point.
    pub direction: Side,
}

impl Path {
    /// Connects two ports through `corners`, ordered from source to target.
    ///
    /// The corners stay where they are and the end segments stretch to reach
    /// them. A corner is added wherever two successive points are not aligned,
    /// and wherever the wire otherwise does not follow the normal of a port.
    /// `stub` is the length of the segments added for the latter; a value that
    /// is not positive and finite counts as `1.0`.
    ///
    /// Duplicate corners, corners on a straight line, and sections that the
    /// wire would retrace are removed. Corners that are not finite are ignored.
    /// If no wire along the normals passes through the corners, the result
    /// ignores them and has as few bends as possible.
    ///
    /// Returns `None` if a port position is not finite, or so large that `f32`
    /// cannot represent the added segments.
    pub fn through(source: Anchor, target: Anchor, corners: &[Point], stub: f32) -> Option<Self> {
        if !source.position.is_finite() || !target.position.is_finite() {
            return None;
        }
        let stub = positive_stub(stub);
        Self::checked(source, target, connect(source, target, corners, stub))
            .or_else(|| Self::checked(source, target, router::direct(source, target, stub)))
    }

    /// Creates a path from complete points; `None` if they violate a property
    /// of the type.
    fn checked(source: Anchor, target: Anchor, points: Vec<Point>) -> Option<Self> {
        let path = Self { points };
        let ends = path.points.first() == Some(&source.position)
            && path.points.last() == Some(&target.position);
        let finite = path.points.iter().all(|point| point.is_finite());
        let sides: Option<Vec<Side>> = path.segments().map(|(a, b)| direction(a, b)).collect();
        let sides = sides?;
        let alternate = sides
            .windows(2)
            .all(|pair| is_horizontal(pair[0]) != is_horizontal(pair[1]));
        let normals =
            sides.first() == Some(&source.side) && sides.last() == Some(&target.side.opposite());
        (ends && finite && alternate && normals).then_some(path)
    }

    /// Returns the path moved to ports that both took the same step; `None` if
    /// rounding breaks a property of the type.
    pub(crate) fn translated(&self, source: Anchor, target: Anchor) -> Option<Self> {
        // A coordinate shared with a port takes that of the new port, so that
        // rounding does not bend the end segments.
        let ends = [
            (self.source().position, source.position),
            (self.target().position, target.position),
        ];
        let moved = |at: f32, axis: fn(Point) -> f32| {
            let same = ends.iter().find(|(old, _)| axis(*old) == at);
            same.map_or_else(
                || at + (axis(source.position) - axis(ends[0].0)),
                |(_, new)| axis(*new),
            )
        };
        let points = self.points.iter();
        let points = points.map(|p| Point::new(moved(p.x, |p| p.x), moved(p.y, |p| p.y)));
        Self::checked(source, target, points.collect())
    }

    /// Returns all points, from the output to the input.
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// Returns the points between the ends.
    pub fn corners(&self) -> &[Point] {
        &self.points[1..self.points.len() - 1]
    }

    /// Returns the start and end of each segment, from the output to the
    /// input.
    pub fn segments(&self) -> impl Iterator<Item = (Point, Point)> {
        self.points.windows(2).map(|pair| (pair[0], pair[1]))
    }

    /// Returns the index in [`segments`](Path::segments) of the segment nearest
    /// to `point`, and its distance. The first of equally near segments wins.
    pub fn nearest_segment(&self, point: Point) -> (usize, f32) {
        let distances = self.segments().map(|(a, b)| segment_distance(point, a, b));
        distances
            .enumerate()
            .min_by(|(_, a), (_, b)| a.total_cmp(b))
            .expect("a path has at least one segment")
    }

    /// Returns the length along all segments.
    pub fn length(&self) -> f32 {
        self.segments().map(|(a, b)| segment_length(a, b)).sum()
    }

    /// Returns the point at `distance` along the path, measured from the
    /// output.
    ///
    /// Distances beyond an end give that end, and NaN gives the output.
    /// Decorations near the input subtract from [`length`](Path::length).
    pub fn point_at(&self, distance: f32) -> PathPoint {
        let mut rest = distance.max(0.0);
        let last = self.points.len() - 2;
        for (i, (a, b)) in self.segments().enumerate() {
            let length = segment_length(a, b);
            if rest <= length || i == last {
                let direction = towards(a, b);
                return PathPoint {
                    position: if rest < length {
                        a + direction.normal() * rest
                    } else {
                        b
                    },
                    direction,
                };
            }
            rest -= length;
        }
        unreachable!("a path has at least one segment")
    }

    /// Returns the position and side of the output.
    pub fn source(&self) -> Anchor {
        Anchor {
            position: self.points[0],
            side: towards(self.points[0], self.points[1]),
        }
    }

    /// Returns the position and side of the input.
    pub fn target(&self) -> Anchor {
        let end = self.points.len() - 1;
        Anchor {
            position: self.points[end],
            side: towards(self.points[end], self.points[end - 1]),
        }
    }

    /// Returns the bends to store for a manual route with this geometry.
    ///
    /// [`Path::through`] with these bends and unchanged ports returns the same
    /// path. A straight wire has no corners, so its centre is returned: an
    /// empty list means an automatic route.
    pub fn to_bends(&self) -> Bends<'static> {
        let corners = match self.corners() {
            [] => vec![midpoint(self.points[0], self.points[1])],
            corners => corners.to_vec(),
        };
        Bends::new(corners).expect("the list has at least one point")
    }

    /// Moves a segment sideways and returns the new path.
    ///
    /// `segment` is an index into [`segments`](Path::segments), and `to` the
    /// new `y` of a horizontal segment or the new `x` of a vertical one. The
    /// ends stay on the ports: when the first or last segment moves, a piece of
    /// up to `stub` stays at the port and two corners are added.
    ///
    /// A drag applies the total movement to the path from before the drag, and
    /// stores [`to_bends`](Path::to_bends) on release. The routed wire then
    /// equals the last preview.
    ///
    /// Returns `None` if the segment does not exist or `to` is not usable as a
    /// coordinate.
    pub fn drag_segment(&self, segment: usize, to: f32, stub: f32) -> Option<Self> {
        let (a, b) = self.segments().nth(segment)?;
        if !to.is_finite() {
            return None;
        }
        let horizontal = a.y == b.y;
        let moved = |point: Point| {
            if horizontal {
                Point::new(point.x, to)
            } else {
                Point::new(to, point.y)
            }
        };
        let first = segment == 0;
        let last = segment + 2 == self.points.len();
        let along = towards(a, b).normal();
        let length = segment_length(a, b);
        // A single segment keeps a piece at both ends and a part that moves.
        let kept = positive_stub(stub).min(length / if first && last { 3.0 } else { 2.0 });

        let mut corners = Vec::with_capacity(self.points.len() + 2);
        if first {
            let corner = a + along * kept;
            corners.extend([corner, moved(corner)]);
        } else {
            corners.extend_from_slice(&self.points[1..segment]);
            corners.push(moved(a));
        }
        if last {
            let corner = b + along * -kept;
            corners.extend([moved(corner), corner]);
        } else {
            corners.push(moved(b));
            corners.extend_from_slice(&self.points[segment + 2..self.points.len() - 1]);
        }
        Self::through(self.source(), self.target(), &corners, stub)
    }
}

/// Replaces lengths that cannot move a point.
pub(crate) fn positive_stub(stub: f32) -> f32 {
    if stub.is_finite() && stub > 0.0 {
        stub
    } else {
        1.0
    }
}

/// Returns the direction of an axis-parallel segment; `None` if it is slanted
/// or has no length.
pub(crate) fn direction(from: Point, to: Point) -> Option<Side> {
    match (to.x == from.x, to.y == from.y) {
        (false, true) => Some(if to.x > from.x {
            Side::Right
        } else {
            Side::Left
        }),
        (true, false) => Some(if to.y > from.y {
            Side::Bottom
        } else {
            Side::Top
        }),
        (true, true) | (false, false) => None,
    }
}

fn towards(from: Point, to: Point) -> Side {
    direction(from, to).expect("path segments are axis-parallel and have a length")
}

fn segment_length(a: Point, b: Point) -> f32 {
    (b.x - a.x).abs() + (b.y - a.y).abs()
}

/// Returns the distance from `point` to an axis-parallel segment.
pub(crate) fn segment_distance(point: Point, a: Point, b: Point) -> f32 {
    // The nearest point is found per axis.
    let nearest = Point::new(
        point.x.clamp(a.x.min(b.x), a.x.max(b.x)),
        point.y.clamp(a.y.min(b.y), a.y.max(b.y)),
    );
    (nearest.x - point.x).hypot(nearest.y - point.y)
}

pub(crate) const fn is_horizontal(side: Side) -> bool {
    matches!(side, Side::Left | Side::Right)
}

/// Halves before adding, so that large coordinates do not overflow.
pub(crate) fn midpoint(a: Point, b: Point) -> Point {
    Point::new(a.x * 0.5 + b.x * 0.5, a.y * 0.5 + b.y * 0.5)
}

/// Appends a point and removes duplicates, straight corners and retraced
/// sections at the end of the line.
pub(crate) fn push_simplified(points: &mut Vec<Point>, point: Point) {
    loop {
        match points[..] {
            [.., last] if last == point => return,
            [.., a, b] if (a.x == b.x && b.x == point.x) || (a.y == b.y && b.y == point.y) => {
                points.pop();
            }
            _ => {
                points.push(point);
                return;
            }
        }
    }
}

fn connect(source: Anchor, target: Anchor, corners: &[Point], stub: f32) -> Vec<Point> {
    let mut corners: Vec<Point> = corners.iter().copied().filter(|c| c.is_finite()).collect();
    // A corner on the port itself carries no direction.
    let leading = corners
        .iter()
        .take_while(|&&c| c == source.position)
        .count();
    corners.drain(..leading);
    while corners.last() == Some(&target.position) {
        corners.pop();
    }

    let mut points = vec![source.position];
    let mut add = |point: Point| {
        let last = points[points.len() - 1];
        if last.x != point.x && last.y != point.y {
            push_simplified(&mut points, Point::new(point.x, last.y));
        }
        push_simplified(&mut points, point);
    };
    if let (Some(&first), Some(&last)) = (corners.first(), corners.last()) {
        let after_first = corners.get(1).copied().unwrap_or(target.position);
        let before_last = match corners[..] {
            [.., before, _] => before,
            _ => source.position,
        };
        let start = approach(source, first, after_first, stub);
        let end = approach(target, last, before_last, stub);
        start.into_iter().for_each(&mut add);
        corners.iter().copied().for_each(&mut add);
        end.into_iter().rev().for_each(&mut add);
    }
    add(target.position);
    points
}

/// Returns the corners between a port and the nearest corner of the user, from
/// the port outwards. `beyond` is the point after `corner`.
fn approach(port: Anchor, corner: Point, beyond: Point, stub: f32) -> Vec<Point> {
    // Solved for a port that faces right, with the axes swapped for the others.
    let horizontal = is_horizontal(port.side);
    let swap = |p: Point| if horizontal { p } else { Point::new(p.y, p.x) };
    let (from, to, beyond) = (swap(port.position), swap(corner), swap(beyond));
    let normal = port.normal();
    let sign = normal.x + normal.y;

    let corners = if (to.x - from.x) * sign > 0.0 {
        vec![Point::new(to.x, from.y)]
    } else {
        let out = from.x + stub * sign;
        if to.y == from.y {
            // The wire has to turn around. It does so on the side away from
            // its continuation, so that it does not retrace itself.
            let side = if beyond.y > to.y { -stub } else { stub };
            let y = from.y + side;
            vec![
                Point::new(out, from.y),
                Point::new(out, y),
                Point::new(to.x, y),
            ]
        } else {
            vec![Point::new(out, from.y), Point::new(out, to.y)]
        }
    };
    corners.into_iter().map(swap).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Rng, anchor, assert_path, points};

    #[test]
    fn nearest_segment_is_found() {
        let (from, to) = (
            anchor(0.0, 0.0, Side::Right),
            anchor(90.0, 60.0, Side::Left),
        );
        let path = Path::through(from, to, &points(&[(40.0, 0.0), (40.0, 60.0)]), 16.0).unwrap();
        let nearest = |x, y| path.nearest_segment(Point::new(x, y));
        assert_eq!(nearest(20.0, 5.0), (0, 5.0));
        assert_eq!(nearest(43.0, 30.0), (1, 3.0));
        assert_eq!(nearest(93.0, 64.0), (2, 5.0));
        assert_eq!(nearest(40.0, 0.0), (0, 0.0));
    }

    const STUB: f32 = 16.0;

    fn through(source: Anchor, target: Anchor, corners: &[(f32, f32)]) -> Path {
        let path = Path::through(source, target, &points(corners), STUB).unwrap();
        assert_path(&path, source, target);
        path
    }

    #[test]
    fn valid_corners_are_kept() {
        let (s, t) = (
            anchor(0.0, 0.0, Side::Right),
            anchor(100.0, 40.0, Side::Left),
        );
        let path = through(s, t, &[(50.0, 0.0), (50.0, 40.0)]);
        assert_eq!(
            path.points(),
            points(&[(0.0, 0.0), (50.0, 0.0), (50.0, 40.0), (100.0, 40.0)])
        );
        assert_eq!(path.source(), s);
        assert_eq!(path.target(), t);
    }

    #[test]
    fn point_at_follows_the_segments() {
        let (s, t) = (
            anchor(0.0, 0.0, Side::Right),
            anchor(100.0, 40.0, Side::Left),
        );
        let path = through(s, t, &[(50.0, 0.0), (50.0, 40.0)]);
        assert_eq!(path.length(), 140.0);
        for (distance, x, y, direction) in [
            (-5.0, 0.0, 0.0, Side::Right),
            (f32::NAN, 0.0, 0.0, Side::Right),
            (20.0, 20.0, 0.0, Side::Right),
            (60.0, 50.0, 10.0, Side::Bottom),
            (path.length() - 10.0, 90.0, 40.0, Side::Right),
            (f32::INFINITY, 100.0, 40.0, Side::Right),
        ] {
            let expected = PathPoint {
                position: Point::new(x, y),
                direction,
            };
            assert_eq!(path.point_at(distance), expected, "{distance}");
        }
    }

    #[test]
    fn end_segment_stretches_when_a_port_moves() {
        let t = anchor(100.0, 40.0, Side::Left);
        let bends = [(50.0, 0.0), (50.0, 40.0)];
        for y in [-30.0, 20.0, 90.0] {
            let path = through(anchor(0.0, y, Side::Right), t, &bends);
            assert_eq!(
                path.points(),
                points(&[(0.0, y), (50.0, y), (50.0, 40.0), (100.0, 40.0)])
            );
        }
    }

    #[test]
    fn corner_is_added_when_the_wire_turns_after_the_first_bend() {
        let path = through(
            anchor(0.0, 20.0, Side::Right),
            anchor(100.0, 0.0, Side::Left),
            &[(50.0, 0.0)],
        );
        assert_eq!(
            path.points(),
            points(&[(0.0, 20.0), (50.0, 20.0), (50.0, 0.0), (100.0, 0.0)])
        );
    }

    #[test]
    fn port_beyond_its_bend_keeps_a_stub() {
        let t = anchor(100.0, 40.0, Side::Left);
        let bends = [(50.0, 0.0), (50.0, 40.0)];
        // Aligned with the bend: the wire turns around above it.
        let path = through(anchor(60.0, 0.0, Side::Right), t, &bends);
        assert_eq!(
            path.points(),
            points(&[
                (60.0, 0.0),
                (76.0, 0.0),
                (76.0, -16.0),
                (50.0, -16.0),
                (50.0, 40.0),
                (100.0, 40.0)
            ])
        );
        let path = through(anchor(60.0, 10.0, Side::Right), t, &bends);
        assert_eq!(path.points()[1], Point::new(76.0, 10.0));
        assert_eq!(path.points()[2], Point::new(76.0, 0.0));
    }

    #[test]
    fn unaligned_duplicate_and_non_finite_corners_are_repaired() {
        let path = through(
            anchor(0.0, 0.0, Side::Right),
            anchor(100.0, 40.0, Side::Left),
            &[
                (20.0, 0.0),
                (20.0, 0.0),
                (f32::NAN, 5.0),
                (60.0, 80.0),
                (f32::INFINITY, 0.0),
            ],
        );
        assert_eq!(
            path.points(),
            points(&[(0.0, 0.0), (60.0, 0.0), (60.0, 40.0), (100.0, 40.0)])
        );
    }

    #[test]
    fn unusable_ports_have_no_path() {
        let ok = anchor(0.0, 0.0, Side::Right);
        for x in [f32::NAN, f32::INFINITY, 1e30, f32::MAX] {
            let bad = anchor(x, 0.0, Side::Right);
            assert_eq!(Path::through(bad, ok, &[], STUB), None);
            assert_eq!(Path::through(ok, bad, &points(&[(1.0, 1.0)]), STUB), None);
        }
        for stub in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(Path::through(ok, ok, &[], stub).is_some());
        }
    }

    #[test]
    fn random_corners_give_valid_paths() {
        let mut rng = Rng::new(1);
        for _ in 0..20_000 {
            // A coarse grid provokes aligned and coinciding points.
            let (s, t) = (rng.anchor(6), rng.anchor(6));
            let corners: Vec<Point> = (0..rng.below(6)).map(|_| rng.point(6)).collect();
            let path = Path::through(s, t, &corners, STUB).unwrap();
            assert_path(&path, s, t);
            let stored = path.to_bends();
            assert_eq!(Path::through(s, t, stored.points(), STUB), Some(path));
        }
    }

    #[test]
    fn inner_segment_moves_with_its_corners() {
        let path = through(
            anchor(0.0, 0.0, Side::Right),
            anchor(100.0, 40.0, Side::Left),
            &[(50.0, 0.0), (50.0, 40.0)],
        );
        let dragged = path.drag_segment(1, 70.0, STUB).unwrap();
        assert_eq!(dragged.corners(), points(&[(70.0, 0.0), (70.0, 40.0)]));
        assert_eq!(path.drag_segment(1, 50.0, STUB), Some(path.clone()));
        assert_eq!(path.drag_segment(3, 50.0, STUB), None);
        assert_eq!(path.drag_segment(1, f32::NAN, STUB), None);
    }

    #[test]
    fn end_segments_keep_a_stub_at_the_port() {
        let (s, t) = (anchor(0.0, 0.0, Side::Right), anchor(90.0, 0.0, Side::Left));
        let straight = through(s, t, &[]);
        assert_eq!(
            straight.drag_segment(0, 30.0, STUB).unwrap().corners(),
            points(&[(16.0, 0.0), (16.0, 30.0), (74.0, 30.0), (74.0, 0.0)])
        );
        let bent = through(s, anchor(90.0, 40.0, Side::Left), &[(20.0, 0.0)]);
        // The first segment is 20 long, so half of it stays.
        assert_eq!(
            bent.drag_segment(0, -30.0, STUB).unwrap().corners(),
            points(&[(10.0, 0.0), (10.0, -30.0), (20.0, -30.0), (20.0, 40.0)])
        );
        assert_eq!(
            bent.drag_segment(2, 60.0, STUB).unwrap().corners(),
            points(&[(20.0, 0.0), (20.0, 60.0), (74.0, 60.0), (74.0, 40.0)])
        );
    }

    #[test]
    fn straightened_wire_stores_a_bend() {
        let (s, t) = (
            anchor(0.0, 0.0, Side::Right),
            anchor(100.0, 0.0, Side::Left),
        );
        let detour = through(
            s,
            t,
            &[(20.0, 0.0), (20.0, 50.0), (80.0, 50.0), (80.0, 0.0)],
        );
        let straight = detour.drag_segment(2, 0.0, STUB).unwrap();
        assert!(straight.corners().is_empty());
        assert_eq!(straight.to_bends().points(), points(&[(50.0, 0.0)]));
    }

    #[test]
    fn random_drags_survive_storing_the_bends() {
        let mut rng = Rng::new(2);
        let mut on_target = 0;
        for _ in 0..20_000 {
            let (s, t) = (rng.anchor(12), rng.anchor(12));
            let corners: Vec<Point> = (0..rng.below(4)).map(|_| rng.point(12)).collect();
            let path = Path::through(s, t, &corners, STUB).unwrap();
            let segment = rng.below(path.points().len() - 1);
            let horizontal =
                is_horizontal(towards(path.points()[segment], path.points()[segment + 1]));
            let to = rng.point(12).x;
            let preview = path.drag_segment(segment, to, STUB).unwrap();
            assert_path(&preview, s, t);
            let stored = preview.to_bends();
            assert_eq!(
                Path::through(s, t, stored.points(), STUB).as_ref(),
                Some(&preview)
            );
            on_target += usize::from(preview.segments().any(|(a, b)| {
                if horizontal {
                    a.y == to && b.y == to
                } else {
                    a.x == to && b.x == to
                }
            }));
        }
        // The segment disappears only if its corners collapse.
        assert!(on_target > 19_000, "{on_target}");
    }
}
