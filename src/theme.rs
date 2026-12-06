use std::f32::consts::TAU;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Frame, Margin, Mesh, Pos2, Rect, RichText, Shape,
    Stroke, Vec2,
};

use crate::monitor::HistoryBuffer;

// Minimalist deep dark neutrals (separation by tone, not borders)
pub const BG_CANVAS: Color32 = Color32::from_rgb(11, 11, 15); // #0b0b0f
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(15, 15, 21); // #0f0f15
pub const BG_SURFACE: Color32 = Color32::from_rgb(20, 20, 28); // #14141c
pub const BG_ELEVATED: Color32 = Color32::from_rgb(28, 28, 39); // #1c1c27
pub const HAIRLINE: Color32 = Color32::from_rgb(38, 38, 52); // Modal-only subtle hairline

// Exact IRA logo accents (used sparingly for details)
pub const VIOLET: Color32 = Color32::from_rgb(118, 68, 217); // #7644d9
pub const VIOLET_BRIGHT: Color32 = Color32::from_rgb(154, 108, 255); // #9a6cff
pub const LILAC: Color32 = Color32::from_rgb(204, 178, 229); // #ccb2e5
pub const CORAL_RED: Color32 = Color32::from_rgb(236, 56, 60); // #ec383c
pub const EMERALD: Color32 = Color32::from_rgb(74, 222, 128);
pub const AMBER: Color32 = Color32::from_rgb(251, 191, 36);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(244, 244, 248);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(126, 126, 148);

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
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(12.0, 10.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.interact_size.y = 28.0;

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_CANVAS;
    visuals.window_fill = BG_SURFACE;
    visuals.extreme_bg_color = BG_CANVAS;
    visuals.faint_bg_color = Color32::from_rgb(16, 16, 23);
    visuals.override_text_color = Some(TEXT_PRIMARY);

    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.window_stroke = Stroke::new(1.0_f32, HAIRLINE);

    visuals.selection.bg_fill = VIOLET;
    visuals.selection.stroke = Stroke::NONE;

    // Borderless flat widgets everywhere
    visuals.widgets.noninteractive.bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::NONE;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.weak_bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(38, 38, 54);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(38, 38, 54);
    visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = VIOLET;
    visuals.widgets.active.weak_bg_fill = VIOLET;
    visuals.widgets.active.bg_stroke = Stroke::NONE;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    style.visuals = visuals;
    ctx.set_style(style);
}

pub fn surface_frame() -> Frame {
    Frame::new()
        .fill(BG_SURFACE)
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(18))
        .stroke(Stroke::NONE)
}

pub fn pill_badge(ui: &mut egui::Ui, text: &str, bg: Color32, fg: Color32) {
    Frame::new()
        .fill(bg)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).strong().color(fg));
        });
}

pub fn usage_color(pct: f32) -> Color32 {
    if pct >= 82.0 {
        CORAL_RED
    } else if pct >= 60.0 {
        AMBER
    } else {
        VIOLET_BRIGHT
    }
}

pub fn draw_slim_bar(ui: &mut egui::Ui, pct: f32, width: f32, height: f32, fill: Color32) {
    let frac = (pct / 100.0).clamp(0.0, 1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let painter = ui.painter();
    let radius = CornerRadius::same((height * 0.5).round() as u8);

    painter.rect_filled(rect, radius, BG_ELEVATED);
    if frac > 0.005 {
        let filled = Rect::from_min_size(rect.min, Vec2::new((rect.width() * frac).max(height), height));
        painter.rect_filled(filled, radius, fill);
    }
}

pub fn draw_radial_gauge(
    ui: &mut egui::Ui,
    pct: f32,
    title: &str,
    subtitle: &str,
    accent: Color32,
) {
    let clamped = pct.clamp(0.0, 100.0);
    let size = Vec2::new(76.0, 76.0);

    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        let painter = ui.painter();
        let center = rect.center();
        let radius = rect.width().min(rect.height()) * 0.42;
        let stroke_w = 5.5_f32;

        painter.circle_stroke(center, radius, Stroke::new(stroke_w, BG_ELEVATED));

        let frac = clamped / 100.0;
        if frac > 0.005 {
            let segments = (48.0 * frac).ceil().max(6.0) as usize;
            let start = -TAU * 0.25;
            let sweep = TAU * frac;
            let points: Vec<Pos2> = (0..=segments)
                .map(|i| {
                    let angle = start + sweep * (i as f32 / segments as f32);
                    Pos2::new(
                        center.x + radius * angle.cos(),
                        center.y + radius * angle.sin(),
                    )
                })
                .collect();
            painter.add(Shape::line(points, Stroke::new(stroke_w, accent)));
        }

        painter.text(
            center,
            Align2::CENTER_CENTER,
            format!("{clamped:.0}%"),
            FontId::proportional(15.5),
            TEXT_PRIMARY,
        );

        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.add_space(12.0);
            ui.label(RichText::new(title).size(14.5).strong().color(TEXT_PRIMARY));
            ui.label(RichText::new(subtitle).size(12.0).color(TEXT_MUTED));
        });
    });
}

pub fn draw_area_sparkline(ui: &mut egui::Ui, history: &HistoryBuffer, color: Color32) {
    let desired = Vec2::new(ui.available_width(), 96.0);
    let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter();

    // Borderless, ultra-clean chart area
    let count = history.len();
    if count >= 2 {
        let max_points = crate::monitor::HISTORY_CAPACITY.max(2) as f32;
        let dx = rect.width() / (max_points - 1.0);
        let start_x = rect.right() - dx * (count as f32 - 1.0);
        let base_y = rect.bottom() - 2.0;

        let points: Vec<Pos2> = history
            .iter()
            .enumerate()
            .map(|(i, val)| {
                let x = start_x + i as f32 * dx;
                let y = base_y - (val / 100.0).clamp(0.0, 1.0) * (rect.height() - 10.0);
                Pos2::new(x, y)
            })
            .collect();

        let fill_top = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 48);
        let fill_bottom = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0);
        let mut mesh = Mesh::default();

        for (idx, pt) in points.iter().enumerate() {
            mesh.colored_vertex(*pt, fill_top);
            mesh.colored_vertex(Pos2::new(pt.x, base_y), fill_bottom);
            if idx + 1 < points.len() {
                let i = (idx * 2) as u32;
                mesh.add_triangle(i, i + 1, i + 2);
                mesh.add_triangle(i + 1, i + 3, i + 2);
            }
        }
        painter.add(Shape::mesh(mesh));

        painter.add(Shape::line(points.clone(), Stroke::new(2.0_f32, color)));
        if let Some(&last) = points.last() {
            let glow = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 75);
            painter.circle_filled(last, 5.5, glow);
            painter.circle_filled(last, 2.5, Color32::WHITE);
        }

        if let Some(hover_pos) = response.hover_pos() {
            let vals: Vec<f32> = history.iter().collect();
            if let Some((idx, &pt)) = points.iter().enumerate().min_by(|(_, a), (_, b)| {
                (a.x - hover_pos.x)
                    .abs()
                    .partial_cmp(&(b.x - hover_pos.x).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            }) {
                painter.line_segment(
                    [Pos2::new(pt.x, rect.top() + 2.0), Pos2::new(pt.x, base_y)],
                    Stroke::new(1.0_f32, HAIRLINE),
                );
                painter.circle_filled(pt, 3.5, color);
                painter.text(
                    Pos2::new(rect.left() + 4.0, rect.top() + 4.0),
                    Align2::LEFT_TOP,
                    format!("{:.1}%", vals[idx]),
                    FontId::proportional(11.5),
                    LILAC,
                );
            }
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
