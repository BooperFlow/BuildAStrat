//! Армия: модели и модернизация, удорожание первых машин новой модели,
//! дивизии (до 6 отрядов в клетке ходят вместе со скоростью самого
//! медленного), отступление вместо гибели, сапёры и мины, диверсанты,
//! военные доктрины.

use crate::command::GameEvent;
use crate::defs::{BuildingKind, Infra, Material, UnitKind};
use crate::hex::Hex;
use crate::map::Slot;
use crate::state::*;
use crate::tech::Tech;
use serde::{Deserialize, Serialize};

type R<T = ()> = Result<T, String>;

/// Военная доктрина: выбирается один раз.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Doctrine {
    /// Танки и БТР: +1 к атаке и +1 к ходу.
    Blitzkrieg,
    /// Окопы до +3, ДОТ +4.
    DeepDefense,
    /// Самолёты дешевле на 20%, сбивать их труднее.
    AirPower,
    /// Пехота и резервисты дешевле на 30%.
    MassMobilization,
}

impl Doctrine {
    pub const ALL: [Doctrine; 4] = [Doctrine::Blitzkrieg, Doctrine::DeepDefense, Doctrine::AirPower, Doctrine::MassMobilization];

    pub fn name(self) -> &'static str {
        match self {
            Doctrine::Blitzkrieg => "Блицкриг",
            Doctrine::DeepDefense => "Глубокая оборона",
            Doctrine::AirPower => "Господство в воздухе",
            Doctrine::MassMobilization => "Массовая мобилизация",
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            Doctrine::Blitzkrieg => "Танки и БТР: +1 к атаке, +1 к ходу.",
            Doctrine::DeepDefense => "Окопы до +3 к защите, ДОТ даёт +4.",
            Doctrine::AirPower => "Самолёты на 20% дешевле, их труднее сбить.",
            Doctrine::MassMobilization => "Пехота и резервисты на 30% дешевле.",
        }
    }
}

/// Технология, дающая новое поколение вида войск.
fn gen_techs(k: UnitKind) -> &'static [Tech] {
    use UnitKind::*;
    match k {
        Infantry | Reservists | AntiTank | Sapper | Saboteur | AaGun => &[Tech::InfantryWeapons],
        Tank | Apc => &[Tech::ModernArmor],
        Fighter | Bomber | GroundAttack | ReconPlane => &[Tech::JetAviation],
        Destroyer | Cruiser | Battleship | Submarine | PatrolBoat => &[Tech::NavalMissiles],
        _ => &[],
    }
}

impl GameState {
    /// Текущее поколение вида войск у державы.
    pub fn unit_gen(&self, p: PlayerId, k: UnitKind) -> u8 {
        gen_techs(k).iter().filter(|t| self.players[p as usize].knows(**t)).count() as u8
    }

    /// Цена юнита с учётом доктрины и освоения новой модели (первые 3 хода — на 50% дороже).
    pub fn unit_cost(&self, p: PlayerId, k: UnitKind) -> i64 {
        let pl = &self.players[p as usize];
        let d = k.def();
        let mut c = d.cost;
        match pl.doctrine {
            Some(Doctrine::MassMobilization) if matches!(k, UnitKind::Infantry | UnitKind::Reservists) => c = c * 7 / 10,
            Some(Doctrine::AirPower) if d.air => c = c * 4 / 5,
            _ => {}
        }
        if let Some(t) = d.tech {
            if pl.learned.get(&t).is_some_and(|&when| self.turn < when + 3) {
                c = c * 3 / 2;
            }
        }
        c
    }

    /// Прибавка к атаке и защите от поколения и доктрины.
    pub fn unit_bonus(&self, u: &Unit) -> (i32, i32) {
        let g = u.model as i32;
        let mut atk = 2 * g;
        let def = g;
        if self.players.get(u.owner as usize).is_some_and(|p| p.doctrine == Some(Doctrine::Blitzkrieg)) && u.kind.def().armored && !u.kind.def().naval {
            atk += 1;
        }
        (atk, def)
    }

    // ---------- модернизация ----------

    pub fn check_modernize(&self, p: PlayerId, unit: u32) -> R<i64> {
        let u = self.units.get(&unit).ok_or("Нет такого юнита")?;
        if u.owner != p {
            return Err("Это не ваш юнит".into());
        }
        let g = self.unit_gen(p, u.kind);
        if u.model >= g {
            return Err("Модель уже новейшая".into());
        }
        if !self.is_supplied(unit) && !u.kind.def().air {
            return Err("Перевооружение — только на базе или опорном пункте".into());
        }
        let d = u.kind.def();
        let cost = (d.equipment + d.steel).max(2);
        let pl = &self.players[p as usize];
        let have = if d.naval { pl.stock.steel } else { pl.stock.equipment };
        if have < cost {
            return Err(format!("Нужно {cost} {}", if d.naval { "стали" } else { "снаряжения" }));
        }
        Ok(cost)
    }

    pub(crate) fn modernize(&mut self, p: PlayerId, unit: u32) -> R<Vec<GameEvent>> {
        let cost = self.check_modernize(p, unit)?;
        let naval = self.units[&unit].kind.def().naval;
        self.players[p as usize].stock.add(if naval { Material::Steel } else { Material::Equipment }, -cost);
        let g = self.unit_gen(p, self.units[&unit].kind);
        let u = self.units.get_mut(&unit).unwrap();
        u.model = g;
        u.moves = 0;
        u.attacked = true;
        Ok(vec![])
    }

    // ---------- дивизии ----------

    /// Свести свои отряды в клетке в дивизию (до 6).
    pub(crate) fn form_division(&mut self, p: PlayerId, hex: Hex) -> R<Vec<GameEvent>> {
        let ids: Vec<u32> = self.map.get(hex).ok_or("За пределами карты")?.slots.iter().filter_map(|s| if let Slot::Unit(id) = s { Some(*id) } else { None }).filter(|id| self.units[id].owner == p && !self.units[id].kind.def().naval).collect();
        if ids.len() < 2 {
            return Err("В дивизию нужно хотя бы 2 своих отряда в одной клетке".into());
        }
        let div = ids[0];
        for id in ids {
            self.units.get_mut(&id).unwrap().division = Some(div);
        }
        Ok(vec![])
    }

    pub(crate) fn disband_division(&mut self, p: PlayerId, unit: u32) -> R<Vec<GameEvent>> {
        let d = self.units.get(&unit).filter(|u| u.owner == p).and_then(|u| u.division).ok_or("Юнит не в дивизии")?;
        for u in self.units.values_mut().filter(|u| u.division == Some(d)) {
            u.division = None;
        }
        Ok(vec![])
    }

    /// Отряды дивизии.
    pub fn division_units(&self, div: u32) -> Vec<u32> {
        self.units.values().filter(|u| u.division == Some(div)).map(|u| u.id).collect()
    }

    /// Можно ли переместить всю дивизию в клетку (каждый дойдёт, хватит слотов).
    pub fn check_move_division(&self, p: PlayerId, unit: u32, hex: Hex) -> R<Vec<(u32, u8)>> {
        let div = self.units.get(&unit).filter(|u| u.owner == p).and_then(|u| u.division).ok_or("Юнит не в дивизии")?;
        let ids = self.division_units(div);
        let t = self.map.get(hex).ok_or("За пределами карты")?;
        let free: Vec<u8> = (0..6u8).filter(|k| t.slots[*k as usize] == Slot::Empty).collect();
        if free.len() < ids.len() {
            return Err(format!("В клетке нужно {} свободных мест", ids.len()));
        }
        for id in &ids {
            if !self.reachable(*id).contains_key(&hex) {
                return Err(format!("«{}» туда не дойдёт в этот ход — дивизия идёт со скоростью самого медленного", self.units[id].kind.def().name));
            }
        }
        Ok(ids.into_iter().zip(free).collect())
    }

    // ---------- отступление ----------

    /// Куда отступит юнит от атакующего (свободный слот в соседней клетке, дальше от врага).
    pub fn retreat_spot(&self, unit: u32, from: Hex) -> Option<(Hex, u8)> {
        let u = self.units.get(&unit)?;
        let d = u.kind.def();
        if d.naval || d.air || u.aboard.is_some() || self.is_realtime() {
            return None;
        }
        u.hex
            .neighbors()
            .into_iter()
            .map(|n| self.map.canon(n))
            .filter(|n| self.map.get(*n).is_some_and(|t| t.terrain.move_cost().is_some()) && !self.has_enemy_unit(*n, u.owner))
            .filter_map(|n| (0..6u8).find(|k| self.slot(n, *k as usize) == Some(Slot::Empty)).map(|k| (n, k)))
            .max_by_key(|(n, _)| (self.map.dist(*n, from), std::cmp::Reverse(*n)))
    }

    /// Юнит разбит, но цел: отходит с остатком сил вместо гибели (организация не на нуле).
    pub(crate) fn retreat(&mut self, unit: u32, to: (Hex, u8)) {
        let u = self.units.get(&unit).unwrap().clone();
        if let Some(t) = self.map.get_mut(u.hex) {
            if t.slots[u.slot as usize] == Slot::Unit(unit) {
                t.slots[u.slot as usize] = Slot::Empty;
            }
        }
        self.map.get_mut(to.0).unwrap().slots[to.1 as usize] = Slot::Unit(unit);
        let turn = self.turn;
        let u = self.units.get_mut(&unit).unwrap();
        u.hex = to.0;
        u.slot = to.1;
        u.hp = 1;
        u.moves = 0;
        u.entered = turn;
        u.division = None;
    }

    // ---------- мины ----------

    pub fn check_lay_mines(&self, p: PlayerId, unit: u32) -> R<Hex> {
        let u = self.units.get(&unit).ok_or("Нет такого юнита")?;
        if u.owner != p || !matches!(u.kind, UnitKind::Sapper | UnitKind::PatrolBoat) {
            return Err("Мины ставят сапёры и катера".into());
        }
        if u.attacked || u.moves <= 0 {
            return Err("Юнит уже действовал".into());
        }
        if self.map.get(u.hex).is_some_and(|t| t.mines.is_some()) {
            return Err("Здесь уже мины".into());
        }
        if self.players[p as usize].stock.equipment < 2 {
            return Err("Нужно 2 снаряжения".into());
        }
        Ok(u.hex)
    }

    pub(crate) fn lay_mines(&mut self, p: PlayerId, unit: u32) -> R<Vec<GameEvent>> {
        let h = self.check_lay_mines(p, unit)?;
        self.players[p as usize].stock.add(Material::Equipment, -2);
        self.map.get_mut(h).unwrap().mines = Some(p);
        let u = self.units.get_mut(&unit).unwrap();
        u.attacked = true;
        u.moves = 0;
        Ok(vec![])
    }

    /// Снять мины в своей клетке (и соседних — для сапёров).
    pub(crate) fn clear_mines(&mut self, p: PlayerId, unit: u32) -> R<Vec<GameEvent>> {
        let u = self.units.get(&unit).filter(|u| u.owner == p && matches!(u.kind, UnitKind::Sapper | UnitKind::PatrolBoat)).ok_or("Мины снимают сапёры и катера")?.clone();
        let mut n = 0;
        for h in u.hex.range(1) {
            if let Some(t) = self.map.get_mut(self.map.canon(h)) {
                if t.mines.is_some() {
                    t.mines = None;
                    n += 1;
                }
            }
        }
        if n == 0 {
            return Err("Мин рядом нет".into());
        }
        let u = self.units.get_mut(&unit).unwrap();
        u.attacked = true;
        u.moves = 0;
        Ok(vec![])
    }

    /// Юнит вошёл в клетку: подрыв на чужих минах.
    pub(crate) fn mine_check(&mut self, unit: u32) -> Vec<GameEvent> {
        let Some(u) = self.units.get(&unit).cloned() else { return vec![] };
        let Some(owner) = self.map.get(u.hex).and_then(|t| t.mines) else { return vec![] };
        if owner == u.owner || self.is_ally(owner, u.owner) {
            return vec![];
        }
        // морские мины — для кораблей, наземные — для сухопутных
        let water = self.map.get(u.hex).is_some_and(|t| t.terrain.is_water());
        if water != u.kind.def().naval {
            return vec![];
        }
        self.map.get_mut(u.hex).unwrap().mines = None;
        let mut ev = vec![GameEvent::MineHit { owner: u.owner, kind: u.kind, hex: u.hex }];
        if u.hp <= 5 {
            self.remove_unit(unit);
            self.on_unit_lost(u.owner, u.kind, Some(owner), None);
            ev.push(GameEvent::UnitDestroyed { owner: u.owner, kind: u.kind, hex: u.hex });
        } else {
            let x = self.units.get_mut(&unit).unwrap();
            x.hp -= 5;
            x.moves = 0;
        }
        ev
    }

    // ---------- диверсанты ----------

    /// Диверсанты подрывают здание в своей клетке.
    pub fn check_raid(&self, p: PlayerId, unit: u32) -> R<u32> {
        let u = self.units.get(&unit).ok_or("Нет такого юнита")?;
        if u.owner != p || u.kind != UnitKind::Saboteur {
            return Err("Подрыв зданий — работа диверсантов".into());
        }
        if u.attacked || u.moves <= 0 {
            return Err("Юнит уже действовал".into());
        }
        let b = self.map.get(u.hex).and_then(|t| t.slots.iter().find_map(|s| if let Slot::Building(b) = s { self.buildings.get(b).filter(|b| b.owner != p) } else { None })).ok_or("В клетке нет чужих зданий")?;
        if !self.at_war(p, b.owner) {
            return Err("Только против тех, с кем идёт война".into());
        }
        Ok(b.id)
    }

    pub(crate) fn raid(&mut self, p: PlayerId, unit: u32) -> R<Vec<GameEvent>> {
        let bid = self.check_raid(p, unit)?;
        let b = self.buildings[&bid].clone();
        let u = self.units.get_mut(&unit).unwrap();
        u.attacked = true;
        u.moves = 0;
        self.note_attack(p, b.owner);
        let mut ev = vec![GameEvent::Attack { attacker: p, unit: UnitKind::Saboteur, target: format!("«{}»", b.kind.def().name), damage: 15, retaliation: 0, hex: b.hex, from: b.hex, friendly: false }];
        if b.hp <= 15 {
            self.remove_building(bid);
            ev.push(GameEvent::BuildingDestroyed { owner: b.owner, kind: b.kind, hex: b.hex });
            ev.extend(self.on_building_lost(&b, Some(p)));
        } else {
            self.buildings.get_mut(&bid).unwrap().hp -= 15;
        }
        Ok(ev)
    }

    /// Сапёр может прокладывать дорогу и рельсы в своей клетке где угодно (ремонт).
    pub fn sapper_at(&self, p: PlayerId, hex: Hex) -> bool {
        self.units.values().any(|u| u.owner == p && u.kind == UnitKind::Sapper && u.aboard.is_none() && u.hex == hex)
    }

    pub(crate) fn set_doctrine(&mut self, p: PlayerId, d: Doctrine) -> R<Vec<GameEvent>> {
        let pl = &mut self.players[p as usize];
        if pl.doctrine.is_some() {
            return Err("Доктрина уже выбрана".into());
        }
        if !pl.knows(Tech::MilitaryScience) {
            return Err("Нужно «Военное дело»".into());
        }
        pl.doctrine = Some(d);
        Ok(vec![])
    }

    /// Окопы: обычно до +2, при «Глубокой обороне» до +3.
    pub fn max_entrench(&self, p: PlayerId) -> i32 {
        if self.players[p as usize].doctrine == Some(Doctrine::DeepDefense) {
            3
        } else {
            2
        }
    }

    /// Свои ДОТы в клетке.
    pub fn bunker_bonus(&self, p: PlayerId, hex: Hex) -> i32 {
        let has = self.map.get(hex).is_some_and(|t| t.slots.iter().any(|s| matches!(s, Slot::Building(b) if self.buildings.get(b).is_some_and(|b| b.owner == p && b.kind == BuildingKind::Bunker))));
        if !has {
            0
        } else if self.players[p as usize].doctrine == Some(Doctrine::DeepDefense) {
            4
        } else {
            3
        }
    }

    /// Дорога или рельсы в клетке сапёра — даже вдали от городов.
    pub fn sapper_infra_ok(&self, p: PlayerId, kind: Infra, hex: Hex) -> bool {
        matches!(kind, Infra::Road | Infra::Rail) && self.sapper_at(p, hex)
    }
}

#[cfg(test)]
mod tests {
    use crate::*;

    fn st() -> GameState {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        for p in st.players.iter_mut() {
            p.techs = crate::tech::Tech::ALL.into_iter().collect();
            p.money = 10_000;
            p.stock.equipment = 200;
            p.stock.steel = 200;
            p.fuel = 100;
        }
        st
    }

    fn clear(st: &mut GameState, h: Hex) -> Hex {
        let h = st.map.canon(h);
        let t = st.map.get_mut(h).unwrap();
        t.terrain = crate::defs::Terrain::Plains;
        t.river = false;
        t.slots = [Slot::Empty; 6];
        h
    }

    #[test]
    fn divisions_mines_retreat_modernization() {
        let mut st = st();
        let base = st.players[0].city_hall.neighbor(0).neighbor(0).neighbor(0);
        let a = clear(&mut st, base);
        let b = clear(&mut st, a.neighbor(1));
        let u1 = st.spawn_unit(UnitKind::Infantry, 0, a, 0, true);
        let u2 = st.spawn_unit(UnitKind::Tank, 0, a, 1, true);
        st.exec(0, &Command::FormDivision { hex: a }).unwrap();
        assert_eq!(st.division_units(st.units[&u1].division.unwrap()).len(), 2);
        st.exec(0, &Command::MoveDivision { unit: u1, hex: b }).unwrap();
        assert!(st.units[&u1].hex == b && st.units[&u2].hex == b && st.units[&u2].moves == 0);
        // мины противника
        let c = clear(&mut st, b.neighbor(1));
        st.map.get_mut(c).unwrap().mines = Some(1);
        st.exec(0, &Command::DisbandDivision { unit: u1 }).unwrap();
        st.units.get_mut(&u1).unwrap().moves = 4;
        let ev = st.exec(0, &Command::MoveUnit { unit: u1, hex: c, slot: 0 }).unwrap();
        assert!(ev.iter().any(|e| matches!(e, GameEvent::MineHit { .. })), "{ev:?}");
        assert!(st.view_for(0).map.get(c).unwrap().mines.is_none());
        // отступление: крепкий отряд, разбитый одним ударом, отходит
        st.exec(1, &Command::DeclareWar { on: 0, force: false }).unwrap();
        let d = clear(&mut st, c.neighbor(1));
        let art = st.spawn_unit(UnitKind::TacticalMissile, 1, d, 0, true);
        st.units.get_mut(&u1).unwrap().hp = 10;
        let pv = st.preview_attack(art, c, st.units[&u1].slot as usize).unwrap();
        if pv.kills {
            let ev = st.exec(1, &Command::Attack { unit: art, hex: c, slot: st.units[&u1].slot, force: false }).unwrap();
            assert!(ev.iter().any(|e| matches!(e, GameEvent::UnitRetreated { .. })), "{ev:?}");
            assert_eq!(st.units[&u1].hp, 1);
        }
        // модернизация: новое поколение сильнее
        assert_eq!(st.unit_gen(0, UnitKind::Infantry), 1);
        let old = st.spawn_unit(UnitKind::Infantry, 0, a, 2, true);
        st.units.get_mut(&old).unwrap().model = 0;
        let weak = st.strike_value(&st.units[&old], None, a);
        st.units.get_mut(&old).unwrap().model = 1;
        assert!(st.strike_value(&st.units[&old], None, a) > weak);
    }

    #[test]
    fn new_models_cost_more_at_first() {
        let mut st = st();
        let base = UnitKind::Tank.def().cost;
        st.players[0].learned.insert(crate::tech::Tech::Armor, st.turn);
        assert!(st.unit_cost(0, UnitKind::Tank) > base);
        st.turn += 3;
        assert_eq!(st.unit_cost(0, UnitKind::Tank), base);
    }
}
