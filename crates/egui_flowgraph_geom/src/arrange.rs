//! Alignment and even distribution of blocks.

use std::cmp::Ordering;
use std::collections::HashSet;

use crate::{Axis, Block, BlockOf, Diagram, Rect, Scene, Vec2};

/// Line on which [`Scene::align`] places blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Alignment {
    /// Left edges on the leftmost one.
    Left,
    /// Centres on the vertical centre line.
    CenterX,
    /// Right edges on the rightmost one.
    Right,
    /// Top edges on the topmost one.
    Top,
    /// Centres on the horizontal centre line.
    CenterY,
    /// Bottom edges on the lowest one.
    Bottom,
}

impl Alignment {
    /// All alignments.
    pub const ALL: [Alignment; 6] = [
        Alignment::Left,
        Alignment::CenterX,
        Alignment::Right,
        Alignment::Top,
        Alignment::CenterY,
        Alignment::Bottom,
    ];

    /// Returns the axis along which blocks move.
    const fn axis(self) -> Axis {
        match self {
            Alignment::Left | Alignment::CenterX | Alignment::Right => Axis::X,
            Alignment::Top | Alignment::CenterY | Alignment::Bottom => Axis::Y,
        }
    }

    /// Returns the position of the aligned line of a rectangle.
    fn line(self, rect: &Rect) -> f64 {
        let [min, max] = extent(self.axis(), rect);
        match self {
            Alignment::Left | Alignment::Top => min,
            Alignment::CenterX | Alignment::CenterY => (min + max) / 2.0,
            Alignment::Right | Alignment::Bottom => max,
        }
    }
}

/// Movement of a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlockMove<B> {
    /// Id of the block.
    pub block: B,
    /// Movement to add to the rectangle of the block.
    pub offset: Vec2,
}

impl<'a, D: Diagram> Scene<'a, D> {
    /// Returns the moves that align `blocks` with an edge or the centre of the
    /// rectangle around them.
    ///
    /// Lists only blocks that move, in the order of the scene. Repeated and
    /// unknown ids and blocks that are not finite are ignored. Movements within
    /// the rounding of `f32` or beyond its range are left out, so aligned blocks
    /// give no moves.
    ///
    /// The application applies all moves as one undo step. As after a rotation,
    /// [`simplified_routes`](Scene::simplified_routes) then finds the bends that
    /// the moves make obsolete.
    pub fn align<'i>(
        &self,
        blocks: impl IntoIterator<Item = &'i D::BlockId>,
        alignment: Alignment,
    ) -> Vec<BlockMove<D::BlockId>>
    where
        D::BlockId: 'i,
    {
        let blocks = self.listed(blocks);
        let Some(bounds) = around(&blocks) else {
            return vec![];
        };
        let line = alignment.line(&bounds);
        let deltas = blocks
            .into_iter()
            .map(|block| (block, line - alignment.line(&block.rect)));
        moves(deltas, alignment.axis(), &bounds)
    }

    /// Returns the moves that make the gaps between neighbouring `blocks` equal
    /// along `axis`.
    ///
    /// The blocks are ordered by their centres on the axis, then by their centres
    /// on the other axis, then by their edges. The first and the last block stay.
    /// If the blocks between them are too wide for the space, all blocks overlap
    /// by the same length. Fewer than three blocks give no moves.
    ///
    /// Lists only blocks that move, by the rules of [`align`](Scene::align), and
    /// the application applies the moves in the same way. Evenly distributed
    /// blocks give no moves. Blocks of different widths can overlap so far that
    /// the moves change the order of their centres; another call then moves them
    /// again.
    pub fn distribute<'i>(
        &self,
        blocks: impl IntoIterator<Item = &'i D::BlockId>,
        axis: Axis,
    ) -> Vec<BlockMove<D::BlockId>>
    where
        D::BlockId: 'i,
    {
        let blocks = self.listed(blocks);
        let Some(bounds) = around(&blocks) else {
            return vec![];
        };
        // Indices, since the moves keep the order of the scene.
        let mut order: Vec<usize> = (0..blocks.len()).collect();
        order.sort_by(|&a, &b| {
            let [a, b] = [a, b].map(|i| {
                let (along, across) = (
                    extent(axis, &blocks[i].rect),
                    extent(axis.other(), &blocks[i].rect),
                );
                let center = |[min, max]: [f64; 2]| min + max;
                [center(along), center(across), along[0], across[0]]
            });
            let pairs = a.iter().zip(&b);
            pairs.fold(Ordering::Equal, |order, (a, b)| order.then(a.total_cmp(b)))
        });
        let [first, inner @ .., last] = &order[..] else {
            return vec![];
        };
        let extent = |i: usize| extent(axis, &blocks[i].rect);
        let width = |i: usize| extent(i)[1] - extent(i)[0];
        let (start, end) = (extent(*first)[1], extent(*last)[0]);
        let widths: f64 = inner.iter().map(|&i| width(i)).sum();
        let gap = (end - start - widths) / (inner.len() + 1) as f64;

        let mut deltas = vec![0.0; blocks.len()];
        let mut position = start;
        for &i in inner {
            position += gap;
            deltas[i] = position - extent(i)[0];
            position += width(i);
        }
        moves(blocks.into_iter().zip(deltas), axis, &bounds)
    }

    /// Returns the finite blocks with the given ids, in the order of the scene.
    fn listed<'i>(&self, ids: impl IntoIterator<Item = &'i D::BlockId>) -> Vec<&BlockOf<'a, D>>
    where
        D::BlockId: 'i,
    {
        let mut ids: HashSet<&D::BlockId> = ids.into_iter().collect();
        let blocks = self.blocks().iter();
        // The first of several blocks with the same id counts, as in a lookup.
        blocks
            .filter(|block| ids.remove(&block.id) && block.rect.is_finite())
            .collect()
    }
}

/// Returns the edges of a rectangle on an axis, in `f64` to avoid overflow.
fn extent(axis: Axis, rect: &Rect) -> [f64; 2] {
    [rect.min(), rect.max()].map(|point| axis.of(point).into())
}

/// Returns the rectangle around `blocks`; `None` without blocks.
fn around<B, P, T>(blocks: &[&Block<'_, B, P, T>]) -> Option<Rect> {
    let rects = blocks.iter().map(|block| block.rect);
    rects.reduce(|a, b| a.union(&b))
}

/// Lists the blocks that move along `axis`. `bounds` is the rectangle around all
/// blocks.
fn moves<'b, B: Clone + 'b, P: 'b, T: 'b>(
    deltas: impl Iterator<Item = (&'b Block<'b, B, P, T>, f64)>,
    axis: Axis,
    bounds: &Rect,
) -> Vec<BlockMove<B>> {
    // Applied offsets round, so positions that should be equal differ in the last
    // digits. The tolerance is the one of the guides in `Snapping`.
    let [min, max] = extent(axis, bounds);
    let tolerance = min.abs().max(max.abs()).max(1.0) * 1e-5;
    deltas
        .filter(|(_, delta)| delta.abs() > tolerance)
        .map(|(block, delta)| (block, delta as f32))
        // A block cannot move further than the range of `f32` in one step.
        .filter(|(_, delta)| delta.is_finite())
        .map(|(block, delta)| BlockMove {
            block: block.id.clone(),
            offset: match axis {
                Axis::X => Vec2::new(delta, 0.0),
                Axis::Y => Vec2::new(0.0, delta),
            },
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Rng, TestDiagram, rect};

    fn diagram(rects: &[Rect]) -> TestDiagram {
        let mut diagram = TestDiagram::default();
        for &rect in rects {
            let id = diagram.block(0.0, 0.0);
            diagram.blocks[id as usize].rect = rect;
        }
        diagram
    }

    fn apply(diagram: &mut TestDiagram, moves: &[BlockMove<u32>]) {
        for BlockMove { block, offset } in moves {
            let rect = &mut diagram.blocks[*block as usize].rect;
            *rect = rect.translated(*offset);
        }
    }

    fn moves(offsets: &[(u32, f32, f32)]) -> Vec<BlockMove<u32>> {
        let moves = offsets.iter().map(|&(block, x, y)| BlockMove {
            block,
            offset: Vec2::new(x, y),
        });
        moves.collect()
    }

    #[test]
    fn blocks_align_with_the_rectangle_around_them() {
        let diagram = diagram(&[
            rect(0.0, 10.0, 40.0, 20.0),
            rect(500.0, 500.0, 10.0, 10.0),
            rect(20.0, 40.0, 80.0, 60.0),
            rect(10.0, 0.0, 20.0, 30.0),
        ]);
        let scene = Scene::new(&diagram);
        for (alignment, expected) in [
            (
                Alignment::Left,
                [(2, -20.0, 0.0), (3, -10.0, 0.0)].as_slice(),
            ),
            (
                Alignment::CenterX,
                &[(0, 30.0, 0.0), (2, -10.0, 0.0), (3, 30.0, 0.0)],
            ),
            (Alignment::Right, &[(0, 60.0, 0.0), (3, 70.0, 0.0)]),
            (Alignment::Top, &[(0, 0.0, -10.0), (2, 0.0, -40.0)]),
            (
                Alignment::CenterY,
                &[(0, 0.0, 30.0), (2, 0.0, -20.0), (3, 0.0, 35.0)],
            ),
            (Alignment::Bottom, &[(0, 0.0, 70.0), (3, 0.0, 70.0)]),
        ] {
            assert_eq!(
                scene.align(&[0, 2, 3], alignment),
                moves(expected),
                "{alignment:?}"
            );
        }
    }

    #[test]
    fn distribution_makes_gaps_equal() {
        // The outermost blocks are 1 and 2.
        let mut diagram = diagram(&[
            rect(50.0, 0.0, 20.0, 5.0),
            rect(200.0, 7.0, 40.0, 5.0),
            rect(0.0, 9.0, 10.0, 5.0),
            rect(60.0, 3.0, 40.0, 5.0),
        ]);
        let ids = [0, 1, 2, 3];
        let result = Scene::new(&diagram).distribute(&ids, Axis::X);
        // Free space 190 - 60 in three gaps.
        let gap = 130.0 / 3.0;
        let expected = moves(&[
            (0, 10.0 + gap - 50.0, 0.0),
            (3, 30.0 + 2.0 * gap - 60.0, 0.0),
        ]);
        assert_eq!(result.len(), 2);
        for (result, expected) in result.iter().zip(expected) {
            assert_eq!(result.block, expected.block);
            assert!((result.offset.x - expected.offset.x).abs() < 1e-4);
            assert_eq!(result.offset.y, 0.0);
        }

        for block in &mut diagram.blocks {
            let (min, size) = (block.rect.min(), block.rect.size());
            block.rect = rect(min.y, min.x, size.y, size.x);
        }
        let turned = Scene::new(&diagram).distribute(&ids, Axis::Y);
        for (turned, result) in turned.iter().zip(&result) {
            assert_eq!(turned.offset, Vec2::new(0.0, result.offset.x));
        }
        assert_eq!(turned.len(), 2);
    }

    #[test]
    fn wide_blocks_overlap_by_the_same_length() {
        let diagram = diagram(&[
            rect(0.0, 0.0, 40.0, 10.0),
            rect(10.0, 0.0, 40.0, 10.0),
            rect(60.0, 0.0, 40.0, 10.0),
        ]);
        let result = Scene::new(&diagram).distribute(&[0, 1, 2], Axis::X);
        assert_eq!(result, moves(&[(1, 20.0, 0.0)]));
    }

    #[test]
    fn equal_centres_are_ordered_by_the_other_axis() {
        let diagram = diagram(&[
            rect(0.0, 0.0, 10.0, 10.0),
            rect(20.0, 40.0, 10.0, 10.0),
            rect(20.0, 20.0, 10.0, 10.0),
            rect(90.0, 0.0, 10.0, 10.0),
        ]);
        let result = Scene::new(&diagram).distribute(&[0, 1, 2, 3], Axis::X);
        assert_eq!(result, moves(&[(1, 40.0, 0.0), (2, 10.0, 0.0)]));
    }

    #[test]
    fn repetition_gives_no_moves_and_order_has_no_effect() {
        let mut rng = Rng::new(5);
        let mut moved = 0;
        for _ in 0..300 {
            let mut value = |scale: f32| rng.below(10_000) as f32 * scale;
            // Similar widths keep the order of the centres.
            let rects = [(); 12].map(|()| {
                let (x, y) = (value(0.137) - 700.0, value(0.137) - 700.0);
                rect(x, y, 40.0 + value(1e-4), 40.0 + value(1e-4))
            });
            let mut ids: Vec<u32> = (0..12).collect();
            let arrange = |diagram: &TestDiagram, ids: &[u32], i: usize| {
                let scene = Scene::new(diagram);
                match Alignment::ALL.get(i) {
                    Some(&alignment) => scene.align(ids, alignment),
                    None => scene.distribute(ids, [Axis::X, Axis::Y][i - Alignment::ALL.len()]),
                }
            };
            for i in 0..Alignment::ALL.len() + 2 {
                let mut diagram = diagram(&rects);
                let result = arrange(&diagram, &ids, i);
                rng.shuffle(&mut ids);
                assert_eq!(arrange(&diagram, &ids, i), result);
                moved += result.len();
                apply(&mut diagram, &result);
                assert_eq!(arrange(&diagram, &ids, i), [], "{i}");
            }
        }
        assert!(moved > 20_000, "{moved}");
    }

    #[test]
    fn special_ids_and_blocks_are_ignored() {
        let mut diagram = diagram(&[
            rect(0.0, 0.0, 10.0, 10.0),
            rect(20.0, 0.0, 10.0, 10.0),
            rect(90.0, 0.0, 10.0, 10.0),
            rect(f32::NAN, 0.0, 10.0, 10.0),
            rect(-500.0, 0.0, 10.0, 10.0),
        ]);
        // Lookup finds the first block with the id 1.
        diagram.blocks[4].id = 1;
        let scene = Scene::new(&diagram);
        let ids = [3, 2, 1, 1, 99, 0, 2];
        let expected = moves(&[(1, -20.0, 0.0), (2, -90.0, 0.0)]);
        assert_eq!(scene.align(&ids, Alignment::Left), expected);
        assert_eq!(scene.distribute(&ids, Axis::X), moves(&[(1, 25.0, 0.0)]));

        assert_eq!(scene.distribute(&[0, 1, 1, 3, 99], Axis::X), []);
        assert_eq!(scene.distribute(&[], Axis::X), []);
        assert_eq!(scene.align(&[], Alignment::Left), []);
        assert_eq!(scene.align(&[1], Alignment::Right), []);
    }

    #[test]
    fn offsets_are_finite() {
        let diagram = diagram(&[
            Rect::from_corners(
                crate::Point::new(f32::MIN, 0.0),
                crate::Point::new(f32::MIN, 1.0),
            ),
            rect(0.0, 0.0, 1.0, 1.0),
            Rect::from_corners(
                crate::Point::new(f32::MAX, 0.0),
                crate::Point::new(f32::MAX, 1.0),
            ),
        ]);
        let scene = Scene::new(&diagram);
        let result = scene.align(&[0, 1, 2], Alignment::Left);
        assert_eq!(result, moves(&[(1, f32::MIN, 0.0)]));
    }
}
