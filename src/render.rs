use serde::{Deserialize, Serialize};

pub const MAP_FILES: [u32; 9] = [3, 4, 5, 6, 6, 7, 3, 22, 5];

#[derive(Debug, Copy, Clone)]
pub struct Layer {
    pub x: i32,
    pub y: i32,
    pub alpha: f32,
    pub centered: bool,
    pub bottom: bool,
    pub band: i32,
    pub row: i32,
    pub order: i32,
}

const fn layer(
    origin: (i32, i32),
    alpha: f32,
    anchor: (bool, bool),
    depth: (i32, i32, i32),
) -> Layer {
    let (x, y) = origin;
    let (centered, bottom) = anchor;
    let (band, row, order) = depth;
    Layer {
        x,
        y,
        alpha,
        centered,
        bottom,
        band,
        row,
        order,
    }
}

pub const LAYERS: [Layer; 16] = [
    layer((0, 0), 1., (false, false), (-3, 0, 1)),
    layer((-2, -2), 1., (true, true), (0, 0, 2)),
    layer((-2, -2), 1., (true, true), (0, 0, 3)),
    layer((0, -1), 1., (false, true), (0, 0, 4)),
    layer((32, -1), 1., (false, true), (0, -1, 5)),
    layer((0, -64), 1., (false, true), (0, 0, 6)),
    layer((0, -32), 1., (false, false), (0, 0, 1)),
    layer((-24, -12), 0.2, (false, false), (-1, 0, 1)),
    layer((-2, -2), 1., (true, true), (1, 0, 1)),
    layer((0, 0), 0.25, (false, false), (-2, 0, 1)),
    layer((0, 0), 0.25, (false, false), (3, 0, 1)),
    layer((-1, 0), 0.5, (false, true), (4, 0, 1)),
    layer((-1, 0), 0.5, (false, true), (4, 0, 2)),
    layer((-1, 0), 0.5, (false, true), (4, 0, 3)),
    layer((-1, 0), 0.5, (false, true), (4, 0, 4)),
    layer((0, 0), 1., (false, false), (5, 0, 1)),
];

pub fn origin(x: i32, y: i32) -> (i32, i32) {
    (32 * (x - y), 16 * (x + y))
}

pub fn pick(x: f64, y: f64) -> (i32, i32) {
    (
        ((y / 32. + (x + 32.) / 64.).floor() - 1.) as i32,
        -(((x + 32.) / 64. - y / 32.).floor() as i32),
    )
}

pub fn position(x: i32, y: i32, index: usize, width: i32, height: i32) -> Option<(i32, i32)> {
    let layer = LAYERS.get(index)?;
    let (origin_x, origin_y) = origin(x, y);
    let anchor_x = if layer.centered { 32 - width / 2 } else { 0 };
    let anchor_y = if layer.bottom { 32 - height } else { 0 };
    Some((origin_x + layer.x + anchor_x, origin_y + layer.y + anchor_y))
}

pub fn depth(x: i32, y: i32, index: usize) -> Option<i32> {
    let layer = LAYERS.get(index)?;
    Some(layer.band * 100_000_000 + (y + layer.row) * 100_000 + x * 16 + layer.order)
}

pub fn alpha(index: usize, selected_layer: usize) -> Option<f32> {
    let layer = LAYERS.get(index)?;
    Some(if index == 9 && selected_layer == 9 {
        layer.alpha * 3.
    } else {
        layer.alpha
    })
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn intersects(self, other: Self) -> bool {
        self.left <= other.right
            && self.right >= other.left
            && self.top <= other.bottom
            && self.bottom >= other.top
    }
}

use std::collections::{HashMap, HashSet};

const SECTION_SIZE: i32 = 256;

#[derive(Debug, Copy, Clone)]
struct Sprite {
    bounds: Rect,
    depth: i32,
    layer: u32,
}

#[derive(Default)]
pub struct SceneIndex {
    sprites: HashMap<u32, Sprite>,
    sections: HashMap<(i32, i32), HashSet<u32>>,
}

impl Rect {
    fn sections(self) -> impl Iterator<Item = (i32, i32)> {
        let left = self.left.div_euclid(SECTION_SIZE);
        let right = self.right.div_euclid(SECTION_SIZE);
        let top = self.top.div_euclid(SECTION_SIZE);
        let bottom = self.bottom.div_euclid(SECTION_SIZE);
        (top..=bottom).flat_map(move |y| (left..=right).map(move |x| (x, y)))
    }
}

impl SceneIndex {
    pub fn upsert(&mut self, id: u32, layer: u32, depth: i32, bounds: Rect) {
        self.remove(id);
        self.sprites.insert(
            id,
            Sprite {
                bounds,
                depth,
                layer,
            },
        );
        for section in bounds.sections() {
            self.sections.entry(section).or_default().insert(id);
        }
    }

    pub fn remove(&mut self, id: u32) {
        if let Some(sprite) = self.sprites.remove(&id) {
            for section in sprite.bounds.sections() {
                let Some(ids) = self.sections.get_mut(&section) else {
                    continue;
                };
                ids.remove(&id);
                if ids.is_empty() {
                    self.sections.remove(&section);
                }
            }
        }
    }

    pub fn visible(&self, bounds: Rect, visible_layers: u32) -> Vec<u32> {
        let mut ids = HashSet::new();
        for section in bounds.sections() {
            if let Some(sprites) = self.sections.get(&section) {
                ids.extend(sprites.iter().copied().filter(|id| {
                    let sprite = &self.sprites[id];
                    visible_layers & (1 << sprite.layer) != 0 && sprite.bounds.intersects(bounds)
                }));
            }
        }
        let mut ids: Vec<_> = ids.into_iter().collect();
        ids.sort_unstable_by_key(|id| (self.sprites[id].depth, *id));
        ids
    }
}
