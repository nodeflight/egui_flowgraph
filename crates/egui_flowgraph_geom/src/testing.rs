//! Helpers shared by the unit tests.

use crate::path::direction;
use crate::{
    Anchor, Block, BlockOf, CanConnect, Diagram, Endpoint, Orientation, Path, Point, Port,
    PortRefOf, Rect, Route, Side, Vec2, Wire, WireOf,
};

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

/// Diagram with uniform blocks: two inputs and an output, and an input at the
/// bottom.
#[derive(Default)]
pub(crate) struct TestDiagram {
    pub(crate) blocks: Vec<TestBlock>,
    pub(crate) wires: Vec<TestWire>,
}

pub(crate) struct TestBlock {
    pub(crate) id: u32,
    pub(crate) name: String,
    pub(crate) rect: Rect,
    pub(crate) orientation: Orientation,
    pub(crate) text_areas: Vec<Rect>,
}

pub(crate) struct TestWire {
    pub(crate) id: u32,
    pub(crate) source: Endpoint<u32, &'static str>,
    pub(crate) target: Endpoint<u32, &'static str>,
    pub(crate) bends: Vec<Point>,
    /// Empty for a wire without a label.
    pub(crate) label: String,
}

impl TestDiagram {
    /// Adds a block of 40 by 20 that faces right.
    pub(crate) fn block(&mut self, x: f32, y: f32) -> u32 {
        let id = self.blocks.len() as u32;
        self.blocks.push(TestBlock {
            id,
            name: format!("Block {id}"),
            rect: rect(x, y, 40.0, 20.0),
            orientation: Orientation::Right,
            text_areas: vec![],
        });
        id
    }

    /// Adds an automatic wire from the output of a block to the middle input of
    /// another.
    pub(crate) fn wire(&mut self, source: u32, target: u32) -> u32 {
        let id = self.wires.iter().map(|w| w.id + 1).max().unwrap_or(0);
        self.wires.push(TestWire {
            id,
            source: Endpoint::new(source, "out"),
            target: Endpoint::new(target, "in"),
            bends: vec![],
            label: String::new(),
        });
        id
    }

    /// Adds a wire as [`wire`](Self::wire) does, with a label.
    pub(crate) fn labelled_wire(&mut self, source: u32, target: u32, label: &str) -> u32 {
        let id = self.wire(source, target);
        self.wires.last_mut().unwrap().label = label.to_owned();
        id
    }

    /// Moves the block with the id `id`.
    pub(crate) fn move_block(&mut self, id: u32, step: Vec2) {
        let block = self.blocks.iter_mut().find(|b| b.id == id).unwrap();
        block.rect = Rect::from_min_size(block.rect.min() + step, block.rect.size());
    }

    pub(crate) fn random(rng: &mut Rng, blocks: usize, wires: usize) -> Self {
        let mut diagram = Self::default();
        for _ in 0..blocks {
            let at = rng.point(60);
            let id = diagram.block(at.x, at.y);
            diagram.blocks[id as usize].orientation = Orientation::ALL[rng.below(4)];
        }
        for _ in 0..wires {
            let id = diagram.wire(rng.below(blocks) as u32, rng.below(blocks) as u32);
            diagram.wires[id as usize].target.port = ["in", "low", "trim"][rng.below(3)];
        }
        diagram
    }
}

impl Diagram for TestDiagram {
    type BlockId = u32;
    type PortId = &'static str;
    type WireId = u32;
    type PortType = ();

    fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
        self.blocks.iter().map(|b| {
            let ports = [
                Port::input("in", "in", 0.5, ()),
                Port::input("low", "low", 0.75, ()),
                Port::input("trim", "trim", 0.5, ()).on_side(Side::Bottom),
                Port::output("out", "out", 0.5, ()),
            ];
            Block::new(b.id, &b.name, b.rect, b.orientation, ports)
                .with_text_areas(b.text_areas.iter().copied())
        })
    }

    fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
        self.wires.iter().map(|w| {
            let route = Route::from_bends(&w.bends);
            Wire::new(w.id, w.source, w.target, route).with_label(&w.label)
        })
    }

    fn can_connect(
        &self,
        _: PortRefOf<'_, Self>,
        _: PortRefOf<'_, Self>,
        _: Option<&u32>,
    ) -> CanConnect {
        CanConnect::Yes
    }
}
