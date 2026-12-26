//! Symbols, wire styles and decorations of the diagram.

use egui_flowgraph::egui::{Align2, Color32, Shape, Visuals};
use egui_flowgraph::geom::*;
use egui_flowgraph::{Appearance, BlockPainter, WirePainter, WireStyle};

use super::model::{ControlLoop, Kind};

const FLAG_COLOR: Color32 = Color32::from_rgb(212, 118, 22);
const DELAY_COLOR: Color32 = Color32::from_rgb(150, 100, 230);

/// Draws the elements of `model`. The model gives what the diagram listing does
/// not contain, such as the kind of a block.
pub struct Symbols<'a> {
    pub model: &'a ControlLoop,
}

impl Appearance<ControlLoop> for Symbols<'_> {
    fn paint_block(&self, block: &BlockPainter<'_, ControlLoop>) {
        let Some(element) = self.model.element(block.block.id) else {
            return;
        };
        let label = |text: &str, size: f32| {
            block.text(block.block.rect.center(), Align2::CENTER_CENTER, size, text);
        };
        match &element.kind {
            Kind::Sum => sum(block),
            Kind::Gain { factor } => gain(block, &factor.to_string()),
            Kind::Setpoint { value } => {
                block.outline();
                label(&value.to_string(), 16.0);
            }
            Kind::Integrator => {
                block.outline();
                label("\u{222b} dt", 18.0);
            }
            Kind::Reset => {
                block.outline();
                label("t = 0", 14.0);
            }
            Kind::Plant => {
                block.outline();
                label("1 / (s + 1)", 14.0);
            }
            Kind::Sensor => {
                block.outline();
                label("H(s)", 16.0);
            }
            Kind::Scope => {
                block.outline();
                label("y(t)", 16.0);
            }
        }
        // A name below these blocks would cover the wire at the bottom.
        match &element.kind {
            Kind::Sum | Kind::Reset => block.name_above(),
            _ => block.name_below(),
        }
    }

    fn wire_style(&self, wire: &WireOf<'_, ControlLoop>, visuals: &Visuals) -> WireStyle {
        let source = self.model.element(wire.source.block);
        match source.map(|element| &element.kind) {
            Some(Kind::Reset) => WireStyle {
                color: FLAG_COLOR,
                dash: vec![5.0, 3.0],
                ..WireStyle::new(visuals)
            },
            _ => WireStyle::new(visuals),
        }
    }

    fn decorate_wire(&self, wire: &WirePainter<'_, ControlLoop>) {
        if self.model.is_delayed(wire.wire.id) {
            // Beside the wire, near the input that reads the delayed value.
            let near_input = wire.path.point_at(wire.path.length() - 32.0);
            let beside = match near_input.direction {
                Side::Top | Side::Bottom => Vec2::new(24.0, 0.0),
                Side::Left | Side::Right => Vec2::new(0.0, -18.0),
            };
            wire.badge(near_input.position + beside, "z\u{207b}\u{b9}", DELAY_COLOR);
        }
    }
}

/// Circle. The widget adds the port names `+` and `−`.
fn sum(block: &BlockPainter<'_, ControlLoop>) {
    let rect = block.rect();
    let radius = rect.width().min(rect.height()) / 2.0;
    block
        .painter
        .circle(rect.center(), radius, block.fill(), block.stroke());
}

/// Triangle with the tip at the output.
fn gain(block: &BlockPainter<'_, ControlLoop>, factor: &str) {
    let rect = block.block.rect;
    let tip_side = block.block.orientation.canvas_side(Side::Right);
    let back_side = tip_side.opposite();
    let corners = [
        rect.point_on_side(back_side, 0.0),
        rect.point_on_side(tip_side, 0.5),
        rect.point_on_side(back_side, 1.0),
    ];
    let points = corners.map(|corner| block.transform.to_screen(corner));
    block.painter.add(Shape::convex_polygon(
        points.to_vec(),
        block.fill(),
        block.stroke(),
    ));
    // The centroid of the triangle lies nearer to the back than the middle.
    let towards_back = back_side.normal();
    let shift = Vec2::new(
        towards_back.x * rect.size().x / 8.0,
        towards_back.y * rect.size().y / 8.0,
    );
    block.text(rect.center() + shift, Align2::CENTER_CENTER, 14.0, factor);
}
