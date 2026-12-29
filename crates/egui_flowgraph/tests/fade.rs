//! Fade from the routes of a drag to the settled ones after its release.

mod common;

use std::cell::RefCell;

use egui_flowgraph::egui::{Color32, PointerButton, Pos2, Shape, Ui, pos2, vec2};
use egui_flowgraph::geom::{
    Block, BlockOf, CanConnect, Diagram, Endpoint, Orientation, Path, Point, Port, PortRefOf, Rect,
    Route, RouteRequest, Router, Vec2, Wire, WireOf,
};
use egui_flowgraph::*;
use egui_kittest::Harness;

use common::{begin_drag, button};

const PRIMARY: PointerButton = PointerButton::Primary;

/// Frames of 0.05 s, so that a fade of 0.15 s takes several.
const STEP: f32 = 0.05;

/// Colour of the only wire that fades.
const FADING: Color32 = Color32::from_rgb(200, 0, 0);
const RESTING: Color32 = Color32::from_rgb(0, 0, 200);

/// Turns at `x = 100` during a drag of the block, and at `x = 200` otherwise.
struct Turn;

impl Router for Turn {
    fn route(&self, request: &RouteRequest<'_>) -> Vec<Point> {
        let (from, to) = (request.source.position, request.target.position);
        let is_moving = request.previous.is_some();
        let x = if is_moving && from.y < 50.0 {
            100.0
        } else {
            200.0
        };
        vec![Point::new(x, from.y), Point::new(x, to.y)]
    }
}

/// Two wires, and a block whose drag crosses the upper one.
#[derive(Clone)]
struct Model {
    blocks: Vec<(u8, Rect)>,
    wires: Vec<u8>,
}

impl Model {
    fn new() -> Self {
        let block = |id, x, y| {
            let rect = Rect::from_min_size(Point::new(x, y), Vec2::new(40.0, 20.0));
            (id, rect)
        };
        Self {
            blocks: vec![
                block(0, 0.0, 0.0),
                block(1, 300.0, 60.0),
                block(2, 0.0, 200.0),
                block(3, 300.0, 260.0),
                block(4, 180.0, 120.0),
            ],
            wires: vec![0, 2],
        }
    }

    fn shift(&mut self, id: u8, offset: Vec2) {
        let block = self.blocks.iter_mut().find(|block| block.0 == id).unwrap();
        block.1 = block.1.translated(offset);
    }
}

impl Diagram for Model {
    type BlockId = u8;
    type PortId = u8;
    type WireId = u8;
    type PortType = ();

    fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
        self.blocks.iter().map(|&(id, rect)| {
            let ports = [
                Port::input(0, "in", 0.5, ()),
                Port::output(1, "out", 0.5, ()),
            ];
            Block::new(id, "", rect, Orientation::Right, ports)
        })
    }

    /// The id of a wire is that of its source.
    fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
        self.wires.iter().map(|&id| {
            let ends = (Endpoint::new(id, 1), Endpoint::new(id + 1, 0));
            Wire::new(id, ends.0, ends.1, Route::Automatic)
        })
    }

    fn can_connect(
        &self,
        _: PortRefOf<'_, Self>,
        _: PortRefOf<'_, Self>,
        _: Option<&u8>,
    ) -> CanConnect {
        CanConnect::Yes
    }
}

#[derive(Default)]
struct Colors(RefCell<Vec<(u8, Path)>>);

impl Appearance<Model> for Colors {
    fn paint_block(&self, _: &BlockPainter<'_, Model>) {}

    fn wire_style(&self, wire: &WireOf<'_, Model>, visuals: &egui::Visuals) -> WireStyle {
        let color = if wire.id == 0 { FADING } else { RESTING };
        WireStyle {
            color,
            ..WireStyle::new(visuals)
        }
    }

    fn decorate_wire(&self, wire: &WirePainter<'_, Model>) {
        let path = wire.path.clone();
        self.0.borrow_mut().push((wire.wire.id, path));
    }
}

/// What the application does with the events of a frame.
#[derive(Clone, Copy, PartialEq)]
enum Handling {
    Apply,
    Reject,
    /// Applies them one frame later.
    Delay,
}

struct Pane {
    model: Model,
    state: FlowgraphState<u8, u8, u8>,
    handling: Handling,
    delayed: Vec<EventOf<Model>>,
    transform: Transform,
    /// Paths that decorations get.
    paths: Vec<(u8, Path)>,
}

impl Pane {
    fn ui(&mut self, ui: &mut Ui) {
        let colors = Colors::default();
        let output = Flowgraph::new(&self.model, &mut self.state)
            .appearance(&colors)
            .router(&Turn)
            .grid(None)
            .view_panel(ViewPanel::Hidden)
            .show(ui);
        self.transform = output.transform;
        self.paths = colors.0.into_inner();
        let events = match self.handling {
            Handling::Apply => output.events,
            Handling::Reject => vec![],
            Handling::Delay => std::mem::replace(&mut self.delayed, output.events),
        };
        for event in events {
            if let Event::Move { blocks, offset, .. } = event {
                for block in blocks {
                    self.model.shift(block, offset);
                }
            }
        }
    }
}

type Test = Harness<'static, Pane>;

fn harness(handling: Handling, animation_time: f32) -> Test {
    let view = View::new(Point::new(170.0, 140.0), 1.0);
    let mut state = FlowgraphState::default();
    state.viewport = Viewport::View(view);
    let pane = Pane {
        model: Model::new(),
        state,
        handling,
        delayed: vec![],
        transform: view.transform(egui::Rect::ZERO),
        paths: vec![],
    };
    let mut h = Harness::builder()
        .with_size(vec2(600.0, 500.0))
        .with_step_dt(STEP)
        .with_max_steps(12)
        .build_ui_state(|ui, pane: &mut Pane| pane.ui(ui), pane);
    h.ctx
        .all_styles_mut(|style| style.animation_time = animation_time);
    h.run();
    h
}

fn screen(h: &Test, x: f32, y: f32) -> Pos2 {
    h.state().transform.to_screen(Point::new(x, y))
}

/// Drags block 4 onto the upper wire, and releases it in the last frame.
fn move_block(h: &mut Test) {
    // Clear of the port, and the pointer ends beside the wire, which it would
    // highlight.
    let from = screen(h, 192.0, 130.0);
    let by = vec2(0.0, -90.0);
    begin_drag(h, PRIMARY, from, by);
    assert_eq!(turns(h, FADING), [(100, 255)]);
    button(h, from + by, PRIMARY, false);
    assert_eq!(turns(h, FADING), [(100, 255)]);
}

/// Returns the canvas `x` of the vertical section and the opacity of each line with
/// the colour, in the order of painting.
fn turns(h: &Test, color: Color32) -> Vec<(i32, u8)> {
    let mut turns = vec![];
    for shape in &h.output().shapes {
        let Shape::Path(line) = &shape.shape else {
            continue;
        };
        // An arrowhead is closed.
        if line.closed {
            continue;
        }
        let egui::epaint::ColorMode::Solid(painted) = line.stroke.color else {
            continue;
        };
        let opacity = painted.a();
        let full = color.gamma_multiply(f32::from(opacity) / 255.0);
        let is_color = |a: u8, b: u8| a.abs_diff(b) <= 2;
        if opacity > 0 && is_color(full.r(), painted.r()) && is_color(full.b(), painted.b()) {
            let vertical = line.points.windows(2).find(|pair| pair[0].x == pair[1].x);
            let x = vertical.unwrap()[0].x;
            let canvas = h.state().transform.to_canvas(pos2(x, 0.0)).x;
            turns.push((canvas.round() as i32, opacity));
        }
    }
    turns
}

fn is_waiting_for_repaint(h: &Test) -> bool {
    let delay = h.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    delay.is_zero()
}

#[test]
fn changed_wire_fades_over_to_its_settled_route() {
    let mut h = harness(Handling::Apply, 0.2);
    move_block(&mut h);

    h.step();
    assert_eq!(turns(&h, FADING), [(100, 255)]);
    // Labels, decorations and clicks use the settled route at once.
    let corners = h.state().paths[0].1.corners();
    assert_eq!(corners[0].x, 200.0);

    // A third and two thirds of the time.
    h.step();
    let [(100, 255), (200, new)] = turns(&h, FADING)[..] else {
        panic!("{:?}", turns(&h, FADING));
    };
    assert!((165..=175).contains(&new), "{new}");
    h.step();
    let [(100, old), (200, 255)] = turns(&h, FADING)[..] else {
        panic!("{:?}", turns(&h, FADING));
    };
    assert!((165..=175).contains(&old), "{old}");
    // The other wire is painted once.
    assert_eq!(turns(&h, RESTING), [(200, 255)]);
    assert!(is_waiting_for_repaint(&h));

    h.step();
    h.step();
    assert_eq!(turns(&h, FADING), [(200, 255)]);
    assert!(!is_waiting_for_repaint(&h));
}

#[test]
fn style_without_animations_has_no_fade() {
    let mut h = harness(Handling::Apply, 0.0);
    move_block(&mut h);
    h.step();
    assert_eq!(turns(&h, FADING), [(200, 255)]);
    // egui itself asks for one frame after the release. A fade would take longer.
    h.step();
    assert!(!is_waiting_for_repaint(&h));
}

#[test]
fn other_diagram_than_the_preview_does_not_fade() {
    for handling in [Handling::Reject, Handling::Delay] {
        let mut h = harness(handling, 0.2);
        move_block(&mut h);
        for _ in 0..4 {
            h.step();
            assert_eq!(turns(&h, FADING), [(200, 255)]);
        }
    }
}

/// Releases the block and shows the first third of the fade.
fn fading() -> Test {
    let mut h = harness(Handling::Apply, 0.2);
    move_block(&mut h);
    h.step();
    h.step();
    assert_eq!(turns(&h, FADING).len(), 2);
    h
}

#[test]
fn changed_diagram_ends_the_fade() {
    let changes: [fn(&mut Model); 4] = [
        // Undo.
        |model| model.shift(4, Vec2::new(0.0, 90.0)),
        |model| model.shift(1, Vec2::new(0.0, 30.0)),
        |model| model.wires.reverse(),
        |model| {
            model.blocks.pop();
        },
    ];
    for change in changes {
        let mut h = fading();
        change(&mut h.state_mut().model);
        h.step();
        assert_eq!(turns(&h, FADING), [(200, 255)]);
    }
    let mut h = fading();
    h.state_mut().model.wires.remove(0);
    h.step();
    assert_eq!(turns(&h, FADING), []);
    assert_eq!(turns(&h, RESTING), [(200, 255)]);
}

#[test]
fn next_drag_ends_the_fade() {
    let mut h = fading();
    // Block 3, away from the wire that fades.
    let from = screen(&h, 320.0, 270.0);
    h.hover_at(from);
    button(&mut h, from, PRIMARY, true);
    h.hover_at(from + vec2(30.0, 0.0));
    h.step();
    assert_eq!(turns(&h, FADING), [(200, 255)]);
}

#[test]
fn cancelled_drag_does_not_fade() {
    let mut h = harness(Handling::Apply, 0.2);
    let from = screen(&h, 200.0, 130.0);
    begin_drag(&mut h, PRIMARY, from, vec2(0.0, -90.0));
    h.key_press(egui::Key::Escape);
    h.step();
    assert_eq!(turns(&h, FADING), [(200, 255)]);
}
