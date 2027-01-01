//! Pointer input and image comparison for the tests.

// Every test file compiles this module and uses a part of it.
#![allow(dead_code)]

pub mod row;

use std::path::Path;
use std::sync::{Mutex, PoisonError};

use egui_flowgraph::egui::{Event as Input, Modifiers, PointerButton, Pos2, Vec2};
use egui_kittest::Harness;

pub fn button<S>(h: &mut Harness<'_, S>, pos: Pos2, button: PointerButton, pressed: bool) {
    h.event(Input::PointerButton {
        pos,
        button,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

pub fn click<S>(h: &mut Harness<'_, S>, pos: Pos2) {
    h.hover_at(pos);
    button(h, pos, PointerButton::Primary, true);
    button(h, pos, PointerButton::Primary, false);
    h.run();
}

pub fn double_click<S>(h: &mut Harness<'_, S>, pos: Pos2) {
    // A step takes 0.25 s, longer than the limit between two clicks.
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 2.0);
    click(h, pos);
    click(h, pos);
}

/// Presses at `from` and moves by `by` without releasing.
pub fn begin_drag<S>(h: &mut Harness<'_, S>, which: PointerButton, from: Pos2, by: Vec2) {
    h.hover_at(from);
    h.step();
    button(h, from, which, true);
    for i in 1_u8..=5 {
        h.hover_at(from + by * (f32::from(i) / 5.0));
        h.step();
    }
}

pub fn drag<S>(h: &mut Harness<'_, S>, which: PointerButton, from: Pos2, by: Vec2) {
    begin_drag(h, which, from, by);
    button(h, from + by, which, false);
    h.run();
}

/// Held while a test draws. The first image of a test starts the graphics driver, and the
/// Vulkan driver 595.112.07 of NVIDIA can abort when several threads start it at once.
static DRAWING: Mutex<()> = Mutex::new(());

/// Compares the image. Other platforms rasterize edges differently, so only
/// Linux compares. The published package contains the tests without the images.
pub fn snapshot<S>(h: &mut Harness<'_, S>, name: &str) {
    let images = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots");
    if cfg!(target_os = "linux") && images.is_dir() {
        // A test whose image differs panics here, which does not concern the others.
        let _drawing = DRAWING.lock().unwrap_or_else(PoisonError::into_inner);
        h.snapshot(name);
    }
}
