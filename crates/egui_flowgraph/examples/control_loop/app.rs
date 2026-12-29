//! Window with the diagram, a toolbar and the parameters of an opened block.

mod clipboard;
mod history;
pub mod model;
mod symbols;

use egui_flowgraph::geom::{
    Alignment, Axis, BlockMove, DEFAULT_STUB, Endpoint, Hit, Point, Rect, Scene, Vec2,
};
use egui_flowgraph::{Action, Event, Flowgraph, FlowgraphState, Selection, Viewport, egui};

use history::{Change, History};
use model::{BlockId, ControlLoop, Kind, PortId, WireId};
use symbols::Symbols;

/// Distance of the grid lines, the default of the widget.
const GRID: f32 = 20.0;

/// The application owns the model and the state of the widget.
pub struct App {
    pub model: ControlLoop,
    pub state: FlowgraphState<BlockId, PortId, WireId>,
    /// The diagram takes the keyboard focus.
    pub focusable: bool,
    history: History,
    /// Block whose parameters are shown.
    pub opened: Option<BlockId>,
    /// Item for which the context menu was opened.
    menu_target: Option<Hit<BlockId, PortId, WireId>>,
    /// Place of the context menu on the canvas.
    menu_position: Point,
}

impl Default for App {
    fn default() -> Self {
        Self {
            model: ControlLoop::example(),
            state: FlowgraphState::default(),
            focusable: false,
            history: History::default(),
            opened: None,
            menu_target: None,
            menu_position: Point::default(),
        }
    }
}

/// Adds a fallback for text with characters such as the superscript minus of
/// the delay badge, which the default proportional font lacks.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let family = fonts.families.entry(egui::FontFamily::Proportional);
    family.or_default().push("Hack".to_owned());
    ctx.set_fonts(fonts);
}

impl App {
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        self.shortcuts(ui);
        egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui));
        egui::CentralPanel::no_frame().show(ui, |ui| self.diagram(ui));
        self.parameters(ui);
    }

    fn diagram(&mut self, ui: &mut egui::Ui) {
        let symbols = Symbols { model: &self.model };
        let output = Flowgraph::new(&self.model, &mut self.state)
            .appearance(&symbols)
            .focusable(self.focusable)
            .show(ui);
        // egui opens a context menu at a right-click only. The event also comes by key.
        let mut menu = egui::Popup::context_menu(&output.response);
        let was_open = menu.is_open();
        for event in output.events {
            if let Event::ContextMenu { position, .. } = &event {
                self.menu_position = *position;
                menu = menu.open_memory(Some(egui::SetOpenCommand::Bool(true)));
            }
            self.apply(ui.ctx(), event);
        }
        let id = menu.get_id();
        let position = output.transform.to_screen(self.menu_position);
        menu.at_position(position).show(|ui| self.context_menu(ui));

        let closed = was_open && !egui::Popup::is_id_open(ui.ctx(), id);
        if closed && ui.memory(|memory| memory.focused().is_none()) {
            output.response.request_focus();
        }
        let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
        if enter && !was_open && output.response.has_focus() {
            let mut blocks = self.state.selection.blocks();
            if let (Some(&block), None) = (blocks.next(), blocks.next()) {
                self.opened = Some(block);
            }
        }
    }

    /// Turns an action of the user into a change of the application. Each change
    /// of the model is one undo step.
    fn apply(&mut self, ctx: &egui::Context, event: Event<BlockId, PortId, WireId>) {
        match event {
            // The state holds the selection, and the toolbar reads it there.
            Event::SelectionChanged => {}
            Event::Open { block } => self.opened = Some(block),
            Event::ContextMenu { target, .. } => self.menu_target = target,

            Event::Move {
                blocks,
                offset,
                routes,
            } => self.change(|model| {
                model.translate(&blocks, offset);
                model.set_routes(routes);
            }),
            Event::Resize {
                block,
                rect,
                routes,
            } => self.change(|model| {
                model.resize(block, rect);
                model.set_routes(routes);
            }),
            Event::Rotate { blocks } => self.turn(|model| model.rotate(&blocks)),
            Event::Flip { blocks } => self.turn(|model| model.flip(&blocks)),
            Event::Delete { blocks, wires } => self.change(|model| model.remove(&blocks, &wires)),

            Event::Copy { blocks, wires } => self.copy(ctx, &blocks, &wires),
            Event::Cut {
                blocks,
                wires,
                selected_wires,
            } => {
                self.copy(ctx, &blocks, &wires);
                self.change(|model| model.remove(&blocks, &selected_wires));
            }
            Event::Duplicate { blocks, wires } => {
                self.insert(self.model.part(&blocks, &wires), Vec2::new(GRID, GRID));
            }
            // Text of other programs is ignored.
            Event::Paste { text, position } => {
                if let Some(part) = clipboard::parse(&text) {
                    self.paste(part, position);
                }
            }

            Event::Connect { source, target } => self.change(|model| model.connect(source, target)),
            Event::Reconnect {
                wire,
                source,
                target,
            } => self.change(|model| model.reconnect(wire, source, target)),
            Event::Disconnect { wire } => self.change(|model| model.remove(&[], &[wire])),
            Event::SetRoute { wire, bends } => self.change(|model| model.set_bends(wire, bends)),
            Event::ClearRoute { wire } => self.change(|model| model.set_bends(wire, vec![])),
        }
    }

    /// Changes the model as one undo step.
    fn change<R>(&mut self, change: impl FnOnce(&mut ControlLoop) -> R) {
        self.history.record(Change::Command, self.model.clone());
        change(&mut self.model);
    }

    fn copy(&self, ctx: &egui::Context, blocks: &[BlockId], wires: &[WireId]) {
        ctx.copy_text(clipboard::text(&self.model.part(blocks, wires)));
    }

    /// Adds copied elements and links beside the existing ones, near `position`.
    fn paste(&mut self, part: ControlLoop, position: Point) {
        let rects: Vec<Rect> = part.elements.iter().map(|e| e.rect).collect();
        if !rects.is_empty() {
            let scene = Scene::new(&self.model);
            let offset = scene.free_offset(&rects, position, GRID, Some(GRID));
            self.insert(part, offset);
        }
    }

    /// Adds copied elements and links as one undo step, and selects the elements.
    fn insert(&mut self, part: ControlLoop, offset: Vec2) {
        self.history.record(Change::Command, self.model.clone());
        let blocks = self.model.insert(part, offset);
        self.state.selection = Selection::new(blocks, []);
    }

    /// Changes the orientation or position of blocks, and removes the bends that
    /// this makes obsolete.
    fn turn(&mut self, turn: impl FnOnce(&mut ControlLoop)) {
        let before = self.model.clone();
        self.change(|model| {
            turn(model);
            let routes = Scene::new(model).simplified_routes(&Scene::new(&before), DEFAULT_STUB);
            model.set_routes(routes);
        });
    }

    fn undo(&mut self) {
        self.history.undo(&mut self.model);
    }

    fn redo(&mut self) {
        self.history.redo(&mut self.model);
    }

    fn shortcuts(&mut self, ui: &egui::Ui) {
        // Text fields have their own undo.
        if ui.ctx().text_edit_focused() {
            return;
        }
        use egui::{Key, Modifiers};
        let pressed = |modifiers, key| ui.input_mut(|i| i.consume_key(modifiers, key));
        // The shortcut with more modifiers comes first, because the other one
        // ignores Shift.
        if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z)
            || pressed(Modifiers::COMMAND, Key::Y)
        {
            self.redo();
        } else if pressed(Modifiers::COMMAND, Key::Z) {
            self.undo();
        }
    }

    /// Shows buttons for the actions that also have keys.
    fn action_buttons(&mut self, ui: &mut egui::Ui) {
        for (label, action) in [
            ("Rotate", Action::Rotate),
            ("Flip", Action::Flip),
            ("Cut", Action::Cut),
            ("Copy", Action::Copy),
            ("Duplicate", Action::Duplicate),
            ("Delete", Action::Delete),
        ] {
            let event = action.event(&self.model, &self.state.selection);
            let button = ui.add_enabled(event.is_some(), egui::Button::new(label));
            if button.clicked()
                && let Some(event) = event
            {
                self.apply(ui.ctx(), event);
            }
        }
    }

    /// Shows submenus that arrange the selected blocks.
    fn arrange_menus(&mut self, ui: &mut egui::Ui) {
        let selected = self.state.selection.blocks().len();
        let mut moves = vec![];
        ui.add_enabled_ui(selected >= 2, |ui| {
            ui.menu_button("Align", |ui| {
                for (label, alignment) in [
                    ("Left", Alignment::Left),
                    ("Centre horizontally", Alignment::CenterX),
                    ("Right", Alignment::Right),
                    ("Top", Alignment::Top),
                    ("Centre vertically", Alignment::CenterY),
                    ("Bottom", Alignment::Bottom),
                ] {
                    if ui.button(label).clicked() {
                        let blocks = self.state.selection.blocks();
                        moves = Scene::new(&self.model).align(blocks, alignment);
                    }
                }
            });
        });
        ui.add_enabled_ui(selected >= 3, |ui| {
            ui.menu_button("Distribute", |ui| {
                for (label, axis) in [("Horizontally", Axis::X), ("Vertically", Axis::Y)] {
                    if ui.button(label).clicked() {
                        let blocks = self.state.selection.blocks();
                        moves = Scene::new(&self.model).distribute(blocks, axis);
                    }
                }
            });
        });
        // Blocks that are in place already give no undo step.
        if !moves.is_empty() {
            self.turn(|model| {
                for BlockMove { block, offset } in moves {
                    model.translate(&[block], offset);
                }
            });
        }
    }

    fn context_menu(&mut self, ui: &mut egui::Ui) {
        match self.menu_target {
            Some(
                Hit::Block(block)
                | Hit::Port(Endpoint { block, .. })
                | Hit::ResizeCorner { block, .. },
            ) => {
                if ui.button("Parameters").clicked() {
                    self.opened = Some(block);
                }
                ui.separator();
                self.action_buttons(ui);
                ui.separator();
                self.arrange_menus(ui);
            }
            Some(Hit::Wire { wire, .. }) => {
                let mut delayed = self.model.is_delayed(wire);
                if ui.checkbox(&mut delayed, "Delay by one step").clicked() {
                    self.change(|model| model.toggle_delay(wire));
                }
                let has_bends = self.model.has_bends(wire);
                let button = egui::Button::new("Route automatically");
                if ui.add_enabled(has_bends, button).clicked() {
                    self.apply(ui.ctx(), Event::ClearRoute { wire });
                }
                ui.separator();
                self.action_buttons(ui);
            }
            None => {
                if ui.button("Fit to window").clicked() {
                    self.state.viewport = Viewport::Fit;
                }
            }
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let undo = egui::Button::new("Undo");
            if ui.add_enabled(self.history.can_undo(), undo).clicked() {
                self.undo();
            }
            let redo = egui::Button::new("Redo");
            if ui.add_enabled(self.history.can_redo(), redo).clicked() {
                self.redo();
            }
            ui.separator();
            let selection = &self.state.selection;
            ui.label(format!(
                "Selected blocks: {}, wires: {}",
                selection.blocks().len(),
                selection.wires().len()
            ));
        });
    }

    fn parameters(&mut self, ui: &mut egui::Ui) {
        let Some(id) = self.opened else {
            return;
        };
        let before = self.model.clone();
        let Some(element) = self.model.element_mut(id) else {
            self.opened = None;
            return;
        };
        let mut open = true;
        let mut changed = false;
        egui::Window::new("Parameters")
            .open(&mut open)
            .resizable(false)
            .anchor(egui::Align2::LEFT_BOTTOM, [16.0, -16.0])
            .show(ui.ctx(), |ui| {
                egui::Grid::new("parameters").num_columns(2).show(ui, |ui| {
                    let label = ui.label("Name");
                    let field = ui
                        .text_edit_singleline(&mut element.name)
                        .labelled_by(label.id);
                    changed |= field.changed();
                    ui.end_row();
                    let (name, value) = match &mut element.kind {
                        Kind::Setpoint { value } => ("Value", value),
                        Kind::Gain { factor } => ("Factor", factor),
                        _ => return,
                    };
                    let label = ui.label(name);
                    let field = ui
                        .add(egui::DragValue::new(value).speed(0.1))
                        .labelled_by(label.id);
                    changed |= field.changed();
                    ui.end_row();
                });
            });
        if changed {
            self.history.record(Change::Parameters(id), before);
        }
        if !open {
            self.opened = None;
        }
    }
}
