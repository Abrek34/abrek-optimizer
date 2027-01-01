use eframe::egui;

pub fn apply(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.visuals = egui::Visuals::dark();
    let v = &mut style.visuals;
    v.override_text_color = Some(egui::Color32::from_rgb(230, 235, 240));
    v.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(24, 28, 34);
    v.widgets.inactive.bg_fill = egui::Color32::from_rgb(40, 46, 56);
    v.widgets.hovered.bg_fill = egui::Color32::from_rgb(55, 65, 80);
    v.widgets.active.bg_fill = egui::Color32::from_rgb(70, 120, 200);
    v.selection.bg_fill = egui::Color32::from_rgb(60, 120, 200);
    v.window_fill = egui::Color32::from_rgb(20, 24, 30);
    v.panel_fill = egui::Color32::from_rgb(20, 24, 30);
    v.extreme_bg_color = egui::Color32::from_rgb(16, 18, 24);
    ctx.set_style(style);
}

pub fn heading(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(20.0)
            .strong()
            .color(egui::Color32::from_rgb(120, 200, 255)),
    );
}
pub fn subheading(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(15.0).strong());
}
pub fn muted(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).color(egui::Color32::from_rgb(160, 170, 180)));
}
pub fn ok(ui: &mut egui::Ui, text: &str) {
    ui.colored_label(egui::Color32::from_rgb(120, 220, 120), text);
}
pub fn warn(ui: &mut egui::Ui, text: &str) {
    ui.colored_label(egui::Color32::from_rgb(255, 200, 80), text);
}
pub fn err(ui: &mut egui::Ui, text: &str) {
    ui.colored_label(egui::Color32::from_rgb(255, 110, 110), text);
}
