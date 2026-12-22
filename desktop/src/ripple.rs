use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Stroke};
use eomap_rust::render;

use crate::scene::View;

pub type Tile = (i32, i32);

const STEP_SECONDS: f32 = 0.045;
const MAX_TRAVEL: f32 = 1.10;
const FADE_SECONDS: f32 = 0.24;
pub const FRAME_INTERVAL: Duration = Duration::from_millis(16);

pub fn center((width, height): (u16, u16)) -> Tile {
    (i32::from(width) / 2, i32::from(height) / 2)
}

#[derive(Clone, Copy)]
pub struct Ripple {
    origin: Tile,
    elapsed: f32,
    seconds_per_tile: f32,
    travel: f32,
}

impl Ripple {
    pub fn at(origin: Tile, (width, height): (u16, u16), start: Instant, now: Instant) -> Self {
        let dx = origin.0.abs().max((i32::from(width) - 1 - origin.0).abs());
        let dy = origin.1.abs().max((i32::from(height) - 1 - origin.1).abs());
        let radius = (dx as f32).hypot(dy as f32);
        // Scale the wave speed across the entire map so distant tiles keep distinct delays.
        let seconds_per_tile = STEP_SECONDS.min(MAX_TRAVEL / radius.max(1.));
        Self {
            origin,
            elapsed: now.saturating_duration_since(start).as_secs_f32(),
            seconds_per_tile,
            travel: radius * seconds_per_tile,
        }
    }

    fn delay(self, (x, y): Tile) -> f32 {
        let dx = (x - self.origin.0) as f32;
        let dy = (y - self.origin.1) as f32;
        dx.hypot(dy) * self.seconds_per_tile
    }

    pub fn opacity(self, tile: Tile) -> f32 {
        let t = ((self.elapsed - self.delay(tile)) / FADE_SECONDS).clamp(0., 1.);
        t * t * (3. - 2. * t)
    }

    pub fn finished(self) -> bool {
        self.elapsed >= self.travel + FADE_SECONDS
    }
}

pub struct NewMapGrid {
    origin: Tile,
    start: Instant,
    placement: Option<(Tile, Instant)>,
}

impl NewMapGrid {
    pub fn new(origin: Tile, start: Instant) -> Self {
        Self {
            origin,
            start,
            placement: None,
        }
    }

    pub fn placed(&mut self, tile: Tile, now: Instant) {
        self.placement.get_or_insert((tile, now));
    }

    pub fn awaiting_tile(&self) -> bool {
        self.placement.is_none()
    }

    // Returns false when the temporary grid can be discarded.
    pub fn paint(
        &self,
        dimensions: (u16, u16),
        view: View,
        painter: &egui::Painter,
        manual_grid: bool,
        now: Instant,
    ) -> bool {
        let reveal = Ripple::at(
            self.origin,
            dimensions,
            self.start,
            self.placement.map_or(now, |p| p.1),
        );
        let fade = self
            .placement
            .map(|(tile, start)| Ripple::at(tile, dimensions, start, now));
        if manual_grid || fade.is_some_and(Ripple::finished) {
            return false;
        }
        let revealed = reveal.finished();
        if fade.is_some() || !revealed {
            painter.ctx().request_repaint_after(FRAME_INTERVAL);
        }
        let bounds = view.world_bounds();
        let corner = |x, y| render::pick(f64::from(x), f64::from(y));
        let (min_x, _) = corner(bounds.left, bounds.top);
        let (max_x, _) = corner(bounds.right, bounds.bottom);
        let (_, min_y) = corner(bounds.right, bounds.top);
        let (_, max_y) = corner(bounds.left, bounds.bottom);
        let right = i32::from(dimensions.0) - 1;
        let bottom = i32::from(dimensions.1) - 1;
        let mut edges = Vec::new();
        for y in (min_y - 1).max(0)..=(max_y + 1).min(bottom) {
            for x in (min_x - 1).max(0)..=(max_x + 1).min(right) {
                let tile = (x, y);
                let opacity = if revealed { 1. } else { reveal.opacity(tile) }
                    * fade.map_or(1., |wave| 1. - wave.opacity(tile));
                if opacity <= 0. {
                    continue;
                }
                let (px, py) = render::origin(x, y);
                let p = |dx, dy| view.screen((px + dx) as f32, (py + dy) as f32);
                let stroke = Stroke::new(1_f32, Color32::from_gray(100).gamma_multiply(opacity));
                // Shared edges are drawn once. The last row and column close the map border.
                let mut path = vec![p(0, 16), p(32, 0), p(64, 16)];
                if y == bottom {
                    path.insert(0, p(32, 32));
                }
                if x == right {
                    path.push(p(32, 32));
                }
                edges.push(egui::Shape::line(path, stroke));
            }
        }
        painter.extend(edges);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_center_fades_before_the_edges_and_large_waves_finish() {
        let dimensions = (16, 10);
        let origin = center(dimensions);
        let now = Instant::now();
        let wave = Ripple::at(origin, dimensions, now, now + Duration::from_millis(120));
        assert_eq!(origin, (8, 5));
        assert_eq!(wave.opacity(origin), 0.5);
        assert_eq!(wave.opacity((0, 0)), 0.);
        assert_eq!(wave.opacity((7, 5)), wave.opacity((9, 5)));
        assert!(!wave.finished());
        let end = Ripple::at(origin, (252, 252), now, now + Duration::from_millis(1400));
        assert!(end.finished());
        assert_eq!(end.opacity((251, 251)), 1.);
    }

    #[test]
    fn the_grid_uses_the_first_placement_even_when_painting_continues() {
        let start = Instant::now();
        let mut grid = NewMapGrid::new((8, 8), start);
        let placed = start + Duration::from_secs(1);
        grid.placed((3, 4), placed);
        grid.placed((8, 8), placed + Duration::from_millis(60));
        let (tile, time) = grid.placement.unwrap();
        let fade = Ripple::at(tile, (16, 16), time, placed + Duration::from_millis(120));
        assert_eq!(tile, (3, 4));
        assert_eq!(1. - fade.opacity(tile), 0.5);
        assert_eq!(1. - fade.opacity((8, 8)), 1.);
    }

    #[test]
    fn the_wave_keeps_travelling_toward_distant_edges_on_large_maps() {
        let start = Instant::now();
        let now = start + Duration::from_millis(1190);
        let opening = Ripple::at((50, 50), (100, 100), start, now);
        assert_eq!(opening.opacity((50, 0)), 1.);
        let far_corner = opening.opacity((0, 0));
        assert!(far_corner > 0. && far_corner < 1.);
        assert!(!opening.finished());

        let fade = Ripple::at((16, 73), (100, 100), start, now);
        assert_eq!(fade.opacity((99, 73)), 1.);
        let far_corner = fade.opacity((99, 0));
        assert!(far_corner > 0. && far_corner < 1.);
        assert!(!fade.finished());
    }
}
