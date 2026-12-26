//! Images of the example application, which also serve as screenshots.

#[path = "../examples/control_loop/app.rs"]
mod app;
mod common;

use egui_flowgraph::egui::{Key, Modifiers, PointerButton, Pos2, Theme, vec2};
use egui_flowgraph::geom::{self, Endpoint, Orientation, Point, Rect};
use egui_flowgraph::{Selection, Viewport};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use app::App;
use app::model::{BlockId, PortId};
use common::{begin_drag, drag};

fn harness(theme: Theme) -> Harness<'static, App> {
    let mut harness = Harness::builder()
        .with_size(vec2(860.0, 440.0))
        .with_theme(theme)
        .with_pixels_per_point(2.0)
        .with_max_steps(12)
        .with_context_setup(app::install_fonts)
        .build_ui_state(|ui, app: &mut App| app.ui(ui), App::default());
    harness.run();
    harness
}

/// Compares the image. Other platforms rasterize edges differently, so only
/// Linux compares.
fn snapshot(harness: &mut Harness<'_, App>, name: &str) {
    if cfg!(target_os = "linux") {
        harness.snapshot(name);
    }
}

/// Selects the gain and the feedback wire, which shows both kinds of handles.
fn selection_snapshot(theme: Theme, name: &str) {
    let mut harness = harness(theme);
    harness.state_mut().state.selection = Selection::new([2], [7]);
    harness.run();
    snapshot(&mut harness, name);
}

/// Returns the position of a port, whose accessible name is `block: port`.
fn port(harness: &Harness<'_, App>, name: &str) -> Pos2 {
    harness.get_by_label(name).rect().center()
}

#[test]
fn control_loop_light() {
    selection_snapshot(Theme::Light, "control_loop_light");
}

#[test]
fn control_loop_dark() {
    selection_snapshot(Theme::Dark, "control_loop_dark");
}

#[test]
fn connection_drag_marks_the_targets() {
    let mut h = harness(Theme::Light);
    // Leaves the inputs of the plant, the scope and the sum free.
    h.state_mut().model.remove(&[], &[4, 5, 7]);
    h.run();
    let from = port(&h, "Integrator: out");
    let to = port(&h, "Error: \u{2212}") + vec2(9.0, 9.0);
    begin_drag(&mut h, PointerButton::Primary, from, to - from);
    snapshot(&mut h, "connection_drag");
}

#[test]
fn every_action_is_one_undo_step() {
    let mut h = harness(Theme::Light);
    let original = h.state().model.clone();
    let block = h.get_by_label("Sensor").rect().center();
    drag(&mut h, PointerButton::Primary, block, vec2(0.0, 40.0));
    let moved = h.state().model.clone();
    assert_ne!(moved, original);
    h.key_press(Key::R);
    h.run();
    let rotated = h.state().model.clone();
    assert_ne!(rotated, moved);

    h.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    h.run();
    assert_eq!(h.state().model, moved);
    h.get_by_label("Undo").click();
    h.run();
    assert_eq!(h.state().model, original);
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    h.run();
    h.get_by_label("Redo").click();
    h.run();
    assert_eq!(h.state().model, rotated);
}

#[test]
fn typed_parameters_are_one_undo_step() {
    let mut h = harness(Theme::Light);
    let original = h.state().model.clone();
    h.state_mut().opened = Some(6);
    h.run();
    h.get_by_label("Name").focus();
    h.run();
    for text in ["X", "Y"] {
        h.get_by_label("Name").type_text(text);
        h.run();
    }
    assert!(h.state().model.element(6).unwrap().name.contains("XY"));
    h.get_by_label("Undo").click();
    h.run();
    assert_eq!(h.state().model, original);
}

#[test]
fn rule_checks_type_and_occupied_inputs() {
    let mut h = harness(Theme::Light);
    let free = Endpoint::<BlockId, PortId>::new(5, "in");
    h.state_mut().model.remove(&[], &[4]);
    h.run();
    // The plant takes a real signal, the reset gives a flag. The scope has a
    // wire already.
    for (from, to) in [
        ("Reset: out", "Plant: in"),
        ("Integrator: out", "Scope: in"),
        ("Integrator: out", "Plant: in"),
    ] {
        assert_eq!(h.state().model.links.len(), 7, "{from} {to}");
        let (from, to) = (port(&h, from), port(&h, to));
        drag(&mut h, PointerButton::Primary, from, to - from);
    }
    let links = &h.state().model.links;
    assert_eq!(links.len(), 8);
    assert_eq!(links[7].to, free);
}

#[test]
fn context_menu_changes_the_model() {
    let mut h = harness(Theme::Light);
    h.get_by_label("Sensor").click_secondary();
    h.run();
    h.get_by_label("Flip").click();
    h.run();
    let sensor = h.state().model.element(6).unwrap();
    assert_eq!(sensor.orientation, Orientation::Right);

    h.get_by_label("Sensor").click_secondary();
    h.run();
    h.get_by_label("Delete").click();
    h.run();
    assert!(h.state().model.element(6).is_none());
    assert_eq!(h.state().model.links.len(), 6);
    assert!(h.query_by_label("Sensor").is_none());
}

/// Ids of the block `Reset` and of its wire to the integrator.
const RESET: BlockId = 4;
const RESET_WIRE: u32 = 3;

/// Drags the block `Reset` by canvas units.
fn drag_reset(h: &mut Harness<'_, App>, x: f32, y: f32) {
    // The diagram has the same scale in both directions.
    let gain = h.get_by_label("Gain: out").rect().center().x;
    let plant = h.get_by_label("Plant: in").rect().center().x;
    let scale = (plant - gain) / (525.0 - 315.0);
    let block = h.get_by_label("Reset").rect().center();
    drag(h, PointerButton::Primary, block, vec2(x, y) * scale);
}

#[test]
fn wire_does_not_loop_back_to_obsolete_bends() {
    let mut h = harness(Theme::Light);
    let size = geom::Vec2::new(70.0, 34.0);
    let app = h.state_mut();
    app.model.element_mut(RESET).unwrap().rect =
        Rect::from_min_size(Point::new(260.0, -80.0), size);
    // The user moved the horizontal segment to y = -10.
    let bends = vec![Point::new(295.0, -10.0), Point::new(420.0, -10.0)];
    app.model.set_bends(RESET_WIRE, bends.clone());
    app.state.viewport = Viewport::Fit;
    h.run();
    let original = h.state().model.clone();

    // Straight above the integrator, below the segment.
    drag_reset(&mut h, 125.0, 80.0);
    let reset = h.state().model.element(RESET).unwrap().rect;
    assert_eq!(reset.center(), Point::new(420.0, 17.0));
    assert!(!h.state().model.has_bends(RESET_WIRE));

    // One undo step restores both the block and the bends.
    h.get_by_label("Undo").click();
    h.run();
    assert_eq!(h.state().model, original);
    h.get_by_label("Redo").click();
    h.run();

    // A second drag does not bring the bends back.
    drag_reset(&mut h, -125.0, -80.0);
    let model = &h.state().model;
    assert_eq!(model.elements, original.elements);
    assert!(!model.has_bends(RESET_WIRE));
}

#[test]
fn flipped_block_drops_obsolete_bends() {
    let mut h = harness(Theme::Light);
    let bends = vec![Point::new(420.0, 60.0), Point::new(380.0, 60.0)];
    h.state_mut().model.set_bends(RESET_WIRE, bends);
    h.state_mut().state.selection = Selection::new([RESET], []);
    let original = h.state().model.clone();
    let block = h.get_by_label("Reset").rect().center();
    h.hover_at(block);
    h.key_press(Key::F);
    h.run();
    assert!(!h.state().model.has_bends(RESET_WIRE));
    h.get_by_label("Undo").click();
    h.run();
    assert_eq!(h.state().model, original);
}
