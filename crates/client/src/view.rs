//! Камера и геометрия гексов в мировых координатах.

use buildastrat_core::Hex;
use macroquad::prelude::*;

pub const HEX: f32 = 48.0;
const MIN_Z: f32 = 0.3;
const MAX_Z: f32 = 2.4;

/// Пределы масштаба карты с учётом плотности экрана (телефон).
pub fn min_zoom() -> f32 {
    MIN_Z * crate::gfx::platform_density()
}

pub fn max_zoom() -> f32 {
    MAX_Z * crate::gfx::platform_density()
}

pub struct View {
    pub pos: Vec2,
    pub zoom: f32,
}

impl View {
    pub fn screen_center() -> Vec2 {
        vec2(screen_width(), screen_height()) * 0.5
    }

    pub fn w2s(&self, p: Vec2) -> Vec2 {
        (p - self.pos) * self.zoom + Self::screen_center()
    }

    pub fn s2w(&self, p: Vec2) -> Vec2 {
        (p - Self::screen_center()) / self.zoom + self.pos
    }
}

pub fn hex_center(h: Hex) -> Vec2 {
    let (x, y) = h.to_pixel(HEX);
    vec2(x, y)
}

/// Угол `i` единичного гекса.
pub fn corner(i: usize) -> Vec2 {
    let (x, y) = Hex::corner_offset(i % 6, 1.0);
    vec2(x, y)
}

/// Центр треугольного слота `i`.
pub fn slot_centroid(i: usize) -> Vec2 {
    (corner(i) + corner(i + 1)) / 3.0
}
