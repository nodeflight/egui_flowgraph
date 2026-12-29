//! Images of the example application, which also serve as screenshots.

#[path = "../examples/control_loop/app.rs"]
mod app;
mod common;

use egui_flowgraph::egui::{
    Event as Input, Key, Modifiers, OutputCommand, PointerButton, Pos2, Theme, vec2,
};
use egui_flowgraph::geom::{self, Endpoint, Orientation, Point, Rect};
use egui_flowgraph::{Selection, Viewport};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use app::App;
use app::model::{BlockId, PortId};
use common::{begin_drag, drag, snapshot};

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

/// Returns a position on empty canvas.
fn above_the_plant(h: &Harness<'_, App>) -> Pos2 {
    h.get_by_label("Plant").rect().center_top() - vec2(0.0, 20.0)
}

/// Sends the input over empty canvas in one frame, and returns the copied text.
fn send(h: &mut Harness<'_, App>, input: Input) -> Option<String> {
    h.hover_at(above_the_plant(h));
    h.run();
    h.event(input);
    h.step();
    let commands = h.output().platform_output.commands.iter();
    let mut copied = commands.filter_map(|command| match command {
        OutputCommand::CopyText(text) => Some(text.clone()),
        _ => None,
    });
    let copied = copied.next_back();
    h.run();
    copied
}

fn undo(h: &mut Harness<'_, App>) {
    h.get_by_label("Undo").click();
    h.run();
}

#[test]
fn cut_and_paste_are_one_undo_step_each() {
    let mut h = harness(Theme::Light);
    // The setpoint has a parameter, the feedback wire a delay and bends.
    let bends = vec![Point::new(470.0, 300.0), Point::new(170.0, 300.0)];
    h.state_mut().model.set_bends(7, bends);
    let original = h.state().model.clone();
    h.state_mut().state.selection = Selection::new([0, 1, 6], []);
    let copied = send(&mut h, Input::Copy).expect("the selection is copied");
    assert_eq!(h.state().model, original);

    let cut = send(&mut h, Input::Cut);
    assert_eq!(cut.as_ref(), Some(&copied));
    let after_cut = h.state().model.clone();
    assert_eq!(after_cut.elements.len(), 5);
    assert_eq!(after_cut.links.len(), 4);

    send(&mut h, Input::Paste(copied));
    let model = &h.state().model;
    let pasted = &model.elements[5..];
    let offset = pasted[0].rect.min() - original.elements[0].rect.min();
    for (new, old) in pasted.iter().zip([0, 1, 6]) {
        let old = original.element(old).unwrap();
        assert!(after_cut.element(new.id).is_none());
        assert_eq!((&new.name, &new.kind), (&old.name, &old.kind));
        assert_eq!(new.orientation, old.orientation);
        let distance = new.rect.center() - (old.rect.center() + offset);
        assert!(distance.x.abs() < 0.01 && distance.y.abs() < 0.01);
    }
    let [setpoint, feedback] = &model.links[4..] else {
        panic!("two wires connect the copied blocks");
    };
    assert_eq!(setpoint.from, Endpoint::new(pasted[0].id, "out"));
    assert_eq!(setpoint.to, Endpoint::new(pasted[1].id, "plus"));
    assert_eq!(feedback.from, Endpoint::new(pasted[2].id, "out"));
    assert_eq!(feedback.to, Endpoint::new(pasted[1].id, "minus"));
    assert!(feedback.delayed && !setpoint.delayed);
    assert_eq!(feedback.bends[0], Point::new(470.0, 300.0) + offset);
    assert_eq!(
        (&*feedback.label, &*setpoint.label),
        ("measured speed", "r")
    );
    for (new, old) in pasted
        .iter()
        .flat_map(|new| after_cut.elements.iter().map(move |old| (new, old)))
    {
        assert!(!new.rect.expanded(19.0).overlaps(&old.rect), "{}", old.name);
    }
    let selected = Selection::new(pasted.iter().map(|e| e.id), []);
    assert_eq!(h.state().state.selection, selected);

    undo(&mut h);
    assert_eq!(h.state().model, after_cut);
    undo(&mut h);
    assert_eq!(h.state().model, original);
}

#[test]
fn duplicate_is_one_undo_step() {
    let mut h = harness(Theme::Light);
    let original = h.state().model.clone();
    h.get_by_label("Sensor").click_secondary();
    h.run();
    h.get_by_label("Duplicate").click();
    h.run();
    let model = &h.state().model;
    assert_eq!(model.links, original.links);
    let copy = model.elements.last().unwrap();
    let sensor = original.element(6).unwrap();
    let offset = geom::Vec2::new(20.0, 20.0);
    assert_eq!(copy.rect, sensor.rect.translated(offset));
    assert_eq!(h.state().state.selection, Selection::new([copy.id], []));
    undo(&mut h);
    assert_eq!(h.state().model, original);
}

#[test]
fn text_of_other_programs_is_ignored() {
    let mut h = harness(Theme::Light);
    let original = h.state().model.clone();
    let header = "control_loop diagram";
    let block = "block\t1\tPlant\t0\t0\t90\t50\tRight\tPasted";
    for text in [
        "Plant".to_owned(),
        block.to_owned(),
        header.to_owned(),
        format!("{header}\n{block}\nnote"),
        format!("{header}\n{block}\n{block}"),
        format!("{header}\n{}", block.replace("90", "NaN")),
        format!("{header}\n{}", block.replace("Right", "Aside")),
        format!("{header}\n{block}\nwire\t1\tout\t2\tin\tfalse\t\t"),
        format!("{header}\n{block}\nwire\t1\tin\t1\tout\tfalse\t\t"),
    ] {
        send(&mut h, Input::Paste(text.clone()));
        assert_eq!(h.state().model, original, "{text}");
    }
    // No undo step either.
    undo(&mut h);
    assert_eq!(h.state().model, original);
    send(&mut h, Input::Paste(format!("{header}\n{block}")));
    // The pointer is too close to the plant: the block gets the free place above.
    let rect = |name| {
        let elements = &h.state().model.elements;
        elements.iter().find(|e| e.name == name).unwrap().rect
    };
    let (pasted, plant) = (rect("Pasted"), rect("Plant"));
    let gap = plant.min().y - pasted.max().y;
    assert!((19.0..=41.0).contains(&gap), "{gap}");
    let aside = pasted.center().x - plant.center().x;
    assert!(aside.abs() <= 20.0, "{aside}");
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

/// Opens the context menu of a block and clicks an entry of a submenu.
fn click_submenu(h: &mut Harness<'_, App>, block: &str, menu: &str, entry: &str) {
    h.get_by_label(block).click_secondary();
    h.run();
    h.get_by_label_contains(menu).click();
    h.run();
    h.get_by_label(entry).click();
    h.run();
}

#[test]
fn arranged_blocks_drop_obsolete_bends_in_one_undo_step() {
    let mut h = harness(Theme::Light);
    // The user led the wire of the reset to the left, above the integrator.
    let bends = vec![Point::new(420.0, 60.0), Point::new(380.0, 60.0)];
    let app = h.state_mut();
    app.model.set_bends(RESET_WIRE, bends);
    app.state.selection = Selection::new([RESET, 5, 6], []);
    let original = app.model.clone();
    h.run();

    click_submenu(&mut h, "Reset", "Align", "Bottom");
    let model = &h.state().model;
    let bottom = |id| model.element(id).unwrap().rect.max().y;
    assert_eq!([RESET, 5, 6].map(bottom), [255.0; 3]);
    assert!(!model.has_bends(RESET_WIRE));
    let aligned = model.clone();

    // Aligned blocks give no undo step.
    click_submenu(&mut h, "Reset", "Align", "Bottom");
    assert_eq!(h.state().model, aligned);
    h.get_by_label("Undo").click();
    h.run();
    assert_eq!(h.state().model, original);

    click_submenu(&mut h, "Reset", "Distribute", "Vertically");
    let model = &h.state().model;
    let rect = |id| model.element(id).unwrap().rect;
    let gap = |above, below| rect(below).min().y - rect(above).max().y;
    assert_eq!(gap(RESET, 5), gap(5, 6));
    assert_ne!(*model, original);
    h.get_by_label("Undo").click();
    h.run();
    assert_eq!(h.state().model, original);
}

#[test]
fn context_menu_works_with_keys() {
    let mut h = harness(Theme::Light);
    h.state_mut().focusable = true;
    h.get_by_label("Gain").click();
    h.run();
    h.key_press_modifiers(Modifiers::SHIFT, Key::F10);
    h.run();
    assert!(h.query_by_label("Parameters").is_some());
    let model = h.state().model.clone();
    // The arrow goes to the menu and not to the block.
    h.key_press(Key::ArrowDown);
    h.run();
    assert_eq!(h.state().model, model);
    assert!(h.get_by_label("Parameters").is_focused());
    h.key_press(Key::Escape);
    h.run();
    assert!(h.query_by_label("Parameters").is_none());
    // The diagram has the focus again.
    h.key_press(Key::ArrowDown);
    h.run();
    assert_ne!(h.state().model, model);
    assert_eq!(h.state().opened, None);
    h.key_press(Key::Enter);
    h.run();
    assert!(h.state().opened.is_some());
}
