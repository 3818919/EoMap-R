use std::borrow::Cow;

use eframe::egui::{self, Align, Align2, Color32, FontId, Key, Rect, Sense, Ui, pos2, vec2};

use crate::{
    graphics::{Atlas, Frame, Graphics},
    pub_catalog::{self, Entry, Kind},
    theme,
};

const COLUMNS: usize = 5;
const ROW_HEIGHT: f32 = 92.;

#[derive(Clone, Copy)]
pub enum Mode {
    Npc,
    Item,
    DoorKey,
}

impl Mode {
    pub fn kind(self) -> Kind {
        match self {
            Self::Npc => Kind::Npc,
            Self::Item | Self::DoorKey => Kind::Item,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::DoorKey => "Key",
            _ => self.kind().label(),
        }
    }

    fn value(self, entry: &Entry) -> Option<u16> {
        match self {
            Self::DoorKey => entry.door_code,
            _ => Some(entry.id),
        }
    }

    fn entries(self, entries: &[Entry]) -> Cow<'_, [Entry]> {
        match self {
            Self::DoorKey => Cow::Owned(
                entries
                    .iter()
                    .filter(|entry| entry.door_code.is_some())
                    .cloned()
                    .collect(),
            ),
            _ => Cow::Borrowed(entries),
        }
    }
}

pub fn button(ui: &mut Ui, mode: Mode, entries: &[Entry], value: u16) -> bool {
    ui.label(mode.label());
    let label = match (mode, value) {
        (Mode::DoorKey, 0) => "No door".to_owned(),
        (Mode::DoorKey, 1) => "Unlocked door".to_owned(),
        (Mode::DoorKey, code) => entries
            .iter()
            .find(|entry| entry.door_code == Some(code))
            .map_or_else(|| format!("Key code {code}"), |record| record.name.clone()),
        (_, 0) => format!("Choose {}…", mode.label()),
        (_, id) => pub_catalog::entry(entries, id)
            .filter(|record| !record.name.trim().is_empty())
            .map_or_else(|| format!("#{}", id), |record| record.name.clone()),
    };
    ui.add_sized(
        [ui.available_width(), ui.spacing().interact_size.y],
        egui::Button::new(&label).truncate(),
    )
    .on_hover_text(label)
    .clicked()
}

pub struct Picker {
    jump: bool,
}

impl Default for Picker {
    fn default() -> Self {
        Self { jump: true }
    }
}

impl Picker {
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        mode: Mode,
        entries: &[Entry],
        selected: &mut u16,
        graphics: Option<&Graphics>,
        mut atlas: Option<&mut Atlas>,
    ) -> bool {
        let entries = mode.entries(entries);
        let kind = mode.kind();
        let mut close = false;
        let mut picked = None;
        let id = match mode {
            Mode::Npc => "npc-picker",
            Mode::Item => "item-picker",
            Mode::DoorKey => "door-key-picker",
        };
        let modal = theme::modal(
            ctx,
            id,
            &format!("Choose {}", mode.label()),
            640.,
            Align::Min,
            None,
            |ui| {
                if entries.is_empty() {
                    ui.label(if matches!(mode, Mode::DoorKey) {
                        "No keys available in the active item catalog."
                    } else {
                        "No catalog entries available. Check the PUB folder in Settings."
                    });
                } else {
                    let height = (ctx.content_rect().height() - 155.).clamp(150., 560.);
                    let mut scroll = theme::editor_scroll_area(ui)
                        .id_salt(mode.label())
                        .max_height(height)
                        .auto_shrink([false, true]);
                    if self.jump {
                        let row = entries
                            .iter()
                            .position(|record| mode.value(record) == Some(*selected))
                            .map_or(0, |index| index / COLUMNS);
                        let offset = row as f32 * (ROW_HEIGHT + ui.spacing().item_spacing.y);
                        scroll = scroll
                            .vertical_scroll_offset((offset - (height - ROW_HEIGHT) / 2.).max(0.));
                    }
                    scroll.show_rows(
                        ui,
                        ROW_HEIGHT,
                        entries.len().div_ceil(COLUMNS),
                        |ui, rows| {
                            // Let every row use the same five column widths, including the last row.
                            let gap = ui.spacing().item_spacing.x;
                            let width = (ui.available_width() - (COLUMNS - 1) as f32 * gap)
                                / COLUMNS as f32;
                            for row in rows {
                                let start = row * COLUMNS;
                                ui.horizontal(|ui| {
                                    for entry in
                                        &entries[start..(start + COLUMNS).min(entries.len())]
                                    {
                                        let frame = graphics.and_then(|gfx| {
                                            gfx.preview_frame(
                                                atlas.as_deref_mut()?,
                                                kind,
                                                entry.graphic,
                                            )
                                        });
                                        if card(
                                            ui,
                                            mode,
                                            entry,
                                            mode.value(entry) == Some(*selected),
                                            width,
                                            frame,
                                        ) {
                                            picked = mode.value(entry);
                                        }
                                    }
                                });
                            }
                        },
                    );
                }
                ui.separator();
                theme::action_row(ui, egui::Layout::right_to_left(Align::Center), |ui| {
                    close = ui.button("Cancel").clicked();
                    if matches!(mode, Mode::DoorKey) {
                        ui.with_layout(egui::Layout::left_to_right(Align::Center), |ui| {
                            if ui.button("No door").clicked() {
                                picked = Some(0);
                            }
                            if ui.button("Unlocked door").clicked() {
                                picked = Some(1);
                            }
                        });
                    }
                });
            },
        );
        self.jump = false;
        if let Some(id) = picked {
            *selected = id;
            return true;
        }
        close
            || (modal.is_top_modal
                && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape)))
    }
}

fn card(
    ui: &mut Ui,
    mode: Mode,
    entry: &Entry,
    selected: bool,
    width: f32,
    frame: Option<Frame>,
) -> bool {
    let name = if entry.name.trim().is_empty() {
        format!("{} #{}", mode.label(), entry.id)
    } else {
        entry.name.clone()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            &name,
        )
    });
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact_selectable(&response, selected);
        let stroke = if selected {
            ui.visuals().selection.stroke
        } else {
            visuals.bg_stroke
        };
        let painter = ui.painter_at(rect);
        painter.rect(
            rect,
            visuals.corner_radius,
            visuals.bg_fill,
            stroke,
            egui::StrokeKind::Inside,
        );
        let preview = Rect::from_min_max(
            rect.min + vec2(6., 4.),
            pos2(rect.right() - 6., rect.bottom() - 30.),
        );
        if let Some(frame) = frame {
            draw_preview(&painter, preview, frame);
        } else {
            painter.text(
                preview.center(),
                Align2::CENTER_CENTER,
                "—",
                FontId::proportional(14.),
                theme::DIM,
            );
        }
        let mut label = egui::text::LayoutJob::simple_singleline(
            name.clone(),
            FontId::proportional(13.),
            theme::TEXT,
        );
        label.wrap.max_width = width - 10.;
        label.wrap.max_rows = 1;
        label.wrap.break_anywhere = true;
        let label = painter.layout_job(label);
        painter.galley(
            pos2(rect.center().x - label.size().x / 2., rect.bottom() - 25.),
            label,
            theme::TEXT,
        );
        painter.text(
            pos2(rect.center().x, rect.bottom() - 3.),
            Align2::CENTER_BOTTOM,
            format!("#{}", entry.id),
            FontId::proportional(10.),
            theme::DIM,
        );
    }
    let tooltip = if let (Mode::DoorKey, Some(code)) = (mode, entry.door_code) {
        format!("{name} · Item #{} · Door code {code}", entry.id)
    } else {
        format!("{name} · #{}", entry.id)
    };
    response.on_hover_text(tooltip).clicked()
}

fn draw_preview(painter: &egui::Painter, area: Rect, frame: Frame) {
    let size = vec2(frame.size[0] as f32, frame.size[1] as f32);
    let bounds = frame
        .npc_bounds
        .unwrap_or_else(|| Rect::from_min_size(pos2(0., 0.), size));
    let image = bounds.size();
    let scale = (area.width() / image.x)
        .min(area.height() / image.y)
        .min(2.);
    let uv = |point: egui::Pos2| frame.uv.min + (point.to_vec2() / size) * frame.uv.size();
    painter.image(
        frame.texture,
        Rect::from_center_size(area.center(), image * scale),
        Rect::from_min_max(uv(bounds.min), uv(bounds.max)),
        Color32::WHITE,
    );
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_picker_filters_items_and_returns_door_codes() {
        let entries = [
            Entry {
                id: 240,
                name: "Silver Key".into(),
                graphic: 7,
                door_code: Some(2),
            },
            Entry {
                id: 401,
                name: "Handcuff".into(),
                graphic: 8,
                door_code: None,
            },
        ];
        let keys = Mode::DoorKey.entries(&entries);
        assert_eq!(keys.as_ref(), &entries[..1]);
        assert_eq!(Mode::DoorKey.value(&keys[0]), Some(2));
        assert_eq!(Mode::Item.value(&keys[0]), Some(240));
    }
}
