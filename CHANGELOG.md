# Changelog

Notable changes per release of `egui_flowgraph` and `egui_flowgraph_geom`,
which share one version number. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

Contents of the first release, 0.1.0. It requires egui 0.38 and Rust 1.95.

### Added

`egui_flowgraph`, the widget for egui:

- Widget `Flowgraph` with pan, zoom, selection and marquee, which shows any
  diagram that implements `Diagram`.
- Zoom with the mouse wheel. Two fingers on a touchpad move the view on Wayland and
  macOS. Elsewhere egui does not tell them from a wheel, and they zoom.
- Editing with a preview and one `Event` per action: move, resize, rotate, flip,
  delete, connect, reconnect, disconnect, and routes placed by the user. `Action`
  gives menus and toolbars the events of the keys.
- Wires that drop bends which a moved or resized block makes obsolete. The events
  `Move` and `Resize` list the new bends of all wires that they change.
- Events for copy, cut, paste and duplicate, with the keys of the platform and
  Ctrl+D. They list the selected blocks and all wires between them. The
  application owns the contents of the clipboard. `Action::event` takes the diagram
  to find these wires.
- Wires that fade over from their route during a drag to the settled one after it. The
  `animation_time` of the egui style sets the duration, and `0.0` switches the fade off.
- Wires that are allowed but do not fit: `Diagram::can_connect` answers
  `CanConnect::Mismatch`, and the widget shows the port and the drawn wire in the
  error colour of the egui style. `Diagram::mismatch_reason` gives a text for the user.
- Events for double-click and context menu.
- Keyboard focus with `Flowgraph::focusable`, off by default. Tab goes through the
  blocks, arrow keys move them or the view, Shift+F10 asks for a context menu, and the
  keys for editing act wherever the pointer is.
- Trait `Appearance` for block symbols, wire styles and wire decorations.
- Buttons for zoom and fit, as a panel over the canvas (`ViewPanel`) or in a
  toolbar of the application (`ViewControls`), with replaceable contents
  (`ViewButtons`). A fit keeps the diagram clear of the panel.
- Marks at ports without a wire, which show the direction of the signal.
  `Appearance::open_port_style` gives a mark another colour and a dotted stub, or leaves it
  out, for example while the pointer is not over the block. Rings on
  hovered ports and on allowed targets of a connection contain the same mark.
- Block names that keep clear of port names and marks.
- `paint_blocks`, which paints the blocks of a diagram without the widget, for example
  in a palette of new blocks.
- `BlockPainter::colored_text`, a text of a block in another colour than its name.
- `BlockPainter::port_names`, the port names of a block with their places, for
  applications that paint their own blocks.
- Labels of wires on free areas beside them, which keep clear of the texts and badges
  that an `Appearance` paints. `Flowgraph::label_zoom` sets the zoom from which on they
  appear. A label that is hidden or has no free place appears beside the pointer while
  the pointer is on its wire.
- `Appearance::paint_label` with `LabelPainter`, for another drawing of the labels.
- Names of blocks, ports and buttons for screen readers.
- Feature `serde` for the view, the selection and the settings of the panel.

`egui_flowgraph_geom`, the geometry without a dependency on egui:

- Trait `Diagram`, blocks in four orientations with ports on every side, and
  lookup by id through `Scene`.
- `PortNames`, the rule of a block for drawing port names: from two ports in a
  direction upwards, or always.
- `Block::place_port_names`, which places the drawn port names of a block. Crowded
  names at the top or bottom are upright, and names that still overlap shrink
  together, down to half their size. A name that is longer than the block shrinks by
  itself, and ends with an ellipsis if it is too long even then; `PortName::text` is the
  text to draw. The widget and the SVG export use it.
- `svg_port_names` and `svg_text_width`, the places and the text widths of the SVG
  export, for applications that draw their own blocks in it.
- `Port::with_text`, a text such as a sign that is drawn in place of the name, or
  nothing. Accessible names keep the name.
- `Wire::with_label` and `Wire::label`, the text of a wire. `Wire` has a private field
  for it, so `Wire::new` is the only way to create one.
- `place_wire_labels`, which places the labels clear of blocks, texts, marks and, where
  possible, of crossing wires. Wires of one output with equal labels share one.
- Labels of wires in the SVG export. `svg_wire_labels` returns their places, and
  `SvgStyle::occupied` the areas that they keep clear of.
- `wires_between`, the wires with both ends in a set of blocks.
- `Scene::open_ports` and `PortRef::mark` for ports without a wire. The SVG export
  draws the same marks as the widget, apart from those that
  `SvgStyle::marks_open_port` leaves out.
- Trait `Router`, bends placed by the user, and the route cache `Routes`.
- `MazeRouter`, the router of the widget by default. It leads wires around blocks,
  keeps wires of different outputs apart, and lets wires of one output share a
  trunk. During a drag, a wire keeps its shape while that is clear of blocks and not
  much more expensive than the best one. It accepts all finite coordinates and any
  number of bends.
- `Block::with_text_areas`, the areas of texts that the application draws outside a
  block, such as its name. `MazeRouter` leads wires around them where a way of similar
  cost exists, and the preview of an edit moves them with the block. A router gets them
  as `RouteRequest::texts`. Without areas, wires can cross such texts.
- `SimpleRouter`, which picks the best of a few shapes and ignores other wires.
- `RouteRequest::wires`, `pending` and `previous`, which give a router the other
  wires and, during a drag, the last path. `Router::depends_on_wires` tells whether
  it uses the other wires.
- `Routes::path_between` for a wire that the diagram does not contain yet.
- Junctions of wires from the same output, hit testing, marquee selection, and
  snapping to blocks and grid.
- `Block::with_snap_port`, which aligns a moved block by one of its ports, so that the
  wire becomes straight. `Snapping::point` does the same for a point.
- `FlowgraphResponse::view_panel`, the place of the panel with the view controls, for
  overlays that leave it free.
- `Block::with_corner_on_grid`, which aligns a moved block only where its top left corner
  stays on the grid. `Snapping::moved_on_grid` does the same for a rectangle.
- Snapping of a moved block whose port gets in line with a segment of a manual wire,
  through `Scene::segment_lines`. The wire then has no small step at the port.
- Preview of edits through `Scene::set_rect`, `Scene::set_route` and
  `Scene::take_wire`.
- Removal of obsolete bends through `Scene::simplified_routes`.
- `Scene::free_offset`, the nearest free place for a group of pasted, duplicated or
  new blocks, with a clearance and an optional grid.
- `Scene::align` and `Scene::distribute`, which return a `BlockMove` for each block
  that has to move.
- SVG export through `render_svg`, with symbols, wire styles, wire decorations,
  an overlay such as a legend, and a background from `SvgStyle`.
- Feature `serde` for the types that an application stores with its model.
