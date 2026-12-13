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
    /// Чьи коммуникации проложены в клетке (None — владельца территории).
    #[serde(default)]
    pub infra_owner: Option<u8>,
    /// Радиоактивное заражение: сколько ходов ещё осталось.
    #[serde(default)]
    pub fallout: u8,
}

impl Tile {
    pub fn new(terrain: Terrain, oil: bool) -> Self {
        Tile { terrain, oil, infra: 0, slots: [Slot::Empty; 6], owner: None, infra_owner: None, fallout: 0 }
    }

    /// Владелец коммуникаций в клетке.
    pub fn infra_by(&self) -> Option<u8> {
        if self.infra == 0 {
            None
        } else {
            self.infra_owner.or(self.owner)
        }
    }

    pub fn has(&self, infra: Infra) -> bool {
        self.infra & infra.bit() != 0
    }
}

/// Тип мира.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WorldType {
    #[default]
    Standard,
    Pangaea,
    Continents,
    Archipelago,
    Highlands,
    Desert,
}

impl WorldType {
    pub const ALL: [WorldType; 6] = [WorldType::Standard, WorldType::Pangaea, WorldType::Continents, WorldType::Archipelago, WorldType::Highlands, WorldType::Desert];

    pub fn name(self) -> &'static str {
        match self {
            WorldType::Standard => "Стандартный",
            WorldType::Pangaea => "Пангея",
            WorldType::Continents => "Континенты",
            WorldType::Archipelago => "Архипелаг",
            WorldType::Highlands => "Нагорье",
            WorldType::Desert => "Пустынный мир",
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            WorldType::Standard => "Смешанная местность, море по краям.",
            WorldType::Pangaea => "Один большой материк в центре.",
            WorldType::Continents => "Два материка, соединённые перешейком.",
            WorldType::Archipelago => "Много островов; между столицами — узкие перешейки.",
            WorldType::Highlands => "Много холмов и гор, мало воды.",
            WorldType::Desert => "Пустыни и нефть, мало лесов и воды.",
        }
    }
}

/// Настройки генерации карты: 0 — мало, 1 — обычно, 2 — много.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MapGen {
    pub world: WorldType,
    pub water: u8,
    pub relief: u8,
    pub forest: u8,
    pub desert: u8,
    pub oil: u8,
}

impl Default for MapGen {
    fn default() -> Self {
        MapGen { world: WorldType::Standard, water: 1, relief: 1, forest: 1, desert: 1, oil: 1 }
    }
}

impl MapGen {
    pub const LEVELS: [&'static str; 3] = ["Мало", "Обычно", "Много"];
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

    /// Генерация карты и стартовых позиций игроков. Детерминирована по `seed` и настройкам.
    pub fn generate(width: i32, height: i32, seed: u64, players: usize) -> (Map, Vec<Hex>) {
        Self::generate_with(width, height, seed, players, &MapGen::default())
    }

    pub fn generate_with(width: i32, height: i32, seed: u64, players: usize, gen: &MapGen) -> (Map, Vec<Hex>) {
        // тип мира смещает базовые ползунки
        let mut g = *gen;
        let bump = |v: u8, d: i8| (v as i8 + d).clamp(0, 2) as u8;
        match g.world {
            WorldType::Archipelago => g.water = bump(g.water, 1),
            WorldType::Highlands => {
                g.relief = bump(g.relief, 1);
                g.water = bump(g.water, -1);
            }
            WorldType::Desert => {
                g.desert = bump(g.desert, 1);
                g.forest = bump(g.forest, -1);
                g.oil = bump(g.oil, 1);
                g.water = bump(g.water, -1);
            }
            _ => {}
        }
        let gen = &g;
        let lv = |v: u8, a: f32, b: f32, c: f32| [a, b, c][v.min(2) as usize];
        let mut rng = Rng::new(seed);
        let elev_a = Noise::new(&mut rng, width, height, if gen.world == WorldType::Archipelago { 3.5 } else { 7.0 });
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
                let (nx, ny) = (col as f32 / (width - 1) as f32 - 0.5, row as f32 / (height - 1) as f32 - 0.5);
                match gen.world {
                    // купол в центре
                    WorldType::Pangaea => e += 0.55 * (1.0 - (nx * nx * 3.2 + ny * ny * 3.2).sqrt()).max(0.0),
                    // два купола слева и справа
                    WorldType::Continents => {
                        let d = ((nx.abs() - 0.25).powi(2) * 6.0 + ny * ny * 4.0).sqrt();
                        e += 0.5 * (1.0 - d).max(0.0) - if nx.abs() < 0.06 { 0.25 } else { 0.0 };
                    }
                    _ => {}
                }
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
        let mut water_p = lv(gen.water, 0.08, 0.20, 0.34);
        if gen.world == WorldType::Archipelago {
            water_p = (water_p + 0.12).min(0.55);
        }
        let (hills_p, mount_p) = (lv(gen.relief, 0.90, 0.80, 0.68), lv(gen.relief, 0.97, 0.92, 0.85));
        let (water_t, hills_t, mount_t) = (pct(&elev, water_p), pct(&elev, hills_p), pct(&elev, mount_p));
        let (desert_t, forest_t) = (pct(&wet, lv(gen.desert, 0.05, 0.15, 0.30)), pct(&wet, lv(gen.forest, 0.85, 0.68, 0.48)));
        let oil_mul = lv(gen.oil, 0.4, 1.0, 2.0);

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
            let oil_chance = if terrain == Terrain::Desert { 0.18 } else { 0.04 } * oil_mul;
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
        // флота нет — гарантируем сухопутный путь между всеми столицами
        for i in 1..starts.len() {
            map.ensure_land_path(starts[0], starts[i]);
        }
        (map, starts)
    }

    fn passable(&self, h: Hex) -> bool {
        self.get(h).is_some_and(|t| t.terrain.move_cost().is_some())
    }

    /// Если между a и b нет пути по суше — прорезать перешеек (равнина вдоль прямой).
    fn ensure_land_path(&mut self, a: Hex, b: Hex) {
        let mut seen = std::collections::HashSet::from([a]);
        let mut q = std::collections::VecDeque::from([a]);
        while let Some(h) = q.pop_front() {
            if h == b {
                return;
            }
            for n in h.neighbors() {
                if self.passable(n) && seen.insert(n) {
                    q.push_back(n);
                }
            }
        }
        let n = a.distance(b).max(1);
        let (ax, ay) = a.to_pixel(1.0);
        let (bx, by) = b.to_pixel(1.0);
        for i in 0..=n {
            let t = i as f32 / n as f32;
            let h = Hex::from_pixel(ax + (bx - ax) * t, ay + (by - ay) * t, 1.0);
            for x in [h, h.neighbor(1)] {
                if let Some(tile) = self.get_mut(x) {
                    if tile.terrain.move_cost().is_none() {
                        tile.terrain = Terrain::Plains;
                    }
                }
            }
        }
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
