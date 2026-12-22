use std::collections::{BTreeMap, HashSet};
use std::time::Instant;

use eframe::egui::{self, Color32, Mesh, Rect, Vec2, pos2, vec2};
use eomap_rust::{
    emf::Map,
    render::{self, SceneIndex},
};

use crate::document::CHEST_SPEC;
use crate::graphics::{Art, Atlas, Frame, Graphics, StandingNpc};
use crate::ripple::{self, Ripple};

const NPC_MARKER_LAYER: u32 = 14;

#[derive(Debug, Copy, Clone)]
struct Sprite {
    art: Art,
    x: i32,
    y: i32,
    layer: usize,
}

struct NpcPreview {
    standing: Option<StandingNpc>,
    tile: (i32, i32),
    foot: (i32, i32),
    fallback_top: i32,
    amount: u32,
    show_spawn_marker: bool,
}

impl NpcPreview {
    fn origin(&self, standing: StandingNpc) -> (i32, i32) {
        let [width, height] = standing.size;
        let [dx, dy] = standing.offset;
        let center = if standing.mirrored {
            width - width / 2
        } else {
            width / 2
        };
        (self.foot.0 + dx - center, self.foot.1 + dy + 23 - height)
    }

    fn head(&self, atlas: &mut Atlas) -> (f32, f32) {
        if let Some(standing) = self.standing
            && let Some(sprite) = atlas.frame(standing.art, 0)
            && let Some(bounds) = sprite.npc_bounds
        {
            let (x, y) = self.origin(standing);
            let center = bounds.center().x;
            let cx = if standing.mirrored {
                sprite.size[0] as f32 - center
            } else {
                center
            };
            return (x as f32 + cx, y as f32 + bounds.top());
        }
        (self.foot.0 as f32, self.fallback_top as f32)
    }
}

pub struct Scene {
    dimensions: (u16, u16),
    sprites: Vec<Option<Sprite>>,
    index: SceneIndex,
    items: Vec<bool>,
    npcs: Vec<NpcPreview>,
    grid: bool,
}

pub struct Opening {
    arrival: Option<ripple::Tile>,
    started: Option<Instant>,
}

impl Opening {
    pub fn new(arrival: Option<ripple::Tile>) -> Self {
        Self {
            arrival,
            started: None,
        }
    }
}

pub struct PaintOptions {
    pub layers: u32,
    pub selected: usize,
    pub phase: usize,
}

impl Scene {
    pub fn new(
        map: &Map,
        graphics: &Graphics,
        map_catalogs: &crate::pub_catalog::Catalogs,
        grid: bool,
    ) -> Self {
        let count = map.tiles.len();
        let mut result = Self {
            dimensions: (map.width, map.height),
            sprites: vec![None; count * 16],
            index: SceneIndex::default(),
            items: vec![false; count],
            npcs: Vec::new(),
            grid,
        };
        for item in &map.items {
            if let Some(index) = map.tile_index(item.x.into(), item.y.into()) {
                result.items[index] = true;
            }
        }
        for index in 0..count {
            result.refresh_tile(map, graphics, index);
        }
        result.add_npcs(map, graphics, map_catalogs);
        result
    }

    fn add_npcs(
        &mut self,
        map: &Map,
        graphics: &Graphics,
        map_catalogs: &crate::pub_catalog::Catalogs,
    ) {
        for group in npc_groups(map) {
            let point = group.tile;
            let (root_x, root_y) = render::origin(point.0, point.1);
            let tile_id = map.tile_index(point.0 as usize, point.1 as usize).unwrap();
            let tile = &map.tiles[tile_id];
            let preceding_markers = i32::from(tile.warp.is_some())
                + i32::from(tile.sign.is_some())
                + i32::from(self.items[tile_id]);
            let [_, marker_height] = graphics.dimensions(Art::Npc);
            let preview = NpcPreview {
                standing: graphics.standing_npc(group.id, group.spawn_time, map_catalogs),
                tile: point,
                foot: (root_x + 32 + group.offset_x, root_y + 16),
                fallback_top: marker_top(map, graphics, tile_id, root_y) - preceding_markers * 28
                    + marker_height as i32,
                amount: group.amount,
                show_spawn_marker: group.show_spawn_marker,
            };
            let actor_id = (self.sprites.len() + self.npcs.len() * 2) as u32;
            let marker_id = actor_id + 1;
            let bounds = if let Some(standing) = preview.standing {
                let (x, y) = preview.origin(standing);
                let [w, h] = standing.size;
                let bounds = render::Rect {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                };
                self.index.upsert(
                    actor_id,
                    NPC_MARKER_LAYER,
                    render::depth(point.0, point.1, 2).unwrap(),
                    bounds,
                );
                bounds
            } else {
                render::Rect {
                    left: preview.foot.0,
                    right: preview.foot.0,
                    top: preview.fallback_top,
                    bottom: preview.fallback_top,
                }
            };
            if preview.show_spawn_marker || preview.amount > 1 {
                self.index.upsert(
                    marker_id,
                    NPC_MARKER_LAYER,
                    render::depth(point.0, point.1, NPC_MARKER_LAYER as usize).unwrap(),
                    render::Rect {
                        left: bounds.left.min(preview.foot.0) - 40,
                        right: bounds.right.max(preview.foot.0) + 40,
                        top: bounds.top.min(preview.fallback_top) - 65,
                        bottom: bounds.bottom.max(preview.fallback_top),
                    },
                );
            }
            self.npcs.push(preview);
        }
    }

    fn place(
        &mut self,
        tile: usize,
        point: (i32, i32),
        layer: usize,
        art: Option<Art>,
        vertical: Option<i32>,
        graphics: &Graphics,
    ) {
        let id = tile * 16 + layer;
        if let Some(art) = art {
            let (x, y) = point;
            let [width, height] = graphics.dimensions(art).map(|n| n as i32);
            let (px, py) = render::position(x, y, layer, width, height).unwrap();
            let y = vertical.unwrap_or(py);
            self.sprites[id] = Some(Sprite {
                art,
                x: px,
                y,
                layer,
            });
            self.index.upsert(
                id as u32,
                layer as u32,
                render::depth(x, point.1, layer).unwrap(),
                render::Rect {
                    left: px,
                    top: y,
                    right: px + width,
                    bottom: y + height,
                },
            );
        } else if self.sprites[id].take().is_some() {
            self.index.remove(id as u32);
        }
    }

    pub fn refresh_tile(&mut self, map: &Map, graphics: &Graphics, index: usize) {
        let width = map.width as usize;
        let point = ((index % width) as i32, (index / width) as i32);
        let tile = &map.tiles[index];
        for (layer, graphic) in tile.gfx.into_iter().enumerate() {
            let art = graphic
                .filter(|&id| id > 0)
                .map(|id| Art::graphic(layer, id));
            self.place(index, point, layer, art, None, graphics);
        }
        for layer in [9, 10] {
            self.place(
                index,
                point,
                layer,
                tile.spec.map(Art::Spec),
                None,
                graphics,
            );
        }
        let markers = [
            tile.warp
                .as_ref()
                .map(|warp| Art::Warp(warp.door.min(2) as u8)),
            tile.sign.as_ref().map(|_| Art::Sign),
            self.items[index].then_some(Art::Item(tile.spec == Some(CHEST_SPEC))),
        ];
        let (_, root_y) = render::origin(point.0, point.1);
        let mut marker_y = marker_top(map, graphics, index, root_y);
        for (index_in_layer, art) in markers.into_iter().enumerate() {
            self.place(
                index,
                point,
                11 + index_in_layer,
                art,
                Some(marker_y),
                graphics,
            );
            if art.is_some() {
                marker_y -= 28;
            }
        }
        let grid = self.grid.then(|| {
            Art::Grid(
                u8::from(point.0 == i32::from(map.width) - 1)
                    + 2 * u8::from(point.1 == i32::from(map.height) - 1),
            )
        });
        self.place(index, point, 15, grid, None, graphics);
    }

    pub fn paint(
        &self,
        view: View,
        painter: &egui::Painter,
        atlas: &mut Atlas,
        options: PaintOptions,
        opening: &mut Option<Opening>,
    ) -> bool {
        let visible = self.index.visible(view.world_bounds(), options.layers);
        let reveal = if let Some(opening) = opening {
            if opening.started.is_none() && !self.prepare(&visible, atlas) {
                return false;
            }
            let now = Instant::now();
            let start = *opening.started.get_or_insert(now);
            let origin = opening
                .arrival
                .unwrap_or_else(|| ripple::center(self.dimensions));
            let ripple = Ripple::at(origin, self.dimensions, start, now);
            (!ripple.finished()).then_some(ripple)
        } else {
            None
        };
        if reveal.is_some() {
            painter.ctx().request_repaint_after(ripple::FRAME_INTERVAL);
        } else {
            *opening = None;
        }
        let mut mesh = Mesh::default();
        let mut animated = false;
        for id in visible {
            let id = id as usize;
            if id >= self.sprites.len() {
                let extra = id - self.sprites.len();
                let npc = &self.npcs[extra / 2];
                let opacity = reveal.map_or(1., |wave| wave.opacity(npc.tile));
                if opacity <= 0. {
                    continue;
                }
                if extra.is_multiple_of(2) {
                    if let Some(standing) = npc.standing
                        && let Some(frame) = atlas.frame(standing.art, 0)
                    {
                        let (x, y) = npc.origin(standing);
                        add_frame(
                            &mut mesh,
                            painter,
                            view,
                            frame,
                            (x as f32, y as f32),
                            standing.opacity * opacity,
                            standing.mirrored,
                        );
                    }
                } else {
                    let (x, mut y) = npc.head(atlas);
                    if npc.amount > 1 {
                        flush_mesh(&mut mesh, painter);
                        let font = egui::FontId::proportional((13. * view.zoom).clamp(10., 24.));
                        let text = crate::theme::TEXT.gamma_multiply(opacity);
                        let label = painter.layout_no_wrap(format!("x{}", npc.amount), font, text);
                        let size = label.size();
                        let anchor = view.screen(x, y - 2.);
                        let rect = Rect::from_min_size(anchor - vec2(size.x / 2., size.y), size);
                        painter.rect_filled(
                            rect.expand2(vec2(3., 1.)),
                            3,
                            Color32::from_black_alpha(215).gamma_multiply(opacity),
                        );
                        painter.galley(rect.min, label, text);
                        y -= (size.y + 3.) / view.zoom;
                    }
                    if npc.show_spawn_marker
                        && let Some(frame) = atlas.frame(Art::Npc, 0)
                    {
                        let position =
                            (x - frame.size[0] as f32 / 2., y - frame.size[1] as f32 - 2.);
                        add_frame(
                            &mut mesh,
                            painter,
                            view,
                            frame,
                            position,
                            0.85 * opacity,
                            false,
                        );
                    }
                }
                continue;
            }
            let sprite = self.sprites[id].unwrap();
            let opacity = reveal.map_or(1., |wave| {
                let tile = id / 16;
                let width = usize::from(self.dimensions.0);
                wave.opacity(((tile % width) as i32, (tile / width) as i32))
            });
            if opacity <= 0. {
                continue;
            }
            if matches!(sprite.art, Art::Resource(3 | 6, _)) {
                animated |= atlas.animated(sprite.art);
            }
            let Some(frame) = atlas.frame(sprite.art, options.phase) else {
                continue;
            };
            let opacity = opacity * render::alpha(sprite.layer, options.selected).unwrap_or(1.0);
            add_frame(
                &mut mesh,
                painter,
                view,
                frame,
                (sprite.x as f32, sprite.y as f32),
                opacity,
                false,
            );
        }
        flush_mesh(&mut mesh, painter);
        animated
    }

    fn prepare(&self, visible: &[u32], atlas: &mut Atlas) -> bool {
        let mut ready = true;
        for &id in visible {
            let id = id as usize;
            if id >= self.sprites.len() {
                let extra = id - self.sprites.len();
                let npc = &self.npcs[extra / 2];
                if let Some(standing) = npc.standing {
                    ready &= atlas.prepare(standing.art);
                }
                if extra % 2 == 1 && npc.show_spawn_marker {
                    ready &= atlas.prepare(Art::Npc);
                }
            } else if let Some(sprite) = self.sprites[id] {
                ready &= atlas.prepare(sprite.art);
            }
        }
        ready
    }
}

fn marker_top(map: &Map, graphics: &Graphics, tile: usize, root_y: i32) -> i32 {
    let height = map.tiles[tile].gfx[1]
        .filter(|&id| id > 0)
        .map_or(0, |id| graphics.dimensions(Art::graphic(1, id))[1] as i32);
    root_y + (-10).min(10 - height)
}

fn flush_mesh(mesh: &mut Mesh, painter: &egui::Painter) {
    if !mesh.is_empty() {
        painter.add(std::mem::take(mesh));
    }
}

fn add_frame(
    mesh: &mut Mesh,
    painter: &egui::Painter,
    view: View,
    frame: Frame,
    (x, y): (f32, f32),
    opacity: f32,
    mirrored: bool,
) {
    if mesh.texture_id != frame.texture {
        flush_mesh(mesh, painter);
        mesh.texture_id = frame.texture;
    }
    let size = vec2(frame.size[0] as f32, frame.size[1] as f32) * view.zoom;
    let mut uv = frame.uv;
    if mirrored {
        std::mem::swap(&mut uv.min.x, &mut uv.max.x);
    }
    mesh.add_rect_with_uv(
        Rect::from_min_size(view.screen(x, y), size),
        uv,
        Color32::WHITE.gamma_multiply(opacity),
    );
}

#[derive(Debug, PartialEq, Eq)]
struct NpcGroup {
    tile: (i32, i32),
    id: u16,
    spawn_time: u16,
    amount: u32,
    offset_x: i32,
    show_spawn_marker: bool,
}

fn npc_groups(map: &Map) -> Vec<NpcGroup> {
    let mut groups: BTreeMap<_, Vec<NpcGroup>> = BTreeMap::new();
    for npc in &map.npcs {
        if map.tile_index(npc.x.into(), npc.y.into()).is_none() {
            continue;
        }
        let tile = (i32::from(npc.x), i32::from(npc.y));
        let on_tile = groups.entry(tile).or_default();
        if let Some(group) = on_tile.iter_mut().find(|group| group.id == npc.id) {
            group.amount += u32::from(npc.amount);
        } else {
            on_tile.push(NpcGroup {
                tile,
                id: npc.id,
                spawn_time: npc.spawn_time,
                amount: u32::from(npc.amount),
                offset_x: 0,
                show_spawn_marker: on_tile.is_empty(),
            });
        }
    }
    let mut occupied: HashSet<_> = groups.keys().copied().collect();
    let dimensions = (i32::from(map.width), i32::from(map.height));
    let mut result = Vec::new();
    for (anchor, groups) in groups {
        for (index, mut group) in groups.into_iter().enumerate() {
            if index > 0 {
                if let Some(tile) = nearby_tile(anchor, dimensions, &mut occupied) {
                    group.tile = tile;
                } else {
                    // Small maps may have fewer tiles than preview groups.
                    group.offset_x =
                        ((index as i32 + 1) / 2) * if index % 2 == 1 { -24 } else { 24 };
                }
            }
            result.push(group);
        }
    }
    result
}

fn nearby_tile(
    (x, y): (i32, i32),
    (width, height): (i32, i32),
    occupied: &mut HashSet<(i32, i32)>,
) -> Option<(i32, i32)> {
    if occupied.len() >= (width * height) as usize {
        return None;
    }
    let mut claim = |candidate: (i32, i32)| {
        (0..width).contains(&candidate.0)
            && (0..height).contains(&candidate.1)
            && occupied.insert(candidate)
    };
    // Neighbors on the same screen row give standing sprites and their
    // markers more clearance than neighbors 16 pixels up or down.
    for step in [1, 2] {
        for tile in [(x - step, y + step), (x + step, y - step)] {
            if claim(tile) {
                return Some(tile);
            }
        }
    }
    for distance in 1..width + height {
        for dx in -distance..=distance {
            let dy = distance - dx.abs();
            for candidate in [(x + dx, y + dy), (x + dx, y - dy)] {
                if claim(candidate) {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

#[derive(Clone, Copy)]
pub struct View {
    pub center: Vec2,
    pub zoom: f32,
    pub screen: Rect,
    min_zoom: f32,
}

impl View {
    pub fn show_map(&mut self, (width, height): (u16, u16)) {
        let at_minimum = self.zoom <= self.min_zoom;
        self.center = vec2(
            32. + 16. * (f32::from(width) - f32::from(height)),
            8. * (f32::from(width) + f32::from(height)),
        );
        self.set_screen(self.screen, Some((width, height)));
        if at_minimum {
            self.zoom = self.min_zoom;
        }
    }

    pub fn set_screen(&mut self, rect: Rect, dimensions: Option<(u16, u16)>) {
        self.screen = rect;
        self.min_zoom = dimensions.map_or(0.25, |(width, height)| {
            let extent = f32::from(width) + f32::from(height);
            let available = (rect.size() - Vec2::splat(48.)).max(Vec2::splat(1.));
            (available.x / (32. * extent))
                .min(available.y / (16. * extent))
                .min(0.25)
        });
        self.zoom = self.zoom.max(self.min_zoom);
    }

    pub fn zoom_step(self, increase: bool) -> f32 {
        const STEPS: [f32; 11] = [0.25, 0.5, 1., 2., 3., 4., 5., 6., 8., 12., 16.];
        if increase {
            STEPS
                .into_iter()
                .find(|&level| level > self.zoom + 0.001)
                .unwrap_or(16.)
        } else {
            STEPS
                .into_iter()
                .rev()
                .find(|&level| level < self.zoom - 0.001)
                .unwrap_or(self.min_zoom)
        }
    }

    pub fn screen(self, x: f32, y: f32) -> egui::Pos2 {
        self.screen.center() + (vec2(x, y) - self.center) * self.zoom
    }

    pub fn world(self, screen: egui::Pos2) -> Vec2 {
        self.center + (screen - self.screen.center()) / self.zoom
    }

    pub fn world_bounds(self) -> render::Rect {
        let margin = 2.0 / self.zoom;
        let min = self.world(self.screen.min - vec2(margin, margin));
        let max = self.world(self.screen.max + vec2(margin, margin));
        render::Rect {
            left: min.x.floor() as i32,
            top: min.y.floor() as i32,
            right: max.x.ceil() as i32,
            bottom: max.y.ceil() as i32,
        }
    }

    pub fn tile(self, screen: egui::Pos2) -> (i32, i32) {
        let point = self.world(screen);
        render::pick(point.x.into(), point.y.into())
    }

    pub fn zoom_at(&mut self, zoom: f32, at: egui::Pos2) {
        let before = self.world(at);
        self.zoom = zoom.clamp(self.min_zoom, 16.0);
        self.center += before - self.world(at);
    }

    pub fn cursor(self, painter: &egui::Painter, x: i32, y: i32, scale: f32) {
        let (x, y) = render::origin(x, y);
        let center = self.screen((x + 32) as f32, (y + 16) as f32);
        let p = |dx, dy| center + vec2(dx, dy) * self.zoom * scale;
        painter.add(egui::Shape::closed_line(
            vec![p(0., -16.), p(32., 0.), p(0., 16.), p(-32., 0.)],
            egui::Stroke::new(1.5_f32, Color32::from_rgb(248, 231, 133)),
        ));
    }
}

impl Default for View {
    fn default() -> Self {
        Self {
            center: vec2(32.0, 160.0),
            zoom: 1.0,
            screen: Rect::from_two_pos(pos2(0., 0.), pos2(1., 1.)),
            min_zoom: 0.25,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eomap_rust::emf::Npc;

    #[test]
    fn npc_previews_combine_same_ids_and_reserve_other_spawn_tiles() {
        let mut map = Map::blank(4, 3, String::new()).unwrap();
        let npc = |x, id, amount, spawn_time| Npc {
            x,
            y: 0,
            id,
            amount,
            spawn_time,
            spawn_type: 3,
        };
        map.npcs = vec![
            npc(0, 15, 2, 1),
            npc(0, 25, 1, 4),
            npc(0, 15, 1, 2),
            npc(1, 99, 1, 0),
        ];
        let groups = npc_groups(&map);
        assert_eq!(groups.len(), 3);
        assert_eq!(
            (
                groups[0].tile,
                groups[0].id,
                groups[0].amount,
                groups[0].spawn_time
            ),
            ((0, 0), 15, 3, 1)
        );
        assert_eq!((groups[1].tile, groups[1].id), ((0, 1), 25));
        assert_eq!((groups[2].tile, groups[2].id), ((1, 0), 99));
        assert_eq!(
            groups
                .iter()
                .filter(|group| group.show_spawn_marker)
                .map(|group| group.tile)
                .collect::<Vec<_>>(),
            [(0, 0), (1, 0)]
        );
        assert_eq!((map.npcs[1].x, map.npcs[1].y), (0, 0));

        let mut one_tile = Map::blank(1, 1, String::new()).unwrap();
        one_tile.npcs = vec![npc(0, 15, 1, 0), npc(0, 25, 2, 0)];
        let groups = npc_groups(&one_tile);
        assert_eq!(groups[1].tile, groups[0].tile);
        assert_ne!(groups[1].offset_x, 0);
        assert!(groups[0].show_spawn_marker);
        assert!(!groups[1].show_spawn_marker);
    }
}
