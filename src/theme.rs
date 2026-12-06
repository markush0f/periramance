use std::path::Path;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect,
    Shape, Stroke, Vec2,
};

use crate::monitor::HistoryBuffer;

// Matte technical dark canvas — zero cards, structure via 1px hairlines
pub const BG: Color32 = Color32::from_rgb(10, 10, 13); // #0a0a0d
pub const BG_SUBTLE: Color32 = Color32::from_rgb(16, 16, 21); // #101015 (hover/modal)
pub const HAIRLINE: Color32 = Color32::from_rgb(28, 28, 36); // #1c1c24
pub const TRACK: Color32 = Color32::from_rgb(24, 24, 32); // #181820

pub const TEXT: Color32 = Color32::from_rgb(242, 242, 246);
pub const TEXT_DIM: Color32 = Color32::from_rgb(112, 112, 128);

// Exact IRA logo accents — reserved strictly for telemetry traces, active line, and alerts
pub const IRA_VIOLET: Color32 = Color32::from_rgb(118, 68, 217); // #7644d9
pub const IRA_VIOLET_HI: Color32 = Color32::from_rgb(156, 112, 255); // #9c70ff
pub const IRA_LILAC: Color32 = Color32::from_rgb(204, 178, 229); // #ccb2e5
pub const IRA_RED: Color32 = Color32::from_rgb(236, 56, 60); // #ec383c

const LOGO_PNG: &[u8] = include_bytes!("../assets/ira-logo-192.png");

pub fn load_logo_rgba() -> (u32, u32, Vec<u8>) {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(LOGO_PNG));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().expect("valid embedded IRA logo PNG");
    let mut buf = vec![0; reader.output_buffer_size().expect("PNG output size")];
    let info = reader.next_frame(&mut buf).expect("decode IRA logo frame");
    buf.truncate(info.buffer_size());
    (info.width, info.height, buf)
}

pub fn load_window_icon() -> egui::IconData {
    let (width, height, rgba) = load_logo_rgba();
    egui::IconData {
        rgba,
        width,
        height,
    }
}

pub fn load_logo_texture(ctx: &egui::Context) -> egui::TextureHandle {
    let (width, height, rgba) = load_logo_rgba();
    let image = egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba);
    ctx.load_texture("ira_logo", image, egui::TextureOptions::LINEAR)
}

pub fn apply_ira_theme(ctx: &egui::Context) {
    install_system_fonts(ctx);

    let mut style = (*ctx.style()).clone();
    style.text_styles.insert(egui::TextStyle::Body, FontId::proportional(15.0));
    style.text_styles.insert(egui::TextStyle::Button, FontId::proportional(14.0));
    style.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(14.0));
    style.text_styles.insert(egui::TextStyle::Small, FontId::proportional(13.5));
    style.spacing.item_spacing = Vec2::new(10.0, 8.0);
    style.spacing.button_padding = Vec2::new(8.0, 5.0);
    style.spacing.interact_size.y = 26.0;

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = BG_SUBTLE;
    visuals.extreme_bg_color = BG;
    visuals.faint_bg_color = BG;
    visuals.override_text_color = Some(TEXT);

    // Crisp architectural corners (2px) and zero borders on routine widgets
    visuals.window_corner_radius = CornerRadius::same(2);
    visuals.window_stroke = Stroke::new(1.0_f32, HAIRLINE);

    visuals.selection.bg_fill = IRA_VIOLET;
    visuals.selection.stroke = Stroke::NONE;

    visuals.widgets.noninteractive.bg_fill = BG;
    visuals.widgets.noninteractive.bg_stroke = Stroke::NONE;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(2);

    visuals.widgets.inactive.bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_DIM);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(2);

    visuals.widgets.hovered.bg_fill = BG_SUBTLE;
    visuals.widgets.hovered.weak_bg_fill = BG_SUBTLE;
    visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(2);

    visuals.widgets.active.bg_fill = IRA_VIOLET;
    visuals.widgets.active.weak_bg_fill = IRA_VIOLET;
    visuals.widgets.active.bg_stroke = Stroke::NONE;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(2);

    style.visuals = visuals;
    ctx.set_style(style);
}

fn install_system_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let sans_path = Path::new("/usr/share/fonts/opentype/fira/FiraSans-Regular.otf");
    let mono_path = Path::new("/usr/share/fonts/opentype/fira/FiraMono-Regular.otf");

    if let Ok(bytes) = std::fs::read(sans_path) {
        fonts
            .font_data
            .insert("fira_sans".to_string(), FontData::from_owned(bytes).into());
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
            fam.insert(0, "fira_sans".to_string());
        }
    }

    if let Ok(bytes) = std::fs::read(mono_path) {
        fonts
            .font_data
            .insert("fira_mono".to_string(), FontData::from_owned(bytes).into());
        if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
            fam.insert(0, "fira_mono".to_string());
        }
    }

    ctx.set_fonts(fonts);
}

pub fn metric_color(pct: f32) -> Color32 {
    if pct >= 82.0 {
        IRA_RED
    } else if pct >= 60.0 {
        IRA_LILAC
    } else {
        IRA_VIOLET_HI
    }
}

pub fn draw_hairline_h(ui: &mut egui::Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), egui::Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.center().y),
            Pos2::new(rect.right(), rect.center().y),
        ],
        Stroke::new(1.0_f32, HAIRLINE),
    );
}

pub fn draw_thin_bar(ui: &mut egui::Ui, pct: f32, width: f32, color: Color32) {
    let frac = (pct / 100.0).clamp(0.0, 1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 3.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::ZERO, TRACK);
    if frac > 0.002 {
        let filled = Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, 3.0));
        painter.rect_filled(filled, CornerRadius::ZERO, color);
    }
}

/// Hardware VU-meter style vertical equalizer bars for per-core CPU telemetry.
pub fn draw_core_vu_meter(ui: &mut egui::Ui, cores: &[f32]) {
    let desired = Vec2::new(ui.available_width(), 44.0);
    let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter();
    let n = cores.len().max(1);
    let gap = 3.0_f32;
    let bar_w = ((rect.width() - gap * (n.saturating_sub(1) as f32)) / n as f32).max(2.0);

    for (i, &usage) in cores.iter().enumerate() {
        let x = rect.left() + i as f32 * (bar_w + gap);
        let track_rect = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(bar_w, rect.height()));
        painter.rect_filled(track_rect, CornerRadius::ZERO, TRACK);

        let h = (usage / 100.0).clamp(0.0, 1.0) * rect.height();
        if h >= 1.0 {
            let fill_rect = Rect::from_min_size(
                Pos2::new(x, rect.bottom() - h),
                Vec2::new(bar_w, h),
            );
            let col = if usage >= 80.0 { IRA_RED } else { IRA_VIOLET };
            painter.rect_filled(fill_rect, CornerRadius::ZERO, col);
        }
    }

    if let Some(pos) = response.hover_pos() {
        let idx = ((pos.x - rect.left()) / (bar_w + gap)).floor() as isize;
        if idx >= 0 && (idx as usize) < cores.len() {
            let i = idx as usize;
            painter.text(
                Pos2::new(rect.right(), rect.top() - 16.0),
                Align2::RIGHT_TOP,
                format!("C{i:02} {:.0}%", cores[i]),
                FontId::monospace(13.0),
                IRA_LILAC,
            );
        }
    }
}

/// Precision 3-trace oscilloscope plotting CPU (IRA violet), GPU (IRA red), and RAM (IRA lilac).
pub fn draw_oscilloscope(
    ui: &mut egui::Ui,
    cpu_history: &HistoryBuffer,
    gpu_history: &HistoryBuffer,
    mem_history: &HistoryBuffer,
    has_gpu: bool,
) {
    let desired = Vec2::new(ui.available_width(), 150.0);
    let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter();

    let plot_bottom = rect.bottom() - 18.0;
    let plot_top = rect.top() + 6.0;
    let plot_h = (plot_bottom - plot_top).max(10.0);

    // Subtle baseline + 50% reference hairline
    let mid_y = plot_bottom - plot_h * 0.5;
    painter.line_segment(
        [Pos2::new(rect.left(), mid_y), Pos2::new(rect.right(), mid_y)],
        Stroke::new(1.0_f32, Color32::from_rgb(19, 19, 25)),
    );
    painter.line_segment(
        [
            Pos2::new(rect.left(), plot_bottom),
            Pos2::new(rect.right(), plot_bottom),
        ],
        Stroke::new(1.0_f32, HAIRLINE),
    );

    // Axis ticks (-60s .. 0s)
    for (frac, label) in [(0.0, "-60s"), (0.25, "-45s"), (0.5, "-30s"), (0.75, "-15s"), (1.0, "0s")]
    {
        let x = rect.left() + rect.width() * frac;
        painter.line_segment(
            [Pos2::new(x, plot_bottom), Pos2::new(x, plot_bottom + 4.0)],
            Stroke::new(1.0_f32, HAIRLINE),
        );
        let align = if frac == 0.0 {
            Align2::LEFT_TOP
        } else if frac == 1.0 {
            Align2::RIGHT_TOP
        } else {
            Align2::CENTER_TOP
        };
        painter.text(
            Pos2::new(x, plot_bottom + 6.0),
            align,
            label,
            FontId::monospace(12.5),
            TEXT_DIM,
        );
    }

    let max_points = crate::monitor::HISTORY_CAPACITY.max(2) as f32;
    let dx = rect.width() / (max_points - 1.0);

    let plot_trace = |hist: &HistoryBuffer, color: Color32, width: f32| -> Vec<Pos2> {
        let count = hist.len();
        if count < 2 {
            return Vec::new();
        }
        let start_x = rect.right() - dx * (count as f32 - 1.0);
        let pts: Vec<Pos2> = hist
            .iter()
            .enumerate()
            .map(|(i, val)| {
                let x = start_x + i as f32 * dx;
                let y = plot_bottom - (val / 100.0).clamp(0.0, 1.0) * plot_h;
                Pos2::new(x, y)
            })
            .collect();
        painter.add(Shape::line(pts.clone(), Stroke::new(width, color)));
        if let Some(&last) = pts.last() {
            painter.circle_filled(last, 2.5, color);
        }
        pts
    };

    let mem_pts = plot_trace(mem_history, IRA_LILAC, 1.4);
    let gpu_pts = if has_gpu {
        plot_trace(gpu_history, IRA_RED, 1.7)
    } else {
        Vec::new()
    };
    let cpu_pts = plot_trace(cpu_history, IRA_VIOLET_HI, 1.8);

    // Interactive crosshair readout
    if let Some(hover_pos) = response.hover_pos()
        && !cpu_pts.is_empty()
    {
        let cpu_vals: Vec<f32> = cpu_history.iter().collect();
        let gpu_vals: Vec<f32> = gpu_history.iter().collect();
        let mem_vals: Vec<f32> = mem_history.iter().collect();
        if let Some((idx, &pt)) = cpu_pts.iter().enumerate().min_by(|(_, a), (_, b)| {
            (a.x - hover_pos.x)
                .abs()
                .partial_cmp(&(b.x - hover_pos.x).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        }) {
            painter.line_segment(
                [Pos2::new(pt.x, plot_top), Pos2::new(pt.x, plot_bottom)],
                Stroke::new(1.0_f32, HAIRLINE),
            );
            painter.circle_filled(pt, 3.0, IRA_VIOLET_HI);
            if let Some(&gpt) = gpu_pts.get(idx) {
                painter.circle_filled(gpt, 2.8, IRA_RED);
            }
            if let Some(&mpt) = mem_pts.get(idx) {
                painter.circle_filled(mpt, 2.5, IRA_LILAC);
            }
            let mem_v = mem_vals.get(idx).copied().unwrap_or(0.0);
            let readout = if has_gpu {
                let gpu_v = gpu_vals.get(idx).copied().unwrap_or(0.0);
                format!("CPU {:4.1}%   GPU {:4.1}%   RAM {:4.1}%", cpu_vals[idx], gpu_v, mem_v)
            } else {
                format!("CPU {:4.1}%   RAM {:4.1}%", cpu_vals[idx], mem_v)
            };
            painter.text(
                Pos2::new(rect.right(), rect.top()),
                Align2::RIGHT_TOP,
                readout,
                FontId::monospace(13.5),
                TEXT,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_ira_logo_decodes_as_rgba() {
        let (w, h, rgba) = load_logo_rgba();
        assert_eq!(w, 192);
        assert_eq!(h, 192);
        assert_eq!(rgba.len(), (w * h * 4) as usize);
    }
}
