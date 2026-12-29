//! State that the application keeps between frames.

use std::collections::HashSet;
use std::hash::Hash;

use crate::Viewport;
use crate::fade::Fade;
use crate::geom::{Corner, Diagram, Enclosed, Endpoint, Hit, Point, Routes, Scene};
use crate::keyboard::Steps;
use crate::labels::LabelCache;

/// View and selection of one flowgraph.
///
/// The application owns one value per widget and passes it to
/// [`Flowgraph::new`](crate::Flowgraph::new). `B`, `P` and `W` are the block, port
/// and wire ids of the diagram.
///
/// The value also holds the caches of routes and labels, the drag in progress, and the
/// routes that fade out after it. They are derived or short-lived, so the application
/// cannot access them, and the feature `serde` leaves them out.
#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(
        default,
        bound(
            serialize = "B: serde::Serialize, W: serde::Serialize",
            deserialize = "B: serde::Deserialize<'de> + Eq + Hash, W: serde::Deserialize<'de> + Eq + Hash"
        )
    )
)]
pub struct FlowgraphState<B, P, W> {
    /// Visible part of the canvas.
    pub viewport: Viewport,
    /// Selected blocks and wires.
    pub selection: Selection<B, W>,
    #[cfg_attr(feature = "serde", serde(skip))]
    pub(crate) session: Session<B, P, W>,
}

impl<B, P, W> Default for FlowgraphState<B, P, W> {
    fn default() -> Self {
        Self {
            viewport: Viewport::default(),
            selection: Selection::default(),
            session: Session::default(),
        }
    }
}

/// Part of the state that is never stored.
#[derive(Debug, Clone)]
pub(crate) struct Session<B, P, W> {
    pub(crate) routes: Routes<W>,
    pub(crate) labels: LabelCache,
    pub(crate) drag: Option<Drag<B, P, W>>,
    pub(crate) fade: Fade<B, W>,
    pub(crate) tab_from: TabFrom,
    pub(crate) scrolled_by: ScrollDevice,
}

impl<B, P, W> Default for Session<B, P, W> {
    fn default() -> Self {
        Self {
            routes: Routes::default(),
            labels: LabelCache::default(),
            drag: None,
            fade: Fade::Idle,
            tab_from: TabFrom::default(),
            scrolled_by: ScrollDevice::default(),
        }
    }
}

/// Device of the latest scroll event. egui spreads one notch of a wheel over several
/// frames, and only the first of them has the event.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ScrollDevice {
    /// Has one axis, so it zooms.
    #[default]
    Wheel,
    /// Has both axes, so it moves the view.
    Touchpad,
}

/// Place from which the Tab key goes through the blocks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum TabFrom {
    /// Before the first block: the focus arrived with Tab.
    Start,
    /// At the selected blocks. Without one, Tab goes to the first block and
    /// Shift+Tab to the last.
    #[default]
    Selection,
    /// After the last block: the focus arrived with Shift+Tab.
    End,
}

/// Drag in progress. Each variant holds what the drag needs besides the current
/// pointer position.
#[derive(Debug, Clone)]
pub(crate) enum Drag<B, P, W> {
    /// Moves the canvas.
    Pan {
        /// Canvas point that stays under the pointer.
        grabbed: Point,
    },
    /// Selects the items inside a rectangle.
    Marquee {
        /// Canvas position where the button went down.
        origin: Point,
        /// Selection from before the drag, restored when it is cancelled.
        before: Selection<B, W>,
        mode: MarqueeMode,
    },
    /// Changes the diagram when it ends.
    Edit {
        gesture: Gesture<B, P, W>,
        /// Selection from before the drag, restored when it is cancelled.
        before: Selection<B, W>,
    },
    /// Moves the selected blocks while arrow keys are down.
    Keys {
        /// Movement so far, in steps of the grid.
        steps: Steps,
    },
}

impl<B, P, W> Drag<B, P, W> {
    /// Returns whether the drag shows a preview of a changed diagram.
    pub(crate) const fn is_edit(&self) -> bool {
        matches!(self, Self::Edit { .. } | Self::Keys { .. })
    }
}

/// Drag that changes the diagram.
///
/// Holds where the drag started. The positions of blocks and ports come from the
/// listing of each frame, so the application can change the diagram meanwhile.
#[derive(Debug, Clone)]
pub(crate) enum Gesture<B, P, W> {
    /// Moves the selected blocks.
    Move {
        /// Canvas position where the button went down.
        grabbed: Point,
    },
    /// Moves a corner of a block.
    Resize {
        grabbed: Point,
        block: B,
        corner: Corner,
    },
    /// Moves a wire segment sideways.
    Segment {
        grabbed: Point,
        wire: W,
        /// Corners of the wire from before the drag. The routes of the drag no
        /// longer contain them.
        corners: Vec<Point>,
        /// Index of the segment in the path from before the drag.
        segment: usize,
    },
    /// Draws a new wire from a port.
    Connect { from: Endpoint<B, P> },
    /// Moves an end of a wire.
    Reconnect { wire: W, end: WireEnd },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WireEnd {
    Source,
    Target,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MarqueeMode {
    /// The enclosed items become the selection.
    Replace,
    /// The enclosed items are added to the selection.
    Extend,
}

/// Selected blocks and wires.
#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(bound(
        serialize = "B: serde::Serialize, W: serde::Serialize",
        deserialize = "B: serde::Deserialize<'de> + Eq + Hash, W: serde::Deserialize<'de> + Eq + Hash"
    ))
)]
pub struct Selection<B, W> {
    blocks: HashSet<B>,
    wires: HashSet<W>,
}

impl<B, W> Default for Selection<B, W> {
    fn default() -> Self {
        Self {
            blocks: HashSet::new(),
            wires: HashSet::new(),
        }
    }
}

impl<B: Eq + Hash, W: Eq + Hash> PartialEq for Selection<B, W> {
    fn eq(&self, other: &Self) -> bool {
        self.blocks == other.blocks && self.wires == other.wires
    }
}

impl<B: Eq + Hash, W: Eq + Hash> Eq for Selection<B, W> {}

impl<B: Clone + Eq + Hash, W: Clone + Eq + Hash> Selection<B, W> {
    /// Creates a selection from ids.
    pub fn new(blocks: impl IntoIterator<Item = B>, wires: impl IntoIterator<Item = W>) -> Self {
        Self {
            blocks: blocks.into_iter().collect(),
            wires: wires.into_iter().collect(),
        }
    }

    /// Returns the ids of the selected blocks, in no particular order.
    pub fn blocks(&self) -> impl ExactSizeIterator<Item = &B> {
        self.blocks.iter()
    }

    /// Returns the ids of the selected wires, in no particular order.
    pub fn wires(&self) -> impl ExactSizeIterator<Item = &W> {
        self.wires.iter()
    }

    /// Returns whether the block is selected.
    pub fn contains_block(&self, id: &B) -> bool {
        self.blocks.contains(id)
    }

    /// Returns whether the wire is selected.
    pub fn contains_wire(&self, id: &W) -> bool {
        self.wires.contains(id)
    }

    /// Returns whether nothing is selected.
    pub fn is_empty(&self) -> bool {
        self.blocks.is_empty() && self.wires.is_empty()
    }

    /// Deselects everything.
    pub fn clear(&mut self) {
        self.blocks.clear();
        self.wires.clear();
    }

    /// Selects the block if it is not selected, and deselects it otherwise.
    pub fn toggle_block(&mut self, id: B) {
        if !self.blocks.remove(&id) {
            self.blocks.insert(id);
        }
    }

    /// Selects the wire if it is not selected, and deselects it otherwise.
    pub fn toggle_wire(&mut self, id: W) {
        if !self.wires.remove(&id) {
            self.wires.insert(id);
        }
    }

    /// Returns the selected block if no other block is selected.
    pub(crate) fn single_block(&self) -> Option<&B> {
        self.blocks.iter().next().filter(|_| self.blocks.len() == 1)
    }

    /// Returns the selected wire if no other wire is selected.
    pub(crate) fn single_wire(&self) -> Option<&W> {
        self.wires.iter().next().filter(|_| self.wires.len() == 1)
    }

    pub(crate) fn extend(&mut self, items: Enclosed<B, W>) {
        self.blocks.extend(items.blocks);
        self.wires.extend(items.wires);
    }

    /// Returns whether the item under the pointer is selected. Ports and
    /// corners stand for their block.
    pub(crate) fn contains<P>(&self, hit: &Hit<B, P, W>) -> bool {
        match Item::of(hit) {
            Item::Block(id) => self.contains_block(id),
            Item::Wire(id) => self.contains_wire(id),
        }
    }

    pub(crate) fn select_only<P>(&mut self, hit: &Hit<B, P, W>) {
        self.clear();
        self.toggle(hit);
    }

    pub(crate) fn toggle<P>(&mut self, hit: &Hit<B, P, W>) {
        match Item::of(hit) {
            Item::Block(id) => self.toggle_block(id.clone()),
            Item::Wire(id) => self.toggle_wire(id.clone()),
        }
    }

    /// Removes ids that the diagram no longer lists.
    pub(crate) fn retain_existing<D>(&mut self, scene: &Scene<'_, D>)
    where
        D: Diagram<BlockId = B, WireId = W>,
    {
        self.blocks.retain(|id| scene.block(id).is_some());
        if !self.wires.is_empty() {
            let existing: HashSet<&W> = scene.wires().iter().map(|wire| &wire.id).collect();
            self.wires.retain(|id| existing.contains(id));
        }
    }
}

/// Selectable item.
pub(crate) enum Item<'a, B, W> {
    Block(&'a B),
    Wire(&'a W),
}

impl<'a, B, W> Item<'a, B, W> {
    pub(crate) const fn of<P>(hit: &'a Hit<B, P, W>) -> Self {
        match hit {
            Hit::ResizeCorner { block, .. } | Hit::Block(block) => Item::Block(block),
            Hit::Port(endpoint) => Item::Block(&endpoint.block),
            Hit::Wire { wire, .. } => Item::Wire(wire),
        }
    }
}

#[cfg(all(test, feature = "serde"))]
mod tests {
    use super::*;
    use crate::View;

    #[test]
    fn view_and_selection_are_stored() {
        let state = FlowgraphState::<u32, u8, String> {
            viewport: Viewport::View(View::new(Point::new(1.0, 2.0), 0.5)),
            selection: Selection::new([7], ["wire".to_owned()]),
            session: Session {
                routes: Routes::new(),
                labels: LabelCache::default(),
                drag: Some(Drag::Pan {
                    grabbed: Point::default(),
                }),
                fade: Fade::Idle,
                tab_from: TabFrom::Start,
                scrolled_by: ScrollDevice::Touchpad,
            },
        };
        let text = serde_json::to_string(&state).unwrap();
        assert_eq!(
            text,
            concat!(
                r#"{"viewport":{"View":{"center":{"x":1.0,"y":2.0},"zoom":0.5}},"#,
                r#""selection":{"blocks":[7],"wires":["wire"]}}"#
            )
        );
        let loaded: FlowgraphState<u32, u8, String> = serde_json::from_str(&text).unwrap();
        assert_eq!(loaded.viewport, state.viewport);
        assert_eq!(loaded.selection, state.selection);
        assert!(loaded.session.drag.is_none());

        let empty: FlowgraphState<u32, u8, String> = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.viewport, Viewport::Fit);
    }
}
