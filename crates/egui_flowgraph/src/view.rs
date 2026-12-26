//! Visible part of the canvas, and conversion between canvas and screen.

use egui::{Pos2, vec2};

use crate::geom::{Point, Rect, Vec2};

/// Distance between the diagram and the edge of the widget after a fit, in
/// screen points.
const FIT_MARGIN: f32 = 32.0;

/// Part of the canvas that a flowgraph shows.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Viewport {
    /// The next frame shows the whole diagram and stores the resulting view.
    #[default]
    Fit,
    /// The user or the application chose the view.
    View(View),
}

/// Pan and zoom.
///
/// The view stores the centre, so the middle of the picture stays in place when
/// the widget changes its size.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(from = "StoredView")
)]
pub struct View {
    center: Point,
    zoom: f32,
}

/// Stored form of a view, whose zoom may be out of range.
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(rename = "View")]
struct StoredView {
    center: Point,
    zoom: f32,
}

#[cfg(feature = "serde")]
impl From<StoredView> for View {
    fn from(stored: StoredView) -> Self {
        Self::new(stored.center, stored.zoom)
    }
}

impl Default for View {
    fn default() -> Self {
        Self::new(Point::default(), 1.0)
    }
}

impl View {
    /// Smallest zoom factor.
    pub const MIN_ZOOM: f32 = 0.1;
    /// Largest zoom factor.
    pub const MAX_ZOOM: f32 = 8.0;

    /// Creates a view with `center` in the middle of the widget.
    ///
    /// `zoom` is the number of screen points per canvas unit, and is limited to
    /// [`MIN_ZOOM`](View::MIN_ZOOM) and [`MAX_ZOOM`](View::MAX_ZOOM). Values
    /// that are not finite are replaced by the origin and by `1.0`.
    pub fn new(center: Point, zoom: f32) -> Self {
        let center = if center.x.is_finite() && center.y.is_finite() {
            center
        } else {
            Point::default()
        };
        let zoom = if zoom.is_finite() { zoom } else { 1.0 };
        Self {
            center,
            zoom: zoom.clamp(Self::MIN_ZOOM, Self::MAX_ZOOM),
        }
    }

    /// Returns the view that shows `content` in a widget of the size `size`.
    ///
    /// The zoom does not exceed `1.0`, so that a small diagram keeps its size.
    pub fn fit(content: Rect, size: egui::Vec2) -> Self {
        let available = (size - vec2(2.0, 2.0) * FIT_MARGIN).max(vec2(1.0, 1.0));
        let zoom = (available.x / content.size().x).min(available.y / content.size().y);
        Self::new(content.center(), zoom.min(1.0))
    }

    /// Returns the canvas point in the middle of the widget.
    pub const fn center(&self) -> Point {
        self.center
    }

    /// Returns the number of screen points per canvas unit.
    pub const fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Returns the view with the zoom multiplied by `factor` and with `fixed`
    /// at the same place on the screen.
    pub fn zoomed(&self, factor: f32, fixed: Point) -> Self {
        let zoom = Self::new(self.center, self.zoom * factor).zoom;
        let center = fixed + (self.center - fixed) * (self.zoom / zoom);
        Self::new(center, zoom)
    }

    /// Returns the view after the canvas has moved by `offset` screen points.
    pub fn panned(&self, offset: egui::Vec2) -> Self {
        let offset = Vec2::new(offset.x, offset.y) * (-1.0 / self.zoom);
        Self::new(self.center + offset, self.zoom)
    }

    /// Returns the transform for a widget at `widget`.
    pub fn transform(&self, widget: egui::Rect) -> Transform {
        let center = vec2(self.center.x, self.center.y);
        Transform {
            origin: widget.center() - center * self.zoom,
            scale: self.zoom,
        }
    }
}

/// Conversion between the canvas and the screen during one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    /// Screen position of the canvas origin.
    origin: Pos2,
    scale: f32,
}

impl Transform {
    /// Returns the number of screen points per canvas unit.
    pub const fn scale(&self) -> f32 {
        self.scale
    }

    /// Returns the factor for handles, port marks and hit distances, whose size
    /// is otherwise fixed on the screen. In a view that is zoomed in, they grow
    /// slower than the lines that they lie on, and stay visible.
    pub(crate) fn mark_scale(&self) -> f32 {
        self.scale.max(1.0).sqrt()
    }

    /// Converts a canvas point to a screen position.
    pub fn to_screen(&self, point: Point) -> Pos2 {
        self.origin + vec2(point.x, point.y) * self.scale
    }

    /// Converts a screen position to a canvas point.
    pub fn to_canvas(&self, position: Pos2) -> Point {
        let offset = (position - self.origin) / self.scale;
        Point::new(offset.x, offset.y)
    }

    /// Converts a canvas rectangle to a screen rectangle.
    pub fn rect_to_screen(&self, rect: Rect) -> egui::Rect {
        egui::Rect::from_min_max(self.to_screen(rect.min()), self.to_screen(rect.max()))
    }

    /// Converts a screen rectangle to a canvas rectangle.
    pub fn rect_to_canvas(&self, rect: egui::Rect) -> Rect {
        Rect::from_corners(self.to_canvas(rect.min), self.to_canvas(rect.max))
    }
}

#[cfg(test)]
mod tests {
    use egui::pos2;

    use super::*;

    fn widget() -> egui::Rect {
        egui::Rect::from_min_size(pos2(100.0, 50.0), vec2(400.0, 300.0))
    }

    #[track_caller]
    fn assert_near(a: Point, b: Point) {
        let distance = a - b;
        assert!(distance.x.hypot(distance.y) < 0.01, "{a:?} {b:?}");
    }

    #[test]
    fn transform_round_trips() {
        let transform = View::new(Point::new(30.0, -20.0), 2.5).transform(widget());
        let center = transform.to_screen(Point::new(30.0, -20.0));
        assert_eq!(center, widget().center());
        for (x, y) in [(0.0, 0.0), (-300.0, 17.0), (1000.0, 2000.0)] {
            let point = Point::new(x, y);
            assert_near(transform.to_canvas(transform.to_screen(point)), point);
        }
    }

    #[test]
    fn zoom_keeps_the_fixed_point() {
        let view = View::new(Point::new(30.0, -20.0), 1.5);
        let fixed = Point::new(75.0, 40.0);
        let before = view.transform(widget()).to_screen(fixed);
        for factor in [0.001, 0.7, 1.1, 1000.0] {
            let zoomed = view.zoomed(factor, fixed);
            let after = zoomed.transform(widget()).to_screen(fixed);
            assert!((after - before).length() < 0.01, "{factor}");
        }
        assert_eq!(view.zoomed(1000.0, fixed).zoom(), View::MAX_ZOOM);
        assert_eq!(view.zoomed(0.001, fixed).zoom(), View::MIN_ZOOM);
    }

    #[test]
    fn invalid_values_are_replaced() {
        let view = View::new(Point::new(f32::NAN, 1.0), f32::INFINITY);
        assert_eq!(view, View::default());
        assert_eq!(View::new(Point::default(), 0.0).zoom(), View::MIN_ZOOM);
    }

    #[test]
    fn fit_shows_the_content() {
        let content = Rect::from_corners(Point::new(-100.0, 0.0), Point::new(1900.0, 500.0));
        let view = View::fit(content, widget().size());
        let shown = view.transform(widget()).rect_to_screen(content);
        assert!(widget().contains_rect(shown), "{shown:?}");
        assert!(shown.width() > 300.0);

        let small = Rect::from_corners(Point::default(), Point::new(10.0, 0.0));
        assert_eq!(View::fit(small, widget().size()).zoom(), 1.0);
    }

    #[cfg(feature = "serde")]
    #[test]
    fn stored_view_is_limited() {
        let text = r#"{"center":{"x":1.0,"y":2.0},"zoom":0.0}"#;
        let view: View = serde_json::from_str(text).unwrap();
        assert_eq!(view, View::new(Point::new(1.0, 2.0), View::MIN_ZOOM));
    }
}
