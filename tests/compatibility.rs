use std::{fs, path::PathBuf};

use eomap_rust::{
    edit,
    emf::{self, Item, Map, Npc, Sign, Warp},
    gfx,
    render::{self, Rect, SceneIndex},
};

#[test]
fn blank_map_has_the_dashboard_layout() {
    let start = Map::blank(16, 16, "Test map".into()).unwrap();
    let encoded = emf::encode(&start).unwrap();
    assert_eq!(encoded.len(), 61);
    assert_eq!(encoded[46..], [1; 15]);
    assert_eq!(emf::decode(&encoded).unwrap(), start);
}

#[test]
fn special_tiles_high_graphic_ids_and_entities_round_trip() {
    let mut map = Map::blank(2, 2, "Café".into()).unwrap();
    map.ambient_sound_2_id = 9;
    map.tiles[2].spec = Some(14);
    map.tiles[3].spec = Some(15);
    map.tiles[1].gfx[1] = Some(20001);
    map.tiles[2].warp = Some(Warp {
        map: 7,
        x: 4,
        y: 8,
        level: 10,
        door: 12,
    });
    map.tiles[3].sign = Some(Sign {
        title: "Café".into(),
        message: "Today only".into(),
    });
    map.npcs.push(Npc {
        x: 1,
        y: 1,
        id: 15,
        spawn_type: 1,
        spawn_time: 120,
        amount: 2,
    });
    map.items.push(Item {
        x: 0,
        y: 1,
        key: 20,
        chest_slot: 5,
        id: 3,
        spawn_time: 150,
        amount: 10,
    });
    assert_eq!(emf::decode(&emf::encode(&map).unwrap()).unwrap(), map);
    edit::resize(&mut map, 1, 2).unwrap();
    assert_eq!(map.tiles[1].spec, Some(14));
    assert!(map.npcs.is_empty());
    assert_eq!(map.items.len(), 1);
}

#[test]
fn opaque_legacy_tail_stays_identical_through_an_unrelated_edit() {
    let start = Map::blank(4, 4, "Title".into()).unwrap();
    let mut bytes = emf::encode(&start).unwrap();
    bytes.extend_from_slice(&[9, 44, 0, 0, 38]);
    let mut map = emf::decode(&bytes).unwrap();
    let original = map.legacy_sign_bytes.clone().unwrap();
    assert_eq!(original, [1, 9, 44, 0, 0, 38]);
    map.name = "Changed name".into();
    let saved = emf::encode(&map).unwrap();
    assert!(saved.ends_with(&original));
    assert_eq!(emf::decode(&saved).unwrap().name, "Changed name");
}

#[test]
fn four_connected_fill_does_not_cross_a_diagonal() {
    let pencil = [0, 0, 2, 0, 2, 0, 2, 0, 0];
    let mut result = edit::flood(3, 3, 0, &pencil);
    result.sort_unstable();
    assert_eq!(result, [0, 1, 3]);
}

#[test]
fn renderer_orders_intersections_and_updates_old_bins() {
    let sprite = |left| Rect {
        left,
        top: -30,
        right: left + 60,
        bottom: 20,
    };
    let mut scene = SceneIndex::default();
    scene.upsert(2, 1, 600, sprite(-256));
    scene.upsert(1, 1, 800, sprite(-284));
    scene.upsert(3, 0, -200, sprite(-231));
    assert_eq!(scene.visible(sprite(-255), 0b11), [3, 2, 1]);
    assert_eq!(scene.visible(sprite(-255), 0b10), [2, 1]);
    scene.upsert(2, 1, 600, sprite(300));
    assert_eq!(scene.visible(sprite(-255), 0b11), [3, 1]);
    scene.remove(1);
    assert_eq!(scene.visible(sprite(-255), 0b11), [3]);
    assert_eq!(render::position(4, 7, 1, 41, 80), Some((-86, 126)));
    assert_eq!(render::pick(-64., 192.), (4, 7));
}

#[test]
fn installed_map_corpus_remains_semantically_stable() {
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../game_server/data/maps");
    let entries = fs::read_dir(directory).expect("workspace game_server/data/maps");
    let mut tested = 0;
    for entry in entries {
        let path = entry.unwrap().path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("emf") {
            continue;
        }
        let input = fs::read(&path).unwrap();
        let mut map = emf::decode(&input).unwrap_or_else(|err| panic!("{}: {err}", path.display()));
        let output = emf::encode(&map).unwrap();
        let round_trip = emf::decode(&output).unwrap();
        map.fill_tile = round_trip.fill_tile;
        assert_eq!(map, round_trip, "{}", path.display());
        tested += 1;
    }
    assert!(tested > 300);
}

#[test]
fn os2_huffman_white_and_black_pixels_decode_top_down() {
    let mut dib = vec![0u8; 72];
    dib[0..4].copy_from_slice(&64u32.to_le_bytes());
    dib[4..8].copy_from_slice(&8i32.to_le_bytes());
    dib[8..12].copy_from_slice(&1i32.to_le_bytes());
    dib[12..14].copy_from_slice(&1u16.to_le_bytes());
    dib[14..16].copy_from_slice(&1u16.to_le_bytes());
    dib[16..20].copy_from_slice(&3u32.to_le_bytes());
    // Three white pixels (1000), five black pixels (0011), then an EOL.
    dib.extend([0x83, 0x00, 0x10]);
    let result = gfx::decode(&dib).unwrap();
    assert_eq!([result.width, result.height], [8, 1]);
    assert_eq!(result.pixels[..12], [255; 12]);
    assert_eq!(result.pixels[12..], [0; 20]);
}
