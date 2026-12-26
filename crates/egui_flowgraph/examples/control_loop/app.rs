//! Window with the diagram, a toolbar and the parameters of an opened block.

pub mod model;
mod symbols;

use egui_flowgraph::geom::{Endpoint, Hit};
use egui_flowgraph::{Event, Flowgraph, FlowgraphState, Viewport, egui};

use model::{BlockId, ControlLoop, Kind, PortId, WireId};
use symbols::Symbols;

/// The application owns the model and the state of the widget.
pub struct App {
    pub model: ControlLoop,
    pub state: FlowgraphState<BlockId, WireId>,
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

    /// Turns an action of the user into a change of the application.
    fn apply(&mut self, event: Event<BlockId, PortId, WireId>) {
        match event {
            // The state holds the selection, and the toolbar reads it there.
            Event::SelectionChanged => {}
            Event::Open { block } => self.opened = Some(block),
            Event::ContextMenu { target, .. } => self.menu_target = target,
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
                if ui.button("Flip").clicked()
                    && let Some(element) = self.model.element_mut(block)
                {
                    element.orientation = element.orientation.flipped();
                }
            }
            Some(Hit::Wire { wire, .. }) => {
                let mut delayed = self.model.is_delayed(wire);
                if ui.checkbox(&mut delayed, "Delay by one step").clicked() {
                    self.model.toggle_delay(wire);
                }
            }
            None => {
                if ui.button("Fit to window").clicked() {
                    self.state.viewport = Viewport::Fit;
                }
            }
        }
        if !self.state.selection.is_empty() {
            ui.separator();
            if ui.button("Delete").clicked() {
                self.model.remove(&self.state.selection);
            }
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("Fit").clicked() {
                self.state.viewport = Viewport::Fit;
            }
            if let Viewport::View(view) = self.state.viewport {
                for (label, factor) in [("Zoom out", 0.8), ("Zoom in", 1.25)] {
                    if ui.button(label).clicked() {
                        self.state.viewport = Viewport::View(view.zoomed(factor, view.center()));
                    }
                }
                ui.label(format!("{:.0} %", view.zoom() * 100.0));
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
        let Some(element) = self.opened.and_then(|id| self.model.element_mut(id)) else {
            return;
        };
        let mut open = true;
        egui::Window::new("Parameters")
            .open(&mut open)
            .resizable(false)
            .show(ui.ctx(), |ui| {
                egui::Grid::new("parameters").num_columns(2).show(ui, |ui| {
                    let label = ui.label("Name");
                    ui.text_edit_singleline(&mut element.name)
                        .labelled_by(label.id);
                    ui.end_row();
                    let (name, value) = match &mut element.kind {
                        Kind::Setpoint { value } => ("Value", value),
                        Kind::Gain { factor } => ("Factor", factor),
                        _ => return,
                    };
                    let label = ui.label(name);
                    ui.add(egui::DragValue::new(value).speed(0.1))
                        .labelled_by(label.id);
                    ui.end_row();
                });
            });
        if !open {
            self.opened = None;
        }
    }
}
