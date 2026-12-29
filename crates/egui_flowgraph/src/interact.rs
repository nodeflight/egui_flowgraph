//! Pointer and keyboard input: pan, zoom, click, drag and keys.

use egui::{
    CursorIcon, EventFilter, FocusDirection, Key, MouseWheelSource, MouseWheelUnit, PointerButton,
    Pos2, Response, Ui, Vec2,
};

use crate::edit::{Edit, EditContext, corner_cursor, segment_cursor, selected_bounds};
use crate::geom::{
    BlockOf, Diagram, Direction, EndpointOf, Hit, HitOf, Point, Rect, Route, Router, Routes, Scene,
    Snapping, enclosed, hit_test,
};
use crate::keyboard::{
    Focus, Press, Steps, in_order, is_arrow_down, take_arrows, take_escape, take_menu_key,
};
use crate::state::{Drag, Gesture, Item, MarqueeMode, ScrollDevice, Selection, TabFrom, WireEnd};
use crate::{Action, Event, EventOf, FlowgraphState, Transform, View};

/// Pointer distance at which ports, corners and wires are hit, in screen
/// points.
const HIT_DISTANCE: f32 = 6.0;

/// Distance at which a port catches the end of a dragged wire, in screen
/// points.
const CATCH_DISTANCE: f32 = 16.0;

/// Distance at which dragged blocks align with others, in screen points.
const SNAP_DISTANCE: f32 = 6.0;

/// Limit of the distances above in a view that is zoomed out, in canvas units.
/// Leaves room to grab a block between its ports.
const MAX_CANVAS_DISTANCE: f32 = 16.0;

/// Shortest side of a block with resize handles, in screen points. The handles
/// of smaller blocks would leave no room to grab the block.
const MIN_RESIZABLE: f32 = 24.0;

/// Width of the border inside the widget where a drag moves the canvas, in
/// screen points.
const PAN_BORDER: f32 = 16.0;

/// Speed of that movement per point of distance into the border, in points per
/// second.
const PAN_SPEED: f32 = 25.0;

/// Largest distance that counts for the speed.
const MAX_PAN_DEPTH: f32 = 2.0 * PAN_BORDER;

/// Step of an arrow key in a widget without a grid, in canvas units.
const FREE_STEP: f32 = 20.0;

/// Movement of the canvas per press of an arrow key, in screen points.
const PAN_STEP: f32 = 40.0;

/// Applies the input of one frame to `state` and `view`.
pub(crate) struct Interaction<'a, D: Diagram> {
    pub(crate) ui: &'a Ui,
    pub(crate) response: &'a Response,
    pub(crate) scene: &'a Scene<'a, D>,
    pub(crate) router: &'a dyn Router,
    pub(crate) grid: Option<f32>,
    /// Keys act on the selection.
    pub(crate) keys: bool,
    /// The widget takes the keyboard focus.
    pub(crate) focusable: bool,
    /// The pointer is on the panel with the view controls.
    pub(crate) on_panel: bool,
    pub(crate) state: &'a mut FlowgraphState<D::BlockId, D::PortId, D::WireId>,
    pub(crate) view: &'a mut View,
}

/// Result of a frame.
pub(crate) struct Outcome<D: Diagram> {
    pub(crate) events: Vec<EventOf<D>>,
    /// Edit to show in this frame, including the one in which it ends.
    pub(crate) edit: Option<Edit<D>>,
    /// Part of the canvas to bring into view.
    pub(crate) reveal: Option<Rect>,
}

/// Modifiers and keys that change the meaning of the pointer.
struct Keys {
    /// Adds to the selection instead of replacing it.
    extend: bool,
    /// Pans with the primary button.
    space: bool,
    /// Switches snapping off.
    free: bool,
    escape: bool,
}

impl Keys {
    fn new(ui: &Ui, focus: Focus) -> Self {
        ui.input(|i| Self {
            extend: i.modifiers.shift || i.modifiers.command,
            // Another widget, such as a text field, uses the space bar itself.
            space: focus != Focus::Elsewhere && i.key_down(Key::Space),
            free: i.modifiers.alt,
            escape: i.key_pressed(Key::Escape),
        })
    }
}

/// Returns the device of the latest scroll event in this frame; `None` without one.
///
/// winit reports a wheel in lines. It reports a touchpad in points on Wayland and
/// macOS, but in lines on X11 and Windows, where the touchpad counts as a wheel. In a
/// browser, both can come in points and count as a wheel as well.
fn scroll_device(ui: &Ui) -> Option<ScrollDevice> {
    ui.input(|i| {
        i.events.iter().rev().find_map(|event| match event {
            egui::Event::MouseWheel { unit, source, .. } => Some(match (source, unit) {
                (MouseWheelSource::Wheel, _) | (_, MouseWheelUnit::Line | MouseWheelUnit::Page) => {
                    ScrollDevice::Wheel
                }
                (MouseWheelSource::Unknown, _) if cfg!(target_arch = "wasm32") => {
                    ScrollDevice::Wheel
                }
                _ => ScrollDevice::Touchpad,
            }),
            _ => None,
        })
    })
}

impl<D: Diagram> Interaction<'_, D> {
    /// Handles the input of the frame.
    pub(crate) fn run(mut self) -> Outcome<D> {
        self.take_focus();
        let focus = Focus::of(self.ui, self.response.id, self.focusable);
        let keys = Keys::new(self.ui, focus);
        let mut outcome = Outcome {
            events: vec![],
            edit: None,
            reveal: None,
        };
        if let Some(device) = scroll_device(self.ui) {
            self.state.session.scrolled_by = device;
        }
        if self.response.hovered() {
            self.scroll_and_zoom();
        }
        if self.response.drag_started() {
            // A drag that is still there ended while the widget was hidden.
            self.cancel_drag();
            self.state.session.drag = self.start_drag(&keys);
        }
        // Taken in every state, because egui would move the focus.
        let arrows = if focus == Focus::Widget {
            take_arrows(self.ui)
        } else {
            vec![]
        };
        match self.state.session.drag {
            Some(Drag::Keys { steps }) => self.move_by_keys(steps, &arrows, focus, &mut outcome),
            Some(_) => self.drag(&keys, &mut outcome),
            None => {
                outcome.events.extend(self.click(&keys));
                outcome.events.extend(self.key_actions(focus));
                if focus == Focus::Widget {
                    if take_menu_key(self.ui) {
                        self.context_menu_of_selection(&mut outcome);
                    }
                    self.press_arrows(&arrows, &mut outcome);
                }
            }
        }
        if self.focusable {
            // Escape ends a drag first. Without one, egui takes the focus away.
            let filter = EventFilter {
                escape: self.state.session.drag.is_some(),
                ..Default::default()
            };
            let id = self.response.id;
            self.ui
                .memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
        }
        outcome
    }

    /// Takes the keyboard focus at a press on the canvas, and follows how the
    /// widget got it.
    fn take_focus(&mut self) {
        if !self.focusable {
            return;
        }
        // A tap can press and release in one frame, and the button is up again then.
        let held_or_clicked = self.response.is_pointer_button_down_on()
            || self.response.clicked()
            || self.response.secondary_clicked()
            || self.response.middle_clicked();
        let pressed = held_or_clicked && self.ui.input(|i| i.pointer.any_pressed());
        if pressed {
            self.response.request_focus();
        }
        let tab_from = &mut self.state.session.tab_from;
        if pressed || !self.response.has_focus() {
            *tab_from = TabFrom::Selection;
        } else if self.response.gained_focus() {
            *tab_from = match self.response.focused_via() {
                Some(FocusDirection::Next) => TabFrom::Start,
                Some(FocusDirection::Previous) => TabFrom::End,
                _ => TabFrom::Selection,
            };
        }
    }

    /// Moves the selected blocks, or the view without one.
    fn press_arrows(&mut self, arrows: &[Press<Steps>], outcome: &mut Outcome<D>) {
        if self.state.selection.blocks().len() == 0 {
            for Press { action: [x, y], .. } in arrows {
                let offset = Vec2::new(*x as f32, *y as f32) * -PAN_STEP;
                *self.view = self.view.panned(offset);
            }
            return;
        }
        // A key that is still held after Escape starts no other movement.
        if let Some(first) = arrows.iter().position(|arrow| !arrow.repeat) {
            self.state.session.tab_from = TabFrom::Selection;
            self.move_by_keys([0, 0], &arrows[first..], Focus::Widget, outcome);
        }
    }

    /// Continues the movement by arrow keys, and ends it when all are up.
    fn move_by_keys(
        &mut self,
        steps: Steps,
        arrows: &[Press<Steps>],
        focus: Focus,
        outcome: &mut Outcome<D>,
    ) {
        self.state.session.drag = None;
        let selection = &self.state.selection;
        let Some(start) = selected_bounds(self.scene, selection) else {
            return;
        };
        if focus != Focus::Widget {
            return;
        }
        if take_escape(self.ui) {
            outcome.reveal = Some(start);
            return;
        }
        let steps = arrows.iter().fold(steps, |[x, y], arrow| {
            let [dx, dy] = arrow.action;
            [x.saturating_add(dx), y.saturating_add(dy)]
        });
        let grid = self.grid.filter(|grid| grid.is_finite() && *grid > 0.0);
        let offset =
            crate::geom::Vec2::new(steps[0] as f32, steps[1] as f32) * grid.unwrap_or(FREE_STEP);
        if !arrows.is_empty() {
            outcome.reveal = Some(start.translated(offset));
        }
        let edit = Edit::of_keys(self.scene, self.router, selection, offset);
        if is_arrow_down(self.ui) {
            self.state.session.drag = Some(Drag::Keys { steps });
        } else {
            outcome.events.extend(edit.event.clone());
            // The application changes the diagram after this frame.
            self.ui.ctx().request_repaint();
        }
        outcome.edit = Some(edit);
    }

    /// Asks for the context menu of the selected item, or of the canvas without
    /// one.
    fn context_menu_of_selection(&self, outcome: &mut Outcome<D>) {
        let selection = &self.state.selection;
        let mut blocks = in_order(self.scene).into_iter();
        let block = blocks
            .find(|block| selection.contains_block(&block.id))
            .map(|block| (Hit::Block(block.id.clone()), block.rect));
        let (target, position) = match block.or_else(|| self.selected_wire()) {
            Some((hit, rect)) => {
                outcome.reveal = Some(rect);
                (Some(hit), rect.center())
            }
            None => (None, self.view.center()),
        };
        outcome.events.push(Event::ContextMenu { target, position });
    }

    /// Returns the longest segment of the first selected wire that is visible, and
    /// a rectangle at its middle.
    fn selected_wire(&self) -> Option<(HitOf<D>, Rect)> {
        let wires = self.scene.wires().iter().enumerate();
        let mut selected = wires.filter(|(_, wire)| self.state.selection.contains_wire(&wire.id));
        selected.find_map(|(i, wire)| {
            let path = self.state.session.routes.path(i)?;
            let length = |from: Point, to: Point| (to.x - from.x).abs() + (to.y - from.y).abs();
            let (segment, (from, to)) = path
                .segments()
                .enumerate()
                .max_by(|(_, a), (_, b)| length(a.0, a.1).total_cmp(&length(b.0, b.1)))?;
            let middle = Rect::from_corners(from, to).center();
            let hit = Hit::Wire {
                wire: wire.id.clone(),
                segment,
            };
            Some((hit, Rect::from_corners(middle, middle)))
        })
    }

    fn transform(&self) -> Transform {
        self.view.transform(self.response.rect)
    }

    fn hit(&self, position: Pos2) -> Option<HitOf<D>> {
        hit(self.scene, self.state, &self.transform(), position)
    }

    fn scroll_and_zoom(&mut self) {
        // The scroll distance is taken out of the input, so that a scroll area
        // around the widget stays in place.
        let (mut zoom, mut scroll, pointer) = self.ui.input_mut(|i| {
            let scroll = std::mem::take(&mut i.smooth_scroll_delta);
            (i.zoom_delta(), scroll, i.pointer.hover_pos())
        });
        if self.state.session.scrolled_by == ScrollDevice::Wheel {
            // The step that egui takes with Ctrl. With Shift, egui turns the wheel into
            // a horizontal scroll, which moves the view.
            let speed = self.ui.options(|o| o.input_options.scroll_zoom_speed);
            zoom *= (speed * scroll.y).exp();
            scroll.y = 0.0;
        }
        *self.view = self.view.panned(scroll);
        if zoom != 1.0
            && let Some(pointer) = pointer
        {
            let fixed = self.transform().to_canvas(pointer);
            *self.view = self.view.zoomed(zoom, fixed);
        }
    }

    fn drag(&mut self, keys: &Keys, outcome: &mut Outcome<D>) {
        // egui ends the drag in the frame of the Escape key. A drag that is not
        // reported any more ended while the widget was hidden.
        let released = self.response.drag_stopped() && !keys.escape;
        if !released && !self.response.dragged() {
            self.cancel_drag();
            return;
        }
        // Unlike the latest position, this one exists when a finger is lifted.
        let position = self.ui.input(|i| i.pointer.interact_pos());
        if let Some(position) = position
            && !released
            && !matches!(self.state.session.drag, Some(Drag::Pan { .. }))
        {
            self.pan_at_border(position);
        }

        let Some(drag) = self.state.session.drag.take() else {
            return;
        };
        match &drag {
            Drag::Pan { grabbed } => {
                if let Some(position) = position {
                    let offset = position - self.transform().to_screen(*grabbed);
                    *self.view = self.view.panned(offset);
                }
            }
            Drag::Marquee {
                origin,
                before,
                mode,
            } => {
                if let Some(position) = position {
                    let pointer = self.transform().to_canvas(position);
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
                    outcome.events.push(Event::SelectionChanged);
                }
            }
            Drag::Edit { gesture, before } => {
                if let Some(position) = position {
                    let Some(edit) = self.edit(gesture, position, keys) else {
                        // The application removed the item.
                        self.state.session.drag = Some(drag);
                        self.cancel_drag();
                        return;
                    };
                    outcome.edit = Some(edit);
                }
                if released {
                    let event = outcome.edit.as_ref().and_then(|edit| edit.event.clone());
                    let selected = self.state.selection != *before;
                    let event = event.or(selected.then_some(Event::SelectionChanged));
                    outcome.events.extend(event);
                    // The application changes the diagram after this frame.
                    self.ui.ctx().request_repaint();
                }
            }
            // `move_by_keys` handles it.
            Drag::Keys { .. } => {}
        }
        if !released {
            self.state.session.drag = Some(drag);
        }
    }

    fn edit(
        &self,
        gesture: &Gesture<D::BlockId, D::PortId, D::WireId>,
        position: Pos2,
        keys: &Keys,
    ) -> Option<Edit<D>> {
        let transform = self.transform();
        let snapping = Snapping {
            grid: self.grid,
            threshold: canvas_distance(SNAP_DISTANCE, &transform),
        };
        EditContext {
            scene: self.scene,
            router: self.router,
            routes: &self.state.session.routes,
            selection: &self.state.selection,
            snapping: (!keys.free).then_some(snapping),
            pointer: transform.to_canvas(position),
            inside: self.response.rect.contains(position),
            hit_distance: hit_distance(&transform),
            catch_distance: canvas_distance(CATCH_DISTANCE, &transform),
        }
        .edit(gesture)
    }

    /// Moves the canvas while a drag is at the border of the widget or outside.
    fn pan_at_border(&mut self, position: Pos2) {
        let rect = self.response.rect;
        let depth = |position: Pos2| {
            let border = (rect.size() / 4.0).min(Vec2::splat(PAN_BORDER));
            let before = (rect.min + border - position).max(Vec2::ZERO);
            let behind = (position - (rect.max - border)).max(Vec2::ZERO);
            [before, behind].map(|depth| depth.min(Vec2::splat(MAX_PAN_DEPTH)))
        };
        // A drag that starts in the border moves the canvas only when it goes
        // further out.
        let press = self.ui.input(|i| i.pointer.press_origin());
        let [before, behind] = depth(position);
        let [press_before, press_behind] = press.map_or([Vec2::ZERO; 2], depth);
        let speed =
            (before - press_before).max(Vec2::ZERO) - (behind - press_behind).max(Vec2::ZERO);
        if speed != Vec2::ZERO {
            let time = self.ui.input(|i| i.stable_dt).min(0.1);
            *self.view = self.view.panned(speed * PAN_SPEED * time);
            self.ui.ctx().request_repaint();
        }
    }

    fn start_drag(&mut self, keys: &Keys) -> Option<Drag<D::BlockId, D::PortId, D::WireId>> {
        // The drag starts after the pointer has moved some distance. The item
        // that the user aimed at is where the button went down.
        let press = self.ui.input(|i| i.pointer.press_origin())?;
        let grabbed = self.transform().to_canvas(press);
        let started_by = |button| self.response.drag_started_by(button);
        if started_by(PointerButton::Middle) || (started_by(PointerButton::Primary) && keys.space) {
            return Some(Drag::Pan { grabbed });
        }
        if !started_by(PointerButton::Primary) {
            return None;
        }

        let before = self.state.selection.clone();
        let hit = self.hit(press);
        let gesture = match &hit {
            None => {
                return Some(Drag::Marquee {
                    origin: grabbed,
                    before,
                    mode: if keys.extend {
                        MarqueeMode::Extend
                    } else {
                        MarqueeMode::Replace
                    },
                });
            }
            Some(Hit::ResizeCorner { block, corner }) => Gesture::Resize {
                grabbed,
                block: block.clone(),
                corner: *corner,
            },
            Some(Hit::Port(port)) => port_gesture(self.scene, &before, port),
            Some(hit @ Hit::Wire { wire, segment }) => {
                self.select_for_drag(hit, keys);
                let mut wires = self.scene.wires().iter();
                let index = wires.position(|other| other.id == *wire)?;
                let path = self.state.session.routes.path(index)?;
                Gesture::Segment {
                    grabbed,
                    wire: wire.clone(),
                    corners: path.corners().to_vec(),
                    segment: *segment,
                }
            }
            Some(hit @ Hit::Block(_)) => {
                self.select_for_drag(hit, keys);
                Gesture::Move { grabbed }
            }
        };
        Some(Drag::Edit { gesture, before })
    }

    /// Selects the item unless it is selected.
    fn select_for_drag(&mut self, hit: &HitOf<D>, keys: &Keys) {
        let selection = &mut self.state.selection;
        if !selection.contains(hit) {
            if keys.extend {
                selection.toggle(hit);
            } else {
                selection.select_only(hit);
            }
        }
    }

    /// Ends the drag, if any, and restores the selection.
    fn cancel_drag(&mut self) {
        match self.state.session.drag.take() {
            None | Some(Drag::Pan { .. } | Drag::Keys { .. }) => {}
            Some(Drag::Marquee { before, .. } | Drag::Edit { before, .. }) => {
                self.state.selection = before;
                self.state.selection.retain_existing(self.scene);
            }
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
            && let Some(event) = hit.as_ref().and_then(|hit| self.double_click(hit))
        {
            return Some(event);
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

    fn double_click(&self, hit: &HitOf<D>) -> Option<EventOf<D>> {
        match Item::of(hit) {
            Item::Block(block) => Some(Event::Open {
                block: block.clone(),
            }),
            Item::Wire(wire) => {
                let is_manual = matches!(self.scene.wire(wire)?.route, Route::Manual(_));
                is_manual.then(|| Event::ClearRoute { wire: wire.clone() })
            }
        }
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
            position: self.transform().to_canvas(position),
        }
    }

    /// Returns the events of the keys for the selection.
    fn key_actions(&self, focus: Focus) -> Vec<EventOf<D>> {
        // The panel is part of the widget: after a click on one of its buttons, the
        // keys work without moving the pointer away.
        let is_active = match focus {
            Focus::Widget => true,
            Focus::Elsewhere => false,
            Focus::Nowhere => self.response.hovered() || self.on_panel,
        };
        if !self.keys || !is_active {
            return vec![];
        }
        let commands: Vec<Command> = self.ui.input_mut(|i| {
            let commands = i.events.iter().filter_map(Command::of_input).collect();
            // Taken out with its repeats, so that no shortcut of the application
            // acts on it as well.
            i.events.retain(|input| {
                !matches!(input, egui::Event::Key { key, pressed: true, modifiers, .. }
                    if Action::of_key(*modifiers, *key) == Some(Action::Duplicate))
            });
            commands
        });
        let events = commands.into_iter().filter_map(|command| match command {
            Command::Act(action) => action.event(self.scene.diagram(), &self.state.selection),
            Command::Paste(text) => Some(Event::Paste {
                text,
                position: self.paste_position(),
            }),
        });
        events.collect()
    }

    /// Returns the position of the pointer on the canvas, or the middle of the
    /// view if the pointer is on the panel or outside the widget.
    fn paste_position(&self) -> Point {
        let pointer = self.ui.input(|i| i.pointer.hover_pos());
        pointer
            .filter(|_| self.response.hovered() && !self.on_panel)
            .map_or(self.view.center(), |pointer| {
                self.transform().to_canvas(pointer)
            })
    }
}

/// Input of the keyboard that gives an event.
enum Command {
    Act(Action),
    /// Holds the text of the system clipboard.
    Paste(String),
}

impl Command {
    fn of_input(input: &egui::Event) -> Option<Self> {
        match input {
            egui::Event::Copy => Some(Command::Act(Action::Copy)),
            egui::Event::Cut => Some(Command::Act(Action::Cut)),
            egui::Event::Paste(text) => Some(Command::Paste(text.clone())),
            // A held key acts once.
            egui::Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } => Action::of_key(*modifiers, *key).map(Command::Act),
            _ => None,
        }
    }
}

/// Returns the item at a screen position.
fn hit<D: Diagram>(
    scene: &Scene<'_, D>,
    state: &FlowgraphState<D::BlockId, D::PortId, D::WireId>,
    transform: &Transform,
    position: Pos2,
) -> Option<HitOf<D>> {
    let point = transform.to_canvas(position);
    let routes = &state.session.routes;
    let resizable = resizable_block(scene, &state.selection, transform);
    let hit = hit_test(scene, routes, point, hit_distance(transform), |id| {
        resizable.is_some_and(|block| block.id == *id)
    })?;
    // The selected wire shows its handles on trunks that it shares with others,
    // so it wins there.
    if let Hit::Wire { wire, .. } = &hit
        && let Some(selected) = state.selection.single_wire()
        && let Some((_, distance)) = nearest_segment(scene, routes, wire, point)
        && let Some((segment, selected_distance)) = nearest_segment(scene, routes, selected, point)
        && selected_distance <= distance
    {
        return Some(Hit::Wire {
            wire: selected.clone(),
            segment,
        });
    }
    Some(hit)
}

fn nearest_segment<D: Diagram>(
    scene: &Scene<'_, D>,
    routes: &Routes<D::WireId>,
    id: &D::WireId,
    point: Point,
) -> Option<(usize, f32)> {
    let index = scene.wires().iter().position(|wire| wire.id == *id)?;
    Some(routes.path(index)?.nearest_segment(point))
}

/// Returns the distance at which the pointer is on a port, a corner or a wire.
fn hit_distance(transform: &Transform) -> f32 {
    canvas_distance(HIT_DISTANCE * transform.mark_scale(), transform)
}

fn canvas_distance(points: f32, transform: &Transform) -> f32 {
    (points / transform.scale()).min(MAX_CANVAS_DISTANCE)
}

/// Returns the block that has resize handles.
pub(crate) fn resizable_block<'s, 'a, D: Diagram>(
    scene: &'s Scene<'a, D>,
    selection: &Selection<D::BlockId, D::WireId>,
    transform: &Transform,
) -> Option<&'s BlockOf<'a, D>> {
    let block = scene.block(selection.single_block()?)?;
    let size = transform.rect_to_screen(block.rect).size();
    (size.min_elem() >= MIN_RESIZABLE && scene.diagram().min_size(block).is_some()).then_some(block)
}

/// Returns the item under the pointer.
pub(crate) fn hovered<D: Diagram>(
    ui: &Ui,
    response: &Response,
    scene: &Scene<'_, D>,
    state: &FlowgraphState<D::BlockId, D::PortId, D::WireId>,
    transform: &Transform,
) -> Option<HitOf<D>> {
    if !response.hovered() {
        return None;
    }
    let position = ui.input(|i| i.pointer.hover_pos())?;
    hit(scene, state, transform, position)
}

/// Returns the drag that starts at a port.
fn port_gesture<D: Diagram>(
    scene: &Scene<'_, D>,
    selection: &Selection<D::BlockId, D::WireId>,
    port: &EndpointOf<D>,
) -> Gesture<D::BlockId, D::PortId, D::WireId> {
    let is_input = scene
        .port(port)
        .is_ok_and(|port| port.port.direction == Direction::Input);
    let selected = selection.single_wire();
    let is_selected = |id: &D::WireId| selected == Some(id);
    let mut wires = scene.wires().iter().rev().filter(|wire| {
        let (end, other) = if is_input {
            (&wire.target, &wire.source)
        } else {
            (&wire.source, &wire.target)
        };
        // A wire whose other end is missing is not visible.
        end == port && scene.port(other).is_ok()
    });
    let wire = if is_input {
        // The topmost, unless another one is selected.
        let topmost = wires.next();
        let selected = wires.find(|wire| is_selected(&wire.id));
        selected.or(topmost)
    } else {
        wires.find(|wire| is_selected(&wire.id))
    };
    match wire {
        Some(wire) => Gesture::Reconnect {
            wire: wire.id.clone(),
            end: if is_input {
                WireEnd::Target
            } else {
                WireEnd::Source
            },
        },
        None => Gesture::Connect { from: port.clone() },
    }
}

/// Returns the cursor for what a drag does or would do; `None` for the default.
pub(crate) fn cursor<D: Diagram>(
    ui: &Ui,
    response: &Response,
    scene: &Scene<'_, D>,
    state: &FlowgraphState<D::BlockId, D::PortId, D::WireId>,
    focus: Focus,
    edit: Option<&Edit<D>>,
    hovered: Option<&HitOf<D>>,
) -> Option<CursorIcon> {
    if let Some(edit) = edit {
        return edit.cursor;
    }
    match &state.session.drag {
        Some(Drag::Pan { .. }) => return Some(CursorIcon::Grabbing),
        Some(Drag::Marquee { .. }) => return Some(CursorIcon::Crosshair),
        Some(Drag::Edit { .. } | Drag::Keys { .. }) => return None,
        None => {}
    }
    if response.hovered() && Keys::new(ui, focus).space {
        return Some(CursorIcon::Grab);
    }
    match hovered? {
        Hit::ResizeCorner { corner, .. } => Some(corner_cursor(*corner)),
        Hit::Port(port) => match port_gesture(scene, &state.selection, port) {
            Gesture::Reconnect { .. } => Some(CursorIcon::Grab),
            _ => Some(CursorIcon::Crosshair),
        },
        Hit::Wire { wire, segment } => {
            let index = scene.wires().iter().position(|w| w.id == *wire)?;
            let (from, to) = state.session.routes.path(index)?.segments().nth(*segment)?;
            Some(segment_cursor(from, to))
        }
        Hit::Block(_) => Some(CursorIcon::Move),
    }
}

/// Selects one block, as a click without modifiers does.
pub(crate) fn select_block<D: Diagram>(
    state: &mut FlowgraphState<D::BlockId, D::PortId, D::WireId>,
    block: &D::BlockId,
) -> Option<EventOf<D>> {
    let before = state.selection.clone();
    let hit: HitOf<D> = Hit::Block(block.clone());
    state.selection.select_only(&hit);
    (state.selection != before).then_some(Event::SelectionChanged)
}
