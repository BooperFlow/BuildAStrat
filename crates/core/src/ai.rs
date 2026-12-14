//! Компьютерный противник. Действует только через `GameState::apply`,
//! поэтому подчиняется тем же правилам, что и игрок.
//!
//! Экономика: строит здания по приоритетам (еда, сырьё, сталь), прокладывая
//! к ним дорогу, ЛЭП и водопровод; торгует на рынке и отвечает на обмены.
//! Армия: сначала только оборона. Нападает в ответ на нападение или когда
//! заметно сильнее соседа — и не раньше `PEACE_TURNS`.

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

/// До этого хода компьютер не начинает войну первым.
/// Лет мира в начале: компьютер не нападает первым.
pub const PEACE_TURNS: u32 = 30;

pub fn take_turn(st: &mut GameState, p: PlayerId) -> Vec<GameEvent> {
    let mut ev = Vec::new();
    trades(st, p, &mut ev);
    market(st, p, &mut ev);
    research(st, p, &mut ev);
    diplomacy(st, p, &mut ev);
    policy(st, p, &mut ev);
    nuclear(st, p, &mut ev);
    military(st, p, &mut ev);
    settle(st, p, &mut ev);
    economy(st, p, &mut ev);
    repairs(st, p, &mut ev);
    logistics(st, p, &mut ev);
    air(st, p, &mut ev);
    navy(st, p, &mut ev);
    upkeep_army(st, p, &mut ev);
    exec(st, p, Command::EndTurn, &mut ev);
    ev
}

/// Ремонт: повреждённые здания — на ремонт, если есть деньги на запас.
fn repairs(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    let damaged: Vec<(Hex, u8, i64)> = st
        .buildings
        .values()
        .filter(|b| b.owner == p && !b.repairing && b.hp < b.kind.def().hp)
        .map(|b| (b.hex, b.slot, GameState::repair_step_cost(b.kind).0))
        .collect();
    for (hex, slot, cost) in damaged {
        if st.players[p as usize].money > 150 + cost * 4 {
            exec(st, p, Command::Repair { hex, slot }, ev);
        }
    }
}

/// Авиация: аэродром, истребители, разведка и удары в войну; ПВО против чужих самолётов.
fn air(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    use crate::tech::Tech;
    let me = &st.players[p as usize];
    if !me.knows(Tech::Aviation) {
        return;
    }
    let at_war = !st.enemies_of(p).is_empty();
    let enemy_air = st.players.iter().any(|o| o.id != p && !o.defeated && o.knows(Tech::Aviation) && !st.is_ally(o.id, p));
    let seat = st.players[p as usize].city_hall;
    let money = st.players[p as usize].money;
    if enemy_air && count(st, p, BuildingKind::AirDefense) < 1 + st.age() as usize / 40 && money > 200 {
        try_build_where(st, p, BuildingKind::AirDefense, money - 80, ev, &|st, h| st.map.dist(h, seat) <= 2);
    }
    if !(at_war || st.age() > 45) {
        return;
    }
    if count(st, p, BuildingKind::Airfield) == 0 {
        if st.players[p as usize].money > 300 {
            try_build(st, p, BuildingKind::Airfield, st.players[p as usize].money - 100, ev);
        }
        return;
    }
    let field = st.buildings.values().find(|b| b.owner == p && b.kind == BuildingKind::Airfield).map(|b| (b.id, b.hex));
    let Some((fid, fhex)) = field else { return };
    let planes: Vec<UnitKind> = st.planes_at(fid).iter().map(|id| st.units[id].kind).collect();
    let has = |k: UnitKind| planes.iter().filter(|x| **x == k).count();
    let want = [(UnitKind::Fighter, 2), (UnitKind::ReconPlane, 1), (UnitKind::Bomber, 1), (UnitKind::GroundAttack, 1)];
    for (k, n) in want {
        if has(k) < n && st.players[p as usize].money > st.unit_cost(p, k) + 150 && st.check_buy_unit(p, k, fhex, 0).is_ok() {
            exec(st, p, Command::BuyUnit { kind: k, hex: fhex, slot: 0 }, ev);
            break;
        }
    }
    if !at_war {
        return;
    }
    // вылеты: разведка к врагу, удары по видимому
    let view = perceived(st, p);
    let planes: Vec<u32> = st.units.values().filter(|u| u.owner == p && u.kind.def().air && !u.attacked).map(|u| u.id).collect();
    for id in planes {
        let Some(u) = st.units.get(&id).cloned() else { continue };
        let Some(base) = st.base_hex(&u) else { continue };
        let r = st.air_radius(&u);
        let target: Option<(Hex, u8)> = match u.kind {
            UnitKind::ReconPlane => st.enemies_of(p).iter().map(|e| st.players[*e as usize].city_hall).filter(|h| st.map.dist(*h, base) <= r).min_by_key(|h| st.map.dist(*h, base)).map(|h| (h, 0)),
            UnitKind::Bomber => view
                .buildings
                .values()
                .filter(|b| st.at_war(p, b.owner) && st.map.dist(b.hex, base) <= r && !b.kind.is_city())
                .min_by_key(|b| (!matches!(b.kind, BuildingKind::MilitaryFactory | BuildingKind::SteelMill | BuildingKind::Refinery | BuildingKind::MissileSilo), st.map.dist(b.hex, base), b.id))
                .map(|b| (b.hex, b.slot)),
            UnitKind::GroundAttack => view.units.values().filter(|t| t.aboard.is_none() && st.at_war(p, t.owner) && st.map.dist(t.hex, base) <= r).min_by_key(|t| (t.hp, t.id)).map(|t| (t.hex, t.slot)),
            _ => None,
        };
        if let Some((h, k)) = target {
            // не лететь на верную гибель
            if st.air_threat(p, h).chance < 0.6 {
                exec(st, p, Command::AirMission { unit: id, hex: h, slot: k, force: false }, ev);
            }
        }
    }
}

/// Открытое море у клетки: вода, из которой корабль выйдет дальше озера.
fn open_sea(st: &GameState, h: Hex) -> bool {
    let water = |h: Hex| st.map.get(h).is_some_and(|t| t.terrain.is_water());
    if !water(h) {
        return false;
    }
    let mut seen = std::collections::BTreeSet::from([h]);
    let mut q = VecDeque::from([h]);
    while let Some(c) = q.pop_front() {
        if seen.len() >= 30 {
            return true;
        }
        for n in c.neighbors() {
            let n = st.map.canon(n);
            if water(n) && seen.insert(n) {
                q.push_back(n);
            }
        }
    }
    false
}

/// Клетка суши у открытого моря.
fn on_sea(st: &GameState, h: Hex) -> bool {
    h.neighbors().into_iter().any(|n| open_sea(st, st.map.canon(n)))
}

/// У державы есть выход к открытому морю (у своих городов).
fn coastal(st: &GameState, p: PlayerId) -> bool {
    st.buildings.values().filter(|b| b.owner == p && b.kind.is_city()).any(|b| b.hex.range(3).any(|h| st.in_reach(p, st.map.canon(h)) && on_sea(st, st.map.canon(h))))
}

/// Расстояние по воде до `goal` (или до воды у берегового `goal`); океан — только для крупных кораблей.
fn water_field(st: &GameState, goal: Hex, deep: bool) -> BTreeMap<Hex, i32> {
    let ok = |h: Hex| st.map.get(h).is_some_and(|t| t.terrain == crate::defs::Terrain::Water || (deep && t.terrain == crate::defs::Terrain::Ocean));
    let mut d = BTreeMap::new();
    let mut q = VecDeque::new();
    for s in std::iter::once(goal).chain(goal.neighbors().into_iter().map(|n| st.map.canon(n))) {
        if ok(s) && !d.contains_key(&s) {
            d.insert(s, i32::from(s != goal));
            q.push_back(s);
        }
    }
    while let Some(h) = q.pop_front() {
        let c = d[&h];
        for n in h.neighbors() {
            let n = st.map.canon(n);
            if ok(n) && !d.contains_key(&n) {
                d.insert(n, c + 1);
                q.push_back(n);
            }
        }
    }
    d
}

/// Какой корабль заложить: эсминцы — основа, подлодки — каждая третья, тяжёлые — когда богаты.
fn pick_ship(st: &GameState, p: PlayerId, fleet: &[UnitKind]) -> UnitKind {
    let pl = &st.players[p as usize];
    let knows = |k: UnitKind| k.def().tech.is_none_or(|t| pl.knows(t));
    let n = |k: UnitKind| fleet.iter().filter(|x| **x == k).count();
    if knows(UnitKind::Battleship) && pl.money > 1500 && n(UnitKind::Battleship) == 0 && fleet.len() >= 3 {
        UnitKind::Battleship
    } else if knows(UnitKind::Cruiser) && pl.money > 900 && n(UnitKind::Cruiser) * 3 < fleet.len() {
        UnitKind::Cruiser
    } else if knows(UnitKind::Submarine) && n(UnitKind::Submarine) * 3 < fleet.len() {
        UnitKind::Submarine
    } else if knows(UnitKind::Destroyer) {
        UnitKind::Destroyer
    } else {
        UnitKind::PatrolBoat
    }
}

/// Флот: порт и верфь на открытом море, корабли по средствам и по размеру армии;
/// в войну — охота на чужие корабли, блокада портов и обстрел берега в пределах
/// снабжения, повреждённые возвращаются к своему порту.
fn navy(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    use crate::defs::Terrain;
    use crate::navy::NAVAL_RANGE;
    if !st.players[p as usize].knows(crate::tech::Tech::Shipbuilding) || !coastal(st, p) {
        return;
    }
    let money = st.players[p as usize].money;
    let at_war = st.players.iter().any(|e| !e.defeated && may_attack(st, p, e.id));
    // у мелководья: катера и десантные корабли по океану не ходят
    let sea = |st: &GameState, h: Hex| on_sea(st, h) && h.neighbors().into_iter().any(|n| st.map.get(st.map.canon(n)).is_some_and(|t| t.terrain == crate::defs::Terrain::Water));
    if count(st, p, BuildingKind::Port) == 0 && money > 200 {
        try_build_by_cities(st, p, BuildingKind::Port, money - 100, ev, &sea);
    }
    if count(st, p, BuildingKind::Shipyard) == 0 {
        let money = st.players[p as usize].money;
        if (at_war || st.age() >= 30) && money > 200 && count(st, p, BuildingKind::MilitaryBase) > 0 {
            try_build_by_cities(st, p, BuildingKind::Shipyard, money - 60, ev, &sea);
        }
        return;
    }
    // закупка: флот не больше трети армии
    let land = st.units.values().filter(|u| u.owner == p && !u.kind.def().naval && !u.kind.def().air && u.kind.def().atk > 0).count();
    let fleet: Vec<UnitKind> = st.units.values().filter(|u| u.owner == p && u.kind.def().naval && u.kind.def().atk > 0).map(|u| u.kind).collect();
    let want = if at_war { 2 + st.age() as usize / 30 } else { 1 + st.age() as usize / 50 }.min(6).min(1 + land / 3);
    if fleet.len() < want {
        let kind = pick_ship(st, p, &fleet);
        let yards: Vec<Hex> = st.buildings.values().filter(|b| b.owner == p && b.kind == BuildingKind::Shipyard).map(|b| b.hex).collect();
        let spot = yards.iter().flat_map(|h| h.range(1)).flat_map(|h| (0..6).map(move |k| (h, k))).find(|&(h, k)| st.check_buy_unit(p, kind, h, k).is_ok());
        if let Some((h, k)) = spot {
            if st.players[p as usize].money >= st.unit_cost(p, kind) + 60 {
                exec(st, p, Command::BuyUnit { kind, hex: h, slot: k as u8 }, ev);
            }
        }
    }

    // десантные корабли — когда до врага не дойти по суше
    let view = perceived(st, p);
    let plan = landing_plan(st, &view, p);
    let transports = st.units.values().filter(|u| u.owner == p && u.kind == UnitKind::Transport).count();
    if plan.is_some() && land >= 6 && transports < 2 && st.players[p as usize].money >= st.unit_cost(p, UnitKind::Transport) + 60 {
        let yards: Vec<Hex> = st.buildings.values().filter(|b| b.owner == p && b.kind == BuildingKind::Shipyard).map(|b| b.hex).collect();
        let spot = yards.iter().flat_map(|h| h.range(1)).flat_map(|h| (0..6).map(move |k| (h, k))).find(|&(h, k)| st.check_buy_unit(p, UnitKind::Transport, h, k).is_ok());
        if let Some((h, k)) = spot {
            exec(st, p, Command::BuyUnit { kind: UnitKind::Transport, hex: h, slot: k as u8 }, ev);
        }
    }
    match plan {
        Some((rally, beach)) => landings(st, &view, p, rally, beach, ev),
        None => bring_home(st, p, ev),
    }

    // действия
    let bases: Vec<(Hex, bool)> = st.buildings.values().filter(|b| b.owner == p && matches!(b.kind, BuildingKind::Port | BuildingKind::Shipyard)).map(|b| (b.hex, b.kind == BuildingKind::Port)).collect();
    let supplied = |h: Hex| bases.iter().any(|(b, _)| view.map.dist(*b, h) <= NAVAL_RANGE - 2);
    let ships: Vec<u32> = st.units.values().filter(|u| u.owner == p && u.kind.def().naval && u.kind.def().atk > 0 && u.kind != UnitKind::Ssbn).map(|u| u.id).collect();
    let mut fields: BTreeMap<(Hex, bool), BTreeMap<Hex, i32>> = BTreeMap::new();
    for id in ships {
        if !st.units.contains_key(&id) || st.winner.is_some() {
            continue;
        }
        if attack_best(st, p, id, false, ev) {
            continue;
        }
        let u = st.units[&id].clone();
        let d = u.kind.def();
        let near = |h: Hex| st.map.dist(u.hex, h);
        // ремонт и снабжение — у своего порта (иначе у верфи)
        let home = bases.iter().min_by_key(|(h, port)| (!port, near(*h), *h)).map(|x| x.0).unwrap_or(u.hex);
        let goal = if u.hp * 2 < d.hp {
            home
        } else if let Some(t) = view.units.values().filter(|e| e.kind.def().naval && may_attack(st, p, e.owner) && supplied(e.hex)).min_by_key(|e| (near(e.hex), e.id)).map(|e| e.hex) {
            t
        } else if let Some(t) = view
            .buildings
            .values()
            .filter(|b| may_attack(st, p, b.owner) && supplied(b.hex) && b.hex.neighbors().into_iter().any(|n| st.map.get(st.map.canon(n)).is_some_and(|t| t.terrain.is_water())))
            // батареи бьют на 2 клетки: обходить, если не перестреливаем
            .filter(|b| b.kind != BuildingKind::CoastalBattery || d.range >= 3)
            .min_by_key(|b| (!matches!(b.kind, BuildingKind::Port | BuildingKind::Shipyard), near(b.hex), b.id))
            .map(|b| b.hex)
        {
            t
        } else {
            home
        };
        let field = fields.entry((goal, d.deep)).or_insert_with(|| water_field(st, goal, d.deep));
        let fd = |h: &Hex| field.get(h).copied().unwrap_or(10_000 + st.map.dist(*h, goal));
        let here = fd(&u.hex);
        let reach = st.reachable(id);
        let best = reach
            .iter()
            .filter(|(h, _)| st.map.get(**h).is_some_and(|t| t.terrain == Terrain::Water || (d.deep && t.terrain == Terrain::Ocean)))
            .filter_map(|(&h, &cost)| (0..6u8).find(|&k| st.slot(h, k as usize) == Some(Slot::Empty)).map(|k| (fd(&h), cost, h, k)))
            .min();
        let mut moved = false;
        if let Some((dist, _, h, k)) = best {
            if dist < here && !(goal == home && here <= 1) {
                moved = exec(st, p, Command::MoveUnit { unit: id, hex: h, slot: k }, ev);
            }
        }
        if !attack_best(st, p, id, false, ev) && !moved {
            attack_best(st, p, id, true, ev);
        }
    }
}

/// Морской десант: верфь, откуда по мелководью можно дойти до берега у цели наступления,
/// и сам берег. План есть, если по суше до цели не дойти или морем заметно быстрее
/// (с учётом посадки и высадки).
fn landing_plan(st: &GameState, view: &GameState, p: PlayerId) -> Option<(Hex, Hex)> {
    let target = war_target(st, view, p)?;
    let land = dist_field(st, target);
    let by_land = land.get(&st.players[p as usize].city_hall).copied();
    if by_land.is_some_and(|c| c < 24) {
        return None;
    }
    let mut yards: Vec<Hex> = st.buildings.values().filter(|b| b.owner == p && b.kind == BuildingKind::Shipyard).map(|b| b.hex).collect();
    yards.sort();
    for yard in yards {
        let sea = water_field(st, yard, false);
        let beach = land
            .iter()
            .filter(|(h, _)| h.neighbors().into_iter().any(|n| sea.contains_key(&st.map.canon(n))))
            .filter(|(h, _)| !view.has_enemy_unit(**h, p) && (0..6).any(|k| st.slot(**h, k) == Some(Slot::Empty)))
            // не высаживаться прямо под стволы
            .map(|(h, d)| (d + if view.units.values().any(|e| e.owner != p && e.kind.def().atk > 0 && st.at_war(p, e.owner) && st.map.dist(e.hex, *h) <= 1) { 6 } else { 0 }, *h))
            .min();
        if let Some((_, b)) = beach {
            // ходов морем: пехота ~4 очка хода по суше, корабль ~3 клетки воды за ход
            let steps = b.neighbors().into_iter().filter_map(|n| sea.get(&st.map.canon(n)).copied()).min().unwrap_or(0);
            let by_sea = land[&b] / 4 + steps / 3 + 3;
            if by_land.is_none_or(|c| c / 4 > by_sea) {
                return Some((yard, b));
            }
        }
    }
    None
}

/// Провести корабль по воде к `goal` (к воде у берегового `goal`).
fn sail_toward(st: &mut GameState, p: PlayerId, id: u32, goal: Hex, fields: &mut BTreeMap<(Hex, bool), BTreeMap<Hex, i32>>, ev: &mut Vec<GameEvent>) -> bool {
    use crate::defs::Terrain;
    let deep = st.units[&id].kind.def().deep;
    let field = fields.entry((goal, deep)).or_insert_with(|| water_field(st, goal, deep));
    let fd = |h: &Hex| field.get(h).copied().unwrap_or(10_000 + st.map.dist(*h, goal));
    let here = fd(&st.units[&id].hex);
    let best = st
        .reachable(id)
        .iter()
        .filter(|(h, _)| st.map.get(**h).is_some_and(|t| t.terrain == Terrain::Water || (deep && t.terrain == Terrain::Ocean)))
        .filter_map(|(&h, &cost)| (0..6u8).find(|&k| st.slot(h, k as usize) == Some(Slot::Empty)).map(|k| (fd(&h), cost, h, k)))
        .min();
    match best {
        Some((d, _, h, k)) if d < here => exec(st, p, Command::MoveUnit { unit: id, hex: h, slot: k }, ev),
        _ => false,
    }
}

/// Десантные корабли: у верфи берут на борт войска, которым до врага не дойти по суше,
/// полные (или когда больше некого ждать) идут к берегу и высаживают их.
fn landings(st: &mut GameState, view: &GameState, p: PlayerId, rally: Hex, beach: Hex, ev: &mut Vec<GameEvent>) {
    let target_land = dist_field(st, beach);
    let mut fields = BTreeMap::new();
    let ids: Vec<u32> = st.units.values().filter(|u| u.owner == p && u.kind == UnitKind::Transport).map(|u| u.id).collect();
    // войска, которые ждут переправы: на нашем берегу, у верфи
    let waiting = |st: &GameState, at: Hex, r: i32| -> Vec<u32> {
        st.units
            .values()
            .filter(|c| c.owner == p && c.aboard.is_none() && !c.kind.def().naval && !c.kind.def().air && c.kind.def().atk > 0 && c.kind != UnitKind::Settlers && st.map.dist(c.hex, at) <= r && st.map.dist(c.hex, beach) > 2)
            .map(|c| c.id)
            .collect()
    };
    for id in ids {
        let Some(u) = st.units.get(&id).cloned() else { continue };
        let cap = u.kind.def().capacity;
        if u.cargo.is_empty() && u.hp * 2 < u.kind.def().hp {
            sail_toward(st, p, id, rally, &mut fields, ev);
            continue;
        }
        // посадка у верфи, не оголяя оборону
        if u.cargo.len() < cap && st.map.dist(u.hex, rally) <= 2 {
            let ashore = st.units.values().filter(|c| c.owner == p && c.aboard.is_none() && !c.kind.def().naval && !c.kind.def().air && c.kind.def().atk > 0).count();
            let spare = ashore.saturating_sub(2 + ashore / 4);
            for c in waiting(st, u.hex, 1).into_iter().take((cap - u.cargo.len()).min(spare)) {
                if st.units[&c].moves > 0 {
                    exec(st, p, Command::Embark { unit: c, transport: id }, ev);
                }
            }
        }
        let u = st.units[&id].clone();
        let sail = u.cargo.len() >= cap || (!u.cargo.is_empty() && waiting(st, rally, 3).is_empty());
            if !sail {
            if st.map.dist(u.hex, rally) > 1 {
                sail_toward(st, p, id, rally, &mut fields, ev);
            }
            continue;
        }
        if st.map.dist(u.hex, beach) > 1 {
            sail_toward(st, p, id, beach, &mut fields, ev);
        }
        // высадка: на берег или на соседнюю сушу того же берега
        let at = st.units[&id].hex;
        if st.map.dist(at, beach) <= 1 {
            let spots: Vec<Hex> = std::iter::once(beach).chain(at.neighbors().into_iter().map(|n| st.map.canon(n)).filter(|h| target_land.contains_key(h))).collect();
            for c in st.units[&id].cargo.clone() {
                let spot = spots.iter().flat_map(|h| (0..6).map(move |k| (*h, k))).find(|&(h, k)| st.check_disembark(p, c, h, k).is_ok() && !view.has_enemy_unit(h, p));
                if let Some((h, k)) = spot {
                    exec(st, p, Command::Disembark { unit: c, hex: h, slot: k as u8 }, ev);
                }
            }
        }
    }
}

/// Десанта больше нет (мир или цель ушла): гружёные корабли везут войска к своей верфи и высаживают.
fn bring_home(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    let mut fields = BTreeMap::new();
    let ids: Vec<u32> = st.units.values().filter(|u| u.owner == p && !u.cargo.is_empty() && u.kind.def().capacity > 0).map(|u| u.id).collect();
    for id in ids {
        let at = st.units[&id].hex;
        let Some(yard) = st.buildings.values().filter(|b| b.owner == p && b.kind == BuildingKind::Shipyard).map(|b| (st.map.dist(b.hex, at), b.hex)).min().map(|x| x.1) else { continue };
        if st.map.dist(at, yard) > 1 {
            sail_toward(st, p, id, yard, &mut fields, ev);
        }
        let at = st.units[&id].hex;
        for c in st.units[&id].cargo.clone() {
            let spot = at.range(1).map(|h| st.map.canon(h)).flat_map(|h| (0..6).map(move |k| (h, k))).find(|&(h, k)| st.in_reach(p, h) && st.check_disembark(p, c, h, k).is_ok());
            if let Some((h, k)) = spot {
                exec(st, p, Command::Disembark { unit: c, hex: h, slot: k as u8 }, ev);
            }
        }
    }
}

/// Хозяйство армии и жилья: модернизация на базах, перестройка домов, геологоразведка.
fn upkeep_army(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    let ids: Vec<u32> = st.units.values().filter(|u| u.owner == p).map(|u| u.id).collect();
    for id in ids {
        if st.players[p as usize].stock.equipment > 30 && st.check_modernize(p, id).is_ok() {
            exec(st, p, Command::Modernize { unit: id }, ev);
        }
    }
    if st.players[p as usize].knows(crate::tech::Tech::Geology) && st.turn % 4 == 0 {
        if let Some(id) = st.units.values().filter(|u| u.owner == p && u.aboard.is_none() && !u.kind.def().naval && !u.attacked && u.moves > 0).map(|u| u.id).max() {
            exec(st, p, Command::Survey { unit: id }, ev);
        }
    }
    // перестройка жилья, когда есть деньги
    if st.players[p as usize].money > 400 {
        let homes: Vec<(Hex, u8, BuildingKind)> = st.buildings.values().filter(|b| b.owner == p && matches!(b.kind, BuildingKind::Barracks | BuildingKind::Housing)).map(|b| (b.hex, b.slot, b.kind)).collect();
        for (h, s, k) in homes {
            for to in GameState::upgrades(k) {
                if st.check_upgrade(p, h, s as usize, *to).is_ok() && st.players[p as usize].money > 400 {
                    exec(st, p, Command::Upgrade { hex: h, slot: s, to: *to }, ev);
                    break;
                }
            }
        }
    }
}

/// Логистика: склады там, где товары пропадают, и железная дорога к городам.
fn logistics(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    use crate::defs::Material;
    let money = st.players[p as usize].money;
    if money < 120 {
        return;
    }
    let seat = st.seat_city(p);
    // склад: где запасы подходят к пределу
    let mut full: Vec<(u32, Hex)> = Vec::new();
    for c in st.cities_of(p) {
        let (cap, stock) = if Some(c.id) == seat { (st.national_cap(p), st.players[p as usize].stock) } else { (st.store_cap(p, c.id), c.store) };
        if Material::ALL.iter().any(|m| stock.get(*m) * 10 >= cap * 8) {
            full.push((c.id, c.hex));
        }
    }
    if let Some((c, h)) = full.first().copied() {
        try_build_at(st, p, BuildingKind::Warehouse, money - 40, ev, h, &|st, x| st.city_for(p, x) == Some(c));
    }
    // железная дорога к городам, когда хозяйство позволяет
    let rich = st.players[p as usize].money > 450 && st.players[p as usize].stock.steel > 60 && st.age() > 15;
    if !rich {
        return;
    }
    let seat_hex = st.players[p as usize].city_hall;
    let towns: Vec<u32> = st.cities_of(p).iter().filter(|c| Some(c.id) != seat).map(|c| c.id).collect();
    // вокзалы: у столицы и у городов, куда уже проложены рельсы
    for c in seat.into_iter().chain(towns.iter().copied()) {
        let ch = st.buildings[&c].hex;
        let railed = Some(c) == seat || st.link_path(p, ch, seat_hex, true).is_some();
        if railed && !st.has_station(p, c) && st.players[p as usize].money > BuildingKind::RailStation.def().cost + 150 {
            // на рельсах в зоне города, ближе к центру (рельсы уже связаны со столицей)
            let spot = ch.range(3).map(|h| st.map.canon(h)).filter(|h| st.city_for(p, *h) == Some(c)).flat_map(|h| (0..6).map(move |k| (h, k))).filter(|&(h, k)| st.check_build(p, BuildingKind::RailStation, h, k).is_ok()).min_by_key(|&(h, k)| (st.map.dist(h, ch), h, k));
            if let Some((h, k)) = spot {
                exec(st, p, Command::PlaceBuilding { kind: BuildingKind::RailStation, hex: h, slot: k as u8 }, ev);
            }
        }
    }
    for c in towns {
        if st.city_link(p, c) != Some(false) {
            continue;
        }
        let Some(path) = st.link_path(p, st.buildings[&c].hex, seat_hex, false) else { continue };
        for h in path {
            if !st.map.get(h).is_some_and(|t| t.has(Infra::Rail)) && !exec(st, p, Command::PlaceInfra { kind: Infra::Rail, hex: h }, ev) {
                return;
            }
        }
        return; // одна ветка за ход
    }
}

/// Что бот знает о мире: под туманом войны — только увиденное и запомненное.
fn perceived(st: &GameState, p: PlayerId) -> GameState {
    if st.fog {
        st.view_for(p)
    } else {
        st.clone()
    }
}

/// Оценка силы чужой армии по тому, что видно (и чуть с запасом на невидимое).
fn estimate(view: &GameState, e: PlayerId) -> i64 {
    let seen = strength(view, e);
    if view.fog {
        seen * 5 / 4 + 20
    } else {
        seen
    }
}

/// Принимает ли бот `me` союз с `from`.
pub(crate) fn accepts_alliance(st: &GameState, me: PlayerId, from: PlayerId) -> bool {
    use crate::war::Personality::*;
    let attacked = st.hostility.get(&format!("{from}-{me}")).is_some_and(|&t| st.turn.saturating_sub(t) < 10);
    if attacked || st.at_war(me, from) && st.victory.realistic {
        return false;
    }
    if !st.victory.realistic {
        return true;
    }
    let rel = st.relation(me, from);
    let trust = st.players[from as usize].trust + st.regime_trust(me, from);
    let common_enemy = st.enemies_of(me).iter().any(|e| st.at_war(from, *e));
    match st.players[me as usize].personality {
        Alliance => rel >= 0 && trust >= 25,
        Trader => rel >= 10 && trust >= 35,
        Aggressor => (rel >= 10 || common_enemy) && trust >= 20,
        Isolationist => common_enemy && rel >= 20 && trust >= 40,
    }
}

/// Принимает ли бот ультиматум: только если заметно слабее.
pub(crate) fn accepts_ultimatum(st: &GameState, me: PlayerId, from: PlayerId, terms: &crate::war::PeaceTerms) -> bool {
    let weak = strength(st, me) * 2 < strength(st, from);
    weak && terms.cities.len() <= 1 && terms.money <= st.players[me as usize].money
}

/// Принимает ли бот пакт о ненападении.
pub(crate) fn accepts_pact(st: &GameState, me: PlayerId, from: PlayerId) -> bool {
    use crate::war::Personality::*;
    let rel = st.relation(me, from);
    let trust = st.players[from as usize].trust;
    if trust < 25 || rel < -20 {
        return false;
    }
    match st.players[me as usize].personality {
        // агрессор не связывает себе руки с тем, на кого собирается напасть
        Aggressor => strength(st, me) * 2 < strength(st, from) * 3,
        _ => true,
    }
}

/// Принимает ли бот мир на условиях `terms`.
pub(crate) fn accepts_peace(st: &GameState, me: PlayerId, from: PlayerId, terms: &crate::war::PeaceTerms) -> bool {
    let will = st.players[me as usize].will;
    let edge = st.score_vs(from, me) - st.score_vs(me, from);
    if terms.money < 0 || (terms.value() == 0 && edge >= 0) {
        return true; // нам платят или противник сам просит белый мир
    }
    if will < 40 {
        return true;
    }
    if terms.value() == 0 {
        return will < 70 || strength(st, me) < strength(st, from);
    }
    // требования по силам и мы проигрываем
    will < 60 && edge > 0 && strength(st, me) < strength(st, from)
}

/// Хочет ли бот начать войну с `e`.
fn wants_war(st: &GameState, view: &GameState, p: PlayerId, e: PlayerId) -> bool {
    use crate::war::Personality::*;
    if e == p || st.is_ally(p, e) || st.at_war(p, e) || st.players[e as usize].defeated {
        return false;
    }
    // войну на два фронта не начинают: сначала закончить текущую
    if !st.enemies_of(p).is_empty() {
        return false;
    }
    let army = st.units.values().filter(|u| u.owner == p && u.kind.def().atk > 0).count();
    if st.age() < PEACE_TURNS || army < 6 {
        return st.casus_belli(p, e) && army >= 3;
    }
    let me = strength(st, p);
    let them = estimate(view, e);
    let pers = st.players[p as usize].personality;
    let ratio = match pers {
        Aggressor => 4,
        Alliance => 5,
        Trader | Isolationist => 6,
    };
    let strong = me * 3 >= them * ratio;
    if st.bound_by_treaty(p, e) {
        // договор нарушает только агрессор с подавляющим перевесом
        return pers == Aggressor && me >= them * 2 && st.truce_until(p, e).is_none();
    }
    strong || (st.casus_belli(p, e) && me >= them)
}

/// Дипломатия: договоры, объявление войны, мир.
fn diplomacy(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    use crate::war::Personality::*;
    if !st.victory.realistic {
        return;
    }
    let view = perceived(st, p);
    let n = st.players.len() as PlayerId;
    let pers = st.players[p as usize].personality;
    // мир: воля на исходе или война затянулась без перевеса
    for e in st.enemies_of(p) {
        let will = st.players[p as usize].will;
        let edge = st.score_vs(p, e) - st.score_vs(e, p);
        let tired = will < 35 || (st.players[p as usize].will < 60 && edge.abs() < 20 && st.turn % 6 == p as u32 % 6);
        if !tired && edge < 60 {
            continue;
        }
        if st.peace_offers.contains_key(&format!("{p}-{e}")) {
            continue;
        }
        // требовать по силам: город при большом перевесе, иначе деньги
        let mut terms = crate::war::PeaceTerms::default();
        if edge >= 25 {
            let seat = st.players[e as usize].city_hall;
            if let Some(h) = st.buildings.values().filter(|b| b.owner == e && b.kind == BuildingKind::Town && b.hex != seat).map(|b| b.hex).min() {
                terms.cities.push(h);
            }
        }
        let left = edge - terms.value();
        if left >= 5 {
            terms.money = (left * 10).min(st.players[e as usize].money.max(0));
        }
        if st.check_peace(p, e, &terms).is_err() {
            terms = crate::war::PeaceTerms::default();
        }
        exec(st, p, Command::ProposePeace { to: e, terms }, ev);
    }
    // ответить на предложения мира от людей
    let offers: Vec<PlayerId> = st.peace_offers.keys().filter_map(|k| k.split_once('-')).filter(|(_, b)| b.parse::<PlayerId>().ok() == Some(p)).filter_map(|(a, _)| a.parse().ok()).collect();
    for from in offers {
        let terms = st.peace_offers[&format!("{from}-{p}")].clone();
        let accept = accepts_peace(st, p, from, &terms);
        exec(st, p, Command::AnswerPeace { from, accept }, ev);
    }
    let offers: Vec<PlayerId> = st.pact_offers.iter().filter(|(_, b)| *b == p).map(|(a, _)| *a).collect();
    for from in offers {
        let accept = accepts_pact(st, p, from);
        exec(st, p, Command::AnswerPact { from, accept }, ev);
    }
    let offers: Vec<PlayerId> = st.proposals.iter().filter(|(_, b)| *b == p).map(|(a, _)| *a).collect();
    for from in offers {
        let accept = accepts_alliance(st, p, from);
        exec(st, p, Command::AnswerAlliance { from, accept }, ev);
    }
    // война
    for e in 0..n {
        if !wants_war(st, &view, p, e) {
            continue;
        }
        if st.pact(p, e).is_some_and(|pc| pc.until.is_none()) && pers != Aggressor {
            // честный выход из пакта: денонсация, война — после срока
            exec(st, p, Command::DenouncePact { with: e }, ev);
            continue;
        }
        let force = st.bound_by_treaty(p, e);
        if exec(st, p, Command::DeclareWar { on: e, force }, ev) {
            break; // одна новая война за раз
        }
    }
    // разведка: следить за сильнейшим соседом; при сильной сети — красть технологии
    if let Some(rival) = (0..n).filter(|&e| e != p && !st.players[e as usize].defeated).max_by_key(|&e| (strength(st, e), std::cmp::Reverse(e))) {
        let want = if pers == Aggressor || !st.enemies_of(p).is_empty() { 2 } else { 1 };
        let want = if st.age() < 20 || st.players[p as usize].money < 250 { 0 } else { want };
        if st.players[p as usize].intel_budget.get(&rival).copied().unwrap_or(0) != want {
            exec(st, p, Command::SetIntel { target: rival, budget: want }, ev);
        }
        if st.check_steal_tech(p, rival).is_ok() {
            exec(st, p, Command::StealTech { from: rival }, ev);
        }
    }
    // агрессор перед войной предъявляет ультиматум слабому соседу
    if pers == Aggressor && st.age() >= PEACE_TURNS && st.turn % 7 == p as u32 % 7 {
        for e in 0..n {
            if e == p || st.players[e as usize].defeated || st.at_war(p, e) || st.is_ally(p, e) || st.ultimatums.contains_key(&format!("{p}-{e}")) {
                continue;
            }
            if strength(st, p) >= estimate(&view, e) * 2 {
                let seat = st.players[e as usize].city_hall;
                let town = st.buildings.values().filter(|b| b.owner == e && b.kind == BuildingKind::Town && b.hex != seat).map(|b| b.hex).min();
                let terms = crate::war::PeaceTerms { cities: town.into_iter().collect(), money: (st.players[e as usize].money / 3).max(50) };
                if exec(st, p, Command::Ultimatum { to: e, terms }, ev) {
                    break;
                }
            }
        }
    }
    // ответить на ультиматумы людей
    let ults: Vec<(PlayerId, crate::war::PeaceTerms)> = st.ultimatums.iter().filter_map(|(k, u)| { let (a, b) = k.split_once('-')?; (b.parse::<PlayerId>().ok()? == p).then(|| Some((a.parse().ok()?, u.terms.clone())))? }).collect();
    for (from, terms) in ults {
        let accept = accepts_ultimatum(st, p, from, &terms);
        exec(st, p, Command::AnswerUltimatum { from, accept }, ev);
    }
    // ищущий союзов гарантирует независимость слабым соседям
    if pers == Alliance && st.turn % 10 == 5 {
        for e in 0..n {
            if e != p && !st.players[e as usize].defeated && !st.guarantees.contains(&(p, e)) && st.relation(p, e) >= 20 && strength(st, e) * 2 < strength(st, p) {
                exec(st, p, Command::Guarantee { target: e }, ev);
            }
        }
    }
    // пакты и союзы в мирное время
    if st.turn % 5 == (p as u32) % 5 && st.turn > 3 {
        for e in 0..n {
            if e == p || st.players[e as usize].defeated || st.at_war(p, e) {
                continue;
            }
            let rel = st.relation(p, e);
            if st.pact(p, e).is_none() && !st.is_ally(p, e) && rel >= -10 && pers != Aggressor && !st.pact_offers.contains(&(p, e)) {
                exec(st, p, Command::ProposePact { to: e }, ev);
            }
            let common = st.enemies_of(p).iter().any(|x| st.at_war(e, *x));
            if !st.is_ally(p, e) && (rel >= 40 || (common && rel >= 10)) && matches!(pers, Alliance | Trader) && !st.proposals.contains(&(p, e)) {
                exec(st, p, Command::ProposeAlliance { to: e }, ev);
            }
        }
    }
}

/// Налоги и военная экономика.
fn policy(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    let at_war = !st.enemies_of(p).is_empty() && st.victory.realistic;
    let pl = &st.players[p as usize];
    let tax = if pl.will < 50 { 0 } else if pl.money < 30 && !at_war { 2 } else { 1 };
    if pl.tax != tax || pl.war_economy != at_war {
        exec(st, p, Command::SetPolicy { tax, war_economy: at_war }, ev);
    }
    // столица: восстановить мэрию на руинах, когда можно
    if st.check_rebuild_capital(p).is_ok() {
        exec(st, p, Command::RebuildCapital, ev);
    }
}

/// Ядерная доктрина: сдерживание, ПРО при ядерном соседе, удар — только
/// в ответ или на краю гибели.
fn nuclear(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    use crate::tech::Tech;
    let me = &st.players[p as usize];
    let threat = st.players.iter().any(|o| o.id != p && !o.defeated && o.knows(Tech::NuclearWeapons) && !st.is_ally(o.id, p));
    let money = me.money;
    // ПРО у столицы и городов
    if threat && me.knows(Tech::MissileDefense) && count(st, p, BuildingKind::Abm) < 1 + count(st, p, BuildingKind::Town).min(2) && money > 260 {
        let seat = st.players[p as usize].city_hall;
        try_build_where(st, p, BuildingKind::Abm, money - 60, ev, &|st, h| st.map.dist(h, seat) <= 3);
    }
    if !st.players[p as usize].knows(Tech::NuclearWeapons) {
        return;
    }
    // сдерживание: шахта и 1–2 ракеты
    if count(st, p, BuildingKind::MissileSilo) == 0 && st.players[p as usize].money > 400 {
        try_build(st, p, BuildingKind::MissileSilo, st.players[p as usize].money - 100, ev);
    }
    let pl = &st.players[p as usize];
    if pl.nukes as usize + pl.assembling.len() < 2 && st.check_buy_nuke(p).is_ok() && pl.money > crate::state::NUKE_COST + 150 {
        exec(st, p, Command::BuyNuke, ev);
    }
    // применение: ответ на удар или последний довод при капитуляции
    if st.players[p as usize].nukes == 0 {
        return;
    }
    let desperate = st.players[p as usize].will < 25;
    for e in st.enemies_of(p) {
        let nuked_by = st.firsts.contains(&format!("nuked:{e}-{p}"));
        if !(nuked_by || desperate) {
            continue;
        }
        let seat = st.players[e as usize].city_hall;
        if let Ok(b) = st.check_launch(p, seat, false) {
            let _ = b;
            if exec(st, p, Command::LaunchNuke { target: seat, force: false }, ev) {
                break;
            }
        }
    }
}

const NETS: [Infra; 3] = [Infra::Road, Infra::PowerLine, Infra::WaterPipe];

/// Сила армии: атака × здоровье по всем боевым юнитам.
fn strength(st: &GameState, p: PlayerId) -> i64 {
    st.units.values().filter(|u| u.owner == p).map(|u| (u.kind.def().atk.max(0) as i64) * u.hp as i64).sum()
}

/// `e` нападал на `p` за последние 15 ходов.
fn wronged_by(st: &GameState, p: PlayerId, e: PlayerId) -> bool {
    st.hostility.get(&format!("{e}-{p}")).is_some_and(|&t| st.turn.saturating_sub(t) < 15)
}

/// Готов ли `p` воевать с `e`: в ответ на нападение или с явным перевесом и после мирного периода.
/// В реалистичных правилах — только если война объявлена.
fn may_attack(st: &GameState, p: PlayerId, e: PlayerId) -> bool {
    if e == p || st.is_ally(p, e) {
        return false;
    }
    if st.victory.realistic {
        return st.at_war(p, e);
    }
    if wronged_by(st, p, e) {
        return true;
    }
    let army = st.units.values().filter(|u| u.owner == p && u.kind.def().atk > 0).count();
    st.age() >= PEACE_TURNS && army >= 6 && strength(st, p) * 2 >= strength(st, e) * 3
}

/// Ответить на предложения обмена: согласиться, если выгодно и предлагающий не враг.
fn trades(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    let rep = st.economy(p);
    let hungry = rep.food_prod < rep.food_need;
    let offers: Vec<(PlayerId, crate::state::TradeOffer)> = st
        .trades
        .iter()
        .filter_map(|(k, o)| {
            let (a, b) = k.split_once('-')?;
            (b.parse::<PlayerId>().ok()? == p).then_some((a.parse().ok()?, *o))
        })
        .collect();
    for (from, o) in offers {
        let (mut gets, gives) = o.values();
        // голодный ценит еду вдвое
        if hungry {
            gets += o.give.food * crate::defs::Material::Food.price();
        }
        let accept = !wronged_by(st, p, from) && gets * 10 >= gives * 11;
        if !exec(st, p, Command::AnswerTrade { from, accept }, ev) {
            exec(st, p, Command::AnswerTrade { from, accept: false }, ev);
        }
    }
}

/// Мировой рынок: докупить еду при нехватке и сталь на стройку, продать лишнее сырьё.
fn market(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    use crate::defs::Material as M;
    let rep = st.economy(p);
    let pl = &st.players[p as usize];
    let net = rep.food_prod - rep.food_need;
    if pl.stock.food + net * 3 < 0 {
        let want = (-(pl.stock.food + net * 3)).min(60);
        let afford = pl.money / crate::state::GameState::market_price(M::Food, true);
        if afford.min(want) > 0 {
            exec(st, p, Command::Market { material: M::Food, amount: afford.min(want) }, ev);
        }
    }
    let pl = &st.players[p as usize];
    if pl.stock.steel < 10 && pl.money > 220 {
        exec(st, p, Command::Market { material: M::Steel, amount: 10 }, ev);
    }
    let mills = count(st, p, BuildingKind::SteelMill);
    for m in [M::Ore, M::Coal] {
        let have = st.players[p as usize].stock.get(m);
        let keep = if mills > 0 { 40 } else { 15 };
        if have > keep + 10 {
            exec(st, p, Command::Market { material: m, amount: -(have - keep) }, ev);
        }
    }
}

/// Выбрать исследование: сначала экономика и армия, ядерное оружие — не трогаем.
fn research(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    use crate::tech::Tech::*;
    let order = [
        WaterSupply, MilitaryScience, OilDrilling, PowerSystems, Urbanization, HigherEducation, Fortification, Refining, Aviation, Geology, HighRise, Motorization, Services, AntiTank, MilitaryAviation, Armor, InfantryWeapons,
        Rocketry, SpecialForces, Marines, AtomicPhysics, NuclearPower, IndustrialHousing, MissileDefense, Electronics, JetAviation, ModernArmor, NavalMissiles, TacticalMissiles, EnergySaving, WindPower, Photovoltaics,
    ];
    let mut order = order.to_vec();
    if coastal(st, p) {
        let at = order.iter().position(|t| *t == Motorization).map_or(order.len(), |i| i + 1);
        order.insert(at, NavalWarfare);
        let at = order.iter().position(|t| *t == PowerSystems).map_or(0, |i| i + 1);
        order.insert(at, Shipbuilding);
        let at = order.iter().position(|t| *t == ModernArmor).unwrap_or(order.len());
        order.insert(at, HeavyNavy);
    }
    // все свободные направления науки — заняты
    for _ in 0..5 {
        if st.researching(p).len() >= st.research_slots(p) {
            break;
        }
        let busy = st.researching(p);
        let Some(t) = order.iter().copied().chain(crate::tech::Tech::ALL).find(|t| st.can_research(p, *t) && !busy.contains(t)) else { break };
        if !exec(st, p, Command::SetResearch { tech: t }, ev) {
            break;
        }
    }
    // доктрина — по характеру
    if st.players[p as usize].doctrine.is_none() && st.players[p as usize].knows(MilitaryScience) {
        use crate::army::Doctrine;
        let d = match st.players[p as usize].personality {
            crate::war::Personality::Aggressor => Doctrine::Blitzkrieg,
            crate::war::Personality::Isolationist => Doctrine::DeepDefense,
            crate::war::Personality::Trader => Doctrine::AirPower,
            crate::war::Personality::Alliance => Doctrine::MassMobilization,
        };
        exec(st, p, Command::SetDoctrine { doctrine: d }, ev);
    }
    // национальные проекты: бомба — для сдерживания, космос — для престижа
    use crate::research::Project;
    let threat = st.players.iter().any(|o| o.id != p && !o.defeated && o.knows(NuclearWeapons));
    let money = st.players[p as usize].money;
    if st.players[p as usize].project.is_none() {
        let want_bomb = threat || st.players[p as usize].personality == crate::war::Personality::Aggressor || st.year() > 1960;
        if want_bomb && money > 900 && st.check_project(p, Project::AtomicBomb).is_ok() {
            exec(st, p, Command::StartProject { project: Project::AtomicBomb }, ev);
        } else if money > 1400 && st.check_project(p, Project::SpaceProgram).is_ok() {
            exec(st, p, Command::StartProject { project: Project::SpaceProgram }, ev);
        }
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
            let ok_place = st.map.get(h).is_some_and(|t| t.terrain.buildable() && t.fallout == 0 && t.slots.iter().all(|s| *s == Slot::Empty))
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
    if settlers.is_empty() && towns < 2 && st.players[p as usize].money > 220 && st.age() > 8 {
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
            let ok = st.in_reach(p, n) && st.map.get(n).is_some_and(|t| t.terrain.buildable());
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
    try_build_where(st, p, kind, budget, ev, &|_, _| true)
}

/// Рудник на залежи нужного вида.
fn mine_on(st: &GameState, p: PlayerId, dep: crate::defs::Deposit) -> usize {
    st.buildings.values().filter(|b| b.owner == p && b.kind == BuildingKind::Mine && st.map.get(b.hex).and_then(|t| t.deposit) == Some(dep)).count()
}

fn try_build_where(st: &mut GameState, p: PlayerId, kind: BuildingKind, budget: i64, ev: &mut Vec<GameEvent>, ok: &dyn Fn(&GameState, Hex) -> bool) -> bool {
    let home = st.players[p as usize].city_hall;
    try_build_at(st, p, kind, budget, ev, home, ok)
}

/// Построить у любого своего города (сначала у столицы): берег может быть не у мэрии.
fn try_build_by_cities(st: &mut GameState, p: PlayerId, kind: BuildingKind, budget: i64, ev: &mut Vec<GameEvent>, ok: &dyn Fn(&GameState, Hex) -> bool) -> bool {
    let seat = st.players[p as usize].city_hall;
    let mut cities: Vec<Hex> = st.buildings.values().filter(|b| b.owner == p && b.kind.is_city()).map(|b| b.hex).collect();
    cities.sort_by_key(|h| (*h != seat, *h));
    cities.dedup();
    cities.into_iter().any(|c| try_build_at(st, p, kind, budget, ev, c, ok))
}

fn try_build_at(st: &mut GameState, p: PlayerId, kind: BuildingKind, budget: i64, ev: &mut Vec<GameEvent>, home: Hex, ok: &dyn Fn(&GameState, Hex) -> bool) -> bool {
    let cost = kind.def().cost;
    if budget < cost {
        return false;
    }
    let mut cands: Vec<(i32, Hex, usize)> = Vec::new();
    for h in home.range(4) {
        let Some(t) = st.map.get(h) else { continue };
        // кольцо вокруг мэрии — для войск; в каждой клетке оставляем проход
        if !st.in_reach(p, h) || st.map.dist(h, home) == 1 || t.slots.iter().filter(|s| **s == Slot::Empty).count() < 3 || !ok(st, h) {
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
        // нефть идёт по нефтепроводу: вышка и НПЗ связаны через мэрию
        let oil = matches!(kind, BuildingKind::OilWell | BuildingKind::Refinery);
        if oil && !st.map.get(home).is_some_and(|t| t.has(Infra::OilPipe)) {
            exec(st, p, Command::PlaceInfra { kind: Infra::OilPipe, hex: home }, ev);
        }
        for hex in path.iter().rev() {
            for k in NETS.into_iter().chain(oil.then_some(Infra::OilPipe)) {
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
    let reserve = if threatened { 80 } else if st.age() > 4 { 40 } else { 0 };
    let cap = 8 + st.age() as usize;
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
        let food_net = rep.food_prod - rep.food_need;
        let can_pump = st.players[p as usize].knows(crate::tech::Tech::WaterSupply);
        let short_workers = lacks("Нет рабочих");
        let knows_refining = st.players[p as usize].knows(crate::tech::Tech::Refining);
        let fuel_low = st.players[p as usize].fuel < 40;
        let oil_site = home.range(4).any(|h| st.in_reach(p, h) && st.map.get(h).is_some_and(|t| t.oil && t.slots.iter().all(|s| *s == Slot::Empty || !matches!(s, Slot::Building(_)))));
        let kind = if food_net < 2 {
            // сначала прокормить людей и армию
            if count(st, p, BuildingKind::Farm) > count(st, p, BuildingKind::Fishery) + 2 {
                BuildingKind::Fishery
            } else {
                BuildingKind::Farm
            }
        } else if lacks("Нет энергии") || power_free < 2 || (count(st, p, BuildingKind::SteelMill) == 0 && mine_on(st, p, crate::defs::Deposit::Iron) > 0 && power_free < 3) {
            let coal = rep.materials.get(&crate::defs::Material::Coal).copied().unwrap_or(0);
            if st.players[p as usize].knows(crate::tech::Tech::Photovoltaics) {
                BuildingKind::SolarPlant
            } else if count(st, p, BuildingKind::HydroPlant) < 3 {
                BuildingKind::HydroPlant
            } else if coal >= 2 || st.players[p as usize].stock.coal > 30 {
                BuildingKind::CoalPlant
            } else {
                BuildingKind::PowerPlant
            }
        } else if short_workers && !(can_pump && water_free < 1) {
            BuildingKind::Housing
        } else if short_workers {
            BuildingKind::WaterPump
        } else if mine_on(st, p, crate::defs::Deposit::Iron) == 0 || mine_on(st, p, crate::defs::Deposit::Coal) == 0 {
            BuildingKind::Mine
        } else if count(st, p, BuildingKind::SteelMill) == 0 && power_free >= 3 {
            BuildingKind::SteelMill
        } else if count(st, p, BuildingKind::MilitaryFactory) == 0 && power_free >= 2 {
            BuildingKind::MilitaryFactory
        } else if count(st, p, BuildingKind::MilitaryBase) == 0 && st.age() >= 8 && st.players[p as usize].knows(crate::tech::Tech::MilitaryScience) {
            // без базы — только пехота: база нужна рано
            BuildingKind::MilitaryBase
        } else if knows_refining && fuel_low && count(st, p, BuildingKind::OilWell) <= count(st, p, BuildingKind::Refinery) && oil_site {
            // топливо для техники: вышка на нефтяной клетке, затем НПЗ
            BuildingKind::OilWell
        } else if knows_refining && count(st, p, BuildingKind::Refinery) < count(st, p, BuildingKind::OilWell) && power_free >= 2 {
            BuildingKind::Refinery
        } else if labs >= 3 && count(st, p, BuildingKind::University) == 0 && st.players[p as usize].knows(crate::tech::Tech::HigherEducation) && power_free >= 2 {
            BuildingKind::University
        } else if count(st, p, BuildingKind::MilitaryBase) < 2 && st.age() >= 50 && money > 400 {
            BuildingKind::MilitaryBase
        } else if labs < 2 + st.age() as usize / 10 && power_free >= 2 {
            BuildingKind::ResearchLab
        } else if count(st, p, BuildingKind::MilitaryBase) > 0 && count(st, p, BuildingKind::SupplyDepot) == 0 {
            BuildingKind::SupplyDepot
        } else if houses > 0 && (lacks("Нет воды") || water_free < 1) && count(st, p, BuildingKind::WaterPump) <= houses / 6 {
            BuildingKind::WaterPump
        } else if count(st, p, BuildingKind::MilitaryBase) == 0 && st.age() >= 4 {
            BuildingKind::MilitaryBase
        } else if count(st, p, BuildingKind::Office) * 3 < houses && power_free >= 3 {
            BuildingKind::Office
        } else if can_pump && (water_free < 1 || lacks("Нет воды")) {
            // жильё без воды бесполезно: сначала насос
            BuildingKind::WaterPump
        } else {
            BuildingKind::Housing
        };
        let built = if kind == BuildingKind::OilWell {
            try_build_where(st, p, kind, money - reserve, ev, &|st, h| st.map.get(h).is_some_and(|t| t.oil))
        } else if kind == BuildingKind::Mine {
            // рудник — на той залежи, которой не хватает
            let need = if mine_on(st, p, crate::defs::Deposit::Iron) == 0 { crate::defs::Deposit::Iron } else { crate::defs::Deposit::Coal };
            try_build_where(st, p, kind, money - reserve, ev, &|st, h| st.map.get(h).and_then(|t| t.deposit) == Some(need))
        } else {
            try_build(st, p, kind, money - reserve, ev)
        };
        if !built {
            // ферма не встала (нет плодородной земли) — рыбный промысел, и наоборот
            if kind == BuildingKind::Farm && try_build(st, p, BuildingKind::Fishery, money - reserve, ev) {
                continue;
            }
            if kind == BuildingKind::Fishery && try_build(st, p, BuildingKind::Farm, money - reserve, ev) {
                continue;
            }
            // ГЭС/насос могли не встать (нет воды рядом) — тогда ТЭС или жильё
            if kind == BuildingKind::HydroPlant && try_build(st, p, BuildingKind::PowerPlant, money - reserve, ev) {
                continue;
            }
            if matches!(kind, BuildingKind::WaterPump | BuildingKind::Mine | BuildingKind::Farm | BuildingKind::Fishery) || (can_pump && water_free < 1) || !try_build(st, p, BuildingKind::Housing, money - reserve, ev) {
                break;
            }
        }
    }
}

/// Ближайший вражеский боевой юнит рядом с `at` (чужие колонисты и корабли-транспорты не в счёт).
fn enemy_near(st: &GameState, p: PlayerId, at: Hex, radius: i32) -> Option<Hex> {
    st.units
        .values()
        .filter(|u| u.owner != p && !st.is_ally(u.owner, p) && u.kind.def().atk > 0 && st.map.dist(u.hex, at) <= radius)
        .map(|u| (st.map.dist(u.hex, at), u.hex))
        .min()
        .map(|x| x.1)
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

/// Какой юнит купить: ответ на то, что видно у противника, и качество вместо массы.
fn pick_unit(st: &GameState, view: &GameState, p: PlayerId, have: usize) -> UnitKind {
    let has_base = count(st, p, BuildingKind::MilitaryBase) > 0;
    if !has_base {
        return UnitKind::Infantry;
    }
    let pl = &st.players[p as usize];
    let knows = |k: UnitKind| k.def().tech.is_none_or(|t| pl.knows(t));
    let mine = |k: UnitKind| st.units.values().filter(|u| u.owner == p && u.kind == k).count();
    let enemy_armor = view.units.values().filter(|u| u.owner != p && st.at_war(p, u.owner) && u.kind.def().armored && !u.kind.def().naval).count();
    if enemy_armor > mine(UnitKind::AntiTank) && knows(UnitKind::AntiTank) {
        return UnitKind::AntiTank;
    }
    let enemy_planes = view.units.values().filter(|u| u.owner != p && st.at_war(p, u.owner) && u.kind.def().air).count();
    if enemy_planes > mine(UnitKind::AaGun) * 2 && knows(UnitKind::AaGun) {
        return UnitKind::AaGun;
    }
    if pl.doctrine == Some(crate::army::Doctrine::MassMobilization) && have % 3 == 0 && knows(UnitKind::Reservists) {
        return UnitKind::Reservists;
    }
    if knows(UnitKind::RocketArtillery) && have % 7 == 6 && pl.fuel >= 6 {
        return UnitKind::RocketArtillery;
    }
    let fuel = pl.fuel;
    match (st.turn as usize + have) % 5 {
        0 | 3 if knows(UnitKind::Tank) && fuel >= 8 => UnitKind::Tank,
        1 if knows(UnitKind::Artillery) => UnitKind::Artillery,
        2 if knows(UnitKind::Apc) && fuel >= 6 => UnitKind::Apc,
        4 if knows(UnitKind::AntiTank) && mine(UnitKind::AntiTank) * 4 < have => UnitKind::AntiTank,
        _ => UnitKind::Infantry,
    }
}

/// Цель наступления: ближайшая столица (или временная) противника, с которым готовы воевать;
/// у правительства в изгнании — ближайший его отряд.
fn war_target(st: &GameState, view: &GameState, p: PlayerId) -> Option<Hex> {
    let home = st.players[p as usize].city_hall;
    st
        .players
        .iter()
        .filter(|e| !e.defeated && may_attack(st, p, e.id))
        .map(|e| {
            // столица (или временная) противника; правительство в изгнании — ближайший его отряд
            let seat = if st.buildings.values().any(|b| b.owner == e.id && b.kind.is_city()) {
                e.city_hall
            } else {
                view.units.values().filter(|u| u.owner == e.id).map(|u| (st.map.dist(u.hex, home), u.hex)).min().map_or(e.city_hall, |x| x.1)
            };
            (st.map.dist(seat, home), seat)
        })
        .min()
        .map(|x| x.1)
}

fn military(st: &mut GameState, p: PlayerId, ev: &mut Vec<GameEvent>) {
    let home = st.players[p as usize].city_hall;
    let view = perceived(st, p);
    // закупка
    let mine = st.units.values().filter(|u| u.owner == p && !u.kind.def().naval).count();
    let threatened = enemy_near(&view, p, home, 4).is_some();
    let rich = (st.players[p as usize].money / 300) as usize;
    let at_war = st.players.iter().any(|e| e.id != p && !e.defeated && (wronged_by(st, p, e.id) || (st.victory.realistic && st.at_war(p, e.id))));
    let rep = st.economy(p);
    let fed = rep.food_prod - rep.food_need >= 1;
    // в мирное время армия небольшая: войска едят и требуют денег, а большая армия
    // стоит всё дороже — держим содержание по средствам
    let base = 2 + st.age() as usize / 6 + rich;
    let affordable = rep.income - rep.upkeep >= 6;
    let want = if threatened || at_war { (base + 4).min(18) } else if fed && affordable { base.min(10) } else { mine };
    let mut have = mine;
    while have < want {
        let kind = pick_unit(st, &view, p, have);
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
    let ids: Vec<u32> = st.units.values().filter(|u| u.owner == p && !u.kind.def().air && !u.kind.def().naval && u.aboard.is_none()).map(|u| u.id).collect();
    let defenders = 1 + ids.len() / 4;
    // цель наступления — только противник, с которым готовы воевать
    let war_target = war_target(st, &view, p);
    let rally = landing_plan(st, &view, p).map(|x| x.0);
    let sealift = st.units.values().any(|u| u.owner == p && u.kind == UnitKind::Transport);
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
        // у руин столицы нужен свой отряд, чтобы восстановить мэрию
        if let Some(ruins) = st.players[p as usize].old_capital {
            if n == 0 && st.map.dist(u.hex, ruins) > 1 && st.players[p as usize].money > 300 {
                let field = fields.entry(ruins).or_insert_with(|| dist_field(st, ruins));
                let reach = st.reachable(id);
                let best = reach.keys().filter(|h| **h != ruins).filter_map(|h| (0..6).find(|&k| st.slot(*h, k) == Some(Slot::Empty)).map(|k| (field.get(h).copied().unwrap_or(10_000), *h, k))).min();
                if let Some((_, h, k)) = best {
                    exec(st, p, Command::MoveUnit { unit: id, hex: h, slot: k as u8 }, ev);
                }
                continue;
            }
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
        } else if let Some(t) = enemy_near(&view, p, home, 5).filter(|h| view.units.values().any(|e| e.hex == *h && may_attack(st, p, e.owner))) {
            t
        } else if n < defenders {
            home
        } else if let Some(t) = war_target {
            // за морем: к верфи, где ждут десантные корабли
            let field = fields.entry(t).or_insert_with(|| dist_field(st, t));
            // каждый третий из ударной группы — в десант, если есть на чём плыть
            match rally {
                Some(r) if !field.contains_key(&u.hex) || (sealift && n % 3 == 0 && st.map.dist(u.hex, r) < st.map.dist(u.hex, t)) => r,
                _ => t,
            }
        } else {
            // мирное время: держаться у своих городов
            home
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
            if d < here && !(goal == home && st.map.dist(u.hex, home) <= 2) {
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
            // бить только тех, с кем воюем, или незваных гостей у своих городов
            let owner = match st.slot(h, k) {
                Some(Slot::Unit(t)) => st.units[&t].owner,
                Some(Slot::Building(b)) => st.buildings[&b].owner,
                _ => continue,
            };
            let intruder = matches!(st.slot(h, k), Some(Slot::Unit(t)) if st.units[&t].kind.def().atk > 0) && st.in_reach(p, h) && !st.victory.realistic;
            if !may_attack(st, p, owner) && !intruder {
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

