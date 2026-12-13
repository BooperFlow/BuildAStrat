//! Карта: большие клетки (гексы) по 6 маленьких клеток (слотов) в каждой.

use crate::defs::{Infra, Terrain};
use crate::hex::Hex;
use crate::rng::Rng;
use serde::{Deserialize, Serialize};

/// Маленькая клетка: пусто, (часть) здания или юнит.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Slot {
    Empty,
    Building(u32),
    Unit(u32),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tile {
    pub terrain: Terrain,
    pub oil: bool,
    /// Битовая маска `Infra::bit()`.
    pub infra: u8,
    pub slots: [Slot; 6],
    /// Владелец территории (пересчитывается из зданий).
    pub owner: Option<u8>,
}

impl Tile {
    pub fn new(terrain: Terrain, oil: bool) -> Self {
        Tile { terrain, oil, infra: 0, slots: [Slot::Empty; 6], owner: None }
    }

    pub fn has(&self, infra: Infra) -> bool {
        self.infra & infra.bit() != 0
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Map {
    pub width: i32,
    pub height: i32,
    pub tiles: Vec<Tile>,
}

impl Map {
    pub fn index(&self, h: Hex) -> Option<usize> {
        let (c, r) = h.to_offset();
        (c >= 0 && r >= 0 && c < self.width && r < self.height).then(|| (r * self.width + c) as usize)
    }

    pub fn hex_at(&self, idx: usize) -> Hex {
        let i = idx as i32;
        Hex::from_offset(i % self.width, i / self.width)
    }

    pub fn get(&self, h: Hex) -> Option<&Tile> {
        self.index(h).map(|i| &self.tiles[i])
    }

    pub fn get_mut(&mut self, h: Hex) -> Option<&mut Tile> {
        self.index(h).map(move |i| &mut self.tiles[i])
    }

    pub fn hexes(&self) -> impl Iterator<Item = Hex> + '_ {
        (0..self.tiles.len()).map(|i| self.hex_at(i))
    }

    pub fn near_water(&self, h: Hex) -> bool {
        h.neighbors().iter().any(|n| self.get(*n).is_some_and(|t| t.terrain == Terrain::Water))
    }

    /// Генерация карты и стартовых позиций игроков. Детерминирована по `seed`.
    pub fn generate(width: i32, height: i32, seed: u64, players: usize) -> (Map, Vec<Hex>) {
        let mut rng = Rng::new(seed);
        let elev_a = Noise::new(&mut rng, width, height, 7.0);
        let elev_b = Noise::new(&mut rng, width, height, 3.0);
        let moist = Noise::new(&mut rng, width, height, 5.0);

        let n = (width * height) as usize;
        let mut elev = Vec::with_capacity(n);
        let mut wet = Vec::with_capacity(n);
        for row in 0..height {
            for col in 0..width {
                let x = col as f32 + if row & 1 == 1 { 0.5 } else { 0.0 };
                let y = row as f32 * 0.866;
                let mut e = elev_a.sample(x, y) * 0.7 + elev_b.sample(x, y) * 0.3;
                // Края карты опускаем — по периметру появляется море.
                let ex = (col as f32 / (width - 1) as f32 - 0.5).abs() * 2.0;
                let ey = (row as f32 / (height - 1) as f32 - 0.5).abs() * 2.0;
                let edge = ex.max(ey);
                if edge > 0.8 {
                    e -= (edge - 0.8) * 1.5;
                }
                elev.push(e);
                wet.push(moist.sample(x, y));
            }
        }
        let pct = |v: &Vec<f32>, p: f32| {
            let mut s = v.clone();
            s.sort_by(|a, b| a.total_cmp(b));
            s[((s.len() - 1) as f32 * p) as usize]
        };
        let (water_t, hills_t, mount_t) = (pct(&elev, 0.20), pct(&elev, 0.80), pct(&elev, 0.92));
        let (desert_t, forest_t) = (pct(&wet, 0.15), pct(&wet, 0.68));

        let mut tiles = Vec::with_capacity(n);
        for i in 0..n {
            let (e, m) = (elev[i], wet[i]);
            let terrain = if e < water_t {
                Terrain::Water
            } else if e > mount_t {
                Terrain::Mountains
            } else if e > hills_t {
                Terrain::Hills
            } else if m > forest_t {
                Terrain::Forest
            } else if m < desert_t {
                Terrain::Desert
            } else {
                Terrain::Plains
            };
            let oil_chance = if terrain == Terrain::Desert { 0.18 } else { 0.04 };
            let oil = terrain.buildable() && rng.f32() < oil_chance;
            tiles.push(Tile::new(terrain, oil));
        }
        let mut map = Map { width, height, tiles };

        // Стартовые позиции — по эллипсу вокруг центра.
        let mut starts = Vec::new();
        let (cx, cy) = (width as f32 / 2.0, height as f32 / 2.0);
        for i in 0..players {
            let a = std::f32::consts::PI + std::f32::consts::TAU * i as f32 / players as f32;
            let col = (cx + a.cos() * width as f32 * 0.32).round() as i32;
            let row = (cy + a.sin() * height as f32 * 0.30).round() as i32;
            let hex = Hex::from_offset(col.clamp(2, width - 3), row.clamp(2, height - 3));
            for h in hex.range(1) {
                if let Some(t) = map.get_mut(h) {
                    *t = Tile::new(Terrain::Plains, false);
                }
            }
            // Гарантированный водоём и нефть рядом со стартом.
            let lake = hex.neighbor(2).neighbor(2);
            for h in [lake, lake.neighbor(3)] {
                if let Some(t) = map.get_mut(h) {
                    *t = Tile::new(Terrain::Water, false);
                }
            }
            if let Some(t) = map.get_mut(hex.neighbor(5).neighbor(5)) {
                *t = Tile::new(Terrain::Desert, true);
            }
            starts.push(hex);
        }
        (map, starts)
    }
}

/// Простой value-noise с билинейной интерполяцией.
struct Noise {
    gw: usize,
    cell: f32,
    vals: Vec<f32>,
}

impl Noise {
    fn new(rng: &mut Rng, width: i32, height: i32, cell: f32) -> Self {
        let gw = (width as f32 / cell).ceil() as usize + 2;
        let gh = (height as f32 / cell).ceil() as usize + 2;
        let vals = (0..gw * gh).map(|_| rng.f32()).collect();
        Noise { gw, cell, vals }
    }

    fn sample(&self, x: f32, y: f32) -> f32 {
        let (fx, fy) = (x / self.cell, y / self.cell);
        let (ix, iy) = (fx.floor() as usize, fy.floor() as usize);
        let s = |t: f32| t * t * (3.0 - 2.0 * t);
        let (tx, ty) = (s(fx.fract()), s(fy.fract()));
        let v = |x: usize, y: usize| self.vals[y * self.gw + x];
        let a = v(ix, iy) + (v(ix + 1, iy) - v(ix, iy)) * tx;
        let b = v(ix, iy + 1) + (v(ix + 1, iy + 1) - v(ix, iy + 1)) * tx;
        a + (b - a) * ty
    }
}
