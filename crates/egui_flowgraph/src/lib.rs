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
//!   one value per widget, and reads and changes it freely.
//! - An [`Event`] reports an action of the user, with the ids of the
//!   application. The application turns it into a change of its model.
//! - An [`Appearance`] replaces the drawing of blocks and the style of wires, and
//!   adds decorations. [`BlockPainter::port_names`] tells it where the port names
//!   stand. [`LabelPainter`] does the same for the labels of wires.
//! - [`ViewPanel`] and [`ViewControls`] place the buttons for zoom and fit.
//! - A [`Router`](geom::Router) places the corners of wires.
//!
//! Canvas coordinates are those of the application, with `y` growing downwards.
//! At a zoom of `1.0`, one unit is one point on the screen, and names have a
//! height of 12 units.
//!
//! # From the trait to an editor
//!
//! An editor has three parts: the `Diagram` implementation, the call of
//! [`Flowgraph::show`], and a `match` that applies the events. The following code
//! contains all of them, for blocks with one input and one output.
//!
//! ```
//! use std::collections::BTreeMap;
//!
//! use egui_flowgraph::geom::*;
//! use egui_flowgraph::{Event, Flowgraph, FlowgraphState, egui};
//!
//! #[derive(Clone, Copy, PartialEq)]
//! enum Signal {
//!     Real,
//!     Flag,
//! }
//!
//! struct Node {
//!     name: String,
//!     rect: Rect,
//!     orientation: Orientation,
//!     signal: Signal,
//! }
//!
//! struct Link {
//!     source: Endpoint<u32, &'static str>,
//!     target: Endpoint<u32, &'static str>,
//!     /// Corners that the user placed; empty for an automatic route.
//!     bends: Vec<Point>,
//! }
//!
//! #[derive(Default)]
//! struct Model {
//!     nodes: BTreeMap<u32, Node>,
//!     links: BTreeMap<u32, Link>,
//! }
//!
//! impl Diagram for Model {
//!     type BlockId = u32;
//!     type PortId = &'static str;
//!     type WireId = u32;
//!     type PortType = Signal;
//!
//!     fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
//!         self.nodes.iter().map(|(&id, node)| {
//!             let ports = [
//!                 Port::input("in", "in", 0.5, node.signal),
//!                 Port::output("out", "out", 0.5, node.signal),
//!             ];
//!             Block::new(id, &node.name, node.rect, node.orientation, ports)
//!         })
//!     }
//!
//!     fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
//!         self.links.iter().map(|(&id, link)| {
//!             Wire::new(id, link.source, link.target, Route::from_bends(&link.bends))
//!         })
//!     }
//!
//!     /// Connects equal types, and one wire per input.
//!     fn can_connect(
//!         &self,
//!         source: PortRefOf<'_, Self>,
//!         target: PortRefOf<'_, Self>,
//!         replaced: Option<&u32>,
//!     ) -> CanConnect {
//!         let end = target.endpoint();
//!         let mut others = self.links.iter().filter(|(id, _)| Some(*id) != replaced);
//!         let is_allowed = source.port.port_type == target.port.port_type
//!             && !others.any(|(_, link)| link.target == end);
//!         is_allowed.into()
//!     }
//! }
//!
//! impl Model {
//!     fn apply(&mut self, event: Event<u32, &'static str, u32>) {
//!         match event {
//!             // The state of the widget holds the selection.
//!             Event::SelectionChanged => {}
//!             // Places to show parameters and a menu.
//!             Event::Open { .. } | Event::ContextMenu { .. } => {}
//!
//!             Event::Move { blocks, offset, routes } => {
//!                 for id in blocks {
//!                     self.edit(id, |node| node.rect = node.rect.translated(offset));
//!                 }
//!                 self.set_routes(routes);
//!             }
//!             Event::Resize { block, rect, routes } => {
//!                 self.edit(block, |node| node.rect = rect);
//!                 self.set_routes(routes);
//!             }
//!             Event::Rotate { blocks } => {
//!                 for id in blocks {
//!                     self.edit(id, |node| {
//!                         node.orientation = node.orientation.rotated();
//!                         node.rect = node.rect.rotated();
//!                     });
//!                 }
//!             }
//!             Event::Flip { blocks } => {
//!                 for id in blocks {
//!                     self.edit(id, |node| node.orientation = node.orientation.flipped());
//!                 }
//!             }
//!             Event::Delete { blocks, wires } => {
//!                 self.nodes.retain(|id, _| !blocks.contains(id));
//!                 self.links.retain(|id, link| {
//!                     let ends = [link.source.block, link.target.block];
//!                     !wires.contains(id) && !ends.iter().any(|end| blocks.contains(end))
//!                 });
//!             }
//!
//!             // An editor without a clipboard, see "Copy and paste".
//!             Event::Copy { .. } | Event::Cut { .. } => {}
//!             Event::Duplicate { .. } | Event::Paste { .. } => {}
//!
//!             Event::Connect { source, target } => {
//!                 let id = self.links.last_key_value().map_or(0, |(id, _)| id + 1);
//!                 let bends = vec![];
//!                 self.links.insert(id, Link { source, target, bends });
//!             }
//!             Event::Reconnect { wire, source, target } => {
//!                 let bends = vec![];
//!                 self.links.insert(wire, Link { source, target, bends });
//!             }
//!             Event::Disconnect { wire } => {
//!                 self.links.remove(&wire);
//!             }
//!             Event::SetRoute { wire, bends } => self.set_bends(wire, bends),
//!             Event::ClearRoute { wire } => self.set_bends(wire, vec![]),
//!         }
//!     }
//!
//!     fn edit(&mut self, id: u32, change: impl FnOnce(&mut Node)) {
//!         self.nodes.get_mut(&id).map(change);
//!     }
//!
//!     fn set_bends(&mut self, id: u32, bends: Vec<Point>) {
//!         self.links.get_mut(&id).map(|link| link.bends = bends);
//!     }
//!
//!     fn set_routes(&mut self, routes: Vec<RouteChange<u32>>) {
//!         for RouteChange { wire, bends } in routes {
//!             self.set_bends(wire, bends);
//!         }
//!     }
//! }
//!
//! #[derive(Default)]
//! struct Editor {
//!     model: Model,
//!     state: FlowgraphState<u32, &'static str, u32>,
//! }
//!
//! impl Editor {
//!     fn ui(&mut self, ui: &mut egui::Ui) {
//!         let output = Flowgraph::new(&self.model, &mut self.state).show(ui);
//!         for event in output.events {
//!             self.model.apply(event);
//!         }
//!     }
//! }
//! #
//! # let mut editor = Editor::default();
//! # for (id, signal) in [(1, Signal::Real), (2, Signal::Real), (3, Signal::Flag)] {
//! #     let corner = Point::new(id as f32 * 140.0, 0.0);
//! #     editor.model.nodes.insert(id, Node {
//! #         name: format!("Node {id}"),
//! #         rect: Rect::from_min_size(corner, Vec2::new(80.0, 40.0)),
//! #         orientation: Orientation::Right,
//! #         signal,
//! #     });
//! # }
//! # egui::__run_test_ui(|ui| editor.ui(ui));
//! # let (source, target) = (Endpoint::new(1, "out"), Endpoint::new(2, "in"));
//! # editor.model.apply(Event::Connect { source, target });
//! # editor.model.apply(Event::Rotate { blocks: vec![1] });
//! # editor.model.apply(Event::Delete { blocks: vec![2], wires: vec![] });
//! # assert!(editor.model.links.is_empty());
//! # assert_eq!(editor.model.nodes[&1].orientation, Orientation::Down);
//! # egui::__run_test_ui(|ui| editor.ui(ui));
//! ```
//!
//! - Ids stay the same as long as the item exists. The selection and a drag in
//!   progress refer to them.
//! - Blocks list their ports as for a block that faces right. The orientation
//!   places them, so rotating and flipping do not change the list.
//! - [`Port::on_side`](geom::Port::on_side) puts a port on the top or bottom.
//!   Port names appear from two ports in the same direction upwards.
//!   [`Block::with_port_names`](geom::Block::with_port_names) with
//!   [`PortNames::All`](geom::PortNames::All) shows them all. Crowded names at the
//!   top or bottom are upright, and names that still overlap shrink. A name that is
//!   longer than the block shrinks by itself or ends with an ellipsis, see
//!   [`Block::place_port_names`](geom::Block::place_port_names). Accessible names stay
//!   complete.
//! - [`Port::with_text`](geom::Port::with_text) draws another text in place of a port
//!   name, such as a sign, or nothing. Accessible names keep the name.
//! - A port without a wire has an open arrowhead that points into the block at an
//!   input and out of it at an output.
//! - An event that the application ignores leaves the diagram as it was. An
//!   editor without rotation, for example, has an empty arm for it.
//!
//! The example `control_loop` in the repository adds undo and redo, copy
//! and paste, custom symbols, several ports per block, wire decorations, a context
//! menu and a window with parameters.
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
//! | Ctrl + C, Ctrl + X | Copies or cuts the selected blocks and the wires between them |
//! | Ctrl + V | Pastes at the pointer |
//! | Ctrl + D | Duplicates the selected blocks and the wires between them |
//! | Alt during a drag | Switches snapping off |
//! | Escape during a drag | Cancels the drag |
//! | Middle drag, Space + drag, two fingers on a touchpad | Moves the canvas |
//! | Mouse wheel, Ctrl + scroll, pinch | Zooms about the pointer |
//! | Shift + mouse wheel | Moves the canvas sideways |
//!
//! [Keyboard focus](#keyboard-focus) lists the keys of a widget that takes the
//! focus.
//!
//! On macOS, the Command key takes the place of Ctrl.
//!
//! - Dragged blocks and corners align with other blocks, and otherwise snap to
//!   the grid. [`Flowgraph::grid`] sets the grid. A block with a
//!   [snap port](geom::Block::with_snap_port) aligns by this port with other ports.
//!   A block with its [corner on the grid](geom::Block::with_corner_on_grid) aligns only
//!   where the corner stays there.
//! - A dragged block also aligns when one of its ports gets in line with a segment of a
//!   wire that the user routed, so the wire has no small step there.
//! - A wire connects only as [`Diagram::can_connect`](geom::Diagram::can_connect)
//!   allows. During the drag, the allowed ports are marked, and the blocks
//!   without one are dimmed.
//! - [`CanConnect::Mismatch`](geom::CanConnect::Mismatch) allows a wire that gives an
//!   error in the application. Its port, and the wire that ends there, have the colour
//!   `error_fg_color` of the egui style during the drag.
//!   [`Diagram::mismatch_reason`](geom::Diagram::mismatch_reason) gives a text beside
//!   the pointer. A port that fits catches the wire first, unless the pointer is on
//!   the other one.
//! - [`Diagram::min_size`](geom::Diagram::min_size) limits the size of a block or
//!   fixes it.
//! - A drag at the border of the widget moves the canvas.
//! - On X11, on Windows and in a browser, egui does not tell a touchpad from a mouse
//!   wheel. Two fingers zoom there when they move up or down, and move the canvas when
//!   they move sideways.
//! - Keys act on the widget under the pointer, also while the pointer is on its
//!   panel with the view controls. They have no effect while another widget has
//!   the keyboard focus, such as a text field, or a button of the panel after the
//!   Tab key. This includes the shortcuts for copy, cut and paste.
//!   [`Flowgraph::keys`] switches the keys for editing off.
//!
//! # Keyboard focus
//!
//! [`Flowgraph::focusable`] lets the widget take the keyboard focus, which it does not
//! do by default. The focus arrives with the Tab key, a press on the canvas, or
//! [`Response::request_focus`](egui::Response::request_focus) on
//! [`FlowgraphResponse::response`]. A frame shows it. A request without input of the
//! user appears with the next repaint, which the application requests itself.
//!
//! With the focus, the keys for editing act wherever the pointer is, and a paste
//! without the pointer over the canvas goes to the middle of the view. These keys act
//! in addition:
//!
//! | Input | Effect |
//! | - | - |
//! | Tab, Shift + Tab | Selects the next or the previous block |
//! | Arrow keys | Move the selected blocks, or the view without a selected block |
//! | Escape while an arrow key is down | Cancels the movement |
//! | Shift + F10, menu key | Asks for a context menu for the selection |
//!
//! - The blocks follow each other from left to right, then from top to bottom, by
//!   their top left corners, and otherwise in drawing order. After the last block and
//!   before the first one, the focus goes to the next or the previous widget. The
//!   buttons of the panel come after the diagram. Wires are not in the order.
//! - A focus that arrives with the Tab key leaves the selection as it is, and the next
//!   Tab selects the first block, or Shift+Tab the last one. Otherwise, the order goes
//!   on from the selected blocks.
//! - A block that is selected or moved by a key comes into view. The zoom stays.
//! - A press of an arrow key moves the blocks by one distance of the
//!   [`grid`](Flowgraph::grid), or by 20 units without a grid. They do not align with
//!   other blocks. A held key continues the preview, and one [`Move`](Event::Move)
//!   follows when all arrow keys are up. The movement is cancelled if another widget
//!   gets the focus.
//! - The widget takes the keys of the table out of the input. All other keys stay there
//!   for the application, such as Enter, function keys, and arrow keys with
//!   modifiers. For Enter and Space, egui also reports
//!   [`Response::clicked`](egui::Response::clicked) of the widget with the focus;
//!   [`clicked_by`](egui::Response::clicked_by) reports the pointer only.
//! - Escape without a movement takes the focus away, as from every widget of egui.
//! - No key acts while a popup is open whose state egui keeps, such as a menu
//!   ([`Popup::is_any_open`](egui::Popup::is_any_open)). Tooltips and popups with
//!   [`Popup::open_bool`](egui::Popup::open_bool) leave the keys to the diagram. An
//!   application with a menu of the latter kind gives the focus to an entry of the
//!   menu, and requests it back for the diagram when the menu closes.
//!
//! [`Response::context_menu`](egui::Response::context_menu) opens a menu at a
//! right-click only. This function opens it for every
//! [`ContextMenu`](Event::ContextMenu), and returns the focus to the diagram:
//!
//! ```
//! use egui_flowgraph::geom::{Diagram, Point};
//! use egui_flowgraph::{Event, Flowgraph, FlowgraphState, egui};
//!
//! /// `menu_position` belongs to the application, as `state` does.
//! fn show<D: Diagram>(
//!     ui: &mut egui::Ui,
//!     diagram: &D,
//!     state: &mut FlowgraphState<D::BlockId, D::PortId, D::WireId>,
//!     menu_position: &mut Point,
//! ) {
//!     let output = Flowgraph::new(diagram, state).focusable(true).show(ui);
//!     let mut menu = egui::Popup::context_menu(&output.response);
//!     let was_open = menu.is_open();
//!     for event in &output.events {
//!         if let Event::ContextMenu { position, .. } = event {
//!             *menu_position = *position;
//!             menu = menu.open_memory(Some(egui::SetOpenCommand::Bool(true)));
//!         }
//!     }
//!     let position = output.transform.to_screen(*menu_position);
//!     let id = menu.get_id();
//!     menu.at_position(position).show(|ui| ui.button("Parameters"));
//!     let is_open = egui::Popup::is_id_open(ui.ctx(), id);
//!     if was_open && !is_open && ui.memory(|memory| memory.focused().is_none()) {
//!         output.response.request_focus();
//!     }
//! }
//! ```
//!
//! # Events
//!
//! The diagram stays unchanged until the application applies an event. During a
//! drag, the widget shows a preview. The end of the drag gives one event, and a
//! drag that is cancelled or changes nothing gives none. An application with
//! undo therefore makes one step of each event that changes its model.
//!
//! During a drag, only the wires in its way get new routes. After its end, the widget
//! routes the whole diagram, and wires that change fade over from their earlier route.
//! The duration is 0.75 times the [`animation_time`](egui::Style::animation_time) of
//! the style, which is 0.15 s by default, and `0.0` switches the fade off. Everything
//! except the lines, such as labels and clicks, uses the new routes at once.
//!
//! | Event | The application |
//! | - | - |
//! | [`SelectionChanged`](Event::SelectionChanged) | Updates what depends on the selection |
//! | [`Open`](Event::Open) | Shows the content or the parameters of the block |
//! | [`ContextMenu`](Event::ContextMenu) | Keeps the target for the menu that it shows |
//! | [`Move`](Event::Move) | Adds the offset to the blocks, and stores the bends of the listed wires |
//! | [`Resize`](Event::Resize) | Stores the rectangle, and the bends of the listed wires |
//! | [`Rotate`](Event::Rotate) | Applies [`Orientation::rotated`](geom::Orientation::rotated) and [`Rect::rotated`](geom::Rect::rotated) to each block |
//! | [`Flip`](Event::Flip) | Applies [`Orientation::flipped`](geom::Orientation::flipped) to each block |
//! | [`Delete`](Event::Delete) | Removes the blocks and wires, and all other wires of the blocks |
//! | [`Copy`](Event::Copy) | Writes the blocks and wires as text to the clipboard |
//! | [`Cut`](Event::Cut) | Does the same, and removes the blocks and the selected wires as for `Delete` |
//! | [`Duplicate`](Event::Duplicate) | Adds copies of the blocks and wires at a small offset |
//! | [`Paste`](Event::Paste) | Adds the items that the text describes at the position |
//! | [`Connect`](Event::Connect) | Adds a wire |
//! | [`Reconnect`](Event::Reconnect) | Changes the ends of the wire and removes its bends |
//! | [`Disconnect`](Event::Disconnect) | Removes the wire |
//! | [`SetRoute`](Event::SetRoute) | Stores the bends |
//! | [`ClearRoute`](Event::ClearRoute) | Removes the bends |
//!
//! Menus and toolbars create the same events: [`Action::event`] for the actions
//! that have a key, and the variants of [`Event`] for all others.
//!
//! # Copy and paste
//!
//! The application owns the contents of the clipboard and their format. The widget
//! reports the ids to copy, and the text and the position of a paste.
//!
//! - [`Copy`](Event::Copy), [`Cut`](Event::Cut) and
//!   [`Duplicate`](Event::Duplicate) list all wires between the selected blocks,
//!   selected or not. Without a selected block, there is no event.
//!   [`geom::wires_between`] finds the same wires for any set of blocks.
//! - The application writes the items as text with
//!   [`Context::copy_text`](egui::Context::copy_text). egui reports a paste only if
//!   the system clipboard contains text. With a clipboard inside the application,
//!   pastes would be missing.
//! - A pasted text can come from any program, so the application ignores text in
//!   another format.
//! - Pasted blocks and wires get new ids. Their bends move by the same offset as
//!   the blocks. [`Scene::free_offset`](geom::Scene::free_offset) finds a free place
//!   near the position.
//! - A menu entry sends
//!   [`ViewportCommand::RequestPaste`](egui::ViewportCommand::RequestPaste), and the
//!   text arrives as [`egui::Event::Paste`] in a later frame. The widget reports it
//!   only while the pointer is over the canvas or the widget has the keyboard focus.
//!   An application with such an entry takes the input out of
//!   [`InputState::events`](egui::InputState::events) before it shows the widget, so
//!   that no text is pasted twice, and creates [`Event::Paste`] itself.
//!   [`View::center`] gives the middle of the visible canvas.
//!
//! # Manual bends
//!
//! The user places bends by dragging wire segments. They are fixed points on the
//! canvas: when a block moves, the ends of its wires stretch and the bends stay.
//! Bends change with blocks in two cases, and
//! [`Move`](Event::Move) and [`Resize`](Event::Resize) list the new bends of the
//! wires concerned:
//!
//! - Both ends of a wire moved. The bends move along.
//! - A port moved past a part of its wire, so that the wire would turn back to a
//!   bend, cross itself or run through the moved block. The wire loses the bends
//!   next to that port, and the others stay. Without a useful bend, its route
//!   becomes automatic. [`Scene::simplified_routes`](geom::Scene::simplified_routes)
//!   defines the rule.
//!
//! The preview starts from the stored bends in every frame, so a block that
//! returns before the end of the drag gets its original wire back.
//!
//! [`Rotate`](Event::Rotate) and [`Flip`](Event::Flip) move ports as well, but
//! list no bends. The application calls the same function after the change:
//!
//! ```
//! use egui_flowgraph::geom::{DEFAULT_STUB, Diagram, RouteChange, Scene};
//!
//! /// Returns the bends to store after blocks turned.
//! fn after_turn<D: Diagram>(before: &D, after: &D) -> Vec<RouteChange<D::WireId>> {
//!     Scene::new(after).simplified_routes(&Scene::new(before), DEFAULT_STUB)
//! }
//! ```
//!
//! With another router, its [`stub`](geom::Router::stub) replaces `DEFAULT_STUB`.
//!
//! # Appearance
//!
//! Colours follow the egui theme. An [`Appearance`] paints block bodies through a
//! [`BlockPainter`], chooses the [`WireStyle`] of each wire and the [`OpenPortStyle`] of
//! each port without a wire, and paints on top of wires through a [`WirePainter`]. Every
//! method has a default.
//!
//! ```
//! use egui_flowgraph::geom::{Diagram, WireOf};
//! use egui_flowgraph::{Appearance, Flowgraph, FlowgraphState, WireStyle, egui};
//!
//! /// Dashed wires.
//! struct Dashed;
//!
//! impl<D: Diagram> Appearance<D> for Dashed {
//!     fn wire_style(&self, _wire: &WireOf<'_, D>, visuals: &egui::Visuals) -> WireStyle {
//!         WireStyle {
//!             dash: vec![6.0, 3.0],
//!             ..WireStyle::new(visuals)
//!         }
//!     }
//! }
//!
//! fn show<D: Diagram>(
//!     ui: &mut egui::Ui,
//!     diagram: &D,
//!     state: &mut FlowgraphState<D::BlockId, D::PortId, D::WireId>,
//! ) {
//!     Flowgraph::new(diagram, state).appearance(&Dashed).show(ui);
//! }
//! ```
//!
//! # Wire labels
//!
//! [`Wire::with_label`](geom::Wire::with_label) gives a wire a text, such as the
//! name of its signal:
//!
//! ```
//! use egui_flowgraph::geom::{Endpoint, Route, Wire};
//!
//! let (source, target) = (Endpoint::new(1, "out"), Endpoint::new(2, "in"));
//! let wire = Wire::new(7, source, target, Route::Automatic).with_label("speed");
//! assert_eq!(wire.label(), Some("speed"));
//! ```
//!
//! - The widget places the labels on free areas, above horizontal sections or beside
//!   vertical ones. [`geom::place_wire_labels`] defines the rule. Wires of one output
//!   with equal labels share one label on their common part.
//! - Labels keep clear of texts and badges that an [`Appearance`] paints through the
//!   methods of [`BlockPainter`] and [`WirePainter`]. Other drawings beyond the blocks
//!   are unknown to the widget.
//! - [`Flowgraph::label_zoom`] sets the zoom from which on the labels appear.
//! - A label without a free place, or in a view below that zoom, appears beside the
//!   pointer while the pointer is on the wire.
//! - Clicks and drags reach what is below a label.
//! - During a drag, the labels follow the wires. A label moves to another section when
//!   that one becomes the longest or when something covers its place.
//! - [`Appearance::paint_label`] replaces the drawing.
//!
//! # View controls
//!
//! The buttons "Fit", "Zoom out" and "Zoom in" and the zoom level are available in
//! three ways. The zoom buttons keep the middle of the view in place.
//!
//! **Panel over the canvas.** It is there by default, at the bottom right.
//! [`Flowgraph::view_panel`] takes the settings, and [`Flowgraph::view_buttons`]
//! replaces the contents of the buttons by other text or by icons. The library
//! contains no icons. Glyphs of an icon font are text, and images work as in any
//! egui button.
//!
//! ```
//! # use egui_flowgraph::egui;
//! use egui_flowgraph::geom::{Corner, Diagram};
//! use egui_flowgraph::{
//!     Flowgraph, FlowgraphState, ViewButton, ViewButtons, ViewItems, ViewPanel,
//! };
//!
//! fn show<D: Diagram>(
//!     ui: &mut egui::Ui,
//!     diagram: &D,
//!     state: &mut FlowgraphState<D::BlockId, D::PortId, D::WireId>,
//! ) {
//!     let panel = ViewPanel::Shown {
//!         corner: Corner::TopRight,
//!         items: ViewItems { percentage: false, ..ViewItems::ALL },
//!     };
//!     let buttons = ViewButtons {
//!         zoom_out: ViewButton::new("Zoom out").content("\u{2212}"),
//!         zoom_in: ViewButton::new("Zoom in").content("+"),
//!         ..Default::default()
//!     };
//!     Flowgraph::new(diagram, state)
//!         .view_panel(panel)
//!         .view_buttons(&buttons)
//!         .show(ui);
//! }
//! ```
//!
//! **Toolbar of the application.** [`ViewControls`] adds the same buttons to any
//! [`Ui`](egui::Ui), and [`ViewPanel::Hidden`] removes the panel.
//!
//! ```
//! # use egui_flowgraph::egui;
//! use egui_flowgraph::geom::Diagram;
//! use egui_flowgraph::{Flowgraph, FlowgraphState, ViewControls, ViewPanel};
//!
//! fn show<D: Diagram>(
//!     ui: &mut egui::Ui,
//!     diagram: &D,
//!     state: &mut FlowgraphState<D::BlockId, D::PortId, D::WireId>,
//! ) {
//!     ui.horizontal(|ui| ViewControls::new(&mut state.viewport).show(ui));
//!     Flowgraph::new(diagram, state).view_panel(ViewPanel::Hidden).show(ui);
//! }
//! ```
//!
//! **Own buttons, menus and keys.** The application sets
//! [`FlowgraphState::viewport`]. The next frame shows the new view.
//!
//! ```
//! # use egui_flowgraph::egui;
//! use egui_flowgraph::{FlowgraphState, Viewport};
//!
//! fn menu<B, P, W>(ui: &mut egui::Ui, state: &mut FlowgraphState<B, P, W>) {
//!     if ui.button("Show all").clicked() {
//!         state.viewport = Viewport::Fit;
//!     }
//!     if ui.button("Double size").clicked()
//!         && let Viewport::View(view) = state.viewport
//!     {
//!         state.viewport = Viewport::View(view.zoomed(2.0, view.center()));
//!     }
//! }
//! ```
//!
//! # Replacing the router
//!
//! [`MazeRouter`](geom::MazeRouter) leads wires around blocks, and keeps wires of
//! different outputs apart. Its fields set the distances. When the user finishes a
//! drag, all automatic wires are routed again, and some that the drag did not touch
//! can take another way.
//!
//! [`SimpleRouter`](geom::SimpleRouter) picks the best of a few shapes per wire and
//! takes less time. It does not see other wires, so a change affects no other wire,
//! but wires of different outputs can lie on top of each other, and in a crowded
//! diagram a wire can cross a block.
//!
//! An application can implement [`Router`](geom::Router) itself:
//!
//! ```
//! # use egui_flowgraph::egui;
//! use egui_flowgraph::geom::{Diagram, Point, RouteRequest, Router};
//! use egui_flowgraph::{Flowgraph, FlowgraphState};
//!
//! /// Leads every wire along a line above all blocks.
//! struct Above;
//!
//! impl Router for Above {
//!     fn route(&self, request: &RouteRequest<'_>) -> Vec<Point> {
//!         let tops = request.obstacles.iter().map(|block| block.min().y);
//!         let y = tops.fold(f32::INFINITY, f32::min) - 2.0 * self.stub();
//!         let (from, to) = (request.source, request.target);
//!         let start = from.position + from.normal() * self.stub();
//!         let end = to.position + to.normal() * self.stub();
//!         vec![Point::new(start.x, y), Point::new(end.x, y)]
//!     }
//! }
//!
//! fn show<D: Diagram>(
//!     ui: &mut egui::Ui,
//!     diagram: &D,
//!     state: &mut FlowgraphState<D::BlockId, D::PortId, D::WireId>,
//! ) {
//!     Flowgraph::new(diagram, state).router(&Above).show(ui);
//! }
//! ```
//!
//! - The router returns corner points and cannot move blocks.
//! - The result need not be orthogonal: the library inserts the missing corners.
//! - Wires with bends placed by the user do not reach the router. It finds them
//!   among the other wires in [`RouteRequest::wires`](geom::RouteRequest::wires).
//! - A router that ignores other wires returns `false` from
//!   [`Router::depends_on_wires`](geom::Router::depends_on_wires), so that a new
//!   wire does not route the others again.
//! - Routes are cached. A router with settings returns a hash of them from
//!   [`Router::cache_key`](geom::Router::cache_key).
//!
//! # SVG export
//!
//! [`geom::render_svg`] draws the same diagram without a window. With the router
//! of the widget, the wires take the same routes. Symbols and wire styles come
//! from an [`SvgStyle`](geom::SvgStyle), because an [`Appearance`] paints with
//! egui.
//!
//! ```
//! use egui_flowgraph::geom::{DefaultStyle, Diagram, MazeRouter, Scene, render_svg};
//!
//! fn export<D: Diagram>(diagram: &D) -> String {
//!     render_svg(&Scene::new(diagram), &MazeRouter::default(), &DefaultStyle)
//! }
//! ```
//!
//! A command-line tool depends on `egui_flowgraph_geom` alone and does not build
//! egui.
//!
//! # Storing with serde
//!
//! The feature `serde` implements `Serialize` and `Deserialize` for:
//!
//! - [`FlowgraphState`], with the view and the selection. The ids of blocks and
//!   wires have to implement the traits as well.
//! - [`ViewPanel`] and [`ViewItems`], the settings of the view controls.
//! - The types in [`geom`] that an application stores with its model, such as
//!   [`Point`](geom::Point), [`Rect`](geom::Rect),
//!   [`Orientation`](geom::Orientation) and [`Endpoint`](geom::Endpoint).
//!
//! ```
//! # #[cfg(feature = "serde")]
//! # fn main() -> Result<(), serde_json::Error> {
//! use egui_flowgraph::{FlowgraphState, View, ViewPanel, Viewport, geom::Point};
//!
//! let mut state = FlowgraphState::<u32, u8, u32>::default();
//! state.viewport = Viewport::View(View::new(Point::new(120.0, 40.0), 1.5));
//! let text = serde_json::to_string(&(&state, ViewPanel::Hidden))?;
//!
//! type Stored = (FlowgraphState<u32, u8, u32>, ViewPanel);
//! let (loaded, panel): Stored = serde_json::from_str(&text)?;
//! assert_eq!(loaded.viewport, state.viewport);
//! assert_eq!(panel, ViewPanel::Hidden);
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "serde"))]
//! # fn main() {}
//! ```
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
mod fade;
mod interact;
mod keyboard;
mod labels;
mod paint;
mod state;
mod view;
mod widget;

pub use egui;
pub use egui_flowgraph_geom as geom;

pub use appearance::{
    Appearance, BlockPainter, DefaultAppearance, ItemState, LabelPainter, LabelPosition,
    OpenPortStyle, WirePainter, WireStyle,
};
pub use controls::{ViewButton, ViewButtons, ViewControls, ViewItems, ViewPanel};
pub use event::{Action, Event, EventOf};
pub use paint::paint_blocks;
pub use state::{FlowgraphState, Selection};
pub use view::{Transform, View, Viewport};
pub use widget::{Flowgraph, FlowgraphResponse};

/// Compiles the code of the README.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
