//! Actions of the user that the widget reports.

use crate::geom::{Diagram, Hit, Point};

/// Action of the user. Each action gives one event.
///
/// The widget never changes the diagram; the application decides what an event
/// does. `B`, `P` and `W` are the block, port and wire ids of the diagram, and
/// [`EventOf`] derives them from its type.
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
}

/// [`Event`] with the types of the diagram `D`.
pub type EventOf<D> =
    Event<<D as Diagram>::BlockId, <D as Diagram>::PortId, <D as Diagram>::WireId>;
