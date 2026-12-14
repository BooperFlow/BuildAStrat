//! Карта: большие клетки (гексы) по 6 маленьких клеток (слотов) в каждой.

use crate::defs::{Deposit, Infra, Terrain};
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
    /// Залежь полезных ископаемых.
    #[serde(default)]
    pub deposit: Option<Deposit>,
    /// По клетке течёт река.
    #[serde(default)]
    pub river: bool,
    /// Сколько уже добыто из залежи (запасы конечны).
    #[serde(default)]
    pub mined: u16,
    /// Мины: чьи (видны только хозяину).
    #[serde(default)]
    pub mines: Option<u8>,
    /// Залежь (или шельфовая нефть) скрыта: видна только после геологоразведки.
    #[serde(default)]
    pub hidden: bool,
    /// Следы войны: ходов до восстановления (воронки, руины).
    #[serde(default)]
    pub scar: u8,
}

impl Tile {
    pub fn new(terrain: Terrain, oil: bool) -> Self {
        Tile { terrain, oil, infra: 0, slots: [Slot::Empty; 6], owner: None, infra_owner: None, fallout: 0, deposit: None, river: false, mined: 0, mines: None, hidden: false, scar: 0 }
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
    /// Карта-глобус (замкнута по горизонтали).
    pub globe: bool,
    pub water: u8,
    pub relief: u8,
    pub forest: u8,
    pub desert: u8,
    pub oil: u8,
    /// Климатические пояса: льды и тундра у полюсов, джунгли у экватора, степи, болота.
    pub climate: bool,
}

impl Default for MapGen {
    fn default() -> Self {
        MapGen { world: WorldType::Standard, globe: true, water: 1, relief: 1, forest: 1, desert: 1, oil: 1, climate: true }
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
    /// Глобус: карта замкнута по горизонтали (уйдя влево, придёшь справа).
    #[serde(default)]
    pub wrap: bool,
}

impl Map {
    pub fn index(&self, h: Hex) -> Option<usize> {
        let (mut c, r) = h.to_offset();
        if self.wrap {
            c = c.rem_euclid(self.width);
        }
        (c >= 0 && r >= 0 && c < self.width && r < self.height).then(|| (r * self.width + c) as usize)
    }

    /// Каноническая запись клетки (на глобусе — внутри основной ширины карты).
    pub fn canon(&self, h: Hex) -> Hex {
        if !self.wrap {
            return h;
        }
        let (c, r) = h.to_offset();
        Hex::from_offset(c.rem_euclid(self.width), r)
    }

    /// Сдвиг на одну ширину карты (в осевых координатах).
    fn shift(&self, k: i32) -> Hex {
        Hex::new(self.width * k, 0)
    }

    /// Расстояние с учётом замкнутости глобуса.
    pub fn dist(&self, a: Hex, b: Hex) -> i32 {
        if !self.wrap {
            return a.distance(b);
        }
        (-1..=1).map(|k| {
            let s = self.shift(k);
            a.distance(Hex::new(b.q + s.q, b.r))
        }).min().unwrap()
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

    /// Рядом вода: море, озеро или река (в самой клетке или по соседству).
    pub fn near_water(&self, h: Hex) -> bool {
        self.get(h).is_some_and(|t| t.river) || h.neighbors().iter().any(|n| self.get(*n).is_some_and(|t| t.terrain.is_water() || t.river))
    }

    /// На побережье: по соседству море или океан.
    pub fn coastal(&self, h: Hex) -> bool {
        h.neighbors().iter().any(|n| self.get(*n).is_some_and(|t| t.terrain.is_water()))
    }

    /// Разбросать залежи (для новых карт и старых сохранений без них).
    pub fn scatter_deposits(&mut self, seed: u64) {
        self.scatter_deposits_ex(seed, false)
    }

    /// `geology` — часть залежей скрыта, запасы разные, есть нефть на шельфе.
    pub fn scatter_deposits_ex(&mut self, seed: u64, geology: bool) {
        let mut rng = Rng::new(seed ^ 0xD3_9051_7A11);
        for i in 0..self.tiles.len() {
            let t = &mut self.tiles[i];
            if geology && t.terrain == Terrain::Water && !t.oil {
                // нефть на шельфе — только для геологоразведки
                if rng.f32() < 0.035 {
                    t.oil = true;
                    t.hidden = true;
                }
                continue;
            }
            if !t.terrain.buildable() || t.oil || t.deposit.is_some() {
                let _ = rng.f32();
                continue;
            }
            let r = rng.f32();
            let (iron, coal, uran) = match t.terrain {
                Terrain::Hills => (0.12, 0.06, 0.015),
                Terrain::Forest => (0.03, 0.08, 0.0),
                Terrain::Desert => (0.03, 0.02, 0.03),
                _ => (0.04, 0.03, 0.005),
            };
            t.deposit = if r < iron {
                Some(Deposit::Iron)
            } else if r < iron + coal {
                Some(Deposit::Coal)
            } else if r < iron + coal + uran {
                Some(Deposit::Uranium)
            } else {
                None
            };
            if geology {
                if let Some(d) = t.deposit {
                    // запасы у залежей разные, треть — не видна без разведки
                    t.mined = (rng.f32() * 0.6 * d.capacity() as f32) as u16;
                    t.hidden = rng.f32() < 0.35;
                }
            }
        }
    }

    /// Генерация карты и стартовых позиций игроков. Детерминирована по `seed` и настройкам.
    pub fn generate(width: i32, height: i32, seed: u64, players: usize) -> (Map, Vec<Hex>) {
        Self::generate_with(width, height, seed, players, &MapGen::default())
    }

    pub fn generate_with(width: i32, height: i32, seed: u64, players: usize, gen: &MapGen) -> (Map, Vec<Hex>) {
        let wrap = gen.globe;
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
                // на глобусе море только у полюсов (сверху и снизу)
                let edge = if wrap { ey } else { ex.max(ey) };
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
        let wet_mid = pct(&wet, 0.5);

        let mut tiles = Vec::with_capacity(n);
        for i in 0..n {
            let (e, m) = (elev[i], wet[i]);
            let mut terrain = if e < water_t {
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
            // климатические пояса по широте
            if gen.climate && !terrain.is_water() && terrain != Terrain::Mountains {
                let row = i as i32 / width;
                let lat = (row as f32 / (height - 1) as f32 - 0.5).abs() * 2.0;
                terrain = if lat > 0.9 {
                    Terrain::Ice
                } else if lat > 0.74 {
                    if terrain == Terrain::Forest || terrain == Terrain::Hills { terrain } else { Terrain::Tundra }
                } else if lat < 0.2 && (terrain == Terrain::Forest || (terrain == Terrain::Plains && m > wet_mid)) {
                    Terrain::Jungle
                } else if lat < 0.2 && terrain == Terrain::Plains {
                    Terrain::Desert
                } else if (0.35..0.7).contains(&lat) && terrain == Terrain::Plains && m < wet_mid && rng.f32() < 0.6 {
                    Terrain::Steppe
                } else if terrain == Terrain::Plains && e < water_t + 0.025 && m > wet_mid {
                    Terrain::Swamp
                } else {
                    terrain
                };
            }
            let oil_chance = if terrain == Terrain::Desert { 0.18 } else { 0.04 } * oil_mul;
            let oil = terrain.buildable() && rng.f32() < oil_chance;
            tiles.push(Tile::new(terrain, oil));
        }
        let mut map = Map { width, height, tiles, wrap };

        // Океан: вода дальше 2 клеток от суши
        let land: Vec<bool> = map.tiles.iter().map(|t| !t.terrain.is_water()).collect();
        for i in 0..map.tiles.len() {
            if map.tiles[i].terrain == Terrain::Water {
                let h = map.hex_at(i);
                let near_land = h.range(2).any(|x| map.index(x).is_some_and(|j| land[j]));
                if !near_land {
                    map.tiles[i].terrain = Terrain::Ocean;
                }
            }
        }
        // Реки: от возвышенностей вниз по склону к воде
        let sources = ((width * height) as usize / 90).max(2);
        for _ in 0..sources {
            let start = (rng.f32() * map.tiles.len() as f32) as usize % map.tiles.len();
            if !matches!(map.tiles[start].terrain, Terrain::Hills | Terrain::Mountains) {
                continue;
            }
            let mut cur = start;
            for _ in 0..40 {
                let h = map.hex_at(cur);
                let next = h.neighbors().iter().filter_map(|n| map.index(*n)).min_by(|a, b| elev[*a].total_cmp(&elev[*b]));
                let Some(nx) = next else { break };
                if map.tiles[nx].terrain.is_water() {
                    break;
                }
                if elev[nx] >= elev[cur] {
                    break;
                }
                if map.tiles[nx].terrain != Terrain::Mountains {
                    map.tiles[nx].river = true;
                }
                cur = nx;
            }
        }
        map.scatter_deposits_ex(seed, true);

        // Стартовые позиции — по эллипсу вокруг центра.
        let mut starts = Vec::new();
        let (cx, cy) = (width as f32 / 2.0, height as f32 / 2.0);
        for i in 0..players {
            let a = std::f32::consts::PI + std::f32::consts::TAU * i as f32 / players as f32;
            let col = (cx + a.cos() * width as f32 * 0.32).round() as i32;
            let row = (cy + a.sin() * height as f32 * 0.30).round() as i32;
            let hex = Hex::from_offset(col.clamp(2, width - 3), row.clamp(2, height - 3));
            for h in hex.range(2) {
                if let Some(t) = map.get_mut(h) {
                    // у столицы — обжитая земля без льдов, болот и джунглей
                    if hex.distance(h) <= 1 || matches!(t.terrain, Terrain::Ice | Terrain::Swamp | Terrain::Jungle | Terrain::Tundra) {
                        *t = Tile::new(Terrain::Plains, false);
                    }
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
            // железо и уголь рядом со столицей — без стали не построить ничего
            for (dir, dep) in [(0usize, Deposit::Iron), (3usize, Deposit::Coal)] {
                if let Some(t) = map.get_mut(hex.neighbor(dir).neighbor(dir)) {
                    *t = Tile::new(Terrain::Hills, false);
                    t.deposit = Some(dep);
                }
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
        let b = self.canon(b);
        while let Some(h) = q.pop_front() {
            if h == b {
                return;
            }
            for n in h.neighbors() {
                let n = self.canon(n);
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
