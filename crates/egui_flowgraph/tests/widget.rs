//! Behaviour of the widget: selection, view, events and callbacks.

use std::cell::Cell;

use egui_flowgraph::egui::accesskit::Role;
use egui_flowgraph::egui::{
    Event as Input, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2,
    TouchPhase, Ui, Vec2, vec2,
};
use egui_flowgraph::geom::{
    Block, BlockOf, Diagram, Endpoint, Hit, Orientation, Point, Port, PortRefOf, Rect, Route,
    RouteRequest, Router, SimpleRouter, Wire, WireOf,
};
use egui_flowgraph::*;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

/// Row of blocks of 60 by 40, 120 apart, each wired to the next.
struct Row {
    names: Vec<&'static str>,
}

impl Row {
    fn position(index: usize) -> Point {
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
    ) -> bool {
        true
    }
}

type RowEvent = EventOf<Row>;

/// One widget with everything that it reported.
struct Pane {
    row: Row,
    state: FlowgraphState<&'static str, usize>,
    events: Vec<RowEvent>,
    hovered: Option<geom::HitOf<Row>>,
    transform: Option<Transform>,
}

impl Pane {
    fn new(names: &[&'static str]) -> Self {
        Self {
            row: Row {
                names: names.to_vec(),
            },
            state: FlowgraphState::default(),
            events: vec![],
            hovered: None,
            transform: None,
        }
    }

    fn show(&mut self, ui: &mut Ui) {
        self.show_with(ui, |widget| widget);
    }

    fn show_with(
        &mut self,
        ui: &mut Ui,
        configure: impl for<'a> FnOnce(Flowgraph<'a, Row>) -> Flowgraph<'a, Row>,
    ) {
        let output = configure(Flowgraph::new(&self.row, &mut self.state)).show(ui);
        self.events.extend(output.events);
        self.hovered = output.hovered;
        self.transform = Some(output.transform);
    }

    fn screen(&self, x: f32, y: f32) -> Pos2 {
        let transform = self.transform.expect("the widget was shown");
        transform.to_screen(Point::new(x, y))
    }

    fn view(&self) -> View {
        match self.state.viewport {
            Viewport::View(view) => view,
            Viewport::Fit => panic!("the widget was shown"),
        }
    }

    fn selected(&self) -> (Vec<&'static str>, Vec<usize>) {
        let mut blocks: Vec<_> = self.state.selection.blocks().copied().collect();
        let mut wires: Vec<_> = self.state.selection.wires().copied().collect();
        blocks.sort_unstable();
        wires.sort_unstable();
        (blocks, wires)
    }
}

fn harness(names: &[&'static str]) -> Harness<'static, Pane> {
    let mut harness = Harness::builder()
        .with_size(vec2(600.0, 300.0))
        .build_ui_state(|ui, pane: &mut Pane| pane.show(ui), Pane::new(names));
    harness.run();
    harness
}

fn abc() -> Harness<'static, Pane> {
    harness(&["A", "B", "C"])
}

fn button<S>(h: &mut Harness<'_, S>, pos: Pos2, button: PointerButton, pressed: bool) {
    h.event(Input::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

fn click<S>(h: &mut Harness<'_, S>, pos: Pos2) {
    h.hover_at(pos);
    button(h, pos, PointerButton::Primary, true);
    button(h, pos, PointerButton::Primary, false);
    h.run();
}

fn double_click<S>(h: &mut Harness<'_, S>, pos: Pos2) {
    // A step takes 0.25 s, longer than the limit between two clicks.
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 2.0);
    click(h, pos);
    click(h, pos);
}

/// Presses at `from` and moves by `by` without releasing.
fn begin_drag<S>(h: &mut Harness<'_, S>, which: PointerButton, from: Pos2, by: Vec2) {
    h.hover_at(from);
    h.step();
    button(h, from, which, true);
    for i in 1_u8..=5 {
        h.hover_at(from + by * (f32::from(i) / 5.0));
        h.step();
    }
}

fn drag<S>(h: &mut Harness<'_, S>, which: PointerButton, from: Pos2, by: Vec2) {
    begin_drag(h, which, from, by);
    button(h, from + by, which, false);
    h.run();
}

fn wheel<S>(h: &mut Harness<'_, S>, delta: Vec2, modifiers: Modifiers) {
    h.event_modifiers(
        Input::MouseWheel {
            unit: MouseWheelUnit::Point,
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
fn assert_near(a: Pos2, b: Pos2) {
    assert!((a - b).length() < 0.05, "{a:?} {b:?}");
}

#[test]
fn first_frame_fits_the_diagram() {
    let h = abc();
    let pane = h.state();
    // Three blocks from 0 to 300, at the normal size.
    assert_eq!(pane.view().center(), Point::new(150.0, 20.0));
    assert_eq!(pane.view().zoom(), 1.0);
    assert!(pane.events.is_empty());

    let h = harness(&["A", "B", "C", "D", "E", "F", "G", "H"]);
    assert!(h.state().view().zoom() < 1.0);
    assert!(h.state().screen(0.0, 0.0).x > 0.0);
    assert!(h.state().screen(900.0, 0.0).x < 600.0);
}

#[test]
fn click_selects_and_clears() {
    let mut h = abc();
    h.get_by_label("B").click();
    h.run();
    assert_eq!(h.state().selected(), (vec!["B"], vec![]));
    assert_eq!(h.state().events, [Event::SelectionChanged]);

    // The wire from B to C.
    let on_wire = h.state().screen(210.0, 20.0);
    click(&mut h, on_wire);
    assert_eq!(h.state().selected(), (vec![], vec![1]));
    // Selects the same item again.
    click(&mut h, on_wire);
    assert_eq!(h.state().events.len(), 2);

    let empty = h.state().screen(90.0, 80.0);
    click(&mut h, empty);
    assert!(h.state().state.selection.is_empty());
    assert_eq!(h.state().events.len(), 3);
    click(&mut h, empty);
    assert_eq!(h.state().events.len(), 3);
}

#[test]
fn modifiers_toggle() {
    let mut h = abc();
    for modifiers in [Modifiers::SHIFT, Modifiers::COMMAND] {
        h.get_by_label("A").click();
        h.run();
        h.get_by_label("B").click_modifiers(modifiers);
        h.run();
        assert_eq!(h.state().selected(), (vec!["A", "B"], vec![]));
        h.get_by_label("A").click_modifiers(modifiers);
        h.run();
        assert_eq!(h.state().selected(), (vec!["B"], vec![]));
    }
}

#[test]
fn marquee_selects_enclosed_items() {
    let mut h = abc();
    let from = h.state().screen(-10.0, -10.0);
    begin_drag(&mut h, PointerButton::Primary, from, vec2(200.0, 60.0));
    // The selection follows the drag, and the event comes at its end.
    assert_eq!(h.state().selected(), (vec!["A", "B"], vec![0]));
    assert!(h.state().events.is_empty());
    button(
        &mut h,
        from + vec2(200.0, 60.0),
        PointerButton::Primary,
        false,
    );
    h.run();
    assert_eq!(h.state().events, [Event::SelectionChanged]);

    // Upwards and to the left, around C only.
    let from = h.state().screen(310.0, 50.0);
    drag(&mut h, PointerButton::Primary, from, vec2(-80.0, -60.0));
    assert_eq!(h.state().selected(), (vec!["C"], vec![]));
}

#[test]
fn marquee_with_modifier_extends() {
    let mut h = abc();
    h.get_by_label("C").click();
    h.run();
    h.event(Input::ModifiersChanged(Modifiers::SHIFT));
    let from = h.state().screen(-10.0, -10.0);
    drag(&mut h, PointerButton::Primary, from, vec2(80.0, 60.0));
    assert_eq!(h.state().selected(), (vec!["A", "C"], vec![]));
}

#[test]
fn escape_cancels_the_marquee() {
    let mut h = abc();
    h.get_by_label("C").click();
    h.run();
    let from = h.state().screen(-10.0, -10.0);
    begin_drag(&mut h, PointerButton::Primary, from, vec2(200.0, 60.0));
    assert_eq!(h.state().selected(), (vec!["A", "B"], vec![0]));
    h.key_press(Key::Escape);
    h.run();
    assert_eq!(h.state().selected(), (vec!["C"], vec![]));
    button(
        &mut h,
        from + vec2(200.0, 60.0),
        PointerButton::Primary,
        false,
    );
    h.run();
    assert_eq!(h.state().selected(), (vec!["C"], vec![]));
    assert_eq!(h.state().events.len(), 1);
}

#[test]
fn drag_from_a_block_draws_no_marquee() {
    let mut h = abc();
    let from = h.state().screen(30.0, 10.0);
    drag(&mut h, PointerButton::Primary, from, vec2(-200.0, -100.0));
    let from = h.state().screen(150.0, 10.0);
    drag(&mut h, PointerButton::Primary, from, vec2(400.0, 200.0));
    assert!(h.state().state.selection.is_empty());
    assert!(h.state().events.is_empty());
}

#[test]
fn dragging_pans() {
    let mut h = abc();
    let by = vec2(70.0, -30.0);
    let before = h.state().screen(0.0, 0.0);
    // Pans over blocks as well.
    let from = h.state().screen(30.0, 20.0);
    drag(&mut h, PointerButton::Middle, from, by);
    assert_near(h.state().screen(0.0, 0.0), before + by);

    let from = h.state().screen(30.0, 20.0);
    h.key_down(Key::Space);
    h.step();
    drag(&mut h, PointerButton::Primary, from, by);
    h.key_up(Key::Space);
    h.run();
    assert_near(h.state().screen(0.0, 0.0), before + by * 2.0);
    assert!(h.state().state.selection.is_empty());
    assert!(h.state().events.is_empty());
}

#[test]
fn scrolling_pans() {
    let mut h = abc();
    let before = h.state().screen(0.0, 0.0);
    h.hover_at(before);
    h.run();
    wheel(&mut h, vec2(12.0, -40.0), Modifiers::NONE);
    assert_near(h.state().screen(0.0, 0.0), before + vec2(12.0, -40.0));
    assert_eq!(h.state().view().zoom(), 1.0);
}

#[test]
fn zoom_keeps_the_point_under_the_pointer() {
    let mut h = abc();
    let pointer = h.state().screen(270.0, 35.0);
    h.hover_at(pointer);
    h.run();
    wheel(&mut h, vec2(0.0, 60.0), Modifiers::COMMAND);
    let zoom = h.state().view().zoom();
    assert!(zoom > 1.1, "{zoom}");
    assert_near(h.state().screen(270.0, 35.0), pointer);

    h.event(Input::Zoom(0.5));
    h.run();
    assert!((h.state().view().zoom() - zoom * 0.5).abs() < 0.001);
    assert_near(h.state().screen(270.0, 35.0), pointer);
}

#[test]
fn pointer_outside_changes_nothing() {
    let mut h = Harness::builder()
        .with_size(vec2(600.0, 300.0))
        .build_ui_state(
            |ui, pane: &mut Pane| {
                pane.show_with(ui, |widget| widget.size(vec2(300.0, 200.0)));
            },
            Pane::new(&["A"]),
        );
    h.run();
    let before = h.state().view();
    h.hover_at(Pos2::new(500.0, 100.0));
    h.run();
    wheel(&mut h, vec2(0.0, 50.0), Modifiers::NONE);
    h.event(Input::Zoom(2.0));
    h.run();
    assert_eq!(h.state().view(), before);
}

#[test]
fn double_click_opens_the_block() {
    let mut h = abc();
    let at = h.state().screen(150.0, 10.0);
    double_click(&mut h, at);
    assert_eq!(
        h.state().events,
        [Event::SelectionChanged, Event::Open { block: "B" }]
    );
    h.state_mut().events.clear();
    let on_wire = h.state().screen(90.0, 20.0);
    double_click(&mut h, on_wire);
    assert_eq!(h.state().events, [Event::SelectionChanged]);
}

#[test]
fn context_menu_names_the_target() {
    let mut h = abc();
    h.get_by_label("B").click_secondary();
    h.run();
    let expected = Event::ContextMenu {
        target: Some(Hit::Block("B")),
        position: Point::new(150.0, 20.0),
    };
    assert_eq!(h.state().events, [expected]);
    assert_eq!(h.state().selected(), (vec!["B"], vec![]));

    // A menu on a selected item keeps the others selected.
    h.get_by_label("A").click_modifiers(Modifiers::SHIFT);
    h.run();
    h.get_by_label("B").click_secondary();
    h.run();
    assert_eq!(h.state().selected(), (vec!["A", "B"], vec![]));

    let empty = h.state().screen(90.0, 80.0);
    h.hover_at(empty);
    button(&mut h, empty, PointerButton::Secondary, true);
    button(&mut h, empty, PointerButton::Secondary, false);
    h.run();
    assert!(matches!(
        h.state().events.last(),
        Some(Event::ContextMenu { target: None, .. })
    ));
    assert!(h.state().state.selection.is_empty());
}

#[test]
fn hover_reports_the_item() {
    let mut h = abc();
    let port = Hit::Port(Endpoint::new("A", 1));
    for (x, y, expected) in [
        (30.0, 10.0, Some(Hit::Block("A"))),
        (62.0, 20.0, Some(port)),
        (
            90.0,
            23.0,
            Some(Hit::Wire {
                wire: 0,
                segment: 0,
            }),
        ),
        (90.0, 60.0, None),
    ] {
        let at = h.state().screen(x, y);
        h.hover_at(at);
        h.run();
        assert_eq!(h.state().hovered, expected, "{x} {y}");
    }
}

#[test]
fn removed_items_leave_the_selection() {
    let mut h = abc();
    h.state_mut().state.selection = Selection::new(["B", "C"], [0, 1]);
    h.state_mut().row.names.pop();
    h.run();
    assert_eq!(h.state().selected(), (vec!["B"], vec![0]));
}

#[test]
fn widgets_side_by_side_are_independent() {
    let panes = (Pane::new(&["A", "B"]), Pane::new(&["C", "D"]));
    let mut h = Harness::builder()
        .with_size(vec2(800.0, 300.0))
        .build_ui_state(
            |ui, (left, right): &mut (Pane, Pane)| {
                ui.columns(2, |columns| {
                    left.show(&mut columns[0]);
                    right.show(&mut columns[1]);
                });
            },
            panes,
        );
    h.run();
    let left_view = h.state().0.view();

    h.get_by_label("D").click();
    h.run();
    h.get_by_label("A").click();
    h.run();
    assert_eq!(h.state().0.selected(), (vec!["A"], vec![]));
    assert_eq!(h.state().1.selected(), (vec!["D"], vec![]));
    assert_eq!(h.state().0.events.len(), 1);
    assert_eq!(h.state().1.events.len(), 1);

    let from = h.state().1.screen(90.0, 60.0);
    // Ends above the left widget.
    drag(&mut h, PointerButton::Middle, from, vec2(-400.0, 0.0));
    assert_eq!(h.state().0.view(), left_view);
    assert_ne!(h.state().1.view(), left_view);
}

#[test]
fn scroll_area_around_the_widget_stays() {
    let mut h = Harness::builder()
        .with_size(vec2(500.0, 300.0))
        .build_ui_state(
            |ui, (pane, offset): &mut (Pane, f32)| {
                let output = egui::ScrollArea::vertical().show(ui, |ui| {
                    pane.show(ui);
                    ui.add_space(1000.0);
                });
                *offset = output.state.clamped_offset().y;
            },
            (Pane::new(&["A"]), 0.0),
        );
    h.run();
    let before = h.state().0.screen(0.0, 0.0);
    h.hover_at(before);
    h.run();
    wheel(&mut h, vec2(0.0, -50.0), Modifiers::NONE);
    assert_eq!(h.state().1, 0.0);
    assert_near(h.state().0.screen(0.0, 0.0), before + vec2(0.0, -50.0));
}

#[test]
fn space_in_a_text_field_does_not_pan() {
    let mut h = Harness::builder()
        .with_size(vec2(500.0, 300.0))
        .build_ui_state(
            |ui, (pane, text): &mut (Pane, String)| {
                let label = ui.label("Name");
                ui.text_edit_singleline(text).labelled_by(label.id);
                pane.show(ui);
            },
            (Pane::new(&["A"]), String::new()),
        );
    h.run();
    h.get_by_label("Name").focus();
    h.run();
    h.key_down(Key::Space);
    h.get_by_label("Name").type_text(" x");
    h.run();
    assert_eq!(h.state().1, " x");
    assert!(h.get_by_label("Name").is_focused());
    let icon = h.output().platform_output.cursor_icon;
    let over_canvas = h.state().0.screen(30.0, 100.0);
    h.hover_at(over_canvas);
    h.run();
    assert_ne!(icon, egui::CursorIcon::Grab);
    assert_ne!(
        h.output().platform_output.cursor_icon,
        egui::CursorIcon::Grab
    );
}

#[test]
fn callbacks_run_for_every_item() {
    #[derive(Default)]
    struct Counting {
        blocks: Cell<usize>,
        styles: Cell<usize>,
        decorations: Cell<usize>,
        selected: Cell<usize>,
    }

    impl Appearance<Row> for Counting {
        fn paint_block(&self, block: &BlockPainter<'_, Row>) {
            assert_eq!(
                block.rect(),
                block.transform.rect_to_screen(block.block.rect)
            );
            self.blocks.set(self.blocks.get() + 1);
            if block.state.selected {
                self.selected.set(self.selected.get() + 1);
            }
        }

        fn wire_style(&self, _: &WireOf<'_, Row>, visuals: &egui::Visuals) -> WireStyle {
            self.styles.set(self.styles.get() + 1);
            WireStyle::new(visuals)
        }

        fn decorate_wire(&self, wire: &WirePainter<'_, Row>) {
            assert_eq!(wire.path.length(), 60.0);
            self.decorations.set(self.decorations.get() + 1);
        }
    }

    let mut h = Harness::builder().build_ui_state(
        |ui, (pane, counting): &mut (Pane, Counting)| {
            *counting = Counting::default();
            Flowgraph::new(&pane.row, &mut pane.state)
                .appearance(counting)
                .show(ui);
        },
        (Pane::new(&["A", "B", "C"]), Counting::default()),
    );
    h.state_mut().0.state.selection = Selection::new(["A"], []);
    h.run();
    let counting = &h.state().1;
    assert_eq!(counting.blocks.get(), 3);
    assert_eq!(counting.styles.get(), 2);
    assert_eq!(counting.decorations.get(), 2);
    assert_eq!(counting.selected.get(), 1);
}

#[test]
fn replaced_router_is_used() {
    /// Leads every wire over `y = -50`.
    struct Above(Cell<usize>);

    impl Router for Above {
        fn route(&self, request: &RouteRequest<'_>) -> Vec<Point> {
            self.0.set(self.0.get() + 1);
            let (from, to) = (request.source.position, request.target.position);
            vec![
                Point::new(from.x + 10.0, -50.0),
                Point::new(to.x - 10.0, -50.0),
            ]
        }
    }

    let state = (Pane::new(&["A", "B"]), false, Above(Cell::new(0)));
    let mut h = Harness::builder().build_ui_state(
        |ui, (pane, replaced, above): &mut (Pane, bool, Above)| {
            let router: &dyn Router = if *replaced {
                above
            } else {
                &SimpleRouter::default()
            };
            let output = Flowgraph::new(&pane.row, &mut pane.state)
                .router(router)
                .show(ui);
            pane.hovered = output.hovered;
            pane.transform = Some(output.transform);
        },
        state,
    );
    h.run();
    let on_detour = h.state().0.screen(90.0, -50.0);
    h.hover_at(on_detour);
    h.run();
    assert_eq!(h.state().0.hovered, None);
    h.state_mut().1 = true;
    h.run();
    assert!(matches!(
        h.state().0.hovered,
        Some(Hit::Wire { wire: 0, .. })
    ));
    // Later frames use the cached route.
    assert_eq!(h.state().2.0.get(), 1);
}

#[test]
fn screen_readers_find_and_select_blocks() {
    let mut h = abc();
    h.get_by_label("A: out");
    assert_eq!(h.get_all_by_role(Role::GraphicsSymbol).count(), 6);
    let block = h.get_by_role_and_label(Role::GraphicsObject, "C");
    let transform = h.state().transform.unwrap();
    let expected = Rect::from_min_size(Row::position(2), geom::Vec2::new(60.0, 40.0));
    assert_near(block.rect().min, transform.to_screen(expected.min()));
    assert_eq!(block.accesskit_node().is_selected(), Some(false));
    block.click_accesskit();
    h.run();
    assert_eq!(h.state().selected(), (vec!["C"], vec![]));
    assert_eq!(h.state().events, [Event::SelectionChanged]);
    let block = h.get_by_label("C");
    assert_eq!(block.accesskit_node().is_selected(), Some(true));
}

#[test]
fn invalid_diagrams_do_not_panic() {
    let mut h = Harness::builder().build_ui_state(
        |ui, pane: &mut Pane| {
            pane.show_with(ui, |widget| widget.grid(Some(f32::NAN)));
        },
        Pane::new(&["A", "A"]),
    );
    h.run();
    let mut h = Harness::builder().build_ui_state(
        |ui, pane: &mut Pane| {
            pane.show_with(ui, |widget| widget.grid(None).size(Vec2::ZERO));
        },
        Pane::new(&[]),
    );
    h.run();
    // The view is chosen once the widget has a size.
    assert_eq!(h.state().state.viewport, Viewport::Fit);
}
