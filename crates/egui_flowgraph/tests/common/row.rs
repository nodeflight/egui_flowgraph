//! Small diagram and a window around its widget.

use egui_flowgraph::egui::{
    Event as Input, Modifiers, MouseWheelSource, MouseWheelUnit, Pos2, TouchPhase, Ui, Vec2, vec2,
};
use egui_flowgraph::geom::{
    self, Block, BlockOf, CanConnect, Diagram, Endpoint, Orientation, Point, Port, PortRefOf, Rect,
    Route, Wire, WireOf,
};
use egui_flowgraph::{EventOf, Flowgraph, FlowgraphState, Transform, View, Viewport};
use egui_kittest::Harness;

/// Row of blocks of 60 by 40, 120 apart, each wired to the next.
pub struct Row {
    pub names: Vec<&'static str>,
}

impl Row {
    pub fn position(index: usize) -> Point {
        Point::new(index as f32 * 120.0, 0.0)
    }
}

impl Diagram for Row {
    type BlockId = &'static str;
    type PortId = u8;
    type WireId = usize;
    type PortType = ();

    fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
        self.names.iter().enumerate().map(|(i, &name)| {
            let ports = [
                Port::input(0, "in", 0.5, ()),
                Port::output(1, "out", 0.5, ()),
            ];
            let rect = Rect::from_min_size(Self::position(i), geom::Vec2::new(60.0, 40.0));
            Block::new(name, name, rect, Orientation::Right, ports)
        })
    }

    fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
        self.names.windows(2).enumerate().map(|(i, pair)| {
            let ends = (Endpoint::new(pair[0], 1), Endpoint::new(pair[1], 0));
            Wire::new(i, ends.0, ends.1, Route::Automatic)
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

pub type RowEvent = EventOf<Row>;

/// One widget with everything that it reported.
pub struct Pane {
    pub row: Row,
    pub state: FlowgraphState<&'static str, u8, usize>,
    pub events: Vec<RowEvent>,
    pub hovered: Option<geom::HitOf<Row>>,
    pub transform: Option<Transform>,
    pub view_panel: Option<egui_flowgraph::egui::Rect>,
}

impl Pane {
    pub fn new(names: &[&'static str]) -> Self {
        Self {
            row: Row {
                names: names.to_vec(),
            },
            state: FlowgraphState::default(),
            events: vec![],
            hovered: None,
            transform: None,
            view_panel: None,
        }
    }

    pub fn show(&mut self, ui: &mut Ui) {
        self.show_with(ui, |widget| widget);
    }

    pub fn show_with(
        &mut self,
        ui: &mut Ui,
        configure: impl for<'a> FnOnce(Flowgraph<'a, Row>) -> Flowgraph<'a, Row>,
    ) {
        let output = configure(Flowgraph::new(&self.row, &mut self.state)).show(ui);
        self.events.extend(output.events);
        self.hovered = output.hovered;
        self.transform = Some(output.transform);
        self.view_panel = output.view_panel;
    }

    pub fn screen(&self, x: f32, y: f32) -> Pos2 {
        let transform = self.transform.expect("the widget was shown");
        transform.to_screen(Point::new(x, y))
    }

    pub fn view(&self) -> View {
        match self.state.viewport {
            Viewport::View(view) => view,
            Viewport::Fit => panic!("the widget was shown"),
        }
    }

    pub fn selected(&self) -> (Vec<&'static str>, Vec<usize>) {
        let mut blocks: Vec<_> = self.state.selection.blocks().copied().collect();
        let mut wires: Vec<_> = self.state.selection.wires().copied().collect();
        blocks.sort_unstable();
        wires.sort_unstable();
        (blocks, wires)
    }
}

pub fn harness(names: &[&'static str]) -> Harness<'static, Pane> {
    let mut harness = Harness::builder()
        .with_size(vec2(600.0, 300.0))
        .build_ui_state(|ui, pane: &mut Pane| pane.show(ui), Pane::new(names));
    harness.run();
    harness
}

pub fn abc() -> Harness<'static, Pane> {
    harness(&["A", "B", "C"])
}

/// Scrolls by points, as a touchpad on Wayland.
pub fn touchpad<S>(h: &mut Harness<'_, S>, delta: Vec2, modifiers: Modifiers) {
    scroll(h, MouseWheelUnit::Point, delta, modifiers);
}

/// Turns a mouse wheel by notches.
pub fn wheel<S>(h: &mut Harness<'_, S>, delta: Vec2, modifiers: Modifiers) {
    scroll(h, MouseWheelUnit::Line, delta, modifiers);
}

fn scroll<S>(h: &mut Harness<'_, S>, unit: MouseWheelUnit, delta: Vec2, modifiers: Modifiers) {
    h.event_modifiers(
        Input::MouseWheel {
            unit,
            delta,
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers,
        },
        modifiers,
    );
    h.run_steps(20);
}

#[track_caller]
pub fn assert_near(a: Pos2, b: Pos2) {
    assert!((a - b).length() < 0.05, "{a:?} {b:?}");
}
