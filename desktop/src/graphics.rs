use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions, pos2, vec2};
use eomap_rust::{
    gfx::{self, Bitmap, BitmapInfo},
    render::MAP_FILES,
};

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

const NPC_FILE: u32 = 21;
const ITEM_FILE: u32 = 23;

use crate::pub_catalog::{self, Catalogs, Entry, Kind};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Source {
    pub directory: Option<PathBuf>,
    pub pub_directory: Option<PathBuf>,
    pub custom_assets: Option<PathBuf>,
    pub connected: bool,
    pub url: String,
}

impl Source {
    fn local_pub_folder(&self) -> Option<&Path> {
        self.pub_directory.as_deref().filter(|_| !self.connected)
    }

    pub fn selected_catalogs(&self) -> Result<Option<Catalogs>, String> {
        self.local_pub_folder().map(Catalogs::selected).transpose()
    }

    fn remote(&self, path: &str) -> Result<Vec<u8>, String> {
        let base = self.url.trim().trim_end_matches('/');
        if !(base.starts_with("http://") || base.starts_with("https://")) {
            return Err("Enter an HTTP or HTTPS mapper service URL.".into());
        }
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(25)))
            .build();
        let agent: ureq::Agent = config.into();
        let mut response = agent
            .get(&format!("{base}/{path}"))
            .call()
            .map_err(|err| err.to_string())?;
        response
            .body_mut()
            .with_config()
            .limit(128 * 1024 * 1024)
            .read_to_vec()
            .map_err(|err| err.to_string())
    }

    fn egf(&self, id: u32) -> Result<Vec<u8>, String> {
        let file = format!("gfx{id:03}.egf");
        if self.connected {
            self.remote(&format!("gfx/{file}"))
        } else {
            let dir = self
                .directory
                .as_ref()
                .ok_or("Choose the Legends graphics folder.")?;
            fs::read(dir.join(file)).map_err(|err| err.to_string())
        }
    }

    fn asset(&self, name: &str) -> Option<Vec<u8>> {
        if self.connected {
            self.remote(&format!("assets/{name}")).ok()
        } else {
            self.custom_assets
                .as_ref()
                .and_then(|path| fs::read(path.join(name)).ok())
        }
    }

    fn client_file(&self, relative: &str) -> Option<Vec<u8>> {
        if self.connected {
            self.remote(relative).ok()
        } else {
            let dir = self.directory.as_ref()?;
            fs::read(dir.parent()?.join(relative))
                .ok()
                .or_else(|| fs::read(dir.join(PathBuf::from(relative).file_name()?)).ok())
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Art {
    Resource(u32, u32),
    Spec(u8),
    Warp(u8),
    Sign,
    Item(bool),
    Npc,
    Grid(u8),
    Cursor,
    Empty,
}

impl Art {
    fn asset_path(self) -> String {
        match self {
            Self::Spec(spec) => format!("specs/{spec}.png"),
            Self::Warp(0) => "entities/warp.png".into(),
            Self::Warp(1) => "entities/door.png".into(),
            Self::Warp(_) => "entities/lockeddoor.png".into(),
            Self::Sign => "entities/sign.png".into(),
            Self::Item(true) => "entities/chest.png".into(),
            Self::Item(false) => "entities/items.png".into(),
            Self::Npc => "entities/npc.png".into(),
            Self::Grid(1) => "grid-right.png".into(),
            Self::Grid(2) => "grid-down.png".into(),
            Self::Grid(3) => "grid-all.png".into(),
            Self::Grid(_) => "grid.png".into(),
            Self::Cursor => "cursor.png".into(),
            _ => "black.png".into(),
        }
    }

    pub fn graphic(layer: usize, id: u16) -> Self {
        let id = u32::from(id);
        if id == 0 {
            return Self::Empty;
        }
        Self::Resource(MAP_FILES[layer], id + 100)
    }
}

struct Library {
    bytes: Vec<u8>,
    bitmaps: BTreeMap<u32, BitmapInfo>,
}

#[derive(Clone, Copy)]
pub struct StandingNpc {
    pub art: Art,
    pub size: [i32; 2],
    pub offset: [i32; 2],
    pub mirrored: bool,
    pub opacity: f32,
}

#[derive(Default)]
struct NpcPlacement {
    x: i16,
    y: i16,
    transparent: bool,
}

pub struct Graphics {
    source: Source,
    libs: HashMap<u32, Library>,
    catalogs: Catalogs,
    npc_placement: HashMap<u32, NpcPlacement>,
}

impl Graphics {
    pub fn load(source: Source) -> Result<Self, String> {
        let selected_catalogs = source.selected_catalogs()?;
        let (libraries, catalogs, npc_placement) = thread::scope(|scope| {
            let tasks: Vec<_> = [3, 4, 5, 6, 7, 22, NPC_FILE, ITEM_FILE]
                .into_iter()
                .map(|id| {
                    let source = &source;
                    (
                        id,
                        scope.spawn(move || {
                            let bytes = source.egf(id)?;
                            let bitmaps = gfx::index(&bytes)?;
                            Ok::<_, String>(Library { bytes, bitmaps })
                        }),
                    )
                })
                .collect();
            let mut libraries = HashMap::new();
            for (id, task) in tasks {
                match task
                    .join()
                    .map_err(|_| "Graphics loader stopped unexpectedly.")?
                {
                    Ok(library) => {
                        libraries.insert(id, library);
                    }
                    Err(_) if matches!(id, NPC_FILE | ITEM_FILE) => {}
                    Err(error) => return Err(format!("gfx{id:03}.egf · {error}")),
                }
            }
            let placement = libraries
                .contains_key(&NPC_FILE)
                .then(|| scope.spawn(|| source.client_file("data/npc-placement.csv")));
            let catalogs = selected_catalogs.unwrap_or_else(|| {
                let load = |kind: Kind| {
                    source
                        .client_file(&format!("pub/{}", kind.filename()))
                        .and_then(|bytes| kind.decode(&bytes))
                };
                let npcs = scope.spawn(move || load(Kind::Npc));
                Catalogs {
                    items: load(Kind::Item),
                    npcs: npcs.join().ok().flatten(),
                }
            });
            let npc_placement = placement
                .and_then(|task| task.join().ok().flatten())
                .map(|bytes| read_placement(&bytes))
                .unwrap_or_default();
            Ok((libraries, catalogs, npc_placement))
        })?;
        Ok(Self {
            source,
            libs: libraries,
            catalogs,
            npc_placement,
        })
    }

    pub fn records<'a>(&'a self, kind: Kind, map_catalogs: &'a Catalogs) -> &'a [Entry] {
        let adjacent = self
            .source
            .local_pub_folder()
            .is_none()
            .then(|| map_catalogs.records(kind))
            .flatten();
        adjacent
            .or_else(|| self.catalogs.records(kind))
            .unwrap_or_default()
    }

    pub fn preview_frame(&self, atlas: &mut Atlas, kind: Kind, graphic: u32) -> Option<Frame> {
        let (file, first, offsets) = match kind {
            Kind::Npc => (
                NPC_FILE,
                standing_resource(graphic, 0)?.0,
                &[0, 2, 1, 3][..],
            ),
            Kind::Item => (ITEM_FILE, 101 + graphic.checked_sub(1)? * 2, &[0, 1][..]),
        };
        for &offset in offsets {
            let resource = first + offset;
            let art = Art::Resource(file, resource);
            if self.info(file, resource).is_some()
                && atlas
                    .ready
                    .get(&art)
                    .is_none_or(|frames| !frames.is_empty())
            {
                return atlas.frame(art, 0);
            }
        }
        None
    }

    pub fn standing_npc(
        &self,
        id: u16,
        spawn_time: u16,
        map_catalogs: &Catalogs,
    ) -> Option<StandingNpc> {
        let graphic = pub_catalog::entry(self.records(Kind::Npc, map_catalogs), id)?.graphic;
        let (resource, mirrored) = standing_resource(graphic, spawn_time)?;
        let info = self.info(NPC_FILE, resource)?;
        if !(1..=8192).contains(&info.width) || !(1..=8192).contains(&info.height) {
            return None;
        }
        let placement = self.npc_placement.get(&graphic);
        let x = placement.map_or(0, |p| i32::from(p.x));
        let y = placement.map_or(0, |p| i32::from(p.y));
        Some(StandingNpc {
            art: Art::Resource(NPC_FILE, resource),
            size: [info.width as i32, info.height as i32],
            offset: [if mirrored { -x } else { x }, -y],
            mirrored,
            opacity: if placement.is_some_and(|p| p.transparent) {
                0.4
            } else {
                1.
            },
        })
    }

    fn info(&self, file: u32, resource: u32) -> Option<BitmapInfo> {
        self.libs.get(&file)?.bitmaps.get(&resource).copied()
    }

    pub fn dimensions(&self, art: Art) -> [u32; 2] {
        match art {
            Art::Resource(file, resource) => {
                if let Some(info) = self.info(file, resource) {
                    return [info.width / strips(file, info.width), info.height];
                }
            }
            _ => {
                if let Some(png) = embedded_asset(&art.asset_path())
                    && let (Some(w), Some(h)) = (png.get(16..20), png.get(20..24))
                {
                    let strip = if art == Art::Cursor { 5 } else { 1 };
                    return [
                        u32::from_be_bytes(w.try_into().unwrap()) / strip,
                        u32::from_be_bytes(h.try_into().unwrap()),
                    ];
                }
            }
        }
        [64, 32]
    }

    pub fn palette(&self, layer: usize) -> Vec<(u16, Art)> {
        match layer {
            9 => (0..37).map(|id| (id, Art::Spec(id as u8))).collect(),
            _ => {
                let file = MAP_FILES[layer];
                let mut entries = if file == 3 {
                    vec![(0, Art::Empty)]
                } else {
                    Vec::new()
                };
                if let Some(lib) = self.libs.get(&file) {
                    entries.extend(lib.bitmaps.keys().filter_map(|&id| {
                        let map_id = u16::try_from(id.checked_sub(100)?).ok()?;
                        (map_id > 0).then_some((map_id, Art::Resource(file, id)))
                    }));
                }
                entries
            }
        }
    }

    fn bitmap(&self, file: u32, resource: u32) -> Option<Bitmap> {
        let library = self.libs.get(&file)?;
        gfx::decode(library.bitmaps.get(&resource)?.bytes(&library.bytes).ok()?).ok()
    }

    fn decode(&self, art: Art) -> Vec<Bitmap> {
        match art {
            Art::Resource(file, resource) => {
                self.bitmap(file, resource).map_or_else(Vec::new, |img| {
                    let count = strips(file, img.width);
                    split(img, count)
                })
            }
            _ => {
                let name = art.asset_path();
                let custom = self.source.asset(&name);
                let image = custom
                    .as_deref()
                    .or_else(|| embedded_asset(&name))
                    .and_then(|bytes| image::load_from_memory(bytes).ok())
                    .map(|img| img.into_rgba8());
                image.map_or_else(Vec::new, |img| {
                    let bitmap = Bitmap {
                        width: img.width(),
                        height: img.height(),
                        pixels: img.into_raw(),
                    };
                    split(bitmap, if art == Art::Cursor { 5 } else { 1 })
                })
            }
        }
    }
}

fn read_placement(bytes: &[u8]) -> HashMap<u32, NpcPlacement> {
    String::from_utf8_lossy(bytes)
        .lines()
        .skip(1)
        .filter_map(|row| {
            let columns: Vec<_> = row.split(',').collect();
            let [id, x, y, _, _, _, _, transparent] = columns.as_slice() else {
                return None;
            };
            Some((
                id.parse().ok()?,
                NpcPlacement {
                    x: x.parse().ok()?,
                    y: y.parse().ok()?,
                    transparent: *transparent == "1",
                },
            ))
        })
        .collect()
}

fn standing_resource(graphic: u32, spawn_time: u16) -> Option<(u32, bool)> {
    let family = 101 + graphic.checked_sub(1)? * 40;
    let facing = spawn_time.min(3);
    let rear = matches!(facing, 1 | 2);
    let mirrored = matches!(facing, 2 | 3);
    Some((family + if rear { 2 } else { 0 }, mirrored))
}

fn strips(file: u32, width: u32) -> u32 {
    if (file == 3 && width > 250) || (file == 6 && width > 120) {
        4
    } else {
        1
    }
}

fn split(img: Bitmap, count: u32) -> Vec<Bitmap> {
    if count == 1 {
        return vec![img];
    }
    let width = img.width / count;
    let bytes = width as usize * 4;
    (0..count)
        .map(|frame| {
            let start = frame as usize * bytes;
            let mut pixels = Vec::with_capacity(bytes * img.height as usize);
            for row in img.pixels.chunks_exact(img.width as usize * 4) {
                pixels.extend_from_slice(&row[start..start + bytes]);
            }
            Bitmap {
                width,
                height: img.height,
                pixels,
            }
        })
        .collect()
}

#[derive(Clone, Copy)]
pub struct Frame {
    pub texture: egui::TextureId,
    pub uv: Rect,
    pub size: [usize; 2],
    pub npc_bounds: Option<Rect>,
}

struct Page {
    texture: TextureHandle,
    x: usize,
    y: usize,
    row_height: usize,
}

const PAGE: usize = 2048;

pub struct Atlas {
    pages: Vec<Page>,
    oversized: Vec<TextureHandle>,
    ready: HashMap<Art, Vec<Frame>>,
    waiting: HashSet<Art>,
    request: mpsc::Sender<Art>,
    result: mpsc::Receiver<(Art, Vec<Bitmap>)>,
}

impl Atlas {
    pub fn new(graphics: Arc<Graphics>, ctx: &egui::Context) -> Self {
        let (request, pending) = mpsc::channel();
        let (decoded, result) = mpsc::channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            while let Ok(art) = pending.recv() {
                if decoded.send((art, graphics.decode(art))).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self {
            pages: Vec::new(),
            oversized: Vec::new(),
            ready: HashMap::new(),
            waiting: HashSet::new(),
            request,
            result,
        }
    }

    pub fn flush(&mut self, ctx: &egui::Context) {
        let start = Instant::now();
        while let Ok((art, frames)) = self.result.try_recv() {
            self.waiting.remove(&art);
            let frames = frames
                .into_iter()
                .filter_map(|frame| self.upload(ctx, art, frame))
                .collect::<Vec<_>>();
            self.ready.insert(art, frames);
            if start.elapsed() >= Duration::from_millis(4) {
                ctx.request_repaint();
                break;
            }
        }
    }

    pub fn frame(&mut self, art: Art, phase: usize) -> Option<Frame> {
        if let Some(frames) = self.ready.get(&art) {
            return (!frames.is_empty()).then(|| frames[phase % frames.len()]);
        }
        if self.waiting.insert(art) {
            self.request.send(art).ok();
        }
        None
    }

    pub fn prepare(&mut self, art: Art) -> bool {
        self.frame(art, 0);
        // A missing or undecodable resource also completes its atlas request.
        self.ready.contains_key(&art)
    }

    pub fn settled(&self) -> bool {
        self.waiting.is_empty()
    }

    pub fn animated(&self, art: Art) -> bool {
        self.ready.get(&art).is_some_and(|frames| frames.len() > 1)
    }

    fn upload(&mut self, ctx: &egui::Context, art: Art, frame: Bitmap) -> Option<Frame> {
        let size = [frame.width as usize, frame.height as usize];
        let [width, height] = size;
        if width == 0 || height == 0 || width > 8192 || height > 8192 {
            return None;
        }
        let npc_bounds = if matches!(art, Art::Resource(NPC_FILE, _)) {
            Some(visible_bounds(&frame)?)
        } else {
            None
        };
        let image = ColorImage::from_rgba_unmultiplied(size, &frame.pixels);
        if width > PAGE || height > PAGE {
            let handle = ctx.load_texture("Large map texture", image, TextureOptions::NEAREST);
            let texture = handle.id();
            self.oversized.push(handle);
            return Some(Frame {
                texture,
                uv: Rect::from_min_size(pos2(0.0, 0.0), vec2(1.0, 1.0)),
                size,
                npc_bounds,
            });
        }
        if let Some(page) = self.pages.last_mut()
            && page.x + width > PAGE
        {
            page.x = 0;
            page.y += page.row_height;
            page.row_height = 0;
        }
        if self.pages.last().is_none_or(|page| page.y + height > PAGE) {
            let blank = ColorImage::filled([PAGE, PAGE], Color32::TRANSPARENT);
            let texture = ctx.load_texture("Map texture atlas", blank, TextureOptions::NEAREST);
            self.pages.push(Page {
                texture,
                x: 0,
                y: 0,
                row_height: 0,
            });
        }
        let page = self.pages.last_mut()?;
        let [x, y] = [page.x, page.y];
        page.texture
            .set_partial([x, y], image, TextureOptions::NEAREST);
        page.x += width;
        page.row_height = page.row_height.max(height);
        let uv = Rect::from_min_max(
            pos2(x as f32 / PAGE as f32, y as f32 / PAGE as f32),
            pos2(
                (x + width) as f32 / PAGE as f32,
                (y + height) as f32 / PAGE as f32,
            ),
        );
        Some(Frame {
            texture: page.texture.id(),
            uv,
            size,
            npc_bounds,
        })
    }
}

fn visible_bounds(bitmap: &Bitmap) -> Option<Rect> {
    let width = bitmap.width as usize;
    let mut min = pos2(bitmap.width as f32, bitmap.height as f32);
    let mut max = pos2(0., 0.);
    for (index, pixel) in bitmap.pixels.as_chunks::<4>().0.iter().enumerate() {
        if pixel[3] != 0 {
            let p = pos2((index % width) as f32, (index / width) as f32);
            min = min.min(p);
            max = max.max(p + vec2(1., 1.));
        }
    }
    (min.x < max.x && min.y < max.y).then(|| Rect::from_min_max(min, max))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_pub_overrides_map_catalog_only_in_local_mode() {
        let source = serde_json::from_str::<Source>(
            r#"{"directory":"gfx","custom_assets":null,"connected":false,"url":""}"#,
        )
        .unwrap();
        assert!(source.pub_directory.is_none());
        let bitmap = BitmapInfo {
            start: 0,
            size: 0,
            width: 30,
            height: 60,
        };
        let mut graphics = Graphics {
            source,
            libs: HashMap::from([(
                NPC_FILE,
                Library {
                    bytes: Vec::new(),
                    bitmaps: BTreeMap::from([(101, bitmap), (141, bitmap)]),
                },
            )]),
            catalogs: Catalogs {
                npcs: Some(vec![Entry {
                    id: 1,
                    name: "Rat".into(),
                    graphic: 2,
                    door_code: None,
                }]),
                items: None,
            },
            npc_placement: HashMap::new(),
        };
        let map_catalog = Catalogs {
            npcs: Some(vec![Entry {
                id: 1,
                name: "Crow".into(),
                graphic: 1,
                door_code: None,
            }]),
            items: None,
        };
        assert_eq!(
            graphics.standing_npc(1, 0, &map_catalog).unwrap().art,
            Art::Resource(NPC_FILE, 101)
        );
        graphics.source.pub_directory = Some(PathBuf::from("pub"));
        assert_eq!(
            graphics.standing_npc(1, 0, &map_catalog).unwrap().art,
            Art::Resource(NPC_FILE, 141)
        );
        let stored = serde_json::to_string(&graphics.source).unwrap();
        assert_eq!(
            serde_json::from_str::<Source>(&stored).unwrap(),
            graphics.source
        );
        graphics.source.connected = true;
        assert_eq!(
            graphics.standing_npc(1, 0, &map_catalog).unwrap().art,
            Art::Resource(NPC_FILE, 101)
        );
    }

    #[test]
    fn standing_frames_use_two_facings_with_right_and_up_mirrored() {
        let facings = [
            (661, false),
            (663, false),
            (663, true),
            (661, true),
            (661, true),
        ];
        for (time, frame) in facings.into_iter().enumerate() {
            assert_eq!(standing_resource(15, time as u16), Some(frame));
        }
        assert_eq!(standing_resource(0, 0), None);
    }
}
