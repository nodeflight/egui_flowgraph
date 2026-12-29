//! Diagram description that the application lists per frame.

use std::borrow::Cow;
use std::hash::Hash;

use crate::{Anchor, Orientation, Point, PortRef, Rect, Side, Vec2};

/// Smallest width and height of a block that the user resizes, unless
/// [`Diagram::min_size`] returns another.
pub const DEFAULT_MIN_SIZE: Vec2 = Vec2::new(20.0, 20.0);

/// Diagram that the application owns.
///
/// The library calls [`blocks`](Diagram::blocks) and [`wires`](Diagram::wires)
/// once per frame through [`Scene::new`](crate::Scene::new) and keeps no copy
/// between frames. Names and bends are borrowed from the application where
/// possible. Ids are cloned, so small ids such as integers cost least.
///
/// The [crate documentation](crate) contains an example.
pub trait Diagram {
    /// Identifies a block. Unique within the diagram.
    type BlockId: Clone + Eq + Hash;
    /// Identifies a port. Unique within its block, across inputs and outputs.
    type PortId: Clone + Eq + Hash;
    /// Identifies a wire. Unique within the diagram.
    type WireId: Clone + Eq + Hash;
    /// Type of a port, such as the type of the signal it carries. The library
    /// passes it to [`can_connect`](Diagram::can_connect) and does not
    /// interpret it.
    type PortType;

    /// Lists the blocks in drawing order, the topmost last.
    fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>>;

    /// Lists the wires in drawing order, the topmost last.
    fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>>;

    /// Decides whether a wire from `source` to `target` is allowed.
    ///
    /// `source` is always an output and `target` an input. All other rules
    /// belong to the application, including matching types, one wire per
    /// input, and feedback to the same block.
    ///
    /// `replaced` names the existing wire whose end the user moves, and is
    /// `None` for a new wire. A rule that counts wires leaves out the replaced
    /// wire.
    fn can_connect(
        &self,
        source: PortRefOf<'_, Self>,
        target: PortRefOf<'_, Self>,
        replaced: Option<&Self::WireId>,
    ) -> bool;

    /// Returns the smallest size that the user can give a block; `None` for a
    /// block with a fixed size.
    ///
    /// A block that is already smaller can keep its size. The default is
    /// [`DEFAULT_MIN_SIZE`] for every block.
    fn min_size(&self, block: &BlockOf<'_, Self>) -> Option<Vec2> {
        let _ = block;
        Some(DEFAULT_MIN_SIZE)
    }
}

/// [`Block`] with the types of the diagram `D`.
pub type BlockOf<'a, D> =
    Block<'a, <D as Diagram>::BlockId, <D as Diagram>::PortId, <D as Diagram>::PortType>;

/// [`Wire`] with the types of the diagram `D`.
pub type WireOf<'a, D> =
    Wire<'a, <D as Diagram>::WireId, <D as Diagram>::BlockId, <D as Diagram>::PortId>;

/// [`Endpoint`] with the types of the diagram `D`.
pub type EndpointOf<D> = Endpoint<<D as Diagram>::BlockId, <D as Diagram>::PortId>;

/// [`PortRef`] with the types of the diagram `D`.
pub type PortRefOf<'a, D> =
    PortRef<'a, <D as Diagram>::BlockId, <D as Diagram>::PortId, <D as Diagram>::PortType>;

/// Direction of the signal at a port.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Direction {
    /// Wires end at the port.
    Input,
    /// Wires start at the port.
    Output,
}

/// Port of a block, in the frame of a block that faces right.
#[derive(Debug, Clone, PartialEq)]
pub struct Port<'a, P, T> {
    /// Id, unique within the block across inputs and outputs.
    pub id: P,
    /// Name shown to the user, also used as accessibility label.
    pub name: Cow<'a, str>,
    /// Text drawn in the block in place of the name, such as a sign; an empty one
    /// draws nothing. `None` draws the name.
    pub text: Option<Cow<'a, str>>,
    /// Direction of the signal.
    pub direction: Direction,
    /// Side of the block while it faces right.
    pub side: Side,
    /// Position along the side as a fraction of its length, from the top or
    /// left end. Values outside `0.0..=1.0` are clamped.
    pub offset: f32,
    /// Type defined by the application.
    pub port_type: T,
}

impl<'a, P, T> Port<'a, P, T> {
    /// Creates an input on the left side.
    pub fn input(id: P, name: impl Into<Cow<'a, str>>, offset: f32, port_type: T) -> Self {
        Self {
            id,
            name: name.into(),
            text: None,
            direction: Direction::Input,
            side: Side::Left,
            offset,
            port_type,
        }
    }

    /// Creates an output on the right side.
    pub fn output(id: P, name: impl Into<Cow<'a, str>>, offset: f32, port_type: T) -> Self {
        Self {
            id,
            name: name.into(),
            text: None,
            direction: Direction::Output,
            side: Side::Right,
            offset,
            port_type,
        }
    }

    /// Moves the port to another side.
    pub fn on_side(mut self, side: Side) -> Self {
        self.side = side;
        self
    }

    /// Draws a text in the block in place of the name; an empty one draws nothing.
    ///
    /// Screen readers and [`PortRef`] still have the name. An application that draws
    /// another text shows the name elsewhere, for example under the pointer. A text
    /// that is too long for the block ends with an ellipsis, as a name does, see
    /// [`Block::place_port_names`].
    pub fn with_text(mut self, text: impl Into<Cow<'a, str>>) -> Self {
        self.text = Some(text.into());
        self
    }

    /// Returns the text that is drawn in the block: the one of
    /// [`with_text`](Port::with_text), or the name.
    pub fn drawn_text(&self) -> &str {
        self.text.as_ref().unwrap_or(&self.name)
    }
}

/// Rule for drawing the names of the ports of a block.
///
/// The widget and the SVG export follow it. [`Block::place_port_names`] decides
/// where the names stand and how large they are. The accessible names always contain
/// the name of the port, because a screen reader has no picture to identify a
/// port by.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum PortNames {
    /// Draws the names of the inputs if the block has several, and the names of
    /// the outputs likewise. A single port in a direction has no name.
    #[default]
    Several,
    /// Draws the names of all ports.
    All,
}

/// Block with its ports.
#[derive(Debug, Clone, PartialEq)]
pub struct Block<'a, B, P, T> {
    /// Id, unique within the diagram.
    pub id: B,
    /// Name shown to the user, also used as accessibility label.
    pub name: Cow<'a, str>,
    /// Rectangle as it appears on the canvas, with the orientation already
    /// applied. Rotating a block from right to down swaps its width and
    /// height.
    pub rect: Rect,
    /// Direction that the block faces.
    pub orientation: Orientation,
    /// Ports in any order.
    pub ports: Vec<Port<'a, P, T>>,
    /// Rule for drawing the names of the ports.
    pub port_names: PortNames,
}

impl<'a, B, P, T> Block<'a, B, P, T> {
    /// Creates a block with the default rule for port names.
    pub fn new(
        id: B,
        name: impl Into<Cow<'a, str>>,
        rect: Rect,
        orientation: Orientation,
        ports: impl IntoIterator<Item = Port<'a, P, T>>,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            rect,
            orientation,
            ports: ports.into_iter().collect(),
            port_names: PortNames::default(),
        }
    }

    /// Sets the rule for drawing the names of the ports.
    pub fn with_port_names(mut self, port_names: PortNames) -> Self {
        self.port_names = port_names;
        self
    }

    /// Returns the position and side of `port` on the canvas.
    ///
    /// The offset is relative to the side that the port has on the canvas, so
    /// a port in the middle stays in the middle in every orientation.
    pub fn anchor(&self, port: &Port<'_, P, T>) -> Anchor {
        let side = self.orientation.canvas_side(port.side);
        Anchor {
            position: self.rect.point_on_side(side, port.offset),
            side,
        }
    }

    /// Returns whether a port is on `side` of the canvas.
    pub fn has_port_on(&self, side: Side) -> bool {
        let mut ports = self.ports.iter();
        ports.any(|port| self.orientation.canvas_side(port.side) == side)
    }

    /// Returns whether the names of the ports in `direction` are drawn, according
    /// to [`port_names`](Block::port_names).
    pub fn shows_port_names(&self, direction: Direction) -> bool {
        match self.port_names {
            PortNames::All => true,
            PortNames::Several => {
                let ports = self.ports.iter();
                ports.filter(|port| port.direction == direction).count() > 1
            }
        }
    }
}

/// End of a wire: a port of a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Endpoint<B, P> {
    /// Id of the block.
    pub block: B,
    /// Id of the port within the block.
    pub port: P,
}

impl<B, P> Endpoint<B, P> {
    /// Creates an endpoint from a block id and a port id.
    pub const fn new(block: B, port: P) -> Self {
        Self { block, port }
    }
}

/// Wire between two ports.
#[derive(Debug, Clone, PartialEq)]
pub struct Wire<'a, W, B, P> {
    /// Id, unique within the diagram.
    pub id: W,
    /// Output port where the wire starts.
    pub source: Endpoint<B, P>,
    /// Input port where the wire ends.
    pub target: Endpoint<B, P>,
    /// Origin of the corners between the ends.
    pub route: Route<'a>,
    /// Never contains an empty text.
    label: Option<Cow<'a, str>>,
}

impl<'a, W, B, P> Wire<'a, W, B, P> {
    /// Creates a wire without a label.
    pub const fn new(
        id: W,
        source: Endpoint<B, P>,
        target: Endpoint<B, P>,
        route: Route<'a>,
    ) -> Self {
        Self {
            id,
            source,
            target,
            route,
            label: None,
        }
    }

    /// Sets the text of one line that stands beside the wire, such as the name of
    /// the signal. An empty text removes the label.
    ///
    /// [`place_wire_labels`](crate::place_wire_labels) defines where it stands.
    pub fn with_label(mut self, text: impl Into<Cow<'a, str>>) -> Self {
        self.label = Some(text.into()).filter(|text| !text.is_empty());
        self
    }

    /// Returns the text of the label; `None` for a wire without one.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }
}

/// Returns the wires with both ends in a set of blocks, in drawing order.
///
/// `contains` returns whether a block belongs to the set. These wires can be
/// copied together with the blocks, and all others would lose an end.
///
/// The ports are not checked, so the result includes a wire that names a missing
/// port of a block in the set.
pub fn wires_between<D: Diagram>(
    diagram: &D,
    contains: impl Fn(&D::BlockId) -> bool,
) -> impl Iterator<Item = WireOf<'_, D>> {
    let wires = diagram.wires();
    wires.filter(move |wire| contains(&wire.source.block) && contains(&wire.target.block))
}

/// Origin of the corners of a wire.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Route<'a> {
    /// The router places the corners, and the wire follows its blocks.
    #[default]
    Automatic,
    /// The user placed the corners.
    Manual(Bends<'a>),
}

impl<'a> Route<'a> {
    /// Creates a route from stored corner points, ordered from source to
    /// target.
    ///
    /// An empty list gives [`Route::Automatic`], so an application can store
    /// both kinds of route as one list.
    pub fn from_bends(bends: impl Into<Cow<'a, [Point]>>) -> Self {
        Bends::new(bends).map_or(Route::Automatic, Route::Manual)
    }
}

/// Corner points of a manual route: absolute canvas positions, ordered from
/// source to target. Contains at least one point.
#[derive(Debug, Clone, PartialEq)]
pub struct Bends<'a>(Cow<'a, [Point]>);

impl<'a> Bends<'a> {
    /// Creates a list of corner points; `None` if `points` is empty.
    pub fn new(points: impl Into<Cow<'a, [Point]>>) -> Option<Self> {
        let points = points.into();
        (!points.is_empty()).then_some(Self(points))
    }

    /// Returns the corner points.
    pub fn points(&self) -> &[Point] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TestDiagram;

    fn block(
        orientation: Orientation,
        size: Vec2,
        ports: Vec<Port<'_, u8, ()>>,
    ) -> Block<'_, u8, u8, ()> {
        let rect = Rect::from_min_size(Point::new(100.0, 200.0), size);
        Block::new(0, "block", rect, orientation, ports)
    }

    #[test]
    fn every_orientation_places_every_side() {
        use Orientation as O;
        use Side as S;
        // Upright 40 x 80 or transposed 80 x 40, at (100, 200), offset 0.25.
        let cases = [
            (O::Right, S::Left, S::Left, (100.0, 220.0)),
            (O::Right, S::Right, S::Right, (140.0, 220.0)),
            (O::Right, S::Top, S::Top, (110.0, 200.0)),
            (O::Right, S::Bottom, S::Bottom, (110.0, 280.0)),
            (O::Left, S::Left, S::Right, (140.0, 220.0)),
            (O::Left, S::Right, S::Left, (100.0, 220.0)),
            (O::Left, S::Top, S::Top, (110.0, 200.0)),
            (O::Left, S::Bottom, S::Bottom, (110.0, 280.0)),
            (O::Down, S::Left, S::Top, (120.0, 200.0)),
            (O::Down, S::Right, S::Bottom, (120.0, 240.0)),
            (O::Down, S::Top, S::Left, (100.0, 210.0)),
            (O::Down, S::Bottom, S::Right, (180.0, 210.0)),
            (O::Up, S::Left, S::Bottom, (120.0, 240.0)),
            (O::Up, S::Right, S::Top, (120.0, 200.0)),
            (O::Up, S::Top, S::Left, (100.0, 210.0)),
            (O::Up, S::Bottom, S::Right, (180.0, 210.0)),
        ];
        for (orientation, side, canvas_side, (x, y)) in cases {
            let size = match orientation {
                O::Right | O::Left => Vec2::new(40.0, 80.0),
                O::Down | O::Up => Vec2::new(80.0, 40.0),
            };
            let block = block(
                orientation,
                size,
                vec![Port::input(0, "in", 0.25, ()).on_side(side)],
            );
            let expected = Anchor {
                position: Point::new(x, y),
                side: canvas_side,
            };
            assert_eq!(
                block.anchor(&block.ports[0]),
                expected,
                "{orientation:?} {side:?}"
            );
        }
    }

    #[test]
    fn port_order_is_kept_in_every_orientation() {
        for orientation in Orientation::ALL {
            for side in Side::ALL {
                let ports = [0.25, 0.75].map(|at| Port::input(0, "in", at, ()).on_side(side));
                let block = block(orientation, Vec2::new(40.0, 80.0), ports.to_vec());
                let step = block.anchor(&ports[1]).position - block.anchor(&ports[0]).position;
                assert!(step.x + step.y > 0.0, "{orientation:?} {side:?}");
            }
        }
    }

    #[test]
    fn names_are_hidden_for_a_single_port_in_a_direction() {
        let ports = vec![
            Port::input(0, "a", 0.25, ()),
            Port::input(1, "b", 0.75, ()),
            Port::output(2, "out", 0.5, ()),
        ];
        let block = block(Orientation::Right, Vec2::new(40.0, 80.0), ports);
        assert!(block.shows_port_names(Direction::Input));
        assert!(!block.shows_port_names(Direction::Output));

        let block = block.with_port_names(PortNames::All);
        assert!(block.shows_port_names(Direction::Input));
        assert!(block.shows_port_names(Direction::Output));
    }

    #[test]
    fn wires_between_blocks_have_both_ends_in_the_set() {
        let mut diagram = TestDiagram::default();
        let [a, b, c] = [0.0, 100.0, 200.0].map(|x| diagram.block(x, 0.0));
        let forward = diagram.wire(a, b);
        diagram.wire(b, c);
        let back = diagram.wire(b, a);
        let own = diagram.wire(a, a);
        diagram.wire(a, 99);
        let between = |blocks: &[u32]| -> Vec<u32> {
            let wires = wires_between(&diagram, |id| blocks.contains(id));
            wires.map(|wire| wire.id).collect()
        };
        assert_eq!(between(&[a, b]), [forward, back, own]);
        assert_eq!(between(&[a]), [own]);
        assert_eq!(between(&[a, c]), [own]);
        assert!(between(&[c]).is_empty());
        assert!(between(&[]).is_empty());
    }

    #[test]
    fn empty_label_counts_as_none() {
        let end = Endpoint::new(0, 0);
        let wire = Wire::new(0, end, end, Route::Automatic);
        assert_eq!(wire.label(), None);
        let wire = wire.with_label("speed");
        assert_eq!(wire.label(), Some("speed"));
        assert_eq!(wire.with_label("").label(), None);
    }

    #[test]
    fn empty_bends_give_an_automatic_route() {
        assert_eq!(Route::from_bends(vec![]), Route::Automatic);
        let stored = [Point::new(1.0, 2.0)];
        let Route::Manual(bends) = Route::from_bends(&stored[..]) else {
            panic!("one bend gives a manual route");
        };
        assert_eq!(bends.points(), stored);
    }
}
