//! Флот: береговые батареи бьют по кораблям сами, вражеские корабли у порта
//! или верфи — блокада, корабли вдали от своих портов без снабжения теряют
//! прочность, морские конвои возят товары между портами.

use crate::command::GameEvent;
use crate::defs::{BuildingKind, Terrain};
use crate::hex::Hex;
use crate::state::*;
use std::collections::{BTreeMap, VecDeque};

/// Дальше этого от своего порта или верфи корабли изнашиваются.
pub const NAVAL_RANGE: i32 = 10;

impl GameState {
    /// Порт или верфь блокированы: рядом вражеский боевой корабль.
    pub fn blockaded(&self, b: &Building) -> bool {
        matches!(b.kind, BuildingKind::Port | BuildingKind::Shipyard)
            && self.units.values().any(|u| u.kind.def().naval && u.kind.def().atk > 0 && u.owner != b.owner && self.at_war(b.owner, u.owner) && self.map.dist(u.hex, b.hex) <= 2)
    }

    /// Морской путь от порта до порта (по воде, начиная с воды у портов).
    pub fn sea_path(&self, from: Hex, to: Hex) -> Option<Vec<Hex>> {
        let water = |h: Hex| self.map.get(h).is_some_and(|t| t.terrain.is_water());
        let starts: Vec<Hex> = from.neighbors().into_iter().map(|n| self.map.canon(n)).filter(|n| water(*n)).collect();
        let goals: Vec<Hex> = to.neighbors().into_iter().map(|n| self.map.canon(n)).filter(|n| water(*n)).collect();
        let mut prev: BTreeMap<Hex, Hex> = BTreeMap::new();
        let mut q = VecDeque::new();
        for s in starts {
            prev.insert(s, s);
            q.push_back(s);
        }
        let mut steps = 0;
        while let Some(h) = q.pop_front() {
            steps += 1;
            if steps > 4000 {
                break;
            }
            if goals.contains(&h) {
                let mut path = vec![to, h];
                let mut cur = h;
                while prev[&cur] != cur {
                    cur = prev[&cur];
                    path.push(cur);
                }
                path.push(from);
                path.reverse();
                return Some(path);
            }
            for n in h.neighbors() {
                let n = self.map.canon(n);
                if water(n) && !prev.contains_key(&n) {
                    prev.insert(n, h);
                    q.push_back(n);
                }
            }
        }
        None
    }

    /// Свой незаблокированный порт в зоне города.
    pub fn city_port(&self, p: PlayerId, city: u32) -> Option<Hex> {
        self.buildings.values().find(|b| b.owner == p && b.kind == BuildingKind::Port && self.city_for(p, b.hex) == Some(city) && !self.blockaded(b)).map(|b| b.hex)
    }

    /// Морской рейдер у клетки: вражеский боевой корабль рядом.
    pub fn sea_raider_at(&self, owner: PlayerId, h: Hex) -> Option<PlayerId> {
        self.units
            .values()
            .filter(|u| u.owner != owner && u.kind.def().naval && u.kind.def().atk > 0 && self.at_war(owner, u.owner) && self.map.dist(u.hex, h) <= 1)
            .min_by_key(|u| (self.map.dist(u.hex, h), u.id))
            .map(|u| u.owner)
    }

    /// Морской ход: батареи стреляют, корабли без снабжения изнашиваются.
    pub(crate) fn naval_round(&mut self) -> Vec<GameEvent> {
        let mut ev = Vec::new();
        let mut reps: BTreeMap<PlayerId, crate::economy::EconomyReport> = BTreeMap::new();
        let batteries: Vec<Building> = self.buildings.values().filter(|b| b.kind == BuildingKind::CoastalBattery).cloned().collect();
        for b in batteries {
            let rep = reps.entry(b.owner).or_insert_with(|| self.economy(b.owner));
            if !rep.status.get(&b.id).is_some_and(|s| s.active) {
                continue;
            }
            let target = self
                .units
                .values()
                .filter(|u| u.kind.def().naval && u.owner != b.owner && self.at_war(b.owner, u.owner) && self.map.dist(u.hex, b.hex) <= 2)
                .filter(|u| !u.kind.def().stealth || self.map.dist(u.hex, b.hex) <= 1)
                .min_by_key(|u| (u.hp, u.id))
                .map(|u| u.id);
            let Some(t) = target else { continue };
            let tu = self.units[&t].clone();
            let dmg = damage(9, self.defense_value(&tu), 10, 10);
            ev.push(GameEvent::CoastalFire { owner: b.owner, target: tu.kind, damage: dmg, hex: tu.hex });
            if tu.hp - dmg <= 0 {
                self.remove_unit(t);
                self.on_unit_lost(tu.owner, tu.kind, Some(b.owner), None);
                ev.push(GameEvent::UnitDestroyed { owner: tu.owner, kind: tu.kind, hex: tu.hex });
            } else {
                self.units.get_mut(&t).unwrap().hp -= dmg;
            }
        }
        // корабли далеко от своих портов и верфей теряют прочность
        let ships: Vec<u32> = self.units.values().filter(|u| u.kind.def().naval).map(|u| u.id).collect();
        for id in ships {
            let u = &self.units[&id];
            let home = self.buildings.values().any(|b| b.owner == u.owner && matches!(b.kind, BuildingKind::Port | BuildingKind::Shipyard) && self.map.dist(b.hex, u.hex) <= NAVAL_RANGE);
            if !home && u.hp > 1 {
                self.units.get_mut(&id).unwrap().hp -= 1;
            }
        }
        let _ = Terrain::Water;
        ev
    }
}
