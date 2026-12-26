//! Buttons for zoom and fit: their settings, their contents, the toolbar form
//! and the panel over the canvas.

use std::borrow::Cow;

use egui::emath::GuiRounding as _;
use egui::{
    Align, Atoms, Button, Frame, IntoAtoms, Label, Layout, PointerButton, Rect, Response, Sense,
    Shadow, TextStyle, TextWrapMode, Ui, UiBuilder, WidgetText, vec2,
};

use crate::geom::Corner;
use crate::{View, Viewport};

/// Factor of one click on a zoom button. Zooming out divides by it, so that one
/// step in each direction returns to the same zoom.
const ZOOM_STEP: f32 = 1.25;

/// Distance between the panel and the edges of the widget, in screen points.
const PANEL_MARGIN: f32 = 8.0;

/// Panel over the canvas with the view controls.
///
/// [`Flowgraph::view_panel`](crate::Flowgraph::view_panel) takes this value. The
/// application owns it, and stores it with the feature `serde` to offer it as a
/// preference. The default is a panel at the bottom right with all items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ViewPanel {
    /// The canvas has no panel.
    Hidden,
    /// The panel lies over the canvas. [`Viewport::Fit`] keeps the diagram clear
    /// of it.
    Shown {
        /// Corner of the widget where the panel is.
        corner: Corner,
        /// Contents of the panel. Without any item, no panel appears.
        items: ViewItems,
    },
}

impl Default for ViewPanel {
    fn default() -> Self {
        Self::Shown {
            corner: Corner::BottomRight,
            items: ViewItems::default(),
        }
    }
}

/// Selection of the view controls that appear. The default is all of them.
///
/// With the feature `serde`, fields that are missing in stored data take their
/// default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(default)
)]
pub struct ViewItems {
    /// Button that shows the whole diagram.
    pub fit: bool,
    /// Button that zooms out.
    pub zoom_out: bool,
    /// Button that zooms in.
    pub zoom_in: bool,
    /// Zoom level in percent.
    pub percentage: bool,
}

impl ViewItems {
    /// All items.
    pub const ALL: Self = Self {
        fit: true,
        zoom_out: true,
        zoom_in: true,
        percentage: true,
    };

    const fn is_empty(self) -> bool {
        !(self.fit || self.zoom_out || self.zoom_in || self.percentage)
    }
}

impl Default for ViewItems {
    fn default() -> Self {
        Self::ALL
    }
}

/// Contents of one button: what it shows, its tooltip and its accessible name.
///
/// ```
/// use egui_flowgraph::ViewButton;
///
/// // Text, here a translation.
/// let translated = ViewButton::new("Zooma in");
/// // A glyph of an icon font. The name stays readable for screen readers.
/// let icon = ViewButton::new("Zoom in").content("\u{2795}");
/// assert_eq!(icon.name, "Zoom in");
/// assert_eq!(icon.tooltip, "Zoom in");
/// # let _ = translated;
/// ```
#[derive(Debug, Clone)]
pub struct ViewButton<'a> {
    /// Text, images or both, as [`egui::Button::new`] takes them.
    ///
    /// The widget clones the value in every frame, so an
    /// [`AtomKind::Closure`](egui::AtomKind::Closure), which egui cannot clone,
    /// shows nothing.
    pub content: Atoms<'a>,
    /// Text that appears while the pointer rests on the button.
    pub tooltip: Cow<'a, str>,
    /// Name for screen readers and tests.
    pub name: Cow<'a, str>,
}

impl<'a> ViewButton<'a> {
    /// Creates a button with `name` as its content, tooltip and accessible name.
    pub fn new(name: impl Into<Cow<'a, str>>) -> Self {
        let name = name.into();
        Self {
            content: Atoms::new(name.as_ref().to_owned()),
            tooltip: name.clone(),
            name,
        }
    }

    /// Replaces the content by other text, an image, or a tuple of both.
    pub fn content(mut self, content: impl IntoAtoms<'a>) -> Self {
        self.content = content.into_atoms();
        self
    }

    /// Replaces the tooltip.
    pub fn tooltip(mut self, tooltip: impl Into<Cow<'a, str>>) -> Self {
        self.tooltip = tooltip.into();
        self
    }

    /// Shows the button and returns whether it was clicked.
    fn show(&self, ui: &mut Ui, enabled: bool) -> bool {
        let button = Button::new(self.content.clone()).wrap_mode(TextWrapMode::Extend);
        let response = ui.add_enabled(enabled, button);
        // The button takes its name from the content, which can be an icon.
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_label(self.name.as_ref());
        });
        // A button that got the keyboard focus with the Tab key keeps it when
        // clicked, and would take the keys away from the canvas.
        if response.clicked_by(PointerButton::Primary) {
            response.surrender_focus();
        }
        response
            .on_hover_text(self.tooltip.as_ref())
            .on_disabled_hover_text(self.tooltip.as_ref())
            .clicked()
    }
}

/// Contents of the three buttons.
///
/// The default is English text. An application replaces single buttons and keeps
/// the others:
///
/// ```
/// use egui_flowgraph::{ViewButton, ViewButtons};
///
/// let buttons = ViewButtons {
///     zoom_out: ViewButton::new("Zoom out").content("\u{2212}"),
///     zoom_in: ViewButton::new("Zoom in").content("+"),
///     ..Default::default()
/// };
/// # let _ = buttons;
/// ```
///
/// The contents are separate from the settings in [`ViewPanel`], because they
/// belong to the application and are not stored.
#[derive(Debug, Clone)]
pub struct ViewButtons<'a> {
    /// Button that shows the whole diagram.
    pub fit: ViewButton<'a>,
    /// Button that zooms out.
    pub zoom_out: ViewButton<'a>,
    /// Button that zooms in.
    pub zoom_in: ViewButton<'a>,
}

impl Default for ViewButtons<'_> {
    fn default() -> Self {
        Self {
            fit: ViewButton::new("Fit").tooltip("Show the whole diagram"),
            zoom_out: ViewButton::new("Zoom out").tooltip("Show the diagram smaller"),
            zoom_in: ViewButton::new("Zoom in").tooltip("Show the diagram larger"),
        }
    }
}

/// View controls for a toolbar of the application.
///
/// They are the same buttons as in the panel over the canvas, and follow the
/// layout of the [`Ui`]. The zoom buttons keep the middle of the view in place,
/// and are disabled at [`View::MIN_ZOOM`] and [`View::MAX_ZOOM`], and before the
/// widget has been shown for the first time.
///
/// ```
/// # use egui_flowgraph::egui;
/// use egui_flowgraph::{ViewControls, Viewport};
///
/// fn toolbar(ui: &mut egui::Ui, viewport: &mut Viewport) {
///     ui.horizontal(|ui| {
///         ViewControls::new(viewport).show(ui);
///     });
/// }
/// # egui::__run_test_ui(|ui| toolbar(ui, &mut Viewport::default()));
/// ```
///
/// `viewport` is [`FlowgraphState::viewport`](crate::FlowgraphState::viewport).
#[must_use = "the controls appear when `show` is called"]
pub struct ViewControls<'a> {
    viewport: &'a mut Viewport,
    items: ViewItems,
    buttons: Option<&'a ViewButtons<'a>>,
}

impl<'a> ViewControls<'a> {
    /// Creates the controls for the viewport of a widget.
    pub const fn new(viewport: &'a mut Viewport) -> Self {
        Self {
            viewport,
            items: ViewItems::ALL,
            buttons: None,
        }
    }

    /// Sets which controls appear. By default, all do.
    pub const fn items(mut self, items: ViewItems) -> Self {
        self.items = items;
        self
    }

    /// Replaces the contents of the buttons.
    pub const fn buttons(mut self, buttons: &'a ViewButtons<'a>) -> Self {
        self.buttons = Some(buttons);
        self
    }

    /// Adds the controls to `ui` and applies clicks to the viewport.
    pub fn show(self, ui: &mut Ui) {
        let buttons = or_default(self.buttons);
        if let Some(viewport) = show_items(ui, *self.viewport, self.items, &buttons) {
            *self.viewport = viewport;
            ui.ctx().request_repaint();
        }
    }
}

fn or_default<'a>(buttons: Option<&'a ViewButtons<'a>>) -> Cow<'a, ViewButtons<'a>> {
    buttons.map_or_else(|| Cow::Owned(ViewButtons::default()), Cow::Borrowed)
}

/// Shows the controls and returns the viewport that the user chose.
fn show_items(
    ui: &mut Ui,
    viewport: Viewport,
    items: ViewItems,
    buttons: &ViewButtons<'_>,
) -> Option<Viewport> {
    // The zoom is unknown until the widget has applied a fit.
    let view = match viewport {
        Viewport::View(view) => Some(view),
        Viewport::Fit => None,
    };
    let mut chosen = None;
    if items.fit && buttons.fit.show(ui, true) {
        chosen = Some(Viewport::Fit);
    }
    let zoomed = |view: View, factor| Viewport::View(view.zoomed(factor, view.center()));
    if items.zoom_out {
        let view = view.filter(|view| view.zoom() > View::MIN_ZOOM);
        if buttons.zoom_out.show(ui, view.is_some()) {
            chosen = view.map(|view| zoomed(view, 1.0 / ZOOM_STEP)).or(chosen);
        }
    }
    if items.zoom_in {
        let view = view.filter(|view| view.zoom() < View::MAX_ZOOM);
        if buttons.zoom_in.show(ui, view.is_some()) {
            chosen = view.map(|view| zoomed(view, ZOOM_STEP)).or(chosen);
        }
    }
    if items.percentage {
        percentage(ui, view);
    }
    chosen
}

fn percentage(ui: &mut Ui, view: Option<View>) {
    let text = |zoom: f32| format!("{:.0} %", zoom * 100.0);
    // Room for the longest text, so that the buttons stay under the pointer while
    // the zoom changes.
    let longest = WidgetText::from(text(View::MAX_ZOOM));
    let galley = longest.into_galley(
        ui,
        Some(TextWrapMode::Extend),
        f32::INFINITY,
        TextStyle::Body,
    );
    let size = vec2(galley.size().x.ceil(), ui.spacing().interact_size.y);
    match view {
        Some(view) => {
            let label = Label::new(text(view.zoom())).selectable(false).extend();
            ui.add_sized(size, label);
        }
        None => {
            ui.allocate_space(size);
        }
    }
}

/// Returns the id of the panel over the widget `canvas`.
fn panel_id(canvas: &Response) -> egui::Id {
    canvas.id.with("view panel")
}

/// Returns whether the pointer is over the panel. Known before the panel is
/// shown, because egui takes the rectangle from the previous frame.
pub(crate) fn pointer_on_panel(ui: &Ui, canvas: &Response) -> bool {
    ui.ctx()
        .read_response(panel_id(canvas))
        .is_some_and(|panel| panel.enabled() && panel.contains_pointer())
}

/// Panel that fits into the widget.
pub(crate) struct PlacedPanel {
    /// Rectangle on the screen.
    pub(crate) rect: Rect,
    /// Items for which the widget has room.
    items: ViewItems,
}

fn panel_frame(ui: &Ui) -> Frame {
    Frame::popup(ui.style())
        .inner_margin(4)
        .shadow(Shadow::NONE)
}

/// Returns the place of the panel over the canvas, or `None` if the panel is
/// hidden or the widget has no room for it.
///
/// The place does not depend on the view, because a fit depends on the place.
pub(crate) fn place_panel(
    ui: &mut Ui,
    canvas: &Response,
    panel: ViewPanel,
    buttons: Option<&ViewButtons<'_>>,
) -> Option<PlacedPanel> {
    let ViewPanel::Shown { corner, items } = panel else {
        return None;
    };
    let id = panel_id(canvas);
    let buttons = or_default(buttons);
    let margin = panel_frame(ui).total_margin().sum();
    let space = canvas.rect.shrink(PANEL_MARGIN);

    // The buttons matter more than the zoom level where space is short.
    let without_percentage = ViewItems {
        percentage: false,
        ..items
    };
    [items, without_percentage]
        .into_iter()
        .filter(|items| !items.is_empty())
        .find_map(|items| {
            let size = (measure(ui, id, space, items, &buttons) + margin).ceil();
            (size.x <= space.width() && size.y <= space.height()).then(|| PlacedPanel {
                rect: in_corner(space, size, corner).round_ui(),
                items,
            })
        })
}

/// Shows the panel over the canvas and applies clicks to the viewport.
///
/// Runs after everything else of the widget, because egui gives the pointer to
/// the widget that was added last.
pub(crate) fn show_panel(
    ui: &mut Ui,
    canvas: &Response,
    panel: &PlacedPanel,
    buttons: Option<&ViewButtons<'_>>,
    viewport: &mut Viewport,
) {
    let &PlacedPanel { rect, items } = panel;
    let id = panel_id(canvas);
    let frame = panel_frame(ui);
    let clip = ui.clip_rect().intersect(canvas.rect);
    // Takes the clicks and drags beside the buttons and on disabled buttons.
    // Not focusable, as the canvas.
    let background = ui.interact(rect.intersect(clip), id, Sense::CLICK | Sense::DRAG);
    if background.enabled() && background.contains_pointer() {
        // A scroll area around the widget stays in place, as it does over the
        // canvas.
        ui.input_mut(|i| i.smooth_scroll_delta = egui::Vec2::ZERO);
    }
    let content = rect - frame.total_margin();
    ui.painter_at(clip).add(frame.paint(content));
    let mut child =
        ui.new_child(panel_ui(id.with("content"), content).accessibility_parent(canvas.id));
    child.set_clip_rect(clip);
    if let Some(chosen) = show_items(&mut child, *viewport, items, &or_default(buttons)) {
        *viewport = chosen;
        ui.ctx().request_repaint();
    }
}

fn panel_ui(id: egui::Id, rect: Rect) -> UiBuilder {
    UiBuilder::new()
        .id_salt(egui::IdSalt::new(id.value()))
        .max_rect(rect)
        .layout(Layout::left_to_right(Align::Center))
}

/// Returns the size of the controls.
///
/// Lays them out invisibly, because the position in a corner depends on the size.
/// Invisible widgets take no input and are not in the accessibility tree.
fn measure(
    ui: &mut Ui,
    id: egui::Id,
    space: Rect,
    items: ViewItems,
    buttons: &ViewButtons<'_>,
) -> egui::Vec2 {
    let id = id.with(("measure", items.percentage));
    // Centred items take the height of the area, so it starts with the height of
    // one row and grows with larger contents.
    let row = Rect::from_min_size(space.min, vec2(space.width(), ui.spacing().interact_size.y));
    let mut child = ui.new_child(panel_ui(id, row).invisible());
    // `Viewport::Fit` takes the room of the longest zoom level.
    show_items(&mut child, Viewport::Fit, items, buttons);
    child.min_size()
}

fn in_corner(space: Rect, size: egui::Vec2, corner: Corner) -> Rect {
    use egui::Align2;
    let align = match corner {
        Corner::TopLeft => Align2::LEFT_TOP,
        Corner::TopRight => Align2::RIGHT_TOP,
        Corner::BottomLeft => Align2::LEFT_BOTTOM,
        Corner::BottomRight => Align2::RIGHT_BOTTOM,
    };
    align.align_size_within_rect(size, space)
}

#[cfg(all(test, feature = "serde"))]
mod tests {
    use super::*;

    #[test]
    fn settings_are_stored() {
        let settings = ViewPanel::Shown {
            corner: Corner::TopLeft,
            items: ViewItems {
                percentage: false,
                ..ViewItems::ALL
            },
        };
        let text = serde_json::to_string(&settings).unwrap();
        assert_eq!(
            text,
            concat!(
                r#"{"Shown":{"corner":"TopLeft","items":"#,
                r#"{"fit":true,"zoom_out":true,"zoom_in":true,"percentage":false}}}"#
            )
        );
        assert_eq!(serde_json::from_str::<ViewPanel>(&text).unwrap(), settings);
        let hidden = serde_json::to_string(&ViewPanel::Hidden).unwrap();
        assert_eq!(hidden, r#""Hidden""#);

        let items: ViewItems = serde_json::from_str(r#"{"fit":false}"#).unwrap();
        let expected = ViewItems {
            fit: false,
            ..ViewItems::ALL
        };
        assert_eq!(items, expected);
    }
}
