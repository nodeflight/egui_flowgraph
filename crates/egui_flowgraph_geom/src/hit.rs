//! Items of a scene at a point or inside a rectangle.

use crate::{Corner, Diagram, Endpoint, Path, Point, PortRefOf, Rect, Routes, Scene};

/// Item at a point of the canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Hit<B, P, W> {
    /// Resize handle of a selected block.
    ResizeCorner {
        /// Id of the block.
        block: B,
        /// Corner that the handle moves.
        corner: Corner,
    },
    /// Port of a block.
    Port(Endpoint<B, P>),
    /// Segment of a wire.
    Wire {
        /// Id of the wire.
        wire: W,
        /// Index of the segment in [`Path::segments`].
        segment: usize,
    },
    /// Body of a block.
    Block(B),
}

/// [`Hit`] with the types of the diagram `D`.
pub type HitOf<D> = Hit<<D as Diagram>::BlockId, <D as Diagram>::PortId, <D as Diagram>::WireId>;

/// Returns the item at `point`; `None` over the empty canvas.
///
/// Small targets win over large ones, in the order of the variants of [`Hit`].
/// Resize corners exist only on blocks for which `selected` returns `true`.
/// Among items of one kind the nearest wins, and among equally near ones the
/// topmost. Blocks contain the point or not, so the topmost wins.
///
/// `tolerance` is the largest distance to a corner, a port or a wire, in canvas
/// units. A widget divides its distance in screen units by the zoom factor. The
/// tolerance does not extend blocks.
///
/// Ports and corners that lie inside a block further up are hidden and give no
/// hit. Wires are drawn above blocks and are never hidden. `routes` belongs to
/// `scene`.
pub fn hit_test<D: Diagram>(
    scene: &Scene<'_, D>,
    routes: &Routes<D::WireId>,
    point: Point,
    tolerance: f32,
    selected: impl Fn(&D::BlockId) -> bool,
) -> Option<HitOf<D>> {
    let blocks = scene.blocks();
    let mut corners = Nearest::new(tolerance);
    let mut ports = Nearest::new(tolerance);
    for (i, block) in blocks.iter().enumerate().rev() {
        if !block.rect.expanded(tolerance).contains(point) {
            continue;
        }
        if selected(&block.id) {
            for corner in Corner::ALL {
                let position = block.rect.corner(corner);
                if !is_hidden(scene, i, position) {
                    corners.offer(distance(point, position), (block, corner));
                }
            }
        }
        for port in &block.ports {
            let position = block.anchor(port).position;
            if !is_hidden(scene, i, position) {
                ports.offer(distance(point, position), (block, port));
            }
        }
    }
    if let Some((block, corner)) = corners.item {
        return Some(Hit::ResizeCorner {
            block: block.id.clone(),
            corner,
        });
    }
    if let Some((block, port)) = ports.item {
        return Some(Hit::Port(Endpoint::new(block.id.clone(), port.id.clone())));
    }

    let mut wires = Nearest::new(tolerance);
    for (i, path) in routes.iter().rev() {
        for (segment, (a, b)) in path.segments().enumerate() {
            wires.offer(distance_to_segment(point, a, b), (i, segment));
        }
    }
    if let Some((i, segment)) = wires.item
        && let Some(wire) = scene.wires().get(i)
    {
        return Some(Hit::Wire {
            wire: wire.id.clone(),
            segment,
        });
    }

    let block = blocks.iter().rev().find(|b| b.rect.contains(point))?;
    Some(Hit::Block(block.id.clone()))
}

/// Returns whether a block further up than the one at `index` covers `position`.
fn is_hidden<D: Diagram>(scene: &Scene<'_, D>, index: usize, position: Point) -> bool {
    let at = Rect::from_corners(position, position);
    let above = &scene.blocks()[index + 1..];
    above.iter().any(|block| at.overlaps(&block.rect))
}

/// Returns the nearest port for which `accept` returns `true`; `None` if there
/// is none within `tolerance` of `point`.
///
/// Finds the port that catches the end of a dragged wire. Ports covered by a
/// block further up are left out. Among equally near ports, the topmost wins.
pub fn nearest_port<'s, D: Diagram>(
    scene: &'s Scene<'_, D>,
    point: Point,
    tolerance: f32,
    accept: impl Fn(&PortRefOf<'s, D>) -> bool,
) -> Option<PortRefOf<'s, D>> {
    let mut ports = Nearest::new(tolerance);
    for (i, block) in scene.blocks().iter().enumerate().rev() {
        if !block.rect.expanded(tolerance).contains(point) {
            continue;
        }
        for port in &block.ports {
            let position = block.anchor(port).position;
            let distance = distance(point, position);
            let port = PortRefOf::<'s, D> { block, port };
            if distance <= tolerance && !is_hidden(scene, i, position) && accept(&port) {
                ports.offer(distance, port);
            }
        }
    }
    ports.item
}

/// Blocks and wires inside a rectangle, in drawing order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enclosed<B, W> {
    /// Ids of the blocks.
    pub blocks: Vec<B>,
    /// Ids of the wires.
    pub wires: Vec<W>,
}

/// Returns the blocks and wires that lie completely inside `marquee`.
///
/// Items that the rectangle only crosses are left out; touching its edge from
/// inside counts as inside. A marquee around a group of blocks therefore
/// selects the wires within the group, and not the wires that leave it.
/// `routes` belongs to `scene`.
pub fn enclosed<D: Diagram>(
    scene: &Scene<'_, D>,
    routes: &Routes<D::WireId>,
    marquee: Rect,
) -> Enclosed<D::BlockId, D::WireId> {
    let blocks = scene.blocks().iter();
    let inside = |path: &Path| path.points().iter().all(|&p| marquee.contains(p));
    Enclosed {
        blocks: blocks
            .filter(|block| marquee.contains_rect(&block.rect))
            .map(|block| block.id.clone())
            .collect(),
        wires: routes
            .iter()
            .filter(|(_, path)| inside(path))
            .filter_map(|(i, _)| Some(scene.wires().get(i)?.id.clone()))
            .collect(),
    }
}

/// Returns the smallest rectangle around all blocks and wires; `None` if there
/// are none.
///
/// Blocks without finite coordinates are left out. `routes` belongs to
/// `scene`.
pub fn bounds<D: Diagram>(scene: &Scene<'_, D>, routes: &Routes<D::WireId>) -> Option<Rect> {
    let blocks = scene.blocks().iter().map(|block| block.rect);
    let segments = routes.iter().flat_map(|(_, path)| path.segments());
    blocks
        .filter(Rect::is_finite)
        .chain(segments.map(|(a, b)| Rect::from_corners(a, b)))
        .reduce(|a, b| a.union(&b))
}

/// Nearest item within a distance. The first of equally near items stays.
struct Nearest<T> {
    limit: f32,
    item: Option<T>,
}

impl<T> Nearest<T> {
    const fn new(limit: f32) -> Self {
        Self { limit, item: None }
    }

    fn offer(&mut self, distance: f32, item: T) {
        // NaN fails both comparisons.
        if distance < self.limit || (self.item.is_none() && distance <= self.limit) {
            self.limit = distance;
            self.item = Some(item);
        }
    }
}

fn distance(a: Point, b: Point) -> f32 {
    (b.x - a.x).hypot(b.y - a.y)
}

fn distance_to_segment(point: Point, a: Point, b: Point) -> f32 {
    // The nearest point of an axis-parallel segment is found per axis.
    let nearest = Point::new(
        point.x.clamp(a.x.min(b.x), a.x.max(b.x)),
        point.y.clamp(a.y.min(b.y), a.y.max(b.y)),
    );
    distance(point, nearest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SimpleRouter;
    use crate::testing::{TestDiagram, points, rect};

    type TestHit = HitOf<TestDiagram>;

    fn hit(diagram: &TestDiagram, x: f32, y: f32, selected: &[u32]) -> Option<TestHit> {
        let scene = Scene::new(diagram);
        let mut routes = Routes::new();
        routes.update(&scene, &SimpleRouter::default());
        hit_test(&scene, &routes, Point::new(x, y), 4.0, |id| {
            selected.contains(id)
        })
    }

    /// Two blocks with a wire from (40, 10) over x = 70 to (100, 60).
    fn pair() -> TestDiagram {
        let mut diagram = TestDiagram::default();
        diagram.block(0.0, 0.0);
        diagram.block(100.0, 50.0);
        diagram.wire(0, 1);
        diagram
    }

    #[test]
    fn kinds_are_told_apart() {
        let diagram = pair();
        let port = |block, port| Some(Hit::Port(Endpoint::new(block, port)));
        assert_eq!(hit(&diagram, 20.0, 5.0, &[]), Some(Hit::Block(0)));
        assert_eq!(hit(&diagram, 43.0, 10.0, &[]), port(0, "out"));
        assert_eq!(hit(&diagram, 37.0, 12.0, &[]), port(0, "out"));
        assert_eq!(hit(&diagram, 120.0, 73.0, &[]), port(1, "trim"));
        for (x, y, segment) in [(55.0, 13.0, 0), (72.0, 40.0, 1), (85.0, 57.0, 2)] {
            let wire = Some(Hit::Wire { wire: 0, segment });
            assert_eq!(hit(&diagram, x, y, &[]), wire, "{x} {y}");
        }
        assert_eq!(hit(&diagram, 55.0, 14.5, &[]), None);
        assert_eq!(hit(&diagram, 20.0, -1.0, &[]), None);
    }

    #[test]
    fn bounds_contain_blocks_and_wires() {
        let bounds_of = |diagram: &TestDiagram| {
            let scene = Scene::new(diagram);
            let mut routes = Routes::new();
            routes.update(&scene, &SimpleRouter::default());
            bounds(&scene, &routes)
        };
        assert_eq!(bounds_of(&TestDiagram::default()), None);
        let mut diagram = pair();
        assert_eq!(bounds_of(&diagram), Some(rect(0.0, 0.0, 140.0, 70.0)));
        diagram.wires[0].bends = points(&[(60.0, -50.0), (80.0, -50.0)]);
        assert_eq!(bounds_of(&diagram), Some(rect(0.0, -50.0, 140.0, 120.0)));
        diagram.blocks[1].rect = rect(f32::NAN, 0.0, 10.0, 10.0);
        assert_eq!(bounds_of(&diagram), Some(rect(0.0, 0.0, 40.0, 20.0)));
    }

    #[test]
    fn corners_exist_on_selected_blocks() {
        let diagram = pair();
        assert_eq!(hit(&diagram, -2.0, -2.0, &[]), None);
        assert_eq!(hit(&diagram, -2.0, -2.0, &[1]), None);
        for corner in Corner::ALL {
            let at = diagram.blocks[1].rect.corner(corner);
            let expected = Some(Hit::ResizeCorner { block: 1, corner });
            assert_eq!(hit(&diagram, at.x + 1.0, at.y - 1.0, &[1]), expected);
        }
    }

    #[test]
    fn corner_wins_over_port_and_port_over_wire() {
        let mut diagram = pair();
        // The corners move to a distance of 3 from the ports.
        diagram.blocks[0].rect = rect(0.0, 7.0, 40.0, 6.0);
        let expected = Hit::ResizeCorner {
            block: 0,
            corner: Corner::TopRight,
        };
        assert_eq!(hit(&diagram, 41.0, 9.5, &[0]), Some(expected));
        let port = Hit::Port(Endpoint::new(0, "out"));
        assert_eq!(hit(&diagram, 41.0, 9.5, &[]), Some(port));
    }

    #[test]
    fn nearest_then_topmost_wins() {
        let mut diagram = pair();
        // Same path as wire 0, further up.
        diagram.wire(0, 1);
        let wire = Some(Hit::Wire {
            wire: 1,
            segment: 1,
        });
        assert_eq!(hit(&diagram, 70.0, 40.0, &[]), wire);
        // Vertical section 3 to the right of the other wire.
        diagram.wires[1].bends = points(&[(73.0, 10.0), (73.0, 60.0)]);
        let nearest = |x| match hit(&diagram, x, 40.0, &[]) {
            Some(Hit::Wire { wire, .. }) => wire,
            other => panic!("{other:?}"),
        };
        assert_eq!(nearest(70.5), 0);
        assert_eq!(nearest(71.5), 1);
        assert_eq!(nearest(72.5), 1);
    }

    #[test]
    fn block_above_hides_blocks_and_ports() {
        let mut diagram = TestDiagram::default();
        diagram.block(0.0, 0.0);
        diagram.block(30.0, -10.0);
        assert_eq!(hit(&diagram, 35.0, 5.0, &[]), Some(Hit::Block(1)));
        // The output of block 0 at (40, 10) lies on the edge of block 1.
        let visible = Some(Hit::Port(Endpoint::new(0, "out")));
        assert_eq!(hit(&diagram, 40.0, 10.0, &[]), visible);
        diagram.blocks[1].rect = rect(30.0, -10.0, 40.0, 40.0);
        assert_eq!(hit(&diagram, 41.0, 10.0, &[0]), Some(Hit::Block(1)));
        diagram.blocks.swap(0, 1);
        assert_eq!(hit(&diagram, 41.0, 10.0, &[]), visible);
    }

    #[test]
    fn nearest_accepted_port_is_found() {
        let mut diagram = pair();
        let near = |diagram: &TestDiagram, x: f32, y: f32, refused: &str| {
            let scene = Scene::new(diagram);
            let accept = |port: &PortRefOf<'_, TestDiagram>| port.port.id != refused;
            let found = nearest_port(&scene, Point::new(x, y), 12.0, accept);
            found.map(|port| (port.block.id, port.port.id))
        };
        // Inputs of block 1: `in` at (100, 60), `low` at (100, 65).
        assert_eq!(near(&diagram, 95.0, 61.0, ""), Some((1, "in")));
        assert_eq!(near(&diagram, 95.0, 64.0, ""), Some((1, "low")));
        assert_eq!(near(&diagram, 95.0, 61.0, "in"), Some((1, "low")));
        assert_eq!(near(&diagram, 85.0, 60.0, ""), None);
        diagram.block(90.0, 40.0);
        diagram.blocks[2].rect = rect(90.0, 40.0, 30.0, 40.0);
        assert_eq!(near(&diagram, 100.0, 62.0, ""), Some((2, "in")));
    }

    #[test]
    fn non_finite_input_gives_no_hit() {
        let mut diagram = pair();
        assert_eq!(hit(&diagram, f32::NAN, 10.0, &[0]), None);
        assert_eq!(hit(&diagram, f32::INFINITY, 10.0, &[0]), None);
        let nan = Point::new(f32::NAN, f32::NAN);
        diagram.blocks[0].rect = Rect::from_corners(nan, nan);
        assert_eq!(hit(&diagram, 0.0, 0.0, &[0]), None);
        let scene = Scene::new(&diagram);
        let at = Point::new(110.0, 60.0);
        let hit = |tolerance| hit_test(&scene, &Routes::new(), at, tolerance, |_| true);
        assert_eq!(hit(0.0), Some(Hit::Block(1)));
        assert_eq!(hit(-1.0), Some(Hit::Block(1)));
        assert_eq!(hit(f32::NAN), Some(Hit::Block(1)));
    }

    #[test]
    fn marquee_selects_enclosed_items() {
        let mut diagram = pair();
        let far = diagram.block(300.0, 50.0);
        diagram.wire(1, far);
        let scene = Scene::new(&diagram);
        let mut routes = Routes::new();
        routes.update(&scene, &SimpleRouter::default());
        let found = |marquee| {
            let found = enclosed(&scene, &routes, marquee);
            (found.blocks, found.wires)
        };
        assert_eq!(found(rect(0.0, 0.0, 140.0, 70.0)), (vec![0, 1], vec![0]));
        assert_eq!(found(rect(1.0, 0.0, 139.0, 70.0)), (vec![1], vec![0]));
        assert_eq!(found(rect(60.0, 0.0, 200.0, 90.0)), (vec![1], vec![]));
        assert_eq!(found(rect(5.0, 5.0, 10.0, 10.0)), (vec![], vec![]));
        assert_eq!(found(rect(f32::NAN, 0.0, f32::NAN, 10.0)), (vec![], vec![]));
    }
}
