use eframe::egui::{
    self, Align2, Button, Color32, CornerRadius, Frame, Margin, Pos2, RichText, Stroke,
    TextureHandle, Vec2,
};

use crate::advisor::{SuggestedProcess, is_protected};
use crate::monitor::{HistoryBuffer, ProcessEntry, SystemSnapshot, format_bytes};
use crate::theme::{
    self, BG, BG_SUBTLE, HAIRLINE, IRA_LILAC, IRA_RED, IRA_VIOLET, IRA_VIOLET_HI, TEXT, TEXT_DIM,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Overview,
    Processes,
    Suggestions,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SortColumn {
    Cpu,
    Memory,
    Name,
    Pid,
}

#[derive(Clone)]
pub struct PendingKill {
    pub process: ProcessEntry,
    pub protected: bool,
    pub reason: Option<String>,
}

pub enum UiAction {
    Terminate { pid: u32, force: bool },
}

pub struct UiState {
    pub active_tab: ActiveTab,
    pub paused: bool,
    pub refresh_secs: u64,
    pub search_query: String,
    pub only_my_processes: bool,
    pub sort_col: SortColumn,
    pub sort_desc: bool,
    pub pending_kill: Option<PendingKill>,
    pub status_banner: Option<(bool, String)>,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            active_tab: ActiveTab::Overview,
            paused: false,
            refresh_secs: 1,
            search_query: String::new(),
            only_my_processes: true,
            sort_col: SortColumn::Memory,
            sort_desc: true,
            pending_kill: None,
            status_banner: None,
        }
    }
}

pub fn render(
    ctx: &egui::Context,
    logo: &TextureHandle,
    state: &mut UiState,
    snapshot: &SystemSnapshot,
    cpu_history: &HistoryBuffer,
    gpu_history: &HistoryBuffer,
    mem_history: &HistoryBuffer,
    suggestions: &[SuggestedProcess],
) -> Option<UiAction> {
    let mut action = None;

    egui::TopBottomPanel::top("instrument_bar")
        .frame(
            Frame::new()
                .fill(BG)
                .inner_margin(Margin::symmetric(24, 12)),
        )
        .show(ctx, |ui| {
            render_top_bar(ui, logo, state, snapshot.processes.len(), suggestions.len());
            ui.add_space(10.0);
            theme::draw_hairline_h(ui);
        });

    egui::CentralPanel::default()
        .frame(
            Frame::new()
                .fill(BG)
                .inner_margin(Margin::symmetric(24, 18)),
        )
        .show(ctx, |ui| {
            if let Some((ok, msg)) = state.status_banner.clone() {
                render_banner(ui, ok, &msg, &mut state.status_banner);
                ui.add_space(12.0);
            }

            match state.active_tab {
                ActiveTab::Overview => {
                    render_overview(ui, state, snapshot, cpu_history, gpu_history, mem_history)
                }
                ActiveTab::Processes => render_processes(ui, state, snapshot),
                ActiveTab::Suggestions => render_suggestions(ui, state, snapshot, suggestions),
            }
        });

    if let Some(pending) = state.pending_kill.clone() {
        render_kill_modal(ctx, &pending, &mut state.pending_kill, &mut action);
    }

    action
}

fn render_top_bar(
    ui: &mut egui::Ui,
    logo: &TextureHandle,
    state: &mut UiState,
    proc_count: usize,
    suggestion_count: usize,
) {
    ui.horizontal(|ui| {
        ui.image((logo.id(), Vec2::splat(32.0)));
        ui.add_space(4.0);
        ui.label(
            RichText::new("PERIRAMANCE")
                .size(16.0)
                .monospace()
                .strong()
                .color(TEXT),
        );

        ui.add_space(28.0);

        tab_link(ui, &mut state.active_tab, ActiveTab::Overview, "TELEMETRÍA", None);
        ui.add_space(14.0);
        tab_link(
            ui,
            &mut state.active_tab,
            ActiveTab::Processes,
            &format!("PROCESOS [{proc_count}]"),
            None,
        );
        ui.add_space(14.0);
        let sug_accent = if suggestion_count > 0 {
            Some(IRA_RED)
        } else {
            None
        };
        tab_link(
            ui,
            &mut state.active_tab,
            ActiveTab::Suggestions,
            &format!("SUGERIDOS [{suggestion_count}]"),
            sug_accent,
        );

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let pause_label = if state.paused { "REANUDAR" } else { "PAUSAR" };
            let pause_col = if state.paused { IRA_RED } else { TEXT_DIM };
            if ui
                .add(
                    Button::new(RichText::new(pause_label).size(13.5).monospace().color(pause_col))
                        .fill(Color32::TRANSPARENT),
                )
                .clicked()
            {
                state.paused = !state.paused;
            }

            ui.add_space(8.0);
            for &sec in &[5u64, 2, 1] {
                let active = state.refresh_secs == sec;
                let col = if active { IRA_VIOLET_HI } else { TEXT_DIM };
                if ui
                    .add(
                        Button::new(RichText::new(format!("{sec}S")).size(13.5).monospace().color(col))
                            .fill(Color32::TRANSPARENT),
                    )
                    .clicked()
                {
                    state.refresh_secs = sec;
                }
            }
        });
    });
}

fn tab_link(
    ui: &mut egui::Ui,
    active_tab: &mut ActiveTab,
    target: ActiveTab,
    label: &str,
    dot_accent: Option<Color32>,
) {
    let selected = *active_tab == target;
    let color = if selected { TEXT } else { TEXT_DIM };
    let resp = ui.add(
        Button::new(RichText::new(label).size(14.0).monospace().strong().color(color))
            .fill(Color32::TRANSPARENT),
    );
    if selected {
        let r = resp.rect;
        ui.painter().line_segment(
            [
                Pos2::new(r.left() + 4.0, r.bottom() + 2.0),
                Pos2::new(r.right() - 4.0, r.bottom() + 2.0),
            ],
            Stroke::new(2.0_f32, IRA_VIOLET),
        );
    } else if let Some(accent) = dot_accent {
        let r = resp.rect;
        ui.painter()
            .circle_filled(Pos2::new(r.right() + 2.0, r.top() + 5.0), 2.5, accent);
    }
    if resp.clicked() {
        *active_tab = target;
    }
}

fn render_banner(
    ui: &mut egui::Ui,
    ok: bool,
    msg: &str,
    banner: &mut Option<(bool, String)>,
) {
    let accent = if ok { IRA_VIOLET_HI } else { IRA_RED };
    ui.horizontal(|ui| {
        ui.label(RichText::new(if ok { "OK" } else { "ERR" }).monospace().strong().color(accent));
        ui.label(RichText::new(msg).color(TEXT));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("×").clicked() {
                *banner = None;
            }
        });
    });
    theme::draw_hairline_h(ui);
}

fn render_overview(
    ui: &mut egui::Ui,
    state: &mut UiState,
    snapshot: &SystemSnapshot,
    cpu_history: &HistoryBuffer,
    gpu_history: &HistoryBuffer,
    mem_history: &HistoryBuffer,
) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        // 1. Editorial Hero Metrics Row (4 flat zones: CPU, GPU, RAM, Storage)
        ui.columns(4, |cols| {
            // CPU Zone
            cols[0].vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("CPU").size(13.5).monospace().color(TEXT_DIM));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("LOAD {:.2}", snapshot.load_avg.0))
                                .size(13.0)
                                .monospace()
                                .color(TEXT_DIM),
                        );
                    });
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{:04.1}", snapshot.global_cpu))
                            .size(44.0)
                            .monospace()
                            .strong()
                            .color(TEXT),
                    );
                    ui.label(
                        RichText::new("%")
                            .size(18.0)
                            .monospace()
                            .color(IRA_VIOLET_HI),
                    );
                });
                ui.add_space(8.0);
                theme::draw_core_vu_meter(ui, &snapshot.per_core_cpu);
            });

            // GPU Zone
            cols[1].vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("GPU").size(13.5).monospace().color(TEXT_DIM));
                    if let Some(gpu) = &snapshot.gpu
                        && let Some(temp) = gpu.temp_celsius
                    {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{temp:.0}°C"))
                                    .size(13.0)
                                    .monospace()
                                    .color(if temp >= 80.0 { IRA_RED } else { TEXT_DIM }),
                            );
                        });
                    }
                });
                ui.add_space(4.0);
                if let Some(gpu) = &snapshot.gpu {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{:04.1}", gpu.usage_percent))
                                .size(44.0)
                                .monospace()
                                .strong()
                                .color(TEXT),
                        );
                        ui.label(RichText::new("%").size(18.0).monospace().color(IRA_RED));
                    });
                    ui.add_space(8.0);
                    if gpu.vram_total_bytes > 0 {
                        theme::draw_thin_bar(ui, gpu.vram_percent(), ui.available_width(), IRA_RED);
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "VRAM {} / {}",
                                format_bytes(gpu.vram_used_bytes),
                                format_bytes(gpu.vram_total_bytes)
                            ))
                            .size(13.0)
                            .monospace()
                            .color(TEXT_DIM),
                        );
                    } else {
                        theme::draw_thin_bar(ui, gpu.usage_percent, ui.available_width(), IRA_RED);
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Memoria compartida")
                                .size(13.0)
                                .monospace()
                                .color(TEXT_DIM),
                        );
                    }
                    ui.label(
                        RichText::new(&gpu.name)
                            .size(12.5)
                            .monospace()
                            .color(TEXT_DIM),
                    );
                } else {
                    ui.label(RichText::new("N/A").size(44.0).monospace().color(TEXT_DIM));
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Sin telemetría GPU")
                            .size(13.0)
                            .monospace()
                            .color(TEXT_DIM),
                    );
                }
            });

            // Memory Zone
            cols[2].vertical(|ui| {
                let mem_pct = snapshot.memory_percent();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("MEMORIA").size(13.5).monospace().color(TEXT_DIM));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("SWAP {:.0}%", snapshot.swap_percent()))
                                .size(13.0)
                                .monospace()
                                .color(TEXT_DIM),
                        );
                    });
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{:04.1}", mem_pct))
                            .size(44.0)
                            .monospace()
                            .strong()
                            .color(TEXT),
                    );
                    ui.label(RichText::new("%").size(18.0).monospace().color(IRA_LILAC));
                });
                ui.add_space(8.0);
                theme::draw_thin_bar(ui, mem_pct, ui.available_width(), IRA_LILAC);
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "{} / {}",
                        format_bytes(snapshot.used_memory),
                        format_bytes(snapshot.total_memory)
                    ))
                    .size(13.0)
                    .monospace()
                    .color(TEXT_DIM),
                );
                ui.label(
                    RichText::new(format!(
                        "SWAP {} / {}",
                        format_bytes(snapshot.used_swap),
                        format_bytes(snapshot.total_swap)
                    ))
                    .size(12.5)
                    .monospace()
                    .color(TEXT_DIM),
                );
            });

            // Storage Zone
            cols[3].vertical(|ui| {
                let primary = snapshot
                    .disks
                    .iter()
                    .find(|d| d.mount_point == "/")
                    .or_else(|| snapshot.disks.first());

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("ALMACENAMIENTO")
                            .size(13.5)
                            .monospace()
                            .color(TEXT_DIM),
                    );
                    if let Some(d) = primary {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(&d.mount_point)
                                    .size(13.0)
                                    .monospace()
                                    .color(TEXT_DIM),
                            );
                        });
                    }
                });
                ui.add_space(4.0);
                if let Some(d) = primary {
                    let pct = d.usage_percent();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{:04.1}", pct))
                                .size(44.0)
                                .monospace()
                                .strong()
                                .color(TEXT),
                        );
                        ui.label(
                            RichText::new("%")
                                .size(18.0)
                                .monospace()
                                .color(theme::metric_color(pct)),
                        );
                    });
                } else {
                    ui.label(RichText::new("--").size(44.0).monospace().color(TEXT_DIM));
                }
                ui.add_space(8.0);
                for disk in snapshot.disks.iter().take(3) {
                    let pct = disk.usage_percent();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&disk.mount_point)
                                .size(13.5)
                                .monospace()
                                .color(TEXT),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{} libres", format_bytes(disk.free_bytes())))
                                    .size(13.0)
                                    .monospace()
                                    .color(TEXT_DIM),
                            );
                        });
                    });
                    theme::draw_thin_bar(ui, pct, ui.available_width(), theme::metric_color(pct));
                    ui.add_space(4.0);
                }
            });
        });

        ui.add_space(18.0);
        theme::draw_hairline_h(ui);
        ui.add_space(14.0);

        // 2. 3-Trace Oscilloscope (CPU, GPU, RAM)
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("TRAZA EN VIVO · 60S")
                    .size(13.5)
                    .monospace()
                    .color(TEXT_DIM),
            );
            ui.add_space(16.0);
            ui.label(RichText::new("— CPU").size(13.5).monospace().color(IRA_VIOLET_HI));
            if snapshot.gpu.is_some() {
                ui.add_space(8.0);
                ui.label(RichText::new("— GPU").size(13.5).monospace().color(IRA_RED));
            }
            ui.add_space(8.0);
            ui.label(RichText::new("— RAM").size(13.5).monospace().color(IRA_LILAC));
        });
        ui.add_space(6.0);
        theme::draw_oscilloscope(
            ui,
            cpu_history,
            gpu_history,
            mem_history,
            snapshot.gpu.is_some(),
        );

        ui.add_space(18.0);
        theme::draw_hairline_h(ui);
        ui.add_space(14.0);

        // 3. Top 5 Heaviest Processes (instant triage on overview)
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("MAYOR CONSUMO AHORA")
                    .size(13.5)
                    .monospace()
                    .color(TEXT_DIM),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        Button::new(
                            RichText::new("VER TODOS →")
                                .size(13.5)
                                .monospace()
                                .color(IRA_VIOLET_HI),
                        )
                        .fill(Color32::TRANSPARENT),
                    )
                    .clicked()
                {
                    state.active_tab = ActiveTab::Processes;
                }
            });
        });
        ui.add_space(6.0);

        let mut top: Vec<&ProcessEntry> = snapshot.processes.iter().collect();
        top.sort_by(|a, b| b.memory_bytes.cmp(&a.memory_bytes));

        egui::Grid::new("overview_top_procs")
            .num_columns(5)
            .spacing([24.0, 7.0])
            .show(ui, |ui| {
                for proc in top.into_iter().take(6) {
                    let protected = is_protected(proc, snapshot.self_pid);
                    ui.label(RichText::new(format!("{:>6}", proc.pid)).monospace().small().color(TEXT_DIM));
                    ui.label(RichText::new(&proc.name).color(TEXT));
                    ui.label(
                        RichText::new(format!("{:5.1}% CPU", proc.cpu_usage))
                            .monospace()
                            .small()
                            .color(theme::metric_color(proc.cpu_usage)),
                    );
                    ui.label(
                        RichText::new(format_bytes(proc.memory_bytes))
                            .monospace()
                            .small()
                            .color(IRA_LILAC),
                    );
                    if !protected
                        && ui
                            .add(
                                Button::new(RichText::new("CERRAR").size(13.0).monospace().color(IRA_RED))
                                    .fill(Color32::TRANSPARENT),
                            )
                            .clicked()
                    {
                        state.pending_kill = Some(PendingKill {
                            process: proc.clone(),
                            protected,
                            reason: None,
                        });
                    } else if protected {
                        ui.label(RichText::new("SYS").size(12.5).monospace().color(TEXT_DIM));
                    }
                    ui.end_row();
                }
            });
    });
}

fn render_processes(ui: &mut egui::Ui, state: &mut UiState, snapshot: &SystemSnapshot) {
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.search_query)
                .desired_width(240.0)
                .hint_text("Filtrar nombre o PID..."),
        );
        ui.add_space(10.0);
        ui.checkbox(&mut state.only_my_processes, "Solo mis procesos");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            sort_link(ui, state, SortColumn::Pid, "PID");
            sort_link(ui, state, SortColumn::Name, "NOMBRE");
            sort_link(ui, state, SortColumn::Cpu, "CPU");
            sort_link(ui, state, SortColumn::Memory, "RAM");
        });
    });

    ui.add_space(10.0);
    theme::draw_hairline_h(ui);
    ui.add_space(8.0);

    let query = state.search_query.trim().to_ascii_lowercase();
    let mut rows: Vec<&ProcessEntry> = snapshot
        .processes
        .iter()
        .filter(|p| {
            if state.only_my_processes
                && let (Some(cur), Some(uid)) = (snapshot.current_uid, p.uid)
                && cur != uid
            {
                return false;
            }
            if query.is_empty() {
                return true;
            }
            p.name.to_ascii_lowercase().contains(&query) || p.pid.to_string().contains(&query)
        })
        .collect();

    rows.sort_by(|a, b| {
        let ord = match state.sort_col {
            SortColumn::Cpu => a
                .cpu_usage
                .partial_cmp(&b.cpu_usage)
                .unwrap_or(std::cmp::Ordering::Equal),
            SortColumn::Memory => a.memory_bytes.cmp(&b.memory_bytes),
            SortColumn::Name => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
            SortColumn::Pid => a.pid.cmp(&b.pid),
        };
        if state.sort_desc { ord.reverse() } else { ord }
    });

    egui::ScrollArea::vertical().show(ui, |ui| {
        egui::Grid::new("processes_table")
            .num_columns(6)
            .spacing([24.0, 8.0])
            .show(ui, |ui| {
                ui.label(RichText::new("PID").size(13.0).monospace().color(TEXT_DIM));
                ui.label(RichText::new("PROCESO").size(13.0).monospace().color(TEXT_DIM));
                ui.label(RichText::new("CPU").size(13.0).monospace().color(TEXT_DIM));
                ui.label(RichText::new("RAM").size(13.0).monospace().color(TEXT_DIM));
                ui.label(RichText::new("ESTADO").size(13.0).monospace().color(TEXT_DIM));
                ui.label("");
                ui.end_row();

                for proc in rows.into_iter().take(250) {
                    let protected = is_protected(proc, snapshot.self_pid);
                    ui.label(RichText::new(proc.pid.to_string()).monospace().small().color(TEXT_DIM));
                    ui.label(RichText::new(&proc.name).color(TEXT));
                    ui.label(
                        RichText::new(format!("{:5.1}%", proc.cpu_usage))
                            .monospace()
                            .small()
                            .color(theme::metric_color(proc.cpu_usage)),
                    );
                    ui.label(
                        RichText::new(format_bytes(proc.memory_bytes))
                            .monospace()
                            .small()
                            .color(TEXT),
                    );
                    ui.label(RichText::new(&proc.status_label).small().color(TEXT_DIM));

                    let (label, col) = if protected {
                        ("SISTEMA", TEXT_DIM)
                    } else {
                        ("CERRAR", IRA_RED)
                    };
                    if ui
                        .add(
                            Button::new(RichText::new(label).size(13.0).monospace().color(col))
                                .fill(Color32::TRANSPARENT),
                        )
                        .clicked()
                    {
                        state.pending_kill = Some(PendingKill {
                            process: proc.clone(),
                            protected,
                            reason: None,
                        });
                    }
                    ui.end_row();
                }
            });
    });
}

fn render_suggestions(
    ui: &mut egui::Ui,
    state: &mut UiState,
    snapshot: &SystemSnapshot,
    suggestions: &[SuggestedProcess],
) {
    let total_reclaimable: u64 = suggestions.iter().map(|s| s.process.memory_bytes).sum();

    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                RichText::new("RAM RECUPERABLE ESTIMADA")
                    .size(13.5)
                    .monospace()
                    .color(TEXT_DIM),
            );
            ui.label(
                RichText::new(format_bytes(total_reclaimable))
                    .size(38.0)
                    .monospace()
                    .strong()
                    .color(if total_reclaimable > 0 { IRA_VIOLET_HI } else { TEXT_DIM }),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::BOTTOM), |ui| {
            ui.label(
                RichText::new("Kernel, root y entorno gráfico excluidos automáticamente.")
                    .small()
                    .color(TEXT_DIM),
            );
        });
    });

    ui.add_space(12.0);
    theme::draw_hairline_h(ui);
    ui.add_space(10.0);

    if suggestions.is_empty() {
        ui.label(
            RichText::new("SIN PROCESOS DE ALTO CONSUMO DETECTADOS.")
                .monospace()
                .small()
                .color(TEXT_DIM),
        );
        return;
    }

    egui::ScrollArea::vertical().show(ui, |ui| {
        for item in suggestions {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&item.process.name).size(16.0).strong().color(TEXT));
                        ui.label(
                            RichText::new(format!("PID {}", item.process.pid))
                                .monospace()
                                .small()
                                .color(TEXT_DIM),
                        );
                    });
                    ui.label(RichText::new(&item.reason).small().color(IRA_LILAC));
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            Button::new(
                                RichText::new("CERRAR")
                                    .size(13.5)
                                    .monospace()
                                    .strong()
                                    .color(IRA_RED),
                            )
                            .fill(Color32::TRANSPARENT),
                        )
                        .clicked()
                    {
                        state.pending_kill = Some(PendingKill {
                            process: item.process.clone(),
                            protected: is_protected(&item.process, snapshot.self_pid),
                            reason: Some(item.reason.clone()),
                        });
                    }
                    ui.add_space(18.0);
                    ui.label(
                        RichText::new(format!(
                            "{:5.1}% CPU   {}",
                            item.process.cpu_usage,
                            format_bytes(item.process.memory_bytes)
                        ))
                        .monospace()
                        .small()
                        .color(TEXT_DIM),
                    );
                });
            });
            ui.add_space(8.0);
            theme::draw_hairline_h(ui);
            ui.add_space(8.0);
        }
    });
}

fn render_kill_modal(
    ctx: &egui::Context,
    pending: &PendingKill,
    slot: &mut Option<PendingKill>,
    action: &mut Option<UiAction>,
) {
    egui::Window::new("CONFIRMAR CIERRE")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(
            Frame::new()
                .fill(BG_SUBTLE)
                .corner_radius(CornerRadius::same(2))
                .stroke(Stroke::new(1.0_f32, HAIRLINE))
                .inner_margin(Margin::same(20)),
        )
        .show(ctx, |ui| {
            ui.label(
                RichText::new(format!("{}  [PID {}]", pending.process.name, pending.process.pid))
                    .size(15.0)
                    .monospace()
                    .strong()
                    .color(TEXT),
            );
            ui.label(
                RichText::new(format!(
                    "CPU {:.1}%  ·  RAM {}",
                    pending.process.cpu_usage,
                    format_bytes(pending.process.memory_bytes)
                ))
                .monospace()
                .small()
                .color(TEXT_DIM),
            );

            if let Some(reason) = &pending.reason {
                ui.add_space(4.0);
                ui.label(RichText::new(reason).small().color(IRA_LILAC));
            }

            if pending.protected {
                ui.add_space(8.0);
                ui.label(
                    RichText::new("⚠ PROCESO CRÍTICO DEL SISTEMA — PUEDE INESTABILIZAR TU SESIÓN.")
                        .size(13.0)
                        .monospace()
                        .strong()
                        .color(IRA_RED),
                );
            }

            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        Button::new(RichText::new("CANCELAR").size(13.0).monospace().color(TEXT_DIM))
                            .fill(Color32::TRANSPARENT),
                    )
                    .clicked()
                {
                    *slot = None;
                }
                ui.add_space(8.0);
                if ui
                    .add(
                        Button::new(
                            RichText::new("CERRAR (SIGTERM)")
                                .size(13.0)
                                .monospace()
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(IRA_VIOLET),
                    )
                    .clicked()
                {
                    *action = Some(UiAction::Terminate {
                        pid: pending.process.pid,
                        force: false,
                    });
                    *slot = None;
                }
                if ui
                    .add(
                        Button::new(
                            RichText::new("FORZAR (SIGKILL)")
                                .size(13.0)
                                .monospace()
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(IRA_RED),
                    )
                    .clicked()
                {
                    *action = Some(UiAction::Terminate {
                        pid: pending.process.pid,
                        force: true,
                    });
                    *slot = None;
                }
            });
        });
}

fn sort_link(ui: &mut egui::Ui, state: &mut UiState, col: SortColumn, label: &str) {
    let active = state.sort_col == col;
    let text = if active {
        format!("{label} {}", if state.sort_desc { "↓" } else { "↑" })
    } else {
        label.to_string()
    };
    let color = if active { IRA_VIOLET_HI } else { TEXT_DIM };
    if ui
        .add(
            Button::new(RichText::new(text).size(13.5).monospace().color(color))
                .fill(Color32::TRANSPARENT),
        )
        .clicked()
    {
        if active {
            state.sort_desc = !state.sort_desc;
        } else {
            state.sort_col = col;
            state.sort_desc = true;
        }
    }
}
