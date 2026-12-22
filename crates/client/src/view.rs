//! Камера и геометрия гексов в мировых координатах.
//!
//! Карта лежит в плоскости XZ трёхмерного мира: мировая точка карты `(x, y)` —
//! это `(x, высота, y)`. Камера смотрит на точку `pos` сверху-сбоку под наклоном,
//! с перспективой. `zoom` — сколько пикселей экрана приходится на единицу мира
//! в центре экрана (как было у плоской камеры), поэтому пороги детализации прежние.

use buildastrat_core::Hex;
use macroquad::prelude::*;

pub const HEX: f32 = 48.0;
const MIN_Z: f32 = 0.3;
const MAX_Z: f32 = 2.4;
/// Вертикальный угол обзора.
pub const FOV: f32 = 0.56;

/// Пределы масштаба карты с учётом плотности экрана (телефон).
pub fn min_zoom() -> f32 {
    MIN_Z * crate::gfx::platform_density()
}

thread_local!(static THREE_D: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });

/// Включён ли трёхмерный вид (в нём можно подлететь ближе).
pub fn set_three_d(on: bool) {
    THREE_D.with(|c| c.set(on));
}

pub fn max_zoom() -> f32 {
    let z = if THREE_D.with(|c| c.get()) { 4.0 } else { MAX_Z };
    z * crate::gfx::platform_density()
}

pub struct View {
    pub pos: Vec2,
    pub zoom: f32,
    /// Классическая плоская карта (вид строго сверху, без перспективы).
    pub flat: bool,
}

/// Перевод точки карты в трёхмерную точку на высоте `h`.
pub fn ground(p: Vec2, h: f32) -> Vec3 {
    vec3(p.x, h, p.y)
}

impl View {
    pub fn screen_center() -> Vec2 {
        vec2(screen_width(), screen_height()) * 0.5
    }

    /// Наклон камеры от горизонта: издалека почти сверху, вблизи — ниже, «кинематографичнее».
    pub fn pitch(&self) -> f32 {
        let d = crate::gfx::platform_density();
        let t = (((self.zoom / d).ln() - MIN_Z.ln()) / (4.0f32.ln() - MIN_Z.ln())).clamp(0.0, 1.0);
        (64.0 - 24.0 * t).to_radians()
    }

    /// Расстояние от камеры до точки взгляда.
    pub fn dist(&self) -> f32 {
        screen_height().max(1.0) / (2.0 * self.zoom * (FOV * 0.5).tan())
    }

    pub fn target(&self) -> Vec3 {
        ground(self.pos, 0.0)
    }

    pub fn eye(&self) -> Vec3 {
        let p = self.pitch();
        self.target() + vec3(0.0, p.sin(), p.cos()) * self.dist()
    }

    pub fn view_proj(&self) -> Mat4 {
        let d = self.dist();
        let aspect = screen_width().max(1.0) / screen_height().max(1.0);
        Mat4::perspective_rh_gl(FOV, aspect, d * 0.05, d * 6.0) * Mat4::look_at_rh(self.eye(), self.target(), Vec3::Y)
    }

    /// Экранная точка трёхмерной точки (за камерой — далеко за экраном).
    pub fn project(&self, p: Vec3) -> Vec2 {
        if self.flat {
            return (vec2(p.x, p.z) - self.pos) * self.zoom + Self::screen_center() - vec2(0.0, p.y * self.zoom);
        }
        let c = self.view_proj() * p.extend(1.0);
        if c.w <= 1e-3 {
            return vec2(-1e5, -1e5);
        }
        let n = c.truncate() / c.w;
        vec2((n.x + 1.0) * 0.5 * screen_width(), (1.0 - n.y) * 0.5 * screen_height())
    }

    pub fn w2s(&self, p: Vec2) -> Vec2 {
        self.project(ground(p, 0.0))
    }

    /// Экранная точка над картой на высоте `h`.
    pub fn w2s_h(&self, p: Vec2, h: f32) -> Vec2 {
        self.project(ground(p, h))
    }

    /// Точка карты под экранной точкой (луч из камеры до земли).
    pub fn s2w(&self, s: Vec2) -> Vec2 {
        if self.flat {
            return (s - Self::screen_center()) / self.zoom + self.pos;
        }
        let inv = self.view_proj().inverse();
        let nx = s.x / screen_width().max(1.0) * 2.0 - 1.0;
        let ny = 1.0 - s.y / screen_height().max(1.0) * 2.0;
        let a = inv.project_point3(vec3(nx, ny, -1.0));
        let b = inv.project_point3(vec3(nx, ny, 1.0));
        let d = b - a;
        // луч выше горизонта: берём далёкую точку по направлению взгляда
        let t = if d.y < -1e-6 { -a.y / d.y } else { 1.0 };
        let p = a + d * t.clamp(0.0, 1.0);
        vec2(p.x, p.z)
    }

    /// Пикселей экрана на единицу мира у точки карты (перспектива: ближе — крупнее).
    pub fn ppu(&self, p: Vec2) -> f32 {
        if self.flat {
            return self.zoom;
        }
        let e = self.eye();
        let to = ground(p, 0.0) - e;
        let fwd = (self.target() - e).normalize();
        let depth = to.dot(fwd).max(self.dist() * 0.05);
        self.zoom * self.dist() / depth
    }

    /// Прямоугольник карты, который видно на экране (с запасом `pad`).
    pub fn ground_rect(&self, pad: f32) -> Rect {
        let (w, h) = (screen_width(), screen_height());
        let pts = [vec2(0.0, 0.0), vec2(w, 0.0), vec2(0.0, h), vec2(w, h)].map(|s| self.s2w(s));
        let mn = pts.iter().fold(Vec2::splat(f32::MAX), |a, p| a.min(*p)) - Vec2::splat(pad);
        let mx = pts.iter().fold(Vec2::splat(f32::MIN), |a, p| a.max(*p)) + Vec2::splat(pad);
        Rect::new(mn.x, mn.y, mx.x - mn.x, mx.y - mn.y)
    }

    /// Четыре угла видимой области на земле (для рамки на миникарте): ЛВ, ПВ, ПН, ЛН.
    pub fn ground_quad(&self) -> [Vec2; 4] {
        let (w, h) = (screen_width(), screen_height());
        [vec2(0.0, 0.0), vec2(w, 0.0), vec2(w, h), vec2(0.0, h)].map(|s| self.s2w(s))
    }
}

/// Камера macroquad, которая кладёт обычное 2D-рисование (в координатах карты) на землю:
/// линии, заливки и значки становятся «декалями» на местности в перспективе.
pub struct GroundCam {
    pub m: Mat4,
}

impl GroundCam {
    pub fn new(view: &View, h: f32) -> Self {
        if view.flat {
            // плоская карта: те же экранные координаты, что и у w2s
            let (sw, sh) = (screen_width(), screen_height());
            let t = View::screen_center() - view.pos * view.zoom;
            let m = Mat4::orthographic_rh_gl(0.0, sw, sh, 0.0, -1.0, 1.0) * Mat4::from_scale_rotation_translation(vec3(view.zoom, view.zoom, 1.0), Quat::IDENTITY, vec3(t.x, t.y, 0.0));
            return GroundCam { m };
        }
        // (x, y, z) рисования → (x, h, y) мира
        let to3 = Mat4::from_cols(vec4(1.0, 0.0, 0.0, 0.0), vec4(0.0, 0.0, 1.0, 0.0), vec4(0.0, 0.0, 0.0, 0.0), vec4(0.0, h, 0.0, 1.0));
        GroundCam { m: view.view_proj() * to3 }
    }
}

impl Camera for GroundCam {
    fn matrix(&self) -> Mat4 {
        self.m
    }
    fn depth_enabled(&self) -> bool {
        false
    }
    fn render_pass(&self) -> Option<macroquad::texture::RenderPass> {
        None
    }
    fn viewport(&self) -> Option<(i32, i32, i32, i32)> {
        None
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
