use eframe::egui::{
    self, Align2, Button, Color32, CornerRadius, Frame, Margin, RichText, Stroke, TextureHandle,
    Vec2,
};

use crate::advisor::{SuggestedProcess, is_protected};
use crate::monitor::{HistoryBuffer, ProcessEntry, SystemSnapshot, format_bytes};
use crate::theme::{
    self, AMBER, BG_CANVAS, BG_ELEVATED, BG_SIDEBAR, BG_SURFACE, CORAL_RED, EMERALD, HAIRLINE,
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
        .exact_width(216.0)
        .frame(
            Frame::new()
                .fill(BG_SIDEBAR)
                .inner_margin(Margin::symmetric(16, 20))
                .stroke(Stroke::NONE),
        )
        .show(ctx, |ui| {
            render_sidebar(ui, logo, state, snapshot, suggestions.len());
        });

    egui::CentralPanel::default()
        .frame(
            Frame::new()
                .fill(BG_CANVAS)
                .inner_margin(Margin::same(24)),
        )
        .show(ctx, |ui| {
            if let Some((ok, msg)) = state.status_banner.clone() {
                render_banner(ui, ok, &msg, &mut state.status_banner);
                ui.add_space(12.0);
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
    ui.horizontal(|ui| {
        ui.image((logo.id(), Vec2::splat(40.0)));
        ui.add_space(4.0);
        ui.vertical(|ui| {
            ui.add_space(2.0);
            ui.label(
                RichText::new("Periramance")
                    .size(16.5)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.label(RichText::new("IRA").size(11.0).strong().color(VIOLET_BRIGHT));
        });
    });

    ui.add_space(28.0);

    nav_button(ui, &mut state.active_tab, ActiveTab::Overview, "Resumen", None);
    nav_button(
        ui,
        &mut state.active_tab,
        ActiveTab::Processes,
        "Procesos",
        Some((snapshot.processes.len().to_string(), BG_ELEVATED, TEXT_MUTED)),
    );
    let sug_badge = if suggestion_count > 0 {
        Some((suggestion_count.to_string(), CORAL_RED, Color32::WHITE))
    } else {
        None
    };
    nav_button(
        ui,
        &mut state.active_tab,
        ActiveTab::Suggestions,
        "Sugeridos",
        sug_badge,
    );

    ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
        let pause_text = if state.paused { "Reanudar" } else { "Pausar" };
        ui.horizontal(|ui| {
            if ui
                .add_sized([110.0, 28.0], Button::new(pause_text).fill(BG_SURFACE))
                .clicked()
            {
                state.paused = !state.paused;
            }
            egui::ComboBox::from_id_salt("refresh_rate")
                .width(60.0)
                .selected_text(format!("{}s", state.refresh_secs))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut state.refresh_secs, 1, "1s");
                    ui.selectable_value(&mut state.refresh_secs, 2, "2s");
                    ui.selectable_value(&mut state.refresh_secs, 5, "5s");
                });
        });

        ui.add_space(10.0);

        ui.horizontal(|ui| {
            let (dot_color, label) = if state.paused {
                (AMBER, "Pausado")
            } else {
                (EMERALD, "En vivo")
            };
            ui.label(RichText::new("●").size(10.0).color(dot_color));
            ui.label(RichText::new(label).small().color(TEXT_MUTED));
        });

        ui.add_space(12.0);

        let mem_pct = snapshot.memory_percent();
        ui.horizontal(|ui| {
            ui.label(RichText::new("RAM").small().color(TEXT_MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{mem_pct:.0}%"))
                        .small()
                        .strong()
                        .color(LILAC),
                );
            });
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("CPU").small().color(TEXT_MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{:.0}%", snapshot.global_cpu))
                        .small()
                        .strong()
                        .color(VIOLET_BRIGHT),
                );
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
    let fill = if selected {
        Color32::from_rgba_unmultiplied(VIOLET.r(), VIOLET.g(), VIOLET.b(), 36)
    } else {
        Color32::TRANSPARENT
    };

    let response = Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(10))
        .stroke(Stroke::NONE)
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_width(ui.available_width());
                if selected {
                    ui.label(RichText::new("●").size(8.0).color(VIOLET_BRIGHT));
                }
                ui.label(
                    RichText::new(label)
                        .size(14.0)
                        .strong()
                        .color(if selected { TEXT_PRIMARY } else { TEXT_MUTED }),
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
    let (bg, accent) = if ok {
        (Color32::from_rgb(18, 38, 30), EMERALD)
    } else {
        (Color32::from_rgb(48, 18, 22), CORAL_RED)
    };
    Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(10))
        .stroke(Stroke::NONE)
        .inner_margin(Margin::symmetric(14, 9))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("●").color(accent));
                ui.label(RichText::new(msg).color(TEXT_PRIMARY));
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
                RichText::new("Resumen")
                    .size(22.0)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{} núcleos", snapshot.per_core_cpu.len()))
                        .small()
                        .color(TEXT_MUTED),
                );
            });
        });
        ui.add_space(14.0);

        let primary_disk = snapshot
            .disks
            .iter()
            .find(|d| d.mount_point == "/")
            .or_else(|| snapshot.disks.first());

        ui.columns(3, |cols| {
            theme::surface_frame().show(&mut cols[0], |ui| {
                theme::draw_radial_gauge(
                    ui,
                    snapshot.global_cpu,
                    "CPU",
                    &format!("Carga {:.2}", snapshot.load_avg.0),
                    VIOLET_BRIGHT,
                );
            });

            theme::surface_frame().show(&mut cols[1], |ui| {
                let mem_pct = snapshot.memory_percent();
                theme::draw_radial_gauge(
                    ui,
                    mem_pct,
                    "RAM",
                    &format!(
                        "{} / {}",
                        format_bytes(snapshot.used_memory),
                        format_bytes(snapshot.total_memory)
                    ),
                    LILAC,
                );
            });

            theme::surface_frame().show(&mut cols[2], |ui| {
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
                    theme::draw_radial_gauge(ui, 0.0, "Disco", "Sin datos", TEXT_MUTED);
                }
            });
        });

        ui.add_space(16.0);

        ui.columns(2, |cols| {
            theme::surface_frame().show(&mut cols[0], |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("CPU · 60s").size(13.5).strong().color(TEXT_MUTED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{:.1}%", snapshot.global_cpu))
                                .strong()
                                .color(VIOLET_BRIGHT),
                        );
                    });
                });
                ui.add_space(8.0);
                theme::draw_area_sparkline(ui, cpu_history, VIOLET_BRIGHT);
            });

            theme::surface_frame().show(&mut cols[1], |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("RAM · 60s").size(13.5).strong().color(TEXT_MUTED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("Swap {:.0}%", snapshot.swap_percent()))
                                .small()
                                .color(TEXT_MUTED),
                        );
                    });
                });
                ui.add_space(8.0);
                theme::draw_area_sparkline(ui, mem_history, LILAC);
            });
        });

        ui.add_space(16.0);

        theme::surface_frame().show(ui, |ui| {
            ui.label(RichText::new("Núcleos").size(13.5).strong().color(TEXT_MUTED));
            ui.add_space(10.0);
            let cols = 4.min(snapshot.per_core_cpu.len().max(1));
            egui::Grid::new("cpu_cores_grid")
                .num_columns(cols)
                .spacing([18.0, 10.0])
                .show(ui, |ui| {
                    for (idx, &usage) in snapshot.per_core_cpu.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("C{idx:02}"))
                                    .monospace()
                                    .small()
                                    .color(TEXT_MUTED),
                            );
                            theme::draw_slim_bar(ui, usage, 96.0, 6.0, theme::usage_color(usage));
                            ui.label(
                                RichText::new(format!("{usage:3.0}%"))
                                    .monospace()
                                    .small()
                                    .color(TEXT_PRIMARY),
                            );
                        });
                        if (idx + 1) % cols == 0 {
                            ui.end_row();
                        }
                    }
                });
        });

        ui.add_space(16.0);

        theme::surface_frame().show(ui, |ui| {
            ui.label(
                RichText::new("Almacenamiento")
                    .size(13.5)
                    .strong()
                    .color(TEXT_MUTED),
            );
            ui.add_space(10.0);
            if snapshot.disks.is_empty() {
                ui.label(RichText::new("Sin discos montados.").color(TEXT_MUTED));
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
                        ui.label(RichText::new(&disk.fs_type).small().color(TEXT_MUTED));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} / {}  ({:.0}%)",
                                    format_bytes(disk.used_bytes),
                                    format_bytes(disk.total_bytes),
                                    pct
                                ))
                                .small()
                                .color(TEXT_MUTED),
                            );
                        });
                    });
                    ui.add_space(2.0);
                    theme::draw_slim_bar(
                        ui,
                        pct,
                        ui.available_width(),
                        7.0,
                        theme::usage_color(pct),
                    );
                    ui.add_space(10.0);
                }
            }
        });
    });
}

fn render_processes(ui: &mut egui::Ui, state: &mut UiState, snapshot: &SystemSnapshot) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Procesos")
                .size(22.0)
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{} activos", snapshot.processes.len()))
                    .small()
                    .color(TEXT_MUTED),
            );
        });
    });
    ui.add_space(12.0);

    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.search_query)
                .desired_width(230.0)
                .hint_text("Filtrar por nombre o PID..."),
        );
        ui.checkbox(&mut state.only_my_processes, "Solo míos");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            sort_button(ui, state, SortColumn::Pid, "PID");
            sort_button(ui, state, SortColumn::Name, "Nombre");
            sort_button(ui, state, SortColumn::Cpu, "CPU");
            sort_button(ui, state, SortColumn::Memory, "RAM");
        });
    });

    ui.add_space(12.0);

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

    theme::surface_frame().show(ui, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Grid::new("processes_table")
                .num_columns(6)
                .striped(false)
                .spacing([20.0, 9.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("PID").small().strong().color(TEXT_MUTED));
                    ui.label(RichText::new("PROCESO").small().strong().color(TEXT_MUTED));
                    ui.label(RichText::new("CPU").small().strong().color(TEXT_MUTED));
                    ui.label(RichText::new("RAM").small().strong().color(TEXT_MUTED));
                    ui.label(RichText::new("ESTADO").small().strong().color(TEXT_MUTED));
                    ui.label("");
                    ui.end_row();

                    for proc in rows.into_iter().take(250) {
                        let protected = is_protected(proc, snapshot.self_pid);
                        ui.label(RichText::new(proc.pid.to_string()).monospace().color(TEXT_MUTED));
                        ui.label(RichText::new(&proc.name).color(TEXT_PRIMARY));
                        ui.label(
                            RichText::new(format!("{:.1}%", proc.cpu_usage))
                                .color(theme::usage_color(proc.cpu_usage)),
                        );
                        ui.label(format_bytes(proc.memory_bytes));
                        ui.label(RichText::new(&proc.status_label).small().color(TEXT_MUTED));

                        let clicked = if protected {
                            ui.add(
                                Button::new(RichText::new("Sistema").small().color(TEXT_MUTED))
                                    .fill(Color32::TRANSPARENT),
                            )
                            .clicked()
                        } else {
                            ui.add(
                                Button::new(RichText::new("Cerrar").small().color(CORAL_RED))
                                    .fill(Color32::from_rgba_unmultiplied(
                                        CORAL_RED.r(),
                                        CORAL_RED.g(),
                                        CORAL_RED.b(),
                                        26,
                                    )),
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

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Sugeridos para cerrar")
                .size(22.0)
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if total_reclaimable > 0 {
                theme::pill_badge(
                    ui,
                    &format!("{} recuperables", format_bytes(total_reclaimable)),
                    Color32::from_rgba_unmultiplied(EMERALD.r(), EMERALD.g(), EMERALD.b(), 24),
                    EMERALD,
                );
            }
        });
    });
    ui.label(
        RichText::new("Procesos de usuario con consumo elevado. Sistema y entorno gráfico excluidos.")
            .small()
            .color(TEXT_MUTED),
    );
    ui.add_space(16.0);

    if suggestions.is_empty() {
        theme::surface_frame().show(ui, |ui| {
            ui.label(
                RichText::new("Todo limpio: ningún proceso de usuario con consumo elevado.")
                    .color(LILAC),
            );
        });
        return;
    }

    egui::ScrollArea::vertical().show(ui, |ui| {
        for item in suggestions {
            theme::surface_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&item.process.name)
                                    .size(15.0)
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
                        ui.label(RichText::new(&item.reason).small().color(LILAC));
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
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new(format!(
                                "{:.1}% CPU  ·  {}",
                                item.process.cpu_usage,
                                format_bytes(item.process.memory_bytes)
                            ))
                            .small()
                            .color(TEXT_MUTED),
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
    egui::Window::new("Cerrar proceso")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(
            Frame::new()
                .fill(BG_SURFACE)
                .corner_radius(CornerRadius::same(14))
                .stroke(Stroke::new(1.0_f32, HAIRLINE))
                .inner_margin(Margin::same(20)),
        )
        .show(ctx, |ui| {
            ui.label(
                RichText::new(format!(
                    "{}  (PID {})",
                    pending.process.name, pending.process.pid
                ))
                .size(16.0)
                .strong()
                .color(TEXT_PRIMARY),
            );
            ui.label(
                RichText::new(format!(
                    "CPU {:.1}%  ·  RAM {}",
                    pending.process.cpu_usage,
                    format_bytes(pending.process.memory_bytes)
                ))
                .small()
                .color(TEXT_MUTED),
            );

            if let Some(reason) = &pending.reason {
                ui.add_space(4.0);
                ui.label(RichText::new(reason).small().color(LILAC));
            }

            if pending.protected {
                ui.add_space(10.0);
                Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(
                        CORAL_RED.r(),
                        CORAL_RED.g(),
                        CORAL_RED.b(),
                        28,
                    ))
                    .corner_radius(CornerRadius::same(8))
                    .stroke(Stroke::NONE)
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(
                                "Proceso crítico del sistema. Cerrarlo puede afectar tu sesión.",
                            )
                            .color(CORAL_RED)
                            .strong(),
                        );
                    });
            }

            ui.add_space(16.0);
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
