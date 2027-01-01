//! Uygulama teması: koyu, yüksek kontrastlı palet ve ortak kart/navigasyon
//! bileşenleri. Tüm renkler burada tanımlıdır; ekran kodları sabit renk yazmaz.

use eframe::egui::{self, Color32, FontFamily, FontId, Margin, Rounding, Stroke, TextStyle};

pub const BG: Color32 = Color32::from_rgb(13, 17, 23);
pub const PANEL: Color32 = Color32::from_rgb(18, 23, 31);
pub const CARD: Color32 = Color32::from_rgb(23, 30, 40);
pub const CARD_HOVER: Color32 = Color32::from_rgb(32, 42, 56);
pub const INPUT: Color32 = Color32::from_rgb(11, 15, 21);
pub const BORDER: Color32 = Color32::from_rgb(42, 54, 70);
pub const TEXT: Color32 = Color32::from_rgb(230, 237, 243);
pub const MUTED: Color32 = Color32::from_rgb(148, 163, 184);
pub const ACCENT: Color32 = Color32::from_rgb(76, 154, 255);
pub const ACCENT_DARK: Color32 = Color32::from_rgb(38, 86, 160);
pub const SUCCESS: Color32 = Color32::from_rgb(61, 220, 151);
pub const WARNING: Color32 = Color32::from_rgb(255, 184, 92);
pub const DANGER: Color32 = Color32::from_rgb(255, 105, 125);
pub const INFO: Color32 = Color32::from_rgb(125, 190, 255);
pub const EXTREME: Color32 = Color32::from_rgb(10, 13, 18);

pub fn apply(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(14.0, 8.0);
    style.spacing.window_margin = Margin::same(14.0);
    style.spacing.menu_margin = Margin::same(8.0);
    style.spacing.interact_size.y = 30.0;
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(12.0, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(13.0, FontFamily::Monospace),
    );
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(22.0, FontFamily::Proportional),
    );

    let mut visuals = egui::Visuals::dark();
    visuals.override_text_color = Some(TEXT);
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.extreme_bg_color = EXTREME;
    visuals.faint_bg_color = CARD;
    visuals.code_bg_color = INPUT;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.window_rounding = Rounding::same(14.0);
    visuals.menu_rounding = Rounding::same(10.0);
    visuals.window_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 8.0),
        blur: 24.0,
        spread: 0.0,
        color: Color32::from_black_alpha(120),
    };
    visuals.popup_shadow = egui::epaint::Shadow {
        offset: egui::vec2(0.0, 4.0),
        blur: 16.0,
        spread: 0.0,
        color: Color32::from_black_alpha(110),
    };
    visuals.hyperlink_color = ACCENT;
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(76, 154, 255, 90);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);

    visuals.widgets.noninteractive.bg_fill = CARD;
    visuals.widgets.noninteractive.weak_bg_fill = CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.noninteractive.rounding = Rounding::same(10.0);

    visuals.widgets.inactive.bg_fill = Color32::from_rgb(33, 43, 58);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(33, 43, 58);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.inactive.rounding = Rounding::same(8.0);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(44, 58, 78);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(44, 58, 78);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.rounding = Rounding::same(8.0);
    visuals.widgets.hovered.expansion = 1.0;

    visuals.widgets.active.bg_fill = ACCENT;
    visuals.widgets.active.weak_bg_fill = ACCENT;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.rounding = Rounding::same(8.0);

    visuals.widgets.open.bg_fill = Color32::from_rgb(44, 58, 78);
    visuals.widgets.open.weak_bg_fill = Color32::from_rgb(44, 58, 78);
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.open.rounding = Rounding::same(8.0);

    style.visuals = visuals;
    ctx.set_style(style);
    install_fallback_fonts(ctx);
}

/// Gömülü yazı tiplerinde olmayan ok/işaret glifleri (→, ✓, ✗, ●) için
/// sistemde varsa DejaVu / Noto Symbols yazı tiplerini yedek olarak ekler.
fn install_fallback_fonts(ctx: &egui::Context) {
    let candidates = [
        ("system-dejavu", "/usr/share/fonts/TTF/DejaVuSans.ttf"),
        (
            "system-noto-symbols2",
            "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf",
        ),
        (
            "system-noto-symbols",
            "/usr/share/fonts/noto/NotoSansSymbols-Regular.ttf",
        ),
        ("system-freefont", "/usr/share/fonts/gnu-free/FreeSans.ttf"),
    ];
    let mut defs = egui::FontDefinitions::default();
    let mut added = Vec::new();
    for (name, path) in candidates {
        let Ok(bytes) = std::fs::read(path) else {
            continue;
        };
        defs.font_data
            .insert((*name).to_string(), egui::FontData::from_owned(bytes));
        added.push((*name).to_string());
    }
    if added.is_empty() {
        return;
    }
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        if let Some(list) = defs.families.get_mut(&family) {
            list.extend(added.iter().cloned());
        }
    }
    ctx.set_fonts(defs);
}

/// Sayfa başlığı: solda vurgu çubuğu, yanında kalın başlık.
pub fn heading(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(4.0, 24.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, Rounding::same(2.0), ACCENT);
        ui.label(egui::RichText::new(text).size(22.0).strong().color(TEXT));
    });
}

pub fn subheading(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(15.0).strong().color(TEXT));
}

pub fn muted(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(13.0).color(MUTED));
}

pub fn ok(ui: &mut egui::Ui, text: &str) {
    ui.colored_label(SUCCESS, text);
}

pub fn warn(ui: &mut egui::Ui, text: &str) {
    ui.colored_label(WARNING, text);
}

pub fn err(ui: &mut egui::Ui, text: &str) {
    ui.colored_label(DANGER, text);
}

/// İçeriği dolgulu, ince çerçeveli ve yuvarlatılmış bir kart içine alır.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::none()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(Rounding::same(12.0))
        .inner_margin(Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// Ana sayfadaki metrik kartları (eşit boyutlu).
pub fn stat_card(ui: &mut egui::Ui, title: &str, value: &str, sub: &str, color: Color32) {
    egui::Frame::none()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .rounding(Rounding::same(12.0))
        .inner_margin(Margin::same(12.0))
        .show(ui, |ui| {
            ui.set_min_size(egui::vec2(148.0, 84.0));
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(title).size(12.0).strong().color(MUTED));
                ui.label(egui::RichText::new(value).size(24.0).strong().color(color));
                ui.label(egui::RichText::new(sub).size(12.0).color(MUTED));
            });
        });
}

/// Küçük renkli etiket (pill).
pub fn pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    egui::Frame::none()
        .fill(bg)
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::symmetric(8.0, 3.0))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(12.0).strong().color(fg));
        });
}

/// Sol menüde tam genişlikte gezinme düğmesi.
pub fn nav_button(ui: &mut egui::Ui, text: &str, active: bool) -> egui::Response {
    let width = ui.available_width().max(80.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, 36.0), egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let fill = if active {
            ACCENT
        } else if hovered {
            CARD_HOVER
        } else {
            Color32::TRANSPARENT
        };
        let fg = if active || hovered {
            Color32::WHITE
        } else {
            TEXT
        };
        let painter = ui.painter();
        painter.rect_filled(rect, Rounding::same(9.0), fill);
        if active {
            let bar = egui::Rect::from_min_size(
                egui::pos2(rect.left() + 6.0, rect.center().y - 9.0),
                egui::vec2(3.0, 18.0),
            );
            painter.rect_filled(bar, Rounding::same(2.0), Color32::WHITE);
        }
        painter.text(
            egui::pos2(rect.left() + 18.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            FontId::new(14.0, FontFamily::Proportional),
            fg,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Sol üst köşedeki "A" logosu.
pub fn logo(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(10.0), ACCENT);
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "A",
        FontId::new(21.0, FontFamily::Proportional),
        Color32::WHITE,
    );
}

pub fn score_color(score: i32) -> Color32 {
    if score >= 80 {
        SUCCESS
    } else if score >= 50 {
        WARNING
    } else {
        DANGER
    }
}
