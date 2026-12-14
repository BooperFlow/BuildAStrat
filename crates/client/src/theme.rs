//! Палитра и общие элементы оформления в духе Civilization VI:
//! тёмно-синие панели с золотой окантовкой.

use buildastrat_core::Terrain;
use macroquad::prelude::*;

pub const PANEL: Color = Color::new(0.055, 0.10, 0.16, 0.95);
pub const PANEL_HI: Color = Color::new(0.11, 0.20, 0.30, 0.97);
pub const GILT: Color = Color::new(0.82, 0.69, 0.42, 1.0);
pub const GILT_DIM: Color = Color::new(0.50, 0.42, 0.26, 1.0);
pub const TEXT: Color = Color::new(0.94, 0.92, 0.86, 1.0);
pub const TEXT_DIM: Color = Color::new(0.63, 0.64, 0.62, 1.0);
pub const GOOD: Color = Color::new(0.50, 0.86, 0.45, 1.0);
pub const BAD: Color = Color::new(0.96, 0.42, 0.36, 1.0);
pub const POWER: Color = Color::new(1.0, 0.86, 0.22, 1.0);
pub const WATER: Color = Color::new(0.32, 0.62, 1.0, 1.0);
pub const CRUDE: Color = Color::new(0.18, 0.16, 0.15, 1.0);
pub const FUEL: Color = Color::new(1.0, 0.56, 0.16, 1.0);
pub const COIN: Color = Color::new(1.0, 0.80, 0.26, 1.0);
/// Подсветка союзников.
pub const ALLY: Color = Color::new(0.45, 0.95, 0.55, 1.0);
pub const SCIENCE: Color = Color::new(0.45, 0.8, 1.0, 1.0);
pub const OCEAN: Color = Color::new(0.06, 0.13, 0.21, 1.0);

pub fn rgb(c: [u8; 3]) -> Color {
    Color::from_rgba(c[0], c[1], c[2], 255)
}

pub fn alpha(c: Color, a: f32) -> Color {
    Color::new(c.r, c.g, c.b, a)
}

pub fn shade(c: Color, f: f32) -> Color {
    Color::new((c.r * f).min(1.0), (c.g * f).min(1.0), (c.b * f).min(1.0), c.a)
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::new(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, a.a + (b.a - a.a) * t)
}

pub fn terrain_color(t: Terrain) -> Color {
    let c = match t {
        Terrain::Plains => [122, 158, 74],
        Terrain::Forest => [62, 112, 56],
        Terrain::Hills => [150, 140, 88],
        Terrain::Desert => [214, 192, 128],
        Terrain::Mountains => [118, 112, 108],
        Terrain::Water => [52, 110, 170],
        Terrain::Ocean => [26, 62, 120],
        Terrain::Swamp => [86, 110, 74],
        Terrain::Jungle => [34, 96, 46],
        Terrain::Tundra => [160, 168, 150],
        Terrain::Steppe => [176, 170, 98],
        Terrain::Ice => [228, 236, 242],
    };
    rgb(c)
}

/// Панель с двойной золотой рамкой.
pub fn panel(r: Rect) {
    draw_rectangle(r.x, r.y, r.w, r.h, PANEL);
    draw_rectangle(r.x, r.y, r.w, (r.h * 0.4).min(40.0), Color::new(1.0, 1.0, 1.0, 0.03));
    draw_rectangle_lines(r.x, r.y, r.w, r.h, 2.0, GILT_DIM);
    draw_rectangle_lines(r.x + 3.0, r.y + 3.0, r.w - 6.0, r.h - 6.0, 1.0, alpha(GILT, 0.35));
}
