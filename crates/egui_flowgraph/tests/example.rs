//! Images of the example application, which also serve as screenshots.

#[path = "../examples/control_loop/app.rs"]
mod app;

use egui_flowgraph::Selection;
use egui_flowgraph::egui::{Theme, vec2};
use egui_flowgraph::geom::Orientation;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use app::App;

fn harness(theme: Theme) -> Harness<'static, App> {
    let mut harness = Harness::builder()
        .with_size(vec2(860.0, 400.0))
        .with_theme(theme)
        .with_pixels_per_point(2.0)
        .with_max_steps(12)
        .with_context_setup(app::install_fonts)
        .build_ui_state(|ui, app: &mut App| app.ui(ui), App::default());
    harness.run();
    harness
}

/// Selects the gain and the feedback wire and compares the image. Other
/// platforms rasterize edges differently, so only Linux compares.
fn snapshot(theme: Theme, name: &str) {
    let mut harness = harness(theme);
    harness.state_mut().state.selection = Selection::new([2], [7]);
    harness.run();
    if cfg!(target_os = "linux") {
        harness.snapshot(name);
    }
}

#[test]
fn control_loop_light() {
    snapshot(Theme::Light, "control_loop_light");
}

#[test]
fn control_loop_dark() {
    snapshot(Theme::Dark, "control_loop_dark");
}

#[test]
fn context_menu_changes_the_model() {
    let mut h = harness(Theme::Light);
    h.get_by_label("Sensor").click_secondary();
    h.run();
    h.get_by_label("Flip").click();
    h.run();
    let sensor = h.state().model.element(6).unwrap();
    assert_eq!(sensor.orientation, Orientation::Right);

    h.get_by_label("Sensor").click_secondary();
    h.run();
    h.get_by_label("Delete").click();
    h.run();
    assert!(h.state().model.element(6).is_none());
    assert_eq!(h.state().model.links.len(), 6);
    assert!(h.query_by_label("Sensor").is_none());
}
