//! Editing with pointer and keys: one event per finished action, and a preview
//! that equals the result.

mod common;

use std::borrow::Cow;
use std::cell::RefCell;

use egui_flowgraph::egui::{
    self, Color32, CursorIcon, Event as Input, Key, Modifiers, PointerButton, Pos2, Shape, Theme,
    Ui, epaint::ColorMode, vec2,
};
use egui_flowgraph::geom::{
    Block, BlockOf, CanConnect, Diagram, Endpoint, MazeRouter, Orientation, Path, Point, Port,
    PortRefOf, Rect, Route, RouteChange, Router, Routes, Scene, SimpleRouter, Wire, WireOf,
};
use egui_flowgraph::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use common::{begin_drag, button, click, double_click, drag};

const PRIMARY: PointerButton = PointerButton::Primary;

type Id = &'static str;
type End = Endpoint<Id, Id>;

#[derive(Clone, Debug, PartialEq)]
struct Node {
    id: Id,
    rect: Rect,
    orientation: Orientation,
}

#[derive(Clone, Debug, PartialEq)]
struct Link {
    id: u32,
    source: End,
    target: End,
    bends: Vec<Point>,
}

/// Blocks of 60 by 40 with the inputs `a` and `b` and the output `out`. The
/// block `Flag` has another port type, and `Fixed` cannot be resized. An input
/// takes one wire.
#[derive(Clone, Debug, PartialEq)]
struct Model {
    /// Allows wires between ports of different types, as mismatches.
    allows_mismatch: bool,
    /// Moves the block `Flag` by its port `out`.
    snaps_flag: bool,
    /// Keeps the corner of this block on the grid.
    on_grid: Option<Id>,
    nodes: Vec<Node>,
    links: Vec<Link>,
}

const fn end(block: Id, port: Id) -> End {
    Endpoint::new(block, port)
}

fn point(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_min_size(point(x, y), geom::Vec2::new(width, height))
}

fn node(id: Id, x: f32, y: f32) -> Node {
    Node {
        id,
        rect: rect(x, y, 60.0, 40.0),
        orientation: Orientation::Right,
    }
}

fn link(id: u32, source: Id, target: End) -> Link {
    Link {
        id,
        source: end(source, "out"),
        target,
        bends: vec![],
    }
}

impl Model {
    /// A, B and C in a row and wired in a chain, with more blocks below.
    fn new() -> Self {
        Self {
            allows_mismatch: false,
            snaps_flag: false,
            on_grid: None,
            nodes: vec![
                node("A", 0.0, 0.0),
                node("B", 200.0, 0.0),
                node("C", 400.0, 0.0),
                node("Flag", 200.0, 160.0),
                node("Fixed", 400.0, 160.0),
            ],
            links: vec![link(0, "A", end("B", "a")), link(1, "B", end("C", "a"))],
        }
    }

    fn node(&self, id: Id) -> &Node {
        self.nodes.iter().find(|node| node.id == id).unwrap()
    }

    fn link(&mut self, id: u32) -> &mut Link {
        self.links.iter_mut().find(|link| link.id == id).unwrap()
    }

    fn set_routes(&mut self, routes: Vec<RouteChange<u32>>) {
        for RouteChange { wire, bends } in routes {
            self.link(wire).bends = bends;
        }
    }

    fn apply(&mut self, event: &PaneEvent) {
        let mut change = |ids: &[Id], change: &dyn Fn(&mut Node)| {
            let nodes = self.nodes.iter_mut();
            nodes.filter(|node| ids.contains(&node.id)).for_each(change);
        };
        match event.clone() {
            Event::SelectionChanged | Event::Open { .. } | Event::ContextMenu { .. } => {}
            Event::Move {
                blocks,
                offset,
                routes,
            } => {
                change(&blocks, &|node| node.rect = node.rect.translated(offset));
                self.set_routes(routes);
            }
            Event::Resize {
                block,
                rect,
                routes,
            } => {
                change(&[block], &|node| node.rect = rect);
                self.set_routes(routes);
            }
            Event::Rotate { blocks } => {
                change(&blocks, &|node| {
                    node.rect = node.rect.rotated();
                    node.orientation = node.orientation.rotated();
                });
            }
            Event::Flip { blocks } => {
                change(&blocks, &|node| {
                    node.orientation = node.orientation.flipped();
                });
            }
            Event::Delete { blocks, wires } => {
                self.nodes.retain(|node| !blocks.contains(&node.id));
                self.links.retain(|link| {
                    let ends = [link.source.block, link.target.block];
                    !wires.contains(&link.id) && !ends.iter().any(|end| blocks.contains(end))
                });
            }
            Event::Copy { .. } | Event::Cut { .. } => {}
            Event::Duplicate { .. } | Event::Paste { .. } => {}
            Event::Connect { source, target } => self.links.push(Link {
                id: 100,
                source,
                target,
                bends: vec![],
            }),
            Event::Reconnect {
                wire,
                source,
                target,
            } => {
                *self.link(wire) = Link {
                    id: wire,
                    source,
                    target,
                    bends: vec![],
                }
            }
            Event::Disconnect { wire } => self.links.retain(|link| link.id != wire),
            Event::SetRoute { wire, bends } => self.link(wire).bends = bends,
            Event::ClearRoute { wire } => self.link(wire).bends.clear(),
        }
    }
}

impl Diagram for Model {
    type BlockId = Id;
    type PortId = Id;
    type WireId = u32;
    type PortType = bool;

    fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
        self.nodes.iter().map(|node| {
            let is_flag = node.id == "Flag";
            let ports = [
                Port::input("a", "a", 0.25, is_flag),
                Port::input("b", "b", 0.75, is_flag),
                Port::output("out", "out", 0.5, is_flag),
            ];
            let block = Block::new(node.id, node.id, node.rect, node.orientation, ports);
            if is_flag && self.snaps_flag {
                block.with_snap_port("out")
            } else if Some(node.id) == self.on_grid {
                block.with_corner_on_grid()
            } else {
                block
            }
        })
    }

    fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
        self.links.iter().map(|link| {
            Wire::new(
                link.id,
                link.source,
                link.target,
                Route::from_bends(&link.bends),
            )
        })
    }

    fn can_connect(
        &self,
        source: PortRefOf<'_, Self>,
        target: PortRefOf<'_, Self>,
        replaced: Option<&u32>,
    ) -> CanConnect {
        let end = target.endpoint();
        let mut others = self.links.iter().filter(|link| Some(&link.id) != replaced);
        if others.any(|link| link.target == end) {
            CanConnect::No
        } else if source.port.port_type == target.port.port_type {
            CanConnect::Yes
        } else if self.allows_mismatch {
            CanConnect::Mismatch
        } else {
            CanConnect::No
        }
    }

    fn mismatch_reason(
        &self,
        source: PortRefOf<'_, Self>,
        target: PortRefOf<'_, Self>,
        _replaced: Option<&u32>,
    ) -> Option<Cow<'_, str>> {
        let text = format!("{} does not fit {}", source.block.id, target.block.id);
        Some(text.into())
    }

    fn min_size(&self, block: &BlockOf<'_, Self>) -> Option<geom::Vec2> {
        (block.id != "Fixed").then_some(geom::Vec2::new(30.0, 25.0))
    }
}

type PaneEvent = EventOf<Model>;

/// Geometry that a frame painted.
#[derive(Clone, Debug, Default, PartialEq)]
struct Picture {
    blocks: Vec<(Id, Rect)>,
    wires: Vec<(u32, Path)>,
}

#[derive(Default)]
struct Camera(RefCell<Picture>);

impl Appearance<Model> for Camera {
    fn paint_block(&self, block: &BlockPainter<'_, Model>) {
        let block = block.block;
        self.0.borrow_mut().blocks.push((block.id, block.rect));
    }

    fn decorate_wire(&self, wire: &WirePainter<'_, Model>) {
        let path = wire.path.clone();
        self.0.borrow_mut().wires.push((wire.wire.id, path));
    }
}

/// Application with one widget. Applies every event and keeps it.
struct Pane {
    model: Model,
    state: FlowgraphState<Id, Id, u32>,
    events: Vec<PaneEvent>,
    transform: Transform,
    picture: Picture,
    /// Text of a field above the widget.
    text: String,
    visible: bool,
    keys: bool,
    /// Presses of the D key that the widget left in the input.
    unused_d: usize,
    router: Box<dyn Router>,
}

impl Pane {
    fn new(zoom: f32) -> Self {
        let view = View::new(point(230.0, 100.0), zoom);
        let mut state = FlowgraphState::default();
        state.viewport = Viewport::View(view);
        Self {
            model: Model::new(),
            state,
            events: vec![],
            transform: view.transform(egui::Rect::ZERO),
            picture: Picture::default(),
            text: String::new(),
            visible: true,
            keys: true,
            unused_d: 0,
            // Its routes do not depend on the way of a drag, so a preview equals the
            // result exactly.
            router: Box::new(SimpleRouter::default()),
        }
    }

    fn ui(&mut self, ui: &mut Ui) {
        let label = ui.label("Text");
        ui.text_edit_singleline(&mut self.text)
            .labelled_by(label.id);
        if !self.visible {
            return;
        }
        let camera = Camera::default();
        let output = Flowgraph::new(&self.model, &mut self.state)
            .appearance(&camera)
            .router(&*self.router)
            .keys(self.keys)
            .show(ui);
        self.unused_d += ui.input(|i| i.num_presses(Key::D));
        self.picture = camera.0.into_inner();
        self.transform = output.transform;
        for event in output.events {
            self.model.apply(&event);
            self.events.push(event);
        }
    }

    fn selected(&self) -> (Vec<Id>, Vec<u32>) {
        let mut blocks: Vec<_> = self.state.selection.blocks().copied().collect();
        let mut wires: Vec<_> = self.state.selection.wires().copied().collect();
        blocks.sort_unstable();
        wires.sort_unstable();
        (blocks, wires)
    }
}

type Test = Harness<'static, Pane>;

fn zoomed(zoom: f32) -> Test {
    let mut h = Harness::builder()
        .with_size(vec2(800.0, 500.0))
        .build_ui_state(|ui, pane: &mut Pane| pane.ui(ui), Pane::new(zoom));
    h.run();
    h
}

fn harness() -> Test {
    zoomed(1.0)
}

fn screen(h: &Test, x: f32, y: f32) -> Pos2 {
    h.state().transform.to_screen(point(x, y))
}

/// Presses at a canvas position and moves by canvas units without releasing.
fn begin(h: &mut Test, from: (f32, f32), by: (f32, f32)) {
    let scale = h.state().transform.scale();
    let from = screen(h, from.0, from.1);
    begin_drag(h, PRIMARY, from, vec2(by.0, by.1) * scale);
}

fn release(h: &mut Test, at: (f32, f32)) {
    let at = screen(h, at.0, at.1);
    button(h, at, PRIMARY, false);
    h.run();
}

/// Drags by canvas units, and checks that nothing is reported before the
/// release and that the preview equals the result.
fn drag_by(h: &mut Test, from: (f32, f32), by: (f32, f32)) {
    let before = (h.state().events.len(), h.state().model.clone());
    begin(h, from, by);
    assert_eq!(h.state().events.len(), before.0);
    assert_eq!(h.state().model, before.1);
    let preview = h.state().picture.clone();
    release(h, (from.0 + by.0, from.1 + by.1));
    let result = &h.state().picture;
    assert_eq!(preview.blocks, result.blocks);
    for (id, path) in &preview.wires {
        let result = result.wires.iter().find(|(other, _)| other == id);
        assert_eq!(result.map(|(_, path)| path), Some(path), "wire {id}");
    }
}

fn select(h: &mut Test, blocks: &[Id], wires: &[u32]) {
    let selection = Selection::new(blocks.iter().copied(), wires.iter().copied());
    h.state_mut().state.selection = selection;
    h.run();
}

/// Wire and the coordinates of its bends.
type Bends<'a> = (u32, &'a [(f32, f32)]);

fn changes(routes: &[Bends<'_>]) -> Vec<RouteChange<u32>> {
    let change = |&(wire, bends): &Bends<'_>| RouteChange {
        wire,
        bends: bends.iter().map(|&(x, y)| point(x, y)).collect(),
    };
    routes.iter().map(change).collect()
}

fn moved(blocks: &[Id], x: f32, y: f32, routes: &[Bends<'_>]) -> PaneEvent {
    Event::Move {
        blocks: blocks.to_vec(),
        offset: geom::Vec2::new(x, y),
        routes: changes(routes),
    }
}

fn icon(h: &Test) -> CursorIcon {
    h.output().platform_output.cursor_icon
}

#[test]
fn drag_moves_an_unselected_block() {
    let mut h = harness();
    select(&mut h, &["C"], &[1]);
    // The top left corner snaps to the grid.
    drag_by(&mut h, (30.0, 20.0), (37.0, 73.0));
    assert_eq!(h.state().events, [moved(&["A"], 40.0, 80.0, &[])]);
    assert_eq!(h.state().selected(), (vec!["A"], vec![]));
    assert_eq!(h.state().model.node("A").rect, rect(40.0, 80.0, 60.0, 40.0));
}

#[test]
fn drag_moves_all_selected_blocks_and_their_bends() {
    let mut h = harness();
    h.state_mut().model.link(0).bends = vec![point(100.0, 20.0), point(100.0, 10.0)];
    h.state_mut().model.link(1).bends = vec![point(300.0, 20.0), point(300.0, 10.0)];
    select(&mut h, &["A", "B"], &[]);
    drag_by(&mut h, (230.0, 20.0), (0.0, 78.0));
    // Only the ends of wire 0 both move.
    let shifted = [(0, &[(100.0, 100.0), (100.0, 90.0)][..])];
    assert_eq!(h.state().events, [moved(&["A", "B"], 0.0, 80.0, &shifted)]);
    let model = &mut h.state_mut().model;
    assert_eq!(
        model.link(0).bends,
        [point(100.0, 100.0), point(100.0, 90.0)]
    );
    assert_eq!(
        model.link(1).bends,
        [point(300.0, 20.0), point(300.0, 10.0)]
    );
}

/// Gives wire 0 a detour below: A at the left, B at the right.
fn detour() -> Test {
    let mut h = harness();
    h.state_mut().model.link(0).bends = vec![
        point(80.0, 20.0),
        point(80.0, 100.0),
        point(180.0, 100.0),
        point(180.0, 10.0),
    ];
    h.run();
    h
}

#[test]
fn block_that_passes_a_bend_simplifies_the_wire() {
    // Within the first part, and past all bends.
    for (from, by, expected) in [
        (
            (30.0, 20.0),
            (40.0, 0.0),
            &[(116.0, 20.0), (116.0, 100.0), (180.0, 100.0), (180.0, 10.0)][..],
        ),
        ((30.0, 20.0), (40.0, 80.0), &[(180.0, 100.0), (180.0, 10.0)]),
        ((30.0, 20.0), (160.0, -60.0), &[]),
    ] {
        let mut h = detour();
        drag_by(&mut h, from, by);
        let routes = [(0, expected)];
        assert_eq!(h.state().events, [moved(&["A"], by.0, by.1, &routes)]);
        assert_eq!(h.state().model.links[0].bends, changes(&routes)[0].bends);
    }
    // At the input.
    let mut h = detour();
    drag_by(&mut h, (230.0, 20.0), (-40.0, 0.0));
    let routes = [(
        0,
        &[(80.0, 20.0), (80.0, 100.0), (144.0, 100.0), (144.0, 10.0)][..],
    )];
    assert_eq!(h.state().events, [moved(&["B"], -40.0, 0.0, &routes)]);
}

#[test]
fn small_moves_keep_the_detour() {
    for (from, by, block) in [
        ((30.0, 20.0), (0.0, 20.0), "A"),
        ((30.0, 20.0), (-20.0, -40.0), "A"),
        ((230.0, 20.0), (20.0, 60.0), "B"),
    ] {
        let mut h = detour();
        drag_by(&mut h, from, by);
        assert_eq!(h.state().events, [moved(&[block], by.0, by.1, &[])]);
    }
}

#[test]
fn finished_drags_route_like_an_export() {
    let mut h = harness();
    h.state_mut().router = Box::new(MazeRouter::default());
    h.run();
    for (from, by) in [
        ((30.0, 20.0), (60.0, 140.0)),
        ((230.0, 20.0), (-120.0, -60.0)),
    ] {
        begin(&mut h, from, by);
        release(&mut h, (from.0 + by.0, from.1 + by.1));
        let state = h.state();
        let scene = Scene::new(&state.model);
        let mut routes = Routes::new();
        routes.update(&scene, &MazeRouter::default());
        let paths = routes.iter();
        let expected = paths.map(|(i, path)| (scene.wires()[i].id, path.clone()));
        assert_eq!(state.picture.wires, expected.collect::<Vec<_>>());
    }
    assert_eq!(h.state().events.len(), 2);
}

#[test]
fn bends_return_within_a_drag_but_not_after_it() {
    let mut h = detour();
    let before = h.state().picture.clone();
    let original = h.state().model.clone();
    select(&mut h, &["A"], &[]);
    begin(&mut h, (30.0, 20.0), (160.0, -60.0));
    assert_ne!(h.state().picture, before);
    let start = screen(&h, 30.0, 20.0);
    h.hover_at(start);
    h.step();
    assert_eq!(h.state().picture, before);
    release(&mut h, (30.0, 20.0));
    assert!(h.state().events.is_empty());
    assert_eq!(h.state().model, original);

    drag_by(&mut h, (30.0, 20.0), (160.0, -60.0));
    drag_by(&mut h, (190.0, -40.0), (-160.0, 60.0));
    let events = &h.state().events;
    assert_eq!(events[1], moved(&["A"], -160.0, 60.0, &[]));
    assert_eq!(h.state().model.nodes, original.nodes);
    assert!(h.state().model.links[0].bends.is_empty());
}

#[test]
fn group_moves_shift_and_simplify() {
    let mut h = detour();
    let bends = vec![point(300.0, 20.0), point(300.0, 10.0)];
    h.state_mut().model.link(1).bends = bends;
    select(&mut h, &["A", "B"], &[]);
    // Wire 0 lies inside the group, and wire 1 leaves it.
    drag_by(&mut h, (30.0, 20.0), (60.0, 80.0));
    let shifted = [
        (140.0, 100.0),
        (140.0, 180.0),
        (240.0, 180.0),
        (240.0, 90.0),
    ];
    let expected = moved(&["A", "B"], 60.0, 80.0, &[(0, &shifted), (1, &[])]);
    assert_eq!(h.state().events, [expected]);
}

#[test]
fn resizing_past_a_bend_simplifies_the_wire() {
    let mut h = detour();
    select(&mut h, &["A"], &[]);
    drag_by(&mut h, (60.0, 40.0), (40.0, 0.0));
    let bends = [(116.0, 20.0), (116.0, 100.0), (180.0, 100.0), (180.0, 10.0)];
    let expected = Event::Resize {
        block: "A",
        rect: rect(0.0, 0.0, 100.0, 40.0),
        routes: changes(&[(0, &bends)]),
    };
    assert_eq!(h.state().events, [expected]);
}

#[test]
fn shift_drag_adds_the_block() {
    let mut h = harness();
    select(&mut h, &["A"], &[]);
    h.event(Input::ModifiersChanged(Modifiers::SHIFT));
    drag_by(&mut h, (230.0, 20.0), (0.0, 78.0));
    assert_eq!(h.state().events, [moved(&["A", "B"], 0.0, 80.0, &[])]);
}

#[test]
fn moved_blocks_snap_unless_alt_is_held() {
    let mut h = harness();
    h.state_mut().model.nodes[4].rect = rect(400.0, 167.0, 60.0, 40.0);
    // Aligns with the block `Fixed`, which is off the grid.
    drag_by(&mut h, (30.0, 20.0), (0.0, 170.0));
    assert_eq!(h.state().events, [moved(&["A"], 0.0, 167.0, &[])]);

    h.event(Input::ModifiersChanged(Modifiers::ALT));
    drag_by(&mut h, (30.0, 187.0), (13.0, -31.0));
    assert_eq!(h.state().events[1], moved(&["A"], 13.0, -31.0, &[]));
    // Along one axis, a block off the grid keeps its place on the other.
    h.event(Input::ModifiersChanged(Modifiers::NONE));
    drag_by(&mut h, (43.0, 156.0), (28.0, 1.0));
    assert_eq!(h.state().events[2], moved(&["A"], 27.0, 0.0, &[]));
}

#[test]
fn a_block_with_its_corner_on_the_grid_aligns_only_there() {
    // The edges of `Fixed` are beside the grid of 20, and no other block is near the end.
    let shown = |on_grid| {
        let mut h = harness();
        let model = &mut h.state_mut().model;
        model.on_grid = on_grid;
        model.nodes[3].rect = rect(200.0, 400.0, 60.0, 40.0);
        model.nodes[4].rect = rect(400.0, 167.0, 60.0, 40.0);
        h.run();
        h
    };
    for (on_grid, y) in [(None, 167.0), (Some("A"), 160.0), (Some("B"), 167.0)] {
        let mut h = shown(on_grid);
        drag_by(&mut h, (30.0, 20.0), (0.0, 169.0));
        let expected = moved(&["A"], 0.0, y, &[]);
        assert_eq!(h.state().events, [expected], "{on_grid:?}");
    }
    // One such block in the selection is enough.
    let mut h = shown(Some("B"));
    select(&mut h, &["A", "B"], &[]);
    drag_by(&mut h, (30.0, 20.0), (0.0, 169.0));
    let [Event::Move { offset, .. }] = &h.state().events[..] else {
        panic!("{:?}", h.state().events);
    };
    assert_eq!(*offset, geom::Vec2::new(0.0, 160.0));
}

#[test]
fn a_moved_block_lines_up_with_its_manual_wire() {
    // The wire from `A` runs at y = 93 before it reaches `B`, beside the grid.
    let bends = [(90.0, 20.0), (90.0, 93.0), (150.0, 93.0), (150.0, 10.0)];
    let wired = || {
        let mut h = harness();
        h.state_mut().model.links[0].bends = bends.map(|(x, y)| point(x, y)).to_vec();
        h.run();
        h
    };
    let mut h = wired();
    drag_by(&mut h, (30.0, 20.0), (0.0, 71.0));
    let [Event::Move { offset, .. }] = &h.state().events[..] else {
        panic!("{:?}", h.state().events);
    };
    assert_eq!(*offset, geom::Vec2::new(0.0, 73.0));
    let wires = &h.state().picture.wires;
    let (_, path) = wires.iter().find(|(id, _)| *id == 0).unwrap();
    let expected = [(60.0, 93.0), (150.0, 93.0), (150.0, 10.0), (200.0, 10.0)];
    assert_eq!(path.points(), expected.map(|(x, y)| point(x, y)));

    // Further away, the block goes to the grid.
    let mut h = wired();
    drag_by(&mut h, (30.0, 20.0), (0.0, 58.0));
    let [Event::Move { offset, .. }] = &h.state().events[..] else {
        panic!("{:?}", h.state().events);
    };
    assert_eq!(*offset, geom::Vec2::new(0.0, 60.0));
}

/// Shows a flag of 40 by 12, or 12 by 40, whose port `out` is at `port`.
fn with_flag(orientation: Orientation, port: (f32, f32)) -> Test {
    let mut h = harness();
    let (x, y) = port;
    let model = &mut h.state_mut().model;
    model.snaps_flag = true;
    let flag = &mut model.nodes[3];
    flag.orientation = orientation;
    flag.rect = match orientation {
        Orientation::Right => rect(x - 40.0, y - 6.0, 40.0, 12.0),
        Orientation::Left => rect(x, y - 6.0, 40.0, 12.0),
        Orientation::Down => rect(x - 6.0, y - 40.0, 12.0, 40.0),
        Orientation::Up => rect(x - 6.0, y, 12.0, 40.0),
    };
    h.run();
    h
}

/// Drags the flag by its middle, and returns the position of its port after it.
fn drag_flag(h: &mut Test, by: (f32, f32)) -> Point {
    let center = h.state().model.node("Flag").rect.center();
    drag_by(h, (center.x, center.y), by);
    let model = &h.state().model;
    let scene = Scene::new(model);
    scene.anchor(&end("Flag", "out")).unwrap().position
}

#[test]
fn a_snap_port_goes_to_the_grid_in_every_direction() {
    for orientation in Orientation::ALL {
        // Starts beside the grid on both axes, far from the ports of other blocks.
        let mut h = with_flag(orientation, (116.0, 133.0));
        let port = drag_flag(&mut h, (22.0, -11.0));
        assert_eq!(port, point(140.0, 120.0), "{orientation:?}");
    }
}

#[test]
fn a_snap_port_aligns_with_other_ports_in_every_direction() {
    for orientation in Orientation::ALL {
        let mut h = with_flag(orientation, (120.0, 130.0));
        // The ports of `Fixed` are beside the grid: `a` at (403, 177) and `out` at
        // (463, 187).
        h.state_mut().model.nodes[4].rect = rect(403.0, 167.0, 60.0, 40.0);
        h.run();
        let port = drag_flag(&mut h, (0.0, 48.0));
        assert_eq!(port, point(120.0, 177.0), "{orientation:?}");
        let port = drag_flag(&mut h, (282.0, -57.0));
        assert_eq!(port, point(403.0, 120.0), "{orientation:?}");
    }
}

#[test]
fn a_flag_beside_the_grid_gets_on_it_when_it_moves_along_its_wire() {
    let mut h = with_flag(Orientation::Right, (120.0, 134.0));
    assert_eq!(drag_flag(&mut h, (20.0, 0.0)), point(140.0, 140.0));
}

#[test]
fn the_grabbed_block_decides_what_snaps() {
    // The port of the flag goes to (140, 140) on the grid. The left edge of `C` goes from 400
    // to 430, the centre of `Fixed`, and its top from 7 to 20.
    let flag = ((96.0, 133.0), (24.0, 7.0));
    let block = ((430.0, 20.0), (30.0, 13.0));
    for (grabbed, (x, y)) in [flag, block] {
        let mut h = with_flag(Orientation::Right, (116.0, 133.0));
        select(&mut h, &["C", "Flag"], &[]);
        h.state_mut().model.nodes[2].rect = rect(400.0, 7.0, 60.0, 40.0);
        h.run();
        drag_by(&mut h, grabbed, (24.0, 14.0));
        let expected = moved(&["C", "Flag"], x, y, &[]);
        assert_eq!(h.state().events, [expected], "{grabbed:?}");
    }
}

#[test]
fn a_flag_at_the_edge_of_the_selection_leaves_the_blocks_on_the_grid() {
    // The port of the flag is on the grid. Its left edge at 374, or its top edge at -26, is
    // the edge of the selection.
    for (orientation, port) in [
        (Orientation::Down, (380.0, 60.0)),
        (Orientation::Up, (380.0, 0.0)),
        (Orientation::Right, (500.0, -20.0)),
        (Orientation::Left, (460.0, -20.0)),
    ] {
        let mut h = with_flag(orientation, port);
        select(&mut h, &["C", "Flag"], &[]);
        h.state_mut().model.nodes[2].rect = rect(400.0, 0.0, 60.0, 40.0);
        h.run();
        drag_by(&mut h, (430.0, 20.0), (22.0, 98.0));
        let expected = moved(&["C", "Flag"], 20.0, 100.0, &[]);
        assert_eq!(h.state().events, [expected], "{orientation:?}");
    }
}

#[test]
fn distances_follow_the_zoom() {
    for zoom in [0.5, 3.0] {
        let mut h = zoomed(zoom);
        h.state_mut().state.viewport = Viewport::View(View::new(point(60.0, 60.0), zoom));
        h.run();
        drag_by(&mut h, (30.0, 20.0), (0.0, 59.0));
        assert_eq!(h.state().events, [moved(&["A"], 0.0, 60.0, &[])], "{zoom}");
    }
}

#[test]
fn drag_back_to_the_start_moves_nothing() {
    let mut h = harness();
    select(&mut h, &["A"], &[]);
    begin(&mut h, (30.0, 20.0), (50.0, 50.0));
    let start = screen(&h, 31.0, 19.0);
    h.hover_at(start);
    h.step();
    release(&mut h, (31.0, 19.0));
    assert!(h.state().events.is_empty());
    assert_eq!(h.state().model, Model::new());

    // The drag of another block still selects it.
    begin(&mut h, (230.0, 20.0), (50.0, 50.0));
    let start = screen(&h, 230.0, 20.0);
    h.hover_at(start);
    h.step();
    release(&mut h, (230.0, 20.0));
    assert_eq!(h.state().events, [Event::SelectionChanged]);
    assert_eq!(h.state().selected(), (vec!["B"], vec![]));
}

/// Drags that change the diagram: press position and movement.
const DRAGS: [((f32, f32), (f32, f32)); 5] = [
    // Move
    ((230.0, 20.0), (40.0, 80.0)),
    // Resize
    ((60.0, 40.0), (40.0, 40.0)),
    // Segment
    ((85.0, 20.0), (0.0, 60.0)),
    // Connect
    ((460.0, 20.0), (-60.0, 170.0)),
    // Reconnect
    ((200.0, 10.0), (0.0, 20.0)),
];

#[test]
fn escape_cancels_every_drag() {
    for (from, by) in DRAGS {
        let mut h = harness();
        select(&mut h, &["A"], &[]);
        let before = h.state().picture.clone();
        begin(&mut h, from, by);
        h.key_press(Key::Escape);
        h.run();
        assert_eq!(h.state().picture, before, "{from:?}");
        release(&mut h, (from.0 + by.0, from.1 + by.1));
        assert!(h.state().events.is_empty(), "{from:?}");
        assert_eq!(h.state().selected(), (vec!["A"], vec![]));

        // Without Escape, the same drag gives one event.
        drag_by(&mut h, from, by);
        assert_eq!(h.state().events.len(), 1, "{from:?}");
        assert_ne!(h.state().events, [Event::SelectionChanged], "{from:?}");
    }
}

#[test]
fn hiding_the_widget_cancels_every_drag() {
    for (from, by) in DRAGS {
        let mut h = harness();
        select(&mut h, &["A"], &[]);
        begin(&mut h, from, by);
        h.state_mut().visible = false;
        h.step();
        let at = screen(&h, from.0 + by.0, from.1 + by.1);
        button(&mut h, at, PRIMARY, false);
        h.state_mut().visible = true;
        h.run();
        assert!(h.state().events.is_empty(), "{from:?}");
        assert_eq!(h.state().model, Model::new());
        assert_eq!(h.state().selected(), (vec!["A"], vec![]));
    }
}

#[test]
fn removing_items_during_a_drag_is_safe() {
    for (from, by) in DRAGS {
        for keep in [0, 1] {
            let mut h = harness();
            select(&mut h, &["A"], &[]);
            begin(&mut h, from, by);
            let model = &mut h.state_mut().model;
            model.links.clear();
            model.nodes.truncate(keep);
            h.step();
            release(&mut h, (from.0 + by.0, from.1 + by.1));
            for event in &h.state().events {
                // What is left can still be edited.
                let allowed = match event {
                    Event::SelectionChanged => true,
                    Event::Resize { block, .. } => keep == 1 && *block == "A",
                    _ => false,
                };
                assert!(allowed, "{from:?} {event:?}");
            }
        }
    }
}

#[test]
fn moved_wires_follow_changes_of_the_application() {
    let mut h = harness();
    begin(&mut h, (85.0, 20.0), (0.0, 60.0));
    // Another block moves during the segment drag.
    h.state_mut().model.nodes[1].rect = rect(260.0, 0.0, 60.0, 40.0);
    h.step();
    let preview = h.state().picture.clone();
    release(&mut h, (85.0, 80.0));
    assert_eq!(h.state().events.len(), 1);
    assert_eq!(h.state().picture, preview);
}

#[test]
fn corner_resizes_the_selected_block() {
    let mut h = harness();
    select(&mut h, &["A"], &[]);
    drag_by(&mut h, (60.0, 40.0), (37.0, 43.0));
    let expected = Event::Resize {
        block: "A",
        rect: rect(0.0, 0.0, 100.0, 80.0),
        routes: vec![],
    };
    assert_eq!(h.state().events, [expected]);

    // The opposite corner stays, also at the smallest size.
    drag_by(&mut h, (0.0, 0.0), (150.0, 150.0));
    assert_eq!(h.state().model.node("A").rect, rect(70.0, 55.0, 30.0, 25.0));

    h.event(Input::ModifiersChanged(Modifiers::ALT));
    drag_by(&mut h, (100.0, 55.0), (9.0, -7.0));
    assert_eq!(h.state().model.node("A").rect, rect(70.0, 48.0, 39.0, 32.0));
    assert_eq!(h.state().events.len(), 3);
}

#[test]
fn corners_exist_on_one_resizable_block() {
    // Several blocks move together, and a fixed block moves instead.
    for (blocks, corner) in [
        (&["A", "B"][..], (59.0, 39.0)),
        (&["Fixed"], (459.0, 199.0)),
        (&[], (59.0, 39.0)),
    ] {
        let mut h = harness();
        select(&mut h, blocks, &[]);
        drag_by(&mut h, corner, (0.0, 100.0));
        let events = &h.state().events;
        assert!(matches!(events[..], [Event::Move { .. }]), "{events:?}");
    }
}

#[test]
fn keys_act_on_the_selection() {
    let mut h = harness();
    select(&mut h, &["A"], &[1]);
    let over = screen(&h, 100.0, 100.0);
    h.hover_at(over);
    h.key_press(Key::R);
    h.run();
    assert_eq!(h.state().events, [Event::Rotate { blocks: vec!["A"] }]);
    let rotated = h.state().model.node("A");
    assert_eq!(rotated.rect, rect(10.0, -10.0, 40.0, 60.0));
    assert_eq!(rotated.orientation, Orientation::Down);

    h.key_press(Key::F);
    h.run();
    assert_eq!(h.state().events[1], Event::Flip { blocks: vec!["A"] });

    for key in [Key::Delete, Key::Backspace] {
        let mut h = harness();
        select(&mut h, &["A"], &[1]);
        h.hover_at(over);
        h.key_press(key);
        h.run();
        let expected = Event::Delete {
            blocks: vec!["A"],
            wires: vec![1],
        };
        assert_eq!(h.state().events, [expected]);
        // The application removed the other wire of A as well.
        assert!(h.state().picture.wires.is_empty());
        assert!(h.state().state.selection.is_empty());
        h.key_press(key);
        h.run();
        assert_eq!(h.state().events.len(), 1);
    }
}

#[test]
fn keys_are_left_to_others() {
    let press_all = |h: &mut Test, modifiers| {
        for key in [Key::R, Key::F, Key::Delete, Key::Backspace, Key::D] {
            h.key_press_modifiers(modifiers, key);
            h.run();
        }
        assert_eq!(std::mem::take(&mut h.state_mut().unused_d), 1);
        assert!(h.state().events.is_empty(), "{:?}", h.state().events);
    };
    let mut h = harness();
    select(&mut h, &["A"], &[]);
    let over = screen(&h, 100.0, 100.0);

    // Not over the widget.
    h.hover_at(Pos2::new(5.0, 5.0));
    press_all(&mut h, Modifiers::NONE);
    h.hover_at(over);
    press_all(&mut h, Modifiers::COMMAND | Modifiers::SHIFT);
    for key in [Key::R, Key::F, Key::Delete, Key::Backspace] {
        h.key_press_modifiers(Modifiers::COMMAND, key);
        h.run();
    }
    assert!(h.state().events.is_empty(), "{:?}", h.state().events);
    // The text field has the focus.
    h.get_by_label("Text").focus();
    h.run();
    press_all(&mut h, Modifiers::NONE);
    h.key_press(Key::Escape);
    h.run();
    // Switched off by the application.
    h.state_mut().keys = false;
    press_all(&mut h, Modifiers::NONE);
    h.state_mut().keys = true;
    // During a drag.
    begin(&mut h, (30.0, 20.0), (40.0, 80.0));
    press_all(&mut h, Modifiers::NONE);
    release(&mut h, (70.0, 100.0));
    assert_eq!(h.state().events.len(), 1);
}

/// Sends copy, cut, paste and Ctrl+D, and returns the new events.
fn clipboard_events(h: &mut Test) -> Vec<PaneEvent> {
    h.state_mut().events.clear();
    for input in [Input::Copy, Input::Cut, Input::Paste("text".to_owned())] {
        h.event(input);
        h.run();
    }
    h.key_press_modifiers(Modifiers::COMMAND, Key::D);
    h.run();
    std::mem::take(&mut h.state_mut().events)
}

#[test]
fn clipboard_events_list_the_wires_between_the_blocks() {
    let mut h = harness();
    h.state_mut().model.links.push(link(2, "B", end("A", "a")));
    // Wire 1 leaves the selected blocks, and wires 0 and 2 are not selected.
    select(&mut h, &["A", "B"], &[1]);
    let over = screen(&h, 100.0, 100.0);
    h.hover_at(over);
    let mut events = clipboard_events(&mut h);
    for event in &mut events {
        if let Event::Copy { blocks, .. }
        | Event::Cut { blocks, .. }
        | Event::Duplicate { blocks, .. } = event
        {
            blocks.sort_unstable();
        }
    }
    let (blocks, wires) = (vec!["A", "B"], vec![0, 2]);
    let expected = [
        Event::Copy {
            blocks: blocks.clone(),
            wires: wires.clone(),
        },
        Event::Cut {
            blocks: blocks.clone(),
            wires: wires.clone(),
            selected_wires: vec![1],
        },
        Event::Paste {
            text: "text".to_owned(),
            position: h.state().transform.to_canvas(over),
        },
        Event::Duplicate { blocks, wires },
    ];
    assert_eq!(events, expected);
    assert_eq!(h.state().unused_d, 0);
}

#[test]
fn clipboard_events_need_a_block_except_paste() {
    let mut h = harness();
    let over = screen(&h, 100.0, 100.0);
    h.hover_at(over);
    for wires in [&[][..], &[0]] {
        select(&mut h, &[], wires);
        let events = clipboard_events(&mut h);
        assert!(matches!(events[..], [Event::Paste { .. }]), "{events:?}");
    }
}

#[test]
fn clipboard_input_is_left_to_others() {
    let mut h = harness();
    select(&mut h, &["A"], &[]);
    let over = screen(&h, 100.0, 100.0);
    // Not over the widget.
    h.hover_at(Pos2::new(5.0, 5.0));
    assert_eq!(clipboard_events(&mut h), []);
    h.hover_at(over);
    // The text field has the focus.
    h.get_by_label("Text").focus();
    h.run();
    assert_eq!(clipboard_events(&mut h), []);
    assert!(h.state().text.contains("text"));
    h.key_press(Key::Escape);
    h.run();
    // Switched off by the application.
    h.state_mut().keys = false;
    assert_eq!(clipboard_events(&mut h), []);
    h.state_mut().keys = true;
    // The widget takes the key only if it acts on it.
    assert_eq!(h.state().unused_d, 3);
    assert_eq!(clipboard_events(&mut h).len(), 4);
    assert_eq!(h.state().unused_d, 3);
    // During a drag.
    begin(&mut h, (30.0, 20.0), (40.0, 80.0));
    assert_eq!(clipboard_events(&mut h), []);
    release(&mut h, (70.0, 100.0));
    assert_eq!(h.state().events.len(), 1);
}

#[test]
fn held_duplicate_key_acts_once() {
    let mut h = harness();
    select(&mut h, &["A"], &[]);
    let over = screen(&h, 100.0, 100.0);
    h.hover_at(over);
    // egui marks a press without a release before it as a repeat.
    for _ in 0..3 {
        h.event(Input::Key {
            key: Key::D,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        });
        h.step();
    }
    assert_eq!(h.state().events.len(), 1);
    assert_eq!(h.state().unused_d, 0);
}

#[test]
fn pasted_text_is_unchanged_and_follows_the_view() {
    let mut h = zoomed(0.5);
    let text = " a\tb\n\n\u{e9} ";
    for (x, y) in [(100.0, 100.0), (320.0, 60.0)] {
        let at = screen(&h, x, y);
        h.hover_at(at);
        h.event(Input::Paste(text.to_owned()));
        h.run();
        let Some(Event::Paste {
            text: pasted,
            position,
        }) = h.state_mut().events.pop()
        else {
            panic!("the paste gives an event");
        };
        assert_eq!(pasted, text);
        let distance = position - point(x, y);
        assert!(distance.x.abs() < 0.01 && distance.y.abs() < 0.01);
    }
}

#[test]
fn actions_give_the_events_of_the_keys() {
    let command = Modifiers::COMMAND;
    let key = |key, modifiers| Input::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    for (action, input) in [
        (Action::Rotate, key(Key::R, Modifiers::NONE)),
        (Action::Flip, key(Key::F, Modifiers::NONE)),
        (Action::Delete, key(Key::Delete, Modifiers::NONE)),
        (Action::Copy, Input::Copy),
        (Action::Cut, Input::Cut),
        (Action::Duplicate, key(Key::D, command)),
    ] {
        let mut h = harness();
        select(&mut h, &["A", "B"], &[1]);
        let pane = h.state();
        let expected = action.event(&pane.model, &pane.state.selection);
        assert!(expected.is_some());
        let over = screen(&h, 100.0, 100.0);
        h.hover_at(over);
        h.event(input);
        h.run();
        assert_eq!(h.state().events.first(), expected.as_ref());
        assert_eq!(h.state().events.len(), 1);

        let nothing = Selection::default();
        assert_eq!(action.event(&h.state().model, &nothing), None);
    }
}

#[test]
fn drag_from_an_output_connects() {
    let mut h = harness();
    // Released near the port, which catches the wire.
    drag_by(&mut h, (60.0, 20.0), (130.0, 15.0));
    let expected = Event::Connect {
        source: end("A", "out"),
        target: end("B", "b"),
    };
    assert_eq!(h.state().events, [expected]);
    assert!(h.state().state.selection.is_empty());
}

#[test]
fn drag_from_a_free_input_connects() {
    let mut h = harness();
    drag_by(&mut h, (200.0, 30.0), (-140.0, -10.0));
    let expected = Event::Connect {
        source: end("A", "out"),
        target: end("B", "b"),
    };
    assert_eq!(h.state().events, [expected]);
}

#[test]
fn refused_and_empty_drops_give_no_event() {
    let mut h = harness();
    for (to, cursor) in [
        // Empty canvas
        ((120.0, 100.0), CursorIcon::Grabbing),
        // Another type
        ((200.0, 170.0), CursorIcon::NotAllowed),
        // Occupied input, and the free one is too far away
        ((205.0, 0.0), CursorIcon::NotAllowed),
        // Another output
        ((255.0, 20.0), CursorIcon::NotAllowed),
        // Outside the widget
        ((120.0, -200.0), CursorIcon::NotAllowed),
    ] {
        begin(&mut h, (60.0, 20.0), (to.0 - 60.0, to.1 - 20.0));
        assert_eq!(icon(&h), cursor, "{to:?}");
        release(&mut h, to);
        assert!(h.state().events.is_empty(), "{to:?}");
    }
}

fn mismatching(zoom: f32) -> Test {
    let mut h = zoomed(zoom);
    h.state_mut().model.allows_mismatch = true;
    h.run();
    h
}

/// Returns whether a ring around a canvas position, or a line that touches it, has a
/// colour.
fn is_marked(h: &Test, at: (f32, f32), color: Color32) -> bool {
    fn marks(shape: &Shape, at: Pos2, color: Color32) -> bool {
        let is_near = |point: &Pos2| point.distance(at) < 1.0;
        match shape {
            Shape::Vec(shapes) => shapes.iter().any(|shape| marks(shape, at, color)),
            Shape::Circle(ring) => ring.stroke.color == color && is_near(&ring.center),
            Shape::LineSegment { points, stroke } => {
                stroke.color == color && points.iter().any(is_near)
            }
            Shape::Path(path) => {
                path.stroke.color == ColorMode::Solid(color) && path.points.iter().any(is_near)
            }
            _ => false,
        }
    }
    let at = screen(h, at.0, at.1);
    let shapes = &h.output().shapes;
    shapes
        .iter()
        .any(|clipped| marks(&clipped.shape, at, color))
}

#[test]
fn a_wire_that_does_not_fit_connects_at_every_zoom() {
    for zoom in [0.2, 0.5, 1.0, 2.0] {
        let mut h = mismatching(zoom);
        drag_by(&mut h, (60.0, 20.0), (140.0, 150.0));
        let expected = Event::Connect {
            source: end("A", "out"),
            target: end("Flag", "a"),
        };
        assert_eq!(h.state().events, [expected], "{zoom}");
    }
}

#[test]
fn a_moved_end_connects_where_it_does_not_fit() {
    let mut h = mismatching(1.0);
    drag_by(&mut h, (200.0, 10.0), (0.0, 160.0));
    let expected = Event::Reconnect {
        wire: 0,
        source: end("A", "out"),
        target: end("Flag", "a"),
    };
    assert_eq!(h.state().events, [expected]);
}

#[test]
fn a_fitting_port_wins_unless_the_pointer_is_on_the_other_one() {
    // `b` of `B` is at y = 30, and `a` of `Flag` at y = 55.
    for (y, target) in [(44.0, end("B", "b")), (52.0, end("Flag", "a"))] {
        let mut h = mismatching(1.0);
        let nodes = &mut h.state_mut().model.nodes;
        nodes
            .iter_mut()
            .find(|node| node.id == "Flag")
            .unwrap()
            .rect = rect(200.0, 45.0, 60.0, 40.0);
        h.run();
        drag_by(&mut h, (60.0, 20.0), (140.0, y - 20.0));
        let source = end("A", "out");
        assert_eq!(h.state().events, [Event::Connect { source, target }], "{y}");
    }
}

#[test]
fn a_caught_port_that_does_not_fit_shows_the_reason_and_the_error_colour() {
    let (output, fitting, mismatched) = ((60.0, 20.0), (200.0, 30.0), (200.0, 170.0));
    for theme in [Theme::Light, Theme::Dark] {
        let mut h = mismatching(1.0);
        h.ctx.set_theme(theme);
        h.run();
        let error = h.ctx.global_style().visuals.error_fg_color;
        let reason = "A does not fit Flag";
        assert!(!is_marked(&h, mismatched, error));
        begin(&mut h, output, (60.0, 80.0));
        // On empty canvas, only the port has the colour.
        assert!(is_marked(&h, mismatched, error));
        assert!(!is_marked(&h, fitting, error));
        assert!(!is_marked(&h, output, error));
        assert!(h.query_by_value(reason).is_none());
        for (at, is_mismatch) in [(mismatched, true), (fitting, false)] {
            let position = screen(&h, at.0, at.1);
            h.hover_at(position);
            h.run_steps(3);
            assert_eq!(h.query_by_value(reason).is_some(), is_mismatch);
            assert_eq!(is_marked(&h, at, error), is_mismatch);
            // The line of the wire begins here.
            assert_eq!(is_marked(&h, output, error), is_mismatch);
            assert_eq!(icon(&h), CursorIcon::Grabbing);
        }
        release(&mut h, fitting);
        assert!(!is_marked(&h, mismatched, error));
    }
}

#[test]
fn drag_from_a_wired_input_reconnects() {
    let mut h = harness();
    h.state_mut().model.link(0).bends = vec![point(100.0, 90.0)];
    h.run();
    drag_by(&mut h, (200.0, 10.0), (200.0, 160.0));
    let expected = Event::Reconnect {
        wire: 0,
        source: end("A", "out"),
        target: end("Fixed", "a"),
    };
    assert_eq!(h.state().events, [expected]);
}

#[test]
fn both_ends_of_a_selected_wire_move() {
    let mut h = harness();
    // Without the selection, a drag from the output starts another wire.
    select(&mut h, &[], &[1]);
    drag_by(&mut h, (260.0, 20.0), (-200.0, 0.0));
    let expected = Event::Reconnect {
        wire: 1,
        source: end("A", "out"),
        target: end("C", "a"),
    };
    assert_eq!(h.state().events, [expected]);
    assert_eq!(h.state().selected(), (vec![], vec![1]));
}

#[test]
fn drop_on_the_same_port_changes_nothing() {
    let mut h = harness();
    h.state_mut().model.link(0).bends = vec![point(100.0, 90.0)];
    h.run();
    let before = h.state().picture.clone();
    begin(&mut h, (200.0, 10.0), (-80.0, 100.0));
    // The wire has left the picture of the diagram.
    assert_eq!(h.state().picture.wires.len(), 1);
    let port = screen(&h, 195.0, 8.0);
    h.hover_at(port);
    h.step();
    assert_eq!(h.state().picture, before);
    release(&mut h, (195.0, 8.0));
    assert!(h.state().events.is_empty());
    assert_eq!(h.state().picture, before);
}

#[test]
fn moved_end_disconnects_on_empty_canvas_only() {
    let mut h = harness();
    // On a block, and outside the widget.
    for by in [(30.0, 170.0), (-80.0, -200.0)] {
        // The canvas moves while the pointer is outside.
        let to = screen(&h, 200.0 + by.0, 10.0 + by.1);
        begin(&mut h, (200.0, 10.0), by);
        button(&mut h, to, PRIMARY, false);
        h.run();
        assert!(h.state().events.is_empty(), "{by:?}");
    }
    drag_by(&mut h, (200.0, 10.0), (-80.0, 100.0));
    assert_eq!(h.state().events, [Event::Disconnect { wire: 0 }]);
}

#[test]
fn segment_drag_stores_bends() {
    let mut h = harness();
    // Near the output, beside the port. The wire leads down to y = 80.
    drag_by(&mut h, (85.0, 20.0), (0.0, 57.0));
    let [Event::SetRoute { wire: 0, bends }] = &h.state().events[..] else {
        panic!("{:?}", h.state().events);
    };
    assert!(bends.iter().any(|bend| bend.y == 80.0), "{bends:?}");
    assert_eq!(h.state().selected(), (vec![], vec![0]));

    h.event(Input::ModifiersChanged(Modifiers::ALT));
    drag_by(&mut h, (85.0, 80.0), (0.0, 7.0));
    let Some(Event::SetRoute { bends, .. }) = h.state().events.last() else {
        panic!("{:?}", h.state().events);
    };
    assert!(bends.iter().any(|bend| bend.y == 87.0), "{bends:?}");
    assert_eq!(h.state().events.len(), 2);
}

#[test]
fn selected_wire_wins_on_a_shared_trunk() {
    let mut h = harness();
    let other = link(5, "A", end("B", "b"));
    h.state_mut().model.links.push(other);
    select(&mut h, &[], &[0]);
    drag_by(&mut h, (85.0, 20.0), (0.0, 60.0));
    let events = &h.state().events;
    assert!(
        matches!(events[..], [Event::SetRoute { wire: 0, .. }]),
        "{events:?}"
    );
}

#[test]
fn double_click_clears_a_manual_route() {
    let mut h = harness();
    let on_wire = screen(&h, 85.0, 20.0);
    double_click(&mut h, on_wire);
    // An automatic route stays.
    assert_eq!(h.state().events, [Event::SelectionChanged]);

    h.state_mut().model.link(0).bends = vec![point(100.0, 20.0), point(100.0, 10.0)];
    // Later clicks do not count with the earlier ones.
    h.run_steps(12);
    double_click(&mut h, on_wire);
    assert_eq!(h.state().events[1..], [Event::ClearRoute { wire: 0 }]);
    assert!(h.state_mut().model.link(0).bends.is_empty());
}

#[test]
fn cursors_announce_the_drag() {
    let mut h = harness();
    select(&mut h, &["A"], &[1]);
    for ((x, y), expected) in [
        ((30.0, 30.0), CursorIcon::Move),
        ((0.0, 0.0), CursorIcon::ResizeNwSe),
        ((60.0, 0.0), CursorIcon::ResizeNeSw),
        ((60.0, 20.0), CursorIcon::Crosshair),
        ((200.0, 10.0), CursorIcon::Grab),
        ((260.0, 20.0), CursorIcon::Grab),
        ((85.0, 20.0), CursorIcon::ResizeVertical),
        ((130.0, 15.0), CursorIcon::ResizeHorizontal),
        ((100.0, 100.0), CursorIcon::Default),
    ] {
        let at = screen(&h, x, y);
        h.hover_at(at);
        h.run();
        assert_eq!(icon(&h), expected, "{x} {y}");
    }
}

#[test]
fn drag_at_the_border_moves_the_canvas() {
    let mut h = harness();
    begin(&mut h, (30.0, 20.0), (0.0, 80.0));
    let before = h.state().transform;
    // Below the widget.
    let below = Pos2::new(300.0, 520.0);
    h.hover_at(below);
    h.run_steps(30);
    let after = h.state().transform;
    assert!(after.to_screen(Point::default()).y < before.to_screen(Point::default()).y - 20.0);
    let pointer = after.to_canvas(below);
    let shown = h.state().picture.blocks[0].1.center();
    assert!((shown.y - pointer.y).abs() < 40.0, "{shown:?} {pointer:?}");
    h.key_press(Key::Escape);
    h.run();
    assert!(h.state().events.is_empty());
}

fn side_by_side() -> Harness<'static, (Pane, Pane)> {
    let mut h = Harness::builder()
        .with_size(vec2(1600.0, 500.0))
        .build_ui_state(
            |ui, (left, right): &mut (Pane, Pane)| {
                ui.columns(2, |columns| {
                    left.ui(&mut columns[0]);
                    right.ui(&mut columns[1]);
                });
            },
            (Pane::new(1.0), Pane::new(1.0)),
        );
    h.run();
    h
}

#[test]
fn drag_into_another_widget_stays_with_the_first() {
    let mut h = side_by_side();
    let at = |pane: &Pane, x, y| pane.transform.to_screen(point(x, y));
    // From an output on the left to a free input on the right.
    let from = at(&h.state().0, 460.0, 20.0);
    let to = at(&h.state().1, 200.0, 30.0);
    drag(&mut h, PRIMARY, from, to - from);
    assert!(h.state().0.events.is_empty());
    assert!(h.state().1.events.is_empty());
}

#[test]
fn keys_reach_the_widget_under_the_pointer() {
    let mut h = side_by_side();
    h.state_mut().0.state.selection = Selection::new(["A"], []);
    let empty = h.state().1.transform.to_screen(point(100.0, 100.0));
    click(&mut h, empty);
    h.key_press(Key::Delete);
    h.run();
    assert!(h.state().0.events.is_empty());
    let empty = h.state().0.transform.to_screen(point(100.0, 100.0));
    h.hover_at(empty);
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(h.state().0.events.len(), 1);
    assert!(h.state().1.events.is_empty());
    h.event(Input::Paste("text".to_owned()));
    h.run();
    assert_eq!(h.state().0.events.len(), 2);
    assert!(h.state().1.events.is_empty());
}
