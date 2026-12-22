use std::{array, fmt};

use encoding_rs::WINDOWS_1252;
use serde::{Deserialize, Serialize};

pub const LAYERS: usize = 9;
pub const BASE: usize = 253;
const SIGNATURE: &[u8] = b"EMF";
const TITLE_BYTES: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub offset: usize,
    pub detail: &'static str,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} at byte {}", self.detail, self.offset)
    }
}

impl std::error::Error for Error {}

type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MapTile {
    pub gfx: [Option<u16>; LAYERS],
    pub spec: Option<u8>,
    pub warp: Option<Warp>,
    pub sign: Option<Sign>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Npc {
    pub x: u8,
    pub y: u8,
    pub id: u16,
    #[serde(rename = "spawnType")]
    pub spawn_type: u8,
    #[serde(rename = "spawnTime")]
    pub spawn_time: u16,
    pub amount: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoorKey {
    pub x: u8,
    pub y: u8,
    pub key: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub x: u8,
    pub y: u8,
    pub key: u16,
    #[serde(rename = "chestSlot")]
    pub chest_slot: u8,
    pub id: u16,
    #[serde(rename = "spawnTime")]
    pub spawn_time: u16,
    pub amount: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warp {
    pub map: u16,
    pub x: u8,
    pub y: u8,
    pub level: u8,
    pub door: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sign {
    pub title: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Map {
    pub name: String,
    #[serde(rename = "type")]
    pub map_type: u8,
    pub effect: u8,
    #[serde(rename = "musicID")]
    pub music_id: u8,
    pub music_control: u8,
    #[serde(rename = "ambientSoundID")]
    pub ambient_sound_id: u16,
    #[serde(rename = "ambientSound2ID")]
    pub ambient_sound_2_id: u8,
    pub width: u16,
    pub height: u16,
    pub fill_tile: u16,
    pub map_available: bool,
    pub can_scroll: bool,
    pub relog_x: u8,
    pub relog_y: u8,
    pub npcs: Vec<Npc>,
    pub legacy_door_keys: Vec<DoorKey>,
    pub items: Vec<Item>,
    pub tiles: Vec<MapTile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_sign_bytes: Option<Vec<u8>>,
}

impl Map {
    pub fn blank(width: u16, height: u16, name: String) -> Result<Self> {
        let cells = cell_count(width, height)?;
        let mut tile = MapTile::default();
        tile.gfx[0] = Some(0);
        Ok(Self {
            name,
            map_type: 0,
            effect: 0,
            music_id: 0,
            music_control: 0,
            ambient_sound_id: 0,
            ambient_sound_2_id: 0,
            width,
            height,
            fill_tile: 0,
            map_available: true,
            can_scroll: true,
            relog_x: 0,
            relog_y: 0,
            npcs: Vec::new(),
            legacy_door_keys: Vec::new(),
            items: Vec::new(),
            tiles: vec![tile; cells],
            legacy_sign_bytes: None,
        })
    }

    pub fn tile_index(&self, x: usize, y: usize) -> Option<usize> {
        (x < usize::from(self.width) && y < usize::from(self.height))
            .then_some(y * usize::from(self.width) + x)
    }

    pub fn tile(&self, x: usize, y: usize) -> Option<&MapTile> {
        self.tile_index(x, y)
            .and_then(|index| self.tiles.get(index))
    }

    fn read_rows<'a, T>(
        &mut self,
        input: &mut Reader<'a>,
        read_value: impl Fn(&mut Reader<'a>) -> Result<T>,
        set_value: impl Fn(&mut MapTile, T),
    ) -> Result<()> {
        for _ in 0..input.char()? {
            let y = input.char()?;
            for _ in 0..input.char()? {
                let x = input.char()?;
                let index = self.checked_tile_index(input, x, y)?;
                set_value(&mut self.tiles[index], read_value(input)?);
            }
        }
        Ok(())
    }

    fn checked_tile_index(&self, input: &Reader<'_>, x: u8, y: u8) -> Result<usize> {
        self.tile_index(x.into(), y.into())
            .ok_or_else(|| input.error("map coordinate is out of bounds"))
    }
}

fn cell_count(width: u16, height: u16) -> Result<usize> {
    if width == 0 || height == 0 || width as usize > BASE || height as usize > BASE {
        return Err(Error {
            offset: 37,
            detail: "map dimensions must be between 1 and 253",
        });
    }
    Ok(usize::from(width) * usize::from(height))
}

struct Reader<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Reader<'a> {
    fn error(&self, detail: &'static str) -> Error {
        Error {
            offset: self.offset,
            detail,
        }
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let bytes = self
            .bytes
            .get(self.offset..)
            .and_then(|tail| tail.get(..count))
            .ok_or_else(|| self.error("truncated EMF"))?;
        self.offset += count;
        Ok(bytes)
    }

    fn number(&mut self, bytes: usize) -> Result<usize> {
        self.take(bytes)?.iter().rev().try_fold(0, |value, &digit| {
            let digit = match digit {
                1..=253 => usize::from(digit - 1),
                254 => 0,
                _ => return Err(self.error("invalid EO number")),
            };
            Ok(value * BASE + digit)
        })
    }

    fn char(&mut self) -> Result<u8> {
        Ok(self.number(1)? as u8)
    }

    fn short(&mut self) -> Result<u16> {
        Ok(self.number(2)? as u16)
    }

    fn three(&mut self) -> Result<u32> {
        Ok(self.number(3)? as u32)
    }
}

fn transform_string(bytes: &mut [u8]) {
    let mut flip = bytes.len() % 2 == 1;
    for byte in bytes {
        if (0x22..=0x7e).contains(byte) {
            let offset = match (flip, *byte >= 0x50) {
                (true, true) => -0x2e,
                (true, false) => 0x2e,
                (false, _) => 0,
            };
            *byte = (0x9f - i16::from(*byte) - offset) as u8;
        }
        flip = !flip;
    }
}

fn decode_string(bytes: &[u8]) -> String {
    let mut bytes = bytes.to_vec();
    bytes.reverse();
    transform_string(&mut bytes);
    let length = bytes
        .iter()
        .position(|&byte| byte == 0 || byte == 255)
        .unwrap_or(bytes.len());
    WINDOWS_1252
        .decode_without_bom_handling(&bytes[..length])
        .0
        .into_owned()
}

fn encode_text(text: &str) -> Vec<u8> {
    // The JavaScript Windows-1252 encoder substitutes a single '?' for an unsupported character.
    if let (bytes, _, false) = WINDOWS_1252.encode(text) {
        return bytes.into_owned();
    }
    text.chars()
        .map(|ch| {
            let mut buffer = [0; 4];
            let (bytes, _, unsupported) = WINDOWS_1252.encode(ch.encode_utf8(&mut buffer));
            if unsupported { b'?' } else { bytes[0] }
        })
        .collect()
}

fn obfuscate(mut bytes: Vec<u8>) -> Vec<u8> {
    transform_string(&mut bytes);
    bytes.reverse();
    bytes
}

pub fn decode(bytes: &[u8]) -> Result<Map> {
    let mut input = Reader { bytes, offset: 0 };
    if input.take(3)? != SIGNATURE {
        return Err(input.error("invalid EMF signature"));
    }
    input.take(4)?;
    let name = decode_string(input.take(TITLE_BYTES)?);
    let map_type = input.char()?;
    let effect = input.char()?;
    let music_id = input.char()?;
    let music_control = input.char()?;
    let ambient_sound_id = input.short()?;
    let width = u16::from(input.char()?) + 1;
    let height = u16::from(input.char()?) + 1;
    let mut map = Map::blank(width, height, name)?;
    map.map_type = map_type;
    map.effect = effect;
    map.music_id = music_id;
    map.music_control = music_control;
    map.ambient_sound_id = ambient_sound_id;
    map.fill_tile = input.short()?;
    map.map_available = input.char()? != 0;
    map.can_scroll = input.char()? != 0;
    map.relog_x = input.char()?;
    map.relog_y = input.char()?;
    map.ambient_sound_2_id = input.char()?;

    for tile in &mut map.tiles {
        tile.gfx[0] = Some(map.fill_tile);
    }
    for _ in 0..input.char()? {
        let (x, y) = (input.char()?, input.char()?);
        map.checked_tile_index(&input, x, y)?;
        map.npcs.push(Npc {
            x,
            y,
            id: input.short()?,
            spawn_type: input.char()?,
            spawn_time: input.short()?,
            amount: input.char()?,
        });
    }
    for _ in 0..input.char()? {
        let (x, y) = (input.char()?, input.char()?);
        map.checked_tile_index(&input, x, y)?;
        map.legacy_door_keys.push(DoorKey {
            x,
            y,
            key: input.short()?,
        });
    }
    for _ in 0..input.char()? {
        let (x, y) = (input.char()?, input.char()?);
        map.checked_tile_index(&input, x, y)?;
        map.items.push(Item {
            x,
            y,
            key: input.short()?,
            chest_slot: input.char()?,
            id: input.short()?,
            spawn_time: input.short()?,
            amount: input.three()?,
        });
    }
    map.read_rows(&mut input, Reader::char, |tile, spec| {
        tile.spec = Some(spec)
    })?;
    map.read_rows(
        &mut input,
        |input| {
            Ok(Warp {
                map: input.short()?,
                x: input.char()?,
                y: input.char()?,
                level: input.char()?,
                door: input.short()?,
            })
        },
        |tile, warp| tile.warp = Some(warp),
    )?;
    for layer in 0..LAYERS {
        map.read_rows(&mut input, Reader::short, |tile, graphic| {
            if layer == 0 || graphic != 0 {
                tile.gfx[layer] = Some(graphic);
            }
        })?;
    }

    let sign_start = input.offset;
    if sign_start < bytes.len() {
        match read_signs(&map, &mut input) {
            Ok(signs) => {
                for (tile, sign) in signs {
                    map.tiles[tile].sign = Some(sign);
                }
            }
            Err(_) => map.legacy_sign_bytes = Some(bytes[sign_start..].to_vec()),
        }
    }
    Ok(map)
}

fn read_signs(map: &Map, input: &mut Reader<'_>) -> Result<Vec<(usize, Sign)>> {
    let count = input.char()?;
    let mut signs = Vec::with_capacity(count.into());
    for _ in 0..count {
        let (x, y) = (input.char()?, input.char()?);
        let index = map.checked_tile_index(input, x, y)?;
        let length = input
            .short()?
            .checked_sub(1)
            .ok_or_else(|| input.error("invalid sign length"))?;
        let data = decode_string(input.take(length.into())?);
        let title_length = input.char()? as usize;
        if title_length > usize::from(length) {
            return Err(input.error("invalid sign title length"));
        }
        let message_start = data
            .char_indices()
            .nth(title_length)
            .map_or(data.len(), |(position, _)| position);
        signs.push((
            index,
            Sign {
                title: data[..message_start].to_owned(),
                message: data[message_start..].to_owned(),
            },
        ));
    }
    if input.offset != input.bytes.len() {
        return Err(input.error("unexpected data after sign section"));
    }
    Ok(signs)
}

struct Writer(Vec<u8>);

impl Writer {
    fn error(&self, detail: &'static str) -> Error {
        Error {
            offset: self.0.len(),
            detail,
        }
    }

    fn number(&mut self, mut value: usize, width: usize) -> Result<()> {
        if value >= BASE.pow(width as u32) {
            return Err(self.error("EO number exceeds its field width"));
        }
        for index in 0..width {
            let digit = if index != 0 && value == 0 {
                254
            } else {
                (value % BASE + 1) as u8
            };
            self.0.push(digit);
            value /= BASE;
        }
        Ok(())
    }

    fn byte(&mut self, value: u8) -> Result<()> {
        self.number(value.into(), 1)
    }

    fn short(&mut self, value: u16) -> Result<()> {
        self.number(value.into(), 2)
    }

    fn point(&mut self, map: &Map, x: u8, y: u8) -> Result<()> {
        if map.tile_index(x.into(), y.into()).is_none() {
            return Err(self.error("map coordinate is out of bounds"));
        }
        self.byte(x)?;
        self.byte(y)
    }

    fn rows<'a, T>(
        &mut self,
        map: &'a Map,
        extract: impl Fn(&'a MapTile) -> Option<T>,
        write: impl Fn(&mut Writer, T) -> Result<()>,
    ) -> Result<()> {
        let rows: Vec<_> = map
            .tiles
            .chunks_exact(map.width.into())
            .enumerate()
            .filter_map(|(y, tiles)| {
                let entries: Vec<_> = tiles
                    .iter()
                    .enumerate()
                    .filter_map(|(x, tile)| extract(tile).map(|value| (x, value)))
                    .collect();
                (!entries.is_empty()).then_some((y, entries))
            })
            .collect();
        self.number(rows.len(), 1)?;
        for (y, entries) in rows {
            self.number(y, 1)?;
            self.number(entries.len(), 1)?;
            for (x, value) in entries {
                self.number(x, 1)?;
                write(self, value)?;
            }
        }
        Ok(())
    }
}

fn frequent_ground(map: &Map) -> u16 {
    let mut counts = vec![(0usize, usize::MAX); BASE * BASE];
    let mut most_frequent = 0;
    for (index, tile) in map.tiles.iter().enumerate() {
        let id = tile.gfx[0].unwrap_or(0) as usize;
        if id >= counts.len() {
            continue;
        }
        let (count, first) = &mut counts[id];
        *count += 1;
        *first = (*first).min(index);
        let candidate = (*count, *first);
        let current = counts[most_frequent];
        if candidate.0 > current.0 || (candidate.0 == current.0 && candidate.1 < current.1) {
            most_frequent = id;
        }
    }
    most_frequent as u16
}

pub fn encode(map: &Map) -> Result<Vec<u8>> {
    let mut output = Writer(SIGNATURE.to_vec());
    if map.tiles.len() != cell_count(map.width, map.height)? {
        return Err(output.error("tile count does not match map dimensions"));
    }
    let fill = frequent_ground(map);
    output.0.extend_from_slice(&[1, 254, 1, 254]);
    let mut title = encode_text(&map.name);
    title.resize(TITLE_BYTES, 255);
    output.0.extend(obfuscate(title));
    for field in [map.map_type, map.effect, map.music_id, map.music_control] {
        output.byte(field)?;
    }
    output.short(map.ambient_sound_id)?;
    output.number(usize::from(map.width) - 1, 1)?;
    output.number(usize::from(map.height) - 1, 1)?;
    output.short(fill)?;
    for field in [
        map.map_available.into(),
        map.can_scroll.into(),
        map.relog_x,
        map.relog_y,
        map.ambient_sound_2_id,
    ] {
        output.byte(field)?;
    }
    output.number(map.npcs.len(), 1)?;
    for npc in &map.npcs {
        output.point(map, npc.x, npc.y)?;
        output.short(npc.id)?;
        output.byte(npc.spawn_type)?;
        output.short(npc.spawn_time)?;
        output.byte(npc.amount)?;
    }
    output.number(map.legacy_door_keys.len(), 1)?;
    for key in &map.legacy_door_keys {
        output.point(map, key.x, key.y)?;
        output.short(key.key)?;
    }
    output.number(map.items.len(), 1)?;
    for item in &map.items {
        output.point(map, item.x, item.y)?;
        output.short(item.key)?;
        output.byte(item.chest_slot)?;
        output.short(item.id)?;
        output.short(item.spawn_time)?;
        output.number(item.amount as usize, 3)?;
    }
    output.rows(map, |tile| tile.spec, Writer::byte)?;
    output.rows(
        map,
        |tile| tile.warp.as_ref(),
        |writer, warp| {
            writer.short(warp.map)?;
            writer.byte(warp.x)?;
            writer.byte(warp.y)?;
            writer.byte(warp.level)?;
            writer.short(warp.door)
        },
    )?;
    for layer in 0..LAYERS {
        output.rows(
            map,
            |tile| {
                let graphic = tile.gfx[layer].unwrap_or(0);
                let implicit = if layer == 0 { fill } else { 0 };
                (graphic != implicit).then_some(graphic)
            },
            Writer::short,
        )?;
    }
    if let Some(legacy) = &map.legacy_sign_bytes {
        output.0.extend_from_slice(legacy);
    } else {
        let signs: Vec<_> = map
            .tiles
            .iter()
            .enumerate()
            .filter_map(|(index, tile)| tile.sign.as_ref().map(|sign| (index, sign)))
            .collect();
        output.number(signs.len(), 1)?;
        for (index, sign) in signs {
            let width = usize::from(map.width);
            output.number(index % width, 1)?;
            output.number(index / width, 1)?;
            let mut text = encode_text(&sign.title);
            let title_length = text.len();
            text.extend(encode_text(&sign.message));
            output.number(text.len() + 1, 2)?;
            output.0.extend(obfuscate(text));
            output.number(title_length, 1)?;
        }
    }
    let hash = crc32fast::hash(&output.0).to_le_bytes();
    let halves: [usize; 2] = array::from_fn(|index| {
        usize::from(u16::from_le_bytes([hash[2 * index], hash[2 * index + 1]]))
    });
    for (index, value) in halves.into_iter().enumerate() {
        let start = 3 + 2 * index;
        output.0[start] = (value % BASE + 1) as u8;
        output.0[start + 1] = if value < BASE {
            254
        } else {
            (value / BASE % BASE + 1) as u8
        };
    }
    Ok(output.0)
}
