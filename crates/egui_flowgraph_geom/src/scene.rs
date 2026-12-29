//! Per-frame listing of a diagram with lookup of blocks and ports by id.

use std::collections::{HashMap, HashSet};
use std::fmt;

use crate::{
    Block, BlockOf, CanConnect, Diagram, Direction, Endpoint, EndpointOf, Point, Port, PortRefOf,
    Rect, Route, Side, Vec2, WireOf,
};

/// Position of a port on the canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Anchor {
    /// Point on the edge of the block where wires attach.
    pub position: Point,
    /// Side of the block on the canvas.
    pub side: Side,
}

impl Anchor {
    /// Returns the unit vector that points out of the block. Wires leave and
    /// enter the port along it.
    pub const fn normal(&self) -> Vec2 {
        self.side.normal()
    }
}

/// Length of the mark at a port without a wire, relative to the height of block
/// names. The widget and the SVG export use it with [`PortRef::mark`].
pub const PORT_MARK_LENGTH: f32 = 0.5;

/// Port together with its block.
#[derive(Debug, PartialEq)]
pub struct PortRef<'a, B, P, T> {
    /// Block that has the port.
    pub block: &'a Block<'a, B, P, T>,
    /// The port.
    pub port: &'a Port<'a, P, T>,
}

// Derived impls would require `Clone` or `Copy` of ids and port types.
impl<B, P, T> Clone for PortRef<'_, B, P, T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<B, P, T> Copy for PortRef<'_, B, P, T> {}

impl<B, P, T> PortRef<'_, B, P, T> {
    /// Returns the position and side of the port on the canvas.
    pub fn anchor(&self) -> Anchor {
        self.block.anchor(self.port)
    }

    /// Returns the corners of the open arrowhead that marks a port without a
    /// wire, with the tip in the middle. The arrowhead stands outside the block
    /// and points in the direction of the signal: into the block at an input,
    /// out of it at an output.
    ///
    /// `length` is the distance from the block to the outer end.
    pub fn mark(&self, length: f32) -> [Point; 3] {
        let Anchor { position, side } = self.anchor();
        let outer = position + side.normal() * length;
        let (tip, base) = match self.port.direction {
            Direction::Input => (position, outer),
            Direction::Output => (outer, position),
        };
        // The normal with its axes swapped is perpendicular to it.
        let across = Vec2::new(side.normal().y, side.normal().x) * (length * 0.7);
        [base + across, tip, base + across * -1.0]
    }
}

impl<B: Clone, P: Clone, T> PortRef<'_, B, P, T> {
    /// Returns the ids of the block and the port.
    pub fn endpoint(&self) -> Endpoint<B, P> {
        Endpoint::new(self.block.id.clone(), self.port.id.clone())
    }
}

/// Allowed connection from an output to an input.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Connection<B, P> {
    /// Output port.
    pub source: Endpoint<B, P>,
    /// Input port.
    pub target: Endpoint<B, P>,
    /// Whether the ports fit; `false` for a
    /// [mismatch](crate::CanConnect::Mismatch).
    pub fits: bool,
}

/// Endpoint that names a block or port missing from the diagram.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EndpointError<B, P> {
    /// No block has the id.
    UnknownBlock(B),
    /// The block exists and has no port with the id.
    UnknownPort(Endpoint<B, P>),
}

impl<B: fmt::Display, P: fmt::Display> fmt::Display for EndpointError<B, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EndpointError::UnknownBlock(block) => {
                write!(f, "[block error]: Unknown block `{block}`")
            }
            EndpointError::UnknownPort(Endpoint { block, port }) => {
                write!(f, "[port error]: Unknown port `{port}` on block `{block}`")
            }
        }
    }
}

impl<B, P> std::error::Error for EndpointError<B, P>
where
    B: fmt::Debug + fmt::Display,
    P: fmt::Debug + fmt::Display,
{
}

/// Blocks and wires of a [`Diagram`] during one frame, with lookup by id.
///
/// Inconsistent diagrams do not cause panics:
///
/// - [`wires`](Scene::wires) returns every wire as listed. A wire that names a
///   missing block or port gives an [`EndpointError`] from
///   [`anchor`](Scene::anchor), and has no geometry.
/// - Lookup returns the first of several blocks, ports or wires with the same
///   id.
///
/// The methods that change the scene serve the preview of an edit. They change
/// this listing only, and never the diagram.
pub struct Scene<'a, D: Diagram> {
    diagram: &'a D,
    blocks: Vec<BlockOf<'a, D>>,
    wires: Vec<WireOf<'a, D>>,
    index: HashMap<D::BlockId, usize>,
}

impl<'a, D: Diagram> Scene<'a, D> {
    /// Lists the blocks and wires of `diagram`.
    pub fn new(diagram: &'a D) -> Self {
        let blocks: Vec<_> = diagram.blocks().collect();
        let mut index = HashMap::with_capacity(blocks.len());
        for (i, block) in blocks.iter().enumerate() {
            index.entry(block.id.clone()).or_insert(i);
        }
        Self {
            diagram,
            blocks,
            wires: diagram.wires().collect(),
            index,
        }
    }

    /// Returns the diagram that the scene lists.
    pub const fn diagram(&self) -> &'a D {
        self.diagram
    }

    /// Returns the blocks in drawing order, the topmost last.
    pub fn blocks(&self) -> &[BlockOf<'a, D>] {
        &self.blocks
    }

    /// Returns the wires in drawing order, the topmost last.
    pub fn wires(&self) -> &[WireOf<'a, D>] {
        &self.wires
    }

    /// Returns the block with the id `id`; `None` if the diagram has none.
    pub fn block(&self, id: &D::BlockId) -> Option<&BlockOf<'a, D>> {
        self.index.get(id).map(|&i| &self.blocks[i])
    }

    /// Returns the wire with the id `id`; `None` if the scene has none.
    ///
    /// Searches the list, unlike [`block`](Scene::block).
    pub fn wire(&self, id: &D::WireId) -> Option<&WireOf<'a, D>> {
        self.wires.iter().find(|wire| wire.id == *id)
    }

    /// Returns the rectangles of all blocks with finite coordinates, for a
    /// [`RouteRequest`](crate::RouteRequest).
    pub fn obstacles(&self) -> Vec<Rect> {
        let rects = self.blocks.iter().map(|block| block.rect);
        rects.filter(Rect::is_finite).collect()
    }

    /// Returns the finite areas of texts outside their blocks.
    pub(crate) fn text_areas(&self) -> Vec<Rect> {
        let areas = self.blocks.iter().flat_map(|block| &block.text_areas);
        areas.copied().filter(Rect::is_finite).collect()
    }

    /// Replaces the rectangle of a block in this scene, and returns whether the
    /// block exists.
    ///
    /// The [text areas](crate::Block::text_areas) of the block move along: on each axis,
    /// an area beyond an edge keeps its distance from this edge, and any other area
    /// from the middle of the block.
    pub fn set_rect(&mut self, id: &D::BlockId, rect: Rect) -> bool {
        let block = self.index.get(id).map(|&i| &mut self.blocks[i]);
        block.map(|block| block.set_rect(rect)).is_some()
    }

    /// Replaces the route of a wire in this scene, and returns whether the wire
    /// exists.
    pub fn set_route(&mut self, id: &D::WireId, route: Route<'a>) -> bool {
        let wire = self.wires.iter_mut().find(|wire| wire.id == *id);
        wire.map(|wire| wire.route = route).is_some()
    }

    /// Removes a wire from this scene and returns it; `None` if the scene has
    /// none with the id.
    pub fn take_wire(&mut self, id: &D::WireId) -> Option<WireOf<'a, D>> {
        let index = self.wires.iter().position(|wire| wire.id == *id)?;
        Some(self.wires.remove(index))
    }

    /// Returns the port that `endpoint` names.
    ///
    /// # Errors
    ///
    /// Returns an [`EndpointError`] if the block or the port is missing.
    pub fn port(
        &self,
        endpoint: &EndpointOf<D>,
    ) -> Result<PortRefOf<'_, D>, EndpointError<D::BlockId, D::PortId>> {
        let block = self
            .block(&endpoint.block)
            .ok_or_else(|| EndpointError::UnknownBlock(endpoint.block.clone()))?;
        let port = block
            .ports
            .iter()
            .find(|port| port.id == endpoint.port)
            .ok_or_else(|| EndpointError::UnknownPort(endpoint.clone()))?;
        Ok(PortRefOf::<D> { block, port })
    }

    /// Returns the position and side on the canvas of the port that `endpoint`
    /// names.
    ///
    /// # Errors
    ///
    /// Returns an [`EndpointError`] if the block or the port is missing.
    pub fn anchor(
        &self,
        endpoint: &EndpointOf<D>,
    ) -> Result<Anchor, EndpointError<D::BlockId, D::PortId>> {
        self.port(endpoint).map(|port| port.anchor())
    }

    /// Returns the ports at which no wire ends or starts, in drawing order.
    ///
    /// A wire with a missing end is not drawn, and does not count.
    pub fn open_ports(&self) -> impl Iterator<Item = PortRefOf<'_, D>> {
        let wires = self.wires.iter();
        let complete =
            wires.filter(|wire| self.port(&wire.source).is_ok() && self.port(&wire.target).is_ok());
        let wired: HashSet<(&D::BlockId, &D::PortId)> = complete
            .flat_map(|wire| [&wire.source, &wire.target])
            .map(|end| (&end.block, &end.port))
            .collect();
        let ports = self
            .blocks
            .iter()
            .flat_map(|block| block.ports.iter().map(move |port| PortRef { block, port }));
        ports.filter(move |port| !wired.contains(&(&port.block.id, &port.port.id)))
    }

    /// Returns the connection between two ports given in either order; `None`
    /// if it is not allowed.
    ///
    /// Two inputs, two outputs and missing ports never connect.
    /// [`Diagram::can_connect`] decides in all other cases, and receives
    /// `replaced` unchanged.
    pub fn connection(
        &self,
        a: &EndpointOf<D>,
        b: &EndpointOf<D>,
        replaced: Option<&D::WireId>,
    ) -> Option<Connection<D::BlockId, D::PortId>> {
        let (a, b) = (self.port(a).ok()?, self.port(b).ok()?);
        let (source, target) = match (a.port.direction, b.port.direction) {
            (Direction::Output, Direction::Input) => (a, b),
            (Direction::Input, Direction::Output) => (b, a),
            (Direction::Input, Direction::Input) | (Direction::Output, Direction::Output) => {
                return None;
            }
        };
        let fits = match self.diagram.can_connect(source, target, replaced) {
            CanConnect::Yes => true,
            CanConnect::Mismatch => false,
            CanConnect::No => return None,
        };
        Some(Connection {
            source: source.endpoint(),
            target: target.endpoint(),
            fits,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Orientation, Rect, Route, Wire};

    #[derive(Clone, Copy, PartialEq)]
    enum Signal {
        Real,
        Bool,
    }

    type End = Endpoint<&'static str, &'static str>;

    /// Blocks with one input and one output; allows one wire per input. A `Bool`
    /// source does not fit a `Real` target, and the opposite is refused.
    struct Model {
        blocks: Vec<(&'static str, Signal)>,
        wires: Vec<(u32, End, End)>,
    }

    impl Diagram for Model {
        type BlockId = &'static str;
        type PortId = &'static str;
        type WireId = u32;
        type PortType = Signal;

        fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
            self.blocks.iter().enumerate().map(|(i, &(id, signal))| {
                let min = Point::new(100.0 * i as f32, 0.0);
                Block::new(
                    id,
                    id,
                    Rect::from_min_size(min, Vec2::new(40.0, 20.0)),
                    Orientation::Right,
                    [
                        Port::input("in", "in", 0.5, signal),
                        Port::output("out", "out", 0.5, signal),
                    ],
                )
            })
        }

        fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
            self.wires
                .iter()
                .map(|&(id, source, target)| Wire::new(id, source, target, Route::Automatic))
        }

        fn can_connect(
            &self,
            source: PortRefOf<'_, Self>,
            target: PortRefOf<'_, Self>,
            replaced: Option<&u32>,
        ) -> CanConnect {
            let is_wired = self
                .wires
                .iter()
                .any(|(id, _, end)| *end == target.endpoint() && Some(id) != replaced);
            match (source.port.port_type, target.port.port_type) {
                _ if is_wired => CanConnect::No,
                (Signal::Bool, Signal::Real) => CanConnect::Mismatch,
                (source, target) => (source == target).into(),
            }
        }
    }

    const fn end(block: &'static str, port: &'static str) -> End {
        Endpoint::new(block, port)
    }

    fn model() -> Model {
        Model {
            blocks: vec![
                ("gain", Signal::Real),
                ("sum", Signal::Real),
                ("gate", Signal::Bool),
            ],
            wires: vec![
                (1, end("gain", "out"), end("sum", "in")),
                (2, end("gain", "err"), end("motor", "in")),
            ],
        }
    }

    #[test]
    fn anchors_resolve_by_id() {
        let model = model();
        let scene = Scene::new(&model);
        let wire = &scene.wires()[0];
        let source = scene.anchor(&wire.source).unwrap();
        let target = scene.anchor(&wire.target).unwrap();
        assert_eq!(source.position, Point::new(40.0, 10.0));
        assert_eq!(source.normal(), Vec2::new(1.0, 0.0));
        assert_eq!(target.position, Point::new(100.0, 10.0));
        assert_eq!(target.normal(), Vec2::new(-1.0, 0.0));
    }

    #[test]
    fn missing_block_or_port_returns_an_error() {
        let model = model();
        let scene = Scene::new(&model);
        let wire = &scene.wires()[1];
        let port = scene.anchor(&wire.source).unwrap_err();
        assert_eq!(port, EndpointError::UnknownPort(end("gain", "err")));
        assert_eq!(
            port.to_string(),
            "[port error]: Unknown port `err` on block `gain`"
        );
        let block = scene.anchor(&wire.target).unwrap_err();
        assert_eq!(block, EndpointError::UnknownBlock("motor"));
        assert_eq!(block.to_string(), "[block error]: Unknown block `motor`");
    }

    #[test]
    fn lookup_returns_the_first_of_duplicate_blocks() {
        let mut model = model();
        model.blocks.push(("gain", Signal::Bool));
        let scene = Scene::new(&model);
        assert_eq!(scene.blocks().len(), 4);
        let found = scene.block(&"gain").unwrap();
        assert_eq!(found.name, "gain");
        assert_eq!(found.rect, scene.blocks()[0].rect);
    }

    #[test]
    fn open_ports_have_no_complete_wire() {
        let model = model();
        let scene = Scene::new(&model);
        // The wire to the missing block does not count.
        let open: Vec<End> = scene.open_ports().map(|port| port.endpoint()).collect();
        assert_eq!(
            open,
            [
                end("gain", "in"),
                end("sum", "out"),
                end("gate", "in"),
                end("gate", "out"),
            ]
        );
    }

    #[test]
    fn marks_point_along_the_signal() {
        for orientation in Orientation::ALL {
            for side in Side::ALL {
                for direction in [Direction::Input, Direction::Output] {
                    let mut port = Port::input(0, "a", 0.5, ()).on_side(side);
                    port.direction = direction;
                    let rect = Rect::from_min_size(Point::new(0.0, 0.0), Vec2::new(40.0, 20.0));
                    let block = Block::new(0, "", rect, orientation, [port]);
                    let port = PortRef {
                        block: &block,
                        port: &block.ports[0],
                    };
                    let [a, tip, b] = port.mark(6.0);
                    let base = a + (b - a) * 0.5;
                    let along = tip - base;
                    let normal = port.anchor().normal();
                    let outwards = along.x * normal.x + along.y * normal.y;
                    let expected = match direction {
                        Direction::Input => -6.0,
                        Direction::Output => 6.0,
                    };
                    assert_eq!(outwards, expected, "{orientation:?} {side:?}");
                    for point in [a, tip, b] {
                        assert!(!Rect::from_corners(point, base).overlaps(&rect));
                    }
                }
            }
        }
    }

    #[test]
    fn changes_stay_in_the_scene() {
        let model = model();
        let mut scene = Scene::new(&model);
        let rect = Rect::from_min_size(Point::new(5.0, 5.0), Vec2::new(10.0, 10.0));
        assert!(scene.set_rect(&"sum", rect));
        assert!(!scene.set_rect(&"motor", rect));
        assert_eq!(scene.block(&"sum").unwrap().rect, rect);
        let input = scene.anchor(&end("sum", "in")).unwrap();
        assert_eq!(input.position, Point::new(5.0, 10.0));

        let route = Route::from_bends(vec![Point::new(1.0, 2.0)]);
        assert!(scene.set_route(&1, route.clone()));
        assert!(!scene.set_route(&9, route.clone()));
        assert_eq!(scene.take_wire(&1).unwrap().route, route);
        assert!(scene.take_wire(&1).is_none());
        assert!(scene.wire(&1).is_none());

        let fresh = Scene::new(&model);
        assert_ne!(fresh.block(&"sum").unwrap().rect, rect);
        assert_eq!(fresh.wire(&1).unwrap().route, Route::Automatic);
    }

    #[test]
    fn connection_tells_whether_the_ports_fit() {
        let model = model();
        let scene = Scene::new(&model);
        let fits = |source, target| {
            let connection = scene.connection(&end(source, "out"), &end(target, "in"), None);
            connection.map(|connection| connection.fits)
        };
        assert_eq!(fits("sum", "gain"), Some(true));
        assert_eq!(fits("gate", "gain"), Some(false));
        assert_eq!(fits("sum", "gate"), None);
    }

    #[test]
    fn connection_orders_ports_by_direction() {
        let model = model();
        let scene = Scene::new(&model);
        let expected = Some(Connection {
            source: end("sum", "out"),
            target: end("gain", "in"),
            fits: true,
        });
        assert_eq!(
            scene.connection(&end("sum", "out"), &end("gain", "in"), None),
            expected
        );
        assert_eq!(
            scene.connection(&end("gain", "in"), &end("sum", "out"), None),
            expected
        );
    }

    #[test]
    fn refused_connections_return_none() {
        let model = model();
        let scene = Scene::new(&model);
        let refused = [
            (end("sum", "out"), end("gain", "out")),
            (end("sum", "in"), end("gain", "in")),
            (end("sum", "out"), end("gate", "in")),
            (end("sum", "out"), end("motor", "in")),
        ];
        for (a, b) in refused {
            assert_eq!(scene.connection(&a, &b, None), None, "{a:?} {b:?}");
        }
    }

    #[test]
    fn rule_can_leave_out_the_replaced_wire() {
        let model = model();
        let scene = Scene::new(&model);
        let (source, target) = (end("sum", "out"), end("sum", "in"));
        assert_eq!(scene.connection(&source, &target, None), None);
        assert!(scene.connection(&source, &target, Some(&1)).is_some());
    }
}
