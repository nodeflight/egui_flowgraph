//! Placement of port names inside blocks.

use crate::{Anchor, Block, Point, Port, Rect, Side, Vec2};

/// Distance of a text from the edge of the block, at the end of the text that
/// is next to the edge. Relative to the text size, as all distances here.
const INSET: f32 = 0.4;

/// Distance of the centre line of a level text from the top or bottom edge.
const INSET_ACROSS: f32 = 0.96;

/// Smallest distance between the end of a text and another text.
const GAP: f32 = 0.3;

/// Direction in which a text reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextDirection {
    /// From left to right.
    Level,
    /// From bottom to top: level text rotated by 90 degrees counterclockwise.
    Upright,
}

/// Part of a text that lies at its position, along the reading direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextAlign {
    /// The text starts at the position.
    Start,
    /// The middle of the text is at the position.
    Middle,
    /// The text ends at the position.
    End,
}

/// Place of a text of one line on the canvas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextPlace {
    /// Point on the centre line of the text at which `align` applies. An
    /// upright text turns about it.
    pub position: Point,
    /// Alignment at `position`.
    pub align: TextAlign,
    /// Reading direction.
    pub direction: TextDirection,
    /// Height of the text, across the reading direction, in canvas units.
    pub size: f32,
    /// Length of the text, along the reading direction, in canvas units.
    pub width: f32,
}

impl TextPlace {
    /// Returns the rectangle that the text covers.
    pub fn rect(&self) -> Rect {
        let Self {
            position: Point { x, y },
            size,
            width,
            ..
        } = *self;
        let before = match self.align {
            TextAlign::Start => 0.0,
            TextAlign::Middle => width * 0.5,
            TextAlign::End => width,
        };
        match self.direction {
            TextDirection::Level => {
                let min = Point::new(x - before, y - size * 0.5);
                Rect::from_min_size(min, Vec2::new(width, size))
            }
            TextDirection::Upright => {
                let min = Point::new(x - size * 0.5, y + before - width);
                Rect::from_min_size(min, Vec2::new(size, width))
            }
        }
    }

    /// Returns the rectangle with half of the gap to other texts at both ends.
    fn spaced(&self) -> Rect {
        let rect = self.rect();
        let gap = self.size * GAP * 0.5;
        let gap = match self.direction {
            TextDirection::Level => Vec2::new(gap, 0.0),
            TextDirection::Upright => Vec2::new(0.0, gap),
        };
        Rect::from_corners(rect.min() + gap * -1.0, rect.max() + gap)
    }
}

/// Name of a port with its place inside the block, from
/// [`Block::place_port_names`].
#[derive(Debug, Clone, PartialEq)]
pub struct PortName<'a, P, T> {
    /// The port. [`Port::drawn_text`] is the text at the place.
    pub port: &'a Port<'a, P, T>,
    /// Place of the name on the canvas.
    pub place: TextPlace,
}

impl<B, P, T> Block<'_, B, P, T> {
    /// Returns the places of the port names that are drawn, in the order of the
    /// ports.
    ///
    /// `size` is the height of port names that have enough space, and `width`
    /// returns the width of a text at the size `1.0`. The list contains the
    /// ports according to [`shows_port_names`](Block::shows_port_names), except
    /// those that draw an empty text. A port with a [`text`](Port::text) has it in
    /// place of the name.
    ///
    /// - Names on the left and right are level.
    /// - Names at the top are level, unless two of them would overlap. Then all
    ///   names at the top are upright, centred on their ports, and run from the
    ///   edge into the block. The same applies to the bottom.
    /// - If names of the block still overlap, all of them shrink by one factor:
    ///   the largest of `0.9`, `0.8` and so on down to `0.5` without an overlap.
    ///   Names that overlap even at `0.5` have this size.
    ///
    /// Directions and sizes depend neither on the order of the ports nor on the
    /// position of the block. They stay the same at every zoom if `width` does
    /// not depend on the zoom.
    pub fn place_port_names(
        &self,
        size: f32,
        width: impl Fn(&str) -> f32,
    ) -> Vec<PortName<'_, P, T>> {
        let ports = self.ports.iter();
        let names: Vec<_> = ports
            .filter(|port| !port.drawn_text().is_empty() && self.shows_port_names(port.direction))
            .map(|port| {
                (
                    port,
                    self.orientation.canvas_side(port.side),
                    width(port.drawn_text()),
                )
            })
            .collect();
        let place = |rect: &Rect, upright: &[Side], scale: f32| {
            let size = size * scale;
            let names = names.iter().map(move |&(port, side, width)| {
                let anchor = Anchor {
                    position: rect.point_on_side(side, port.offset),
                    side,
                };
                let (direction, align, inset) = match side {
                    Side::Left => (TextDirection::Level, TextAlign::Start, INSET),
                    Side::Right => (TextDirection::Level, TextAlign::End, INSET),
                    Side::Top if upright.contains(&side) => {
                        (TextDirection::Upright, TextAlign::End, INSET)
                    }
                    Side::Bottom if upright.contains(&side) => {
                        (TextDirection::Upright, TextAlign::Start, INSET)
                    }
                    Side::Top | Side::Bottom => {
                        (TextDirection::Level, TextAlign::Middle, INSET_ACROSS)
                    }
                };
                let place = TextPlace {
                    position: anchor.position + anchor.normal() * (size * -inset),
                    align,
                    direction,
                    size,
                    width: width * size,
                };
                (side, PortName { port, place })
            });
            names.collect::<Vec<_>>()
        };

        // The width and height of a block that moves vary by rounding errors.
        // Without the position and these errors, the decisions stay the same.
        let round = |length: f32| (length * 64.0).round() / 64.0;
        let extent = self.rect.size();
        let extent = Vec2::new(round(extent.x), round(extent.y));
        let local = Rect::from_min_size(Point::default(), extent);

        let level = place(&local, &[], 1.0);
        let mut upright = vec![Side::Top, Side::Bottom];
        upright.retain(|side| overlap(level.iter().filter(|(at, _)| at == side)));
        let steps = [1.0, 0.9, 0.8, 0.7, 0.6];
        let scale = steps
            .into_iter()
            .find(|&scale| !overlap(place(&local, &upright, scale).iter()))
            .unwrap_or(0.5);
        let names = place(&self.rect, &upright, scale).into_iter();
        names.map(|(_, name)| name).collect()
    }
}

/// Returns whether two of the names are closer than the gap.
fn overlap<'a, P: 'a, T: 'a>(names: impl Iterator<Item = &'a (Side, PortName<'a, P, T>)>) -> bool {
    let rects: Vec<Rect> = names.map(|(_, name)| name.place.spaced()).collect();
    let mut pairs = rects.iter().enumerate();
    pairs.any(|(i, a)| rects[..i].iter().any(|b| a.overlaps(b)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Rng, rect};
    use crate::{Orientation, PortNames};

    type TestBlock = Block<'static, u8, usize, ()>;

    /// Returns a block that draws the names of all ports, which are given as
    /// side, offset and name.
    fn block(rect: Rect, ports: &[(Side, f32, &'static str)]) -> TestBlock {
        let ports = ports
            .iter()
            .enumerate()
            .map(|(id, &(side, offset, name))| Port::input(id, name, offset, ()).on_side(side));
        Block::new(0, "block", rect, Orientation::Right, ports).with_port_names(PortNames::All)
    }

    /// Places the names at the size 10, with characters of 5 by 10.
    fn places(block: &TestBlock) -> Vec<TextPlace> {
        let names = block.place_port_names(10.0, |text| text.chars().count() as f32 * 0.5);
        names.into_iter().map(|name| name.place).collect()
    }

    fn directions(block: &TestBlock) -> Vec<TextDirection> {
        places(block).iter().map(|place| place.direction).collect()
    }

    /// Returns the common size of the names.
    #[track_caller]
    fn size(block: &TestBlock) -> f32 {
        let places = places(block);
        assert!(places.iter().all(|place| place.size == places[0].size));
        places[0].size
    }

    #[track_caller]
    fn assert_free(block: &TestBlock) {
        let places = places(block);
        for (i, a) in places.iter().enumerate() {
            for b in &places[..i] {
                assert!(!a.rect().overlaps(&b.rect()), "{a:?} {b:?}");
            }
        }
    }

    use Side::{Bottom, Left, Right, Top};
    use TextDirection::{Level, Upright};

    #[test]
    fn names_with_space_are_level_at_every_side() {
        let sides = [
            (Left, 0.5, "ab"),
            (Right, 0.5, "ab"),
            (Top, 0.5, "ab"),
            (Bottom, 0.5, "ab"),
        ];
        let block = block(rect(0.0, 0.0, 100.0, 100.0), &sides);
        let rects: Vec<Rect> = places(&block).iter().map(TextPlace::rect).collect();
        assert_eq!(directions(&block), [Level; 4]);
        assert_eq!(rects[0], rect(4.0, 45.0, 10.0, 10.0));
        assert_eq!(rects[1], rect(86.0, 45.0, 10.0, 10.0));
        assert_eq!(rects[2].center().x, 50.0);
        assert_eq!(rects[3].center().x, 50.0);
        // The same distance from the top and the bottom.
        assert!((rects[2].min().y - (100.0 - rects[3].max().y)).abs() < 1e-3);
    }

    #[test]
    fn crowded_names_are_upright_on_their_side_only() {
        let ports = [
            (Top, 0.4, "first"),
            (Top, 0.6, "second"),
            (Bottom, 0.2, "ab"),
            (Bottom, 0.8, "cd"),
        ];
        let mut block = block(rect(0.0, 0.0, 100.0, 100.0), &ports);
        assert_eq!(directions(&block), [Upright, Upright, Level, Level]);
        let top = places(&block)[0].rect();
        assert_eq!(top, rect(35.0, 4.0, 10.0, 25.0));

        for port in &mut block.ports {
            port.side = if port.side == Top { Bottom } else { Top };
        }
        assert_eq!(directions(&block), [Upright, Upright, Level, Level]);
        let bottom = places(&block)[0].rect();
        assert_eq!(bottom, rect(35.0, 71.0, 10.0, 25.0));
        assert_free(&block);
    }

    #[test]
    fn neighbours_keep_a_gap() {
        // The names are 20 wide, and the gap is 3.
        let at = |distance: f32| {
            let ports = [(Top, 0.0, "abcd"), (Top, distance / 100.0, "efgh")];
            directions(&block(rect(0.0, 0.0, 100.0, 100.0), &ports))
        };
        assert_eq!(at(22.0), [Upright; 2]);
        assert_eq!(at(24.0), [Level; 2]);
    }

    #[test]
    fn close_names_shrink_to_the_largest_free_step() {
        let at = |height: f32| {
            let ports = [(Left, 0.0, "a"), (Left, 1.0, "b"), (Right, 0.5, "far")];
            size(&block(rect(0.0, 0.0, 100.0, height), &ports))
        };
        assert_eq!(at(10.0), 10.0);
        assert_eq!(at(9.5), 9.0);
        assert_eq!(at(6.5), 6.0);
        assert_eq!(at(5.5), 5.0);
        // Too close even for the smallest size.
        assert_eq!(at(1.0), 5.0);
    }

    #[test]
    fn names_of_opposite_sides_shrink_when_they_meet() {
        let sides = [(Left, 0.5, "abcd"), (Right, 0.5, "efgh")];
        // 2 * (4 + 20) and the gap of 3 take 51.
        assert_eq!(size(&block(rect(0.0, 0.0, 52.0, 40.0), &sides)), 10.0);
        let narrow = block(rect(0.0, 0.0, 40.0, 40.0), &sides);
        assert_eq!(size(&narrow), 7.0);
        assert_free(&narrow);

        let upright = [
            (Top, 0.4, "abcd"),
            (Top, 0.6, "abcd"),
            (Bottom, 0.4, "abcd"),
            (Bottom, 0.6, "abcd"),
        ];
        let low = block(rect(0.0, 0.0, 60.0, 40.0), &upright);
        assert_eq!(directions(&low), [Upright; 4]);
        assert_eq!(size(&low), 7.0);
        assert_free(&low);
    }

    #[test]
    fn empty_names_take_no_space() {
        let ports = [(Top, 0.5, "abcd"), (Top, 0.5, ""), (Left, 0.5, "")];
        let block = block(rect(0.0, 0.0, 40.0, 20.0), &ports);
        assert_eq!(directions(&block), [Level]);
        assert_eq!(size(&block), 10.0);
    }

    #[test]
    fn a_text_takes_the_place_of_the_name() {
        let ports = [(Left, 0.5, "negative"), (Bottom, 0.5, "positive")];
        let mut block = block(rect(0.0, 0.0, 40.0, 40.0), &ports);
        let sign = block.ports.remove(0).with_text("-");
        block.ports.insert(0, sign);
        assert_eq!(block.ports[0].drawn_text(), "-");
        assert_eq!(block.ports[0].name, "negative");
        assert_eq!(block.ports[1].drawn_text(), "positive");
        assert_eq!(places(&block)[0].rect(), rect(4.0, 15.0, 5.0, 10.0));

        let hidden = block.ports.remove(1).with_text("");
        block.ports.push(hidden);
        assert_eq!(places(&block).len(), 1);
    }

    #[test]
    fn only_drawn_names_have_a_place() {
        let ports = [(Top, 0.2, "a"), (Top, 0.8, "b")];
        let mut block = block(rect(0.0, 0.0, 40.0, 20.0), &ports);
        block.port_names = PortNames::Several;
        assert_eq!(places(&block).len(), 2);
        block.ports.pop();
        assert_eq!(places(&block), []);
    }

    #[test]
    fn orientation_moves_the_rules_to_the_canvas_sides() {
        let ports = [
            (Left, 0.4, "first"),
            (Left, 0.6, "second"),
            (Right, 0.5, "out"),
        ];
        let mut block = block(rect(0.0, 0.0, 100.0, 100.0), &ports);
        for orientation in Orientation::ALL {
            block.orientation = orientation;
            let expected = match orientation {
                Orientation::Right | Orientation::Left => [Level; 3],
                Orientation::Down | Orientation::Up => [Upright, Upright, Level],
            };
            assert_eq!(directions(&block), expected, "{orientation:?}");
            assert_eq!(size(&block), 10.0);
            for place in places(&block) {
                assert!(block.rect.contains_rect(&place.rect()), "{place:?}");
            }
            assert_free(&block);
        }
    }

    /// Returns a block with names on all sides, some of them crowded.
    fn random(rng: &mut Rng) -> TestBlock {
        let ports: Vec<_> = (0..2 + rng.below(6))
            .map(|_| {
                let name = ["a", "in", "reset", "feedback"][rng.below(4)];
                (Side::ALL[rng.below(4)], rng.below(11) as f32 / 10.0, name)
            })
            .collect();
        let extent = |rng: &mut Rng| 20.0 + rng.below(10) as f32 * 10.0;
        block(rect(0.0, 0.0, extent(rng), extent(rng)), &ports)
    }

    #[test]
    fn port_order_does_not_matter() {
        let mut rng = Rng::new(3);
        for _ in 0..500 {
            let mut block = random(&mut rng);
            let by_id = |block: &TestBlock| {
                let mut ids: Vec<usize> = block.ports.iter().map(|port| port.id).collect();
                let mut places: Vec<_> = ids.drain(..).zip(places(block)).collect();
                places.sort_by_key(|(id, _)| *id);
                places
            };
            let before = by_id(&block);
            rng.shuffle(&mut block.ports);
            assert_eq!(by_id(&block), before);
        }
    }

    #[test]
    fn position_does_not_matter() {
        let mut rng = Rng::new(5);
        for _ in 0..500 {
            let mut block = random(&mut rng);
            let decided = |block: &TestBlock| {
                let places = places(block);
                let places = places.iter().map(|place| (place.direction, place.size));
                places.collect::<Vec<_>>()
            };
            let before = decided(&block);
            let corner = block.rect;
            for _ in 0..20 {
                let offset = |rng: &mut Rng| rng.below(2_000_000) as f32 / 97.0 - 10_000.0;
                block.rect = corner.translated(Vec2::new(offset(&mut rng), offset(&mut rng)));
                assert_eq!(decided(&block), before, "{:?}", block.rect);
            }
        }
    }
}
