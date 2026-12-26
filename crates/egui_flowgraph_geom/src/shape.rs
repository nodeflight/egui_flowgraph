//! Points, vectors and rectangles in canvas coordinates.

use std::ops::{Add, Mul, Sub};

use crate::Side;

/// Position on the canvas. `x` grows to the right and `y` grows downwards.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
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
}

/// Displacement between two points, or a size.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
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

impl Mul<f32> for Vec2 {
    type Output = Vec2;

    fn mul(self, rhs: f32) -> Vec2 {
        Vec2::new(self.x * rhs, self.y * rhs)
    }
}

/// Axis-aligned rectangle on the canvas.
///
/// The constructors order the corners, so width and height are never negative.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    min: Point,
    max: Point,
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
    fn invalid_offsets_stay_on_the_side() {
        let rect = Rect::from_min_size(Point::new(10.0, 20.0), Vec2::new(40.0, 80.0));
        let at = |offset| rect.point_on_side(Side::Right, offset);
        assert_eq!(at(-1.0), Point::new(50.0, 20.0));
        assert_eq!(at(f32::INFINITY), Point::new(50.0, 100.0));
        assert_eq!(at(f32::NAN), Point::new(50.0, 20.0));
    }
}
