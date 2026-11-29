use egui::{Color32, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Sliders,
    Image,
    Gear,
    Refresh,
    Plug,
    PenNib,
    Save,
    Play,
    Pause,
    Stop,
    Frame,
    Home,
    Unlock,
    Target,
    Bolt,
    FolderOpen,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    ArrowUpLeft,
    ArrowUpRight,
    ArrowDownLeft,
    ArrowDownRight,
    Check,
    Warning,
    Code,
    Copy,
    Info,
    Trash,
    Plus,
    Layers,
}

/// Draw a crisp vector icon inside a square `size x size` rect.
pub fn paint_icon(ui: &Ui, rect: Rect, icon: Icon, color: Color32) {
    let p = ui.painter();
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.40;
    let stroke = Stroke::new(1.5_f32, color);
    let thin = Stroke::new(1.25_f32, color);

    match icon {
        Icon::Sliders => {
            for (i, knob_x) in [-0.35_f32, 0.35, -0.1].iter().enumerate() {
                let y = c.y + (i as f32 - 1.0) * r * 0.65;
                p.line_segment([Pos2::new(c.x - r, y), Pos2::new(c.x + r, y)], thin);
                p.circle_filled(Pos2::new(c.x + knob_x * r, y), r * 0.22, color);
            }
        }
        Icon::Image => {
            let box_r = Rect::from_center_size(c, Vec2::splat(r * 1.9));
            p.rect_stroke(box_r, 2.0, stroke, StrokeKind::Middle);
            p.circle_filled(Pos2::new(c.x - r * 0.4, c.y - r * 0.35), r * 0.2, color);
            let pts = [
                Pos2::new(box_r.left() + 2.0, box_r.bottom() - 2.0),
                Pos2::new(c.x - r * 0.15, c.y + r * 0.05),
                Pos2::new(c.x + r * 0.2, c.y + r * 0.35),
                Pos2::new(c.x + r * 0.55, c.y - r * 0.1),
                Pos2::new(box_r.right() - 2.0, box_r.bottom() - 2.0),
            ];
            for w in pts.windows(2) {
                p.line_segment([w[0], w[1]], thin);
            }
        }
        Icon::Gear => {
            p.circle_stroke(c, r * 0.52, stroke);
            p.circle_stroke(c, r * 0.20, thin);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let p1 = c + Vec2::angled(ang) * (r * 0.62);
                let p2 = c + Vec2::angled(ang) * (r * 0.98);
                p.line_segment([p1, p2], stroke);
            }
        }
        Icon::Refresh => {
            let n = 14;
            let start = -0.3_f32;
            let end = std::f32::consts::PI * 1.45;
            let pts: Vec<Pos2> = (0..=n)
                .map(|i| {
                    let t = i as f32 / n as f32;
                    let a = start + t * (end - start);
                    c + Vec2::angled(a) * (r * 0.78)
                })
                .collect();
            for w in pts.windows(2) {
                p.line_segment([w[0], w[1]], stroke);
            }
            let tip = *pts.last().unwrap();
            p.line_segment([tip, tip + Vec2::new(-r * 0.35, -r * 0.15)], stroke);
            p.line_segment([tip, tip + Vec2::new(r * 0.05, -r * 0.38)], stroke);
        }
        Icon::Plug => {
            p.line_segment(
                [Pos2::new(c.x - r * 0.3, c.y - r * 0.8), Pos2::new(c.x - r * 0.3, c.y - r * 0.3)],
                stroke,
            );
            p.line_segment(
                [Pos2::new(c.x + r * 0.3, c.y - r * 0.8), Pos2::new(c.x + r * 0.3, c.y - r * 0.3)],
                stroke,
            );
            let body = Rect::from_min_max(
                Pos2::new(c.x - r * 0.55, c.y - r * 0.3),
                Pos2::new(c.x + r * 0.55, c.y + r * 0.35),
            );
            p.rect_stroke(body, 2.0, stroke, StrokeKind::Middle);
            p.line_segment(
                [Pos2::new(c.x, c.y + r * 0.35), Pos2::new(c.x, c.y + r * 0.9)],
                stroke,
            );
        }
        Icon::PenNib => {
            let pts = [
                Pos2::new(c.x + r * 0.75, c.y - r * 0.75),
                Pos2::new(c.x - r * 0.55, c.y + r * 0.15),
                Pos2::new(c.x - r * 0.85, c.y + r * 0.85),
                Pos2::new(c.x - r * 0.15, c.y + r * 0.55),
                Pos2::new(c.x + r * 0.75, c.y - r * 0.75),
            ];
            for w in pts.windows(2) {
                p.line_segment([w[0], w[1]], stroke);
            }
            p.line_segment(
                [Pos2::new(c.x - r * 0.85, c.y + r * 0.85), Pos2::new(c.x - r * 0.25, c.y + r * 0.25)],
                thin,
            );
        }
        Icon::Save => {
            let box_r = Rect::from_center_size(c, Vec2::splat(r * 1.8));
            p.rect_stroke(box_r, 1.5, stroke, StrokeKind::Middle);
            let top = Rect::from_min_max(
                Pos2::new(box_r.left() + r * 0.35, box_r.top()),
                Pos2::new(box_r.right() - r * 0.35, c.y - r * 0.1),
            );
            p.rect_stroke(top, 0.0, thin, StrokeKind::Middle);
            let bot = Rect::from_min_max(
                Pos2::new(box_r.left() + r * 0.3, c.y + r * 0.2),
                Pos2::new(box_r.right() - r * 0.3, box_r.bottom()),
            );
            p.rect_stroke(bot, 0.0, thin, StrokeKind::Middle);
        }
        Icon::Play => {
            let pts = vec![
                Pos2::new(c.x - r * 0.55, c.y - r * 0.75),
                Pos2::new(c.x + r * 0.75, c.y),
                Pos2::new(c.x - r * 0.55, c.y + r * 0.75),
            ];
            p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Pause => {
            let w = r * 0.32;
            let h = r * 1.45;
            p.rect_filled(
                Rect::from_center_size(Pos2::new(c.x - r * 0.38, c.y), Vec2::new(w, h)),
                1.0,
                color,
            );
            p.rect_filled(
                Rect::from_center_size(Pos2::new(c.x + r * 0.38, c.y), Vec2::new(w, h)),
                1.0,
                color,
            );
        }
        Icon::Stop => {
            p.rect_filled(
                Rect::from_center_size(c, Vec2::splat(r * 1.35)),
                1.5,
                color,
            );
        }
        Icon::Frame => {
            let box_r = Rect::from_center_size(c, Vec2::splat(r * 1.75));
            p.rect_stroke(box_r, 1.0, stroke, StrokeKind::Middle);
        }
        Icon::Home => {
            let pts = [
                Pos2::new(c.x - r * 0.85, c.y - r * 0.05),
                Pos2::new(c.x, c.y - r * 0.85),
                Pos2::new(c.x + r * 0.85, c.y - r * 0.05),
            ];
            p.line_segment([pts[0], pts[1]], stroke);
            p.line_segment([pts[1], pts[2]], stroke);
            let body = Rect::from_min_max(
                Pos2::new(c.x - r * 0.58, c.y - r * 0.1),
                Pos2::new(c.x + r * 0.58, c.y + r * 0.78),
            );
            p.rect_stroke(body, 1.0, stroke, StrokeKind::Middle);
        }
        Icon::Unlock => {
            let body = Rect::from_min_max(
                Pos2::new(c.x - r * 0.65, c.y - r * 0.05),
                Pos2::new(c.x + r * 0.65, c.y + r * 0.8),
            );
            p.rect_stroke(body, 1.5, stroke, StrokeKind::Middle);
            let shackle = [
                Pos2::new(c.x - r * 0.35, c.y - r * 0.05),
                Pos2::new(c.x - r * 0.35, c.y - r * 0.55),
                Pos2::new(c.x + r * 0.35, c.y - r * 0.7),
            ];
            p.line_segment([shackle[0], shackle[1]], stroke);
            p.line_segment([shackle[1], shackle[2]], stroke);
        }
        Icon::Target => {
            p.circle_stroke(c, r * 0.65, stroke);
            p.line_segment([Pos2::new(c.x - r, c.y), Pos2::new(c.x + r, c.y)], thin);
            p.line_segment([Pos2::new(c.x, c.y - r), Pos2::new(c.x, c.y + r)], thin);
        }
        Icon::Bolt => {
            let pts = [
                Pos2::new(c.x + r * 0.15, c.y - r * 0.9),
                Pos2::new(c.x - r * 0.45, c.y + r * 0.05),
                Pos2::new(c.x + r * 0.05, c.y + r * 0.05),
                Pos2::new(c.x - r * 0.15, c.y + r * 0.9),
                Pos2::new(c.x + r * 0.45, c.y - r * 0.05),
                Pos2::new(c.x - r * 0.05, c.y - r * 0.05),
                Pos2::new(c.x + r * 0.15, c.y - r * 0.9),
            ];
            for w in pts.windows(2) {
                p.line_segment([w[0], w[1]], stroke);
            }
        }
        Icon::FolderOpen => {
            let pts = [
                Pos2::new(c.x - r * 0.85, c.y + r * 0.65),
                Pos2::new(c.x - r * 0.85, c.y - r * 0.65),
                Pos2::new(c.x - r * 0.15, c.y - r * 0.65),
                Pos2::new(c.x + r * 0.05, c.y - r * 0.35),
                Pos2::new(c.x + r * 0.85, c.y - r * 0.35),
                Pos2::new(c.x + r * 0.85, c.y + r * 0.65),
                Pos2::new(c.x - r * 0.85, c.y + r * 0.65),
            ];
            for w in pts.windows(2) {
                p.line_segment([w[0], w[1]], stroke);
            }
        }
        Icon::ArrowUp => draw_arrow(p, c, Vec2::new(0.0, -1.0), r, stroke),
        Icon::ArrowDown => draw_arrow(p, c, Vec2::new(0.0, 1.0), r, stroke),
        Icon::ArrowLeft => draw_arrow(p, c, Vec2::new(-1.0, 0.0), r, stroke),
        Icon::ArrowRight => draw_arrow(p, c, Vec2::new(1.0, 0.0), r, stroke),
        Icon::ArrowUpLeft => draw_arrow(p, c, Vec2::new(-0.707, -0.707), r, stroke),
        Icon::ArrowUpRight => draw_arrow(p, c, Vec2::new(0.707, -0.707), r, stroke),
        Icon::ArrowDownLeft => draw_arrow(p, c, Vec2::new(-0.707, 0.707), r, stroke),
        Icon::ArrowDownRight => draw_arrow(p, c, Vec2::new(0.707, 0.707), r, stroke),
        Icon::Check => {
            p.line_segment(
                [Pos2::new(c.x - r * 0.7, c.y), Pos2::new(c.x - r * 0.15, c.y + r * 0.55)],
                stroke,
            );
            p.line_segment(
                [Pos2::new(c.x - r * 0.15, c.y + r * 0.55), Pos2::new(c.x + r * 0.75, c.y - r * 0.55)],
                stroke,
            );
        }
        Icon::Warning => {
            let top = Pos2::new(c.x, c.y - r * 0.8);
            let bl = Pos2::new(c.x - r * 0.8, c.y + r * 0.7);
            let br = Pos2::new(c.x + r * 0.8, c.y + r * 0.7);
            p.line_segment([top, bl], stroke);
            p.line_segment([bl, br], stroke);
            p.line_segment([br, top], stroke);
            p.line_segment([Pos2::new(c.x, c.y - r * 0.25), Pos2::new(c.x, c.y + r * 0.2)], stroke);
            p.circle_filled(Pos2::new(c.x, c.y + r * 0.45), r * 0.12, color);
        }
        Icon::Code => {
            // < >
            p.line_segment([Pos2::new(c.x - r * 0.3, c.y - r * 0.5), Pos2::new(c.x - r * 0.85, c.y)], stroke);
            p.line_segment([Pos2::new(c.x - r * 0.85, c.y), Pos2::new(c.x - r * 0.3, c.y + r * 0.5)], stroke);
            p.line_segment([Pos2::new(c.x + r * 0.3, c.y - r * 0.5), Pos2::new(c.x + r * 0.85, c.y)], stroke);
            p.line_segment([Pos2::new(c.x + r * 0.85, c.y), Pos2::new(c.x + r * 0.3, c.y + r * 0.5)], stroke);
        }
        Icon::Copy => {
            let back = Rect::from_min_max(
                Pos2::new(c.x - r * 0.75, c.y - r * 0.75),
                Pos2::new(c.x + r * 0.35, c.y + r * 0.35),
            );
            let front = Rect::from_min_max(
                Pos2::new(c.x - r * 0.35, c.y - r * 0.35),
                Pos2::new(c.x + r * 0.75, c.y + r * 0.75),
            );
            p.rect_stroke(back, 1.0, thin, StrokeKind::Middle);
            p.rect_filled(front, 1.0, Color32::from_rgb(36, 45, 57));
            p.rect_stroke(front, 1.0, stroke, StrokeKind::Middle);
        }
        Icon::Info => {
            p.circle_stroke(c, r * 0.85, thin);
            p.circle_filled(Pos2::new(c.x, c.y - r * 0.38), r * 0.13, color);
            p.line_segment(
                [Pos2::new(c.x, c.y - r * 0.1), Pos2::new(c.x, c.y + r * 0.48)],
                Stroke::new(1.5_f32, color),
            );
        }
        Icon::Trash => {
            p.line_segment(
                [Pos2::new(c.x - r * 0.7, c.y - r * 0.55), Pos2::new(c.x + r * 0.7, c.y - r * 0.55)],
                stroke,
            );
            p.line_segment(
                [Pos2::new(c.x - r * 0.25, c.y - r * 0.8), Pos2::new(c.x + r * 0.25, c.y - r * 0.8)],
                thin,
            );
            let body = Rect::from_min_max(
                Pos2::new(c.x - r * 0.52, c.y - r * 0.45),
                Pos2::new(c.x + r * 0.52, c.y + r * 0.78),
            );
            p.rect_stroke(body, 1.0, stroke, StrokeKind::Middle);
            p.line_segment(
                [Pos2::new(c.x - r * 0.18, c.y - r * 0.2), Pos2::new(c.x - r * 0.18, c.y + r * 0.5)],
                thin,
            );
            p.line_segment(
                [Pos2::new(c.x + r * 0.18, c.y - r * 0.2), Pos2::new(c.x + r * 0.18, c.y + r * 0.5)],
                thin,
            );
        }
        Icon::Plus => {
            p.line_segment([Pos2::new(c.x - r * 0.75, c.y), Pos2::new(c.x + r * 0.75, c.y)], stroke);
            p.line_segment([Pos2::new(c.x, c.y - r * 0.75), Pos2::new(c.x, c.y + r * 0.75)], stroke);
        }
        Icon::Layers => {
            let top = [
                Pos2::new(c.x, c.y - r * 0.8),
                Pos2::new(c.x + r * 0.8, c.y - r * 0.35),
                Pos2::new(c.x, c.y + r * 0.1),
                Pos2::new(c.x - r * 0.8, c.y - r * 0.35),
                Pos2::new(c.x, c.y - r * 0.8),
            ];
            for w in top.windows(2) {
                p.line_segment([w[0], w[1]], stroke);
            }
            p.line_segment(
                [Pos2::new(c.x - r * 0.8, c.y + r * 0.15), Pos2::new(c.x, c.y + r * 0.6)],
                thin,
            );
            p.line_segment(
                [Pos2::new(c.x, c.y + r * 0.6), Pos2::new(c.x + r * 0.8, c.y + r * 0.15)],
                thin,
            );
        }
    }
}

fn draw_arrow(p: &egui::Painter, c: Pos2, dir: Vec2, r: f32, stroke: Stroke) {
    let tip = c + dir * (r * 0.75);
    let tail = c - dir * (r * 0.75);
    p.line_segment([tail, tip], stroke);
    let perp = Vec2::new(-dir.y, dir.x);
    let head_back = tip - dir * (r * 0.48);
    p.line_segment([tip, head_back + perp * (r * 0.42)], stroke);
    p.line_segment([tip, head_back - perp * (r * 0.42)], stroke);
}

/// Button with a crisp vector icon + optional text label, forced to a specific size.
pub fn icon_button_sized(ui: &mut Ui, size: Vec2, icon: Icon, text: &str) -> Response {
    let icon_size = 14.0;
    let gap = if text.is_empty() { 0.0 } else { 5.0 };
    let font_id = egui::TextStyle::Button.resolve(ui.style());
    let galley = if text.is_empty() {
        None
    } else {
        Some(ui.painter().layout_no_wrap(
            text.to_string(),
            font_id,
            ui.visuals().text_color(),
        ))
    };

    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        ui.painter()
            .rect(rect, visuals.corner_radius, visuals.weak_bg_fill, visuals.bg_stroke, StrokeKind::Middle);

        let fg = visuals.text_color();
        let content_w = icon_size + gap + galley.as_ref().map_or(0.0, |g| g.size().x);
        let start_x = rect.center().x - content_w * 0.5;
        let icon_rect = Rect::from_min_size(
            Pos2::new(start_x, rect.center().y - icon_size * 0.5),
            Vec2::splat(icon_size),
        );
        paint_icon(ui, icon_rect, icon, fg);

        if let Some(galley) = galley {
            let text_pos = Pos2::new(
                icon_rect.right() + gap,
                rect.center().y - galley.size().y * 0.5,
            );
            ui.painter().galley(text_pos, galley, fg);
        }
    }
    response
}

/// Button with a crisp vector icon + optional text label.
pub fn icon_button(ui: &mut Ui, icon: Icon, text: &str) -> Response {
    icon_button_colored(ui, icon, text, None, None)
}

pub fn icon_button_colored(
    ui: &mut Ui,
    icon: Icon,
    text: &str,
    fill: Option<Color32>,
    text_color: Option<Color32>,
) -> Response {
    let padding = ui.spacing().button_padding;
    let icon_size = 14.0;
    let gap = if text.is_empty() { 0.0 } else { 5.0 };

    let font_id = egui::TextStyle::Button.resolve(ui.style());
    let galley = if text.is_empty() {
        None
    } else {
        Some(ui.painter().layout_no_wrap(
            text.to_string(),
            font_id,
            text_color.unwrap_or_else(|| ui.visuals().text_color()),
        ))
    };

    let text_w = galley.as_ref().map_or(0.0, |g| g.size().x);
    let text_h = galley.as_ref().map_or(icon_size, |g| g.size().y);
    let total_w = padding.x * 2.0 + icon_size + gap + text_w;
    let total_h = (padding.y * 2.0 + text_h.max(icon_size)).max(22.0);

    let (rect, response) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::click());
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        let bg = fill.unwrap_or(visuals.weak_bg_fill);
        let bg = if response.hovered() && fill.is_some() {
            bg.gamma_multiply(1.15)
        } else {
            bg
        };
        ui.painter()
            .rect(rect, visuals.corner_radius, bg, visuals.bg_stroke, StrokeKind::Middle);

        let fg = text_color.unwrap_or(visuals.text_color());
        let icon_rect = Rect::from_min_size(
            Pos2::new(rect.left() + padding.x, rect.center().y - icon_size * 0.5),
            Vec2::splat(icon_size),
        );
        paint_icon(ui, icon_rect, icon, fg);

        if let Some(galley) = galley {
            let text_pos = Pos2::new(
                icon_rect.right() + gap,
                rect.center().y - galley.size().y * 0.5,
            );
            ui.painter().galley(text_pos, galley, fg);
        }
    }
    response
}

/// Selectable tab button with a crisp vector icon + label.
pub fn icon_tab<T: PartialEq>(ui: &mut Ui, current: &mut T, value: T, icon: Icon, text: &str) -> Response {
    let selected = *current == value;
    let padding = ui.spacing().button_padding;
    let icon_size = 14.0;
    let gap = 5.0;
    let font_id = egui::TextStyle::Button.resolve(ui.style());
    let fg = if selected {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().text_color()
    };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font_id, fg);
    let total_w = padding.x * 2.0 + icon_size + gap + galley.size().x;
    let total_h = (padding.y * 2.0 + galley.size().y.max(icon_size)).max(24.0);

    let (rect, response) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::click());
    if response.clicked() {
        *current = value;
    }
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        let bg = if selected {
            ui.visuals().selection.bg_fill
        } else if response.hovered() {
            visuals.bg_fill
        } else {
            Color32::TRANSPARENT
        };
        ui.painter()
            .rect(rect, visuals.corner_radius, bg, Stroke::NONE, StrokeKind::Middle);

        let icon_rect = Rect::from_min_size(
            Pos2::new(rect.left() + padding.x, rect.center().y - icon_size * 0.5),
            Vec2::splat(icon_size),
        );
        paint_icon(ui, icon_rect, icon, fg);
        let text_pos = Pos2::new(
            icon_rect.right() + gap,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, galley, fg);
    }
    response
}

/// Small `(i)` info tip icon that shows a tooltip explaining what a setting does on hover.
pub fn tip_icon(ui: &mut Ui, explanation: &str) {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let color = if response.hovered() {
            Color32::from_rgb(130, 195, 255)
        } else {
            Color32::from_rgb(135, 148, 165)
        };
        paint_icon(ui, rect, Icon::Info, color);
    }
    response.on_hover_text(explanation);
}
