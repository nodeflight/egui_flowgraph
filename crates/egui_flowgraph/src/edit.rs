//! Effect of an editing drag at the current pointer position.
//!
//! The event of a drag also makes its preview, so the diagram looks the same
//! before and after the application applies the event.

use std::borrow::Cow;
use std::collections::HashMap;

use egui::CursorIcon;

use crate::geom::{
    Anchor, Block, Connection, Corner, Diagram, Direction, EndpointOf, Guide, Path, Point,
    PortRefOf, Rect, Route, RouteChange, Router, Routes, Scene, Side, SnapPart, Snapping, Vec2,
    WireOf, nearest_port,
};
use crate::state::{Gesture, WireEnd};
use crate::{Event, EventOf, Selection};

/// Steps per canvas unit of a drag without a snap. Fractions of a power of two
/// add up without rounding, so ports in line stay in line.
const STEPS: f32 = 16.0;

/// Inputs of a frame for every kind of drag.
pub(crate) struct EditContext<'a, D: Diagram> {
    pub(crate) scene: &'a Scene<'a, D>,
    pub(crate) router: &'a dyn Router,
    /// Routes of the previous frame.
    pub(crate) routes: &'a Routes<D::WireId>,
    pub(crate) selection: &'a Selection<D::BlockId, D::WireId>,
    /// `None` while the user switches snapping off.
    pub(crate) snapping: Option<Snapping>,
    pub(crate) pointer: Point,
    /// The pointer is over the widget.
    pub(crate) inside: bool,
    /// Largest distance at which the pointer is on a port.
    pub(crate) hit_distance: f32,
    /// Largest distance at which a port catches the end of a wire.
    pub(crate) catch_distance: f32,
}

/// Effect of a drag.
pub(crate) struct Edit<D: Diagram> {
    /// Event if the drag ended now; `None` if it changed nothing.
    pub(crate) event: Option<EventOf<D>>,
    pub(crate) overlay: Overlay<D>,
    /// `None` leaves the cursor as it is.
    pub(crate) cursor: Option<CursorIcon>,
}

/// Marks that exist only during the drag.
pub(crate) enum Overlay<D: Diagram> {
    /// Lines through aligned blocks, and along the wires that a port is in line with.
    Guides(Vec<Guide>),
    Wiring(Wiring<D>),
}

/// Wire with a loose end.
pub(crate) struct Wiring<D: Diagram> {
    /// Port at the end that stays.
    pub(crate) fixed: EndpointOf<D>,
    /// Ports that the loose end can connect to, each with whether it fits.
    pub(crate) allowed: HashMap<EndpointOf<D>, bool>,
    pub(crate) end: LooseEnd<D>,
}

pub(crate) enum LooseEnd<D: Diagram> {
    /// Back on the port that it came from. The scene keeps the wire, whose path
    /// is the one from before the drag.
    Origin {
        port: EndpointOf<D>,
        wire: D::WireId,
    },
    /// Caught by an allowed port.
    Caught {
        port: EndpointOf<D>,
        /// Existing wire that `path` replaces.
        wire: Option<D::WireId>,
        path: Option<Path>,
        /// Text of the application about a port that does not fit.
        mismatch_reason: Option<String>,
    },
    /// Follows the pointer.
    Free {
        /// Existing wire that `path` replaces.
        wire: Option<D::WireId>,
        path: Option<Path>,
    },
}

impl<'a, D: Diagram> EditContext<'a, D> {
    /// Returns the effect of `gesture`; `None` if the diagram no longer has the
    /// item that it applies to.
    pub(crate) fn edit(
        &self,
        gesture: &Gesture<D::BlockId, D::PortId, D::WireId>,
    ) -> Option<Edit<D>> {
        match gesture {
            Gesture::Move { grabbed } => self.move_blocks(*grabbed),
            Gesture::Resize {
                grabbed,
                block,
                corner,
            } => self.resize(*grabbed, block, *corner),
            Gesture::Segment {
                grabbed,
                wire,
                corners,
                segment,
            } => self.drag_segment(*grabbed, wire, corners, *segment),
            Gesture::Connect { from } => self.wiring(from, None),
            Gesture::Reconnect { wire, end } => {
                let wire = self.scene.wire(wire)?;
                let (fixed, origin) = match end {
                    WireEnd::Source => (&wire.target, &wire.source),
                    WireEnd::Target => (&wire.source, &wire.target),
                };
                self.wiring(fixed, Some((&wire.id, origin)))
            }
        }
    }

    fn offset(&self, grabbed: Point) -> Vec2 {
        let offset = self.pointer - grabbed;
        let rounded = |length: f32| (length * STEPS).round() / STEPS;
        Vec2::new(rounded(offset.x), rounded(offset.y))
    }

    fn move_blocks(&self, grabbed: Point) -> Option<Edit<D>> {
        let mut offset = self.offset(grabbed);
        let mut guides = vec![];
        if let Some(snapping) = self.snapping {
            let blocks = self.scene.blocks().iter();
            let others = blocks.filter(|block| !self.selection.contains_block(&block.id));
            let segments = self.scene.segment_lines(
                |id| self.selection.contains_block(id),
                offset,
                snapping.threshold,
                self.router.stub(),
            );
            let snap = if let Some(port) = self.snap_port(grabbed) {
                let ports = others.flat_map(|block| {
                    let ports = block.ports.iter();
                    ports.map(|port| block.anchor(port).position)
                });
                snapping.point(port, offset, &ports.collect::<Vec<_>>(), &segments)
            } else {
                let start = self.snapped_bounds()?;
                let others: Vec<Rect> = others.map(|block| block.rect).collect();
                if self.moves_on_grid() {
                    snapping.moved_on_grid(start, offset, &others, &segments)
                } else {
                    snapping.moved(start, offset, &others, &segments)
                }
            };
            offset = offset + snap.offset;
            guides = snap.guides;
        }
        let event = move_event(self.scene, self.router, self.selection, offset);
        Some(Edit {
            event,
            overlay: Overlay::Guides(guides),
            cursor: Some(CursorIcon::Move),
        })
    }

    /// Returns the position of the snap port of the grabbed block.
    fn snap_port(&self, grabbed: Point) -> Option<Point> {
        let mut blocks = self.scene.blocks().iter().rev();
        snap_port(blocks.find(|block| block.rect.contains(grabbed))?)
    }

    /// Returns whether a selected block keeps its corner on the grid.
    fn moves_on_grid(&self) -> bool {
        let mut blocks = self.scene.blocks().iter();
        blocks.any(|block| {
            matches!(block.snap_part, SnapPart::EdgesOnGrid)
                && self.selection.contains_block(&block.id)
        })
    }

    /// Returns the rectangle that snaps when the grabbed block has no snap port.
    ///
    /// The edges of a block with a snap port can be beside the grid while its port is on
    /// it, so they would move the other blocks off the grid.
    fn snapped_bounds(&self) -> Option<Rect> {
        let blocks = self.scene.blocks().iter();
        let selected = blocks.filter(|block| self.selection.contains_block(&block.id));
        let snapped = selected.filter(|block| snap_port(block).is_none());
        bounds(snapped.map(|block| block.rect))
            // The application can move the grabbed block away from the pointer during the drag.
            .or_else(|| selected_bounds(self.scene, self.selection))
    }

    fn resize(&self, grabbed: Point, id: &D::BlockId, corner: Corner) -> Option<Edit<D>> {
        let block = self.scene.block(id)?;
        let start = block.rect;
        let min = self.scene.diagram().min_size(block)?;
        // A block below the minimum does not grow by itself.
        let min = Vec2::new(min.x.min(start.size().x), min.y.min(start.size().y));

        let mut offset = self.offset(grabbed);
        let mut guides = vec![];
        if let Some(snapping) = self.snapping {
            let others = self.scene.blocks().iter().filter(|block| block.id != *id);
            let others: Vec<Rect> = others.map(|block| block.rect).collect();
            let snap = snapping.resized(start, corner, offset, &others);
            offset = offset + snap.offset;
            guides = snap.guides;
        }
        let position = start.corner(corner) + offset;
        let rect = start.resized(corner, position, min);
        if rect.corner(corner) != position {
            // The minimum size took the corner off the guides.
            guides.clear();
        }
        Some(Edit {
            // Rounding can change the rectangle without a movement.
            event: (offset != Vec2::default() && rect != start).then(|| Event::Resize {
                block: id.clone(),
                rect,
                routes: simplified_routes(self.scene, self.router, [(id, rect)], &[]),
            }),
            overlay: Overlay::Guides(guides),
            cursor: Some(corner_cursor(corner)),
        })
    }

    fn drag_segment(
        &self,
        grabbed: Point,
        id: &D::WireId,
        corners: &[Point],
        segment: usize,
    ) -> Option<Edit<D>> {
        let wire = self.scene.wire(id)?;
        let ends = [&wire.source, &wire.target].map(|end| self.scene.anchor(end).ok());
        let before = Path::through(ends[0]?, ends[1]?, corners, self.router.stub())?;
        let (from, to) = before.segments().nth(segment)?;
        let is_horizontal = from.y == to.y;
        let across = |point: Point| if is_horizontal { point.y } else { point.x };

        let start = across(from);
        let offset = self.offset(grabbed);
        let mut offset = across(Point::default() + offset);
        if let Some(snapping) = self.snapping {
            // The other segments and the ports, so that a wire can be
            // straightened.
            let others: Vec<f32> = before.points().iter().copied().map(across).collect();
            offset += snapping.line(start, offset, &others);
        }
        let path = before.drag_segment(segment, start + offset, self.router.stub())?;
        Some(Edit {
            event: (path != before).then(|| Event::SetRoute {
                wire: id.clone(),
                bends: path.to_bends().points().to_vec(),
            }),
            overlay: Overlay::Guides(vec![]),
            cursor: Some(segment_cursor(from, to)),
        })
    }

    /// `moved` is the existing wire whose end is loose, and the port that the
    /// end comes from.
    fn wiring(
        &self,
        fixed: &EndpointOf<D>,
        moved: Option<(&D::WireId, &EndpointOf<D>)>,
    ) -> Option<Edit<D>> {
        let scene = self.scene;
        let fixed_port = scene.port(fixed).ok()?;
        let wire = moved.map(|(wire, _)| wire);
        let connection = |port: &EndpointOf<D>| scene.connection(fixed, port, wire);
        let is_origin = |port: &EndpointOf<D>| moved.is_some_and(|(_, origin)| port == origin);

        let ports = scene
            .blocks()
            .iter()
            .flat_map(|block| block.ports.iter().map(move |port| (block, port)));
        let allowed: HashMap<EndpointOf<D>, bool> = ports
            .map(|(block, port)| PortRefOf::<D> { block, port }.endpoint())
            .filter_map(|port| {
                let fits = connection(&port).map(|connection| connection.fits);
                let fits = fits.or_else(|| is_origin(&port).then_some(true))?;
                Some((port, fits))
            })
            .collect();
        let nearest = |distance: f32, accept: fn(bool) -> bool| {
            nearest_port(scene, self.pointer, distance, |port| {
                allowed
                    .get(&port.endpoint())
                    .is_some_and(|&fits| accept(fits))
            })
        };
        // A port that fits wins over a nearer one that does not, unless the pointer is
        // on that one. The distance for this exceeds the other one in a large zoom.
        let caught = nearest(self.hit_distance.min(self.catch_distance), |_| true)
            .or_else(|| nearest(self.catch_distance, |fits| fits))
            .or_else(|| nearest(self.catch_distance, |_| true))
            .filter(|_| self.inside);

        let route = |end: Anchor| {
            let (source, target) = match fixed_port.port.direction {
                Direction::Output => (fixed_port.anchor(), end),
                Direction::Input => (end, fixed_port.anchor()),
            };
            self.routes
                .path_between(scene, self.router, source, target, wire)
        };
        let (event, end, cursor) = match (caught, moved) {
            (Some(port), Some((wire, origin))) if port.endpoint() == *origin => {
                let end = LooseEnd::Origin {
                    port: origin.clone(),
                    wire: wire.clone(),
                };
                (None, end, CursorIcon::Grabbing)
            }
            (Some(port), _) => {
                let anchor = port.anchor();
                let (source, target) = match fixed_port.port.direction {
                    Direction::Output => (fixed_port, port),
                    Direction::Input => (port, fixed_port),
                };
                let port = port.endpoint();
                let mismatch_reason = (allowed.get(&port) == Some(&false))
                    .then(|| scene.diagram().mismatch_reason(source, target, wire))
                    .flatten()
                    .map(Cow::into_owned);
                let event = connection(&port).map(|Connection { source, target, .. }| match wire {
                    None => Event::Connect { source, target },
                    Some(wire) => Event::Reconnect {
                        wire: wire.clone(),
                        source,
                        target,
                    },
                });
                let end = LooseEnd::Caught {
                    port,
                    wire: wire.cloned(),
                    path: route(anchor),
                    mismatch_reason,
                };
                (event, end, CursorIcon::Grabbing)
            }
            (None, _) => {
                let over_block = scene
                    .blocks()
                    .iter()
                    .any(|block| block.rect.contains(self.pointer));
                let is_refused = over_block || !self.inside;
                let event = wire
                    .filter(|_| !is_refused)
                    .map(|wire| Event::Disconnect { wire: wire.clone() });
                let end = LooseEnd::Free {
                    wire: wire.cloned(),
                    path: route(loose_anchor(self.pointer, fixed_port.anchor().position)),
                };
                let cursor = if is_refused {
                    CursorIcon::NotAllowed
                } else {
                    CursorIcon::Grabbing
                };
                (event, end, cursor)
            }
        };
        Some(Edit {
            event,
            overlay: Overlay::Wiring(Wiring {
                fixed: fixed.clone(),
                allowed,
                end,
            }),
            cursor: Some(cursor),
        })
    }
}

/// Returns the bounding box of the selected blocks; `None` without one.
pub(crate) fn selected_bounds<D: Diagram>(
    scene: &Scene<'_, D>,
    selection: &Selection<D::BlockId, D::WireId>,
) -> Option<Rect> {
    let blocks = scene.blocks().iter();
    let selected = blocks.filter(|block| selection.contains_block(&block.id));
    bounds(selected.map(|block| block.rect))
}

fn bounds(rects: impl Iterator<Item = Rect>) -> Option<Rect> {
    rects.reduce(|a, b| a.union(&b))
}

/// Returns the position of the snap port of a block; `None` also when the block lacks the port.
fn snap_port<B, P: PartialEq, T>(block: &Block<'_, B, P, T>) -> Option<Point> {
    let SnapPart::Port(id) = &block.snap_part else {
        return None;
    };
    let port = block.ports.iter().find(|port| port.id == *id)?;
    Some(block.anchor(port).position)
}

/// Returns the event that moves the selected blocks; `None` without a movement.
fn move_event<D: Diagram>(
    scene: &Scene<'_, D>,
    router: &dyn Router,
    selection: &Selection<D::BlockId, D::WireId>,
    offset: Vec2,
) -> Option<EventOf<D>> {
    if offset == Vec2::default() {
        return None;
    }
    let is_moving = |id: &D::BlockId| selection.contains_block(id);
    let blocks = scene.blocks().iter();
    let moving: Vec<_> = blocks.filter(|block| is_moving(&block.id)).collect();
    // Wires inside the group keep their shape.
    let mut routes: Vec<_> = scene
        .wires()
        .iter()
        .filter(|wire| is_moving(&wire.source.block) && is_moving(&wire.target.block))
        .filter_map(|wire| match &wire.route {
            Route::Automatic => None,
            Route::Manual(bends) => Some(RouteChange {
                wire: wire.id.clone(),
                bends: bends.points().iter().map(|&bend| bend + offset).collect(),
            }),
        })
        .collect();
    let rects = moving
        .iter()
        .map(|block| (&block.id, block.rect.translated(offset)));
    let simplified = simplified_routes(scene, router, rects, &routes);
    routes.extend(simplified);
    Some(Event::Move {
        blocks: moving.iter().map(|block| block.id.clone()).collect(),
        offset,
        routes,
    })
}

/// Returns the wires that get simpler when blocks take new rectangles.
///
/// `scene` is the one before the drag, so the result does not depend on the way of
/// the drag. Wires in `shifted` are left out.
fn simplified_routes<'i, D: Diagram>(
    scene: &Scene<'_, D>,
    router: &dyn Router,
    rects: impl IntoIterator<Item = (&'i D::BlockId, Rect)>,
    shifted: &[RouteChange<D::WireId>],
) -> Vec<RouteChange<D::WireId>>
where
    D::BlockId: 'i,
{
    let mut after = Scene::new(scene.diagram());
    for (id, rect) in rects {
        after.set_rect(id, rect);
    }
    for change in shifted {
        after.take_wire(&change.wire);
    }
    after.simplified_routes(scene, router.stub())
}

impl<D: Diagram> Edit<D> {
    /// Moves the selected blocks by `offset`, for keys instead of the pointer.
    pub(crate) fn of_keys(
        scene: &Scene<'_, D>,
        router: &dyn Router,
        selection: &Selection<D::BlockId, D::WireId>,
        offset: Vec2,
    ) -> Self {
        Self {
            event: move_event(scene, router, selection, offset),
            overlay: Overlay::Guides(vec![]),
            cursor: None,
        }
    }

    /// Changes the scene as the application changes the diagram for the event.
    ///
    /// Returns the wire that has a loose end, which the scene then lacks.
    pub(crate) fn preview<'a>(&self, scene: &mut Scene<'a, D>) -> Option<WireOf<'a, D>> {
        match &self.event {
            Some(Event::Move {
                blocks,
                offset,
                routes,
            }) => {
                for id in blocks {
                    if let Some(rect) = scene.block(id).map(|block| block.rect) {
                        scene.set_rect(id, rect.translated(*offset));
                    }
                }
                set_routes(scene, routes);
            }
            Some(Event::Resize {
                block,
                rect,
                routes,
            }) => {
                scene.set_rect(block, *rect);
                set_routes(scene, routes);
            }
            Some(Event::SetRoute { wire, bends }) => {
                scene.set_route(wire, Route::from_bends(bends.clone()));
            }
            _ => {}
        }
        match &self.overlay {
            Overlay::Wiring(Wiring {
                end:
                    LooseEnd::Caught {
                        wire: Some(wire), ..
                    }
                    | LooseEnd::Free {
                        wire: Some(wire), ..
                    },
                ..
            }) => scene.take_wire(wire),
            Overlay::Wiring(_) | Overlay::Guides(_) => None,
        }
    }

    pub(crate) fn wiring(&self) -> Option<&Wiring<D>> {
        match &self.overlay {
            Overlay::Wiring(wiring) => Some(wiring),
            Overlay::Guides(_) => None,
        }
    }
}

fn set_routes<D: Diagram>(scene: &mut Scene<'_, D>, routes: &[RouteChange<D::WireId>]) {
    for RouteChange { wire, bends } in routes {
        scene.set_route(wire, Route::from_bends(bends.clone()));
    }
}

/// Returns the end of a wire at the pointer. The wire arrives from the side
/// where its other end is.
fn loose_anchor(pointer: Point, other: Point) -> Anchor {
    let towards = other - pointer;
    let side = if towards.x.abs() >= towards.y.abs() {
        if towards.x > 0.0 {
            Side::Right
        } else {
            Side::Left
        }
    } else if towards.y > 0.0 {
        Side::Bottom
    } else {
        Side::Top
    };
    Anchor {
        position: pointer,
        side,
    }
}

pub(crate) const fn corner_cursor(corner: Corner) -> CursorIcon {
    match corner {
        Corner::TopLeft | Corner::BottomRight => CursorIcon::ResizeNwSe,
        Corner::TopRight | Corner::BottomLeft => CursorIcon::ResizeNeSw,
    }
}

/// Returns the cursor for a segment, which moves sideways.
pub(crate) fn segment_cursor(from: Point, to: Point) -> CursorIcon {
    if from.y == to.y {
        CursorIcon::ResizeVertical
    } else {
        CursorIcon::ResizeHorizontal
    }
}
