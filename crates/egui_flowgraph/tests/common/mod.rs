//! Pointer input for the tests.

// Every test file compiles this module and uses a part of it.
#![allow(dead_code)]

pub mod row;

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
