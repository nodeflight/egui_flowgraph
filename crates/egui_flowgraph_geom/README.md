# egui_flowgraph_geom

Model traits and geometry for block diagrams: oriented blocks, typed ports on
any side, and orthogonal wires. The crate has no dependencies by default,
so programs without a GUI can use it. The feature `serde` adds serialization of
points, rectangles, orientations and endpoints.

- Orthogonal routing with a replaceable router, and bends placed by the user
- Route cache that reroutes only affected wires while a block is dragged
- Junctions, hit testing, and snapping to blocks and grid
- SVG export with custom block symbols and wire styles

The example `control_loop` writes the SVG of a control loop:

```sh
cargo run -p egui_flowgraph_geom --example control_loop -- control_loop.svg
```

The egui widget is in the `egui_flowgraph` crate.

Status: in development. The API changes without notice before the first
release.

## Licence

Licensed under either of Apache License, Version 2.0 (`LICENSE-APACHE`) or MIT
license (`LICENSE-MIT`), at the user's option.
