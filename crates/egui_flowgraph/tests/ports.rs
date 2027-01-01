//! Names and marks of ports in every orientation and theme.

mod common;

use std::cell::RefCell;

use egui_flowgraph::egui::epaint::ColorMode;
use egui_flowgraph::egui::{Color32, PointerButton, Pos2, Sense, Shape, Theme, Ui, Visuals, vec2};
use egui_flowgraph::geom::{
    Block, BlockOf, CanConnect, Diagram, Direction, Endpoint, Orientation, Point, Port, PortNames,
    PortRefOf, Rect, Route, Side, TextDirection, TextPlace, Vec2, Wire, WireOf,
};
use egui_flowgraph::{
    Appearance, BlockPainter, DefaultAppearance, Flowgraph, FlowgraphState, ItemState,
    OpenPortStyle, View, ViewPanel, Viewport, paint_blocks,
};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use common::{begin_drag, snapshot};

type State = FlowgraphState<usize, usize, usize>;

/// Name, rectangle, orientation and ports of a block.
type Body = (
    &'static str,
    Rect,
    Orientation,
    Vec<Port<'static, usize, ()>>,
);

/// Blocks with ports of both directions on the listed sides.
struct Ports {
    blocks: Vec<Body>,
    names: PortNames,
    /// Source block and port, target block and port.
    wires: Vec<[(usize, usize); 2]>,
}

fn port(id: usize, direction: Direction, side: Side, offset: f32) -> Port<'static, usize, ()> {
    let port = match direction {
        Direction::Input => Port::input(id, format!("in {id}"), offset, ()),
        Direction::Output => Port::output(id, format!("out {id}"), offset, ()),
    };
    port.on_side(side)
}

impl Diagram for Ports {
    type BlockId = usize;
    type PortId = usize;
    type WireId = usize;
    type PortType = ();

    fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
        let blocks = self.blocks.iter().enumerate();
        blocks.map(|(id, (name, rect, orientation, ports))| {
            Block::new(id, *name, *rect, *orientation, ports.clone()).with_port_names(self.names)
        })
    }

    fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
        self.wires.iter().enumerate().map(|(id, ends)| {
            let [source, target] = ends.map(|(block, port)| Endpoint::new(block, port));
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

/// A row with one input and one output per orientation, and a row of blocks with
/// ports at the top and bottom, and on all sides. The last blocks of both rows are
/// too small for level port names, or for port names of the normal size.
fn ports() -> Ports {
    use Direction::{Input, Output};
    let rect = |x: f32, y: f32, width: f32, height: f32| {
        Rect::from_min_size(Point::new(x, y), Vec2::new(width, height))
    };
    let names = ["Right", "Down", "Left", "Up"];
    let mut blocks: Vec<_> = [
        Orientation::Right,
        Orientation::Down,
        Orientation::Left,
        Orientation::Up,
    ]
    .into_iter()
    .enumerate()
    .map(|(i, orientation)| {
        let single = vec![
            port(0, Input, Side::Left, 0.5),
            port(1, Output, Side::Right, 0.5),
        ];
        let place = rect(i as f32 * 150.0, 0.0, 100.0, 60.0);
        (names[i], place, orientation, single)
    })
    .collect();

    let pairs = |id: usize, direction, side| {
        [0.25, 0.75]
            .into_iter()
            .enumerate()
            .map(move |(i, offset)| port(id + i, direction, side, offset))
    };
    let vertical: Vec<_> = pairs(0, Input, Side::Top)
        .chain(pairs(2, Output, Side::Bottom))
        .collect();
    let every: Vec<_> = pairs(0, Input, Side::Left)
        .chain(pairs(2, Input, Side::Top))
        .chain(pairs(4, Output, Side::Right))
        .chain(pairs(6, Output, Side::Bottom))
        .collect();
    let right = Orientation::Right;
    blocks.push(("Vertical", rect(0.0, 130.0, 100.0, 60.0), right, vertical));
    blocks.push((
        "All sides",
        rect(150.0, 130.0, 160.0, 80.0),
        right,
        every.clone(),
    ));
    blocks.push((
        "Turned",
        rect(360.0, 130.0, 160.0, 80.0),
        Orientation::Down,
        every,
    ));
    // Too small for the name of the block between the port names.
    let small = [
        (
            550.0,
            vec![
                port(0, Input, Side::Left, 0.5),
                port(1, Output, Side::Right, 0.5),
            ],
        ),
        (
            640.0,
            vec![
                port(0, Input, Side::Left, 0.5),
                port(1, Output, Side::Bottom, 0.5),
            ],
        ),
        (
            730.0,
            vec![
                port(0, Input, Side::Top, 0.5),
                port(1, Output, Side::Bottom, 0.5),
            ],
        ),
    ];
    for (x, ports) in small {
        blocks.push(("Small", rect(x, 150.0, 60.0, 30.0), right, ports));
    }
    let crowded: Vec<_> = [0.25, 0.5, 0.75]
        .into_iter()
        .enumerate()
        .map(|(id, offset)| port(id, Input, Side::Top, offset))
        .chain([
            port(3, Output, Side::Bottom, 0.35),
            port(4, Output, Side::Bottom, 0.65),
        ])
        .collect();
    blocks.push(("Crowded", rect(600.0, 0.0, 60.0, 60.0), right, crowded));
    let tiny = pairs(0, Input, Side::Left)
        .chain([port(2, Output, Side::Right, 0.5)])
        .collect();
    blocks.push(("Tiny", rect(730.0, 20.0, 30.0, 20.0), right, tiny));
    Ports {
        blocks,
        names: PortNames::All,
        // Leaves one port of the right and one of the left block without a wire.
        wires: vec![[(0, 1), (1, 0)]],
    }
}

fn harness(theme: Theme, ports: Ports) -> Harness<'static, State> {
    let mut harness = Harness::builder()
        .with_size(vec2(860.0, 300.0))
        .with_theme(theme)
        .with_pixels_per_point(2.0)
        .build_ui_state(
            move |ui, state: &mut State| {
                let widget = Flowgraph::new(&ports, state).view_panel(ViewPanel::Hidden);
                widget.show(ui);
            },
            State::default(),
        );
    harness.run();
    harness
}

#[test]
fn names_and_marks_are_legible_in_the_light_theme() {
    snapshot(&mut harness(Theme::Light, ports()), "ports_light");
}

#[test]
fn names_and_marks_are_legible_in_the_dark_theme() {
    snapshot(&mut harness(Theme::Dark, ports()), "ports_dark");
}

#[test]
fn accessible_names_do_not_depend_on_the_drawn_ones() {
    for names in [PortNames::Several, PortNames::All] {
        let harness = harness(Theme::Light, Ports { names, ..ports() });
        for name in ["Right: in 0", "Right: out 1", "All sides: out 7"] {
            harness.get_by_label(name);
        }
    }
}

/// Returns the texts that a frame paints.
fn painted_texts(harness: &Harness<'_, State>) -> Vec<String> {
    fn collect(shape: &Shape, texts: &mut Vec<String>) {
        match shape {
            Shape::Text(text) => texts.push(text.galley.text().to_owned()),
            Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, texts)),
            _ => {}
        }
    }
    let mut texts = vec![];
    let shapes = harness.output().shapes.iter();
    shapes.for_each(|clipped| collect(&clipped.shape, &mut texts));
    texts
}

#[test]
fn a_port_shows_its_text_and_keeps_its_name() {
    let mut ports = ports();
    let (_, _, _, single) = &mut ports.blocks[0];
    *single = vec![
        port(0, Direction::Input, Side::Left, 0.5).with_text("\u{2212}"),
        port(1, Direction::Output, Side::Right, 0.5).with_text(""),
    ];
    ports.blocks.truncate(1);
    ports.wires.clear();
    let harness = harness(Theme::Light, ports);
    assert_eq!(painted_texts(&harness), ["Right", "\u{2212}"]);
    for name in ["Right: in 0", "Right: out 1"] {
        harness.get_by_label(name);
    }
}

#[test]
fn a_long_name_is_drawn_shortened_and_stays_accessible() {
    let long = "a name that is much too long for a block of this width";
    let mut ports = ports();
    let (_, _, _, single) = &mut ports.blocks[0];
    *single = vec![
        Port::input(0, long, 0.5, ()),
        port(1, Direction::Output, Side::Right, 0.0),
    ];
    ports.blocks.truncate(1);
    ports.wires.clear();
    let harness = harness(Theme::Light, ports);
    let texts = painted_texts(&harness);
    let drawn = texts.iter().find_map(|text| text.strip_suffix('\u{2026}'));
    let drawn = drawn.expect("a shortened name");
    assert!(drawn.len() > 10 && long.starts_with(drawn), "{texts:?}");
    assert!(texts.contains(&"out 1".to_owned()));
    harness.get_by_label(&format!("Right: {long}"));
}

#[test]
fn hovered_port_shows_its_direction() {
    let mut harness = harness(Theme::Light, ports());
    let output = harness.get_by_label("Right: in 0").rect().center();
    harness.hover_at(output);
    harness.run();
    snapshot(&mut harness, "ports_hover");
}

/// Returns the shapes of a frame with a view of the test diagram without wires.
fn shapes(show: impl Fn(&mut Ui, &Ports, View)) -> Vec<Shape> {
    let ports = Ports {
        wires: vec![],
        ..ports()
    };
    let view = View::new(Point::new(400.0, 100.0), 0.8);
    let mut harness = Harness::builder()
        .with_size(vec2(860.0, 300.0))
        .build_ui(|ui| show(ui, &ports, view));
    harness.run();
    let shapes = harness.output().shapes.iter();
    let shapes = shapes.map(|clipped| clipped.shape.clone());
    shapes.filter(|shape| *shape != Shape::Noop).collect()
}

#[test]
fn blocks_look_the_same_without_the_widget() {
    let mut widget = shapes(|ui, ports, view| {
        let mut state = State::default();
        state.viewport = Viewport::View(view);
        let widget = Flowgraph::new(ports, &mut state).grid(None);
        widget.view_panel(ViewPanel::Hidden).show(ui);
    });
    let alone = shapes(|ui, ports, view| {
        let (rect, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let transform = view.transform(rect);
        let painter = ui.painter_at(rect);
        paint_blocks(ports, &DefaultAppearance, &painter, transform, ui.visuals());
    });
    // The blocks have at least an outline, a name and the marks of two ports.
    assert!(alone.len() > 4 * ports().blocks.len());
    // The widget adds its background.
    let same = widget.iter().zip(&alone).take_while(|(a, b)| a == b);
    let background = widget.remove(same.count());
    assert!(matches!(background, Shape::Rect(_)));
    assert!(widget == alone);
}

const MISSING: Color32 = Color32::from_rgb(200, 0, 100);

const STUB: f32 = 30.0;

/// Shows that every input needs a wire.
struct NeedsInputs;

impl Appearance<Ports> for NeedsInputs {
    fn open_port_style(
        &self,
        port: &PortRefOf<'_, Ports>,
        _: ItemState,
        visuals: &Visuals,
    ) -> Option<OpenPortStyle> {
        Some(match port.port.direction {
            Direction::Input => OpenPortStyle {
                color: MISSING,
                stub: STUB,
            },
            Direction::Output => OpenPortStyle::new(visuals),
        })
    }
}

/// Returns the points of the lines in the colour `MISSING`: marks, which have three
/// corners, and the dots of stubs.
fn missing_lines(shapes: &[Shape]) -> (Vec<Vec<Pos2>>, Vec<[Pos2; 2]>) {
    let (mut marks, mut dots) = (vec![], vec![]);
    for shape in shapes {
        match shape {
            Shape::Path(path) if path.stroke.color == ColorMode::Solid(MISSING) => {
                marks.push(path.points.clone());
            }
            Shape::LineSegment { points, stroke } if stroke.color == MISSING => dots.push(*points),
            _ => {}
        }
    }
    (marks, dots)
}

#[test]
fn a_style_colours_the_mark_and_leads_a_stub_outwards() {
    let scale = 0.8;
    let all = shapes(|ui, ports, view| {
        let mut state = State::default();
        state.viewport = Viewport::View(view);
        let widget = Flowgraph::new(ports, &mut state).appearance(&NeedsInputs);
        widget.view_panel(ViewPanel::Hidden).show(ui);
    });
    let (marks, mut dots) = missing_lines(&all);
    let blocks = ports().blocks;
    let ports = blocks.iter().flat_map(|(_, _, _, ports)| ports);
    let inputs = ports.filter(|port| port.direction == Direction::Input);
    assert_eq!(marks.len(), inputs.count());
    for mark in marks {
        // The tip of an input is at the block, and the stub begins at the open side.
        let [a, tip, b] = mark[..] else {
            panic!("{mark:?}")
        };
        let start = a + (b - a) / 2.0;
        let outwards = (start - tip).normalized();
        let is_on_stub = |dot: &[Pos2; 2]| {
            dot.iter().all(|&point| {
                let along = (point - start).dot(outwards);
                let across = (point - start).dot(outwards.rot90());
                (-1.0..=STUB * scale + 1.0).contains(&along) && across.abs() < 1.0
            })
        };
        let count = dots.len();
        dots.retain(|dot| !is_on_stub(dot));
        assert!(count - dots.len() >= 5, "{tip:?}");
    }
    assert!(dots.is_empty(), "{dots:?}");
}

#[test]
fn a_length_that_is_no_length_gives_no_stub() {
    struct Stub(f32);
    impl Appearance<Ports> for Stub {
        fn open_port_style(
            &self,
            _: &PortRefOf<'_, Ports>,
            _: ItemState,
            _: &Visuals,
        ) -> Option<OpenPortStyle> {
            Some(OpenPortStyle {
                color: MISSING,
                stub: self.0,
            })
        }
    }
    for length in [0.0, -5.0, f32::NAN, f32::INFINITY] {
        let all = shapes(|ui, ports, view| {
            let transform = view.transform(ui.max_rect());
            paint_blocks(ports, &Stub(length), ui.painter(), transform, ui.visuals());
        });
        let (marks, dots) = missing_lines(&all);
        assert!(!marks.is_empty() && dots.is_empty(), "{length}");
    }
}

#[test]
fn rings_take_the_place_of_marks_and_stubs() {
    let ports = Ports {
        wires: vec![],
        ..ports()
    };
    let mut harness = Harness::builder()
        .with_size(vec2(860.0, 300.0))
        .build_ui_state(
            move |ui, state: &mut State| {
                let widget = Flowgraph::new(&ports, state).appearance(&NeedsInputs);
                widget.view_panel(ViewPanel::Hidden).show(ui);
            },
            State::default(),
        );
    harness.run();
    let lines = |harness: &Harness<'_, State>| {
        let shapes = harness.output().shapes.iter();
        let shapes: Vec<_> = shapes.map(|clipped| clipped.shape.clone()).collect();
        missing_lines(&shapes)
    };
    assert!(!lines(&harness).0.is_empty());
    let output = harness.get_by_label("Right: out 1").rect().center();
    begin_drag(
        &mut harness,
        PointerButton::Primary,
        output,
        vec2(0.0, 40.0),
    );
    assert_eq!(lines(&harness), (vec![], vec![]));
}

/// Marks inputs while the pointer is over their block.
struct InputsOnHover;

impl Appearance<Ports> for InputsOnHover {
    fn open_port_style(
        &self,
        port: &PortRefOf<'_, Ports>,
        block: ItemState,
        visuals: &Visuals,
    ) -> Option<OpenPortStyle> {
        match port.port.direction {
            Direction::Input => block.hovered.then_some(OpenPortStyle {
                color: MISSING,
                stub: 0.0,
            }),
            Direction::Output => Some(OpenPortStyle::new(visuals)),
        }
    }
}

#[test]
fn a_style_can_leave_out_a_mark_until_the_pointer_is_over_the_block() {
    let ports = || Ports {
        wires: vec![],
        ..ports()
    };
    let harness = |appearance: &'static dyn Appearance<Ports>| {
        let ports = ports();
        let builder = Harness::builder().with_size(vec2(860.0, 300.0));
        let mut harness = builder.build_ui_state(
            move |ui, state: &mut State| {
                let widget = Flowgraph::new(&ports, state).appearance(appearance);
                widget.view_panel(ViewPanel::Hidden).show(ui);
            },
            State::default(),
        );
        harness.run();
        harness
    };
    let shapes = |harness: &Harness<'_, State>| -> Vec<Shape> {
        let shapes = harness.output().shapes.iter();
        shapes.map(|clipped| clipped.shape.clone()).collect()
    };
    let mut hidden = harness(&InputsOnHover);
    assert_eq!(missing_lines(&shapes(&hidden)).0, [] as [Vec<Pos2>; 0]);

    // The port without a mark has its place and its name for screen readers.
    let input = hidden.get_by_label("Right: in 0").rect().center();
    let body = hidden.get_by_label("Right").rect().center();
    for place in [body, input] {
        hidden.hover_at(place);
        hidden.run();
        let marks = missing_lines(&shapes(&hidden)).0;
        assert_eq!(marks.len(), 1, "{place:?}");
        assert!(marks[0].iter().all(|corner| corner.distance(input) < 20.0));
    }

    // Each port that the wire can end at has its ring, wherever the pointer is.
    let rings = |harness: &mut Harness<'_, State>| {
        let output = harness.get_by_label("Right: out 1").rect().center();
        begin_drag(harness, PointerButton::Primary, output, vec2(0.0, 40.0));
        let shapes = shapes(harness);
        assert_eq!(missing_lines(&shapes).0, [] as [Vec<Pos2>; 0]);
        let circles = shapes.into_iter().filter_map(|shape| match shape {
            Shape::Circle(circle) => Some(circle.center),
            _ => None,
        });
        let mut circles: Vec<Pos2> = circles.collect();
        circles.sort_by(|a, b| (a.x, a.y).partial_cmp(&(b.x, b.y)).expect("no NaN"));
        circles
    };
    let with_hidden_marks = rings(&mut hidden);
    let blocks = ports().blocks;
    assert!(with_hidden_marks.len() >= blocks.len());
    assert_eq!(with_hidden_marks, rings(&mut harness(&DefaultAppearance)));
}

/// Records the places of the port names of all blocks in a frame.
#[derive(Default)]
struct Recorder(RefCell<Vec<Vec<TextPlace>>>);

impl Appearance<Ports> for Recorder {
    fn paint_block(&self, block: &BlockPainter<'_, Ports>) {
        let places = block.port_names.iter().map(|name| name.place);
        self.0.borrow_mut().push(places.collect());
    }
}

#[test]
fn places_of_names_do_not_depend_on_the_zoom() {
    let ports = ports();
    let at = |zoom: f32| {
        let recorder = Recorder::default();
        let mut state = State::default();
        state.viewport = Viewport::View(View::new(Point::new(400.0, 100.0), zoom));
        let mut harness = Harness::builder()
            .with_size(vec2(860.0, 300.0))
            .build_ui(|ui| {
                recorder.0.borrow_mut().clear();
                let widget = Flowgraph::new(&ports, &mut state).appearance(&recorder);
                widget.show(ui);
            });
        harness.run();
        drop(harness);
        recorder.0.into_inner()
    };
    let normal = at(1.0);
    let upright = |place: &TextPlace| place.direction == TextDirection::Upright;
    let shrunk = |place: &TextPlace| place.size < normal[0][0].size;
    assert!(normal.iter().flatten().any(upright));
    assert!(normal.iter().flatten().any(shrunk));
    for zoom in [0.1, 0.33, 0.7, 0.97, 1.31, 2.0, 5.3, 8.0] {
        assert_eq!(at(zoom), normal, "{zoom}");
    }
}
