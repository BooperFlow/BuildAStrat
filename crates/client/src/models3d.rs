//! Трёхмерные модели из простых тел: здания по видам, юниты, транспорт, декор местности.
//! Всё в мировых единицах; `k` — масштаб модели (радиус слота ≈ 12 единиц).

use crate::scene3d::{shade_c, Mb3};
use buildastrat_core::{BuildingKind, Terrain, UnitKind};
use macroquad::prelude::*;

const CONCRETE: Color = Color::new(0.74, 0.72, 0.68, 1.0);
const CONCRETE_D: Color = Color::new(0.56, 0.55, 0.53, 1.0);
const BRICK: Color = Color::new(0.64, 0.36, 0.27, 1.0);
const ROOF: Color = Color::new(0.34, 0.31, 0.31, 1.0);
const TILE: Color = Color::new(0.66, 0.30, 0.22, 1.0);
const GLASS: Color = Color::new(0.42, 0.60, 0.74, 1.0);
const METAL: Color = Color::new(0.56, 0.58, 0.62, 1.0);
const DARK: Color = Color::new(0.20, 0.20, 0.22, 1.0);
const WOOD: Color = Color::new(0.50, 0.35, 0.20, 1.0);
const WHITEISH: Color = Color::new(0.90, 0.89, 0.85, 1.0);
const OLIVE: Color = Color::new(0.36, 0.40, 0.25, 1.0);
const NAVY: Color = Color::new(0.52, 0.55, 0.58, 1.0);

fn mixc(a: Color, b: Color, t: f32) -> Color {
    Color::new(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, 1.0)
}

/// Локальная система координат модели: начало, поворот вокруг вертикали, масштаб.
#[derive(Clone, Copy)]
pub struct Tf {
    pub o: Vec3,
    pub rot: f32,
    pub k: f32,
}

impl Tf {
    pub fn new(o: Vec3, rot: f32, k: f32) -> Self {
        Tf { o, rot, k }
    }

    /// Точка в локальных координатах (x — вперёд, y — вверх, z — вбок).
    pub fn p(&self, x: f32, y: f32, z: f32) -> Vec3 {
        let (s, c) = self.rot.sin_cos();
        self.o + vec3(x * c - z * s, y, x * s + z * c) * self.k
    }

    pub fn bx(&self, mb: &mut Mb3, x: f32, y: f32, z: f32, sx: f32, sy: f32, sz: f32, col: Color) {
        mb.bx(self.p(x, y, z), vec3(sx, sy, sz) * self.k, self.rot, col);
    }

    pub fn bx_top(&self, mb: &mut Mb3, x: f32, y: f32, z: f32, sx: f32, sy: f32, sz: f32, col: Color, top: Color) {
        mb.box_shaded(self.p(x, y, z), vec3(sx, sy, sz) * self.k, self.rot, col, top);
    }

    pub fn gable(&self, mb: &mut Mb3, x: f32, y: f32, z: f32, sx: f32, h: f32, sz: f32, col: Color) {
        mb.gable(self.p(x, y, z), vec3(sx, h, sz) * self.k, self.rot, col);
    }

    pub fn cyl(&self, mb: &mut Mb3, x: f32, y: f32, z: f32, r: f32, h: f32, n: usize, col: Color) {
        mb.cyl(self.p(x, y, z), r * self.k, h * self.k, n, col);
    }

    pub fn cone(&self, mb: &mut Mb3, x: f32, y: f32, z: f32, r0: f32, r1: f32, h: f32, n: usize, col: Color) {
        mb.cone(self.p(x, y, z), r0 * self.k, r1 * self.k, h * self.k, n, self.rot, col);
    }

    pub fn lathe(&self, mb: &mut Mb3, x: f32, y: f32, z: f32, prof: &[(f32, f32)], n: usize, col: Color) {
        let p: Vec<(f32, f32)> = prof.iter().map(|(r, h)| (r * self.k, h * self.k)).collect();
        mb.lathe(self.p(x, y, z), &p, n, col, true);
    }

    pub fn dome(&self, mb: &mut Mb3, x: f32, y: f32, z: f32, r: f32, col: Color) {
        mb.dome(self.p(x, y, z), r * self.k, 10, col);
    }

    pub fn ball(&self, mb: &mut Mb3, x: f32, y: f32, z: f32, r: f32, col: Color) {
        mb.ball(self.p(x, y, z), r * self.k, col);
    }

    pub fn beam(&self, mb: &mut Mb3, a: (f32, f32, f32), b: (f32, f32, f32), w: f32, col: Color) {
        mb.beam(self.p(a.0, a.1, a.2), self.p(b.0, b.1, b.2), w * self.k, col);
    }

    /// Флаг на шесте.
    pub fn flag(&self, mb: &mut Mb3, x: f32, y: f32, z: f32, h: f32, col: Color, t: f32) {
        self.beam(mb, (x, y, z), (x, y + h, z), 0.12, DARK);
        let wave = (t * 3.0 + x).sin() * 0.25;
        let (a, b) = (self.p(x, y + h, z), self.p(x, y + h * 0.72, z));
        let tip = self.p(x + 1.6, y + h * 0.86, z + wave);
        mb.tri(a, b, tip, col);
        mb.tri(a, tip, b, col);
    }
}

/// Окна — тёмные полоски на фасаде (по обе длинные стороны).
fn windows(mb: &mut Mb3, t: &Tf, x: f32, z: f32, sx: f32, sz: f32, floors: usize, y0: f32, fh: f32) {
    for f in 0..floors {
        let y = y0 + f as f32 * fh + fh * 0.35;
        t.bx(mb, x, y, z, sx * 1.02, fh * 0.32, sz * 0.8, GLASS);
        t.bx(mb, x, y, z, sx * 0.8, fh * 0.32, sz * 1.02, GLASS);
    }
}

/// Здание в слоте. `t` — время (анимация), `own` — цвет владельца.
pub fn building(mb: &mut Mb3, kind: BuildingKind, base: Vec3, rot: f32, k: f32, own: Color, time: f32, seed: u32) {
    let t = Tf::new(base, rot, k);
    let accent = own;
    use BuildingKind as B;
    match kind {
        B::CityHall => city_hall(mb, base, k * 1.6, own, time),
        B::Town => town(mb, base, k * 1.6, own, time, seed),
        B::Housing => {
            for (dx, dz, r) in [(-3.0, -2.5, 0.0), (3.0, -2.0, 0.3), (0.0, 3.2, -0.2)] {
                let h = Tf::new(t.p(dx, 0.0, dz), rot + r, k);
                h.bx(mb, 0.0, 0.0, 0.0, 4.6, 3.6, 3.8, WHITEISH);
                h.gable(mb, 0.0, 3.6, 0.0, 4.6, 2.4, 3.8, TILE);
                h.bx(mb, 0.0, 0.9, 0.0, 4.7, 1.0, 1.2, GLASS);
            }
            t.bx(mb, 6.0, 0.0, 4.0, 0.6, 0.6, 0.6, accent);
        }
        B::Barracks => {
            for dz in [-2.8, 2.8] {
                t.bx(mb, 0.0, 0.0, dz, 11.0, 2.8, 3.6, Color::new(0.62, 0.56, 0.44, 1.0));
                t.gable(mb, 0.0, 2.8, dz, 11.0, 1.4, 3.6, ROOF);
            }
            t.bx(mb, 0.0, 0.0, 0.0, 1.0, 0.3, 1.0, accent);
        }
        B::PanelBlock => {
            t.bx_top(mb, 0.0, 0.0, 0.0, 11.0, 14.0, 5.0, Color::new(0.80, 0.78, 0.72, 1.0), CONCRETE_D);
            windows(mb, &t, 0.0, 0.0, 11.0, 5.0, 5, 0.0, 2.8);
            t.bx(mb, 0.0, 14.0, 0.0, 3.0, 1.0, 2.0, CONCRETE_D);
            t.bx(mb, -4.0, 14.0, 0.0, 2.0, 0.4, 5.0, accent);
        }
        B::Skyscraper => {
            t.bx_top(mb, 0.0, 0.0, 0.0, 6.5, 30.0, 6.5, GLASS, CONCRETE_D);
            for f in 0..10 {
                t.bx(mb, 0.0, 2.0 + f as f32 * 3.0, 0.0, 6.7, 0.5, 6.7, CONCRETE);
            }
            t.bx(mb, 0.0, 30.0, 0.0, 4.5, 3.0, 4.5, CONCRETE);
            t.beam(mb, (0.0, 33.0, 0.0), (0.0, 39.0, 0.0), 0.3, METAL);
            t.bx(mb, 0.0, 33.0, 0.0, 4.6, 0.5, 4.6, accent);
        }
        B::Office => {
            t.bx_top(mb, 0.0, 0.0, 0.0, 8.0, 16.0, 7.0, Color::new(0.70, 0.74, 0.78, 1.0), CONCRETE_D);
            windows(mb, &t, 0.0, 0.0, 8.0, 7.0, 5, 0.0, 3.0);
            t.bx(mb, 0.0, 16.0, 0.0, 8.2, 0.6, 7.2, accent);
        }
        B::University | B::ResearchLab => {
            t.bx_top(mb, 0.0, 0.0, 0.0, 12.0, 6.0, 7.0, Color::new(0.86, 0.82, 0.72, 1.0), ROOF);
            windows(mb, &t, 0.0, 0.0, 12.0, 7.0, 2, 0.0, 3.0);
            if kind == B::University {
                // колоннада и фронтон
                for z in [-3.0, -1.5, 0.0, 1.5, 3.0] {
                    t.cyl(mb, 6.6, 0.0, z, 0.35, 6.0, 6, WHITEISH);
                }
                t.bx(mb, 6.6, 6.0, 0.0, 1.6, 0.8, 7.4, WHITEISH);
                t.dome(mb, 0.0, 6.0, 0.0, 2.6, Color::new(0.45, 0.62, 0.55, 1.0));
            } else {
                t.dome(mb, -2.0, 6.0, 0.0, 3.0, WHITEISH);
                t.beam(mb, (3.0, 6.0, 2.0), (3.0, 10.0, 2.0), 0.3, METAL);
                t.cone(mb, 3.0, 10.0, 2.0, 1.6, 0.0, -1.0, 8, METAL);
            }
            t.bx(mb, -6.0, 6.0, -3.5, 0.6, 0.6, 0.6, accent);
        }
        B::PowerPlant | B::CoalPlant | B::Chp => {
            t.bx_top(mb, -1.0, 0.0, 0.0, 10.0, 7.0, 8.0, BRICK, ROOF);
            t.gable(mb, -1.0, 7.0, 0.0, 10.0, 1.6, 8.0, ROOF);
            for (i, z) in [-2.0f32, 2.0].iter().enumerate() {
                if kind == B::Chp && i == 1 {
                    continue;
                }
                t.lathe(mb, 5.0, 0.0, *z, &[(1.3, 0.0), (0.9, 18.0)], 8, CONCRETE);
                t.cyl(mb, 5.0, 15.5, *z, 0.95, 1.0, 8, Color::new(0.8, 0.2, 0.15, 1.0));
                smoke(mb, t.p(5.0, 18.5, *z), k, time, seed + i as u32, if kind == B::CoalPlant { 0.25 } else { 0.55 });
            }
            if kind == B::Chp {
                // трубы тепла
                t.beam(mb, (-6.0, 1.5, 3.0), (-6.0, 1.5, -3.0), 0.8, METAL);
            }
            if kind == B::CoalPlant {
                t.cone(mb, -5.0, 0.0, 4.5, 3.0, 0.0, 2.5, 7, DARK);
            }
            t.bx(mb, -1.0, 8.6, 0.0, 10.2, 0.3, 1.0, accent);
        }
        B::NuclearPlant => {
            for z in [-3.2f32, 3.2] {
                t.lathe(mb, 2.5, 0.0, z, &[(4.0, 0.0), (2.6, 8.0), (2.4, 11.0), (2.8, 14.0)], 14, CONCRETE);
                smoke(mb, t.p(2.5, 14.5, z), k * 1.4, time, seed + z as u32, 0.9);
            }
            t.cyl(mb, -4.5, 0.0, 0.0, 2.8, 5.0, 12, WHITEISH);
            t.dome(mb, -4.5, 5.0, 0.0, 2.8, WHITEISH);
            t.bx(mb, -4.5, 0.0, 3.8, 3.0, 3.0, 2.0, accent);
        }
        B::SolarPlant => {
            for i in 0..3 {
                for j in 0..2 {
                    let (x, z) = (-4.5 + i as f32 * 4.5, -2.8 + j as f32 * 5.6);
                    let a = t.p(x - 1.8, 0.6, z - 2.0);
                    let b = t.p(x + 1.8, 0.6, z - 2.0);
                    let c = t.p(x + 1.8, 2.4, z + 2.0);
                    let d = t.p(x - 1.8, 2.4, z + 2.0);
                    mb.quad(a, b, c, d, Color::new(0.14, 0.22, 0.40, 1.0));
                    mb.quad(d, c, b, a, DARK);
                    t.beam(mb, (x, 0.0, z), (x, 1.5, z), 0.25, METAL);
                }
            }
            t.bx(mb, 6.5, 0.0, 0.0, 1.4, 1.4, 1.4, accent);
        }
        B::WindPlant => {
            for (i, (x, z)) in [(-3.5f32, -2.5f32), (3.5, 0.5), (-1.0, 4.0)].iter().enumerate() {
                let h = 15.0;
                t.lathe(mb, *x, 0.0, *z, &[(0.45, 0.0), (0.22, h)], 6, WHITEISH);
                t.bx(mb, *x, h - 0.4, *z, 1.6, 0.9, 0.8, WHITEISH);
                let hub = t.p(*x + 0.9, h, *z);
                let spin = time * 2.2 + i as f32 * 2.1;
                for b in 0..3 {
                    let a = spin + b as f32 * std::f32::consts::TAU / 3.0;
                    let (s, c) = a.sin_cos();
                    // лопасть в вертикальной плоскости, поперёк ветра
                    let side = Tf::new(hub, rot, k);
                    let tip = side.p(0.0, c * 6.5, s * 6.5) - hub + hub;
                    let w = side.p(0.0, c * 1.2 - s * 0.5, s * 1.2 + c * 0.5) - hub + hub;
                    mb.tri(hub, w, tip, WHITEISH);
                    mb.tri(hub, tip, w, WHITEISH);
                }
            }
            t.bx(mb, 5.0, 0.0, -4.0, 1.2, 1.2, 1.2, accent);
        }
        B::HydroPlant | B::HydroDam => {
            // плотина поперёк реки
            t.bx_top(mb, 0.0, -3.0, 0.0, 3.0, 9.0, 13.0, CONCRETE, CONCRETE_D);
            for z in [-4.0, 0.0, 4.0] {
                t.bx(mb, 1.6, -3.0, z, 0.6, 6.0, 1.6, Color::new(0.72, 0.85, 0.95, 0.9));
            }
            t.bx(mb, -3.0, 0.0, 4.5, 4.0, 4.0, 4.0, BRICK);
            t.gable(mb, -3.0, 4.0, 4.5, 4.0, 1.4, 4.0, accent);
        }
        B::WaterPump => {
            t.cyl(mb, 2.0, 0.0, 0.0, 3.0, 4.0, 12, Color::new(0.40, 0.58, 0.82, 1.0));
            t.cone(mb, 2.0, 4.0, 0.0, 3.1, 0.0, 1.2, 12, METAL);
            t.bx(mb, -4.0, 0.0, 0.0, 4.0, 3.4, 4.0, BRICK);
            t.gable(mb, -4.0, 3.4, 0.0, 4.0, 1.4, 4.0, accent);
            t.beam(mb, (-2.0, 1.0, 0.0), (-1.0, 1.0, 0.0), 0.7, METAL);
        }
        B::OilWell => {
            // станок-качалка кивает
            let nod = (time * 1.8 + seed as f32).sin() * 0.35;
            t.bx(mb, 0.0, 0.0, 0.0, 9.0, 0.6, 3.0, CONCRETE_D);
            t.beam(mb, (0.0, 0.6, -1.0), (0.0, 6.0, 0.0), 0.4, DARK);
            t.beam(mb, (0.0, 0.6, 1.0), (0.0, 6.0, 0.0), 0.4, DARK);
            let (s, c) = nod.sin_cos();
            let a = (0.0 - 5.0 * c, 6.0 - 5.0 * s, 0.0);
            let b = (0.0 + 4.0 * c, 6.0 + 4.0 * s, 0.0);
            t.beam(mb, a, b, 0.8, Color::new(0.85, 0.65, 0.15, 1.0));
            t.bx(mb, a.0 - 0.6, a.1 - 1.0, 0.0, 1.0, 2.0, 1.2, DARK);
            t.beam(mb, (a.0 - 0.6, a.1 - 1.0, 0.0), (a.0 - 0.6, 0.6, 0.0), 0.2, METAL);
            t.cyl(mb, 4.0, 0.6, 0.0, 1.4, 1.2, 8, DARK);
            t.cyl(mb, -4.0, 0.0, 3.5, 1.8, 3.0, 10, accent);
        }
        B::Refinery => {
            for (x, z) in [(-4.0f32, -3.0f32), (-4.0, 3.0)] {
                t.cyl(mb, x, 0.0, z, 2.4, 3.4, 12, WHITEISH);
            }
            t.lathe(mb, 2.0, 0.0, -2.0, &[(1.1, 0.0), (1.1, 13.0)], 8, METAL);
            t.lathe(mb, 4.5, 0.0, 1.5, &[(0.8, 0.0), (0.8, 10.0)], 8, METAL);
            t.beam(mb, (2.0, 8.0, -2.0), (4.5, 8.0, 1.5), 0.35, DARK);
            t.beam(mb, (-4.0, 1.5, -3.0), (2.0, 1.5, -2.0), 0.35, DARK);
            // факел
            let fl = 0.7 + (time * 9.0 + seed as f32).sin() * 0.2;
            t.beam(mb, (6.0, 0.0, -3.5), (6.0, 11.0, -3.5), 0.25, METAL);
            t.cone(mb, 6.0, 11.0, -3.5, 0.6, 0.0, 2.0 * fl, 5, Color::new(1.0, 0.6, 0.12, 1.0));
            t.cyl(mb, -4.0, 3.4, -3.0, 2.45, 0.3, 12, accent);
        }
        B::Mine => {
            // копёр, отвал, вагонетка
            t.beam(mb, (-1.5, 0.0, -1.5), (0.0, 10.0, 0.0), 0.4, Color::new(0.55, 0.2, 0.15, 1.0));
            t.beam(mb, (-1.5, 0.0, 1.5), (0.0, 10.0, 0.0), 0.4, Color::new(0.55, 0.2, 0.15, 1.0));
            t.beam(mb, (2.5, 0.0, 0.0), (0.0, 10.0, 0.0), 0.4, Color::new(0.55, 0.2, 0.15, 1.0));
            t.cyl(mb, 0.0, 9.6, 0.0, 1.0, 0.4, 8, DARK);
            t.bx(mb, -1.5, 0.0, 4.0, 4.0, 3.0, 3.0, BRICK);
            t.cone(mb, 4.0, 0.0, -3.5, 3.6, 0.6, 3.2, 7, Color::new(0.30, 0.28, 0.27, 1.0));
            t.bx(mb, -4.5, 0.0, -3.0, 1.0, 1.0, 1.0, accent);
        }
        B::SteelMill => {
            t.bx_top(mb, -2.0, 0.0, 0.0, 9.0, 6.0, 8.0, Color::new(0.48, 0.42, 0.38, 1.0), ROOF);
            t.lathe(mb, 4.0, 0.0, -1.5, &[(2.2, 0.0), (1.6, 6.0), (1.0, 12.0)], 8, DARK);
            t.cyl(mb, 4.0, 3.0, -1.5, 2.0, 0.6, 8, Color::new(1.0, 0.45, 0.1, 1.0));
            t.lathe(mb, 3.0, 0.0, 3.0, &[(0.7, 0.0), (0.7, 15.0)], 8, BRICK);
            smoke(mb, t.p(3.0, 15.5, 3.0), k, time, seed, 0.3);
            t.bx(mb, -2.0, 6.0, 0.0, 9.2, 0.4, 1.0, accent);
        }
        B::MilitaryFactory => {
            // пилообразная крыша
            t.bx(mb, 0.0, 0.0, 0.0, 12.0, 4.5, 9.0, Color::new(0.50, 0.52, 0.44, 1.0));
            for i in 0..4 {
                let x = -4.5 + i as f32 * 3.0;
                let (a, b, c, d) = (t.p(x - 1.5, 4.5, -4.5), t.p(x - 1.5, 4.5, 4.5), t.p(x + 1.5, 6.8, 4.5), t.p(x + 1.5, 6.8, -4.5));
                mb.quad(b, a, d, c, ROOF);
                mb.quad(t.p(x + 1.5, 4.5, -4.5), d, c, t.p(x + 1.5, 4.5, 4.5), GLASS);
            }
            t.lathe(mb, 5.0, 0.0, 3.5, &[(0.7, 0.0), (0.6, 12.0)], 8, BRICK);
            t.bx(mb, -6.2, 0.0, 0.0, 0.3, 3.0, 4.0, accent);
        }
        B::MilitaryBase => {
            // ограда, казарма, плац, флаг
            for (a, b) in [((-6.0, -6.0), (6.0, -6.0)), ((6.0, -6.0), (6.0, 6.0)), ((6.0, 6.0), (-6.0, 6.0)), ((-6.0, 6.0), (-6.0, -6.0))] {
                t.beam(mb, (a.0, 1.0, a.1), (b.0, 1.0, b.1), 0.5, OLIVE);
            }
            t.bx(mb, -2.0, 0.0, -2.0, 7.0, 3.0, 3.4, Color::new(0.48, 0.50, 0.36, 1.0));
            t.gable(mb, -2.0, 3.0, -2.0, 7.0, 1.4, 3.4, Color::new(0.30, 0.34, 0.22, 1.0));
            t.bx(mb, 2.5, 0.0, 3.0, 3.0, 2.0, 2.6, Color::new(0.48, 0.50, 0.36, 1.0));
            t.flag(mb, 4.0, 0.0, -3.5, 9.0, own, time);
        }
        B::SupplyDepot => {
            for (x, z, h) in [(-3.0, -2.0, 2.0), (-1.0, -2.0, 2.0), (-2.0, 0.5, 1.6), (2.0, 2.5, 2.2), (3.5, -2.5, 1.8)] {
                t.bx(mb, x, 0.0, z, 1.8, h, 1.8, if h > 1.9 { WOOD } else { OLIVE });
            }
            t.bx(mb, 2.5, 0.0, -1.0, 4.0, 2.4, 3.0, OLIVE);
            t.gable(mb, 2.5, 2.4, -1.0, 4.0, 1.6, 3.0, Color::new(0.30, 0.34, 0.22, 1.0));
            t.flag(mb, -4.5, 0.0, 3.5, 6.0, own, time);
        }
        B::Bunker => {
            t.lathe(mb, 0.0, 0.0, 0.0, &[(5.0, 0.0), (4.6, 1.6), (3.0, 3.2), (0.0, 3.6)], 8, CONCRETE_D);
            t.bx(mb, 4.0, 1.3, 0.0, 1.2, 0.5, 3.0, DARK);
            t.bx(mb, 0.0, 3.4, 0.0, 1.0, 0.3, 1.0, accent);
        }
        B::AirDefense => {
            t.cyl(mb, 0.0, 0.0, 0.0, 4.0, 1.0, 8, CONCRETE_D);
            t.bx(mb, 0.0, 1.0, 0.0, 3.0, 1.6, 2.4, OLIVE);
            let aim = (time * 0.4 + seed as f32).sin() * 0.8;
            let gt = Tf::new(t.p(0.0, 2.2, 0.0), rot + aim, k);
            gt.beam(mb, (0.0, 0.0, -0.5), (5.0, 4.5, -0.5), 0.3, DARK);
            gt.beam(mb, (0.0, 0.0, 0.5), (5.0, 4.5, 0.5), 0.3, DARK);
            t.bx(mb, -3.0, 1.0, 2.5, 1.0, 0.4, 1.0, accent);
        }
        B::CoastalBattery => {
            t.bx_top(mb, 0.0, 0.0, 0.0, 9.0, 2.2, 7.0, CONCRETE_D, CONCRETE);
            t.cyl(mb, 0.0, 2.2, 0.0, 2.4, 1.6, 10, METAL);
            t.beam(mb, (1.5, 3.0, 0.0), (8.5, 3.6, 0.0), 0.7, DARK);
            t.bx(mb, -3.5, 2.2, 2.5, 1.0, 0.5, 1.0, accent);
        }
        B::Abm => {
            t.cyl(mb, -3.0, 0.0, 0.0, 1.2, 4.0, 8, CONCRETE);
            let spin = time * 0.6;
            let d = Tf::new(t.p(-3.0, 4.5, 0.0), spin, k);
            d.lathe(mb, 0.0, 0.0, 0.0, &[(0.4, 0.0), (3.0, 1.6)], 10, WHITEISH);
            for z in [-1.0, 1.0] {
                t.beam(mb, (2.0, 0.6, z * 2.0), (4.5, 6.5, z * 2.0), 0.9, Color::new(0.85, 0.85, 0.82, 1.0));
            }
            t.bx(mb, 3.0, 0.0, 0.0, 4.0, 1.0, 6.0, OLIVE);
            t.bx(mb, 3.0, 1.0, 0.0, 0.8, 0.4, 0.8, accent);
        }
        B::MissileSilo => {
            t.cyl(mb, 0.0, 0.0, 0.0, 4.2, 0.8, 14, CONCRETE_D);
            t.cyl(mb, 0.0, 0.8, 0.0, 2.6, 0.3, 14, DARK);
            for a in 0..2 {
                let z = if a == 0 { -1.3 } else { 1.3 };
                t.bx(mb, 0.0, 1.1, z, 5.0, 0.3, 2.4, Color::new(0.6, 0.6, 0.55, 1.0));
            }
            t.bx(mb, 4.5, 0.0, 3.0, 2.5, 2.0, 2.0, CONCRETE);
            t.bx(mb, 0.0, 1.4, 0.0, 1.2, 0.2, 5.0, Color::new(0.9, 0.75, 0.1, 1.0));
            t.bx(mb, 4.5, 2.0, 3.0, 2.6, 0.3, 2.1, accent);
        }
        B::Shipyard => {
            t.bx(mb, 0.0, -2.0, 0.0, 12.0, 2.4, 5.0, CONCRETE_D);
            // корпус на стапеле
            t.bx(mb, 0.0, 0.4, 0.0, 8.0, 1.6, 2.4, Color::new(0.55, 0.25, 0.20, 1.0));
            t.beam(mb, (-5.0, 0.0, -3.0), (-5.0, 12.0, -3.0), 0.6, Color::new(0.95, 0.75, 0.15, 1.0));
            t.beam(mb, (-5.0, 12.0, -3.0), (3.0, 12.0, -1.0), 0.5, Color::new(0.95, 0.75, 0.15, 1.0));
            t.beam(mb, (3.0, 12.0, -1.0), (3.0, 4.0, -1.0), 0.1, DARK);
            t.bx(mb, -4.5, 0.0, 4.0, 4.0, 3.0, 3.0, accent);
        }
        B::Port => {
            t.bx(mb, 2.0, -2.0, 0.0, 6.0, 2.4, 12.0, CONCRETE_D);
            for (i, z) in [-3.5f32, -0.5, 2.5].iter().enumerate() {
                let c = [Color::new(0.75, 0.25, 0.2, 1.0), Color::new(0.2, 0.45, 0.7, 1.0), own][i];
                t.bx(mb, -2.5, 0.0, *z, 3.6, 1.6, 2.4, c);
                t.bx(mb, -2.5, 1.6, *z + 0.2, 3.6, 1.6, 2.0, shade_c(c, 0.8));
            }
            t.beam(mb, (3.5, 0.4, -4.0), (3.5, 11.0, -4.0), 0.6, Color::new(0.9, 0.45, 0.1, 1.0));
            t.beam(mb, (3.5, 11.0, -4.0), (8.0, 10.0, -4.0), 0.5, Color::new(0.9, 0.45, 0.1, 1.0));
        }
        B::Fishery => {
            t.bx(mb, 3.0, -1.0, 0.0, 7.0, 1.4, 1.6, WOOD);
            for x in [0.5, 3.0, 5.5] {
                t.beam(mb, (x, -3.0, 0.7), (x, 0.4, 0.7), 0.3, WOOD);
            }
            t.bx(mb, -3.0, 0.0, 0.0, 4.0, 2.6, 3.4, Color::new(0.55, 0.62, 0.68, 1.0));
            t.gable(mb, -3.0, 2.6, 0.0, 4.0, 1.4, 3.4, accent);
            boat(mb, &Tf::new(t.p(4.0, -3.0, 3.0), rot, k * 0.6), own);
        }
        B::Warehouse => {
            t.bx(mb, 0.0, 0.0, 0.0, 11.0, 4.0, 7.0, Color::new(0.64, 0.60, 0.52, 1.0));
            // полукруглая крыша
            let n = 6;
            for i in 0..n {
                let (a0, a1) = (i as f32 / n as f32 * std::f32::consts::PI, (i + 1) as f32 / n as f32 * std::f32::consts::PI);
                let (z0, y0, z1, y1) = (a0.cos() * 3.5, a0.sin() * 2.2 + 4.0, a1.cos() * 3.5, a1.sin() * 2.2 + 4.0);
                mb.quad(t.p(-5.5, y0, z0), t.p(-5.5, y1, z1), t.p(5.5, y1, z1), t.p(5.5, y0, z0), METAL);
            }
            t.bx(mb, 5.55, 0.0, 0.0, 0.2, 3.0, 3.0, accent);
        }
        B::Farm => {
            // поля полосами, амбар, силос
            for i in 0..4 {
                let c = [Color::new(0.78, 0.68, 0.30, 1.0), Color::new(0.45, 0.60, 0.25, 1.0)][i % 2];
                t.bx(mb, -3.0 + i as f32 * 2.4, 0.0, -2.0, 2.2, 0.35, 8.0, c);
            }
            t.bx(mb, 5.0, 0.0, -2.0, 3.6, 3.0, 4.0, Color::new(0.65, 0.18, 0.14, 1.0));
            t.gable(mb, 5.0, 3.0, -2.0, 3.6, 1.6, 4.0, ROOF);
            t.cyl(mb, 5.0, 0.0, 3.2, 1.2, 5.0, 8, METAL);
            t.dome(mb, 5.0, 5.0, 3.2, 1.2, own);
        }
        B::Airfield => {
            t.bx(mb, 0.0, 0.0, 0.0, 22.0, 0.25, 3.6, Color::new(0.30, 0.30, 0.32, 1.0));
            for i in 0..5 {
                t.bx(mb, -8.0 + i as f32 * 4.0, 0.25, 0.0, 1.8, 0.05, 0.3, WHITEISH);
            }
            // ангар полукругом
            let n = 6;
            for i in 0..n {
                let (a0, a1) = (i as f32 / n as f32 * std::f32::consts::PI, (i + 1) as f32 / n as f32 * std::f32::consts::PI);
                let (x0, y0, x1, y1) = (a0.cos() * 3.0, a0.sin() * 3.0, a1.cos() * 3.0, a1.sin() * 3.0);
                mb.quad(t.p(x0 - 2.0, y0, 7.5), t.p(x1 - 2.0, y1, 7.5), t.p(x1 - 2.0, y1, 3.5), t.p(x0 - 2.0, y0, 3.5), Color::new(0.48, 0.52, 0.42, 1.0));
            }
            t.bx(mb, 6.0, 0.0, 5.0, 1.6, 6.0, 1.6, CONCRETE);
            t.bx(mb, 6.0, 6.0, 5.0, 2.4, 1.4, 2.4, GLASS);
            t.flag(mb, 8.0, 0.0, 3.5, 4.0, own, time);
        }
        B::RailStation => {
            t.bx(mb, 0.0, 0.0, 0.0, 12.0, 1.0, 4.0, CONCRETE_D);
            for x in [-5.0, 0.0, 5.0] {
                t.beam(mb, (x, 1.0, 1.5), (x, 4.0, 1.5), 0.35, METAL);
            }
            t.bx(mb, 0.0, 4.0, 0.5, 13.0, 0.4, 4.0, accent);
            t.bx(mb, 0.0, 1.0, -1.0, 6.0, 3.0, 2.0, BRICK);
        }
    }
}

/// Мэрия: дворец с колоннадой, куполом и флагом.
pub fn city_hall(mb: &mut Mb3, base: Vec3, k: f32, own: Color, time: f32) {
    let t = Tf::new(base, 0.0, k);
    t.bx_top(mb, 0.0, 0.0, 0.0, 15.0, 1.0, 11.0, CONCRETE, CONCRETE);
    t.bx_top(mb, 0.0, 0.8, 0.0, 13.0, 6.0, 9.0, Color::new(0.90, 0.86, 0.76, 1.0), ROOF);
    for i in 0..6 {
        t.cyl(mb, -5.0 + i as f32 * 2.0, 0.8, 5.0, 0.42, 5.6, 6, WHITEISH);
    }
    t.bx(mb, 0.0, 6.4, 5.0, 12.4, 0.8, 1.4, WHITEISH);
    // фронтон
    let (a, b, c) = (t.p(-6.2, 7.2, 5.6), t.p(6.2, 7.2, 5.6), t.p(0.0, 9.4, 5.6));
    mb.tri(a, b, c, WHITEISH);
    mb.quad(t.p(-6.2, 7.2, 5.6), t.p(0.0, 9.4, 5.6), t.p(0.0, 9.4, -4.5), t.p(-6.2, 7.2, -4.5), ROOF);
    mb.quad(t.p(0.0, 9.4, 5.6), t.p(6.2, 7.2, 5.6), t.p(6.2, 7.2, -4.5), t.p(0.0, 9.4, -4.5), ROOF);
    // барабан и купол
    t.cyl(mb, 0.0, 6.8, -1.0, 3.0, 3.0, 14, Color::new(0.90, 0.86, 0.76, 1.0));
    t.dome(mb, 0.0, 9.8, -1.0, 3.1, Color::new(0.45, 0.66, 0.58, 1.0));
    t.flag(mb, 0.0, 12.6, -1.0, 4.5, own, time);
    // ступени
    t.bx(mb, 0.0, 0.0, 6.4, 6.0, 0.5, 2.0, CONCRETE);
}

/// Дочерний город: домики вокруг ратуши с башней.
pub fn town(mb: &mut Mb3, base: Vec3, k: f32, own: Color, time: f32, seed: u32) {
    let t = Tf::new(base, 0.0, k);
    t.bx(mb, 0.0, 0.0, 0.0, 6.0, 5.0, 5.0, Color::new(0.86, 0.80, 0.68, 1.0));
    t.gable(mb, 0.0, 5.0, 0.0, 6.0, 2.2, 5.0, TILE);
    t.bx(mb, 2.0, 0.0, 2.0, 1.8, 9.0, 1.8, Color::new(0.86, 0.80, 0.68, 1.0));
    t.cone(mb, 2.0, 9.0, 2.0, 1.4, 0.0, 3.0, 4, ROOF);
    t.flag(mb, -2.5, 5.0, -1.5, 4.0, own, time);
    for i in 0..7 {
        let a = i as f32 / 7.0 * std::f32::consts::TAU + (seed % 7) as f32 * 0.3;
        let (x, z) = (a.cos() * 8.0, a.sin() * 7.0);
        let h = Tf::new(t.p(x, 0.0, z), a, k);
        let c = [WHITEISH, Color::new(0.85, 0.75, 0.60, 1.0), Color::new(0.78, 0.70, 0.62, 1.0)][i % 3];
        h.bx(mb, 0.0, 0.0, 0.0, 3.0, 2.4, 2.4, c);
        h.gable(mb, 0.0, 2.4, 0.0, 3.0, 1.4, 2.4, if i % 2 == 0 { TILE } else { ROOF });
    }
}

/// Руины разрушенной мэрии.
pub fn ruins(mb: &mut Mb3, base: Vec3, k: f32, own: Color, time: f32) {
    let t = Tf::new(base, 0.3, k);
    let stone = Color::new(0.58, 0.55, 0.50, 1.0);
    for (x, z, h, r) in [(-4.0, 2.0, 1.6, 0.4), (2.0, 3.0, 1.2, 1.0), (4.0, -1.0, 2.0, 0.2), (-1.0, -3.0, 1.0, 0.8)] {
        Tf::new(t.p(x, 0.0, z), r, k).bx(mb, 0.0, 0.0, 0.0, 3.0, h, 2.0, stone);
    }
    t.cyl(mb, -5.0, 0.0, -2.0, 0.6, 5.0, 6, WHITEISH);
    t.cyl(mb, -3.0, 0.0, -2.5, 0.6, 2.5, 6, WHITEISH);
    t.flag(mb, 5.0, 0.0, 3.0, 5.0, own, time);
}

/// Леса стройки вокруг здания.
pub fn scaffold(mb: &mut Mb3, base: Vec3, k: f32, h: f32) {
    let t = Tf::new(base, 0.0, k);
    let w = Color::new(0.60, 0.42, 0.22, 1.0);
    for (x, z) in [(-5.0, -5.0), (5.0, -5.0), (5.0, 5.0), (-5.0, 5.0)] {
        t.beam(mb, (x, 0.0, z), (x, h, z), 0.4, w);
    }
    let mut y = 2.0;
    while y <= h {
        for (a, b) in [((-5.0, -5.0), (5.0, -5.0)), ((5.0, -5.0), (5.0, 5.0)), ((5.0, 5.0), (-5.0, 5.0)), ((-5.0, 5.0), (-5.0, -5.0))] {
            t.beam(mb, (a.0, y, a.1), (b.0, y, b.1), 0.3, w);
        }
        y += 3.0;
    }
    // кран
    t.beam(mb, (6.5, 0.0, 6.5), (6.5, h + 6.0, 6.5), 0.5, Color::new(0.95, 0.75, 0.15, 1.0));
    t.beam(mb, (6.5, h + 6.0, 6.5), (-2.0, h + 6.0, 0.0), 0.4, Color::new(0.95, 0.75, 0.15, 1.0));
}

/// Дым: несколько клубов, медленно поднимаются и тают.
pub fn smoke(mb: &mut Mb3, top: Vec3, k: f32, time: f32, seed: u32, gray: f32) {
    for i in 0..4 {
        let ph = ((time * 0.35 + i as f32 * 0.25 + (seed % 13) as f32 * 0.07) % 1.0 + 1.0) % 1.0;
        let p = top + vec3(ph * 4.0, ph * 10.0, ph * 2.0) * k * 0.6;
        let r = (0.9 + ph * 2.2) * k * 0.6;
        let a = (1.0 - ph) * 0.55;
        mb.ball(p, r, Color::new(gray, gray, gray + 0.03, a));
    }
}

/// Огонь и дым над разрушенным зданием.
pub fn fire(mb: &mut Mb3, base: Vec3, k: f32, time: f32, seed: u32) {
    let f = 0.8 + (time * 11.0 + seed as f32).sin() * 0.2;
    mb.cone(base, 1.6 * k * 0.6, 0.0, 4.0 * k * 0.6 * f, 5, time, Color::new(1.0, 0.55, 0.1, 0.95));
    mb.cone(base, 0.9 * k * 0.6, 0.0, 6.0 * k * 0.6 * f, 5, -time, Color::new(1.0, 0.85, 0.3, 0.9));
    smoke(mb, base + vec3(0.0, 4.0 * k * 0.6, 0.0), k, time, seed, 0.2);
}

fn boat(mb: &mut Mb3, t: &Tf, col: Color) {
    let hull = Color::new(0.30, 0.30, 0.32, 1.0);
    t.bx(mb, -0.5, 0.0, 0.0, 6.0, 1.4, 2.4, hull);
    let (a, b, c) = (t.p(2.5, 0.0, -1.2), t.p(2.5, 0.0, 1.2), t.p(4.5, 1.4, 0.0));
    mb.tri(a, c, b, hull);
    mb.quad(t.p(2.5, 1.4, -1.2), t.p(2.5, 1.4, 1.2), c, c, hull);
    mb.tri(t.p(2.5, 1.4, 1.2), t.p(2.5, 0.0, 1.2), c, hull);
    mb.tri(t.p(2.5, 0.0, -1.2), t.p(2.5, 1.4, -1.2), c, hull);
    t.bx(mb, -1.0, 1.4, 0.0, 2.4, 1.4, 1.8, col);
}

/// Корпус корабля: длина `l`, ширина `w`, высота борта `h`.
fn hull(mb: &mut Mb3, t: &Tf, l: f32, w: f32, h: f32, col: Color, deck: Color) {
    let (hl, hw) = (l * 0.5, w * 0.5);
    let pts = [(-hl, -hw * 0.8), (hl * 0.55, -hw), (hl, 0.0), (hl * 0.55, hw), (-hl, hw * 0.8)];
    // борта
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        mb.quad(t.p(a.0, -0.6, a.1 * 0.85), t.p(b.0, -0.6, b.1 * 0.85), t.p(b.0, h, b.1), t.p(a.0, h, a.1), col);
    }
    // палуба
    let c = t.p(0.0, h, 0.0);
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        mb.tri(c, t.p(b.0, h, b.1), t.p(a.0, h, a.1), deck);
    }
}

fn turret(mb: &mut Mb3, t: &Tf, x: f32, y: f32, r: f32, len: f32, col: Color) {
    t.cyl(mb, x, y, 0.0, r, r * 0.6, 8, col);
    t.beam(mb, (x, y + r * 0.35, -r * 0.25), (x + len, y + r * 0.4, -r * 0.25), r * 0.22, DARK);
    t.beam(mb, (x, y + r * 0.35, r * 0.25), (x + len, y + r * 0.4, r * 0.25), r * 0.22, DARK);
}

fn soldier(mb: &mut Mb3, t: &Tf, x: f32, z: f32, col: Color, gun: bool) {
    t.bx(mb, x, 0.0, z, 0.8, 1.6, 0.9, shade_c(col, 0.75));
    t.bx(mb, x, 1.6, z, 0.9, 1.4, 1.2, col);
    t.ball(mb, x, 3.35, z, 0.45, Color::new(0.85, 0.68, 0.55, 1.0));
    t.dome(mb, x, 3.45, z, 0.55, shade_c(col, 0.7));
    if gun {
        t.beam(mb, (x - 0.2, 2.2, z + 0.7), (x + 1.6, 2.9, z + 0.7), 0.18, DARK);
    }
}

fn wheels(mb: &mut Mb3, t: &Tf, xs: &[f32], hw: f32, r: f32) {
    for &x in xs {
        for z in [-hw, hw] {
            let c = t.p(x, r, z);
            let (s, cc) = t.rot.sin_cos();
            let side = vec3(-s, 0.0, cc) * 0.35 * t.k;
            mb.beam(c - side, c + side, r * 2.0 * t.k, DARK);
        }
    }
}

/// Модель юнита в точке `base`, смотрит по углу `rot` (вдоль оси x модели).
pub fn unit(mb: &mut Mb3, kind: UnitKind, base: Vec3, rot: f32, k: f32, own: Color, time: f32) {
    use UnitKind as U;
    let t = Tf::new(base, rot, k);
    let land = mixc(own, OLIVE, 0.35);
    let sea = mixc(own, NAVY, 0.55);
    match kind {
        U::Infantry | U::Reservists | U::Sapper | U::Saboteur | U::AntiTank => {
            let n = if kind == U::Saboteur { 2 } else { 3 };
            let col = if kind == U::Reservists { mixc(own, Color::new(0.55, 0.5, 0.4, 1.0), 0.5) } else { land };
            for i in 0..n {
                let (x, z) = [(0.8, 0.0), (-1.2, -1.8), (-1.2, 1.8)][i];
                soldier(mb, &t, x, z, col, true);
            }
            if kind == U::AntiTank {
                t.beam(mb, (-2.5, 0.6, 0.0), (2.0, 1.0, 0.0), 0.5, DARK);
                t.bx(mb, -0.5, 0.0, 0.0, 0.3, 1.6, 1.6, land);
            }
            if kind == U::Sapper {
                t.bx(mb, -2.5, 0.0, 0.0, 1.0, 1.0, 1.0, WOOD);
            }
        }
        U::Settlers => {
            // фургон с тентом и упряжкой
            t.bx(mb, 0.0, 1.0, 0.0, 5.0, 1.2, 3.0, WOOD);
            let n = 5;
            for i in 0..n {
                let (a0, a1) = (i as f32 / n as f32 * std::f32::consts::PI, (i + 1) as f32 / n as f32 * std::f32::consts::PI);
                mb.quad(t.p(-2.4, 2.2 + a0.sin() * 2.0, a0.cos() * 1.5), t.p(-2.4, 2.2 + a1.sin() * 2.0, a1.cos() * 1.5), t.p(2.4, 2.2 + a1.sin() * 2.0, a1.cos() * 1.5), t.p(2.4, 2.2 + a0.sin() * 2.0, a0.cos() * 1.5), WHITEISH);
            }
            wheels(mb, &t, &[-1.6, 1.6], 1.6, 0.9);
            t.bx(mb, 4.2, 0.0, 0.0, 2.4, 1.8, 1.0, Color::new(0.45, 0.30, 0.18, 1.0));
            t.bx(mb, 5.4, 1.6, 0.0, 0.9, 0.9, 0.7, Color::new(0.45, 0.30, 0.18, 1.0));
            t.bx(mb, 0.0, 2.2, 1.55, 3.0, 0.6, 0.05, own);
        }
        U::Apc => {
            t.bx_top(mb, 0.0, 0.8, 0.0, 7.0, 2.4, 3.6, land, shade_c(land, 1.1));
            wheels(mb, &t, &[-2.4, 0.0, 2.4], 1.85, 0.8);
            t.bx(mb, 1.0, 3.2, 0.0, 1.6, 0.8, 1.4, shade_c(land, 0.85));
            t.beam(mb, (1.0, 3.6, 0.0), (3.4, 3.7, 0.0), 0.2, DARK);
        }
        U::Tank => {
            t.bx(mb, 0.0, 0.0, 0.0, 7.6, 1.2, 4.2, DARK);
            t.bx_top(mb, 0.0, 1.0, 0.0, 7.0, 1.4, 3.6, land, shade_c(land, 1.12));
            t.cyl(mb, -0.4, 2.4, 0.0, 1.6, 1.1, 8, shade_c(land, 0.95));
            t.beam(mb, (0.8, 2.95, 0.0), (5.8, 3.05, 0.0), 0.4, DARK);
        }
        U::Artillery => {
            t.bx(mb, -0.5, 0.6, 0.0, 2.0, 1.0, 3.0, land);
            t.beam(mb, (-0.5, 1.4, 0.0), (5.0, 3.2, 0.0), 0.5, DARK);
            t.bx(mb, 0.6, 0.8, 0.0, 0.25, 2.0, 3.4, land);
            t.beam(mb, (-0.5, 0.4, -0.8), (-4.0, 0.0, -1.6), 0.3, DARK);
            t.beam(mb, (-0.5, 0.4, 0.8), (-4.0, 0.0, 1.6), 0.3, DARK);
            wheels(mb, &t, &[-0.4], 1.7, 0.8);
            soldier(mb, &t, -2.5, 2.6, land, false);
        }
        U::RocketArtillery | U::TacticalMissile => {
            t.bx(mb, 0.0, 0.8, 0.0, 8.0, 1.0, 3.0, land);
            t.bx(mb, 3.2, 1.8, 0.0, 1.8, 1.8, 2.8, shade_c(land, 0.9));
            t.bx(mb, 3.3, 2.6, 0.0, 1.85, 0.6, 2.4, GLASS);
            wheels(mb, &t, &[-2.6, -0.8, 3.0], 1.45, 0.8);
            if kind == U::RocketArtillery {
                for z in [-0.8, 0.0, 0.8] {
                    for y in [0.0, 0.7] {
                        t.beam(mb, (-3.5, 2.2 + y, z), (1.5, 3.6 + y, z), 0.6, Color::new(0.35, 0.38, 0.30, 1.0));
                    }
                }
            } else {
                t.beam(mb, (-3.5, 2.4, 0.0), (2.0, 3.0, 0.0), 1.1, WHITEISH);
                t.beam(mb, (2.0, 3.0, 0.0), (3.0, 3.1, 0.0), 0.7, Color::new(0.8, 0.2, 0.15, 1.0));
            }
        }
        U::AaGun => {
            t.bx(mb, 0.0, 0.6, 0.0, 6.0, 1.2, 3.4, land);
            wheels(mb, &t, &[-1.8, 1.8], 1.6, 0.7);
            t.cyl(mb, 0.0, 1.8, 0.0, 1.2, 0.8, 8, shade_c(land, 0.9));
            let aim = (time * 0.5).sin() * 0.3;
            for z in [-0.4, 0.4] {
                t.beam(mb, (0.0, 2.4, z), (2.8 + aim, 6.0, z), 0.3, DARK);
            }
        }
        U::ReconPlane | U::Fighter | U::Bomber | U::GroundAttack => {
            let (l, span, col) = match kind {
                U::Bomber => (9.0, 12.0, mixc(own, NAVY, 0.4)),
                U::ReconPlane => (6.0, 9.0, mixc(own, WHITEISH, 0.4)),
                _ => (7.0, 8.0, mixc(own, NAVY, 0.3)),
            };
            let pt = Tf::new(base + vec3(0.0, 1.0 * k, 0.0), rot, k);
            pt.lathe(mb, 0.0, 0.0, 0.0, &[(0.0, 0.0), (0.7, 0.4), (0.8, 1.2), (0.0, 1.6)], 6, col);
            pt.beam(mb, (-l * 0.5, 0.8, 0.0), (l * 0.5, 0.8, 0.0), 1.3, col);
            pt.cone(mb, l * 0.5, 0.15, 0.0, 0.65, 0.0, 0.0, 6, col);
            // крылья и хвост
            let wx = if kind == U::Fighter { -0.5 } else { 0.5 };
            mb.quad(pt.p(wx + 1.4, 0.8, 0.0), pt.p(wx - 0.6, 0.8, span * 0.5), pt.p(wx - 1.6, 0.8, span * 0.5), pt.p(wx - 0.8, 0.8, 0.0), col);
            mb.quad(pt.p(wx - 0.8, 0.8, 0.0), pt.p(wx - 1.6, 0.8, -span * 0.5), pt.p(wx - 0.6, 0.8, -span * 0.5), pt.p(wx + 1.4, 0.8, 0.0), col);
            mb.quad(pt.p(wx - 0.8, 0.8, 0.0), pt.p(wx - 0.6, 0.8, span * 0.5), pt.p(wx - 1.6, 0.8, span * 0.5), pt.p(wx + 1.4, 0.8, 0.0), shade_c(col, 0.7));
            mb.quad(pt.p(wx + 1.4, 0.8, 0.0), pt.p(wx - 0.6, 0.8, -span * 0.5), pt.p(wx - 1.6, 0.8, -span * 0.5), pt.p(wx - 0.8, 0.8, 0.0), shade_c(col, 0.7));
            let tx = -l * 0.5 + 0.4;
            mb.tri(pt.p(tx + 1.2, 1.2, 0.0), pt.p(tx, 1.2, 0.0), pt.p(tx - 0.2, 3.0, 0.0), col);
            mb.tri(pt.p(tx, 1.2, 0.0), pt.p(tx + 1.2, 1.2, 0.0), pt.p(tx - 0.2, 3.0, 0.0), col);
            mb.quad(pt.p(tx + 0.8, 0.9, 0.0), pt.p(tx - 0.2, 0.9, 2.4), pt.p(tx - 0.6, 0.9, 2.4), pt.p(tx - 0.4, 0.9, 0.0), col);
            mb.quad(pt.p(tx - 0.4, 0.9, 0.0), pt.p(tx - 0.6, 0.9, -2.4), pt.p(tx - 0.2, 0.9, -2.4), pt.p(tx + 0.8, 0.9, 0.0), col);
            pt.bx(mb, l * 0.18, 1.3, 0.0, 1.4, 0.5, 0.8, GLASS);
            if kind == U::Bomber {
                for z in [-3.0, 3.0] {
                    pt.beam(mb, (wx + 1.4, 0.6, z), (wx - 0.5, 0.6, z), 0.8, DARK);
                }
            }
        }
        U::Battleship | U::Cruiser | U::Destroyer => {
            let (l, w) = match kind {
                U::Battleship => (20.0, 4.4),
                U::Cruiser => (16.0, 3.6),
                _ => (13.0, 3.0),
            };
            hull(mb, &t, l, w, 1.4, sea, Color::new(0.60, 0.55, 0.45, 1.0));
            t.bx(mb, -l * 0.05, 1.4, 0.0, l * 0.22, 2.2, w * 0.5, shade_c(sea, 1.15));
            t.bx(mb, -l * 0.05, 3.6, 0.0, l * 0.1, 1.6, w * 0.35, shade_c(sea, 1.2));
            t.beam(mb, (-l * 0.05, 5.2, 0.0), (-l * 0.05, 7.5, 0.0), 0.2, DARK);
            t.lathe(mb, -l * 0.2, 1.4, 0.0, &[(0.6, 0.0), (0.5, 2.8)], 6, DARK);
            turret(mb, &t, l * 0.25, 1.4, w * 0.3, l * 0.15, shade_c(sea, 1.05));
            turret(mb, &t, -l * 0.33, 1.4, w * 0.28, -l * 0.12, shade_c(sea, 1.05));
            if kind == U::Battleship {
                turret(mb, &t, l * 0.12, 2.3, w * 0.26, l * 0.12, shade_c(sea, 1.05));
            }
        }
        U::Carrier => {
            hull(mb, &t, 20.0, 5.0, 1.6, sea, Color::new(0.40, 0.42, 0.44, 1.0));
            t.bx(mb, 0.0, 1.6, 0.0, 19.0, 0.3, 5.6, Color::new(0.30, 0.31, 0.33, 1.0));
            t.bx(mb, -6.0, 1.95, 0.0, 10.0, 0.02, 0.2, WHITEISH);
            t.bx(mb, 1.0, 1.9, 2.3, 4.0, 3.0, 0.9, shade_c(sea, 1.15));
            t.beam(mb, (1.0, 4.9, 2.3), (1.0, 7.0, 2.3), 0.2, DARK);
        }
        U::Submarine | U::Ssbn => {
            let l = if kind == U::Ssbn { 15.0 } else { 11.0 };
            t.beam(mb, (-l * 0.5, 0.2, 0.0), (l * 0.5, 0.2, 0.0), 2.2, mixc(own, DARK, 0.6));
            t.cone(mb, l * 0.5, -0.9, 0.0, 1.1, 0.0, 0.0, 6, mixc(own, DARK, 0.6));
            t.bx(mb, l * 0.1, 0.8, 0.0, 2.2, 1.8, 0.9, mixc(own, DARK, 0.5));
            if kind == U::Ssbn {
                t.bx(mb, -l * 0.2, 1.2, 0.0, 4.0, 0.4, 1.4, mixc(own, DARK, 0.4));
            }
        }
        U::PatrolBoat => {
            hull(mb, &t, 7.0, 2.2, 1.0, sea, WHITEISH);
            t.bx(mb, -0.5, 1.0, 0.0, 2.4, 1.4, 1.6, WHITEISH);
            turret(mb, &t, 2.2, 1.0, 0.5, 1.4, sea);
        }
        U::Transport => {
            hull(mb, &t, 14.0, 3.6, 1.6, sea, Color::new(0.55, 0.30, 0.22, 1.0));
            for (i, x) in [3.0f32, 0.5, -2.0].iter().enumerate() {
                t.bx(mb, *x, 1.6, 0.0, 2.2, 1.4, 2.6, [Color::new(0.75, 0.25, 0.2, 1.0), Color::new(0.2, 0.45, 0.7, 1.0), own][i]);
            }
            t.bx(mb, -5.0, 1.6, 0.0, 2.4, 3.0, 3.0, WHITEISH);
        }
    }
}

/// Грузовик (0), поезд (1) или грузовое судно (2) в цвете владельца.
pub fn vehicle(mb: &mut Mb3, kind: u8, base: Vec3, rot: f32, k: f32, own: Color) {
    let t = Tf::new(base, rot, k);
    match kind {
        0 => {
            t.bx(mb, -0.8, 0.7, 0.0, 4.0, 2.2, 2.2, own);
            t.bx(mb, 2.0, 0.7, 0.0, 1.6, 1.8, 2.0, shade_c(own, 0.6));
            t.bx(mb, 2.3, 1.6, 0.0, 1.1, 0.7, 2.05, GLASS);
            wheels(mb, &t, &[-1.8, 1.9], 1.1, 0.55);
        }
        1 => {
            t.lathe(mb, 3.2, 1.4, 0.0, &[(0.9, 0.0), (0.9, 0.01)], 8, DARK);
            t.beam(mb, (1.0, 1.9, 0.0), (4.5, 1.9, 0.0), 1.8, DARK);
            t.bx(mb, 1.2, 0.5, 0.0, 1.6, 2.8, 1.8, DARK);
            t.cyl(mb, 4.0, 2.6, 0.0, 0.35, 1.0, 6, DARK);
            for i in 0..2 {
                let x = -1.5 - i as f32 * 3.6;
                t.bx(mb, x, 0.5, 0.0, 3.3, 2.2, 1.9, if i == 0 { own } else { shade_c(own, 0.75) });
            }
            wheels(mb, &t, &[3.5, 1.5, -0.8, -2.2, -4.4, -5.8], 0.9, 0.45);
        }
        _ => {
            hull(mb, &t, 11.0, 3.0, 1.2, Color::new(0.25, 0.27, 0.30, 1.0), Color::new(0.55, 0.30, 0.22, 1.0));
            t.bx(mb, 1.0, 1.2, 0.0, 4.0, 1.2, 2.2, own);
            t.bx(mb, -3.8, 1.2, 0.0, 1.8, 2.4, 2.4, WHITEISH);
        }
    }
}

/// Декор местности в пустом слоте: деревья, горы, холмы, кусты, камни.
/// Хвойное дерево: ствол и три яруса хвои, верхние светлее.
fn conifer(mb: &mut Mb3, q: Vec3, h: f32, s: f32, green: Color, rot: f32, d: &dyn Fn(Color) -> Color) {
    mb.cone(q - vec3(0.0, 0.5, 0.0), s * 0.045, s * 0.03, h * 0.3 + 0.5, 4, rot, d(WOOD));
    let tiers = [(0.18, 0.30, 0.50), (0.42, 0.23, 0.38), (0.62, 0.15, 0.38)];
    for (n, (y, r, hh)) in tiers.into_iter().enumerate() {
        mb.cone(q + vec3(0.0, h * y, 0.0), s * r * (h / s).sqrt(), 0.0, h * hh, 6, rot + n as f32 * 0.5, d(shade_c(green, 0.92 + n as f32 * 0.1)));
    }
}

/// Лиственное дерево: ствол и гранёная крона из двух-трёх «облаков».
fn broadleaf(mb: &mut Mb3, q: Vec3, h: f32, s: f32, green: Color, rot: f32, n: usize, d: &dyn Fn(Color) -> Color) {
    mb.cone(q - vec3(0.0, 0.5, 0.0), s * 0.05, s * 0.035, h * 0.55 + 0.5, 4, rot, d(WOOD));
    let r = s * 0.2 * (h / (s * 0.6)).sqrt();
    mb.blob(q + vec3(0.0, h * 0.72, 0.0), r, r * 0.95, rot, d(green));
    for i in 1..n {
        let a = rot + i as f32 * 2.4;
        mb.blob(q + vec3(a.cos() * r * 0.6, h * 0.6, a.sin() * r * 0.6), r * 0.7, r * 0.65, a, d(shade_c(green, 0.94 + i as f32 * 0.08)));
    }
}

/// Пучок травы — три тонких лезвия.
fn tuft(mb: &mut Mb3, q: Vec3, h: f32, col: Color, rot: f32) {
    for i in 0..3 {
        let a = rot + i as f32 * 2.1;
        let tip = q + vec3(a.cos() * h * 0.35, h, a.sin() * h * 0.35);
        let side = vec3(-a.sin(), 0.0, a.cos()) * h * 0.12;
        mb.tri(q - side, tip, q + side, shade_c(col, 0.95 + i as f32 * 0.07));
        mb.tri(q + side, tip, q - side, shade_c(col, 0.9 + i as f32 * 0.07));
    }
}

/// Декор свободного слота. `gy` — высота земли в точке, чтобы всё стояло на рельефе.
pub fn decor(mb: &mut Mb3, terrain: Terrain, p: Vec3, s: f32, seed: u32, dim: f32, gy: &dyn Fn(Vec2) -> f32) {
    let rnd = |i: u32| -> f32 {
        let x = seed.wrapping_mul(2654435761).wrapping_add(i.wrapping_mul(40503)) ^ 0x9e37_79b9;
        let x = x ^ (x >> 15);
        let x = x.wrapping_mul(0x2c1b_3c6d);
        (x >> 8) as f32 / (1u32 << 24) as f32
    };
    let d = |c: Color| shade_c(c, dim);
    let d: &dyn Fn(Color) -> Color = &d;
    // точка рядом с центром слота на земле; spread — доля радиуса
    let at = |i: u32, spread: f32| -> Vec3 {
        let q = vec2(p.x + (rnd(i) - 0.5) * s * spread, p.z + (rnd(i + 101) - 0.5) * s * spread);
        vec3(q.x, gy(q), q.y)
    };
    let rock = |mb: &mut Mb3, q: Vec3, r: f32, i: u32| {
        let c = mixc(Color::new(0.52, 0.50, 0.47, 1.0), Color::new(0.62, 0.58, 0.52, 1.0), rnd(i));
        mb.blob(q, r, r * (0.5 + rnd(i + 1) * 0.3), rnd(i + 2) * 3.0, d(c));
    };
    match terrain {
        Terrain::Forest => {
            for i in 0..5u32 {
                let q = at(i * 3, 1.15);
                let h = s * (0.5 + rnd(i * 3 + 1) * 0.4);
                if rnd(i * 3 + 2) < 0.6 {
                    let g = mixc(Color::new(0.12, 0.33, 0.22, 1.0), Color::new(0.18, 0.40, 0.22, 1.0), rnd(i + 40));
                    conifer(mb, q, h, s, g, rnd(i + 50) * 3.0, d);
                } else {
                    let g = mixc(Color::new(0.24, 0.47, 0.18, 1.0), Color::new(0.40, 0.55, 0.20, 1.0), rnd(i + 40));
                    broadleaf(mb, q, h * 0.85, s, g, rnd(i + 50) * 3.0, 2, d);
                }
            }
            if rnd(90) > 0.5 {
                rock(mb, at(91, 0.9), s * 0.08, 92);
            }
        }
        Terrain::Tundra => {
            for i in 0..2u32 {
                if rnd(i + 60) > 0.35 {
                    let g = Color::new(0.22, 0.36, 0.30, 1.0);
                    conifer(mb, at(i * 3, 1.0), s * (0.35 + rnd(i + 3) * 0.2), s, g, rnd(i) * 3.0, d);
                }
            }
            rock(mb, at(20, 1.0), s * (0.08 + rnd(21) * 0.06), 22);
            tuft(mb, at(30, 1.0), s * 0.12, d(Color::new(0.62, 0.60, 0.45, 1.0)), rnd(31) * 3.0);
        }
        Terrain::Jungle => {
            for i in 0..5u32 {
                let q = at(i * 3, 1.15);
                let h = s * (0.45 + rnd(i * 3 + 1) * 0.4);
                let g = mixc(Color::new(0.08, 0.36, 0.14, 1.0), Color::new(0.22, 0.52, 0.14, 1.0), rnd(i + 5));
                if rnd(i + 70) < 0.35 {
                    // пальма: тонкий ствол и веер листьев
                    let top = q + vec3(0.0, h * 1.1, 0.0);
                    mb.beam(q - vec3(0.0, 0.5, 0.0), top, s * 0.05, d(Color::new(0.45, 0.36, 0.24, 1.0)));
                    for l in 0..5 {
                        let a = l as f32 * 1.256 + rnd(i) * 3.0;
                        let tip = top + vec3(a.cos() * s * 0.3, -s * 0.1, a.sin() * s * 0.3);
                        let side = vec3(-a.sin(), 0.0, a.cos()) * s * 0.06;
                        mb.tri(top, tip + side, tip - side, d(shade_c(g, 1.1)));
                        mb.tri(top, tip - side, tip + side, d(g));
                    }
                } else {
                    broadleaf(mb, q, h, s, g, rnd(i + 50) * 3.0, 3, d);
                }
            }
        }
        Terrain::Hills => {
            let g = mixc(Color::new(0.50, 0.53, 0.30, 1.0), Color::new(0.58, 0.55, 0.33, 1.0), rnd(1));
            let q = at(2, 0.4);
            mb.blob(q - vec3(0.0, 0.6, 0.0), s * (0.42 + rnd(3) * 0.12), s * (0.22 + rnd(4) * 0.1), rnd(5) * 3.0, d(g));
            for i in 0..2u32 {
                if rnd(i + 10) > 0.4 {
                    rock(mb, at(i + 12, 1.1), s * (0.06 + rnd(i + 14) * 0.06), i + 16);
                }
            }
            if rnd(20) > 0.55 {
                broadleaf(mb, at(21, 1.1), s * 0.4, s, Color::new(0.30, 0.46, 0.20, 1.0), rnd(22) * 3.0, 1, d);
            }
            tuft(mb, at(25, 1.1), s * 0.13, d(Color::new(0.55, 0.58, 0.30, 1.0)), rnd(26) * 3.0);
        }
        Terrain::Mountains => {
            let rock_c = mixc(Color::new(0.46, 0.43, 0.41, 1.0), Color::new(0.56, 0.51, 0.47, 1.0), rnd(2));
            let snow = Color::new(0.95, 0.96, 0.98, 1.0);
            let peak = |mb: &mut Mb3, q: Vec3, r: f32, h: f32, rot: f32, c: Color| {
                // нижний пояс темнее, затем камень, затем снег — тремя ярусами
                mb.cone(q - vec3(0.0, 0.8, 0.0), r, r * 0.62, h * 0.38 + 0.8, 6, rot, d(shade_c(c, 0.85)));
                mb.cone(q + vec3(0.0, h * 0.38, 0.0), r * 0.62, r * 0.3, h * 0.3, 6, rot + 0.2, d(c));
                mb.cone(q + vec3(0.0, h * 0.68, 0.0), r * 0.3, 0.0, h * 0.32, 6, rot + 0.4, d(snow));
            };
            let h = s * (0.95 + rnd(1) * 0.45);
            let rot = rnd(3) * 3.0;
            peak(mb, at(4, 0.3), s * 0.72, h, rot, rock_c);
            if rnd(5) > 0.35 {
                peak(mb, at(6, 1.0), s * 0.42, h * 0.6, rot + 1.0, shade_c(rock_c, 0.92));
            }
            rock(mb, at(8, 1.2), s * 0.1, 9);
        }
        Terrain::Swamp => {
            for i in 0..7u32 {
                let q = at(i, 1.1);
                let a = rnd(i + 2) * 6.28;
                mb.beam(q, q + vec3(a.cos() * s * 0.05, s * (0.2 + rnd(i + 4) * 0.15), a.sin() * s * 0.05), s * 0.025, d(Color::new(0.40, 0.48, 0.22, 1.0)));
            }
            if rnd(9) > 0.45 {
                // засохшее дерево
                let q = at(10, 0.8);
                let c = d(Color::new(0.36, 0.31, 0.26, 1.0));
                mb.beam(q, q + vec3(0.0, s * 0.45, 0.0), s * 0.05, c);
                mb.beam(q + vec3(0.0, s * 0.3, 0.0), q + vec3(s * 0.12, s * 0.42, 0.0), s * 0.03, c);
            }
            tuft(mb, at(12, 1.0), s * 0.14, d(Color::new(0.45, 0.52, 0.25, 1.0)), rnd(13) * 3.0);
        }
        Terrain::Desert => {
            if rnd(1) > 0.5 {
                let q = at(2, 0.8);
                let c = d(Color::new(0.33, 0.52, 0.30, 1.0));
                let hh = s * (0.3 + rnd(7) * 0.15);
                mb.cyl(q - vec3(0.0, 0.3, 0.0), s * 0.05, hh, 6, c);
                mb.beam(q + vec3(0.0, hh * 0.45, 0.0), q + vec3(s * 0.12, hh * 0.5, 0.0), s * 0.06, c);
                mb.beam(q + vec3(s * 0.12, hh * 0.45, 0.0), q + vec3(s * 0.12, hh * 0.8, 0.0), s * 0.06, c);
            }
            if rnd(4) > 0.45 {
                rock(mb, at(5, 1.1), s * (0.07 + rnd(6) * 0.07), 8);
            }
        }
        Terrain::Plains | Terrain::Steppe => {
            let plains = terrain == Terrain::Plains;
            let grass = if plains { Color::new(0.38, 0.56, 0.22, 1.0) } else { Color::new(0.64, 0.60, 0.32, 1.0) };
            for i in 0..3u32 {
                tuft(mb, at(i * 2 + 40, 1.2), s * (0.09 + rnd(i + 45) * 0.06), d(grass), rnd(i + 48) * 3.0);
            }
            if plains && rnd(60) > 0.6 {
                // полевые цветы
                for i in 0..4u32 {
                    let q = at(i + 61, 1.0) + vec3(0.0, s * 0.05, 0.0);
                    let c = [Color::new(0.95, 0.85, 0.35, 1.0), Color::new(0.92, 0.92, 0.95, 1.0), Color::new(0.78, 0.40, 0.62, 1.0)][(rnd(i + 66) * 2.99) as usize];
                    mb.blob(q, s * 0.025, s * 0.025, 0.0, d(c));
                }
            }
            if rnd(1) > if plains { 0.6 } else { 0.8 } {
                let g = if plains { Color::new(0.28, 0.48, 0.18, 1.0) } else { Color::new(0.48, 0.50, 0.24, 1.0) };
                if rnd(4) > 0.55 {
                    broadleaf(mb, at(3, 0.9), s * (0.45 + rnd(5) * 0.2), s, g, rnd(6) * 3.0, 2, d);
                } else {
                    let q = at(3, 0.9);
                    mb.blob(q + vec3(0.0, s * 0.04, 0.0), s * 0.14, s * 0.1, rnd(6) * 3.0, d(g));
                }
            }
        }
        Terrain::Ice => {
            if rnd(1) > 0.4 {
                let q = at(2, 0.9);
                let c = Color::new(0.82, 0.90, 0.98, 1.0);
                mb.cone(q - vec3(0.0, 0.4, 0.0), s * 0.2, s * 0.06, s * (0.2 + rnd(3) * 0.25), 5, rnd(2) * 3.0, d(c));
                mb.cone(q + vec3(s * 0.15, -0.4, s * 0.05), s * 0.12, 0.0, s * 0.18, 5, 0.6, d(shade_c(c, 0.93)));
            }
        }
        Terrain::Water | Terrain::Ocean => {}
    }
}
