use std::collections::{HashMap, HashSet};

use eframe::egui::{
    self, Align, Align2, Button, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect,
    RichText, Stroke, TextureHandle, UiBuilder, Vec2,
};

use crate::advisor::is_protected;
use crate::devices::{DeviceAction, DevicesSnapshot};
use crate::monitor::{
    BatteryInfo, ProcessEntry, SystemMonitor, SystemSnapshot, format_bytes, format_duration,
};
use crate::theme::{
    self, BG, BG_SUBTLE, ChartSpec, HAIRLINE, IRA_LILAC, IRA_RED, IRA_VIOLET, IRA_VIOLET_HI, Icon,
    TEXT, TEXT_DIM,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Overview,
    Processes,
    Storage,
    Network,
    Devices,
    System,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortColumn {
    Cpu,
    Gpu,
    Memory,
    Name,
    Pid,
    Status,
}

#[derive(Clone)]
pub struct PendingKill {
    pub pids: Vec<u32>,
    pub label: String,
    pub detail: String,
    pub cpu_usage: f32,
    pub gpu_vram_bytes: u64,
    pub memory_bytes: u64,
    pub protected: bool,
}

pub enum UiAction {
    Terminate { pids: Vec<u32>, force: bool },
    Device(DeviceAction),
}

pub struct UiState {
    pub active_tab: ActiveTab,
    pub paused: bool,
    pub refresh_secs: u64,
    pub search_query: String,
    pub only_my_processes: bool,
    pub group_processes: bool,
    pub expanded_groups: HashSet<String>,
    /// None = default order (RAM desc); Some((col, true)) = desc ↓; Some((col, false)) = asc ↑
    pub sort: Option<(SortColumn, bool)>,
    pub focus_search: bool,
    pub inspected_pid: Option<u32>,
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
            group_processes: true,
            expanded_groups: HashSet::new(),
            sort: None,
            focus_search: false,
            inspected_pid: None,
            pending_kill: None,
            status_banner: None,
        }
    }
}

impl UiState {
    pub fn toggle_sort(&mut self, col: SortColumn) {
        self.sort = match self.sort {
            Some((c, true)) if c == col => Some((col, false)),
            Some((c, false)) if c == col => None,
            _ => Some((col, true)),
        };
    }
}

struct ProcessGroup<'a> {
    key: String,
    name: String,
    detail: String,
    members: Vec<&'a ProcessEntry>,
    total_cpu: f32,
    total_gpu_pct: f32,
    total_gpu_vram: u64,
    total_mem: u64,
    any_protected: bool,
}

fn build_groups<'a>(procs: Vec<&'a ProcessEntry>, self_pid: u32) -> Vec<ProcessGroup<'a>> {
    let mut map: HashMap<String, ProcessGroup<'a>> = HashMap::new();
    for p in procs {
        let key = if !p.detail.is_empty() {
            p.detail.clone()
        } else {
            p.group_name.clone()
        };
        let entry = map.entry(key.clone()).or_insert_with(|| ProcessGroup {
            key,
            name: p.group_name.clone(),
            detail: p.detail.clone(),
            members: Vec::new(),
            total_cpu: 0.0,
            total_gpu_pct: 0.0,
            total_gpu_vram: 0,
            total_mem: 0,
            any_protected: false,
        });
        entry.total_cpu = (entry.total_cpu + p.cpu_usage).clamp(0.0, 100.0);
        entry.total_gpu_pct = (entry.total_gpu_pct + p.gpu_percent).clamp(0.0, 100.0);
        entry.total_gpu_vram = entry.total_gpu_vram.saturating_add(p.gpu_vram_bytes);
        entry.total_mem = entry.total_mem.saturating_add(p.memory_bytes);
        entry.any_protected |= is_protected(p, self_pid);
        entry.members.push(p);
    }

    let mut groups: Vec<ProcessGroup<'a>> = map.into_values().collect();
    for g in &mut groups {
        g.members.sort_by(|a, b| b.memory_bytes.cmp(&a.memory_bytes));
    }
    groups
}

pub fn render(
    ctx: &egui::Context,
    logo: &TextureHandle,
    state: &mut UiState,
    snapshot: &SystemSnapshot,
    monitor: &SystemMonitor,
    devices: &DevicesSnapshot,
) -> Option<UiAction> {
    let mut action = None;
    handle_shortcuts(ctx, state);

    let win_w = ctx.screen_rect().width();
    let pad_x: i8 = if win_w < 720.0 { 14 } else { 24 };

    egui::TopBottomPanel::top("instrument_bar")
        .frame(
            Frame::new()
                .fill(BG)
                .inner_margin(Margin::symmetric(pad_x, 10)),
        )
        .show(ctx, |ui| {
            render_top_bar(
                ui,
                logo,
                state,
                snapshot.processes.len(),
                snapshot.disks.len(),
                snapshot.battery.as_ref(),
            );
            ui.add_space(8.0);
            theme::draw_hairline_h(ui);
        });

    egui::CentralPanel::default()
        .frame(
            Frame::new()
                .fill(BG)
                .inner_margin(Margin::symmetric(pad_x, 16)),
        )
        .show(ctx, |ui| {
            if let Some((ok, msg)) = state.status_banner.clone() {
                render_banner(ui, ok, &msg, &mut state.status_banner);
                ui.add_space(12.0);
            }

            match state.active_tab {
                ActiveTab::Overview => render_overview(ui, state, snapshot, monitor),
                ActiveTab::Processes => render_processes(ui, state, snapshot),
                ActiveTab::Storage => render_storage(ui, snapshot, monitor),
                ActiveTab::Network => render_network(ui, snapshot, monitor),
                ActiveTab::Devices => render_devices(ui, devices, &mut action),
                ActiveTab::System => render_system_info(ctx, ui, state, snapshot, monitor),
            }
        });

    if let Some(pid) = state.inspected_pid {
        render_inspector_modal(ctx, pid, snapshot, state);
    }

    if let Some(pending) = state.pending_kill.clone() {
        render_kill_modal(ctx, &pending, &mut state.pending_kill, &mut action);
    }

    action
}

fn handle_shortcuts(ctx: &egui::Context, state: &mut UiState) {
    let typing = ctx.wants_keyboard_input();
    ctx.input(|i| {
        if i.key_pressed(egui::Key::Escape) {
            if state.pending_kill.is_some() {
                state.pending_kill = None;
            } else if state.inspected_pid.is_some() {
                state.inspected_pid = None;
            } else if !state.search_query.is_empty() {
                state.search_query.clear();
            }
            return;
        }
        if typing {
            return;
        }
        if i.key_pressed(egui::Key::Num1) {
            state.active_tab = ActiveTab::Overview;
        } else if i.key_pressed(egui::Key::Num2) {
            state.active_tab = ActiveTab::Processes;
        } else if i.key_pressed(egui::Key::Num3) {
            state.active_tab = ActiveTab::Storage;
        } else if i.key_pressed(egui::Key::Num4) {
            state.active_tab = ActiveTab::Network;
        } else if i.key_pressed(egui::Key::Num5) {
            state.active_tab = ActiveTab::Devices;
        } else if i.key_pressed(egui::Key::Num6) {
            state.active_tab = ActiveTab::System;
        } else if i.key_pressed(egui::Key::Space) {
            state.paused = !state.paused;
        } else if i.key_pressed(egui::Key::Slash) {
            state.active_tab = ActiveTab::Processes;
            state.focus_search = true;
        }
    });
}

fn render_top_bar(
    ui: &mut egui::Ui,
    logo: &TextureHandle,
    state: &mut UiState,
    proc_count: usize,
    disk_count: usize,
    battery: Option<&BatteryInfo>,
) {
    let avail_w = ui.available_width();
    let compact = avail_w < 1440.0;
    let logo_size = if avail_w < 700.0 { 36.0 } else { 44.0 };
    let storage_lbl = if avail_w < 900.0 {
        format!("DISCOS [{disk_count}]")
    } else {
        format!("ALMACENAMIENTO [{disk_count}]")
    };

    let render_controls = |ui: &mut egui::Ui, state: &mut UiState| {
        let pause_label = if state.paused { "REANUDAR" } else { "PAUSAR" };
        let pause_col = if state.paused { IRA_RED } else { TEXT_DIM };
        if ui
            .add(
                Button::new(RichText::new(pause_label).size(13.0).monospace().color(pause_col))
                    .fill(Color32::TRANSPARENT),
            )
            .clicked()
        {
            state.paused = !state.paused;
        }
        theme::draw_icon(
            ui,
            if state.paused { Icon::Play } else { Icon::Pause },
            13.0,
            pause_col,
        );

        ui.add_space(6.0);
        for &sec in &[5u64, 2, 1] {
            let active = state.refresh_secs == sec;
            let col = if active { IRA_VIOLET_HI } else { TEXT_DIM };
            if ui
                .add(
                    Button::new(
                        RichText::new(format!("{sec}S"))
                            .size(13.0)
                            .monospace()
                            .color(col),
                    )
                    .fill(Color32::TRANSPARENT),
                )
                .clicked()
            {
                state.refresh_secs = sec;
            }
        }

        if let Some(bat) = battery {
            ui.add_space(10.0);
            let bat_col = if bat.capacity_pct <= 20 {
                IRA_RED
            } else if bat.status == "Cargando" {
                IRA_VIOLET_HI
            } else {
                TEXT_DIM
            };
            let mut parts = vec![format!("{}%", bat.capacity_pct)];
            if avail_w >= 760.0 {
                if let Some(w) = bat.power_watts
                    && w > 0.2
                {
                    parts.push(format!("{w:.1}W"));
                }
                if let Some(mins) = bat.remaining_mins {
                    parts.push(format!("{}h {:02}m", mins / 60, mins % 60));
                }
            }
            ui.label(
                RichText::new(parts.join(" · "))
                    .size(12.5)
                    .monospace()
                    .color(bat_col),
            )
            .on_hover_text(format!("Estado: {}", bat.status));
            theme::draw_icon(ui, Icon::Battery, 15.0, bat_col);
        }
    };

    let render_tabs = |ui: &mut egui::Ui, state: &mut UiState| {
        tab_link(ui, &mut state.active_tab, ActiveTab::Overview, Icon::Cpu, "TELEMETRÍA");
        ui.add_space(8.0);
        tab_link(
            ui,
            &mut state.active_tab,
            ActiveTab::Processes,
            Icon::Processes,
            &format!("PROCESOS [{proc_count}]"),
        );
        ui.add_space(8.0);
        tab_link(ui, &mut state.active_tab, ActiveTab::Storage, Icon::Disk, &storage_lbl);
        ui.add_space(8.0);
        tab_link(ui, &mut state.active_tab, ActiveTab::Network, Icon::Network, "RED");
        ui.add_space(8.0);
        tab_link(ui, &mut state.active_tab, ActiveTab::Devices, Icon::Bluetooth, "DISPOSITIVOS");
        ui.add_space(8.0);
        tab_link(ui, &mut state.active_tab, ActiveTab::System, Icon::System, "SISTEMA");
    };

    ui.horizontal(|ui| {
        ui.image((logo.id(), Vec2::splat(logo_size)));
        ui.add_space(4.0);
        ui.label(
            RichText::new("PERIRAMANCE")
                .size(if avail_w < 700.0 { 14.5 } else { 16.0 })
                .monospace()
                .strong()
                .color(TEXT),
        );

        if !compact {
            ui.add_space(20.0);
            render_tabs(ui, state);
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            render_controls(ui, state);
        });
    });

    if compact {
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            render_tabs(ui, state);
        });
    }
}

fn tab_link(
    ui: &mut egui::Ui,
    active_tab: &mut ActiveTab,
    target: ActiveTab,
    icon: Icon,
    label: &str,
) {
    let selected = *active_tab == target;
    let color = if selected { TEXT } else { TEXT_DIM };
    let icon_col = if selected { IRA_VIOLET_HI } else { TEXT_DIM };
    let resp = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            theme::draw_icon(ui, icon, 14.0, icon_col);
            ui.add(
                Button::new(RichText::new(label).size(13.5).monospace().strong().color(color))
                    .fill(Color32::TRANSPARENT),
            )
        })
        .inner;
    if selected {
        let r = resp.rect;
        ui.painter().line_segment(
            [
                Pos2::new(r.left() - 22.0, r.bottom() + 2.0),
                Pos2::new(r.right() - 2.0, r.bottom() + 2.0),
            ],
            Stroke::new(2.0_f32, IRA_VIOLET),
        );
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
        ui.label(
            RichText::new(if ok { "OK" } else { "ERR" })
                .monospace()
                .strong()
                .color(accent),
        );
        ui.label(RichText::new(msg).color(TEXT));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("×").clicked() {
                *banner = None;
            }
        });
    });
    theme::draw_hairline_h(ui);
}

fn render_three_way(
    ui: &mut egui::Ui,
    a: impl FnOnce(&mut egui::Ui),
    b: impl FnOnce(&mut egui::Ui),
    c: impl FnOnce(&mut egui::Ui),
) {
    if ui.available_width() >= 860.0 {
        let pad_x: i8 = if ui.available_width() >= 1100.0 { 22 } else { 14 };
        let rects = ui.columns(3, |cols| {
            Frame::new()
                .inner_margin(Margin::symmetric(pad_x, 4))
                .show(&mut cols[0], a);
            Frame::new()
                .inner_margin(Margin::symmetric(pad_x, 4))
                .show(&mut cols[1], b);
            Frame::new()
                .inner_margin(Margin::symmetric(pad_x, 4))
                .show(&mut cols[2], c);
            (cols[0].min_rect(), cols[1].min_rect(), cols[2].min_rect())
        });
        draw_column_dividers(ui, &[rects.0, rects.1, rects.2]);
    } else {
        a(ui);
        ui.add_space(16.0);
        theme::draw_hairline_h(ui);
        ui.add_space(16.0);
        b(ui);
        ui.add_space(16.0);
        theme::draw_hairline_h(ui);
        ui.add_space(16.0);
        c(ui);
    }
}

fn render_two_way(
    ui: &mut egui::Ui,
    a: impl FnOnce(&mut egui::Ui),
    b: impl FnOnce(&mut egui::Ui),
) {
    if ui.available_width() >= 780.0 {
        let rects = ui.columns(2, |cols| {
            Frame::new()
                .inner_margin(Margin::symmetric(20, 4))
                .show(&mut cols[0], a);
            Frame::new()
                .inner_margin(Margin::symmetric(20, 4))
                .show(&mut cols[1], b);
            (cols[0].min_rect(), cols[1].min_rect())
        });
        draw_column_dividers(ui, &[rects.0, rects.1]);
    } else {
        a(ui);
        ui.add_space(16.0);
        theme::draw_hairline_h(ui);
        ui.add_space(16.0);
        b(ui);
    }
}

fn draw_accent_rule(ui: &mut egui::Ui, color: Color32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 2.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, color);
}

fn render_overview(
    ui: &mut egui::Ui,
    state: &mut UiState,
    snapshot: &SystemSnapshot,
    monitor: &SystemMonitor,
) {
    let hero_sz = if ui.available_width() < 960.0 { 36.0 } else { 44.0 };
    egui::ScrollArea::vertical().show(ui, |ui| {
        // Unified 3-column instrument layout: each pillar owns its hero metric + live 60s chart
        render_three_way(
            ui,
            |ui| {
                draw_accent_rule(ui, IRA_VIOLET_HI);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    theme::draw_icon(ui, Icon::Cpu, 15.0, IRA_VIOLET_HI);
                    ui.label(
                        RichText::new("CPU")
                            .size(13.5)
                            .monospace()
                            .strong()
                            .color(IRA_VIOLET_HI),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let temp_str = snapshot
                            .cpu_temp_celsius
                            .map(|t| format!("{t:.0}°C"))
                            .unwrap_or_else(|| "—".to_string());
                        let temp_col = snapshot
                            .cpu_temp_celsius
                            .filter(|&t| t >= 82.0)
                            .map(|_| IRA_RED)
                            .unwrap_or(TEXT_DIM);
                        ui.label(
                            RichText::new(format!("{:.2} GHz  ·  {temp_str}", snapshot.cpu_freq_ghz))
                                .size(12.5)
                                .monospace()
                                .color(temp_col),
                        );
                    });
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{:04.1}", snapshot.global_cpu))
                            .size(hero_sz)
                            .monospace()
                            .strong()
                            .color(TEXT),
                    );
                    ui.label(RichText::new("%").size(17.0).monospace().color(IRA_VIOLET_HI));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::BOTTOM), |ui| {
                        let right_meta = if cfg!(target_os = "windows") {
                            format!("UP {}", format_duration(snapshot.uptime_secs))
                        } else {
                            format!("LOAD {:.2}", snapshot.load_avg.0)
                        };
                        ui.label(
                            RichText::new(right_meta)
                                .size(12.0)
                                .monospace()
                                .color(TEXT_DIM),
                        );
                    });
                });
                ui.add_space(8.0);
                theme::draw_core_vu_meter(ui, &snapshot.per_core_cpu);

                ui.add_space(16.0);
                let (avg, peak) = monitor.cpu_history.stats();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("60S").size(12.0).monospace().color(TEXT_DIM));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("PROM {avg:.0}%  PICO {peak:.0}%"))
                                .size(12.0)
                                .monospace()
                                .color(IRA_VIOLET_HI),
                        );
                    });
                });
                theme::draw_metric_chart(
                    ui,
                    &ChartSpec {
                        primary: &monitor.cpu_history,
                        primary_color: IRA_VIOLET_HI,
                        secondary: None,
                        max_value: 100.0,
                        y_labels: ["100%".into(), "50%".into(), "0%".into()],
                        show_avg_line: true,
                        hover_unit: "%",
                        hover_scale: 1.0,
                    },
                );
            },
            |ui| {
                draw_accent_rule(ui, IRA_RED);
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    theme::draw_icon(ui, Icon::Gpu, 15.0, IRA_RED);
                    ui.label(
                        RichText::new("GPU")
                            .size(13.5)
                            .monospace()
                            .strong()
                            .color(IRA_RED),
                    );
                    if let Some(gpu) = &snapshot.gpu {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let mut meta = Vec::new();
                            if let Some(w) = gpu.power_watts {
                                meta.push(format!("{w:.1}W"));
                            }
                            if let Some(t) = gpu.temp_celsius {
                                meta.push(format!("{t:.0}°C"));
                            }
                            let hot = gpu.temp_celsius.is_some_and(|t| t >= 80.0);
                            ui.label(
                                RichText::new(meta.join(" · "))
                                    .size(12.5)
                                    .monospace()
                                    .color(if hot { IRA_RED } else { TEXT_DIM }),
                            );
                        });
                    }
                });
                ui.add_space(4.0);
                if let Some(gpu) = &snapshot.gpu {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{:04.1}", gpu.usage_percent))
                                .size(hero_sz)
                                .monospace()
                                .strong()
                                .color(TEXT),
                        );
                        ui.label(RichText::new("%").size(17.0).monospace().color(IRA_RED));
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
                            .size(12.5)
                            .monospace()
                            .color(TEXT_DIM),
                        );
                    } else {
                        theme::draw_thin_bar(ui, gpu.usage_percent, ui.available_width(), IRA_RED);
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Memoria compartida")
                                .size(12.5)
                                .monospace()
                                .color(TEXT_DIM),
                        );
                    }
                    ui.add(
                        egui::Label::new(
                            RichText::new(&gpu.name)
                                .size(12.0)
                                .monospace()
                                .color(TEXT_DIM),
                        )
                        .truncate(),
                    );
                } else {
                    ui.label(RichText::new("N/A").size(hero_sz).monospace().color(TEXT_DIM));
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Sin telemetría GPU")
                            .size(12.5)
                            .monospace()
                            .color(TEXT_DIM),
                    );
                }

                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("GPU + VRAM").size(12.0).monospace().color(TEXT_DIM));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let txt = if let Some(gpu) = &snapshot.gpu {
                            format!(
                                "VRAM {}  ·  {:.0}%",
                                format_bytes(gpu.vram_used_bytes),
                                gpu.usage_percent
                            )
                        } else {
                            "N/A".to_string()
                        };
                        ui.label(RichText::new(txt).size(12.0).monospace().color(IRA_RED));
                    });
                });
                let sec = snapshot
                    .gpu
                    .as_ref()
                    .filter(|g| g.vram_total_bytes > 0)
                    .map(|_| (&monitor.gpu_vram_history, IRA_LILAC));
                theme::draw_metric_chart(
                    ui,
                    &ChartSpec {
                        primary: &monitor.gpu_history,
                        primary_color: IRA_RED,
                        secondary: sec,
                        max_value: 100.0,
                        y_labels: ["100%".into(), "50%".into(), "0%".into()],
                        show_avg_line: false,
                        hover_unit: "%",
                        hover_scale: 1.0,
                    },
                );
            },
            |ui| {
                draw_accent_rule(ui, IRA_LILAC);
                ui.add_space(10.0);
                let mem_pct = snapshot.memory_percent();
                ui.horizontal(|ui| {
                    theme::draw_icon(ui, Icon::Ram, 15.0, IRA_LILAC);
                    ui.label(
                        RichText::new("MEMORIA")
                            .size(13.5)
                            .monospace()
                            .strong()
                            .color(IRA_LILAC),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "DISP {}",
                                format_bytes(snapshot.available_memory)
                            ))
                            .size(12.5)
                            .monospace()
                            .color(TEXT_DIM),
                        );
                    });
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{:04.1}", mem_pct))
                            .size(hero_sz)
                            .monospace()
                            .strong()
                            .color(TEXT),
                    );
                    ui.label(RichText::new("%").size(17.0).monospace().color(IRA_LILAC));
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
                    .size(12.5)
                    .monospace()
                    .color(TEXT_DIM),
                );
                ui.label(
                    RichText::new(format!(
                        "SWAP {} / {} ({:.0}%)",
                        format_bytes(snapshot.used_swap),
                        format_bytes(snapshot.total_swap),
                        snapshot.swap_percent()
                    ))
                    .size(12.0)
                    .monospace()
                    .color(TEXT_DIM),
                );

                ui.add_space(16.0);
                let total_gib = (snapshot.total_memory as f64 / (1024.0 * 1024.0 * 1024.0)) as f32;
                let half_gib = total_gib * 0.5;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("RAM · GiB").size(12.0).monospace().color(TEXT_DIM));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} libres",
                                format_bytes(snapshot.available_memory)
                            ))
                            .size(12.0)
                            .monospace()
                            .color(IRA_LILAC),
                        );
                    });
                });
                theme::draw_metric_chart(
                    ui,
                    &ChartSpec {
                        primary: &monitor.mem_history,
                        primary_color: IRA_LILAC,
                        secondary: None,
                        max_value: 100.0,
                        y_labels: [
                            format!("{total_gib:.0} GiB"),
                            format!("{half_gib:.0} GiB"),
                            "0 GiB".into(),
                        ],
                        show_avg_line: false,
                        hover_unit: " GiB",
                        hover_scale: total_gib / 100.0,
                    },
                );
            },
        );

        ui.add_space(18.0);
        theme::draw_hairline_h(ui);
        ui.add_space(14.0);

        // 3. Full-width Grouped Top Processes strip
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
        ui.add_space(8.0);

        let all_refs: Vec<&ProcessEntry> = snapshot.processes.iter().collect();
        let mut groups = build_groups(all_refs, snapshot.self_pid);
        sort_groups(&mut groups, state.sort);

        let row_w = ui.available_width();
        render_process_header_row(ui, row_w, state);
        for group in groups.into_iter().take(6) {
            render_group_rows(
                ui,
                row_w,
                &group,
                snapshot.self_pid,
                &mut state.expanded_groups,
                &mut state.inspected_pid,
                &mut state.pending_kill,
            );
        }
    });
}

fn render_storage(ui: &mut egui::Ui, snapshot: &SystemSnapshot, monitor: &SystemMonitor) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        let total_cap: u64 = snapshot.disks.iter().map(|d| d.total_bytes).sum();
        let total_used: u64 = snapshot.disks.iter().map(|d| d.used_bytes).sum();
        let total_free = total_cap.saturating_sub(total_used);
        let total_pct = if total_cap > 0 {
            (total_used as f64 / total_cap as f64 * 100.0) as f32
        } else {
            0.0
        };

        // 1. Storage Hero Row (responsive 3-way)
        render_three_way(
            ui,
            |ui| {
                ui.label(
                    RichText::new("CAPACIDAD TOTAL")
                        .size(13.5)
                        .monospace()
                        .color(TEXT_DIM),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{:04.1}", total_pct))
                            .size(40.0)
                            .monospace()
                            .strong()
                            .color(TEXT),
                    );
                    ui.label(
                        RichText::new("%")
                            .size(17.0)
                            .monospace()
                            .color(theme::metric_color(total_pct)),
                    );
                });
                ui.add_space(6.0);
                theme::draw_thin_bar(
                    ui,
                    total_pct,
                    ui.available_width(),
                    theme::metric_color(total_pct),
                );
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "{} usados  ·  {} libres",
                        format_bytes(total_used),
                        format_bytes(total_free)
                    ))
                    .size(12.5)
                    .monospace()
                    .color(TEXT_DIM),
                );
            },
            |ui| {
                ui.label(
                    RichText::new("ACTIVIDAD DE DISCO")
                        .size(13.5)
                        .monospace()
                        .color(TEXT_DIM),
                );
                ui.add_space(4.0);
                let read_mb = snapshot.disk_read_bps / (1024.0 * 1024.0);
                let write_mb = snapshot.disk_write_bps / (1024.0 * 1024.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{read_mb:.1}"))
                            .size(32.0)
                            .monospace()
                            .strong()
                            .color(IRA_VIOLET_HI),
                    );
                    ui.label(RichText::new("MB/s ↓").size(13.0).monospace().color(TEXT_DIM));
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(format!("{write_mb:.1}"))
                            .size(32.0)
                            .monospace()
                            .strong()
                            .color(IRA_RED),
                    );
                    ui.label(RichText::new("MB/s ↑").size(13.0).monospace().color(TEXT_DIM));
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Lectura (violeta)  ·  Escritura (rojo)")
                        .size(12.0)
                        .monospace()
                        .color(TEXT_DIM),
                );
            },
            |ui| {
                ui.label(
                    RichText::new("TEMPERATURA DISCO")
                        .size(13.5)
                        .monospace()
                        .color(TEXT_DIM),
                );
                ui.add_space(4.0);
                if let Some(temp) = snapshot.nvme_temp_celsius {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{temp:.0}"))
                                .size(40.0)
                                .monospace()
                                .strong()
                                .color(if temp >= 65.0 { IRA_RED } else { TEXT }),
                        );
                        ui.label(RichText::new("°C").size(17.0).monospace().color(IRA_LILAC));
                    });
                } else {
                    ui.label(RichText::new("—").size(40.0).monospace().color(TEXT_DIM));
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("{} volúmenes montados", snapshot.disks.len()))
                        .size(12.5)
                        .monospace()
                        .color(TEXT_DIM),
                );
            },
        );

        ui.add_space(18.0);
        theme::draw_hairline_h(ui);
        ui.add_space(14.0);

        // 2. Live Disk Read/Write MB/s Chart
        let (_, peak_r) = monitor.disk_read_history.stats();
        let (_, peak_w) = monitor.disk_write_history.stats();
        let io_max = peak_r.max(peak_w).max(10.0).ceil();
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("FLUJO DE DISCO · 60S (MB/s)")
                    .size(13.0)
                    .monospace()
                    .color(TEXT_DIM),
            );
            ui.add_space(16.0);
            ui.label(RichText::new("— LECTURA").size(12.5).monospace().color(IRA_VIOLET_HI));
            ui.add_space(8.0);
            ui.label(RichText::new("— ESCRITURA").size(12.5).monospace().color(IRA_RED));
        });
        theme::draw_metric_chart(
            ui,
            &ChartSpec {
                primary: &monitor.disk_read_history,
                primary_color: IRA_VIOLET_HI,
                secondary: Some((&monitor.disk_write_history, IRA_RED)),
                max_value: io_max,
                y_labels: [
                    format!("{io_max:.0} MB/s"),
                    format!("{:.0} MB/s", io_max * 0.5),
                    "0".into(),
                ],
                show_avg_line: false,
                hover_unit: " MB/s",
                hover_scale: 1.0,
            },
        );

        ui.add_space(18.0);
        theme::draw_hairline_h(ui);
        ui.add_space(14.0);

        // 3. Detailed Mounted Volumes
        ui.label(
            RichText::new("VOLÚMENES MONTADOS")
                .size(13.5)
                .monospace()
                .color(TEXT_DIM),
        );
        ui.add_space(10.0);

        for disk in &snapshot.disks {
            let pct = disk.usage_percent();
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(&disk.mount_point)
                        .size(15.0)
                        .monospace()
                        .strong()
                        .color(TEXT),
                );
                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!("{}  ·  {}", disk.fs_type, disk.device))
                        .size(13.0)
                        .monospace()
                        .color(TEXT_DIM),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} / {}   ({:.1}% · {} libres)",
                            format_bytes(disk.used_bytes),
                            format_bytes(disk.total_bytes),
                            pct,
                            format_bytes(disk.free_bytes())
                        ))
                        .size(13.0)
                        .monospace()
                        .color(theme::metric_color(pct)),
                    );
                });
            });
            ui.add_space(4.0);
            theme::draw_thin_bar(ui, pct, ui.available_width(), theme::metric_color(pct));
            ui.add_space(14.0);
        }

        theme::draw_hairline_h(ui);
        ui.add_space(14.0);

        // 4. Top Processes by Disk I/O
        ui.label(
            RichText::new("PROCESOS CON ACTIVIDAD DE DISCO")
                .size(13.5)
                .monospace()
                .color(TEXT_DIM),
        );
        ui.add_space(8.0);

        let mut io_procs: Vec<&ProcessEntry> = snapshot
            .processes
            .iter()
            .filter(|p| p.disk_read_bytes > 0 || p.disk_written_bytes > 0)
            .collect();
        io_procs.sort_by(|a, b| {
            (b.disk_read_bytes + b.disk_written_bytes)
                .cmp(&(a.disk_read_bytes + a.disk_written_bytes))
        });

        if io_procs.is_empty() {
            ui.label(
                RichText::new("Sin escritura/lectura destacable en el último intervalo.")
                    .size(13.5)
                    .color(TEXT_DIM),
            );
        } else {
            let row_w = ui.available_width();
            for p in io_procs.into_iter().take(8) {
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(row_w, 34.0), egui::Sense::hover());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::ZERO, BG_SUBTLE);
                }
                let left = Layout::left_to_right(Align::Center);
                let right = Layout::right_to_left(Align::Center);
                let name_w = (row_w - 340.0).max(140.0);

                cell(ui, rect, (0.0, 80.0), left, |ui| {
                    ui.label(
                        RichText::new(p.pid.to_string())
                            .size(13.0)
                            .monospace()
                            .color(TEXT_DIM),
                    );
                });
                cell(ui, rect, (90.0, name_w), left, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(&p.display_name).size(14.0).color(TEXT))
                            .truncate(),
                    );
                });
                cell(ui, rect, (row_w - 240.0, 115.0), right, |ui| {
                    ui.label(
                        RichText::new(format!("↓ {}", format_bytes(p.disk_read_bytes)))
                            .size(13.0)
                            .monospace()
                            .color(IRA_VIOLET_HI),
                    );
                });
                cell(ui, rect, (row_w - 115.0, 115.0), right, |ui| {
                    ui.label(
                        RichText::new(format!("↑ {}", format_bytes(p.disk_written_bytes)))
                            .size(13.0)
                            .monospace()
                            .color(IRA_RED),
                    );
                });
                ui.painter().line_segment(
                    [
                        Pos2::new(rect.left(), rect.bottom()),
                        Pos2::new(rect.right(), rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, HAIRLINE),
                );
            }
        }
    });
}

fn render_network(ui: &mut egui::Ui, snapshot: &SystemSnapshot, monitor: &SystemMonitor) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        let rx_mb = snapshot.net_rx_bps / (1024.0 * 1024.0);
        let tx_mb = snapshot.net_tx_bps / (1024.0 * 1024.0);

        render_three_way(
            ui,
            |ui| {
                ui.label(RichText::new("DESCARGA").size(13.5).monospace().color(TEXT_DIM));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{rx_mb:.2}"))
                            .size(40.0)
                            .monospace()
                            .strong()
                            .color(TEXT),
                    );
                    ui.label(RichText::new("MB/s ↓").size(15.0).monospace().color(IRA_VIOLET_HI));
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("SESIÓN {}", format_bytes(snapshot.session_rx_bytes)))
                        .size(12.5)
                        .monospace()
                        .color(TEXT_DIM),
                );
            },
            |ui| {
                ui.label(RichText::new("SUBIDA").size(13.5).monospace().color(TEXT_DIM));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{tx_mb:.2}"))
                            .size(40.0)
                            .monospace()
                            .strong()
                            .color(TEXT),
                    );
                    ui.label(RichText::new("MB/s ↑").size(15.0).monospace().color(IRA_RED));
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("SESIÓN {}", format_bytes(snapshot.session_tx_bytes)))
                        .size(12.5)
                        .monospace()
                        .color(TEXT_DIM),
                );
            },
            |ui| {
                ui.label(RichText::new("INTERFACES").size(13.5).monospace().color(TEXT_DIM));
                ui.add_space(4.0);
                ui.label(
                    RichText::new(snapshot.net_interfaces.len().to_string())
                        .size(40.0)
                        .monospace()
                        .strong()
                        .color(TEXT),
                );
                ui.add_space(6.0);
                let primary = snapshot
                    .net_interfaces
                    .first()
                    .map(|i| i.name.as_str())
                    .unwrap_or("Sin interfaces");
                ui.label(RichText::new(primary).size(12.5).monospace().color(IRA_LILAC));
            },
        );

        ui.add_space(18.0);
        theme::draw_hairline_h(ui);
        ui.add_space(14.0);

        let (_, peak_rx) = monitor.net_rx_history.stats();
        let (_, peak_tx) = monitor.net_tx_history.stats();
        let net_max = peak_rx.max(peak_tx).max(1.0).ceil();

        ui.horizontal(|ui| {
            ui.label(
                RichText::new("TRÁFICO DE RED · 60S (MB/s)")
                    .size(13.0)
                    .monospace()
                    .color(TEXT_DIM),
            );
            ui.add_space(16.0);
            ui.label(RichText::new("— DESCARGA").size(12.5).monospace().color(IRA_VIOLET_HI));
            ui.add_space(8.0);
            ui.label(RichText::new("— SUBIDA").size(12.5).monospace().color(IRA_RED));
        });
        theme::draw_metric_chart(
            ui,
            &ChartSpec {
                primary: &monitor.net_rx_history,
                primary_color: IRA_VIOLET_HI,
                secondary: Some((&monitor.net_tx_history, IRA_RED)),
                max_value: net_max,
                y_labels: [
                    format!("{net_max:.0} MB/s"),
                    format!("{:.1} MB/s", net_max * 0.5),
                    "0".into(),
                ],
                show_avg_line: false,
                hover_unit: " MB/s",
                hover_scale: 1.0,
            },
        );

        ui.add_space(18.0);
        theme::draw_hairline_h(ui);
        ui.add_space(14.0);

        ui.label(
            RichText::new("INTERFACES DE RED")
                .size(13.5)
                .monospace()
                .color(TEXT_DIM),
        );
        ui.add_space(8.0);

        if snapshot.net_interfaces.is_empty() {
            ui.label(
                RichText::new("No se detectaron interfaces de red activas.")
                    .size(13.5)
                    .color(TEXT_DIM),
            );
        } else {
            let row_w = ui.available_width();
            let show_totals = row_w >= 680.0;
            for iface in &snapshot.net_interfaces {
                let (rect, resp) =
                    ui.allocate_exact_size(Vec2::new(row_w, 36.0), egui::Sense::hover());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::ZERO, BG_SUBTLE);
                }
                let left = Layout::left_to_right(Align::Center);
                let right = Layout::right_to_left(Align::Center);
                let right_block = if show_totals { 450.0 } else { 230.0 };
                let name_w = (row_w - right_block - 12.0).max(90.0);

                cell(ui, rect, (0.0, name_w), left, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&iface.name)
                                .size(14.0)
                                .monospace()
                                .strong()
                                .color(TEXT),
                        )
                        .truncate(),
                    );
                });
                let rx_x = if show_totals { row_w - 450.0 } else { row_w - 230.0 };
                let tx_x = if show_totals { row_w - 335.0 } else { row_w - 115.0 };
                cell(ui, rect, (rx_x, 110.0), right, |ui| {
                    ui.label(
                        RichText::new(format!("↓ {:.2} MB/s", iface.rx_bps / (1024.0 * 1024.0)))
                            .size(13.0)
                            .monospace()
                            .color(IRA_VIOLET_HI),
                    );
                });
                cell(ui, rect, (tx_x, 110.0), right, |ui| {
                    ui.label(
                        RichText::new(format!("↑ {:.2} MB/s", iface.tx_bps / (1024.0 * 1024.0)))
                            .size(13.0)
                            .monospace()
                            .color(IRA_RED),
                    );
                });
                if show_totals {
                    cell(ui, rect, (row_w - 220.0, 105.0), right, |ui| {
                        ui.label(
                            RichText::new(format!("Σ↓ {}", format_bytes(iface.rx_bytes)))
                                .size(12.5)
                                .monospace()
                                .color(TEXT_DIM),
                        );
                    });
                    cell(ui, rect, (row_w - 105.0, 105.0), right, |ui| {
                        ui.label(
                            RichText::new(format!("Σ↑ {}", format_bytes(iface.tx_bytes)))
                                .size(12.5)
                                .monospace()
                                .color(TEXT_DIM),
                        );
                    });
                }
                ui.painter().line_segment(
                    [
                        Pos2::new(rect.left(), rect.bottom()),
                        Pos2::new(rect.right(), rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, HAIRLINE),
                );
            }
        }
    });
}

fn render_devices(
    ui: &mut egui::Ui,
    devices: &DevicesSnapshot,
    action: &mut Option<UiAction>,
) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("GESTIÓN DE DISPOSITIVOS")
                    .size(16.0)
                    .monospace()
                    .strong()
                    .color(TEXT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.horizontal(|ui| {
                    theme::draw_icon(ui, Icon::Refresh, 14.0, IRA_VIOLET_HI);
                    if ui
                        .add(
                            Button::new(
                                RichText::new("ACTUALIZAR")
                                    .size(12.5)
                                    .monospace()
                                    .color(IRA_VIOLET_HI),
                            )
                            .fill(Color32::TRANSPARENT),
                        )
                        .clicked()
                    {
                        *action = Some(UiAction::Device(DeviceAction::Refresh));
                    }
                });
            });
        });

        ui.add_space(10.0);
        theme::draw_hairline_h(ui);
        ui.add_space(16.0);

        let mut left_action = None;
        let mut right_action = None;
        render_two_way(
            ui,
            |ui| {
                let action = &mut left_action;
                ui.horizontal(|ui| {
                    theme::draw_icon(ui, Icon::Bluetooth, 15.0, IRA_VIOLET_HI);
                    ui.label(
                        RichText::new("BLUETOOTH")
                            .size(13.5)
                            .monospace()
                            .strong()
                            .color(IRA_VIOLET_HI),
                    );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if devices.bt_available {
                                let pwr_label = if devices.bt_powered {
                                    "APAGAR"
                                } else {
                                    "ENCENDER"
                                };
                                let pwr_col = if devices.bt_powered {
                                    IRA_RED
                                } else {
                                    IRA_VIOLET_HI
                                };
                                if ui
                                    .add(
                                        Button::new(
                                            RichText::new(pwr_label)
                                                .size(12.0)
                                                .monospace()
                                                .color(pwr_col),
                                        )
                                        .fill(Color32::TRANSPARENT),
                                    )
                                    .clicked()
                                {
                                    *action = Some(UiAction::Device(DeviceAction::BtSetPower(
                                        !devices.bt_powered,
                                    )));
                                }
                                ui.add_space(8.0);
                                let scan_txt = if devices.bt_scanning {
                                    "ESCANEANDO..."
                                } else if cfg!(target_os = "windows") {
                                    "CONFIGURACIÓN"
                                } else {
                                    "ESCANEAR (8S)"
                                };
                                if devices.bt_powered
                                    && ui
                                        .add_enabled(
                                            !devices.bt_scanning,
                                            Button::new(
                                                RichText::new(scan_txt)
                                                    .size(12.0)
                                                    .monospace()
                                                    .color(IRA_LILAC),
                                            )
                                            .fill(Color32::TRANSPARENT),
                                        )
                                        .clicked()
                                {
                                    *action = Some(UiAction::Device(DeviceAction::BtScan));
                                }
                            }
                        });
                    });

                    ui.add_space(10.0);

                    if !devices.bt_available {
                        ui.label(
                            RichText::new("Adaptador Bluetooth no disponible o servicio detenido.")
                                .size(13.0)
                                .color(TEXT_DIM),
                        );
                    } else if !devices.bt_powered {
                        ui.label(
                            RichText::new("Bluetooth apagado. Pulsa ENCENDER para gestionar dispositivos.")
                                .size(13.0)
                                .color(TEXT_DIM),
                        );
                    } else if devices.bt_devices.is_empty() {
                        ui.label(
                            RichText::new("Sin dispositivos Bluetooth registrados. Pulsa ESCANEAR.")
                                .size(13.0)
                                .color(TEXT_DIM),
                        );
                    } else {
                        for dev in &devices.bt_devices {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(&dev.name)
                                                .size(14.0)
                                                .strong()
                                                .color(if dev.connected { TEXT } else { TEXT_DIM }),
                                        );
                                        if let Some(bat) = dev.battery_pct {
                                            ui.label(
                                                RichText::new(format!("BAT {bat}%"))
                                                    .size(11.5)
                                                    .monospace()
                                                    .color(if bat <= 20 { IRA_RED } else { IRA_LILAC }),
                                            );
                                        }
                                    });
                                    let status = if dev.connected {
                                        "Conectado"
                                    } else if dev.paired {
                                        "Emparejado"
                                    } else {
                                        "Disponible"
                                    };
                                    ui.label(
                                        RichText::new(format!(
                                            "{}  ·  {}  ·  {}",
                                            status, dev.icon_kind, dev.mac
                                        ))
                                        .size(11.5)
                                        .monospace()
                                        .color(if dev.connected { IRA_VIOLET_HI } else { TEXT_DIM }),
                                    );
                                });

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if dev.paired
                                            && ui
                                                .add(
                                                    Button::new(
                                                        RichText::new("OLVIDAR")
                                                            .size(11.5)
                                                            .monospace()
                                                            .color(TEXT_DIM),
                                                    )
                                                    .fill(Color32::TRANSPARENT),
                                                )
                                                .clicked()
                                        {
                                            *action = Some(UiAction::Device(
                                                DeviceAction::BtRemove(dev.mac.clone()),
                                            ));
                                        }
                                        ui.add_space(6.0);
                                        if dev.connected {
                                            if ui
                                                .add(
                                                    Button::new(
                                                        RichText::new("DESCONECTAR")
                                                            .size(12.0)
                                                            .monospace()
                                                            .color(IRA_RED),
                                                    )
                                                    .fill(Color32::TRANSPARENT),
                                                )
                                                .clicked()
                                            {
                                                *action = Some(UiAction::Device(
                                                    DeviceAction::BtDisconnect(dev.mac.clone()),
                                                ));
                                            }
                                        } else if dev.paired {
                                            if ui
                                                .add(
                                                    Button::new(
                                                        RichText::new("CONECTAR")
                                                            .size(12.0)
                                                            .monospace()
                                                            .color(IRA_VIOLET_HI),
                                                    )
                                                    .fill(Color32::TRANSPARENT),
                                                )
                                                .clicked()
                                            {
                                                *action = Some(UiAction::Device(
                                                    DeviceAction::BtConnect(dev.mac.clone()),
                                                ));
                                            }
                                        } else if ui
                                            .add(
                                                Button::new(
                                                    RichText::new("EMPAREJAR")
                                                        .size(12.0)
                                                        .monospace()
                                                        .color(IRA_VIOLET_HI),
                                                )
                                                .fill(Color32::TRANSPARENT),
                                            )
                                            .clicked()
                                        {
                                            *action = Some(UiAction::Device(
                                                DeviceAction::BtPairAndConnect(dev.mac.clone()),
                                            ));
                                        }
                                    },
                                );
                            });
                            ui.add_space(6.0);
                            theme::draw_hairline_h(ui);
                            ui.add_space(6.0);
                        }
                    }
            },
            |ui| {
                let action = &mut right_action;
                ui.horizontal(|ui| {
                    theme::draw_icon(ui, Icon::Disk, 15.0, IRA_VIOLET_HI);
                    ui.label(
                        RichText::new("UNIDADES EXTERNAS (USB / CABLE)")
                            .size(13.5)
                            .monospace()
                            .strong()
                            .color(IRA_VIOLET_HI),
                    );
                });
                    ui.add_space(8.0);

                    if devices.removable_drives.is_empty() {
                        ui.label(
                            RichText::new("Sin pendrives ni discos externos conectados.")
                                .size(13.0)
                                .color(TEXT_DIM),
                        );
                    } else {
                        for drive in &devices.removable_drives {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(format!("{}  ({})", drive.model, drive.size))
                                            .size(14.0)
                                            .strong()
                                            .color(TEXT),
                                    );
                                    let dev_label = if cfg!(target_os = "windows")
                                        || drive.device.contains(':')
                                        || drive.device.starts_with('/')
                                    {
                                        drive.device.clone()
                                    } else {
                                        format!("/dev/{}", drive.device)
                                    };
                                    let sub = match &drive.mount_point {
                                        Some(mp) => format!("{dev_label}  ·  {mp}"),
                                        None => format!("{dev_label}  ·  Sin montar"),
                                    };
                                    ui.label(
                                        RichText::new(sub)
                                            .size(11.5)
                                            .monospace()
                                            .color(TEXT_DIM),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add(
                                                Button::new(
                                                    RichText::new("EXPULSAR")
                                                        .size(12.0)
                                                        .monospace()
                                                        .color(IRA_RED),
                                                )
                                                .fill(Color32::TRANSPARENT),
                                            )
                                            .clicked()
                                        {
                                            *action = Some(UiAction::Device(
                                                DeviceAction::EjectDrive {
                                                    device: drive.device.clone(),
                                                    parent_disk: drive.parent_disk.clone(),
                                                },
                                            ));
                                        }
                                        ui.add_space(6.0);
                                        if let Some(mp) = &drive.mount_point {
                                            if ui
                                                .add(
                                                    Button::new(
                                                        RichText::new("ABRIR")
                                                            .size(12.0)
                                                            .monospace()
                                                            .color(IRA_VIOLET_HI),
                                                    )
                                                    .fill(Color32::TRANSPARENT),
                                                )
                                                .clicked()
                                            {
                                                *action = Some(UiAction::Device(
                                                    DeviceAction::OpenPath(mp.clone()),
                                                ));
                                            }
                                        } else if ui
                                            .add(
                                                Button::new(
                                                    RichText::new("MONTAR")
                                                        .size(12.0)
                                                        .monospace()
                                                        .color(IRA_VIOLET_HI),
                                                )
                                                .fill(Color32::TRANSPARENT),
                                            )
                                            .clicked()
                                        {
                                            *action = Some(UiAction::Device(
                                                DeviceAction::MountDrive(drive.device.clone()),
                                            ));
                                        }
                                    },
                                );
                            });
                            ui.add_space(6.0);
                            theme::draw_hairline_h(ui);
                            ui.add_space(6.0);
                        }
                    }

                    ui.add_space(14.0);
                    theme::draw_hairline_h(ui);
                    ui.add_space(14.0);

                    ui.horizontal(|ui| {
                        theme::draw_icon(ui, Icon::Usb, 15.0, IRA_VIOLET_HI);
                        ui.label(
                            RichText::new(format!(
                                "PERIFÉRICOS POR CABLE ({})",
                                devices.usb_devices.len()
                            ))
                            .size(13.5)
                            .monospace()
                            .strong()
                            .color(IRA_VIOLET_HI),
                        );
                    });
                    ui.add_space(8.0);

                    if devices.usb_devices.is_empty() {
                        ui.label(
                            RichText::new("Sin periféricos USB detectados.")
                                .size(13.0)
                                .color(TEXT_DIM),
                        );
                    } else {
                        for usb in &devices.usb_devices {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(&usb.name)
                                            .size(13.5)
                                            .strong()
                                            .color(TEXT),
                                    );
                                    let meta = if usb.manufacturer.is_empty() {
                                        format!("Puerto {}", usb.port)
                                    } else {
                                        format!("{}  ·  Puerto {}", usb.manufacturer, usb.port)
                                    };
                                    ui.label(
                                        RichText::new(meta)
                                            .size(11.5)
                                            .monospace()
                                            .color(TEXT_DIM),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new(&usb.speed_label)
                                                .size(12.0)
                                                .monospace()
                                                .color(IRA_LILAC),
                                        );
                                    },
                                );
                            });
                            ui.add_space(6.0);
                            theme::draw_hairline_h(ui);
                            ui.add_space(6.0);
                        }
                    }
            },
        );
        if let Some(a) = left_action.or(right_action) {
            *action = Some(a);
        }
    });
}

fn info_row(ui: &mut egui::Ui, label: &str, value: &str) {
    if value.is_empty() {
        return;
    }
    ui.horizontal(|ui| {
        ui.add_sized(
            [140.0, 22.0],
            egui::Label::new(RichText::new(label).size(12.5).monospace().color(TEXT_DIM)),
        );
        ui.add(
            egui::Label::new(RichText::new(value).size(13.5).monospace().color(TEXT)).wrap(),
        );
    });
    ui.add_space(2.0);
}

fn render_system_info(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    state: &mut UiState,
    snapshot: &SystemSnapshot,
    monitor: &SystemMonitor,
) {
    let info = &monitor.info;
    let primary_ip = info
        .ip_addresses
        .iter()
        .find(|a| a.state == "UP" && !a.ipv4.is_empty())
        .or_else(|| info.ip_addresses.iter().find(|a| !a.ipv4.is_empty()))
        .and_then(|a| a.ipv4.first())
        .map(|cidr| cidr.split('/').next().unwrap_or(cidr).to_string());

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.horizontal(|ui| {
            let title = if !info.model.is_empty() {
                format!("{} · {}", info.model, info.hostname)
            } else {
                info.hostname.clone()
            };
            ui.label(
                RichText::new(title)
                    .size(18.0)
                    .monospace()
                    .strong()
                    .color(TEXT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        Button::new(
                            RichText::new("COPIAR RESUMEN")
                                .size(12.5)
                                .monospace()
                                .color(IRA_VIOLET_HI),
                        )
                        .fill(Color32::TRANSPARENT),
                    )
                    .clicked()
                {
                    let summary = format!(
                        "Host: {}\nEquipo: {} {}\nOS: {} (Kernel {})\nCPU: {} ({}C/{}T)\nRAM: {}\nGPU: {}\nIP: {}\nGateway: {}",
                        info.hostname,
                        info.vendor,
                        info.model,
                        info.os_name,
                        info.kernel,
                        info.cpu_brand,
                        info.physical_cores,
                        info.logical_cores,
                        format_bytes(snapshot.total_memory),
                        info.gpus.join(", "),
                        primary_ip.as_deref().unwrap_or("—"),
                        info.gateway.as_deref().unwrap_or("—"),
                    );
                    ctx.copy_text(summary);
                    state.status_banner = Some((true, "Resumen del sistema copiado.".into()));
                }
            });
        });

        ui.add_space(12.0);
        theme::draw_hairline_h(ui);
        ui.add_space(16.0);

        render_two_way(
            ui,
            |ui| {
                ui.horizontal(|ui| {
                    theme::draw_icon(ui, Icon::System, 15.0, IRA_VIOLET_HI);
                    ui.label(
                        RichText::new("SISTEMA OPERATIVO")
                            .size(13.0)
                            .monospace()
                            .strong()
                            .color(IRA_VIOLET_HI),
                    );
                });
                    ui.add_space(8.0);
                    let os_label = if cfg!(target_os = "windows") {
                        "SISTEMA"
                    } else {
                        "DISTRIBUCIÓN"
                    };
                    let kernel_label = if cfg!(target_os = "windows") {
                        "COMPILACIÓN"
                    } else {
                        "KERNEL"
                    };
                    info_row(ui, os_label, &info.os_name);
                    info_row(ui, kernel_label, &info.kernel);
                    info_row(ui, "ARQUITECTURA", &info.arch);
                    info_row(ui, "HOSTNAME", &info.hostname);
                    info_row(ui, "ENCENDIDO", &format_duration(snapshot.uptime_secs));
                    info_row(ui, "USUARIO / SHELL", &format!("{} · {}", info.user, info.shell));
                    info_row(
                        ui,
                        "SESIÓN GRÁFICA",
                        &format!("{} ({})", info.desktop_env, info.session_type),
                    );

                    ui.add_space(16.0);
                    theme::draw_hairline_h(ui);
                    ui.add_space(14.0);

                    ui.horizontal(|ui| {
                        theme::draw_icon(ui, Icon::Cpu, 15.0, IRA_VIOLET_HI);
                        ui.label(
                            RichText::new("HARDWARE")
                                .size(13.0)
                                .monospace()
                                .strong()
                                .color(IRA_VIOLET_HI),
                        );
                    });
                    ui.add_space(8.0);
                    if !info.vendor.is_empty() || !info.model.is_empty() {
                        info_row(
                            ui,
                            "EQUIPO",
                            &format!("{} {}", info.vendor, info.model).trim().to_string(),
                        );
                    }
                    if !info.board.is_empty() || !info.bios_version.is_empty() {
                        info_row(
                            ui,
                            "PLACA / BIOS",
                            &format!("{} · BIOS {}", info.board, info.bios_version),
                        );
                    }
                    info_row(ui, "PROCESADOR", &info.cpu_brand);
                    info_row(
                        ui,
                        "NÚCLEOS",
                        &format!(
                            "{} físicos / {} hilos",
                            info.physical_cores, info.logical_cores
                        ),
                    );
                    info_row(
                        ui,
                        "MEMORIA",
                        &format!(
                            "{} RAM · {} Swap",
                            format_bytes(snapshot.total_memory),
                            format_bytes(snapshot.total_swap)
                        ),
                    );
                    for (idx, gpu) in info.gpus.iter().enumerate() {
                        let lbl = if idx == 0 { "GPU" } else { "GPU 2" };
                        info_row(ui, lbl, gpu);
                    }
                    for (dev, model) in &info.storage_models {
                        info_row(ui, &format!("DISCO {dev}"), model);
                    }
            },
            |ui| {
                ui.horizontal(|ui| {
                    theme::draw_icon(ui, Icon::Network, 15.0, IRA_VIOLET_HI);
                    ui.label(
                        RichText::new("RED E IP")
                            .size(13.0)
                            .monospace()
                            .strong()
                            .color(IRA_VIOLET_HI),
                    );
                        if let Some(ip) = &primary_ip {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .add(
                                        Button::new(
                                            RichText::new("COPIAR IP")
                                                .size(12.0)
                                                .monospace()
                                                .color(IRA_LILAC),
                                        )
                                        .fill(Color32::TRANSPARENT),
                                    )
                                    .clicked()
                                {
                                    ctx.copy_text(ip.clone());
                                    state.status_banner = Some((true, format!("IP {ip} copiada.")));
                                }
                            });
                        }
                    });
                    ui.add_space(6.0);

                    ui.label(
                        RichText::new(primary_ip.as_deref().unwrap_or("Sin IP local"))
                            .size(32.0)
                            .monospace()
                            .strong()
                            .color(if primary_ip.is_some() { TEXT } else { TEXT_DIM }),
                    );
                    ui.add_space(10.0);

                    if let Some(gw) = &info.gateway {
                        info_row(ui, "GATEWAY", gw);
                    }
                    if !info.dns_servers.is_empty() {
                        info_row(ui, "DNS", &info.dns_servers.join(", "));
                    }

                    if !info.ip_addresses.is_empty() {
                        ui.add_space(8.0);
                        for net in &info.ip_addresses {
                            let state_col = if net.state == "UP" {
                                IRA_VIOLET_HI
                            } else {
                                TEXT_DIM
                            };
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&net.iface)
                                        .size(13.5)
                                        .monospace()
                                        .strong()
                                        .color(TEXT),
                                );
                                ui.label(
                                    RichText::new(&net.state)
                                        .size(12.0)
                                        .monospace()
                                        .color(state_col),
                                );
                                if !net.mac.is_empty() {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                RichText::new(&net.mac)
                                                    .size(12.0)
                                                    .monospace()
                                                    .color(TEXT_DIM),
                                            );
                                        },
                                    );
                                }
                            });
                            if !net.ipv4.is_empty() {
                                ui.label(
                                    RichText::new(format!("  IPv4  {}", net.ipv4.join("  ")))
                                        .size(12.5)
                                        .monospace()
                                        .color(IRA_LILAC),
                                );
                            }
                            if !net.ipv6.is_empty() {
                                ui.label(
                                    RichText::new(format!("  IPv6  {}", net.ipv6.join("  ")))
                                        .size(11.5)
                                        .monospace()
                                        .color(TEXT_DIM),
                                );
                            }
                            ui.add_space(6.0);
                        }
                    }

                    ui.add_space(14.0);
                    theme::draw_hairline_h(ui);
                    ui.add_space(14.0);

                    ui.horizontal(|ui| {
                        theme::draw_icon(ui, Icon::Usb, 15.0, IRA_VIOLET_HI);
                        ui.label(
                            RichText::new("DISPOSITIVOS I/O (USB)")
                                .size(13.0)
                                .monospace()
                                .strong()
                                .color(IRA_VIOLET_HI),
                        );
                    });
                    ui.add_space(8.0);
                    if info.usb_devices.is_empty() {
                        ui.label(
                            RichText::new("Sin periféricos USB detectados.")
                                .size(13.0)
                                .color(TEXT_DIM),
                        );
                    } else {
                        for dev in &info.usb_devices {
                            ui.label(
                                RichText::new(format!("— {dev}"))
                                    .size(13.0)
                                    .monospace()
                                    .color(TEXT),
                            );
                        }
                    }
            },
        );
    });
}

fn render_processes(ui: &mut egui::Ui, state: &mut UiState, snapshot: &SystemSnapshot) {
    ui.horizontal_wrapped(|ui| {
        theme::draw_icon(ui, Icon::Search, 15.0, TEXT_DIM);
        let search_w = (ui.available_width() * 0.35).clamp(160.0, 260.0);
        let search_resp = ui.add(
            egui::TextEdit::singleline(&mut state.search_query)
                .desired_width(search_w)
                .hint_text("Filtrar nombre, ruta o PID (/)..."),
        );
        if state.focus_search {
            search_resp.request_focus();
            state.focus_search = false;
        }
        ui.add_space(6.0);
        ui.checkbox(&mut state.only_my_processes, "Solo míos");
        ui.checkbox(&mut state.group_processes, "Agrupar");
        if state.sort.is_some()
            && ui
                .add(
                    Button::new(
                        RichText::new("RESTABLECER ORDEN")
                            .size(12.0)
                            .monospace()
                            .color(TEXT_DIM),
                    )
                    .fill(Color32::TRANSPARENT),
                )
                .clicked()
        {
            state.sort = None;
        }
    });

    ui.add_space(12.0);
    let row_w = ui.available_width();
    render_process_header_row(ui, row_w, state);

    let query = state.search_query.trim().to_ascii_lowercase();
    let mut rows: Vec<&ProcessEntry> = snapshot
        .processes
        .iter()
        .filter(|p| {
            if state.only_my_processes
                && let (Some(cur), Some(uid)) = (&snapshot.current_uid, &p.uid)
                && cur != uid
            {
                return false;
            }
            if query.is_empty() {
                return true;
            }
            p.display_name.to_ascii_lowercase().contains(&query)
                || p.detail.to_ascii_lowercase().contains(&query)
                || p.pid.to_string().contains(&query)
        })
        .collect();

    if state.group_processes {
        let mut groups = build_groups(rows, snapshot.self_pid);
        sort_groups(&mut groups, state.sort);

        egui::ScrollArea::vertical().show(ui, |ui| {
            let scroll_w = ui.available_width();
            for group in groups.into_iter().take(200) {
                render_group_rows(
                    ui,
                    scroll_w,
                    &group,
                    snapshot.self_pid,
                    &mut state.expanded_groups,
                    &mut state.inspected_pid,
                    &mut state.pending_kill,
                );
            }
        });
    } else {
        sort_rows(&mut rows, state.sort);

        egui::ScrollArea::vertical().show(ui, |ui| {
            let scroll_w = ui.available_width();
            for proc in rows.into_iter().take(250) {
                render_single_row(
                    ui,
                    scroll_w,
                    proc,
                    snapshot.self_pid,
                    false,
                    &mut state.inspected_pid,
                    &mut state.pending_kill,
                );
            }
        });
    }
}

fn draw_column_dividers(ui: &mut egui::Ui, rects: &[Rect]) {
    if rects.len() < 2 {
        return;
    }
    let top = rects.iter().map(|r| r.top()).fold(f32::INFINITY, f32::min);
    let bottom = rects.iter().map(|r| r.bottom()).fold(f32::NEG_INFINITY, f32::max);
    let painter = ui.painter();
    let div_col = Color32::from_rgb(42, 42, 56);
    for pair in rects.windows(2) {
        let x = (pair[0].right() + pair[1].left()) * 0.5;
        painter.line_segment(
            [Pos2::new(x, top + 2.0), Pos2::new(x, bottom - 2.0)],
            Stroke::new(1.0_f32, div_col),
        );
    }
}

fn sort_groups(groups: &mut [ProcessGroup<'_>], sort: Option<(SortColumn, bool)>) {
    let (col, desc) = sort.unwrap_or((SortColumn::Memory, true));
    groups.sort_by(|a, b| {
        let ord = match col {
            SortColumn::Cpu => a
                .total_cpu
                .partial_cmp(&b.total_cpu)
                .unwrap_or(std::cmp::Ordering::Equal),
            SortColumn::Gpu => a.total_gpu_vram.cmp(&b.total_gpu_vram).then_with(|| {
                a.total_gpu_pct
                    .partial_cmp(&b.total_gpu_pct)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
            SortColumn::Memory => a.total_mem.cmp(&b.total_mem),
            SortColumn::Name => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
            SortColumn::Pid => a
                .members
                .first()
                .map(|p| p.pid)
                .cmp(&b.members.first().map(|p| p.pid)),
            SortColumn::Status => a.members.len().cmp(&b.members.len()),
        };
        if desc { ord.reverse() } else { ord }
    });
}

fn sort_rows(rows: &mut [&ProcessEntry], sort: Option<(SortColumn, bool)>) {
    let (col, desc) = sort.unwrap_or((SortColumn::Memory, true));
    rows.sort_by(|a, b| {
        let ord = match col {
            SortColumn::Cpu => a
                .cpu_usage
                .partial_cmp(&b.cpu_usage)
                .unwrap_or(std::cmp::Ordering::Equal),
            SortColumn::Gpu => a.gpu_vram_bytes.cmp(&b.gpu_vram_bytes).then_with(|| {
                a.gpu_percent
                    .partial_cmp(&b.gpu_percent)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
            SortColumn::Memory => a.memory_bytes.cmp(&b.memory_bytes),
            SortColumn::Name => a
                .display_name
                .to_ascii_lowercase()
                .cmp(&b.display_name.to_ascii_lowercase()),
            SortColumn::Pid => a.pid.cmp(&b.pid),
            SortColumn::Status => a.status_label.cmp(&b.status_label),
        };
        if desc { ord.reverse() } else { ord }
    });
}

struct TableCols {
    pid: Option<(f32, f32)>,
    name: (f32, f32),
    cpu: (f32, f32),
    gpu: Option<(f32, f32)>,
    ram: (f32, f32),
    status: Option<(f32, f32)>,
    action: (f32, f32),
}

fn compute_cols(total_w: f32) -> TableCols {
    let show_pid = total_w >= 540.0;
    let show_gpu = total_w >= 660.0;
    let show_status = total_w >= 780.0;

    let pid_w = if show_pid { 76.0 } else { 0.0 };
    let cpu_w = 76.0;
    let gpu_w = if show_gpu { 100.0 } else { 0.0 };
    let ram_w = 102.0;
    let status_w = if show_status { 80.0 } else { 0.0 };
    let action_w = 114.0;
    let gap = 12.0;

    let mut fixed = cpu_w + ram_w + action_w + gap * 3.0;
    if show_pid {
        fixed += pid_w + gap;
    }
    if show_gpu {
        fixed += gpu_w + gap;
    }
    if show_status {
        fixed += status_w + gap;
    }
    let name_w = (total_w - fixed).max(100.0);

    let mut x = 0.0;
    let pid = if show_pid {
        let c = (x, pid_w);
        x += pid_w + gap;
        Some(c)
    } else {
        None
    };
    let name = (x, name_w);
    x += name_w + gap;
    let cpu = (x, cpu_w);
    x += cpu_w + gap;
    let gpu = if show_gpu {
        let c = (x, gpu_w);
        x += gpu_w + gap;
        Some(c)
    } else {
        None
    };
    let ram = (x, ram_w);
    x += ram_w + gap;
    let status = if show_status {
        let c = (x, status_w);
        x += status_w + gap;
        Some(c)
    } else {
        None
    };
    let action = (x, action_w);

    TableCols {
        pid,
        name,
        cpu,
        gpu,
        ram,
        status,
        action,
    }
}

fn cell(
    ui: &mut egui::Ui,
    row_rect: Rect,
    (x, w): (f32, f32),
    layout: Layout,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let rect = Rect::from_min_size(
        Pos2::new(row_rect.left() + x, row_rect.top()),
        Vec2::new(w, row_rect.height()),
    );
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(layout), add_contents);
}

fn format_gpu_cell(pct: f32, vram: u64) -> (String, Color32) {
    if vram > 0 && pct > 0.0 {
        (format!("{} · {:.0}%", format_bytes(vram), pct), IRA_RED)
    } else if vram > 0 {
        (format_bytes(vram), IRA_RED)
    } else if pct > 0.0 {
        (format!("{pct:.0}%"), IRA_RED)
    } else {
        ("—".to_string(), TEXT_DIM)
    }
}

fn header_sort_button(ui: &mut egui::Ui, state: &mut UiState, col: SortColumn, label: &str) {
    let (text, color) = match state.sort {
        Some((c, true)) if c == col => (format!("{label} ↓"), IRA_VIOLET_HI),
        Some((c, false)) if c == col => (format!("{label} ↑"), IRA_VIOLET_HI),
        _ => (label.to_string(), TEXT_DIM),
    };
    if ui
        .add(
            Button::new(RichText::new(text).size(12.5).monospace().strong().color(color))
                .fill(Color32::TRANSPARENT),
        )
        .clicked()
    {
        state.toggle_sort(col);
    }
}

fn render_process_header_row(ui: &mut egui::Ui, row_w: f32, state: &mut UiState) {
    let cols = compute_cols(row_w);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(row_w, 28.0), egui::Sense::hover());
    let left = Layout::left_to_right(Align::Center);
    let right = Layout::right_to_left(Align::Center);

    if let Some(c) = cols.pid {
        cell(ui, rect, c, left, |ui| {
            header_sort_button(ui, state, SortColumn::Pid, "PID");
        });
    }
    cell(ui, rect, cols.name, left, |ui| {
        header_sort_button(ui, state, SortColumn::Name, "PROCESO");
    });
    cell(ui, rect, cols.cpu, right, |ui| {
        header_sort_button(ui, state, SortColumn::Cpu, "CPU");
    });
    if let Some(c) = cols.gpu {
        cell(ui, rect, c, right, |ui| {
            header_sort_button(ui, state, SortColumn::Gpu, "GPU");
        });
    }
    cell(ui, rect, cols.ram, right, |ui| {
        header_sort_button(ui, state, SortColumn::Memory, "RAM");
    });
    if let Some(c) = cols.status {
        cell(ui, rect, c, right, |ui| {
            header_sort_button(ui, state, SortColumn::Status, "ESTADO");
        });
    }
    theme::draw_hairline_h(ui);
}

fn render_group_rows(
    ui: &mut egui::Ui,
    row_w: f32,
    group: &ProcessGroup<'_>,
    self_pid: u32,
    expanded: &mut HashSet<String>,
    inspected_pid: &mut Option<u32>,
    pending_kill: &mut Option<PendingKill>,
) {
    if group.members.len() == 1 {
        render_single_row(
            ui,
            row_w,
            group.members[0],
            self_pid,
            false,
            inspected_pid,
            pending_kill,
        );
        return;
    }

    let is_open = expanded.contains(&group.key);
    let cols = compute_cols(row_w);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, 46.0), egui::Sense::hover());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, BG_SUBTLE);
    }

    let left = Layout::left_to_right(Align::Center);
    let right = Layout::right_to_left(Align::Center);
    let count = group.members.len();

    if let Some(c) = cols.pid {
        cell(ui, rect, c, left, |ui| {
            let arrow = if is_open { "▾" } else { "▸" };
            if ui
                .add(
                    Button::new(
                        RichText::new(format!("{arrow} {count}x"))
                            .size(13.0)
                            .monospace()
                            .strong()
                            .color(IRA_VIOLET_HI),
                    )
                    .fill(Color32::TRANSPARENT),
                )
                .clicked()
            {
                if is_open {
                    expanded.remove(&group.key);
                } else {
                    expanded.insert(group.key.clone());
                }
            }
        });
    }

    cell(ui, rect, cols.name, Layout::top_down(Align::LEFT), |ui| {
        ui.add_space(4.0);
        let title = format!("{}  ({count})", group.name);
        if ui
            .add(
                egui::Label::new(RichText::new(title).size(14.0).strong().color(TEXT))
                    .truncate()
                    .sense(egui::Sense::click()),
            )
            .clicked()
        {
            if is_open {
                expanded.remove(&group.key);
            } else {
                expanded.insert(group.key.clone());
            }
        }
        if !group.detail.is_empty() {
            ui.add(
                egui::Label::new(
                    RichText::new(&group.detail)
                        .size(11.5)
                        .monospace()
                        .color(TEXT_DIM),
                )
                .truncate(),
            )
            .on_hover_text(&group.detail);
        }
    });

    cell(ui, rect, cols.cpu, right, |ui| {
        ui.label(
            RichText::new(format!("{:.1}%", group.total_cpu))
                .size(13.5)
                .monospace()
                .color(theme::metric_color(group.total_cpu)),
        );
    });

    if let Some(c) = cols.gpu {
        let (gpu_txt, gpu_col) = format_gpu_cell(group.total_gpu_pct, group.total_gpu_vram);
        cell(ui, rect, c, right, |ui| {
            ui.label(RichText::new(gpu_txt).size(13.0).monospace().color(gpu_col));
        });
    }

    cell(ui, rect, cols.ram, right, |ui| {
        ui.label(
            RichText::new(format_bytes(group.total_mem))
                .size(13.5)
                .monospace()
                .strong()
                .color(TEXT),
        );
    });

    if let Some(c) = cols.status {
        cell(ui, rect, c, right, |ui| {
            ui.label(RichText::new("Grupo").size(13.0).color(TEXT_DIM));
        });
    }

    cell(ui, rect, cols.action, right, |ui| {
        let (label, col) = if group.any_protected {
            ("SISTEMA".to_string(), TEXT_DIM)
        } else {
            (format!("CERRAR ({count})"), IRA_RED)
        };
        if ui
            .add(
                Button::new(RichText::new(label).size(12.5).monospace().color(col))
                    .fill(Color32::TRANSPARENT),
            )
            .clicked()
        {
            *pending_kill = Some(PendingKill {
                pids: group.members.iter().map(|p| p.pid).collect(),
                label: format!("{} ({count} procesos)", group.name),
                detail: group.detail.clone(),
                cpu_usage: group.total_cpu,
                gpu_vram_bytes: group.total_gpu_vram,
                memory_bytes: group.total_mem,
                protected: group.any_protected,
            });
        }
    });

    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.bottom()),
            Pos2::new(rect.right(), rect.bottom()),
        ],
        Stroke::new(1.0_f32, HAIRLINE),
    );

    if is_open {
        for member in &group.members {
            render_single_row(
                ui,
                row_w,
                member,
                self_pid,
                true,
                inspected_pid,
                pending_kill,
            );
        }
    }
}

fn render_single_row(
    ui: &mut egui::Ui,
    row_w: f32,
    proc: &ProcessEntry,
    self_pid: u32,
    indented: bool,
    inspected_pid: &mut Option<u32>,
    pending_kill: &mut Option<PendingKill>,
) {
    let protected = is_protected(proc, self_pid);
    let cols = compute_cols(row_w);
    let row_h = if indented { 34.0 } else { 46.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(row_w, row_h), egui::Sense::hover());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, BG_SUBTLE);
    }

    let left = Layout::left_to_right(Align::Center);
    let right = Layout::right_to_left(Align::Center);

    if let Some(c) = cols.pid {
        cell(ui, rect, c, left, |ui| {
            if indented {
                ui.add_space(12.0);
            }
            ui.label(
                RichText::new(proc.pid.to_string())
                    .size(13.0)
                    .monospace()
                    .color(TEXT_DIM),
            );
        });
    }

    if indented {
        cell(ui, rect, cols.name, left, |ui| {
            ui.add_space(12.0);
            if ui
                .add(
                    egui::Label::new(RichText::new(&proc.display_name).size(13.5).color(TEXT_DIM))
                        .truncate()
                        .sense(egui::Sense::click()),
                )
                .on_hover_text("Clic para inspeccionar")
                .clicked()
            {
                *inspected_pid = Some(proc.pid);
            }
        });
    } else {
        cell(ui, rect, cols.name, Layout::top_down(Align::LEFT), |ui| {
            ui.add_space(4.0);
            if ui
                .add(
                    egui::Label::new(RichText::new(&proc.display_name).size(14.0).color(TEXT))
                        .truncate()
                        .sense(egui::Sense::click()),
                )
                .on_hover_text("Clic para inspeccionar")
                .clicked()
            {
                *inspected_pid = Some(proc.pid);
            }
            if !proc.detail.is_empty() {
                ui.add(
                    egui::Label::new(
                        RichText::new(&proc.detail)
                            .size(11.5)
                            .monospace()
                            .color(TEXT_DIM),
                    )
                    .truncate(),
                )
                .on_hover_text(&proc.detail);
            }
        });
    }

    cell(ui, rect, cols.cpu, right, |ui| {
        ui.label(
            RichText::new(format!("{:.1}%", proc.cpu_usage))
                .size(13.5)
                .monospace()
                .color(theme::metric_color(proc.cpu_usage)),
        );
    });

    if let Some(c) = cols.gpu {
        let (gpu_txt, gpu_col) = format_gpu_cell(proc.gpu_percent, proc.gpu_vram_bytes);
        cell(ui, rect, c, right, |ui| {
            ui.label(RichText::new(gpu_txt).size(13.0).monospace().color(gpu_col));
        });
    }

    cell(ui, rect, cols.ram, right, |ui| {
        ui.label(
            RichText::new(format_bytes(proc.memory_bytes))
                .size(13.5)
                .monospace()
                .color(TEXT),
        );
    });

    if let Some(c) = cols.status {
        cell(ui, rect, c, right, |ui| {
            ui.label(RichText::new(&proc.status_label).size(13.0).color(TEXT_DIM));
        });
    }

    cell(ui, rect, cols.action, right, |ui| {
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
            *pending_kill = Some(PendingKill {
                pids: vec![proc.pid],
                label: format!("{}  [PID {}]", proc.display_name, proc.pid),
                detail: proc.detail.clone(),
                cpu_usage: proc.cpu_usage,
                gpu_vram_bytes: proc.gpu_vram_bytes,
                memory_bytes: proc.memory_bytes,
                protected,
            });
        }
    });

    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.bottom()),
            Pos2::new(rect.right(), rect.bottom()),
        ],
        Stroke::new(1.0_f32, HAIRLINE),
    );
}

fn render_inspector_modal(
    ctx: &egui::Context,
    pid: u32,
    snapshot: &SystemSnapshot,
    state: &mut UiState,
) {
    let Some(proc) = snapshot.processes.iter().find(|p| p.pid == pid).cloned() else {
        state.inspected_pid = None;
        return;
    };
    let protected = is_protected(&proc, snapshot.self_pid);

    egui::Window::new(format!("INSPECTOR · PID {}", proc.pid))
        .collapsible(false)
        .resizable(false)
        .max_width(520.0)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(
            Frame::new()
                .fill(BG_SUBTLE)
                .corner_radius(CornerRadius::same(2))
                .stroke(Stroke::new(1.0_f32, HAIRLINE))
                .inner_margin(Margin::same(20)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(&proc.display_name)
                        .size(17.0)
                        .monospace()
                        .strong()
                        .color(TEXT),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("×").clicked() {
                        state.inspected_pid = None;
                    }
                });
            });

            ui.add_space(8.0);
            theme::draw_hairline_h(ui);
            ui.add_space(10.0);

            let (gpu_txt, _) = format_gpu_cell(proc.gpu_percent, proc.gpu_vram_bytes);
            egui::Grid::new("inspector_grid")
                .num_columns(2)
                .spacing([18.0, 6.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("ESTADO").size(12.0).monospace().color(TEXT_DIM));
                    ui.label(
                        RichText::new(format!(
                            "{}  ·  Activo {}",
                            proc.status_label,
                            format_duration(proc.run_time_secs)
                        ))
                        .size(13.0)
                        .monospace()
                        .color(TEXT),
                    );
                    ui.end_row();

                    ui.label(RichText::new("RECURSOS").size(12.0).monospace().color(TEXT_DIM));
                    ui.label(
                        RichText::new(format!(
                            "CPU {:.1}%  ·  GPU {gpu_txt}  ·  RAM {}",
                            proc.cpu_usage,
                            format_bytes(proc.memory_bytes)
                        ))
                        .size(13.0)
                        .monospace()
                        .color(IRA_LILAC),
                    );
                    ui.end_row();

                    ui.label(RichText::new("DISCO I/O").size(12.0).monospace().color(TEXT_DIM));
                    ui.label(
                        RichText::new(format!(
                            "↓ {}  ·  ↑ {}",
                            format_bytes(proc.disk_read_bytes),
                            format_bytes(proc.disk_written_bytes)
                        ))
                        .size(13.0)
                        .monospace()
                        .color(TEXT),
                    );
                    ui.end_row();

                    if !proc.cwd.is_empty() {
                        ui.label(RichText::new("CARPETA").size(12.0).monospace().color(TEXT_DIM));
                        ui.label(RichText::new(&proc.cwd).size(12.5).monospace().color(TEXT));
                        ui.end_row();
                    }
                });

            if !proc.cmd_line.is_empty() {
                ui.add_space(10.0);
                ui.label(RichText::new("COMANDO").size(12.0).monospace().color(TEXT_DIM));
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(&proc.cmd_line)
                            .size(12.0)
                            .monospace()
                            .color(TEXT_DIM),
                    )
                    .wrap(),
                );
            }

            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        Button::new(RichText::new("COPIAR PID").size(12.5).monospace().color(TEXT))
                            .fill(Color32::TRANSPARENT),
                    )
                    .clicked()
                {
                    ctx.copy_text(proc.pid.to_string());
                    state.status_banner = Some((true, format!("PID {} copiado.", proc.pid)));
                }
                if !proc.cmd_line.is_empty()
                    && ui
                        .add(
                            Button::new(
                                RichText::new("COPIAR COMANDO")
                                    .size(12.5)
                                    .monospace()
                                    .color(TEXT),
                            )
                            .fill(Color32::TRANSPARENT),
                        )
                        .clicked()
                {
                    ctx.copy_text(proc.cmd_line.clone());
                    state.status_banner = Some((true, "Comando copiado al portapapeles.".into()));
                }
                if !proc.cwd.is_empty()
                    && ui
                        .add(
                            Button::new(
                                RichText::new("ABRIR CARPETA")
                                    .size(12.5)
                                    .monospace()
                                    .color(IRA_VIOLET_HI),
                            )
                            .fill(Color32::TRANSPARENT),
                        )
                        .clicked()
                {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let target = if let Some(rest) = proc.cwd.strip_prefix('~') {
                            std::env::var("HOME")
                                .or_else(|_| std::env::var("USERPROFILE"))
                                .map(|h| format!("{h}{rest}"))
                                .unwrap_or_else(|_| proc.cwd.clone())
                        } else {
                            proc.cwd.clone()
                        };
                        #[cfg(target_os = "windows")]
                        crate::platform_win::open_path(&target);
                        #[cfg(not(target_os = "windows"))]
                        {
                            let _ = std::process::Command::new("xdg-open").arg(target).spawn();
                        }
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            Button::new(
                                RichText::new("CERRAR PROCESO")
                                    .size(12.5)
                                    .monospace()
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(IRA_RED),
                        )
                        .clicked()
                    {
                        state.inspected_pid = None;
                        state.pending_kill = Some(PendingKill {
                            pids: vec![proc.pid],
                            label: format!("{}  [PID {}]", proc.display_name, proc.pid),
                            detail: proc.detail.clone(),
                            cpu_usage: proc.cpu_usage,
                            gpu_vram_bytes: proc.gpu_vram_bytes,
                            memory_bytes: proc.memory_bytes,
                            protected,
                        });
                    }
                });
            });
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
                RichText::new(&pending.label)
                    .size(15.5)
                    .monospace()
                    .strong()
                    .color(TEXT),
            );
            if !pending.detail.is_empty() {
                ui.label(
                    RichText::new(&pending.detail)
                        .size(12.0)
                        .monospace()
                        .color(TEXT_DIM),
                );
            }
            let gpu_part = if pending.gpu_vram_bytes > 0 {
                format!("  ·  VRAM {}", format_bytes(pending.gpu_vram_bytes))
            } else {
                String::new()
            };
            ui.label(
                RichText::new(format!(
                    "CPU {:.1}%  ·  RAM {}{gpu_part}",
                    pending.cpu_usage,
                    format_bytes(pending.memory_bytes)
                ))
                .size(13.5)
                .monospace()
                .color(TEXT_DIM),
            );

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
                let close_label = if cfg!(target_os = "windows") {
                    "CERRAR"
                } else {
                    "CERRAR (SIGTERM)"
                };
                let force_label = if cfg!(target_os = "windows") {
                    "FORZAR CIERRE"
                } else {
                    "FORZAR (SIGKILL)"
                };
                if ui
                    .add(
                        Button::new(
                            RichText::new(close_label)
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
                        pids: pending.pids.clone(),
                        force: false,
                    });
                    *slot = None;
                }
                if ui
                    .add(
                        Button::new(
                            RichText::new(force_label)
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
                        pids: pending.pids.clone(),
                        force: true,
                    });
                    *slot = None;
                }
            });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_toggle_cycles_desc_asc_reset() {
        let mut state = UiState::default();
        assert_eq!(state.sort, None);
        state.toggle_sort(SortColumn::Gpu);
        assert_eq!(state.sort, Some((SortColumn::Gpu, true)));
        state.toggle_sort(SortColumn::Gpu);
        assert_eq!(state.sort, Some((SortColumn::Gpu, false)));
        state.toggle_sort(SortColumn::Gpu);
        assert_eq!(state.sort, None);
    }
}
