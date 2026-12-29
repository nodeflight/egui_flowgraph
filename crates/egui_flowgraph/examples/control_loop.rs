//! Control loop with a feedback path.
//!
//! ```sh
//! cargo run -p egui_flowgraph --example control_loop
//! ```
//!
//! | File | Contents |
//! | - | - |
//! | `control_loop/model.rs` | The model of the application and its `Diagram` implementation |
//! | `control_loop/symbols.rs` | Block symbols, wire styles and the delay badge |
//! | `control_loop/app.rs` | The window: widget, events, context menu |
//! | `control_loop/clipboard.rs` | Text format of copied blocks and wires |
//! | `control_loop/history.rs` | Undo and redo |

#[path = "control_loop/app.rs"]
mod app;

use eframe::egui;

struct Window(app::App);

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.ui(ui);
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([900.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Control loop",
        options,
        Box::new(|context| {
            app::install_fonts(&context.egui_ctx);
            let mut app = app::App::default();
            app.focusable = true;
            Ok(Box::new(Window(app)))
        }),
    )
}
