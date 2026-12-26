//! Helpers shared by the unit tests.

use crate::{Anchor, Path, Point, Rect, Side, Vec2, path::direction};

/// Deterministic xorshift generator.
pub(crate) struct Rng(u64);

impl Rng {
    pub(crate) const fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    /// Returns a number below `limit`.
    pub(crate) fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % limit as u64) as usize
    }

    /// Returns a point on a grid of `cells` by `cells`, 10 apart.
    pub(crate) fn point(&mut self, cells: usize) -> Point {
        Point::new(
            self.below(cells) as f32 * 10.0,
            self.below(cells) as f32 * 10.0,
        )
    }

    pub(crate) fn anchor(&mut self, cells: usize) -> Anchor {
        Anchor {
            position: self.point(cells),
            side: Side::ALL[self.below(4)],
        }
    }

    pub(crate) fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }
}

pub(crate) const fn anchor(x: f32, y: f32, side: Side) -> Anchor {
    Anchor {
        position: Point::new(x, y),
        side,
    }
}

pub(crate) fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_min_size(Point::new(x, y), Vec2::new(width, height))
}

pub(crate) fn points(coordinates: &[(f32, f32)]) -> Vec<Point> {
    coordinates.iter().map(|&(x, y)| Point::new(x, y)).collect()
}

/// Checks the documented properties of a path without the code that
/// establishes them.
#[track_caller]
pub(crate) fn assert_path(path: &Path, source: Anchor, target: Anchor) {
    let points = path.points();
    assert_eq!(points.first(), Some(&source.position));
    assert_eq!(points.last(), Some(&target.position));
    for pair in points.windows(2) {
        assert!(
            (pair[0].x == pair[1].x) != (pair[0].y == pair[1].y),
            "{points:?}"
        );
    }
    for three in points.windows(3) {
        let turns = (three[0].x == three[1].x) != (three[1].x == three[2].x);
        assert!(turns, "{points:?}");
    }
    let n = points.len();
    assert_eq!(direction(points[0], points[1]), Some(source.side));
    assert_eq!(direction(points[n - 1], points[n - 2]), Some(target.side));
}
