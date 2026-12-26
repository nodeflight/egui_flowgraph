# egui_flowgraph

Block diagram editor widget for [egui](https://github.com/emilk/egui): blocks
with an orientation, typed ports on any side, and orthogonal wires with bends
that the user can move. The application owns the model; the widget reads it
through a trait and returns events.

Status: in development. The widget shows diagrams and selects items; editing by
mouse is not implemented yet. The API changes without notice before the first
release.

The example `control_loop` shows a control loop with a feedback path:

```sh
cargo run -p egui_flowgraph --example control_loop
```

| Crate | Contents |
| - | - |
| `egui_flowgraph` | egui widget: drawing, interaction, events |
| `egui_flowgraph_geom` | Model traits and geometry, without a dependency on egui |

`egui_flowgraph` 0.1 requires egui 0.38 and Rust 1.95 or later.

## Licence

Licensed under either of Apache License, Version 2.0 (`LICENSE-APACHE`) or MIT
license (`LICENSE-MIT`), at the user's option.

Unless explicitly stated otherwise, any contribution intentionally submitted
for inclusion in this work, as defined in the Apache-2.0 license, is dual
licensed as above, without any additional terms or conditions.
