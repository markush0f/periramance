mod advisor;
mod devices;
mod monitor;
mod theme;
mod ui;

use std::time::{Duration, Instant};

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
    last_refresh: Instant,
}

impl PeriramanceApp {
    fn new(ctx: &egui::Context) -> Self {
        let logo = theme::load_logo_texture(ctx);
        let mut monitor = SystemMonitor::new();
        let devices = DeviceManager::new();
        let snapshot = monitor.refresh();

        Self {
            logo,
            monitor,
            devices,
            snapshot,
            ui_state: UiState::default(),
            last_refresh: Instant::now(),
        }
    }

    fn refresh_now(&mut self) {
        self.snapshot = self.monitor.refresh();
        self.last_refresh = Instant::now();
    }
}

impl eframe::App for PeriramanceApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let interval = Duration::from_secs(self.ui_state.refresh_secs);
        if !self.ui_state.paused && self.last_refresh.elapsed() >= interval {
            self.refresh_now();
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
                            self.refresh_now();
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
            let remaining = interval.saturating_sub(self.last_refresh.elapsed());
            ctx.request_repaint_after(remaining.max(Duration::from_millis(100)));
        }
    }
}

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
