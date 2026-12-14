//! Авиация. Самолёты не стоят на карте: они базируются на аэродроме или
//! авианосце (`Unit::aboard` — номер базы) и действуют вылетами в радиусе
//! от неё. Разведчик открывает область до следующего хода, бомбардировщик
//! бьёт по зданиям, штурмовик — по войскам. Вражеские истребители в своей зоне,
//! ПВО и зенитки сбивают самолёты: шансы складываются, а промахи копятся
//! (псевдослучайное распределение, как у ПРО). Свои истребители сопровождения
//! связывают истребители противника боем.

use crate::command::GameEvent;
use crate::defs::{BuildingKind, Material, UnitKind};
use crate::hex::Hex;
use crate::map::Slot;
use crate::state::*;
use crate::tech::Tech;

type R<T = ()> = Result<T, String>;

/// Самолётов на одном аэродроме.
pub const AIRFIELD_PLANES: usize = 6;
/// Топливо на один вылет.
pub const SORTIE_FUEL: i64 = 2;
/// Радиус ПВО (здание).
pub const AIR_DEFENSE_RADIUS: i32 = 3;

/// Что ждёт вылет над целью (для подсказки и самого вылета).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AirThreat {
    pub defender: Option<PlayerId>,
    pub fighters: usize,
    pub escorts: usize,
    pub air_defense: usize,
    pub aa_units: usize,
    /// Шанс, что самолёт собьют (с учётом накопленных промахов ПВО).
    pub chance: f64,
}

impl GameState {
    /// Клетка базы самолёта (аэродром или авианосец).
    pub fn base_hex(&self, u: &Unit) -> Option<Hex> {
        let b = u.aboard?;
        self.buildings.get(&b).map(|x| x.hex).or_else(|| self.units.get(&b).map(|x| x.hex))
    }

    /// Радиус действия самолёта.
    pub fn air_radius(&self, u: &Unit) -> i32 {
        let base = if u.kind == UnitKind::ReconPlane { 8 } else { 6 };
        base + if self.players[u.owner as usize].knows(Tech::JetAviation) { 3 } else { 0 }
    }

    /// Самолёты, базирующиеся на аэродроме или авианосце.
    pub fn planes_at(&self, base: u32) -> Vec<u32> {
        self.units.values().filter(|u| u.aboard == Some(base) && u.kind.def().air).map(|u| u.id).collect()
    }

    /// Аэродром игрока в клетке.
    pub fn airfield_at(&self, p: PlayerId, hex: Hex) -> Option<u32> {
        self.map.get(hex)?.slots.iter().find_map(|s| match s {
            Slot::Building(id) => self.buildings.get(id).filter(|b| b.owner == p && b.kind == BuildingKind::Airfield).map(|b| b.id),
            _ => None,
        })
    }

    pub(crate) fn check_buy_plane(&self, p: PlayerId, kind: UnitKind, hex: Hex) -> R<u32> {
        let base = self.airfield_at(p, hex).ok_or("Самолёты покупают на своём аэродроме")?;
        if self.planes_at(base).len() >= AIRFIELD_PLANES {
            return Err(format!("На аэродроме уже {AIRFIELD_PLANES} самолётов"));
        }
        let d = kind.def();
        let pl = &self.players[p as usize];
        if pl.money < self.unit_cost(p, kind) {
            return Err("Недостаточно денег".into());
        }
        if pl.stock.equipment < d.equipment || pl.stock.steel < d.steel {
            return Err(format!("Нужно {} снаряжения и {} стали", d.equipment, d.steel));
        }
        if self.people_near(p, hex) < d.recruits {
            return Err("Не хватает жителей для лётчиков".into());
        }
        Ok(base)
    }

    pub(crate) fn spawn_plane(&mut self, kind: UnitKind, owner: PlayerId, base: u32) -> u32 {
        let hex = self.buildings.get(&base).map(|b| b.hex).or_else(|| self.units.get(&base).map(|u| u.hex)).unwrap_or(Hex::new(0, 0));
        let id = self.alloc_id();
        let d = kind.def();
        let entered = self.turn;
        self.units.insert(
            id,
            Unit {
                id,
                kind,
                owner,
                hex,
                slot: 0,
                hp: d.hp,
                moves: 0,
                attacked: true,
                entered,
                aboard: Some(base),
                cargo: Vec::new(),
                pos: None,
                path: Vec::new(),
                goal: None,
                target: None,
                cooldown: 0.0,
                xp: 0,
                division: None,
                model: self.unit_gen(owner, kind),
                landed: 0,
                waypoint: None,
            },
        );
        if let Some(c) = self.units.get_mut(&base) {
            c.cargo.push(id);
        }
        id
    }

    /// Перебазировать самолёт на другой свой аэродром или авианосец.
    pub fn check_rebase(&self, p: PlayerId, unit: u32, to: u32) -> R {
        let u = self.units.get(&unit).ok_or("Нет такого самолёта")?;
        if u.owner != p || !u.kind.def().air {
            return Err("Это не ваш самолёт".into());
        }
        if u.aboard == Some(to) {
            return Err("Самолёт уже здесь".into());
        }
        let (hex, cap) = if let Some(b) = self.buildings.get(&to).filter(|b| b.owner == p && b.kind == BuildingKind::Airfield) {
            (b.hex, AIRFIELD_PLANES)
        } else if let Some(c) = self.units.get(&to).filter(|c| c.owner == p && c.kind.def().hangar > 0) {
            (c.hex, c.kind.def().hangar)
        } else {
            return Err("Нужен свой аэродром или авианосец".into());
        };
        if self.planes_at(to).len() >= cap {
            return Err("Там нет места".into());
        }
        let from = self.base_hex(u).ok_or("Самолёт без базы")?;
        if self.map.dist(from, hex) > self.air_radius(u) * 2 {
            return Err("Слишком далеко для перелёта".into());
        }
        Ok(())
    }

    pub(crate) fn rebase(&mut self, p: PlayerId, unit: u32, to: u32) -> R<Vec<GameEvent>> {
        self.check_rebase(p, unit, to)?;
        let old = self.units[&unit].aboard;
        if let Some(c) = old.and_then(|o| self.units.get_mut(&o)) {
            c.cargo.retain(|x| *x != unit);
        }
        let hex = self.buildings.get(&to).map(|b| b.hex).or_else(|| self.units.get(&to).map(|u| u.hex)).unwrap();
        if let Some(c) = self.units.get_mut(&to) {
            c.cargo.push(unit);
        }
        let u = self.units.get_mut(&unit).unwrap();
        u.aboard = Some(to);
        u.hex = hex;
        u.attacked = true;
        Ok(vec![])
    }

    /// Чем встретят самолёт игрока `p` над клеткой `target`.
    pub fn air_threat(&self, p: PlayerId, target: Hex) -> AirThreat {
        let hostile = |o: PlayerId| o != p && !self.is_ally(o, p) && self.at_war(p, o);
        // защитник — владелец того, что в клетке, иначе сильнейшая ПВО рядом
        let owner = self.map.get(target).and_then(|t| {
            t.slots.iter().find_map(|s| match s {
                Slot::Unit(id) => self.units.get(id).map(|u| u.owner),
                Slot::Building(id) => self.buildings.get(id).map(|b| b.owner),
                Slot::Empty => None,
            })
        });
        let mut t = AirThreat::default();
        let mut reps: std::collections::BTreeMap<PlayerId, crate::economy::EconomyReport> = Default::default();
        for f in self.units.values().filter(|u| u.kind.def().air && u.kind.def().aa > 0) {
            let Some(bh) = self.base_hex(f) else { continue };
            if self.map.dist(bh, target) > self.air_radius(f) {
                continue;
            }
            if hostile(f.owner) {
                t.fighters += 1;
                t.defender.get_or_insert(f.owner);
            } else if f.owner == p {
                t.escorts += 1;
            }
        }
        for b in self.buildings.values().filter(|b| b.kind == BuildingKind::AirDefense && hostile(b.owner) && self.map.dist(b.hex, target) <= AIR_DEFENSE_RADIUS) {
            let rep = reps.entry(b.owner).or_insert_with(|| self.economy(b.owner));
            if rep.status.get(&b.id).is_some_and(|s| s.active) {
                t.air_defense += 1;
                t.defender.get_or_insert(b.owner);
            }
        }
        for u in self.units.values().filter(|u| u.aboard.is_none() && u.kind.def().aa > 0 && !u.kind.def().air && hostile(u.owner) && self.map.dist(u.hex, target) <= 1) {
            t.aa_units += 1;
            t.defender.get_or_insert(u.owner);
        }
        if let Some(o) = owner.filter(|o| hostile(*o)) {
            t.defender = Some(o);
        }
        let fighters = t.fighters.saturating_sub(t.escorts);
        let jets = self.players[p as usize].knows(Tech::JetAviation);
        let k: f64 = if jets { 0.75 } else { 1.0 };
        let miss = (1.0 - 0.25 * k).powi(fighters as i32) * (1.0 - 0.2 * k).powi(t.air_defense as i32) * (1.0 - 0.15 * k).powi(t.aa_units as i32);
        let nominal = 1.0 - miss;
        t.chance = match t.defender {
            Some(d) if nominal > 0.0 => (crate::war::prd_c(nominal) * (self.players[d as usize].aa_fails as f64 + 1.0)).min(1.0),
            _ => 0.0,
        };
        t
    }

    /// Бросок ПВО: собьют ли самолёт (накопление промахов — на защитнике).
    pub(crate) fn air_intercept(&mut self, p: PlayerId, target: Hex) -> Option<PlayerId> {
        let t = self.air_threat(p, target);
        let d = t.defender?;
        if t.chance <= 0.0 {
            return None;
        }
        if self.roll_pub() < t.chance {
            self.players[d as usize].aa_fails = 0;
            Some(d)
        } else {
            self.players[d as usize].aa_fails += 1;
            None
        }
    }

    pub fn check_air_mission(&self, p: PlayerId, unit: u32, hex: Hex, slot: usize, force: bool) -> R<Option<PlayerId>> {
        let u = self.units.get(&unit).ok_or("Нет такого самолёта")?;
        let d = u.kind.def();
        if u.owner != p || !d.air {
            return Err("Это не ваш самолёт".into());
        }
        if u.attacked {
            return Err("Самолёт уже летал в этом ходу".into());
        }
        if self.is_realtime() && u.cooldown > 0.0 {
            return Err("Самолёт готовится к вылету".into());
        }
        let base = self.base_hex(u).ok_or("Самолёт без базы")?;
        if self.map.dist(base, hex) > self.air_radius(u) {
            return Err(format!("Цель дальше радиуса действия ({} клеток)", self.air_radius(u)));
        }
        if self.players[p as usize].fuel < SORTIE_FUEL {
            return Err("Нет топлива на вылет".into());
        }
        self.map.get(hex).ok_or("За пределами карты")?;
        if u.kind == UnitKind::ReconPlane || u.kind == UnitKind::Fighter {
            return Ok(None);
        }
        let idx = self.map.index(hex).unwrap();
        if !self.is_explored(p, idx) {
            return Err("Цель не разведана — сначала разведчик".into());
        }
        let owner = match self.slot(hex, slot) {
            Some(Slot::Building(b)) if u.kind == UnitKind::Bomber => self.buildings[&b].owner,
            Some(Slot::Unit(t)) if u.kind == UnitKind::GroundAttack && self.units[&t].aboard.is_none() => self.units[&t].owner,
            _ => return Err(if u.kind == UnitKind::Bomber { "Бомбардировщик бьёт по зданиям" } else { "Штурмовик бьёт по войскам" }.into()),
        };
        if owner == p || self.is_ally(owner, p) {
            return Err("Это свои".into());
        }
        if self.fog && !self.visible_set(p)[idx] && u.kind == UnitKind::GroundAttack {
            return Err("Войска не видны — сначала разведка".into());
        }
        self.check_hostile_act(p, owner, force)?;
        Ok(Some(owner))
    }

    /// Вылет: разведка, бомбёжка или штурм.
    pub(crate) fn air_mission(&mut self, p: PlayerId, unit: u32, hex: Hex, slot: usize, force: bool) -> R<Vec<GameEvent>> {
        let owner = self.check_air_mission(p, unit, hex, slot, force)?;
        let mut ev = Vec::new();
        if let Some(o) = owner {
            ev.extend(self.open_hostilities(p, o));
        }
        self.players[p as usize].fuel -= SORTIE_FUEL;
        {
            let u = self.units.get_mut(&unit).unwrap();
            u.attacked = true;
            u.cooldown = 10.0;
        }
        let kind = self.units[&unit].kind;
        // перехват
        if kind != UnitKind::Fighter {
            if let Some(by) = self.air_intercept(p, hex) {
                self.remove_unit(unit);
                self.on_unit_lost(p, kind, Some(by), None);
                ev.push(GameEvent::PlaneShotDown { owner: p, by, kind, hex });
                return Ok(ev);
            }
        }
        match kind {
            UnitKind::ReconPlane | UnitKind::Fighter => {
                // разведка: область радиусом 2 видна до следующего хода
                self.recon.push((p, hex, self.turn + 1));
                if self.players[p as usize].knows(Tech::Geology) {
                    self.survey_area(p, hex, 2);
                }
                ev.push(GameEvent::ReconFlight { player: p, hex });
            }
            UnitKind::Bomber => {
                let Some(Slot::Building(bid)) = self.slot(hex, slot) else { return Ok(ev) };
                let b = self.buildings[&bid].clone();
                let u = self.units[&unit].clone();
                let dmg = damage(self.strike_value(&u, None, hex) + 4, b.kind.def().defense, u.hp, u.kind.def().hp);
                self.note_attack(p, b.owner);
                self.change_will(b.owner, -1);
                ev.push(GameEvent::Attack { attacker: p, unit: kind, target: format!("«{}»", b.kind.def().name), damage: dmg, retaliation: 0, hex, from: hex, friendly: false });
                // бомбы рушат и дороги в клетке
                if let Some(t) = self.map.get_mut(hex) {
                    if t.infra_by() == Some(b.owner) && !b.kind.is_city() {
                        t.infra = 0;
                    }
                }
                if b.kind.is_city() {
                    // бомбёжка города уносит жителей
                    if let Some(c) = self.buildings.get_mut(&bid) {
                        c.pop = (c.pop - 2).max(0);
                    }
                    self.total_from_cities(b.owner);
                }
                if b.hp - dmg <= 0 {
                    self.remove_building(bid);
                    ev.push(GameEvent::BuildingDestroyed { owner: b.owner, kind: b.kind, hex });
                    ev.extend(self.on_building_lost(&b, Some(p)));
                    self.recompute_territory();
                } else {
                    self.buildings.get_mut(&bid).unwrap().hp -= dmg;
                }
            }
            UnitKind::GroundAttack => {
                let Some(Slot::Unit(tid)) = self.slot(hex, slot) else { return Ok(ev) };
                let t = self.units[&tid].clone();
                let u = self.units[&unit].clone();
                // окопы от штурмовика не спасают
                let def = self.defense_value(&t) - self.entrenchment(&t);
                let dmg = damage(self.strike_value(&u, Some(t.kind), hex), def, u.hp, u.kind.def().hp);
                self.note_attack(p, t.owner);
                ev.push(GameEvent::Attack { attacker: p, unit: kind, target: t.kind.def().name.into(), damage: dmg, retaliation: 0, hex, from: hex, friendly: false });
                if t.hp - dmg <= 0 {
                    self.remove_unit(tid);
                    self.on_unit_lost(t.owner, t.kind, Some(p), Some(unit));
                    ev.push(GameEvent::UnitDestroyed { owner: t.owner, kind: t.kind, hex });
                } else {
                    self.units.get_mut(&tid).unwrap().hp -= dmg;
                }
            }
            _ => {}
        }
        Ok(ev)
    }

    /// Новый ход: самолёты на базе чинятся (за снаряжение); старая разведка гаснет.
    pub(crate) fn refresh_air(&mut self, p: PlayerId) {
        let turn = self.turn;
        self.recon.retain(|r| r.2 >= turn);
        let planes: Vec<u32> = self.units.values().filter(|u| u.owner == p && u.kind.def().air).map(|u| u.id).collect();
        for id in planes {
            let u = self.units.get_mut(&id).unwrap();
            u.attacked = false;
            u.moves = u.kind.def().moves;
            if u.hp < u.kind.def().hp && self.players[p as usize].stock.equipment > 0 {
                let u = self.units.get_mut(&id).unwrap();
                u.hp = (u.hp + 3).min(u.kind.def().hp);
                self.players[p as usize].stock.add(Material::Equipment, -1);
            }
        }
    }

    /// Ядерную бомбу может нести бомбардировщик с базы в радиусе цели.
    pub fn nuke_bomber(&self, p: PlayerId, target: Hex) -> Option<u32> {
        self.units
            .values()
            .filter(|u| u.owner == p && u.kind == UnitKind::Bomber && !u.attacked)
            .filter(|u| self.base_hex(u).is_some_and(|b| self.map.dist(b, target) <= self.air_radius(u)))
            .map(|u| u.id)
            .min()
    }
}

#[cfg(test)]
mod tests {
    use crate::*;

    #[test]
    fn planes_fly_sorties_and_get_shot_down() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        for p in st.players.iter_mut() {
            p.techs = crate::tech::Tech::ALL.into_iter().collect();
            p.money = 10_000;
            p.fuel = 100;
            p.stock.steel = 300;
            p.stock.equipment = 300;
            p.population = 40;
        }
        st.fog = false;
        let ch = st.players[0].city_hall;
        let h = ch.neighbor(1);
        for k in [Infra::Road, Infra::PowerLine] {
            st.exec(0, &Command::PlaceInfra { kind: k, hex: h }).unwrap();
        }
        st.exec(0, &Command::PlaceBuilding { kind: BuildingKind::Airfield, hex: h, slot: 0 }).unwrap();
        st.exec(0, &Command::BuyUnit { kind: UnitKind::ReconPlane, hex: h, slot: 1 }).unwrap();
        let plane = *st.units.iter().find(|(_, u)| u.kind == UnitKind::ReconPlane).unwrap().0;
        assert!(st.units[&plane].aboard.is_some());
        assert!(st.map.get(h).unwrap().slots.iter().all(|s| *s != Slot::Unit(plane)), "самолёт не занимает клетку");
        st.units.get_mut(&plane).unwrap().attacked = false;
        let far = st.map.canon(h.neighbor(0).neighbor(0).neighbor(0).neighbor(0));
        st.fog = true;
        st.exec(0, &Command::AirMission { unit: plane, hex: far, slot: 0, force: false }).unwrap();
        let i = st.map.index(far).unwrap();
        assert!(st.visible_set(0)[i], "разведка открыла клетку");
        // зенитка и ПВО: шанс сбить растёт
        st.exec(0, &Command::DeclareWar { on: 1, force: false }).unwrap();
        let t0 = st.air_threat(0, st.players[1].city_hall);
        let e = st.players[1].city_hall.neighbor(3);
        let k = st.map.get(e).unwrap().slots.iter().position(|s| *s == Slot::Empty).unwrap();
        st.spawn_unit(UnitKind::AaGun, 1, st.map.canon(e), k as u8, true);
        let t1 = st.air_threat(0, st.players[1].city_hall);
        assert!(t1.chance > t0.chance && t1.aa_units == 1, "{t1:?}");
    }
}
