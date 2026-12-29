# egui_flowgraph

Block diagram editor widget for [egui](https://github.com/emilk/egui), in the
manner of signal-flow and control diagrams: blocks that face in any of four
directions, typed ports on every side, and orthogonal wires whose bends the user
can move.

![Control loop with a feedback path in the dark theme][dark]

![The same diagram in the light theme][light]

## Features

- **Editing:** move, resize, rotate, flip, connect, reconnect and delete, with a
  preview during the drag and one event per action, which suits undo.
- **Copy, cut, paste and duplicate** as events that list the blocks and the wires
  between them. The application chooses the text format of the clipboard.
- **Wires:** automatic orthogonal routes, segments that the user drags into
  place, and junction dots where wires from one output separate. A wire drops
  bends that a moved block makes obsolete.
- **Wire labels,** such as signal names, on free places beside the wires. Wires of one
  output with equal labels share one. Labels without space appear at the pointer.
- **Typed ports:** the application decides which ports connect. The widget marks
  the allowed targets while the user draws a wire. Ports without a wire show the
  direction of their signal.
- **Snapping** to the edges and centres of other blocks, and to a grid.
- **View:** pan, zoom about the pointer, fit, and an optional panel with buttons
  whose text or icons the application replaces.
- **Keyboard:** optional focus, with keys that go through the blocks, move them and
  open a context menu.
- **Custom drawing:** block symbols, wire styles, and decorations on wires.
  Colours follow the light and dark theme of egui.
- **Routing** around blocks, with wires of different outputs beside each other. An
  application replaces the router by a trait with one required method.
- **SVG export** without a window, from a geometry crate that does not depend on
  egui.
- **Accessibility:** screen readers and UI tests find blocks and ports by name.
- **Storage:** optional `serde` support for the view, the selection and the
  geometry types.

With 150 blocks and 250 wires, a frame takes about 1.3 ms of CPU time on an AMD
Ryzen 7 5800X, and about 2.8 ms while the zoom changes
(`cargo bench -p egui_flowgraph`). The frame after a change of the diagram takes 9
to 13 ms more, because it routes all wires.

## Who does what

| The application | The widget |
| - | - |
| Owns blocks and wires, and lists them in every frame | Draws them and keeps no copy |
| Decides which ports connect | Marks allowed ports and refuses the others |
| Applies events to its model, with undo if it has any | Reports each action of the user as one event |
| Owns the view state and may store it | Pans, zooms, selects and routes wires |
| Paints symbols and decorations, or uses the defaults | Provides painters with zoom and theme applied |

## Example

A complete program in which the user moves blocks, and connects and deletes
wires:

```rust,no_run
use eframe::egui;
use egui_flowgraph::geom::*;
use egui_flowgraph::{Event, Flowgraph, FlowgraphState};

struct Model {
    blocks: Vec<(&'static str, Point)>,
    /// Source and target block, which also identify the wire.
    links: Vec<(usize, usize)>,
}

impl Diagram for Model {
    type BlockId = usize;
    type PortId = &'static str;
    type WireId = (usize, usize);
    type PortType = ();

    fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
        self.blocks.iter().enumerate().map(|(id, &(name, corner))| {
            let rect = Rect::from_min_size(corner, Vec2::new(80.0, 40.0));
            let ports = [Port::input("in", "in", 0.5, ()), Port::output("out", "out", 0.5, ())];
            Block::new(id, name, rect, Orientation::Right, ports)
        })
    }

    fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
        self.links.iter().map(|&(from, to)| {
            let (source, target) = (Endpoint::new(from, "out"), Endpoint::new(to, "in"));
            Wire::new((from, to), source, target, Route::Automatic)
        })
    }

    /// Allows one wire per input.
    fn can_connect(
        &self,
        _source: PortRefOf<'_, Self>,
        target: PortRefOf<'_, Self>,
        _replaced: Option<&Self::WireId>,
    ) -> CanConnect {
        let is_allowed = self.links.iter().all(|&(_, to)| to != target.block.id);
        is_allowed.into()
    }

    /// Gives all blocks a fixed size.
    fn min_size(&self, _block: &BlockOf<'_, Self>) -> Option<Vec2> {
        None
    }
}

struct App {
    model: Model,
    state: FlowgraphState<usize, &'static str, (usize, usize)>,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let output = Flowgraph::new(&self.model, &mut self.state).show(ui);
        let Model { blocks, links } = &mut self.model;
        for event in output.events {
            match event {
                Event::Move { blocks: moved, offset, .. } => {
                    for id in moved {
                        blocks[id].1 = blocks[id].1 + offset;
                    }
                }
                Event::Connect { source, target } => links.push((source.block, target.block)),
                Event::Disconnect { wire } => links.retain(|link| *link != wire),
                Event::Delete { wires, .. } => links.retain(|link| !wires.contains(link)),
                // Ignored actions leave the diagram as it was.
                _ => {}
            }
        }
    }
}

fn main() -> eframe::Result {
    let model = Model {
        blocks: vec![
            ("Source", Point::new(0.0, 0.0)),
            ("Filter", Point::new(140.0, 60.0)),
            ("Sink", Point::new(280.0, 0.0)),
        ],
        links: vec![(0, 1)],
    };
    let app = App { model, state: FlowgraphState::default() };
    eframe::run_native("Blocks", Default::default(), Box::new(|_| Ok(Box::new(app))))
}
```

The [API documentation](https://docs.rs/egui_flowgraph) continues with a guide to
all events, custom drawing, the view controls and the router.

The screenshots show the example `control_loop`, which has custom symbols, undo
and redo, and a context menu. In a clone of the repository:

```sh
cargo run -p egui_flowgraph --example control_loop
```

## Limits

- The router places one wire after another and never revises an earlier one. In a
  crowded diagram, wires can cross more often than necessary, and a wire without a
  free way crosses a block or lies on another wire. The user can move its segments.
- At the end of a drag, wires that the drag did not touch can take another way.
- In a crowded diagram, some wire labels have no free place. They appear only while
  the pointer is on the wire, and are missing in the SVG export.
- Copy and paste, alignment and distribution of blocks are not included.
- Tests run on Linux. Touch input, macOS and Windows are not tested.

## Versions

| `egui_flowgraph` | egui | Rust |
| - | - | - |
| 0.1 | 0.38 | 1.95 or later |

| Crate | Contents |
| - | - |
| `egui_flowgraph` | egui widget: drawing, interaction, events |
| `egui_flowgraph_geom` | Model trait, geometry, routing and SVG export, without a dependency on egui |

Status: in development, before the first release. The API can change in every 0.x
version; `CHANGELOG.md` lists the changes. `CONTRIBUTING.md` describes how to
build and test.

## Licence

Licensed under either of Apache License, Version 2.0 (`LICENSE-APACHE`) or MIT
license (`LICENSE-MIT`), at the user's option.

Unless explicitly stated otherwise, any contribution intentionally submitted
for inclusion in this work, as defined in the Apache-2.0 license, is dual
licensed as above, without any additional terms or conditions.

[dark]: https://github.com/nodeflight/egui_flowgraph/raw/main/crates/egui_flowgraph/tests/snapshots/control_loop_dark.png
[light]: https://github.com/nodeflight/egui_flowgraph/raw/main/crates/egui_flowgraph/tests/snapshots/control_loop_light.png
