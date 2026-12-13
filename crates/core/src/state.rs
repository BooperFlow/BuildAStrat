//! Состояние партии и применение команд.

use crate::command::{Command, GameEvent};
use crate::defs::{BuildingKind, Infra, Requirement, Terrain, UnitKind};
use crate::hex::Hex;
use crate::map::{Map, Slot};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

pub type PlayerId = u8;

pub const START_MONEY: i64 = 250;
pub const START_FUEL: i64 = 10;
pub const CITY_RADIUS: i32 = 3;
pub const BUILDING_RADIUS: i32 = 1;
pub const MAX_PLAYERS: usize = 4;

pub const PLAYER_COLORS: [[u8; 3]; MAX_PLAYERS] = [[45, 120, 230], [215, 55, 50], [40, 175, 85], [225, 175, 30]];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerSetup {
    pub name: String,
    /// Управляется компьютером.
    pub ai: bool,
}

impl PlayerSetup {
    pub fn human(name: impl Into<String>) -> Self {
        PlayerSetup { name: name.into(), ai: false }
    }
    pub fn ai(name: impl Into<String>) -> Self {
        PlayerSetup { name: name.into(), ai: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MapSize {
    Small,
    Medium,
    Large,
}

impl MapSize {
    pub const ALL: [MapSize; 3] = [MapSize::Small, MapSize::Medium, MapSize::Large];

    pub fn dims(self) -> (i32, i32) {
        match self {
            MapSize::Small => (26, 18),
            MapSize::Medium => (34, 24),
            MapSize::Large => (44, 30),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            MapSize::Small => "Маленькая",
            MapSize::Medium => "Средняя",
            MapSize::Large => "Большая",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GameConfig {
    pub width: i32,
    pub height: i32,
    pub seed: u64,
    pub players: Vec<PlayerSetup>,
    /// Туман войны.
    #[serde(default = "yes")]
    pub fog: bool,
}

fn yes() -> bool {
    true
}

impl GameConfig {
    pub fn new(size: MapSize, seed: u64, players: Vec<PlayerSetup>) -> Self {
        let (width, height) = size.dims();
        GameConfig { width, height, seed, players, fog: true }
    }
}

impl Default for GameConfig {
    fn default() -> Self {
        GameConfig::new(MapSize::Medium, 2026, vec![PlayerSetup::human("Синие"), PlayerSetup::ai("Красные")])
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Player {
    pub id: PlayerId,
    pub name: String,
    pub color: [u8; 3],
    pub money: i64,
    pub fuel: i64,
    pub defeated: bool,
    pub city_hall: Hex,
    #[serde(default)]
    pub ai: bool,
    /// Человек отключился — пока за него ходит компьютер.
    #[serde(default)]
    pub away: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Building {
    pub id: u32,
    pub kind: BuildingKind,
    pub owner: PlayerId,
    pub hex: Hex,
    pub slot: u8,
    pub hp: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Unit {
    pub id: u32,
    pub kind: UnitKind,
    pub owner: PlayerId,
    pub hex: Hex,
    pub slot: u8,
    pub hp: i32,
    #[serde(default)]
    pub moves: i32,
    #[serde(default)]
    pub attacked: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GameState {
    pub map: Map,
    pub players: Vec<Player>,
    pub buildings: BTreeMap<u32, Building>,
    pub units: BTreeMap<u32, Unit>,
    pub next_id: u32,
    pub turn: u32,
    pub current: PlayerId,
    pub winner: Option<PlayerId>,
    /// Растёт при каждом изменении — удобно для кэшей на клиенте.
    #[serde(default)]
    pub version: u64,
    #[serde(default)]
    pub fog: bool,
    /// Разведанные клетки каждого игрока (битовая маска по индексу клетки).
    #[serde(default)]
    pub explored: Vec<Vec<u64>>,
}

type R<T = ()> = Result<T, String>;

/// Ответ проверки атаки на своих без подтверждения.
pub const NEED_CONFIRM: &str = "Это ваш отряд — атака своих требует подтверждения";

/// Прогноз исхода атаки.
#[derive(Clone, Debug, PartialEq)]
pub struct AttackPreview {
    pub damage: i32,
    pub retaliation: i32,
    pub target_hp: i32,
    pub target_max: i32,
    pub attacker_hp: i32,
    pub attacker_max: i32,
    /// Цель будет уничтожена.
    pub kills: bool,
    /// Атакующий погибнет от ответного огня.
    pub dies: bool,
    /// Огонь по своим.
    pub friendly: bool,
    pub target_name: String,
}

fn damage(atk: i32, def: i32, hp: i32, max_hp: i32) -> i32 {
    let base = (atk * 2 - def).max(1);
    (base * (hp + max_hp) / (2 * max_hp)).max(1)
}

impl GameState {
    pub fn new(cfg: &GameConfig) -> Self {
        let n = cfg.players.len().clamp(1, MAX_PLAYERS);
        let (map, starts) = Map::generate(cfg.width, cfg.height, cfg.seed, n);
        let mut st = GameState {
            map,
            players: Vec::new(),
            buildings: BTreeMap::new(),
            units: BTreeMap::new(),
            next_id: 1,
            turn: 1,
            current: 0,
            winner: None,
            version: 0,
            fog: cfg.fog,
            explored: Vec::new(),
        };
        for (i, setup) in cfg.players.iter().take(n).enumerate() {
            let p = i as PlayerId;
            let hex = starts[i];
            st.players.push(Player {
                id: p,
                name: setup.name.clone(),
                color: PLAYER_COLORS[i],
                money: START_MONEY,
                fuel: START_FUEL,
                defeated: false,
                city_hall: hex,
                ai: setup.ai,
                away: false,
            });
            let id = st.alloc_id();
            st.buildings.insert(id, Building { id, kind: BuildingKind::CityHall, owner: p, hex, slot: 0, hp: BuildingKind::CityHall.def().hp });
            let t = st.map.get_mut(hex).expect("start on map");
            t.slots = [Slot::Building(id); 6];
            t.infra |= Infra::Road.bit();
            for d in [0usize, 3] {
                st.spawn_unit(UnitKind::Infantry, p, hex.neighbor(d), ((d + 3) % 6) as u8, true);
            }
        }
        st.recompute_territory();
        st.update_explored();
        st
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn spawn_unit(&mut self, kind: UnitKind, owner: PlayerId, hex: Hex, slot: u8, ready: bool) -> u32 {
        let id = self.alloc_id();
        let d = kind.def();
        self.units.insert(id, Unit { id, kind, owner, hex, slot, hp: d.hp, moves: if ready { d.moves } else { 0 }, attacked: !ready });
        self.map.get_mut(hex).expect("hex").slots[slot as usize] = Slot::Unit(id);
        id
    }

    // ---------- запросы ----------

    pub fn slot(&self, hex: Hex, slot: usize) -> Option<Slot> {
        self.map.get(hex).and_then(|t| t.slots.get(slot).copied())
    }

    pub fn building_at(&self, hex: Hex, slot: usize) -> Option<&Building> {
        match self.slot(hex, slot)? {
            Slot::Building(id) => self.buildings.get(&id),
            _ => None,
        }
    }

    pub fn unit_at(&self, hex: Hex, slot: usize) -> Option<&Unit> {
        match self.slot(hex, slot)? {
            Slot::Unit(id) => self.units.get(&id),
            _ => None,
        }
    }

    pub fn has_enemy_unit(&self, hex: Hex, player: PlayerId) -> bool {
        self.map.get(hex).is_some_and(|t| {
            t.slots.iter().any(|s| matches!(s, Slot::Unit(id) if self.units.get(id).is_some_and(|u| u.owner != player)))
        })
    }

    fn has_enemy_city_hall(&self, hex: Hex, player: PlayerId) -> bool {
        self.building_at(hex, 0).is_some_and(|b| b.kind == BuildingKind::CityHall && b.owner != player)
    }

    pub fn is_turn_of(&self, player: PlayerId) -> bool {
        self.winner.is_none() && self.current == player
    }

    /// Клетки, куда юнит дойдёт в этот ход, и стоимость пути (Дейкстра).
    pub fn reachable(&self, unit_id: u32) -> HashMap<Hex, i32> {
        let mut out = HashMap::new();
        let Some(u) = self.units.get(&unit_id) else { return out };
        let mut heap = BinaryHeap::new();
        out.insert(u.hex, 0);
        heap.push(Reverse((0, u.hex)));
        while let Some(Reverse((cost, h))) = heap.pop() {
            if out.get(&h).is_some_and(|&c| c < cost) {
                continue;
            }
            let road_here = self.map.get(h).is_some_and(|t| t.has(Infra::Road));
            for n in h.neighbors() {
                let Some(t) = self.map.get(n) else { continue };
                let Some(tc) = t.terrain.move_cost() else { continue };
                if self.has_enemy_unit(n, u.owner) || self.has_enemy_city_hall(n, u.owner) {
                    continue;
                }
                let step = if road_here && t.has(Infra::Road) { 1 } else { tc };
                let nc = cost + step;
                if nc <= u.moves && out.get(&n).is_none_or(|&c| nc < c) {
                    out.insert(n, nc);
                    heap.push(Reverse((nc, n)));
                }
            }
        }
        out
    }

    // ---------- проверки (используются и UI для подсказок) ----------

    pub fn check_build(&self, player: PlayerId, kind: BuildingKind, hex: Hex, slot: usize) -> R {
        let d = kind.def();
        if kind == BuildingKind::CityHall {
            return Err("Мэрию построить нельзя".into());
        }
        let t = self.map.get(hex).ok_or("За пределами карты")?;
        if !t.terrain.buildable() {
            return Err(format!("Нельзя строить: {}", t.terrain.name()));
        }
        if t.owner != Some(player) {
            return Err("Вне вашей территории".into());
        }
        if slot >= 6 || t.slots[slot] != Slot::Empty {
            return Err("Клетка занята".into());
        }
        match d.req {
            Requirement::NearWater if !self.map.near_water(hex) => return Err("Нужен водоём рядом".into()),
            Requirement::OnOil if !t.oil => return Err("Нужно месторождение нефти".into()),
            _ => {}
        }
        if self.players[player as usize].money < d.cost {
            return Err("Недостаточно денег".into());
        }
        Ok(())
    }

    pub fn check_infra(&self, player: PlayerId, kind: Infra, hex: Hex) -> R {
        let t = self.map.get(hex).ok_or("За пределами карты")?;
        if !t.terrain.buildable() {
            return Err(format!("Нельзя прокладывать: {}", t.terrain.name()));
        }
        if t.owner != Some(player) {
            return Err("Вне вашей территории".into());
        }
        if t.has(kind) {
            return Err(format!("{} уже есть", kind.name()));
        }
        if self.players[player as usize].money < kind.cost() {
            return Err("Недостаточно денег".into());
        }
        Ok(())
    }

    pub fn check_buy_unit(&self, player: PlayerId, kind: UnitKind, hex: Hex, slot: usize) -> R {
        let d = kind.def();
        let t = self.map.get(hex).ok_or("За пределами карты")?;
        if t.terrain.move_cost().is_none() {
            return Err(format!("Непроходимо: {}", t.terrain.name()));
        }
        if slot >= 6 || t.slots[slot] != Slot::Empty {
            return Err("Клетка занята".into());
        }
        if self.has_enemy_unit(hex, player) {
            return Err("В клетке враг".into());
        }
        let near_spawner = self.buildings.values().any(|b| {
            b.owner == player
                && b.hex.distance(hex) <= 1
                && (b.kind == BuildingKind::MilitaryBase || (!d.needs_base && b.kind == BuildingKind::CityHall))
        });
        if !near_spawner {
            return Err(if d.needs_base { "Только рядом с военной базой" } else { "Только рядом с мэрией или базой" }.into());
        }
        if self.players[player as usize].money < d.cost {
            return Err("Недостаточно денег".into());
        }
        Ok(())
    }

    pub fn check_move(&self, player: PlayerId, unit_id: u32, hex: Hex, slot: usize) -> R<i32> {
        let u = self.units.get(&unit_id).ok_or("Нет такого юнита")?;
        if u.owner != player {
            return Err("Это не ваш юнит".into());
        }
        let t = self.map.get(hex).ok_or("За пределами карты")?;
        if slot >= 6 || t.slots[slot] != Slot::Empty {
            return Err("Клетка занята".into());
        }
        if hex == u.hex {
            return Ok(0);
        }
        let cost = *self.reachable(unit_id).get(&hex).ok_or("Слишком далеко")?;
        if u.kind.def().uses_fuel && self.players[player as usize].fuel < 1 {
            return Err("Нет топлива".into());
        }
        Ok(cost)
    }

    /// Прогноз боя без изменения состояния (его же использует сама атака).
    pub fn preview_attack(&self, unit_id: u32, hex: Hex, slot: usize) -> Option<AttackPreview> {
        let u = self.units.get(&unit_id)?;
        let ud = u.kind.def();
        let dist = u.hex.distance(hex);
        let bonus = |h: Hex| self.map.get(h).map_or(0, |t| t.terrain.defense_bonus());
        match self.slot(hex, slot)? {
            Slot::Unit(tid) if tid != unit_id => {
                let t = &self.units[&tid];
                let td = t.kind.def();
                let dmg = damage(ud.atk, td.def + bonus(hex), u.hp, ud.hp);
                let left = t.hp - dmg;
                let ret = if left > 0 && td.range >= dist { (damage(td.atk, ud.def + bonus(u.hex), left, td.hp) + 1) / 2 } else { 0 };
                Some(AttackPreview {
                    damage: dmg,
                    retaliation: ret,
                    target_hp: left.max(0),
                    target_max: td.hp,
                    attacker_hp: (u.hp - ret).max(0),
                    attacker_max: ud.hp,
                    kills: left <= 0,
                    dies: u.hp - ret <= 0,
                    friendly: t.owner == u.owner,
                    target_name: td.name.to_string(),
                })
            }
            Slot::Building(bid) => {
                let b = &self.buildings[&bid];
                let bd = b.kind.def();
                let dmg = damage(ud.atk, bd.defense, u.hp, ud.hp);
                Some(AttackPreview {
                    damage: dmg,
                    retaliation: 0,
                    target_hp: (b.hp - dmg).max(0),
                    target_max: bd.hp,
                    attacker_hp: u.hp,
                    attacker_max: ud.hp,
                    kills: b.hp - dmg <= 0,
                    dies: false,
                    friendly: b.owner == u.owner,
                    target_name: format!("«{}»", bd.name),
                })
            }
            _ => None,
        }
    }

    /// `force` — игрок подтвердил огонь по своим.
    pub fn check_attack(&self, player: PlayerId, unit_id: u32, hex: Hex, slot: usize, force: bool) -> R {
        let u = self.units.get(&unit_id).ok_or("Нет такого юнита")?;
        if u.owner != player {
            return Err("Это не ваш юнит".into());
        }
        if u.attacked || u.moves <= 0 {
            return Err("Юнит уже действовал".into());
        }
        let (friendly, city_hall) = match self.slot(hex, slot).ok_or("За пределами карты")? {
            Slot::Unit(id) if id == unit_id => return Err("Нельзя атаковать самого себя".into()),
            Slot::Unit(id) => (self.units[&id].owner == player, false),
            Slot::Building(id) => (self.buildings[&id].owner == player, self.buildings[&id].kind == BuildingKind::CityHall),
            Slot::Empty => return Err("Нет цели".into()),
        };
        if friendly && city_hall {
            return Err("Нельзя атаковать свою мэрию".into());
        }
        if u.hex.distance(hex) > u.kind.def().range {
            return Err("Цель вне досягаемости".into());
        }
        if self.fog && !self.map.index(hex).is_some_and(|i| self.visible_set(player)[i]) {
            return Err("Цель не видна".into());
        }
        if friendly && !force {
            return Err(NEED_CONFIRM.into());
        }
        Ok(())
    }

    // ---------- применение команд ----------

    pub fn apply(&mut self, player: PlayerId, cmd: &Command) -> R<Vec<GameEvent>> {
        if self.winner.is_some() {
            return Err("Игра окончена".into());
        }
        if player != self.current {
            return Err("Сейчас не ваш ход".into());
        }
        let ev = match *cmd {
            Command::PlaceBuilding { kind, hex, slot } => {
                self.check_build(player, kind, hex, slot as usize)?;
                self.players[player as usize].money -= kind.def().cost;
                let id = self.alloc_id();
                self.buildings.insert(id, Building { id, kind, owner: player, hex, slot, hp: kind.def().hp });
                self.map.get_mut(hex).unwrap().slots[slot as usize] = Slot::Building(id);
                self.recompute_territory();
                vec![GameEvent::Built { player, kind, hex }]
            }
            Command::PlaceInfra { kind, hex } => {
                self.check_infra(player, kind, hex)?;
                self.players[player as usize].money -= kind.cost();
                self.map.get_mut(hex).unwrap().infra |= kind.bit();
                vec![]
            }
            Command::ClearInfra { hex } => {
                let city = self.players[player as usize].city_hall == hex;
                let t = self.map.get_mut(hex).ok_or("За пределами карты")?;
                if t.owner != Some(player) {
                    return Err("Вне вашей территории".into());
                }
                t.infra = if city { Infra::Road.bit() } else { 0 };
                vec![]
            }
            Command::Demolish { hex, slot } => {
                let b = self.building_at(hex, slot as usize).ok_or("Здесь нет здания")?;
                if b.owner != player {
                    return Err("Это не ваше здание".into());
                }
                if b.kind == BuildingKind::CityHall {
                    return Err("Мэрию снести нельзя".into());
                }
                let (id, refund) = (b.id, b.kind.def().cost / 4);
                self.remove_building(id);
                self.players[player as usize].money += refund;
                self.recompute_territory();
                vec![]
            }
            Command::BuyUnit { kind, hex, slot } => {
                self.check_buy_unit(player, kind, hex, slot as usize)?;
                self.players[player as usize].money -= kind.def().cost;
                self.spawn_unit(kind, player, hex, slot, false);
                vec![GameEvent::UnitBought { player, kind, hex }]
            }
            Command::MoveUnit { unit, hex, slot } => {
                let cost = self.check_move(player, unit, hex, slot as usize)?;
                let u = self.units.get_mut(&unit).unwrap();
                let (from, from_slot) = (u.hex, u.slot);
                if from != hex {
                    u.moves -= cost;
                    if u.kind.def().uses_fuel {
                        self.players[player as usize].fuel -= 1;
                    }
                }
                u.hex = hex;
                u.slot = slot;
                self.map.get_mut(from).unwrap().slots[from_slot as usize] = Slot::Empty;
                self.map.get_mut(hex).unwrap().slots[slot as usize] = Slot::Unit(unit);
                vec![]
            }
            Command::Attack { unit, hex, slot, force } => {
                self.check_attack(player, unit, hex, slot as usize, force)?;
                self.attack(unit, hex, slot as usize)
            }
            Command::EndTurn => self.end_turn(),
        };
        self.update_explored();
        self.version += 1;
        Ok(ev)
    }

    fn attack(&mut self, uid: u32, hex: Hex, slot: usize) -> Vec<GameEvent> {
        let Some(pv) = self.preview_attack(uid, hex, slot) else { return Vec::new() };
        let u = self.units[&uid].clone();
        let mut ev = vec![GameEvent::Attack {
            attacker: u.owner,
            unit: u.kind,
            target: pv.target_name.clone(),
            damage: pv.damage,
            retaliation: pv.retaliation,
            hex,
            from: u.hex,
            friendly: pv.friendly,
        }];
        {
            let a = self.units.get_mut(&uid).unwrap();
            a.attacked = true;
            a.moves = 0;
        }
        match self.slot(hex, slot).unwrap() {
            Slot::Unit(tid) => {
                let t = self.units[&tid].clone();
                if pv.kills {
                    self.remove_unit(tid);
                    ev.push(GameEvent::UnitDestroyed { owner: t.owner, kind: t.kind, hex });
                } else {
                    self.units.get_mut(&tid).unwrap().hp = pv.target_hp;
                }
                if pv.retaliation > 0 {
                    if pv.dies {
                        self.remove_unit(uid);
                        ev.push(GameEvent::UnitDestroyed { owner: u.owner, kind: u.kind, hex: u.hex });
                    } else {
                        self.units.get_mut(&uid).unwrap().hp = pv.attacker_hp;
                    }
                }
            }
            Slot::Building(bid) => {
                let b = self.buildings[&bid].clone();
                if pv.kills {
                    self.remove_building(bid);
                    ev.push(GameEvent::BuildingDestroyed { owner: b.owner, kind: b.kind, hex });
                    if b.kind == BuildingKind::CityHall {
                        ev.extend(self.defeat(b.owner));
                    }
                    self.recompute_territory();
                } else {
                    self.buildings.get_mut(&bid).unwrap().hp = pv.target_hp;
                }
            }
            Slot::Empty => {}
        }
        ev
    }

    fn defeat(&mut self, p: PlayerId) -> Vec<GameEvent> {
        let bs: Vec<u32> = self.buildings.values().filter(|b| b.owner == p).map(|b| b.id).collect();
        bs.into_iter().for_each(|id| self.remove_building(id));
        let us: Vec<u32> = self.units.values().filter(|u| u.owner == p).map(|u| u.id).collect();
        us.into_iter().for_each(|id| self.remove_unit(id));
        self.players[p as usize].defeated = true;
        let mut ev = vec![GameEvent::PlayerDefeated { player: p }];
        let alive: Vec<_> = self.players.iter().filter(|p| !p.defeated).map(|p| p.id).collect();
        if alive.len() == 1 {
            self.winner = Some(alive[0]);
            ev.push(GameEvent::Victory { player: alive[0] });
        }
        ev
    }

    fn remove_unit(&mut self, id: u32) {
        if let Some(u) = self.units.remove(&id) {
            if let Some(t) = self.map.get_mut(u.hex) {
                t.slots[u.slot as usize] = Slot::Empty;
            }
        }
    }

    fn remove_building(&mut self, id: u32) {
        if let Some(b) = self.buildings.remove(&id) {
            if let Some(t) = self.map.get_mut(b.hex) {
                for s in t.slots.iter_mut() {
                    if *s == Slot::Building(id) {
                        *s = Slot::Empty;
                    }
                }
            }
        }
    }

    fn end_turn(&mut self) -> Vec<GameEvent> {
        let p = self.current;
        let rep = self.economy(p);
        let pl = &mut self.players[p as usize];
        pl.money += rep.money_delta();
        pl.fuel = (pl.fuel + rep.fuel_delta()).max(0);
        let mut ev = vec![GameEvent::TurnEnded { player: p, money: rep.money_delta(), fuel: rep.fuel_delta() }];

        let n = self.players.len();
        let mut idx = p as usize;
        loop {
            idx = (idx + 1) % n;
            if idx == 0 {
                self.turn += 1;
            }
            if !self.players[idx].defeated {
                break;
            }
        }
        self.current = idx as PlayerId;
        self.start_turn(self.current);
        ev.push(GameEvent::TurnStarted { player: self.current, turn: self.turn });
        ev
    }

    fn start_turn(&mut self, p: PlayerId) {
        let owners: HashMap<Hex, Option<u8>> = self.units.values().filter(|u| u.owner == p).map(|u| (u.hex, self.map.get(u.hex).and_then(|t| t.owner))).collect();
        for u in self.units.values_mut().filter(|u| u.owner == p) {
            let d = u.kind.def();
            let heal = if owners.get(&u.hex).copied().flatten() == Some(p) { 2 } else { 1 };
            u.hp = (u.hp + heal).min(d.hp);
            u.moves = d.moves;
            u.attacked = false;
        }
    }

    pub fn recompute_territory(&mut self) {
        for t in self.map.tiles.iter_mut() {
            t.owner = None;
        }
        let mut claims: Vec<(Hex, i32, PlayerId)> = Vec::new();
        for b in self.buildings.values().filter(|b| b.kind == BuildingKind::CityHall) {
            claims.push((b.hex, CITY_RADIUS, b.owner));
        }
        for b in self.buildings.values().filter(|b| b.kind != BuildingKind::CityHall) {
            claims.push((b.hex, BUILDING_RADIUS, b.owner));
        }
        for (hex, r, owner) in claims {
            for h in hex.range(r) {
                if let Some(t) = self.map.get_mut(h) {
                    if t.owner.is_none() {
                        t.owner = Some(owner);
                    }
                }
            }
        }
    }

    /// Сыграть ходы всех компьютерных игроков подряд (не больше одного круга).
    pub fn run_ai(&mut self) -> Vec<GameEvent> {
        let mut ev = Vec::new();
        for _ in 0..self.players.len() {
            let p = self.current;
            let pl = &self.players[p as usize];
            if self.winner.is_some() || !(pl.ai || pl.away) {
                break;
            }
            ev.extend(crate::ai::take_turn(self, p));
        }
        ev
    }

    pub fn human_count(&self) -> usize {
        self.players.iter().filter(|p| !p.ai && !p.defeated).count()
    }

    // ---------- туман войны ----------

    /// Что игрок видит прямо сейчас (по индексу клетки).
    pub fn visible_set(&self, p: PlayerId) -> Vec<bool> {
        let n = self.map.tiles.len();
        if !self.fog {
            return vec![true; n];
        }
        let mut v = vec![false; n];
        for (i, t) in self.map.tiles.iter().enumerate() {
            if t.owner == Some(p) {
                v[i] = true;
            }
        }
        let mut mark = |h: Hex, r: i32| {
            for x in h.range(r) {
                if let Some(i) = self.map.index(x) {
                    v[i] = true;
                }
            }
        };
        for b in self.buildings.values().filter(|b| b.owner == p) {
            mark(b.hex, if b.kind == BuildingKind::CityHall { CITY_RADIUS + 1 } else { 2 });
        }
        for u in self.units.values().filter(|u| u.owner == p) {
            mark(u.hex, u.kind.def().sight);
        }
        v
    }

    pub fn is_explored(&self, p: PlayerId, idx: usize) -> bool {
        !self.fog || self.explored.get(p as usize).and_then(|e| e.get(idx / 64)).is_some_and(|w| w >> (idx % 64) & 1 == 1)
    }

    fn update_explored(&mut self) {
        if !self.fog {
            return;
        }
        let words = self.map.tiles.len().div_ceil(64);
        self.explored.resize(self.players.len(), vec![0; words]);
        for p in 0..self.players.len() {
            if self.players[p].defeated {
                continue;
            }
            let vis = self.visible_set(p as PlayerId);
            let e = &mut self.explored[p];
            e.resize(words, 0);
            for (i, &on) in vis.iter().enumerate() {
                if on {
                    e[i / 64] |= 1 << (i % 64);
                }
            }
        }
    }

    /// Копия состояния глазами игрока: без невидимых вражеских юнитов,
    /// неразведанных вражеских зданий и чужих запасов. Её сервер и отправляет.
    pub fn view_for(&self, p: PlayerId) -> GameState {
        let mut v = self.clone();
        if !self.fog {
            return v;
        }
        let vis = self.visible_set(p);
        let hidden_units: Vec<u32> = self.units.values().filter(|u| u.owner != p && !self.map.index(u.hex).is_some_and(|i| vis[i])).map(|u| u.id).collect();
        for id in hidden_units {
            v.remove_unit(id);
        }
        let hidden_b: Vec<u32> = self
            .buildings
            .values()
            .filter(|b| b.owner != p && !self.map.index(b.hex).is_some_and(|i| self.is_explored(p, i)))
            .map(|b| b.id)
            .collect();
        for id in hidden_b {
            v.remove_building(id);
        }
        for (i, pl) in v.players.iter_mut().enumerate() {
            if i != p as usize {
                pl.money = 0;
                pl.fuel = 0;
            }
        }
        for (i, e) in v.explored.iter_mut().enumerate() {
            if i != p as usize {
                e.clear();
            }
        }
        v
    }

    // ---------- совместимость сохранений ----------

    /// Привести загруженный мир в порядок для текущей версии правил:
    /// починить связи слотов, пересчитать территорию и разведку, подогнать
    /// характеристики под текущий баланс. Безопасно вызывать на любом мире.
    pub fn normalize(&mut self) {
        // ссылки из слотов на несуществующие объекты — убрать
        for t in self.map.tiles.iter_mut() {
            for s in t.slots.iter_mut() {
                let dead = match *s {
                    Slot::Building(id) => !self.buildings.contains_key(&id),
                    Slot::Unit(id) => !self.units.contains_key(&id),
                    Slot::Empty => false,
                };
                if dead {
                    *s = Slot::Empty;
                }
            }
        }
        // объекты вне карты или без своего слота — убрать
        let n_players = self.players.len() as u8;
        let mut lost_units = Vec::new();
        for u in self.units.values() {
            let ok = u.owner < n_players && (u.slot as usize) < 6 && self.map.get(u.hex).is_some_and(|t| t.slots[u.slot as usize] == Slot::Unit(u.id));
            if !ok {
                lost_units.push(u.id);
            }
        }
        for id in lost_units {
            self.remove_unit(id);
        }
        let mut lost_b = Vec::new();
        for b in self.buildings.values() {
            let ok = b.owner < n_players && self.map.get(b.hex).is_some_and(|t| t.slots.contains(&Slot::Building(b.id)));
            if !ok {
                lost_b.push(b.id);
            }
        }
        for id in lost_b {
            self.remove_building(id);
        }
        // баланс мог измениться — подогнать под текущие значения
        for u in self.units.values_mut() {
            let d = u.kind.def();
            u.hp = u.hp.clamp(1, d.hp);
            u.moves = u.moves.clamp(0, d.moves);
        }
        for b in self.buildings.values_mut() {
            b.hp = b.hp.clamp(1, b.kind.def().hp);
        }
        let max_id = self.buildings.keys().chain(self.units.keys()).copied().max().unwrap_or(0);
        self.next_id = self.next_id.max(max_id + 1);
        // игрок без мэрии — выбыл
        for p in 0..self.players.len() {
            let has_ch = self.buildings.values().any(|b| b.owner as usize == p && b.kind == BuildingKind::CityHall);
            if !has_ch {
                self.players[p].defeated = true;
            }
        }
        if (self.current as usize) >= self.players.len() || self.players[self.current as usize].defeated {
            if let Some(p) = self.players.iter().position(|p| !p.defeated) {
                self.current = p as PlayerId;
            }
        }
        let alive: Vec<_> = self.players.iter().filter(|p| !p.defeated).map(|p| p.id).collect();
        if alive.len() == 1 && self.players.len() > 1 {
            self.winner = Some(alive[0]);
        }
        self.recompute_territory();
        // разведка: размеры могли устареть; у старых миров её нет — откроем видимое
        let words = self.map.tiles.len().div_ceil(64);
        self.explored.resize(self.players.len(), vec![0; words]);
        for e in self.explored.iter_mut() {
            e.resize(words, 0);
        }
        self.update_explored();
        self.version += 1;
    }

    pub fn terrain(&self, hex: Hex) -> Option<Terrain> {
        self.map.get(hex).map(|t| t.terrain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_game_is_deterministic_and_serializable() {
        let cfg = GameConfig::default();
        let a = serde_json::to_string(&GameState::new(&cfg)).unwrap();
        let b = serde_json::to_string(&GameState::new(&cfg)).unwrap();
        assert_eq!(a, b);
        let back: GameState = serde_json::from_str(&a).unwrap();
        assert_eq!(back.players.len(), 2);
    }

    #[test]
    fn turn_rotation_and_income() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        let money = st.players[0].money;
        assert!(st.apply(1, &Command::EndTurn).is_err());
        st.apply(0, &Command::EndTurn).unwrap();
        assert_eq!(st.current, 1);
        assert!(st.players[0].money > money - 10);
        st.apply(1, &Command::EndTurn).unwrap();
        assert_eq!((st.current, st.turn), (0, 2));
    }

    #[test]
    fn ai_plays_and_returns_turn() {
        let mut st = GameState::new(&GameConfig::default());
        for _ in 0..30 {
            st.apply(0, &Command::EndTurn).unwrap();
            st.run_ai();
            if st.winner.is_some() {
                break;
            }
            assert_eq!(st.current, 0);
        }
        assert!(st.buildings.values().filter(|b| b.owner == 1).count() > 3, "ИИ должен строиться");
        assert!(st.units.values().filter(|u| u.owner == 1).count() >= 2, "ИИ должен покупать войска");
        let rep = st.economy(1);
        assert!(rep.status.values().filter(|s| s.active).count() >= 3, "{:?}", rep.status);
    }

    #[test]
    fn ai_vs_ai_finishes() {
        let cfg = GameConfig { players: vec![PlayerSetup::ai("a"), PlayerSetup::ai("b")], ..GameConfig::new(MapSize::Small, 7, vec![]) };
        let mut st = GameState::new(&cfg);
        for _ in 0..120 {
            st.run_ai();
            if st.winner.is_some() {
                break;
            }
        }
        // главное — ИИ не ломает правила и не зависает
        assert!(st.turn > 1);
    }

    #[test]
    fn fog_hides_enemies() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        let enemy_ch = st.players[1].city_hall;
        let i = st.map.index(enemy_ch).unwrap();
        assert!(!st.visible_set(0)[i] && !st.is_explored(0, i));
        let v = st.view_for(0);
        assert!(v.units.values().all(|u| u.owner == 0));
        assert!(v.buildings.values().all(|b| b.owner == 0));
        assert_eq!(v.players[1].money, 0);
        st.fog = false;
        assert!(st.visible_set(0)[i]);
    }

    #[test]
    fn away_player_is_played_by_ai() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        st.players[1].away = true;
        st.apply(0, &Command::EndTurn).unwrap();
        st.run_ai();
        assert_eq!((st.current, st.turn), (0, 2));
    }

    #[test]
    fn friendly_fire_needs_confirmation_and_preview_is_exact() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        let ids: Vec<u32> = st.units.values().filter(|u| u.owner == 0).map(|u| u.id).collect();
        let (a, b) = (ids[0], ids[1]);
        // поставить второго юнита рядом с первым
        let (bh, bs) = (st.units[&b].hex, st.units[&b].slot as usize);
        let target = st.units[&a].hex;
        let free = (0..6).find(|&k| st.map.get(target).unwrap().slots[k] == Slot::Empty).unwrap();
        st.map.get_mut(bh).unwrap().slots[bs] = Slot::Empty;
        st.map.get_mut(target).unwrap().slots[free] = Slot::Unit(b);
        let u = st.units.get_mut(&b).unwrap();
        u.hex = target;
        u.slot = free as u8;
        let a_slot = st.units[&a].slot;

        let no = Command::Attack { unit: b, hex: target, slot: a_slot, force: false };
        assert_eq!(st.apply(0, &no).unwrap_err(), NEED_CONFIRM);
        let pv = st.preview_attack(b, target, a_slot as usize).unwrap();
        assert!(pv.friendly);
        let ev = st.apply(0, &Command::Attack { unit: b, hex: target, slot: a_slot, force: true }).unwrap();
        assert!(matches!(ev[0], GameEvent::Attack { friendly: true, .. }));
        assert_eq!(st.units.get(&a).map_or(0, |u| u.hp), pv.target_hp);
        assert_eq!(st.units.get(&b).map_or(0, |u| u.hp), pv.attacker_hp);

        // свою мэрию — нельзя даже с подтверждением
        let ch = st.players[0].city_hall;
        if let Some(u) = st.units.values().find(|u| u.owner == 0 && u.hex.distance(ch) <= 1 && !u.attacked) {
            assert!(st.check_attack(0, u.id, ch, 0, true).is_err());
        }
    }

    #[test]
    fn build_and_move() {
        let mut st = GameState::new(&GameConfig::default());
        let ch = st.players[0].city_hall;
        let h = ch.neighbor(1);
        st.apply(0, &Command::PlaceBuilding { kind: BuildingKind::Housing, hex: h, slot: 0 }).unwrap();
        assert!(st.apply(0, &Command::PlaceBuilding { kind: BuildingKind::Housing, hex: h, slot: 0 }).is_err());
        let uid = *st.units.keys().next().unwrap();
        let u = st.units[&uid].clone();
        let target = u.hex.neighbor(0);
        if st.check_move(0, uid, target, 0).is_ok() {
            st.apply(0, &Command::MoveUnit { unit: uid, hex: target, slot: 0 }).unwrap();
            assert_eq!(st.units[&uid].hex, target);
        }
    }
}
