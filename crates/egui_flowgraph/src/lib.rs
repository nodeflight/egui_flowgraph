//! Block diagram widget for [`egui`]: oriented blocks, typed ports and
//! orthogonal wires.
//!
//! # Concepts
//!
//! - The application owns the diagram and implements
//!   [`Diagram`](geom::Diagram), which lists blocks and wires in every frame.
//!   The model types and the geometry are in [`geom`], a crate without a
//!   dependency on egui.
//! - [`Flowgraph`] shows the diagram. It reads the diagram and never changes or
//!   stores it.
//! - [`FlowgraphState`] holds the view and the selection. The application keeps
//!   one value per widget, reads and changes it freely, and may store it with
//!   the feature `serde`.
//! - An [`Event`] reports an action of the user, with the ids of the
//!   application. The application turns it into a change of its model.
//! - An [`Appearance`] replaces the drawing of blocks, the style of wires, and
//!   adds decorations such as badges. Colours follow the egui theme.
//! - A [`Router`](geom::Router) places the corners of wires.
//!   [`Flowgraph::router`] replaces the built-in one.
//!
//! Canvas coordinates are those of the application. At a zoom of `1.0`, one unit
//! is one point on the screen, and texts have a height of 12 units.
//!
//! # Input
//!
//! | Input | Effect |
//! | - | - |
//! | Click | Selects a block or wire; clears the selection on empty canvas |
//! | Shift + click, Ctrl + click | Adds an item to the selection or removes it |
//! | Drag from empty canvas | Selects the enclosed items; adds them with Shift or Ctrl; Escape cancels |
//! | Middle drag, Space + drag, scroll | Moves the canvas |
//! | Ctrl + scroll, pinch | Zooms about the pointer |
//! | Double-click on a block | [`Event::Open`] |
//! | Right-click | [`Event::ContextMenu`] |
//!
//! On macOS, the Command key takes the place of Ctrl. The space bar has no
//! effect while another widget, such as a text field, has the keyboard focus.
//!
//! # Example
//!
//! ```
//! use egui_flowgraph::geom::*;
//! use egui_flowgraph::{Event, Flowgraph, FlowgraphState, egui};
//!
//! /// Blocks in a row, each connected to the next. Blocks and wires are
//! /// identified by their index.
//! struct Chain {
//!     names: Vec<String>,
//! }
//!
//! impl Diagram for Chain {
//!     type BlockId = usize;
//!     type PortId = &'static str;
//!     type WireId = usize;
//!     type PortType = ();
//!
//!     fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
//!         self.names.iter().enumerate().map(|(i, name)| {
//!             let corner = Point::new(i as f32 * 140.0, 0.0);
//!             let rect = Rect::from_min_size(corner, Vec2::new(80.0, 40.0));
//!             let ports = [
//!                 Port::input("in", "in", 0.5, ()),
//!                 Port::output("out", "out", 0.5, ()),
//!             ];
//!             Block::new(i, name, rect, Orientation::Right, ports)
//!         })
//!     }
//!
//!     fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
//!         (1..self.names.len()).map(|i| {
//!             let (from, to) = (Endpoint::new(i - 1, "out"), Endpoint::new(i, "in"));
//!             Wire::new(i, from, to, Route::Automatic)
//!         })
//!     }
//!
//!     fn can_connect(
//!         &self,
//!         _source: PortRefOf<'_, Self>,
//!         _target: PortRefOf<'_, Self>,
//!         _replaced: Option<&usize>,
//!     ) -> bool {
//!         false
//!     }
//! }
//!
//! struct App {
//!     chain: Chain,
//!     state: FlowgraphState<usize, usize>,
//!     opened: Option<usize>,
//! }
//!
//! impl App {
//!     fn ui(&mut self, ui: &mut egui::Ui) {
//!         let output = Flowgraph::new(&self.chain, &mut self.state).show(ui);
//!         for event in output.events {
//!             match event {
//!                 Event::Open { block } => self.opened = Some(block),
//!                 Event::SelectionChanged | Event::ContextMenu { .. } => {}
//!             }
//!         }
//!     }
//! }
//!
//! let mut app = App {
//!     chain: Chain {
//!         names: vec!["Source".into(), "Filter".into(), "Sink".into()],
//!     },
//!     state: FlowgraphState::default(),
//!     opened: None,
//! };
//! # egui::__run_test_ui(|ui| app.ui(ui));
//! ```
//!
//! The example `control_loop` in the repository has custom symbols, several
//! port types, wire decorations and a context menu.
//!
//! # Layout
//!
//! The widget fills the available space of its parent.
//! [`Flowgraph::size`] sets another size. Any number of widgets fit in one
//! window, each with its own state.
//!
//! # Accessibility
//!
//! Screen readers find every block by its name, and every port as
//! `block: port`. A click by a screen reader selects the block. Tests find
//! blocks in the same way, for example with `egui_kittest`.

mod appearance;
mod event;
mod interact;
mod paint;
mod state;
mod view;
mod widget;

pub use egui;
pub use egui_flowgraph_geom as geom;

pub use appearance::{
    Appearance, BlockPainter, DefaultAppearance, ItemState, WirePainter, WireStyle,
};
pub use event::{Event, EventOf};
pub use state::{FlowgraphState, Selection};
pub use view::{Transform, View, Viewport};
pub use widget::{Flowgraph, FlowgraphResponse};
