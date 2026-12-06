use eframe::egui::{
    self, Align2, Color32, CornerRadius, Frame, Margin, Pos2, RichText, Stroke, Vec2,
};

use crate::advisor::{SuggestedProcess, is_protected};
use crate::monitor::{HistoryBuffer, ProcessEntry, SystemSnapshot, format_bytes};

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
    state: &mut UiState,
    snapshot: &SystemSnapshot,
    cpu_history: &HistoryBuffer,
    mem_history: &HistoryBuffer,
    suggestions: &[SuggestedProcess],
) -> Option<UiAction> {
    let mut action = None;

    egui::TopBottomPanel::top("top_bar")
        .frame(
            Frame::new()
                .fill(Color32::from_rgb(20, 22, 28))
                .inner_margin(Margin::symmetric(14, 10)),
        )
        .show(ctx, |ui| {
            render_top_bar(ui, state, snapshot, suggestions.len());
        });

    egui::CentralPanel::default()
        .frame(
            Frame::new()
                .fill(Color32::from_rgb(15, 17, 22))
                .inner_margin(Margin::same(14)),
        )
        .show(ctx, |ui| {
            if let Some((ok, msg)) = state.status_banner.clone() {
                render_banner(ui, ok, &msg, &mut state.status_banner);
                ui.add_space(8.0);
            }

            match state.active_tab {
                ActiveTab::Overview => render_overview(ui, snapshot, cpu_history, mem_history),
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
    state: &mut UiState,
    snapshot: &SystemSnapshot,
    suggestion_count: usize,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Periramance")
                .size(18.0)
                .strong()
                .color(Color32::WHITE),
        );
        ui.separator();

        ui.selectable_value(&mut state.active_tab, ActiveTab::Overview, "Resumen");
        ui.selectable_value(
            &mut state.active_tab,
            ActiveTab::Processes,
            format!("Procesos ({})", snapshot.processes.len()),
        );
        let sug_label = if suggestion_count > 0 {
            RichText::new(format!("Sugeridos ({suggestion_count})"))
                .color(Color32::from_rgb(255, 185, 90))
        } else {
            RichText::new("Sugeridos (0)")
        };
        ui.selectable_value(&mut state.active_tab, ActiveTab::Suggestions, sug_label);

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let pause_label = if state.paused {
                "Reanudar"
            } else {
                "Pausar"
            };
            if ui.button(pause_label).clicked() {
                state.paused = !state.paused;
            }

            egui::ComboBox::from_id_salt("refresh_rate")
                .width(64.0)
                .selected_text(format!("{}s", state.refresh_secs))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut state.refresh_secs, 1, "1s");
                    ui.selectable_value(&mut state.refresh_secs, 2, "2s");
                    ui.selectable_value(&mut state.refresh_secs, 5, "5s");
                });

            ui.separator();
            let mem_pct = snapshot.memory_percent();
            ui.label(
                RichText::new(format!("RAM {:.0}%", mem_pct))
                    .color(usage_color(mem_pct))
                    .strong(),
            );
            ui.label(
                RichText::new(format!("CPU {:.0}%", snapshot.global_cpu))
                    .color(usage_color(snapshot.global_cpu))
                    .strong(),
            );
        });
    });
}

fn render_banner(
    ui: &mut egui::Ui,
    ok: bool,
    msg: &str,
    banner: &mut Option<(bool, String)>,
) {
    let bg = if ok {
        Color32::from_rgb(24, 62, 42)
    } else {
        Color32::from_rgb(82, 30, 30)
    };
    Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(msg).color(Color32::WHITE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("✕").clicked() {
                        *banner = None;
                    }
                });
            });
        });
}

fn render_overview(
    ui: &mut egui::Ui,
    snapshot: &SystemSnapshot,
    cpu_history: &HistoryBuffer,
    mem_history: &HistoryBuffer,
) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.columns(2, |cols| {
            card_frame().show(&mut cols[0], |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("CPU").size(16.0).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{:.1}%", snapshot.global_cpu))
                                .size(18.0)
                                .strong()
                                .color(usage_color(snapshot.global_cpu)),
                        );
                    });
                });
                ui.label(
                    RichText::new(format!(
                        "Carga promedio: {:.2} / {:.2} / {:.2}  ·  {} núcleos",
                        snapshot.load_avg.0,
                        snapshot.load_avg.1,
                        snapshot.load_avg.2,
                        snapshot.per_core_cpu.len()
                    ))
                    .small()
                    .color(Color32::GRAY),
                );
                ui.add_space(6.0);
                draw_sparkline(ui, cpu_history, Color32::from_rgb(90, 180, 255));
            });

            card_frame().show(&mut cols[1], |ui| {
                let mem_pct = snapshot.memory_percent();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Memoria RAM").size(16.0).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{:.1}%", mem_pct))
                                .size(18.0)
                                .strong()
                                .color(usage_color(mem_pct)),
                        );
                    });
                });
                ui.label(
                    RichText::new(format!(
                        "{} / {}   ·   Swap: {} / {} ({:.0}%)",
                        format_bytes(snapshot.used_memory),
                        format_bytes(snapshot.total_memory),
                        format_bytes(snapshot.used_swap),
                        format_bytes(snapshot.total_swap),
                        snapshot.swap_percent()
                    ))
                    .small()
                    .color(Color32::GRAY),
                );
                ui.add_space(6.0);
                draw_sparkline(ui, mem_history, Color32::from_rgb(130, 220, 140));
            });
        });

        ui.add_space(10.0);

        // Per-core CPU usage
        card_frame().show(ui, |ui| {
            ui.label(RichText::new("Núcleos de CPU").size(15.0).strong());
            ui.add_space(6.0);
            let cols = 4.min(snapshot.per_core_cpu.len().max(1));
            egui::Grid::new("cpu_cores_grid")
                .num_columns(cols)
                .spacing([12.0, 6.0])
                .show(ui, |ui| {
                    for (idx, &usage) in snapshot.per_core_cpu.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("C{idx:02}")).monospace().small());
                            ui.add(
                                egui::ProgressBar::new((usage / 100.0).clamp(0.0, 1.0))
                                    .desired_width(140.0)
                                    .fill(usage_color(usage))
                                    .text(format!("{usage:.0}%")),
                            );
                        });
                        if (idx + 1) % cols == 0 {
                            ui.end_row();
                        }
                    }
                });
        });

        ui.add_space(10.0);

        // Storage section
        card_frame().show(ui, |ui| {
            ui.label(RichText::new("Almacenamiento").size(15.0).strong());
            ui.add_space(6.0);
            if snapshot.disks.is_empty() {
                ui.label(RichText::new("No se detectaron discos montados.").color(Color32::GRAY));
            } else {
                for disk in &snapshot.disks {
                    let pct = disk.usage_percent();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&disk.mount_point).strong().monospace());
                        ui.label(
                            RichText::new(format!("({} · {})", disk.fs_type, disk.name))
                                .small()
                                .color(Color32::GRAY),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(format!(
                                "{} libres de {}",
                                format_bytes(disk.free_bytes()),
                                format_bytes(disk.total_bytes)
                            ));
                        });
                    });
                    ui.add(
                        egui::ProgressBar::new((pct / 100.0).clamp(0.0, 1.0))
                            .fill(usage_color(pct))
                            .text(format!(
                                "{} / {} ({:.1}%)",
                                format_bytes(disk.used_bytes),
                                format_bytes(disk.total_bytes),
                                pct
                            )),
                    );
                    ui.add_space(6.0);
                }
            }
        });
    });
}

fn render_processes(ui: &mut egui::Ui, state: &mut UiState, snapshot: &SystemSnapshot) {
    ui.horizontal(|ui| {
        ui.label("Buscar:");
        ui.add(
            egui::TextEdit::singleline(&mut state.search_query)
                .desired_width(220.0)
                .hint_text("Nombre o PID..."),
        );
        ui.checkbox(&mut state.only_my_processes, "Solo mis procesos");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new("Ordenar:").small().color(Color32::GRAY));
            sort_button(ui, state, SortColumn::Pid, "PID");
            sort_button(ui, state, SortColumn::Name, "Nombre");
            sort_button(ui, state, SortColumn::Cpu, "CPU");
            sort_button(ui, state, SortColumn::Memory, "RAM");
        });
    });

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
            .striped(true)
            .spacing([14.0, 6.0])
            .show(ui, |ui| {
                ui.label(RichText::new("PID").strong());
                ui.label(RichText::new("Proceso").strong());
                ui.label(RichText::new("CPU %").strong());
                ui.label(RichText::new("RAM").strong());
                ui.label(RichText::new("Estado").strong());
                ui.label(RichText::new("Acción").strong());
                ui.end_row();

                // Cap visible rows for crisp 60fps layout even with 1000+ processes
                for proc in rows.into_iter().take(250) {
                    let protected = is_protected(proc, snapshot.self_pid);
                    ui.label(RichText::new(proc.pid.to_string()).monospace());
                    ui.label(&proc.name);
                    ui.label(
                        RichText::new(format!("{:.1}%", proc.cpu_usage))
                            .color(usage_color(proc.cpu_usage)),
                    );
                    ui.label(format_bytes(proc.memory_bytes));
                    ui.label(&proc.status_label);

                    let btn = if protected {
                        ui.small_button(RichText::new("Protegido").color(Color32::GRAY))
                    } else {
                        ui.small_button(
                            RichText::new("Cerrar").color(Color32::from_rgb(255, 130, 130)),
                        )
                    };
                    if btn.clicked() {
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

    card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Procesos de usuario sugeridos para cerrar")
                    .size(15.0)
                    .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "RAM recuperable aprox.: {}",
                        format_bytes(total_reclaimable)
                    ))
                    .color(Color32::from_rgb(130, 220, 140))
                    .strong(),
                );
            });
        });
        ui.label(
            RichText::new(
                "Se excluyen automáticamente procesos críticos del sistema, kernel, root y tu entorno gráfico.",
            )
            .small()
            .color(Color32::GRAY),
        );
    });

    ui.add_space(10.0);

    if suggestions.is_empty() {
        card_frame().show(ui, |ui| {
            ui.label(
                RichText::new("Todo en orden: no hay procesos de usuario con consumo elevado ahora.")
                    .color(Color32::from_rgb(130, 220, 140)),
            );
        });
        return;
    }

    egui::ScrollArea::vertical().show(ui, |ui| {
        for item in suggestions {
            card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&item.process.name).size(15.0).strong());
                            ui.label(
                                RichText::new(format!("PID {}", item.process.pid))
                                    .monospace()
                                    .small()
                                    .color(Color32::GRAY),
                            );
                        });
                        ui.label(
                            RichText::new(&item.reason)
                                .small()
                                .color(Color32::from_rgb(255, 190, 100)),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(
                                RichText::new("Cerrar").color(Color32::from_rgb(255, 130, 130)),
                            )
                            .clicked()
                        {
                            state.pending_kill = Some(PendingKill {
                                process: item.process.clone(),
                                protected: is_protected(&item.process, snapshot.self_pid),
                                reason: Some(item.reason.clone()),
                            });
                        }
                        ui.label(format!(
                            "CPU {:.1}%  ·  RAM {}",
                            item.process.cpu_usage,
                            format_bytes(item.process.memory_bytes)
                        ));
                    });
                });
            });
            ui.add_space(6.0);
        }
    });
}

fn render_kill_modal(
    ctx: &egui::Context,
    pending: &PendingKill,
    slot: &mut Option<PendingKill>,
    action: &mut Option<UiAction>,
) {
    egui::Window::new("Confirmar cierre de proceso")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            ui.label(
                RichText::new(format!(
                    "{} (PID {})",
                    pending.process.name, pending.process.pid
                ))
                .size(16.0)
                .strong(),
            );
            ui.label(format!(
                "Consumo actual: CPU {:.1}% · RAM {}",
                pending.process.cpu_usage,
                format_bytes(pending.process.memory_bytes)
            ));
            if let Some(reason) = &pending.reason {
                ui.label(
                    RichText::new(format!("Motivo: {reason}"))
                        .small()
                        .color(Color32::from_rgb(255, 190, 100)),
                );
            }

            if pending.protected {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(
                        "⚠ ADVERTENCIA: Este es un proceso crítico del sistema o del propio monitor. Cerrarlo puede volver inestable tu sesión.",
                    )
                    .color(Color32::from_rgb(255, 100, 100))
                    .strong(),
                );
            }

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Cancelar").clicked() {
                    *slot = None;
                }
                if ui
                    .button(
                        RichText::new("Cerrar (SIGTERM)")
                            .color(Color32::from_rgb(255, 200, 110))
                            .strong(),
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
                    .button(
                        RichText::new("Forzar (SIGKILL)")
                            .color(Color32::from_rgb(255, 105, 105)),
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

fn sort_button(ui: &mut egui::Ui, state: &mut UiState, col: SortColumn, label: &str) {
    let active = state.sort_col == col;
    let text = if active {
        format!("{label} {}", if state.sort_desc { "↓" } else { "↑" })
    } else {
        label.to_string()
    };
    if ui.selectable_label(active, text).clicked() {
        if active {
            state.sort_desc = !state.sort_desc;
        } else {
            state.sort_col = col;
            state.sort_desc = true;
        }
    }
}

fn draw_sparkline(ui: &mut egui::Ui, history: &HistoryBuffer, color: Color32) {
    let desired = Vec2::new(ui.available_width(), 92.0);
    let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter();

    painter.rect_filled(rect, CornerRadius::same(4), Color32::from_rgb(12, 14, 18));

    // Subtle horizontal grid lines at 25%, 50%, 75%
    for step in [0.25, 0.5, 0.75] {
        let y = rect.bottom() - rect.height() * step;
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0_f32, Color32::from_rgb(28, 32, 40)),
        );
    }

    let count = history.len();
    if count >= 2 {
        let max_points = crate::monitor::HISTORY_CAPACITY.max(2) as f32;
        let dx = rect.width() / (max_points - 1.0);
        let start_x = rect.right() - dx * (count as f32 - 1.0);

        let points: Vec<Pos2> = history
            .iter()
            .enumerate()
            .map(|(i, val)| {
                let x = start_x + i as f32 * dx;
                let y = rect.bottom() - (val / 100.0).clamp(0.0, 1.0) * (rect.height() - 4.0) - 2.0;
                Pos2::new(x, y)
            })
            .collect();

        painter.add(egui::Shape::line(points, Stroke::new(2.0_f32, color)));
    }

    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, Color32::from_rgb(40, 44, 54)),
        egui::StrokeKind::Inside,
    );
}

fn card_frame() -> Frame {
    Frame::new()
        .fill(Color32::from_rgb(24, 27, 34))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(38, 42, 52)))
}

fn usage_color(pct: f32) -> Color32 {
    if pct >= 85.0 {
        Color32::from_rgb(240, 95, 95)
    } else if pct >= 65.0 {
        Color32::from_rgb(245, 185, 80)
    } else {
        Color32::from_rgb(100, 210, 145)
    }
}
