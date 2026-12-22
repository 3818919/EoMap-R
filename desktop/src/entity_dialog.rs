use eframe::egui::{self, Key, RichText, Ui};
use eomap_rust::emf::{Item, Npc, Sign, Warp};

use crate::{
    dialog_actions,
    document::Entities,
    form,
    graphics::{Atlas, Graphics},
    icon,
    pub_catalog::{self, Catalogs, Entry, Kind},
    pub_picker::{self, Mode, Picker},
    theme,
};

const CHEST_SLOTS: [(u8, &str); 13] = [
    (0, "0"),
    (1, "1"),
    (2, "2"),
    (3, "3"),
    (4, "4"),
    (5, "5"),
    (6, "6"),
    (7, "7"),
    (8, "8"),
    (9, "9"),
    (10, "10"),
    (11, "11"),
    (12, "12"),
];

#[derive(Clone)]
enum Entity {
    Warp(Warp),
    Sign(Sign),
    Npc(Npc, Option<usize>),
    Item(Item, Option<usize>),
}

pub(super) struct EntityEditor {
    entity: Entity,
    existing: bool,
    numbers: [String; 5],
    picker: Option<Picker>,
}

impl EntityEditor {
    fn new(entity: Entity, existing: bool) -> Self {
        let values = match &entity {
            Entity::Warp(w) => [u32::from(w.map), w.x.into(), w.y.into(), w.level.into(), 0],
            Entity::Npc(n, _) => [0, n.amount.into(), n.spawn_time.into(), 0, 0],
            Entity::Item(i, _) => [i.id.into(), i.amount, i.spawn_time.into(), 0, i.key.into()],
            Entity::Sign(_) => [0; 5],
        };
        let mut numbers: [String; 5] = if existing {
            values.map(|value| value.to_string())
        } else {
            Default::default()
        };
        if !existing {
            match &entity {
                Entity::Warp(_) => numbers[3] = "0".into(),
                Entity::Npc(npc, _) => numbers[2] = npc.spawn_time.to_string(),
                _ => {}
            }
        }
        Self {
            entity,
            existing,
            numbers,
            picker: None,
        }
    }

    fn validated(&self) -> Option<Entity> {
        let [first, second, third, fourth, fifth] = &self.numbers;
        let mut entity = self.entity.clone();
        match &mut entity {
            Entity::Warp(w) => {
                w.map = form::parse(first, 0..=64008)?;
                w.x = form::parse(second, 0..=252)?;
                w.y = form::parse(third, 0..=252)?;
                w.level = form::optional_number(fourth, 0..=252)?;
            }
            Entity::Sign(sign) => {
                if sign.title.trim().is_empty() && sign.message.trim().is_empty() {
                    return None;
                }
            }
            Entity::Npc(n, _) => {
                if n.id == 0 {
                    return None;
                }
                n.amount = form::parse(second, 0..=252_u8)?.max(1);
                if n.spawn_type != 7 {
                    n.spawn_time = form::parse(third, 0..=64008)?;
                }
            }
            Entity::Item(i, _) => {
                if i.id == 0 {
                    return None;
                }
                i.amount = form::parse(second, 0..=16194276_u32)?.max(1);
                i.spawn_time = form::parse(third, 0..=64008_u16)?.max(1);
                i.key = form::optional_number(fifth, 0..=64008)?;
            }
        }
        Some(entity)
    }
}

impl Entity {
    fn apply(self, entities: &mut Entities) {
        match self {
            Self::Warp(value) => entities.warp = Some(value),
            Self::Sign(value) => entities.sign = Some(value),
            Self::Npc(value, Some(index)) => entities.npcs[index] = value,
            Self::Npc(value, None) => entities.npcs.push(value),
            Self::Item(value, Some(index)) => entities.items[index] = value,
            Self::Item(value, None) => entities.items.push(value),
        }
    }
}

enum RowAction {
    Edit,
    Duplicate,
    Remove,
    None,
}

pub(super) fn done(ui: &mut Ui, enabled: bool) -> egui::Response {
    let button_size = egui::vec2(88., 32.);
    let button = theme::highlight_button(egui::Button::new("Done").min_size(button_size));
    theme::action_row(ui, egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.add_enabled(enabled, button)
    })
}

fn records<'a>(
    graphics: Option<&'a Graphics>,
    map_catalogs: &'a Catalogs,
    kind: Kind,
) -> &'a [Entry] {
    graphics.map_or_else(
        || map_catalogs.records(kind).unwrap_or_default(),
        |gfx| gfx.records(kind, map_catalogs),
    )
}

pub(super) fn list(
    ui: &mut Ui,
    entities: &mut Entities,
    graphics: Option<&Graphics>,
    map_catalogs: &Catalogs,
) -> Option<EntityEditor> {
    let spawn_name = |kind, id, fallback: &'static str| {
        pub_catalog::entry(records(graphics, map_catalogs, kind), id)
            .map(|entry| entry.name.trim())
            .filter(|name| !name.is_empty())
            .unwrap_or(fallback)
    };
    let mut editor = None;
    ui.group(|ui| {
        let warp = &entities.warp;
        let summary = warp.as_ref().map_or_else(
            || "No warp on this tile".to_owned(),
            |w| format!("Map {}  •  Tile {}, {}", w.map, w.x, w.y),
        );
        match row(ui, "Warp or door", &summary, "warp", warp.is_some(), false) {
            RowAction::Edit => {
                let value = warp.clone().unwrap_or(Warp {
                    map: 0,
                    x: 0,
                    y: 0,
                    level: 0,
                    door: 0,
                });
                editor = Some(EntityEditor::new(Entity::Warp(value), warp.is_some()));
            }
            RowAction::Remove => entities.warp = None,
            RowAction::Duplicate | RowAction::None => {}
        }
        ui.separator();
        let sign = &entities.sign;
        let summary = sign.as_ref().map_or("No sign on this tile", |sign| {
            if sign.title.trim().is_empty() {
                &sign.message
            } else {
                &sign.title
            }
        });
        match row(ui, "Sign", summary, "sign", sign.is_some(), false) {
            RowAction::Edit => {
                let value = sign.clone().unwrap_or(Sign {
                    title: String::new(),
                    message: String::new(),
                });
                editor = Some(EntityEditor::new(Entity::Sign(value), sign.is_some()));
            }
            RowAction::Remove => entities.sign = None,
            RowAction::Duplicate | RowAction::None => {}
        }
    });
    ui.group(|ui| {
        if let RowAction::Edit = row(
            ui,
            "NPC spawns",
            &format!("{} on this tile", entities.npcs.len()),
            "NPC spawn",
            false,
            false,
        ) {
            let npc = Npc {
                x: 0,
                y: 0,
                id: 0,
                spawn_type: 3,
                spawn_time: 0,
                amount: 0,
            };
            editor = Some(EntityEditor::new(Entity::Npc(npc, None), false));
        }
        let mut change = None;
        for (index, npc) in entities.npcs.iter().enumerate() {
            ui.separator();
            let summary = if npc.spawn_type == 7 {
                format!("ID {}  •  Amount {}  •  Stationary", npc.id, npc.amount)
            } else {
                format!(
                    "ID {}  •  Amount {}  •  {} s",
                    npc.id, npc.amount, npc.spawn_time
                )
            };
            let action = ui
                .push_id(("npc", index), |ui| {
                    row(
                        ui,
                        spawn_name(Kind::Npc, npc.id, "NPC spawn"),
                        &summary,
                        "NPC spawn",
                        true,
                        true,
                    )
                })
                .inner;
            match action {
                RowAction::Edit => {
                    editor = Some(EntityEditor::new(
                        Entity::Npc(npc.clone(), Some(index)),
                        true,
                    ))
                }
                RowAction::Duplicate | RowAction::Remove => change = Some((index, action)),
                RowAction::None => {}
            }
        }
        change_spawns(&mut entities.npcs, change);
    });
    ui.group(|ui| {
        if let RowAction::Edit = row(
            ui,
            "Item spawns",
            &format!("{} on this tile", entities.items.len()),
            "item spawn",
            false,
            false,
        ) {
            let item = Item {
                x: 0,
                y: 0,
                id: 0,
                amount: 0,
                spawn_time: 0,
                chest_slot: 0,
                key: 0,
            };
            editor = Some(EntityEditor::new(Entity::Item(item, None), false));
        }
        let mut change = None;
        for (index, item) in entities.items.iter().enumerate() {
            ui.separator();
            let action = ui
                .push_id(("item", index), |ui| {
                    row(
                        ui,
                        spawn_name(Kind::Item, item.id, "Item spawn"),
                        &format!(
                            "ID {}  •  Amount {}  •  {} min",
                            item.id, item.amount, item.spawn_time
                        ),
                        "item spawn",
                        true,
                        true,
                    )
                })
                .inner;
            match action {
                RowAction::Edit => {
                    editor = Some(EntityEditor::new(
                        Entity::Item(item.clone(), Some(index)),
                        true,
                    ))
                }
                RowAction::Duplicate | RowAction::Remove => change = Some((index, action)),
                RowAction::None => {}
            }
        }
        change_spawns(&mut entities.items, change);
    });
    editor
}

fn change_spawns<T: Clone>(spawns: &mut Vec<T>, change: Option<(usize, RowAction)>) {
    match change {
        Some((index, RowAction::Duplicate)) => spawns.insert(index + 1, spawns[index].clone()),
        Some((index, RowAction::Remove)) => {
            spawns.remove(index);
        }
        _ => {}
    }
}

fn row(
    ui: &mut Ui,
    name: &str,
    summary: &str,
    kind: &str,
    existing: bool,
    indented: bool,
) -> RowAction {
    ui.horizontal(|ui| {
        ui.spacing_mut().button_padding.x = 5.;
        if indented {
            ui.add_space(10.);
        }
        let button_size = egui::vec2(30., 30.);
        let count = if existing {
            2. + f32::from(indented)
        } else {
            1.
        };
        let summary_width =
            ui.available_width() - count * (button_size.x + ui.spacing().item_spacing.x);
        ui.allocate_ui_with_layout(
            egui::vec2(summary_width, 32.),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_width(summary_width);
                ui.spacing_mut().item_spacing.y = 2.;
                ui.add(egui::Label::new(RichText::new(name).strong()).truncate());
                ui.add(egui::Label::new(RichText::new(summary).weak()).truncate())
                    .on_hover_text(summary);
            },
        );
        let (glyph, verb) = if existing {
            ('\u{ea73}', "Edit")
        } else {
            ('\u{ea60}', "Add")
        };
        let add_or_edit = ui
            .add_sized(
                button_size,
                egui::Button::new(icon(glyph, theme::ACCENT, 16.)),
            )
            .on_hover_text(format!("{verb} {kind}"))
            .clicked();
        let duplicate = existing
            && indented
            && ui
                .add_sized(
                    button_size,
                    egui::Button::new(icon('\u{ebcc}', theme::ACCENT, 16.)),
                )
                .on_hover_text(format!("Duplicate {kind}"))
                .clicked();
        let remove = existing
            && ui
                .add_sized(
                    button_size,
                    egui::Button::new(icon('\u{ea76}', theme::DANGER, 16.)),
                )
                .on_hover_text(format!("Remove {kind}"))
                .clicked();
        if remove {
            RowAction::Remove
        } else if duplicate {
            RowAction::Duplicate
        } else if add_or_edit {
            RowAction::Edit
        } else {
            RowAction::None
        }
    })
    .inner
}

fn positive_number(ui: &mut Ui, label: &str, text: &mut String) {
    if form::number(ui, label, text).lost_focus() && text.parse::<u32>() == Ok(0) {
        *text = "1".into();
        ui.ctx().request_repaint();
    }
}

pub(super) fn show(
    ctx: &egui::Context,
    mut draft: EntityEditor,
    entities: &mut Entities,
    graphics: Option<&Graphics>,
    atlas: Option<&mut Atlas>,
    map_catalogs: &Catalogs,
) -> Option<EntityEditor> {
    let records = |kind| records(graphics, map_catalogs, kind);
    let (id, kind) = match &draft.entity {
        Entity::Warp(_) => ("warp-details", "Warp or Door"),
        Entity::Sign(_) => ("sign-details", "Sign"),
        Entity::Npc(..) => ("npc-details", "NPC Spawn"),
        Entity::Item(..) => ("item-details", "Item Spawn"),
    };
    let (verb, action) = if draft.existing {
        ("Edit", "Done")
    } else {
        ("Add", "Add")
    };
    let title = format!("{verb} {kind}");
    let mut keep = true;
    let modal = theme::modal(ctx, id, &title, 360., egui::Align::Min, None, |ui| {
        let [first, second, third, fourth, fifth] = &mut draft.numbers;
        match &mut draft.entity {
            Entity::Warp(value) => {
                ui.columns_const(|[map, x, y]| {
                    form::number(map, "Map", first).on_hover_text("Destination map ID");
                    form::number(x, "X", second);
                    form::number(y, "Y", third);
                });
                ui.columns_const(|[level, key]| {
                    form::number(level, "Level", fourth).on_hover_text("Optional. Defaults to 0.");
                    if pub_picker::button(key, Mode::DoorKey, records(Kind::Item), value.door) {
                        draft.picker = Some(Picker::default());
                    }
                });
            }
            Entity::Sign(value) => {
                form::input(ui, "Title", form::line(&mut value.title).char_limit(252));
                form::input(
                    ui,
                    "Message",
                    egui::TextEdit::multiline(&mut value.message)
                        .desired_rows(4)
                        .margin(egui::Margin::same(10)),
                );
            }
            Entity::Npc(value, _) => {
                ui.columns_const(|[id, amount]| {
                    if pub_picker::button(id, Mode::Npc, records(Kind::Npc), value.id) {
                        draft.picker = Some(Picker::default());
                    }
                    positive_number(amount, "Amount", second);
                });
                ui.columns_const(|[speed, time]| {
                    form::choice(
                        speed,
                        "Speed",
                        &mut value.spawn_type,
                        &[
                            (1, "1"),
                            (2, "2"),
                            (3, "3"),
                            (4, "4"),
                            (5, "5"),
                            (6, "6"),
                            (7, "7 (Stationary)"),
                        ],
                        |value| format!("{value} (legacy)"),
                    );
                    if value.spawn_type == 7 {
                        let original_facing = value.spawn_time.min(3) as u8;
                        let mut facing = original_facing;
                        form::choice(
                            time,
                            "Facing",
                            &mut facing,
                            &[(0, "Down"), (1, "Left"), (2, "Up"), (3, "Right")],
                            |value| value.to_string(),
                        );
                        if facing != original_facing {
                            value.spawn_time = u16::from(facing);
                        }
                    } else {
                        form::number(time, "Time (s)", third);
                    }
                });
            }
            Entity::Item(value, _) => {
                ui.columns_const(|[id, amount, time]| {
                    if pub_picker::button(id, Mode::Item, records(Kind::Item), value.id) {
                        draft.picker = Some(Picker::default());
                    }
                    positive_number(amount, "Amount", second);
                    positive_number(time, "Time (m)", third);
                });
                ui.columns_const(|[slot, key]| {
                    form::choice(
                        slot,
                        "Chest Slot",
                        &mut value.chest_slot,
                        &CHEST_SLOTS,
                        |value| format!("{value} (legacy)"),
                    );
                    form::number(key, "Key (optional)", fifth);
                });
            }
        }
        let valid = draft.validated();
        if valid.is_none() {
            let hint = match &draft.entity {
                Entity::Sign(_) => "Enter a title or message.",
                Entity::Npc(n, _) if n.id == 0 => "Choose an NPC.",
                Entity::Item(i, _) if i.id == 0 => "Choose an item.",
                _ => "Fill in the required fields and check the numbers.",
            };
            ui.label(RichText::new(hint).weak());
        }
        if dialog_actions(ui, action, valid.is_some(), &mut keep)
            && let Some(entity) = valid
        {
            entity.apply(entities);
        }
    });
    if let Some(picker) = &mut draft.picker {
        let (mode, selected) = match &mut draft.entity {
            Entity::Npc(npc, _) => (Mode::Npc, &mut npc.id),
            Entity::Item(item, _) => (Mode::Item, &mut item.id),
            Entity::Warp(warp) => (Mode::DoorKey, &mut warp.door),
            Entity::Sign(..) => unreachable!("signs have no PUB picker"),
        };
        if picker.show(ctx, mode, records(mode.kind()), selected, graphics, atlas) {
            draft.picker = None;
        }
        return Some(draft);
    }
    if keep
        && !(modal.is_top_modal
            && !modal.any_popup_open
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape)))
    {
        return Some(draft);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn done_fits_a_single_right_aligned_footer_row() {
        let ctx = egui::Context::default();
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(700., 650.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    for list_height in [160., 420., 120.] {
                        ui.allocate_ui_with_layout(
                            egui::vec2(460., 550.),
                            egui::Layout::top_down(egui::Align::Min),
                            |ui| {
                                ui.allocate_space(egui::vec2(460., list_height));
                                let top = ui.cursor().min.y;
                                let right = ui.max_rect().right();
                                let button = done(ui, true);
                                assert_eq!(button.rect.top(), top);
                                assert_eq!(button.rect.right(), right);
                                assert_eq!(ui.min_rect().bottom(), button.rect.bottom());
                            },
                        );
                    }
                });
            },
        );
    }

    #[test]
    fn spawn_list_shows_pub_names_with_ids_in_the_detail_line() {
        let catalog_entry = |id, name: &str| Entry {
            id,
            name: name.into(),
            graphic: 0,
            door_code: None,
        };
        let catalogs = Catalogs {
            npcs: Some(vec![catalog_entry(400, "Forest Guardian")]),
            items: Some(vec![catalog_entry(1, "Gold")]),
        };
        let mut entities = Entities {
            npcs: vec![
                Npc {
                    x: 0,
                    y: 0,
                    id: 400,
                    spawn_type: 3,
                    spawn_time: 60,
                    amount: 4,
                },
                Npc {
                    x: 0,
                    y: 0,
                    id: 401,
                    spawn_type: 7,
                    spawn_time: 0,
                    amount: 1,
                },
            ],
            items: vec![Item {
                x: 0,
                y: 0,
                id: 1,
                amount: 5,
                spawn_time: 12,
                chest_slot: 0,
                key: 0,
            }],
            ..Entities::default()
        };
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "codicons".into(),
            egui::FontData::from_static(include_bytes!("../assets/codicon.ttf")).into(),
        );
        fonts.families.insert(
            egui::FontFamily::Name("codicons".into()),
            vec!["codicons".into()],
        );
        ctx.set_fonts(fonts);
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(700., 650.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert!(list(ui, &mut entities, None, &catalogs).is_none());
                });
            },
        );
        let texts: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect();
        for expected in [
            "Forest Guardian",
            "ID 400  •  Amount 4  •  60 s",
            "NPC spawn",
            "ID 401  •  Amount 1  •  Stationary",
            "Gold",
            "ID 1  •  Amount 5  •  12 min",
        ] {
            assert!(
                texts.contains(&expected),
                "{expected} missing from {texts:?}"
            );
        }
    }

    #[test]
    fn duplicate_inserts_an_identical_spawn_after_the_original() {
        let original = Npc {
            x: 2,
            y: 3,
            id: 7,
            spawn_type: 3,
            spawn_time: 60,
            amount: 2,
        };
        let next = Npc {
            id: 9,
            ..original.clone()
        };
        let mut npcs = vec![original.clone(), next.clone()];
        change_spawns(&mut npcs, Some((0, RowAction::Duplicate)));
        assert_eq!(npcs, [original.clone(), original, next]);
    }

    #[test]
    fn warp_requires_coordinates_and_defaults_optional_fields_to_zero() {
        let warp = Warp {
            map: 0,
            x: 0,
            y: 0,
            level: 0,
            door: 0,
        };
        let mut editor = EntityEditor::new(Entity::Warp(warp.clone()), false);
        assert_eq!(editor.numbers, ["", "", "", "0", ""]);
        assert!(editor.validated().is_none());
        editor.numbers = ["12", "3", "4", "", ""].map(str::to_owned);
        let Some(Entity::Warp(valid)) = editor.validated() else {
            panic!("complete warp should validate");
        };
        assert_eq!(
            valid,
            Warp {
                map: 12,
                x: 3,
                y: 4,
                ..warp
            }
        );
        editor.numbers[3] = "253".into();
        assert!(editor.validated().is_none());
        editor.numbers[3].clear();
        if let Entity::Warp(warp) = &mut editor.entity {
            warp.door = 3;
        }
        let Some(Entity::Warp(valid)) = editor.validated() else {
            panic!("warp with a selected key should validate");
        };
        assert_eq!(valid.door, 3);
    }

    #[test]
    fn item_preserves_minutes_and_chest_slot_with_an_optional_key() {
        let item = Item {
            x: 0,
            y: 0,
            id: 0,
            amount: 0,
            spawn_time: 0,
            chest_slot: 0,
            key: 0,
        };
        let mut editor = EntityEditor::new(Entity::Item(item.clone(), None), false);
        editor.numbers = ["", "2", "30", "", ""].map(str::to_owned);
        assert!(editor.validated().is_none());
        if let Entity::Item(item, _) = &mut editor.entity {
            item.id = 1;
        }
        let Some(Entity::Item(value, _)) = editor.validated() else {
            panic!("item with an empty key should validate");
        };
        assert_eq!(
            value,
            Item {
                id: 1,
                amount: 2,
                spawn_time: 30,
                ..item
            }
        );
        assert_eq!(
            CHEST_SLOTS.map(|option| option.0),
            std::array::from_fn(|slot| slot as u8)
        );
    }

    #[test]
    fn npc_time_defaults_to_zero_and_item_time_has_a_minimum_of_one() {
        let mut item = EntityEditor::new(
            Entity::Item(
                Item {
                    id: 1,
                    x: 0,
                    y: 0,
                    amount: 0,
                    spawn_time: 0,
                    chest_slot: 0,
                    key: 0,
                },
                None,
            ),
            true,
        );
        let Some(Entity::Item(value, _)) = item.validated() else {
            panic!("item should validate");
        };
        assert_eq!((value.amount, value.spawn_time), (1, 1));
        item.numbers[1].clear();
        assert!(item.validated().is_none());
        for speed in [3, 7] {
            let entity = Entity::Npc(
                Npc {
                    id: 1,
                    x: 0,
                    y: 0,
                    amount: 0,
                    spawn_time: 0,
                    spawn_type: speed,
                },
                None,
            );
            let mut npc = EntityEditor::new(entity.clone(), false);
            assert_eq!(npc.numbers[2], "0");
            npc.numbers[1] = "0".into();
            let Some(Entity::Npc(value, _)) = npc.validated() else {
                panic!("NPC should validate");
            };
            assert_eq!((value.amount, value.spawn_time), (1, 0));

            let npc = EntityEditor::new(entity, true);
            let Some(Entity::Npc(value, _)) = npc.validated() else {
                panic!("Existing NPC should validate");
            };
            assert_eq!((value.amount, value.spawn_time), (1, 0));
        }
    }

    #[test]
    fn a_sign_accepts_either_text_field_but_rejects_empty_or_whitespace() {
        for (title, message, valid) in [
            ("", "", false),
            ("  ", "\n", false),
            ("Mailbox", "", true),
            ("", "Hello", true),
        ] {
            let sign = Sign {
                title: title.into(),
                message: message.into(),
            };
            let editor = EntityEditor::new(Entity::Sign(sign.clone()), false);
            assert_eq!(editor.validated().is_some(), valid);
            if let Some(Entity::Sign(value)) = editor.validated() {
                assert_eq!(value, sign);
            }
        }
    }
}
