//! Labels of wires: drawing, zoom limit and hover.

mod common;

use egui_flowgraph::egui::{PointerButton, Pos2, Theme, Ui, vec2};
use egui_flowgraph::geom::{
    Block, BlockOf, CanConnect, Diagram, Endpoint, Hit, Orientation, Point, Port, PortRefOf, Rect,
    Route, TextPlace, Vec2, Wire, WireOf,
};
use egui_flowgraph::{
    Appearance, Flowgraph, FlowgraphResponse, FlowgraphState, LabelPainter, LabelPosition,
    Selection, Transform, View, ViewPanel, Viewport,
};
use egui_kittest::Harness;

use common::{begin_drag, click, snapshot};

type State = FlowgraphState<usize, u8, usize>;

/// Label that a frame painted, and its area on the screen.
type Drawn = (String, LabelPosition, TextPlace, egui_flowgraph::egui::Rect);

struct Signals {
    /// Name, and centre of a block of 60 by 40.
    blocks: Vec<(&'static str, Point)>,
    /// Source block, target block, bends and label.
    wires: Vec<(usize, usize, Vec<Point>, &'static str)>,
}

impl Diagram for Signals {
    type BlockId = usize;
    type PortId = u8;
    type WireId = usize;
    type PortType = ();

    fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
        self.blocks.iter().enumerate().map(|(id, &(name, center))| {
            let size = Vec2::new(60.0, 40.0);
            let rect = Rect::from_min_size(center + size * -0.5, size);
            let ports = [
                Port::input(0, "in", 0.5, ()),
                Port::output(1, "out", 0.5, ()),
            ];
            Block::new(id, name, rect, Orientation::Right, ports)
        })
    }

    fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
        let wires = self.wires.iter().enumerate();
        wires.map(|(id, (from, to, bends, label))| {
            let (source, target) = (Endpoint::new(*from, 1), Endpoint::new(*to, 0));
            Wire::new(id, source, target, Route::from_bends(bends)).with_label(*label)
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

/// Paints labels like the default and records them.
#[derive(Default)]
struct Recorder(std::cell::RefCell<Vec<Drawn>>);

impl Appearance<Signals> for Recorder {
    fn paint_label(&self, label: &LabelPainter<'_, Signals>) {
        let drawn = (
            label.text.to_owned(),
            label.position,
            label.place,
            label.rect(),
        );
        self.0.borrow_mut().push(drawn);
        label.paint_default();
    }
}

struct Pane {
    signals: Signals,
    state: State,
    drawn: Vec<Drawn>,
    hovered: Option<Hit<usize, u8, usize>>,
    transform: Option<Transform>,
    label_zoom: Option<f32>,
}

impl Pane {
    fn show(&mut self, ui: &mut Ui) {
        let recorder = Recorder::default();
        let mut widget = Flowgraph::new(&self.signals, &mut self.state)
            .appearance(&recorder)
            .view_panel(ViewPanel::Hidden);
        if let Some(zoom) = self.label_zoom {
            widget = widget.label_zoom(zoom);
        }
        let FlowgraphResponse {
            hovered, transform, ..
        } = widget.show(ui);
        self.hovered = hovered;
        self.transform = Some(transform);
        self.drawn = recorder.0.into_inner();
    }

    fn screen(&self, x: f32, y: f32) -> Pos2 {
        let transform = self.transform.expect("the widget was shown");
        transform.to_screen(Point::new(x, y))
    }

    /// Returns the texts at the wires.
    fn texts(&self) -> Vec<&str> {
        let beside = |(_, position, ..): &&Drawn| *position == LabelPosition::BesideWire;
        let drawn = self.drawn.iter().filter(beside);
        drawn.map(|(text, ..)| &**text).collect()
    }

    /// Returns the label at the pointer and its area.
    fn at_pointer(&self) -> Option<(&str, egui_flowgraph::egui::Rect)> {
        let mut drawn = self.drawn.iter();
        let (text, .., rect) = drawn.find(|label| label.1 == LabelPosition::AtPointer)?;
        Some((text, *rect))
    }
}

/// Shared, crossed, level and vertical labels, and one without a free place on the wire
/// from `C` to `D`.
fn signals() -> Signals {
    let at = Point::new;
    Signals {
        blocks: vec![
            ("Source", at(0.0, 0.0)),
            ("A", at(260.0, 0.0)),
            ("B", at(260.0, 100.0)),
            ("C", at(60.0, 190.0)),
            ("D", at(145.0, 190.0)),
            ("E", at(400.0, 100.0)),
            ("F", at(520.0, 100.0)),
            ("Up", at(395.0, -80.0)),
            ("Down", at(560.0, 190.0)),
        ],
        wires: vec![
            (0, 1, vec![], "speed"),
            (0, 2, vec![at(180.0, 0.0), at(180.0, 100.0)], "speed"),
            (3, 4, vec![], "no place"),
            (5, 6, vec![], "crossed"),
            (
                7,
                8,
                vec![at(460.0, -80.0), at(460.0, 190.0)],
                "position of the arm",
            ),
        ],
    }
}

/// Position on the wire from `C` to `D`.
const LEFT_OUT: (f32, f32) = (100.0, 190.0);

fn harness(theme: Theme) -> Harness<'static, Pane> {
    let mut state = State::default();
    state.viewport = Viewport::View(View::new(Point::new(280.0, 55.0), 1.2));
    let pane = Pane {
        signals: signals(),
        state,
        drawn: vec![],
        hovered: None,
        transform: None,
        label_zoom: None,
    };
    let mut harness = Harness::builder()
        .with_size(vec2(800.0, 420.0))
        .with_theme(theme)
        .with_pixels_per_point(2.0)
        .build_ui_state(|ui, pane: &mut Pane| pane.show(ui), pane);
    harness.run();
    harness
}

fn hover(h: &mut Harness<'_, Pane>, (x, y): (f32, f32)) -> Pos2 {
    let at = h.state().screen(x, y);
    h.hover_at(at);
    h.run();
    at
}

fn zoom(h: &mut Harness<'_, Pane>, zoom: f32) {
    let center = Point::new(280.0, 55.0);
    h.state_mut().state.viewport = Viewport::View(View::new(center, zoom));
    h.run();
}

const PLACED: [&str; 3] = ["speed", "crossed", "position of the arm"];

#[test]
fn labels_are_legible_in_the_light_theme() {
    let mut h = harness(Theme::Light);
    hover(&mut h, LEFT_OUT);
    snapshot(&mut h, "labels_light");
}

#[test]
fn labels_are_legible_in_the_dark_theme() {
    let mut h = harness(Theme::Dark);
    hover(&mut h, LEFT_OUT);
    snapshot(&mut h, "labels_dark");
}

#[test]
fn zoom_hides_labels_and_does_not_move_them() {
    let mut h = harness(Theme::Light);
    assert_eq!(h.state().texts(), PLACED);
    let places = |h: &Harness<'_, Pane>| -> Vec<TextPlace> {
        h.state()
            .drawn
            .iter()
            .map(|(_, _, place, _)| *place)
            .collect()
    };
    let before = places(&h);
    for scale in [0.5, 0.83, 1.7, 4.0, 8.0] {
        zoom(&mut h, scale);
        assert_eq!(places(&h), before, "{scale}");
    }
    zoom(&mut h, 0.49);
    assert_eq!(h.state().drawn, []);
    h.state_mut().label_zoom = Some(0.4);
    h.run();
    assert_eq!(places(&h), before);
    // Too small to read.
    h.state_mut().label_zoom = Some(0.0);
    zoom(&mut h, 0.2);
    assert_eq!(h.state().drawn, []);
}

#[test]
fn hidden_labels_appear_at_the_pointer() {
    let mut h = harness(Theme::Light);
    let pointer = hover(&mut h, LEFT_OUT);
    let (text, area) = h.state().at_pointer().expect("the label has no place");
    assert_eq!(text, "no place");
    assert!(!area.expand(4.0).contains(pointer));

    // A label at its wire does not appear twice.
    hover(&mut h, (100.0, 0.0));
    assert!(matches!(h.state().hovered, Some(Hit::Wire { .. })));
    assert_eq!(h.state().at_pointer(), None);

    zoom(&mut h, 0.3);
    let pointer = hover(&mut h, (100.0, 0.0));
    let (text, area) = h.state().at_pointer().expect("the zoom hides the label");
    assert_eq!(text, "speed");
    // The size on the screen does not follow the zoom.
    assert!((area.height() - 12.0).abs() < 0.01, "{area:?}");
    assert!(!area.expand(4.0).contains(pointer));
    hover(&mut h, (100.0, -100.0));
    assert_eq!(h.state().drawn, []);
}

#[test]
fn clicks_reach_what_is_below_a_label() {
    let mut h = harness(Theme::Light);
    // The arm wire runs through the label of the wire from E to F.
    let (_, _, _, area) = &h.state().drawn[1];
    let crossing = Pos2::new(h.state().screen(460.0, 0.0).x, area.center().y);
    assert!(area.contains(crossing));
    click(&mut h, crossing);
    assert_eq!(h.state().state.selection, Selection::new([], [4]));
}

#[test]
fn labels_follow_their_wires_during_a_drag() {
    let mut h = harness(Theme::Light);
    let position = |h: &Harness<'_, Pane>| h.state().drawn[2].2.position;
    let before = position(&h);
    // Moves the block `F`. Its wire stretches, and its label with it.
    let block = h.state().screen(520.0, 100.0);
    let label = |h: &Harness<'_, Pane>| h.state().drawn[1].2.position;
    let middle = label(&h);
    begin_drag(&mut h, PointerButton::Primary, block, vec2(72.0, 0.0));
    assert!(label(&h).x > middle.x, "{middle:?} {:?}", label(&h));
    assert_eq!(h.state().texts(), PLACED);
    assert_eq!(position(&h), before);
}
