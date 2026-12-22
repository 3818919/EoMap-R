use eframe::egui::Ui;
use eomap_rust::emf::Map;

use crate::{form, theme};

pub type Numbers = [String; 6];

pub fn numbers(map: &Map) -> Numbers {
    [
        map.width.to_string(),
        map.height.to_string(),
        map.music_id.to_string(),
        map.ambient_sound_id.to_string(),
        map.relog_x.to_string(),
        map.relog_y.to_string(),
    ]
}

pub fn read(map: &mut Map, numbers: &Numbers) -> Option<(u16, u16)> {
    let [width, height, music, ambient, x, y] = numbers;
    let width = form::parse(width, 1..=253)?;
    let height = form::parse(height, 1..=253)?;
    let music = form::parse(music, 0..=252)?;
    let ambient = form::parse(ambient, 0..=64008)?;
    let x = form::parse(x, 0..=252)?;
    let y = form::parse(y, 0..=252)?;
    map.music_id = music;
    map.ambient_sound_id = ambient;
    map.relog_x = x;
    map.relog_y = y;
    Some((width, height))
}

pub fn show(ui: &mut Ui, map: &mut Map, numbers: &mut Numbers) {
    let [width, height, music_id, ambient_id, relog_x, relog_y] = numbers;
    form::input(ui, "Name", form::line(&mut map.name).char_limit(24));
    ui.columns_const(|[width_col, height_col]| {
        form::number(width_col, "Width", width);
        form::number(height_col, "Height", height);
    });
    ui.columns_const(|[type_col, effect_col]| {
        form::choice(
            type_col,
            "Type",
            &mut map.map_type,
            &[(0, "Normal"), (3, "PK")],
            unknown,
        );
        form::choice(
            effect_col,
            "Effect",
            &mut map.effect,
            &[
                (0, "None"),
                (1, "HP drain"),
                (2, "TP drain"),
                (3, "Quake 1"),
                (4, "Quake 2"),
                (5, "Quake 3"),
                (6, "Quake 4"),
            ],
            unknown,
        );
    });
    ui.columns_const(|[minimap, scroll]| {
        minimap.checkbox(&mut map.map_available, "Show on minimap");
        scroll.checkbox(&mut map.can_scroll, "Can scroll");
    });
    ui.separator();
    theme::section_title(ui, "Audio");
    ui.columns_const(|[music, ambient]| {
        form::number(music, "Music", music_id).on_hover_text("Music ID");
        form::number(ambient, "Ambient sound", ambient_id).on_hover_text("Ambient sound ID");
    });
    form::choice(
        ui,
        "Music control",
        &mut map.music_control,
        &[
            (0, "Interrupt if different, play once"),
            (1, "Interrupt, play once"),
            (2, "Finish, play once"),
            (3, "Interrupt if different, repeat"),
            (4, "Interrupt, repeat"),
            (5, "Finish, repeat"),
            (6, "Interrupt, play nothing"),
        ],
        unknown,
    );
    ui.separator();
    theme::section_title(ui, "Relog tile");
    ui.columns_const(|[x, y]| {
        form::number(x, "X", relog_x);
        form::number(y, "Y", relog_y);
    });
}

fn unknown(value: u8) -> String {
    format!("Value {value}")
}
