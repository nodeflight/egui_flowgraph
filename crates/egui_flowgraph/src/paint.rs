//! Painting of grid, blocks, wires and marquee.

use std::hash::Hash;

use egui::{Color32, Mesh, Painter, Pos2, Shape, Stroke, StrokeKind, Visuals, pos2, vec2};

use crate::appearance::{MIN_TEXT_SIZE, accent, ink, paint_placed, text_width, valid_font_size};
use crate::edit::{LooseEnd, Wiring};
use crate::fade::FadingRoutes;
use crate::geom::{
    Anchor, BlockOf, Corner, Diagram, Endpoint, EndpointOf, Guide, Junction, PORT_MARK_LENGTH,
    Path, Point, PortRefOf, Rect, Routes, Scene, TextAlign, TextDirection, TextPlace, Trunks,
    WireLabel, WireLabels, WireOf,
};
use crate::labels::{LabelCache, Occupied, SMALL_TEXT};
use crate::{
    Appearance, BlockPainter, ItemState, LabelPainter, LabelPosition, OpenPortStyle, Transform,
    WirePainter, WireStyle,
};

/// Smallest distance between grid dots on the screen, in points.
const MIN_DOT_DISTANCE: f32 = 14.0;

/// Shortest dash pattern on the screen, in points. Shorter ones look solid and
/// take many shapes.
const MIN_DASH_PATTERN: f32 = 1.5;

/// Dots and gaps of the stub at a port without a wire, in canvas units.
const STUB_DASH: [f32; 2] = [1.5, 3.0];

/// Opacity of blocks and wires that a dragged wire cannot connect to.
const DIMMED: f32 = 0.35;

/// Side of the square handles on the screen, in points, up to a zoom of `1.0`.
const HANDLE_SIZE: f32 = 8.0;

/// Shortest wire segment with a handle on the screen, in points.
const MIN_HANDLE_SEGMENT: f32 = 24.0;

/// Radius of port rings on the screen, in points, up to a zoom of `1.0`.
const PORT_RING_RADIUS: f32 = 5.5;

/// Distance of a label at the pointer from the pointer, in points. Clears the wire
/// under the pointer.
const POINTER_DISTANCE: f32 = 12.0;

/// Distance of a label below the pointer, beyond the picture of the pointer.
const BELOW_POINTER: f32 = 24.0;

/// Smallest height of a label at the pointer on the screen, in points.
const MIN_POINTER_LABEL: f32 = 12.0;

/// Paints the blocks of a diagram as [`Flowgraph`](crate::Flowgraph) does, without the
/// widget, for example in a palette of new blocks.
///
/// The background, the wires and their labels are left out. Every block is neither
/// selected nor under the pointer, and a port without a wire has its mark. The caller
/// clips the painter and gives the area its response.
///
/// [`View::transform`](crate::View::transform) creates the transform.
///
/// # Example
///
/// ```
/// use egui_flowgraph::geom::{Diagram, Rect};
/// use egui_flowgraph::{DefaultAppearance, View, egui, paint_blocks};
///
/// /// Shows a diagram whose blocks lie within `content` as a button.
/// fn picture<D: Diagram>(ui: &mut egui::Ui, diagram: &D, content: Rect) -> egui::Response {
///     let (rect, response) = ui.allocate_exact_size(egui::vec2(120.0, 80.0), egui::Sense::CLICK);
///     if ui.is_rect_visible(rect) {
///         let transform = View::fit(content, rect.size()).transform(rect);
///         let painter = ui.painter_at(rect);
///         paint_blocks(diagram, &DefaultAppearance, &painter, transform, ui.visuals());
///     }
///     response
/// }
/// ```
pub fn paint_blocks<D: Diagram>(
    diagram: &D,
    appearance: &dyn Appearance<D>,
    painter: &Painter,
    transform: Transform,
    visuals: &Visuals,
) {
    let paint = Paint {
        painter,
        transform,
        visuals,
        appearance,
        scene: &Scene::new(diagram),
        routes: &Routes::default(),
        occupied: &Occupied::default(),
    };
    paint.blocks(None, |_| ItemState::default());
}

/// Lines of the wires: the settled routes, and those that fade out below them.
struct Layers<'a, W> {
    painter: &'a Painter,
    settled: Layer<'a, W>,
    /// Earlier routes, with the painters for lines that only one of the two layers has.
    fading: Option<(Layer<'a, W>, [Painter; 2])>,
}

struct Layer<'a, W> {
    routes: &'a Routes<W>,
    trunks: Trunks,
}

impl<'a, W: Clone + Eq + Hash> Layers<'a, W> {
    fn new<D: Diagram<WireId = W>>(
        paint: &Paint<'a, D>,
        fading: Option<FadingRoutes<'a, W>>,
    ) -> Self {
        let layer = |routes| Layer {
            routes,
            trunks: Trunks::new(paint.scene, routes),
        };
        Self {
            painter: paint.painter,
            settled: layer(paint.routes),
            fading: fading.map(|fading| {
                let painters = fading.opacities().map(|opacity| {
                    let mut painter = paint.painter.clone();
                    painter.multiply_opacity(opacity);
                    painter
                });
                (layer(fading.before), painters)
            }),
        }
    }

    /// Calls `paint` for every item, with the opacity of its layer. An item that both
    /// layers have is painted once and opaque.
    fn for_each<'l, T: Copy + PartialEq + 'l>(
        &'l self,
        items: impl Fn(&'l Layer<'a, W>) -> Vec<T>,
        paint: impl Fn(&Painter, T),
    ) {
        let settled = items(&self.settled);
        let Some((earlier, [earlier_painter, settled_painter])) = &self.fading else {
            settled
                .into_iter()
                .for_each(|item| paint(self.painter, item));
            return;
        };
        let earlier = items(earlier);
        for &item in earlier.iter().filter(|item| !settled.contains(item)) {
            paint(earlier_painter, item);
        }
        for item in settled {
            let is_common = earlier.contains(&item);
            let painter = if is_common {
                self.painter
            } else {
                settled_painter
            };
            paint(painter, item);
        }
    }
}

/// Inputs of a frame that all layers need.
pub(crate) struct Paint<'a, D: Diagram> {
    pub(crate) painter: &'a Painter,
    pub(crate) transform: Transform,
    pub(crate) visuals: &'a Visuals,
    pub(crate) appearance: &'a dyn Appearance<D>,
    pub(crate) scene: &'a Scene<'a, D>,
    pub(crate) routes: &'a Routes<D::WireId>,
    /// Collects the texts that blocks and decorations paint.
    pub(crate) occupied: &'a Occupied,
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
                block.place_port_names(font_size * SMALL_TEXT, |text| text_width(painter, text));
            let state = state(&block.id);
            self.appearance.paint_block(&BlockPainter {
                painter,
                transform: self.transform,
                block,
                state,
                visuals: self.visuals,
                font_size,
                port_names: &port_names,
                occupied: self.occupied,
            });
            for name in &port_names {
                self.port_name(painter, &name.place, &name.text);
            }
            for port in open {
                // The wire being drawn, or the ring of an allowed port, takes the
                // place of the mark.
                if !wiring.is_some_and(|wiring| wiring.replaces_mark(&port))
                    && let Some(style) = self.appearance.open_port_style(&port, state, self.visuals)
                {
                    self.open_port(painter, &port, style, font_size * PORT_MARK_LENGTH);
                }
            }
        }
    }

    /// Paints the mark of a port without a wire, and the stub that leads to it.
    fn open_port(
        &self,
        painter: &Painter,
        port: &PortRefOf<'_, D>,
        OpenPortStyle { color, stub }: OpenPortStyle,
        length: f32,
    ) {
        let style = WireStyle {
            color,
            dash: STUB_DASH.to_vec(),
            ..WireStyle::new(self.visuals)
        };
        let corners = port.mark(length);
        let corners = corners.map(|corner| self.transform.to_screen(corner));
        painter.add(Shape::line(corners.to_vec(), style.stroke(&self.transform)));
        if stub.is_finite() && stub > 0.0 {
            let anchor = port.anchor();
            let start = anchor.position + anchor.normal() * length;
            let end = start + anchor.normal() * stub;
            self.line(painter, &[start, end], &style, 0.0);
        }
    }

    fn port_name(&self, painter: &Painter, place: &TextPlace, name: &str) {
        paint_placed(painter, &self.transform, place, name, ink(self.visuals));
    }

    fn dimmed_painter(&self) -> Painter {
        let mut painter = self.painter.clone();
        painter.multiply_opacity(DIMMED);
        painter
    }

    /// Paints the wires, dimmed while the user draws another one. The lines of
    /// `fading` fade out while those of the settled routes appear.
    pub(crate) fn wires(
        &self,
        dimmed: bool,
        fading: Option<FadingRoutes<'_, D::WireId>>,
        state: impl Fn(&D::WireId) -> ItemState,
    ) {
        if dimmed {
            let painter = self.dimmed_painter();
            let paint = Paint {
                painter: &painter,
                ..*self
            };
            paint.wires(false, fading, state);
            return;
        }
        let font_size = valid_font_size(self.appearance.font_size());
        let wires: Vec<(ItemState, WireStyle)> = self
            .scene
            .wires()
            .iter()
            .map(|wire| {
                let state = state(&wire.id);
                (state, self.highlighted_style(wire, state))
            })
            .collect();

        let arrow = font_size * 0.65;
        let layers = Layers::new(self, fading);
        layers.for_each(
            |layer| layer.trunks.strokes.iter().collect(),
            |painter, stroke| {
                let (state, style) = &wires[stroke.wire];
                if !state.is_highlighted() {
                    self.line(painter, &stroke.points, style, arrow);
                }
            },
        );
        for (i, path) in self.routes.iter() {
            let (state, style) = &wires[i];
            if !state.is_highlighted() {
                self.arrowhead(path.target(), arrow, style);
            }
        }
        // A highlighted wire covers the trunk that it shares with others, so
        // that all of it stands out. Selected wires come last.
        for selected in [false, true] {
            layers.for_each(
                |layer| layer.routes.iter().collect(),
                |painter, (i, path)| {
                    let (state, style) = &wires[i];
                    if state.is_highlighted() && state.selected == selected {
                        self.line(painter, path.points(), style, arrow);
                        self.arrowhead(path.target(), arrow, style);
                    }
                },
            );
        }
        layers.for_each(
            |layer| layer.trunks.junctions.iter().collect(),
            |painter, &Junction { position, wire }| {
                let position = self.transform.to_screen(position);
                let radius = font_size * 0.25 * self.transform.scale();
                painter.circle_filled(position, radius, wires[wire].1.color);
            },
        );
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
            occupied: self.occupied,
        });
    }

    /// Returns the style of a wire with its highlight.
    fn highlighted_style(&self, wire: &WireOf<'_, D>, state: ItemState) -> WireStyle {
        let style = self.appearance.wire_style(wire, self.visuals);
        style.highlighted(state, self.visuals)
    }

    /// Returns the height of labels in canvas units.
    fn label_size(&self) -> f32 {
        valid_font_size(self.appearance.font_size()) * SMALL_TEXT
    }

    /// Returns whether labels stand beside their wires in this view, for the smallest
    /// zoom that the application chose.
    pub(crate) fn shows_labels(&self, zoom: f32) -> bool {
        let scale = self.transform.scale();
        scale >= zoom && self.label_size() * scale >= MIN_TEXT_SIZE
    }

    /// Returns the places of the labels. Follows [`blocks`](Paint::blocks) and
    /// [`wires`](Paint::wires), which find the occupied areas.
    pub(crate) fn place_labels<'c>(&self, cache: &'c mut LabelCache) -> &'c WireLabels {
        cache.update(
            self.scene,
            self.routes,
            self.label_size(),
            |text| text_width(self.painter, text),
            &self.occupied.rects(),
        )
    }

    /// Returns whether the label of a wire stands beside it or a wire that shares it.
    pub(crate) fn has_place(&self, labels: &LabelCache, wire: &D::WireId) -> bool {
        let index = self.index(wire);
        index.is_some_and(|index| !labels.is_left_out(index))
    }

    /// Paints labels beside their wires, dimmed while the user draws a wire. A
    /// highlighted wire gives a shared label its style.
    pub(crate) fn labels(
        &self,
        labels: &[WireLabel],
        dimmed: bool,
        state: impl Fn(&D::WireId) -> ItemState,
    ) {
        let painter = if dimmed {
            self.dimmed_painter()
        } else {
            self.painter.clone()
        };
        for label in labels {
            let wires = label.wires.iter().map(|&i| &self.scene.wires()[i]);
            let wires = wires.map(|wire| (wire, state(&wire.id)));
            // `min_by_key` returns the first of equal elements.
            let highlighted = wires.min_by_key(|(_, state)| (!state.selected, !state.hovered));
            if let Some((wire, state)) = highlighted {
                self.label(
                    &painter,
                    wire,
                    state,
                    label.place,
                    LabelPosition::BesideWire,
                );
            }
        }
    }

    /// Paints the label of the wire under the pointer beside the pointer.
    pub(crate) fn label_at_pointer(&self, id: &D::WireId, state: ItemState, pointer: Pos2) {
        let Some(wire) = self.scene.wire(id) else {
            return;
        };
        let Some(text) = wire.label() else {
            return;
        };
        let scale = self.transform.scale();
        let size = (self.label_size() * scale).max(MIN_POINTER_LABEL);
        let extent = vec2(text_width(self.painter, text) * size, size);
        let corner = beside_pointer(pointer, extent, self.painter.clip_rect());
        let place = TextPlace {
            position: self.transform.to_canvas(corner + vec2(0.0, extent.y * 0.5)),
            align: TextAlign::Start,
            direction: TextDirection::Level,
            size: size / scale,
            width: extent.x / scale,
        };
        self.label(self.painter, wire, state, place, LabelPosition::AtPointer);
    }

    fn label(
        &self,
        painter: &Painter,
        wire: &WireOf<'_, D>,
        state: ItemState,
        place: TextPlace,
        position: LabelPosition,
    ) {
        if let Some(text) = wire.label() {
            self.appearance.paint_label(&LabelPainter {
                painter,
                transform: self.transform,
                wire,
                text,
                place,
                position,
                style: &self.highlighted_style(wire, state),
                visuals: self.visuals,
            });
        }
    }

    fn line(&self, painter: &Painter, points: &[Point], style: &WireStyle, arrow: f32) {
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
                painter.add(Shape::line(points, stroke));
            }
            Some((dashes, gaps)) => {
                let shapes = Shape::dashed_line_with_offset(&points, stroke, &dashes, &gaps, 0.0);
                painter.extend(shapes);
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
        let color = |fits: bool| {
            if fits {
                accent(self.visuals)
            } else {
                self.visuals.error_fg_color
            }
        };
        for (port, &fits) in &wiring.allowed {
            // The arrowhead takes the place of the ring.
            if caught != Some(port) {
                self.port_ring(port, color(fits));
            }
        }
        let fits = caught.is_none_or(|port| wiring.allowed.get(port) != Some(&false));
        if let Some(Ok(anchor)) = caught.map(|port| self.scene.anchor(port)) {
            let center = self.transform.to_screen(anchor.position);
            let scale = self.transform.mark_scale();
            let stroke = Stroke::new(3.0 * scale, color(fits));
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
            let style = style.highlighted(selected, self.visuals);
            let style = WireStyle {
                color: if fits { style.color } else { color(false) },
                dash: if caught.is_some() {
                    vec![]
                } else {
                    vec![5.0, 4.0]
                },
                ..style
            };
            let arrow = valid_font_size(self.appearance.font_size()) * 0.65;
            self.line(self.painter, path.points(), &style, arrow);
            self.arrowhead(path.target(), arrow, &style);
        }
    }

    fn index(&self, id: &D::WireId) -> Option<usize> {
        self.scene.wires().iter().position(|wire| wire.id == *id)
    }

    /// Paints a ring around a port, with an arrowhead that shows the direction of
    /// the signal.
    pub(crate) fn port_ring(&self, port: &EndpointOf<D>, color: Color32) {
        if let Ok(port) = self.scene.port(port) {
            let anchor = port.anchor();
            let center = self.transform.to_screen(anchor.position);
            let scale = self.transform.mark_scale();
            let stroke = Stroke::new(2.0 * scale, color);
            let fill = self.visuals.panel_fill;
            self.painter
                .circle(center, PORT_RING_RADIUS * scale, fill, stroke);
            // The mark stands outside the block, and the ring is centred on its
            // edge.
            let length = PORT_RING_RADIUS * 0.6 * scale;
            let inwards = vec2(anchor.normal().x, anchor.normal().y) * (length * -0.5);
            let corners = port.mark(length / self.transform.scale());
            let corners = corners.map(|corner| self.transform.to_screen(corner) + inwards);
            let stroke = Stroke::new(1.5 * scale, color);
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

    /// Paints the frame of a widget at `rect` that has the keyboard focus.
    pub(crate) fn focus_frame(&self, rect: egui::Rect) {
        let stroke = Stroke::new(2.0, accent(self.visuals));
        self.painter
            .rect_stroke(rect, 0, stroke, StrokeKind::Inside);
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
        self.fixed == port || self.allowed.contains_key(&port)
    }

    /// Returns whether the wire starts at the block or can end there.
    fn concerns(&self, block: &BlockOf<'_, D>) -> bool {
        let mut ports = block.ports.iter();
        self.fixed.block == block.id
            || ports.any(|port| {
                let port = Endpoint::new(block.id.clone(), port.id.clone());
                self.allowed.contains_key(&port)
            })
    }
}

/// Returns the top left corner of a text of the size `extent` near the pointer: above
/// it on the right, where neither a horizontal nor a vertical wire under the pointer
/// runs through the text. Without room, the text moves to the left or below.
fn beside_pointer(pointer: Pos2, extent: egui::Vec2, clip: egui::Rect) -> Pos2 {
    let mut corner = pointer + vec2(POINTER_DISTANCE, -POINTER_DISTANCE - extent.y);
    if corner.x + extent.x > clip.max.x - POINTER_DISTANCE {
        corner.x = pointer.x - POINTER_DISTANCE - extent.x;
    }
    if corner.y < clip.min.y {
        corner.y = pointer.y + BELOW_POINTER;
    }
    corner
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
    fn label_at_the_pointer_covers_neither_pointer_nor_wire() {
        let clip = egui::Rect::from_min_size(pos2(10.0, 10.0), vec2(300.0, 200.0));
        let extent = vec2(60.0, 12.0);
        for (x, y) in [(100.0, 100.0), (305.0, 100.0), (100.0, 12.0), (305.0, 12.0)] {
            let pointer = pos2(x, y);
            let label = egui::Rect::from_min_size(beside_pointer(pointer, extent, clip), extent);
            assert!(clip.contains_rect(label), "{label:?}");
            assert!(!label.expand(6.0).x_range().contains(x), "{label:?}");
            assert!(!label.expand(6.0).y_range().contains(y), "{label:?}");
        }
    }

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
