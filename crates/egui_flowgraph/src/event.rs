//! Actions of the user that the widget reports.

use egui::{Key, Modifiers};

use crate::Selection;
use crate::geom::{Diagram, Endpoint, Hit, Point, Rect, RouteChange, Vec2, wires_between};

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
    /// The user selected or deselected items by click, marquee or the Tab key.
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
    ///
    /// By key, the menu is for the selection, which stays as it is, and the target
    /// comes into view.
    ContextMenu {
        /// Item under the pointer; `None` over empty canvas. By key, the first
        /// selected block in the order of the Tab key, or else the first selected
        /// wire; `None` without a selection.
        target: Option<Hit<B, P, W>>,
        /// Position of the pointer on the canvas. By key, the middle of the block or
        /// of the longest segment of the wire, or the middle of the view without a
        /// target.
        position: Point,
    },
    /// The user moved the selected blocks, by a drag or by arrow keys.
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
    /// The user copied the selected blocks.
    ///
    /// The application writes the items as text to the system clipboard with
    /// [`Context::copy_text`](egui::Context::copy_text). egui reports a paste
    /// only if the system clipboard contains text, so an application that keeps
    /// the items in a clipboard of its own misses pastes.
    Copy {
        /// Ids of the selected blocks, in no particular order. Never empty.
        blocks: Vec<B>,
        /// Ids of all wires with both ends in `blocks`, selected or not, in
        /// drawing order. A selected wire to another block is not among them,
        /// because it cannot be pasted.
        wires: Vec<W>,
    },
    /// The user cut the selected blocks.
    ///
    /// The application copies `blocks` and `wires` as for [`Copy`](Event::Copy),
    /// and then removes `blocks` and `selected_wires` as for
    /// [`Delete`](Event::Delete), as one undo step.
    Cut {
        /// Ids of the selected blocks, in no particular order. Never empty.
        blocks: Vec<B>,
        /// Ids of the wires to copy: all wires with both ends in `blocks`,
        /// selected or not, in drawing order.
        wires: Vec<W>,
        /// Ids of the selected wires, in no particular order. They are removed
        /// also if they are not copied, because an end is outside `blocks`.
        selected_wires: Vec<W>,
    },
    /// The user duplicated the selected blocks.
    ///
    /// The application adds copies of the items with new ids at a small offset,
    /// and usually selects them. The clipboard stays as it is.
    Duplicate {
        /// Ids of the selected blocks, in no particular order. Never empty.
        blocks: Vec<B>,
        /// Ids of all wires with both ends in `blocks`, as in
        /// [`Copy`](Event::Copy).
        wires: Vec<W>,
    },
    /// The user pasted text from the system clipboard.
    ///
    /// The text can come from any program. The application ignores text that does
    /// not describe items of its own.
    Paste {
        /// Text as egui reports it.
        text: String,
        /// Position of the pointer on the canvas, or the middle of the view while
        /// the pointer is on the panel with the view controls or outside the widget.
        position: Point,
    },
    /// The user drew a new wire, which
    /// [`Diagram::can_connect`] allows, also as a
    /// [mismatch](crate::geom::CanConnect::Mismatch).
    Connect {
        /// Output port.
        source: Endpoint<B, P>,
        /// Input port.
        target: Endpoint<B, P>,
    },
    /// The user moved one end of a wire to another port, which
    /// [`Diagram::can_connect`] allows, also as a
    /// [mismatch](crate::geom::CanConnect::Mismatch).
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
/// use egui_flowgraph::geom::Diagram;
/// use egui_flowgraph::{Action, EventOf, FlowgraphState, egui};
///
/// fn copy_button<D: Diagram>(
///     ui: &mut egui::Ui,
///     diagram: &D,
///     state: &FlowgraphState<D::BlockId, D::PortId, D::WireId>,
/// ) -> Option<EventOf<D>> {
///     let event = Action::Copy.event(diagram, &state.selection);
///     let button = ui.add_enabled(event.is_some(), egui::Button::new("Copy"));
///     event.filter(|_| button.clicked())
/// }
/// ```
///
/// A paste is not among the actions, because it depends on the clipboard and not
/// on the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    /// Rotates the selected blocks; key R.
    Rotate,
    /// Flips the selected blocks; key F.
    Flip,
    /// Deletes the selected blocks and wires; keys Delete and Backspace.
    Delete,
    /// Copies the selected blocks and the wires between them; the copy shortcut
    /// of the platform, such as Ctrl+C.
    Copy,
    /// Copies as [`Copy`](Action::Copy) does, and deletes the selection; the cut
    /// shortcut of the platform, such as Ctrl+X.
    Cut,
    /// Duplicates the selected blocks and the wires between them; key Ctrl+D, or
    /// Command+D on macOS.
    Duplicate,
}

impl Action {
    /// Returns the event of the action; `None` if the selection contains nothing
    /// that it applies to.
    ///
    /// `diagram` gives the wires between the selected blocks.
    pub fn event<D: Diagram>(
        self,
        diagram: &D,
        selection: &Selection<D::BlockId, D::WireId>,
    ) -> Option<EventOf<D>> {
        let blocks: Vec<_> = selection.blocks().cloned().collect();
        let applies = match self {
            Action::Delete => !selection.is_empty(),
            _ => !blocks.is_empty(),
        };
        let selected_wires = || selection.wires().cloned().collect();
        let inner_wires = || {
            let wires = wires_between(diagram, |id| selection.contains_block(id));
            wires.map(|wire| wire.id).collect()
        };
        applies.then(|| match self {
            Action::Rotate => Event::Rotate { blocks },
            Action::Flip => Event::Flip { blocks },
            Action::Delete => Event::Delete {
                blocks,
                wires: selected_wires(),
            },
            Action::Copy => Event::Copy {
                blocks,
                wires: inner_wires(),
            },
            Action::Cut => Event::Cut {
                blocks,
                wires: inner_wires(),
                selected_wires: selected_wires(),
            },
            Action::Duplicate => Event::Duplicate {
                blocks,
                wires: inner_wires(),
            },
        })
    }

    /// Returns the action of a key. The keys for copy and cut do not arrive as
    /// keys, but as events of their own.
    pub(crate) fn of_key(modifiers: Modifiers, key: Key) -> Option<Self> {
        match key {
            Key::D if modifiers.command_only() => Some(Action::Duplicate),
            _ if !modifiers.is_none() => None,
            Key::R => Some(Action::Rotate),
            Key::F => Some(Action::Flip),
            Key::Delete | Key::Backspace => Some(Action::Delete),
            _ => None,
        }
    }
}
