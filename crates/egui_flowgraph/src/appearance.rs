//! Drawing that the application can replace: block bodies, wire styles and
//! decorations.

use egui::{Align2, Color32, FontId, Painter, Pos2, Stroke, StrokeKind, Visuals, vec2};

use crate::Transform;
use crate::geom::{Anchor, BlockOf, Diagram, PORT_MARK_LENGTH, Path, Point, Rect, Side, WireOf};

const DEFAULT_FONT_SIZE: f32 = 12.0;

/// Line width of blocks and wires, in canvas units.
const LINE_WIDTH: f32 = 1.5;

/// Line width of selected items relative to the normal width.
const SELECTED_WIDTH: f32 = 1.6;

/// Smallest line width on the screen, in points. Thinner lines fade out.
const MIN_LINE_WIDTH: f32 = 0.6;

/// Text below this height in points is not legible and is left out.
const MIN_TEXT_SIZE: f32 = 3.0;

/// Appearance of the diagram `D` in the widget.
///
/// Every method has a default, so an implementation contains only what differs.
/// [`DefaultAppearance`] changes nothing. The methods run for every item in
/// every frame.
///
/// # Example
///
/// ```
/// use egui_flowgraph::geom::{Diagram, WireOf};
/// use egui_flowgraph::{Appearance, BlockPainter, WirePainter, WireStyle, egui};
///
/// /// Round blocks and dashed wires with a badge near the input.
/// struct Round;
///
/// impl<D: Diagram> Appearance<D> for Round {
///     fn paint_block(&self, block: &BlockPainter<'_, D>) {
///         let rect = block.rect();
///         let radius = rect.width().min(rect.height()) / 2.0;
///         let painter = block.painter;
///         painter.circle(rect.center(), radius, block.fill(), block.stroke());
///         block.name_below();
///     }
///
///     fn wire_style(&self, _wire: &WireOf<'_, D>, visuals: &egui::Visuals) -> WireStyle {
///         WireStyle {
///             dash: vec![6.0, 3.0],
///             ..WireStyle::new(visuals)
///         }
///     }
///
///     fn decorate_wire(&self, wire: &WirePainter<'_, D>) {
///         let near_input = wire.path.point_at(wire.path.length() - 24.0);
///         wire.badge(near_input.position, "z\u{207b}\u{b9}", wire.style.color);
///     }
/// }
/// ```
pub trait Appearance<D: Diagram> {
    /// Paints a block. Port names are painted on top of it.
    ///
    /// The default is a rectangle with the name of the block.
    fn paint_block(&self, block: &BlockPainter<'_, D>) {
        block.paint_default();
    }

    /// Returns the style of a wire that is neither selected nor under the
    /// pointer. A trunk shared by several wires has the style of one of them.
    fn wire_style(&self, wire: &WireOf<'_, D>, visuals: &Visuals) -> WireStyle {
        let _ = wire;
        WireStyle::new(visuals)
    }

    /// Paints decorations of a wire, such as badges and markers, on top of all
    /// blocks and wires. The default paints none.
    fn decorate_wire(&self, wire: &WirePainter<'_, D>) {
        let _ = wire;
    }

    /// Returns the height of block names in canvas units. Port names,
    /// arrowheads and junction dots follow it. A value that is not positive and
    /// finite counts as the default of `12.0`.
    fn font_size(&self) -> f32 {
        DEFAULT_FONT_SIZE
    }
}

/// [`Appearance`] with the defaults for every diagram.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DefaultAppearance;

impl<D: Diagram> Appearance<D> for DefaultAppearance {}

pub(crate) fn valid_font_size(size: f32) -> f32 {
    if size.is_finite() && size > 0.0 {
        size
    } else {
        DEFAULT_FONT_SIZE
    }
}

/// Relation of a block or wire to the user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ItemState {
    /// The item is part of the selection.
    pub selected: bool,
    /// The item is under the pointer.
    pub hovered: bool,
}

impl ItemState {
    pub(crate) const fn is_highlighted(self) -> bool {
        self.selected || self.hovered
    }

    fn color(self, normal: Color32, visuals: &Visuals) -> Color32 {
        let accent = accent(visuals);
        match self {
            Self { selected: true, .. } => accent,
            Self { hovered: true, .. } => normal.lerp_to_gamma(accent, 0.6),
            _ => normal,
        }
    }

    const fn width(self, normal: f32) -> f32 {
        if self.selected {
            normal * SELECTED_WIDTH
        } else {
            normal
        }
    }
}

/// Returns the colour of selected items.
pub(crate) const fn accent(visuals: &Visuals) -> Color32 {
    // `selection.stroke` is close to the text colour in the dark theme.
    visuals.hyperlink_color
}

/// Returns the colour of lines and names.
pub(crate) fn ink(visuals: &Visuals) -> Color32 {
    visuals.widgets.inactive.text_color()
}

pub(crate) fn block_fill(visuals: &Visuals) -> Color32 {
    if visuals.dark_mode {
        visuals.widgets.inactive.weak_bg_fill
    } else {
        visuals.extreme_bg_color
    }
}

/// Appearance of a wire.
#[derive(Debug, Clone, PartialEq)]
pub struct WireStyle {
    /// Colour of the line, the arrowhead and the junction dots.
    pub color: Color32,
    /// Line width in canvas units.
    pub width: f32,
    /// Lengths of dashes and gaps in canvas units; empty for a solid line. An
    /// odd number of lengths is used twice.
    pub dash: Vec<f32>,
}

impl WireStyle {
    /// Creates the default style: a solid line in the colour of block outlines.
    pub fn new(visuals: &Visuals) -> Self {
        Self {
            color: ink(visuals),
            width: LINE_WIDTH,
            dash: vec![],
        }
    }

    pub(crate) fn highlighted(self, state: ItemState, visuals: &Visuals) -> Self {
        Self {
            color: state.color(self.color, visuals),
            width: state.width(self.width),
            ..self
        }
    }

    pub(crate) fn stroke(&self, transform: &Transform) -> Stroke {
        line(self.width, self.color, transform)
    }
}

fn line(width: f32, color: Color32, transform: &Transform) -> Stroke {
    if width > 0.0 {
        Stroke::new((width * transform.scale()).max(MIN_LINE_WIDTH), color)
    } else {
        Stroke::NONE
    }
}

/// Block to paint, with the painter and the transform of the frame.
///
/// Painting is clipped to the widget. The methods paint in the style of the
/// default body and follow selection and hover.
#[non_exhaustive]
pub struct BlockPainter<'a, D: Diagram> {
    /// Painter in screen coordinates.
    pub painter: &'a Painter,
    /// Conversion between canvas and screen.
    pub transform: Transform,
    /// The block.
    pub block: &'a BlockOf<'a, D>,
    /// Selection and hover.
    pub state: ItemState,
    /// Colours of the current theme.
    pub visuals: &'a Visuals,
    /// Height of block names in canvas units.
    pub font_size: f32,
}

impl<D: Diagram> BlockPainter<'_, D> {
    /// Returns the rectangle of the block on the screen.
    pub fn rect(&self) -> egui::Rect {
        self.transform.rect_to_screen(self.block.rect)
    }

    /// Returns the background colour of blocks.
    pub fn fill(&self) -> Color32 {
        block_fill(self.visuals)
    }

    /// Returns the outline of the block, which shows selection and hover.
    pub fn stroke(&self) -> Stroke {
        let color = self.state.color(ink(self.visuals), self.visuals);
        line(self.state.width(LINE_WIDTH), color, &self.transform)
    }

    /// Returns the colour of names.
    pub fn text_color(&self) -> Color32 {
        ink(self.visuals)
    }

    /// Paints the default body: a rectangle with the name of the block. A name
    /// that does not fit between the port names stands below the block, or above
    /// it if only the bottom has ports.
    pub fn paint_default(&self) {
        self.outline();
        let size = self.block.rect.size();
        let name = text_size(
            self.painter,
            &self.transform,
            self.font_size,
            &self.block.name,
        );
        let center = self.block.rect.center();
        let corner = Point::new(center.x - name.x / 2.0, center.y - name.y / 2.0);
        let place = Rect::from_min_size(corner, crate::geom::Vec2::new(name.x, name.y));
        let covers_port_name = || self.port_names().any(|other| place.overlaps(&other));
        if name.x <= size.x && name.y <= size.y && !covers_port_name() {
            self.text(
                center,
                Align2::CENTER_CENTER,
                self.font_size,
                &self.block.name,
            );
        } else if self.block.has_port_on(Side::Bottom) && !self.block.has_port_on(Side::Top) {
            self.name_above();
        } else {
            self.name_below();
        }
    }

    /// Returns the rectangles of the drawn port names.
    fn port_names(&self) -> impl Iterator<Item = Rect> {
        let ports = self.block.ports.iter();
        let shown = ports.filter(|port| self.block.shows_port_names(port.direction));
        shown.map(|port| {
            let name = PortName::new(self.block.anchor(port), self.font_size);
            let size = text_size(self.painter, &self.transform, name.size, &port.name);
            let min = name.align.anchor_size(egui::Pos2::ZERO, size).min;
            let corner = Point::new(name.position.x + min.x, name.position.y + min.y);
            Rect::from_min_size(corner, crate::geom::Vec2::new(size.x, size.y))
        })
    }

    /// Returns the distance of the name of the block from `side`, beyond the
    /// marks of ports.
    fn name_distance(&self, side: Side) -> f32 {
        let marks = if self.block.has_port_on(side) {
            PORT_MARK_LENGTH
        } else {
            0.0
        };
        self.font_size * (0.3 + marks)
    }

    /// Paints the rectangle of the default body.
    pub fn outline(&self) {
        let radius = 2.0 * self.transform.scale();
        let (fill, stroke) = (self.fill(), self.stroke());
        self.painter
            .rect(self.rect(), radius, fill, stroke, StrokeKind::Middle);
    }

    /// Paints the name of the block below its rectangle.
    pub fn name_below(&self) {
        let rect = self.block.rect;
        let position = Point::new(
            rect.center().x,
            rect.max().y + self.name_distance(Side::Bottom),
        );
        self.text(
            position,
            Align2::CENTER_TOP,
            self.font_size,
            &self.block.name,
        );
    }

    /// Paints the name of the block above its rectangle, for blocks with a port
    /// at the bottom.
    pub fn name_above(&self) {
        let rect = self.block.rect;
        let position = Point::new(
            rect.center().x,
            rect.min().y - self.name_distance(Side::Top),
        );
        self.text(
            position,
            Align2::CENTER_BOTTOM,
            self.font_size,
            &self.block.name,
        );
    }

    /// Paints a text at a canvas position. `size` is its height in canvas
    /// units.
    pub fn text(&self, position: Point, align: Align2, size: f32, text: &str) {
        let position = self.transform.to_screen(position);
        let color = self.text_color();
        paint_text(
            self.painter,
            &self.transform,
            position,
            align,
            size,
            text,
            color,
        );
    }
}

/// Placement of the name of a port inside its block.
pub(crate) struct PortName {
    /// Canvas position at which `align` applies.
    pub(crate) position: Point,
    pub(crate) align: Align2,
    /// Height in canvas units.
    pub(crate) size: f32,
}

impl PortName {
    /// `font_size` is the height of block names.
    pub(crate) fn new(anchor: Anchor, font_size: f32) -> Self {
        let size = font_size * 0.85;
        Self {
            position: anchor.position + anchor.normal() * (size * -0.4),
            align: match anchor.side {
                Side::Left => Align2::LEFT_CENTER,
                Side::Right => Align2::RIGHT_CENTER,
                Side::Top => Align2::CENTER_TOP,
                Side::Bottom => Align2::CENTER_BOTTOM,
            },
            size,
        }
    }
}

/// Wire to decorate, with the painter and the transform of the frame.
///
/// [`Path::point_at`] gives positions on the wire.
#[non_exhaustive]
pub struct WirePainter<'a, D: Diagram> {
    /// Painter in screen coordinates.
    pub painter: &'a Painter,
    /// Conversion between canvas and screen.
    pub transform: Transform,
    /// The wire.
    pub wire: &'a WireOf<'a, D>,
    /// Geometry of the wire in canvas coordinates.
    pub path: &'a Path,
    /// Style of the wire, with the highlight of selection and hover.
    pub style: &'a WireStyle,
    /// Selection and hover.
    pub state: ItemState,
    /// Colours of the current theme.
    pub visuals: &'a Visuals,
    /// Height of block names in canvas units.
    pub font_size: f32,
}

impl<D: Diagram> WirePainter<'_, D> {
    /// Paints a short text in a rounded frame, centred at a canvas position.
    pub fn badge(&self, center: Point, text: &str, color: Color32) {
        let size = self.font_size * 0.85;
        let content = text_size(self.painter, &self.transform, size, text);
        let height = self.font_size * 1.5;
        let width = (content.x + self.font_size).max(height);
        let frame = self.transform.rect_to_screen(Rect::from_min_size(
            Point::new(center.x - width / 2.0, center.y - height / 2.0),
            crate::geom::Vec2::new(width, height),
        ));
        let fill = self.visuals.panel_fill.lerp_to_gamma(color, 0.15);
        let stroke = line(LINE_WIDTH * 0.75, color, &self.transform);
        self.painter.rect(
            frame,
            frame.height() / 2.0,
            fill,
            stroke,
            StrokeKind::Middle,
        );
        self.text(center, Align2::CENTER_CENTER, size, text, color);
    }

    /// Paints a text at a canvas position. `size` is its height in canvas
    /// units.
    pub fn text(&self, position: Point, align: Align2, size: f32, text: &str, color: Color32) {
        let position = self.transform.to_screen(position);
        paint_text(
            self.painter,
            &self.transform,
            position,
            align,
            size,
            text,
            color,
        );
    }
}

/// Returns the width and height of a text in canvas units; zero for a text that
/// is too small to be painted.
fn text_size(painter: &Painter, transform: &Transform, size: f32, text: &str) -> egui::Vec2 {
    let points = size * transform.scale();
    if points < MIN_TEXT_SIZE {
        return vec2(0.0, 0.0);
    }
    let font = FontId::proportional(points);
    let galley = painter.layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER);
    galley.size() / transform.scale()
}

/// Lays the text out at its size on the screen, which keeps it sharp at every
/// zoom.
pub(crate) fn paint_text(
    painter: &Painter,
    transform: &Transform,
    position: Pos2,
    align: Align2,
    size: f32,
    text: &str,
    color: Color32,
) {
    let points = size * transform.scale();
    if points >= MIN_TEXT_SIZE && !text.is_empty() {
        painter.text(position, align, text, FontId::proportional(points), color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_wins_over_hover() {
        for visuals in [Visuals::light(), Visuals::dark()] {
            let style = |selected, hovered| {
                WireStyle::new(&visuals).highlighted(ItemState { selected, hovered }, &visuals)
            };
            assert_eq!(style(false, false), WireStyle::new(&visuals));
            assert_eq!(style(true, true), style(true, false));
            assert_eq!(style(true, false).color, accent(&visuals));
            assert_ne!(style(false, true).color, style(false, false).color);
            assert_ne!(style(false, true).color, style(true, false).color);
        }
    }
}
