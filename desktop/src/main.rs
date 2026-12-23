#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod benchmark;
mod document;
mod entity_dialog;
mod form;
mod graphics;
mod map_form;
mod pub_catalog;
mod pub_picker;
mod ripple;
mod scene;
mod theme;

use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use document::{Document, Entities};
use eframe::egui::{
    self, Color32, FontFamily, Id, Key, KeyboardShortcut, Modifiers, RichText, Sense, Vec2, pos2,
    vec2,
};
use eomap_rust::{edit, emf::Map};
use graphics::{Art, Atlas, Graphics, Source};
use ripple::NewMapGrid;
use scene::{Opening, PaintOptions, Scene, View};

const LAYERS: [(&str, char); 10] = [
    ("Ground", '\u{ebd2}'),
    ("Objects", '\u{eb29}'),
    ("Overlay 1", '\u{ebd3}'),
    ("Down Wall", '\0'),
    ("Right Wall", '\0'),
    ("Roof", '\u{eaf4}'),
    ("Top", '\u{eab7}'),
    ("Shadow", '\u{ebaa}'),
    ("Overlay 2", '\u{ebd4}'),
    ("Special", '\u{ebcf}'),
];

const PALETTE_ORDER: [usize; LAYERS.len()] = [0, 1, 3, 4, 6, 5, 2, 8, 7, 9];
const NEW_WINDOW: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::N);
const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(120);
const SAMPLE_PULSE: Duration = Duration::from_millis(180);

#[derive(Copy, Clone, Default, PartialEq, Eq)]
enum Tool {
    #[default]
    Draw,
    Erase,
    Eyedropper,
    Move,
    Zoom,
    Fill,
    Entities,
}

#[derive(Clone, Copy)]
enum PaletteEdge {
    Left,
    Right,
    Top,
    Bottom,
}

impl PaletteEdge {
    fn position(self, canvas: egui::Rect, palette: egui::Rect) -> egui::Pos2 {
        let inset = 8.;
        let left = canvas.left() + inset;
        let right = (canvas.right() - inset - palette.width()).max(left);
        // Leave the toolbar above the palette's title bar.
        let bottom = (canvas.bottom() - inset - palette.height()).max(canvas.top());
        let top = (canvas.top() + 68.).min(bottom);
        let x = palette.left().clamp(left, right);
        let y = palette.top().clamp(canvas.top(), bottom);
        match self {
            Self::Left => pos2(left, y),
            Self::Right => pos2(right, y),
            Self::Top => pos2(x, top),
            Self::Bottom => pos2(x, bottom),
        }
    }
}

#[derive(Clone, Copy)]
enum DrawAxis {
    X,
    Y,
}

const TOOLS: [(Tool, &str, char, Key); 7] = [
    (Tool::Draw, "Draw", '\u{ea73}', Key::D),
    (Tool::Erase, "Erase", '\u{ea81}', Key::R),
    (Tool::Eyedropper, "Eyedropper", '\0', Key::I),
    (Tool::Move, "Move", '\u{eb22}', Key::M),
    (Tool::Zoom, "Zoom", '\u{ea6d}', Key::Z),
    (Tool::Fill, "Fill", '\u{eb2a}', Key::F),
    (Tool::Entities, "Entity tool", '\u{eb59}', Key::E),
];

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Preferences {
    graphics: Source,
    recent: Vec<PathBuf>,
}

#[derive(Clone)]
enum FileAction {
    Open,
    Recent(PathBuf),
    FollowWarp(eomap_rust::emf::Warp),
    New,
    Quit,
}

enum Dialog {
    Settings {
        source: Source,
        pub_error: Option<String>,
    },
    Map {
        map: Box<Map>,
        numbers: map_form::Numbers,
        creating: bool,
    },
    Entities {
        point: (u8, u8),
        editor: Option<entity_dialog::EntityEditor>,
    },
    ReplaceLegacySigns {
        point: (u8, u8),
        value: Entities,
        reopen_entities: bool,
    },
    RemoveOccupiedChests {
        indices: Vec<usize>,
        replacement: Option<u16>,
    },
    Dirty(FileAction),
    About,
    Shortcuts,
}

#[derive(Default)]
struct Options {
    graphics: Option<PathBuf>,
    map: Option<PathBuf>,
    screenshot: Option<PathBuf>,
    center: Option<(i32, i32)>,
    benchmark: bool,
}

impl Options {
    fn read() -> Self {
        let mut result = Self::default();
        let mut args = env::args_os().skip(1);
        while let Some(value) = args.next() {
            match value.to_str() {
                Some("--gfx") => result.graphics = args.next().map(PathBuf::from),
                Some("--benchmark") => result.benchmark = true,
                Some("--screenshot") => result.screenshot = args.next().map(PathBuf::from),
                Some("--center") => {
                    result.center = args
                        .next()
                        .as_deref()
                        .and_then(|value| value.to_str())
                        .and_then(|value| {
                            let (x, y) = value.split_once(',')?;
                            Some((x.parse().ok()?, y.parse().ok()?))
                        });
                }
                _ => result.map = Some(PathBuf::from(value)),
            }
        }
        result
    }
}

struct Desktop {
    preferences: Preferences,
    doc: Option<Document>,
    graphics: Option<Arc<Graphics>>,
    map_catalogs: pub_catalog::Catalogs,
    pending: Option<mpsc::Receiver<Result<Graphics, String>>>,
    atlas: Option<Atlas>,
    scene: Option<Scene>,
    opening: Option<Opening>,
    new_map_grid: Option<NewMapGrid>,
    view: View,
    tool: Tool,
    palette_entries: Vec<(u16, Art)>,
    selected_layer: usize,
    selection: [Option<u16>; LAYERS.len()],
    visible: [bool; 12],
    palette_open: bool,
    palette_edge: Option<PaletteEdge>,
    palette_scroll: [f32; LAYERS.len()],
    eyedropper_icon: egui::TextureHandle,
    wall_icons: [egui::TextureHandle; 2],
    copied: Option<Entities>,
    entity_menu_tile: Option<(u8, u8)>,
    dialog: Option<Dialog>,
    modified_click: Option<ModifiedClick>,
    palette_reveal: Option<(usize, u16)>,
    sample_pulse: Option<Instant>,
    dragging: Option<(i32, i32)>,
    stroke_axis: Option<DrawAxis>,
    cursor: Option<(i32, i32)>,
    animation_time: Instant,
    autosave_at: Instant,
    status: String,
    error: Option<String>,
    allow_quit: bool,
    screenshot: Option<PathBuf>,
    screenshot_requested: bool,
    benchmark: Option<benchmark::Benchmark>,
}

enum ModifiedClick {
    Sample,
    FollowWarp,
}

fn main() -> eframe::Result {
    let opts = Options::read();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/crescent-moon.png"))
        .expect("bundled map editor icon");
    eframe::run_native(
        "EoMap-R",
        eframe::NativeOptions {
            renderer: eframe::Renderer::Wgpu,
            viewport: egui::ViewportBuilder::default()
                .with_icon(icon)
                .with_app_id("info.vexx.eomap-r")
                .with_inner_size([1280.0, 900.0])
                .with_min_inner_size([600.0, 420.0]),
            ..Default::default()
        },
        Box::new(move |cc| Ok(Box::new(Desktop::new(cc, opts)))),
    )
}

impl Desktop {
    fn new(cc: &eframe::CreationContext<'_>, options: Options) -> Self {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "codicons".into(),
            egui::FontData::from_static(include_bytes!("../assets/codicon.ttf")).into(),
        );
        fonts
            .families
            .insert(FontFamily::Name("codicons".into()), vec!["codicons".into()]);
        cc.egui_ctx.set_fonts(fonts);
        theme::install(&cc.egui_ctx);
        let mut preferences = load_preferences();
        if let Some(path) = options.graphics {
            preferences.graphics.directory = Some(path);
            preferences.graphics.connected = false;
        }
        let eyedropper_icon = load_icon(
            &cc.egui_ctx,
            "Adobe Spectrum sampler",
            include_bytes!("../assets/eyedropper.png"),
        );
        let wall_icons = [
            load_icon(
                &cc.egui_ctx,
                "Codicon down wall",
                include_bytes!("../assets/wall-left.png"),
            ),
            load_icon(
                &cc.egui_ctx,
                "Codicon right wall",
                include_bytes!("../assets/wall-right.png"),
            ),
        ];
        let mut result = Self {
            preferences,
            doc: None,
            graphics: None,
            map_catalogs: pub_catalog::Catalogs::default(),
            pending: None,
            atlas: None,
            scene: None,
            opening: None,
            new_map_grid: None,
            view: View::default(),
            tool: Tool::Draw,
            palette_entries: Vec::new(),
            selected_layer: 0,
            selection: [None; LAYERS.len()],
            visible: [
                true, true, true, true, true, true, true, true, true, false, true, false,
            ],
            palette_open: true,
            palette_edge: None,
            palette_scroll: [0.; LAYERS.len()],
            eyedropper_icon,
            wall_icons,
            copied: None,
            entity_menu_tile: None,
            dialog: None,
            modified_click: None,
            palette_reveal: None,
            sample_pulse: None,
            dragging: None,
            stroke_axis: None,
            cursor: None,
            animation_time: Instant::now(),
            autosave_at: Instant::now() + AUTOSAVE_INTERVAL,
            status: String::new(),
            error: None,
            allow_quit: false,
            screenshot: options.screenshot,
            screenshot_requested: false,
            benchmark: options.benchmark.then(|| {
                let adapter = cc
                    .wgpu_render_state
                    .as_ref()
                    .map(|state| state.adapter.get_info().name)
                    .unwrap_or_else(|| "unknown adapter".into());
                benchmark::Benchmark::new(adapter)
            }),
        };
        result.selection[0] = Some(0);
        if let Some(path) = options.map {
            result.open_path(path);
            if let Some((x, y)) = options.center {
                let (px, py) = eomap_rust::render::origin(x, y);
                result.view.center = vec2(px as f32 + 32., py as f32 + 16.);
            }
        }
        if result.preferences.graphics.connected || result.preferences.graphics.directory.is_some()
        {
            result.load_graphics(&cc.egui_ctx);
        }
        result
    }

    fn layer_mask(&self) -> u32 {
        let mut mask = 0;
        for i in 0..16 {
            let flag = match i {
                10 => 9,
                11..=14 => 10,
                15 => 11,
                _ => i,
            };
            let automatic_grid = i == 15
                && self
                    .new_map_grid
                    .as_ref()
                    .is_some_and(NewMapGrid::awaiting_tile);
            if !automatic_grid && (self.visible[flag] || (i <= 10 && self.selected_layer == flag)) {
                mask |= 1 << i;
            }
        }
        mask
    }

    fn load_graphics(&mut self, ctx: &egui::Context) {
        let source = self.preferences.graphics.clone();
        let ctx = ctx.clone();
        let (send, recv) = mpsc::channel();
        self.pending = Some(recv);
        self.status = "Loading graphics…".into();
        std::thread::spawn(move || {
            send.send(Graphics::load(source)).ok();
            ctx.request_repaint();
        });
    }

    fn check_graphics(&mut self, ctx: &egui::Context) {
        let Some(result) = self
            .pending
            .as_ref()
            .and_then(|pending| pending.try_recv().ok())
        else {
            return;
        };
        self.pending = None;
        match result {
            Ok(graphics) => {
                let graphics = Arc::new(graphics);
                self.atlas = Some(Atlas::new(graphics.clone(), ctx));
                self.graphics = Some(graphics);
                self.select_layer(self.selected_layer);
                self.rebuild_scene();
                self.status = "Graphics ready".into();
            }
            Err(error) => {
                self.status.clear();
                self.error = Some(error);
            }
        }
    }

    fn select_layer(&mut self, layer: usize) {
        self.selected_layer = layer;
        if let Some(graphics) = &self.graphics {
            self.palette_entries = graphics.palette(layer);
        }
    }

    fn rebuild_scene(&mut self) {
        self.scene = self
            .doc
            .as_ref()
            .zip(self.graphics.as_ref())
            .map(|(doc, graphics)| {
                Scene::new(&doc.map, graphics, &self.map_catalogs, self.visible[11])
            });
    }

    fn refresh(&mut self, index: usize) {
        if let (Some(scene), Some(doc), Some(graphics)) =
            (&mut self.scene, &self.doc, &self.graphics)
        {
            scene.refresh_tile(&doc.map, graphics, index);
        }
    }

    fn open_path(&mut self, path: PathBuf) {
        self.open_path_at(path, None);
    }

    fn open_path_at(&mut self, path: PathBuf, destination: Option<(u8, u8)>) {
        match Document::read(path.clone()) {
            Ok(doc) => {
                self.view.show_map((doc.map.width, doc.map.height));
                let arrival = destination.map(|(x, y)| {
                    (
                        i32::from(x).min(i32::from(doc.map.width) - 1),
                        i32::from(y).min(i32::from(doc.map.height) - 1),
                    )
                });
                if let Some((x, y)) = arrival {
                    let (x, y) = eomap_rust::render::origin(x, y);
                    self.view.center = vec2(x as f32 + 32., y as f32 + 16.);
                }
                self.map_catalogs = pub_catalog::Catalogs::near_map(&path);
                self.doc = Some(doc);
                self.autosave_at = Instant::now() + AUTOSAVE_INTERVAL;
                self.opening = self.benchmark.is_none().then(|| Opening::new(arrival));
                self.new_map_grid = None;
                self.rebuild_scene();
                self.remember(path);
                self.status = "Map opened".into();
            }
            Err(error) => self.error = Some(format!("{} · {error}", path.display())),
        }
    }

    fn remember(&mut self, path: PathBuf) {
        self.preferences.recent.retain(|existing| existing != &path);
        self.preferences.recent.insert(0, path);
        self.preferences.recent.truncate(10);
        store_preferences(&self.preferences);
    }

    fn request(&mut self, action: FileAction, ctx: &egui::Context) {
        if self.doc.as_ref().is_some_and(Document::dirty) {
            self.dialog = Some(Dialog::Dirty(action));
        } else {
            self.perform(action, ctx);
        }
    }

    fn perform(&mut self, action: FileAction, ctx: &egui::Context) {
        match action {
            FileAction::Open => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Endless Map File", &["emf"])
                    .pick_file()
                {
                    self.open_path(path);
                }
            }
            FileAction::Recent(path) => self.open_path(path),
            FileAction::FollowWarp(warp) => {
                let name = format!("{:05}.emf", warp.map);
                let current = self.doc.as_ref().and_then(|doc| doc.path.as_deref());
                let path = if let Some(parent) = current.and_then(Path::parent) {
                    Some(parent.join(&name))
                } else {
                    self.preferences
                        .recent
                        .iter()
                        .filter_map(|path| path.parent())
                        .map(|parent| parent.join(&name))
                        .find(|path| path.is_file())
                };
                if let Some(path) = path {
                    self.open_path_at(path, Some((warp.x, warp.y)));
                } else {
                    self.error = Some(format!(
                        "Could not find {name}. Open the destination map from its folder."
                    ));
                }
            }
            FileAction::New => {
                let map = Map::blank(16, 16, String::new()).expect("valid default map dimensions");
                self.dialog = Some(Dialog::Map {
                    numbers: map_form::numbers(&map),
                    map: Box::new(map),
                    creating: true,
                });
            }
            FileAction::Quit => {
                self.allow_quit = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn new_window(&mut self) {
        let child = (|| {
            let mut command = if let Some(app_dir) = env::var_os("APPDIR")
                && cfg!(target_os = "linux")
                && env::var_os("APPIMAGE").is_some()
            {
                let mut launcher =
                    std::process::Command::new(PathBuf::from(app_dir).join("AppRun"));
                launcher.env("EOMAP_APPIMAGE_NEW_WINDOW", "1");
                launcher
            } else {
                std::process::Command::new(env::current_exe()?)
            };
            let graphics = &self.preferences.graphics;
            if !graphics.connected
                && let Some(path) = &graphics.directory
            {
                command.arg("--gfx").arg(path);
            }
            command.spawn()
        })();
        match child {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
            }
            Err(error) => self.error = Some(format!("Could not open a new window. {error}")),
        }
    }

    fn save(&mut self, save_as: bool) -> bool {
        let Some(doc) = self.doc.as_mut() else {
            return false;
        };
        let path = doc.path.clone().filter(|_| !save_as).or_else(|| {
            rfd::FileDialog::new()
                .add_filter("Endless Map File", &["emf"])
                .set_file_name("map.emf")
                .save_file()
        });
        let Some(path) = path else { return false };
        match doc.save(path.clone()) {
            Ok(()) => {
                self.remember(path);
                self.autosave_at = Instant::now() + AUTOSAVE_INTERVAL;
                self.status = "Saved to disk".into();
                true
            }
            Err(error) => {
                self.error = Some(error);
                false
            }
        }
    }

    fn autosave(&mut self, ctx: &egui::Context, now: Instant) {
        let Some(doc) = &mut self.doc else {
            return;
        };
        if doc.path.is_none() || !doc.dirty() {
            return;
        }
        if now < self.autosave_at {
            ctx.request_repaint_after(self.autosave_at - now);
        } else if self.dialog.is_none()
            && self.error.is_none()
            && !ctx.input(|input| input.pointer.any_down())
        {
            self.autosave_at = now + AUTOSAVE_INTERVAL;
            self.status = match doc.autosave() {
                Ok(()) => "Autosaved".into(),
                Err(error) => format!("Autosave failed. {error}"),
            };
            ctx.request_repaint();
        }
    }

    fn undo(&mut self) {
        if self.doc.as_mut().is_some_and(Document::undo) {
            self.rebuild_scene();
        }
    }
    fn redo(&mut self) {
        if self.doc.as_mut().is_some_and(Document::redo) {
            self.rebuild_scene();
        }
    }

    fn properties(&mut self) {
        if let Some(doc) = &self.doc {
            self.dialog = Some(Dialog::Map {
                numbers: map_form::numbers(&doc.map),
                map: Box::new(doc.map.clone()),
                creating: false,
            });
        }
    }

    fn open_settings(&mut self) {
        self.dialog = Some(Dialog::Settings {
            source: self.preferences.graphics.clone(),
            pub_error: None,
        });
    }

    fn apply_map_form(&mut self, mut map: Map, width: u16, height: u16, creating: bool) {
        if (map.width, map.height) != (width, height)
            && let Err(error) = edit::resize(&mut map, width, height)
        {
            self.error = Some(error.to_string());
            return;
        }
        if creating {
            let center = ripple::center((map.width, map.height));
            self.map_catalogs = pub_catalog::Catalogs::default();
            self.doc = Some(Document::new(None, map));
            self.autosave_at = Instant::now() + AUTOSAVE_INTERVAL;
            self.view.show_map((width, height));
            self.opening = None;
            self.new_map_grid = Some(NewMapGrid::new(center, Instant::now()));
            self.status = "New map".into();
        } else if let Some(doc) = &mut self.doc {
            doc.update_map(map);
        }
        self.rebuild_scene();
    }

    fn toolbar(&mut self, ctx: &egui::Context, rect: egui::Rect) {
        egui::Area::new(Id::new("editor-tools"))
            .fixed_pos(rect.left_top() + vec2(18., 12.))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                theme::toolbar(ui).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.;
                        ui.spacing_mut().interact_size = vec2(38., 38.);
                        egui::containers::menu::MenuButton::from_button(icon_button(
                            '\u{eb94}', false,
                        ))
                        .config(
                            egui::containers::menu::MenuConfig::new()
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside),
                        )
                        .ui(ui, |ui| self.menu(ui, ctx))
                        .0
                        .on_hover_text("Application menu");
                        for (tool, label, glyph, key) in TOOLS {
                            let active = self.tool == tool;
                            let button = if tool == Tool::Eyedropper {
                                let image =
                                    egui::Image::new((self.eyedropper_icon.id(), vec2(20., 20.)))
                                        .tint(if active { theme::TEXT } else { theme::ACCENT });
                                toolbar_button(egui::Button::new(image), active)
                            } else {
                                icon_button(glyph, active)
                            };
                            if ui
                                .add(button)
                                .on_hover_text(format!("{label} ({key:?})"))
                                .clicked()
                            {
                                self.tool = tool;
                            }
                        }
                    })
                });
            });
        egui::Area::new(Id::new("editor-history"))
            .anchor(egui::Align2::RIGHT_TOP, vec2(-18., 12.))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                theme::toolbar(ui).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.;
                        if ui
                            .add_enabled(
                                self.doc.as_ref().is_some_and(Document::can_undo),
                                icon_button('\u{eae2}', false),
                            )
                            .on_hover_text("Undo (Ctrl/Cmd + Z)")
                            .clicked()
                        {
                            self.undo();
                        }
                        if ui
                            .add_enabled(
                                self.doc.as_ref().is_some_and(Document::can_redo),
                                icon_button('\u{ebb0}', false),
                            )
                            .on_hover_text("Redo (Ctrl/Cmd + Shift + Z)")
                            .clicked()
                        {
                            self.redo();
                        }
                    })
                });
            });
    }

    fn menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let loaded = self.doc.is_some();
        ui.menu_button("File", |ui| {
            if ui.button("New map…").clicked() {
                self.request(FileAction::New, ctx);
                ui.close();
            }
            if ui.button("Open…").clicked() {
                self.request(FileAction::Open, ctx);
                ui.close();
            }
            ui.menu_button("Open recent", |ui| {
                for path in self.preferences.recent.clone() {
                    let label = path.file_name().unwrap_or_default().to_string_lossy();
                    if ui
                        .button(label)
                        .on_hover_text(path.display().to_string())
                        .clicked()
                    {
                        self.request(FileAction::Recent(path), ctx);
                        ui.close();
                    }
                }
                if ui.button("Clear recent files").clicked() {
                    self.preferences.recent.clear();
                    store_preferences(&self.preferences);
                    ui.close();
                }
            });
            if ui.add_enabled(loaded, egui::Button::new("Save")).clicked() {
                self.save(false);
                ui.close();
            }
            if ui
                .add_enabled(loaded, egui::Button::new("Save As…"))
                .clicked()
            {
                self.save(true);
                ui.close();
            }
            if ui.button("New Window").clicked() {
                egui::Popup::close_all(ctx);
                self.new_window();
            }
            ui.separator();
            if ui.button("Reload graphics").clicked() {
                self.load_graphics(ctx);
                ui.close();
            }
            if ui.button("Quit").clicked() {
                self.request(FileAction::Quit, ctx);
                ui.close();
            }
        });
        ui.menu_button("Edit", |ui| {
            if ui
                .add_enabled(
                    self.doc.as_ref().is_some_and(Document::can_undo),
                    egui::Button::new("Undo"),
                )
                .clicked()
            {
                self.undo();
                ui.close();
            }
            if ui
                .add_enabled(
                    self.doc.as_ref().is_some_and(Document::can_redo),
                    egui::Button::new("Redo"),
                )
                .clicked()
            {
                self.redo();
                ui.close();
            }
            if ui
                .add_enabled(loaded, egui::Button::new("Map properties…"))
                .clicked()
            {
                self.properties();
                ui.close();
            }
            if ui.button("Settings…").clicked() {
                self.open_settings();
                ui.close();
            }
        });
        ui.menu_button("View", |ui| {
            ui.checkbox(&mut self.palette_open, "Palette");
            for layer in PALETTE_ORDER {
                ui.checkbox(&mut self.visible[layer], LAYERS[layer].0);
            }
            ui.checkbox(&mut self.visible[10], "Entity markers");
            if ui.checkbox(&mut self.visible[11], "Grid").changed() {
                self.rebuild_scene();
            }
            // Leave room for the same checkmark column on rows without a checkbox.
            let check_space = ui.spacing().icon_width - ui.spacing().button_padding.x;
            let view_action = |label: &'static str| {
                egui::Button::new((
                    egui::Atom::custom(Id::new(label), vec2(check_space, 0.)),
                    label,
                ))
            };
            if ui.add(view_action("Reset zoom")).clicked() {
                self.view.zoom = 1.;
                ui.close();
            }
            if ui.add(view_action("Full screen")).clicked() {
                let active = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!active));
                ui.close();
            }
        });
        ui.menu_button("Help", |ui| {
            if ui.button("Keyboard Shortcuts").clicked() {
                self.dialog = Some(Dialog::Shortcuts);
                ui.close();
            }
            if ui.button("About EoMap-R").clicked() {
                self.dialog = Some(Dialog::About);
                ui.close();
            }
        });
    }

    fn palette(&mut self, ctx: &egui::Context, rect: egui::Rect) {
        if !self.palette_open {
            return;
        }
        let phase = self.animation_time.elapsed().as_millis() as usize / 600;
        let mut layer = self.selected_layer;
        let mut open = self.palette_open;
        let mut selected = self.selection[layer];
        const PALETTE_WIDTH: f32 = 430.;
        const PALETTE_MIN_WIDTH: f32 = 305.;
        const PREVIEW_SIZE: Vec2 = egui::vec2(66., 54.);
        let height = ctx.content_rect().height() * 0.60;
        let title_height = ctx.style().spacing.interact_size.y + 3.;
        let palette_frame = egui::Frame::window(&ctx.style()).inner_margin(egui::Margin::ZERO);
        let palette_id = Id::new("map-palette");
        let mut window = egui::Window::new(RichText::new("Palette").color(theme::ACCENT).strong())
            .id(palette_id);
        if let Some(edge) = self.palette_edge {
            if let Some(previous) = ctx.memory(|memory| memory.area_rect(palette_id)) {
                window = window.current_pos(edge.position(rect, previous));
                self.palette_edge = None;
            } else {
                ctx.request_repaint();
            }
        }
        window
            .frame(palette_frame)
            .collapsible(false)
            .constrain_to(rect)
            .default_pos(pos2(
                (rect.right() - PALETTE_WIDTH - 16.).max(rect.left()),
                rect.center().y - height / 2.,
            ))
            .default_size(vec2(PALETTE_WIDTH, height - title_height))
            .min_size(vec2(PALETTE_MIN_WIDTH, 120.))
            .max_size(rect.size() - vec2(20., 20.))
            .open(&mut open)
            .show(ctx, |ui| {
                theme::layer_strip().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let spacing = 3.;
                    let count = LAYERS.len() as f32;
                    let gap_width = (count - 1.) * spacing;
                    let button_width = ((ui.available_width() - gap_width) / count).min(33.);
                    let inset =
                        ((ui.available_width() - count * button_width - gap_width) / 2.).max(0.);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = spacing;
                        ui.spacing_mut().button_padding.x = 3.;
                        ui.add_space(inset);
                        for index in PALETTE_ORDER {
                            let (label, glyph) = LAYERS[index];
                            let active = index == self.selected_layer;
                            let tint = if active { theme::ACCENT } else { theme::DIM };
                            let button = if matches!(index, 3 | 4) {
                                let size = (button_width - 6.).min(21.);
                                let image = egui::Image::new((
                                    self.wall_icons[index - 3].id(),
                                    Vec2::splat(size),
                                ))
                                .tint(tint);
                                egui::Button::new(image)
                            } else {
                                egui::Button::new(icon(glyph, tint, 17.))
                            };
                            let button = if active {
                                theme::highlight_button(button)
                            } else {
                                button.frame_when_inactive(false)
                            };
                            if ui
                                .add_sized(vec2(button_width, 30.), button)
                                .on_hover_text(label)
                                .clicked()
                            {
                                layer = index;
                            }
                        }
                    });
                });
                if let Some(atlas) = &mut self.atlas {
                    theme::palette_scrollbar(ui);
                    let scroll = ui.spacing().scroll;
                    let spacing = 2.;
                    let columns =
                        ((ui.available_width() - scroll.bar_width - scroll.bar_inner_margin - 6.)
                            / (PREVIEW_SIZE.x + spacing))
                            .floor()
                            .max(1.) as usize;
                    let entries = &self.palette_entries;
                    let tab = palette_scroll_tab(self.selected_layer);
                    let offset = if let Some((layer, id)) = self.palette_reveal
                        && layer == self.selected_layer
                    {
                        self.palette_reveal = None;
                        entries.iter().position(|&(entry, _)| entry == id).map_or(
                            self.palette_scroll[tab],
                            |index| {
                                (index / columns) as f32
                                    * (PREVIEW_SIZE.y + ui.spacing().item_spacing.y)
                            },
                        )
                    } else {
                        self.palette_scroll[tab]
                    };
                    let output = palette_scroll_area(ui, tab, offset).show_rows(
                        ui,
                        PREVIEW_SIZE.y,
                        entries.len().div_ceil(columns),
                        |ui, rows| {
                            for row in rows {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = spacing;
                                    ui.add_space(4.);
                                    for &(id, art) in
                                        entries.iter().skip(row * columns).take(columns)
                                    {
                                        let (rect, response) =
                                            ui.allocate_exact_size(PREVIEW_SIZE, Sense::click());
                                        theme::tile_slot(
                                            ui.painter(),
                                            rect,
                                            Some(id) == selected,
                                            response.hovered(),
                                        );
                                        if let Some(frame) = atlas.frame(art, phase) {
                                            let size =
                                                vec2(frame.size[0] as f32, frame.size[1] as f32);
                                            let scale = ((PREVIEW_SIZE.x - 2.) / size.x)
                                                .min((PREVIEW_SIZE.y - 2.) / size.y)
                                                .min(1.);
                                            ui.painter().image(
                                                frame.texture,
                                                egui::Rect::from_center_size(
                                                    rect.center(),
                                                    size * scale,
                                                ),
                                                frame.uv,
                                                Color32::WHITE,
                                            );
                                        }
                                        if response
                                            .on_hover_text(format!(
                                                "{} graphic {id}",
                                                LAYERS[self.selected_layer].0
                                            ))
                                            .clicked()
                                        {
                                            selected = Some(id);
                                        }
                                    }
                                });
                            }
                        },
                    );
                    self.palette_scroll[tab] = output.state.offset.y;
                } else {
                    ui.add_space(8.);
                    ui.horizontal(|ui| {
                        ui.add_space(8.);
                        ui.label("Open Settings to load map graphics.");
                    });
                }
            });
        self.palette_open = open;
        self.selection[self.selected_layer] = selected;
        if layer != self.selected_layer {
            self.select_layer(layer);
        }
    }

    fn keyboard(&mut self, ctx: &egui::Context) {
        if self.dialog.is_some() {
            return;
        }
        let shortcut_pressed = |shortcut: KeyboardShortcut| {
            ctx.input(|input| {
                input.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key { key, modifiers, pressed: true, repeat: false, .. }
                            if *key == shortcut.logical_key
                                && modifiers.matches_exact(shortcut.modifiers)
                    )
                })
            })
        };
        if shortcut_pressed(NEW_WINDOW) {
            egui::Popup::close_all(ctx);
            self.new_window();
            return;
        }
        if !egui::Popup::is_any_open(ctx) {
            let (tab, toggle) = ctx.input_mut(|input| {
                let mut tab = false;
                let mut toggle = false;
                input.events.retain(|event| {
                    if let egui::Event::Key {
                        key: Key::Tab,
                        pressed: true,
                        repeat,
                        modifiers: egui::Modifiers::NONE,
                        ..
                    } = event
                    {
                        tab = true;
                        toggle |= !repeat;
                        false
                    } else {
                        true
                    }
                });
                (tab, toggle)
            });
            if tab {
                ctx.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
                if toggle {
                    self.palette_open = !self.palette_open;
                }
            }
        }
        if ctx.wants_keyboard_input() {
            return;
        }
        for (key, edge) in [
            (Key::ArrowLeft, PaletteEdge::Left),
            (Key::ArrowRight, PaletteEdge::Right),
            (Key::ArrowUp, PaletteEdge::Top),
            (Key::ArrowDown, PaletteEdge::Bottom),
        ] {
            if shortcut_pressed(KeyboardShortcut::new(Modifiers::CTRL, key)) {
                self.palette_edge = Some(edge);
                return;
            }
        }
        let input = |key| ctx.input(|i| i.key_pressed(key));
        if ctx.input(|i| i.modifiers.command) {
            match () {
                _ if input(Key::O) => self.request(FileAction::Open, ctx),
                _ if shortcut_pressed(KeyboardShortcut::new(Modifiers::COMMAND, Key::N)) => {
                    self.request(FileAction::New, ctx);
                }
                _ if input(Key::P) => self.properties(),
                _ if input(Key::Comma) => self.open_settings(),
                _ if input(Key::E) => self.visible[10] = !self.visible[10],
                _ if input(Key::G) => {
                    self.visible[11] = !self.visible[11];
                    self.rebuild_scene();
                }
                _ if input(Key::R) => self.load_graphics(ctx),
                _ if input(Key::S) => {
                    self.save(ctx.input(|i| i.modifiers.shift));
                }
                _ if input(Key::Z) && ctx.input(|i| i.modifiers.shift) || input(Key::Y) => {
                    self.redo()
                }
                _ if input(Key::Z) => self.undo(),
                _ if input(Key::C) => self.copy_at_cursor(),
                _ if input(Key::V) => self.paste_at_cursor(),
                _ => {
                    let layer_keys = [
                        Key::Num1,
                        Key::Num2,
                        Key::Num3,
                        Key::Num4,
                        Key::Num5,
                        Key::Num6,
                        Key::Num7,
                        Key::Num8,
                        Key::Num9,
                        Key::Num0,
                    ];
                    if let Some(layer) = layer_keys.into_iter().position(input) {
                        self.visible[layer] = !self.visible[layer];
                    }
                }
            }
        } else {
            for (tool, _, _, key) in TOOLS {
                if input(key) {
                    self.tool = tool;
                }
            }
            let (delta, fullscreen) = ctx.input(|i| {
                let arrow = |key| f32::from(i.key_down(key));
                let p = vec2(
                    arrow(Key::ArrowRight) - arrow(Key::ArrowLeft),
                    arrow(Key::ArrowDown) - arrow(Key::ArrowUp),
                );
                (
                    p * i.stable_dt * 520.,
                    i.viewport().fullscreen.unwrap_or(false),
                )
            });
            if delta != Vec2::ZERO {
                self.view.center += delta / self.view.zoom;
                ctx.request_repaint();
            }
            if input(Key::F11) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
            }
        }
    }

    fn canvas_input(&mut self, ctx: &egui::Context, response: &egui::Response) {
        let positioned = response
            .hover_pos()
            .or_else(|| response.interact_pointer_pos());
        self.cursor = positioned.map(|pos| self.view.tile(pos)).filter(|&(x, y)| {
            x >= 0
                && y >= 0
                && self
                    .doc
                    .as_ref()
                    .and_then(|doc| doc.map.tile(x as usize, y as usize))
                    .is_some()
        });
        let primary = egui::PointerButton::Primary;
        let (space, shift, left_press, left_down, right_pressed) = ctx.input(|i| {
            let left_press = i.events.iter().find_map(|event| match event {
                egui::Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers,
                    ..
                } => Some(*modifiers),
                _ => None,
            });
            (
                i.key_down(Key::Space),
                i.modifiers.shift,
                left_press,
                i.pointer.button_down(primary),
                i.pointer.button_pressed(egui::PointerButton::Secondary),
            )
        });
        if let Some(modifiers) = left_press {
            self.modified_click = (modifiers.ctrl
                && (response.is_pointer_button_down_on() || response.clicked_by(primary)))
            .then_some(if modifiers.shift {
                ModifiedClick::FollowWarp
            } else {
                ModifiedClick::Sample
            });
        }
        if !shift {
            self.stroke_axis = None;
        }
        let move_tool = self.tool == Tool::Move || space;
        let panning = response.dragged_by(egui::PointerButton::Middle)
            || (move_tool && response.dragged_by(egui::PointerButton::Primary));
        let zoom_menu = self.tool == Tool::Zoom && shift && response.secondary_clicked();
        let entity_tool = self.tool == Tool::Entities;
        let dismiss_entity_menu =
            entity_tool && response.clicked() && response.context_menu_opened();
        if entity_tool && response.secondary_clicked() {
            self.entity_menu_tile = self.entity_cursor();
        }
        let right_zoom = self.tool == Tool::Zoom
            && !shift
            && response.clicked_by(egui::PointerButton::Secondary);
        let right_erasing = self.tool != Tool::Zoom
            && !entity_tool
            && ((right_pressed && response.is_pointer_button_down_on())
                || response.clicked_by(egui::PointerButton::Secondary)
                || response.dragged_by(egui::PointerButton::Secondary));

        if let Some(gesture) = &self.modified_click {
            // Reserve the whole gesture even when the modifier keys are released first.
            if response.clicked_by(primary)
                && !response.context_menu_opened()
                && let Some(point) = self.cursor
            {
                match gesture {
                    ModifiedClick::Sample => {
                        if self.eyedrop(point) {
                            self.sample_pulse = Some(Instant::now());
                        }
                    }
                    ModifiedClick::FollowWarp => {
                        if let Some(warp) = self
                            .doc
                            .as_ref()
                            .and_then(|doc| doc.map.tile(point.0 as usize, point.1 as usize))
                            .and_then(|tile| tile.warp.clone())
                        {
                            self.request(FileAction::FollowWarp(warp), ctx);
                        }
                    }
                }
            }
            if !left_down {
                self.modified_click = None;
            }
        } else if panning {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            self.cursor = None;
            // Egui reports motion since the previous frame, including when a
            // drag continues past the canvas edge.
            self.view.center -= response.drag_delta() / self.view.zoom;
        } else if right_zoom && let Some(pos) = positioned {
            self.view.zoom_at(self.view.zoom_step(false), pos);
        } else if right_erasing {
            if let Some(point) = self.cursor {
                self.paint_stroke(point, None, false);
            } else {
                self.dragging = None;
            }
        } else if let Some(pos) = positioned {
            if move_tool && response.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::Grab);
            }
            let scroll = ctx.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 0. && response.hovered() {
                self.view
                    .zoom_at(self.view.zoom * (scroll / 260.).exp(), pos);
            }
            if !move_tool && self.tool == Tool::Zoom {
                if response.clicked() {
                    self.view.zoom_at(self.view.zoom_step(true), pos);
                } else if response.dragged_by(egui::PointerButton::Primary) {
                    self.view
                        .zoom_at(self.view.zoom * (response.drag_delta().x / 135.).exp(), pos);
                }
            } else if !move_tool
                && !dismiss_entity_menu
                && let Some(point) = self.cursor
                && (response.clicked()
                    || response.dragged_by(egui::PointerButton::Primary)
                    || (left_press.is_some()
                        && response.is_pointer_button_down_on()
                        && matches!(self.tool, Tool::Draw | Tool::Erase)))
            {
                self.use_tool(point, response.clicked(), shift);
            }
        }

        if ctx.input(|i| i.pointer.any_released()) {
            self.dragging = None;
            self.stroke_axis = None;
            if let Some(doc) = &mut self.doc {
                doc.finish_stroke();
            }
        }

        if self.tool == Tool::Zoom && (zoom_menu || response.context_menu_opened()) {
            let anchor = positioned.unwrap_or(self.view.screen.center());
            response.context_menu(|ui| {
                let options = [
                    ("100%", 1.),
                    ("200%", 2.),
                    ("Zoom in", self.view.zoom_step(true)),
                    ("Zoom out", self.view.zoom_step(false)),
                ];
                for (label, zoom) in options {
                    if ui.button(label).clicked() {
                        self.view.zoom_at(zoom, anchor);
                        ui.close();
                    }
                }
            });
        }
        if entity_tool && let Some(point) = self.entity_menu_tile {
            response.context_menu(|ui| {
                let Some(original) = self.entities_at(point) else {
                    ui.close();
                    return;
                };
                if ui.button("Copy").clicked() {
                    self.copy_entities(point);
                    ui.close();
                }
                if ui
                    .add_enabled(self.copied.is_some(), egui::Button::new("Paste"))
                    .clicked()
                {
                    self.paste_entities(point);
                    ui.close();
                }
                if ui
                    .add_enabled(!original.is_empty(), egui::Button::new("Clear"))
                    .clicked()
                {
                    self.set_entities(point, Entities::default(), false);
                    ui.close();
                }
            });
        }
    }

    fn use_tool(&mut self, (x, y): (i32, i32), clicked: bool, shift: bool) {
        let layer = self.selected_layer;
        let selected = self.selection[self.selected_layer];
        match self.tool {
            Tool::Draw | Tool::Erase => {
                if self.tool == Tool::Draw && selected.is_none() {
                    return;
                }
                let new = if self.tool == Tool::Draw {
                    selected
                } else {
                    None
                };
                self.paint_stroke((x, y), new, shift && self.tool == Tool::Draw);
            }
            Tool::Fill if clicked && selected.is_some() => {
                if let Some(doc) = &self.doc {
                    let origin = doc.map.tile_index(x as usize, y as usize).unwrap();
                    let indices = doc.fill_region(origin, layer);
                    if layer == 9 && self.confirm_chest_change(&indices, selected) {
                        return;
                    }
                    let changed = self.doc.as_mut().unwrap().fill(indices, layer, selected);
                    if !changed.is_empty() {
                        self.tile_placed((x, y), layer, selected);
                    }
                    for index in changed {
                        self.refresh(index);
                    }
                }
            }
            Tool::Eyedropper if clicked => {
                self.eyedrop((x, y));
            }
            Tool::Entities if clicked => self.open_entities((x as u8, y as u8)),
            _ => {}
        }
    }

    fn paint_stroke(&mut self, point: (i32, i32), value: Option<u16>, constrain: bool) {
        let layer = self.selected_layer;
        let start = self.dragging.unwrap_or(point);
        let (x, y) = point;
        if constrain && self.stroke_axis.is_none() && point != start {
            self.stroke_axis = Some(if (x - start.0).abs() >= (y - start.1).abs() {
                DrawAxis::X
            } else {
                DrawAxis::Y
            });
        }
        let end = match (constrain, self.stroke_axis) {
            (true, Some(DrawAxis::X)) => (x, start.1),
            (true, Some(DrawAxis::Y)) => (start.0, y),
            _ => point,
        };
        let Some(doc) = &self.doc else {
            return;
        };
        let width = usize::from(doc.map.width);
        let indices: Vec<_> = line(start, end)
            .into_iter()
            .filter_map(|(x, y)| doc.map.tile_index(x as usize, y as usize))
            .collect();
        if layer == 9 && self.confirm_chest_change(&indices, value) {
            return;
        }
        for index in indices {
            if self.doc.as_mut().unwrap().paint(index, layer, value) {
                self.tile_placed(
                    ((index % width) as i32, (index / width) as i32),
                    layer,
                    value,
                );
                self.refresh(index);
            }
        }
        self.dragging = Some(end);
    }

    fn confirm_chest_change(&mut self, indices: &[usize], replacement: Option<u16>) -> bool {
        if let Some(doc) = &mut self.doc
            && doc.removes_occupied_chest(indices, replacement)
        {
            doc.finish_stroke();
            self.dragging = None;
            self.stroke_axis = None;
            self.dialog = Some(Dialog::RemoveOccupiedChests {
                indices: indices.to_vec(),
                replacement,
            });
            return true;
        }
        false
    }

    fn tile_placed(&mut self, tile: ripple::Tile, layer: usize, value: Option<u16>) {
        if value.is_some_and(|id| id > 0 || layer == 9)
            && let Some(grid) = &mut self.new_map_grid
        {
            grid.placed(tile, Instant::now());
        }
    }

    fn eyedrop(&mut self, point: (i32, i32)) -> bool {
        let layer = self.selected_layer;
        let Some(tile) = self
            .doc
            .as_ref()
            .and_then(|doc| doc.map.tile(point.0 as usize, point.1 as usize))
        else {
            return false;
        };
        let id = if layer == 9 {
            tile.spec.map(u16::from)
        } else {
            tile.gfx[layer]
        };
        if let Some(id) = id {
            self.selection[layer] = Some(id);
            self.palette_reveal = Some((layer, id));
            return true;
        }
        false
    }

    fn open_entities(&mut self, point: (u8, u8)) {
        self.dialog = Some(Dialog::Entities {
            point,
            editor: None,
        });
    }

    fn entity_cursor(&self) -> Option<(u8, u8)> {
        self.cursor.map(|(x, y)| (x as u8, y as u8))
    }

    fn copy_at_cursor(&mut self) {
        if let Some(point) = self.entity_cursor() {
            self.copy_entities(point);
        }
    }

    fn paste_at_cursor(&mut self) {
        if let Some(point) = self.entity_cursor() {
            self.paste_entities(point);
        }
    }

    fn copy_entities(&mut self, (x, y): (u8, u8)) {
        if let Some(value) = self.entities_at((x, y)) {
            self.copied = Some(value);
            self.status = format!("Copied entities at {x}, {y}");
        }
    }

    fn paste_entities(&mut self, point: (u8, u8)) {
        if let Some(value) = self.copied.clone() {
            self.set_entities(point, value, false);
        }
    }

    fn entities_at(&self, (x, y): (u8, u8)) -> Option<Entities> {
        let doc = self.doc.as_ref()?;
        doc.map.tile(x.into(), y.into())?;
        Some(Entities::from_tile(&doc.map, x, y))
    }

    fn set_entities(&mut self, point: (u8, u8), value: Entities, reopen_entities: bool) {
        let Some(original) = self.entities_at(point) else {
            return;
        };
        if original == value {
            return;
        }
        if original.sign != value.sign
            && self
                .doc
                .as_ref()
                .is_some_and(|doc| doc.map.legacy_sign_bytes.is_some())
        {
            self.dialog = Some(Dialog::ReplaceLegacySigns {
                point,
                value,
                reopen_entities,
            });
        } else {
            self.commit_entities(point, value, false);
        }
    }

    fn commit_entities(&mut self, (x, y): (u8, u8), value: Entities, replace_legacy: bool) {
        if let Some(doc) = &mut self.doc
            && doc.map.tile(x.into(), y.into()).is_some()
        {
            let mut next = doc.map.clone();
            if replace_legacy {
                next.legacy_sign_bytes = None;
            }
            value.replace(&mut next, x, y);
            doc.update_map(next);
            self.rebuild_scene();
        }
    }
}

impl Desktop {
    fn modal(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let mut keep = true;
        let (id, title) = match &dialog {
            Dialog::Settings { .. } => ("settings-dialog", "Settings"),
            Dialog::Map { creating: true, .. } => ("new-map-dialog", "New Map"),
            Dialog::Map { .. } => ("map-properties-dialog", "Map Properties"),
            Dialog::Entities { .. } => ("tile-entities-dialog", "Tile Entities"),
            Dialog::ReplaceLegacySigns { .. } => ("legacy-sign-dialog", "Replace Legacy Sign Data"),
            Dialog::RemoveOccupiedChests { .. } => ("remove-chest-dialog", "Remove Chest"),
            Dialog::Dirty(_) => ("unsaved-changes-dialog", "Unsaved Changes"),
            Dialog::About => ("about-dialog", "About EoMap-R"),
            Dialog::Shortcuts => ("shortcuts-dialog", "Keyboard Shortcuts"),
        };
        let mut tile_entities = None;
        let (width, title_align) = if matches!(dialog, Dialog::Dirty(_)) {
            (300., egui::Align::Center)
        } else {
            (460., egui::Align::Min)
        };
        let modal = theme::modal(
            ctx,
            id,
            title,
            width,
            title_align,
            matches!(dialog, Dialog::About).then_some(concat!("v", env!("CARGO_PKG_VERSION"))),
            |ui| match &mut dialog {
                Dialog::Settings { source, pub_error } => {
                    theme::dialog_scroll(ui, 150.).show(ui, |ui| {
                        theme::section_title(ui, "Graphics source");
                        ui.horizontal(|ui| {
                            let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
                            for (connected, label) in
                                [(false, "Local folder"), (true, "Mapper service")]
                            {
                                let button = egui::Button::new(label);
                                let button = if source.connected == connected {
                                    theme::highlight_button(button)
                                } else {
                                    button
                                };
                                if ui.add_sized(vec2(width, 30.), button).clicked() {
                                    source.connected = connected;
                                }
                            }
                        });
                        ui.add_space(6.);
                        if source.connected {
                            form::input(
                                ui,
                                "URL",
                                form::line(&mut source.url)
                                    .hint_text("https://example.com/map-editor/"),
                            );
                        } else {
                            choose_folder(
                                ui,
                                "EGF folder",
                                &mut source.directory,
                                "No folder selected",
                            );
                            if choose_folder(
                                ui,
                                "PUB folder",
                                &mut source.pub_directory,
                                "Auto-detect NPC catalog",
                            ) {
                                *pub_error = None;
                            }
                            if let Some(error) = pub_error {
                                ui.label(RichText::new(error.as_str()).color(theme::DANGER));
                            }
                            choose_folder(
                                ui,
                                "Custom assets",
                                &mut source.custom_assets,
                                "No folder selected",
                            );
                        }
                    });
                    if confirm_buttons(ui, "Apply", &mut keep) {
                        match source.selected_catalogs() {
                            Ok(_) => {
                                self.preferences.graphics = source.clone();
                                store_preferences(&self.preferences);
                                self.load_graphics(ctx);
                            }
                            Err(error) => {
                                *pub_error = Some(error);
                                keep = true;
                            }
                        }
                    }
                }
                Dialog::Map {
                    map,
                    numbers,
                    creating,
                } => {
                    theme::dialog_scroll(ui, 165.).show(ui, |ui| {
                        map_form::show(ui, map, numbers);
                    });
                    let dimensions = map_form::read(map, numbers);
                    if dimensions.is_none() {
                        ui.label(RichText::new("Enter a valid number in each field.").weak());
                    }
                    let action = if *creating { "Create" } else { "Apply" };
                    if dialog_actions(ui, action, dimensions.is_some(), &mut keep)
                        && let Some((width, height)) = dimensions
                    {
                        self.apply_map_form((**map).clone(), width, height, *creating);
                    }
                }
                Dialog::Entities { point, editor } => {
                    let (x, y) = *point;
                    ui.label(RichText::new(format!("Tile {x}, {y}")).weak());
                    let Some(doc) = &self.doc else { return };
                    let mut value = Entities::from_tile(&doc.map, x, y);
                    ui.scope(|ui| {
                        theme::palette_scrollbar(ui);
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, true])
                            .min_scrolled_height(0.)
                            .max_height((ctx.content_rect().height() - 165.).clamp(0., 440.))
                            .show(ui, |ui| {
                                if let Some(request) = entity_dialog::list(
                                    ui,
                                    &mut value,
                                    self.graphics.as_deref(),
                                    &self.map_catalogs,
                                ) {
                                    *editor = Some(request);
                                }
                            });
                    });
                    tile_entities = Some(value);
                    ui.separator();
                    if entity_dialog::done(ui, editor.is_none()).clicked() {
                        keep = false;
                    }
                }
                Dialog::ReplaceLegacySigns {
                    point,
                    value,
                    reopen_entities,
                } => {
                    ui.label("Adding this sign will replace the map’s original legacy sign data.");
                    if confirm_buttons(ui, "Replace", &mut keep) {
                        self.commit_entities(*point, value.clone(), true);
                    }
                    if !keep && *reopen_entities {
                        self.open_entities(*point);
                    }
                }
                Dialog::Dirty(action) => {
                    ui.vertical_centered(|ui| ui.label("Save your edits before continuing?"));
                    ui.add_space(8.);
                    ui.columns_const(|[cancel, discard, save]| {
                        let button_size = |ui: &egui::Ui| vec2(ui.available_width(), 34.);
                        if cancel
                            .add_sized(button_size(cancel), egui::Button::new("Cancel"))
                            .clicked()
                        {
                            keep = false;
                        }
                        if discard
                            .add_sized(
                                button_size(discard),
                                egui::Button::new(RichText::new("Discard").color(theme::DANGER)),
                            )
                            .clicked()
                        {
                            keep = false;
                            self.perform(action.clone(), ctx);
                        }
                        if save
                            .add_sized(
                                button_size(save),
                                theme::highlight_button(egui::Button::new("Save")),
                            )
                            .clicked()
                            && self.save(false)
                        {
                            keep = false;
                            self.perform(action.clone(), ctx);
                        }
                    });
                }
                Dialog::RemoveOccupiedChests {
                    indices,
                    replacement,
                } => {
                    ui.label("Remove the item spawns along with the Chest special tile?");
                    if confirm_buttons(ui, "Remove", &mut keep)
                        && let Some(doc) = &mut self.doc
                    {
                        doc.replace_occupied_chests(indices, *replacement);
                        self.rebuild_scene();
                    }
                }
                Dialog::Shortcuts => {
                    theme::palette_scrollbar(ui);
                    let list_height = (ctx.content_rect().height() * 0.55).min(320.);
                    egui::ScrollArea::vertical()
                        .max_height(list_height)
                        .auto_shrink([false, true])
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
                        .show(ui, |ui| {
                            let width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
                            egui::Grid::new("shortcut-list")
                                .max_col_width(width)
                                .show(ui, |ui| {
                                    for (_, label, _, key) in TOOLS {
                                        ui.label(label);
                                        ui.monospace(format!("{key:?}"));
                                        ui.end_row();
                                    }
                                    for (label, keys) in [
                                        ("Open / New Map / Save", "Ctrl/Cmd + O / N / S"),
                                        ("Save As", "Ctrl/Cmd + Shift + S"),
                                        ("New Window", "Ctrl/Cmd + Shift + N"),
                                        ("Reload graphics", "Ctrl/Cmd + R"),
                                        ("Map Properties", "Ctrl/Cmd + P"),
                                        ("Settings", "Ctrl/Cmd + ,"),
                                        ("Undo / Redo", "Ctrl/Cmd + Z / Shift+Z"),
                                        ("Layers", "Ctrl/Cmd + 1 through 0"),
                                        ("Entity markers / Grid", "Ctrl/Cmd + E / G"),
                                        ("Full screen", "F11"),
                                        ("Pan", "Middle mouse drag, or left drag with Move"),
                                        ("Sample active palette layer", "Ctrl + left click"),
                                        (
                                            "Open warp or door destination",
                                            "Ctrl + Shift + left click",
                                        ),
                                        (
                                            "Erase active layer",
                                            "Right click or drag with a drawing tool",
                                        ),
                                        ("Zoom out", "Right click with Zoom"),
                                        ("Lock Draw to one tile axis", "Shift + left drag"),
                                        ("Scroll palette faster", "Shift + mouse wheel"),
                                        ("Toggle palette", "Tab"),
                                        ("Move palette to edge", "Ctrl + arrow keys"),
                                        ("Entity menu", "Right click with Entity"),
                                        ("Zoom menu", "Shift + right click with Zoom"),
                                    ] {
                                        ui.add(egui::Label::new(label).wrap());
                                        ui.add(
                                            egui::Label::new(RichText::new(keys).monospace())
                                                .wrap(),
                                        );
                                        ui.end_row();
                                    }
                                });
                        });
                    ui.separator();
                    if theme::close_button(ui, "Close") {
                        keep = false;
                    }
                }
                Dialog::About => {
                    ui.vertical_centered(|ui| {
                        ui.label("A rust powered map editor for Endless Online");
                        ui.label(concat!("Created by ", env!("CARGO_PKG_AUTHORS")));
                        ui.hyperlink("https://vexx.info");
                    });
                    ui.add_space(8.);
                    theme::action_row(ui, egui::Layout::top_down(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            keep = false;
                        }
                    });
                }
            },
        );
        let mut escape_handled = false;
        if let Some(mut value) = tile_entities
            && let Dialog::Entities { point, editor } = &mut dialog
        {
            if let Some(active) = editor.take() {
                *editor = entity_dialog::show(
                    ctx,
                    active,
                    &mut value,
                    self.graphics.as_deref(),
                    self.atlas.as_mut(),
                    &self.map_catalogs,
                );
                escape_handled = true;
            }
            self.set_entities(*point, value, true);
        }
        if !escape_handled
            && modal.is_top_modal
            && !modal.any_popup_open
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape))
        {
            keep = false;
            if let Dialog::ReplaceLegacySigns {
                point,
                reopen_entities: true,
                ..
            } = dialog
            {
                self.open_entities(point);
            }
        }
        if keep && self.dialog.is_none() {
            self.dialog = Some(dialog);
        }
    }

    fn screen_capture(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else {
            return;
        };
        if self.screenshot_requested {
            let frame = ctx.input(|input| {
                input.events.iter().find_map(|event| {
                    if let egui::Event::Screenshot { image, .. } = event {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            });
            if let Some(image) = frame {
                let pixels: Vec<u8> = image
                    .pixels
                    .iter()
                    .flat_map(|pixel| pixel.to_array())
                    .collect();
                if let Err(error) = image::save_buffer(
                    &path,
                    &pixels,
                    image.width() as u32,
                    image.height() as u32,
                    image::ColorType::Rgba8,
                ) {
                    eprintln!("{}: {error}", path.display());
                }
                self.screenshot = None;
                self.allow_quit = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else if self.scene.is_some()
            && self.opening.is_none()
            && self.animation_time.elapsed() > Duration::from_millis(1900)
            && self.atlas.as_ref().is_some_and(Atlas::settled)
        {
            self.screenshot_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        } else {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }
}

impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.allow_quit
            && ctx.input(|input| input.viewport().close_requested())
            && self.doc.as_ref().is_some_and(Document::dirty)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dialog = Some(Dialog::Dirty(FileAction::Quit));
        }
        self.check_graphics(ctx);
        if let Some(atlas) = &mut self.atlas {
            atlas.flush(ctx);
        }
        self.keyboard(ctx);

        if let Some(file) = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .find_map(|entry| entry.path.clone())
        }) {
            self.request(FileAction::Recent(file), ctx);
        }

        egui::TopBottomPanel::bottom("editor-status")
            .exact_height(25.)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let label = self.doc.as_ref().map(|doc| {
                        let filename = doc
                            .path
                            .as_ref()
                            .and_then(|path| path.file_name())
                            .map(|name| name.to_string_lossy());
                        let mut s = filename.as_deref().unwrap_or("Untitled").to_owned();
                        if doc.dirty() {
                            s.push_str(" •");
                        }
                        s
                    });
                    if let Some(label) = label {
                        ui.label(RichText::new(label).strong().color(theme::ACCENT));
                        ui.separator();
                    }
                    if let Some((x, y)) = self.cursor {
                        ui.label(RichText::new(format!("{x}, {y}")).weak());
                    }
                    ui.label(format!("{:.0}%", self.view.zoom * 100.));
                    if !self.status.is_empty() {
                        ui.separator();
                        ui.label(RichText::new(&self.status).weak());
                    }
                    if self.doc.as_ref().is_some_and(|doc| doc.path.is_none()) {
                        ui.separator();
                        ui.label(
                            RichText::new(format!(
                                "Press {} to save",
                                ctx.format_shortcut(&KeyboardShortcut::new(
                                    Modifiers::COMMAND,
                                    Key::S
                                ))
                            ))
                            .weak(),
                        );
                    }
                });
            });

        let mut canvas = ctx.content_rect();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(Color32::BLACK))
            .show(ctx, |ui| {
                canvas = ui.max_rect();
                self.view.set_screen(
                    canvas,
                    self.doc.as_ref().map(|doc| (doc.map.width, doc.map.height)),
                );
                if let Some(benchmark) = &mut self.benchmark {
                    let scale = ctx.pixels_per_point();
                    self.view.screen =
                        egui::Rect::from_center_size(canvas.center(), vec2(879., 881.) / scale);
                    if benchmark.elapsed.is_empty() {
                        self.view.zoom = 1. / scale;
                    }
                    benchmark.prepare(
                        &mut self.view,
                        self.scene.is_some() && self.atlas.as_ref().is_some_and(Atlas::settled),
                        scale,
                    );
                }
                let response = ui.allocate_rect(canvas, Sense::click_and_drag());
                if self.dialog.is_none() && self.doc.is_some() {
                    self.canvas_input(ctx, &response);
                }
                let painter = ui.painter_at(canvas);
                let options = PaintOptions {
                    layers: self.layer_mask(),
                    selected: self.selected_layer,
                    phase: self.animation_time.elapsed().as_millis() as usize / 600,
                };
                if let (Some(scene), Some(atlas)) = (&self.scene, &mut self.atlas) {
                    let draw_started = Instant::now();
                    if scene.paint(self.view, &painter, atlas, options, &mut self.opening) {
                        ctx.request_repaint_after(Duration::from_millis(
                            600 - self.animation_time.elapsed().as_millis() as u64 % 600,
                        ));
                    }
                    if let Some(benchmark) = &mut self.benchmark {
                        if benchmark.record(draw_started) {
                            benchmark.finish();
                            self.benchmark = None;
                            self.allow_quit = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        } else {
                            ctx.request_repaint();
                        }
                    }
                } else if self.new_map_grid.is_none() {
                    let (title, detail) = if self.pending.is_some() {
                        ("Loading graphics", "Preparing the map palette.")
                    } else if self.graphics.is_none() {
                        (
                            "Choose a graphics folder",
                            "Open Settings to use local EGF files or a mapper service.",
                        )
                    } else {
                        (
                            "Open or create a map",
                            "Use the application menu to get started.",
                        )
                    };
                    painter.text(
                        canvas.center() - vec2(0., 12.),
                        egui::Align2::CENTER_CENTER,
                        title,
                        egui::FontId::proportional(24.0),
                        theme::ACCENT,
                    );
                    painter.text(
                        canvas.center() + vec2(0., 19.),
                        egui::Align2::CENTER_CENTER,
                        detail,
                        egui::FontId::proportional(14.0),
                        theme::MUTED,
                    );
                }
                if let Some(grid) = &self.new_map_grid
                    && let Some(doc) = &self.doc
                {
                    let manual_grid =
                        self.visible[11] && self.scene.is_some() && !grid.awaiting_tile();
                    if !grid.paint(
                        (doc.map.width, doc.map.height),
                        self.view,
                        &painter,
                        manual_grid,
                        Instant::now(),
                    ) {
                        self.new_map_grid = None;
                        ui.ctx().request_repaint();
                    }
                }
                if (self.scene.is_some() || self.new_map_grid.is_some())
                    && let Some((x, y)) = self.cursor
                {
                    let pulse = self.sample_pulse.map_or(1., |start| {
                        start.elapsed().as_secs_f32() / SAMPLE_PULSE.as_secs_f32()
                    });
                    let scale = if pulse < 1. {
                        ctx.request_repaint_after(ripple::FRAME_INTERVAL);
                        1. - 0.18 * (std::f32::consts::PI * pulse).sin()
                    } else {
                        self.sample_pulse = None;
                        1.
                    };
                    self.view.cursor(&painter, x, y, scale);
                }
            });
        self.palette(ctx, canvas);
        self.toolbar(ctx, canvas);
        self.modal(ctx);
        self.autosave(ctx, Instant::now());
        if let Some(error) = &self.error {
            let mut close = false;
            egui::Window::new(RichText::new("Map Editor Error").color(theme::DANGER))
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .resizable(false)
                .collapsible(false)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    theme::dialog_scroll(ui, 130.).show(ui, |ui| {
                        ui.label(error);
                    });
                    ui.separator();
                    close = theme::close_button(ui, "Close");
                });
            if close {
                self.error = None;
            }
        }
        self.screen_capture(ctx);
    }
}

fn load_icon(ctx: &egui::Context, name: &str, png: &[u8]) -> egui::TextureHandle {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .expect("bundled editor icon")
        .into_rgba8();
    ctx.load_texture(
        name,
        egui::ColorImage::from_rgba_unmultiplied(
            [image.width() as usize, image.height() as usize],
            image.as_raw(),
        ),
        egui::TextureOptions::LINEAR,
    )
}

fn icon(glyph: char, tint: Color32, size: f32) -> RichText {
    RichText::new(glyph.to_string())
        .family(FontFamily::Name("codicons".into()))
        .size(size)
        .color(tint)
}

fn icon_button(glyph: char, active: bool) -> egui::Button<'static> {
    toolbar_button(
        egui::Button::new(icon(
            glyph,
            if active { theme::TEXT } else { theme::ACCENT },
            20.,
        )),
        active,
    )
}

fn toolbar_button(button: egui::Button<'_>, active: bool) -> egui::Button<'_> {
    let button = button.min_size(vec2(38., 38.));
    if active {
        theme::highlight_button(button)
    } else {
        button
    }
}

fn palette_scroll_tab(layer: usize) -> usize {
    match layer {
        4 => 3,
        8 => 2,
        _ => layer,
    }
}

fn palette_scroll_area(ui: &mut egui::Ui, tab: usize, offset: f32) -> egui::ScrollArea {
    theme::editor_scroll_area(ui)
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
        .id_salt(tab)
        .vertical_scroll_offset(offset)
}

fn confirm_buttons(ui: &mut egui::Ui, action: &str, keep: &mut bool) -> bool {
    dialog_actions(ui, action, true, keep)
}

fn dialog_actions(ui: &mut egui::Ui, action: &str, enabled: bool, keep: &mut bool) -> bool {
    let mut save = false;
    ui.add_space(8.);
    ui.separator();
    theme::action_row(ui, egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let primary = theme::highlight_button(
            egui::Button::new(RichText::new(action).strong()).min_size(vec2(88., 32.)),
        );
        if ui.add_enabled(enabled, primary).clicked() {
            *keep = false;
            save = true;
        }
        if ui
            .add(egui::Button::new("Cancel").min_size(vec2(84., 32.)))
            .clicked()
        {
            *keep = false;
        }
    });
    save
}

fn choose_folder(ui: &mut egui::Ui, label: &str, folder: &mut Option<PathBuf>, hint: &str) -> bool {
    let mut changed = false;
    ui.label(RichText::new(label).strong());
    ui.horizontal(|ui| {
        let path = folder.as_ref().map(|path| path.to_string_lossy());
        let mut text = path.as_deref().unwrap_or("");
        let browse_size = vec2(80., 30.);
        let clear_size = vec2(64., 30.);
        let controls_width = browse_size.x + clear_size.x + 2. * ui.spacing().item_spacing.x;
        ui.add_sized(
            vec2((ui.available_width() - controls_width).max(60.), 30.),
            form::edit(form::line(&mut text).hint_text(hint), false),
        )
        .on_hover_text(text);
        if ui
            .add_sized(browse_size, egui::Button::new("Browse…"))
            .clicked()
            && let Some(path) = rfd::FileDialog::new().pick_folder()
        {
            *folder = Some(path);
            changed = true;
        }
        if ui
            .add_enabled(
                folder.is_some(),
                egui::Button::new("Clear").min_size(clear_size),
            )
            .clicked()
        {
            *folder = None;
            changed = true;
        }
    });
    ui.add_space(5.);
    changed
}

fn line(start: (i32, i32), end: (i32, i32)) -> Vec<(i32, i32)> {
    let (mut x, mut y) = start;
    let (ex, ey) = end;
    let dx = (ex - x).abs();
    let dy = -(ey - y).abs();
    let (sx, sy) = ((ex - x).signum(), (ey - y).signum());
    let mut error = dx + dy;
    let mut result = vec![(x, y)];
    while (x, y) != end {
        let step = 2 * error;
        if step >= dy {
            error += dy;
            x += sx;
        }
        if step <= dx {
            error += dx;
            y += sy;
        }
        result.push((x, y));
    }
    result
}

fn preferences_path() -> Option<PathBuf> {
    let root = env::var_os("XDG_CONFIG_HOME")
        .or_else(|| env::var_os("APPDATA"))
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| Path::new(&home).join(".config")))?;
    Some(root.join("eomap-rust/settings.json"))
}

fn load_preferences() -> Preferences {
    preferences_path()
        .and_then(|path| fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn store_preferences(preferences: &Preferences) {
    if let Some(path) = preferences_path()
        && let Some(dir) = path.parent()
        && fs::create_dir_all(dir).is_ok()
        && let Ok(bytes) = serde_json::to_vec_pretty(preferences)
    {
        fs::write(path, bytes).ok();
    }
}

#[cfg(test)]
mod canvas_tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect};

    struct Canvas {
        ctx: egui::Context,
        desktop: Desktop,
        bounds: Rect,
        time: f64,
    }

    impl Canvas {
        fn new() -> Self {
            let ctx = egui::Context::default();
            let mut desktop = Desktop::new(
                &eframe::CreationContext::_new_kittest(ctx.clone()),
                Options {
                    graphics: Some(PathBuf::from("unused-test-graphics")),
                    ..Options::default()
                },
            );
            let mut map = Map::blank(12, 12, "Input fixture".into()).unwrap();
            let tile = &mut map.tiles[2 * 12 + 2];
            tile.gfx[0] = Some(100);
            tile.gfx[1] = Some(20000);
            tile.gfx[5] = Some(200);
            tile.spec = Some(14);
            desktop.doc = Some(Document::new(None, map));
            desktop.view.center = vec2(32.0, 80.0);
            let mut canvas = Self {
                ctx,
                desktop,
                bounds: Rect::from_min_size(pos2(0., 0.), vec2(400., 320.)),
                time: 1.0,
            };
            canvas.frame(vec![]);
            canvas
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.frame_with_modifiers(events, Modifiers::NONE);
        }

        fn frame_with_modifiers(&mut self, events: Vec<Event>, modifiers: Modifiers) {
            self.time += 1.0 / 60.0;
            _ = self.ctx.run(
                RawInput {
                    screen_rect: Some(self.bounds),
                    events,
                    modifiers,
                    time: Some(self.time),
                    ..Default::default()
                },
                |ctx| {
                    self.desktop.keyboard(ctx);
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            let rect = ui.max_rect();
                            self.desktop.view.screen = rect;
                            let area = ui.allocate_rect(rect, Sense::click_and_drag());
                            self.desktop.canvas_input(ctx, &area);
                        });
                },
            );
        }

        fn pointer(&mut self, button: PointerButton, pos: Pos2, pressed: bool) {
            self.pointer_with_modifiers(button, pos, pressed, Modifiers::NONE);
        }

        fn pointer_with_modifiers(
            &mut self,
            button: PointerButton,
            pos: Pos2,
            pressed: bool,
            modifiers: Modifiers,
        ) {
            self.frame_with_modifiers(
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        modifiers,
                    },
                ],
                modifiers,
            );
        }
    }

    #[test]
    fn control_click_samples_only_the_current_palette_tab() {
        let mut canvas = Canvas::new();
        let doc = canvas.desktop.doc.as_mut().unwrap();
        doc.map.tiles[2 * 12 + 3].gfx[1] = Some(36);
        for (tab, offset, expected) in [
            (0, Vec2::ZERO, Some(100)),
            (1, Vec2::ZERO, Some(20_000)),
            (1, vec2(32., 16.), Some(36)),
            (5, Vec2::ZERO, Some(200)),
            (9, Vec2::ZERO, Some(14)),
        ] {
            canvas.desktop.selected_layer = tab;
            canvas.desktop.selection[tab] = Some(7);
            let point = canvas.bounds.center() + offset;
            canvas.pointer_with_modifiers(PointerButton::Primary, point, true, Modifiers::CTRL);
            // Releasing Ctrl before the mouse must still finish the sampling gesture.
            canvas.pointer(PointerButton::Primary, point, false);
            assert_eq!(canvas.desktop.selection[tab], expected);
            if let Some(id) = expected.filter(|&id| id != 7) {
                assert_eq!(canvas.desktop.palette_reveal, Some((tab, id)));
                assert!(canvas.desktop.sample_pulse.is_some());
            }
            assert_eq!(canvas.desktop.selected_layer, tab);
            assert!(canvas.desktop.tool == Tool::Draw);
            assert!(!canvas.desktop.doc.as_ref().unwrap().can_undo());
        }

        canvas.desktop.selected_layer = 1;
        canvas.desktop.tool = Tool::Eyedropper;
        canvas.pointer(PointerButton::Primary, canvas.bounds.center(), true);
        canvas.pointer(PointerButton::Primary, canvas.bounds.center(), false);
        assert_eq!(canvas.desktop.selected_layer, 1);
        assert_eq!(canvas.desktop.selection[1], Some(20_000));
    }

    #[test]
    fn a_control_drag_does_not_sample_or_draw() {
        let mut canvas = Canvas::new();
        let point = canvas.bounds.center();
        let end = point + vec2(32., 16.);
        canvas.desktop.selection[0] = Some(27);
        canvas.pointer_with_modifiers(PointerButton::Primary, point, true, Modifiers::CTRL);
        canvas.frame(vec![Event::PointerMoved(end)]);
        canvas.pointer(PointerButton::Primary, end, false);
        assert_eq!(canvas.desktop.selection[0], Some(27));
        assert!(!canvas.desktop.doc.as_ref().unwrap().can_undo());

        canvas.pointer(PointerButton::Primary, end, true);
        canvas.pointer(PointerButton::Primary, end, false);
        let doc = canvas.desktop.doc.as_ref().unwrap();
        assert_eq!(doc.map.tile(3, 2).unwrap().gfx[0], Some(27));
        assert!(doc.can_undo());
    }

    #[test]
    fn warp_shortcut_prompts_for_unsaved_work_and_never_samples() {
        let mut canvas = Canvas::new();
        let point = canvas.bounds.center();
        canvas.desktop.selection[0] = Some(71);
        let warp = eomap_rust::emf::Warp {
            map: 42,
            x: 5,
            y: 6,
            level: 0,
            door: 1,
        };
        canvas.desktop.doc.as_mut().unwrap().map.tiles[26].warp = Some(warp.clone());
        let keys = Modifiers::CTRL.plus(Modifiers::SHIFT);
        let empty = point + vec2(32., 16.);
        canvas.pointer_with_modifiers(PointerButton::Primary, empty, true, keys);
        canvas.pointer(PointerButton::Primary, empty, false);
        assert!(canvas.desktop.dialog.is_none());
        assert_eq!(canvas.desktop.selection[0], Some(71));
        canvas.pointer_with_modifiers(PointerButton::Primary, point, true, keys);
        canvas.pointer(PointerButton::Primary, point, false);
        assert!(
            matches!(canvas.desktop.dialog, Some(Dialog::Dirty(FileAction::FollowWarp(ref destination))) if destination == &warp)
        );
        assert!(!canvas.desktop.doc.as_ref().unwrap().can_undo());
    }

    #[test]
    fn adding_items_creates_a_chest_and_removing_it_is_confirmed_and_undoable() {
        let mut canvas = Canvas::new();
        let desktop = &mut canvas.desktop;
        let tile = (2, 2);
        desktop.commit_entities(
            tile,
            Entities {
                items: vec![eomap_rust::emf::Item {
                    id: 1,
                    x: 0,
                    y: 0,
                    amount: 1,
                    spawn_time: 1,
                    chest_slot: 0,
                    key: 0,
                }],
                ..Entities::default()
            },
            false,
        );
        desktop.selected_layer = 9;
        desktop.paint_stroke((2, 2), None, false);
        let doc = desktop.doc.as_ref().unwrap();
        assert_eq!(doc.map.tiles[26].spec, Some(document::CHEST_SPEC));
        assert_eq!(doc.map.items.len(), 1);
        let mut frame = |events| {
            canvas.ctx.run(
                RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| desktop.modal(ctx),
            )
        };
        let mut output = frame(vec![]);
        for _ in 0..3 {
            output = frame(vec![]);
        }
        let button = output
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == "Remove" => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
            .expect("Remove button in chest dialog");
        for pressed in [true, false] {
            _ = frame(vec![
                Event::PointerMoved(button),
                Event::PointerButton {
                    pos: button,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
        let doc = desktop.doc.as_ref().unwrap();
        assert_eq!(doc.map.tiles[26].spec, None);
        assert!(doc.map.items.is_empty());
        desktop.undo();
        let doc = desktop.doc.as_ref().unwrap();
        assert_eq!(doc.map.tiles[26].spec, Some(document::CHEST_SPEC));
        assert_eq!(doc.map.items.len(), 1);
    }

    #[test]
    fn autosave_uses_the_two_minute_deadline_and_respects_an_external_change() {
        let mut canvas = Canvas::new();
        let desktop = &mut canvas.desktop;
        let path = env::temp_dir().join(format!("eomap-autosave-test-{}.emf", std::process::id()));
        let doc = desktop.doc.as_mut().unwrap();
        doc.save(path.clone()).unwrap();
        assert!(doc.paint(0, 0, Some(12)));
        let now = Instant::now();
        desktop.autosave_at = now + AUTOSAVE_INTERVAL;
        desktop.autosave(&canvas.ctx, now + Duration::from_secs(119));
        assert_eq!(
            Document::read(path.clone()).unwrap().map.tiles[0].gfx[0],
            Some(0)
        );
        desktop.autosave(&canvas.ctx, now + AUTOSAVE_INTERVAL);
        assert_eq!(desktop.status, "Autosaved");
        assert_eq!(
            Document::read(path.clone()).unwrap().map.tiles[0].gfx[0],
            Some(12)
        );
        assert!(!desktop.doc.as_ref().unwrap().dirty());
        let mut other = Document::read(path.clone()).unwrap();
        assert!(other.paint(0, 0, Some(17)));
        other.save(path.clone()).unwrap();
        assert!(desktop.doc.as_mut().unwrap().paint(0, 0, Some(99)));
        desktop.autosave(&canvas.ctx, now + AUTOSAVE_INTERVAL * 2);
        assert!(desktop.status.starts_with("Autosave failed."));
        assert!(desktop.doc.as_ref().unwrap().dirty());
        assert_eq!(
            Document::read(path.clone()).unwrap().map.tiles[0].gfx[0],
            Some(17)
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn desktop_dialogs_keep_actions_near_the_bottom_at_both_window_sizes() {
        use egui::Shape;

        fn panel_rect(shape: &Shape, fill: Color32) -> Option<Rect> {
            match shape {
                Shape::Rect(rect) if rect.fill == fill => Some(rect.rect),
                Shape::Vec(shapes) => shapes.iter().find_map(|shape| panel_rect(shape, fill)),
                _ => None,
            }
        }

        let mut canvas = Canvas::new();
        type OpenDialog = fn(&mut Desktop, &egui::Context);
        let cases: [(&str, OpenDialog); 9] = [
            ("Apply", |desktop, _| desktop.properties()),
            ("Create", |desktop, ctx| {
                desktop.perform(FileAction::New, ctx)
            }),
            ("Apply", |desktop, _| desktop.open_settings()),
            ("Apply", |desktop, _| {
                desktop.open_settings();
                if let Some(Dialog::Settings { source, .. }) = &mut desktop.dialog {
                    source.connected = true;
                }
            }),
            ("Done", |desktop, _| desktop.open_entities((2, 2))),
            ("Replace", |desktop, _| {
                desktop.dialog = Some(Dialog::ReplaceLegacySigns {
                    point: (2, 2),
                    value: Entities::default(),
                    reopen_entities: false,
                });
            }),
            ("Save", |desktop, _| {
                desktop.dialog = Some(Dialog::Dirty(FileAction::Quit))
            }),
            ("Close", |desktop, _| {
                desktop.dialog = Some(Dialog::Shortcuts)
            }),
            ("Close", |desktop, _| desktop.dialog = Some(Dialog::About)),
        ];
        for size in [vec2(1000., 900.), vec2(600., 420.)] {
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            for (action, open) in cases {
                open(&mut canvas.desktop, &canvas.ctx);
                let mut output = egui::FullOutput::default();
                for _ in 0..5 {
                    canvas.time += 0.1;
                    output = canvas.ctx.run(
                        RawInput {
                            screen_rect: Some(screen),
                            time: Some(canvas.time),
                            ..Default::default()
                        },
                        |ctx| canvas.desktop.modal(ctx),
                    );
                }
                let fill = canvas.ctx.style().visuals.window_fill();
                let panel = output
                    .shapes
                    .iter()
                    .find_map(|shape| panel_rect(&shape.shape, fill))
                    .expect("dialog background");
                let button = output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        Shape::Text(text) if text.galley.text() == action => {
                            Some(text.visual_bounding_rect())
                        }
                        _ => None,
                    })
                    .expect("footer action");
                let gap = panel.bottom() - button.bottom();
                assert!(
                    screen.contains_rect(panel),
                    "dialog with {action} exceeded {screen:?}: {panel:?}"
                );
                assert!(
                    (12. ..32.).contains(&gap),
                    "dialog with {action} left {gap} points below the action"
                );
                if matches!(canvas.desktop.dialog, Some(Dialog::Shortcuts)) {
                    assert!(
                        panel.height() <= 455.,
                        "shortcut dialog is too tall: {panel:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn new_map_uses_form_properties_and_can_be_edited_and_undone() {
        let mut canvas = Canvas::new();
        canvas.desktop.perform(FileAction::New, &canvas.ctx);
        let Dialog::Map {
            mut map, creating, ..
        } = canvas.desktop.dialog.take().unwrap()
        else {
            panic!("New Map must open the map form");
        };
        assert!(creating);
        map.name = "Form fixture".into();
        map.map_type = 3;
        map.effect = 2;
        map.music_id = 9;
        map.music_control = 5;
        map.ambient_sound_id = 1500;
        map.ambient_sound_2_id = 42;
        map.map_available = false;
        map.can_scroll = false;
        map.relog_x = 2;
        map.relog_y = 3;

        canvas
            .desktop
            .apply_map_form((*map).clone(), 6, 8, creating);
        edit::resize(&mut map, 6, 8).unwrap();
        let doc = canvas.desktop.doc.as_ref().unwrap();
        assert_eq!(doc.map, *map);
        assert!(doc.path.is_none());
        assert!(doc.dirty());
        let encoded = eomap_rust::emf::encode(&doc.map).unwrap();
        assert_eq!(eomap_rust::emf::decode(&encoded).unwrap(), *map);

        canvas.desktop.properties();
        let Dialog::Map {
            map: mut draft,
            mut numbers,
            creating,
        } = canvas.desktop.dialog.take().unwrap()
        else {
            panic!("Map Properties must open the map form");
        };
        assert!(!creating);
        assert_eq!(*draft, *map);
        numbers[2] = "10".into();
        let (width, height) = map_form::read(&mut draft, &numbers).unwrap();
        canvas
            .desktop
            .apply_map_form(*draft, width, height, creating);
        let edited = &canvas.desktop.doc.as_ref().unwrap().map;
        assert_eq!(edited.music_id, 10);
        assert_eq!(edited.ambient_sound_2_id, 42);
        canvas.desktop.undo();
        assert_eq!(canvas.desktop.doc.as_ref().unwrap().map, *map);
    }

    #[test]
    fn a_new_map_keeps_its_grid_until_a_tool_places_a_tile() {
        for tool in [Tool::Draw, Tool::Fill] {
            let mut canvas = Canvas::new();
            let desktop = &mut canvas.desktop;
            let map = Map::blank(16, 16, String::new()).unwrap();
            desktop.apply_map_form(map, 16, 16, true);
            desktop.paint_stroke((8, 8), None, false);
            desktop.tool = tool;
            desktop.use_tool((8, 8), true, false);
            assert!(desktop.new_map_grid.as_ref().unwrap().awaiting_tile());

            desktop.selection[0] = Some(12);
            desktop.use_tool((8, 8), true, false);
            assert!(!desktop.new_map_grid.as_ref().unwrap().awaiting_tile());
            assert_eq!(
                desktop.doc.as_ref().unwrap().map.tile(8, 8).unwrap().gfx[0],
                Some(12)
            );
        }
    }

    #[test]
    fn creating_a_large_map_when_fully_zoomed_out_fits_all_its_corners() {
        let mut canvas = Canvas::new();
        let desktop = &mut canvas.desktop;
        let viewport = Rect::from_min_size(Pos2::ZERO, vec2(1280., 875.));
        desktop.view.set_screen(viewport, Some((12, 12)));
        desktop.view.zoom_at(0., viewport.center());
        assert_eq!(desktop.view.zoom, 0.25);

        let map = Map::blank(16, 16, String::new()).unwrap();
        desktop.apply_map_form(map, 100, 100, true);
        assert!(desktop.view.zoom < 0.25);
        let corners = [(32., 0.), (3232., 1600.), (32., 3200.), (-3168., 1600.)];
        for (x, y) in corners {
            assert!(viewport.shrink(20.).contains(desktop.view.screen(x, y)));
        }
    }

    #[test]
    fn middle_and_move_tool_drag_follow_every_pointer_increment() {
        for (tool, button) in [
            (Tool::Draw, PointerButton::Middle),
            (Tool::Move, PointerButton::Primary),
        ] {
            let mut canvas = Canvas::new();
            canvas.desktop.tool = tool;
            canvas.desktop.view.zoom = 2.;
            let center = canvas.desktop.view.center;
            let point = canvas.bounds.center();
            canvas.pointer(button, point, true);
            canvas.frame(vec![Event::PointerMoved(point + vec2(20., 12.))]);
            assert_eq!(canvas.desktop.view.center, center - vec2(10., 6.));
            canvas.frame(vec![Event::PointerMoved(point + vec2(40., 24.))]);
            assert_eq!(canvas.desktop.view.center, center - vec2(20., 12.));
            canvas.frame(vec![Event::PointerMoved(point + vec2(230., 24.))]);
            assert_eq!(canvas.desktop.view.center, center - vec2(115., 12.));
            canvas.pointer(button, point + vec2(230., 24.), false);
            let before = canvas.desktop.view.center;
            canvas.frame(vec![Event::PointerMoved(point)]);
            assert_eq!(canvas.desktop.view.center, before);
            assert!(!canvas.desktop.doc.as_ref().unwrap().can_undo());
        }
    }

    #[test]
    fn right_click_with_zoom_steps_out_without_erasing() {
        let mut canvas = Canvas::new();
        canvas.desktop.tool = Tool::Zoom;
        let point = canvas.bounds.center() + vec2(8., 4.);
        let world = canvas.desktop.view.world(point);
        canvas.pointer(PointerButton::Secondary, point, true);
        canvas.pointer(PointerButton::Secondary, point, false);
        assert_eq!(canvas.desktop.view.zoom, 0.5);
        assert_eq!(canvas.desktop.view.world(point), world);
        let doc = canvas.desktop.doc.as_ref().unwrap();
        assert_eq!(doc.map.tile(2, 2).unwrap().gfx[0], Some(100));
        assert!(!doc.can_undo());
    }

    #[test]
    fn shift_draw_keeps_one_axis_for_the_whole_drag() {
        let mut canvas = Canvas::new();
        canvas.desktop.selection[0] = Some(300);
        let screen = |x, y| {
            let (x, y) = eomap_rust::render::origin(x, y);
            canvas.bounds.center() + vec2(x as f32, y as f32 - 64.)
        };
        let start = screen(2, 2);
        let first = screen(5, 3);
        let end = screen(6, 7);
        let click = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::SHIFT,
        };
        canvas.frame_with_modifiers(
            vec![Event::PointerMoved(start), click(start, true)],
            Modifiers::SHIFT,
        );
        canvas.frame_with_modifiers(vec![Event::PointerMoved(first)], Modifiers::SHIFT);
        canvas.frame_with_modifiers(vec![Event::PointerMoved(end)], Modifiers::SHIFT);
        canvas.frame_with_modifiers(vec![click(end, false)], Modifiers::SHIFT);
        let doc = canvas.desktop.doc.as_mut().unwrap();
        for y in 0..12 {
            for x in 0..12 {
                assert_eq!(
                    doc.map.tile(x, y).unwrap().gfx[0] == Some(300),
                    y == 2 && (2..=6).contains(&x)
                );
            }
        }
        assert!(doc.undo());
        assert_eq!(doc.map.tile(2, 2).unwrap().gfx[0], Some(100));
        assert!(!doc.can_undo());
    }

    #[test]
    fn control_arrows_snap_the_floating_palette_to_each_side() {
        let mut canvas = Canvas::new();
        let bounds = Rect::from_min_size(Pos2::ZERO, vec2(1000., 700.));
        let mut frame = |key: Option<Key>| {
            let events = key
                .into_iter()
                .map(|key| Event::Key {
                    key,
                    physical_key: Some(key),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::CTRL,
                })
                .collect();
            _ = canvas.ctx.run(
                RawInput {
                    screen_rect: Some(bounds),
                    events,
                    ..RawInput::default()
                },
                |ctx| {
                    canvas.desktop.keyboard(ctx);
                    canvas.desktop.palette(ctx, bounds);
                },
            );
            canvas
                .ctx
                .memory(|memory| memory.area_rect("map-palette").unwrap())
        };
        frame(None);
        let start = frame(None);
        let left = frame(Some(Key::ArrowLeft));
        assert_eq!(left.left(), bounds.left() + 8.);
        assert_eq!(left.top(), start.top());
        let right = frame(Some(Key::ArrowRight));
        assert_eq!(right.right(), bounds.right() - 8.);
        assert_eq!(right.top(), left.top());
        let top = frame(Some(Key::ArrowUp));
        assert_eq!(top.top(), bounds.top() + 68.);
        assert_eq!(top.left(), right.left());
        let bottom = frame(Some(Key::ArrowDown));
        assert!((bottom.bottom() - (bounds.bottom() - 8.)).abs() < 1.);
        assert_eq!(bottom.left(), top.left());
        assert_eq!(frame(None), bottom);
    }

    #[test]
    fn palette_scroll_accelerates_with_shift_and_restores_each_tab() {
        let ctx = egui::Context::default();
        let mut offsets = [0.; LAYERS.len()];
        let mut frame = |layer: usize, delta: f32, modifiers: Modifiers| {
            let tab = palette_scroll_tab(layer);
            _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(400., 320.))),
                    modifiers,
                    events: vec![
                        Event::PointerMoved(pos2(50., 50.)),
                        Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: vec2(0., delta),
                            modifiers,
                        },
                    ],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        offsets[tab] = palette_scroll_area(ui, tab, offsets[tab])
                            .show_rows(ui, 39., 100, |ui, rows| {
                                for row in rows {
                                    ui.allocate_exact_size(vec2(45., 39.), Sense::hover())
                                        .1
                                        .on_hover_text(row.to_string());
                                }
                            })
                            .state
                            .offset
                            .y;
                    });
                },
            );
            offsets[tab]
        };
        frame(0, 0., Modifiers::NONE);
        assert_eq!(frame(0, -6., Modifiers::NONE), 9.);
        assert_eq!(frame(0, -6., Modifiers::SHIFT), 39.);
        assert_eq!(frame(1, -6., Modifiers::NONE), 9.);
        assert_eq!(frame(0, 0., Modifiers::NONE), 39.);
        assert_eq!(frame(1, 0., Modifiers::NONE), 9.);
        for (first, second) in [(3, 4), (2, 8)] {
            assert_eq!(frame(first, -6., Modifiers::NONE), 9.);
            assert_eq!(frame(second, 0., Modifiers::NONE), 9.);
            assert_eq!(frame(second, -6., Modifiers::NONE), 18.);
            assert_eq!(frame(first, 0., Modifiers::NONE), 18.);
        }
        assert_eq!(frame(0, 0., Modifiers::NONE), 39.);
    }

    #[test]
    fn control_p_opens_map_properties() {
        let mut canvas = Canvas::new();
        let modifiers = Modifiers {
            ctrl: true,
            command: true,
            ..Modifiers::NONE
        };
        canvas.frame_with_modifiers(
            vec![Event::Key {
                key: Key::P,
                physical_key: Some(Key::P),
                pressed: true,
                repeat: false,
                modifiers,
            }],
            modifiers,
        );
        assert!(matches!(
            canvas.desktop.dialog,
            Some(Dialog::Map {
                creating: false,
                ..
            })
        ));
    }

    #[test]
    fn right_drag_erases_from_the_press_as_one_undo_step() {
        let mut canvas = Canvas::new();
        let start = canvas.bounds.center();
        let end = canvas.desktop.view.screen.center() + vec2(64., 32.);
        let doc = canvas.desktop.doc.as_mut().unwrap();
        let second = doc.map.tile_index(4, 2).unwrap();
        doc.map.tiles[second].gfx[0] = Some(101);

        canvas.pointer(PointerButton::Secondary, start, true);
        canvas.frame(vec![Event::PointerMoved(end)]);
        canvas.pointer(PointerButton::Secondary, end, false);
        let doc = canvas.desktop.doc.as_mut().unwrap();
        assert_eq!(doc.map.tile(2, 2).unwrap().gfx[0], Some(0));
        assert_eq!(doc.map.tile(4, 2).unwrap().gfx[0], Some(0));
        assert!(doc.undo());
        assert_eq!(doc.map.tile(2, 2).unwrap().gfx[0], Some(100));
        assert_eq!(doc.map.tile(4, 2).unwrap().gfx[0], Some(101));
        assert!(!doc.can_undo());
    }

    #[test]
    fn right_click_erases_only_the_active_layer_and_can_be_undone() {
        for (tab, tool) in [
            (0, Tool::Draw),
            (5, Tool::Move),
            (9, Tool::Fill),
            (1, Tool::Draw),
        ] {
            let mut canvas = Canvas::new();
            canvas.desktop.select_layer(tab);
            canvas.desktop.tool = tool;
            let point = canvas.bounds.center();
            canvas.pointer(PointerButton::Secondary, point, true);
            canvas.pointer(PointerButton::Secondary, point, false);
            let doc = canvas.desktop.doc.as_mut().unwrap();
            let tile = doc.map.tile(2, 2).unwrap();
            assert_eq!(tile.gfx[0], Some(if tab == 0 { 0 } else { 100 }));
            assert_eq!(tile.gfx[1], (tab != 1).then_some(20000));
            assert_eq!(tile.gfx[5], (tab != 5).then_some(200));
            assert_eq!(tile.spec, (tab != 9).then_some(14));
            assert!(doc.undo());
            let restored = doc.map.tile(2, 2).unwrap();
            assert_eq!(
                (
                    restored.gfx[0],
                    restored.gfx[1],
                    restored.gfx[5],
                    restored.spec
                ),
                (Some(100), Some(20000), Some(200), Some(14))
            );
        }
    }

    #[test]
    fn clicking_the_map_dismisses_the_entity_menu_before_opening_a_tile() {
        let mut canvas = Canvas::new();
        canvas.desktop.tool = Tool::Entities;
        let point = canvas.bounds.center();
        canvas.pointer(PointerButton::Secondary, point, true);
        canvas.pointer(PointerButton::Secondary, point, false);
        assert!(egui::Popup::is_any_open(&canvas.ctx));

        let outside = point - vec2(16., 8.);
        canvas.pointer(PointerButton::Primary, outside, true);
        canvas.pointer(PointerButton::Primary, outside, false);
        assert!(!egui::Popup::is_any_open(&canvas.ctx));
        assert!(canvas.desktop.dialog.is_none());

        canvas.pointer(PointerButton::Primary, outside, true);
        canvas.pointer(PointerButton::Primary, outside, false);
        assert!(matches!(
            canvas.desktop.dialog,
            Some(Dialog::Entities { .. })
        ));
    }

    #[test]
    fn tab_toggles_the_palette_without_repeating_or_using_it_in_dialogs() {
        let mut canvas = Canvas::new();
        let tab = |pressed| Event::Key {
            key: Key::Tab,
            physical_key: Some(Key::Tab),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        assert!(canvas.desktop.palette_open);
        canvas.frame(vec![tab(true)]);
        assert!(!canvas.desktop.palette_open);
        canvas.frame(vec![tab(true)]);
        assert!(!canvas.desktop.palette_open);
        canvas.frame(vec![tab(false)]);
        canvas.frame(vec![tab(true)]);
        assert!(canvas.desktop.palette_open);
        canvas.frame(vec![tab(false)]);
        canvas.desktop.open_entities((2, 2));
        canvas.frame(vec![tab(true)]);
        assert!(canvas.desktop.palette_open);
    }

    #[test]
    fn entity_menu_targets_the_clicked_tile_and_clipboard_changes_are_undoable() {
        let mut canvas = Canvas::new();
        canvas.desktop.tool = Tool::Entities;
        canvas.desktop.select_layer(1);
        let point = canvas.bounds.center();
        canvas.pointer(PointerButton::Secondary, point, true);
        canvas.pointer(PointerButton::Secondary, point, false);
        assert!(egui::Popup::is_any_open(&canvas.ctx));
        assert_eq!(canvas.desktop.entity_menu_tile, Some((2, 2)));
        canvas.frame(vec![Event::PointerMoved(point + vec2(64., 32.))]);
        assert_eq!(canvas.desktop.entity_menu_tile, Some((2, 2)));
        let doc = canvas.desktop.doc.as_ref().unwrap();
        assert_eq!(doc.map.tile(2, 2).unwrap().gfx[1], Some(20000));
        assert!(!doc.can_undo());

        let sign = eomap_rust::emf::Sign {
            title: "Mailbox".into(),
            message: String::new(),
        };
        let value = Entities {
            sign: Some(sign.clone()),
            npcs: vec![eomap_rust::emf::Npc {
                x: 2,
                y: 2,
                id: 1,
                amount: 1,
                spawn_type: 1,
                spawn_time: 15,
            }],
            ..Entities::default()
        };
        canvas.desktop.set_entities((2, 2), value, true);
        assert_eq!(
            canvas.desktop.entities_at((2, 2)).unwrap().sign,
            Some(sign.clone())
        );
        canvas.desktop.copy_entities((2, 2));
        canvas.desktop.paste_entities((4, 2));
        let copied = canvas.desktop.entities_at((4, 2)).unwrap();
        assert_eq!(copied.sign, Some(sign));
        assert_eq!((copied.npcs[0].x, copied.npcs[0].y), (4, 2));
        canvas
            .desktop
            .set_entities((4, 2), Entities::default(), false);
        assert!(canvas.desktop.entities_at((4, 2)).unwrap().is_empty());
        canvas.desktop.undo();
        assert!(canvas.desktop.entities_at((4, 2)).unwrap() == copied);
        canvas.desktop.undo();
        assert!(canvas.desktop.entities_at((4, 2)).unwrap().is_empty());
    }
}
