//! Компьютерный противник. Действует только через `GameState::apply`,
//! поэтому подчиняется тем же правилам, что и игрок.
//!
//! Экономика: строит здания по приоритетам, прокладывая к ним дорогу, ЛЭП
//! и водопровод от уже подключённых клеток. Армия: докупает войска, защищает
//! мэрию от ближайших угроз, остальными идёт на ближайшую вражескую мэрию.

use crate::command::{Command, GameEvent};
use crate::defs::{BuildingKind, Infra, UnitKind};
use crate::hex::Hex;
use crate::map::Slot;
use crate::state::{GameState, PlayerId};
use std::collections::{BTreeMap, VecDeque};

fn exec(st: &mut GameState, p: PlayerId, cmd: Command, ev: &mut Vec<GameEvent>) -> bool {
    match st.apply(p, &cmd) {
        Ok(e) => {
            ev.extend(e);
            true
        }
        Err(_) => false,
    }
}

pub fn take_turn(st: &mut GameState, p: PlayerId) -> Vec<GameEvent> {
    let mut ev = Vec::new();
    research(st, p, &mut ev);
    military(st, p, &mut ev);
    settle(st, p, &mut ev);
    economy(st, p, &mut ev);
    exec(st, p, Command::EndTurn, &mut ev);
    ev
}

const NETS: [Infra; 3] = [Infra::Road, Infra::PowerLine, Infra::WaterPipe];

/// Выбрать исследование: сначала экономика и армия, ядерное оружие — не трогаем.
fn research(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    use crate::tech::Tech::*;
    if st.players[p as usize].research.is_some() {
        return;
    }
    let order = [WaterSupply, MilitaryScience, OilDrilling, Urbanization, Refining, Services, Motorization, Armor, AtomicPhysics, NuclearPower, Electronics, Photovoltaics];
    if let Some(t) = order.into_iter().find(|t| st.can_research(p, *t)) {
        exec(st, p, Command::SetResearch { tech: t }, ev);
    }
}

/// Колонисты: купить (если можно) и основать город в хорошем месте.
fn settle(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    let towns = st.buildings.values().filter(|b| b.owner == p && b.kind == BuildingKind::Town).count();
    let settlers: Vec<u32> = st.units.values().filter(|u| u.owner == p && u.kind == UnitKind::Settlers).map(|u| u.id).collect();
    for id in &settlers {
        if st.check_found_city(p, *id).is_ok() {
            exec(st, p, Command::FoundCity { unit: *id }, ev);
            continue;
        }
        // идти к ближайшему подходящему месту
        let Some(u) = st.units.get(id).cloned() else { continue };
        let home = st.players[p as usize].city_hall;
        let mut best: Option<(i32, Hex, usize)> = None;
        for (&h, _) in st.reachable(*id).iter() {
            let ok_place = st.map.get(h).is_some_and(|t| t.terrain.buildable() && t.fallout == 0 && t.owner.is_none_or(|o| o == p) && t.slots.iter().all(|s| *s == Slot::Empty))
                && !st.buildings.values().any(|b| b.kind.is_city() && st.map.dist(b.hex, h) < crate::state::CITY_SPACING);
            if let Some(k) = (0..6).find(|&k| st.slot(h, k) == Some(Slot::Empty)) {
                let score = if ok_place { 0 } else { 100 } + (st.map.dist(h, home) - 5).abs();
                if best.is_none_or(|b| (score, h) < (b.0, b.1)) {
                    best = Some((score, h, k));
                }
            }
        }
        if let Some((_, h, k)) = best {
            if h != u.hex {
                exec(st, p, Command::MoveUnit { unit: *id, hex: h, slot: k as u8 }, ev);
            }
            if st.check_found_city(p, *id).is_ok() {
                exec(st, p, Command::FoundCity { unit: *id }, ev);
            }
        }
    }
    if settlers.is_empty() && towns < 2 && st.players[p as usize].money > 220 && st.turn > 8 {
        let cities: Vec<Hex> = st.buildings.values().filter(|b| b.owner == p && b.kind.is_city()).map(|b| b.hex).collect();
        let spot = cities.iter().flat_map(|h| h.range(1)).flat_map(|h| (0..6).map(move |k| (h, k))).find(|&(h, k)| st.check_buy_unit(p, UnitKind::Settlers, h, k).is_ok());
        if let Some((h, k)) = spot {
            exec(st, p, Command::BuyUnit { kind: UnitKind::Settlers, hex: h, slot: k as u8 }, ev);
        }
    }
}

fn count(st: &GameState, p: PlayerId, k: BuildingKind) -> usize {
    st.buildings.values().filter(|b| b.owner == p && b.kind == k).count()
}

/// Путь по своей территории от подключённой дорогой клетки до `target`.
fn path_to(st: &GameState, p: PlayerId, target: Hex) -> Option<Vec<Hex>> {
    let road = st.road_connected(p);
    let mut prev: BTreeMap<Hex, Hex> = BTreeMap::new();
    let mut q = VecDeque::new();
    for (i, &ok) in road.iter().enumerate() {
        if ok {
            let h = st.map.hex_at(i);
            prev.insert(h, h);
            q.push_back(h);
        }
    }
    while let Some(h) = q.pop_front() {
        if h == target {
            let mut path = vec![h];
            let mut cur = h;
            while prev[&cur] != cur {
                cur = prev[&cur];
                path.push(cur);
            }
            return Some(path);
        }
        for n in h.neighbors() {
            let n = st.map.canon(n);
            let ok = st.map.get(n).is_some_and(|t| t.owner == Some(p) && t.terrain.buildable());
            if ok && !prev.contains_key(&n) {
                prev.insert(n, h);
                q.push_back(n);
            }
        }
    }
    None
}

fn infra_cost(st: &GameState, path: &[Hex]) -> i64 {
    path.iter()
        .map(|h| {
            let t = st.map.get(*h).unwrap();
            NETS.iter().filter(|k| !t.has(**k)).map(|k| k.cost()).sum::<i64>()
        })
        .sum()
}

fn try_build(st: &mut GameState, p: PlayerId, kind: BuildingKind, budget: i64, ev: &mut Vec<GameEvent>) -> bool {
    let home = st.players[p as usize].city_hall;
    let cost = kind.def().cost;
    if budget < cost {
        return false;
    }
    let mut cands: Vec<(i32, Hex, usize)> = Vec::new();
    for h in home.range(4) {
        let Some(t) = st.map.get(h) else { continue };
        // кольцо вокруг мэрии — для войск; в каждой клетке оставляем проход
        if t.owner != Some(p) || st.map.dist(h, home) == 1 || t.slots.iter().filter(|s| **s == Slot::Empty).count() < 3 {
            continue;
        }
        if let Some(slot) = (0..6).find(|&k| st.check_build(p, kind, h, k).is_ok()) {
            cands.push((st.map.dist(h, home), h, slot));
        }
        let _ = t;
    }
    cands.sort();
    for (_, h, slot) in cands.into_iter().take(12) {
        let Some(path) = path_to(st, p, h) else { continue };
        if infra_cost(st, &path) + cost > budget {
            continue;
        }
        for hex in path.iter().rev() {
            for k in NETS {
                if !st.map.get(*hex).unwrap().has(k) {
                    exec(st, p, Command::PlaceInfra { kind: k, hex: *hex }, ev);
                }
            }
        }
        return exec(st, p, Command::PlaceBuilding { kind, hex: h, slot: slot as u8 }, ev);
    }
    false
}

fn economy(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    let home = st.players[p as usize].city_hall;
    for k in NETS {
        if !st.map.get(home).unwrap().has(k) {
            exec(st, p, Command::PlaceInfra { kind: k, hex: home }, ev);
        }
    }
    let threatened = enemy_near(st, p, home, 4).is_some();
    // запас денег на армию растёт со временем
    let reserve = if threatened { 80 } else if st.turn > 4 { 40 } else { 0 };
    let cap = 8 + st.turn as usize;
    for _ in 0..4 {
        if st.buildings.values().filter(|b| b.owner == p).count() >= cap.min(40) {
            break;
        }
        let rep = st.economy(p);
        let money = st.players[p as usize].money;
        let power_free = rep.power_prod - rep.power_used;
        let water_free = rep.water_prod - rep.water_used;
        let lacks = |r: &str| rep.status.values().any(|s| s.reason == Some(r));
        let houses = count(st, p, BuildingKind::Housing);
        let labs = count(st, p, BuildingKind::ResearchLab);
        let kind = if lacks("Нет энергии") || power_free < 2 {
            if st.players[p as usize].knows(crate::tech::Tech::Photovoltaics) {
                BuildingKind::SolarPlant
            } else if count(st, p, BuildingKind::HydroPlant) < 3 {
                BuildingKind::HydroPlant
            } else {
                BuildingKind::PowerPlant
            }
        } else if count(st, p, BuildingKind::Mine) < 2 {
            BuildingKind::Mine
        } else if count(st, p, BuildingKind::SteelMill) == 0 && power_free >= 3 {
            BuildingKind::SteelMill
        } else if count(st, p, BuildingKind::MilitaryFactory) == 0 && power_free >= 2 {
            BuildingKind::MilitaryFactory
        } else if labs < 1 + st.turn as usize / 15 && power_free >= 2 {
            BuildingKind::ResearchLab
        } else if count(st, p, BuildingKind::MilitaryBase) > 0 && count(st, p, BuildingKind::SupplyDepot) == 0 {
            BuildingKind::SupplyDepot
        } else if houses > 0 && (lacks("Нет воды") || water_free < 1) && count(st, p, BuildingKind::WaterPump) <= houses / 6 {
            BuildingKind::WaterPump
        } else if count(st, p, BuildingKind::MilitaryBase) == 0 && st.turn >= 4 {
            BuildingKind::MilitaryBase
        } else if count(st, p, BuildingKind::Office) * 3 < houses && power_free >= 3 {
            BuildingKind::Office
        } else {
            BuildingKind::Housing
        };
        if !try_build(st, p, kind, money - reserve, ev) {
            // ГЭС/насос могли не встать (нет воды рядом) — тогда ТЭС или жильё
            if kind == BuildingKind::HydroPlant && try_build(st, p, BuildingKind::PowerPlant, money - reserve, ev) {
                continue;
            }
            if matches!(kind, BuildingKind::WaterPump | BuildingKind::Mine) || !try_build(st, p, BuildingKind::Housing, money - reserve, ev) {
                break;
            }
        }
    }
}

fn enemy_near(st: &GameState, p: PlayerId, at: Hex, radius: i32) -> Option<Hex> {
    st.units.values().filter(|u| u.owner != p && !st.is_ally(u.owner, p) && st.map.dist(u.hex, at) <= radius).map(|u| (st.map.dist(u.hex, at), u.hex)).min().map(|x| x.1)
}

/// Расстояние (в очках хода) от каждой клетки до `goal` по проходимой местности.
fn dist_field(st: &GameState, goal: Hex) -> BTreeMap<Hex, i32> {
    use std::cmp::Reverse;
    let mut d = BTreeMap::new();
    let mut heap = std::collections::BinaryHeap::new();
    d.insert(goal, 0);
    heap.push(Reverse((0, goal)));
    while let Some(Reverse((c, h))) = heap.pop() {
        if d.get(&h).is_some_and(|&x| x < c) {
            continue;
        }
        let road = st.map.get(h).is_some_and(|t| t.has(Infra::Road));
        for n in h.neighbors() {
            let n = st.map.canon(n);
            let Some(t) = st.map.get(n) else { continue };
            let Some(tc) = t.terrain.move_cost() else { continue };
            let nc = c + if road && t.has(Infra::Road) { 1 } else { tc };
            if d.get(&n).is_none_or(|&x| nc < x) {
                d.insert(n, nc);
                heap.push(Reverse((nc, n)));
            }
        }
    }
    d
}

fn military(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    let home = st.players[p as usize].city_hall;
    // закупка
    let mine = st.units.values().filter(|u| u.owner == p).count();
    let threatened = enemy_near(st, p, home, 4).is_some();
    let rich = (st.players[p as usize].money / 150) as usize;
    let want = (2 + st.turn as usize / 3 + rich).min(20) + if threatened { 2 } else { 0 };
    let mut have = mine;
    while have < want {
        let has_base = count(st, p, BuildingKind::MilitaryBase) > 0;
        let fuel = st.players[p as usize].fuel;
        let kind = match (has_base, (st.turn as usize + have) % 4) {
            (true, 0) if fuel >= 8 => UnitKind::Tank,
            (true, 1) => UnitKind::Artillery,
            (true, 2) if fuel >= 6 => UnitKind::Apc,
            _ => UnitKind::Infantry,
        };
        let spawners: Vec<Hex> = st
            .buildings
            .values()
            .filter(|b| b.owner == p && matches!(b.kind, BuildingKind::MilitaryBase | BuildingKind::CityHall))
            .map(|b| b.hex)
            .collect();
        let spot = spawners.iter().flat_map(|h| h.range(1)).flat_map(|h| (0..6).map(move |k| (h, k))).find(|&(h, k)| st.check_buy_unit(p, kind, h, k).is_ok());
        let Some((h, k)) = spot else { break };
        if st.players[p as usize].money < kind.def().cost + 30 {
            break;
        }
        // не призывать тех, кто нужен на заводах
        let rep = st.economy(p);
        if st.players[p as usize].population < rep.workers_needed + 2 && !threatened {
            break;
        }
        exec(st, p, Command::BuyUnit { kind, hex: h, slot: k as u8 }, ev);
        have += 1;
    }

    // действия
    let ids: Vec<u32> = st.units.values().filter(|u| u.owner == p).map(|u| u.id).collect();
    let defenders = 1 + ids.len() / 4;
    let mut fields: BTreeMap<Hex, BTreeMap<Hex, i32>> = BTreeMap::new();
    for (n, id) in ids.into_iter().enumerate() {
        if !st.units.contains_key(&id) || st.winner.is_some() {
            continue;
        }
        if attack_best(st, p, id, false, ev) {
            continue;
        }
        let u = st.units[&id].clone();
        if u.kind == UnitKind::Settlers {
            continue;
        }
        let supply = st
            .buildings
            .values()
            .filter(|b| b.owner == p && matches!(b.kind, BuildingKind::SupplyDepot | BuildingKind::MilitaryBase))
            .map(|b| (st.map.dist(b.hex, u.hex), b.hex))
            .min()
            .map(|x| x.1);
        let hurt = u.hp * 10 < u.kind.def().hp * 4;
        let goal = if let (true, Some(s)) = (hurt, supply) {
            s
        } else if let Some(t) = enemy_near(st, p, home, 5) {
            t
        } else if n < defenders {
            home
        } else {
            match st.players.iter().filter(|e| e.id != p && !e.defeated && !st.is_ally(e.id, p)).map(|e| (st.map.dist(e.city_hall, u.hex), e.city_hall)).min() {
                Some((_, h)) => h,
                None => continue,
            }
        };
        let field = fields.entry(goal).or_insert_with(|| dist_field(st, goal));
        let fd = |h: &Hex| field.get(h).copied().unwrap_or(10_000 + st.map.dist(*h, goal));
        let here = fd(&u.hex);
        let reach = st.reachable(id);
        let mut best: Option<(i32, i32, Hex, usize)> = None;
        for (&h, &cost) in &reach {
            if let Some(k) = (0..6).find(|&k| st.slot(h, k) == Some(Slot::Empty)) {
                let cand = (fd(&h), cost, h, k);
                if best.is_none_or(|b| (cand.0, cand.1, cand.2) < (b.0, b.1, b.2)) {
                    best = Some(cand);
                }
            }
        }
        let mut moved = false;
        if let Some((d, _, h, k)) = best {
            if d < here && !(goal == home && st.map.dist(u.hex, home) <= 1) {
                moved = exec(st, p, Command::MoveUnit { unit: id, hex: h, slot: k as u8 }, ev);
            }
        }
        // здания рушим, только если пройти дальше не удалось
        if !attack_best(st, p, id, false, ev) && !moved {
            attack_best(st, p, id, true, ev);
        }
    }
}

/// Атаковать лучшую цель в досягаемости: слабейший юнит, иначе мэрию, иначе (если разрешено) здание.
fn attack_best(st: &mut GameState, p: PlayerId, id: u32, buildings: bool, ev: &mut Vec<GameEvent>) -> bool {
    let Some(u) = st.units.get(&id) else { return false };
    let mut best: Option<(i32, Hex, usize)> = None;
    for h in u.hex.range(u.kind.def().range) {
        for k in 0..6 {
            if st.check_attack(p, id, h, k, false).is_err() {
                continue;
            }
            let score = match st.slot(h, k) {
                Some(Slot::Unit(t)) => st.units[&t].hp,
                Some(Slot::Building(b)) if st.buildings[&b].kind == BuildingKind::CityHall => 100,
                Some(Slot::Building(_)) if buildings => 200,
                _ => continue,
            };
            if best.is_none_or(|b| score < b.0) {
                best = Some((score, h, k));
            }
        }
    }
    match best {
        Some((_, h, k)) => exec(st, p, Command::Attack { unit: id, hex: h, slot: k as u8, force: false }, ev),
        None => false,
    }
}

