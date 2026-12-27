//! Text format of copied elements and links.
//!
//! The first line is [`HEADER`]. Each other line describes one item, with tabs
//! between the fields:
//!
//! ```text
//! block  id  kind  x  y  width  height  orientation  name
//! wire   from  port  to  port  delayed  bends  label
//! ```
//!
//! The bends are pairs of coordinates with spaces between all numbers.

use std::fmt::Debug;
use std::str::FromStr;

use egui_flowgraph::geom::{Direction, Endpoint, Orientation, Point, Rect, Vec2};

use super::model::{BlockId, ControlLoop, Element, Kind, Link, PortId, WireId};

const HEADER: &str = "control_loop diagram";

/// Returns the text for the clipboard.
pub fn text(part: &ControlLoop) -> String {
    let mut lines = vec![HEADER.to_owned()];
    for e in &part.elements {
        let kind = match &e.kind {
            Kind::Setpoint { value } => format!("Setpoint={value}"),
            Kind::Gain { factor } => format!("Gain={factor}"),
            kind => format!("{kind:?}"),
        };
        let (min, size) = (e.rect.min(), e.rect.size());
        let place = format!("{}\t{}\t{}\t{}", min.x, min.y, size.x, size.y);
        let (id, orientation, name) = (e.id, e.orientation, &e.name);
        lines.push(format!(
            "block\t{id}\t{kind}\t{place}\t{orientation:?}\t{name}"
        ));
    }
    for Link {
        from,
        to,
        delayed,
        bends,
        label,
        ..
    } in &part.links
    {
        let ends = format!("{}\t{}\t{}\t{}", from.block, from.port, to.block, to.port);
        let bends = bends.iter().map(|bend| format!("{} {}", bend.x, bend.y));
        let bends = bends.collect::<Vec<_>>().join(" ");
        lines.push(format!("wire\t{ends}\t{delayed}\t{bends}\t{label}"));
    }
    lines.join("\n")
}

/// Reads the text of [`text`]; `None` for any other text.
pub fn parse(text: &str) -> Option<ControlLoop> {
    let mut lines = text.lines();
    if lines.next()? != HEADER {
        return None;
    }
    let mut part = ControlLoop::default();
    for line in lines {
        let (item, fields) = line.split_once('\t')?;
        match item {
            "block" => {
                let element = parse_element(fields)?;
                if part.element(element.id).is_some() {
                    return None;
                }
                part.elements.push(element);
            }
            "wire" => {
                let link = parse_link(&part, fields)?;
                part.links.push(link);
            }
            _ => return None,
        }
    }
    Some(part)
}

fn parse_element(fields: &str) -> Option<Element> {
    // The name comes last, because it can contain tabs.
    let mut fields = fields.splitn(8, '\t');
    let id = value(fields.next())?;
    let kind = fields.next()?;
    let kind = match kind.split_once('=') {
        Some(("Setpoint", text)) => Kind::Setpoint {
            value: value(Some(text))?,
        },
        Some(("Gain", text)) => Kind::Gain {
            factor: value(Some(text))?,
        },
        Some(_) => return None,
        None => {
            use Kind::{Integrator, Plant, Reset, Scope, Sensor, Sum};
            by_name([Sum, Integrator, Reset, Plant, Sensor, Scope], kind)?
        }
    };
    let min = Point::new(number(fields.next())?, number(fields.next())?);
    let size = Vec2::new(number(fields.next())?, number(fields.next())?);
    Some(Element {
        id,
        kind,
        rect: Rect::from_min_size(min, size),
        orientation: by_name(Orientation::ALL, fields.next()?)?,
        name: fields.next()?.to_owned(),
    })
}

fn parse_link(part: &ControlLoop, fields: &str) -> Option<Link> {
    // The label comes last, because it can contain tabs.
    let mut fields = fields.splitn(7, '\t');
    let mut end = |direction| -> Option<Endpoint<BlockId, PortId>> {
        let block = value(fields.next())?;
        let name = fields.next()?;
        let mut ports = part.element(block)?.kind.ports().into_iter();
        let port = ports.find(|port| port.id == name && port.direction == direction)?;
        Some(Endpoint::new(block, port.id))
    };
    let (from, to) = (end(Direction::Output)?, end(Direction::Input)?);
    let delayed = value(fields.next())?;
    let mut numbers = fields.next()?.split_whitespace();
    let mut bends = vec![];
    while let Some(x) = numbers.next() {
        bends.push(Point::new(number(Some(x))?, number(numbers.next())?));
    }
    Some(Link {
        id: part.links.len() as WireId,
        from,
        to,
        bends,
        delayed,
        label: fields.next()?.to_owned(),
    })
}

fn value<T: FromStr>(field: Option<&str>) -> Option<T> {
    field?.parse().ok()
}

/// Reads a coordinate, which has to be finite.
fn number(field: Option<&str>) -> Option<f32> {
    value(field).filter(|number: &f32| number.is_finite())
}

/// Finds a value by its `Debug` text.
fn by_name<T: Debug>(values: impl IntoIterator<Item = T>, name: &str) -> Option<T> {
    let mut values = values.into_iter();
    values.find(|value| format!("{value:?}") == name)
}
