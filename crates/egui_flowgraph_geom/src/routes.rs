//! Paths of all wires of a scene, cached between frames.

use std::cmp::Ordering;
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
/// - [`update_during_drag`](Routes::update_during_drag) reroutes only the wires
///   that changed and those in the way of moved blocks, and is meant for the frames
///   of a drag. The next `update` routes all automatic wires again.
///
/// A changed [text area](crate::Block::text_areas) counts as a changed block for
/// `update`. `update_during_drag` keeps a resting wire that a moved text covers.
///
/// The paths depend on the diagram only, and not on the order in which it lists
/// the wires. A router that considers other wires gets the ones with bends placed
/// by the user first, and then each automatic wire after all shorter ones.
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
///     routes.update(&scene, &MazeRouter::default());
///     let segments = routes.iter().flat_map(|(_, path)| path.segments());
///     segments.map(|(a, b)| (b.x - a.x).abs() + (b.y - a.y).abs()).sum()
/// }
/// ```
#[derive(Debug, Clone)]
pub struct Routes<W> {
    wires: Vec<Routed<W>>,
    basis: Option<Basis<W>>,
}

/// Inputs shared by all wires.
#[derive(Debug, Clone)]
struct Basis<W> {
    /// Rectangles of the blocks with finite coordinates.
    obstacles: Vec<Rect>,
    /// Finite areas of texts outside the blocks.
    texts: Vec<Rect>,
    router: RouterKey,
    freshness: Freshness<W>,
}

/// Identifies a router and its settings.
#[derive(Debug, Clone, Copy, PartialEq)]
struct RouterKey {
    cache_key: u64,
    /// Bits of the stub length, because a NaN never equals itself.
    stub: u32,
}

#[derive(Debug, Clone)]
enum Freshness<W> {
    /// Every path belongs to the obstacles of the basis and to the other wires.
    Settled,
    /// Paths may belong to earlier obstacles or wires.
    Dragging(Before<W>),
}

/// State from before a drag. A wire returns to its path from then as soon as
/// possible.
#[derive(Debug, Clone)]
struct Before<W> {
    wires: Vec<Routed<W>>,
    obstacles: Vec<Rect>,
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

/// What an update does with automatic wires whose ends are unchanged.
enum Plan<W> {
    /// Keeps the paths.
    Keep,
    RouteAll,
    /// Keeps the paths that are clear of moved blocks.
    Drag {
        before: Before<W>,
        /// New rectangles of the blocks that moved since the previous update.
        moved: Vec<Rect>,
        /// Rectangles of the other blocks.
        resting: Vec<Rect>,
    },
}

/// Purpose of an update.
#[derive(Clone, Copy, PartialEq)]
enum Goal {
    Settle,
    Drag,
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
    /// Routes all automatic wires if a block or a text area changed or if a drag
    /// preceded. If a wire changed, it routes all of them for a router that
    /// [depends on other wires](Router::depends_on_wires), and only the changed
    /// ones otherwise.
    pub fn update<D>(&mut self, scene: &Scene<'_, D>, router: &dyn Router) -> usize
    where
        D: Diagram<WireId = W>,
    {
        self.refresh(scene, router, Goal::Settle)
    }

    /// Updates the paths while the user drags blocks or wires, and returns the
    /// number of routed wires.
    ///
    /// Routes the wires whose ends or bends changed, and the automatic wires
    /// that a moved block covers or approaches to less than half the stub length of
    /// the router. The other wires keep their paths, and the routed ones keep clear
    /// of them. A wire returns to its path from before the drag when its ends and
    /// the moved blocks allow it. A wire within a moved group keeps its shape, if the
    /// router depends on other wires.
    ///
    /// The router receives the previous path of each wire, so that it can avoid
    /// jumps between shapes of similar quality. The paths therefore depend on the
    /// way of the drag, and [`update`](Routes::update) has to follow at its end.
    ///
    /// Routes all automatic wires if blocks were added, removed or put in
    /// another order.
    pub fn update_during_drag<D>(&mut self, scene: &Scene<'_, D>, router: &dyn Router) -> usize
    where
        D: Diagram<WireId = W>,
    {
        self.refresh(scene, router, Goal::Drag)
    }

    /// Returns the path of the wire at `index` in [`Scene::wires`]; `None` if
    /// the wire has no geometry.
    pub fn path(&self, index: usize) -> Option<&Path> {
        self.wires.get(index)?.path.as_ref()
    }

    /// Returns the path that an automatic wire between two ports takes beside the
    /// wires of this cache, for a wire that the scene does not list, such as one
    /// that the user draws; `None` if the wire has no geometry.
    ///
    /// `scene` gives the blocks. `replaced` names a wire of the cache that the new
    /// one replaces. After the application adds the wire,
    /// [`update`](Routes::update) routes all wires together and can give it another
    /// path.
    pub fn path_between<D>(
        &self,
        scene: &Scene<'_, D>,
        router: &dyn Router,
        source: Anchor,
        target: Anchor,
        replaced: Option<&W>,
    ) -> Option<Path>
    where
        D: Diagram<WireId = W>,
    {
        let others = self.wires.iter().filter(|wire| Some(&wire.id) != replaced);
        let wires: Vec<Path> = if router.depends_on_wires() {
            others.filter_map(|wire| wire.path.clone()).collect()
        } else {
            vec![]
        };
        let request = RouteRequest {
            source,
            target,
            obstacles: &scene.obstacles(),
            texts: &scene.text_areas(),
            wires: &wires,
            pending: &[],
            previous: None,
        };
        request.path(router)
    }

    /// Returns the paths in drawing order, each with the index of its wire in
    /// [`Scene::wires`].
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (usize, &Path)> {
        let paths = self.wires.iter().enumerate();
        paths.filter_map(|(i, wire)| Some((i, wire.path.as_ref()?)))
    }

    fn refresh<D>(&mut self, scene: &Scene<'_, D>, router: &dyn Router, goal: Goal) -> usize
    where
        D: Diagram<WireId = W>,
    {
        let stub = router.stub();
        let obstacles = scene.obstacles();
        let texts = scene.text_areas();
        let key = RouterKey {
            cache_key: router.cache_key(),
            stub: stub.to_bits(),
        };
        let basis = self.basis.take().filter(|basis| basis.router == key);
        if basis.is_none() {
            self.wires.clear();
        }

        let mut old = OldWires::new(std::mem::take(&mut self.wires));
        let wires: Vec<(W, Inputs, Option<Routed<W>>)> = scene
            .wires()
            .iter()
            .enumerate()
            .map(|(i, wire)| {
                let id = wire.id.clone();
                let old = old.take(i, &id);
                (id, Inputs::new(scene, wire), old)
            })
            .collect();
        let is_same = |(_, inputs, old): &(W, Inputs, Option<Routed<W>>)| {
            old.as_ref().is_some_and(|old| old.inputs == *inputs)
        };
        let wires_changed =
            router.depends_on_wires() && !(old.is_empty() && wires.iter().all(is_same));
        let plan = match basis {
            None => Plan::RouteAll,
            Some(basis) => basis.plan(&obstacles, &texts, wires_changed, goal, || {
                let listed = wires.iter().filter_map(|(.., old)| old.as_ref());
                listed.chain(old.rest()).cloned().collect()
            }),
        };

        // Paths that later wires see, and the wires that they belong to.
        let mut placed = Placed::with_capacity(wires.len());
        let mut automatic = vec![];
        let mut routed = 0;
        let mut finder = plan.finder(&obstacles, router);
        self.wires = Vec::with_capacity(wires.len());
        for (i, (id, inputs, old)) in wires.into_iter().enumerate() {
            match finder.keep(i, &id, &inputs, old) {
                Kept::Path(path) => placed.add(i, path),
                Kept::Nothing { previous } => match &inputs {
                    Inputs::Unroutable => {}
                    Inputs::Automatic { source, target } => {
                        routed += 1;
                        automatic.push(Request {
                            wire: i,
                            source: *source,
                            target: *target,
                            previous,
                        });
                    }
                    Inputs::Manual {
                        source,
                        target,
                        bends,
                    } => {
                        routed += 1;
                        placed.add(i, Path::through(*source, *target, bends, stub));
                    }
                },
            }
            self.wires.push(Routed {
                id,
                inputs,
                path: None,
            });
        }
        automatic.sort_by(Request::order);
        placed.route(&automatic, &obstacles, &texts, router);
        for (path, wire) in placed.paths.into_iter().zip(placed.wires) {
            self.wires[wire].path = Some(path);
        }
        self.basis = Some(Basis {
            obstacles,
            texts,
            router: key,
            freshness: plan.freshness(),
        });
        routed
    }
}

impl<W> Basis<W> {
    /// Returns how to update the paths for new obstacles.
    ///
    /// `wires_changed` is set if a wire was added, removed or changed, and the
    /// router considers this for the others. `wires` returns the wires of the
    /// previous update.
    fn plan(
        self,
        obstacles: &[Rect],
        texts: &[Rect],
        wires_changed: bool,
        goal: Goal,
        wires: impl FnOnce() -> Vec<Routed<W>>,
    ) -> Plan<W> {
        let unchanged = self.obstacles == obstacles && self.texts == texts && !wires_changed;
        let same_blocks = self.obstacles.len() == obstacles.len();
        match (goal, self.freshness) {
            (_, Freshness::Settled) if unchanged => Plan::Keep,
            (Goal::Drag, freshness) if same_blocks => {
                let pairs = self.obstacles.iter().zip(obstacles);
                let (resting, moved): (Vec<_>, Vec<_>) = pairs.partition(|(old, new)| old == new);
                let new = |pairs: Vec<(&Rect, &Rect)>| pairs.iter().map(|(_, new)| **new).collect();
                Plan::Drag {
                    moved: new(moved),
                    resting: new(resting),
                    before: match freshness {
                        Freshness::Dragging(before) => before,
                        Freshness::Settled => Before {
                            wires: wires(),
                            obstacles: self.obstacles,
                        },
                    },
                }
            }
            (Goal::Settle | Goal::Drag, _) => Plan::RouteAll,
        }
    }
}

impl<W: Clone + Eq + Hash> Plan<W> {
    /// Returns the state after the update.
    fn freshness(self) -> Freshness<W> {
        match self {
            Plan::Keep | Plan::RouteAll => Freshness::Settled,
            Plan::Drag { before, .. } => Freshness::Dragging(before),
        }
    }

    fn finder(&self, obstacles: &[Rect], router: &dyn Router) -> Finder<'_, W> {
        let stub = router.stub();
        match self {
            Plan::Keep => Finder::Keep,
            Plan::RouteAll => Finder::RouteAll,
            Plan::Drag {
                before,
                moved,
                resting,
            } => {
                let pairs = before.obstacles.iter().zip(obstacles);
                let displaced = pairs.filter(|(old, new)| old != new);
                Finder::Drag {
                    before: Listed::new(&before.wires),
                    // Routers keep half a stub of distance. The factor tolerates
                    // rounding.
                    moved: Clearance::new(moved.iter(), stub * 0.49),
                    group: router.depends_on_wires().then(|| {
                        // Blocks of the group can be closer than the preferred distance.
                        let mut clearance = Clearance::new(resting.iter(), stub * 0.49);
                        clearance.0.extend(moved);
                        clearance
                    }),
                    displaced: Clearance::new(displaced.map(|(_, new)| new), stub * 0.49),
                }
            }
        }
    }
}

/// Finds paths that an update keeps.
enum Finder<'a, W> {
    Keep,
    RouteAll,
    Drag {
        before: Listed<'a, W>,
        /// Blocks that moved since the previous update.
        moved: Clearance,
        /// Blocks that a wire within a moved group avoids. `None` for a router that
        /// ignores other wires: it is fast enough to route these wires.
        group: Option<Clearance>,
        /// Blocks that are not where they were before the drag.
        displaced: Clearance,
    },
}

enum Kept {
    Path(Option<Path>),
    Nothing {
        /// Path of the wire in the previous frame of the drag.
        previous: Option<Path>,
    },
}

impl<W: Clone + Eq + Hash> Finder<'_, W> {
    fn keep(&mut self, index: usize, id: &W, inputs: &Inputs, old: Option<Routed<W>>) -> Kept {
        let is_automatic = matches!(inputs, Inputs::Automatic { .. });
        let is_same = old.as_ref().is_some_and(|old| old.inputs == *inputs);
        // Bends that the user placed do not bind an automatic route.
        let was_automatic = |old: &Routed<W>| matches!(old.inputs, Inputs::Automatic { .. });
        let is_free = old.as_ref().is_some_and(was_automatic);
        let old = old.and_then(|old| old.path);
        match self {
            Finder::RouteAll if is_automatic => Kept::Nothing { previous: None },
            Finder::Drag {
                before,
                moved,
                group,
                displaced,
            } if is_automatic => {
                let before = before.get(index, id);
                let before = before.filter(|before| before.inputs == *inputs);
                if let Some(before) = before
                    && displaced.allows(before.path.as_ref())
                {
                    Kept::Path(before.path.clone())
                } else if is_same && moved.allows(old.as_ref()) {
                    Kept::Path(old)
                } else if let (Some(group), Some(old)) = (group, &old)
                    && is_free
                    && let Some(shifted) = shifted(old, inputs)
                    && group.allows(Some(&shifted))
                {
                    Kept::Path(Some(shifted))
                } else {
                    Kept::Nothing {
                        previous: old.filter(|_| is_free),
                    }
                }
            }
            _ if is_same => Kept::Path(old),
            _ => Kept::Nothing { previous: None },
        }
    }
}

/// Returns the path of a wire whose ends moved together; `None` if they did not.
fn shifted(path: &Path, inputs: &Inputs) -> Option<Path> {
    let Inputs::Automatic { source, target } = inputs else {
        return None;
    };
    let steps = [(path.source(), source), (path.target(), target)].map(|(old, new)| {
        let step = new.position - old.position;
        (step, old.side == new.side)
    });
    let [(first, is_first_side), (second, is_second_side)] = steps;
    // The tolerance covers rounding of the ports.
    let is_same = (first.x - second.x).abs() < 0.01 && (first.y - second.y).abs() < 0.01;
    let is_moved = first.x != 0.0 || first.y != 0.0;
    if !(is_same && is_moved && is_first_side && is_second_side) {
        return None;
    }
    path.translated(*source, *target)
}

/// Rectangles that a path has to avoid.
struct Clearance(Vec<Rect>);

impl Clearance {
    fn new<'a>(rects: impl Iterator<Item = &'a Rect>, distance: f32) -> Self {
        Self(rects.map(|rect| rect.expanded(distance)).collect())
    }

    /// Returns whether the path avoids all rectangles. A wire without a path does
    /// so if there are none.
    fn allows(&self, path: Option<&Path>) -> bool {
        self.0
            .iter()
            .all(|rect| path.is_some_and(|path| !path.segments().any(|(a, b)| enters(a, b, rect))))
    }
}

/// Automatic wire to route.
struct Request {
    /// Index of the wire in the scene.
    wire: usize,
    source: Anchor,
    target: Anchor,
    previous: Option<Path>,
}

impl Request {
    /// Orders wires by their geometry, the shortest first, so that the paths do not
    /// depend on the order in which the application lists the wires. Short wires
    /// have the fewest ways to go. Wires that compare equal get the same path.
    fn order(&self, other: &Self) -> Ordering {
        let key = |request: &Self| {
            let (from, to) = (request.source.position, request.target.position);
            let distance = (to.x - from.x).abs() + (to.y - from.y).abs();
            [distance, from.x, from.y, to.x, to.y]
        };
        let sides = |request: &Self| [request.source.side as u8, request.target.side as u8];
        let positions = key(self).into_iter().zip(key(other));
        positions
            .map(|(a, b)| a.total_cmp(&b))
            .find(|order| order.is_ne())
            .unwrap_or_else(|| sides(self).cmp(&sides(other)))
    }
}

/// Paths of the wires that are done, each with the index of its wire.
struct Placed {
    paths: Vec<Path>,
    wires: Vec<usize>,
}

impl Placed {
    fn with_capacity(capacity: usize) -> Self {
        Self {
            paths: Vec::with_capacity(capacity),
            wires: Vec::with_capacity(capacity),
        }
    }

    fn add(&mut self, wire: usize, path: Option<Path>) {
        if let Some(path) = path {
            self.paths.push(path);
            self.wires.push(wire);
        }
    }

    /// Routes automatic wires in the given order.
    fn route(
        &mut self,
        requests: &[Request],
        obstacles: &[Rect],
        texts: &[Rect],
        router: &dyn Router,
    ) {
        let ends = requests.iter().flat_map(|r| [r.source, r.target]);
        let ends: Vec<Anchor> = ends.collect();
        for (i, request) in requests.iter().enumerate() {
            let (wires, pending): (&[Path], &[Anchor]) = if router.depends_on_wires() {
                (&self.paths, &ends[2 * i + 2..])
            } else {
                (&[], &[])
            };
            let (source, target) = (request.source, request.target);
            let path = RouteRequest {
                source,
                target,
                obstacles,
                texts,
                wires,
                pending,
                previous: request.previous.as_ref(),
            }
            .path(router);
            self.add(request.wire, path);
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
}

impl<D: Diagram> Scene<'_, D> {
    /// Returns the path of one wire, which equals the path that
    /// [`Routes::update`] gives it; `None` if the wire has no geometry.
    ///
    /// Routes the whole diagram if the router
    /// [depends on other wires](Router::depends_on_wires). A program that needs
    /// several paths keeps a [`Routes`].
    pub fn path(&self, wire: &WireOf<'_, D>, router: &dyn Router) -> Option<Path> {
        let index = self.wires().iter().position(|other| other.id == wire.id)?;
        let mut routes = Routes::new();
        routes.update(self, router);
        routes.path(index).cloned()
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

    /// Returns whether all wires were taken.
    fn is_empty(&self) -> bool {
        self.rest().next().is_none()
    }

    /// Returns the wires that were not taken.
    fn rest(&self) -> impl Iterator<Item = &Routed<W>> {
        self.wires.iter().flatten()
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

/// Wires from before a drag, found like [`OldWires`].
struct Listed<'a, W> {
    wires: &'a [Routed<W>],
    by_id: Option<HashMap<&'a W, usize>>,
}

impl<'a, W: Eq + Hash> Listed<'a, W> {
    const fn new(wires: &'a [Routed<W>]) -> Self {
        Self { wires, by_id: None }
    }

    fn get(&mut self, index: usize, id: &W) -> Option<&'a Routed<W>> {
        if let Some(wire) = self.wires.get(index)
            && wire.id == *id
        {
            return Some(wire);
        }
        let wires = self.wires;
        let by_id = self.by_id.get_or_insert_with(|| {
            let wires = wires.iter().enumerate();
            wires.map(|(i, wire)| (&wire.id, i)).collect()
        });
        by_id.get(id).map(|&i| &wires[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Rng, TestDiagram, assert_path, points, rect};
    use crate::{MazeRouter, SimpleRouter, Vec2};

    fn fresh(diagram: &TestDiagram) -> Vec<Option<Path>> {
        fresh_with(diagram, &SimpleRouter::default())
    }

    fn fresh_with(diagram: &TestDiagram, router: &dyn Router) -> Vec<Option<Path>> {
        let mut routes = Routes::new();
        routes.update(&Scene::new(diagram), router);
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
        // Away again: the wire returns to its path without routing.
        diagram.blocks[lone as usize].rect = rect(250.0, 500.0, 40.0, 20.0);
        assert_eq!(drag(&mut routes, &diagram), 0);
        assert_eq!(paths(&routes), fresh(&diagram));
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
        let routers: [&dyn Router; 2] = [&SimpleRouter::default(), &MazeRouter::default()];
        for router in routers {
            let single = scene.wires().iter().map(|wire| scene.path(wire, router));
            let single: Vec<_> = single.collect();
            assert_eq!(single, fresh_with(&diagram, router));
        }
    }

    #[test]
    fn dependent_wires_route_together_except_during_a_drag() {
        let router = MazeRouter::default();
        let mut diagram = chain(5);
        let mut routes = Routes::new();
        let update = |routes: &mut Routes<u32>, diagram: &TestDiagram| {
            let routed = routes.update(&Scene::new(diagram), &router);
            assert_eq!(paths(routes), fresh_with(diagram, &router));
            routed
        };
        assert_eq!(update(&mut routes, &diagram), 4);
        assert_eq!(update(&mut routes, &diagram), 0);
        // Another order changes nothing.
        diagram.wires.rotate_left(1);
        assert_eq!(update(&mut routes, &diagram), 0);

        let before = paths(&routes);
        let added = diagram.wire(3, 0);
        let scene = Scene::new(&diagram);
        assert_eq!(routes.update_during_drag(&scene, &router), 1);
        assert_eq!(paths(&routes)[..4], before);
        assert_eq!(update(&mut routes, &diagram), 5);
        assert_eq!(update(&mut routes, &diagram), 0);

        diagram.wires.retain(|wire| wire.id != added);
        assert_eq!(update(&mut routes, &diagram), 4);
        assert_eq!(paths(&routes), before);
        // The user places bends.
        diagram.wires[0].bends = points(&[(160.0, 10.0), (160.0, 60.0)]);
        assert_eq!(update(&mut routes, &diagram), 4);
    }

    #[test]
    fn wires_return_to_their_paths_within_a_drag() {
        let mut rng = Rng::new(12);
        let router = MazeRouter::default();
        for _ in 0..20 {
            let mut diagram = TestDiagram::random(&mut rng, 20, 35);
            let mut routes = Routes::new();
            routes.update(&Scene::new(&diagram), &router);
            let before = paths(&routes);
            let block = rng.below(20);
            let start = diagram.blocks[block].rect;
            for _ in 0..4 {
                let step = rng.point(20) - Point::new(100.0, 100.0);
                diagram.blocks[block].rect = start.translated(step);
                routes.update_during_drag(&Scene::new(&diagram), &router);
            }
            diagram.blocks[block].rect = start;
            routes.update_during_drag(&Scene::new(&diagram), &router);
            assert_eq!(paths(&routes), before);
        }
    }

    #[test]
    fn group_takes_its_wires_along() {
        let router = MazeRouter::default();
        let mut diagram = chain(3);
        diagram.block(300.0, 200.0);
        diagram.move_block(1, Vec2::new(0.0, 60.0));
        let mut routes = Routes::new();
        routes.update(&Scene::new(&diagram), &router);
        let corners = routes.path(0).unwrap().corners().to_vec();
        assert_eq!(corners.len(), 2);
        let step = Vec2::new(0.3, 7.7);
        diagram.move_block(0, step);
        diagram.move_block(1, step);
        // Only the wire that leaves the group is routed.
        let routed = routes.update_during_drag(&Scene::new(&diagram), &router);
        assert_eq!(routed, 1);
        for (new, old) in routes.path(0).unwrap().corners().iter().zip(corners) {
            let rest = *new - (old + step);
            assert!(rest.x.abs() + rest.y.abs() < 0.01, "{new:?}");
        }
        // A block in the way makes the router choose again.
        diagram.blocks[3].rect = rect(65.0, 30.0, 10.0, 40.0);
        diagram.move_block(0, step);
        diagram.move_block(1, step);
        let scene = Scene::new(&diagram);
        routes.update_during_drag(&scene, &router);
        let blocks = scene.obstacles();
        let mut segments = routes.path(0).unwrap().segments();
        assert!(segments.all(|(a, b)| !blocks.iter().any(|rect| enters(a, b, rect))));
    }

    #[test]
    fn new_wire_keeps_clear_of_the_others() {
        let mut diagram = TestDiagram::default();
        for (x, y) in [(0.0, 0.0), (0.0, 40.0), (200.0, 100.0), (200.0, 140.0)] {
            diagram.block(x, y);
        }
        let old = diagram.wire(0, 2);
        let scene = Scene::new(&diagram);
        let router = MazeRouter::default();
        let mut routes = Routes::new();
        routes.update(&scene, &router);
        let anchor = |block, port| scene.anchor(&crate::Endpoint::new(block, port)).unwrap();
        let (source, target) = (anchor(1, "out"), anchor(3, "in"));
        let between = |routes: &Routes<u32>, replaced| {
            let path = routes.path_between(&scene, &router, source, target, replaced);
            path.unwrap()
        };
        let beside = between(&routes, None);
        let alone = between(&Routes::new(), None);
        assert_ne!(beside, alone);
        let x = routes.path(0).unwrap().corners()[0].x;
        assert!((beside.corners()[0].x - x).abs() >= 8.0);
        assert_eq!(between(&routes, Some(&old)), alone);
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
    fn changed_text_areas_route_again() {
        let router = MazeRouter::default();
        let mut diagram = TestDiagram::default();
        diagram.block(0.0, 0.0);
        diagram.block(140.0, 100.0);
        let named = diagram.block(70.0, 300.0) as usize;
        diagram.wire(0, 1);
        let mut routes = Routes::new();
        let update = |routes: &mut Routes<u32>, diagram: &TestDiagram| {
            let routed = routes.update(&Scene::new(diagram), &router);
            assert_eq!(paths(routes), fresh_with(diagram, &router));
            routed
        };
        assert_eq!(update(&mut routes, &diagram), 1);
        let without = paths(&routes);

        // Areas that are not finite count as none.
        let infinite = Point::new(f32::INFINITY, f32::NAN);
        diagram.blocks[named].text_areas = vec![Rect::from_corners(infinite, infinite)];
        assert_eq!(update(&mut routes, &diagram), 0);

        diagram.blocks[named].text_areas = vec![rect(70.0, 50.0, 40.0, 12.0)];
        assert_eq!(update(&mut routes, &diagram), 1);
        assert_eq!(update(&mut routes, &diagram), 0);
        let around = paths(&routes);
        assert_ne!(around, without);
        // A wire that the diagram does not contain yet avoids them as well.
        let scene = Scene::new(&diagram);
        let (source, target) = (&scene.wires()[0].source, &scene.wires()[0].target);
        let ends = [source, target].map(|end| scene.anchor(end).unwrap());
        let drawn = Routes::new().path_between(&scene, &router, ends[0], ends[1], None::<&u32>);
        assert_eq!(drawn, around[0]);

        diagram.blocks[named].text_areas.clear();
        assert_eq!(update(&mut routes, &diagram), 1);
        assert_eq!(paths(&routes), without);
    }

    #[test]
    fn dragged_text_moves_wires_at_the_end_of_the_drag() {
        let router = MazeRouter::default();
        let mut diagram = TestDiagram::default();
        diagram.block(0.0, 0.0);
        diagram.block(140.0, 100.0);
        let named = diagram.block(70.0, 300.0);
        diagram.blocks[named as usize].text_areas = vec![rect(70.0, 212.0, 40.0, 12.0)];
        diagram.wire(0, 1);
        let mut routes = Routes::new();
        routes.update(&Scene::new(&diagram), &router);
        let before = paths(&routes);

        // The text covers the wire, and the block stays away from it.
        let mut scene = Scene::new(&diagram);
        let moved = diagram.blocks[named as usize].rect;
        assert!(scene.set_rect(&named, moved.translated(Vec2::new(0.0, -162.0))));
        let text = scene.text_areas()[0];
        assert_eq!(text, rect(70.0, 50.0, 40.0, 12.0));
        let crosses = |routes: &Routes<u32>| {
            let mut segments = routes.path(0).unwrap().segments();
            segments.any(|(a, b)| enters(a, b, &text))
        };
        assert_eq!(routes.update_during_drag(&scene, &router), 0);
        assert_eq!(paths(&routes), before);
        assert!(crosses(&routes));

        assert_eq!(routes.update(&scene, &router), 1);
        assert!(!crosses(&routes));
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
        let routers: [&dyn Router; 2] = [&SimpleRouter::default(), &MazeRouter::default()];
        for router in routers {
            random_edits(router);
        }
    }

    fn random_edits(router: &dyn Router) {
        let mut rng = Rng::new(5);
        for _ in 0..30 {
            let mut diagram = TestDiagram::random(&mut rng, 20, 35);
            let mut routes = Routes::new();
            for _ in 0..6 {
                let block = rng.below(20) as u32;
                for _ in 0..rng.below(5) {
                    let step = rng.point(9) - Point::new(40.0, 40.0);
                    diagram.move_block(block, step);
                    routes.update_during_drag(&Scene::new(&diagram), router);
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
                let scene = Scene::new(&diagram);
                routes.update(&scene, router);
                assert_eq!(paths(&routes), fresh_with(&diagram, router));
                assert_eq!(routes.update(&scene, router), 0);
            }
        }
    }
}
