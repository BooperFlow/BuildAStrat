//! Население по городам: каждый город — свои жители, своя вместимость и свои
//! рабочие места (здание работает на город, в чьей зоне стоит). Жители
//! переезжают по дорогам туда, где лучше: работа, энергия, безопасность, чистый
//! воздух. Потерянный город даёт беженцев; захваченный — нелояльных жителей.
//! Число `Player::population` — всегда сумма жителей всех городов державы.

use crate::defs::BuildingKind;
use crate::hex::Hex;
use crate::state::*;
use std::collections::{BTreeMap, HashMap};

/// Лояльность жителей захваченного или переданного города.
pub const CAPTURED_LOYALTY: i32 = 30;

/// Сводка по городу для интерфейса и ИИ.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CityReport {
    pub pop: i64,
    pub cap: i64,
    /// Рабочих мест в зоне города: нужно / занято.
    pub jobs: i64,
    pub jobs_used: i64,
    pub growth: i64,
    /// Привлекательность (−10…10): куда переезжают жители.
    pub attract: i32,
    pub loyalty: i32,
    /// Почему город привлекателен или нет.
    pub reasons: Vec<(&'static str, i32)>,
}

/// Загрязняющие производства (портят жизнь рядом с жильём).
pub fn polluter(k: BuildingKind) -> bool {
    matches!(k, BuildingKind::CoalPlant | BuildingKind::PowerPlant | BuildingKind::SteelMill | BuildingKind::Refinery | BuildingKind::MilitaryFactory)
}

impl GameState {
    /// Свои города игрока (по номеру).
    pub fn cities_of(&self, p: PlayerId) -> Vec<&Building> {
        self.buildings.values().filter(|b| b.owner == p && b.kind.is_city()).collect()
    }

    /// К какому городу относится клетка: ближайший свой город, в зоне
    /// стройки которого она лежит; иначе — просто ближайший свой город.
    pub fn city_for(&self, p: PlayerId, hex: Hex) -> Option<u32> {
        let mut best: Option<(bool, i32, u32)> = None;
        for c in self.buildings.values().filter(|b| b.owner == p && b.kind.is_city()) {
            let d = self.map.dist(c.hex, hex);
            let r = if c.kind == BuildingKind::CityHall { CITY_RADIUS } else { TOWN_RADIUS };
            let key = (d > r, d, c.id);
            if best.is_none_or(|b| key < b) {
                best = Some(key);
            }
        }
        best.map(|b| b.2)
    }

    /// Вместимость городов без учёта энергии (для раскладки жителей).
    fn static_capacity(&self, p: PlayerId) -> BTreeMap<u32, i64> {
        let mut cap: BTreeMap<u32, i64> = self.cities_of(p).iter().map(|c| (c.id, c.kind.def().housing)).collect();
        for b in self.buildings.values().filter(|b| b.owner == p && !b.kind.is_city() && b.kind.def().housing > 0 && b.building == 0) {
            if let Some(c) = self.city_for(p, b.hex) {
                *cap.entry(c).or_default() += b.kind.def().housing;
            }
        }
        cap
    }

    /// Жители по городам. Если сумма разошлась с числом жителей державы
    /// (старое сохранение, правка), разница раскладывается по вместимости.
    pub fn city_pops(&self, p: PlayerId) -> BTreeMap<u32, i64> {
        let mut pops: BTreeMap<u32, i64> = self.cities_of(p).iter().map(|c| (c.id, c.pop.max(0))).collect();
        if pops.is_empty() {
            return pops;
        }
        let total = self.players[p as usize].population.max(0);
        let sum: i64 = pops.values().sum();
        if sum == total {
            return pops;
        }
        let cap = self.static_capacity(p);
        let mut diff = total - sum;
        // по одному жителю: прибавка — туда, где больше свободного места; убыль — где больше людей
        let mut guard = 0;
        while diff != 0 && guard < 100_000 {
            guard += 1;
            let pick = if diff > 0 {
                pops.iter().max_by_key(|(id, v)| (cap.get(id).copied().unwrap_or(0) - **v, std::cmp::Reverse(**id))).map(|(id, _)| *id)
            } else {
                pops.iter().filter(|(_, v)| **v > 0).max_by_key(|(id, v)| (**v, std::cmp::Reverse(**id))).map(|(id, _)| *id)
            };
            let Some(id) = pick else { break };
            let step = diff.signum() * (diff.abs() / pops.len() as i64).max(1);
            let v = pops.get_mut(&id).unwrap();
            let step = if step < 0 { step.max(-*v) } else { step };
            *v += step;
            diff -= step;
        }
        pops
    }

    /// Записать раскладку жителей в города (после правок общего числа).
    pub(crate) fn sync_city_pops(&mut self, p: PlayerId) {
        for (id, v) in self.city_pops(p) {
            if let Some(b) = self.buildings.get_mut(&id) {
                b.pop = v;
            }
        }
    }

    /// Пересчитать число жителей державы как сумму по городам.
    pub(crate) fn total_from_cities(&mut self, p: PlayerId) {
        if self.cities_of(p).is_empty() {
            return; // правительство в изгнании: жители (если есть) — в войсках и лагерях
        }
        self.players[p as usize].population = self.cities_of(p).iter().map(|c| c.pop.max(0)).sum();
    }

    /// Призвать или переселить `n` жителей из города у клетки `hex`.
    /// Нет городов — из общего числа.
    pub(crate) fn take_people(&mut self, p: PlayerId, hex: Hex, n: i64) {
        self.sync_city_pops(p);
        match self.city_for(p, hex) {
            Some(c) => {
                let b = self.buildings.get_mut(&c).unwrap();
                let took = n.min(b.pop);
                b.pop -= took;
                // кого не хватило в городе — берут из соседних
                let mut rest = n - took;
                let others: Vec<u32> = self.cities_of(p).iter().filter(|o| o.id != c).map(|o| o.id).collect();
                for o in others {
                    if rest <= 0 {
                        break;
                    }
                    let b = self.buildings.get_mut(&o).unwrap();
                    let t = rest.min(b.pop);
                    b.pop -= t;
                    rest -= t;
                }
                self.total_from_cities(p);
            }
            None => self.players[p as usize].population = (self.players[p as usize].population - n).max(0),
        }
    }

    /// Жителей в городе у клетки (для призыва).
    pub fn people_near(&self, p: PlayerId, hex: Hex) -> i64 {
        match self.city_for(p, hex) {
            Some(c) => self.city_pops(p).get(&c).copied().unwrap_or(0),
            None => self.players[p as usize].population,
        }
    }

    /// Добавить жителей в город (основание, переселение, беженцы).
    pub(crate) fn add_people(&mut self, p: PlayerId, city: u32, n: i64) {
        self.sync_city_pops(p);
        if let Some(b) = self.buildings.get_mut(&city) {
            b.pop = (b.pop + n).max(0);
        }
        self.total_from_cities(p);
    }

    /// Город потерян: половина жителей уходит беженцами в другие города державы.
    pub(crate) fn city_lost(&mut self, b: &Building) {
        let p = b.owner;
        // жители уцелевших городов — как записаны (раскладка всегда синхронна)
        let pops: BTreeMap<u32, i64> = self.cities_of(p).iter().filter(|c| c.id != b.id).map(|c| (c.id, c.pop.max(0))).collect();
        let had = {
            let all: i64 = pops.values().sum();
            (self.players[p as usize].population - all).max(0)
        };
        let refugees = had / 2;
        let others: Vec<u32> = pops.keys().copied().collect();
        if let Some(first) = others.first() {
            // беженцы — в ближайший уцелевший город
            let to = others.iter().copied().min_by_key(|id| (self.map.dist(self.buildings[id].hex, b.hex), *id)).unwrap_or(*first);
            self.buildings.get_mut(&to).unwrap().pop += refugees;
            self.total_from_cities(p);
        } else {
            self.players[p as usize].population = refugees;
        }
    }

    /// Привлекательность городов и прочая сводка (по отчёту экономики).
    pub(crate) fn city_reports(&self, p: PlayerId, status: &BTreeMap<u32, crate::economy::BuildingStatus>, food_ok: bool) -> BTreeMap<u32, CityReport> {
        let pops = self.city_pops(p);
        let mut out: BTreeMap<u32, CityReport> = BTreeMap::new();
        let home: HashMap<u32, u32> = self.buildings.values().filter(|b| b.owner == p).filter_map(|b| Some((b.id, if b.kind.is_city() { b.id } else { self.city_for(p, b.hex)? }))).collect();
        for c in self.cities_of(p) {
            out.insert(c.id, CityReport { pop: pops.get(&c.id).copied().unwrap_or(0), loyalty: c.loyalty, ..Default::default() });
        }
        let mut powered_homes: HashMap<u32, (i64, i64)> = HashMap::new();
        for b in self.buildings.values().filter(|b| b.owner == p) {
            let Some(c) = home.get(&b.id).and_then(|c| out.get_mut(c)) else { continue };
            let d = b.kind.def();
            let active = status.get(&b.id).is_some_and(|s| s.active);
            let idle_pct = if b.kind == BuildingKind::Skyscraper { 20 } else { 40 };
            c.cap += if active { d.housing } else if b.building > 0 { 0 } else { d.housing * idle_pct / 100 };
            c.jobs += d.workers;
            if active {
                c.jobs_used += d.workers;
            }
            if d.housing > 0 && !b.kind.is_city() {
                let e = powered_homes.entry(home[&b.id]).or_default();
                e.0 += 1;
                e.1 += i64::from(active);
            }
        }
        let polluters: Vec<Hex> = self.buildings.values().filter(|b| b.owner == p && polluter(b.kind)).map(|b| b.hex).collect();
        let housing: Vec<(u32, Hex)> = self.buildings.values().filter(|b| b.owner == p && b.kind.def().housing > 0).filter_map(|b| Some((*home.get(&b.id)?, b.hex))).collect();
        for c in self.cities_of(p) {
            let r = out.get_mut(&c.id).unwrap();
            let mut why: Vec<(&'static str, i32)> = Vec::new();
            let free_jobs = r.jobs - r.jobs_used;
            let unemployed = r.pop - r.jobs;
            if free_jobs > 0 {
                why.push(("есть работа", 2));
            } else if unemployed > 3.max(r.pop / 2) {
                why.push(("безработица", -2));
            }
            match powered_homes.get(&c.id) {
                Some((n, on)) if *n > 0 && on == n => why.push(("свет и вода в домах", 1)),
                Some((n, on)) if *n > 0 && *on * 2 < *n => why.push(("дома без света и воды", -1)),
                _ => {}
            }
            let dirty = housing.iter().filter(|(hc, h)| *hc == c.id && polluters.iter().any(|x| self.map.dist(*x, *h) <= 1)).count() as i32;
            if self.buildings.values().any(|b| b.owner == p && b.kind == BuildingKind::Chp && status.get(&b.id).is_some_and(|s| s.active) && home.get(&b.id) == Some(&c.id)) {
                why.push(("отопление от ТЭЦ", 1));
            }
            if dirty > 0 {
                why.push(("заводской дым рядом с жильём", -(dirty * 2).min(6)));
            }
            if self.units.values().any(|u| u.owner != p && self.at_war(p, u.owner) && self.map.dist(u.hex, c.hex) <= 3) {
                why.push(("враг у города", -4));
            }
            if c.hex.range(2).any(|h| self.map.get(self.map.canon(h)).is_some_and(|t| t.fallout > 0)) {
                why.push(("радиация", -5));
            }
            if c.hex.range(TOWN_RADIUS).any(|h| self.map.get(self.map.canon(h)).is_some_and(|t| t.scar > 0)) {
                why.push(("руины и воронки", -2));
            }
            if !food_ok {
                why.push(("нехватка еды", -3));
            }
            if c.loyalty < 60 {
                why.push(("чужая власть", -2));
            }
            r.attract = why.iter().map(|x| x.1).sum::<i32>().clamp(-10, 10);
            r.reasons = why;
            // рост: к вместимости, быстрее в привлекательных городах
            r.growth = if r.pop < r.cap {
                let g = ((r.cap - r.pop + 3) / 4).max(1);
                if r.attract < -3 {
                    (g + 1) / 2
                } else if r.attract >= 3 {
                    g + 1
                } else {
                    g
                }
            } else if r.pop > r.cap {
                -((r.pop - r.cap) / 2).max(1)
            } else {
                0
            };
        }
        out
    }

    /// Миграция: из худшего города в лучший, связанный дорогой.
    pub(crate) fn migrate(&mut self, p: PlayerId, reps: &BTreeMap<u32, CityReport>) {
        if reps.len() < 2 {
            return;
        }
        let road = self.road_connected(p);
        let linked = |st: &GameState, h: Hex| st.map.index(h).is_some_and(|i| road[i]);
        let mut cands: Vec<(i32, u32)> = reps.iter().filter(|(id, _)| self.buildings.get(id).is_some_and(|b| linked(self, b.hex))).map(|(id, r)| (r.attract, *id)).collect();
        cands.sort();
        let (Some(&(lo, from)), Some(&(hi, to))) = (cands.first(), cands.last()) else { return };
        if hi - lo < 3 || from == to {
            return;
        }
        let (fr, tr) = (&reps[&from], &reps[&to]);
        let room = (tr.cap - tr.pop).max(0);
        let n = ((hi - lo) as i64 / 3).min(fr.pop / 4).min(room).min(3);
        if n <= 0 {
            return;
        }
        self.sync_city_pops(p);
        self.buildings.get_mut(&from).unwrap().pop -= n;
        self.buildings.get_mut(&to).unwrap().pop += n;
        self.total_from_cities(p);
    }
}

#[cfg(test)]
mod tests {
    use crate::*;

    fn duel() -> GameState {
        GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() })
    }

    #[test]
    fn people_live_in_cities_and_move_to_better_ones() {
        let mut st = duel();
        let ch = st.players[0].city_hall;
        let hall = st.building_at(ch, 0).unwrap().id;
        assert_eq!(st.city_pops(0)[&hall], st.players[0].population);
        // второй город по дороге
        let mut spot = ch;
        for _ in 0..4 {
            spot = spot.neighbor(1);
        }
        let spot = st.map.canon(spot);
        let t = st.map.get_mut(spot).unwrap();
        t.terrain = crate::defs::Terrain::Plains;
        t.slots = [Slot::Empty; 6];
        st.players[0].techs.insert(crate::tech::Tech::Urbanization);
        let s = st.spawn_unit(UnitKind::Settlers, 0, spot, 0, true);
        let before = st.players[0].population;
        st.exec(0, &Command::FoundCity { unit: s }).unwrap();
        let town = st.building_at(spot, 0).unwrap().id;
        assert_eq!(st.city_pops(0)[&town], 4, "колонисты — жители нового города");
        assert_eq!(st.players[0].population, before + 4);
        // общий итог всегда равен сумме по городам
        st.players[0].population = 30;
        let pops = st.city_pops(0);
        assert_eq!(pops.values().sum::<i64>(), 30);
        // в городе с врагом рядом жить хуже
        st.exec(1, &Command::DeclareWar { on: 0, force: false }).unwrap();
        let rep = st.economy(0);
        let near = st.map.canon(ch.neighbor(0).neighbor(0));
        let k = st.map.get(near).unwrap().slots.iter().position(|x| *x == Slot::Empty).unwrap();
        st.spawn_unit(UnitKind::Infantry, 1, near, k as u8, true);
        let rep2 = st.economy(0);
        assert!(rep2.cities[&hall].attract < rep.cities[&hall].attract);
    }

    #[test]
    fn lost_city_sends_refugees() {
        let mut st = duel();
        st.victory = crate::war::VictoryRules::realistic();
        let ch = st.players[0].city_hall;
        let hall = st.building_at(ch, 0).unwrap().clone();
        st.players[0].population = 20;
        st.sync_city_pops(0);
        st.remove_building(hall.id);
        let hall = Building { pop: 20, ..hall };
        st.city_lost(&hall);
        assert_eq!(st.players[0].population, 10, "без других городов — половина уходит в лагеря");
    }
}
