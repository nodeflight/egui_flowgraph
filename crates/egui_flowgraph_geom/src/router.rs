//! Replaceable placement of the corners of automatic wires.

use std::cmp::Ordering;
use std::hash::{DefaultHasher, Hash, Hasher};

use crate::path::{direction, is_horizontal, midpoint, positive_stub, push_simplified};
use crate::{Anchor, Path, Point, Rect};

/// Length of the straight piece at each port that routers use by default.
pub const DEFAULT_STUB: f32 = 16.0;

/// Geometry of one wire to route. Read-only: a router cannot move blocks.
#[derive(Debug, Clone, Copy)]
pub struct RouteRequest<'a> {
    /// Output where the wire starts.
    pub source: Anchor,
    /// Input where the wire ends.
    pub target: Anchor,
    /// Rectangles of all blocks, including the two that the wire connects.
    /// All coordinates are finite.
    pub obstacles: &'a [Rect],
    /// Areas of texts outside the blocks, from
    /// [`Block::text_areas`](crate::Block::text_areas). All coordinates are finite.
    ///
    /// A wire through a text is allowed, unlike one through a block. It makes the text
    /// hard to read.
    pub texts: &'a [Rect],
    /// Wires that have a path already, in no particular order. They include the
    /// wires with bends placed by the user, and never the wire to route. Empty for
    /// a router that does not [depend on them](Router::depends_on_wires).
    ///
    /// A wire comes from the same output if its [`Path::source`] equals
    /// [`source`](RouteRequest::source).
    pub wires: &'a [Path],
    /// Ports of the wires that get their path later, with the ports of this wire
    /// among them if they have several. Empty for a router that does not depend on
    /// other wires.
    ///
    /// A router that keeps clear of the space in front of these ports leaves room
    /// for the later wires.
    pub pending: &'a [Anchor],
    /// During a drag, the path of the wire in the previous frame, when its ports can
    /// have been at other positions. `None` at all other times, and for a wire that
    /// had bends placed by the user.
    ///
    /// A router that stays close to it while no other path is much better keeps the
    /// wire from jumping.
    pub previous: Option<&'a Path>,
}

impl RouteRequest<'_> {
    /// Returns the path that `router` gives this wire; `None` under the
    /// conditions of [`Path::through`].
    pub fn path(&self, router: &dyn Router) -> Option<Path> {
        let corners = router.route(self);
        Path::through(self.source, self.target, &corners, router.stub())
    }
}

/// Places the corners of automatic wires.
///
/// The interface contains no ids or types of the application, so `dyn Router`
/// works, and one implementation serves every diagram.
///
/// Routes with bends placed by the user do not reach the router;
/// [`Path::through`] resolves them for every implementation.
///
/// # Example
///
/// ```
/// use egui_flowgraph_geom::{Point, RouteRequest, Router};
///
/// /// Turns once, halfway between the ports.
/// struct Halfway;
///
/// impl Router for Halfway {
///     fn route(&self, request: &RouteRequest<'_>) -> Vec<Point> {
///         let (from, to) = (request.source.position, request.target.position);
///         let x = (from.x + to.x) / 2.0;
///         vec![Point::new(x, from.y), Point::new(x, to.y)]
///     }
/// }
/// ```
pub trait Router {
    /// Returns the corner points between the ends, from source to target. The
    /// ends themselves are left out, and a straight wire has no corners.
    ///
    /// The result passes through [`Path::through`], which adds corners where
    /// it is not orthogonal or does not follow the normals of the ports.
    ///
    /// The result must depend only on `request` and on settings that
    /// [`cache_key`](Router::cache_key) covers: routes are cached until the
    /// request, the key or [`stub`](Router::stub) changes.
    fn route(&self, request: &RouteRequest<'_>) -> Vec<Point>;

    /// Returns whether the result depends on [`RouteRequest::wires`].
    ///
    /// If it does, a change of one wire routes all wires of a diagram again, except
    /// during a drag. A router that ignores other wires returns `false` to avoid
    /// this.
    fn depends_on_wires(&self) -> bool {
        true
    }

    /// Returns the length of the straight piece at each port.
    ///
    /// Manual routes use it as well. While the user drags a block, automatic
    /// wires within this distance of the block are rerouted.
    fn stub(&self) -> f32 {
        DEFAULT_STUB
    }

    /// Returns a number that differs between routers with different results.
    ///
    /// [`Routes`](crate::Routes) routes all wires again when it changes. The
    /// default differs between types. A router with settings other than the
    /// stub length returns a hash of them.
    fn cache_key(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        std::any::type_name::<Self>().hash(&mut hasher);
        hasher.finish()
    }
}

/// Router that picks the best of a few shapes.
///
/// The shapes are straight, L, Z and U, and detours around the connected
/// blocks and around blocks in the way. The best one crosses the fewest blocks,
/// then has the fewest bends, then the shortest length. Remaining ties follow a
/// fixed order, in which below comes before above.
///
/// If every shape crosses a block, the result crosses the fewest. Other wires
/// and [texts](RouteRequest::texts) are not considered.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimpleRouter {
    /// Length of the straight piece at each port. Wires keep half of it as
    /// distance from blocks. Shorter pieces occur where two ports face each
    /// other at less than twice this distance.
    pub stub: f32,
}

impl Default for SimpleRouter {
    fn default() -> Self {
        Self { stub: DEFAULT_STUB }
    }
}

impl Router for SimpleRouter {
    fn route(&self, request: &RouteRequest<'_>) -> Vec<Point> {
        let points = best_shape(request, self.stub);
        match points.len() {
            0..=2 => vec![],
            n => points[1..n - 1].to_vec(),
        }
    }

    fn depends_on_wires(&self) -> bool {
        false
    }

    fn stub(&self) -> f32 {
        self.stub
    }
}

/// Returns the complete points of the best wire that ignores all blocks.
pub(crate) fn direct(source: Anchor, target: Anchor, stub: f32) -> Vec<Point> {
    let request = RouteRequest {
        source,
        target,
        obstacles: &[],
        texts: &[],
        wires: &[],
        pending: &[],
        previous: None,
    };
    best_shape(&request, stub)
}

/// Blocks whose edges give positions for detours. More of them find better
/// detours and take more time.
const MAX_INVOLVED: usize = 6;

/// Lower limit for three turns, where the number of shapes grows with the
/// square of the number of blocks.
const MAX_INVOLVED_THREE_TURNS: usize = 3;

/// Searches with a growing set of blocks to pass around: first the connected
/// ones, then those that the best shape so far crosses. Shapes with three turns
/// are the last resort.
fn best_shape(request: &RouteRequest<'_>, stub: f32) -> Vec<Point> {
    let search = Search::new(request, stub);
    let mut involved: Vec<Rect> = request
        .obstacles
        .iter()
        .filter(|r| r.contains(request.source.position) || r.contains(request.target.position))
        .take(MAX_INVOLVED)
        .copied()
        .collect();
    let mut best: Option<Scored> = None;
    let mut family = Family::TwoTurns;
    loop {
        let found = search.best(&search.shapes(&involved, family));
        if let Some(found) = found
            && best.as_ref().is_none_or(|b| found.order(b).is_lt())
        {
            best = Some(found);
        }
        let Some(current) = &best else {
            match family {
                Family::TwoTurns => family = Family::ThreeTurns,
                // Coordinates too large for the stub leave no valid shape.
                Family::ThreeTurns => return vec![],
            }
            continue;
        };
        if current.crossings == 0 || matches!(family, Family::ThreeTurns) {
            break;
        }
        let before = involved.len();
        for rect in request.obstacles {
            if involved.len() < MAX_INVOLVED
                && search.crosses(&current.points, rect)
                && !involved.contains(rect)
            {
                involved.push(*rect);
            }
        }
        if involved.len() == before {
            family = Family::ThreeTurns;
        }
    }
    best.map_or(vec![], |b| b.points)
}

/// Shapes between the ends of the two stubs.
#[derive(Clone, Copy)]
enum Family {
    /// Horizontal, vertical, horizontal, or the transposed form. Straight
    /// lines, L and Z are special cases, and stubs complete it to a U.
    TwoTurns,
    /// Forms with one more turn, for ports in unusual positions.
    ThreeTurns,
}

struct Scored {
    crossings: usize,
    bends: usize,
    length: i64,
    points: Vec<Point>,
}

impl Scored {
    fn order(&self, other: &Self) -> Ordering {
        (self.crossings, self.bends, self.length).cmp(&(other.crossings, other.bends, other.length))
    }
}

struct Search<'a> {
    request: &'a RouteRequest<'a>,
    stub: f32,
    /// Ends of the stubs.
    a: Point,
    b: Point,
}

impl<'a> Search<'a> {
    fn new(request: &'a RouteRequest<'a>, stub: f32) -> Self {
        let (source, target) = (request.source, request.target);
        let stub = fitting_stub(source, target, positive_stub(stub));
        Self {
            request,
            stub,
            a: source.position + source.normal() * stub,
            b: target.position + target.normal() * stub,
        }
    }

    fn shapes(&self, involved: &[Rect], family: Family) -> Vec<Vec<Point>> {
        let (a, b, stub) = (self.a, self.b, self.stub);
        let mid = midpoint(a, b);
        // The order decides ties.
        let mut xs = vec![mid.x, a.x, b.x, a.x.max(b.x) + stub, a.x.min(b.x) - stub];
        let mut ys = vec![mid.y, a.y, b.y, a.y.max(b.y) + stub, a.y.min(b.y) - stub];
        let limit = match family {
            Family::TwoTurns => MAX_INVOLVED,
            Family::ThreeTurns => MAX_INVOLVED_THREE_TURNS,
        };
        for rect in involved.iter().take(limit) {
            xs.extend([rect.max().x + stub, rect.min().x - stub]);
            ys.extend([rect.max().y + stub, rect.min().y - stub]);
        }

        let p = Point::new;
        match family {
            Family::TwoTurns => {
                let across = xs.iter().map(|&x| self.shape(&[p(x, a.y), p(x, b.y)]));
                let along = ys.iter().map(|&y| self.shape(&[p(a.x, y), p(b.x, y)]));
                // Shapes that turn halfway between the ports come first, so that
                // they win ties for vertical ports as well.
                if is_horizontal(self.request.source.side) {
                    across.chain(along).flatten().collect()
                } else {
                    along.chain(across).flatten().collect()
                }
            }
            Family::ThreeTurns => {
                let pairs = xs.iter().flat_map(|&x| ys.iter().map(move |&y| (x, y)));
                pairs
                    .flat_map(|(x, y)| {
                        [
                            self.shape(&[p(a.x, y), p(x, y), p(x, b.y)]),
                            self.shape(&[p(x, a.y), p(x, y), p(b.x, y)]),
                        ]
                    })
                    .flatten()
                    .collect()
            }
        }
    }

    /// Completes a wire; `None` if it does not leave or enter along the normals
    /// for the length of a stub.
    fn shape(&self, corners: &[Point]) -> Option<Vec<Point>> {
        let (source, target) = (self.request.source, self.request.target);
        let mut points = Vec::with_capacity(corners.len() + 4);
        points.push(source.position);
        push_simplified(&mut points, self.a);
        for &corner in corners {
            push_simplified(&mut points, corner);
        }
        push_simplified(&mut points, self.b);
        push_simplified(&mut points, target.position);

        let n = points.len();
        if n < 2 {
            return None;
        }
        let leaves = |from: Point, to: Point, anchor: Anchor| {
            // Tolerates the rounding of the stub ends.
            direction(from, to) == Some(anchor.side) && distance(from, to) > self.stub * 0.9
        };
        (leaves(points[0], points[1], source) && leaves(points[n - 1], points[n - 2], target))
            .then_some(points)
    }

    fn best(&self, shapes: &[Vec<Point>]) -> Option<Scored> {
        let mut order: Vec<(usize, i64, usize)> = shapes
            .iter()
            .enumerate()
            .map(|(i, points)| {
                let length: f32 = points.windows(2).map(|p| distance(p[0], p[1])).sum();
                // Rounded, so that float errors do not decide between
                // symmetric shapes.
                (
                    points.len() - 2,
                    (length / self.stub * 64.0).round() as i64,
                    i,
                )
            })
            .collect();
        order.sort_unstable();

        let corners = shapes.iter().flatten();
        let bounds = corners.fold(Rect::from_corners(self.a, self.b), |bounds: Rect, &p| {
            Rect::from_corners(
                Point::new(bounds.min().x.min(p.x), bounds.min().y.min(p.y)),
                Point::new(bounds.max().x.max(p.x), bounds.max().y.max(p.y)),
            )
        });
        let bounds = bounds.expanded(self.stub);
        let reachable: Vec<&Rect> = self
            .request
            .obstacles
            .iter()
            .filter(|r| bounds.overlaps(r))
            .collect();

        let mut best: Option<Scored> = None;
        for (bends, length, i) in order {
            let limit = best.as_ref().map_or(usize::MAX, |b| b.crossings);
            let crossings = reachable
                .iter()
                .filter(|rect| self.crosses(&shapes[i], rect))
                .take(limit)
                .count();
            if crossings < limit {
                best = Some(Scored {
                    crossings,
                    bends,
                    length,
                    points: shapes[i].clone(),
                });
            }
            if crossings == 0 {
                break;
            }
        }
        best
    }

    /// Returns whether a wire passes through `rect` or closer to it than half
    /// a stub.
    fn crosses(&self, points: &[Point], rect: &Rect) -> bool {
        let near = rect.expanded(self.stub * 0.5);
        let segments = points.len() - 1;
        points.windows(2).enumerate().any(|(i, pair)| {
            // End segments start on the edge of their own block, so the
            // distance does not apply to it.
            let own =
                (i == 0 && rect.contains(pair[0])) || (i + 1 == segments && rect.contains(pair[1]));
            enters(pair[0], pair[1], if own { rect } else { &near })
        })
    }
}

/// Shortens the stub where the ports are too close for two full ones.
pub(crate) fn fitting_stub(source: Anchor, target: Anchor, stub: f32) -> f32 {
    let ahead = |from: Anchor, to: Anchor| {
        let (n, d) = (from.normal(), to.position - from.position);
        n.x * d.x + n.y * d.y
    };
    let (from_source, from_target) = (ahead(source, target), ahead(target, source));
    let fitting = if source.side == target.side || from_source <= 0.0 || from_target <= 0.0 {
        stub
    } else if source.side == target.side.opposite() {
        from_source * 0.5
    } else {
        // One turn joins the ports. Closer than this, the wire would run along
        // the edge of a block.
        from_source.min(from_target).max(stub * 0.25)
    };
    fitting.min(stub)
}

fn distance(a: Point, b: Point) -> f32 {
    (b.x - a.x).abs() + (b.y - a.y).abs()
}

/// Returns whether an axis-parallel segment passes through the interior of
/// `rect`.
pub(crate) fn enters(a: Point, b: Point, rect: &Rect) -> bool {
    Rect::from_corners(a, b).overlaps(rect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Rng, anchor, assert_path, points, rect};
    use crate::{Side, Vec2};

    fn route(source: Anchor, target: Anchor, obstacles: &[Rect]) -> Path {
        let request = RouteRequest {
            source,
            target,
            obstacles,
            texts: &[],
            wires: &[],
            pending: &[],
            previous: None,
        };
        let router = SimpleRouter::default();
        let path = request.path(&router).unwrap();
        assert_path(&path, source, target);
        // The router itself gives a valid path, without repairs.
        assert_eq!(path.corners(), router.route(&request));
        path
    }

    fn crossings(path: &Path, obstacles: &[Rect]) -> usize {
        let crossed = |r: &&Rect| path.segments().any(|(a, b)| enters(a, b, r));
        obstacles.iter().filter(crossed).count()
    }

    #[test]
    fn aligned_ports_give_a_straight_wire() {
        let blocks = [rect(0.0, 0.0, 40.0, 20.0), rect(45.0, 0.0, 40.0, 20.0)];
        let path = route(
            anchor(40.0, 10.0, Side::Right),
            anchor(45.0, 10.0, Side::Left),
            &blocks,
        );
        assert!(path.corners().is_empty());
    }

    #[test]
    fn facing_ports_give_a_z_in_the_middle() {
        for gap in [100.0, 20.0, 4.0] {
            let blocks = [
                rect(0.0, 0.0, 40.0, 20.0),
                rect(40.0 + gap, 50.0, 40.0, 20.0),
            ];
            let path = route(
                anchor(40.0, 10.0, Side::Right),
                anchor(40.0 + gap, 60.0, Side::Left),
                &blocks,
            );
            let x = 40.0 + gap / 2.0;
            assert_eq!(path.corners(), points(&[(x, 10.0), (x, 60.0)]));
        }
    }

    #[test]
    fn facing_vertical_ports_give_a_z_in_the_middle() {
        let blocks = [rect(0.0, 0.0, 40.0, 20.0), rect(100.0, 120.0, 40.0, 20.0)];
        let (upper, lower) = (
            anchor(20.0, 20.0, Side::Bottom),
            anchor(120.0, 120.0, Side::Top),
        );
        let down = route(upper, lower, &blocks);
        assert_eq!(down.corners(), points(&[(20.0, 70.0), (120.0, 70.0)]));
        let up = route(lower, upper, &blocks);
        assert_eq!(up.corners(), points(&[(120.0, 70.0), (20.0, 70.0)]));
    }

    #[test]
    fn perpendicular_ports_give_an_l() {
        // Feedback into the bottom of a summing junction.
        let blocks = [rect(0.0, 0.0, 20.0, 20.0), rect(100.0, 60.0, 40.0, 20.0)];
        let path = route(
            anchor(100.0, 70.0, Side::Left),
            anchor(10.0, 20.0, Side::Bottom),
            &blocks,
        );
        assert_eq!(path.corners(), points(&[(10.0, 70.0)]));
    }

    #[test]
    fn feedback_passes_around_both_blocks() {
        let blocks = [rect(0.0, 0.0, 40.0, 20.0), rect(100.0, 0.0, 40.0, 40.0)];
        let path = route(
            anchor(140.0, 20.0, Side::Right),
            anchor(0.0, 10.0, Side::Left),
            &blocks,
        );
        assert_eq!(crossings(&path, &blocks), 0);
        assert_eq!(path.corners().len(), 4);
        // Above is shorter, because the port of the target is nearer the top.
        assert!(path.points().iter().any(|p| p.y == -16.0));
    }

    #[test]
    fn feedback_into_the_bottom_turns_twice_more() {
        let blocks = [rect(0.0, 0.0, 20.0, 20.0), rect(100.0, 0.0, 40.0, 20.0)];
        let path = route(
            anchor(140.0, 10.0, Side::Right),
            anchor(10.0, 20.0, Side::Bottom),
            &blocks,
        );
        assert_eq!(
            path.corners(),
            points(&[(156.0, 10.0), (156.0, 36.0), (10.0, 36.0)])
        );
    }

    #[test]
    fn self_loop_passes_below_its_block() {
        let blocks = [rect(0.0, 0.0, 40.0, 20.0)];
        let path = route(
            anchor(40.0, 10.0, Side::Right),
            anchor(0.0, 10.0, Side::Left),
            &blocks,
        );
        assert_eq!(
            path.corners(),
            points(&[(56.0, 10.0), (56.0, 36.0), (-16.0, 36.0), (-16.0, 10.0)])
        );
    }

    #[test]
    fn blocks_in_the_way_are_passed() {
        let blocks = [
            rect(0.0, 0.0, 40.0, 20.0),
            rect(100.0, -20.0, 40.0, 50.0),
            rect(160.0, -40.0, 40.0, 80.0),
            rect(300.0, 0.0, 40.0, 20.0),
        ];
        let path = route(
            anchor(40.0, 10.0, Side::Right),
            anchor(300.0, 10.0, Side::Left),
            &blocks,
        );
        assert_eq!(crossings(&path, &blocks), 0);
    }

    #[test]
    fn enclosed_port_gives_the_least_bad_wire() {
        // A larger block covers the target.
        let blocks = [rect(0.0, 0.0, 40.0, 20.0), rect(150.0, -50.0, 200.0, 200.0)];
        let path = route(
            anchor(40.0, 10.0, Side::Right),
            anchor(200.0, 10.0, Side::Left),
            &blocks,
        );
        assert!(path.corners().is_empty());
    }

    #[test]
    fn random_requests_give_valid_repeatable_paths() {
        let mut rng = Rng::new(3);
        for _ in 0..5_000 {
            // The coarse grid provokes touching blocks and coinciding ports.
            let blocks: Vec<Rect> = (0..2 + rng.below(8))
                .map(|_| Rect::from_min_size(rng.point(20), Vec2::new(40.0, 30.0)))
                .collect();
            let mut port = |i: usize| {
                let side = Side::ALL[rng.below(4)];
                Anchor {
                    position: blocks[i].point_on_side(side, 0.5),
                    side,
                }
            };
            let (source, target) = (port(0), port(1));
            let path = route(source, target, &blocks);
            assert_eq!(path, route(source, target, &blocks));
        }
    }

    #[test]
    fn clear_wires_keep_their_distance() {
        let mut rng = Rng::new(4);
        let mut crossed = 0;
        for _ in 0..1_000 {
            // One block per cell, so every wire has a way around.
            let mut cells: Vec<usize> = (0..12).collect();
            rng.shuffle(&mut cells);
            let blocks: Vec<Rect> = cells[..8]
                .iter()
                .map(|&c| rect((c % 4) as f32 * 120.0, (c / 4) as f32 * 90.0, 50.0, 30.0))
                .collect();
            let port = |i: usize, side: Side| Anchor {
                position: blocks[i].point_on_side(side, 0.5),
                side,
            };
            let path = route(port(0, Side::Right), port(1, Side::Left), &blocks);
            crossed += usize::from(crossings(&path, &blocks) > 0);
        }
        assert_eq!(crossed, 0);
    }

    #[test]
    fn extreme_coordinates_terminate() {
        for value in [1e9, 1e30, f32::MAX] {
            let request = RouteRequest {
                source: anchor(value, 0.0, Side::Right),
                target: anchor(-value, value, Side::Left),
                obstacles: &[rect(-value, -value, value, value)],
                texts: &[],
                wires: &[],
                pending: &[],
                previous: None,
            };
            let _ = request.path(&SimpleRouter::default());
        }
    }

    #[test]
    fn careless_router_still_gives_a_valid_path() {
        struct Careless;
        impl Router for Careless {
            fn route(&self, _: &RouteRequest<'_>) -> Vec<Point> {
                points(&[(-50.0, 7.0), (f32::NAN, 0.0), (30.0, 90.0)])
            }
        }
        let request = RouteRequest {
            source: anchor(0.0, 0.0, Side::Right),
            target: anchor(100.0, 0.0, Side::Top),
            obstacles: &[],
            texts: &[],
            wires: &[],
            pending: &[],
            previous: None,
        };
        let path = request.path(&Careless).unwrap();
        assert_path(&path, request.source, request.target);
    }
}
