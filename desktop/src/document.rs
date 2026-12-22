use std::{
    collections::{HashMap, HashSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub const CHEST_SPEC: u8 = 9;

use eomap_rust::{
    edit,
    emf::{self, Item, Map, MapTile, Npc, Sign, Warp},
};

#[derive(Clone, Default, PartialEq)]
pub struct Entities {
    pub warp: Option<Warp>,
    pub sign: Option<Sign>,
    pub npcs: Vec<Npc>,
    pub items: Vec<Item>,
}

impl Entities {
    pub fn is_empty(&self) -> bool {
        self.warp.is_none() && self.sign.is_none() && self.npcs.is_empty() && self.items.is_empty()
    }

    pub fn from_tile(map: &Map, x: u8, y: u8) -> Self {
        let tile = map.tile(x.into(), y.into()).unwrap();
        Self {
            warp: tile.warp.clone(),
            sign: tile.sign.clone(),
            npcs: map
                .npcs
                .iter()
                .filter(|i| i.x == x && i.y == y)
                .cloned()
                .collect(),
            items: map
                .items
                .iter()
                .filter(|i| i.x == x && i.y == y)
                .cloned()
                .collect(),
        }
    }

    pub fn replace(self, map: &mut Map, x: u8, y: u8) {
        let index = map.tile_index(x.into(), y.into()).unwrap();
        if !self.items.is_empty()
            && map
                .items
                .iter()
                .filter(|item| (item.x, item.y) == (x, y))
                .ne(&self.items)
        {
            map.tiles[index].spec = Some(CHEST_SPEC);
        }
        map.tiles[index].warp = self.warp;
        map.tiles[index].sign = self.sign;
        let mut npcs = self.npcs.into_iter().map(|npc| Npc { x, y, ..npc });
        let mut items = self.items.into_iter().map(|item| Item { x, y, ..item });
        map.npcs.retain_mut(|npc| {
            if (npc.x, npc.y) == (x, y) {
                let Some(replacement) = npcs.next() else {
                    return false;
                };
                *npc = replacement;
            }
            true
        });
        map.items.retain_mut(|item| {
            if (item.x, item.y) == (x, y) {
                let Some(replacement) = items.next() else {
                    return false;
                };
                *item = replacement;
            }
            true
        });
        map.npcs.extend(npcs);
        map.items.extend(items);
    }
}

enum Change {
    Tiles(Vec<(usize, MapTile, MapTile)>),
    EntireMap { before: Box<Map>, after: Box<Map> },
}

impl Change {
    fn apply(&self, map: &mut Map, redo: bool) {
        match self {
            Change::Tiles(tiles) => {
                for (index, before, after) in tiles {
                    map.tiles[*index] = if redo { after } else { before }.clone();
                }
            }
            Change::EntireMap { before, after } => {
                *map = (**if redo { after } else { before }).clone();
            }
        }
    }
}

pub struct Document {
    pub path: Option<PathBuf>,
    pub map: Map,
    edits: Vec<Change>,
    cursor: usize,
    saved: Option<usize>,
    disk_contents: Option<Vec<u8>>,
    stroke: Vec<(usize, MapTile, MapTile)>,
    stroke_slots: HashMap<usize, usize>,
}

impl Document {
    pub fn new(path: Option<PathBuf>, map: Map) -> Self {
        let saved = path.is_some().then_some(0);
        Self {
            path,
            map,
            edits: Vec::new(),
            cursor: 0,
            saved,
            disk_contents: None,
            stroke: Vec::new(),
            stroke_slots: HashMap::new(),
        }
    }

    pub fn read(path: PathBuf) -> Result<Self, String> {
        let bytes = fs::read(&path).map_err(|err| err.to_string())?;
        let map = emf::decode(&bytes).map_err(|err| err.to_string())?;
        let mut doc = Self::new(Some(path), map);
        doc.disk_contents = Some(bytes);
        Ok(doc)
    }

    pub fn dirty(&self) -> bool {
        self.saved != Some(self.cursor) || !self.stroke.is_empty()
    }

    pub fn can_undo(&self) -> bool {
        self.cursor != 0 || !self.stroke.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        self.cursor < self.edits.len() && self.stroke.is_empty()
    }

    fn push(&mut self, change: Change) {
        self.edits.truncate(self.cursor);
        if self.saved.is_some_and(|index| index > self.cursor) {
            self.saved = None;
        }
        self.edits.push(change);
        self.cursor += 1;
    }

    pub fn finish_stroke(&mut self) {
        if !self.stroke.is_empty() {
            let stroke = std::mem::take(&mut self.stroke);
            self.stroke_slots.clear();
            self.push(Change::Tiles(stroke));
        }
    }

    pub fn paint(&mut self, index: usize, layer: usize, selected: Option<u16>) -> bool {
        let tile = &mut self.map.tiles[index];
        let before = tile.clone();
        if layer == 9 {
            tile.spec = selected.map(|id| id as u8);
        } else {
            tile.gfx[layer] = if layer == 0 {
                Some(selected.unwrap_or(0))
            } else {
                selected.filter(|id| *id > 0)
            };
        }
        if before == *tile {
            return false;
        }
        if let Some(&slot) = self.stroke_slots.get(&index) {
            self.stroke[slot].2 = tile.clone();
        } else {
            self.stroke_slots.insert(index, self.stroke.len());
            self.stroke.push((index, before, tile.clone()));
        }
        true
    }

    pub fn fill_region(&self, origin: usize, layer: usize) -> Vec<usize> {
        let layer_model = edit::EditLayer::graphic_or_spec(layer).unwrap();
        let values: Vec<_> = self
            .map
            .tiles
            .iter()
            .map(|tile| layer_model.value(tile).map_or(-1, i32::from))
            .collect();
        edit::flood(
            self.map.width.into(),
            self.map.height.into(),
            origin,
            &values,
        )
        .into_iter()
        .map(|index| index as usize)
        .collect()
    }

    pub fn fill(&mut self, indices: Vec<usize>, layer: usize, selected: Option<u16>) -> Vec<usize> {
        let changed = indices
            .into_iter()
            .filter(|&index| self.paint(index, layer, selected))
            .collect();
        self.finish_stroke();
        changed
    }

    pub fn removes_occupied_chest(&self, indices: &[usize], value: Option<u16>) -> bool {
        if value == Some(u16::from(CHEST_SPEC)) || self.map.items.is_empty() {
            return false;
        }
        let indices: HashSet<_> = indices.iter().copied().collect();
        self.map.items.iter().any(|item| {
            self.map
                .tile_index(item.x.into(), item.y.into())
                .is_some_and(|index| {
                    indices.contains(&index) && self.map.tiles[index].spec == Some(CHEST_SPEC)
                })
        })
    }

    pub fn replace_occupied_chests(&mut self, indices: &[usize], value: Option<u16>) {
        let mut next = self.map.clone();
        let chests: HashSet<_> = indices
            .iter()
            .copied()
            .filter(|&index| next.tiles[index].spec == Some(CHEST_SPEC))
            .collect();
        let width = usize::from(next.width);
        next.items
            .retain(|item| !chests.contains(&(usize::from(item.y) * width + usize::from(item.x))));
        for &index in indices {
            next.tiles[index].spec = value.map(|id| id as u8);
        }
        self.update_map(next);
    }

    pub fn update_map(&mut self, next: Map) {
        self.finish_stroke();
        if self.map != next {
            let before = std::mem::replace(&mut self.map, next);
            self.push(Change::EntireMap {
                before: Box::new(before),
                after: Box::new(self.map.clone()),
            });
        }
    }

    pub fn undo(&mut self) -> bool {
        self.finish_stroke();
        if let Some(last) = self.cursor.checked_sub(1) {
            self.edits[last].apply(&mut self.map, false);
            self.cursor = last;
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        self.finish_stroke();
        if let Some(next) = self.edits.get(self.cursor) {
            next.apply(&mut self.map, true);
            self.cursor += 1;
            true
        } else {
            false
        }
    }

    pub fn save(&mut self, path: PathBuf) -> Result<(), String> {
        self.finish_stroke();
        let bytes = emf::encode(&self.map).map_err(|err| err.to_string())?;
        write_atomically(&path, &bytes).map_err(|err| err.to_string())?;
        self.disk_contents = Some(bytes);
        self.saved = Some(self.cursor);
        self.path = Some(path);
        Ok(())
    }

    pub fn autosave(&mut self) -> Result<(), String> {
        let path = self.path.clone().ok_or("The map needs a filename.")?;
        let current = fs::read(&path).map_err(|error| error.to_string())?;
        if self.disk_contents.as_deref() != Some(current.as_slice()) {
            return Err("The file changed on disk. Use Save As to keep your edits.".into());
        }
        self.save(path)
    }
}

fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let filename = path.file_name().unwrap_or_default().to_string_lossy();
    let temporary = path.with_file_name(format!(".{filename}.{}.tmp", std::process::id()));
    let mut temp = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temporary)?;
    let result = temp.write_all(bytes).and_then(|_| temp.sync_all());
    drop(temp);
    let result = result.and_then(|_| fs::rename(&temporary, path));
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paint_fill_entity_undo_save_and_reopen() {
        let mut doc = Document::new(None, Map::blank(16, 16, "Fixture".into()).unwrap());
        for cell in 0..16 {
            assert!(doc.paint(cell, 0, Some(101)));
        }
        doc.finish_stroke();
        assert_eq!(doc.fill(doc.fill_region(16, 0), 0, Some(243)).len(), 240);
        assert!(doc.undo());
        assert_eq!(doc.map.tiles[16].gfx[0], Some(0));
        assert!(doc.redo());
        assert_eq!(doc.map.tiles[16].gfx[0], Some(243));

        let mut next = doc.map.clone();
        let mut entities = Entities::from_tile(&next, 1, 1);
        entities.sign = Some(Sign {
            title: "Notice".into(),
            message: "Smoke test".into(),
        });
        entities.replace(&mut next, 1, 1);
        doc.update_map(next);
        assert!(doc.undo());
        assert!(doc.map.tile(1, 1).unwrap().sign.is_none());
        assert!(doc.redo());

        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "eomap-native-test-{}-{unique}.emf",
            std::process::id()
        ));
        doc.save(path.clone()).unwrap();
        let restored = Document::read(path.clone()).unwrap();
        fs::remove_file(path).unwrap();
        assert!(!doc.dirty());
        assert_eq!(
            restored
                .map
                .tile(1, 1)
                .unwrap()
                .sign
                .as_ref()
                .unwrap()
                .title,
            "Notice"
        );
        assert_eq!(restored.map.tiles[16].gfx[0], Some(243));
        assert_eq!(restored.map.tiles[0].gfx[0], Some(101));
    }
}
