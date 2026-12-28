//! Transition from the routes of a drag to the settled ones after its release.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use crate::geom::{Anchor, Diagram, Path, Point, Rect, Route, Router, Routes, Scene};

/// Duration relative to the animation time of the egui style. With the default
/// style, a fade takes 0.15 s.
const DURATION: f32 = 0.75;

/// Difference of coordinates that comes from rounding.
const ROUNDING: f32 = 0.01;

#[derive(Debug, Clone, Default)]
pub(crate) enum Fade<B, W> {
    #[default]
    Idle,
    /// An edit ended in the previous frame, and the application has the event.
    Released(Preview<B, W>),
    Running(Transition<W>),
}

/// Last frame of an edit.
#[derive(Debug, Clone)]
pub(crate) struct Preview<B, W> {
    blocks: Vec<(B, Rect)>,
    wires: HashMap<W, Path>,
}

#[derive(Debug, Clone)]
pub(crate) struct Transition<W> {
    /// Time of the first frame in seconds.
    start: f64,
    /// Paths to fade out. Wires that do not fade have their settled path. Indexed
    /// like the wires of the diagram that `picture` stands for.
    before: Routes<W>,
    /// Hash of the diagram and the settled paths.
    picture: u64,
}

/// Routes to paint in addition to the settled ones.
#[derive(Clone, Copy)]
pub(crate) struct FadingRoutes<'a, W> {
    pub(crate) before: &'a Routes<W>,
    /// Elapsed part of the fade, from 0 up to 1.
    progress: f32,
}

impl<W> FadingRoutes<'_, W> {
    /// Returns the opacities of the earlier and of the settled routes.
    ///
    /// One of the two is always opaque, so that sections which both have in common
    /// do not become lighter.
    pub(crate) fn opacities(&self) -> [f32; 2] {
        [
            (2.0 - 2.0 * self.progress).min(1.0),
            (2.0 * self.progress).min(1.0),
        ]
    }
}

impl<B: Clone + Eq + Hash, W: Clone + Eq + Hash> Fade<B, W> {
    /// Keeps the last frame of an edit. `scene` and `routes` belong to its preview.
    pub(crate) fn released<D>(scene: &Scene<'_, D>, routes: &Routes<W>) -> Self
    where
        D: Diagram<BlockId = B, WireId = W>,
    {
        let blocks = scene.blocks().iter();
        let wires = routes.iter();
        Self::Released(Preview {
            blocks: blocks.map(|block| (block.id.clone(), block.rect)).collect(),
            wires: wires
                .map(|(i, path)| (scene.wires()[i].id.clone(), path.clone()))
                .collect(),
        })
    }

    /// Starts, continues or ends the fade for a frame without an edit. `routes` are
    /// the settled routes of `scene`, and `duration` is the animation time of the
    /// style.
    ///
    /// Ends the fade when the diagram or a route changes, because the earlier paths
    /// lead around blocks that can have moved since.
    pub(crate) fn advance<D>(
        &mut self,
        scene: &Scene<'_, D>,
        routes: &Routes<W>,
        router: &dyn Router,
        now: f64,
        animation_time: f32,
    ) where
        D: Diagram<BlockId = B, WireId = W>,
    {
        let transition = match std::mem::take(self) {
            Self::Idle => None,
            Self::Released(preview) if animation_time > 0.0 => {
                preview.transition(scene, routes, router, now)
            }
            Self::Released(_) => None,
            Self::Running(transition) => (transition.progress(now, animation_time) < 1.0
                && transition.picture == picture(scene, routes))
            .then_some(transition),
        };
        if let Some(transition) = transition {
            *self = Self::Running(transition);
        }
    }

    /// Returns the routes that fade out; `None` without a fade.
    pub(crate) fn routes(&self, now: f64, animation_time: f32) -> Option<FadingRoutes<'_, W>> {
        match self {
            Self::Idle | Self::Released(_) => None,
            Self::Running(transition) => Some(FadingRoutes {
                before: &transition.before,
                progress: transition.progress(now, animation_time),
            }),
        }
    }
}

impl<W> Transition<W> {
    fn progress(&self, now: f64, animation_time: f32) -> f32 {
        let duration = f64::from(animation_time * DURATION);
        if duration > 0.0 {
            ((now - self.start) / duration).clamp(0.0, 1.0) as f32
        } else {
            1.0
        }
    }
}

impl<B: Clone + Eq + Hash, W: Clone + Eq + Hash> Preview<B, W> {
    /// Returns the fade to the settled `routes`; `None` if no wire fades.
    fn transition<D>(
        &self,
        scene: &Scene<'_, D>,
        routes: &Routes<W>,
        router: &dyn Router,
        now: f64,
    ) -> Option<Transition<W>>
    where
        D: Diagram<BlockId = B, WireId = W>,
    {
        // An application that rejects the event, or applies it later or in another
        // way, shows other blocks than the preview.
        let is_applied = scene.blocks().len() == self.blocks.len()
            && self.blocks.iter().all(|(id, rect)| {
                scene.block(id).is_some_and(|block| {
                    is_near(block.rect.min(), rect.min()) && is_near(block.rect.max(), rect.max())
                })
            });
        if !is_applied {
            return None;
        }
        let mut earlier = Scene::new(scene.diagram());
        let mut is_fading = false;
        for (i, path) in routes.iter() {
            let wire = &scene.wires()[i];
            let before = self.wires.get(&wire.id).filter(|before| {
                matches!(wire.route, Route::Automatic)
                    && *before != path
                    && is_same_port(before.source(), path.source())
                    && is_same_port(before.target(), path.target())
            });
            is_fading |= before.is_some();
            // Bends keep the router from choosing another path.
            let bends = before.unwrap_or(path).to_bends();
            earlier.set_route(&wire.id, Route::Manual(bends));
        }
        is_fading.then(|| {
            let mut before = Routes::new();
            before.update(&earlier, router);
            Transition {
                start: now,
                before,
                picture: picture(scene, routes),
            }
        })
    }
}

fn is_near(a: Point, b: Point) -> bool {
    (a.x - b.x).abs() <= ROUNDING && (a.y - b.y).abs() <= ROUNDING
}

fn is_same_port(a: Anchor, b: Anchor) -> bool {
    a.side == b.side && is_near(a.position, b.position)
}

/// Returns a hash of the blocks, and of the wires with their paths.
fn picture<D: Diagram>(scene: &Scene<'_, D>, routes: &Routes<D::WireId>) -> u64 {
    let mut hasher = DefaultHasher::new();
    let point = |point: Point, hasher: &mut DefaultHasher| {
        (point.x.to_bits(), point.y.to_bits()).hash(hasher);
    };
    scene.blocks().len().hash(&mut hasher);
    for block in scene.blocks() {
        block.id.hash(&mut hasher);
        point(block.rect.min(), &mut hasher);
        point(block.rect.max(), &mut hasher);
    }
    scene.wires().len().hash(&mut hasher);
    for (i, wire) in scene.wires().iter().enumerate() {
        wire.id.hash(&mut hasher);
        let points = routes.path(i).map_or(&[][..], Path::points);
        points.len().hash(&mut hasher);
        points.iter().for_each(|&at| point(at, &mut hasher));
    }
    hasher.finish()
}
