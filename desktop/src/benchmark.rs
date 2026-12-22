use std::time::Instant;

use eframe::egui::{Vec2, vec2};

const SAMPLES: usize = 45;

pub struct Benchmark {
    pub adapter: String,
    start: Instant,
    ready_ms: Option<f64>,
    scene_presented: bool,
    last_frame: Instant,
    pub elapsed: Vec<(usize, f64, f64)>,
    origin: Vec2,
    zoom: f32,
    viewport: (u32, u32),
}

impl Benchmark {
    pub fn new(adapter: String) -> Self {
        let now = Instant::now();
        Self {
            adapter,
            start: now,
            last_frame: now,
            ready_ms: None,
            scene_presented: false,
            elapsed: Vec::new(),
            origin: Vec2::ZERO,
            zoom: 1.,
            viewport: (0, 0),
        }
    }

    pub fn prepare(&mut self, view: &mut crate::scene::View, asset_ready: bool, scale: f32) {
        if self.ready_ms.is_none() {
            if !asset_ready || !self.scene_presented {
                return;
            }
            self.ready_ms = Some(self.start.elapsed().as_secs_f64() * 1000.);
            self.last_frame = Instant::now();
            self.origin = view.center;
            self.zoom = view.zoom;
            self.viewport = (
                (view.screen.width() * scale).round() as u32,
                (view.screen.height() * scale).round() as u32,
            );
        }
        let n = self.elapsed.len();
        let tick = (n % SAMPLES) as f32;
        match n / SAMPLES {
            1 => {
                view.zoom_at(self.zoom, view.screen.center());
                view.center =
                    self.origin + vec2((tick / 8.).sin() * 180., (tick / 10.).sin() * 95.);
            }
            2 => {
                view.center = self.origin;
                view.zoom_at(
                    self.zoom * (1. + (tick / 8.).sin() * 0.3),
                    view.screen.center(),
                );
            }
            _ => {}
        }
    }

    pub fn record(&mut self, draw_started: Instant) -> bool {
        self.scene_presented = true;
        if self.ready_ms.is_none() {
            return false;
        }
        let phase = self.elapsed.len() / SAMPLES;
        let now = Instant::now();
        self.elapsed.push((
            phase,
            now.duration_since(self.last_frame).as_secs_f64() * 1000.,
            now.duration_since(draw_started).as_secs_f64() * 1000.,
        ));
        self.last_frame = now;
        self.elapsed.len() >= 3 * SAMPLES
    }

    pub fn finish(&self) {
        let mut phases = serde_json::Map::new();
        for (i, name) in ["idle", "pan", "zoom"].into_iter().enumerate() {
            let mut frame: Vec<_> = self
                .elapsed
                .iter()
                .filter_map(|&(p, t, _)| (p == i).then_some(t))
                .collect();
            let mut draw: Vec<_> = self
                .elapsed
                .iter()
                .filter_map(|&(p, _, t)| (p == i).then_some(t))
                .collect();
            frame.sort_by(f64::total_cmp);
            draw.sort_by(f64::total_cmp);
            phases.insert(
                name.into(),
                serde_json::json!({
                    "frameP50": frame[SAMPLES/2], "frameP95": frame[42], "sceneCpuP95": draw[42],
                }),
            );
        }
        println!(
            "{}",
            serde_json::json!({
                "adapter": self.adapter, "settledMs": self.ready_ms, "physicalViewport": self.viewport, "phases": phases,
            })
        );
    }
}
