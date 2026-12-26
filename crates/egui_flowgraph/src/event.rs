//! Actions of the user that the widget reports.

use std::hash::Hash;

use egui::Key;

use crate::Selection;
use crate::geom::{Diagram, Endpoint, Hit, Point, Rect, RouteChange, Vec2};

/// Action of the user. Each action gives one event, when it is finished.
///
/// The widget never changes the diagram; the application decides what an event
/// does. An event that the application ignores leaves the diagram as it was
/// before the action. `B`, `P` and `W` are the block, port and wire ids of the
/// diagram, and [`EventOf`] derives them from its type.
///
/// A drag that starts on an item outside the selection selects it, and Escape
/// restores the selection. The event of the drag covers both; without a change
/// to report, [`SelectionChanged`](Event::SelectionChanged) follows.
#[derive(Debug, Clone, PartialEq)]
pub enum Event<B, P, W> {
    /// The user selected or deselected items by click or marquee.
    ///
    /// [`FlowgraphState::selection`](crate::FlowgraphState::selection) holds the
    /// new selection. A marquee gives one event at its end, and none if the
    /// selection is the same as before.
    SelectionChanged,
    /// The user double-clicked a block.
    Open {
        /// Id of the block.
        block: B,
    },
    /// The user asked for a context menu.
    ///
    /// The item under the pointer is selected if it was not, and a click on
    /// empty canvas clears the selection. No separate
    /// [`SelectionChanged`](Event::SelectionChanged) follows.
    ContextMenu {
        /// Item under the pointer; `None` over empty canvas.
        target: Option<Hit<B, P, W>>,
        /// Position of the pointer on the canvas.
        position: Point,
    },
    /// The user dragged the selected blocks.
    ///
    /// The application adds `offset` to the rectangles of `blocks` and stores the
    /// bends in `routes`, as one undo step.
    Move {
        /// Ids of the moved blocks, in drawing order.
        blocks: Vec<B>,
        /// Movement on the canvas, never zero.
        offset: Vec2,
        /// Wires whose manual bends change. The bends of all other wires stay.
        ///
        /// If both ends of a wire moved, its bends moved with them. If one end
        /// moved past a part of the wire, the obsolete bends are gone, by the
        /// rule of [`Scene::simplified_routes`](crate::geom::Scene::simplified_routes).
        /// An empty list makes the route automatic.
        routes: Vec<RouteChange<W>>,
    },
    /// The user dragged a corner of a block.
    ///
    /// The application stores the rectangle and the bends in `routes`, as one
    /// undo step.
    Resize {
        /// Id of the block.
        block: B,
        /// New rectangle of the block.
        rect: Rect,
        /// Wires whose manual bends became obsolete, as in
        /// [`Move`](Event::Move).
        routes: Vec<RouteChange<W>>,
    },
    /// The user rotated the selected blocks, each about its centre.
    ///
    /// The application replaces the orientation by
    /// [`Orientation::rotated`](crate::geom::Orientation::rotated) and the
    /// rectangle by [`Rect::rotated`].
    ///
    /// The event has no routes. The application passes the scenes before and
    /// after the change to
    /// [`Scene::simplified_routes`](crate::geom::Scene::simplified_routes) to
    /// remove bends that became obsolete.
    Rotate {
        /// Ids of the blocks, in no particular order.
        blocks: Vec<B>,
    },
    /// The user flipped the selected blocks.
    ///
    /// The application replaces the orientation by
    /// [`Orientation::flipped`](crate::geom::Orientation::flipped).
    /// Bends can become obsolete as in [`Rotate`](Event::Rotate).
    Flip {
        /// Ids of the blocks, in no particular order.
        blocks: Vec<B>,
    },
    /// The user deleted the selection.
    ///
    /// `wires` contains the selected wires only. The application also removes
    /// the other wires of the deleted blocks, or keeps them; the widget does not
    /// show wires with a missing end.
    Delete {
        /// Ids of the selected blocks, in no particular order.
        blocks: Vec<B>,
        /// Ids of the selected wires, in no particular order.
        wires: Vec<W>,
    },
    /// The user drew a new wire, which
    /// [`Diagram::can_connect`] allows.
    Connect {
        /// Output port.
        source: Endpoint<B, P>,
        /// Input port.
        target: Endpoint<B, P>,
    },
    /// The user moved one end of a wire to another port, which
    /// [`Diagram::can_connect`] allows.
    ///
    /// The preview shows an automatic route, so the application also removes the
    /// bends of the wire.
    Reconnect {
        /// Id of the wire.
        wire: W,
        /// Output port after the change.
        source: Endpoint<B, P>,
        /// Input port after the change.
        target: Endpoint<B, P>,
    },
    /// The user dropped one end of a wire on empty canvas. The application
    /// removes the wire.
    Disconnect {
        /// Id of the wire.
        wire: W,
    },
    /// The user dragged a segment of a wire.
    ///
    /// The application stores the bends and lists them as
    /// [`Route::Manual`](crate::geom::Route::Manual).
    SetRoute {
        /// Id of the wire.
        wire: W,
        /// Corner points from source to target, at least one.
        bends: Vec<Point>,
    },
    /// The user double-clicked a wire that has manual bends. The application
    /// removes the bends, which makes the route automatic.
    ClearRoute {
        /// Id of the wire.
        wire: W,
    },
}

/// [`Event`] with the types of the diagram `D`.
pub type EventOf<D> =
    Event<<D as Diagram>::BlockId, <D as Diagram>::PortId, <D as Diagram>::WireId>;

/// Action on the selection that has a key.
///
/// Menus and toolbars of the application turn it into the same event as the
/// key does:
///
/// ```
/// use egui_flowgraph::{Action, Event, Selection};
///
/// let selection = Selection::<_, u32>::new(["gain"], []);
/// let event: Option<Event<_, u8, _>> = Action::Rotate.event(&selection);
/// assert_eq!(event, Some(Event::Rotate { blocks: vec!["gain"] }));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// Rotates the selected blocks; key R.
    Rotate,
    /// Flips the selected blocks; key F.
    Flip,
    /// Deletes the selected blocks and wires; keys Delete and Backspace.
    Delete,
}

impl Action {
    /// Returns the event of the action; `None` if the selection contains nothing
    /// that it applies to.
    pub fn event<B, P, W>(self, selection: &Selection<B, W>) -> Option<Event<B, P, W>>
    where
        B: Clone + Eq + Hash,
        W: Clone + Eq + Hash,
    {
        let blocks: Vec<B> = selection.blocks().cloned().collect();
        match self {
            Action::Rotate => (!blocks.is_empty()).then_some(Event::Rotate { blocks }),
            Action::Flip => (!blocks.is_empty()).then_some(Event::Flip { blocks }),
            Action::Delete => (!selection.is_empty()).then(|| Event::Delete {
                blocks,
                wires: selection.wires().cloned().collect(),
            }),
        }
    }

    pub(crate) const fn of_key(key: Key) -> Option<Self> {
        match key {
            Key::R => Some(Action::Rotate),
            Key::F => Some(Action::Flip),
            Key::Delete | Key::Backspace => Some(Action::Delete),
            _ => None,
        }
    }
}
