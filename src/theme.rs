#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Mesh, Pos2, Rect, Shape, Stroke, Vec2,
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

const LOGO_PNG: &[u8] = include_bytes!("../assets/periramance.png");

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

#[cfg(not(target_arch = "wasm32"))]
fn install_system_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    #[cfg(target_os = "windows")]
    let sans_candidates: &[&str] = &[
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ];
    #[cfg(not(target_os = "windows"))]
    let sans_candidates: &[&str] = &["/usr/share/fonts/opentype/fira/FiraSans-Regular.otf"];

    #[cfg(target_os = "windows")]
    let mono_candidates: &[&str] = &[
        r"C:\Windows\Fonts\CascadiaMono.ttf",
        r"C:\Windows\Fonts\consola.ttf",
    ];
    #[cfg(not(target_os = "windows"))]
    let mono_candidates: &[&str] = &["/usr/share/fonts/opentype/fira/FiraMono-Regular.otf"];

    for path in sans_candidates {
        if let Ok(bytes) = std::fs::read(Path::new(path)) {
            fonts.font_data.insert(
                "sys_sans".to_string(),
                egui::FontData::from_owned(bytes).into(),
            );
            if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
                fam.insert(0, "sys_sans".to_string());
            }
            break;
        }
    }

    for path in mono_candidates {
        if let Ok(bytes) = std::fs::read(Path::new(path)) {
            fonts.font_data.insert(
                "sys_mono".to_string(),
                egui::FontData::from_owned(bytes).into(),
            );
            if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
                fam.insert(0, "sys_mono".to_string());
            }
            break;
        }
    }

    ctx.set_fonts(fonts);
}

#[cfg(target_arch = "wasm32")]
fn install_system_fonts(_ctx: &egui::Context) {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Cpu,
    Gpu,
    Ram,
    Disk,
    Network,
    Bluetooth,
    Usb,
    System,
    Battery,
    Processes,
    Pause,
    Play,
    Search,
    Refresh,
}

/// Crisp 1.5px-stroke geometric vector icons painted directly on GPU (zero external deps).
pub fn draw_icon(ui: &mut egui::Ui, icon: Icon, size: f32, color: Color32) {
    let size = size * 1.32;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let p = ui.painter();
    let s = Stroke::new((size * 0.095).clamp(1.4, 2.1), color);
    let r = rect.shrink(size * 0.08);
    let c = r.center();
    let w = r.width();
    let h = r.height();

    match icon {
        Icon::Cpu => {
            let body = r.shrink(w * 0.2);
            p.rect_stroke(body, CornerRadius::same(1), s, egui::StrokeKind::Middle);
            p.rect_filled(body.shrink(body.width() * 0.32), CornerRadius::ZERO, color);
            for f in [0.32_f32, 0.68] {
                let x = body.left() + body.width() * f;
                let y = body.top() + body.height() * f;
                p.line_segment([Pos2::new(x, r.top()), Pos2::new(x, body.top())], s);
                p.line_segment([Pos2::new(x, body.bottom()), Pos2::new(x, r.bottom())], s);
                p.line_segment([Pos2::new(r.left(), y), Pos2::new(body.left(), y)], s);
                p.line_segment([Pos2::new(body.right(), y), Pos2::new(r.right(), y)], s);
            }
        }
        Icon::Gpu => {
            let card = Rect::from_center_size(c, Vec2::new(w, h * 0.66));
            p.rect_stroke(card, CornerRadius::same(1), s, egui::StrokeKind::Middle);
            let rad = card.height() * 0.28;
            p.circle_stroke(Pos2::new(c.x - w * 0.22, c.y), rad, s);
            p.circle_stroke(Pos2::new(c.x + w * 0.22, c.y), rad, s);
        }
        Icon::Ram => {
            let stick = Rect::from_center_size(Pos2::new(c.x, c.y - h * 0.08), Vec2::new(w, h * 0.56));
            p.rect_stroke(stick, CornerRadius::same(1), s, egui::StrokeKind::Middle);
            for f in [0.25_f32, 0.5, 0.75] {
                let x = stick.left() + stick.width() * f;
                p.line_segment(
                    [Pos2::new(x, stick.bottom()), Pos2::new(x, r.bottom())],
                    s,
                );
            }
        }
        Icon::Disk => {
            let drive = Rect::from_center_size(c, Vec2::new(w * 0.88, h * 0.82));
            p.rect_stroke(drive, CornerRadius::same(1), s, egui::StrokeKind::Middle);
            let split_y = drive.bottom() - drive.height() * 0.34;
            p.line_segment(
                [Pos2::new(drive.left(), split_y), Pos2::new(drive.right(), split_y)],
                s,
            );
            p.circle_filled(
                Pos2::new(drive.right() - drive.width() * 0.22, (split_y + drive.bottom()) * 0.5),
                (size * 0.07).max(1.2),
                color,
            );
        }
        Icon::Network => {
            // Crisp down/up transfer arrows
            let lx = c.x - w * 0.22;
            let rx = c.x + w * 0.22;
            let ah = h * 0.22;
            p.line_segment([Pos2::new(lx, r.top()), Pos2::new(lx, r.bottom())], s);
            p.line_segment([Pos2::new(lx - ah, r.bottom() - ah), Pos2::new(lx, r.bottom())], s);
            p.line_segment([Pos2::new(lx + ah, r.bottom() - ah), Pos2::new(lx, r.bottom())], s);

            p.line_segment([Pos2::new(rx, r.bottom()), Pos2::new(rx, r.top())], s);
            p.line_segment([Pos2::new(rx - ah, r.top() + ah), Pos2::new(rx, r.top())], s);
            p.line_segment([Pos2::new(rx + ah, r.top() + ah), Pos2::new(rx, r.top())], s);
        }
        Icon::Bluetooth => {
            let pts = vec![
                Pos2::new(c.x - w * 0.24, c.y - h * 0.2),
                Pos2::new(c.x + w * 0.26, c.y + h * 0.22),
                Pos2::new(c.x, r.bottom()),
                Pos2::new(c.x, r.top()),
                Pos2::new(c.x + w * 0.26, c.y - h * 0.22),
                Pos2::new(c.x - w * 0.24, c.y + h * 0.2),
            ];
            p.add(Shape::line(pts, s));
        }
        Icon::Usb => {
            p.line_segment([Pos2::new(c.x, r.top()), Pos2::new(c.x, r.bottom())], s);
            p.line_segment(
                [Pos2::new(c.x - w * 0.16, r.top() + h * 0.18), Pos2::new(c.x, r.top())],
                s,
            );
            p.line_segment(
                [Pos2::new(c.x + w * 0.16, r.top() + h * 0.18), Pos2::new(c.x, r.top())],
                s,
            );
            p.line_segment(
                [Pos2::new(c.x, c.y + h * 0.18), Pos2::new(c.x - w * 0.28, c.y - h * 0.08)],
                s,
            );
            p.line_segment(
                [Pos2::new(c.x, c.y + h * 0.08), Pos2::new(c.x + w * 0.28, c.y - h * 0.14)],
                s,
            );
            p.circle_filled(Pos2::new(c.x, r.bottom() - h * 0.08), (size * 0.1).max(1.4), color);
        }
        Icon::System => {
            let screen = Rect::from_min_max(r.min, Pos2::new(r.right(), r.bottom() - h * 0.22));
            p.rect_stroke(screen, CornerRadius::same(1), s, egui::StrokeKind::Middle);
            p.line_segment(
                [Pos2::new(c.x, screen.bottom()), Pos2::new(c.x, r.bottom())],
                s,
            );
            p.line_segment(
                [Pos2::new(c.x - w * 0.26, r.bottom()), Pos2::new(c.x + w * 0.26, r.bottom())],
                s,
            );
        }
        Icon::Battery => {
            let body = Rect::from_min_max(
                Pos2::new(r.left(), c.y - h * 0.28),
                Pos2::new(r.right() - w * 0.14, c.y + h * 0.28),
            );
            p.rect_stroke(body, CornerRadius::same(1), s, egui::StrokeKind::Middle);
            p.line_segment(
                [
                    Pos2::new(r.right(), c.y - h * 0.13),
                    Pos2::new(r.right(), c.y + h * 0.13),
                ],
                Stroke::new((size * 0.13).max(1.6), color),
            );
        }
        Icon::Processes => {
            for f in [0.2_f32, 0.5, 0.8] {
                let y = r.top() + h * f;
                p.circle_filled(Pos2::new(r.left() + w * 0.1, y), (size * 0.07).max(1.1), color);
                p.line_segment([Pos2::new(r.left() + w * 0.3, y), Pos2::new(r.right(), y)], s);
            }
        }
        Icon::Pause => {
            let dx = w * 0.2;
            p.line_segment([Pos2::new(c.x - dx, r.top() + h * 0.1), Pos2::new(c.x - dx, r.bottom() - h * 0.1)], Stroke::new(s.width * 1.25, color));
            p.line_segment([Pos2::new(c.x + dx, r.top() + h * 0.1), Pos2::new(c.x + dx, r.bottom() - h * 0.1)], Stroke::new(s.width * 1.25, color));
        }
        Icon::Play => {
            let tri = vec![
                Pos2::new(r.left() + w * 0.2, r.top() + h * 0.1),
                Pos2::new(r.right() - w * 0.1, c.y),
                Pos2::new(r.left() + w * 0.2, r.bottom() - h * 0.1),
            ];
            p.add(Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        Icon::Search => {
            let lc = Pos2::new(c.x - w * 0.1, c.y - h * 0.1);
            let rad = w * 0.32;
            p.circle_stroke(lc, rad, s);
            p.line_segment(
                [
                    Pos2::new(lc.x + rad * 0.72, lc.y + rad * 0.72),
                    Pos2::new(r.right(), r.bottom()),
                ],
                s,
            );
        }
        Icon::Refresh => {
            let rad = w * 0.38;
            let pts: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = -0.6 + (std::f32::consts::TAU * 0.76) * (i as f32 / 16.0);
                    Pos2::new(c.x + rad * a.cos(), c.y + rad * a.sin())
                })
                .collect();
            p.add(Shape::line(pts, s));
            let tip = Pos2::new(c.x + rad * (-0.6_f32).cos(), c.y + rad * (-0.6_f32).sin());
            p.line_segment([Pos2::new(tip.x - w * 0.18, tip.y), tip], s);
            p.line_segment([Pos2::new(tip.x, tip.y - h * 0.18), tip], s);
        }
    }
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

pub struct ChartSpec<'a> {
    pub primary: &'a HistoryBuffer,
    pub primary_color: Color32,
    pub secondary: Option<(&'a HistoryBuffer, Color32)>,
    pub max_value: f32,
    pub y_labels: [String; 3], // [top, mid, bottom]
    pub show_avg_line: bool,
    pub hover_unit: &'a str,
    pub hover_scale: f32,
}

/// Clean metric chart with custom Y-axis labels, optional 60s average line, and optional 2nd curve.
pub fn draw_metric_chart(ui: &mut egui::Ui, spec: &ChartSpec<'_>) {
    let desired = Vec2::new(ui.available_width(), 126.0);
    let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter();

    let axis_w = 54.0_f32;
    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + axis_w, rect.top() + 8.0),
        Pos2::new(rect.right(), rect.bottom() - 8.0),
    );
    let max_v = spec.max_value.max(0.01);

    for (frac, label) in [
        (1.0_f32, spec.y_labels[0].as_str()),
        (0.5, spec.y_labels[1].as_str()),
        (0.0, spec.y_labels[2].as_str()),
    ] {
        let y = plot.bottom() - plot.height() * frac;
        painter.text(
            Pos2::new(plot.left() - 6.0, y),
            Align2::RIGHT_CENTER,
            label,
            FontId::monospace(10.5),
            TEXT_DIM,
        );
        let line_col = if frac == 0.0 {
            HAIRLINE
        } else {
            Color32::from_rgb(20, 20, 27)
        };
        painter.line_segment(
            [Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)],
            Stroke::new(1.0_f32, line_col),
        );
    }

    let max_points = crate::monitor::HISTORY_CAPACITY.max(2) as f32;
    let dx = plot.width() / (max_points - 1.0);

    // Optional horizontal 60s average reference line
    if spec.show_avg_line && spec.primary.len() >= 2 {
        let (avg, _) = spec.primary.stats();
        let avg_y = plot.bottom() - (avg / max_v).clamp(0.0, 1.0) * plot.height();
        let dash = 5.0_f32;
        let mut x = plot.left();
        let dash_col = Color32::from_rgba_unmultiplied(
            spec.primary_color.r(),
            spec.primary_color.g(),
            spec.primary_color.b(),
            110,
        );
        while x < plot.right() {
            let x2 = (x + dash).min(plot.right());
            painter.line_segment(
                [Pos2::new(x, avg_y), Pos2::new(x2, avg_y)],
                Stroke::new(1.0_f32, dash_col),
            );
            x += dash * 2.0;
        }
    }

    let map_points = |hist: &HistoryBuffer| -> Vec<Pos2> {
        let count = hist.len();
        if count < 2 {
            return Vec::new();
        }
        let start_x = plot.right() - dx * (count as f32 - 1.0);
        hist.iter()
            .enumerate()
            .map(|(i, val)| {
                let x = start_x + i as f32 * dx;
                let y = plot.bottom() - (val / max_v).clamp(0.0, 1.0) * plot.height();
                Pos2::new(x, y)
            })
            .collect()
    };

    // Secondary line (drawn behind primary fill/line)
    if let Some((sec_hist, sec_col)) = spec.secondary {
        let sec_pts = map_points(sec_hist);
        if sec_pts.len() >= 2 {
            painter.add(Shape::line(sec_pts.clone(), Stroke::new(1.5_f32, sec_col)));
            if let Some(&last) = sec_pts.last() {
                painter.circle_filled(last, 2.5, sec_col);
            }
        }
    }

    let pts = map_points(spec.primary);
    if pts.len() >= 2 {
        let c = spec.primary_color;
        let fill_top = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 48);
        let fill_bot = Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 4);
        let mut mesh = Mesh::default();
        for (idx, pt) in pts.iter().enumerate() {
            mesh.colored_vertex(*pt, fill_top);
            mesh.colored_vertex(Pos2::new(pt.x, plot.bottom()), fill_bot);
            if idx + 1 < pts.len() {
                let i = (idx * 2) as u32;
                mesh.add_triangle(i, i + 1, i + 2);
                mesh.add_triangle(i + 1, i + 3, i + 2);
            }
        }
        painter.add(Shape::mesh(mesh));
        painter.add(Shape::line(pts.clone(), Stroke::new(2.0_f32, c)));

        if let Some(&last) = pts.last() {
            painter.circle_filled(last, 3.0, c);
        }

        if let Some(hover_pos) = response.hover_pos() {
            let vals: Vec<f32> = spec.primary.iter().collect();
            if let Some((idx, &pt)) = pts.iter().enumerate().min_by(|(_, a), (_, b)| {
                (a.x - hover_pos.x)
                    .abs()
                    .partial_cmp(&(b.x - hover_pos.x).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            }) {
                painter.line_segment(
                    [Pos2::new(pt.x, plot.top()), Pos2::new(pt.x, plot.bottom())],
                    Stroke::new(1.0_f32, HAIRLINE),
                );
                painter.circle_filled(pt, 3.5, Color32::WHITE);
                let val_scaled = vals[idx] * spec.hover_scale;
                painter.text(
                    Pos2::new(plot.right(), plot.top()),
                    Align2::RIGHT_TOP,
                    format!("{val_scaled:.1}{}", spec.hover_unit),
                    FontId::monospace(12.0),
                    TEXT,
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
        assert_eq!(w, 256);
        assert_eq!(h, 256);
        assert_eq!(rgba.len(), (w * h * 4) as usize);
    }
}
