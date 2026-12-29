//! Places of wire labels, kept between frames.

use std::cell::{Ref, RefCell};
use std::hash::{DefaultHasher, Hash, Hasher};

use crate::geom::{Diagram, Point, Rect, Routes, Scene, WireLabels, place_wire_labels};

/// Height of port names and wire labels, relative to that of block names.
pub(crate) const SMALL_TEXT: f32 = 0.85;

/// Labels of the last frame that showed them.
///
/// Holds a hash of the inputs instead of the inputs, because it only has to tell
/// whether they changed.
#[derive(Debug, Clone, Default)]
pub(crate) struct LabelCache {
    /// Zero without labels.
    key: u64,
    labels: WireLabels,
}

impl LabelCache {
    /// Returns the places of the labels in canvas coordinates, and computes them only
    /// if an input changed. The view is no input.
    ///
    /// `size` is the height of the labels, and `width` returns the width of a text at
    /// the size `1.0`. `occupied` lists areas that the application painted on.
    pub(crate) fn update<D: Diagram>(
        &mut self,
        scene: &Scene<'_, D>,
        routes: &Routes<D::WireId>,
        size: f32,
        width: impl Fn(&str) -> f32,
        occupied: &[Rect],
    ) -> &WireLabels {
        if scene.wires().iter().all(|wire| wire.label().is_none()) {
            *self = Self::default();
            return &self.labels;
        }
        let key = key(scene, routes, size, &width, occupied);
        if self.key != key {
            self.labels = place_wire_labels(scene, routes, size, width, occupied);
            self.key = key;
        }
        &self.labels
    }

    /// Returns whether the label of the wire at `index` has no free place.
    pub(crate) fn is_left_out(&self, index: usize) -> bool {
        self.labels.left_out.binary_search(&index).is_ok()
    }
}

/// Returns a hash of everything that the places depend on.
fn key<D: Diagram>(
    scene: &Scene<'_, D>,
    routes: &Routes<D::WireId>,
    size: f32,
    width: impl Fn(&str) -> f32,
    occupied: &[Rect],
) -> u64 {
    let mut hasher = DefaultHasher::new();
    let number = |value: f32, hasher: &mut DefaultHasher| value.to_bits().hash(hasher);
    let point = |point: Point, hasher: &mut DefaultHasher| {
        (point.x.to_bits(), point.y.to_bits()).hash(hasher);
    };
    number(size, &mut hasher);
    scene.blocks().len().hash(&mut hasher);
    for block in scene.blocks() {
        block.id.hash(&mut hasher);
        point(block.rect.min(), &mut hasher);
        point(block.rect.max(), &mut hasher);
        (block.orientation, block.port_names, block.ports.len()).hash(&mut hasher);
        for port in &block.ports {
            (&port.id, port.drawn_text(), port.direction, port.side).hash(&mut hasher);
            number(port.offset, &mut hasher);
        }
    }
    scene.wires().len().hash(&mut hasher);
    for (i, wire) in scene.wires().iter().enumerate() {
        (&wire.source, &wire.target, wire.label()).hash(&mut hasher);
        // The width changes with the fonts of the application.
        number(wire.label().map_or(0.0, &width), &mut hasher);
        let points = routes.path(i).map(|path| path.points());
        let points = points.unwrap_or_default();
        points.len().hash(&mut hasher);
        points.iter().for_each(|&at| point(at, &mut hasher));
    }
    for rect in occupied {
        point(rect.min(), &mut hasher);
        point(rect.max(), &mut hasher);
    }
    hasher.finish()
}

/// Areas in canvas coordinates of the texts that the application paints through
/// `BlockPainter` and `WirePainter`, so that labels keep clear of them.
#[derive(Default)]
pub(crate) struct Occupied(RefCell<Vec<Rect>>);

impl Occupied {
    pub(crate) fn add(&self, rect: Rect) {
        self.0.borrow_mut().push(rect);
    }

    pub(crate) fn rects(&self) -> Ref<'_, [Rect]> {
        Ref::map(self.0.borrow(), Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use egui::{Context, Event, RawInput, pos2, vec2};

    use super::*;
    use crate::geom::{
        Block, BlockOf, CanConnect, Endpoint, Orientation, Port, PortRefOf, Route, Vec2, Wire,
        WireOf,
    };
    use crate::{Flowgraph, FlowgraphState, View, Viewport};

    /// Two blocks and a wire between them.
    #[derive(Clone)]
    struct Pair {
        label: &'static str,
        port: &'static str,
        x: f32,
    }

    impl Diagram for Pair {
        type BlockId = u8;
        type PortId = u8;
        type WireId = u8;
        type PortType = ();

        fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
            [0.0, self.x].into_iter().zip(0..).map(|(x, id)| {
                let ports = [
                    Port::input(0, self.port, 0.5, ()),
                    Port::output(1, "out", 0.5, ()),
                ];
                let rect = Rect::from_min_size(Point::new(x, 0.0), Vec2::new(60.0, 40.0));
                Block::new(id, "block", rect, Orientation::Right, ports)
            })
        }

        fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
            let ends = (Endpoint::new(0, 1), Endpoint::new(1, 0));
            std::iter::once(Wire::new(0, ends.0, ends.1, Route::Automatic).with_label(self.label))
        }

        fn can_connect(
            &self,
            _: PortRefOf<'_, Self>,
            _: PortRefOf<'_, Self>,
            _: Option<&u8>,
        ) -> CanConnect {
            CanConnect::Yes
        }
    }

    #[test]
    fn only_changes_of_the_diagram_compute_places() {
        let context = Context::default();
        let mut state = FlowgraphState::default();
        let mut show = |diagram: &Pair, view: View, pointer: egui::Pos2, forget: bool| {
            state.viewport = Viewport::View(view);
            if forget {
                state.session.labels.labels = WireLabels::default();
            }
            let input = RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    pos2(0.0, 0.0),
                    vec2(600.0, 400.0),
                )),
                events: vec![Event::PointerMoved(pointer)],
                ..RawInput::default()
            };
            let mut output = context.run_ui(input, |ui| {
                Flowgraph::new(diagram, &mut state).show(ui);
            });
            // Nothing renders the frame.
            output.textures_delta.clear();
            state.session.labels.labels.placed.len()
        };
        let pair = Pair {
            label: "speed",
            port: "in",
            x: 200.0,
        };
        let view = View::new(Point::new(130.0, 20.0), 1.0);
        let away = pos2(5.0, 5.0);
        // The fonts are complete from the second frame on.
        show(&pair, view, away, false);
        assert_eq!(show(&pair, view, away, false), 1);

        // A frame that computes nothing does not notice the missing places.
        assert_eq!(show(&pair, view, away, true), 0);
        let panned = view.panned(vec2(37.3, -11.7));
        assert_eq!(show(&pair, panned, away, false), 0);
        for zoom in [0.6, 0.77, 1.9, 5.0] {
            assert_eq!(show(&pair, View::new(view.center(), zoom), away, false), 0);
        }
        // On the wire and on a block.
        assert_eq!(show(&pair, view, pos2(300.0, 200.0), false), 0);
        assert_eq!(show(&pair, view, pos2(200.0, 200.0), false), 0);

        for changed in [
            Pair {
                label: "torque",
                ..pair.clone()
            },
            Pair {
                port: "input",
                ..pair.clone()
            },
            Pair {
                x: 220.0,
                ..pair.clone()
            },
        ] {
            assert_eq!(show(&changed, view, away, false), 1);
            assert_eq!(show(&pair, view, away, false), 1);
            assert_eq!(show(&pair, view, away, true), 0);
        }
        let without = Pair { label: "", ..pair };
        assert_eq!(show(&without, view, away, false), 0);
        assert_eq!(state.session.labels.key, 0);
    }
}
