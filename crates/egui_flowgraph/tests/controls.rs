//! View controls: the panel over the canvas, the toolbar form, and buttons of
//! the application.

mod common;

use egui_flowgraph::egui::accesskit::Role;
use egui_flowgraph::egui::{
    Event as Input, Image, Key, Modifiers, PointerButton, Pos2, Rect, TextureId, Vec2, vec2,
};
use egui_flowgraph::geom::{Corner, Point};
use egui_flowgraph::*;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

use common::row::{Pane, Row, abc, assert_near, touchpad, wheel};
use common::{begin_drag, button, click, double_click, drag};

/// Shows the blocks A, B and C with the settings of the test.
fn configured(
    size: Vec2,
    configure: impl for<'a> Fn(Flowgraph<'a, Row>) -> Flowgraph<'a, Row> + 'static,
) -> Harness<'static, Pane> {
    let mut harness = Harness::builder()
        .with_size(vec2(640.0, 340.0))
        .build_ui_state(
            move |ui, pane: &mut Pane| pane.show_with(ui, |w| configure(w.size(size))),
            Pane::new(&["A", "B", "C"]),
        );
    harness.run();
    harness
}

fn with_panel(size: Vec2, panel: ViewPanel) -> Harness<'static, Pane> {
    configured(size, move |widget| widget.view_panel(panel))
}

fn press<S>(h: &mut Harness<'_, S>, name: &str) {
    h.get_by_role_and_label(Role::Button, name).click();
    h.run();
}

fn center<S>(h: &Harness<'_, S>, name: &str) -> Pos2 {
    h.get_by_label(name).rect().center()
}

fn is_disabled<S>(h: &Harness<'_, S>, name: &str) -> bool {
    h.get_by_label(name).accesskit_node().is_disabled()
}

/// Returns a point of the panel between two buttons.
fn between_buttons<S>(h: &Harness<'_, S>) -> Pos2 {
    let (left, right) = (h.get_by_label("Fit"), h.get_by_label("Zoom out"));
    left.rect().right_center() + (right.rect().left_center() - left.rect().right_center()) / 2.0
}

/// Moves the canvas so that block B lies below a point of the screen.
fn move_block_to(h: &mut Harness<'_, Pane>, position: Pos2) {
    let offset = position - h.state().screen(150.0, 20.0);
    let view = h.state().view().panned(offset);
    h.state_mut().state.viewport = Viewport::View(view);
    h.run();
    assert_near(h.state().screen(150.0, 20.0), position);
}

#[test]
fn panel_zooms_about_the_middle_and_fits() {
    let mut h = abc();
    let fitted = h.state().view();
    h.get_by_label("100 %");
    press(&mut h, "Zoom in");
    assert_eq!(h.state().view().zoom(), 1.25);
    assert_eq!(h.state().view().center(), fitted.center());
    h.get_by_label("125 %");
    press(&mut h, "Zoom out");
    press(&mut h, "Zoom out");
    assert_eq!(h.state().view().zoom(), 0.8);
    assert_eq!(h.state().view().center(), fitted.center());
    h.get_by_label("80 %");

    let far = View::new(Point::new(5000.0, 0.0), 3.0);
    h.state_mut().state.viewport = Viewport::View(far);
    h.run();
    press(&mut h, "Fit");
    assert_eq!(h.state().view(), fitted);
    assert!(h.state().events.is_empty());
}

#[test]
fn zoom_buttons_stop_at_the_limits() {
    let mut h = abc();
    let buttons = center(&h, "Zoom in");
    for (name, other, limit) in [
        ("Zoom in", "Zoom out", View::MAX_ZOOM),
        ("Zoom out", "Zoom in", View::MIN_ZOOM),
    ] {
        for _ in 0..30 {
            if is_disabled(&h, name) {
                break;
            }
            press(&mut h, name);
        }
        assert_eq!(h.state().view().zoom(), limit);
        assert!(is_disabled(&h, name));
        assert!(!is_disabled(&h, other));
        // A click on the disabled button does not reach the canvas.
        let at = center(&h, name);
        move_block_to(&mut h, at);
        click(&mut h, at);
        assert!(h.state().events.is_empty());
        assert_eq!(h.state().view().zoom(), limit);
    }
    // The width of the zoom level does not move the buttons.
    assert_eq!(center(&h, "Zoom in"), buttons);
}

#[test]
fn panel_keeps_the_pointer_from_the_canvas() {
    let mut h = abc();
    let gap = between_buttons(&h);
    move_block_to(&mut h, gap);
    let before = h.state().view();

    h.hover_at(gap);
    h.run();
    assert_eq!(h.state().hovered, None);
    click(&mut h, gap);
    double_click(&mut h, gap);
    button(&mut h, gap, PointerButton::Secondary, true);
    button(&mut h, gap, PointerButton::Secondary, false);
    h.run();
    drag(&mut h, PointerButton::Primary, gap, vec2(-60.0, -90.0));
    drag(&mut h, PointerButton::Middle, gap, vec2(-60.0, -90.0));
    let on_button = center(&h, "Fit");
    drag(
        &mut h,
        PointerButton::Primary,
        on_button,
        vec2(-60.0, -90.0),
    );
    for at in [gap, on_button] {
        h.hover_at(at);
        h.run();
        touchpad(&mut h, vec2(10.0, 40.0), Modifiers::NONE);
        touchpad(&mut h, vec2(0.0, 40.0), Modifiers::COMMAND);
        wheel(&mut h, vec2(0.0, 1.0), Modifiers::NONE);
        h.event(Input::Zoom(1.5));
        h.run();
    }
    assert_eq!(h.state().view(), before);
    assert!(h.state().events.is_empty());
    assert!(h.state().state.selection.is_empty());

    // Beside the panel, the canvas gets the same input.
    let beside = h.state().screen(150.0, 2.0);
    click(&mut h, beside);
    assert_eq!(h.state().selected(), (vec!["B"], vec![]));
}

#[test]
fn drag_from_the_canvas_continues_below_the_panel() {
    let mut h = abc();
    let from = h.state().screen(150.0, 20.0);
    let to = center(&h, "Zoom in");
    begin_drag(&mut h, PointerButton::Primary, from, to - from);
    button(&mut h, to, PointerButton::Primary, false);
    h.run();
    let events = &h.state().events;
    assert!(
        matches!(events.as_slice(), [Event::Move { blocks, .. }] if *blocks == ["B"]),
        "{events:?}"
    );
    assert_eq!(h.state().view().zoom(), 1.0);

    let before = h.state().screen(0.0, 0.0);
    drag(&mut h, PointerButton::Middle, from, to - from);
    assert_near(h.state().screen(0.0, 0.0), before + (to - from));
}

#[test]
fn keys_work_after_a_click_on_the_panel() {
    let mut h = abc();
    h.state_mut().state.selection = Selection::new(["B"], []);
    press(&mut h, "Zoom in");
    // The pointer is still on the button.
    h.key_press(Key::R);
    h.run();
    assert_eq!(h.state().events, [Event::Rotate { blocks: vec!["B"] }]);

    // A button that has the focus loses it when the pointer clicks it.
    h.get_by_label("Zoom in").focus();
    h.run();
    assert!(h.get_by_label("Zoom in").is_focused());
    h.key_press(Key::F);
    h.run();
    assert_eq!(h.state().events.len(), 1);
    press(&mut h, "Zoom in");
    assert!(!h.get_by_label("Zoom in").is_focused());
    h.key_press(Key::Delete);
    h.run();
    assert_eq!(h.state().events.len(), 2);

    // Outside the widget, the keys have no effect.
    h.hover_at(Pos2::new(1.0, 1.0));
    h.run();
    h.key_press(Key::R);
    h.run();
    assert_eq!(h.state().events.len(), 2);
}

#[test]
fn paste_from_the_panel_goes_to_the_middle_of_the_view() {
    let mut h = abc();
    press(&mut h, "Zoom in");
    h.event(Input::Paste("text".to_owned()));
    h.run();
    let expected = Event::Paste {
        text: "text".to_owned(),
        position: h.state().view().center(),
    };
    assert_eq!(h.state().events, [expected]);
}

#[test]
fn focused_button_works_with_the_keyboard() {
    let mut h = abc();
    h.get_by_label("Zoom in").focus();
    h.run();
    for _ in 0..2 {
        h.key_press(Key::Enter);
        h.run();
    }
    assert_eq!(h.state().view().zoom(), 1.25 * 1.25);
    assert!(h.get_by_label("Zoom in").is_focused());
}

#[test]
fn panel_is_in_the_chosen_corner() {
    for corner in Corner::ALL {
        let items = ViewItems::default();
        let mut h = with_panel(vec2(500.0, 300.0), ViewPanel::Shown { corner, items });
        let widget = h.get_by_role(Role::Canvas).rect();
        let is_left = matches!(corner, Corner::TopLeft | Corner::BottomLeft);
        let is_top = matches!(corner, Corner::TopLeft | Corner::TopRight);
        for name in ["Fit", "Zoom out", "Zoom in", "100 %"] {
            let rect = h.get_by_label(name).rect();
            assert!(widget.shrink(8.0).contains_rect(rect), "{corner:?} {name}");
            assert_eq!(rect.center().y < widget.center().y, is_top, "{corner:?}");
            assert_eq!(rect.center().x < widget.center().x, is_left, "{corner:?}");
        }
        press(&mut h, "Zoom in");
        assert_eq!(h.state().view().zoom(), 1.25);
    }
}

/// Returns the blocks and wires of a row on the screen.
fn row_rect(pane: &Pane) -> Rect {
    let end = Row::position(pane.row.names.len() - 1);
    Rect::from_min_max(pane.screen(0.0, 0.0), pane.screen(end.x + 60.0, 40.0))
}

fn panel_rect<S>(h: &Harness<'_, S>) -> Rect {
    let names = ["Fit", "Zoom out", "Zoom in"];
    let buttons = names.map(|name| h.get_by_label(name).rect());
    buttons.into_iter().reduce(Rect::union).unwrap().expand(5.0)
}

const EIGHT: [&str; 8] = ["A", "B", "C", "D", "E", "F", "G", "H"];

/// Fits a row beside a panel, and returns the zoom and the position of the row.
///
/// Checks that every fit gives the same view, beginning with the first frame.
fn fit_beside_panel(
    names: &[&'static str],
    size: Vec2,
    panel: ViewPanel,
    buttons: &'static ViewButtons<'static>,
) -> (f32, Rect) {
    let mut h = Harness::builder()
        .with_size(vec2(640.0, 340.0))
        .build_ui_state(
            move |ui, (pane, views): &mut (Pane, Vec<View>)| {
                pane.show_with(ui, |widget| {
                    widget.size(size).view_panel(panel).view_buttons(buttons)
                });
                views.push(pane.view());
            },
            (Pane::new(names), vec![]),
        );
    h.run();
    for zoom in [View::MAX_ZOOM, View::MIN_ZOOM] {
        h.state_mut().0.state.viewport = Viewport::View(View::new(Point::default(), zoom));
        h.run();
        h.state_mut().0.state.viewport = Viewport::Fit;
        h.run();
        let view = h.state().0.view();
        assert_eq!(h.state().1[0], view);
        assert_eq!(h.state().1.last(), Some(&view));
    }
    let row = row_rect(&h.state().0);
    assert!(h.get_by_role(Role::Canvas).rect().contains_rect(row));
    if panel != ViewPanel::Hidden {
        // Block names lie up to 20 points beside the blocks.
        assert!(!row.expand(20.0).intersects(panel_rect(&h)), "{panel:?}");
    }
    let origin = h.get_by_role(Role::Canvas).rect().min;
    (h.state().0.view().zoom(), row.translate(-origin.to_vec2()))
}

fn leaked(buttons: ViewButtons<'static>) -> &'static ViewButtons<'static> {
    Box::leak(Box::new(buttons))
}

#[test]
fn fit_keeps_the_diagram_clear_of_the_panel() {
    let buttons = leaked(ViewButtons::default());
    let abc = &["A", "B", "C"];
    for corner in Corner::ALL {
        let items = ViewItems::ALL;
        let panel = ViewPanel::Shown { corner, items };
        let is_left = matches!(corner, Corner::TopLeft | Corner::BottomLeft);
        let is_top = matches!(corner, Corner::TopLeft | Corner::TopRight);
        let fit =
            |names: &[&'static str], size, panel| fit_beside_panel(names, size, panel, buttons);

        // Tight in width: the row moves away and keeps its zoom.
        let size = vec2(500.0, 130.0);
        let (zoom, row) = fit(&EIGHT, size, panel);
        let (hidden_zoom, hidden_row) = fit(&EIGHT, size, ViewPanel::Hidden);
        assert_eq!(zoom, hidden_zoom);
        assert!((row.center().x - 250.0).abs() < 0.01);
        assert_eq!(row.center().y > hidden_row.center().y, is_top);

        // Tight in height: the row is beside the panel.
        let size = vec2(500.0, 105.0);
        let (zoom, row) = fit(abc, size, panel);
        assert_eq!(fit(abc, size, ViewPanel::Hidden).0, 1.0);
        assert!(zoom > 0.4 && zoom < 1.0, "{zoom}");
        assert!((row.center().y - 52.5).abs() < 0.01);
        assert_eq!(row.center().x > 250.0, is_left);

        // Clear of the panel in any case.
        let size = vec2(500.0, 300.0);
        assert_eq!(fit(abc, size, panel), fit(abc, size, ViewPanel::Hidden));
    }
}

#[test]
fn fit_takes_the_size_of_replaced_buttons() {
    let large = leaked(ViewButtons {
        zoom_in: ViewButton::new("Zoom in").content("Show\nthe\ndiagram\nlarger"),
        ..Default::default()
    });
    let default = leaked(ViewButtons::default());
    let fit = |buttons| {
        let size = vec2(500.0, 200.0);
        fit_beside_panel(&["A", "B", "C"], size, ViewPanel::default(), buttons)
    };
    let ((zoom, row), (default_zoom, default_row)) = (fit(large), fit(default));
    assert_eq!((zoom, default_zoom), (1.0, 1.0));
    assert!(row.center().y < default_row.center().y);
}

#[test]
fn fit_ignores_a_panel_without_room() {
    // The first widget has no panel, the second no room for a row beside it.
    for (size, is_shown) in [(vec2(120.0, 200.0), false), (vec2(270.0, 80.0), true)] {
        let shown = with_panel(size, ViewPanel::default());
        assert_eq!(shown.query_by_label("Fit").is_some(), is_shown);
        let hidden = with_panel(size, ViewPanel::Hidden);
        assert_eq!(shown.state().view(), hidden.state().view());
    }
}

#[test]
fn fit_button_keeps_the_focus() {
    let mut h = with_panel(vec2(500.0, 105.0), ViewPanel::default());
    let fitted = h.state().view();
    press(&mut h, "Zoom in");
    h.get_by_label("Fit").focus();
    h.run();
    h.key_press(Key::Enter);
    h.run();
    assert_eq!(h.state().view(), fitted);
    assert!(h.get_by_label("Fit").is_focused());
}

#[test]
fn settings_choose_the_items() {
    let names = ["Fit", "Zoom out", "Zoom in", "100 %"];
    let shown = |h: &Harness<'_, Pane>| names.map(|name| h.query_by_label(name).is_some());
    let size = vec2(500.0, 300.0);
    assert_eq!(shown(&with_panel(size, ViewPanel::Hidden)), [false; 4]);

    let none = ViewItems {
        fit: false,
        zoom_out: false,
        zoom_in: false,
        percentage: false,
    };
    let corner = Corner::BottomRight;
    for (items, expected) in [
        (none, [false; 4]),
        (ViewItems { fit: true, ..none }, [true, false, false, false]),
        (
            ViewItems {
                percentage: true,
                ..none
            },
            [false, false, false, true],
        ),
        (
            ViewItems {
                zoom_out: false,
                ..ViewItems::ALL
            },
            [true, false, true, true],
        ),
    ] {
        let h = with_panel(size, ViewPanel::Shown { corner, items });
        assert_eq!(shown(&h), expected, "{items:?}");
    }
    // The hidden panel leaves the canvas free.
    let mut h = with_panel(size, ViewPanel::Hidden);
    let at = h.get_by_role(Role::Canvas).rect().max - vec2(30.0, 20.0);
    move_block_to(&mut h, at);
    click(&mut h, at);
    assert_eq!(h.state().selected(), (vec!["B"], vec![]));
}

#[test]
fn small_widgets_drop_the_zoom_level_and_then_the_panel() {
    let mut last = 4;
    for width in (0_u16..=300).rev().step_by(10) {
        let h = with_panel(vec2(f32::from(width), 100.0), ViewPanel::default());
        let widget = h.get_by_role(Role::Canvas).rect();
        let names = ["Fit", "Zoom out", "Zoom in", "100 %"];
        let rects = names.map(|name| h.query_by_label(name).map(|node| node.rect()));
        for rect in rects.iter().flatten() {
            assert!(widget.contains_rect(*rect), "{width}");
            let panel = h.state().view_panel.expect("panel has a place");
            assert!(panel.contains_rect(*rect), "{width}");
        }
        let count = rects.iter().flatten().count();
        assert!(count <= last && [0, 3, 4].contains(&count), "{width}");
        assert_eq!(h.state().view_panel.is_some(), count > 0, "{width}");
        last = count;
    }
    assert_eq!(last, 0);
    let h = with_panel(vec2(300.0, 30.0), ViewPanel::default());
    assert!(h.query_by_label("Fit").is_none());
}

/// Contents with a translation, an image and a default.
fn replaced() -> ViewButtons<'static> {
    let image = Image::from_texture((TextureId::default(), vec2(16.0, 16.0)));
    ViewButtons {
        fit: ViewButton::new("Passa in"),
        zoom_in: ViewButton::new("Zoom in").content(image).tooltip("Larger"),
        ..Default::default()
    }
}

#[test]
fn replaced_contents_keep_a_name() {
    let default_width = abc().get_by_label("Zoom in").rect().width();
    let mut h = Harness::builder().build_ui_state(
        |ui, pane: &mut Pane| {
            Flowgraph::new(&pane.row, &mut pane.state)
                .view_buttons(&replaced())
                .show(ui);
        },
        Pane::new(&["A"]),
    );
    h.run();
    assert!(h.query_by_label("Fit").is_none());
    h.get_by_label("Zoom out");
    let icon = h.get_by_role_and_label(Role::Button, "Zoom in");
    assert!(icon.rect().width() < default_width);
    press(&mut h, "Zoom in");
    assert_eq!(h.state().view().zoom(), 1.25);
    press(&mut h, "Passa in");
    assert_eq!(h.state().view().zoom(), 1.0);
}

#[test]
fn every_button_has_a_tooltip() {
    let mut h = abc();
    for (name, tooltip) in [
        ("Fit", "Show the whole diagram"),
        ("Zoom out", "Show the diagram smaller"),
        ("Zoom in", "Show the diagram larger"),
    ] {
        for zoom in [1.0, View::MIN_ZOOM, View::MAX_ZOOM] {
            let view = View::new(Point::default(), zoom);
            h.state_mut().state.viewport = Viewport::View(view);
            h.hover_at(Pos2::ZERO);
            h.run_steps(4);
            assert!(h.query_by_label(tooltip).is_none());
            let at = center(&h, name);
            h.hover_at(at);
            h.run_steps(8);
            assert!(h.query_by_label(tooltip).is_some(), "{name} {zoom}");
        }
    }
}

#[test]
fn toolbar_has_the_same_buttons() {
    let mut h = Harness::builder()
        .with_size(vec2(600.0, 300.0))
        .build_ui_state(
            |ui, pane: &mut Pane| {
                ui.horizontal(|ui| {
                    ViewControls::new(&mut pane.state.viewport)
                        .buttons(&replaced())
                        .show(ui);
                });
                pane.show_with(ui, |widget| widget.view_panel(ViewPanel::Hidden));
            },
            Pane::new(&["A", "B", "C"]),
        );
    h.run();
    let fitted = h.state().view();
    let canvas = h.get_by_role(Role::Canvas).rect();
    assert!(center(&h, "Zoom in").y < canvas.top());
    press(&mut h, "Zoom in");
    assert_eq!(h.state().view().zoom(), 1.25);
    assert_eq!(h.state().view().center(), fitted.center());
    h.get_by_label("125 %");
    press(&mut h, "Zoom out");
    assert_eq!(h.state().view().zoom(), 1.0);
    h.state_mut().state.viewport = Viewport::View(View::new(Point::default(), View::MAX_ZOOM));
    h.run();
    assert!(is_disabled(&h, "Zoom in"));
    press(&mut h, "Passa in");
    assert_eq!(h.state().view(), fitted);
}

#[test]
fn toolbar_without_a_shown_widget_only_fits() {
    let mut h = Harness::new_ui_state(
        |ui, viewport: &mut Viewport| {
            let items = ViewItems {
                zoom_out: false,
                ..ViewItems::ALL
            };
            ViewControls::new(viewport).items(items).show(ui);
        },
        Viewport::Fit,
    );
    h.run();
    assert!(is_disabled(&h, "Zoom in"));
    assert!(!is_disabled(&h, "Fit"));
    assert!(h.query_by_label("Zoom out").is_none());
    assert!(h.query_by_label("100 %").is_none());
}

#[test]
fn application_sets_the_viewport_with_its_own_buttons() {
    let mut h = Harness::builder()
        .with_size(vec2(600.0, 300.0))
        .build_ui_state(
            |ui, pane: &mut Pane| {
                pane.show_with(ui, |widget| {
                    widget
                        .view_panel(ViewPanel::Hidden)
                        .size(vec2(500.0, 200.0))
                });
                if ui.button("Everything").clicked() {
                    pane.state.viewport = Viewport::Fit;
                }
                if ui.button("Double").clicked()
                    && let Viewport::View(view) = pane.state.viewport
                {
                    pane.state.viewport = Viewport::View(view.zoomed(2.0, view.center()));
                }
            },
            Pane::new(&["A", "B", "C"]),
        );
    h.run();
    let fitted = h.state().view();
    press(&mut h, "Double");
    assert_eq!(h.state().view(), View::new(fitted.center(), 2.0));
    press(&mut h, "Everything");
    assert_eq!(h.state().view(), fitted);
}

#[test]
fn panels_of_two_widgets_are_independent() {
    let mut h = Harness::builder()
        .with_size(vec2(800.0, 300.0))
        .build_ui_state(
            |ui, panes: &mut [Pane; 2]| {
                ui.columns(2, |columns| {
                    for (pane, ui) in panes.iter_mut().zip(columns) {
                        pane.show(ui);
                    }
                });
            },
            [Pane::new(&["A"]), Pane::new(&["B"])],
        );
    h.run();
    let mut buttons: Vec<Pos2> = h
        .get_all_by_label("Zoom in")
        .map(|node| node.rect().center())
        .collect();
    buttons.sort_by(|a, b| a.x.total_cmp(&b.x));
    let zooms = |h: &Harness<'_, [Pane; 2]>| [0, 1].map(|i| h.state()[i].view().zoom());
    click(&mut h, buttons[1]);
    assert_eq!(zooms(&h), [1.0, 1.25]);
    click(&mut h, buttons[0]);
    assert_eq!(zooms(&h), [1.25, 1.25]);
}

#[test]
fn scroll_area_stays_while_the_pointer_is_on_the_panel() {
    let mut h = Harness::builder()
        .with_size(vec2(500.0, 300.0))
        .build_ui_state(
            |ui, (pane, offset): &mut (Pane, f32)| {
                let output = egui::ScrollArea::vertical().show(ui, |ui| {
                    pane.show_with(ui, |widget| widget.size(vec2(450.0, 200.0)));
                    ui.add_space(1000.0);
                });
                *offset = output.state.clamped_offset().y;
            },
            (Pane::new(&["A"]), 0.0),
        );
    h.run();
    let at = center(&h, "Fit");
    h.hover_at(at);
    h.run();
    touchpad(&mut h, vec2(0.0, -50.0), Modifiers::NONE);
    assert_eq!(h.state().1, 0.0);
}

#[test]
fn disabled_widget_disables_the_panel() {
    let mut h = Harness::builder()
        .with_size(vec2(600.0, 300.0))
        .build_ui_state(
            |ui, pane: &mut Pane| {
                ui.disable();
                pane.show(ui);
            },
            Pane::new(&["A"]),
        );
    h.run();
    assert!(is_disabled(&h, "Zoom in"));
    let at = center(&h, "Zoom in");
    click(&mut h, at);
    assert_eq!(h.state().view().zoom(), 1.0);
}
