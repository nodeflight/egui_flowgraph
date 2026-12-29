# egui_flowgraph_geom

Model trait, geometry, routing and SVG export for block diagrams: blocks that
face in any of four directions, typed ports on every side, and orthogonal wires.

The crate has no dependencies by default, so command-line tools and servers use
it without a GUI library. The editor widget for egui is in the crate
`egui_flowgraph`, which shows the same diagrams from the same trait.

- **Model:** the trait `Diagram` lists blocks and wires of the application. The
  crate keeps no copy of them.
- **Routing:** `MazeRouter` leads wires around blocks and keeps wires of different
  outputs apart. `SimpleRouter` picks the best of a few shapes per wire, in less
  time. An application can implement the trait `Router` itself. Bends that the user
  placed stay where they are, until a moved block makes them obsolete.
- **Route cache:** while a block moves, only the wires that it affects are routed
  again.
- **Wire labels** on free places beside the wires, clear of blocks and other texts.
- **SVG export** with block symbols, port names, wire labels, marks at ports without a
  wire, and wire styles of the application.
- **Interaction geometry:** hit testing, marquee selection, junctions, and
  snapping to blocks and grid.
- **Feature `serde`:** serialization of points, rectangles, corners,
  orientations, sides, directions, endpoints and the rule for port names.

`MazeRouter` places one wire after another. In a crowded diagram, a wire without a
free way crosses a block or lies on another wire. `SimpleRouter` does not see other
wires, so wires from different outputs can lie on top of each other.

`MazeRouter` routes 250 wires between 150 blocks in 9 to 13 ms on an AMD Ryzen 7
5800X, and `SimpleRouter` in 1 to 9 ms (`cargo bench -p egui_flowgraph_geom`).

## Example

Writes two connected blocks as SVG:

```rust
use egui_flowgraph_geom::*;

struct Pair;

impl Diagram for Pair {
    type BlockId = u8;
    type PortId = &'static str;
    type WireId = u8;
    type PortType = ();

    fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
        [(0, "Source", 0.0), (1, "Sink", 140.0)].into_iter().map(|(id, name, x)| {
            let rect = Rect::from_min_size(Point::new(x, x / 2.0), Vec2::new(80.0, 40.0));
            let ports = [Port::input("in", "in", 0.5, ()), Port::output("out", "out", 0.5, ())];
            Block::new(id, name, rect, Orientation::Right, ports)
        })
    }

    fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
        let (source, target) = (Endpoint::new(0, "out"), Endpoint::new(1, "in"));
        std::iter::once(Wire::new(0, source, target, Route::Automatic))
    }

    // Only an editor asks for new connections.
    fn can_connect(
        &self,
        _source: PortRefOf<'_, Self>,
        _target: PortRefOf<'_, Self>,
        _replaced: Option<&u8>,
    ) -> CanConnect {
        CanConnect::No
    }
}

let svg = render_svg(&Scene::new(&Pair), &MazeRouter::default(), &DefaultStyle);
assert!(svg.contains("Source"));
```

The example `svg_export` writes a control loop with a feedback path, custom
symbols and a legend. In a clone of the repository:

```sh
cargo run -p egui_flowgraph_geom --example svg_export -- control_loop.svg
```

## Versions

Both crates share one version number. Version 0.1 requires Rust 1.95 or later.

Status: in development, before the first release. The API can change in every 0.x
version.

## Licence

Licensed under either of Apache License, Version 2.0 (`LICENSE-APACHE`) or MIT
license (`LICENSE-MIT`), at the user's option.
