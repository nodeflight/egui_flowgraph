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
- Editing with a preview and one `Event` per action: move, resize, rotate, flip,
  delete, connect, reconnect, disconnect, and routes placed by the user. `Action`
  gives menus and toolbars the events of the keys.
- Wires that drop bends which a moved or resized block makes obsolete. The events
  `Move` and `Resize` list the new bends of all wires that they change.
- Events for copy, cut, paste and duplicate, with the keys of the platform and
  Ctrl+D. They list the selected blocks and all wires between them. The
  application owns the contents of the clipboard. `Action::event` takes the diagram
  to find these wires.
- Events for double-click and context menu.
- Trait `Appearance` for block symbols, wire styles and wire decorations.
- Buttons for zoom and fit, as a panel over the canvas (`ViewPanel`) or in a
  toolbar of the application (`ViewControls`), with replaceable contents
  (`ViewButtons`). A fit keeps the diagram clear of the panel.
- Marks at ports without a wire, which show the direction of the signal. Rings on
  hovered ports and on allowed targets of a connection contain the same mark.
- Block names that keep clear of port names and marks.
- `BlockPainter::port_names`, the port names of a block with their places, for
  applications that paint their own blocks.
- Names of blocks, ports and buttons for screen readers.
- Feature `serde` for the view, the selection and the settings of the panel.

`egui_flowgraph_geom`, the geometry without a dependency on egui:

- Trait `Diagram`, blocks in four orientations with ports on every side, and
  lookup by id through `Scene`.
- `PortNames`, the rule of a block for drawing port names: from two ports in a
  direction upwards, or always.
- `Block::place_port_names`, which places the drawn port names of a block. Crowded
  names at the top or bottom are upright, and names that still overlap shrink
  together, down to half their size. The widget and the SVG export use it.
- `svg_port_names` and `svg_text_width`, the places and the text widths of the SVG
  export, for applications that draw their own blocks in it.
- `wires_between`, the wires with both ends in a set of blocks.
- `Scene::open_ports` and `PortRef::mark` for ports without a wire. The SVG export
  draws the same marks as the widget.
- Trait `Router`, bends placed by the user, and the route cache `Routes`.
- `MazeRouter`, the router of the widget by default. It leads wires around blocks,
  keeps wires of different outputs apart, and lets wires of one output share a
  trunk. It accepts all finite coordinates and any number of bends.
- `SimpleRouter`, which picks the best of a few shapes and ignores other wires.
- `RouteRequest::wires`, `pending` and `previous`, which give a router the other
  wires and, during a drag, the last path. `Router::depends_on_wires` tells whether
  it uses the other wires.
- `Routes::path_between` for a wire that the diagram does not contain yet.
- Junctions of wires from the same output, hit testing, marquee selection, and
  snapping to blocks and grid.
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
