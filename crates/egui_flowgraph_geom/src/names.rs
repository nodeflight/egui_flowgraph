//! Placement of port names inside blocks.

use std::borrow::Cow;

use crate::{Anchor, Block, Point, Port, Rect, Side, Vec2};

/// Distance of a text from the edge of the block, at the end of the text that
/// is next to the edge. Relative to the text size, as all distances here.
const INSET: f32 = 0.4;

/// Distance of the centre line of a level text from the top or bottom edge.
const INSET_ACROSS: f32 = 0.96;

/// Smallest distance between the end of a text and another text.
const GAP: f32 = 0.3;

/// End of a name that is drawn shortened.
const ELLIPSIS: char = '\u{2026}';

/// Smallest size of a name, relative to the normal one.
const MIN_SCALE: f32 = 0.5;

/// Larger sizes, in the order in which they are tried.
const STEPS: [f32; 5] = [1.0, 0.9, 0.8, 0.7, 0.6];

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
    /// The port.
    pub port: &'a Port<'a, P, T>,
    /// Text to draw at the place.
    ///
    /// Differs from [`Port::drawn_text`] exactly when the block has no room for all
    /// of it. An application can then show the full name elsewhere, for example under
    /// the pointer.
    pub text: Cow<'a, str>,
    /// Place of `text` on the canvas. Its width and rectangle belong to the shortened
    /// text.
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
    /// - A name that is longer than the block shrinks by the largest factor of `0.9`,
    ///   `0.8` and so on down to `0.5` at which it fits. If it does not fit even at
    ///   `0.5`, it has this size and ends with an ellipsis. The other names keep their
    ///   size.
    /// - If names of the block still overlap, the largest of the same factors without an
    ///   overlap limits the size of all of them. Names that overlap even at `0.5` have
    ///   this size. Those that meet from opposite sides then end with an ellipsis, and
    ///   each has at least half of the length. Names that overlap for other reasons
    ///   stay complete.
    /// - A level name at the top or bottom can take the whole width of the block. One
    ///   that is longer at the normal size moves along the edge to stay inside. A
    ///   shorter one stays centred on its port, also where it leaves the block near a
    ///   corner.
    ///
    /// Directions and sizes depend neither on the order of the ports nor on the
    /// position of the block. They stay the same at every zoom if `width` does
    /// not depend on the zoom.
    pub fn place_port_names(
        &self,
        size: f32,
        width: impl Fn(&str) -> f32,
    ) -> Vec<PortName<'_, P, T>> {
        // The width and height of a block that moves vary by rounding errors.
        // Without the position and these errors, the decisions stay the same.
        let round = |length: f32| (length * 64.0).round() / 64.0;
        let extent = self.rect.size();
        let extent = Vec2::new(round(extent.x), round(extent.y));
        let local = Rect::from_min_size(Point::default(), extent);

        let ports = self.ports.iter();
        let mut names: Vec<_> = ports
            .filter(|port| !port.drawn_text().is_empty() && self.shows_port_names(port.direction))
            .map(|port| {
                let text = port.drawn_text();
                let width = width(text);
                Name {
                    port,
                    side: self.orientation.canvas_side(port.side),
                    is_long: width * size > extent.x,
                    scale: 1.0,
                    text: Cow::Borrowed(text),
                    width,
                }
            })
            .collect();

        let mut upright = vec![Side::Top, Side::Bottom];
        upright.retain(|side| {
            let names = names.iter().filter(|name| name.side == *side);
            overlap(names.map(|name| name.place(&local, &[], size)))
        });
        // Length shrinks and shortens only the name that is too long.
        for name in &mut names {
            let fits = |scale: &f32| {
                let size = size * scale;
                name.width * size <= name.room(extent, &upright, size)
            };
            if let Some(scale) = STEPS.into_iter().find(fits) {
                name.scale = scale;
            } else {
                name.scale = MIN_SCALE;
                let size = size * MIN_SCALE;
                name.shorten(name.room(extent, &upright, size) / size, &width);
            }
        }
        let size_of = |name: &Name<'_, P, T>, scale: f32| size * name.scale.min(scale);
        let place = |name: &Name<'_, P, T>, rect: &Rect, scale: f32| {
            name.place(rect, &upright, size_of(name, scale))
        };
        let is_free = |scale: &f32| !overlap(names.iter().map(|name| place(name, &local, *scale)));
        let scale = STEPS.into_iter().find(is_free).unwrap_or_else(|| {
            let size = size * MIN_SCALE;
            let limits = limits(&names, &local, &upright, size);
            for (name, limit) in names.iter_mut().zip(limits) {
                name.shorten(limit / size, &width);
            }
            MIN_SCALE
        });
        let names = names.into_iter().map(|name| PortName {
            place: place(&name, &self.rect, scale),
            port: name.port,
            text: name.text,
        });
        names.collect()
    }
}

/// Name before the decision on its size.
struct Name<'a, P, T> {
    port: &'a Port<'a, P, T>,
    /// Side on the canvas.
    side: Side,
    text: Cow<'a, str>,
    /// Width of `text` at the size `1.0`.
    width: f32,
    /// The complete level text at the normal size is wider than the block.
    is_long: bool,
    /// Largest size at which the name is not longer than the block, relative to the
    /// normal one.
    scale: f32,
}

impl<P, T> Name<'_, P, T> {
    /// Returns the place in a block at `rect` with upright names at the sides
    /// `upright`.
    fn place(&self, rect: &Rect, upright: &[Side], size: f32) -> TextPlace {
        let side = self.side;
        let (direction, align, inset) = match side {
            Side::Left => (TextDirection::Level, TextAlign::Start, INSET),
            Side::Right => (TextDirection::Level, TextAlign::End, INSET),
            Side::Top if upright.contains(&side) => (TextDirection::Upright, TextAlign::End, INSET),
            Side::Bottom if upright.contains(&side) => {
                (TextDirection::Upright, TextAlign::Start, INSET)
            }
            Side::Top | Side::Bottom => (TextDirection::Level, TextAlign::Middle, INSET_ACROSS),
        };
        let anchor = Anchor {
            position: rect.point_on_side(side, self.port.offset),
            side,
        };
        let mut position = anchor.position + anchor.normal() * (size * -inset);
        let width = self.width * size;
        if align == TextAlign::Middle && self.is_long {
            // Distance from the middle of the block at which the text has the inset,
            // as far as there is room for it.
            let room = (rect.size().x - width) * 0.5;
            let room = (room - size * INSET).max(0.0);
            let center = rect.center().x;
            position.x = center + (position.x - center).clamp(-room, room);
        }
        TextPlace {
            position,
            align,
            direction,
            size,
            width,
        }
    }

    /// Returns the length that the name can have in a block of the size `extent`.
    fn room(&self, extent: Vec2, upright: &[Side], size: f32) -> f32 {
        let length = match self.side {
            Side::Left | Side::Right => extent.x,
            side if upright.contains(&side) => extent.y,
            // Centred on the port, without an inset.
            Side::Top | Side::Bottom => return extent.x,
        };
        length - 2.0 * INSET * size
    }

    /// Shortens the text to the largest width up to `limit`, but at least to an
    /// ellipsis. Both widths are for the size `1.0`.
    fn shorten(&mut self, limit: f32, width: impl Fn(&str) -> f32) {
        if self.width <= limit {
            return;
        }
        let shortened = |end: usize| {
            let mut text = self.text[..end].trim_end().to_owned();
            text.push(ELLIPSIS);
            text
        };
        let ends: Vec<usize> = self.text.char_indices().map(|(at, _)| at).collect();
        let fitting = ends.partition_point(|&end| width(&shortened(end)) <= limit);
        let text = shortened(ends[fitting.saturating_sub(1)]);
        let shorter = width(&text);
        // An ellipsis can be wider than a name of one narrow character.
        if shorter < self.width {
            self.width = shorter;
            self.text = Cow::Owned(text);
        }
    }
}

/// Returns the largest length of each name at the smallest size.
fn limits<P, T>(names: &[Name<'_, P, T>], local: &Rect, upright: &[Side], size: f32) -> Vec<f32> {
    let places: Vec<_> = names
        .iter()
        .map(|name| name.place(local, upright, size))
        .collect();
    let limit = |(name, place): (&Name<'_, P, T>, &TextPlace)| {
        let room = name.room(local.size(), upright, size);
        if place.align == TextAlign::Middle {
            return room;
        }
        let rect = place.spaced();
        let shared = room - size * GAP;
        let opposite = names.iter().zip(&places).filter(|(other, at)| {
            other.side == name.side.opposite()
                && at.direction == place.direction
                && at.spaced().overlaps(&rect)
        });
        // The other name has the rest, by the same rule.
        opposite
            .map(|(_, other)| (shared * 0.5).max(shared - other.width))
            .fold(room, f32::min)
    };
    names.iter().zip(&places).map(limit).collect()
}

/// Returns whether two of the places are closer than the gap.
fn overlap(places: impl Iterator<Item = TextPlace>) -> bool {
    let rects: Vec<Rect> = places.map(|place| place.spaced()).collect();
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

    /// Width of characters of 5 by 10.
    fn width(text: &str) -> f32 {
        text.chars().count() as f32 * 0.5
    }

    /// Returns the texts that are drawn at the size 10.
    fn texts(block: &TestBlock) -> Vec<String> {
        let names = block.place_port_names(10.0, width).into_iter();
        names.map(|name| name.text.into_owned()).collect()
    }

    /// Places the names at the size 10, with characters of 5 by 10.
    fn places(block: &TestBlock) -> Vec<TextPlace> {
        let names = block.place_port_names(10.0, width);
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
    fn long_names_shrink_before_they_are_shortened() {
        let at = |name: &'static str| {
            let block = block(rect(0.0, 0.0, 40.0, 40.0), &[(Left, 0.5, name)]);
            (size(&block), texts(&block).remove(0))
        };
        // The insets take 0.8 of the size, and each character 0.5.
        assert_eq!(at("123456"), (10.0, "123456".into()));
        assert_eq!(at("1234567"), (9.0, "1234567".into()));
        assert_eq!(at("12345678901234"), (5.0, "12345678901234".into()));
        assert_eq!(at("123456789012345"), (5.0, "1234567890123\u{2026}".into()));
        // No blank before the ellipsis.
        assert_eq!(at("123456789012 45"), (5.0, "123456789012\u{2026}".into()));
    }

    #[test]
    fn a_short_name_beside_a_long_one_keeps_its_place() {
        let long = "a name far longer than the block";
        let sizes =
            |places: &[TextPlace]| places.iter().map(|place| place.size).collect::<Vec<_>>();
        let at = |ports: &[_]| places(&block(rect(0.0, 0.0, 40.0, 40.0), ports));
        let alone = at(&[(Left, 0.8, "in")]);
        let both = at(&[(Left, 0.2, long), (Left, 0.8, "in")]);
        assert_eq!(alone[0].size, 10.0);
        assert_eq!(both[1], alone[0]);
        assert_eq!(both[0], at(&[(Left, 0.2, long)])[0]);
        // Each name shrinks by itself.
        let ports = [(Left, 0.2, "1234567"), (Left, 0.8, "123456789")];
        assert_eq!(sizes(&at(&ports)), [9.0, 7.0]);
        // An overlap limits both.
        let meeting = at(&[(Left, 0.5, long), (Right, 0.5, "in")]);
        assert_eq!(sizes(&meeting), [5.0, 5.0]);
    }

    #[test]
    fn long_upright_names_end_inside_the_block() {
        let name = "a name far longer than the block";
        for side in [Top, Bottom] {
            let ports = [(side, 0.4, name), (side, 0.6, name)];
            let block = block(rect(0.0, 0.0, 100.0, 40.0), &ports);
            assert_eq!(directions(&block), [Upright; 2]);
            assert_eq!(texts(&block), ["a name far lo\u{2026}"; 2]);
            for place in places(&block) {
                assert!(block.rect.contains_rect(&place.rect()), "{place:?}");
            }
        }
    }

    #[test]
    fn long_level_names_move_inside_the_block() {
        for side in [Top, Bottom] {
            for offset in [0.0, 0.3, 1.0] {
                // 45 long at the normal size, and 36 at 0.8.
                let block = block(rect(0.0, 0.0, 40.0, 40.0), &[(side, offset, "123456789")]);
                assert_eq!(directions(&block), [Level]);
                assert_eq!(
                    (size(&block), texts(&block)),
                    (8.0, vec!["123456789".into()])
                );
                let place = places(&block)[0].rect();
                assert!(block.rect.contains_rect(&place), "{offset} {place:?}");
            }
        }
        // As long as the block, or shorter near a corner.
        let whole = block(rect(0.0, 0.0, 40.0, 40.0), &[(Top, 0.5, "12345678")]);
        assert_eq!(size(&whole), 10.0);
        let corner = block(rect(0.0, 0.0, 40.0, 40.0), &[(Top, 0.0, "1234")]);
        assert_eq!(places(&corner)[0].rect().min().x, -10.0);
    }

    #[test]
    fn opposite_names_share_the_length() {
        let long = "abcdefghijklmnopqrstuvwxyz";
        let at = |left, right, height: f32| {
            let ports = [(Left, 0.5, left), (Right, height, right)];
            texts(&block(rect(0.0, 0.0, 54.0, 40.0), &ports))
        };
        // 54 - 4 for the insets and 1.5 for the gap leave 48.5, for characters of 2.5.
        let half = "abcdefgh\u{2026}";
        assert_eq!(at(long, long, 0.5), [half, half]);
        let rest = "abcdefghijklmnop\u{2026}";
        assert_eq!(at(long, "in", 0.5), [rest, "in"]);
        assert_eq!(at("in", long, 0.5), ["in", rest]);
        // In another row.
        let alone = "abcdefghijklmnopqrs\u{2026}";
        assert_eq!(at(long, long, 1.0), [alone, alone]);

        let block = block(
            rect(0.0, 0.0, 54.0, 40.0),
            &[(Left, 0.5, long), (Right, 0.5, long)],
        );
        assert_free(&block);
    }

    #[test]
    fn crowded_names_of_one_side_stay_complete() {
        let ports = [(Left, 0.5, "abcd"), (Left, 0.55, "efgh")];
        let block = block(rect(0.0, 0.0, 40.0, 40.0), &ports);
        assert_eq!(size(&block), 5.0);
        assert_eq!(texts(&block), ["abcd", "efgh"]);
    }

    #[test]
    fn a_name_is_never_replaced_by_a_wider_ellipsis() {
        let block = block(
            rect(0.0, 0.0, 4.0, 40.0),
            &[(Left, 0.5, "i"), (Left, 0.9, "wide")],
        );
        let width = |text: &str| text.chars().map(|c| if c == 'i' { 0.6 } else { 0.7 }).sum();
        let names = block.place_port_names(10.0, width);
        assert_eq!(names[0].text, "i");
        assert_eq!(names[1].text, "\u{2026}");
    }

    #[test]
    fn names_that_fit_are_measured_once() {
        let calls = std::cell::Cell::new(0);
        let ports = [(Left, 0.5, "in"), (Right, 0.5, "out"), (Top, 0.5, "reset")];
        block(rect(0.0, 0.0, 100.0, 100.0), &ports).place_port_names(10.0, |text| {
            calls.set(calls.get() + 1);
            width(text)
        });
        assert_eq!(calls.get(), ports.len());
    }

    /// Places the names by the rule for overlaps alone, for blocks at the origin.
    fn placed_by_overlap(block: &TestBlock) -> Vec<TextPlace> {
        let place = |port: &Port<'_, usize, ()>, upright: &[Side], size: f32| {
            let side = block.orientation.canvas_side(port.side);
            let is_upright = upright.contains(&side);
            let (align, inset) = match side {
                Left => (TextAlign::Start, 0.4),
                Right => (TextAlign::End, 0.4),
                Top if is_upright => (TextAlign::End, 0.4),
                Bottom if is_upright => (TextAlign::Start, 0.4),
                Top | Bottom => (TextAlign::Middle, 0.96),
            };
            let position = block.rect.point_on_side(side, port.offset);
            let normal = Anchor { position, side }.normal();
            TextPlace {
                position: position + normal * (size * -inset),
                align,
                direction: if is_upright { Upright } else { Level },
                size,
                width: width(&port.name) * size,
            }
        };
        let mut upright = vec![Top, Bottom];
        upright.retain(|side| {
            let ports = block.ports.iter();
            let at_side = ports.filter(|p| block.orientation.canvas_side(p.side) == *side);
            overlap(at_side.map(|port| place(port, &[], 10.0)))
        });
        let at = |scale: f32| {
            let ports = block.ports.iter();
            ports
                .map(|port| place(port, &upright, 10.0 * scale))
                .collect::<Vec<_>>()
        };
        let free = [1.0, 0.9, 0.8, 0.7, 0.6].into_iter().map(at);
        let mut free = free.filter(|places| !overlap(places.iter().copied()));
        free.next().unwrap_or_else(|| at(0.5))
    }

    #[test]
    fn length_does_not_matter_in_blocks_without_long_names() {
        let mut rng = Rng::new(17);
        let mut checked = [0, 0];
        for _ in 0..3000 {
            let mut block = random(&mut rng);
            block.orientation = Orientation::ALL[rng.below(4)];
            let expected = placed_by_overlap(&block);
            let extent = block.rect.size();
            let fits = |place: &TextPlace| {
                let length = place.width / place.size * 10.0;
                match (place.direction, place.align) {
                    (Level, TextAlign::Middle) => length <= extent.x,
                    (Level, _) => length + 8.0 <= extent.x,
                    (Upright, _) => length + 8.0 <= extent.y,
                }
            };
            if !expected.iter().all(fits) {
                continue;
            }
            let is_smallest = expected.iter().any(|place| place.size == 5.0);
            checked[usize::from(is_smallest)] += 1;
            let names = block.place_port_names(10.0, width);
            for (name, expected) in names.iter().zip(&expected) {
                if name.text == name.port.name {
                    assert_eq!(name.place, *expected, "{block:?}");
                } else {
                    // Meets another name at the smallest size.
                    assert_eq!((name.place.size, expected.size), (5.0, 5.0));
                }
            }
        }
        assert!(checked[0] > 500 && checked[1] > 100, "{checked:?}");
    }

    #[test]
    fn no_name_passes_the_opposite_edge() {
        let mut rng = Rng::new(13);
        for _ in 0..2000 {
            let mut block = random(&mut rng);
            block.orientation = Orientation::ALL[rng.below(4)];
            for port in &mut block.ports {
                port.name = "x".repeat(1 + rng.below(40)).into();
            }
            // Blocks that move have rounding errors.
            let area = block.rect.expanded(0.02);
            for name in block.place_port_names(10.0, width) {
                let (rect, port) = (name.place.rect(), name.port);
                let inside = match block.orientation.canvas_side(port.side) {
                    Left => rect.max().x <= area.max().x,
                    Right => rect.min().x >= area.min().x,
                    Top | Bottom if name.place.direction == Upright => {
                        rect.min().y >= area.min().y && rect.max().y <= area.max().y
                    }
                    Top | Bottom => {
                        let is_short = width(&port.name) * 10.0 <= block.rect.size().x;
                        is_short || (rect.min().x >= area.min().x && rect.max().x <= area.max().x)
                    }
                };
                assert!(inside, "{rect:?} {:?} {:?}", port.name, block.rect);
            }
        }
    }

    #[test]
    fn place_is_the_area_of_the_drawn_text() {
        let ports = [(Left, 0.5, "a name far longer than the block")];
        let block = block(rect(0.0, 0.0, 40.0, 40.0), &ports);
        let names = block.place_port_names(10.0, width);
        let PortName { port, text, place } = &names[0];
        // 40 - 2 * 2 leave 36 for characters of 2.5.
        assert_eq!(text, "a name far lo\u{2026}");
        assert_eq!(place.width, width(text) * place.size);
        assert!(place.width < width(port.drawn_text()) * place.size);
        assert_eq!(place.rect(), rect(2.0, 17.5, 35.0, 5.0));
        assert!(block.rect.contains_rect(&place.rect()));
    }

    #[test]
    fn text_differs_from_the_name_exactly_when_shortened() {
        let mut rng = Rng::new(11);
        let mut shortened = 0;
        for _ in 0..500 {
            let mut block = random(&mut rng);
            for port in &mut block.ports {
                port.name = "x".repeat(1 + rng.below(40)).into();
            }
            for PortName { port, text, place } in block.place_port_names(10.0, width) {
                assert_eq!(place.width, width(&text) * place.size);
                let is_shorter = place.width < width(port.drawn_text()) * place.size;
                assert_eq!(text != port.drawn_text(), is_shorter);
                assert_eq!(text.ends_with(ELLIPSIS), is_shorter);
                shortened += usize::from(is_shorter);
            }
        }
        assert!(shortened > 100, "{shortened}");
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
