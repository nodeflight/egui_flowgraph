//! The widget and its response.

use std::hash::{DefaultHasher, Hash, Hasher};

use egui::accesskit::Action;
use egui::{AsIdSalt, IdSalt, Response, Role, Sense, Tooltip, Ui, UiBuilder, WidgetInfo, vec2};

use crate::appearance::accent;
use crate::controls::{place_panel, pointer_on_panel, show_panel};
use crate::edit::{Edit, LooseEnd, Overlay};
use crate::fade::Fade;
use crate::geom::{BlockOf, Corner, DEFAULT_STUB, Diagram, Hit, MazeRouter, Router, Scene, bounds};
use crate::interact::{Interaction, Outcome, cursor, hovered, resizable_block, select_block};
use crate::keyboard::{Focus, step_through};
use crate::labels::Occupied;
use crate::paint::Paint;
use crate::state::{Drag, Item, Session};
use crate::{
    Appearance, DefaultAppearance, Event, EventOf, FlowgraphState, ItemState, Transform, View,
    ViewButtons, ViewItems, ViewPanel, Viewport,
};

/// Size on an axis where the parent has no limit, such as inside a scroll area.
const UNLIMITED_SIZE: f32 = 400.0;

/// Distance between grid dots unless the application sets another.
const DEFAULT_GRID: f32 = 20.0;

/// Zoom from which on labels are drawn unless the application sets another.
const DEFAULT_LABEL_ZOOM: f32 = 0.5;

/// Widget that shows a [`Diagram`] and reports what the user does with it.
///
/// The builder borrows everything for one frame. [`show`](Flowgraph::show)
/// returns the events of that frame.
#[must_use = "the widget appears when `show` is called"]
pub struct Flowgraph<'a, D: Diagram> {
    diagram: &'a D,
    state: &'a mut FlowgraphState<D::BlockId, D::PortId, D::WireId>,
    appearance: &'a dyn Appearance<D>,
    router: &'a dyn Router,
    grid: Option<f32>,
    label_zoom: f32,
    keys: bool,
    focusable: bool,
    view_panel: ViewPanel,
    view_buttons: Option<&'a ViewButtons<'a>>,
    size: Option<egui::Vec2>,
    id_salt: Option<IdSalt>,
}

/// Result of [`Flowgraph::show`].
pub struct FlowgraphResponse<B, P, W> {
    /// Response of the whole widget.
    ///
    /// Its [`context_menu`](egui::Response::context_menu) shows a menu for
    /// [`Event::ContextMenu`] at a right-click. A menu that also opens by key needs
    /// the code in [Keyboard focus](crate#keyboard-focus). With
    /// [`Flowgraph::focusable`], [`request_focus`](egui::Response::request_focus)
    /// gives the widget the keyboard focus.
    pub response: Response,
    /// Actions of the user during the frame.
    pub events: Vec<Event<B, P, W>>,
    /// Item under the pointer; `None` over empty canvas and during a drag.
    pub hovered: Option<Hit<B, P, W>>,
    /// Conversion between canvas and screen, for overlays and drop positions.
    pub transform: Transform,
    /// Rectangle of the [view panel](Flowgraph::view_panel) on the screen, for overlays
    /// that leave it free; `None` while it is hidden or has no room.
    pub view_panel: Option<egui::Rect>,
}

impl<'a, D: Diagram> Flowgraph<'a, D> {
    /// Creates the widget for a diagram and the state that belongs to it.
    pub const fn new(
        diagram: &'a D,
        state: &'a mut FlowgraphState<D::BlockId, D::PortId, D::WireId>,
    ) -> Self {
        Self {
            diagram,
            state,
            appearance: &DefaultAppearance,
            router: const { &MazeRouter::new(DEFAULT_STUB) },
            grid: Some(DEFAULT_GRID),
            label_zoom: DEFAULT_LABEL_ZOOM,
            keys: true,
            focusable: false,
            view_panel: ViewPanel::Shown {
                corner: Corner::BottomRight,
                items: ViewItems::ALL,
            },
            view_buttons: None,
            size: None,
            id_salt: None,
        }
    }

    /// Sets the drawing of blocks and wires.
    pub const fn appearance(mut self, appearance: &'a dyn Appearance<D>) -> Self {
        self.appearance = appearance;
        self
    }

    /// Replaces the router of automatic wires, which is [`MazeRouter`] by
    /// default.
    ///
    /// All wires are routed again when [`Router::cache_key`] changes.
    pub const fn router(mut self, router: &'a dyn Router) -> Self {
        self.router = router;
        self
    }

    /// Sets the distance between grid dots in canvas units, which is `20.0` by
    /// default. Dragged blocks, corners and wire segments snap to the grid.
    /// `None` hides the dots, and leaves only the alignment with other blocks.
    ///
    /// Zoomed out, the widget shows every second dot, every fourth, and so on.
    /// Snapping always uses the distance given here.
    pub const fn grid(mut self, distance: Option<f32>) -> Self {
        self.grid = distance;
        self
    }

    /// Sets the zoom from which on the labels of wires are drawn, which is `0.5` by
    /// default.
    ///
    /// Below it, a label appears while the pointer is on its wire. `0.0` draws the
    /// labels in every view in which they are legible, and `f32::INFINITY` shows them
    /// only at the pointer.
    pub const fn label_zoom(mut self, zoom: f32) -> Self {
        self.label_zoom = zoom;
        self
    }

    /// Sets whether the keys R, F, Delete, Backspace and Ctrl+D and the
    /// shortcuts for copy, cut and paste give events, which they do by default.
    ///
    /// They act on the widget under the pointer while no widget has the keyboard
    /// focus, and on the widget with the focus, see
    /// [`focusable`](Flowgraph::focusable). An application with other keys turns
    /// this off and creates the events with [`Action::event`](crate::Action::event).
    pub const fn keys(mut self, enabled: bool) -> Self {
        self.keys = enabled;
        self
    }

    /// Sets whether the widget takes the keyboard focus, which it does not do by
    /// default.
    ///
    /// The focus arrives with the Tab key, a press on the canvas, or
    /// [`Response::request_focus`] on [`FlowgraphResponse::response`]. A frame shows
    /// it. Tab then goes through the blocks, and the arrow keys move them.
    /// [Keyboard focus](crate#keyboard-focus) lists all keys. They do not depend on
    /// [`keys`](Flowgraph::keys).
    pub const fn focusable(mut self, enabled: bool) -> Self {
        self.focusable = enabled;
        self
    }

    /// Sets the panel with zoom and fit over the canvas, which is at the bottom
    /// right by default.
    ///
    /// [`ViewControls`](crate::ViewControls) places the same buttons elsewhere.
    ///
    /// Clicks, drags and scrolling on the panel do not reach the canvas or a
    /// scroll area around the widget. A drag that began on the canvas continues
    /// below the panel. In a widget without room for the panel, the zoom level
    /// disappears first and then the panel.
    pub const fn view_panel(mut self, panel: ViewPanel) -> Self {
        self.view_panel = panel;
        self
    }

    /// Replaces the contents of the buttons in the panel, for example by icons or
    /// a translation.
    pub const fn view_buttons(mut self, buttons: &'a ViewButtons<'a>) -> Self {
        self.view_buttons = Some(buttons);
        self
    }

    /// Sets the size of the widget. By default, it fills the available space,
    /// and takes 400 points along an axis without a limit.
    pub const fn size(mut self, size: egui::Vec2) -> Self {
        self.size = Some(size);
        self
    }

    /// Sets the source of the widget id.
    ///
    /// By default, the id follows from the position among the widgets of the
    /// [`Ui`]. A drag then ends when a widget appears before this one.
    pub fn id_salt(mut self, salt: impl AsIdSalt) -> Self {
        self.id_salt = Some(IdSalt::new(salt));
        self
    }

    /// Shows the widget, and applies pan, zoom and selection to the state.
    /// Changes of the diagram are returned as events.
    ///
    /// Selected ids that the diagram no longer contains are removed from the
    /// selection.
    pub fn show(self, ui: &mut Ui) -> FlowgraphResponse<D::BlockId, D::PortId, D::WireId> {
        let mut scene = Scene::new(self.diagram);
        let state = self.state;
        state.selection.retain_existing(&scene);
        // During an edit, the routes belong to its preview.
        let was_editing = state.session.drag.as_ref().is_some_and(Drag::is_edit);
        if !was_editing {
            state.session.routes.update(&scene, self.router);
        }

        let size = self.size.unwrap_or_else(|| ui.available_size());
        let limited = |size: f32| {
            if size.is_finite() {
                size
            } else {
                UNLIMITED_SIZE
            }
        };
        let size = vec2(limited(size.x), limited(size.y)).max(egui::Vec2::ZERO);
        let (auto_id, rect) = ui.allocate_space(size);
        let id = self
            .id_salt
            .map_or(auto_id, |salt| ui.make_persistent_id(salt));
        let mut sense = Sense::CLICK | Sense::DRAG;
        let mut step = None;
        if self.focusable {
            sense |= Sense::FOCUSABLE;
            step = step_through(ui, id, &scene, state);
        }
        let response = ui.interact(rect, id, sense);

        // The size is not final in a sizing pass or while a panel opens.
        let is_sized = rect.width() >= 1.0 && rect.height() >= 1.0 && !ui.is_sizing_pass();

        // Exists with and without the panel, so that the automatic ids of the
        // widgets that follow stay the same.
        let salt = IdSalt::new(("flowgraph panel", id.value()));
        let mut panel_ui = ui.new_child(UiBuilder::new().id_salt(salt).max_rect(rect));
        let mut place_panel =
            || place_panel(&mut panel_ui, &response, self.view_panel, self.view_buttons);
        // A second measurement of a panel that is shown would change the automatic
        // ids of its buttons, so the panel below takes the place from the fit.
        let mut panel = None;
        let mut view = match state.viewport {
            Viewport::View(view) => view,
            Viewport::Fit => match bounds(&scene, &state.session.routes) {
                Some(content) => {
                    panel = is_sized.then(&mut place_panel).flatten();
                    match &panel {
                        Some(panel) => View::fit_clear_of(content, rect, panel.rect),
                        None => View::fit(content, rect.size()),
                    }
                }
                None => View::default(),
            },
        };
        let Outcome {
            mut events,
            edit,
            mut reveal,
        } = Interaction {
            ui,
            response: &response,
            scene: &scene,
            router: self.router,
            grid: self.grid,
            keys: self.keys,
            focusable: self.focusable,
            on_panel: pointer_on_panel(ui, &response),
            state,
            view: &mut view,
        }
        .run();
        if let Some(step) = step {
            events.splice(0..0, step.event);
            reveal = reveal.or(Some(step.block));
        }
        if let Some(content) = reveal
            && is_sized
        {
            panel = panel.or_else(&mut place_panel);
            let panel = panel.as_ref().map(|panel| panel.rect);
            view = view.revealing(content, rect, panel);
        }
        let rewired = edit.as_ref().and_then(|edit| edit.preview(&mut scene));
        // The wires that an edit does not touch stay in place until it ends.
        if edit.is_some() {
            let routes = &mut state.session.routes;
            routes.update_during_drag(&scene, self.router);
            state.session.fade = if state.session.drag.is_none() {
                Fade::released(&scene, &state.session.routes)
            } else {
                Fade::Idle
            };
        } else if was_editing {
            state.session.routes.update(&scene, self.router);
        }
        let now = ui.input(|i| i.time);
        let animation_time = ui.style().animation_time;
        if edit.is_none() {
            let Session { fade, routes, .. } = &mut state.session;
            fade.advance(&scene, routes, self.router, now, animation_time);
        }
        if is_sized {
            state.viewport = Viewport::View(view);
        }
        let transform = view.transform(rect);
        let hovered = if state.session.drag.is_none() && edit.is_none() {
            hovered(ui, &response, &scene, state, &transform)
        } else {
            None
        };
        let icon = cursor(
            ui,
            &response,
            &scene,
            state,
            Focus::of(ui, id, self.focusable),
            edit.as_ref(),
            hovered.as_ref(),
        );
        if let Some(icon) = icon {
            ui.ctx().set_cursor_icon(icon);
        }

        events.extend(accessibility_nodes(
            ui, &response, &transform, &scene, state,
        ));

        if ui.is_rect_visible(rect) {
            let occupied = Occupied::default();
            let paint = Paint {
                painter: &ui.painter_at(rect),
                transform,
                visuals: ui.visuals(),
                appearance: self.appearance,
                scene: &scene,
                routes: &state.session.routes,
                occupied: &occupied,
            };
            paint.background(self.grid);
            let wiring = edit.as_ref().and_then(Edit::wiring);
            let hovered_item = hovered.as_ref().map(Item::of);
            paint.blocks(wiring, |id| ItemState {
                selected: state.selection.contains_block(id),
                hovered: matches!(hovered_item, Some(Item::Block(hovered)) if hovered == id),
            });
            let wire_state = |id: &D::WireId| ItemState {
                selected: state.selection.contains_wire(id),
                hovered: matches!(hovered_item, Some(Item::Wire(hovered)) if hovered == id),
            };
            let fading = state.session.fade.routes(now, animation_time);
            if fading.is_some() {
                ui.ctx().request_repaint();
            }
            paint.wires(wiring.is_some(), fading, wire_state);
            let has_labels = paint.shows_labels(self.label_zoom);
            if has_labels {
                let labels = paint.place_labels(&mut state.session.labels);
                paint.labels(&labels.placed, wiring.is_some(), wire_state);
            }
            match edit.as_ref().map(|edit| &edit.overlay) {
                Some(Overlay::Wiring(wiring)) => {
                    paint.wiring(wiring, rewired.as_ref());
                    if let LooseEnd::Caught {
                        mismatch_reason: Some(text),
                        ..
                    } = &wiring.end
                    {
                        // The tooltips of a widget stay hidden while a button is down.
                        Tooltip::for_widget(&response)
                            .at_pointer()
                            .show(|ui| ui.label(text));
                    }
                }
                overlay => {
                    if let Some(Overlay::Guides(guides)) = overlay {
                        paint.guides(guides);
                    }
                    if let Some(block) = resizable_block(&scene, &state.selection, &transform) {
                        paint.resize_handles(block.rect);
                    }
                    if let Some(id) = state.selection.single_wire() {
                        paint.segment_handles(id);
                    }
                }
            }
            if let Some(Hit::Port(port)) = &hovered {
                paint.port_ring(port, accent(ui.visuals()));
            }
            // The cached labels are up to date if they are shown.
            let labels = has_labels.then_some(&state.session.labels);
            if let Some(Hit::Wire { wire, .. }) = &hovered
                && !labels.is_some_and(|labels| paint.has_place(labels, wire))
                && let Some(pointer) = response.hover_pos()
            {
                paint.label_at_pointer(wire, wire_state(wire), pointer);
            }
            if let Some(Drag::Marquee { origin, .. }) = &state.session.drag
                && let Some(pointer) = ui.input(|i| i.pointer.interact_pos())
            {
                let origin = transform.to_screen(*origin);
                paint.marquee(egui::Rect::from_two_pos(origin, pointer));
            }
            if self.focusable && response.has_focus() {
                paint.focus_frame(rect);
            }
        }

        let mut view_panel = None;
        if is_sized
            && ui.is_rect_visible(rect)
            && let Some(panel) = panel.or_else(place_panel)
        {
            view_panel = Some(panel.rect);
            show_panel(
                &mut panel_ui,
                &response,
                &panel,
                self.view_buttons,
                &mut state.viewport,
            );
        }

        FlowgraphResponse {
            response,
            events,
            hovered,
            transform,
            view_panel,
        }
    }
}

/// Describes the blocks and ports to screen readers, and returns the event of a
/// click that a screen reader requests.
///
/// Costs nothing while no screen reader is active.
fn accessibility_nodes<D: Diagram>(
    ui: &mut Ui,
    response: &Response,
    transform: &Transform,
    scene: &Scene<'_, D>,
    state: &mut FlowgraphState<D::BlockId, D::PortId, D::WireId>,
) -> Option<EventOf<D>> {
    response.widget_info(|| WidgetInfo::new(Role::Canvas));
    if !ui.has_accesskit_node(response.id) {
        return None;
    }
    let ui = ui.new_child(
        UiBuilder::new()
            .id_salt(IdSalt::new(("flowgraph items", response.id.value())))
            .max_rect(response.rect)
            .accessibility_parent(response.id),
    );
    let mut event = None;
    for block in scene.blocks() {
        let rect = transform.rect_to_screen(block.rect);
        if !rect.is_finite() {
            continue;
        }
        let id = ui.make_persistent_id(("block", hash(&block.id)));
        if ui.is_enabled() && ui.input(|i| i.has_accesskit_action_request(id, Action::Click)) {
            event = select_block::<D>(state, &block.id);
        }
        let node = ui.interact(rect, id, Sense::hover());
        node.widget_info(|| {
            WidgetInfo::labeled(Role::GraphicsObject, ui.is_enabled(), &block.name)
        });
        ui.accesskit_node_builder(id, |node| {
            node.set_selected(state.selection.contains_block(&block.id));
            node.add_action(Action::Click);
        });
        port_nodes::<D>(&ui, id, transform, block);
    }
    event
}

fn port_nodes<D: Diagram>(
    ui: &Ui,
    block_id: egui::Id,
    transform: &Transform,
    block: &BlockOf<'_, D>,
) {
    for port in &block.ports {
        let center = transform.to_screen(block.anchor(port).position);
        let rect = egui::Rect::from_center_size(center, vec2(8.0, 8.0));
        let id = block_id.with(("port", hash(&port.id)));
        ui.interact(rect, id, Sense::hover()).widget_info(|| {
            let name = format!("{}: {}", block.name, port.name);
            WidgetInfo::labeled(Role::GraphicsSymbol, ui.is_enabled(), name)
        });
    }
}

/// Hashes an id of the application, which need not implement `Debug` as egui
/// ids require.
fn hash(id: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    id.hash(&mut hasher);
    hasher.finish()
}
