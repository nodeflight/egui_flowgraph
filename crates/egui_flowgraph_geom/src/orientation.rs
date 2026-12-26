//! Sides of a block and the orientations that map them to the canvas.

use crate::Vec2;

/// Side of a rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Side {
    /// Side with the smallest `x`.
    Left,
    /// Side with the largest `x`.
    Right,
    /// Side with the smallest `y`.
    Top,
    /// Side with the largest `y`.
    Bottom,
}

impl Side {
    /// All sides.
    pub const ALL: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

    /// Returns the unit vector that points out of the rectangle.
    pub const fn normal(self) -> Vec2 {
        match self {
            Side::Left => Vec2::new(-1.0, 0.0),
            Side::Right => Vec2::new(1.0, 0.0),
            Side::Top => Vec2::new(0.0, -1.0),
            Side::Bottom => Vec2::new(0.0, 1.0),
        }
    }

    /// Returns the side across the rectangle.
    pub const fn opposite(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
        }
    }
}

/// Direction that a block faces on the canvas.
///
/// Ports are described in the frame of a block that faces right. The
/// orientation maps each side of that frame to a side on the canvas:
///
/// | Orientation | Left | Right | Top | Bottom |
/// | - | - | - | - | - |
/// | `Right` | left | right | top | bottom |
/// | `Left` | right | left | top | bottom |
/// | `Down` | top | bottom | left | right |
/// | `Up` | bottom | top | left | right |
///
/// Only the side changes. The offset along the side always runs from top to
/// bottom or from left to right on the canvas, so ports never swap order. In
/// this respect `Left` and `Up` differ from a mirror image, which reverses the
/// order on the two sides parallel to the mirrored axis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Orientation {
    /// Faces right, the frame in which ports are described.
    #[default]
    Right,
    /// Faces down: `Right` with the axes transposed.
    Down,
    /// Faces left: `Right` mirrored horizontally.
    Left,
    /// Faces up: `Down` mirrored vertically.
    Up,
}

impl Orientation {
    /// All orientations, in the order of [`Orientation::rotated`].
    pub const ALL: [Orientation; 4] = [
        Orientation::Right,
        Orientation::Down,
        Orientation::Left,
        Orientation::Up,
    ];

    /// Returns the next orientation in the cycle right, down, left, up.
    ///
    /// Each step swaps horizontal and vertical. The application applies
    /// [`Rect::rotated`](crate::Rect::rotated) to the block rectangle to keep
    /// its proportions.
    pub const fn rotated(self) -> Self {
        match self {
            Orientation::Right => Orientation::Down,
            Orientation::Down => Orientation::Left,
            Orientation::Left => Orientation::Up,
            Orientation::Up => Orientation::Right,
        }
    }

    /// Returns the opposite orientation: swaps right with left, and up with
    /// down.
    pub const fn flipped(self) -> Self {
        match self {
            Orientation::Right => Orientation::Left,
            Orientation::Left => Orientation::Right,
            Orientation::Down => Orientation::Up,
            Orientation::Up => Orientation::Down,
        }
    }

    /// Returns the side on the canvas for a side in the frame of a block that
    /// faces right.
    pub const fn canvas_side(self, side: Side) -> Side {
        let transposed = match side {
            Side::Left => Side::Top,
            Side::Right => Side::Bottom,
            Side::Top => Side::Left,
            Side::Bottom => Side::Right,
        };
        match (self, side) {
            (Orientation::Right, _) => side,
            (Orientation::Left, Side::Left | Side::Right) => side.opposite(),
            (Orientation::Left, Side::Top | Side::Bottom) => side,
            (Orientation::Down, _) => transposed,
            (Orientation::Up, Side::Left | Side::Right) => transposed.opposite(),
            (Orientation::Up, Side::Top | Side::Bottom) => transposed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_rotations_restore_the_orientation() {
        for o in Orientation::ALL {
            assert_eq!(o.rotated().rotated().rotated().rotated(), o);
            assert_ne!(o.rotated().rotated(), o);
        }
    }

    #[test]
    fn two_flips_restore_the_orientation() {
        for o in Orientation::ALL {
            assert_eq!(o.flipped().flipped(), o);
            assert_ne!(o.flipped(), o);
        }
    }

    #[test]
    fn rotation_cycles_right_down_left_up() {
        for (i, o) in Orientation::ALL.into_iter().enumerate() {
            assert_eq!(o.rotated(), Orientation::ALL[(i + 1) % 4]);
        }
    }
}
