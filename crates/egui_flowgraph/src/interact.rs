//! Pointer input: pan, zoom, click and marquee.

use egui::{CursorIcon, Key, PointerButton, Pos2, Response, Ui};

use crate::geom::{Diagram, Hit, HitOf, Rect, Scene, enclosed, hit_test};
use crate::state::{Drag, Item, MarqueeMode, Selection};
use crate::{Event, EventOf, FlowgraphState, View};

/// Pointer distance at which ports and wires are hit, in screen points.
const HIT_TOLERANCE: f32 = 6.0;

/// Applies the input of one frame to `state` and `view`.
pub(crate) struct Interaction<'a, D: Diagram> {
    pub(crate) ui: &'a Ui,
    pub(crate) response: &'a Response,
    pub(crate) scene: &'a Scene<'a, D>,
    pub(crate) state: &'a mut FlowgraphState<D::BlockId, D::WireId>,
    pub(crate) view: &'a mut View,
}

/// Modifiers and keys that change the meaning of the pointer.
struct Keys {
    /// Adds to the selection instead of replacing it.
    extend: bool,
    /// Pans with the primary button.
    space: bool,
    escape: bool,
}

impl<D: Diagram> Interaction<'_, D> {
    /// Handles the input and returns the events of the frame.
    pub(crate) fn run(&mut self) -> Vec<EventOf<D>> {
        let keys = self.keys();
        let mut events = vec![];
        if self.response.hovered() {
            self.scroll_and_zoom();
        }
        events.extend(self.drag(&keys));
        events.extend(self.click(&keys));
        self.set_cursor(&keys);
        events
    }

    /// Returns the item under the pointer; `None` during a drag.
    pub(crate) fn hovered(&self) -> Option<HitOf<D>> {
        if !self.response.hovered() || self.state.session.drag.is_some() {
            return None;
        }
        self.hit(self.ui.input(|i| i.pointer.hover_pos())?)
    }

    fn hit(&self, position: Pos2) -> Option<HitOf<D>> {
        let point = self.view.transform(self.response.rect).to_canvas(position);
        let tolerance = HIT_TOLERANCE / self.view.zoom();
        let routes = &self.state.session.routes;
        // Blocks have no resize handles yet, so none are hit.
        hit_test(self.scene, routes, point, tolerance, |_| false)
    }

    fn keys(&self) -> Keys {
        // A focused widget, such as a text field, uses the space bar itself.
        let focused = self.ui.memory(|memory| memory.focused().is_some());
        self.ui.input(|i| Keys {
            extend: i.modifiers.shift || i.modifiers.command,
            space: !focused && i.key_down(Key::Space),
            escape: i.key_pressed(Key::Escape),
        })
    }

    fn scroll_and_zoom(&mut self) {
        // The scroll distance is taken out of the input, so that a scroll area
        // around the widget stays in place.
        let (zoom, scroll, pointer) = self.ui.input_mut(|i| {
            let scroll = std::mem::take(&mut i.smooth_scroll_delta);
            (i.zoom_delta(), scroll, i.pointer.hover_pos())
        });
        *self.view = self.view.panned(scroll);
        if zoom != 1.0
            && let Some(pointer) = pointer
        {
            let fixed = self.view.transform(self.response.rect).to_canvas(pointer);
            *self.view = self.view.zoomed(zoom, fixed);
        }
    }

    fn drag(&mut self, keys: &Keys) -> Option<EventOf<D>> {
        if self.response.drag_started() {
            self.state.session.drag = self.start_drag(keys);
        }
        let drag = self.state.session.drag.take()?;

        // egui ends the drag in the frame of the Escape key. A drag that is not
        // reported any more ended while the widget was hidden.
        let released = self.response.drag_stopped() && !keys.escape;
        if !released && !self.response.dragged() {
            self.cancel_drag(drag);
            return None;
        }

        let position = self.ui.input(|i| i.pointer.latest_pos());
        match &drag {
            Drag::Pan { grabbed } => {
                if let Some(position) = position {
                    let transform = self.view.transform(self.response.rect);
                    let offset = position - transform.to_screen(*grabbed);
                    *self.view = self.view.panned(offset);
                }
            }
            Drag::Marquee {
                origin,
                before,
                mode,
            } => {
                if let Some(position) = position {
                    let pointer = self.view.transform(self.response.rect).to_canvas(position);
                    let marquee = Rect::from_corners(*origin, pointer);
                    let items = enclosed(self.scene, &self.state.session.routes, marquee);
                    let selection = &mut self.state.selection;
                    *selection = match mode {
                        MarqueeMode::Replace => Selection::default(),
                        MarqueeMode::Extend => before.clone(),
                    };
                    selection.extend(items);
                }
                if released && self.state.selection != *before {
                    return Some(Event::SelectionChanged);
                }
            }
        }
        if !released {
            self.state.session.drag = Some(drag);
        }
        None
    }

    fn start_drag(&self, keys: &Keys) -> Option<Drag<D::BlockId, D::WireId>> {
        // The drag starts after the pointer has moved some distance. The item
        // that the user aimed at is where the button went down.
        let press = self.ui.input(|i| i.pointer.press_origin())?;
        let origin = self.view.transform(self.response.rect).to_canvas(press);
        let started_by = |button| self.response.drag_started_by(button);
        if started_by(PointerButton::Middle) || (started_by(PointerButton::Primary) && keys.space) {
            return Some(Drag::Pan { grabbed: origin });
        }
        if started_by(PointerButton::Primary) && self.hit(press).is_none() {
            return Some(Drag::Marquee {
                origin,
                before: self.state.selection.clone(),
                mode: if keys.extend {
                    MarqueeMode::Extend
                } else {
                    MarqueeMode::Replace
                },
            });
        }
        None
    }

    fn cancel_drag(&mut self, drag: Drag<D::BlockId, D::WireId>) {
        match drag {
            Drag::Pan { .. } => {}
            Drag::Marquee { before, .. } => self.state.selection = before,
        }
    }

    fn click(&mut self, keys: &Keys) -> Option<EventOf<D>> {
        let position = self.response.interact_pointer_pos()?;
        if self.response.secondary_clicked() {
            return Some(self.context_menu(position));
        }
        // `Response::clicked` includes clicks without a pointer position.
        if !self.response.clicked_by(PointerButton::Primary) || keys.space {
            return None;
        }
        let hit = self.hit(position);
        if self.response.double_clicked()
            && !keys.extend
            && let Some(hit) = &hit
            && let Item::Block(block) = Item::of(hit)
        {
            let block = block.clone();
            return Some(Event::Open { block });
        }

        let before = self.state.selection.clone();
        let selection = &mut self.state.selection;
        match &hit {
            Some(hit) if keys.extend => selection.toggle(hit),
            Some(hit) => selection.select_only(hit),
            None if keys.extend => {}
            None => selection.clear(),
        }
        (*selection != before).then_some(Event::SelectionChanged)
    }

    fn context_menu(&mut self, position: Pos2) -> EventOf<D> {
        let target = self.hit(position);
        // The menu applies to the selection, so an item outside it replaces it.
        match &target {
            Some(hit) if !self.state.selection.contains(hit) => {
                self.state.selection.select_only(hit);
            }
            Some(_) => {}
            None => self.state.selection.clear(),
        }
        Event::ContextMenu {
            target,
            position: self.view.transform(self.response.rect).to_canvas(position),
        }
    }

    fn set_cursor(&self, keys: &Keys) {
        let icon = match &self.state.session.drag {
            Some(Drag::Pan { .. }) => CursorIcon::Grabbing,
            Some(Drag::Marquee { .. }) => CursorIcon::Crosshair,
            None if self.response.hovered() && keys.space => CursorIcon::Grab,
            None => return,
        };
        self.ui.ctx().set_cursor_icon(icon);
    }
}

/// Selects one block, as a click without modifiers does.
pub(crate) fn select_block<D: Diagram>(
    state: &mut FlowgraphState<D::BlockId, D::WireId>,
    block: &D::BlockId,
) -> Option<EventOf<D>> {
    let before = state.selection.clone();
    let hit: HitOf<D> = Hit::Block(block.clone());
    state.selection.select_only(&hit);
    (state.selection != before).then_some(Event::SelectionChanged)
}
