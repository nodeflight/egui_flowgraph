//! Model traits and geometry for block diagrams with orthogonal wires.
//!
//! The crate has no dependencies by default, so programs without a GUI can use
//! it. The egui widget is in the `egui_flowgraph` crate.
//!
//! # Concepts
//!
//! - The application owns the diagram and implements [`Diagram`], which lists
//!   blocks and wires. [`Scene`] holds the listing of one frame and finds
//!   blocks and ports by id.
//! - A [`Block`] has a name, a rectangle, an [`Orientation`] and typed
//!   [`Port`]s. The rectangle is the one that appears on the canvas. Ports are
//!   given in the frame of a block that faces right, and [`Block::anchor`]
//!   computes where they appear. [`PortNames`] decides which names are drawn,
//!   [`Block::place_port_names`] places them without overlaps where possible and
//!   shortens those that are too long for the block, and
//!   [`Scene::open_ports`] lists the ports without a wire.
//! - A [`Wire`] connects an output to an input. Each [`Endpoint`] names both
//!   block and port. The [`Route`] is automatic or holds the corner points
//!   that the user placed.
//! - A [`Router`] places the corners of automatic wires. [`MazeRouter`] searches
//!   a way around blocks and beside other wires. [`SimpleRouter`] picks one of a few
//!   shapes and ignores other wires. An application can add its own. Routing only
//!   reads blocks and never moves them.
//! - [`Block::with_text_areas`] states where the application draws texts outside a
//!   block, such as its name. [`MazeRouter`] leads wires around them where a way of
//!   similar cost exists.
//! - A [`Path`] is the resolved geometry of a wire. [`Routes`] caches the paths
//!   of all wires between frames, and [`Trunks`] finds the sections that wires
//!   from the same output share.
//! - [`Wire::with_label`] gives a wire a text, such as the name of its signal.
//!   [`place_wire_labels`] finds free places beside the wires, and draws equal
//!   labels of wires from the same output once.
//! - [`hit_test`] returns the item at a point, [`nearest_port`] a port near it,
//!   and [`enclosed`] the items inside a rectangle. [`bounds`] returns the
//!   rectangle around the diagram.
//! - [`wires_between`] returns the wires that can be copied with a set of blocks.
//! - [`Snapping`] aligns dragged rectangles with other blocks and a grid.
//! - [`Scene::free_offset`] finds the nearest free place for a group of new
//!   blocks. [`Scene::align`] and [`Scene::distribute`] return a [`BlockMove`]
//!   for each block that has to move.
//! - [`Scene::set_rect`], [`Scene::set_route`] and [`Scene::take_wire`] change
//!   the listing of one frame, to preview an edit before the application applies
//!   it.
//! - [`Scene::simplified_routes`] finds the bends that a moved block makes
//!   obsolete, and returns the [`RouteChange`] of each wire.
//! - [`render_svg`] exports the diagram, with an [`SvgStyle`] for symbols, wire
//!   styles, wire decorations, an overlay such as a legend, and a background of
//!   the application.
//! - [`Diagram::can_connect`] decides which ports connect. With
//!   [`CanConnect::Mismatch`], the user can draw a wire that gives an error in the
//!   application.
//!
//! The feature `serde` implements `Serialize` and `Deserialize` for the types
//! that an application stores with its model, such as [`Point`] and
//! [`Endpoint`].
//!
//! Coordinates are `f32` in units of the application, with `y` growing
//! downwards.
//!
//! # Example
//!
//! ```
//! use egui_flowgraph_geom::*;
//!
//! #[derive(Clone, Copy, PartialEq)]
//! enum Signal {
//!     Real,
//! }
//!
//! struct Gain {
//!     id: u32,
//!     name: String,
//!     rect: Rect,
//!     orientation: Orientation,
//! }
//!
//! struct Link {
//!     id: u32,
//!     from: Endpoint<u32, &'static str>,
//!     to: Endpoint<u32, &'static str>,
//!     bends: Vec<Point>,
//! }
//!
//! struct Model {
//!     gains: Vec<Gain>,
//!     links: Vec<Link>,
//! }
//!
//! impl Diagram for Model {
//!     type BlockId = u32;
//!     type PortId = &'static str;
//!     type WireId = u32;
//!     type PortType = Signal;
//!
//!     fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
//!         self.gains.iter().map(|gain| {
//!             let ports = [
//!                 Port::input("in", "in", 0.5, Signal::Real),
//!                 Port::output("out", "out", 0.5, Signal::Real),
//!             ];
//!             Block::new(gain.id, &gain.name, gain.rect, gain.orientation, ports)
//!         })
//!     }
//!
//!     fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
//!         self.links
//!             .iter()
//!             .map(|link| Wire::new(link.id, link.from, link.to, Route::from_bends(&link.bends)))
//!     }
//!
//!     fn can_connect(
//!         &self,
//!         source: PortRefOf<'_, Self>,
//!         target: PortRefOf<'_, Self>,
//!         _replaced: Option<&u32>,
//!     ) -> CanConnect {
//!         let is_allowed = source.port.port_type == target.port.port_type;
//!         is_allowed.into()
//!     }
//! }
//!
//! let model = Model {
//!     gains: vec![Gain {
//!         id: 1,
//!         name: "Gain".into(),
//!         rect: Rect::from_min_size(Point::new(0.0, 0.0), Vec2::new(40.0, 20.0)),
//!         orientation: Orientation::Left,
//!     }],
//!     links: vec![Link {
//!         id: 1,
//!         from: Endpoint::new(1, "out"),
//!         to: Endpoint::new(1, "in"),
//!         bends: vec![],
//!     }],
//! };
//!
//! let scene = Scene::new(&model);
//! let output = scene.anchor(&scene.wires()[0].source)?;
//! assert_eq!(output.position, Point::new(0.0, 10.0));
//! assert_eq!(output.side, Side::Left);
//! # Ok::<(), EndpointError<u32, &'static str>>(())
//! ```

mod arrange;
mod hit;
mod junctions;
mod labels;
mod maze;
mod model;
mod names;
mod orientation;
mod path;
mod place;
mod router;
mod routes;
mod scene;
mod segments;
mod shape;
mod simplify;
mod snap;
mod svg;
#[cfg(test)]
mod testing;

pub use arrange::{Alignment, BlockMove};
pub use hit::{Enclosed, Hit, HitOf, bounds, enclosed, hit_test, nearest_port};
pub use junctions::{Junction, Stroke, Trunks};
pub use labels::{WireLabel, WireLabels, place_wire_labels};
pub use maze::MazeRouter;
pub use model::{
    Bends, Block, BlockOf, CanConnect, DEFAULT_MIN_SIZE, Diagram, Direction, Endpoint, EndpointOf,
    Port, PortNames, PortRefOf, Route, SnapPart, Wire, WireOf, wires_between,
};
pub use names::{PortName, TextAlign, TextDirection, TextPlace};
pub use orientation::{Orientation, Side};
pub use path::{Path, PathPoint};
pub use router::{DEFAULT_STUB, RouteRequest, Router, SimpleRouter};
pub use routes::Routes;
pub use scene::{Anchor, Connection, EndpointError, PORT_MARK_LENGTH, PortRef, Scene};
pub use shape::{Corner, Point, Rect, Vec2};
pub use simplify::RouteChange;
pub use snap::{Axis, Guide, SegmentLine, Snap, Snapping};
pub use svg::{
    BlockBody, DefaultStyle, SvgElements, SvgStyle, WireStyle, escape_xml, render_svg,
    svg_port_names, svg_text_width, svg_wire_labels,
};

/// Compiles the code of the README.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
