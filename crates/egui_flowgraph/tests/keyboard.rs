//! Keyboard focus: order of the blocks, movement by keys, and the context menu.

mod common;

use egui_flowgraph::egui::{
    self, Event as Input, Key, Modifiers, PointerButton, Popup, PopupAnchor, Pos2, SetOpenCommand,
    Ui, vec2,
};
use egui_flowgraph::geom::{
    self, Block, BlockOf, CanConnect, Diagram, Endpoint, Hit, Orientation, Point, Port, PortRefOf,
    Rect, Route, Wire, WireOf,
};
use egui_flowgraph::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use common::{begin_drag, button, click};

type Id = &'static str;

/// Blocks of 60 by 40, each with one input and one output.
struct Model {
    blocks: Vec<(Id, Point)>,
    wires: Vec<(Id, Id)>,
}

impl Diagram for Model {
    type BlockId = Id;
    type PortId = u8;
    type WireId = usize;
    type PortType = ();

    fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
        self.blocks.iter().map(|&(id, corner)| {
            let ports = [
                Port::input(0, "in", 0.5, ()),
                Port::output(1, "out", 0.5, ()),
            ];
            let rect = Rect::from_min_size(corner, geom::Vec2::new(60.0, 40.0));
            Block::new(id, id, rect, Orientation::Right, ports)
        })
    }

    fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
        self.wires.iter().enumerate().map(|(i, &(source, target))| {
            let ends = (Endpoint::new(source, 1), Endpoint::new(target, 0));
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

/// Popup that the window shows beside the diagram.
#[derive(Clone, Copy, PartialEq)]
enum Extra {
    None,
    /// The memory of egui holds whether it is open, as for menus.
    MemoryPopup,
    /// The application holds whether it is open.
    BoolPopup,
    Tooltip,
}

/// Window with a button "Before", the diagram, and a text field below it.
struct App {
    model: Model,
    state: FlowgraphState<Id, u8, usize>,
    focusable: bool,
    grid: Option<f32>,
    enabled: bool,
    extra: Extra,
    request_focus: bool,
    text: String,
    transform: Option<Transform>,
    events: Vec<EventOf<Model>>,
    /// Keys that the widget left in the input.
    left: Vec<Key>,
    has_focus: bool,
    field: Option<egui::Id>,
}

impl App {
    fn new(blocks: Vec<(Id, Point)>) -> Self {
        Self {
            model: Model {
                blocks,
                wires: vec![],
            },
            state: FlowgraphState::default(),
            focusable: true,
            grid: Some(20.0),
            enabled: true,
            extra: Extra::None,
            request_focus: false,
            text: String::new(),
            transform: None,
            events: vec![],
            left: vec![],
            has_focus: false,
            field: None,
        }
    }

    /// A, B and C in a row of 120, wired in a chain.
    fn row() -> Self {
        let block = |(i, id)| (id, Point::new(i as f32 * 120.0, 0.0));
        let blocks = ["A", "B", "C"].into_iter().enumerate();
        let mut app = Self::new(blocks.map(block).collect());
        app.model.wires = vec![("A", "B"), ("B", "C")];
        app
    }

    fn ui(&mut self, ui: &mut Ui) {
        let _ = ui.button("Before");
        let mut widget = Flowgraph::new(&self.model, &mut self.state)
            .grid(self.grid)
            .size(vec2(600.0, 300.0));
        // The default applies otherwise.
        if self.focusable {
            widget = widget.focusable(true);
        }
        let enabled = self.enabled;
        let output = ui.add_enabled_ui(enabled, |ui| widget.show(ui)).inner;
        self.left.extend(ui.input(|i| {
            let keys = i.events.iter().filter_map(|event| match event {
                Input::Key {
                    key, pressed: true, ..
                } => Some(*key),
                _ => None,
            });
            keys.collect::<Vec<_>>()
        }));
        for event in output.events {
            if let Event::Move { blocks, offset, .. } = &event {
                let moved = self.model.blocks.iter_mut();
                moved
                    .filter(|(id, _)| blocks.contains(id))
                    .for_each(|(_, corner)| *corner = *corner + *offset);
            }
            self.events.push(event);
        }
        self.transform = Some(output.transform);
        if std::mem::take(&mut self.request_focus) {
            output.response.request_focus();
            ui.ctx().request_repaint();
        }
        self.has_focus = output.response.has_focus();

        let id = egui::Id::unique("extra");
        let position = PopupAnchor::Position(Pos2::new(700.0, 100.0));
        let popup = Popup::new(id, ui.ctx().clone(), position, ui.layer_id());
        let mut open = true;
        match self.extra {
            Extra::None => None,
            Extra::MemoryPopup => popup
                .open_memory(Some(SetOpenCommand::Bool(true)))
                .show(|ui| ui.label("Popup")),
            Extra::BoolPopup => popup.open_bool(&mut open).show(|ui| ui.label("Popup")),
            Extra::Tooltip => popup
                .kind(egui::PopupKind::Tooltip)
                .show(|ui| ui.label("Popup")),
        };
        let label = ui.label("Field");
        let field = ui.text_edit_singleline(&mut self.text);
        self.field = Some(field.labelled_by(label.id).id);
    }

    fn selected(&self) -> Vec<Id> {
        let mut blocks: Vec<_> = self.state.selection.blocks().copied().collect();
        blocks.sort_unstable();
        blocks
    }

    fn view(&self) -> View {
        match self.state.viewport {
            Viewport::View(view) => view,
            Viewport::Fit => panic!("the widget was shown"),
        }
    }

    fn screen(&self, x: f32, y: f32) -> Pos2 {
        self.transform.unwrap().to_screen(Point::new(x, y))
    }

    fn moves(&self) -> Vec<geom::Vec2> {
        let events = self.events.iter();
        let offsets = events.filter_map(|event| match event {
            Event::Move { offset, .. } => Some(*offset),
            _ => None,
        });
        offsets.collect()
    }
}

type Window = Harness<'static, App>;

fn harness(app: App) -> Window {
    let mut h = Harness::builder()
        .with_size(vec2(900.0, 500.0))
        .build_ui_state(|ui, app: &mut App| app.ui(ui), app);
    h.run();
    h
}

/// Shows the application with the focus on the diagram and without events.
fn focused(app: App) -> Window {
    let mut h = harness(app);
    h.state_mut().request_focus = true;
    h.run();
    assert!(h.state().has_focus);
    assert!(h.state().events.is_empty());
    h
}

fn press(h: &mut Window, key: Key) {
    press_with(h, Modifiers::NONE, key);
}

fn press_with(h: &mut Window, modifiers: Modifiers, key: Key) {
    h.key_press_modifiers(modifiers, key);
    h.run();
}

fn key_event(h: &mut Window, key: Key, pressed: bool) {
    h.event(Input::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

fn select(h: &mut Window, blocks: &[Id], wires: &[usize]) {
    let selection = Selection::new(blocks.iter().copied(), wires.iter().copied());
    h.state_mut().state.selection = selection;
    h.run();
}

fn field_has_focus(h: &Window) -> bool {
    let field = h.state().field;
    h.ctx.memory(|memory| memory.focused()) == field
}

fn offset(x: f32, y: f32) -> geom::Vec2 {
    geom::Vec2::new(x, y)
}

#[test]
fn tab_goes_through_the_blocks_and_leaves_at_the_end() {
    let mut h = harness(App::row());
    press(&mut h, Key::Tab);
    assert!(!h.state().has_focus);
    press(&mut h, Key::Tab);
    assert!(h.state().has_focus);
    assert!(h.state().selected().is_empty());
    for id in ["A", "B", "C"] {
        press(&mut h, Key::Tab);
        assert_eq!(h.state().selected(), [id]);
        assert!(h.state().has_focus);
    }
    assert_eq!(h.state().events, vec![Event::SelectionChanged; 3]);
    press(&mut h, Key::Tab);
    assert!(!h.state().has_focus);
    // The buttons of the view panel follow, and then the field.
    for _ in 0..3 {
        press(&mut h, Key::Tab);
    }
    assert!(field_has_focus(&h));
    assert_eq!(h.state().selected(), ["C"]);
    assert_eq!(h.state().events.len(), 3);
}

#[test]
fn shift_tab_goes_back_and_leaves_at_the_start() {
    let mut h = harness(App::row());
    let field = h.state().field.unwrap();
    h.ctx.memory_mut(|memory| memory.request_focus(field));
    h.run();
    for _ in 0..4 {
        assert!(!h.state().has_focus);
        press_with(&mut h, Modifiers::SHIFT, Key::Tab);
    }
    assert!(h.state().has_focus);
    assert!(h.state().selected().is_empty());
    for id in ["C", "B", "A"] {
        press_with(&mut h, Modifiers::SHIFT, Key::Tab);
        assert_eq!(h.state().selected(), [id]);
        assert!(h.state().has_focus);
    }
    press_with(&mut h, Modifiers::SHIFT, Key::Tab);
    assert!(!h.state().has_focus);
    assert!(h.get_by_label("Before").is_focused());
}

#[test]
fn arrival_by_tab_keeps_the_selection() {
    let mut h = harness(App::row());
    select(&mut h, &["B"], &[]);
    press(&mut h, Key::Tab);
    press(&mut h, Key::Tab);
    assert_eq!(h.state().selected(), ["B"]);
    press(&mut h, Key::Tab);
    assert_eq!(h.state().selected(), ["A"]);

    // Back out before the first block.
    let mut h = harness(App::row());
    press(&mut h, Key::Tab);
    press(&mut h, Key::Tab);
    press_with(&mut h, Modifiers::SHIFT, Key::Tab);
    assert!(h.get_by_label("Before").is_focused());
    assert!(h.state().events.is_empty());
}

#[test]
fn order_follows_the_corners_and_then_the_drawing() {
    let at = Point::new;
    let mut h = focused(App::new(vec![
        ("right", at(200.0, -100.0)),
        ("below", at(0.0, 100.0)),
        ("tie 1", at(100.0, 0.0)),
        ("above", at(-0.0, 0.0)),
        ("tie 2", at(100.0, -0.0)),
    ]));
    for id in ["above", "below", "tie 1", "tie 2", "right"] {
        press(&mut h, Key::Tab);
        assert_eq!(h.state().selected(), [id]);
    }
}

#[test]
fn order_goes_on_from_the_selection() {
    let mut h = focused(App::row());
    select(&mut h, &["A", "B"], &[0]);
    press(&mut h, Key::Tab);
    assert_eq!(h.state().selected(), ["C"]);
    assert_eq!(h.state().state.selection.wires().len(), 0);
    select(&mut h, &["B", "C"], &[]);
    press_with(&mut h, Modifiers::SHIFT, Key::Tab);
    assert_eq!(h.state().selected(), ["A"]);
    // Without a selected block, Shift+Tab starts at the end.
    select(&mut h, &[], &[]);
    press_with(&mut h, Modifiers::SHIFT, Key::Tab);
    assert_eq!(h.state().selected(), ["C"]);
}

#[test]
fn empty_diagram_lets_the_focus_pass() {
    let mut h = focused(App::new(vec![]));
    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::Tab);
    assert!(!h.state().has_focus);
    assert!(h.state().events.is_empty());
}

#[test]
fn press_on_the_canvas_takes_the_focus() {
    for which in [
        PointerButton::Primary,
        PointerButton::Middle,
        PointerButton::Secondary,
    ] {
        let mut h = harness(App::row());
        let on_b = h.state().screen(150.0, 20.0);
        h.hover_at(on_b);
        button(&mut h, on_b, which, true);
        assert!(h.state().has_focus);
        button(&mut h, on_b, which, false);
        h.run();
        assert!(h.state().has_focus);
    }
    // The order goes on from a clicked block, also after the Tab key.
    let mut h = harness(App::row());
    press(&mut h, Key::Tab);
    press(&mut h, Key::Tab);
    let on_b = h.state().screen(150.0, 20.0);
    click(&mut h, on_b);
    press(&mut h, Key::Tab);
    assert_eq!(h.state().selected(), ["C"]);
}

#[test]
fn tap_within_one_frame_takes_the_focus() {
    for which in [
        PointerButton::Primary,
        PointerButton::Middle,
        PointerButton::Secondary,
    ] {
        let mut h = harness(App::row());
        let tap = |h: &mut Window, pos: Pos2| {
            h.hover_at(pos);
            h.run();
            // `Harness::event` gives every event a frame of its own.
            let tap = [true, false].map(|pressed| Input::PointerButton {
                pos,
                button: which,
                pressed,
                modifiers: Modifiers::NONE,
            });
            h.input_mut().events.extend(tap);
            h.run();
        };
        let beside = h.get_by_label("Before").rect().center();
        tap(&mut h, beside);
        assert!(!h.state().has_focus, "{which:?}");
        let on_b = h.state().screen(150.0, 20.0);
        tap(&mut h, on_b);
        assert!(h.state().has_focus, "{which:?}");
    }
}

#[test]
fn view_follows_the_selected_block() {
    let far = Point::new(3000.0, 1000.0);
    let mut h = focused(App::new(vec![("near", Point::default()), ("far", far)]));
    let view = View::new(Point::new(30.0, 20.0), 1.5);
    h.state_mut().state.viewport = Viewport::View(view);
    h.run();
    press(&mut h, Key::Tab);
    assert_eq!(h.state().view(), view);
    press(&mut h, Key::Tab);
    assert_eq!(h.state().view().zoom(), 1.5);
    let block = h.get_by_label("far").rect();
    let widget = egui::Rect::from_center_size(
        h.state()
            .screen(h.state().view().center().x, h.state().view().center().y),
        vec2(600.0, 300.0),
    );
    assert!(widget.contains_rect(block), "{block:?} {widget:?}");
}

#[test]
fn tap_of_an_arrow_moves_by_one_step() {
    let mut h = focused(App::row());
    select(&mut h, &["A", "B"], &[]);
    press(&mut h, Key::ArrowDown);
    let [Event::Move { blocks, offset, .. }] = &h.state().events[..] else {
        panic!("{:?}", h.state().events);
    };
    assert_eq!(*blocks, ["A", "B"]);
    assert_eq!(*offset, geom::Vec2::new(0.0, 20.0));
    assert!(h.state().has_focus);
}

#[test]
fn step_keeps_the_distance_to_the_grid() {
    // A block near another one, which a drag would align with.
    let blocks = vec![("A", Point::new(3.0, 7.0)), ("B", Point::new(24.0, 100.0))];
    for (grid, step) in [
        (Some(20.0), 20.0),
        (Some(8.0), 8.0),
        (None, 20.0),
        (Some(0.0), 20.0),
    ] {
        let mut app = App::new(blocks.clone());
        app.grid = grid;
        let mut h = focused(app);
        select(&mut h, &["A"], &[]);
        press(&mut h, Key::ArrowRight);
        assert_eq!(h.state().moves(), [offset(step, 0.0)]);
        press(&mut h, Key::ArrowUp);
        assert_eq!(
            h.state().model.blocks[0].1,
            Point::new(3.0 + step, 7.0 - step)
        );
    }
}

#[test]
fn held_arrow_gives_one_event() {
    let mut h = focused(App::row());
    select(&mut h, &["B"], &[]);
    let before = h.get_by_label("B").rect();
    for _ in 0..4 {
        key_event(&mut h, Key::ArrowDown, true);
    }
    // The preview moves, and the model stays.
    let moved = h.get_by_label("B").rect();
    assert_eq!(moved.min, before.min + vec2(0.0, 80.0));
    assert!(h.state().events.is_empty());
    // Another key continues the same movement.
    key_event(&mut h, Key::ArrowLeft, true);
    key_event(&mut h, Key::ArrowDown, false);
    assert!(h.state().events.is_empty());
    key_event(&mut h, Key::ArrowLeft, false);
    h.run();
    assert_eq!(h.state().events.len(), 1);
    assert_eq!(h.state().moves(), [offset(-20.0, 80.0)]);
    let settled = h.get_by_label("B").rect();
    assert_eq!(settled.min, before.min + vec2(-20.0, 80.0));
}

#[test]
fn movement_back_to_the_start_gives_no_event() {
    let mut h = focused(App::row());
    select(&mut h, &["B"], &[]);
    key_event(&mut h, Key::ArrowRight, true);
    key_event(&mut h, Key::ArrowLeft, true);
    key_event(&mut h, Key::ArrowRight, false);
    key_event(&mut h, Key::ArrowLeft, false);
    h.run();
    assert!(h.state().events.is_empty());
}

#[test]
fn escape_cancels_the_movement_and_keeps_the_focus() {
    let mut h = focused(App::row());
    select(&mut h, &["B"], &[]);
    let before = h.get_by_label("B").rect();
    key_event(&mut h, Key::ArrowDown, true);
    key_event(&mut h, Key::ArrowDown, true);
    key_event(&mut h, Key::Escape, true);
    key_event(&mut h, Key::Escape, false);
    assert!(h.state().has_focus);
    assert_eq!(h.get_by_label("B").rect(), before);
    // The key is still held.
    key_event(&mut h, Key::ArrowDown, true);
    key_event(&mut h, Key::ArrowDown, false);
    h.run();
    assert!(h.state().events.is_empty());
    assert_eq!(h.get_by_label("B").rect(), before);

    press(&mut h, Key::Escape);
    assert!(!h.state().has_focus);
}

#[test]
fn escape_during_a_pointer_drag_keeps_the_focus() {
    let mut h = harness(App::row());
    let on_b = h.state().screen(150.0, 20.0);
    begin_drag(&mut h, PointerButton::Primary, on_b, vec2(0.0, 60.0));
    // Neither key ends the drag or moves the focus.
    key_event(&mut h, Key::Tab, true);
    key_event(&mut h, Key::ArrowDown, true);
    key_event(&mut h, Key::ArrowDown, false);
    assert!(h.state().has_focus);
    assert_eq!(h.state().selected(), ["B"]);
    key_event(&mut h, Key::Escape, true);
    let end = on_b + vec2(0.0, 60.0);
    button(&mut h, end, PointerButton::Primary, false);
    h.run();
    assert!(h.state().has_focus);
    assert!(h.state().events.is_empty());
}

#[test]
fn lost_focus_cancels_the_movement() {
    let mut h = focused(App::row());
    select(&mut h, &["B"], &[]);
    key_event(&mut h, Key::ArrowDown, true);
    let field = h.state().field.unwrap();
    h.ctx.memory_mut(|memory| memory.request_focus(field));
    h.step();
    key_event(&mut h, Key::ArrowDown, false);
    h.run();
    assert!(h.state().events.is_empty());
}

#[test]
fn window_without_focus_ends_the_movement() {
    let mut h = focused(App::row());
    select(&mut h, &["B"], &[]);
    key_event(&mut h, Key::ArrowDown, true);
    h.event(Input::WindowFocused(false));
    h.run();
    assert_eq!(h.state().moves(), [offset(0.0, 20.0)]);
}

#[test]
fn view_follows_a_movement() {
    let mut h = focused(App::row());
    select(&mut h, &["B"], &[]);
    for _ in 0..30 {
        key_event(&mut h, Key::ArrowDown, true);
    }
    let block = h.get_by_label("B").rect();
    let center = h.state().view().center();
    let widget = h.state().screen(center.x, center.y);
    assert!((block.center().y - widget.y).abs() < 150.0);
    assert_eq!(h.state().view().zoom(), 1.0);
    key_event(&mut h, Key::Escape, true);
    let block = h.get_by_label("B").rect();
    let center = h.state().view().center();
    let widget = h.state().screen(center.x, center.y);
    assert!((block.center().y - widget.y).abs() < 150.0);
}

#[test]
fn arrows_move_the_view_without_a_selected_block() {
    for wires in [&[][..], &[0]] {
        let mut h = focused(App::row());
        select(&mut h, &[], wires);
        let before = h.state().view();
        press(&mut h, Key::ArrowRight);
        press(&mut h, Key::ArrowRight);
        press(&mut h, Key::ArrowUp);
        assert_eq!(h.state().view(), before.panned(vec2(-80.0, 40.0)));
        assert!(h.state().events.is_empty());
        assert!(h.state().has_focus);
    }
}

#[test]
fn other_keys_stay_in_the_input() {
    let mut h = focused(App::row());
    select(&mut h, &["B"], &[]);
    let keys = [
        (Modifiers::NONE, Key::Enter),
        (Modifiers::NONE, Key::F2),
        (Modifiers::NONE, Key::F6),
        (Modifiers::NONE, Key::F10),
        (Modifiers::NONE, Key::Home),
        (Modifiers::COMMAND, Key::A),
        (Modifiers::COMMAND, Key::Z),
        (Modifiers::CTRL, Key::Tab),
        (Modifiers::ALT, Key::ArrowLeft),
        (Modifiers::ALT, Key::ArrowDown),
        (Modifiers::SHIFT, Key::ArrowUp),
    ];
    for (modifiers, key) in keys {
        press_with(&mut h, modifiers, key);
    }
    assert_eq!(h.state().left, keys.map(|(_, key)| key));
    assert!(h.state().events.is_empty());
    assert_eq!(h.state().selected(), ["B"]);
    assert!(h.state().has_focus);

    // The widget uses these.
    h.state_mut().left.clear();
    press(&mut h, Key::ArrowUp);
    press(&mut h, Key::Tab);
    press_with(&mut h, Modifiers::SHIFT, Key::F10);
    assert!(h.state().left.is_empty());
}

#[test]
fn context_menu_is_for_the_selection() {
    let menu = |blocks: &[Id], wires: &[usize], modifiers, key| {
        let mut h = focused(App::row());
        select(&mut h, blocks, wires);
        press_with(&mut h, modifiers, key);
        // The selection stays, unlike at a right-click.
        assert_eq!(h.state().selected(), blocks);
        assert_eq!(h.state().state.selection.wires().len(), wires.len());
        let center = h.state().view().center();
        let events = &mut h.state_mut().events;
        assert_eq!(events.len(), 1);
        match events.remove(0) {
            Event::ContextMenu { target, position } => (target, position, center),
            event => panic!("{event:?}"),
        }
    };
    let by_f10 = |blocks: &[Id], wires: &[usize]| menu(blocks, wires, Modifiers::SHIFT, Key::F10);

    let (target, position, _) = by_f10(&["B"], &[]);
    assert_eq!(target, Some(Hit::Block("B")));
    assert_eq!(position, Point::new(150.0, 20.0));
    let (target, ..) = by_f10(&["B", "C"], &[0]);
    assert_eq!(target, Some(Hit::Block("B")));
    let (target, position, _) = by_f10(&[], &[1]);
    assert!(matches!(target, Some(Hit::Wire { wire: 1, .. })));
    assert_eq!(position, Point::new(210.0, 20.0));
    let (target, position, center) = by_f10(&[], &[]);
    assert_eq!((target, position), (None, center));
    let (target, ..) = menu(&["A"], &[], Modifiers::NONE, Key::Menu);
    assert_eq!(target, Some(Hit::Block("A")));
}

#[test]
fn context_menu_brings_the_item_into_view() {
    let mut h = focused(App::row());
    select(&mut h, &["B"], &[]);
    let away = View::new(Point::new(5000.0, 0.0), 1.0);
    h.state_mut().state.viewport = Viewport::View(away);
    h.run();
    press_with(&mut h, Modifiers::SHIFT, Key::F10);
    let center = h.state().view().center();
    assert!((center.x - 150.0).abs() < 300.0, "{center:?}");
}

#[test]
fn editing_keys_act_without_the_pointer() {
    let mut h = focused(App::row());
    select(&mut h, &["B"], &[]);
    // The pointer is outside the widget.
    h.hover_at(Pos2::new(800.0, 450.0));
    press(&mut h, Key::R);
    press(&mut h, Key::Delete);
    h.event(Input::Paste("text".to_owned()));
    h.run();
    let center = h.state().view().center();
    assert_eq!(
        h.state().events,
        [
            Event::Rotate { blocks: vec!["B"] },
            Event::Delete {
                blocks: vec!["B"],
                wires: vec![]
            },
            Event::Paste {
                text: "text".to_owned(),
                position: center
            },
        ]
    );

    // Over the canvas, the pointer gives the position.
    let at = h.state().screen(40.0, 90.0);
    h.hover_at(at);
    h.event(Input::Paste("text".to_owned()));
    h.run();
    let Some(Event::Paste { position, .. }) = h.state().events.last() else {
        panic!("{:?}", h.state().events);
    };
    assert!((position.x - 40.0).abs() < 0.1 && (position.y - 90.0).abs() < 0.1);
}

/// Presses every key that the widget knows.
fn press_all(h: &mut Window) {
    for key in [
        Key::R,
        Key::F,
        Key::ArrowDown,
        Key::ArrowLeft,
        Key::Menu,
        Key::Delete,
    ] {
        press(h, key);
    }
    press_with(h, Modifiers::SHIFT, Key::F10);
    press_with(h, Modifiers::COMMAND, Key::D);
    h.event(Input::Copy);
    h.event(Input::Paste("text".to_owned()));
    h.run();
}

#[test]
fn no_key_acts_while_a_text_field_has_the_focus() {
    let mut h = harness(App::row());
    select(&mut h, &["B"], &[]);
    let on_b = h.state().screen(150.0, 20.0);
    h.hover_at(on_b);
    let field = h.state().field.unwrap();
    h.ctx.memory_mut(|memory| memory.request_focus(field));
    h.run();
    let view = h.state().view();
    press_all(&mut h);
    assert!(field_has_focus(&h));
    assert!(h.state().events.is_empty(), "{:?}", h.state().events);
    assert_eq!(h.state().view(), view);
    assert_eq!(h.state().selected(), ["B"]);
}

#[test]
fn popup_in_the_memory_of_egui_takes_the_keys() {
    let mut app = App::row();
    app.extra = Extra::MemoryPopup;
    let mut h = harness(app);
    h.state_mut().request_focus = true;
    h.run();
    assert!(h.state().has_focus);
    select(&mut h, &["B"], &[]);
    press_all(&mut h);
    assert!(h.state().events.is_empty(), "{:?}", h.state().events);
}

#[test]
fn other_popups_leave_the_keys_to_the_diagram() {
    for extra in [Extra::BoolPopup, Extra::Tooltip] {
        let mut app = App::row();
        app.extra = extra;
        let mut h = focused(app);
        assert!(h.query_by_label("Popup").is_some());
        press(&mut h, Key::Tab);
        assert_eq!(h.state().selected(), ["A"]);
        press(&mut h, Key::ArrowDown);
        press(&mut h, Key::R);
        assert_eq!(h.state().events.len(), 3, "{:?}", h.state().events);
    }
}

#[test]
fn disabled_widget_takes_no_focus() {
    let mut app = App::row();
    app.enabled = false;
    let mut h = harness(app);
    press(&mut h, Key::Tab);
    press(&mut h, Key::Tab);
    assert!(!h.state().has_focus);
    assert!(field_has_focus(&h));

    let mut h = focused(App::row());
    h.state_mut().enabled = false;
    press(&mut h, Key::Tab);
    assert!(h.state().events.is_empty());
    assert!(!h.state().has_focus);
}

#[test]
fn keys_act_on_the_widget_with_the_focus_only() {
    struct Two([App; 2]);
    let mut apps = [App::row(), App::row()];
    for app in &mut apps {
        app.state.selection = Selection::new(["A"], []);
    }
    apps[1].request_focus = true;
    let mut h = Harness::builder()
        .with_size(vec2(1300.0, 500.0))
        .build_ui_state(
            |ui, two: &mut Two| {
                ui.columns(2, |uis| {
                    let columns = uis.iter_mut().zip(&mut two.0);
                    columns.for_each(|(ui, app)| app.ui(ui));
                });
            },
            Two(apps),
        );
    h.run();
    assert!(h.state().0[1].has_focus);
    // The pointer is over the other widget.
    let over_first = h.state().0[0].screen(150.0, 100.0);
    h.hover_at(over_first);
    for key in [Key::ArrowDown, Key::R, Key::Tab] {
        h.key_press(key);
        h.run();
    }
    assert!(h.state().0[0].events.is_empty());
    assert_eq!(h.state().0[1].events.len(), 3);
    assert_eq!(h.state().0[1].selected(), ["B"]);
}

#[test]
fn nothing_changes_with_the_setting_off() {
    let mut app = App::row();
    app.focusable = false;
    let mut h = harness(app);
    select(&mut h, &["B"], &[]);
    let view = h.state().view();
    // The focus goes past the canvas to the buttons of the panel.
    for _ in 0..4 {
        press(&mut h, Key::Tab);
        assert!(!h.state().has_focus);
    }
    press(&mut h, Key::Tab);
    assert!(field_has_focus(&h));
    press(&mut h, Key::Escape);
    assert_eq!(h.state().selected(), ["B"]);

    // Neither a press nor a request gives the focus.
    let on_b = h.state().screen(150.0, 20.0);
    click(&mut h, on_b);
    h.state_mut().request_focus = true;
    h.run();
    assert!(!h.state().has_focus);

    h.state_mut().left.clear();
    h.ctx.memory_mut(egui::Memory::stop_text_input);
    let keys = [
        (Modifiers::NONE, Key::ArrowDown),
        (Modifiers::NONE, Key::ArrowLeft),
        (Modifiers::NONE, Key::Menu),
        (Modifiers::SHIFT, Key::F10),
        (Modifiers::NONE, Key::Escape),
        (Modifiers::NONE, Key::Tab),
    ];
    for (modifiers, key) in keys {
        press_with(&mut h, modifiers, key);
    }
    assert_eq!(h.state().left, keys.map(|(_, key)| key));
    assert!(h.state().events.is_empty(), "{:?}", h.state().events);
    assert_eq!(h.state().view(), view);
}

#[test]
fn hover_rule_stays_without_a_focus() {
    let mut h = harness(App::row());
    select(&mut h, &["B"], &[]);
    let on_canvas = h.state().screen(150.0, 100.0);
    h.hover_at(on_canvas);
    press(&mut h, Key::R);
    assert_eq!(h.state().events, [Event::Rotate { blocks: vec!["B"] }]);
    // Arrows need the focus.
    press(&mut h, Key::ArrowDown);
    assert_eq!(h.state().events.len(), 1);
}
