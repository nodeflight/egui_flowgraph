//! Window with the diagram, a toolbar and the parameters of an opened block.

mod history;
pub mod model;
mod symbols;

use egui_flowgraph::geom::{DEFAULT_STUB, Endpoint, Hit, Scene};
use egui_flowgraph::{Action, Event, Flowgraph, FlowgraphState, Viewport, egui};

use history::{Change, History};
use model::{BlockId, ControlLoop, Kind, PortId, WireId};
use symbols::Symbols;

/// The application owns the model and the state of the widget.
pub struct App {
    pub model: ControlLoop,
    pub state: FlowgraphState<BlockId, PortId, WireId>,
    history: History,
    /// Block whose parameters are shown.
    pub opened: Option<BlockId>,
    /// Item for which the context menu was opened.
    menu_target: Option<Hit<BlockId, PortId, WireId>>,
}

impl Default for App {
    fn default() -> Self {
        Self {
            model: ControlLoop::example(),
            state: FlowgraphState::default(),
            history: History::default(),
            opened: None,
            menu_target: None,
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
            .show(ui);
        for event in output.events {
            self.apply(event);
        }
        output.response.context_menu(|ui| self.context_menu(ui));
    }

    /// Turns an action of the user into a change of the application. Each change
    /// of the model is one undo step.
    fn apply(&mut self, event: Event<BlockId, PortId, WireId>) {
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

    /// Changes the orientation of blocks, and removes the bends that this makes
    /// obsolete.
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
        if ui.ctx().egui_wants_keyboard_input() {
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
            ("Delete", Action::Delete),
        ] {
            let event = action.event(&self.state.selection);
            let button = ui.add_enabled(event.is_some(), egui::Button::new(label));
            if button.clicked()
                && let Some(event) = event
            {
                self.apply(event);
            }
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
            }
            Some(Hit::Wire { wire, .. }) => {
                let mut delayed = self.model.is_delayed(wire);
                if ui.checkbox(&mut delayed, "Delay by one step").clicked() {
                    self.change(|model| model.toggle_delay(wire));
                }
                let has_bends = self.model.has_bends(wire);
                let button = egui::Button::new("Route automatically");
                if ui.add_enabled(has_bends, button).clicked() {
                    self.apply(Event::ClearRoute { wire });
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
