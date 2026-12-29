//! Times routing and junctions for 150 blocks and 250 wires.
//!
//! Run with `cargo bench -p egui_flowgraph_geom`. The benchmark uses only the
//! standard library.

use std::hint::black_box;
use std::time::Instant;

use egui_flowgraph_geom::*;

const COLUMNS: usize = 15;
const ROWS: usize = 10;
const WIRES: usize = 250;

struct Model {
    rects: Vec<Rect>,
    /// Source block, target block and target port.
    wires: Vec<(usize, usize, u8)>,
}

impl Model {
    /// Blocks of 80 by 50 in jittered columns. Most wires lead one to three columns
    /// forwards, and every eighth leads backwards.
    fn new(pitch: Vec2) -> Self {
        let mut state = 1_u32;
        let mut below = |limit: usize| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as usize % limit
        };
        let rects = (0..COLUMNS * ROWS)
            .map(|i| {
                let x = (i % COLUMNS) as f32 * pitch.x + below(4) as f32 * 10.0;
                let y = (i / COLUMNS) as f32 * pitch.y + below(4) as f32 * 10.0;
                Rect::from_min_size(Point::new(x, y), Vec2::new(80.0, 50.0))
            })
            .collect();
        let wires = (0..WIRES)
            .map(|i| {
                let step = 1 + below(3);
                let column = below(COLUMNS - step);
                let row = below(ROWS);
                let other_row = (row + below(5)).saturating_sub(2).min(ROWS - 1);
                let left = row * COLUMNS + column;
                let right = other_row * COLUMNS + column + step;
                let port = below(2) as u8;
                if i % 8 == 0 {
                    (right, left, port)
                } else {
                    (left, right, port)
                }
            })
            .collect();
        Self { rects, wires }
    }
}

impl Diagram for Model {
    type BlockId = usize;
    type PortId = u8;
    type WireId = usize;
    type PortType = ();

    fn blocks(&self) -> impl Iterator<Item = BlockOf<'_, Self>> {
        self.rects.iter().enumerate().map(|(id, &rect)| {
            let ports = [
                Port::input(0, "a", 0.25, ()),
                Port::input(1, "b", 0.75, ()),
                Port::output(2, "out", 0.5, ()),
            ];
            Block::new(id, "block", rect, Orientation::Right, ports)
        })
    }

    fn wires(&self) -> impl Iterator<Item = WireOf<'_, Self>> {
        self.wires
            .iter()
            .enumerate()
            .map(|(id, &(from, to, port))| {
                let (source, target) = (Endpoint::new(from, 2), Endpoint::new(to, port));
                Wire::new(id, source, target, Route::Automatic)
            })
    }

    fn can_connect(
        &self,
        _: PortRefOf<'_, Self>,
        _: PortRefOf<'_, Self>,
        _: Option<&usize>,
    ) -> CanConnect {
        CanConnect::Yes
    }
}

/// Prints the median and the largest time of `runs` calls.
fn time(name: &str, runs: usize, mut run: impl FnMut()) {
    let mut times: Vec<f64> = (0..runs)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    times.sort_by(f64::total_cmp);
    let (median, max) = (times[runs / 2], times[runs - 1]);
    println!("{name:<24} median {median:7.3} ms   max {max:7.3} ms");
}

fn main() {
    let (simple, maze) = (SimpleRouter::default(), MazeRouter::default());
    let routers: [(_, &dyn Router); 2] = [("SimpleRouter", &simple), ("MazeRouter", &maze)];
    for (name, router) in routers {
        println!("{name}, blocks with room for wires:");
        measure(Model::new(Vec2::new(180.0, 110.0)), router);
        println!("{name}, blocks too close for many wires:");
        measure(Model::new(Vec2::new(110.0, 80.0)), router);
    }
}

fn measure(mut model: Model, router: &dyn Router) {
    let mut routes = Routes::new();

    time("scene", 200, || {
        black_box(Scene::new(&model));
    });
    let scene = Scene::new(&model);
    time("full routing", 200, || {
        routes.clear();
        assert_eq!(routes.update(&scene, router), WIRES);
    });
    time("unchanged frame", 200, || {
        assert_eq!(routes.update(&scene, router), 0);
    });
    time("junctions", 200, || {
        black_box(Trunks::new(&scene, &routes));
    });
    let overlaps = overlaps(&routes);
    let crossed = |rect: &Rect| {
        let inside = |(a, b): (Point, Point)| Rect::from_corners(a, b).overlaps(rect);
        routes
            .iter()
            .filter(|(_, p)| p.segments().any(inside))
            .count()
    };
    let crossings: usize = scene.blocks().iter().map(|b| crossed(&b.rect)).sum();

    let mut rerouted = 0;
    let steps = 200;
    // Includes listing the scene, as in a frame of the widget.
    time("drag step", steps, || {
        let rect = &mut model.rects[5 * COLUMNS + 1];
        *rect = Rect::from_min_size(rect.min() + Vec2::new(10.0, 0.0), rect.size());
        rerouted += routes.update_during_drag(&Scene::new(&model), router);
    });
    println!(
        "wires rerouted per drag step: {:.1} of {WIRES}",
        rerouted as f64 / steps as f64
    );
    println!("blocks crossed by wires: {crossings}");
    println!("pairs of wires on top of each other: {overlaps}");
}

/// Counts pairs of wires without a common port that share a section.
fn overlaps(routes: &Routes<usize>) -> usize {
    let paths: Vec<&Path> = routes.iter().map(|(_, path)| path).collect();
    let share = |a: &Path, b: &Path| {
        a.segments().any(|(p, q)| {
            let a = Rect::from_corners(p, q);
            b.segments().any(|(p, q)| {
                let b = Rect::from_corners(p, q);
                let width = a.max().x.min(b.max().x) - a.min().x.max(b.min().x);
                let height = a.max().y.min(b.max().y) - a.min().y.max(b.min().y);
                (width == 0.0 && height > 0.0) || (height == 0.0 && width > 0.0)
            })
        })
    };
    let pairs = paths.iter().enumerate();
    pairs
        .flat_map(|(i, a)| paths[..i].iter().map(move |b| (*a, *b)))
        .filter(|(a, b)| a.source() != b.source() && a.target() != b.target() && share(a, b))
        .count()
}
