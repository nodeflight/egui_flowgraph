//! Painting of grid, blocks, wires and marquee.

use egui::{Align2, Color32, Mesh, Painter, Pos2, Shape, Stroke, StrokeKind, Visuals, pos2, vec2};

use crate::appearance::{accent, ink, paint_text, text_width, valid_font_size};
use crate::edit::{LooseEnd, Wiring};
use crate::geom::{
    Anchor, BlockOf, Corner, Diagram, Endpoint, EndpointOf, Guide, Junction, PORT_MARK_LENGTH,
    Path, Point, PortRefOf, Rect, Routes, Scene, TextAlign, TextPlace, Trunks, WireOf,
};
use crate::{Appearance, BlockPainter, ItemState, Transform, WirePainter, WireStyle};

/// Smallest distance between grid dots on the screen, in points.
const MIN_DOT_DISTANCE: f32 = 14.0;

/// Shortest dash pattern on the screen, in points. Shorter ones look solid and
/// take many shapes.
const MIN_DASH_PATTERN: f32 = 1.5;

/// Opacity of blocks and wires that a dragged wire cannot connect to.
const DIMMED: f32 = 0.35;

/// Side of the square handles on the screen, in points, up to a zoom of `1.0`.
const HANDLE_SIZE: f32 = 8.0;

/// Shortest wire segment with a handle on the screen, in points.
const MIN_HANDLE_SEGMENT: f32 = 24.0;

/// Radius of port rings on the screen, in points, up to a zoom of `1.0`.
const PORT_RING_RADIUS: f32 = 5.5;

/// Inputs of a frame that all layers need.
pub(crate) struct Paint<'a, D: Diagram> {
    pub(crate) painter: &'a Painter,
    pub(crate) transform: Transform,
    pub(crate) visuals: &'a Visuals,
    pub(crate) appearance: &'a dyn Appearance<D>,
    pub(crate) scene: &'a Scene<'a, D>,
    pub(crate) routes: &'a Routes<D::WireId>,
}

impl<D: Diagram> Paint<'_, D> {
    pub(crate) fn background(&self, grid: Option<f32>) {
        let rect = self.painter.clip_rect();
        self.painter.rect_filled(rect, 0, self.visuals.panel_fill);
        if let Some(grid) = grid
            && grid.is_finite()
            && grid > 0.0
        {
            self.grid(grid);
        }
    }

    /// Paints grid dots as one mesh of squares aligned to pixels. The distance
    /// doubles until the dots are far enough apart.
    fn grid(&self, grid: f32) {
        let scale = f64::from(self.transform.scale());
        let distance = f64::from(grid) * scale;
        let doublings = (f64::from(MIN_DOT_DISTANCE) / distance).log2().ceil();
        let step = f64::from(grid) * doublings.max(0.0).exp2();

        let clip = self.painter.clip_rect();
        let origin = self.transform.to_screen(Point::default());
        // Screen positions of the first dot and number of dots per axis. The
        // count is limited by the widget size, independent of coordinates.
        let axis = |origin: f32, min: f32, max: f32| {
            let step = step * scale;
            let first = ((f64::from(min) - f64::from(origin)) / step).ceil();
            let count = (f64::from(max - min) / step).ceil().max(0.0) as usize + 1;
            (0..count).map(move |i| (f64::from(origin) + (first + i as f64) * step) as f32)
        };

        let pixels = self.painter.pixels_per_point();
        let size = (1.5 * pixels).round().max(1.0) / pixels;
        let color = self
            .visuals
            .panel_fill
            .lerp_to_gamma(ink(self.visuals), 0.3);
        let mut mesh = Mesh::default();
        for x in axis(origin.x, clip.min.x, clip.max.x) {
            for y in axis(origin.y, clip.min.y, clip.max.y) {
                let min = pos2(x - size / 2.0, y - size / 2.0);
                let min = (min.to_vec2() * pixels).round() / pixels;
                let dot = egui::Rect::from_min_size(min.to_pos2(), vec2(size, size));
                mesh.add_colored_rect(dot, color);
            }
        }
        self.painter.add(Shape::mesh(mesh));
    }

    /// Paints the blocks with their port names and the marks of ports without a
    /// wire. During a wire drag, `wiring` dims the blocks without a port that the
    /// wire can connect to.
    pub(crate) fn blocks(
        &self,
        wiring: Option<&Wiring<D>>,
        state: impl Fn(&D::BlockId) -> ItemState,
    ) {
        let font_size = valid_font_size(self.appearance.font_size());
        let dimmed = self.dimmed_painter();
        // Lists the ports in the order of the blocks.
        let mut open_ports = self.scene.open_ports().peekable();
        for block in self.scene.blocks() {
            let open: Vec<_> =
                std::iter::from_fn(|| open_ports.next_if(|port| std::ptr::eq(port.block, block)))
                    .collect();
            if !self.transform.rect_to_screen(block.rect).is_finite() {
                continue;
            }
            let painter = match wiring {
                Some(wiring) if !wiring.concerns(block) => &dimmed,
                _ => self.painter,
            };
            let port_names =
                block.place_port_names(font_size * 0.85, |text| text_width(painter, text));
            self.appearance.paint_block(&BlockPainter {
                painter,
                transform: self.transform,
                block,
                state: state(&block.id),
                visuals: self.visuals,
                font_size,
                port_names: &port_names,
            });
            for name in &port_names {
                self.port_name(painter, &name.place, &name.port.name);
            }
            for port in open {
                // The wire being drawn, or the ring of an allowed port, takes the
                // place of the mark.
                if !wiring.is_some_and(|wiring| wiring.replaces_mark(&port)) {
                    let style = WireStyle::new(self.visuals);
                    let stroke = style.stroke(&self.transform);
                    let corners = port.mark(font_size * PORT_MARK_LENGTH);
                    let corners = corners.map(|corner| self.transform.to_screen(corner));
                    painter.add(Shape::line(corners.to_vec(), stroke));
                }
            }
        }
    }

    fn port_name(&self, painter: &Painter, place: &TextPlace, name: &str) {
        paint_text(
            painter,
            &self.transform,
            self.transform.to_screen(place.position),
            match place.align {
                TextAlign::Start => Align2::LEFT_CENTER,
                TextAlign::Middle => Align2::CENTER_CENTER,
                TextAlign::End => Align2::RIGHT_CENTER,
            },
            place.direction,
            place.size,
            name,
            ink(self.visuals),
        );
    }

    fn dimmed_painter(&self) -> Painter {
        let mut painter = self.painter.clone();
        painter.multiply_opacity(DIMMED);
        painter
    }

    /// Paints the wires, dimmed while the user draws another one.
    pub(crate) fn wires(&self, dimmed: bool, state: impl Fn(&D::WireId) -> ItemState) {
        if dimmed {
            let painter = self.dimmed_painter();
            let paint = Paint {
                painter: &painter,
                ..*self
            };
            paint.wires(false, state);
            return;
        }
        let font_size = valid_font_size(self.appearance.font_size());
        let wires: Vec<(ItemState, WireStyle)> = self
            .scene
            .wires()
            .iter()
            .map(|wire| {
                let state = state(&wire.id);
                let style = self.appearance.wire_style(wire, self.visuals);
                (state, style.highlighted(state, self.visuals))
            })
            .collect();

        let arrow = font_size * 0.65;
        let trunks = Trunks::new(self.scene, self.routes);
        for stroke in &trunks.strokes {
            let (state, style) = &wires[stroke.wire];
            if !state.is_highlighted() {
                self.line(&stroke.points, style, arrow);
            }
        }
        for (i, path) in self.routes.iter() {
            let (state, style) = &wires[i];
            if !state.is_highlighted() {
                self.arrowhead(path.target(), arrow, style);
            }
        }
        // A highlighted wire covers the trunk that it shares with others, so
        // that all of it stands out. Selected wires come last.
        for selected in [false, true] {
            for (i, path) in self.routes.iter() {
                let (state, style) = &wires[i];
                if state.is_highlighted() && state.selected == selected {
                    self.line(path.points(), style, arrow);
                    self.arrowhead(path.target(), arrow, style);
                }
            }
        }
        for &Junction { position, wire } in &trunks.junctions {
            let position = self.transform.to_screen(position);
            let radius = font_size * 0.25 * self.transform.scale();
            self.painter
                .circle_filled(position, radius, wires[wire].1.color);
        }
        for (i, path) in self.routes.iter() {
            let (state, style) = &wires[i];
            self.decorate(i, path, *state, style, font_size);
        }
    }

    fn decorate(
        &self,
        index: usize,
        path: &Path,
        state: ItemState,
        style: &WireStyle,
        font_size: f32,
    ) {
        self.appearance.decorate_wire(&WirePainter {
            painter: self.painter,
            transform: self.transform,
            wire: &self.scene.wires()[index],
            path,
            style,
            state,
            visuals: self.visuals,
            font_size,
        });
    }

    fn line(&self, points: &[Point], style: &WireStyle, arrow: f32) {
        let stroke = style.stroke(&self.transform);
        let mut points: Vec<Pos2> = points
            .iter()
            .map(|&point| self.aligned(point, &stroke))
            .collect();
        // Points closer than a pixel fall on each other.
        points.dedup();
        // The line ends inside the arrowhead, so that it does not widen the
        // tip.
        if let [.., before, end] = &mut points[..] {
            let back = *before - *end;
            let cut = (arrow * self.transform.scale() * 0.5).min(back.length() * 0.5);
            *end += back.normalized() * cut;
        }
        match dash_pattern(&style.dash, self.transform.scale()) {
            None => {
                self.painter.add(Shape::line(points, stroke));
            }
            Some((dashes, gaps)) => {
                let shapes = Shape::dashed_line_with_offset(&points, stroke, &dashes, &gaps, 0.0);
                self.painter.extend(shapes);
            }
        }
    }

    /// Returns the screen position moved by less than a pixel, so that
    /// horizontal and vertical lines with the width of `stroke` are sharp.
    fn aligned(&self, point: Point, stroke: &Stroke) -> Pos2 {
        let mut position = self.transform.to_screen(point);
        let pixels = self.painter.pixels_per_point();
        stroke.round_center_to_pixel(pixels, &mut position.x);
        stroke.round_center_to_pixel(pixels, &mut position.y);
        position
    }

    fn arrowhead(&self, target: Anchor, length: f32, style: &WireStyle) {
        let stroke = style.stroke(&self.transform);
        let tip = self.aligned(target.position, &stroke);
        let normal = vec2(target.normal().x, target.normal().y);
        // The tip stays legible on wide lines.
        let length = (length * self.transform.scale()).max(stroke.width * 2.5);
        let base = tip + normal * length;
        let half = normal.rot90() * (length * 0.45);
        let points = vec![tip, base + half, base - half];
        self.painter
            .add(Shape::convex_polygon(points, style.color, Stroke::NONE));
    }

    /// Paints a wire with a loose end, and marks the ports that it can connect
    /// to. `rewired` is the existing wire that the scene lacks meanwhile.
    pub(crate) fn wiring(&self, wiring: &Wiring<D>, rewired: Option<&WireOf<'_, D>>) {
        let (caught, wire, path) = match &wiring.end {
            LooseEnd::Origin { port, wire } => {
                let index = self.index(wire);
                let wire = index.map(|index| &self.scene.wires()[index]);
                let path = index.and_then(|index| self.routes.path(index));
                (Some(port), wire, path)
            }
            LooseEnd::Caught { port, path, .. } => (Some(port), rewired, path.as_ref()),
            LooseEnd::Free { path, .. } => (None, rewired, path.as_ref()),
        };
        for port in &wiring.allowed {
            // The arrowhead takes the place of the ring.
            if caught != Some(port) {
                self.port_ring(port);
            }
        }
        if let Some(Ok(anchor)) = caught.map(|port| self.scene.anchor(port)) {
            let center = self.transform.to_screen(anchor.position);
            let scale = self.transform.mark_scale();
            let stroke = Stroke::new(3.0 * scale, accent(self.visuals));
            self.painter
                .circle_stroke(center, PORT_RING_RADIUS * 2.0 * scale, stroke);
        }
        if let Some(path) = path {
            let style = wire.map_or_else(
                || WireStyle::new(self.visuals),
                |wire| self.appearance.wire_style(wire, self.visuals),
            );
            let selected = ItemState {
                selected: true,
                hovered: false,
            };
            let style = WireStyle {
                dash: if caught.is_some() {
                    vec![]
                } else {
                    vec![5.0, 4.0]
                },
                ..style.highlighted(selected, self.visuals)
            };
            let arrow = valid_font_size(self.appearance.font_size()) * 0.65;
            self.line(path.points(), &style, arrow);
            self.arrowhead(path.target(), arrow, &style);
        }
    }

    fn index(&self, id: &D::WireId) -> Option<usize> {
        self.scene.wires().iter().position(|wire| wire.id == *id)
    }

    /// Paints a ring around a port, with an arrowhead that shows the direction of
    /// the signal.
    pub(crate) fn port_ring(&self, port: &EndpointOf<D>) {
        if let Ok(port) = self.scene.port(port) {
            let anchor = port.anchor();
            let center = self.transform.to_screen(anchor.position);
            let scale = self.transform.mark_scale();
            let stroke = Stroke::new(2.0 * scale, accent(self.visuals));
            let fill = self.visuals.panel_fill;
            self.painter
                .circle(center, PORT_RING_RADIUS * scale, fill, stroke);
            // The mark stands outside the block, and the ring is centred on its
            // edge.
            let length = PORT_RING_RADIUS * 0.6 * scale;
            let inwards = vec2(anchor.normal().x, anchor.normal().y) * (length * -0.5);
            let corners = port.mark(length / self.transform.scale());
            let corners = corners.map(|corner| self.transform.to_screen(corner) + inwards);
            let stroke = Stroke::new(1.5 * scale, accent(self.visuals));
            self.painter.add(Shape::line(corners.to_vec(), stroke));
        }
    }

    pub(crate) fn guides(&self, guides: &[Guide]) {
        let stroke = Stroke::new(1.0, self.visuals.error_fg_color);
        for guide in guides {
            let ends = [guide.from, guide.to].map(|point| self.aligned(point, &stroke));
            self.painter.line_segment(ends, stroke);
        }
    }

    pub(crate) fn resize_handles(&self, rect: Rect) {
        for corner in Corner::ALL {
            self.handle(rect.corner(corner));
        }
    }

    /// Paints a handle in the middle of each segment of a wire.
    pub(crate) fn segment_handles(&self, id: &D::WireId) {
        let Some(path) = self.index(id).and_then(|index| self.routes.path(index)) else {
            return;
        };
        for (from, to) in path.segments() {
            let length = (to.x - from.x).abs() + (to.y - from.y).abs();
            if length * self.transform.scale() >= MIN_HANDLE_SEGMENT {
                self.handle(from + (to - from) * 0.5);
            }
        }
    }

    fn handle(&self, center: Point) {
        let scale = self.transform.mark_scale();
        let stroke = Stroke::new(1.5 * scale, accent(self.visuals));
        let center = self.aligned(center, &stroke);
        let rect = egui::Rect::from_center_size(center, vec2(1.0, 1.0) * HANDLE_SIZE * scale);
        let fill = self.visuals.extreme_bg_color;
        self.painter.rect(rect, 0, fill, stroke, StrokeKind::Inside);
    }

    pub(crate) fn marquee(&self, rect: egui::Rect) {
        let color = accent(self.visuals);
        let fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 24);
        let stroke = Stroke::new(1.0, color);
        self.painter.rect(rect, 0, fill, stroke, StrokeKind::Inside);
    }
}

impl<D: Diagram> Wiring<D> {
    /// Returns whether the drag paints something else at a port without a wire.
    fn replaces_mark(&self, port: &PortRefOf<'_, D>) -> bool {
        let port = port.endpoint();
        self.fixed == port || self.allowed.contains(&port)
    }

    /// Returns whether the wire starts at the block or can end there.
    fn concerns(&self, block: &BlockOf<'_, D>) -> bool {
        let mut ports = block.ports.iter();
        self.fixed.block == block.id
            || ports.any(|port| {
                let port = Endpoint::new(block.id.clone(), port.id.clone());
                self.allowed.contains(&port)
            })
    }
}

/// Returns the lengths of dashes and gaps on the screen; `None` for a solid
/// line.
fn dash_pattern(dash: &[f32], scale: f32) -> Option<(Vec<f32>, Vec<f32>)> {
    let valid = |length: &f32| length.is_finite() && *length >= 0.0;
    if !dash.iter().all(valid) {
        return None;
    }
    // An odd number of lengths swaps dashes and gaps on every repetition.
    let repetitions = if dash.len().is_multiple_of(2) { 1 } else { 2 };
    let lengths: Vec<f32> = dash
        .iter()
        .map(|length| length * scale)
        .cycle()
        .take(dash.len() * repetitions)
        .collect();
    if lengths.iter().sum::<f32>() < MIN_DASH_PATTERN {
        return None;
    }
    let every_other = |start: usize| lengths.iter().copied().skip(start).step_by(2).collect();
    Some((every_other(0), every_other(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dash_lengths_alternate() {
        let pattern = |dash: &[f32]| dash_pattern(dash, 2.0);
        assert_eq!(pattern(&[]), None);
        assert_eq!(pattern(&[4.0, 1.0]), Some((vec![8.0], vec![2.0])));
        assert_eq!(pattern(&[3.0]), Some((vec![6.0], vec![6.0])));
        // The sequence 1 2 3 1 2 3 has the dashes 1 3 2 and the gaps 2 1 3.
        let odd = Some((vec![2.0, 6.0, 4.0], vec![4.0, 2.0, 6.0]));
        assert_eq!(pattern(&[1.0, 2.0, 3.0]), odd);
    }

    #[test]
    fn unusable_dash_patterns_are_solid() {
        for dash in [&[0.0, 0.0][..], &[f32::NAN, 2.0], &[-1.0, 5.0], &[0.1, 0.1]] {
            assert_eq!(dash_pattern(dash, 1.0), None, "{dash:?}");
        }
    }
}
