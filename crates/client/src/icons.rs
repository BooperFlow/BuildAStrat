//! Пиктограммы зданий, юнитов и ресурсов из примитивов — без текстур,
//! поэтому масштабируются без потерь и рисуются одним батчем.

use crate::theme::*;
use buildastrat_core::{BuildingKind, UnitKind};
use macroquad::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Res {
    Money,
    Power,
    Water,
    Crude,
    Fuel,
    Population,
    Science,
    Steel,
    Food,
}

struct P {
    c: Vec2,
    s: f32,
}

impl P {
    fn v(&self, x: f32, y: f32) -> Vec2 {
        self.c + vec2(x, y) * self.s
    }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32, col: Color) {
        let p = self.v(x, y);
        draw_rectangle(p.x, p.y, w * self.s, h * self.s, col);
    }
    fn tri(&self, a: (f32, f32), b: (f32, f32), c: (f32, f32), col: Color) {
        draw_triangle(self.v(a.0, a.1), self.v(b.0, b.1), self.v(c.0, c.1), col);
    }
    fn quad(&self, a: (f32, f32), b: (f32, f32), c: (f32, f32), d: (f32, f32), col: Color) {
        self.tri(a, b, c, col);
        self.tri(a, c, d, col);
    }
    fn line(&self, a: (f32, f32), b: (f32, f32), t: f32, col: Color) {
        let (p, q) = (self.v(a.0, a.1), self.v(b.0, b.1));
        draw_line(p.x, p.y, q.x, q.y, (t * self.s).max(1.0), col);
    }
    fn circle(&self, x: f32, y: f32, r: f32, col: Color) {
        let p = self.v(x, y);
        draw_circle(p.x, p.y, r * self.s, col);
    }
}

fn c(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgba(r, g, b, 255)
}

pub fn star(center: Vec2, r: f32, col: Color) {
    let pt = |i: usize, rad: f32| {
        let a = (-90.0 + 36.0 * i as f32).to_radians();
        center + vec2(a.cos(), a.sin()) * rad
    };
    for i in 0..10 {
        let ro = if i % 2 == 0 { r } else { r * 0.42 };
        let rn = if i % 2 == 0 { r * 0.42 } else { r };
        draw_triangle(center, pt(i, ro), pt(i + 1, rn), col);
    }
}

pub fn drop_shape(center: Vec2, s: f32, col: Color) {
    let p = P { c: center, s };
    p.circle(0.0, 0.25, 0.5, col);
    p.tri((-0.47, 0.1), (0.0, -0.75), (0.47, 0.1), col);
}

pub fn bolt(center: Vec2, s: f32, col: Color) {
    let p = P { c: center, s };
    p.tri((0.25, -0.85), (-0.45, 0.15), (0.08, 0.15), col);
    p.tri((-0.25, 0.85), (0.45, -0.15), (-0.08, -0.15), col);
    p.quad((-0.12, 0.15), (0.08, 0.15), (0.12, -0.15), (-0.08, -0.15), col);
}

pub fn res_icon(r: Res, center: Vec2, s: f32) {
    match r {
        Res::Money => {
            draw_circle(center.x, center.y, s * 0.8, shade(COIN, 0.7));
            draw_circle(center.x, center.y, s * 0.64, COIN);
            draw_rectangle(center.x - s * 0.1, center.y - s * 0.4, s * 0.2, s * 0.8, shade(COIN, 0.65));
        }
        Res::Power => bolt(center, s, POWER),
        Res::Water => drop_shape(center, s, WATER),
        Res::Crude => {
            drop_shape(center, s * 1.12, c(200, 190, 170));
            drop_shape(center, s, CRUDE);
        }
        Res::Population => {
            let col = c(235, 210, 190);
            draw_circle(center.x - s * 0.35, center.y - s * 0.35, s * 0.28, shade(col, 0.8));
            draw_circle(center.x - s * 0.35, center.y + s * 0.45, s * 0.42, shade(col, 0.8));
            draw_circle(center.x + s * 0.2, center.y - s * 0.25, s * 0.32, col);
            draw_circle(center.x + s * 0.2, center.y + s * 0.6, s * 0.5, col);
        }
        Res::Science => science_icon(center, s),
        Res::Steel => {
            // слитки
            let p = P { c: center, s };
            p.quad((-0.8, 0.5), (0.2, 0.5), (0.0, 0.1), (-0.6, 0.1), c(150, 160, 175));
            p.quad((-0.2, 0.5), (0.8, 0.5), (0.6, 0.1), (0.0, 0.1), c(130, 140, 155));
            p.quad((-0.5, 0.1), (0.5, 0.1), (0.3, -0.3), (-0.3, -0.3), c(175, 185, 200));
        }
        Res::Food => {
            // колос
            let p = P { c: center, s };
            p.line((0.0, 0.85), (0.0, -0.2), 0.12, c(120, 150, 60));
            for (dy, r) in [(-0.7, 0.2), (-0.35, 0.22), (0.0, 0.2)] {
                p.circle(-0.22, dy, r, c(232, 196, 90));
                p.circle(0.22, dy, r, c(232, 196, 90));
            }
            p.circle(0.0, -0.95, 0.17, c(232, 196, 90));
        }
        Res::Fuel => {
            let p = P { c: center, s };
            p.rect(-0.55, -0.55, 1.1, 1.3, FUEL);
            p.rect(-0.15, -0.8, 0.45, 0.3, shade(FUEL, 0.7));
            p.line((-0.35, -0.3), (0.35, 0.5), 0.14, shade(FUEL, 0.6));
        }
    }
}

/// Пиктограмма здания в квадрате ±s.
pub fn building_icon(kind: BuildingKind, center: Vec2, s: f32) {
    let p = P { c: center, s };
    match kind {
        BuildingKind::CoalPlant => {
            // корпус, труба и чёрный дым
            p.rect(-0.75, -0.1, 1.2, 0.75, c(150, 120, 100));
            p.rect(0.45, -0.75, 0.25, 1.4, c(120, 100, 90));
            p.circle(0.6, -0.95, 0.2, c(60, 60, 64));
            p.circle(0.35, -1.05, 0.15, c(80, 80, 84));
            p.circle(-0.35, 0.35, 0.22, c(30, 30, 34));
            bolt(center + vec2(-0.2, 0.05) * s, s * 0.25, POWER);
        }
        BuildingKind::Skyscraper => {
            // высокая башня со шпилем
            p.rect(-0.35, -0.75, 0.7, 1.45, c(150, 175, 205));
            p.rect(-0.22, -0.95, 0.44, 0.22, c(130, 155, 185));
            p.line((0.0, -0.95), (0.0, -1.25), 0.05, c(90, 100, 120));
            for row in 0..6 {
                for col in 0..3 {
                    p.rect(-0.28 + col as f32 * 0.21, -0.65 + row as f32 * 0.22, 0.13, 0.12, c(235, 225, 150));
                }
            }
        }
        BuildingKind::Abm => {
            // пусковая и радар
            p.rect(-0.8, 0.35, 1.6, 0.3, c(110, 120, 110));
            p.line((-0.45, 0.35), (-0.05, -0.75), 0.18, c(200, 205, 210));
            p.tri((-0.05, -0.75), (-0.2, -0.55), (0.1, -0.6), c(200, 60, 50));
            p.quad((0.25, -0.1), (0.85, -0.4), (0.85, 0.0), (0.3, 0.2), c(170, 180, 190));
            p.line((0.55, 0.1), (0.55, 0.35), 0.08, c(120, 130, 140));
        }
        BuildingKind::Bunker => {
            // бетонный колпак с амбразурой
            p.quad((-0.85, 0.5), (0.85, 0.5), (0.55, -0.3), (-0.55, -0.3), c(150, 150, 140));
            p.rect(-0.55, -0.42, 1.1, 0.15, c(120, 120, 112));
            p.rect(-0.4, 0.0, 0.8, 0.14, c(30, 30, 30));
        }
        BuildingKind::Housing => {
            p.rect(-0.55, -0.05, 1.1, 0.65, c(232, 218, 184));
            p.tri((-0.72, -0.02), (0.0, -0.65), (0.72, -0.02), c(176, 72, 52));
            p.rect(-0.13, 0.22, 0.26, 0.38, c(110, 70, 40));
            p.rect(-0.45, 0.08, 0.2, 0.18, c(140, 190, 230));
            p.rect(0.25, 0.08, 0.2, 0.18, c(140, 190, 230));
        }
        BuildingKind::Office => {
            p.rect(-0.4, -0.75, 0.8, 1.38, c(78, 108, 140));
            p.rect(-0.4, -0.75, 0.8, 0.08, c(50, 70, 95));
            for row in 0..5 {
                for col in 0..3 {
                    p.rect(-0.3 + col as f32 * 0.22, -0.58 + row as f32 * 0.23, 0.14, 0.14, c(175, 220, 250));
                }
            }
        }
        BuildingKind::PowerPlant => {
            p.quad((-0.65, 0.6), (0.3, 0.6), (0.12, -0.45), (-0.47, -0.45), c(185, 185, 180));
            p.quad((-0.65, 0.6), (-0.45, 0.6), (-0.4, -0.45), (-0.47, -0.45), c(150, 150, 146));
            p.rect(0.4, -0.75, 0.18, 1.35, c(200, 70, 60));
            p.rect(0.4, -0.45, 0.18, 0.12, WHITE);
            p.circle(-0.12, -0.62, 0.24, alpha(WHITE, 0.85));
            p.circle(0.12, -0.8, 0.17, alpha(WHITE, 0.7));
        }
        BuildingKind::SolarPlant => {
            p.line((0.0, 0.1), (0.0, 0.62), 0.12, c(120, 120, 120));
            p.rect(-0.35, 0.55, 0.7, 0.1, c(120, 120, 120));
            p.quad((-0.78, 0.12), (0.45, 0.12), (0.78, -0.5), (-0.45, -0.5), c(30, 62, 140));
            for i in 1..4 {
                let t = i as f32 / 4.0;
                p.line((-0.78 + 1.23 * t, 0.12), (-0.45 + 1.23 * t, -0.5), 0.04, c(150, 190, 240));
            }
            p.line((-0.61, -0.19), (0.61, -0.19), 0.04, c(150, 190, 240));
        }
        BuildingKind::WaterPump => {
            p.rect(-0.62, -0.1, 0.72, 0.7, c(120, 135, 150));
            p.rect(-0.62, -0.18, 0.72, 0.1, c(80, 92, 105));
            p.rect(0.1, 0.25, 0.55, 0.16, c(90, 100, 110));
            drop_shape(center + vec2(0.35, -0.35) * s, s * 0.4, WATER);
        }
        BuildingKind::OilWell => {
            let d = c(45, 45, 48);
            p.rect(-0.7, 0.5, 1.4, 0.13, d);
            p.line((-0.2, 0.5), (0.0, -0.18), 0.1, d);
            p.line((0.2, 0.5), (0.0, -0.18), 0.1, d);
            p.line((-0.6, 0.0), (0.6, -0.35), 0.13, c(70, 70, 75));
            p.quad((-0.75, -0.12), (-0.55, -0.12), (-0.55, 0.25), (-0.72, 0.18), c(190, 70, 40));
            p.line((-0.65, 0.2), (-0.65, 0.5), 0.05, d);
            p.circle(0.55, 0.15, 0.17, d);
        }
        BuildingKind::Refinery => {
            p.rect(-0.7, -0.15, 0.55, 0.75, c(200, 200, 205));
            p.circle(-0.425, -0.15, 0.275, c(220, 220, 225));
            p.rect(-0.05, -0.0, 0.42, 0.6, c(180, 180, 186));
            p.circle(0.16, 0.0, 0.21, c(205, 205, 210));
            p.rect(0.45, -0.7, 0.18, 1.3, c(110, 110, 115));
            p.tri((0.42, -0.72), (0.54, -1.0), (0.66, -0.72), FUEL);
            p.line((-0.15, 0.35), (0.45, 0.35), 0.08, c(90, 90, 95));
        }
        BuildingKind::MilitaryBase => {
            p.circle(0.0, 0.0, 0.78, c(88, 102, 62));
            p.circle(0.0, 0.0, 0.62, c(110, 126, 78));
            star(center, s * 0.55, c(245, 225, 140));
        }
        BuildingKind::CityHall => city_hall(center, s, GILT),
        BuildingKind::Town => town(center, s, GILT),
        BuildingKind::SupplyDepot => {
            // мешки с песком и ящик с красным крестом
            for (x, y) in [(-0.6, 0.35), (-0.15, 0.35), (0.3, 0.35), (-0.38, 0.05), (0.07, 0.05)] {
                p.quad((x, y), (x + 0.45, y), (x + 0.42, y + 0.28), (x + 0.03, y + 0.28), c(176, 160, 112));
            }
            p.rect(0.15, -0.7, 0.55, 0.5, c(110, 120, 80));
            p.rect(0.37, -0.65, 0.11, 0.4, c(220, 60, 50));
            p.rect(0.22, -0.51, 0.41, 0.11, c(220, 60, 50));
            p.line((-0.5, 0.05), (-0.5, -0.8), 0.06, c(80, 80, 80));
            p.tri((-0.5, -0.8), (-0.05, -0.65), (-0.5, -0.5), c(220, 60, 50));
        }
        BuildingKind::ResearchLab => {
            p.rect(-0.7, -0.1, 1.4, 0.7, c(210, 215, 225));
            p.rect(-0.7, -0.18, 1.4, 0.1, c(120, 130, 150));
            science_icon(center + vec2(0.0, -0.45) * s, s * 0.45);
            for i in 0..4 {
                p.rect(-0.55 + i as f32 * 0.32, 0.08, 0.18, 0.2, c(140, 190, 230));
            }
        }
        BuildingKind::NuclearPlant => {
            p.quad((-0.85, 0.6), (-0.05, 0.6), (-0.15, -0.5), (-0.75, -0.5), c(200, 200, 196));
            p.quad((-0.05, 0.6), (0.75, 0.6), (0.65, -0.5), (0.05, -0.5), c(186, 186, 182));
            p.circle(-0.35, -0.7, 0.2, alpha(WHITE, 0.85));
            p.circle(0.4, -0.75, 0.2, alpha(WHITE, 0.85));
            trefoil(center + vec2(0.0, 0.15) * s, s * 0.32, c(250, 210, 40), c(30, 30, 30));
        }
        BuildingKind::MissileSilo => {
            p.rect(-0.75, 0.35, 1.5, 0.3, c(90, 95, 90));
            p.rect(-0.18, -0.55, 0.36, 0.95, c(225, 225, 225));
            p.tri((-0.18, -0.55), (0.0, -0.9), (0.18, -0.55), c(200, 50, 45));
            p.tri((-0.18, 0.4), (-0.38, 0.4), (-0.18, 0.1), c(200, 50, 45));
            p.tri((0.18, 0.4), (0.38, 0.4), (0.18, 0.1), c(200, 50, 45));
            trefoil(center + vec2(0.0, -0.1) * s, s * 0.14, c(250, 210, 40), c(30, 30, 30));
        }
        BuildingKind::Mine => {
            // копёр шахты над входом
            let d = c(70, 64, 58);
            p.tri((-0.7, 0.6), (0.7, 0.6), (0.0, 0.15), c(120, 100, 80));
            p.line((-0.45, 0.55), (0.0, -0.75), 0.09, d);
            p.line((0.45, 0.55), (0.0, -0.75), 0.09, d);
            p.line((-0.25, 0.0), (0.25, 0.0), 0.07, d);
            p.circle(0.0, -0.72, 0.17, c(180, 160, 120));
            p.circle(0.0, -0.72, 0.07, d);
            p.rect(-0.18, 0.3, 0.36, 0.3, c(30, 28, 26));
        }
        BuildingKind::SteelMill => {
            // доменная печь и разливка
            p.quad((-0.65, 0.6), (-0.05, 0.6), (-0.15, -0.55), (-0.55, -0.55), c(110, 100, 95));
            p.rect(-0.45, -0.85, 0.2, 0.32, c(90, 84, 80));
            p.circle(-0.35, -0.95, 0.14, alpha(c(220, 220, 220), 0.8));
            p.rect(0.05, 0.05, 0.65, 0.55, c(150, 140, 130));
            p.quad((0.15, 0.25), (0.6, 0.25), (0.55, 0.45), (0.2, 0.45), c(255, 140, 40));
            p.rect(-0.45, 0.1, 0.2, 0.15, c(255, 120, 30));
        }
        BuildingKind::MilitaryFactory => {
            // цех с пилообразной крышей и звездой
            p.rect(-0.75, -0.1, 1.5, 0.7, c(120, 125, 110));
            for i in 0..3 {
                let x = -0.75 + i as f32 * 0.5;
                p.tri((x, -0.1), (x, -0.5), (x + 0.5, -0.1), c(90, 95, 85));
            }
            p.rect(0.45, -0.85, 0.15, 0.75, c(100, 100, 100));
            star(center + vec2(0.0, 0.25) * s, s * 0.28, c(220, 60, 50));
        }
        BuildingKind::Shipyard => {
            // кран и корпус на стапеле
            p.quad((-0.75, 0.25), (0.45, 0.25), (0.3, 0.55), (-0.6, 0.55), c(120, 120, 125));
            p.rect(-0.5, 0.05, 0.6, 0.2, c(160, 160, 165));
            p.line((0.6, 0.6), (0.6, -0.8), 0.09, c(230, 180, 40));
            p.line((0.6, -0.8), (-0.3, -0.8), 0.08, c(230, 180, 40));
            p.line((-0.2, -0.8), (-0.2, -0.2), 0.03, c(60, 60, 60));
            p.rect(-0.8, 0.6, 1.6, 0.12, WATER);
        }
        BuildingKind::Port => {
            // якорь у причала
            let d = c(60, 70, 90);
            p.rect(-0.8, 0.5, 1.6, 0.2, WATER);
            p.line((0.0, -0.75), (0.0, 0.45), 0.1, d);
            p.line((-0.3, -0.5), (0.3, -0.5), 0.08, d);
            p.circle(0.0, -0.8, 0.1, d);
            p.line((-0.45, 0.2), (0.0, 0.45), 0.09, d);
            p.line((0.45, 0.2), (0.0, 0.45), 0.09, d);
            p.tri((-0.55, 0.1), (-0.35, 0.2), (-0.5, 0.3), d);
            p.tri((0.55, 0.1), (0.35, 0.2), (0.5, 0.3), d);
        }
        BuildingKind::Farm => {
            // поле и колосья
            p.rect(-0.85, 0.3, 1.7, 0.4, c(150, 110, 60));
            for x in [-0.55, -0.15, 0.25, 0.65] {
                p.line((x, 0.35), (x, -0.45), 0.08, c(120, 150, 60));
                p.circle(x, -0.55, 0.13, c(225, 190, 80));
                p.circle(x - 0.1, -0.3, 0.09, c(225, 190, 80));
                p.circle(x + 0.1, -0.3, 0.09, c(225, 190, 80));
            }
        }
        BuildingKind::Fishery => {
            // рыба над волной
            p.rect(-0.85, 0.45, 1.7, 0.3, WATER);
            p.quad((-0.6, -0.1), (0.1, -0.4), (0.45, -0.1), (0.1, 0.2), c(120, 160, 190));
            p.tri((0.4, -0.1), (0.8, -0.4), (0.8, 0.2), c(100, 140, 170));
            p.circle(-0.35, -0.12, 0.07, c(30, 40, 50));
        }
        BuildingKind::HydroPlant => {
            p.quad((-0.85, -0.5), (0.85, -0.5), (0.6, 0.55), (-0.6, 0.55), c(170, 170, 165));
            p.rect(-0.85, -0.6, 1.7, 0.14, c(130, 130, 128));
            for x in [-0.4, 0.0, 0.4] {
                p.rect(x - 0.07, 0.2, 0.14, 0.35, WATER);
            }
            p.rect(-0.6, 0.55, 1.2, 0.15, WATER);
            bolt(center + vec2(0.0, -0.15) * s, s * 0.28, POWER);
        }
    }
}

/// Дочерний город: поменьше мэрии, с флажком.
pub fn town(center: Vec2, s: f32, flag: Color) {
    let p = P { c: center, s };
    p.rect(-0.85, 0.35, 1.7, 0.18, c(200, 192, 172));
    p.rect(-0.75, -0.2, 0.7, 0.55, c(232, 220, 190));
    p.tri((-0.85, -0.2), (-0.4, -0.6), (0.05, -0.2), c(176, 72, 52));
    p.rect(0.05, -0.45, 0.7, 0.8, c(220, 214, 200));
    p.tri((0.0, -0.45), (0.4, -0.8), (0.8, -0.45), c(150, 60, 45));
    for (x, y) in [(-0.6, -0.05), (-0.3, -0.05), (0.2, -0.3), (0.5, -0.3), (0.2, 0.0), (0.5, 0.0)] {
        p.rect(x, y, 0.14, 0.14, c(140, 190, 230));
    }
    p.line((0.4, -0.8), (0.4, -1.15), 0.04, c(60, 60, 60));
    p.rect(0.4, -1.15, 0.3, 0.18, flag);
}

/// Колба — значок науки.
pub fn science_icon(center: Vec2, s: f32) {
    let p = P { c: center, s };
    let glass = c(150, 220, 255);
    p.rect(-0.15, -0.8, 0.3, 0.6, glass);
    p.tri((-0.15, -0.2), (0.15, -0.2), (0.0, -0.2), glass);
    p.quad((-0.15, -0.25), (0.15, -0.25), (0.65, 0.65), (-0.65, 0.65), glass);
    p.quad((-0.4, 0.2), (0.4, 0.2), (0.62, 0.62), (-0.62, 0.62), c(90, 200, 120));
    p.rect(-0.25, -0.88, 0.5, 0.12, c(220, 230, 240));
}

/// Знак радиации.
pub fn trefoil(center: Vec2, r: f32, bg: Color, fg: Color) {
    draw_circle(center.x, center.y, r, bg);
    for k in 0..3 {
        let a0 = (-90.0 + k as f32 * 120.0 - 30.0_f32).to_radians();
        for i in 0..6 {
            let a = a0 + (i as f32 / 6.0) * 60.0_f32.to_radians();
            let b = a0 + ((i + 1) as f32 / 6.0) * 60.0_f32.to_radians();
            let (r1, r2) = (r * 0.28, r * 0.9);
            let p1 = center + vec2(a.cos(), a.sin()) * r1;
            let p2 = center + vec2(a.cos(), a.sin()) * r2;
            let p3 = center + vec2(b.cos(), b.sin()) * r2;
            let p4 = center + vec2(b.cos(), b.sin()) * r1;
            draw_triangle(p1, p2, p3, fg);
            draw_triangle(p1, p3, p4, fg);
        }
    }
    draw_circle(center.x, center.y, r * 0.2, fg);
    draw_circle(center.x, center.y, r * 0.12, bg);
}

/// Большая мэрия на всю клетку; `flag` — цвет игрока.
pub fn city_hall(center: Vec2, s: f32, flag: Color) {
    let p = P { c: center, s };
    let stone = c(238, 232, 214);
    p.rect(-0.95, 0.72, 1.9, 0.08, flag);
    p.circle(0.0, -0.62, 0.32, c(120, 160, 170));
    p.rect(-0.08, -1.0, 0.16, 0.12, c(120, 160, 170));
    p.rect(-1.0, 0.5, 2.0, 0.22, c(200, 192, 172));
    p.rect(-0.88, -0.18, 1.76, 0.7, stone);
    for i in 0..6 {
        p.rect(-0.75 + i as f32 * 0.28, -0.08, 0.1, 0.56, c(190, 182, 162));
    }
    p.tri((-1.0, -0.15), (0.0, -0.58), (1.0, -0.15), c(225, 218, 198));
    p.line((-1.0, -0.15), (1.0, -0.15), 0.05, c(170, 160, 140));
    p.rect(-0.13, 0.15, 0.26, 0.37, c(100, 80, 60));
}

/// Белая пиктограмма юнита для круглого значка.
pub fn unit_icon(kind: UnitKind, center: Vec2, s: f32, fg: Color) {
    let p = P { c: center, s };
    let dk = shade(fg, 0.55);
    match kind {
        UnitKind::AntiTank => {
            // низкое орудие со щитом
            p.quad((-0.45, -0.25), (0.05, -0.25), (0.05, 0.25), (-0.45, 0.2), fg);
            p.line((-0.1, -0.05), (0.85, -0.2), 0.1, fg);
            p.line((-0.3, 0.2), (-0.8, 0.5), 0.08, fg);
            p.line((-0.1, 0.2), (0.3, 0.5), 0.08, fg);
            p.circle(-0.2, 0.32, 0.18, fg);
            p.circle(-0.2, 0.32, 0.08, dk);
        }
        UnitKind::Infantry => {
            p.circle(0.0, -0.42, 0.2, fg);
            p.tri((-0.3, -0.25), (0.3, -0.25), (0.0, -0.35), fg);
            p.quad((-0.28, -0.2), (0.28, -0.2), (0.22, 0.25), (-0.22, 0.25), fg);
            p.rect(-0.22, 0.25, 0.18, 0.4, fg);
            p.rect(0.04, 0.25, 0.18, 0.4, fg);
            p.line((0.42, -0.55), (0.12, 0.35), 0.1, fg);
        }
        UnitKind::Apc => {
            p.quad((-0.7, 0.2), (0.7, 0.2), (0.7, -0.15), (-0.7, -0.15), fg);
            p.quad((-0.5, -0.15), (0.45, -0.15), (0.3, -0.4), (-0.4, -0.4), fg);
            for x in [-0.45, 0.0, 0.45] {
                p.circle(x, 0.3, 0.17, fg);
                p.circle(x, 0.3, 0.07, dk);
            }
        }
        UnitKind::Tank => {
            p.rect(-0.72, 0.08, 1.44, 0.32, fg);
            for i in 0..5 {
                p.circle(-0.56 + i as f32 * 0.28, 0.24, 0.08, dk);
            }
            p.quad((-0.6, 0.08), (0.62, 0.08), (0.5, -0.12), (-0.5, -0.12), fg);
            p.rect(-0.3, -0.38, 0.55, 0.28, fg);
            p.line((0.2, -0.26), (0.85, -0.36), 0.11, fg);
        }
        UnitKind::PatrolBoat => {
            p.quad((-0.7, 0.0), (0.75, 0.0), (0.5, 0.3), (-0.6, 0.3), fg);
            p.rect(-0.25, -0.3, 0.4, 0.3, fg);
            p.line((0.15, -0.2), (0.55, -0.25), 0.06, fg);
        }
        UnitKind::Transport => {
            p.quad((-0.8, 0.05), (0.8, 0.05), (0.6, 0.35), (-0.65, 0.35), fg);
            p.rect(-0.55, -0.35, 0.9, 0.4, shade(fg, 0.85));
            p.rect(0.4, -0.5, 0.2, 0.55, fg);
        }
        UnitKind::Destroyer => {
            p.quad((-0.85, 0.05), (0.9, 0.05), (0.65, 0.3), (-0.75, 0.3), fg);
            p.rect(-0.2, -0.25, 0.4, 0.3, fg);
            p.rect(-0.05, -0.5, 0.12, 0.25, fg);
            p.rect(-0.65, -0.1, 0.22, 0.15, fg);
            p.line((-0.55, -0.05), (-0.85, -0.15), 0.06, fg);
            p.rect(0.45, -0.1, 0.22, 0.15, fg);
            p.line((0.55, -0.05), (0.85, -0.15), 0.06, fg);
        }
        UnitKind::Submarine => {
            p.quad((-0.8, 0.0), (0.7, 0.0), (0.8, 0.12), (-0.7, 0.25), fg);
            p.circle(0.7, 0.12, 0.12, fg);
            p.circle(-0.7, 0.12, 0.13, fg);
            p.rect(-0.15, -0.3, 0.3, 0.32, fg);
            p.line((0.0, -0.3), (0.0, -0.55), 0.05, fg);
        }
        UnitKind::Cruiser => {
            p.quad((-0.9, 0.0), (0.95, 0.0), (0.7, 0.35), (-0.8, 0.35), fg);
            p.rect(-0.3, -0.35, 0.55, 0.35, fg);
            p.rect(-0.05, -0.6, 0.15, 0.25, fg);
            for x in [-0.7, 0.45] {
                p.rect(x, -0.15, 0.28, 0.16, fg);
                p.line((x + 0.14, -0.1), (x + if x < 0.0 { -0.2 } else { 0.5 }, -0.22), 0.07, fg);
            }
        }
        UnitKind::Settlers => {
            // повозка с флагом
            p.quad((-0.7, -0.05), (0.6, -0.05), (0.5, 0.3), (-0.6, 0.3), fg);
            p.circle(-0.4, 0.4, 0.17, fg);
            p.circle(0.3, 0.4, 0.17, fg);
            p.circle(-0.4, 0.4, 0.07, dk);
            p.circle(0.3, 0.4, 0.07, dk);
            p.quad((-0.6, -0.05), (0.5, -0.05), (0.35, -0.45), (-0.45, -0.45), shade(fg, 0.85));
            p.line((0.6, -0.05), (0.6, -0.85), 0.06, fg);
            p.tri((0.6, -0.85), (0.95, -0.72), (0.6, -0.58), fg);
        }
        UnitKind::Artillery => {
            p.line((-0.55, 0.3), (0.75, -0.5), 0.17, fg);
            p.line((-0.1, 0.25), (-0.75, 0.5), 0.1, fg);
            p.circle(-0.1, 0.25, 0.3, fg);
            p.circle(-0.1, 0.25, 0.15, dk);
        }
    }
}

/// Значок залежи в клетке.
pub fn deposit_icon(d: buildastrat_core::defs::Deposit, center: Vec2, s: f32) {
    use buildastrat_core::defs::Deposit;
    let p = P { c: center, s };
    match d {
        Deposit::Iron => {
            p.quad((-0.7, 0.3), (0.5, 0.3), (0.7, -0.1), (-0.5, -0.1), c(140, 90, 70));
            p.quad((-0.5, -0.1), (0.7, -0.1), (0.55, -0.35), (-0.35, -0.35), c(175, 120, 95));
        }
        Deposit::Coal => {
            p.circle(-0.3, 0.1, 0.35, c(25, 25, 28));
            p.circle(0.25, 0.15, 0.3, c(40, 40, 44));
            p.circle(0.0, -0.2, 0.3, c(30, 30, 34));
        }
        Deposit::Uranium => trefoil(center, s * 0.6, c(160, 230, 60), c(25, 30, 20)),
    }
}
