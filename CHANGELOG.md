# Changelog

Notable changes per release of `egui_flowgraph` and `egui_flowgraph_geom`,
which share one version number. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `egui_flowgraph_geom`: model trait `Diagram`, port geometry for blocks in
  four orientations, and lookup of blocks and ports by id through `Scene`.
- `egui_flowgraph_geom`: replaceable `Router` with the built-in
  `SimpleRouter`, manual bends and segment dragging through `Path`, and the
  route cache `Routes`.
- `egui_flowgraph_geom`: junctions of wires from the same output, hit testing,
  marquee selection, snapping to blocks, grid and the start of the drag, and SVG
  export.
- `egui_flowgraph_geom`: diagram bounds, points along a path, and rerouting when
  the application replaces the router.
- `egui_flowgraph`: widget `Flowgraph` with pan, zoom, selection, marquee, and
  events for selection, double-click and context menu.
- `egui_flowgraph`: editing with preview and one event per action: move, resize,
  rotate, flip, delete, connect, reconnect, disconnect, and routes placed by the
  user. `Action` gives menus and toolbars the events of the keys.
- `egui_flowgraph`: `Appearance` for custom block symbols, wire styles and wire
  decorations.
- `egui_flowgraph_geom`: preview of edits through `Scene::set_rect`,
  `Scene::set_route` and `Scene::take_wire`; `nearest_port`; smallest block
  sizes through `Diagram::min_size`.
- Feature `serde` in both crates, for the view state and for the types that an
  application stores with its model.
- `egui_flowgraph`: buttons for zoom and fit, as a panel over the canvas
  (`ViewPanel`) or in a toolbar of the application (`ViewControls`), with
  replaceable contents (`ViewButtons`).
