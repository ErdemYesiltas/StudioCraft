use eframe::egui::{self, Align2, Color32 as C, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2};

pub const BACK: C = C::from_rgb(15, 16, 23);
pub const SIDE: C = C::from_rgb(19, 20, 29);
pub const PANEL: C = C::from_rgb(25, 26, 38);
pub const LINE: C = C::from_rgb(41, 42, 60);
pub const TEXT: C = C::from_rgb(243, 241, 251);
pub const MUTE: C = C::from_rgb(163, 163, 184);
pub const SOFT: C = C::from_rgb(123, 125, 152);
pub const ACCENT: C = C::from_rgb(190, 169, 255);
pub const VIOLET: C = C::from_rgb(173, 145, 251);
pub const MINT: C = C::from_rgb(109, 217, 191);
pub const ROSE: C = C::from_rgb(241, 153, 195);

pub fn configure(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BACK;
    visuals.window_fill = PANEL;
    visuals.extreme_bg_color = BACK;
    visuals.override_text_color = Some(TEXT);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    visuals.widgets.inactive.bg_fill = PANEL;
    visuals.widgets.inactive.weak_bg_fill = PANEL;
    visuals.widgets.hovered.bg_fill = C::from_rgb(52, 43, 77);
    visuals.widgets.hovered.weak_bg_fill = C::from_rgb(52, 43, 77);
    visuals.selection.bg_fill = C::from_rgb(86, 64, 142);
    ctx.set_visuals(visuals);
    ctx.style_mut(|style| {
        style.spacing.item_spacing = Vec2::new(9.0, 8.0);
        style.spacing.button_padding = Vec2::new(12.0, 7.0);
    });
}

pub fn label(value: impl Into<String>, size: f32, color: C) -> RichText {
    RichText::new(value).size(size).color(color)
}

pub fn button(value: &str) -> egui::Button<'_> {
    egui::Button::new(label(value, 13.0, TEXT)).fill(PANEL)
        .stroke(Stroke::new(1.0_f32, LINE)).corner_radius(7)
}

pub fn primary(value: &str) -> egui::Button<'_> {
    egui::Button::new(label(value, 13.0, C::from_rgb(26, 16, 54)).strong())
        .fill(ACCENT).corner_radius(7)
}

#[derive(Clone, Copy)]
pub enum Icon { Brand, Home, Grid, Code, Film, Wave, Note, App, Globe, Folder, Photo, Pen, Spark, Cube, Mail, SidebarExpand, SidebarCollapse }

pub fn icon(p: &egui::Painter, kind: Icon, at: Pos2, size: f32, color: C) {
    let unit = size / 20.0;
    let pt = |x: f32, y: f32| at + Vec2::new(x, y) * unit;
    let line = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([pt(a.0, a.1), pt(b.0, b.1)], Stroke::new((1.55 * unit).max(0.9), color));
    };
    let outline = |a: (f32, f32), b: (f32, f32), round: u8| {
        p.rect_stroke(Rect::from_two_pos(pt(a.0, a.1), pt(b.0, b.1)), round,
            Stroke::new((1.5 * unit).max(0.9), color), StrokeKind::Inside);
    };
    match kind {
        Icon::Brand => {
            for y in [-4.0, 0.0, 4.0] {
                line((-7.0, y), (0.0, y - 4.0));
                line((0.0, y - 4.0), (7.0, y));
                line((7.0, y), (0.0, y + 4.0));
                line((0.0, y + 4.0), (-7.0, y));
            }
        }
        Icon::Home => {
            line((-8.0, 0.0), (0.0, -7.0));
            line((0.0, -7.0), (8.0, 0.0));
            outline((-6.0, -1.0), (6.0, 7.0), 1);
        }
        Icon::Grid | Icon::App => {
            for x in [-7.5, 1.0] {
                for y in [-7.5, 1.0] {
                    outline((x, y), (x + 6.5, y + 6.5), 1);
                }
            }
        }
        Icon::Code => {
            line((-4.0, -4.0), (-8.0, 0.0));
            line((-8.0, 0.0), (-4.0, 4.0));
            line((4.0, -4.0), (8.0, 0.0));
            line((8.0, 0.0), (4.0, 4.0));
            line((2.0, -7.0), (-2.0, 7.0));
        }
        Icon::Film => {
            outline((-8.0, -6.0), (8.0, 6.0), 2);
            line((-3.0, -6.0), (-3.0, 6.0));
            line((3.0, -6.0), (3.0, 6.0));
            line((-8.0, 0.0), (-3.0, 0.0));
            line((3.0, 0.0), (8.0, 0.0));
        }
        Icon::Wave => {
            for (x, h) in [(-8.0, 2.0), (-4.0, 4.0), (0.0, 8.0), (4.0, 4.0), (8.0, 2.0)] {
                line((x, -h), (x, h));
            }
        }
        Icon::Note => {
            outline((-6.0, -8.0), (6.0, 8.0), 2);
            line((-3.0, -3.0), (3.0, -3.0));
            line((-3.0, 1.0), (3.0, 1.0));
            line((-3.0, 5.0), (1.0, 5.0));
        }
        Icon::Globe => {
            p.circle_stroke(at, 7.5 * unit, Stroke::new(1.3 * unit, color));
            line((-7.0, 0.0), (7.0, 0.0));
            line((0.0, -7.0), (0.0, 7.0));
        }
        Icon::Photo => {
            outline((-8.0, -6.0), (8.0, 6.0), 2);
            p.circle_filled(pt(3.0, -2.0), 1.4 * unit, color);
            line((-7.0, 4.0), (-2.0, -1.0));
            line((-2.0, -1.0), (4.0, 5.0));
        }
        Icon::Pen => {
            line((-7.0, 6.0), (-4.0, -2.0));
            line((-4.0, -2.0), (4.0, -7.0));
            line((4.0, -7.0), (7.0, -4.0));
            line((7.0, -4.0), (2.0, 4.0));
            line((2.0, 4.0), (-7.0, 6.0));
            line((-7.0, 6.0), (-1.0, 0.0));
        }
        Icon::Spark => {
            for (a, b) in [((-7.0, 0.0), (-2.0, -2.0)), ((-2.0, -2.0), (0.0, -8.0)),
                ((0.0, -8.0), (2.0, -2.0)), ((2.0, -2.0), (7.0, 0.0)),
                ((7.0, 0.0), (2.0, 2.0)), ((2.0, 2.0), (0.0, 8.0)),
                ((0.0, 8.0), (-2.0, 2.0)), ((-2.0, 2.0), (-7.0, 0.0))] { line(a, b); }
        }
        Icon::Cube => {
            let top = (0.0, -8.0);
            let left = (-7.0, -4.0);
            let right = (7.0, -4.0);
            let front = (0.0, 0.0);
            for (a, b) in [(top, left), (top, right), (left, front), (right, front),
                (left, (-7.0, 4.0)), (right, (7.0, 4.0)), (front, (0.0, 8.0)),
                ((-7.0, 4.0), (0.0, 8.0)), ((7.0, 4.0), (0.0, 8.0))] { line(a, b); }
        }
        Icon::Mail => {
            outline((-8.0, -6.0), (8.0, 6.0), 2);
            line((-7.0, -5.0), (0.0, 1.0));
            line((0.0, 1.0), (7.0, -5.0));
        }
        Icon::SidebarExpand | Icon::SidebarCollapse => {
            outline((-8.0, -7.0), (8.0, 7.0), 2);
            line((-3.0, -7.0), (-3.0, 7.0));
            let (tail, tip) = if matches!(kind, Icon::SidebarExpand) { (0.5, 4.5) } else { (4.5, 0.5) };
            line((tail, -3.0), (tip, 0.0));
            line((tip, 0.0), (tail, 3.0));
        }
        Icon::Folder => {
            outline((-8.0, -4.0), (8.0, 6.0), 2);
            line((-7.0, -4.0), (-5.0, -7.0));
            line((-5.0, -7.0), (-1.0, -7.0));
            line((-1.0, -7.0), (1.0, -4.0));
        }
    }
}

pub fn emblem(p: &egui::Painter, rect: Rect, kind: Icon, color: C) {
    p.rect_filled(rect, 8, C::from_rgb(color.r() / 5 + 18, color.g() / 5 + 17, color.b() / 5 + 24));
    icon(p, kind, rect.center(), 19.0, color);
}

pub fn nav(ui: &mut Ui, title: &str, kind: Icon, active: bool, compact: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 38.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, ui.is_enabled(), active, title));
    let fill = if active { C::from_rgb(43, 34, 64) } else if response.hovered() { PANEL } else { SIDE };
    ui.painter().rect_filled(rect, 7, fill);
    if active {
        ui.painter().rect_filled(Rect::from_min_size(rect.left_center() - Vec2::new(0.0, 8.0), Vec2::new(2.0, 16.0)), 1, ACCENT);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(rect, 7, Stroke::new(1.0_f32, ACCENT), StrokeKind::Inside);
    }
    let color = if active { ACCENT } else { MUTE };
    if compact {
        icon(ui.painter(), kind, rect.center(), 19.0, color);
        response.on_hover_text(title)
    } else {
        icon(ui.painter(), kind, rect.left_center() + Vec2::new(18.0, 0.0), 17.0, color);
        ui.painter().with_clip_rect(rect).text(rect.left_center() + Vec2::new(36.0, 0.0),
            Align2::LEFT_CENTER, title, FontId::proportional(13.5), color);
        response
    }
}

pub fn icon_button(ui: &mut Ui, title: &str, kind: Icon, width: f32, prominent: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), title));
    let (fill, color) = if prominent { (ACCENT, C::from_rgb(26, 16, 54)) }
        else if response.hovered() { (PANEL, ACCENT) }
        else { (SIDE, MUTE) };
    ui.painter().rect_filled(rect, 7, fill);
    if response.has_focus() {
        ui.painter().rect_stroke(rect, 7, Stroke::new(1.0_f32, if prominent { color } else { ACCENT }), StrokeKind::Inside);
    }
    icon(ui.painter(), kind, rect.center(), 20.0, color);
    response
}
