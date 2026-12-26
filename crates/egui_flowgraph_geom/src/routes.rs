//! Paths of all wires of a scene, cached between frames.

use std::collections::HashMap;
use std::hash::Hash;

use crate::router::enters;
use crate::{Anchor, Diagram, Path, Point, Rect, Route, RouteRequest, Router, Scene, WireOf};

/// Paths of the wires of a [`Scene`], indexed like [`Scene::wires`].
///
/// This is derived data: the caller keeps one value between frames to save
/// time and does not store it with the diagram.
///
/// - [`update`](Routes::update) gives the same paths as a routing from
///   scratch.
/// - [`update_during_drag`](Routes::update_during_drag) reroutes only wires
///   near blocks that moved, and is meant for the frames of a block drag. The
///   next `update` routes all automatic wires again.
///
/// Both return the number of wires they routed, which is zero for an unchanged
/// scene. Both route every wire again when the router is replaced, which they
/// detect by [`Router::cache_key`] and [`Router::stub`].
///
/// Wires with a missing end or a position that is not finite have no path.
///
/// # Example
///
/// ```
/// # use egui_flowgraph_geom::*;
/// fn wire_length<D: Diagram>(diagram: &D, routes: &mut Routes<D::WireId>) -> f32 {
///     let scene = Scene::new(diagram);
///     routes.update(&scene, &SimpleRouter::default());
///     let segments = routes.iter().flat_map(|(_, path)| path.segments());
///     segments.map(|(a, b)| (b.x - a.x).abs() + (b.y - a.y).abs()).sum()
/// }
/// ```
#[derive(Debug, Clone)]
pub struct Routes<W> {
    wires: Vec<Routed<W>>,
    basis: Option<Basis>,
}

/// Inputs shared by all wires.
#[derive(Debug, Clone)]
struct Basis {
    /// Rectangles of the blocks with finite coordinates.
    obstacles: Vec<Rect>,
    router: RouterKey,
    freshness: Freshness,
}

/// Identifies a router and its settings.
#[derive(Debug, Clone, Copy, PartialEq)]
struct RouterKey {
    cache_key: u64,
    /// Bits of the stub length, because a NaN never equals itself.
    stub: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Freshness {
    /// Every path belongs to the obstacles of the basis.
    Settled,
    /// Paths away from moved blocks may belong to earlier obstacles.
    Dragging,
}

#[derive(Debug, Clone)]
struct Routed<W> {
    id: W,
    inputs: Inputs,
    path: Option<Path>,
}

/// Routing inputs of one wire.
#[derive(Debug, Clone, PartialEq)]
enum Inputs {
    /// An end is missing or has no usable position.
    Unroutable,
    Automatic {
        source: Anchor,
        target: Anchor,
    },
    Manual {
        source: Anchor,
        target: Anchor,
        /// Without the bends that are not finite: NaN never compares equal, so
        /// it would route the wire again in every frame.
        bends: Vec<Point>,
    },
}

/// Automatic wires that need a new path although their ends are unchanged.
enum Affected {
    None,
    /// Wires near one of the rectangles.
    Near(Vec<Rect>),
    All,
}

impl<W> Default for Routes<W> {
    fn default() -> Self {
        Self {
            wires: vec![],
            basis: None,
        }
    }
}

impl<W: Clone + Eq + Hash> Routes<W> {
    /// Creates an empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Removes all paths, so that the next update routes every wire.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Updates the paths to `scene` and returns the number of routed wires.
    ///
    /// Routes all automatic wires if a block changed or if a drag preceded,
    /// and otherwise only the wires whose ends or bends changed.
    pub fn update<D>(&mut self, scene: &Scene<'_, D>, router: &dyn Router) -> usize
    where
        D: Diagram<WireId = W>,
    {
        self.refresh(scene, router, Freshness::Settled)
    }

    /// Updates the paths while the user drags blocks, and returns the number of
    /// routed wires.
    ///
    /// Routes the wires whose ends or bends changed, and the automatic wires
    /// that cross a moved block or pass it within the stub length of the
    /// router, at its old or new position. The other wires keep their paths,
    /// so [`update`](Routes::update) has to follow when the drag ends.
    ///
    /// Routes all automatic wires if blocks were added, removed or put in
    /// another order.
    pub fn update_during_drag<D>(&mut self, scene: &Scene<'_, D>, router: &dyn Router) -> usize
    where
        D: Diagram<WireId = W>,
    {
        self.refresh(scene, router, Freshness::Dragging)
    }

    /// Returns the path of the wire at `index` in [`Scene::wires`]; `None` if
    /// the wire has no geometry.
    pub fn path(&self, index: usize) -> Option<&Path> {
        self.wires.get(index)?.path.as_ref()
    }

    /// Returns the paths in drawing order, each with the index of its wire in
    /// [`Scene::wires`].
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (usize, &Path)> {
        let paths = self.wires.iter().enumerate();
        paths.filter_map(|(i, wire)| Some((i, wire.path.as_ref()?)))
    }

    fn refresh<D>(&mut self, scene: &Scene<'_, D>, router: &dyn Router, goal: Freshness) -> usize
    where
        D: Diagram<WireId = W>,
    {
        let stub = router.stub();
        let obstacles = scene.obstacles();

        let key = RouterKey {
            cache_key: router.cache_key(),
            stub: stub.to_bits(),
        };
        self.basis.take_if(|basis| basis.router != key);
        let (affected, freshness) = match &self.basis {
            None => {
                self.wires.clear();
                (Affected::All, Freshness::Settled)
            }
            Some(basis) => basis.compare(&obstacles, goal),
        };

        let mut old = OldWires::new(std::mem::take(&mut self.wires));
        let mut routed = 0;
        self.wires = scene
            .wires()
            .iter()
            .enumerate()
            .map(|(i, wire)| {
                let inputs = Inputs::new(scene, wire);
                if let Some(old) = old.take(i, &wire.id)
                    && old.inputs == inputs
                    && !affected.includes(&old, stub)
                {
                    return old;
                }
                if inputs != Inputs::Unroutable {
                    routed += 1;
                }
                Routed {
                    id: wire.id.clone(),
                    path: inputs.path(&obstacles, router),
                    inputs,
                }
            })
            .collect();
        self.basis = Some(Basis {
            obstacles,
            router: key,
            freshness,
        });
        routed
    }
}

impl Basis {
    /// Returns the wires to reroute for new obstacles, and the state that
    /// follows.
    fn compare(&self, obstacles: &[Rect], goal: Freshness) -> (Affected, Freshness) {
        let unchanged = self.obstacles == obstacles;
        match (goal, self.freshness) {
            (_, Freshness::Settled) if unchanged => (Affected::None, Freshness::Settled),
            (Freshness::Settled, _) => (Affected::All, Freshness::Settled),
            (Freshness::Dragging, _) if self.obstacles.len() != obstacles.len() => {
                (Affected::All, Freshness::Settled)
            }
            (Freshness::Dragging, _) => {
                let pairs = self.obstacles.iter().zip(obstacles);
                let moved = pairs.filter(|(old, new)| old != new);
                let rects = moved.flat_map(|(old, new)| [*old, *new]).collect();
                (Affected::Near(rects), Freshness::Dragging)
            }
        }
    }
}

impl Affected {
    fn includes<W>(&self, wire: &Routed<W>, stub: f32) -> bool {
        let Inputs::Automatic { .. } = wire.inputs else {
            return false;
        };
        match (self, &wire.path) {
            (Affected::None, _) => false,
            (Affected::All, _) => true,
            (Affected::Near(rects), None) => !rects.is_empty(),
            // Detours pass a block at the stub length. The factor includes them
            // despite rounding.
            (Affected::Near(rects), Some(path)) => rects.iter().any(|rect| {
                let near = rect.expanded(stub * 1.01);
                path.segments().any(|(a, b)| enters(a, b, &near))
            }),
        }
    }
}

impl Inputs {
    fn new<D: Diagram>(scene: &Scene<'_, D>, wire: &WireOf<'_, D>) -> Self {
        let (Ok(source), Ok(target)) = (scene.anchor(&wire.source), scene.anchor(&wire.target))
        else {
            return Inputs::Unroutable;
        };
        if !source.position.is_finite() || !target.position.is_finite() {
            return Inputs::Unroutable;
        }
        match &wire.route {
            Route::Automatic => Inputs::Automatic { source, target },
            Route::Manual(bends) => {
                let finite = bends.points().iter().copied().filter(|b| b.is_finite());
                Inputs::Manual {
                    source,
                    target,
                    bends: finite.collect(),
                }
            }
        }
    }

    fn path(&self, obstacles: &[Rect], router: &dyn Router) -> Option<Path> {
        match self {
            Inputs::Unroutable => None,
            Inputs::Automatic { source, target } => {
                let request = RouteRequest {
                    source: *source,
                    target: *target,
                    obstacles,
                };
                request.path(router)
            }
            Inputs::Manual {
                source,
                target,
                bends,
            } => Path::through(*source, *target, bends, router.stub()),
        }
    }
}

impl<D: Diagram> Scene<'_, D> {
    /// Returns the path of one wire, which equals the path that
    /// [`Routes::update`] gives it; `None` if the wire has no geometry.
    ///
    /// [`Routes`] is faster for all wires of a diagram.
    pub fn path(&self, wire: &WireOf<'_, D>, router: &dyn Router) -> Option<Path> {
        Inputs::new(self, wire).path(&self.obstacles(), router)
    }
}

/// Wires of the previous update. Finds them by index while the list is
/// unchanged, and by id otherwise.
struct OldWires<W> {
    wires: Vec<Option<Routed<W>>>,
    by_id: Option<HashMap<W, usize>>,
}

impl<W: Clone + Eq + Hash> OldWires<W> {
    fn new(wires: Vec<Routed<W>>) -> Self {
        Self {
            wires: wires.into_iter().map(Some).collect(),
            by_id: None,
        }
    }

    fn take(&mut self, index: usize, id: &W) -> Option<Routed<W>> {
        if let Some(slot) = self.wires.get_mut(index)
            && slot.as_ref().is_some_and(|wire| wire.id == *id)
        {
            return slot.take();
        }
        let wires = &self.wires;
        let by_id = self.by_id.get_or_insert_with(|| {
            let remaining = wires.iter().enumerate();
            remaining
                .filter_map(|(i, wire)| Some((wire.as_ref()?.id.clone(), i)))
                .collect()
        });
        self.wires[*by_id.get(id)?].take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Rng, TestDiagram, assert_path, points, rect};
    use crate::{SimpleRouter, Vec2};

    fn fresh(diagram: &TestDiagram) -> Vec<Option<Path>> {
        let scene = Scene::new(diagram);
        let mut routes = Routes::new();
        routes.update(&scene, &SimpleRouter::default());
        paths(&routes)
    }

    fn paths(routes: &Routes<u32>) -> Vec<Option<Path>> {
        routes.wires.iter().map(|wire| wire.path.clone()).collect()
    }

    fn update(routes: &mut Routes<u32>, diagram: &TestDiagram) -> usize {
        routes.update(&Scene::new(diagram), &SimpleRouter::default())
    }

    fn drag(routes: &mut Routes<u32>, diagram: &TestDiagram) -> usize {
        routes.update_during_drag(&Scene::new(diagram), &SimpleRouter::default())
    }

    /// Row of blocks, each wired to the next.
    fn chain(n: u32) -> TestDiagram {
        let mut diagram = TestDiagram::default();
        for i in 0..n {
            diagram.block(i as f32 * 100.0, 0.0);
        }
        for i in 1..n {
            diagram.wire(i - 1, i);
        }
        diagram
    }

    #[test]
    fn unchanged_frames_route_nothing() {
        let diagram = chain(5);
        let mut routes = Routes::new();
        assert_eq!(update(&mut routes, &diagram), 4);
        assert_eq!(update(&mut routes, &diagram), 0);
        assert_eq!(drag(&mut routes, &diagram), 0);
        assert_eq!(update(&mut routes, &diagram), 0);
    }

    #[test]
    fn drag_routes_attached_and_crossed_wires() {
        let mut diagram = chain(6);
        let lone = diagram.block(0.0, 500.0);
        let mut routes = Routes::new();
        update(&mut routes, &diagram);

        // Far from all wires.
        diagram.blocks[lone as usize].rect = rect(50.0, 500.0, 40.0, 20.0);
        assert_eq!(drag(&mut routes, &diagram), 0);
        // Onto the wire from block 2 to block 3.
        diagram.blocks[lone as usize].rect = rect(250.0, 0.0, 40.0, 20.0);
        assert_eq!(drag(&mut routes, &diagram), 1);
        assert_eq!(drag(&mut routes, &diagram), 0);
        // Away again: the old position counts.
        diagram.blocks[lone as usize].rect = rect(250.0, 500.0, 40.0, 20.0);
        assert_eq!(drag(&mut routes, &diagram), 1);
        // A connected block takes both of its wires along.
        diagram.move_block(5, Vec2::new(0.0, 30.0));
        assert_eq!(drag(&mut routes, &diagram), 1);
        diagram.move_block(4, Vec2::new(0.0, 5.0));
        assert_eq!(drag(&mut routes, &diagram), 2);

        assert_eq!(update(&mut routes, &diagram), 5);
        assert_eq!(update(&mut routes, &diagram), 0);
        assert_eq!(paths(&routes), fresh(&diagram));
    }

    #[test]
    fn single_path_equals_the_cached_one() {
        let mut rng = Rng::new(11);
        let mut diagram = TestDiagram::random(&mut rng, 20, 35);
        diagram.wires[4].bends = vec![rng.point(60)];
        diagram.wire(0, 99);
        let scene = Scene::new(&diagram);
        let router = SimpleRouter::default();
        let single = scene.wires().iter().map(|wire| scene.path(wire, &router));
        assert_eq!(single.collect::<Vec<_>>(), fresh(&diagram));
    }

    #[test]
    fn preview_equals_the_changed_diagram() {
        let mut diagram = chain(4);
        let bends = points(&[(60.0, 10.0), (60.0, 50.0), (90.0, 50.0), (90.0, 10.0)]);
        let step = Vec2::new(10.0, 30.0);
        let mut scene = Scene::new(&diagram);
        let rect = scene.block(&2).unwrap().rect.translated(step);
        assert!(scene.set_rect(&2, rect));
        assert!(scene.set_route(&0, Route::from_bends(bends.clone())));
        let mut routes = Routes::new();
        routes.update(&scene, &SimpleRouter::default());

        diagram.move_block(2, step);
        diagram.wires[0].bends = bends;
        assert_eq!(paths(&routes), fresh(&diagram));
    }

    #[test]
    fn new_wire_routes_alone() {
        let mut diagram = chain(5);
        let mut routes = Routes::new();
        update(&mut routes, &diagram);
        diagram.wire(3, 0);
        diagram.wires.rotate_right(1);
        assert_eq!(update(&mut routes, &diagram), 1);
        assert_eq!(paths(&routes), fresh(&diagram));
        diagram.wires.remove(0);
        assert_eq!(update(&mut routes, &diagram), 0);
        assert_eq!(paths(&routes), fresh(&diagram));
    }

    #[test]
    fn manual_wire_keeps_its_bends_when_a_block_moves() {
        let mut diagram = chain(2);
        diagram.wires[0].bends = points(&[(60.0, 10.0), (60.0, 50.0), (90.0, 50.0), (90.0, 10.0)]);
        let mut routes = Routes::new();
        update(&mut routes, &diagram);
        diagram.move_block(0, Vec2::new(0.0, -20.0));
        assert_eq!(drag(&mut routes, &diagram), 1);
        assert_eq!(
            routes.path(0).unwrap().corners(),
            points(&[(60.0, -10.0), (60.0, 50.0), (90.0, 50.0), (90.0, 10.0)])
        );
        // Blocks elsewhere do not affect it.
        let other = diagram.block(60.0, 20.0);
        assert_eq!(update(&mut routes, &diagram), 0);
        diagram.move_block(other, Vec2::new(5.0, 0.0));
        assert_eq!(update(&mut routes, &diagram), 0);
    }

    /// Turns once at a fraction of the distance.
    struct Turn(f32);

    impl Router for Turn {
        fn route(&self, request: &RouteRequest<'_>) -> Vec<Point> {
            let (from, to) = (request.source.position, request.target.position);
            let x = from.x + (to.x - from.x) * self.0;
            vec![Point::new(x, from.y), Point::new(x, to.y)]
        }

        fn cache_key(&self) -> u64 {
            self.0.to_bits().into()
        }
    }

    #[test]
    fn replaced_router_routes_everything() {
        struct Direct;
        impl Router for Direct {
            fn route(&self, _: &RouteRequest<'_>) -> Vec<Point> {
                vec![]
            }
        }

        let diagram = chain(4);
        let scene = Scene::new(&diagram);
        let mut routes = Routes::new();
        let routers: [&dyn Router; 4] =
            [&SimpleRouter::default(), &Direct, &Turn(0.5), &Turn(0.25)];
        for router in routers {
            assert_eq!(routes.update(&scene, router), 3);
            assert_eq!(routes.update(&scene, router), 0);
        }
        assert_eq!(routes.update_during_drag(&scene, routers[0]), 3);
    }

    #[test]
    fn changed_stub_and_clear_route_everything() {
        let diagram = chain(4);
        let scene = Scene::new(&diagram);
        let mut routes = Routes::new();
        update(&mut routes, &diagram);
        assert_eq!(routes.update(&scene, &SimpleRouter { stub: 8.0 }), 3);
        assert_eq!(routes.update(&scene, &SimpleRouter { stub: 8.0 }), 0);
        routes.clear();
        assert_eq!(routes.update(&scene, &SimpleRouter { stub: 8.0 }), 3);
        let nan = SimpleRouter { stub: f32::NAN };
        assert_eq!(routes.update(&scene, &nan), 3);
        assert_eq!(routes.update(&scene, &nan), 0);
    }

    #[test]
    fn missing_ends_and_non_finite_coordinates_have_no_path() {
        let mut diagram = chain(4);
        diagram.wire(0, 99);
        diagram.wires[1].bends = points(&[(f32::NAN, 0.0), (170.0, 40.0)]);
        let mut routes = Routes::new();
        assert_eq!(update(&mut routes, &diagram), 3);
        assert_eq!(routes.path(3), None);
        assert_eq!(routes.path(99), None);
        assert_eq!(update(&mut routes, &diagram), 0);

        let good = diagram.blocks[3].rect;
        for value in [f32::NAN, f32::INFINITY] {
            diagram.blocks[3].rect =
                Rect::from_corners(Point::new(value, value), Point::new(value, value));
            update(&mut routes, &diagram);
            assert_eq!(routes.path(2), None);
            assert!(routes.path(0).is_some());
            assert_eq!(update(&mut routes, &diagram), 0);
        }
        // The path returns with the coordinates.
        diagram.blocks[3].rect = good;
        assert!(update(&mut routes, &diagram) > 0);
        assert!(routes.path(2).is_some());
        assert_eq!(paths(&routes), fresh(&diagram));
    }

    #[test]
    fn random_edits_end_in_the_fresh_routing() {
        let mut rng = Rng::new(5);
        for _ in 0..40 {
            let mut diagram = TestDiagram::random(&mut rng, 20, 35);
            let mut routes = Routes::new();
            for _ in 0..6 {
                let block = rng.below(20) as u32;
                for _ in 0..rng.below(5) {
                    let step = rng.point(9) - Point::new(40.0, 40.0);
                    diagram.move_block(block, step);
                    drag(&mut routes, &diagram);
                    for (i, wire) in diagram.wires.iter().enumerate() {
                        // Stale paths still end at the ports.
                        let scene = Scene::new(&diagram);
                        let source = scene.anchor(&wire.source).unwrap();
                        let target = scene.anchor(&wire.target).unwrap();
                        assert_path(routes.path(i).unwrap(), source, target);
                    }
                }
                match rng.below(4) {
                    0 => diagram.blocks.rotate_left(1),
                    1 => diagram.wires.rotate_left(3),
                    2 => {
                        let bend = rng.point(60);
                        let i = rng.below(diagram.wires.len());
                        diagram.wires[i].bends = vec![bend];
                    }
                    _ => {}
                }
                update(&mut routes, &diagram);
                assert_eq!(paths(&routes), fresh(&diagram));
                assert_eq!(update(&mut routes, &diagram), 0);
            }
        }
    }
}
