//! Points, vectors and rectangles in canvas coordinates.

use std::ops::{Add, Mul, Sub};

use crate::Side;

/// Position on the canvas. `x` grows to the right and `y` grows downwards.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Point {
    /// Distance to the right of the canvas origin.
    pub x: f32,
    /// Distance below the canvas origin.
    pub y: f32,
}

impl Point {
    /// Creates a point from its coordinates.
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub(crate) const fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// Displacement between two points, or a size.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Vec2 {
    /// Extent to the right.
    pub x: f32,
    /// Extent downwards.
    pub y: f32,
}

impl Vec2 {
    /// Creates a vector from its components.
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

impl Add<Vec2> for Point {
    type Output = Point;

    fn add(self, rhs: Vec2) -> Point {
        Point::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Sub for Point {
    type Output = Vec2;

    fn sub(self, rhs: Point) -> Vec2 {
        Vec2::new(self.x - rhs.x, self.y - rhs.y)
    }
}

impl Add for Vec2 {
    type Output = Vec2;

    fn add(self, rhs: Vec2) -> Vec2 {
        Vec2::new(self.x + rhs.x, self.y + rhs.y)
    }
}

impl Mul<f32> for Vec2 {
    type Output = Vec2;

    fn mul(self, rhs: f32) -> Vec2 {
        Vec2::new(self.x * rhs, self.y * rhs)
    }
}

/// Corner of a rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Corner {
    /// Smallest `x` and smallest `y`.
    TopLeft,
    /// Largest `x` and smallest `y`.
    TopRight,
    /// Smallest `x` and largest `y`.
    BottomLeft,
    /// Largest `x` and largest `y`.
    BottomRight,
}

impl Corner {
    /// All corners.
    pub const ALL: [Corner; 4] = [
        Corner::TopLeft,
        Corner::TopRight,
        Corner::BottomLeft,
        Corner::BottomRight,
    ];

    /// Returns the corner across the rectangle.
    pub const fn opposite(self) -> Corner {
        match self {
            Corner::TopLeft => Corner::BottomRight,
            Corner::TopRight => Corner::BottomLeft,
            Corner::BottomLeft => Corner::TopRight,
            Corner::BottomRight => Corner::TopLeft,
        }
    }
}

/// Axis-aligned rectangle on the canvas.
///
/// The constructors order the corners, so width and height are never negative.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(from = "Corners")
)]
pub struct Rect {
    min: Point,
    max: Point,
}

/// Stored form of a rectangle, whose corners may be in any order.
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(rename = "Rect")]
struct Corners {
    min: Point,
    max: Point,
}

#[cfg(feature = "serde")]
impl From<Corners> for Rect {
    fn from(corners: Corners) -> Self {
        Self::from_corners(corners.min, corners.max)
    }
}

impl Rect {
    /// Creates the rectangle that spans two opposite corners, in any order.
    pub fn from_corners(a: Point, b: Point) -> Self {
        Self {
            min: Point::new(a.x.min(b.x), a.y.min(b.y)),
            max: Point::new(a.x.max(b.x), a.y.max(b.y)),
        }
    }

    /// Creates a rectangle from its top left corner and its size.
    ///
    /// A negative size extends the rectangle to the left of or above `min`.
    pub fn from_min_size(min: Point, size: Vec2) -> Self {
        Self::from_corners(min, min + size)
    }

    /// Returns the top left corner.
    pub const fn min(&self) -> Point {
        self.min
    }

    /// Returns the bottom right corner.
    pub const fn max(&self) -> Point {
        self.max
    }

    /// Returns the width and height.
    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }

    /// Returns the centre.
    pub fn center(&self) -> Point {
        self.min + self.size() * 0.5
    }

    /// Returns the position of `corner`.
    pub const fn corner(&self, corner: Corner) -> Point {
        match corner {
            Corner::TopLeft => self.min,
            Corner::TopRight => Point::new(self.max.x, self.min.y),
            Corner::BottomLeft => Point::new(self.min.x, self.max.y),
            Corner::BottomRight => self.max,
        }
    }

    /// Returns whether `point` lies inside or on the edge.
    pub fn contains(&self, point: Point) -> bool {
        (self.min.x..=self.max.x).contains(&point.x) && (self.min.y..=self.max.y).contains(&point.y)
    }

    /// Returns whether `other` lies inside, touching edges included.
    pub fn contains_rect(&self, other: &Rect) -> bool {
        self.contains(other.min) && self.contains(other.max)
    }

    /// Returns whether the interiors of the rectangles have a point in common.
    pub fn overlaps(&self, other: &Rect) -> bool {
        self.min.x < other.max.x
            && self.max.x > other.min.x
            && self.min.y < other.max.y
            && self.max.y > other.min.y
    }

    /// Returns the smallest rectangle that contains both rectangles.
    pub fn union(&self, other: &Rect) -> Self {
        Self {
            min: Point::new(self.min.x.min(other.min.x), self.min.y.min(other.min.y)),
            max: Point::new(self.max.x.max(other.max.x), self.max.y.max(other.max.y)),
        }
    }

    /// Returns the rectangle grown by `margin` on every side.
    pub fn expanded(&self, margin: f32) -> Self {
        let margin = Vec2::new(margin, margin);
        Self::from_corners(self.min + margin * -1.0, self.max + margin)
    }

    /// Returns the rectangle moved by `offset`.
    pub fn translated(&self, offset: Vec2) -> Self {
        Self::from_corners(self.min + offset, self.max + offset)
    }

    /// Returns the rectangle with width and height swapped about its centre, as
    /// a block has it after [`Orientation::rotated`](crate::Orientation::rotated).
    pub fn rotated(&self) -> Self {
        let (center, size) = (self.center(), self.size());
        let half = Vec2::new(size.y, size.x) * 0.5;
        Self::from_corners(center + half * -1.0, center + half)
    }

    /// Returns the rectangle with `corner` moved to `position`.
    ///
    /// The opposite corner stays. `corner` keeps at least the distance `min`
    /// from it and never passes to its other side.
    pub fn resized(&self, corner: Corner, position: Point, min: Vec2) -> Self {
        let fixed = self.corner(corner.opposite());
        let (right, down) = match corner {
            Corner::TopLeft => (false, false),
            Corner::TopRight => (true, false),
            Corner::BottomLeft => (false, true),
            Corner::BottomRight => (true, true),
        };
        let limited = |position: f32, fixed: f32, min: f32, grows: bool| {
            if grows {
                position.max(fixed + min)
            } else {
                position.min(fixed - min)
            }
        };
        let moved = Point::new(
            limited(position.x, fixed.x, min.x, right),
            limited(position.y, fixed.y, min.y, down),
        );
        Self::from_corners(fixed, moved)
    }

    pub(crate) const fn is_finite(&self) -> bool {
        self.min.is_finite() && self.max.is_finite()
    }

    /// Returns the point on `side` at the fraction `offset` of its length.
    ///
    /// The offset runs from top to bottom on vertical sides and from left to
    /// right on horizontal sides. Values outside `0.0..=1.0` are clamped, and
    /// NaN counts as `0.0`.
    pub fn point_on_side(&self, side: Side, offset: f32) -> Point {
        // `clamp` passes NaN through.
        let offset = if offset.is_nan() {
            0.0
        } else {
            offset.clamp(0.0, 1.0)
        };
        let along = self.min + self.size() * offset;
        match side {
            Side::Left => Point::new(self.min.x, along.y),
            Side::Right => Point::new(self.max.x, along.y),
            Side::Top => Point::new(along.x, self.min.y),
            Side::Bottom => Point::new(along.x, self.max.y),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_are_ordered() {
        let expected = Rect::from_min_size(Point::new(1.0, 2.0), Vec2::new(3.0, 4.0));
        let corners = [Point::new(4.0, 2.0), Point::new(1.0, 6.0)];
        assert_eq!(Rect::from_corners(corners[0], corners[1]), expected);
        assert_eq!(
            Rect::from_min_size(Point::new(4.0, 6.0), Vec2::new(-3.0, -4.0)),
            expected
        );
        assert_eq!(expected.size(), Vec2::new(3.0, 4.0));
        assert_eq!(expected.center(), Point::new(2.5, 4.0));
    }

    #[test]
    fn containment_includes_the_edge() {
        let rect = Rect::from_min_size(Point::new(10.0, 20.0), Vec2::new(40.0, 80.0));
        for corner in Corner::ALL {
            assert!(rect.contains(rect.corner(corner)), "{corner:?}");
        }
        assert!(rect.contains_rect(&rect));
        assert!(!rect.contains_rect(&rect.expanded(1.0)));
        assert!(!rect.contains(Point::new(f32::NAN, 50.0)));
    }

    #[test]
    fn touching_rectangles_do_not_overlap() {
        let rect = Rect::from_min_size(Point::new(10.0, 20.0), Vec2::new(40.0, 80.0));
        let beside = |x| Rect::from_min_size(Point::new(x, 30.0), Vec2::new(5.0, 0.0));
        assert!(!rect.overlaps(&beside(50.0)));
        assert!(!rect.overlaps(&beside(5.0)));
        assert!(rect.overlaps(&beside(49.0)));
        assert!(rect.overlaps(&beside(6.0)));
    }

    #[test]
    fn rotation_swaps_the_size_about_the_centre() {
        let rect = Rect::from_min_size(Point::new(10.0, 20.0), Vec2::new(45.0, 80.0));
        let rotated = rect.rotated();
        assert_eq!(rotated.size(), Vec2::new(80.0, 45.0));
        assert_eq!(rotated.center(), rect.center());
        assert_eq!(rotated.rotated(), rect);
    }

    #[test]
    fn resize_keeps_the_opposite_corner_and_the_minimum() {
        let rect = Rect::from_min_size(Point::new(10.0, 20.0), Vec2::new(40.0, 80.0));
        let min = Vec2::new(15.0, 25.0);
        for corner in Corner::ALL {
            let fixed = rect.corner(corner.opposite());
            let outwards = rect.corner(corner) - fixed;
            let grown = rect.resized(corner, fixed + outwards * 2.0, min);
            assert_eq!(grown.corner(corner.opposite()), fixed);
            assert_eq!(grown.size(), Vec2::new(80.0, 160.0));
            let inverted = rect.resized(corner, fixed + outwards * -1.0, min);
            assert_eq!(inverted.corner(corner.opposite()), fixed);
            assert_eq!(inverted.size(), min);
        }
    }

    #[test]
    fn invalid_offsets_stay_on_the_side() {
        let rect = Rect::from_min_size(Point::new(10.0, 20.0), Vec2::new(40.0, 80.0));
        let at = |offset| rect.point_on_side(Side::Right, offset);
        assert_eq!(at(-1.0), Point::new(50.0, 20.0));
        assert_eq!(at(f32::INFINITY), Point::new(50.0, 100.0));
        assert_eq!(at(f32::NAN), Point::new(50.0, 20.0));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn stored_rectangle_has_ordered_corners() {
        let rect = Rect::from_min_size(Point::new(1.0, 2.0), Vec2::new(3.0, 4.0));
        let text = serde_json::to_string(&rect).unwrap();
        assert_eq!(text, r#"{"min":{"x":1.0,"y":2.0},"max":{"x":4.0,"y":6.0}}"#);
        assert_eq!(serde_json::from_str::<Rect>(&text).unwrap(), rect);
        let swapped = r#"{"min":{"x":4.0,"y":2.0},"max":{"x":1.0,"y":6.0}}"#;
        assert_eq!(serde_json::from_str::<Rect>(swapped).unwrap(), rect);
    }
}
