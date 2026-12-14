//! Логистика. Товары, сделанные в городах, лежат на местном складе города;
//! в общий склад державы (в столице) их везут неуправляемые грузовики по
//! дорогам и поезда по железной дороге — с задержкой и ограниченной
//! загрузкой. Склады не бесконечны: излишки пропадают. Вражеские войска на
//! маршруте перехватывают груз, перерезанная дорога останавливает подвоз.

use crate::command::GameEvent;
use crate::defs::{BuildingKind, Infra, Material, Stock};
use crate::hex::Hex;
use crate::state::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

/// Местный склад города: мест на каждый товар.
pub const CITY_STORE: i64 = 40;
/// Склад (здание) в зоне города добавляет столько мест.
pub const WAREHOUSE_STORE: i64 = 120;
/// Общий склад державы (в столице) и прибавка от склада у столицы.
pub const NATIONAL_STORE: i64 = 300;
pub const CAPITAL_WAREHOUSE: i64 = 200;
/// Груз одного грузовика и одного поезда.
pub const TRUCK_LOAD: i64 = 12;
pub const TRAIN_LOAD: i64 = 40;
/// Скорость: клеток за ход.
pub const TRUCK_SPEED: f32 = 4.0;
pub const TRAIN_SPEED: f32 = 12.0;
/// Сколько грузовиков и поездов уходит из города за ход.
pub const TRUCKS_PER_TURN: usize = 6;
pub const TRAINS_PER_TURN: usize = 4;

/// Грузовик или поезд с товарами: идёт сам по своему маршруту в столицу.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Convoy {
    pub id: u32,
    pub owner: PlayerId,
    pub cargo: Stock,
    pub path: Vec<Hex>,
    pub step: usize,
    #[serde(default)]
    pub progress: f32,
    pub rail: bool,
    /// Сколько ходов стоит: дорога перерезана.
    #[serde(default)]
    pub waiting: u32,
    /// Морской конвой (между портами).
    #[serde(default)]
    pub sea: bool,
    /// Местная перевозка: от здания на склад этого города (у столицы — в общий).
    #[serde(default)]
    pub to_city: Option<u32>,
}

impl Convoy {
    pub fn hex(&self) -> Hex {
        self.path[self.step.min(self.path.len().saturating_sub(1))]
    }

    /// Следующая клетка маршрута (для плавной отрисовки).
    pub fn next_hex(&self) -> Hex {
        self.path[(self.step + 1).min(self.path.len().saturating_sub(1))]
    }

    pub fn load(&self) -> i64 {
        Material::ALL.iter().map(|m| self.cargo.get(*m)).sum()
    }
}

/// Движение товара за ход: (город-источник или None — общий склад, товар, количество).
pub type Flow = (Option<u32>, Material, i64);

impl GameState {
    /// Город-столица (где общий склад).
    pub fn seat_city(&self, p: PlayerId) -> Option<u32> {
        self.building_at(self.players[p as usize].city_hall, 0).filter(|b| b.owner == p && b.kind.is_city()).map(|b| b.id)
    }

    fn warehouses_of(&self, p: PlayerId, city: u32) -> i64 {
        self.buildings.values().filter(|b| b.owner == p && b.kind == BuildingKind::Warehouse && b.building == 0 && self.city_for(p, b.hex) == Some(city)).count() as i64
    }

    /// Ж/д вокзал в зоне города.
    pub fn has_station(&self, p: PlayerId, city: u32) -> bool {
        self.buildings.values().any(|b| b.owner == p && b.kind == BuildingKind::RailStation && b.building == 0 && self.city_for(p, b.hex) == Some(city))
    }

    /// Поезда из города в столицу ходят, только если вокзалы есть у обоих.
    pub fn trains_run(&self, p: PlayerId, city: u32) -> bool {
        self.has_station(p, city) && self.seat_city(p).is_some_and(|s| self.has_station(p, s))
    }

    /// Вместимость общего склада державы (на каждый товар).
    pub fn national_cap(&self, p: PlayerId) -> i64 {
        NATIONAL_STORE + self.seat_city(p).map_or(0, |c| self.warehouses_of(p, c)) * CAPITAL_WAREHOUSE
    }

    /// Вместимость местного склада города (на каждый товар).
    pub fn store_cap(&self, p: PlayerId, city: u32) -> i64 {
        CITY_STORE + self.warehouses_of(p, city) * WAREHOUSE_STORE
    }

    /// Путь по своим дорогам (или только по железной дороге) между клетками.
    pub fn link_path(&self, p: PlayerId, from: Hex, to: Hex, rail: bool) -> Option<Vec<Hex>> {
        let ok = |h: Hex| self.map.get(h).is_some_and(|t| t.infra_by() == Some(p) && (t.has(Infra::Rail) || (!rail && t.has(Infra::Road))));
        let (from, to) = (self.map.canon(from), self.map.canon(to));
        if !ok(from) || !ok(to) {
            return None;
        }
        let mut prev: BTreeMap<Hex, Hex> = BTreeMap::from([(from, from)]);
        let mut q = VecDeque::from([from]);
        while let Some(h) = q.pop_front() {
            if h == to {
                let mut path = vec![h];
                let mut cur = h;
                while prev[&cur] != cur {
                    cur = prev[&cur];
                    path.push(cur);
                }
                path.reverse();
                return Some(path);
            }
            for n in h.neighbors() {
                let n = self.map.canon(n);
                if ok(n) && !prev.contains_key(&n) {
                    prev.insert(n, h);
                    q.push_back(n);
                }
            }
        }
        None
    }

    /// Как город связан со столицей: Some(true) — железной дорогой, Some(false) — дорогой.
    pub fn city_link(&self, p: PlayerId, city: u32) -> Option<bool> {
        let c = self.buildings.get(&city)?;
        let seat = self.players[p as usize].city_hall;
        if self.trains_run(p, city) && self.link_path(p, c.hex, seat, true).is_some() {
            Some(true)
        } else if self.link_path(p, c.hex, seat, false).is_some() {
            Some(false)
        } else {
            None
        }
    }

    /// Разложить выпуск и расход зданий по складам: выпуск — на склад своего
    /// города (у столицы — в общий), расход — сначала со своего склада.
    pub(crate) fn apply_flows(&mut self, p: PlayerId, flows: &[Flow]) {
        let seat = self.seat_city(p);
        for &(city, m, v) in flows {
            let local = city.filter(|c| Some(*c) != seat && self.buildings.contains_key(c));
            match local {
                None => self.players[p as usize].stock.add(m, v),
                Some(c) if v >= 0 => self.buildings.get_mut(&c).unwrap().store.add(m, v),
                Some(c) => {
                    let b = self.buildings.get_mut(&c).unwrap();
                    let from_local = (-v).min(b.store.get(m));
                    b.store.add(m, -from_local);
                    self.players[p as usize].stock.add(m, -(-v - from_local));
                }
            }
        }
    }

    /// Излишки сверх вместимости складов пропадают.
    pub(crate) fn overflow(&mut self, p: PlayerId) -> Vec<GameEvent> {
        let mut ev = Vec::new();
        let seat = self.seat_city(p);
        let cities: Vec<u32> = self.cities_of(p).iter().map(|c| c.id).filter(|c| Some(*c) != seat).collect();
        for c in cities {
            let cap = self.store_cap(p, c);
            let b = self.buildings.get_mut(&c).unwrap();
            let mut lost = 0;
            for m in Material::ALL {
                let over = b.store.get(m) - cap;
                if over > 0 {
                    b.store.add(m, -over);
                    lost += over;
                }
            }
            if lost > 0 {
                ev.push(GameEvent::StoreOverflow { player: p, hex: b.hex, lost });
            }
        }
        let cap = self.national_cap(p);
        let st = &mut self.players[p as usize].stock;
        let mut lost = 0;
        for m in Material::ALL {
            let over = st.get(m) - cap;
            if over > 0 {
                st.add(m, -over);
                lost += over;
            }
        }
        if lost > 0 {
            ev.push(GameEvent::StoreOverflow { player: p, hex: self.players[p as usize].city_hall, lost });
        }
        ev
    }

    /// Куда везёт груз: мэрия своего города или столица.
    fn convoy_goal(&self, c: &Convoy) -> (Hex, Option<u32>) {
        let seat = self.players[c.owner as usize].city_hall;
        match c.to_city.and_then(|id| self.buildings.get(&id)).filter(|b| b.owner == c.owner) {
            Some(b) => (self.map.canon(b.hex), Some(b.id)),
            None => (self.map.canon(seat), None),
        }
    }

    /// Груз прибыл: на склад города или в общий склад державы.
    fn unload(&mut self, owner: PlayerId, city: Option<u32>, cargo: Stock) {
        let local = city.filter(|c| self.seat_city(owner) != Some(*c));
        for m in Material::ALL {
            match local.and_then(|c| self.buildings.get_mut(&c)) {
                Some(b) => b.store.add(m, cargo.get(m)),
                None => self.players[owner as usize].stock.add(m, cargo.get(m)),
            }
        }
    }

    /// Выпуск зданий везут грузовики от здания к мэрии своего города (в столице —
    /// на общий склад). Здание в клетке мэрии сдаёт товар сразу.
    pub(crate) fn haul(&mut self, p: PlayerId, hauls: &[(u32, Material, i64)]) {
        let mut by: BTreeMap<u32, Stock> = BTreeMap::new();
        for &(b, m, v) in hauls {
            by.entry(b).or_default().add(m, v);
        }
        for (bid, cargo) in by {
            let Some(b) = self.buildings.get(&bid) else { continue };
            let from = b.hex;
            let city = self.city_for(p, from);
            let goal = city.and_then(|c| self.buildings.get(&c)).map(|c| c.hex);
            let path = match goal {
                Some(g) if !self.instant_build && self.map.canon(g) != self.map.canon(from) => self.link_path(p, from, g, false),
                _ => None,
            };
            match path {
                Some(path) if path.len() >= 2 => {
                    // грузовик ход грузится у здания, потом едет
                    let id = self.alloc_id();
                    self.convoys.push(Convoy { id, owner: p, cargo, path, step: 0, progress: -TRUCK_SPEED, rail: false, waiting: 0, sea: false, to_city: city });
                }
                _ => self.unload(p, city, cargo),
            }
        }
    }

    /// Отправить грузы со складов городов в столицу.
    pub(crate) fn dispatch(&mut self, p: PlayerId) {
        let Some(seat) = self.seat_city(p) else { return };
        let seat_hex = self.buildings[&seat].hex;
        let cities: Vec<(u32, Hex)> = self.cities_of(p).iter().filter(|c| c.id != seat).map(|c| (c.id, c.hex)).collect();
        for (c, h) in cities {
            if Material::ALL.iter().all(|m| self.buildings[&c].store.get(*m) == 0) {
                continue;
            }
            let mut sea = false;
            let by_rail = if self.trains_run(p, c) { self.link_path(p, h, seat_hex, true) } else { None };
            let (path, rail) = match by_rail {
                Some(x) => (x, true),
                None => match self.link_path(p, h, seat_hex, false) {
                    Some(x) => (x, false),
                    // по суше не доехать — морем, из порта в порт
                    None => match (self.city_port(p, c), self.city_port(p, seat)).into() {
                        (Some(a), Some(b)) => match self.sea_path(a, b) {
                            Some(x) => {
                                sea = true;
                                (x, true)
                            }
                            None => continue,
                        },
                        _ => continue,
                    },
                },
            };
            // за ход уходит столько машин, сколько нужно, чтобы вывезти склад (в пределах парка)
            let fleet = if sea { 2 } else if rail { TRAINS_PER_TURN } else { TRUCKS_PER_TURN };
            for _ in 0..fleet {
                let mut room = if rail { TRAIN_LOAD } else { TRUCK_LOAD };
                let mut cargo = Stock::default();
                // сначала самое ценное: снаряжение, сталь, еда, сырьё
                for m in [Material::Equipment, Material::Steel, Material::Food, Material::Uranium, Material::Ore, Material::Coal] {
                    let b = self.buildings.get_mut(&c).unwrap();
                    let take = b.store.get(m).min(room);
                    b.store.add(m, -take);
                    cargo.add(m, take);
                    room -= take;
                }
                if Material::ALL.iter().all(|m| cargo.get(*m) == 0) {
                    break;
                }
                let id = self.alloc_id();
                // поезд и судно сначала грузятся на вокзале или в порту: ход стоят под погрузкой
                let progress = if sea { -8.0 } else if rail { -TRAIN_SPEED } else { 0.0 };
                self.convoys.push(Convoy { id, owner: p, cargo, path: path.clone(), step: 0, progress, rail: rail && !sea, waiting: 0, sea, to_city: None });
            }
        }
    }

    /// Продвинуть грузы: `turns` — доля хода (1.0 в пошаговом режиме).
    pub(crate) fn move_convoys(&mut self, turns: f32) -> Vec<GameEvent> {
        let mut ev = Vec::new();
        let mut done: Vec<usize> = Vec::new();
        for i in 0..self.convoys.len() {
            let speed = if self.convoys[i].rail { TRAIN_SPEED } else if self.convoys[i].sea { 8.0 } else { TRUCK_SPEED };
            self.convoys[i].progress += speed * turns;
            loop {
                let c = &self.convoys[i];
                let owner = c.owner;
                // цель сменилась (столица переехала, город потерян) или путь перерезан — новый маршрут
                let (seat, _) = self.convoy_goal(c);
                if !c.sea && (c.path.last() != Some(&seat) || !self.route_ok(c)) {
                    let from = c.hex();
                    if self.map.canon(from) == seat {
                        let (o, city, cargo) = (c.owner, self.convoy_goal(c).1, c.cargo);
                        self.unload(o, city, cargo);
                        done.push(i);
                        break;
                    }
                    match self.link_path(owner, from, seat, c.rail).or_else(|| self.link_path(owner, from, seat, false)) {
                        Some(path) => {
                            let rail = path.iter().all(|h| self.map.get(*h).is_some_and(|t| t.has(Infra::Rail)));
                            let c = &mut self.convoys[i];
                            c.path = path;
                            c.step = 0;
                            c.rail = rail;
                            c.waiting = 0;
                        }
                        None => {
                            // дорога перерезана: груз стоит
                            let c = &mut self.convoys[i];
                            c.progress = 0.0;
                            if turns >= 1.0 {
                                c.waiting += 1;
                            }
                            break;
                        }
                    }
                }
                let c = &self.convoys[i];
                if c.step + 1 >= c.path.len() {
                    // прибыл
                    let (o, cargo) = (c.owner, c.cargo);
                    let city = if c.sea { None } else { self.convoy_goal(c).1 };
                    self.unload(o, city, cargo);
                    done.push(i);
                    break;
                }
                if c.progress < 1.0 {
                    break;
                }
                let c = &mut self.convoys[i];
                c.progress -= 1.0;
                c.step += 1;
                let (h, o) = (c.hex(), c.owner);
                // перехват: вражеский отряд на маршруте или рядом с ним
                let raider = if self.convoys[i].sea { self.sea_raider_at(o, h) } else { self.raider_at(o, h) };
                if let Some(by) = raider {
                    let cargo = self.convoys[i].cargo;
                    for m in Material::ALL {
                        self.players[by as usize].stock.add(m, cargo.get(m));
                    }
                    ev.push(GameEvent::ConvoyCaptured { by, owner: o, hex: h, load: self.convoys[i].load() });
                    self.note_attack(by, o);
                    done.push(i);
                    break;
                }
            }
        }
        done.sort();
        done.dedup();
        for i in done.into_iter().rev() {
            self.convoys.remove(i);
        }
        ev
    }

    /// Маршрут ещё цел (свои дорога или рельсы на оставшемся пути).
    fn route_ok(&self, c: &Convoy) -> bool {
        c.path[c.step..].iter().all(|h| self.map.get(*h).is_some_and(|t| t.infra_by() == Some(c.owner) && (t.has(Infra::Rail) || (!c.rail && t.has(Infra::Road)))))
    }

    /// Кто перехватит груз в клетке: вражеский сухопутный боевой отряд в ней или рядом.
    pub fn raider_at(&self, owner: PlayerId, h: Hex) -> Option<PlayerId> {
        self.units
            .values()
            .filter(|u| u.owner != owner && u.aboard.is_none() && !u.kind.def().naval && u.kind.def().atk > 0 && self.at_war(owner, u.owner) && self.map.dist(u.hex, h) <= 1)
            .min_by_key(|u| (self.map.dist(u.hex, h), u.id))
            .map(|u| u.owner)
    }

    /// Товары в пути и на складах городов (для интерфейса).
    pub fn goods_in_transit(&self, p: PlayerId) -> Stock {
        let mut s = Stock::default();
        for c in self.convoys.iter().filter(|c| c.owner == p) {
            for m in Material::ALL {
                s.add(m, c.cargo.get(m));
            }
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::{CITY_STORE, TRUCK_LOAD};
    use crate::map::Slot;
    use crate::*;

    fn duel() -> GameState {
        GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() })
    }

    /// Город в 4 клетках от столицы, связанный дорогой.
    fn town(st: &mut GameState) -> (u32, Vec<Hex>) {
        let ch = st.players[0].city_hall;
        let mut path = vec![ch];
        let mut h = ch;
        for _ in 0..4 {
            h = st.map.canon(h.neighbor(1));
            path.push(h);
        }
        for x in &path {
            let t = st.map.get_mut(*x).unwrap();
            if *x != ch {
                t.terrain = crate::defs::Terrain::Plains;
                t.slots = [Slot::Empty; 6];
            }
            t.infra |= Infra::Road.bit();
            t.infra_owner = Some(0);
        }
        st.players[0].techs.insert(crate::tech::Tech::Urbanization);
        let s = st.spawn_unit(UnitKind::Settlers, 0, h, 0, true);
        st.exec(0, &Command::FoundCity { unit: s }).unwrap();
        (st.building_at(h, 0).unwrap().id, path)
    }

    #[test]
    fn goods_travel_by_truck_and_can_be_captured() {
        let mut st = duel();
        let (t, path) = town(&mut st);
        st.buildings.get_mut(&t).unwrap().store.steel = 30;
        let steel0 = st.players[0].stock.steel;
        st.dispatch(0);
        // склад вывозят за ход несколькими грузовиками
        assert_eq!(st.convoys.len(), 3);
        assert_eq!(st.convoys[0].cargo.steel, TRUCK_LOAD);
        assert_eq!(st.players[0].stock.steel, steel0, "товар не появляется мгновенно");
        st.move_convoys(1.0);
        st.move_convoys(1.0);
        assert!(st.convoys.is_empty());
        assert_eq!(st.players[0].stock.steel, steel0 + 30);
        // перехват: вражеский отряд у дороги
        st.buildings.get_mut(&t).unwrap().store.steel = 10;
        st.dispatch(0);
        st.exec(1, &Command::DeclareWar { on: 0, force: false }).unwrap();
        let mid = path[2];
        let k = st.map.get(mid).unwrap().slots.iter().position(|s| *s == Slot::Empty).unwrap();
        st.spawn_unit(UnitKind::Infantry, 1, mid, k as u8, true);
        let s1 = st.players[1].stock.steel;
        let ev = st.move_convoys(1.0);
        assert!(ev.iter().any(|e| matches!(e, GameEvent::ConvoyCaptured { by: 1, .. })), "{ev:?}");
        assert!(st.players[1].stock.steel > s1);
    }

    #[test]
    fn cut_road_stops_supply_and_stores_overflow() {
        let mut st = duel();
        let (t, path) = town(&mut st);
        st.buildings.get_mut(&t).unwrap().store.ore = 100;
        let ev = st.overflow(0);
        assert!(ev.iter().any(|e| matches!(e, GameEvent::StoreOverflow { lost: 60, .. })), "{ev:?}");
        // дорогу подорвали
        st.map.get_mut(path[2]).unwrap().infra = 0;
        st.dispatch(0);
        assert!(st.convoys.is_empty(), "без связи с столицей грузы ждут на складе");
        assert_eq!(st.buildings[&t].store.ore, CITY_STORE);
    }
}
