use eframe::egui::{
    self, Align2, Button, Color32, CornerRadius, Frame, Margin, RichText, Stroke, TextureHandle,
    Vec2,
};

use crate::advisor::{SuggestedProcess, is_protected};
use crate::monitor::{HistoryBuffer, ProcessEntry, SystemSnapshot, format_bytes};
use crate::theme::{
    self, AMBER, BG_CANVAS, BG_ELEVATED, BG_SIDEBAR, BORDER, BORDER_SUBTLE, CORAL_RED, EMERALD,
    LILAC, TEXT_MUTED, TEXT_PRIMARY, VIOLET, VIOLET_BRIGHT,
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
    mem_history: &HistoryBuffer,
    suggestions: &[SuggestedProcess],
) -> Option<UiAction> {
    let mut action = None;

    egui::SidePanel::left("ira_sidebar")
        .resizable(false)
        .exact_width(228.0)
        .frame(
            Frame::new()
                .fill(BG_SIDEBAR)
                .inner_margin(Margin::symmetric(14, 16))
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
        )
        .show(ctx, |ui| {
            render_sidebar(ui, logo, state, snapshot, suggestions.len());
        });

    egui::CentralPanel::default()
        .frame(
            Frame::new()
                .fill(BG_CANVAS)
                .inner_margin(Margin::same(18)),
        )
        .show(ctx, |ui| {
            if let Some((ok, msg)) = state.status_banner.clone() {
                render_banner(ui, ok, &msg, &mut state.status_banner);
                ui.add_space(10.0);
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

fn render_sidebar(
    ui: &mut egui::Ui,
    logo: &TextureHandle,
    state: &mut UiState,
    snapshot: &SystemSnapshot,
    suggestion_count: usize,
) {
    // Brand header with IRA logo
    ui.horizontal(|ui| {
        ui.image((logo.id(), Vec2::splat(48.0)));
        ui.vertical(|ui| {
            ui.add_space(4.0);
            ui.label(
                RichText::new("Periramance")
                    .size(18.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.label(RichText::new("IRA Monitor").size(11.5).color(LILAC));
        });
    });

    ui.add_space(18.0);
    ui.label(RichText::new("NAVEGACIÓN").size(10.5).strong().color(TEXT_MUTED));
    ui.add_space(4.0);

    nav_button(ui, &mut state.active_tab, ActiveTab::Overview, "Resumen", None);
    nav_button(
        ui,
        &mut state.active_tab,
        ActiveTab::Processes,
        "Procesos",
        Some((snapshot.processes.len().to_string(), BG_ELEVATED, LILAC)),
    );
    let sug_badge = if suggestion_count > 0 {
        Some((suggestion_count.to_string(), CORAL_RED, Color32::WHITE))
    } else {
        Some(("0".to_string(), BG_ELEVATED, TEXT_MUTED))
    };
    nav_button(
        ui,
        &mut state.active_tab,
        ActiveTab::Suggestions,
        "Sugeridos",
        sug_badge,
    );

    // Bottom live status & controls
    ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
        theme::card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                let (dot_color, label) = if state.paused {
                    (AMBER, "Pausado")
                } else {
                    (EMERALD, "En vivo")
                };
                ui.label(RichText::new("●").color(dot_color));
                ui.label(RichText::new(label).small().strong().color(TEXT_PRIMARY));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    egui::ComboBox::from_id_salt("refresh_rate")
                        .width(56.0)
                        .selected_text(format!("{}s", state.refresh_secs))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut state.refresh_secs, 1, "1s");
                            ui.selectable_value(&mut state.refresh_secs, 2, "2s");
                            ui.selectable_value(&mut state.refresh_secs, 5, "5s");
                        });
                });
            });

            ui.add_space(6.0);
            let pause_text = if state.paused {
                "Reanudar monitoreo"
            } else {
                "Pausar monitoreo"
            };
            if ui
                .add_sized([ui.available_width(), 28.0], Button::new(pause_text))
                .clicked()
            {
                state.paused = !state.paused;
            }
        });

        ui.add_space(6.0);

        // Quick live telemetry pill
        theme::card_frame().show(ui, |ui| {
            ui.label(RichText::new("ESTADO RÁPIDO").size(10.0).strong().color(TEXT_MUTED));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("CPU").small().color(TEXT_MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{:.1}%", snapshot.global_cpu))
                            .small()
                            .strong()
                            .color(theme::usage_color(snapshot.global_cpu)),
                    );
                });
            });
            let mem_pct = snapshot.memory_percent();
            ui.horizontal(|ui| {
                ui.label(RichText::new("RAM").small().color(TEXT_MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{mem_pct:.1}%"))
                            .small()
                            .strong()
                            .color(theme::usage_color(mem_pct)),
                    );
                });
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Carga").small().color(TEXT_MUTED));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{:.2}", snapshot.load_avg.0))
                            .small()
                            .monospace()
                            .color(LILAC),
                    );
                });
            });
        });
    });
}

fn nav_button(
    ui: &mut egui::Ui,
    active_tab: &mut ActiveTab,
    target: ActiveTab,
    label: &str,
    badge: Option<(String, Color32, Color32)>,
) {
    let selected = *active_tab == target;
    let fill = if selected { VIOLET } else { Color32::TRANSPARENT };
    let stroke = if selected {
        Stroke::new(1.0_f32, VIOLET_BRIGHT)
    } else {
        Stroke::NONE
    };

    let response = Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(10))
        .stroke(stroke)
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(label)
                        .size(14.0)
                        .strong()
                        .color(if selected { Color32::WHITE } else { LILAC }),
                );
                if let Some((text, bg, fg)) = badge {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        theme::pill_badge(ui, &text, bg, fg);
                    });
                }
            });
        })
        .response
        .interact(egui::Sense::click());

    if response.clicked() {
        *active_tab = target;
    }
}

fn render_banner(
    ui: &mut egui::Ui,
    ok: bool,
    msg: &str,
    banner: &mut Option<(bool, String)>,
) {
    let (bg, border) = if ok {
        (Color32::from_rgb(20, 56, 42), EMERALD)
    } else {
        (Color32::from_rgb(76, 20, 32), CORAL_RED)
    };
    Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(10))
        .stroke(Stroke::new(1.0_f32, border))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(msg).color(Color32::WHITE).strong());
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
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Resumen del sistema")
                    .size(22.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                theme::pill_badge(
                    ui,
                    &format!("{} núcleos activos", snapshot.per_core_cpu.len()),
                    BG_ELEVATED,
                    LILAC,
                );
            });
        });
        ui.add_space(10.0);

        // Top KPI Row with circular gauges
        let primary_disk = snapshot
            .disks
            .iter()
            .find(|d| d.mount_point == "/")
            .or_else(|| snapshot.disks.first());

        ui.columns(3, |cols| {
            theme::card_frame().show(&mut cols[0], |ui| {
                theme::draw_radial_gauge(
                    ui,
                    snapshot.global_cpu,
                    "Procesador",
                    &format!(
                        "Carga {:.2} · {:.2} · {:.2}",
                        snapshot.load_avg.0, snapshot.load_avg.1, snapshot.load_avg.2
                    ),
                    VIOLET_BRIGHT,
                );
            });

            theme::card_frame().show(&mut cols[1], |ui| {
                let mem_pct = snapshot.memory_percent();
                theme::draw_radial_gauge(
                    ui,
                    mem_pct,
                    "Memoria RAM",
                    &format!(
                        "{} / {}",
                        format_bytes(snapshot.used_memory),
                        format_bytes(snapshot.total_memory)
                    ),
                    theme::usage_color(mem_pct),
                );
            });

            theme::card_frame().show(&mut cols[2], |ui| {
                if let Some(disk) = primary_disk {
                    let pct = disk.usage_percent();
                    theme::draw_radial_gauge(
                        ui,
                        pct,
                        &format!("Disco {}", disk.mount_point),
                        &format!("{} libres", format_bytes(disk.free_bytes())),
                        theme::usage_color(pct),
                    );
                } else {
                    theme::draw_radial_gauge(ui, 0.0, "Almacenamiento", "Sin discos", TEXT_MUTED);
                }
            });
        });

        ui.add_space(12.0);

        // Live 60s area sparklines
        ui.columns(2, |cols| {
            theme::card_frame().show(&mut cols[0], |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Historial de CPU (60s)").size(14.5).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{:.1}%", snapshot.global_cpu))
                                .strong()
                                .color(VIOLET_BRIGHT),
                        );
                    });
                });
                ui.add_space(6.0);
                theme::draw_area_sparkline(ui, cpu_history, VIOLET_BRIGHT);
            });

            theme::card_frame().show(&mut cols[1], |ui| {
                let mem_pct = snapshot.memory_percent();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Historial de RAM (60s)").size(14.5).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "Swap {} / {}",
                                format_bytes(snapshot.used_swap),
                                format_bytes(snapshot.total_swap)
                            ))
                            .small()
                            .color(TEXT_MUTED),
                        );
                    });
                });
                ui.add_space(6.0);
                theme::draw_area_sparkline(ui, mem_history, LILAC);
                let _ = mem_pct;
            });
        });

        ui.add_space(12.0);

        // Per-core CPU usage
        theme::card_frame().show(ui, |ui| {
            ui.label(RichText::new("Uso por núcleo").size(14.5).strong());
            ui.add_space(6.0);
            let cols = 4.min(snapshot.per_core_cpu.len().max(1));
            egui::Grid::new("cpu_cores_grid")
                .num_columns(cols)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    for (idx, &usage) in snapshot.per_core_cpu.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("C{idx:02}"))
                                    .monospace()
                                    .small()
                                    .color(LILAC),
                            );
                            ui.add(
                                egui::ProgressBar::new((usage / 100.0).clamp(0.0, 1.0))
                                    .desired_width(126.0)
                                    .fill(theme::usage_color(usage))
                                    .text(format!("{usage:.0}%")),
                            );
                        });
                        if (idx + 1) % cols == 0 {
                            ui.end_row();
                        }
                    }
                });
        });

        ui.add_space(12.0);

        // Storage disks
        theme::card_frame().show(ui, |ui| {
            ui.label(RichText::new("Almacenamiento").size(14.5).strong());
            ui.add_space(6.0);
            if snapshot.disks.is_empty() {
                ui.label(RichText::new("No se detectaron discos montados.").color(TEXT_MUTED));
            } else {
                for disk in &snapshot.disks {
                    let pct = disk.usage_percent();
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&disk.mount_point)
                                .strong()
                                .monospace()
                                .color(TEXT_PRIMARY),
                        );
                        theme::pill_badge(ui, &disk.fs_type, BG_ELEVATED, LILAC);
                        ui.label(RichText::new(&disk.name).small().color(TEXT_MUTED));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} libres de {}",
                                    format_bytes(disk.free_bytes()),
                                    format_bytes(disk.total_bytes)
                                ))
                                .small()
                                .color(TEXT_MUTED),
                            );
                        });
                    });
                    ui.add(
                        egui::ProgressBar::new((pct / 100.0).clamp(0.0, 1.0))
                            .fill(theme::usage_color(pct))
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
        ui.label(
            RichText::new("Procesos abiertos")
                .size(22.0)
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            theme::pill_badge(
                ui,
                &format!("{} totales", snapshot.processes.len()),
                BG_ELEVATED,
                LILAC,
            );
        });
    });
    ui.add_space(8.0);

    theme::card_frame().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.search_query)
                    .desired_width(240.0)
                    .hint_text("Buscar por nombre o PID..."),
            );
            ui.checkbox(&mut state.only_my_processes, "Solo mis procesos");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                sort_button(ui, state, SortColumn::Pid, "PID");
                sort_button(ui, state, SortColumn::Name, "Nombre");
                sort_button(ui, state, SortColumn::Cpu, "CPU");
                sort_button(ui, state, SortColumn::Memory, "RAM");
                ui.label(RichText::new("Ordenar:").small().color(TEXT_MUTED));
            });
        });
    });

    ui.add_space(10.0);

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

    theme::card_frame().show(ui, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("processes_table")
                .num_columns(6)
                .striped(true)
                .spacing([18.0, 8.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("PID").strong().color(LILAC));
                    ui.label(RichText::new("Proceso").strong().color(LILAC));
                    ui.label(RichText::new("CPU %").strong().color(LILAC));
                    ui.label(RichText::new("RAM").strong().color(LILAC));
                    ui.label(RichText::new("Estado").strong().color(LILAC));
                    ui.label(RichText::new("Acción").strong().color(LILAC));
                    ui.end_row();

                    for proc in rows.into_iter().take(250) {
                        let protected = is_protected(proc, snapshot.self_pid);
                        ui.label(RichText::new(proc.pid.to_string()).monospace().color(TEXT_MUTED));
                        ui.label(RichText::new(&proc.name).color(TEXT_PRIMARY));
                        ui.label(
                            RichText::new(format!("{:.1}%", proc.cpu_usage))
                                .strong()
                                .color(theme::usage_color(proc.cpu_usage)),
                        );
                        ui.label(format_bytes(proc.memory_bytes));
                        ui.label(RichText::new(&proc.status_label).small().color(TEXT_MUTED));

                        let clicked = if protected {
                            ui.small_button(RichText::new("Protegido").color(TEXT_MUTED))
                                .clicked()
                        } else {
                            ui.add(
                                Button::new(
                                    RichText::new("Cerrar").small().color(Color32::WHITE),
                                )
                                .fill(Color32::from_rgb(138, 32, 46)),
                            )
                            .clicked()
                        };
                        if clicked {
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
    });
}

fn render_suggestions(
    ui: &mut egui::Ui,
    state: &mut UiState,
    snapshot: &SystemSnapshot,
    suggestions: &[SuggestedProcess],
) {
    let total_reclaimable: u64 = suggestions.iter().map(|s| s.process.memory_bytes).sum();

    ui.label(
        RichText::new("Procesos sugeridos para cerrar")
            .size(22.0)
            .strong()
            .color(TEXT_PRIMARY),
    );
    ui.add_space(8.0);

    theme::accent_card_frame(VIOLET).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Análisis seguro de consumo")
                        .size(15.0)
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.label(
                    RichText::new(
                        "Excluye automáticamente kernel, root, systemd y tu entorno gráfico.",
                    )
                    .small()
                    .color(TEXT_MUTED),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                theme::pill_badge(
                    ui,
                    &format!("RAM recuperable: {}", format_bytes(total_reclaimable)),
                    Color32::from_rgb(20, 62, 46),
                    EMERALD,
                );
            });
        });
    });

    ui.add_space(12.0);

    if suggestions.is_empty() {
        theme::card_frame().show(ui, |ui| {
            ui.label(
                RichText::new(
                    "Todo limpio: ningún proceso de usuario presenta consumo elevado ahora.",
                )
                .color(EMERALD)
                .strong(),
            );
        });
        return;
    }

    egui::ScrollArea::vertical().show(ui, |ui| {
        for item in suggestions {
            theme::card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&item.process.name)
                                    .size(15.5)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.label(
                                RichText::new(format!("PID {}", item.process.pid))
                                    .monospace()
                                    .small()
                                    .color(TEXT_MUTED),
                            );
                        });
                        ui.add_space(2.0);
                        theme::pill_badge(
                            ui,
                            &item.reason,
                            Color32::from_rgb(76, 26, 44),
                            Color32::from_rgb(255, 165, 168),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(
                                Button::new(RichText::new("Cerrar").strong().color(Color32::WHITE))
                                    .fill(CORAL_RED),
                            )
                            .clicked()
                        {
                            state.pending_kill = Some(PendingKill {
                                process: item.process.clone(),
                                protected: is_protected(&item.process, snapshot.self_pid),
                                reason: Some(item.reason.clone()),
                            });
                        }
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(format!(
                                "CPU {:.1}%  ·  RAM {}",
                                item.process.cpu_usage,
                                format_bytes(item.process.memory_bytes)
                            ))
                            .color(LILAC),
                        );
                    });
                });
            });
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
    egui::Window::new("Confirmar cierre de proceso")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(
            Frame::new()
                .fill(theme::BG_CARD)
                .corner_radius(CornerRadius::same(14))
                .stroke(Stroke::new(1.5_f32, BORDER))
                .inner_margin(Margin::same(18)),
        )
        .show(ctx, |ui| {
            ui.label(
                RichText::new(format!(
                    "{}  (PID {})",
                    pending.process.name, pending.process.pid
                ))
                .size(16.5)
                .strong()
                .color(TEXT_PRIMARY),
            );
            ui.label(
                RichText::new(format!(
                    "CPU {:.1}%  ·  RAM {}",
                    pending.process.cpu_usage,
                    format_bytes(pending.process.memory_bytes)
                ))
                .color(LILAC),
            );

            if let Some(reason) = &pending.reason {
                ui.add_space(4.0);
                theme::pill_badge(
                    ui,
                    reason,
                    Color32::from_rgb(76, 26, 44),
                    Color32::from_rgb(255, 165, 168),
                );
            }

            if pending.protected {
                ui.add_space(8.0);
                Frame::new()
                    .fill(Color32::from_rgb(80, 18, 28))
                    .corner_radius(CornerRadius::same(8))
                    .stroke(Stroke::new(1.0_f32, CORAL_RED))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                "⚠ Proceso crítico del sistema o del propio monitor. Cerrarlo puede volver inestable tu sesión.",
                            )
                            .color(Color32::WHITE)
                            .strong(),
                        );
                    });
            }

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui.button("Cancelar").clicked() {
                    *slot = None;
                }
                if ui
                    .add(
                        Button::new(
                            RichText::new("Cerrar (SIGTERM)")
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(VIOLET),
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
                            RichText::new("Forzar (SIGKILL)")
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(CORAL_RED),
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
