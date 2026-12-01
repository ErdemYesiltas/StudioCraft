use super::client::Mode;
use crate::design::*;
use eframe::egui::{
    self, Align, Align2, Color32 as Color, FontId, Frame, Layout, Margin, Rect, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};

pub(super) const BLUE: Color = Color::from_rgb(123, 181, 255);
pub(super) const GOLD: Color = Color::from_rgb(255, 192, 124);

#[derive(Clone, Copy)]
pub(super) struct ModeCard {
    pub mode: Mode,
    pub title: &'static str,
    pub description: &'static str,
    pub icon: Icon,
    pub color: Color,
    pub hint: &'static str,
}

pub(super) const MODES: [ModeCard; 5] = [
    ModeCard {
        mode: Mode::Chat,
        title: "Sohbet",
        description: "Yerel ve API",
        icon: Icon::Note,
        color: ACCENT,
        hint: "Modele bir soru sor veya bir StudioCraft işlemi öner.",
    },
    ModeCard {
        mode: Mode::Image,
        title: "Görsel",
        description: "Metinden görsel",
        icon: Icon::Photo,
        color: MINT,
        hint: "Konuyu, kompozisyonu ve görsel tarzı yaz.",
    },
    ModeCard {
        mode: Mode::Audio,
        title: "Ses",
        description: "Konuşma ve ses",
        icon: Icon::Wave,
        color: GOLD,
        hint: "Okunacak metni veya üretilecek sesi yaz.",
    },
    ModeCard {
        mode: Mode::Video,
        title: "Video",
        description: "ComfyUI iş akışı",
        icon: Icon::Film,
        color: ROSE,
        hint: "Sahneyi, hareketi ve kamera açısını yaz.",
    },
    ModeCard {
        mode: Mode::Model3d,
        title: "3B model",
        description: "ComfyUI iş akışı",
        icon: Icon::Cube,
        color: BLUE,
        hint: "Nesnenin şekli, malzemesi ve stilini tarif et.",
    },
];

pub(super) fn surface(ui: &mut Ui, fill: Color, content: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(13)
        .inner_margin(Margin::same(15))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui);
        });
}

pub(super) fn heading(ui: &mut Ui, title: &str, symbol: Icon, accent: Color) {
    ui.horizontal(|ui| {
        badge_icon(ui, symbol, accent, 30.0);
        ui.label(label(title, 16.0, TEXT).strong());
    });
}

fn badge_icon(ui: &mut Ui, symbol: Icon, accent: Color, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter()
        .rect_filled(rect, 9, accent.gamma_multiply(0.18));
    icon(ui.painter(), symbol, rect.center(), size * 0.6, accent);
}

pub(super) fn hero(ui: &mut Ui, project: Option<&str>, running: bool) {
    surface(ui, Color::from_rgb(31, 26, 51), |ui| {
        ui.horizontal(|ui| {
            badge_icon(ui, Icon::Spark, ACCENT, 56.0);
            ui.vertical(|ui| {
                ui.label(label("AI çalışma alanı", 28.0, TEXT).strong());
                ui.label(label(
                    "Model seç, istemini yaz ve çıktıları projene kaydet.",
                    13.0,
                    MUTE,
                ));
            });
            if ui.available_width() >= 170.0 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.vertical(|ui| {
                        let (title, color) = if running {
                            ("İşlem sürüyor", GOLD)
                        } else if project.is_some() {
                            ("Proje bağlı", MINT)
                        } else {
                            ("Proje seçilmedi", MUTE)
                        };
                        crate::catalog_view::chip(ui, title, color);
                        if let Some(project) = project {
                            ui.add(egui::Label::new(label(project, 12.0, TEXT)).truncate())
                                .on_hover_text(project);
                        }
                    });
                });
            }
        });
    });
}

pub(super) fn mode_picker(ui: &mut Ui, active: &mut Mode) {
    let width = ui.available_width();
    let gap = 8.0;
    let columns = if width >= 675.0 {
        5
    } else if width >= 415.0 {
        3
    } else {
        2
    };
    let cell = (width - (columns - 1) as f32 * gap) / columns as f32;
    for row in MODES.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for card in row {
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(cell, 84.0), Sense::click());
                let selected = *active == card.mode;
                response.widget_info(|| {
                    egui::WidgetInfo::selected(
                        egui::WidgetType::SelectableLabel,
                        ui.is_enabled(),
                        selected,
                        card.title,
                    )
                });
                let highlighted = selected || response.hovered() || response.has_focus();
                let fill = if highlighted {
                    card.color.gamma_multiply(0.15)
                } else {
                    PANEL
                };
                let outline = if highlighted {
                    card.color.gamma_multiply(0.66)
                } else {
                    LINE
                };
                let painter = ui.painter().with_clip_rect(rect);
                painter.rect_filled(rect, 11, fill);
                painter.rect_stroke(rect, 11, Stroke::new(1.0_f32, outline), StrokeKind::Inside);
                let symbol = rect.left_top() + Vec2::new(13.0, 10.0);
                let tile = Rect::from_min_size(symbol, Vec2::splat(27.0));
                painter.rect_filled(tile, 7, card.color.gamma_multiply(0.24));
                icon(&painter, card.icon, tile.center(), 17.0, card.color);
                painter.text(
                    rect.left_top() + Vec2::new(13.0, 49.0),
                    Align2::LEFT_CENTER,
                    card.title,
                    FontId::proportional(15.0),
                    TEXT,
                );
                painter.text(
                    rect.left_top() + Vec2::new(13.0, 69.0),
                    Align2::LEFT_CENTER,
                    card.description,
                    FontId::proportional(11.5),
                    MUTE,
                );
                if response.clicked() {
                    *active = card.mode;
                }
            }
        });
    }
}
