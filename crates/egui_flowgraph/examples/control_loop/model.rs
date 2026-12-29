//! Model of the application. The widget reads it through [`Diagram`] and never
//! changes it.

use std::collections::HashMap;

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

/// Function of a block. Each variant holds its own parameters.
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

#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    pub id: BlockId,
    pub name: String,
    pub kind: Kind,
    pub rect: Rect,
    pub orientation: Orientation,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub id: WireId,
    pub from: Endpoint<BlockId, PortId>,
    pub to: Endpoint<BlockId, PortId>,
    /// Corners placed by the user; empty for an automatic route.
    pub bends: Vec<Point>,
    /// The input reads the value of the previous step.
    pub delayed: bool,
    /// Name of the signal; empty for a link without a label.
    pub label: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ControlLoop {
    pub elements: Vec<Element>,
    pub links: Vec<Link>,
}

impl Kind {
    pub fn ports(&self) -> Vec<Port<'static, PortId, Signal>> {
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
        self.links.iter().map(|link| {
            let route = Route::from_bends(&link.bends);
            Wire::new(link.id, link.from, link.to, route).with_label(&link.label)
        })
    }

    /// Connects equal types, and one wire per input.
    fn can_connect(
        &self,
        source: PortRefOf<'_, Self>,
        target: PortRefOf<'_, Self>,
        replaced: Option<&WireId>,
    ) -> CanConnect {
        let end = target.endpoint();
        let mut others = self.links.iter().filter(|link| Some(&link.id) != replaced);
        let is_allowed =
            source.port.port_type == target.port.port_type && !others.any(|link| link.to == end);
        is_allowed.into()
    }

    /// The circle of a sum has a fixed size.
    fn min_size(&self, block: &BlockOf<'_, Self>) -> Option<Vec2> {
        match self.element(block.id)?.kind {
            Kind::Sum => None,
            _ => Some(Vec2::new(40.0, 30.0)),
        }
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

        let mut connect = |from, to, port, label: &str| {
            let link = model.connect(Endpoint::new(from, "out"), Endpoint::new(to, port));
            model.set_label(link, label.to_owned());
            link
        };
        connect(setpoint, sum, "plus", "r");
        connect(sum, gain, "in", "error");
        connect(gain, integrator, "in", "");
        connect(reset, integrator, "reset", "restart");
        connect(integrator, plant, "in", "u");
        // Links of one output with the same label show it once.
        connect(plant, scope, "in", "speed");
        connect(plant, sensor, "in", "speed");
        let feedback = connect(sensor, sum, "minus", "measured speed");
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

    /// Adds a link and returns its id.
    pub fn connect(
        &mut self,
        from: Endpoint<BlockId, PortId>,
        to: Endpoint<BlockId, PortId>,
    ) -> WireId {
        let id = self.links.iter().map(|link| link.id + 1).max().unwrap_or(0);
        self.links.push(Link {
            id,
            from,
            to,
            bends: vec![],
            delayed: false,
            label: String::new(),
        });
        id
    }

    /// Returns copies of some elements and links.
    pub fn part(&self, elements: &[BlockId], links: &[WireId]) -> Self {
        let elements = self.elements.iter().filter(|e| elements.contains(&e.id));
        let links = self.links.iter().filter(|link| links.contains(&link.id));
        Self {
            elements: elements.cloned().collect(),
            links: links.cloned().collect(),
        }
    }

    /// Adds the contents of `part`, moved by `offset`, and returns the new ids of
    /// its elements.
    pub fn insert(&mut self, part: Self, offset: Vec2) -> Vec<BlockId> {
        let first = self.elements.iter().map(|e| e.id + 1).max().unwrap_or(0);
        let ids = (first..).zip(&part.elements).map(|(new, e)| (e.id, new));
        let ids: HashMap<BlockId, BlockId> = ids.collect();
        for link in part.links {
            let [from, to] =
                [link.from, link.to].map(|end| Endpoint::new(ids[&end.block], end.port));
            let id = self.connect(from, to);
            let bends = link.bends.iter().map(|&bend| bend + offset).collect();
            self.set_bends(id, bends);
            self.set_label(id, link.label);
            if link.delayed {
                self.toggle_delay(id);
            }
        }
        for element in part.elements {
            self.elements.push(Element {
                id: ids[&element.id],
                rect: element.rect.translated(offset),
                ..element
            });
        }
        (first..).take(ids.len()).collect()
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

    pub fn has_bends(&self, id: WireId) -> bool {
        let mut links = self.links.iter();
        links.any(|link| link.id == id && !link.bends.is_empty())
    }

    fn link_mut(&mut self, id: WireId) -> Option<&mut Link> {
        self.links.iter_mut().find(|link| link.id == id)
    }

    pub fn toggle_delay(&mut self, id: WireId) {
        if let Some(link) = self.link_mut(id) {
            link.delayed = !link.delayed;
        }
    }

    /// Sets the name of the signal; an empty text removes the label.
    pub fn set_label(&mut self, id: WireId, label: String) {
        if let Some(link) = self.link_mut(id) {
            link.label = label;
        }
    }

    pub fn translate(&mut self, elements: &[BlockId], offset: Vec2) {
        for &id in elements {
            if let Some(element) = self.element_mut(id) {
                element.rect = element.rect.translated(offset);
            }
        }
    }

    pub fn resize(&mut self, id: BlockId, rect: Rect) {
        if let Some(element) = self.element_mut(id) {
            element.rect = rect;
        }
    }

    pub fn rotate(&mut self, ids: &[BlockId]) {
        for &id in ids {
            if let Some(element) = self.element_mut(id) {
                element.orientation = element.orientation.rotated();
                element.rect = element.rect.rotated();
            }
        }
    }

    pub fn flip(&mut self, ids: &[BlockId]) {
        for &id in ids {
            if let Some(element) = self.element_mut(id) {
                element.orientation = element.orientation.flipped();
            }
        }
    }

    /// Moves an end of a link. The bends belong to the old route.
    pub fn reconnect(
        &mut self,
        id: WireId,
        from: Endpoint<BlockId, PortId>,
        to: Endpoint<BlockId, PortId>,
    ) {
        if let Some(link) = self.link_mut(id) {
            link.from = from;
            link.to = to;
            link.bends.clear();
        }
    }

    /// Stores the corners of a link; an empty list makes its route automatic.
    pub fn set_bends(&mut self, id: WireId, bends: Vec<Point>) {
        if let Some(link) = self.link_mut(id) {
            link.bends = bends;
        }
    }

    pub fn set_routes(&mut self, routes: Vec<RouteChange<WireId>>) {
        for RouteChange { wire, bends } in routes {
            self.set_bends(wire, bends);
        }
    }

    /// Removes elements and links, and links that lose an end.
    pub fn remove(&mut self, elements: &[BlockId], links: &[WireId]) {
        self.elements.retain(|e| !elements.contains(&e.id));
        self.links.retain(|link| {
            !links.contains(&link.id)
                && !elements.contains(&link.from.block)
                && !elements.contains(&link.to.block)
        });
    }
}
