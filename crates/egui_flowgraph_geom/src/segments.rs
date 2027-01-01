//! Segments of manual wires that the ports of moved blocks can line up with.

use crate::path::is_horizontal;
use crate::{Anchor, Axis, Diagram, Path, Point, Route, Scene, SegmentLine, Vec2};

impl<D: Diagram> Scene<'_, D> {
    /// Returns the segments of manual wires that are straight in line with a port of a
    /// moved block if the port moves by at most `threshold` from its place after
    /// `offset`. Without that step, the wire has a short segment near the port.
    ///
    /// `is_moving` selects the moved blocks. The list has the wires with one end at such
    /// a block, for [`Snapping::moved`](crate::Snapping::moved) and
    /// [`Snapping::point`](crate::Snapping::point). `stub` is the length of the straight
    /// piece at each port, as in [`Path::through`].
    pub fn segment_lines(
        &self,
        is_moving: impl Fn(&D::BlockId) -> bool,
        offset: Vec2,
        threshold: f32,
        stub: f32,
    ) -> Vec<SegmentLine> {
        let mut lines = vec![];
        for wire in self.wires() {
            let Route::Manual(bends) = &wire.route else {
                continue;
            };
            let moves = [&wire.source, &wire.target].map(|end| is_moving(&end.block));
            let (Ok(source), Ok(target)) = (self.anchor(&wire.source), self.anchor(&wire.target))
            else {
                continue;
            };
            // From the moved port to the other one.
            let mut bends = bends.points().to_vec();
            let (port, fixed) = match moves {
                [true, false] => (source, target),
                [false, true] => {
                    bends.reverse();
                    (target, source)
                }
                _ => continue,
            };
            lines.extend(in_reach(port, fixed, &bends, offset, threshold, stub));
        }
        lines
    }
}

/// Returns the segments of the wire from `port` to `fixed` that the port can reach.
fn in_reach(
    port: Anchor,
    fixed: Anchor,
    bends: &[Point],
    offset: Vec2,
    threshold: f32,
    stub: f32,
) -> Vec<SegmentLine> {
    let axis = if is_horizontal(port.side) {
        Axis::Y
    } else {
        Axis::X
    };
    let moved = port.position + offset;
    let corners = bends.iter().copied().filter(|bend| bend.is_finite());
    let corners: Vec<Point> = corners.chain([fixed.position]).collect();
    let pairs = corners.windows(2).map(|pair| (pair[0], pair[1]));
    pairs
        .filter(|&(from, to)| from != to && axis.of(from) == axis.of(to))
        .filter(|&(_, to)| (axis.of(to) - axis.of(moved)).abs() <= threshold)
        .filter(|&(_, end)| {
            let in_line = match axis {
                Axis::X => Point::new(end.x, moved.y),
                Axis::Y => Point::new(moved.x, end.y),
            };
            let anchor = Anchor {
                position: in_line,
                side: port.side,
            };
            // The path can also turn before the segment or run back to it.
            Path::through(anchor, fixed, bends, stub).is_some_and(|path| {
                let along = |point: Point| {
                    let normal = port.side.normal();
                    (point - in_line).x * normal.x + (point - in_line).y * normal.y
                };
                let end = along(end);
                end > 0.0 && end <= along(path.points()[1])
            })
        })
        .map(|(_, end)| SegmentLine {
            port: port.position,
            axis,
            end,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{TestDiagram, points};
    use crate::{DEFAULT_STUB, Snapping};

    /// A block with its output at (40, 10) and one with its middle input at (300, 110).
    /// The wire between them goes down at `x = 100` and on at `y = 60`.
    fn diagram() -> TestDiagram {
        let mut diagram = TestDiagram::default();
        let (from, to) = (diagram.block(0.0, 0.0), diagram.block(300.0, 100.0));
        diagram.wire(from, to);
        diagram.wires[0].bends = points(&[(100.0, 10.0), (100.0, 60.0), (200.0, 60.0)]);
        let input = Scene::new(&diagram).anchor(&diagram.wires[0].target);
        let input = input.unwrap().position;
        diagram.wires[0].bends.push(Point::new(200.0, input.y));
        diagram
    }

    fn lines(diagram: &TestDiagram, moving: &[u32], offset: (f32, f32)) -> Vec<SegmentLine> {
        let offset = Vec2::new(offset.0, offset.1);
        Scene::new(diagram).segment_lines(|id| moving.contains(id), offset, 6.0, DEFAULT_STUB)
    }

    #[test]
    fn a_port_near_a_segment_lines_up_with_it() {
        let diagram = diagram();
        let expected = SegmentLine {
            port: Point::new(40.0, 10.0),
            axis: Axis::Y,
            end: Point::new(200.0, 60.0),
        };
        for y in [44.0, 47.0, 50.0, 56.0] {
            assert_eq!(lines(&diagram, &[0], (0.0, y)), [expected], "{y}");
        }
        for y in [43.0, 57.0] {
            assert_eq!(lines(&diagram, &[0], (0.0, y)), [], "{y}");
        }
        // Behind the segment, the wire has to run back.
        assert_eq!(lines(&diagram, &[0], (170.0, 47.0)), []);
    }

    #[test]
    fn the_target_lines_up_too_and_a_group_does_not() {
        let diagram = diagram();
        let found = lines(&diagram, &[1], (0.0, -47.0));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].end, Point::new(100.0, 60.0));
        assert_eq!(lines(&diagram, &[0, 1], (0.0, 47.0)), []);
        assert_eq!(lines(&diagram, &[], (0.0, 47.0)), []);
    }

    #[test]
    fn automatic_wires_have_no_segments() {
        let mut diagram = diagram();
        diagram.wires[0].bends.clear();
        assert_eq!(lines(&diagram, &[0], (0.0, 47.0)), []);
    }

    #[test]
    fn a_segment_in_reach_wins_over_the_grid() {
        let mut diagram = diagram();
        let bends = &mut diagram.wires[0].bends;
        bends
            .iter_mut()
            .filter(|b| b.y == 60.0)
            .for_each(|b| b.y = 63.0);
        let scene = Scene::new(&diagram);
        let snapping = Snapping {
            grid: Some(10.0),
            threshold: 6.0,
        };
        let start = scene.block(&0).unwrap().rect;
        let snapped = |x: f32, y: f32| {
            let offset = Vec2::new(x, y);
            let found = scene.segment_lines(|id| *id == 0, offset, 6.0, DEFAULT_STUB);
            let moved = snapping.moved(start, offset, &[], &found);
            let port = scene.anchor(&diagram.wires[0].source).unwrap().position;
            let point = snapping.point(port, offset, &[], &found);
            assert_eq!(moved.guides, point.guides);
            [moved, point].map(|snap| (offset + snap.offset, snap.guides.len()))
        };
        // The corner of the block would go to (10, 50), and the port to (50, 60).
        let in_line = (Vec2::new(10.0, 53.0), 1);
        assert_eq!(snapped(11.0, 51.0), [in_line; 2]);
        assert_eq!(snapped(11.0, 61.0)[0], (Vec2::new(10.0, 60.0), 0));
    }
}
