#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod advisor;
mod devices;
mod monitor;
#[cfg(target_os = "windows")]
mod platform_win;
mod theme;
mod ui;

use std::time::Duration;

use eframe::egui;

use devices::DeviceManager;
use monitor::{SystemMonitor, SystemSnapshot};
use ui::{UiAction, UiState};

struct PeriramanceApp {
    logo: egui::TextureHandle,
    monitor: SystemMonitor,
    devices: DeviceManager,
    snapshot: SystemSnapshot,
    ui_state: UiState,
    last_refresh_secs: f64,
}

impl PeriramanceApp {
    fn new(ctx: &egui::Context) -> Self {
        let logo = theme::load_logo_texture(ctx);
        let mut monitor = SystemMonitor::new();
        let devices = DeviceManager::new();
        let snapshot = monitor.refresh();
        let now = ctx.input(|i| i.time);

        Self {
            logo,
            monitor,
            devices,
            snapshot,
            ui_state: UiState::default(),
            last_refresh_secs: now,
        }
    }

    fn refresh_now(&mut self, now: f64) {
        self.snapshot = self.monitor.refresh();
        self.last_refresh_secs = now;
    }
}

impl eframe::App for PeriramanceApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = ctx.input(|i| i.time);
        let interval = self.ui_state.refresh_secs as f64;
        if !self.ui_state.paused && (now - self.last_refresh_secs) >= interval {
            self.refresh_now(now);
        }

        if let Some(fb) = self.devices.take_feedback() {
            self.ui_state.status_banner = Some(fb);
        }

        let devices_snap = self.devices.snapshot();
        if let Some(action) = ui::render(
            ctx,
            &self.logo,
            &mut self.ui_state,
            &self.snapshot,
            &self.monitor,
            &devices_snap,
        ) {
            match action {
                UiAction::Terminate { pids, force } => {
                    match self.monitor.terminate_processes(&pids, force) {
                        Ok(msg) => {
                            self.ui_state.status_banner = Some((true, msg));
                            self.refresh_now(now);
                        }
                        Err(err) => {
                            self.ui_state.status_banner = Some((false, err));
                        }
                    }
                }
                UiAction::Device(dev_action) => {
                    self.devices.dispatch(dev_action);
                }
            }
        }

        if !self.ui_state.paused {
            let elapsed = (now - self.last_refresh_secs).max(0.0);
            let remaining = (interval - elapsed).max(0.1);
            ctx.request_repaint_after(Duration::from_secs_f64(remaining));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("periramance")
            .with_inner_size([1180.0, 740.0])
            .with_min_inner_size([560.0, 440.0])
            .with_title("Periramance — IRA System Monitor")
            .with_icon(theme::load_window_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "Periramance",
        options,
        Box::new(|cc| {
            theme::apply_ira_theme(&cc.egui_ctx);
            Ok(Box::new(PeriramanceApp::new(&cc.egui_ctx)))
        }),
    )
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast as _;

    let web_options = eframe::WebOptions::default();

    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window()
            .expect("No window")
            .document()
            .expect("No document");

        let canvas = document
            .get_element_by_id("periramance_canvas")
            .expect("Failed to find periramance_canvas")
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .expect("periramance_canvas is not a HtmlCanvasElement");

        let start_result = eframe::WebRunner::new()
            .start(
                canvas,
                web_options,
                Box::new(|cc| {
                    theme::apply_ira_theme(&cc.egui_ctx);
                    Ok(Box::new(PeriramanceApp::new(&cc.egui_ctx)))
                }),
            )
            .await;

        if let Some(loading) = document.get_element_by_id("loading_text") {
            match start_result {
                Ok(_) => loading.remove(),
                Err(e) => {
                    loading.set_inner_html(&format!(
                        "<p>Failed to start Periramance demo: {e:?}</p>"
                    ));
                }
            }
        }
    });
}
