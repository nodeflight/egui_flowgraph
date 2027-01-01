//! Drawing that the application can replace: block bodies, wire styles, decorations and
//! labels.

use std::f32::consts::FRAC_PI_2;

use egui::epaint::TextShape;
use egui::{Align2, Color32, FontId, Painter, Pos2, Stroke, StrokeKind, Visuals, vec2};

use crate::Transform;
use crate::geom::{
    BlockOf, Diagram, PORT_MARK_LENGTH, Path, Point, PortName, PortRefOf, Rect, Side, TextAlign,
    TextDirection, TextPlace, WireOf,
};
use crate::labels::Occupied;

const DEFAULT_FONT_SIZE: f32 = 12.0;

/// Line width of blocks and wires, in canvas units.
const LINE_WIDTH: f32 = 1.5;

/// Line width of selected items relative to the normal width.
const SELECTED_WIDTH: f32 = 1.6;

/// Smallest line width on the screen, in points. Thinner lines fade out.
const MIN_LINE_WIDTH: f32 = 0.6;

/// Text below this height in points is not legible and is left out.
pub(crate) const MIN_TEXT_SIZE: f32 = 3.0;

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
    /// Paints a block. Port names are painted on top of it, at the places in
    /// [`BlockPainter::port_names`].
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

    /// Returns the style of the mark at a port without a wire, for example to show
    /// that the port needs one. `None` paints no mark.
    ///
    /// `block` is the state of the block with the port. It is hovered while the pointer is
    /// over the block or one of its ports, so an optional port can have a mark only then.
    /// A port without a mark keeps its place, its name and its connections.
    ///
    /// While the user draws a wire, the ring of an allowed port takes the place of the
    /// mark, also where this method returns `None`.
    fn open_port_style(
        &self,
        port: &PortRefOf<'_, D>,
        block: ItemState,
        visuals: &Visuals,
    ) -> Option<OpenPortStyle> {
        let _ = (port, block);
        Some(OpenPortStyle::new(visuals))
    }

    /// Paints decorations of a wire, such as badges and markers, on top of all
    /// blocks and wires. The default paints none.
    fn decorate_wire(&self, wire: &WirePainter<'_, D>) {
        let _ = wire;
    }

    /// Paints the label of a wire, on top of all blocks, wires and decorations.
    ///
    /// The default is the text in the colour of the wire, on an area in the colour of
    /// the canvas that interrupts wires behind it.
    fn paint_label(&self, label: &LabelPainter<'_, D>) {
        label.paint_default();
    }

    /// Returns the height of block names in canvas units. Port names, wire labels,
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

/// Appearance of a port without a wire.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpenPortStyle {
    /// Colour of the mark and the stub.
    pub color: Color32,
    /// Length of a dotted line that leads outwards from the mark, in canvas units. A
    /// value that is not positive and finite gives no line.
    pub stub: f32,
}

impl OpenPortStyle {
    /// Creates the default style: the colour of block outlines, without a stub.
    pub fn new(visuals: &Visuals) -> Self {
        Self {
            color: ink(visuals),
            stub: 0.0,
        }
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
    /// Port names that the widget paints on top of the block, with their places
    /// from [`Block::place_port_names`](crate::geom::Block::place_port_names).
    /// Directions and sizes are the same at every zoom.
    pub port_names: &'a [PortName<'a, D::PortId, D::PortType>],
    pub(crate) occupied: &'a Occupied,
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
        let font_size = self.font_size;
        let width = text_width(self.painter, &self.block.name) * font_size;
        let center = self.block.rect.center();
        let corner = Point::new(center.x - width / 2.0, center.y - font_size / 2.0);
        let place = Rect::from_min_size(corner, crate::geom::Vec2::new(width, font_size));
        let mut port_names = self.port_names.iter();
        if width <= size.x
            && font_size <= size.y
            && !port_names.any(|other| place.overlaps(&other.place.rect()))
        {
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
    /// units. Wire labels keep clear of the text.
    pub fn text(&self, position: Point, align: Align2, size: f32, text: &str) {
        self.colored_text(position, align, size, text, self.text_color());
    }

    /// Does the same as [`text`](Self::text) in another colour.
    pub fn colored_text(
        &self,
        position: Point,
        align: Align2,
        size: f32,
        text: &str,
        color: Color32,
    ) {
        let covered = text_rect(self.painter, position, align, size, text);
        if !self.block.rect.contains_rect(&covered) {
            self.occupied.add(covered);
        }
        let position = self.transform.to_screen(position);
        paint_text(
            self.painter,
            &self.transform,
            position,
            align,
            TextDirection::Level,
            size,
            text,
            color,
        );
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
    pub(crate) occupied: &'a Occupied,
}

impl<D: Diagram> WirePainter<'_, D> {
    /// Paints a short text in a rounded frame, centred at a canvas position. Wire
    /// labels keep clear of it.
    pub fn badge(&self, center: Point, text: &str, color: Color32) {
        let size = self.font_size * 0.85;
        let content = text_size(self.painter, &self.transform, size, text);
        let height = self.font_size * 1.5;
        let width = (content.x + self.font_size).max(height);
        let frame = self.transform.rect_to_screen(Rect::from_min_size(
            Point::new(center.x - width / 2.0, center.y - height / 2.0),
            crate::geom::Vec2::new(width, height),
        ));
        // The width of a laid out text varies with the zoom.
        let text_width = text_width(self.painter, text) * size;
        let extent = crate::geom::Vec2::new((text_width + self.font_size).max(height), height);
        let corner = center + extent * -0.5;
        self.occupied.add(Rect::from_min_size(corner, extent));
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
    /// units. Wire labels keep clear of the text.
    pub fn text(&self, position: Point, align: Align2, size: f32, text: &str, color: Color32) {
        let covered = text_rect(self.painter, position, align, size, text);
        self.occupied.add(covered);
        let position = self.transform.to_screen(position);
        paint_text(
            self.painter,
            &self.transform,
            position,
            align,
            TextDirection::Level,
            size,
            text,
            color,
        );
    }
}

/// Reason why a label stands where it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LabelPosition {
    /// Beside the wire, on an area that
    /// [`place_wire_labels`](crate::geom::place_wire_labels) found.
    BesideWire,
    /// Beside the pointer, which is on the wire, because the label has no free place
    /// or the zoom is below [`Flowgraph::label_zoom`](crate::Flowgraph::label_zoom).
    /// The label can cover blocks and wires.
    AtPointer,
}

/// Label of a wire to paint, with the painter and the transform of the frame.
#[non_exhaustive]
pub struct LabelPainter<'a, D: Diagram> {
    /// Painter in screen coordinates.
    pub painter: &'a Painter,
    /// Conversion between canvas and screen.
    pub transform: Transform,
    /// A wire that the label describes. Other wires of the same output with an equal
    /// label can share it.
    pub wire: &'a WireOf<'a, D>,
    /// The text.
    pub text: &'a str,
    /// Place of the text on the canvas.
    pub place: TextPlace,
    /// Reason for the place.
    pub position: LabelPosition,
    /// Style of the wire, with the highlight of selection and hover.
    pub style: &'a WireStyle,
    /// Colours of the current theme.
    pub visuals: &'a Visuals,
}

impl<D: Diagram> LabelPainter<'_, D> {
    /// Returns the area of the text on the screen.
    pub fn rect(&self) -> egui::Rect {
        self.transform.rect_to_screen(self.place.rect())
    }

    /// Paints the default label: the text in the colour of the wire on an area in the
    /// colour of the canvas, which has a frame at the pointer.
    pub fn paint_default(&self) {
        let rect = self.rect();
        match self.position {
            LabelPosition::BesideWire => {
                self.painter.rect_filled(rect, 0, self.visuals.panel_fill);
            }
            LabelPosition::AtPointer => {
                let frame = rect.expand2(vec2(4.0, 2.0));
                let (fill, stroke) = (self.visuals.panel_fill, Stroke::new(1.0, self.style.color));
                self.painter
                    .rect(frame, 3.0, fill, stroke, StrokeKind::Inside);
            }
        }
        self.text(self.style.color);
    }

    /// Paints the text at its place.
    pub fn text(&self, color: Color32) {
        paint_placed(self.painter, &self.transform, &self.place, self.text, color);
    }
}

/// Paints a text at its place on the canvas.
pub(crate) fn paint_placed(
    painter: &Painter,
    transform: &Transform,
    place: &TextPlace,
    text: &str,
    color: Color32,
) {
    let align = match place.align {
        TextAlign::Start => Align2::LEFT_CENTER,
        TextAlign::Middle => Align2::CENTER_CENTER,
        TextAlign::End => Align2::RIGHT_CENTER,
    };
    paint_text(
        painter,
        transform,
        transform.to_screen(place.position),
        align,
        place.direction,
        place.size,
        text,
        color,
    );
}

/// Returns the area of a level text in canvas coordinates, which is the same at every
/// zoom.
fn text_rect(painter: &Painter, position: Point, align: Align2, size: f32, text: &str) -> Rect {
    // A row is higher than the size of its font.
    let extent = vec2(text_width(painter, text), 1.2) * size;
    let rect = align.anchor_size(Pos2::new(position.x, position.y), extent);
    let point = |at: Pos2| Point::new(at.x, at.y);
    Rect::from_corners(point(rect.min), point(rect.max))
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

/// Returns the width of a text at the size `1.0`.
///
/// The width of a laid out text, relative to its size, varies with the zoom. The
/// sum of the unrounded glyph widths does not, and needs no layout.
pub(crate) fn text_width(painter: &Painter, text: &str) -> f32 {
    let font = FontId::proportional(1.0);
    painter.fonts_mut(|fonts| text.chars().map(|c| fonts.glyph_width(&font, c)).sum())
}

/// Lays the text out at its size on the screen, which keeps it sharp at every
/// zoom. `align` applies before an upright text turns about `position`.
#[expect(clippy::too_many_arguments)]
pub(crate) fn paint_text(
    painter: &Painter,
    transform: &Transform,
    position: Pos2,
    align: Align2,
    direction: TextDirection,
    size: f32,
    text: &str,
    color: Color32,
) {
    let points = size * transform.scale();
    if points >= MIN_TEXT_SIZE && !text.is_empty() {
        let galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(points), color);
        let corner = align.anchor_size(position, galley.size()).min;
        let angle = match direction {
            TextDirection::Level => 0.0,
            TextDirection::Upright => -FRAC_PI_2,
        };
        painter.add(TextShape::new(corner, galley, color).with_angle_and_anchor(angle, align));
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
