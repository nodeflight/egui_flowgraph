//! Model of the application. The widget reads it through [`Diagram`] and never
//! changes it.

use egui_flowgraph::Selection;
use egui_flowgraph::geom::*;

pub type BlockId = u32;
pub type WireId = u32;

/// Ports are named by constants, since each kind of element has a fixed set.
pub type PortId = &'static str;

/// Type of the value that a port carries.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Signal {
    Real,
    Flag,
}

/// What a block computes. Each variant holds its own parameters.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Setpoint { value: f64 },
    Sum,
    Gain { factor: f64 },
    Integrator,
    Reset,
    Plant,
    Sensor,
    Scope,
}

pub struct Element {
    pub id: BlockId,
    pub name: String,
    pub kind: Kind,
    pub rect: Rect,
    pub orientation: Orientation,
}

pub struct Link {
    pub id: WireId,
    pub from: Endpoint<BlockId, PortId>,
    pub to: Endpoint<BlockId, PortId>,
    /// Corners placed by the user; empty for an automatic route.
    pub bends: Vec<Point>,
    /// The input reads the value of the previous step.
    pub delayed: bool,
}

#[derive(Default)]
pub struct ControlLoop {
    pub elements: Vec<Element>,
    pub links: Vec<Link>,
}

impl Kind {
    fn ports(&self) -> Vec<Port<'static, PortId, Signal>> {
        let input = Port::input("in", "in", 0.5, Signal::Real);
        let output = Port::output("out", "out", 0.5, Signal::Real);
        match self {
            Kind::Setpoint { .. } => vec![output],
            Kind::Sum => vec![
                Port::input("plus", "+", 0.5, Signal::Real),
                Port::input("minus", "\u{2212}", 0.5, Signal::Real).on_side(Side::Bottom),
                output,
            ],
            Kind::Gain { .. } | Kind::Plant | Kind::Sensor => vec![input, output],
            Kind::Integrator => vec![
                Port::input("in", "u", 0.5, Signal::Real),
                Port::input("reset", "reset", 0.5, Signal::Flag).on_side(Side::Top),
                output,
            ],
            Kind::Reset => vec![Port::output("out", "out", 0.5, Signal::Flag)],
            Kind::Scope => vec![input],
        }
    }
}

impl Diagram for ControlLoop {
    type BlockId = BlockId;
    type PortId = PortId;
    type WireId = WireId;
    type PortType = Signal;

    fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
        self.elements
            .iter()
            .map(|e| Block::new(e.id, &e.name, e.rect, e.orientation, e.kind.ports()))
    }

    fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
        self.links
            .iter()
            .map(|link| Wire::new(link.id, link.from, link.to, Route::from_bends(&link.bends)))
    }

    /// Connects equal types, and one wire per input.
    fn can_connect(
        &self,
        source: PortRefOf<'_, Self>,
        target: PortRefOf<'_, Self>,
        replaced: Option<&WireId>,
    ) -> bool {
        let end = target.endpoint();
        let mut others = self.links.iter().filter(|link| Some(&link.id) != replaced);
        source.port.port_type == target.port.port_type && !others.any(|link| link.to == end)
    }
}

impl ControlLoop {
    pub fn example() -> Self {
        use Orientation::{Down, Left, Right};

        let mut model = Self::default();
        let setpoint = model.add(
            "Setpoint",
            Kind::Setpoint { value: 1.0 },
            (50, 110),
            (80, 44),
            Right,
        );
        let sum = model.add("Error", Kind::Sum, (170, 110), (40, 40), Right);
        let gain = model.add(
            "Gain",
            Kind::Gain { factor: 2.5 },
            (280, 110),
            (70, 60),
            Right,
        );
        let integrator = model.add("Integrator", Kind::Integrator, (420, 110), (90, 64), Right);
        let reset = model.add("Reset", Kind::Reset, (420, 20), (70, 34), Down);
        let plant = model.add("Plant", Kind::Plant, (570, 110), (90, 50), Right);
        let sensor = model.add("Sensor", Kind::Sensor, (570, 230), (90, 50), Left);
        let scope = model.add("Scope", Kind::Scope, (730, 110), (70, 44), Right);

        model.connect((setpoint, "out"), (sum, "plus"));
        model.connect((sum, "out"), (gain, "in"));
        model.connect((gain, "out"), (integrator, "in"));
        model.connect((reset, "out"), (integrator, "reset"));
        model.connect((integrator, "out"), (plant, "in"));
        model.connect((plant, "out"), (scope, "in"));
        model.connect((plant, "out"), (sensor, "in"));
        let feedback = model.connect((sensor, "out"), (sum, "minus"));
        model.toggle_delay(feedback);
        model
    }

    /// Adds an element around `center` and returns its id.
    fn add(
        &mut self,
        name: &str,
        kind: Kind,
        center: (i16, i16),
        size: (i16, i16),
        orientation: Orientation,
    ) -> BlockId {
        let id = self.elements.iter().map(|e| e.id + 1).max().unwrap_or(0);
        let center = Point::new(center.0.into(), center.1.into());
        let size = Vec2::new(size.0.into(), size.1.into());
        self.elements.push(Element {
            id,
            name: name.to_owned(),
            kind,
            rect: Rect::from_min_size(center + size * -0.5, size),
            orientation,
        });
        id
    }

    fn connect(&mut self, from: (BlockId, PortId), to: (BlockId, PortId)) -> WireId {
        let id = self.links.iter().map(|link| link.id + 1).max().unwrap_or(0);
        self.links.push(Link {
            id,
            from: Endpoint::new(from.0, from.1),
            to: Endpoint::new(to.0, to.1),
            bends: vec![],
            delayed: false,
        });
        id
    }

    pub fn element(&self, id: BlockId) -> Option<&Element> {
        self.elements.iter().find(|e| e.id == id)
    }

    pub fn element_mut(&mut self, id: BlockId) -> Option<&mut Element> {
        self.elements.iter_mut().find(|e| e.id == id)
    }

    pub fn is_delayed(&self, id: WireId) -> bool {
        self.links.iter().any(|link| link.id == id && link.delayed)
    }

    pub fn toggle_delay(&mut self, id: WireId) {
        if let Some(link) = self.links.iter_mut().find(|link| link.id == id) {
            link.delayed = !link.delayed;
        }
    }

    /// Removes the selected elements and links, and links that lose an end.
    pub fn remove(&mut self, selection: &Selection<BlockId, WireId>) {
        self.elements.retain(|e| !selection.contains_block(&e.id));
        self.links.retain(|link| {
            !selection.contains_wire(&link.id)
                && !selection.contains_block(&link.from.block)
                && !selection.contains_block(&link.to.block)
        });
    }
}
