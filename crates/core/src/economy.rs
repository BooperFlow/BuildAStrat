//! Экономика: дороги, энергосети, водопровод, нефтепровод.
//!
//! Каждая сеть — связная область клеток с одинаковой инфраструктурой.
//! Клетка без сети — сама себе отдельная «сеть» (здания внутри одной большой
//! клетки делят ресурсы и без труб). Снабжение итеративное: здание, которому
//! не хватило ресурса, выключается, и расчёт повторяется до стабилизации.

use crate::defs::{BuildingKind, Infra};
use crate::state::{GameState, PlayerId};
use std::collections::{BTreeMap, HashMap, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildingStatus {
    pub active: bool,
    pub reason: Option<&'static str>,
}

#[derive(Clone, Debug, Default)]
pub struct EconomyReport {
    pub status: BTreeMap<u32, BuildingStatus>,
    pub power_prod: i32,
    pub power_used: i32,
    pub water_prod: i32,
    pub water_used: i32,
    pub crude_prod: i32,
    pub crude_used: i32,
    pub fuel_prod: i64,
    pub fuel_used: i64,
    pub income: i64,
    pub upkeep: i64,
}

impl EconomyReport {
    pub fn money_delta(&self) -> i64 {
        self.income - self.upkeep
    }

    pub fn fuel_delta(&self) -> i64 {
        self.fuel_prod - self.fuel_used
    }
}

impl GameState {
    /// Номер компоненты сети для каждой клетки карты.
    pub fn network_components(&self, kind: Infra) -> Vec<u32> {
        let n = self.map.tiles.len();
        let mut comp = vec![u32::MAX; n];
        let mut next = 0u32;
        for start in 0..n {
            if comp[start] != u32::MAX {
                continue;
            }
            comp[start] = next;
            if self.map.tiles[start].has(kind) {
                let mut q = VecDeque::from([start]);
                while let Some(i) = q.pop_front() {
                    for nh in self.map.hex_at(i).neighbors() {
                        if let Some(j) = self.map.index(nh) {
                            if comp[j] == u32::MAX && self.map.tiles[j].has(kind) {
                                comp[j] = next;
                                q.push_back(j);
                            }
                        }
                    }
                }
            }
            next += 1;
        }
        comp
    }

    /// Какие клетки связаны дорогой с мэрией игрока.
    pub fn road_connected(&self, player: PlayerId) -> Vec<bool> {
        let mut seen = vec![false; self.map.tiles.len()];
        let p = &self.players[player as usize];
        if p.defeated {
            return seen;
        }
        let Some(start) = self.map.index(p.city_hall) else { return seen };
        seen[start] = true;
        let mut q = VecDeque::from([start]);
        while let Some(i) = q.pop_front() {
            for nh in self.map.hex_at(i).neighbors() {
                if let Some(j) = self.map.index(nh) {
                    if !seen[j] && self.map.tiles[j].has(Infra::Road) {
                        seen[j] = true;
                        q.push_back(j);
                    }
                }
            }
        }
        seen
    }

    pub fn economy(&self, player: PlayerId) -> EconomyReport {
        let mut rep = EconomyReport::default();
        let road = self.road_connected(player);
        let pc = self.network_components(Infra::PowerLine);
        let wc = self.network_components(Infra::WaterPipe);
        let oc = self.network_components(Infra::OilPipe);

        let mut bs: Vec<_> = self.buildings.values().filter(|b| b.owner == player).collect();
        bs.sort_by_key(|b| (b.kind.def().priority, b.id));
        let idx: Vec<usize> = bs.iter().map(|b| self.map.index(b.hex).unwrap_or(0)).collect();
        let connected: Vec<bool> = bs.iter().zip(&idx).map(|(b, &i)| b.kind == BuildingKind::CityHall || road[i]).collect();
        let mut active = connected.clone();
        let mut reason: Vec<Option<&'static str>> = connected.iter().map(|&c| (!c).then_some("Нет дороги к мэрии")).collect();

        for _ in 0..64 {
            let mut power: HashMap<u32, i32> = HashMap::new();
            let mut water: HashMap<u32, i32> = HashMap::new();
            let mut crude: HashMap<u32, i32> = HashMap::new();
            for (k, b) in bs.iter().enumerate().filter(|(k, _)| active[*k]) {
                let d = b.kind.def();
                let i = idx[k];
                *power.entry(pc[i]).or_default() += d.power_out;
                *water.entry(wc[i]).or_default() += d.water_out;
                *crude.entry(oc[i]).or_default() += d.crude_out;
            }
            let mut fuel = self.players[player as usize].fuel;
            let mut changed = false;
            for (k, b) in bs.iter().enumerate() {
                if !active[k] {
                    continue;
                }
                let d = b.kind.def();
                let i = idx[k];
                let (p, w, c) = (power.entry(pc[i]).or_default(), water.entry(wc[i]).or_default(), crude.entry(oc[i]).or_default());
                let lack = if *p < d.power_in {
                    Some("Нет энергии")
                } else if *w < d.water_in {
                    Some("Нет воды")
                } else if *c < d.crude_in {
                    Some("Нет нефти")
                } else if fuel < d.fuel_in {
                    Some("Нет топлива")
                } else {
                    None
                };
                match lack {
                    None => {
                        *p -= d.power_in;
                        *w -= d.water_in;
                        *c -= d.crude_in;
                        fuel -= d.fuel_in;
                    }
                    Some(r) => {
                        active[k] = false;
                        reason[k] = Some(r);
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }

        for (k, b) in bs.iter().enumerate() {
            let d = b.kind.def();
            if active[k] {
                rep.power_prod += d.power_out;
                rep.power_used += d.power_in;
                rep.water_prod += d.water_out;
                rep.water_used += d.water_in;
                rep.crude_prod += d.crude_out;
                rep.crude_used += d.crude_in;
                rep.fuel_prod += d.fuel_out;
                rep.fuel_used += d.fuel_in;
                rep.income += d.money;
            } else if connected[k] {
                rep.income += d.money_idle;
            }
            rep.status.insert(b.id, BuildingStatus { active: active[k], reason: reason[k] });
        }
        rep.upkeep = self.units.values().filter(|u| u.owner == player).map(|u| u.kind.def().upkeep).sum();
        rep
    }
}

#[cfg(test)]
mod tests {
    use crate::*;

    #[test]
    fn oil_chain_produces_fuel() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        st.players[0].money = 10_000;
        let ch = st.players[0].city_hall;
        let oil = ch.neighbor(5).neighbor(5);
        let mid = ch.neighbor(5);
        let pump_hex = ch.neighbor(2);
        // дороги + ЛЭП + трубы
        for h in [ch, mid, oil, pump_hex] {
            for k in Infra::ALL {
                let _ = st.apply(0, &Command::PlaceInfra { kind: k, hex: h });
            }
        }
        let b = |st: &mut GameState, kind, hex, slot| st.apply(0, &Command::PlaceBuilding { kind, hex, slot }).unwrap();
        b(&mut st, BuildingKind::SolarPlant, mid, 0);
        b(&mut st, BuildingKind::SolarPlant, mid, 1);
        b(&mut st, BuildingKind::SolarPlant, mid, 2);
        b(&mut st, BuildingKind::WaterPump, pump_hex, 0);
        b(&mut st, BuildingKind::OilWell, oil, 0);
        b(&mut st, BuildingKind::Refinery, mid, 3);
        let rep = st.economy(0);
        assert!(rep.status.values().all(|s| s.active), "{:?}", rep.status);
        assert_eq!(rep.fuel_prod, 4);

        // без дороги НПЗ не работает
        st.apply(0, &Command::ClearInfra { hex: mid }).unwrap();
        let rep = st.economy(0);
        assert!(rep.status.values().filter(|s| !s.active).count() >= 1);
    }
}
