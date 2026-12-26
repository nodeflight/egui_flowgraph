//! SVG export.

use std::borrow::Cow;
use std::fmt::Write;

use crate::{
    Anchor, Block, BlockOf, Diagram, PORT_MARK_LENGTH, Point, Rect, Router, Routes, Scene, Side,
    Stroke, Trunks, Vec2, WireOf,
};

/// Appearance of the diagram `D` in the SVG export.
///
/// Every method has a default, so an implementation contains only what differs.
/// [`DefaultStyle`] changes nothing.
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

    /// Returns the style of a wire. A trunk shared by several wires has the
    /// style of one of them.
    fn wire(&self, wire: &WireOf<'_, D>) -> WireStyle {
        let _ = wire;
        WireStyle::default()
    }

    /// Returns the height of block names in canvas units. Port names,
    /// arrowheads and the margin follow it. A value that is not positive and
    /// finite counts as the default of `12.0`.
    fn font_size(&self) -> f32 {
        DEFAULT_FONT_SIZE
    }
}

const DEFAULT_FONT_SIZE: f32 = 12.0;

/// [`SvgStyle`] with the defaults for every diagram.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DefaultStyle;

impl<D: Diagram> SvgStyle<D> for DefaultStyle {}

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
    /// rectangle of the block may be cut off at the edge of the image.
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
/// [`Block::shows_port_names`](crate::Block::shows_port_names), and the wires
/// with arrowheads at the inputs and dots at the junctions. An open arrowhead
/// marks each port without a wire, see [`PortRef::mark`](crate::PortRef::mark).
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
///     render_svg(&Scene::new(diagram), &SimpleRouter::default(), &DefaultStyle)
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
    for block in scene.blocks().iter().filter(|b| b.rect.is_finite()) {
        canvas.include(block.rect.min());
        canvas.include(block.rect.max());
        match style.block(block) {
            BlockBody::Rectangle => canvas.rectangle(block),
            BlockBody::Custom(elements) => canvas.line(&elements),
        }
        for port in &block.ports {
            if block.shows_port_names(port.direction) {
                canvas.port_name(block.anchor(port), &port.name);
            }
        }
    }

    for port in scene.open_ports().filter(|p| p.block.rect.is_finite()) {
        canvas.mark(&port.mark(font * PORT_MARK_LENGTH));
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
    canvas.finish()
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

/// Horizontal alignment of a text at its position.
#[derive(Clone, Copy)]
enum Align {
    Start,
    Middle,
    End,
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

    fn rectangle<B, P, T>(&mut self, block: &Block<'_, B, P, T>) {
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
        let ports = block.ports.iter();
        let mut port_names = ports
            .filter(|port| block.shows_port_names(port.direction))
            .map(|port| self.port_name_place(block.anchor(port), &port.name).0);
        let place = text_place(center, Align::Middle, self.font, name);
        let fits = place.size().x <= size.x
            && place.size().y <= size.y
            && !port_names.any(|other| place.overlaps(&other));
        // Beyond the marks of ports.
        let distance = |side| {
            let marks = if block.has_port_on(side) {
                PORT_MARK_LENGTH
            } else {
                0.0
            };
            self.font * (0.8 + marks)
        };
        let y = if fits {
            center.y
        } else if block.has_port_on(Side::Bottom) && !block.has_port_on(Side::Top) {
            rect.min().y - distance(Side::Top)
        } else {
            rect.max().y + distance(Side::Bottom)
        };
        self.text(Point::new(center.x, y), Align::Middle, self.font, name);
    }

    fn port_name(&mut self, anchor: Anchor, name: &str) {
        let (_, position, align, size) = self.port_name_place(anchor, name);
        self.text(position, align, size, name);
    }

    /// Returns the rectangle of a port name, and the arguments of
    /// [`text`](Canvas::text) that draw it there.
    fn port_name_place(&self, anchor: Anchor, name: &str) -> (Rect, Point, Align, f32) {
        let size = self.font * 0.75;
        let align = match anchor.side {
            Side::Left => Align::Start,
            Side::Right => Align::End,
            Side::Top | Side::Bottom => Align::Middle,
        };
        let inset = match anchor.side {
            Side::Left | Side::Right => size * 0.4,
            Side::Top | Side::Bottom => size * 0.7,
        };
        let position = anchor.position + anchor.normal() * -inset;
        (
            text_place(position, align, size, name),
            position,
            align,
            size,
        )
    }

    /// Draws a text that is vertically centred on `position`.
    fn text(&mut self, position: Point, align: Align, size: f32, text: &str) {
        if text.is_empty() {
            return;
        }
        let place = text_place(position, align, size, text);
        self.include(place.min());
        self.include(place.max());
        let anchor = match align {
            Align::Start => "start",
            Align::Middle => "middle",
            Align::End => "end",
        };
        // Renderers differ in their support of `dominant-baseline`.
        let baseline = position.y + size * 0.35;
        self.line(&format!(
            r#"<text x="{}" y="{}" font-size="{}" text-anchor="{anchor}">{}</text>"#,
            number(position.x),
            number(baseline),
            number(size),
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
            let (dx, dy) = (before.x - end.x, before.y - end.y);
            let length = dx.abs() + dy.abs();
            let cut = (self.arrow_length() * 0.5).min(length * 0.5) / length;
            *end = Point::new(end.x + dx * cut, end.y + dy * cut);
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

    fn finish(self) -> String {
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
        document.push_str(&self.body);
        document.push_str("</svg>\n");
        document
    }
}

/// Returns the rectangle of a text that is vertically centred on `position`. The
/// width is an estimate for a common sans-serif font.
fn text_place(position: Point, align: Align, size: f32, text: &str) -> Rect {
    let width = text.chars().count() as f32 * size * 0.58;
    let left = match align {
        Align::Start => 0.0,
        Align::Middle => width * 0.5,
        Align::End => width,
    };
    let min = Point::new(position.x - left, position.y - size * 0.5);
    Rect::from_min_size(min, Vec2::new(width, size))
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
    use crate::SimpleRouter;
    use crate::testing::{Rng, TestDiagram};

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
<text x="3.6" y="13.15" font-size="9" text-anchor="start">in</text>
<text x="3.6" y="18.15" font-size="9" text-anchor="start">low</text>
<text x="20" y="16.85" font-size="9" text-anchor="middle">trim</text>
<rect x="100" y="0" width="40" height="20" fill="white" stroke="black" stroke-width="1.5"/>
<text x="120" y="-5.4" font-size="12" text-anchor="middle">Gain</text>
<text x="103.6" y="13.15" font-size="9" text-anchor="start">in</text>
<text x="103.6" y="18.15" font-size="9" text-anchor="start">low</text>
<text x="120" y="16.85" font-size="9" text-anchor="middle">trim</text>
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
        // The single output has no name. The names of the blocks do not fit between
        // the port names, and the bottom has a port.
        assert_eq!(svg(&diagram, &DefaultStyle), expected);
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

    #[test]
    fn numbers_are_short() {
        assert_eq!(number(-0.001_f32), "0");
        assert_eq!(number(10.0_f32), "10");
        assert_eq!(number(1.25_f32), "1.25");
        assert_eq!(number(f32::NAN), "0");
    }
}
