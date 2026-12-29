//! Times frames of the widget with 150 blocks and 250 wires.
//!
//! Run with `cargo bench -p egui_flowgraph`. The times cover the CPU work of a
//! frame: the widget, and the tessellation that egui does after it. The GPU is
//! not included.

use std::time::Instant;

use egui_flowgraph::egui::{self, Event, Modifiers, PointerButton, Pos2, RawInput, pos2, vec2};
use egui_flowgraph::geom::{
    Block, BlockOf, CanConnect, Diagram, Endpoint, Orientation, Point, Port, PortRefOf, Rect,
    Route, Vec2, Wire, WireOf,
};
use egui_flowgraph::{Flowgraph, FlowgraphState, Selection, View, Viewport};

const COLUMNS: usize = 15;
const ROWS: usize = 10;
const WIRES: usize = 250;
const SCREEN: egui::Vec2 = vec2(1920.0, 1080.0);

struct Model {
    names: Vec<String>,
}

impl Diagram for Model {
    type BlockId = usize;
    type PortId = u8;
    type WireId = usize;
    type PortType = ();

    fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
        self.names.iter().enumerate().map(|(id, name)| {
            let ports = [
                Port::input(0, "a", 0.25, ()),
                Port::input(1, "b", 0.75, ()),
                Port::output(2, "out", 0.5, ()),
            ];
            let corner = Point::new((id % COLUMNS) as f32 * 180.0, (id / COLUMNS) as f32 * 110.0);
            let rect = Rect::from_min_size(corner, Vec2::new(80.0, 50.0));
            Block::new(id, name, rect, Orientation::Right, ports)
        })
    }

    fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
        (0..WIRES).map(|id| {
            // Leads one to three columns to the right, up to one row down.
            let from = (id * 7) % (COLUMNS * ROWS);
            let to = (from + 1 + id % 3 + COLUMNS * (id % 2)) % (COLUMNS * ROWS);
            let (source, target) = (Endpoint::new(from, 2), Endpoint::new(to, (id % 2) as u8));
            Wire::new(id, source, target, Route::Automatic)
        })
    }

    fn can_connect(
        &self,
        _: PortRefOf<'_, Self>,
        _: PortRefOf<'_, Self>,
        _: Option<&usize>,
    ) -> CanConnect {
        CanConnect::Yes
    }
}

/// Runs 300 frames and prints the median and the largest time of the widget and
/// of the whole CPU work. `change` prepares the state before each frame and
/// returns the input.
fn time(
    name: &str,
    model: &Model,
    mut change: impl FnMut(usize, &mut FlowgraphState<usize, u8, usize>) -> Vec<Event>,
) {
    let context = egui::Context::default();
    let mut state = FlowgraphState::default();
    let (mut widget, mut total) = (vec![], vec![]);
    for frame in 0..310 {
        let events = change(frame, &mut state);
        let input = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, SCREEN)),
            time: Some(frame as f64 / 60.0),
            events,
            ..RawInput::default()
        };
        let start = Instant::now();
        let mut shown = 0.0;
        let output = context.run_ui(input, |ui| {
            let start = Instant::now();
            Flowgraph::new(model, &mut state).show(ui);
            shown = start.elapsed().as_secs_f64() * 1e3;
        });
        let primitives = context.tessellate(output.shapes, output.pixels_per_point);
        std::hint::black_box(primitives);
        // The first frames route the wires and rasterize the text.
        if frame >= 10 {
            widget.push(shown);
            total.push(start.elapsed().as_secs_f64() * 1e3);
        }
    }
    let summary = |times: &mut Vec<f64>| {
        times.sort_by(f64::total_cmp);
        (times[times.len() / 2], times[times.len() - 1])
    };
    let (widget, total) = (summary(&mut widget), summary(&mut total));
    println!(
        "{name:<12} widget median {:6.3} ms  max {:6.3} ms   with tessellation median {:6.3} ms  max {:6.3} ms",
        widget.0, widget.1, total.0, total.1
    );
}

/// Returns the input of a drag that starts at `from` and leads around a circle.
fn drag(frame: usize, from: Pos2) -> Vec<Event> {
    let angle = frame as f32 * 0.05;
    let to = from + vec2(angle.sin(), 1.0 - angle.cos()) * 150.0;
    match frame {
        0 => vec![Event::PointerMoved(from)],
        1 => vec![Event::PointerButton {
            pos: from,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }],
        _ => vec![Event::PointerMoved(to)],
    }
}

fn main() {
    let names = (0..COLUMNS * ROWS).map(|i| format!("Block {i}")).collect();
    let model = Model { names };
    let view = |x: f32, zoom: f32| Viewport::View(View::new(Point::new(x, 520.0), zoom));
    let at = |position: Pos2| vec![Event::PointerMoved(position)];
    let still = pos2(5.0, 5.0);
    time("idle", &model, |_, state| {
        state.viewport = view(1300.0, 0.7);
        at(still)
    });
    time("hover", &model, |frame, state| {
        state.viewport = view(1300.0, 0.7);
        at(pos2(frame as f32 * 5.0, 500.0))
    });
    time("pan", &model, |frame, state| {
        state.viewport = view(1000.0 + frame as f32 * 2.0, 0.7);
        at(still)
    });
    time("zoom", &model, |frame, state| {
        state.viewport = view(1300.0, 0.5 + frame as f32 * 0.002);
        at(still)
    });
    // Block 67 is in the middle: its centre is at (1300, 465), and its output 40
    // to the right.
    let middle = pos2(960.0, 501.5);
    time("move block", &model, |frame, state| {
        state.viewport = view(1300.0, 0.7);
        drag(frame, middle)
    });
    time("move all", &model, |frame, state| {
        state.viewport = view(1300.0, 0.7);
        if frame == 0 {
            state.selection = Selection::new(0..COLUMNS * ROWS, []);
        }
        drag(frame, middle)
    });
    time("connect", &model, |frame, state| {
        state.viewport = view(1300.0, 0.7);
        drag(frame, middle + vec2(28.0, 0.0))
    });
}
