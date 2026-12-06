mod advisor;
mod monitor;
mod theme;
mod ui;

use std::time::{Duration, Instant};

use eframe::egui;

use advisor::{SuggestedProcess, suggest_closable};
use monitor::{SystemMonitor, SystemSnapshot};
use ui::{UiAction, UiState};

struct PeriramanceApp {
    logo: egui::TextureHandle,
    monitor: SystemMonitor,
    snapshot: SystemSnapshot,
    suggestions: Vec<SuggestedProcess>,
    ui_state: UiState,
    last_refresh: Instant,
}

impl PeriramanceApp {
    fn new(ctx: &egui::Context) -> Self {
        let logo = theme::load_logo_texture(ctx);
        let mut monitor = SystemMonitor::new();
        let snapshot = monitor.refresh();
        let suggestions = suggest_closable(&snapshot);

        Self {
            logo,
            monitor,
            snapshot,
            suggestions,
            ui_state: UiState::default(),
            last_refresh: Instant::now(),
        }
    }

    fn refresh_now(&mut self) {
        self.snapshot = self.monitor.refresh();
        self.suggestions = suggest_closable(&self.snapshot);
        self.last_refresh = Instant::now();
    }
}

impl eframe::App for PeriramanceApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let interval = Duration::from_secs(self.ui_state.refresh_secs);
        if !self.ui_state.paused && self.last_refresh.elapsed() >= interval {
            self.refresh_now();
        }

        if let Some(action) = ui::render(
            ctx,
            &self.logo,
            &mut self.ui_state,
            &self.snapshot,
            &self.monitor.cpu_history,
            &self.monitor.gpu_history,
            &self.monitor.mem_history,
            &self.suggestions,
        ) {
            match action {
                UiAction::Terminate { pid, force } => {
                    match self.monitor.terminate_process(pid, force) {
                        Ok(msg) => {
                            self.ui_state.status_banner = Some((true, msg));
                            self.refresh_now();
                        }
                        Err(err) => {
                            self.ui_state.status_banner = Some((false, err));
                        }
                    }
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
            .with_inner_size([1180.0, 740.0])
            .with_min_inner_size([860.0, 540.0])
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
