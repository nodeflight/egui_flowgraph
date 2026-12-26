//! Removal of manual bends that a moved block has made obsolete.

use crate::path::is_horizontal;
use crate::router::enters;
use crate::{Anchor, Diagram, EndpointOf, Path, Point, Rect, Route, Scene};

/// New bends of a wire whose blocks changed.
#[derive(Debug, Clone, PartialEq)]
pub struct RouteChange<W> {
    /// Id of the wire.
    pub wire: W,
    /// Corner points from source to target; empty for an automatic route.
    pub bends: Vec<Point>,
}

impl<D: Diagram> Scene<'_, D> {
    /// Returns the manual wires that get simpler because their blocks moved from
    /// `before` to this scene, each with its new bends.
    ///
    /// `before` lists the same diagram before the change. The bends are those of
    /// this scene. `stub` is the length of the straight piece at each port, as in
    /// [`Path::through`].
    ///
    /// The bends of a wire are obsolete if the block at one of its ends moved,
    /// turned or changed its size, and one of these conditions holds now and did
    /// not hold before:
    ///
    /// - The bend nearest to the moved port is no longer in front of the port, so
    ///   the wire has to turn back to it. If the port changed its side, this counts
    ///   only if the wire gets more corners than the turn requires.
    /// - The wire crosses or touches itself in more places.
    /// - The wire runs through the moved block.
    ///
    /// Bends are then removed from the moved end, as few as possible, until the
    /// wire meets these requirements:
    ///
    /// - It turns at a remaining bend.
    /// - It has no more corners and crossings than before. A port that turned by
    ///   90 degrees allows one more corner.
    /// - It runs through neither of its two blocks, unless it did before.
    ///
    /// The new bends are the corners of that wire. The list is empty if no bend
    /// can remain.
    ///
    /// Wires that keep their bends are left out. A condition that already held in
    /// `before` does not count, so a detour or loop of the user stays.
    /// Blocks never move, and the result does not depend on a router.
    ///
    /// During a drag, `before` is the scene from the start of the drag. The bends
    /// then return when the block does.
    pub fn simplified_routes(
        &self,
        before: &Scene<'_, D>,
        stub: f32,
    ) -> Vec<RouteChange<D::WireId>> {
        let wires = self.wires().iter().filter_map(|wire| {
            let Route::Manual(bends) = &wire.route else {
                return None;
            };
            let ends = |scene| Ends::new(scene, &wire.source, &wire.target);
            let bends = simplified(bends.points(), &ends(before)?, &ends(self)?, stub)?;
            Some(RouteChange {
                wire: wire.id.clone(),
                bends,
            })
        });
        wires.collect()
    }
}

/// Port at an end of a wire, with its block.
#[derive(Debug, Clone, Copy, PartialEq)]
struct End {
    port: Anchor,
    block: Rect,
}

impl End {
    fn new<D: Diagram>(scene: &Scene<'_, D>, endpoint: &EndpointOf<D>) -> Option<Self> {
        let port = scene.port(endpoint).ok()?;
        Some(Self {
            port: port.anchor(),
            block: port.block.rect,
        })
    }

    /// Returns whether the port turned by 90 degrees, which gives the wire one
    /// corner more or less.
    fn is_across(&self, turned: &Self) -> bool {
        is_horizontal(self.port.side) != is_horizontal(turned.port.side)
    }

    /// Returns whether a wire can reach `point` without turning back.
    fn is_ahead(&self, point: Point) -> bool {
        let (normal, offset) = (self.port.normal(), point - self.port.position);
        normal.x * offset.x + normal.y * offset.y > 0.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Ends {
    source: End,
    target: End,
}

impl Ends {
    fn new<D: Diagram>(
        scene: &Scene<'_, D>,
        source: &EndpointOf<D>,
        target: &EndpointOf<D>,
    ) -> Option<Self> {
        Some(Self {
            source: End::new(scene, source)?,
            target: End::new(scene, target)?,
        })
    }

    fn path(&self, bends: &[Point], stub: f32) -> Option<Path> {
        Path::through(self.source.port, self.target.port, bends, stub)
    }
}

/// Properties of a path that a simpler one must not exceed.
struct Faults {
    corners: usize,
    /// Pairs of segments that cross or touch away from a common corner.
    crossings: usize,
    /// The path runs through the block at its source.
    in_source: bool,
    in_target: bool,
}

impl Faults {
    fn new(path: &Path, ends: &Ends) -> Self {
        let runs_through = |block: &Rect| path.segments().any(|(a, b)| enters(a, b, block));
        Self {
            corners: path.corners().len(),
            crossings: crossings(path),
            in_source: runs_through(&ends.source.block),
            in_target: runs_through(&ends.target.block),
        }
    }

    fn is_within(&self, limit: &Self) -> bool {
        self.corners <= limit.corners
            && self.crossings <= limit.crossings
            && self.in_source <= limit.in_source
            && self.in_target <= limit.in_target
    }
}

fn crossings(path: &Path) -> usize {
    let segments: Vec<(Point, Point)> = path.segments().collect();
    let meet = |&(a, b): &(Point, Point), &(c, d): &(Point, Point)| {
        let (first, second) = (Rect::from_corners(a, b), Rect::from_corners(c, d));
        first.min().x <= second.max().x
            && second.min().x <= first.max().x
            && first.min().y <= second.max().y
            && second.min().y <= first.max().y
    };
    segments
        .iter()
        .enumerate()
        .map(|(i, segment)| {
            // The next segment starts at the end of this one.
            let others = segments.iter().skip(i + 2);
            others.filter(|other| meet(segment, other)).count()
        })
        .sum()
}

/// Returns the bends that replace `bends`; `None` if none is obsolete.
fn simplified(bends: &[Point], before: &Ends, after: &Ends, stub: f32) -> Option<Vec<Point>> {
    let source_moved = before.source != after.source;
    let target_moved = before.target != after.target;
    if !source_moved && !target_moved {
        return None;
    }
    let bends: Vec<Point> = bends.iter().copied().filter(|b| b.is_finite()).collect();
    let old = Faults::new(&before.path(&bends, stub)?, before);
    let new = Faults::new(&after.path(&bends, stub)?, after);
    let max_corners = old.corners
        + usize::from(before.source.is_across(&after.source))
        + usize::from(before.target.is_across(&after.target));
    let turns_back = |old_end: &End, new_end: &End, bend: Point| {
        // From another side, a wire can reach the bend without a turn back.
        let is_same_side = old_end.port.side == new_end.port.side;
        old_end.is_ahead(bend)
            && !new_end.is_ahead(bend)
            && (is_same_side || new.corners > max_corners)
    };
    let source_turns_back = turns_back(&before.source, &after.source, *bends.first()?);
    let target_turns_back = turns_back(&before.target, &after.target, *bends.last()?);
    let is_obsolete = source_turns_back
        || target_turns_back
        || new.crossings > old.crossings
        || (source_moved && new.in_source && !old.in_source)
        || (target_moved && new.in_target && !old.in_target);
    if !is_obsolete {
        return None;
    }

    let limit = Faults {
        corners: max_corners.min(new.corners),
        crossings: old.crossings.min(new.crossings),
        // Also for a block that did not move: the unsimplified wire can run
        // through it on the way back to an obsolete bend.
        in_source: old.in_source,
        in_target: old.in_target,
    };
    let choices = (1..bends.len()).flat_map(|removed| (0..=removed).map(move |i| (i, removed - i)));
    let simpler = choices
        .filter(|&(from_source, from_target)| {
            let allowed = |removed: usize, moved: bool, turns_back: bool| {
                if removed == 0 { !turns_back } else { moved }
            };
            allowed(from_source, source_moved, source_turns_back)
                && allowed(from_target, target_moved, target_turns_back)
        })
        .find_map(|(from_source, from_target)| {
            let rest = &bends[from_source..bends.len() - from_target];
            let path = after.path(rest, stub)?;
            // A bend that the wire passes straight or does not reach has no effect.
            let is_shaped = path.corners().iter().any(|corner| rest.contains(corner));
            (is_shaped && Faults::new(&path, after).is_within(&limit))
                .then(|| path.corners().to_vec())
        });
    Some(simpler.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Rng, TestDiagram, assert_path, points, rect};
    use crate::{DEFAULT_STUB, Orientation, Side, Vec2};

    /// Returns a block of 40 by 40 with a port in the middle of `side`.
    fn end(x: f32, y: f32, side: Side) -> End {
        let normal = side.normal();
        let block = rect(
            x - 20.0 - normal.x * 20.0,
            y - 20.0 - normal.y * 20.0,
            40.0,
            40.0,
        );
        End {
            port: Anchor {
                position: Point::new(x, y),
                side,
            },
            block,
        }
    }

    fn moved(end: End, by: (f32, f32)) -> End {
        let offset = Vec2::new(by.0, by.1);
        End {
            port: Anchor {
                position: end.port.position + offset,
                ..end.port
            },
            block: end.block.translated(offset),
        }
    }

    /// Turns the picture by 90 degrees clockwise.
    fn turned(point: Point) -> Point {
        Point::new(-point.y, point.x)
    }

    fn turned_end(end: End) -> End {
        let side = match end.port.side {
            Side::Right => Side::Bottom,
            Side::Bottom => Side::Left,
            Side::Left => Side::Top,
            Side::Top => Side::Right,
        };
        End {
            port: Anchor {
                position: turned(end.port.position),
                side,
            },
            block: Rect::from_corners(turned(end.block.min()), turned(end.block.max())),
        }
    }

    /// Checks a move of the source on every side of the block, and the same at
    /// the target with the wire reversed.
    #[track_caller]
    fn check(
        source: End,
        target: End,
        bends: &[(f32, f32)],
        by: (f32, f32),
        expected: Option<&[(f32, f32)]>,
    ) {
        let mut before = Ends { source, target };
        let mut after = Ends {
            source: moved(source, by),
            target,
        };
        let mut bends = points(bends);
        let mut expected = expected.map(points);
        for turn in 0..4 {
            let result = simplified(&bends, &before, &after, DEFAULT_STUB);
            assert_eq!(result, expected, "turn {turn}");

            let reversed = |ends: &Ends| Ends {
                source: ends.target,
                target: ends.source,
            };
            let backwards = |points: &[Point]| points.iter().rev().copied().collect::<Vec<_>>();
            let result = simplified(
                &backwards(&bends),
                &reversed(&before),
                &reversed(&after),
                DEFAULT_STUB,
            );
            assert_eq!(
                result,
                expected.as_deref().map(backwards),
                "reversed {turn}"
            );

            for ends in [&mut before, &mut after] {
                ends.source = turned_end(ends.source);
                ends.target = turned_end(ends.target);
            }
            let turn_all =
                |points: &mut Vec<Point>| points.iter_mut().for_each(|p| *p = turned(*p));
            turn_all(&mut bends);
            expected.iter_mut().for_each(turn_all);
        }
    }

    #[test]
    fn passed_bends_leave_an_automatic_wire() {
        let (source, target) = (end(0.0, 0.0, Side::Right), end(200.0, 100.0, Side::Left));
        let bends = [(50.0, 0.0), (50.0, 100.0)];
        // Straight in front of the target, and beside that line.
        for y in [100.0, 90.0, 60.0, 0.0] {
            check(source, target, &bends, (100.0, y), Some(&[]));
        }
    }

    #[test]
    fn useful_bends_stay() {
        let (source, target) = (end(0.0, 0.0, Side::Right), end(200.0, 100.0, Side::Left));
        let bends = [(50.0, 0.0), (50.0, 100.0)];
        for by in [(49.0, 0.0), (0.0, 100.0), (-80.0, 300.0), (30.0, -70.0)] {
            check(source, target, &bends, by, None);
        }
    }

    #[test]
    fn far_bends_stay() {
        // A detour below, which the source passes in part.
        let (source, target) = (end(0.0, 0.0, Side::Right), end(400.0, 50.0, Side::Left));
        let bends = [(50.0, 0.0), (50.0, 100.0), (300.0, 100.0), (300.0, 50.0)];
        check(
            source,
            target,
            &bends,
            (120.0, 0.0),
            Some(&[(136.0, 0.0), (136.0, 100.0), (300.0, 100.0), (300.0, 50.0)]),
        );
        // In line with the detour.
        let expected = [(300.0, 100.0), (300.0, 50.0)];
        check(source, target, &bends, (120.0, 100.0), Some(&expected));
        // Beyond the detour, only the last part remains.
        check(source, target, &bends, (310.0, 0.0), Some(&[]));
    }

    #[test]
    fn loop_around_the_own_block_stays() {
        let (source, target) = (end(0.0, 0.0, Side::Right), end(200.0, 200.0, Side::Left));
        let bends = [(16.0, 0.0), (16.0, -60.0), (-90.0, -60.0), (-90.0, 200.0)];
        for by in [(10.0, 0.0), (0.0, 30.0), (-20.0, -30.0)] {
            check(source, target, &bends, by, None);
        }
        // The loop gets wider when the port passes its first bend.
        check(
            source,
            target,
            &bends,
            (20.0, 0.0),
            Some(&[(36.0, 0.0), (36.0, -60.0), (-90.0, -60.0), (-90.0, 200.0)]),
        );
    }

    #[test]
    fn wire_leaves_the_moved_block() {
        let (source, target) = (end(0.0, 0.0, Side::Right), end(200.0, 200.0, Side::Left));
        let bends = [(16.0, 0.0), (16.0, -60.0), (-90.0, -60.0), (-90.0, 200.0)];
        // The upper part of the loop would run through the block, and the last
        // bend alone lies on no path to the target.
        check(source, target, &bends, (0.0, -50.0), Some(&[]));
        // The user drew the wire through the block.
        let bends = [(16.0, 0.0), (16.0, -10.0), (-90.0, -10.0), (-90.0, 200.0)];
        check(source, target, &bends, (0.0, 5.0), None);
    }

    #[test]
    fn crossing_cuts_off_the_loop() {
        let (source, target) = (end(0.0, 0.0, Side::Right), end(300.0, 300.0, Side::Left));
        let bends = [(100.0, 0.0), (100.0, 100.0), (50.0, 100.0), (50.0, 300.0)];
        check(
            source,
            target,
            &bends,
            (0.0, 150.0),
            Some(&[(50.0, 150.0), (50.0, 300.0)]),
        );
        // A crossing that the user drew stays.
        let bends = [
            (100.0, 0.0),
            (100.0, 100.0),
            (50.0, 100.0),
            (50.0, -60.0),
            (200.0, -60.0),
            (200.0, 300.0),
        ];
        check(source, target, &bends, (10.0, 10.0), None);
    }

    #[test]
    fn turned_block_keeps_bends_within_reach() {
        let source = end(0.0, 0.0, Side::Bottom);
        let target = end(200.0, 200.0, Side::Top);
        let bends = points(&[(0.0, 100.0), (200.0, 100.0)]);
        let before = Ends { source, target };
        let turned = |x, y, side| {
            let after = Ends {
                source: end(x, y, side),
                target,
            };
            simplified(&bends, &before, &after, DEFAULT_STUB)
        };
        assert_eq!(turned(-20.0, -20.0, Side::Left), None);
        assert_eq!(turned(20.0, -20.0, Side::Right), None);
        // The wire would pass beside the block and back.
        assert_eq!(turned(0.0, -40.0, Side::Top), Some(vec![]));
    }

    #[test]
    fn random_moves_give_simpler_paths() {
        let mut rng = Rng::new(3);
        let (mut shaped, mut automatic) = (0, 0);
        for _ in 0..40_000 {
            let random_end = |rng: &mut Rng| {
                let Anchor { position, side } = rng.anchor(20);
                end(position.x, position.y, side)
            };
            let before = Ends {
                source: random_end(&mut rng),
                target: random_end(&mut rng),
            };
            let corners: Vec<Point> = (0..rng.below(6)).map(|_| rng.point(20)).collect();
            let old = before.path(&corners, DEFAULT_STUB).unwrap();
            let bends = old.to_bends().points().to_vec();
            assert_eq!(simplified(&bends, &before, &before, DEFAULT_STUB), None);

            let mut after = before;
            let by = rng.point(20) - Point::new(100.0, 100.0);
            let source_moves = rng.below(2) == 0;
            let moving = if source_moves {
                &mut after.source
            } else {
                &mut after.target
            };
            *moving = moved(*moving, (by.x, by.y));
            if rng.below(8) == 0 {
                after.source.port.side = Side::ALL[rng.below(4)];
            }

            let Some(result) = simplified(&bends, &before, &after, DEFAULT_STUB) else {
                continue;
            };
            let unsimplified = after.path(&bends, DEFAULT_STUB).unwrap();
            let path = after.path(&result, DEFAULT_STUB).unwrap();
            assert_path(&path, after.source.port, after.target.port);
            // Where blocks overlap, every wire between the ports can touch itself.
            if !result.is_empty() || !after.source.block.overlaps(&after.target.block) {
                assert!(crossings(&path) <= crossings(&unsimplified));
            }
            assert!(path.corners().len() <= unsimplified.corners().len());
            if result.is_empty() {
                automatic += 1;
            } else {
                shaped += 1;
                // The application stores what the wire shows.
                assert_eq!(path.corners(), result);
                assert!(result.len() <= old.corners().len() + 1);
                assert!(crossings(&path) <= crossings(&old));
                assert!(result.iter().any(|bend| bends.contains(bend)));
            }
        }
        assert!(shaped > 2_000 && automatic > 2_000, "{shaped} {automatic}");
    }

    #[test]
    fn scene_lists_the_changed_wires_only() {
        let mut diagram = TestDiagram::default();
        let a = diagram.block(0.0, 0.0);
        let b = diagram.block(300.0, 100.0);
        let c = diagram.block(300.0, 200.0);
        let manual = diagram.wire(a, b);
        diagram.wires[0].bends = points(&[(60.0, 10.0), (60.0, 110.0)]);
        diagram.wire(a, b);
        let other = diagram.wire(b, c);
        diagram.wires[2].bends = points(&[(400.0, 110.0), (400.0, 160.0)]);
        assert_ne!(manual, other);

        let before = Scene::new(&diagram);
        let mut after = Scene::new(&diagram);
        assert_eq!(after.simplified_routes(&before, DEFAULT_STUB), []);
        after.set_rect(&a, rect(100.0, 0.0, 40.0, 20.0));
        let change = RouteChange {
            wire: manual,
            bends: vec![],
        };
        assert_eq!(
            after.simplified_routes(&before, DEFAULT_STUB),
            std::slice::from_ref(&change)
        );
    }

    #[test]
    fn flipped_block_keeps_far_bends() {
        let row = |orientation| {
            let mut diagram = TestDiagram::default();
            let (a, b) = (diagram.block(0.0, 0.0), diagram.block(300.0, 100.0));
            diagram.blocks[0].orientation = orientation;
            diagram.wire(a, b);
            diagram.wires[0].bends =
                points(&[(60.0, 10.0), (60.0, -90.0), (200.0, -90.0), (200.0, 110.0)]);
            diagram
        };
        let (before, after) = (row(Orientation::Right), row(Orientation::Left));
        let changes = Scene::new(&after).simplified_routes(&Scene::new(&before), DEFAULT_STUB);
        let expected = [
            (-16.0, 10.0),
            (-16.0, -90.0),
            (200.0, -90.0),
            (200.0, 110.0),
        ];
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].bends, points(&expected));
    }
}
