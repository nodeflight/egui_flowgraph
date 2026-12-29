//! Writes the SVG of a control loop with a feedback path.
//!
//! ```sh
//! cargo run -p egui_flowgraph_geom --example svg_export -- control_loop.svg
//! ```
//!
//! Without an argument, the document goes to the standard output.

use egui_flowgraph_geom::*;

#[derive(Clone, Copy)]
enum Kind {
    /// Rectangle with a name.
    Plain,
    /// Circle that adds or subtracts its inputs.
    Sum,
    /// Triangle that points in the direction of the signal.
    Gain,
}

struct Element {
    name: &'static str,
    kind: Kind,
    center: Point,
    size: Vec2,
    orientation: Orientation,
}

impl Element {
    const fn new(name: &'static str, kind: Kind, x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            name,
            kind,
            center: Point::new(x, y),
            size: Vec2::new(width, height),
            orientation: Orientation::Right,
        }
    }

    const fn facing(mut self, orientation: Orientation) -> Self {
        self.orientation = orientation;
        self
    }
}

/// Blocks are identified by their name.
struct Loop {
    elements: Vec<Element>,
    /// Source block, target block, target port and label.
    wires: Vec<[&'static str; 4]>,
}

impl Loop {
    fn new() -> Self {
        Self {
            elements: vec![
                Element::new("Setpoint", Kind::Plain, 40.0, 60.0, 80.0, 40.0),
                Element::new("Sum", Kind::Sum, 145.0, 60.0, 30.0, 30.0),
                Element::new("Controller", Kind::Plain, 255.0, 60.0, 90.0, 50.0),
                Element::new("K", Kind::Gain, 365.0, 60.0, 40.0, 40.0),
                Element::new("Plant", Kind::Plain, 475.0, 60.0, 90.0, 50.0),
                Element::new("Scope", Kind::Plain, 620.0, 60.0, 60.0, 40.0),
                Element::new("Sensor", Kind::Plain, 365.0, 150.0, 80.0, 40.0)
                    .facing(Orientation::Left),
            ],
            wires: vec![
                ["Setpoint", "Sum", "+", "r"],
                ["Sum", "Controller", "in", "error"],
                ["Controller", "K", "in", ""],
                ["K", "Plant", "in", "u"],
                ["Plant", "Scope", "in", "speed"],
                ["Plant", "Sensor", "in", "speed"],
                ["Sensor", "Sum", "-", "measured speed"],
            ],
        }
    }
}

impl Diagram for Loop {
    type BlockId = &'static str;
    type PortId = &'static str;
    type WireId = usize;
    type PortType = ();

    fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
        self.elements.iter().map(|e| {
            let output = Port::output("out", "out", 0.5, ());
            let ports = match e.kind {
                Kind::Plain | Kind::Gain => vec![Port::input("in", "in", 0.5, ()), output],
                Kind::Sum => vec![
                    Port::input("+", "+", 0.5, ()),
                    Port::input("-", "\u{2212}", 0.5, ()).on_side(Side::Bottom),
                    output,
                ],
            };
            let rect = Rect::from_min_size(e.center + e.size * -0.5, e.size);
            Block::new(e.name, e.name, rect, e.orientation, ports)
        })
    }

    fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
        self.wires
            .iter()
            .enumerate()
            .map(|(id, &[from, to, port, label])| {
                let (source, target) = (Endpoint::new(from, "out"), Endpoint::new(to, port));
                Wire::new(id, source, target, Route::Automatic).with_label(label)
            })
    }

    fn can_connect(
        &self,
        _: PortRefOf<'_, Self>,
        target: PortRefOf<'_, Self>,
        replaced: Option<&usize>,
    ) -> CanConnect {
        let end = target.endpoint();
        let mut others = self.wires().filter(|wire| Some(&wire.id) != replaced);
        let is_allowed = !others.any(|wire| wire.target == end);
        is_allowed.into()
    }
}

struct Style;

impl SvgStyle<Loop> for Style {
    fn block(&self, block: &BlockOf<'_, Loop>) -> BlockBody {
        let (min, max, center) = (block.rect.min(), block.rect.max(), block.rect.center());
        let kind = match block.id {
            "Sum" => Kind::Sum,
            "K" => Kind::Gain,
            _ => Kind::Plain,
        };
        match kind {
            Kind::Plain => BlockBody::Rectangle,
            Kind::Sum => BlockBody::Custom(format!(
                r#"<circle cx="{}" cy="{}" r="{}" fill="white" stroke="black" stroke-width="1.5"/>"#,
                center.x,
                center.y,
                block.rect.size().x / 2.0,
            )),
            Kind::Gain => BlockBody::Custom(format!(
                concat!(
                    r#"<path d="M{} {}V{}L{} {}Z" fill="white" stroke="black" stroke-width="1.5"/>"#,
                    "\n",
                    r#"<text x="{}" y="{}" font-size="12" text-anchor="middle">{}</text>"#,
                ),
                min.x,
                min.y,
                max.y,
                max.x,
                center.y,
                center.x - 6.0,
                center.y + 4.0,
                escape_xml(&block.name),
            )),
        }
    }

    fn wire(&self, wire: &WireOf<'_, Loop>) -> WireStyle {
        match wire.source.block {
            "Sensor" => WireStyle {
                color: "#0969da".into(),
                dash: vec![6.0, 3.0],
                ..WireStyle::default()
            },
            _ => WireStyle::default(),
        }
    }

    /// Legend below the diagram.
    fn overlay(&self, _: &Scene<'_, Loop>, content: Rect) -> Option<SvgElements> {
        let (x, y) = (content.min().x, content.max().y + 20.0);
        Some(SvgElements {
            elements: format!(
                concat!(
                    r##"<path d="M{} {}h30" stroke="#0969da" stroke-width="1.5" stroke-dasharray="6 3"/>"##,
                    "\n",
                    r#"<text x="{}" y="{}" font-size="12">feedback</text>"#,
                ),
                x,
                y,
                x + 38.0,
                y + 4.0,
            ),
            bounds: Rect::from_min_size(Point::new(x, y - 6.0), Vec2::new(94.0, 12.0)),
        })
    }
}

fn main() -> std::io::Result<()> {
    let diagram = Loop::new();
    let svg = render_svg(&Scene::new(&diagram), &MazeRouter::default(), &Style);
    match std::env::args_os().nth(1) {
        Some(path) => std::fs::write(path, svg),
        None => {
            print!("{svg}");
            Ok(())
        }
    }
}
