use std::collections::VecDeque;

use crate::emf::{BASE, Error, Map, MapTile};

pub fn resize(map: &mut Map, width: u16, height: u16) -> Result<(), Error> {
    let mut resized = Map::blank(width, height, String::new())?;
    if map.tiles.len() != map.width as usize * map.height as usize {
        return Err(Error {
            offset: 37,
            detail: "tile count does not match map dimensions",
        });
    }
    let overlap = usize::from(width.min(map.width));
    for y in 0..usize::from(height.min(map.height)) {
        let old = y * usize::from(map.width);
        let new = y * usize::from(width);
        resized.tiles[new..new + overlap].clone_from_slice(&map.tiles[old..old + overlap]);
    }
    map.tiles = resized.tiles;
    map.width = width;
    map.height = height;
    let inside = |x, y| u16::from(x) < width && u16::from(y) < height;
    map.npcs.retain(|npc| inside(npc.x, npc.y));
    map.items.retain(|item| inside(item.x, item.y));
    map.legacy_door_keys.retain(|key| inside(key.x, key.y));
    Ok(())
}

#[derive(Clone, Copy)]
pub enum EditLayer {
    Graphic(usize),
    Spec,
}

impl EditLayer {
    pub fn graphic_or_spec(n: usize) -> Option<Self> {
        match n {
            0..=8 => Some(Self::Graphic(n)),
            9 => Some(Self::Spec),
            _ => None,
        }
    }

    pub fn value(self, tile: &MapTile) -> Option<u16> {
        match self {
            Self::Graphic(layer) => tile.gfx[layer],
            Self::Spec => tile.spec.map(u16::from),
        }
    }
}

pub fn flood(width: usize, height: usize, start: usize, values: &[i32]) -> Vec<u32> {
    if !(1..=BASE).contains(&width)
        || !(1..=BASE).contains(&height)
        || width * height != values.len()
        || start >= values.len()
    {
        return Vec::new();
    }
    let mut visited = vec![false; values.len()];
    let target = values[start];
    let mut frontier = VecDeque::from([start]);
    visited[start] = true;
    let mut matching = Vec::new();
    while let Some(point) = frontier.pop_front() {
        matching.push(point as u32);
        let x = point % width;
        let y = point / width;
        let candidates = [
            (x > 0).then(|| point - 1),
            (x + 1 < width).then(|| point + 1),
            (y > 0).then(|| point - width),
            (y + 1 < height).then(|| point + width),
        ];
        for next in candidates.into_iter().flatten() {
            if !visited[next] && values[next] == target {
                visited[next] = true;
                frontier.push_back(next);
            }
        }
    }
    matching
}
