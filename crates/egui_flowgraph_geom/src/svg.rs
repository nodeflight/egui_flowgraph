//! SVG export.

use std::borrow::Cow;
use std::fmt::Write;

use crate::{
    Anchor, Block, BlockOf, Diagram, PORT_MARK_LENGTH, Path, Point, PortName, PortRefOf, Rect,
    Router, Routes, Scene, Side, Stroke, TextAlign, TextDirection, TextPlace, Trunks, WireLabels,
    WireOf, place_wire_labels,
};

/// Appearance of the diagram `D` in the SVG export.
///
/// Every method has a default, so an implementation contains only what differs.
/// [`DefaultStyle`] changes nothing.
///
/// [`render_svg`] draws in this order: the background, the blocks with their
/// port names, the marks of open ports, the wires, the junction dots, the
/// arrowheads, the decorations of the wires, the wire labels, and the overlay.
///
/// # Example
///
/// ```
/// use egui_flowgraph_geom::*;
///
/// struct Triangles;
///
/// impl<D: Diagram> SvgStyle<D> for Triangles {
///     fn block(&self, block: &BlockOf<'_, D>) -> BlockBody {
///         let (min, max) = (block.rect.min(), block.rect.max());
///         BlockBody::Custom(format!(
///             r#"<path d="M{} {}V{}L{} {}Z" fill="none" stroke="black"/>"#,
///             min.x, min.y, max.y, max.x, block.rect.center().y,
///         ))
///     }
/// }
/// ```
pub trait SvgStyle<D: Diagram> {
    /// Returns the drawing of a block. Port names are added to it.
    fn block(&self, block: &BlockOf<'_, D>) -> BlockBody {
        let _ = block;
        BlockBody::Rectangle
    }

    /// Returns areas beyond the block that wire labels keep clear of, such as a text
    /// of [`BlockBody::Custom`] below the block. The default is empty.
    ///
    /// The export knows the name that it draws for [`BlockBody::Rectangle`], and the
    /// port names.
    fn occupied(&self, block: &BlockOf<'_, D>) -> Vec<Rect> {
        let _ = block;
        vec![]
    }

    /// Returns the style of a wire. A trunk shared by several wires has the
    /// style of one of them.
    fn wire(&self, wire: &WireOf<'_, D>) -> WireStyle {
        let _ = wire;
        WireStyle::default()
    }

    /// Returns whether an open arrowhead marks a port without a wire. The default marks
    /// every such port.
    fn marks_open_port(&self, port: &PortRefOf<'_, D>) -> bool {
        let _ = port;
        true
    }

    /// Returns the height of block names in canvas units. Port names, wire labels,
    /// arrowheads and the margin follow it. A value that is not positive and
    /// finite counts as the default of `12.0`.
    fn font_size(&self) -> f32 {
        DEFAULT_FONT_SIZE
    }

    /// Returns elements to draw on a wire, such as a badge; `None` adds
    /// nothing. Wire labels keep clear of their bounds.
    ///
    /// Called once for each wire with a path, including a wire that other wires
    /// cover completely. All decorations are drawn after all wires and
    /// arrowheads.
    fn decorate_wire(&self, wire: &WireOf<'_, D>, path: &Path) -> Option<SvgElements> {
        let _ = (wire, path);
        None
    }

    /// Returns elements to draw on top of the diagram, such as a legend or
    /// texts beside blocks; `None` adds nothing.
    ///
    /// `content` is the rectangle around everything drawn so far, decorations
    /// included and margin excluded. It does not include drawings of
    /// [`BlockBody::Custom`] beyond their block. It is `Rect::default()` if
    /// nothing is drawn.
    fn overlay(&self, scene: &Scene<'_, D>, content: Rect) -> Option<SvgElements> {
        let _ = (scene, content);
        None
    }

    /// Returns the SVG colour of the background, which fills the whole image,
    /// margin included; `None` leaves the image transparent.
    fn background(&self) -> Option<Cow<'static, str>> {
        None
    }
}

const DEFAULT_FONT_SIZE: f32 = 12.0;

/// [`SvgStyle`] with the defaults for every diagram.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DefaultStyle;

impl<D: Diagram> SvgStyle<D> for DefaultStyle {}

/// SVG elements with the area that they cover.
#[derive(Debug, Clone, PartialEq)]
pub struct SvgElements {
    /// SVG elements in canvas coordinates. An empty string adds nothing.
    ///
    /// The text is inserted without escaping or validation. The caller escapes
    /// names in it, for example with [`escape_xml`].
    pub elements: String,
    /// Rectangle in canvas coordinates that the view of the document includes,
    /// also if `elements` is empty. A rectangle that is not finite does not
    /// affect the view.
    pub bounds: Rect,
}

/// Drawing of a block.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum BlockBody {
    /// Rectangle with the name of the block. A name that does not fit between the
    /// port names stands below the block, or above it if only the bottom has
    /// ports.
    #[default]
    Rectangle,
    /// SVG elements in canvas coordinates, which replace rectangle and name.
    ///
    /// The text is inserted without escaping or validation. The caller escapes
    /// names in it, for example with [`escape_xml`]. Drawings beyond the
    /// rectangle of the block may be cut off at the edge of the image;
    /// [`SvgStyle::overlay`] can extend the view to include them.
    ///
    /// The export adds the port names. [`svg_port_names`] returns their places,
    /// so that the drawing can keep clear of them.
    Custom(String),
}

/// Appearance of a wire.
#[derive(Debug, Clone, PartialEq)]
pub struct WireStyle {
    /// SVG colour, such as `black` or `#1a7f37`.
    pub color: Cow<'static, str>,
    /// Line width in canvas units.
    pub width: f32,
    /// Lengths of dashes and gaps in canvas units; empty for a solid line.
    pub dash: Vec<f32>,
}

impl Default for WireStyle {
    fn default() -> Self {
        Self {
            color: Cow::Borrowed("black"),
            width: 1.5,
            dash: vec![],
        }
    }
}

/// Returns an SVG document of the diagram.
///
/// The wires are routed by `router` as in [`Routes::update`]. The document
/// contains the blocks, the port names according to
/// [`Block::shows_port_names`](crate::Block::shows_port_names) at the places from
/// [`svg_port_names`], and the wires with arrowheads at the inputs and dots at
/// the junctions. An open arrowhead marks each port without a wire for which
/// [`SvgStyle::marks_open_port`] holds, see [`PortRef::mark`](crate::PortRef::mark).
///
/// The labels of the wires stand at the places from [`svg_wire_labels`]. A label
/// without a free place is missing. Behind a label that a wire crosses, an area in the
/// colour of the background, or in white, interrupts the wire.
///
/// `style` can add decorations of wires, an overlay and a background. The
/// background comes first, then blocks with port names, marks, wires, junction
/// dots, arrowheads, the decorations of all wires in the order of
/// [`Routes::iter`], the wire labels, and the overlay.
///
/// Equal input gives equal output, with one element per line, so exports of two
/// versions of a diagram can be compared as text. Blocks and wires without
/// finite coordinates are left out.
///
/// # Example
///
/// ```
/// # use egui_flowgraph_geom::*;
/// fn export<D: Diagram>(diagram: &D) -> String {
///     render_svg(&Scene::new(diagram), &MazeRouter::default(), &DefaultStyle)
/// }
/// ```
pub fn render_svg<D: Diagram>(
    scene: &Scene<'_, D>,
    router: &dyn Router,
    style: &impl SvgStyle<D>,
) -> String {
    let mut routes = Routes::new();
    routes.update(scene, router);
    let font = match style.font_size() {
        size if size.is_finite() && size > 0.0 => size,
        _ => DEFAULT_FONT_SIZE,
    };

    let mut canvas = Canvas {
        body: String::new(),
        bounds: None,
        font,
    };
    let mut occupied = vec![];
    for block in scene.blocks().iter().filter(|b| b.rect.is_finite()) {
        let port_names = svg_port_names(block, font);
        canvas.include(block.rect.min());
        canvas.include(block.rect.max());
        match style.block(block) {
            BlockBody::Rectangle => occupied.extend(canvas.rectangle(block, &port_names)),
            BlockBody::Custom(elements) => canvas.line(&elements),
        }
        for PortName { text, place, .. } in &port_names {
            canvas.text(place, text);
        }
        occupied.extend(style.occupied(block));
    }

    for port in scene.open_ports().filter(|p| p.block.rect.is_finite()) {
        if style.marks_open_port(&port) {
            canvas.mark(&port.mark(font * PORT_MARK_LENGTH));
        }
    }

    let trunks = Trunks::new(scene, &routes);
    for stroke in &trunks.strokes {
        canvas.stroke(stroke, &style.wire(&scene.wires()[stroke.wire]));
    }
    for junction in &trunks.junctions {
        let style = style.wire(&scene.wires()[junction.wire]);
        canvas.dot(junction.position, &style.color);
    }
    // Covered wires have no stroke and still end at an input.
    for (i, path) in routes.iter() {
        canvas.arrowhead(path.target(), &style.wire(&scene.wires()[i]).color);
    }
    for (i, path) in routes.iter() {
        if let Some(decoration) = style.decorate_wire(&scene.wires()[i], path) {
            canvas.elements(&decoration);
            occupied.push(decoration.bounds);
        }
    }
    let background = style.background();
    let labels = svg_wire_labels(scene, &routes, font, &occupied);
    for label in &labels.placed {
        let text = scene.wires()[label.wires[0]].label().unwrap_or_default();
        if trunks
            .strokes
            .iter()
            .any(|s| s.crosses(&label.place.rect()))
        {
            canvas.clear(&label.place.rect(), background.as_deref());
        }
        canvas.text(&label.place, text);
    }
    let content = canvas.bounds.unwrap_or_default();
    if let Some(overlay) = style.overlay(scene, content) {
        canvas.elements(&overlay);
    }
    canvas.finish(background.as_deref())
}

/// Returns the places of the port names of a block in the SVG export, for a block
/// name of the height `font_size`.
///
/// Calls [`Block::place_port_names`] with the size of port names in the export and
/// with [`svg_text_width`].
pub fn svg_port_names<'a, B, P, T>(
    block: &'a Block<'_, B, P, T>,
    font_size: f32,
) -> Vec<PortName<'a, P, T>> {
    block.place_port_names(font_size * 0.75, svg_text_width)
}

/// Returns the places of the wire labels in the SVG export, for block names of the
/// height `font_size`.
///
/// Calls [`place_wire_labels`] with the size of labels in the export and with
/// [`svg_text_width`]. [`render_svg`] passes as `occupied` the block names outside
/// their blocks, [`SvgStyle::occupied`] and the bounds of all wire decorations.
pub fn svg_wire_labels<D: Diagram>(
    scene: &Scene<'_, D>,
    routes: &Routes<D::WireId>,
    font_size: f32,
    occupied: &[Rect],
) -> WireLabels {
    place_wire_labels(scene, routes, font_size * 0.75, svg_text_width, occupied)
}

/// Returns the width of a text at the size `1.0`, as the SVG export assumes it.
///
/// The width is an estimate for a common sans-serif font, because the program
/// that shows the image chooses the font.
pub fn svg_text_width(text: &str) -> f32 {
    text.chars().count() as f32 * 0.58
}

/// Replaces characters that have a meaning in XML, for use in text and in
/// quoted attributes. Characters that XML does not allow become U+FFFD.
pub fn escape_xml(text: &str) -> Cow<'_, str> {
    let replacement = |c: char| match c {
        '&' => Some("&amp;"),
        '<' => Some("&lt;"),
        '>' => Some("&gt;"),
        '"' => Some("&quot;"),
        '\'' => Some("&#39;"),
        '\t' | '\n' | '\r' => None,
        '\0'..='\x1f' | '\u{fffe}' | '\u{ffff}' => Some("\u{fffd}"),
        _ => None,
    };
    if !text.chars().any(|c| replacement(c).is_some()) {
        return Cow::Borrowed(text);
    }
    let mut escaped = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        match replacement(c) {
            Some(replacement) => escaped.push_str(replacement),
            None => escaped.push(c),
        }
    }
    Cow::Owned(escaped)
}

struct Canvas {
    body: String,
    /// Rectangle around the content; `None` while the canvas is empty.
    bounds: Option<Rect>,
    font: f32,
}

impl Canvas {
    fn include(&mut self, point: Point) {
        let bounds = self.bounds.unwrap_or(Rect::from_corners(point, point));
        let (min, max) = (bounds.min(), bounds.max());
        self.bounds = Some(Rect::from_corners(
            Point::new(min.x.min(point.x), min.y.min(point.y)),
            Point::new(max.x.max(point.x), max.y.max(point.y)),
        ));
    }

    fn line(&mut self, element: &str) {
        self.body.push_str(element);
        self.body.push('\n');
    }

    fn elements(&mut self, elements: &SvgElements) {
        let bounds = elements.bounds;
        if bounds.is_finite() {
            self.include(bounds.min());
            self.include(bounds.max());
        }
        if !elements.elements.is_empty() {
            self.line(&elements.elements);
        }
    }

    /// Draws the default body, and returns the area of a name outside the block.
    fn rectangle<B, P, T>(
        &mut self,
        block: &Block<'_, B, P, T>,
        port_names: &[PortName<'_, P, T>],
    ) -> Option<Rect> {
        let (rect, name) = (block.rect, &*block.name);
        let (min, size) = (rect.min(), rect.size());
        self.line(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="white" stroke="black" stroke-width="1.5"/>"#,
            number(min.x),
            number(min.y),
            number(size.x),
            number(size.y),
        ));
        let center = rect.center();
        let mut place = TextPlace {
            position: center,
            align: TextAlign::Middle,
            direction: TextDirection::Level,
            size: self.font,
            width: svg_text_width(name) * self.font,
        };
        let covered = place.rect();
        let fits = covered.size().x <= size.x
            && covered.size().y <= size.y
            && !port_names
                .iter()
                .any(|other| covered.overlaps(&other.place.rect()));
        // Beyond the marks of ports.
        let distance = |side| {
            let marks = if block.has_port_on(side) {
                PORT_MARK_LENGTH
            } else {
                0.0
            };
            self.font * (0.8 + marks)
        };
        place.position.y = if fits {
            center.y
        } else if block.has_port_on(Side::Bottom) && !block.has_port_on(Side::Top) {
            rect.min().y - distance(Side::Top)
        } else {
            rect.max().y + distance(Side::Bottom)
        };
        self.text(&place, name);
        (!fits && !name.is_empty()).then(|| place.rect())
    }

    /// Covers the lines behind a text.
    fn clear(&mut self, rect: &Rect, background: Option<&str>) {
        let (min, size) = (rect.min(), rect.size());
        self.line(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{}"/>"#,
            number(min.x),
            number(min.y),
            number(size.x),
            number(size.y),
            escape_xml(background.unwrap_or("white")),
        ));
    }

    fn text(&mut self, place: &TextPlace, text: &str) {
        if text.is_empty() {
            return;
        }
        let covered = place.rect();
        self.include(covered.min());
        self.include(covered.max());
        let anchor = match place.align {
            TextAlign::Start => "start",
            TextAlign::Middle => "middle",
            TextAlign::End => "end",
        };
        let (x, y) = (number(place.position.x), number(place.position.y));
        let transform = match place.direction {
            TextDirection::Level => String::new(),
            TextDirection::Upright => format!(r#" transform="rotate(-90 {x} {y})""#),
        };
        // Renderers differ in their support of `dominant-baseline`.
        let baseline = place.position.y + place.size * 0.35;
        self.line(&format!(
            r#"<text x="{x}" y="{}" font-size="{}" text-anchor="{anchor}"{transform}>{}</text>"#,
            number(baseline),
            number(place.size),
            escape_xml(text),
        ));
    }

    fn stroke(&mut self, stroke: &Stroke, style: &WireStyle) {
        let mut points = stroke.points.clone();
        for &point in &points {
            self.include(point);
        }
        // The line ends inside the arrowhead, so that it does not widen the
        // tip.
        if let [.., before, end] = &mut points[..] {
            // The length of a finite segment can exceed the range of f32.
            let step = |from: f32, to: f32| f64::from(to) - f64::from(from);
            let (dx, dy) = (step(end.x, before.x), step(end.y, before.y));
            let length = dx.abs() + dy.abs();
            let cut = (f64::from(self.arrow_length()) * 0.5).min(length * 0.5) / length;
            let at = |from: f32, step: f64| (f64::from(from) + step * cut) as f32;
            *end = Point::new(at(end.x, dx), at(end.y, dy));
        }
        let points: Vec<String> = points
            .iter()
            .map(|p| format!("{},{}", number(p.x), number(p.y)))
            .collect();
        let dash: Vec<String> = style
            .dash
            .iter()
            .filter(|length| length.is_finite() && **length >= 0.0)
            .map(|&length| number(length))
            .collect();
        let dash = if dash.is_empty() {
            String::new()
        } else {
            format!(r#" stroke-dasharray="{}""#, dash.join(" "))
        };
        self.line(&format!(
            r#"<polyline points="{}" fill="none" stroke="{}" stroke-width="{}"{dash}/>"#,
            points.join(" "),
            escape_xml(&style.color),
            number(style.width.max(0.0)),
        ));
    }

    /// Draws the mark of a port without a wire.
    fn mark(&mut self, corners: &[Point; 3]) {
        for &corner in corners {
            self.include(corner);
        }
        let [a, tip, b] = corners.map(|p| format!("{} {}", number(p.x), number(p.y)));
        self.line(&format!(
            r#"<path d="M{a}L{tip}L{b}" fill="none" stroke="black" stroke-width="1.5"/>"#,
        ));
    }

    fn dot(&mut self, position: Point, color: &str) {
        self.line(&format!(
            r#"<circle cx="{}" cy="{}" r="{}" fill="{}"/>"#,
            number(position.x),
            number(position.y),
            number(self.font * 0.25),
            escape_xml(color),
        ));
    }

    const fn arrow_length(&self) -> f32 {
        self.font * 0.65
    }

    fn arrowhead(&mut self, target: Anchor, color: &str) {
        let normal = target.normal();
        let base = target.position + normal * self.arrow_length();
        let half = self.arrow_length() * 0.4;
        // The normal with its axes swapped is perpendicular to it.
        let (x, y) = (normal.y * half, normal.x * half);
        self.line(&format!(
            r#"<polygon points="{},{} {},{} {},{}" fill="{}"/>"#,
            number(target.position.x),
            number(target.position.y),
            number(base.x + x),
            number(base.y + y),
            number(base.x - x),
            number(base.y - y),
            escape_xml(color),
        ));
    }

    fn finish(self, background: Option<&str>) -> String {
        let bounds = self.bounds.unwrap_or_default();
        // The size of a finite rectangle can exceed the range of f32.
        let wide = |p: Point| (f64::from(p.x), f64::from(p.y));
        let ((x0, y0), (x1, y1)) = (wide(bounds.min()), wide(bounds.max()));
        let margin = f64::from(self.font);
        let (x, y) = (x0 - margin, y0 - margin);
        let (width, height) = (x1 - x0 + 2.0 * margin, y1 - y0 + 2.0 * margin);
        let [x, y, width, height] = [x, y, width, height].map(number);
        let mut document = String::with_capacity(self.body.len() + 256);
        let _ = writeln!(
            document,
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{x} {y} {width} {height}" width="{width}" height="{height}" font-family="sans-serif">"#,
        );
        if let Some(color) = background {
            let _ = writeln!(
                document,
                r#"<rect x="{x}" y="{y}" width="{width}" height="{height}" fill="{}"/>"#,
                escape_xml(color),
            );
        }
        document.push_str(&self.body);
        document.push_str("</svg>\n");
        document
    }
}

/// Formats a number with up to two decimals. Values that are not finite, which
/// SVG cannot express, become zero.
fn number(value: impl Into<f64>) -> String {
    let value: f64 = value.into();
    if !value.is_finite() {
        return "0".into();
    }
    let text = format!("{value:.2}");
    match text.trim_end_matches('0').trim_end_matches('.') {
        "-0" => "0".into(),
        text => text.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Rng, TestDiagram};
    use crate::{CanConnect, Direction, Orientation, Port, SimpleRouter};

    fn svg(diagram: &TestDiagram, style: &impl SvgStyle<TestDiagram>) -> String {
        render_svg(&Scene::new(diagram), &SimpleRouter::default(), style)
    }

    #[test]
    fn document_lists_blocks_names_wires_and_arrowheads() {
        let mut diagram = TestDiagram::default();
        diagram.block(0.0, 0.0);
        diagram.block(100.0, 0.0);
        diagram.wire(0, 1);
        diagram.blocks[1].name = "Gain".into();
        let expected = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-18 -27.6 176 65.6" width="176" height="65.6" font-family="sans-serif">
<rect x="0" y="0" width="40" height="20" fill="white" stroke="black" stroke-width="1.5"/>
<text x="20" y="-5.4" font-size="12" text-anchor="middle">Block 0</text>
<text x="1.8" y="11.57" font-size="4.5" text-anchor="start">in</text>
<text x="1.8" y="16.58" font-size="4.5" text-anchor="start">low</text>
<text x="20" y="17.26" font-size="4.5" text-anchor="middle">trim</text>
<rect x="100" y="0" width="40" height="20" fill="white" stroke="black" stroke-width="1.5"/>
<text x="120" y="-5.4" font-size="12" text-anchor="middle">Gain</text>
<text x="101.8" y="11.57" font-size="4.5" text-anchor="start">in</text>
<text x="101.8" y="16.58" font-size="4.5" text-anchor="start">low</text>
<text x="120" y="17.26" font-size="4.5" text-anchor="middle">trim</text>
<path d="M-6 5.8L0 10L-6 14.2" fill="none" stroke="black" stroke-width="1.5"/>
<path d="M-6 10.8L0 15L-6 19.2" fill="none" stroke="black" stroke-width="1.5"/>
<path d="M24.2 26L20 20L15.8 26" fill="none" stroke="black" stroke-width="1.5"/>
<path d="M94 10.8L100 15L94 19.2" fill="none" stroke="black" stroke-width="1.5"/>
<path d="M124.2 26L120 20L115.8 26" fill="none" stroke="black" stroke-width="1.5"/>
<path d="M140 14.2L146 10L140 5.8" fill="none" stroke="black" stroke-width="1.5"/>
<polyline points="40,10 96.1,10" fill="none" stroke="black" stroke-width="1.5"/>
<polygon points="100,10 92.2,6.88 92.2,13.12" fill="black"/>
</svg>
"#;
        // The single output has no name. The port names have the smallest size,
        // because the inputs are 5 apart. The names of the blocks do not fit
        // between them, and the bottom has a port.
        assert_eq!(svg(&diagram, &DefaultStyle), expected);
    }

    #[test]
    fn a_style_leaves_out_the_mark_of_a_port_only() {
        struct Outputs;
        impl SvgStyle<TestDiagram> for Outputs {
            fn marks_open_port(&self, port: &PortRefOf<'_, TestDiagram>) -> bool {
                port.port.direction == Direction::Output
            }
        }
        let mut diagram = TestDiagram::default();
        diagram.block(0.0, 0.0);
        let all = svg(&diagram, &DefaultStyle);
        let some = svg(&diagram, &Outputs);
        // The first line has the size of the view, which includes the marks.
        let left_out = all.lines().skip(1).filter(|line| !some.contains(line));
        let left_out: Vec<_> = left_out.collect();
        // The three inputs of the block.
        assert_eq!(left_out.len(), 3);
        assert!(left_out.iter().all(|line| line.starts_with("<path")));
        assert!(some.lines().skip(1).all(|line| all.contains(line)));
    }

    #[test]
    fn a_port_shows_its_text_in_place_of_the_name() {
        let rect = Rect::from_corners(Point::default(), Point::new(40.0, 40.0));
        let ports = ["-", ""].map(|text| Port::input(0, "name", 0.5, ()).with_text(text));
        let block = Block::<u8, u8, ()>::new(0, "B", rect, Orientation::Right, ports)
            .with_port_names(crate::PortNames::All);
        let names = svg_port_names(&block, 12.0);
        assert_eq!(names.len(), 1);
        assert_eq!(names[0].port.drawn_text(), "-");
        assert_eq!(names[0].place.width, 9.0 * 0.58);
    }

    #[test]
    fn crowded_names_are_upright_and_inside_the_view() {
        let ports = [0.4, 0.6].map(|at| Port::input(0, "long name", at, ()).on_side(Side::Top));
        // The names are 46.98 long at the normal size, and 23.49 at half of it.
        let rect = Rect::from_corners(Point::default(), Point::new(100.0, 30.0));
        let block = Block::<u8, u8, ()>::new(0, "B", rect, Orientation::Right, ports);
        let names = svg_port_names(&block, 12.0);
        let mut canvas = Canvas {
            body: String::new(),
            bounds: None,
            font: 12.0,
        };
        for PortName { text, place, .. } in &names {
            canvas.text(place, text);
        }
        let expected = r#"<text x="40" y="3.38" font-size="4.5" text-anchor="end" transform="rotate(-90 40 1.8)">long name</text>
<text x="60" y="3.38" font-size="4.5" text-anchor="end" transform="rotate(-90 60 1.8)">long name</text>
"#;
        assert_eq!(canvas.body, expected);
        let bounds = canvas.bounds.unwrap();
        assert_eq!(bounds, names[0].place.rect().union(&names[1].place.rect()));
        assert!((bounds.max().y - 25.29).abs() < 1e-3, "{bounds:?}");
        assert!(rect.contains_rect(&bounds));
    }

    fn render_single(diagram: &impl Diagram) -> String {
        render_svg(
            &Scene::new(diagram),
            &SimpleRouter::default(),
            &DefaultStyle,
        )
    }

    /// Returns a diagram of one block of 100 by 40 with one input, whose name is
    /// drawn.
    fn single(name: &'static str, side: Side, offset: f32) -> impl Diagram {
        struct Single(Port<'static, u8, ()>);
        impl Diagram for Single {
            type BlockId = u8;
            type PortId = u8;
            type WireId = u8;
            type PortType = ();
            fn blocks(&self) -> impl Iterator<Item = crate::BlockOf<'_, Self>> {
                let rect = Rect::from_corners(Point::default(), Point::new(100.0, 40.0));
                let ports = [self.0.clone()];
                let block = Block::new(0, "B", rect, Orientation::Right, ports);
                [block.with_port_names(crate::PortNames::All)].into_iter()
            }
            fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
                std::iter::empty()
            }
            fn can_connect(
                &self,
                _: crate::PortRefOf<'_, Self>,
                _: crate::PortRefOf<'_, Self>,
                _: Option<&u8>,
            ) -> CanConnect {
                CanConnect::No
            }
        }
        Single(Port::input(0, name, offset, ()).on_side(side))
    }

    #[test]
    fn view_contains_a_name_that_leaves_its_block() {
        // 78.3 long, centred on the corner.
        let svg = render_single(&single("fifteen letters", Side::Top, 0.0));
        assert!(svg.contains(">fifteen letters</text>"), "{svg}");
        let view = svg.split("viewBox=\"").nth(1).unwrap();
        let left: f32 = view.split(' ').next().unwrap().parse().unwrap();
        assert!(left <= -39.15, "{left}");
    }

    #[test]
    fn long_names_are_drawn_shortened() {
        let name = "a name that is much too long for this block";
        let svg = render_single(&single(name, Side::Left, 0.5));
        // 100 - 2 * 1.8 leave room for 36 characters of 2.61.
        let expected = ">a name that is much too long for th\u{2026}</text>";
        assert!(svg.contains(expected), "{svg}");
        assert!(!svg.contains(name));
    }

    #[test]
    fn output_is_repeatable() {
        let mut rng = Rng::new(7);
        let diagram = TestDiagram::random(&mut rng, 20, 60);
        let first = svg(&diagram, &DefaultStyle);
        for _ in 0..5 {
            assert_eq!(svg(&diagram, &DefaultStyle), first);
        }
        assert_eq!(first.matches("<polygon").count(), 60);
    }

    #[test]
    fn text_and_attributes_are_escaped() {
        struct Style;
        impl SvgStyle<TestDiagram> for Style {
            fn wire(&self, _: &WireOf<'_, TestDiagram>) -> WireStyle {
                WireStyle {
                    color: r#"red" onload="x"#.into(),
                    width: f32::NAN,
                    dash: vec![4.0, f32::NAN, -1.0, 2.5],
                }
            }
        }
        let mut diagram = TestDiagram::default();
        diagram.block(0.0, 0.0);
        diagram.blocks[0].name = "a<b>&'\u{1}".into();
        diagram.wire(0, 0);
        let svg = svg(&diagram, &Style);
        assert!(
            svg.contains(">a&lt;b&gt;&amp;&#39;\u{fffd}</text>"),
            "{svg}"
        );
        assert!(
            svg.contains(r#"stroke="red&quot; onload=&quot;x""#),
            "{svg}"
        );
        assert!(svg.contains(r#"stroke-dasharray="4 2.5""#), "{svg}");
        assert!(!svg.contains("NaN"), "{svg}");
    }

    #[test]
    fn custom_body_replaces_rectangle_and_name() {
        struct Style;
        impl SvgStyle<TestDiagram> for Style {
            fn block(&self, block: &BlockOf<'_, TestDiagram>) -> BlockBody {
                match block.id {
                    0 => BlockBody::Custom("<circle r=\"5\"/>".into()),
                    _ => BlockBody::Rectangle,
                }
            }
        }
        let mut diagram = TestDiagram::default();
        diagram.block(0.0, 0.0);
        diagram.block(100.0, 0.0);
        let svg = svg(&diagram, &Style);
        assert!(svg.contains("\n<circle r=\"5\"/>\n"));
        assert!(!svg.contains("Block 0") && svg.contains("Block 1"));
        assert_eq!(svg.matches("<rect").count(), 1);
    }

    #[test]
    fn empty_and_non_finite_input_gives_a_document() {
        let mut diagram = TestDiagram::default();
        assert_eq!(
            svg(&diagram, &DefaultStyle),
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"-12 -12 24 24\" \
             width=\"24\" height=\"24\" font-family=\"sans-serif\">\n</svg>\n"
        );
        diagram.block(0.0, 0.0);
        diagram.block(0.0, 0.0);
        diagram.wire(0, 1);
        let nan = Point::new(f32::NAN, f32::NAN);
        diagram.blocks[1].rect = Rect::from_corners(nan, nan);
        let one = svg(&diagram, &DefaultStyle);
        assert_eq!(one.matches("<rect").count(), 1);
        assert!(!one.contains("<polyline"));

        let (min, max) = (
            Point::new(f32::MIN, f32::MIN),
            Point::new(f32::MAX, f32::MAX),
        );
        diagram.blocks[1].rect = Rect::from_corners(min, max);
        let huge = svg(&diagram, &DefaultStyle);
        assert!(!huge.contains("inf") && !huge.contains("NaN"), "{huge}");
    }

    /// Returns an element named `tag` that covers the square from `min` to `max`.
    fn elements(tag: &str, min: f32, max: f32) -> Option<SvgElements> {
        Some(SvgElements {
            elements: format!("<{tag}/>"),
            bounds: Rect::from_corners(Point::new(min, min), Point::new(max, max)),
        })
    }

    #[test]
    fn decorations_follow_arrowheads_for_every_wire() {
        struct Style;
        impl SvgStyle<TestDiagram> for Style {
            fn decorate_wire(
                &self,
                wire: &WireOf<'_, TestDiagram>,
                path: &Path,
            ) -> Option<SvgElements> {
                let target = path.target().position;
                Some(SvgElements {
                    elements: format!("<g id=\"w{}\"/>", wire.id),
                    bounds: Rect::from_corners(target, target),
                })
            }
        }
        let mut diagram = TestDiagram::default();
        diagram.block(0.0, 0.0);
        diagram.block(100.0, 0.0);
        diagram.wire(0, 1);
        diagram.wire(0, 1);
        let svg = svg(&diagram, &Style);
        assert_eq!(svg.matches("<polyline").count(), 1, "{svg}");
        assert_eq!(svg.matches("<g id=").count(), 2, "{svg}");
        let last_arrowhead = svg.rfind("<polygon").unwrap();
        assert!(last_arrowhead < svg.find("<g id=").unwrap(), "{svg}");
    }

    /// Two blocks with a wire at `y = 10`, which has the label `text`.
    fn labelled(text: &str) -> TestDiagram {
        let mut diagram = TestDiagram::default();
        diagram.block(0.0, 0.0);
        diagram.block(200.0, 0.0);
        diagram.labelled_wire(0, 1, text);
        diagram
    }

    #[test]
    fn labels_are_escaped_and_follow_the_arrowheads() {
        let plain = svg(&labelled(""), &DefaultStyle);
        let label = r#"<text x="120" y="5.95" font-size="9" text-anchor="middle">a&lt;b</text>"#;
        let expected = plain.replace("</svg>", &format!("{label}\n</svg>"));
        assert_eq!(svg(&labelled("a<b"), &DefaultStyle), expected);
    }

    #[test]
    fn wire_behind_a_label_is_interrupted() {
        struct Style;
        impl SvgStyle<TestDiagram> for Style {
            fn background(&self) -> Option<Cow<'static, str>> {
                Some("ivory".into())
            }
        }
        // Without room beside the crossing.
        let mut diagram = labelled("a text of twenty-nine letters");
        diagram.block(100.0, -200.0);
        diagram.block(100.0, 200.0);
        diagram.wire(2, 3);
        let bends = vec![Point::new(150.0, -190.0), Point::new(150.0, 150.0)];
        diagram.wires[1].bends = bends;
        let last = |svg: &str| -> Vec<String> {
            let lines: Vec<&str> = svg.lines().collect();
            let lines = lines[lines.len() - 3..].iter();
            lines.map(|line| (*line).to_owned()).collect()
        };
        let white = last(&svg(&diagram, &DefaultStyle));
        assert!(white[0].ends_with(r#"fill="white"/>"#), "{white:?}");
        assert!(white[1].contains("letters</text>"), "{white:?}");
        let ivory = last(&svg(&diagram, &Style));
        assert!(ivory[0].ends_with(r#"fill="ivory"/>"#), "{ivory:?}");
    }

    #[test]
    fn labels_keep_clear_of_names_and_decorations() {
        /// Areas of a custom body and of a decoration.
        struct Style(Vec<Rect>, Option<SvgElements>);
        impl SvgStyle<TestDiagram> for Style {
            fn occupied(&self, block: &BlockOf<'_, TestDiagram>) -> Vec<Rect> {
                if block.id == 0 {
                    self.0.clone()
                } else {
                    vec![]
                }
            }

            fn decorate_wire(&self, _: &WireOf<'_, TestDiagram>, _: &Path) -> Option<SvgElements> {
                self.1.clone()
            }
        }
        let has_label =
            |diagram: &TestDiagram, style: &Style| svg(diagram, style).contains("speed");
        let diagram = labelled("speed");
        let strip = Rect::from_corners(Point::new(40.0, -10.0), Point::new(200.0, 5.0));
        assert!(has_label(&diagram, &Style(vec![], None)));
        assert!(!has_label(&diagram, &Style(vec![strip], None)));
        let decoration = elements("decoration", -50.0, 300.0);
        assert!(!has_label(&diagram, &Style(vec![], decoration)));

        // The name of a block above the wire stands below that block.
        let mut diagram = labelled("speed");
        diagram.block(100.0, -40.0);
        diagram.blocks[2].orientation = Orientation::Down;
        diagram.blocks[2].name = "a name as long as the whole wire".into();
        assert!(!has_label(&diagram, &Style(vec![], None)));
    }

    #[test]
    fn overlay_follows_decorations_and_extends_the_view() {
        struct Style;
        impl SvgStyle<TestDiagram> for Style {
            fn decorate_wire(&self, _: &WireOf<'_, TestDiagram>, _: &Path) -> Option<SvgElements> {
                elements("decoration", -100.0, 0.0)
            }

            fn overlay(&self, _: &Scene<'_, TestDiagram>, content: Rect) -> Option<SvgElements> {
                assert_eq!(content.min(), Point::new(-100.0, -100.0));
                elements("overlay", 0.0, 300.0)
            }
        }
        let mut diagram = TestDiagram::default();
        diagram.block(0.0, 0.0);
        diagram.block(100.0, 0.0);
        diagram.wire(0, 1);
        let svg = svg(&diagram, &Style);
        assert!(
            svg.contains(r#"viewBox="-112 -112 424 424" width="424" height="424""#),
            "{svg}"
        );
        assert!(
            svg.ends_with("<decoration/>\n<overlay/>\n</svg>\n"),
            "{svg}"
        );
    }

    #[test]
    fn non_finite_bounds_leave_the_view() {
        struct Style;
        impl SvgStyle<TestDiagram> for Style {
            fn decorate_wire(&self, _: &WireOf<'_, TestDiagram>, _: &Path) -> Option<SvgElements> {
                elements("decoration", f32::NAN, f32::NAN)
            }

            fn overlay(&self, _: &Scene<'_, TestDiagram>, _: Rect) -> Option<SvgElements> {
                elements("overlay", f32::NEG_INFINITY, f32::INFINITY)
            }
        }
        let mut diagram = TestDiagram::default();
        diagram.block(0.0, 0.0);
        diagram.block(100.0, 0.0);
        diagram.wire(0, 1);
        let plain = svg(&diagram, &DefaultStyle);
        let svg = svg(&diagram, &Style);
        assert_eq!(svg.lines().next(), plain.lines().next());
        assert!(svg.contains("<decoration/>\n<overlay/>"), "{svg}");
        assert!(!svg.contains("NaN") && !svg.contains("inf"), "{svg}");
    }

    #[test]
    fn background_is_first_and_fills_the_view() {
        struct Style;
        impl SvgStyle<TestDiagram> for Style {
            fn background(&self) -> Option<Cow<'static, str>> {
                Some(r#"a"<b"#.into())
            }
        }
        let mut diagram = TestDiagram::default();
        diagram.block(0.0, 0.0);
        let svg = svg(&diagram, &Style);
        let mut lines = svg.lines();
        let view = lines.next().unwrap();
        assert!(view.contains(r#"viewBox="-18 -27.6 76 65.6""#), "{svg}");
        assert_eq!(
            lines.next(),
            Some(r#"<rect x="-18" y="-27.6" width="76" height="65.6" fill="a&quot;&lt;b"/>"#),
        );
    }

    #[test]
    fn overlay_alone_defines_the_view_of_an_empty_diagram() {
        struct Style;
        impl SvgStyle<TestDiagram> for Style {
            fn overlay(&self, _: &Scene<'_, TestDiagram>, content: Rect) -> Option<SvgElements> {
                assert_eq!(content, Rect::default());
                elements("overlay", 100.0, 110.0)
            }
        }
        assert_eq!(
            svg(&TestDiagram::default(), &Style),
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"88 88 34 34\" \
             width=\"34\" height=\"34\" font-family=\"sans-serif\">\n<overlay/>\n</svg>\n"
        );
    }

    #[test]
    fn long_segment_keeps_its_end() {
        let mut canvas = Canvas {
            body: String::new(),
            bounds: None,
            font: DEFAULT_FONT_SIZE,
        };
        let points = vec![Point::new(f32::MIN, 5.0), Point::new(f32::MAX, 5.0)];
        canvas.stroke(&Stroke { wire: 0, points }, &WireStyle::default());
        let line = format!("{},5 {},5", number(f32::MIN), number(f32::MAX));
        assert!(canvas.body.contains(&line), "{}", canvas.body);
    }

    #[test]
    fn numbers_are_short() {
        assert_eq!(number(-0.001_f32), "0");
        assert_eq!(number(10.0_f32), "10");
        assert_eq!(number(1.25_f32), "1.25");
        assert_eq!(number(f32::NAN), "0");
    }
}
