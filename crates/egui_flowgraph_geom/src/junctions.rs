//! Sections shared by wires from the same output, and the junctions where they
//! branch.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::hash::Hash;

use crate::path::direction;
use crate::{Diagram, EndpointOf, Path, Point, Rect, Routes, Scene, Side};

/// Wires split into sections, so that a shared trunk is drawn once.
///
/// Wires share a trunk from their common output up to the point where they
/// separate. Sections that meet again after that are not shared, and neither
/// are sections of wires from different outputs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Trunks {
    /// Lines to draw, in the order of their wires.
    pub strokes: Vec<Stroke>,
    /// Points where wires separate, each listed once.
    pub junctions: Vec<Junction>,
}

/// Section of a wire that no other stroke covers.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    /// Index of the wire in [`Scene::wires`].
    pub wire: usize,
    /// Points of the line. The last one is the input at which the wire ends.
    /// The first one is the output, or the point on the trunk where the wire
    /// separates.
    pub points: Vec<Point>,
}

impl Stroke {
    /// Returns whether the line touches the inside of `rect`.
    pub(crate) fn crosses(&self, rect: &Rect) -> bool {
        let mut pairs = self.points.windows(2);
        pairs.any(|pair| Rect::from_corners(pair[0], pair[1]).overlaps(rect))
    }
}

/// Point where wires from the same output separate, marked with a dot.
///
/// Corners, crossings, and the end of a wire on top of another are not
/// junctions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Junction {
    /// Position on the canvas.
    pub position: Point,
    /// Index in [`Scene::wires`] of one of the wires.
    pub wire: usize,
}

impl Trunks {
    /// Finds the shared sections and the junctions of all wires.
    ///
    /// `routes` belongs to `scene`. Wires without a path are left out, and so
    /// are the strokes of wires that another wire covers completely.
    pub fn new<D: Diagram>(scene: &Scene<'_, D>, routes: &Routes<D::WireId>) -> Self
    where
        D::WireId: Clone + Eq + Hash,
    {
        let mut trunks = Self::default();
        for group in by_output(scene, routes) {
            trunks.add(&group);
        }
        // The map has no defined order.
        trunks.strokes.sort_by_key(|stroke| stroke.wire);
        trunks.junctions.sort_by(|a, b| {
            let by_position = |j: &Junction| (j.wire, j.position.x, j.position.y);
            let (a, b) = (by_position(a), by_position(b));
            a.0.cmp(&b.0)
                .then(a.1.total_cmp(&b.1))
                .then(a.2.total_cmp(&b.2))
        });
        trunks
    }

    /// Adds the wires of one output, in the order of [`by_output`].
    fn add(&mut self, group: &[(usize, &Path)]) {
        let first = self.junctions.len();
        for (n, &(wire, path)) in group.iter().enumerate() {
            let points = path.points();
            let Some(previous) = n.checked_sub(1) else {
                self.strokes.push(Stroke {
                    wire,
                    points: points.to_vec(),
                });
                continue;
            };
            let split = Split::new(group[previous].1, path);
            let Some(onwards) = split.onwards.1 else {
                continue;
            };
            let mut stroke = vec![split.at];
            let rest = &points[split.corner..];
            // The split lies on a corner or before it.
            stroke.extend(rest.iter().skip(usize::from(rest[0] == split.at)));
            self.strokes.push(Stroke {
                wire,
                points: stroke,
            });
            if split.onwards.0.is_some_and(|other| other != onwards)
                && split.at != points[0]
                && !self.junctions[first..]
                    .iter()
                    .any(|junction| junction.position == split.at)
            {
                self.junctions.push(Junction {
                    position: split.at,
                    wire,
                });
            }
        }
    }
}

/// Returns the paths of each output with the indices of their wires, the outputs in
/// no particular order.
///
/// The paths of an output are sorted, so that the longest section that a wire
/// shares with any wire before it is the one shared with its direct predecessor, as
/// in a sorted list of words. Comparing neighbours therefore finds every branch.
pub(crate) fn by_output<'r, D: Diagram>(
    scene: &Scene<'_, D>,
    routes: &'r Routes<D::WireId>,
) -> Vec<Vec<(usize, &'r Path)>> {
    let mut groups: HashMap<&EndpointOf<D>, Vec<(usize, &Path)>> = HashMap::new();
    for (i, path) in routes.iter() {
        if let Some(wire) = scene.wires().get(i) {
            groups.entry(&wire.source).or_default().push((i, path));
        }
    }
    let mut groups: Vec<_> = groups.into_values().collect();
    for group in &mut groups {
        group.sort_by(|(i, a), (j, b)| Split::new(a, b).order().then(i.cmp(j)));
    }
    groups
}

/// End of the section that two paths share from their common start.
pub(crate) struct Split {
    pub(crate) at: Point,
    /// Index of the first point of the second path at or after `at`.
    pub(crate) corner: usize,
    /// Directions in which the paths continue; `None` where one ends.
    onwards: (Option<Side>, Option<Side>),
}

impl Split {
    pub(crate) fn new(a: &Path, b: &Path) -> Self {
        let (a, b) = (a.points(), b.points());
        let onwards = |points: &[Point], i: usize| {
            points
                .get(i + 1)
                .and_then(|&next| direction(points[i], next))
        };
        // Both paths have the same points up to `i`.
        let mut i = 0;
        loop {
            let (da, db) = (onwards(a, i), onwards(b, i));
            if da != db || da.is_none() {
                return Self {
                    at: b[i],
                    corner: i,
                    onwards: (da, db),
                };
            }
            let (next_a, next_b) = (a[i + 1], b[i + 1]);
            i += 1;
            if next_a == next_b {
                continue;
            }
            let length = |p: Point| (p.x - b[i - 1].x).abs() + (p.y - b[i - 1].y).abs();
            return if length(next_a) < length(next_b) {
                Self {
                    at: next_a,
                    corner: i,
                    onwards: (onwards(a, i), db),
                }
            } else {
                Self {
                    at: next_b,
                    corner: i,
                    onwards: (da, onwards(b, i)),
                }
            };
        }
    }

    fn order(&self) -> Ordering {
        let rank = |side: Option<Side>| match side {
            None => 0,
            Some(Side::Left) => 1,
            Some(Side::Right) => 2,
            Some(Side::Top) => 3,
            Some(Side::Bottom) => 4,
        };
        rank(self.onwards.0).cmp(&rank(self.onwards.1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Rng, TestDiagram, points};
    use crate::{SimpleRouter, Vec2};

    fn trunks(diagram: &TestDiagram) -> (Routes<u32>, Trunks) {
        let scene = Scene::new(diagram);
        let mut routes = Routes::new();
        routes.update(&scene, &SimpleRouter::default());
        let trunks = Trunks::new(&scene, &routes);
        (routes, trunks)
    }

    fn positions(trunks: &Trunks) -> Vec<Point> {
        trunks.junctions.iter().map(|j| j.position).collect()
    }

    /// Output at (40, 10) with inputs at (200, 10), (200, 110) and (200, -90).
    fn fan() -> TestDiagram {
        let mut diagram = TestDiagram::default();
        diagram.block(0.0, 0.0);
        for (i, y) in [0.0, 100.0, -100.0].into_iter().enumerate() {
            diagram.block(200.0, y);
            diagram.wire(0, i as u32 + 1);
        }
        diagram
    }

    #[test]
    fn branches_at_one_point_give_one_junction() {
        let (_, trunks) = trunks(&fan());
        assert_eq!(positions(&trunks), points(&[(120.0, 10.0)]));
        let total: f32 = trunks
            .strokes
            .iter()
            .flat_map(|s| s.points.windows(2))
            .map(|p| (p[1].x - p[0].x).abs() + (p[1].y - p[0].y).abs())
            .sum();
        assert_eq!(total, 80.0 + 80.0 + 2.0 * 180.0);
    }

    #[test]
    fn t_shape_has_a_junction_at_the_corner() {
        let mut diagram = fan();
        diagram.wires.remove(0);
        let (_, trunks) = trunks(&diagram);
        assert_eq!(positions(&trunks), points(&[(120.0, 10.0)]));
    }

    #[test]
    fn different_turns_give_separate_junctions() {
        let mut diagram = fan();
        diagram.move_block(2, Vec2::new(-40.0, 0.0));
        let (_, trunks) = trunks(&diagram);
        assert_eq!(positions(&trunks), points(&[(100.0, 10.0), (120.0, 10.0)]));
    }

    #[test]
    fn corners_crossings_and_coinciding_wires_have_no_junction() {
        // One wire with corners.
        let mut diagram = fan();
        diagram.wires.truncate(2);
        diagram.wires.remove(0);
        assert_eq!(positions(&trunks(&diagram).1), []);
        // A second wire with the same ends covers it.
        diagram.wire(0, 2);
        let (_, both) = trunks(&diagram);
        assert_eq!(positions(&both), []);
        assert_eq!(both.strokes.len(), 1);
        // A wire from another output crosses it.
        let from = diagram.block(100.0, 200.0);
        let to = diagram.block(120.0, 40.0);
        diagram.wire(from, to);
        assert_eq!(positions(&trunks(&diagram).1), []);
    }

    #[test]
    fn wires_of_one_output_that_cross_later_have_no_junction_there() {
        let mut diagram = fan();
        diagram.wires.truncate(2);
        // Separates at (60, 10) and crosses the vertical section at (120, 60).
        diagram.wires[0].bends =
            points(&[(60.0, 10.0), (60.0, 60.0), (160.0, 60.0), (160.0, 10.0)]);
        let (_, trunks) = trunks(&diagram);
        assert_eq!(positions(&trunks), points(&[(60.0, 10.0)]));
    }

    #[test]
    fn end_on_another_wire_is_no_junction() {
        let mut diagram = TestDiagram::default();
        for x in [0.0, 100.0, 300.0] {
            diagram.block(x, 0.0);
        }
        diagram.wire(0, 1);
        diagram.wire(0, 2);
        // Straight through block 1.
        diagram.wires[1].bends = points(&[(200.0, 10.0)]);
        let (_, trunks) = trunks(&diagram);
        assert_eq!(positions(&trunks), []);
        assert_eq!(
            trunks.strokes[1].points,
            points(&[(100.0, 10.0), (300.0, 10.0)])
        );
    }

    #[test]
    fn random_strokes_and_junctions_match_all_pairs() {
        let mut rng = Rng::new(6);
        for _ in 0..60 {
            let mut diagram = TestDiagram::random(&mut rng, 12, 30);
            for wire in &mut diagram.wires {
                wire.source.block %= 3;
            }
            let (routes, trunks) = trunks(&diagram);
            let mut expected = vec![];
            for (i, a) in routes.iter() {
                for (j, b) in routes.iter() {
                    if i < j && diagram.wires[i].source == diagram.wires[j].source {
                        let split = Split::new(a, b);
                        if let (Some(_), Some(_)) = split.onwards {
                            expected.push(split.at);
                        }
                    }
                }
            }
            let found = positions(&trunks);
            assert!(expected.iter().all(|p| found.contains(p)));
            assert!(found.iter().all(|p| expected.contains(p)));
            for (n, p) in trunks.junctions.iter().enumerate() {
                let source = diagram.wires[p.wire].source;
                let twice = |q: &Junction| {
                    q.position == p.position && diagram.wires[q.wire].source == source
                };
                assert!(!trunks.junctions[n + 1..].iter().any(twice));
            }
            for stroke in &trunks.strokes {
                let path = routes.path(stroke.wire).unwrap();
                assert!(path.points().ends_with(&stroke.points[1..]));
            }
        }
    }
}
