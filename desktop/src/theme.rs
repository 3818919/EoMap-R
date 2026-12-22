use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Frame, Margin, RichText, Stroke, TextStyle, vec2,
};

// The default Legends colours are shared by style.css and rpg-ui.css in the client.
pub const ACCENT: Color32 = Color32::from_rgb(239, 200, 150);
pub const TEXT: Color32 = Color32::from_rgb(244, 231, 209);
pub const MUTED: Color32 = Color32::from_rgb(215, 193, 164);
pub const DIM: Color32 = Color32::from_rgb(184, 158, 128);
pub const DANGER: Color32 = Color32::from_rgb(247, 156, 150);

const DARK: Color32 = Color32::from_rgb(25, 23, 21);
const CONTROL: Color32 = Color32::from_rgb(43, 34, 27);
const HEADER: Color32 = Color32::from_rgb(58, 37, 23);
const HIGHLIGHT: Color32 = Color32::from_rgb(73, 47, 30);
const INPUT: Color32 = Color32::from_rgb(17, 15, 14);
const EDGE: Color32 = Color32::from_rgb(83, 62, 46);
const BRONZE: Color32 = Color32::from_rgb(151, 113, 77);
const RADIUS: u8 = 5;

pub fn install(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Dark);
    ctx.style_mut(|style| {
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(18.));
        style.spacing.interact_size.y = 30.;
        style.spacing.button_padding = vec2(10., 5.);
        style.spacing.item_spacing = vec2(8., 8.);
        style.spacing.window_margin = Margin::same(16);
        style.spacing.menu_margin = Margin::same(10);
        style.spacing.text_edit_width = 260.;

        let visuals = &mut style.visuals;
        visuals.window_corner_radius = CornerRadius::same(RADIUS);
        visuals.menu_corner_radius = CornerRadius::same(RADIUS);
        visuals.window_fill = DARK;
        visuals.window_stroke = Stroke::new(1_f32, BRONZE);
        visuals.window_shadow = egui::epaint::Shadow {
            offset: [0, 4],
            blur: 18,
            spread: 0,
            color: Color32::from_black_alpha(125),
        };
        visuals.popup_shadow = visuals.window_shadow;
        visuals.panel_fill = DARK;
        visuals.extreme_bg_color = INPUT;
        visuals.code_bg_color = CONTROL;
        visuals.faint_bg_color = CONTROL;
        visuals.hyperlink_color = ACCENT;
        visuals.warn_fg_color = ACCENT;
        visuals.error_fg_color = DANGER;
        visuals.weak_text_color = Some(MUTED);
        visuals.disabled_alpha = 0.55;
        visuals.selection.bg_fill = HIGHLIGHT;
        visuals.selection.stroke = Stroke::new(1_f32, ACCENT);
        visuals.text_cursor.stroke.color = ACCENT;

        for (widget, fill, border, foreground) in [
            (&mut visuals.widgets.noninteractive, DARK, EDGE, TEXT),
            (&mut visuals.widgets.inactive, CONTROL, EDGE, TEXT),
            (&mut visuals.widgets.hovered, HIGHLIGHT, ACCENT, TEXT),
            (&mut visuals.widgets.active, HIGHLIGHT, ACCENT, TEXT),
            (&mut visuals.widgets.open, HEADER, BRONZE, ACCENT),
        ] {
            widget.corner_radius = CornerRadius::same(RADIUS);
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.bg_stroke = Stroke::new(1_f32, border);
            widget.fg_stroke.color = foreground;
            widget.expansion = 0.;
        }
    });
}

pub fn toolbar(ui: &egui::Ui) -> Frame {
    Frame::window(ui.style())
        .inner_margin(5)
        .fill(Color32::from_rgba_unmultiplied(25, 23, 21, 232))
}

pub fn layer_strip() -> Frame {
    Frame::new().inner_margin(Margin::same(6)).fill(HEADER)
}

pub fn palette_scrollbar(ui: &mut egui::Ui) {
    let mut scroll = egui::style::ScrollStyle::solid();
    scroll.bar_width = 9.;
    scroll.bar_inner_margin = 3.;
    scroll.foreground_color = true;
    ui.spacing_mut().scroll = scroll;
    ui.visuals_mut().widgets.inactive.fg_stroke.color = BRONZE;
}

pub fn editor_scroll_area(ui: &mut egui::Ui) -> egui::ScrollArea {
    let speed = if ui.input(|input| input.modifiers.shift) {
        5.
    } else {
        1.5
    };
    // Shift redirects wheel events to the horizontal axis. This list scrolls vertically.
    ui.style_mut().always_scroll_the_only_direction = true;
    egui::ScrollArea::vertical().wheel_scroll_multiplier(vec2(1., speed))
}

pub fn highlight_button(button: egui::Button<'_>) -> egui::Button<'_> {
    button.selected(true).stroke(Stroke::new(1_f32, BRONZE))
}

pub fn action_row<R>(
    ui: &mut egui::Ui,
    layout: egui::Layout,
    buttons: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.), layout, buttons)
        .inner
}

pub fn close_button(ui: &mut egui::Ui, label: &str) -> bool {
    action_row(ui, egui::Layout::right_to_left(Align::Center), |ui| {
        ui.button(label).clicked()
    })
}

pub fn dialog_scroll(ui: &egui::Ui, footer_space: f32) -> egui::ScrollArea {
    let height = (ui.ctx().content_rect().height() - footer_space).max(0.);
    egui::ScrollArea::vertical()
        .auto_shrink([false, true])
        .min_scrolled_height(0.)
        .max_height(height)
}

pub fn tile_slot(painter: &egui::Painter, rect: egui::Rect, selected: bool, hovered: bool) {
    if selected || hovered {
        let border = if selected { ACCENT } else { BRONZE };
        painter.rect(
            rect,
            RADIUS,
            HIGHLIGHT,
            Stroke::new(1_f32, border),
            egui::StrokeKind::Inside,
        );
    }
}

pub fn section_title(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).strong().color(ACCENT));
}

pub fn modal(
    ctx: &egui::Context,
    id: &'static str,
    title: &str,
    body_width: f32,
    title_align: Align,
    right_title: Option<&str>,
    body: impl FnOnce(&mut egui::Ui),
) -> egui::ModalResponse<()> {
    let width = body_width.min(ctx.content_rect().width() - 48.);
    let frame = Frame::window(&ctx.style()).inner_margin(Margin::ZERO);
    egui::Modal::new(egui::Id::new(id))
        .frame(frame)
        .show(ctx, |ui| {
            let header = Frame::new()
                .fill(HEADER)
                .corner_radius(CornerRadius {
                    nw: 4,
                    ne: 4,
                    sw: 0,
                    se: 0,
                })
                .inner_margin(Margin::symmetric(18, 12))
                .show(ui, |ui| {
                    ui.set_width(width);
                    let title = RichText::new(title).strong().color(ACCENT);
                    if let Some(right_title) = right_title {
                        ui.horizontal(|ui| {
                            ui.heading(title);
                            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(right_title).weak());
                            });
                        });
                    } else {
                        ui.with_layout(egui::Layout::top_down(title_align), |ui| {
                            ui.heading(title);
                        });
                    }
                });
            let rect = header.response.rect;
            ui.painter()
                .hline(rect.x_range(), rect.bottom(), Stroke::new(1_f32, BRONZE));
            let gap = ui.spacing().item_spacing.y;
            ui.add_space(-gap);
            Frame::new()
                .inner_margin(Margin::symmetric(18, 16))
                .show(ui, |ui| {
                    ui.set_width(width);
                    body(ui);
                });
        })
}
