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
//! # Gestures and keys
//!
//! | Input | Effect |
//! | - | - |
//! | Click | Selects a block or wire; clears the selection on empty canvas |
//! | Shift + click, Ctrl + click | Adds an item to the selection or removes it |
//! | Drag from empty canvas | Selects the enclosed items; adds them with Shift or Ctrl |
//! | Drag a block | Moves all selected blocks; selects the block first if it is not selected |
//! | Drag a corner of the only selected block | Resizes the block |
//! | Drag from an output | Draws a new wire |
//! | Drag from an input | Moves the end of its wire, or draws a new wire if it has none |
//! | Drag from either end of the only selected wire | Moves this end |
//! | Drag a wire segment | Moves the segment sideways |
//! | Double-click on a block | Opens the block |
//! | Double-click on a wire with manual bends | Returns the wire to its automatic route |
//! | Right-click | Asks for a context menu |
//! | R, F | Rotates or flips the selected blocks |
//! | Delete, Backspace | Deletes the selection |
//! | Alt during a drag | Switches snapping off |
//! | Escape during a drag | Cancels the drag |
//! | Middle drag, Space + drag, scroll | Moves the canvas |
//! | Ctrl + scroll, pinch | Zooms about the pointer |
//!
//! On macOS, the Command key takes the place of Ctrl.
//!
//! - Dragged blocks and corners align with other blocks, and otherwise snap to
//!   the grid. [`Flowgraph::grid`] sets the grid.
//! - A wire connects only as [`Diagram::can_connect`](geom::Diagram::can_connect)
//!   allows. During the drag, the allowed ports are marked, and the blocks
//!   without one are dimmed.
//! - [`Diagram::min_size`](geom::Diagram::min_size) limits the size of a block or
//!   fixes it.
//! - A drag at the border of the widget moves the canvas.
//! - Keys act on the widget under the pointer. They have no effect while another
//!   widget, such as a text field, has the keyboard focus.
//!   [`Flowgraph::keys`] switches the keys for editing off.
//!
//! # Events
//!
//! The diagram stays unchanged until the application applies an event. During a
//! drag, the widget shows a preview. The end of the drag gives one event, and a
//! drag that is cancelled or changes nothing gives none. An application with
//! undo therefore makes one step of each event that changes its model.
//!
//! | Event | The application |
//! | - | - |
//! | [`SelectionChanged`](Event::SelectionChanged) | Updates what depends on the selection |
//! | [`Open`](Event::Open) | Shows the content or the parameters of the block |
//! | [`ContextMenu`](Event::ContextMenu) | Keeps the target for the menu that it shows |
//! | [`Move`](Event::Move) | Adds the offset to the blocks, and to the bends of the listed wires |
//! | [`Resize`](Event::Resize) | Stores the rectangle |
//! | [`Rotate`](Event::Rotate) | Applies [`Orientation::rotated`](geom::Orientation::rotated) and [`Rect::rotated`](geom::Rect::rotated) to each block |
//! | [`Flip`](Event::Flip) | Applies [`Orientation::flipped`](geom::Orientation::flipped) to each block |
//! | [`Delete`](Event::Delete) | Removes the blocks and wires, and all other wires of the blocks |
//! | [`Connect`](Event::Connect) | Adds a wire |
//! | [`Reconnect`](Event::Reconnect) | Changes the ends of the wire and removes its bends |
//! | [`Disconnect`](Event::Disconnect) | Removes the wire |
//! | [`SetRoute`](Event::SetRoute) | Stores the bends |
//! | [`ClearRoute`](Event::ClearRoute) | Removes the bends |
//!
//! Menus and toolbars create the same events: [`Action::event`] for the actions
//! that have a key, and the variants of [`Event`] for all others.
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
//!     state: FlowgraphState<usize, &'static str, usize>,
//!     opened: Option<usize>,
//! }
//!
//! impl App {
//!     fn ui(&mut self, ui: &mut egui::Ui) {
//!         let output = Flowgraph::new(&self.chain, &mut self.state).show(ui);
//!         for event in output.events {
//!             match event {
//!                 Event::Open { block } => self.opened = Some(block),
//!                 // Blocks have fixed positions, and wires follow from the order.
//!                 _ => {}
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
//! The example `control_loop` in the repository applies every event, with undo
//! and redo. It has custom symbols, several port types, wire decorations and a
//! context menu.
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
mod controls;
mod edit;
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
pub use controls::{ViewButton, ViewButtons, ViewControls, ViewItems, ViewPanel};
pub use event::{Action, Event, EventOf};
pub use state::{FlowgraphState, Selection};
pub use view::{Transform, View, Viewport};
pub use widget::{Flowgraph, FlowgraphResponse};
