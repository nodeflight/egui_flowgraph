//! Keyboard focus: order of the blocks and keys that need the focus.

use egui::{FocusDirection, Id, InputState, Key, Modifiers, Popup, Ui};

use crate::geom::{BlockOf, Diagram, Rect, Scene};
use crate::interact::select_block;
use crate::state::TabFrom;
use crate::{Event, EventOf, FlowgraphState};

/// Holder of the keyboard focus, seen from a widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Focus {
    /// The widget has the focus, and no popup takes its keys.
    Widget,
    /// Another widget or a popup takes the keys.
    Elsewhere,
    Nowhere,
}

impl Focus {
    /// Returns the holder for the widget `id`, which takes the focus only if it is
    /// `focusable`.
    pub(crate) fn of(ui: &Ui, id: Id, focusable: bool) -> Self {
        match ui.memory(|memory| memory.focused()) {
            None => Self::Nowhere,
            // Menus are in the memory of egui. Tooltips and popups that the
            // application opens with a flag of its own are not, and take no keys.
            Some(focused) if focusable && focused == id && !Popup::is_any_open(ui.ctx()) => {
                Self::Widget
            }
            Some(_) => Self::Elsewhere,
        }
    }
}

/// Selection of a block by the Tab key.
pub(crate) struct Step<D: Diagram> {
    /// `None` if the block was the selection already.
    pub(crate) event: Option<EventOf<D>>,
    pub(crate) block: Rect,
}

/// Applies the Tab keys of the frame while the widget `id` has the focus.
///
/// Runs before the widget registers with egui, which moves the focus at that
/// point. After the last block, and before the first one, egui does so.
pub(crate) fn step_through<D: Diagram>(
    ui: &Ui,
    id: Id,
    scene: &Scene<'_, D>,
    state: &mut FlowgraphState<D::BlockId, D::PortId, D::WireId>,
) -> Option<Step<D>> {
    let is_active = ui.is_enabled()
        && ui.memory(|memory| memory.allows_interaction(ui.layer_id()))
        && Focus::of(ui, id, true) == Focus::Widget;
    if !is_active {
        return None;
    }
    let tabs = ui.input_mut(|i| {
        take_presses(i, |key, modifiers| match key {
            Key::Tab if modifiers.is_none() => Some(FocusDirection::Next),
            Key::Tab if modifiers.shift_only() => Some(FocusDirection::Previous),
            _ => None,
        })
    });
    if tabs.is_empty() {
        return None;
    }
    let move_focus = |direction| ui.memory_mut(|memory| memory.move_focus(direction));
    move_focus(FocusDirection::None);
    if state.session.drag.is_some() {
        return None;
    }

    let blocks = in_order(scene);
    let before = state.selection.clone();
    let mut step = None;
    for Press { action, .. } in tabs {
        let selected = |block: &&BlockOf<'_, D>| state.selection.contains_block(&block.id);
        let next = match (action, state.session.tab_from) {
            (FocusDirection::Previous, TabFrom::Start) => None,
            (FocusDirection::Previous, TabFrom::Selection) => {
                let first = blocks.iter().position(selected).unwrap_or(blocks.len());
                first.checked_sub(1)
            }
            (FocusDirection::Previous, TabFrom::End) => blocks.len().checked_sub(1),
            (_, TabFrom::Start) => Some(0),
            (_, TabFrom::Selection) => {
                let last = blocks.iter().rposition(selected);
                Some(last.map_or(0, |last| last + 1))
            }
            (_, TabFrom::End) => None,
        };
        let Some(block) = next.and_then(|next| blocks.get(next)) else {
            move_focus(action);
            break;
        };
        state.session.tab_from = TabFrom::Selection;
        select_block::<D>(state, &block.id);
        step = Some(block.rect);
    }
    step.map(|block| Step {
        event: (state.selection != before).then_some(Event::SelectionChanged),
        block,
    })
}

/// Returns the blocks from left to right, then from top to bottom, then in
/// drawing order.
pub(crate) fn in_order<'s, 'a, D: Diagram>(scene: &'s Scene<'a, D>) -> Vec<&'s BlockOf<'a, D>> {
    let mut blocks: Vec<_> = scene.blocks().iter().collect();
    // The sum turns -0.0 into 0.0, which `total_cmp` tells apart.
    let left = |block: &BlockOf<'_, D>| block.rect.min().x + 0.0;
    let top = |block: &BlockOf<'_, D>| block.rect.min().y + 0.0;
    blocks.sort_by(|a, b| {
        let across = left(a).total_cmp(&left(b));
        across.then_with(|| top(a).total_cmp(&top(b)))
    });
    blocks
}

/// Key press with a meaning for the widget.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Press<T> {
    pub(crate) action: T,
    /// Comes from a key that is held.
    pub(crate) repeat: bool,
}

/// Takes the presses for which `action` returns a value out of the input, so that
/// nothing else acts on them.
fn take_presses<T>(
    input: &mut InputState,
    action: impl Fn(Key, Modifiers) -> Option<T>,
) -> Vec<Press<T>> {
    let mut presses = vec![];
    input.events.retain(|event| {
        if let egui::Event::Key {
            key,
            pressed: true,
            repeat,
            modifiers,
            ..
        } = event
            && let Some(action) = action(*key, *modifiers)
        {
            presses.push(Press {
                action,
                repeat: *repeat,
            });
            return false;
        }
        true
    });
    presses
}

/// Steps to the right and downwards.
pub(crate) type Steps = [i32; 2];

const ARROWS: [(Key, Steps); 4] = [
    (Key::ArrowLeft, [-1, 0]),
    (Key::ArrowRight, [1, 0]),
    (Key::ArrowUp, [0, -1]),
    (Key::ArrowDown, [0, 1]),
];

/// Takes the arrow keys without modifiers, which egui would use to move the
/// focus.
pub(crate) fn take_arrows(ui: &Ui) -> Vec<Press<Steps>> {
    let arrows = ui.input_mut(|i| {
        take_presses(i, |key, modifiers| {
            let arrow = ARROWS.iter().find(|(arrow, _)| *arrow == key);
            arrow
                .filter(|_| modifiers.is_none())
                .map(|&(_, steps)| steps)
        })
    });
    if !arrows.is_empty() {
        ui.memory_mut(|memory| memory.move_focus(FocusDirection::None));
    }
    arrows
}

pub(crate) fn is_arrow_down(ui: &Ui) -> bool {
    ui.input(|i| ARROWS.iter().any(|&(key, _)| i.key_down(key)))
}

/// Takes the keys that ask for a context menu, and returns whether one was
/// pressed.
pub(crate) fn take_menu_key(ui: &Ui) -> bool {
    let presses = ui.input_mut(|i| {
        take_presses(i, |key, modifiers| {
            let is_menu = match key {
                Key::F10 => modifiers.shift_only(),
                Key::Menu => modifiers.is_none(),
                _ => false,
            };
            is_menu.then_some(())
        })
    });
    presses.iter().any(|press| !press.repeat)
}

/// Takes the Escape key, and returns whether it was pressed.
pub(crate) fn take_escape(ui: &Ui) -> bool {
    let presses = ui.input_mut(|i| {
        take_presses(i, |key, modifiers| {
            (key == Key::Escape && modifiers.is_none()).then_some(())
        })
    });
    !presses.is_empty()
}
