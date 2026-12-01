use crate::design::*;
use eframe::egui::{self, Color32, Frame, Margin, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

pub const BLUE: Color32 = Color32::from_rgb(129, 193, 255);
pub const GOLD: Color32 = Color32::from_rgb(245, 194, 126);

pub struct Profile {
    pub category: &'static str,
    pub description: &'static str,
    pub icon: Icon,
    pub color: Color32,
}

pub fn profile(
    category: &'static str,
    description: &'static str,
    icon: Icon,
    color: Color32,
) -> Profile {
    Profile {
        category,
        description,
        icon,
        color,
    }
}

pub fn craft_profile(id: &str) -> Option<Profile> {
    let data = match id.to_lowercase().as_str() {
        "photocraft" => (
            "Fotoğraf ve tasarım",
            "Görüntüleri katmanlarla düzenle ve rötuşla.",
            Icon::Photo,
            ROSE,
        ),
        "vectorcraft" => (
            "Fotoğraf ve tasarım",
            "Vektör çizimleri, şekiller ve illüstrasyonlar oluştur.",
            Icon::Pen,
            GOLD,
        ),
        "filmcraft" => (
            "Video ve animasyon",
            "Video montajı yap, renk ve sesi düzenle.",
            Icon::Film,
            BLUE,
        ),
        "lightcraft" => (
            "Fotoğraf ve tasarım",
            "Fotoğraf arşivini düzenle ve RAW görüntüleri işle.",
            Icon::Photo,
            GOLD,
        ),
        "pdfcraft" => (
            "Belge ve ofis",
            "PDF dosyalarını oku, düzenle ve koru.",
            Icon::Note,
            ROSE,
        ),
        "effectcraft" => (
            "Video ve animasyon",
            "Hareketli grafik ve görsel efekt kompozisyonları oluştur.",
            Icon::Spark,
            VIOLET,
        ),
        "bitmapfontcraft" => (
            "Fotoğraf ve tasarım",
            "Kurulu ya da eklenen bir fonttan efektli bitmap font (BMFont) üret.",
            Icon::Pen,
            MINT,
        ),
        "translationcraft" => (
            "Belge ve ofis",
            "i18next dil dosyalarını yan yana düzenle; eksik ve bozuk çevirileri bul.",
            Icon::Note,
            BLUE,
        ),
        "spine-studio" => (
            "Video ve animasyon",
            "Spine 4.2 iskeletlerini, skin’leri, mesh’leri ve animasyonları düzenle.",
            Icon::Film,
            ROSE,
        ),
        "anicraft" => (
            "Video ve animasyon",
            "İki boyutlu vektör animasyonları oluştur.",
            Icon::Spark,
            ROSE,
        ),
        "designcraft" => (
            "Fotoğraf ve tasarım",
            "Yayınlar için sayfa ve baskı düzenleri tasarla.",
            Icon::Grid,
            VIOLET,
        ),
        "figcraft" => (
            "Fotoğraf ve tasarım",
            "Arayüz tasarla ve etkileşimli prototipler oluştur.",
            Icon::Pen,
            BLUE,
        ),
        "wordcraft" => (
            "Belge ve ofis",
            "Belgeleri yaz, biçimlendir ve DOCX olarak kaydet.",
            Icon::Note,
            BLUE,
        ),
        "soundcraft" => (
            "Ses",
            "Ses kaydet, çok kanallı düzenleme ve miks yap.",
            Icon::Wave,
            MINT,
        ),
        "deckcraft" => (
            "Belge ve ofis",
            "Sunumlar ve slayt gösterileri hazırla.",
            Icon::Film,
            GOLD,
        ),
        "cadcraft" => (
            "3B ve CAD",
            "Teknik çizimler ve CAD tasarımları hazırla.",
            Icon::Cube,
            BLUE,
        ),
        "gridcraft" => (
            "Belge ve ofis",
            "Hesap tabloları oluştur ve verileri düzenle.",
            Icon::Grid,
            MINT,
        ),
        "texturecraft" => (
            "3B ve CAD",
            "Üç boyutlu modeller için yüzey dokuları boya.",
            Icon::Cube,
            ROSE,
        ),
        "materialcraft" => (
            "3B ve CAD",
            "Prosedürel malzemeler ve yüzeyler tasarla.",
            Icon::Cube,
            VIOLET,
        ),
        "craft-anything" | "craft anything" => (
            "Geliştirme",
            "Yazılımların nasıl çalıştığını incele ve yeni projeler oluştur.",
            Icon::Code,
            MINT,
        ),
        "solidcraft" => (
            "3B ve CAD",
            "Parametrik üç boyutlu CAD modelleri oluştur.",
            Icon::Cube,
            MINT,
        ),
        "mailcraft" => (
            "Belge ve ofis",
            "E-postanı, takvimini ve kişilerini yönet.",
            Icon::Mail,
            GOLD,
        ),
        _ => return None,
    };
    Some(profile(data.0, data.1, data.2, data.3))
}

pub fn tool_profile(tool: &crate::model::Tool) -> Profile {
    use crate::model::ToolKind;
    match &tool.kind {
        ToolKind::Craft(id) if id == "craft-anything" => profile(
            "Geliştirme",
            "Yerel dosyaların türünü ve temel özelliklerini incele.",
            Icon::Code,
            MINT,
        ),
        ToolKind::Craft(id) => craft_profile(id)
            .unwrap_or_else(|| profile("Craft editörü", tool.description(), Icon::App, VIOLET)),
        ToolKind::MacApp(_) => craft_profile(&tool.title).unwrap_or_else(|| {
            profile(
                "Mac uygulaması",
                "Bu Mac’te kurulu masaüstü uygulaması.",
                Icon::App,
                BLUE,
            )
        }),
        ToolKind::Notes => profile(
            "Stüdyo aracı",
            "Fikirlerini yaz ve notlarını proje klasörüne aktar.",
            Icon::Note,
            GOLD,
        ),
        ToolKind::Web(_) => profile(
            "Web aracı",
            "Kütüphaneye eklediğin web uygulamasını StudioCraft sekmesinde kullan.",
            Icon::Globe,
            MINT,
        ),
        ToolKind::Html(_) => profile(
            "Yerel HTML",
            "Bu Mac’teki HTML aracını StudioCraft sekmesinde kullan.",
            Icon::Code,
            BLUE,
        ),
    }
}

fn tint(color: Color32, strength: f32) -> Color32 {
    Color32::from_rgb(
        (22.0 + f32::from(color.r()) * strength).min(255.0) as u8,
        (22.0 + f32::from(color.g()) * strength).min(255.0) as u8,
        (32.0 + f32::from(color.b()) * strength).min(255.0) as u8,
    )
}

pub fn header(
    ui: &mut Ui,
    title: &str,
    description: &str,
    color: Color32,
    stats: &[(&str, String)],
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 130.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 14, tint(color, 0.080));
    let wide = rect.width() >= 545.0;
    if wide {
        let center = rect.right_center() - Vec2::new(130.0, 0.0);
        let art = painter.with_clip_rect(Rect::from_min_max(
            rect.left_top() + Vec2::new(rect.width() * 0.54, 2.0),
            rect.right_bottom() - Vec2::new(12.0, 2.0),
        ));
        for radius in [40.0, 58.0, 77.0, 96.0] {
            art.circle_stroke(center, radius, Stroke::new(1.0_f32, tint(color, 0.22)));
        }
        for (x, y, kind, tile_color, size) in [
            (-75.0, -29.0, Icon::Pen, ROSE, 42.0),
            (70.0, -31.0, Icon::Wave, MINT, 37.0),
            (-57.0, 43.0, Icon::Film, VIOLET, 36.0),
            (77.0, 33.0, Icon::Note, BLUE, 44.0),
            (0.0, 0.0, Icon::Brand, color, 58.0),
        ] {
            let point = center + Vec2::new(x, y);
            let tile = Rect::from_center_size(point, Vec2::splat(size));
            art.rect_filled(
                tile,
                11,
                tint(tile_color, if size > 50.0 { 0.32 } else { 0.14 }),
            );
            art.rect_stroke(
                tile,
                11,
                Stroke::new(1.0_f32, tint(tile_color, 0.37)),
                StrokeKind::Inside,
            );
            icon(&art, kind, point, size * 0.58, tile_color);
        }
    }
    painter.rect_stroke(
        rect,
        14,
        Stroke::new(1.0_f32, tint(color, 0.29)),
        StrokeKind::Inside,
    );
    let content_width = if wide {
        rect.width() - 245.0
    } else {
        rect.width() - 36.0
    };
    let content = Rect::from_min_size(
        rect.min + Vec2::new(18.0, 14.0),
        Vec2::new(content_width, 110.0),
    );
    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(content));
    ui.set_width(content_width);
    ui.label(label(title, 28.0, TEXT).strong());
    ui.label(label(description, 13.0, MUTE));
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        for (caption, value) in stats {
            chip(ui, &format!("{value} {caption}"), color);
        }
    });
}

pub fn chip(ui: &mut Ui, text: &str, color: Color32) {
    Frame::new()
        .fill(tint(color, 0.115))
        .corner_radius(6)
        .inner_margin(Margin::symmetric(7, 3))
        .show(ui, |ui| {
            ui.label(label(text, 11.0, color).strong());
        });
}

pub fn toolbar(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(SIDE)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(contents);
        });
}

pub fn grid<T>(ui: &mut Ui, values: &[T], mut render: impl FnMut(&mut Ui, &T)) {
    let width = ui.available_width();
    let columns = if width >= 750.0 {
        3
    } else if width >= 470.0 {
        2
    } else {
        1
    };
    for row in values.chunks(columns) {
        ui.columns(columns, |uis| {
            for (column, value) in uis.iter_mut().zip(row) {
                render(column, value);
            }
        });
        ui.add_space(3.0);
    }
}

pub fn card(
    ui: &mut Ui,
    title: &str,
    profile: &Profile,
    metadata: impl FnOnce(&mut Ui),
    actions: impl FnOnce(&mut Ui),
) {
    Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(12)
        .inner_margin(Margin::same(11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (art, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 49.0), Sense::hover());
            let p = ui.painter().with_clip_rect(art);
            p.rect_filled(art, 8, tint(profile.color, 0.065));
            let right = art.right_center() - Vec2::new(35.0, 0.0);
            for radius in [26.0, 38.0, 50.0] {
                p.circle_stroke(
                    right,
                    radius,
                    Stroke::new(1.0_f32, tint(profile.color, 0.16)),
                );
            }
            icon(&p, profile.icon, right, 45.0, tint(profile.color, 0.33));
            let tile =
                Rect::from_center_size(art.left_center() + Vec2::new(26.0, 0.0), Vec2::splat(34.0));
            p.rect_filled(tile, 8, tint(profile.color, 0.21));
            icon(&p, profile.icon, tile.center(), 23.0, profile.color);
            let category = Rect::from_min_size(
                art.left_top() + Vec2::new(53.0, 16.0),
                Vec2::new((art.width() - 90.0).max(58.0), 24.0),
            );
            let category = &mut ui.new_child(egui::UiBuilder::new().max_rect(category));
            category.add(
                egui::Label::new(label(profile.category, 11.5, profile.color).strong()).truncate(),
            );

            ui.add(egui::Label::new(label(title, 17.0, TEXT).strong()).truncate());
            let description_height = if ui.available_width() >= 222.0 {
                31.0
            } else {
                46.0
            };
            let (description_rect, _) = ui.allocate_exact_size(
                Vec2::new(ui.available_width(), description_height),
                Sense::hover(),
            );
            let description = &mut ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(description_rect)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            description.set_width(description_rect.width());
            description.label(label(profile.description, 12.0, MUTE));
            ui.horizontal_wrapped(metadata);
            ui.horizontal_wrapped(actions);
        });
}
