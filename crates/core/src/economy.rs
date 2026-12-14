//! Экономика: дороги, энергосети, водопровод, нефтепровод.
//!
//! Каждая сеть — связная область клеток с одинаковой инфраструктурой.
//! Клетка без сети — сама себе отдельная «сеть» (здания внутри одной большой
//! клетки делят ресурсы и без труб). Снабжение итеративное: здание, которому
//! не хватило ресурса, выключается, и расчёт повторяется до стабилизации.

use crate::defs::Infra;
use crate::state::{GameState, PlayerId};
use std::collections::{BTreeMap, HashMap, VecDeque};

/// Сколько сырья рудник добывает за ход.
pub const MINE_OUTPUT: i64 = 3;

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
    /// Очки исследований за ход.
    pub science: i64,
    pub population: i64,
    /// Сколько жителей вмещают дома и города.
    pub pop_capacity: i64,
    /// Рабочих нужно всем зданиям / занято в работающих.
    pub workers_needed: i64,
    pub workers_used: i64,
    /// Налоги с жителей (входят в income).
    pub taxes: i64,
    /// Доход от зданий (входит в income).
    pub buildings_income: i64,
    /// Содержание армии: по юнитам и надбавка за её размер (входят в upkeep).
    pub army_upkeep: i64,
    pub army_size_upkeep: i64,
    /// Изменение населения в конце хода.
    pub pop_growth: i64,
    /// Изменение запасов материалов за ход.
    pub materials: BTreeMap<crate::defs::Material, i64>,
    /// Продовольствие: выпуск и потребление (жители + войска) за ход.
    pub food_prod: i64,
    pub food_need: i64,
    /// Сводка по городам: жители, вместимость, работа, привлекательность.
    pub cities: BTreeMap<u32, crate::population::CityReport>,
    /// Выпуск и расход зданий по складам (город или общий склад).
    pub flows: Vec<crate::logistics::Flow>,
    /// Выпуск зданий (кроме еды), который грузовики везут от здания к мэрии города.
    pub hauls: Vec<(u32, crate::defs::Material, i64)>,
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
    /// Номер компоненты сети игрока для каждой клетки (учитываются только
    /// его коммуникации; клетка без них — отдельная компонента).
    pub fn network_components(&self, kind: Infra, player: PlayerId) -> Vec<u32> {
        let mine = |i: usize| self.map.tiles[i].has(kind) && self.map.tiles[i].infra_by() == Some(player);
        let n = self.map.tiles.len();
        let mut comp = vec![u32::MAX; n];
        let mut next = 0u32;
        for start in 0..n {
            if comp[start] != u32::MAX {
                continue;
            }
            comp[start] = next;
            if mine(start) {
                let mut q = VecDeque::from([start]);
                while let Some(i) = q.pop_front() {
                    for nh in self.map.hex_at(i).neighbors() {
                        if let Some(j) = self.map.index(nh) {
                            if comp[j] == u32::MAX && mine(j) {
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

    /// Какие клетки связаны своей дорогой с каким-либо своим городом.
    pub fn road_connected(&self, player: PlayerId) -> Vec<bool> {
        let mut seen = vec![false; self.map.tiles.len()];
        if self.players[player as usize].defeated {
            return seen;
        }
        let mut q = VecDeque::new();
        for b in self.buildings.values().filter(|b| b.owner == player && b.kind.is_city()) {
            if let Some(i) = self.map.index(b.hex) {
                seen[i] = true;
                q.push_back(i);
            }
        }
        while let Some(i) = q.pop_front() {
            for nh in self.map.hex_at(i).neighbors() {
                if let Some(j) = self.map.index(nh) {
                    if !seen[j] && self.map.tiles[j].has(Infra::Road) && self.map.tiles[j].infra_by() == Some(player) {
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
        let pc = self.network_components(Infra::PowerLine, player);
        let wc = self.network_components(Infra::WaterPipe, player);
        let oc = self.network_components(Infra::OilPipe, player);

        let war_economy = self.players[player as usize].war_economy;
        let mut bs: Vec<_> = self.buildings.values().filter(|b| b.owner == player).collect();
        // очередь снабжения: станции первыми, затем выбранный приоритет игрока
        let favored = self.players[player as usize].power_priority;
        let class = |k: crate::defs::BuildingKind| -> u8 {
            use crate::defs::BuildingKind as K;
            let d = k.def();
            if d.power_out > 0 || k.is_city() {
                0
            } else if d.housing > 0 {
                1
            } else if matches!(k, K::MilitaryBase | K::MissileSilo | K::Abm | K::Shipyard | K::MilitaryFactory | K::SupplyDepot | K::Bunker | K::Airfield | K::AirDefense | K::CoastalBattery) {
                3
            } else {
                2
            }
        };
        bs.sort_by_key(|b| {
            let c = class(b.kind);
            (c != 0, favored == 0 || c != favored, b.kind.def().priority, b.id)
        });
        let me = &self.players[player as usize];
        let gen_pct = if me.knows(crate::tech::Tech::PowerSystems) { 125 } else { 100 };
        let saving = me.knows(crate::tech::Tech::EnergySaving);
        let pout = |d: &crate::defs::BuildingDef| d.power_out * gen_pct / 100;
        let pin = |d: &crate::defs::BuildingDef| if saving { (d.power_in * 4 + 4) / 5 } else { d.power_in };
        let mut half = vec![false; bs.len()];
        let idx: Vec<usize> = bs.iter().map(|b| self.map.index(b.hex).unwrap_or(0)).collect();
        // каждое здание работает на свой город: рабочие — его жители
        let home: Vec<Option<u32>> = bs.iter().map(|b| if b.kind.is_city() { Some(b.id) } else { self.city_for(player, b.hex) }).collect();
        let city_pops = self.city_pops(player);
        let seat = self.seat_city(player);
        // склад, с которого берёт и куда кладёт здание: город или общий (None)
        let depot: Vec<Option<u32>> = home.iter().map(|h| h.filter(|c| Some(*c) != seat)).collect();
        let connected: Vec<bool> = bs.iter().zip(&idx).map(|(b, &i)| b.kind.is_city() || road[i]).collect();
        let mut active: Vec<bool> = connected.iter().zip(&bs).map(|(&c, b)| c && b.building == 0).collect();
        let mut reason: Vec<Option<&'static str>> = connected.iter().zip(&bs).map(|(&c, b)| if b.building > 0 { Some("Строится") } else { (!c).then_some("Нет дороги к мэрии") }).collect();

        for _ in 0..64 {
            let mut power: HashMap<u32, i32> = HashMap::new();
            let mut water: HashMap<u32, i32> = HashMap::new();
            let mut crude: HashMap<u32, i32> = HashMap::new();
            for (k, b) in bs.iter().enumerate().filter(|(k, _)| active[*k]) {
                let d = b.kind.def();
                let i = idx[k];
                // разрушенная наполовину электростанция даёт половину
                let po = if b.hp * 2 < d.hp && !b.kind.is_city() { pout(d) / 2 } else { pout(d) };
                *power.entry(pc[i]).or_default() += po;
                *water.entry(wc[i]).or_default() += d.water_out;
                *crude.entry(oc[i]).or_default() += d.crude_out;
            }
            let mut fuel = self.players[player as usize].fuel;
            let mut workers: BTreeMap<u32, i64> = city_pops.clone();
            let mut stateless = if city_pops.is_empty() { self.players[player as usize].population.max(0) } else { 0 };
            let mut stock = self.players[player as usize].stock;
            let mut locals: BTreeMap<u32, crate::defs::Stock> = self.buildings.values().filter(|b| b.owner == player && b.kind.is_city()).map(|b| (b.id, b.store)).collect();
            let mut changed = false;
            for (k, b) in bs.iter().enumerate() {
                if !active[k] {
                    continue;
                }
                let d = b.kind.def();
                let i = idx[k];
                let (p, w, c) = (power.entry(pc[i]).or_default(), water.entry(wc[i]).or_default(), crude.entry(oc[i]).or_default());
                // нехватка энергии: при хотя бы половине — работа на половинной мощности
                // сильно повреждённое (меньше половины прочности) работает вполсилы, пока не отремонтируют
                let wrecked = b.hp * 2 < d.hp && d.housing == 0 && !b.kind.is_city();
                half[k] = (*p < pin(d) && pin(d) > 0 && *p * 2 >= pin(d) && d.housing == 0) || wrecked;
                let need_p = if half[k] { (pin(d) + 1) / 2 } else { pin(d) };
                let lack = if *p < need_p {
                    Some("Нет энергии")
                } else if *w < d.water_in {
                    Some("Нет воды")
                } else if *c < d.crude_in {
                    Some("Нет нефти")
                } else if fuel < d.fuel_in {
                    Some("Нет топлива")
                } else if d.workers > 0 && home[k].map_or(stateless, |c| workers.get(&c).copied().unwrap_or(0)) < d.workers {
                    Some("Нет рабочих")
                } else if self.blockaded(b) {
                    Some("Блокада: у порта вражеский флот")
                } else if b.kind == crate::defs::BuildingKind::Mine && self.map.get(b.hex).and_then(|t| t.deposit.map(|d| t.mined >= d.capacity())).unwrap_or(false) {
                    Some("Залежь выработана")
                } else if let Some((m, _)) = d.io.iter().find(|(m, v)| {
                    // своё — со склада города; общий склад доступен, если город связан со столицей
                    let local = depot[k].map_or(0, |c| locals.get(&c).map_or(0, |s| s.get(*m)));
                    let national = if depot[k].is_none() || road[i] { stock.get(*m) } else { 0 };
                    *v < 0 && local + national < -v
                }) {
                    Some(match m {
                        crate::defs::Material::Ore => "Нет руды",
                        crate::defs::Material::Coal => "Нет угля",
                        crate::defs::Material::Uranium => "Нет урана",
                        crate::defs::Material::Steel => "Нет стали",
                        crate::defs::Material::Equipment => "Нет снаряжения",
                        crate::defs::Material::Food => "Нет еды",
                    })
                } else {
                    None
                };
                match lack {
                    None => {
                        *p -= need_p;
                        *w -= d.water_in;
                        *c -= d.crude_in;
                        fuel -= d.fuel_in;
                        match home[k] {
                            Some(c) => *workers.entry(c).or_default() -= d.workers,
                            None => stateless -= d.workers,
                        }
                        for (m, v) in d.io.iter().filter(|(_, v)| *v < 0) {
                            let v = &if half[k] { (*v - 1) / 2 } else { *v };
                            let from_local = match depot[k].and_then(|c| locals.get_mut(&c)) {
                                Some(s) => {
                                    let t = (-v).min(s.get(*m));
                                    s.add(*m, -t);
                                    t
                                }
                                None => 0,
                            };
                            stock.add(*m, -(-v - from_local));
                        }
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

        // НИИ: в городе без университета каждый следующий после третьего даёт вдвое меньше
        let mut labs_in: HashMap<Option<u32>, i64> = HashMap::new();
        let uni_in: Vec<Option<u32>> = bs.iter().enumerate().filter(|(k, b)| active[*k] && b.kind == crate::defs::BuildingKind::University).map(|(k, _)| home[k]).collect();
        for (k, b) in bs.iter().enumerate() {
            let d = b.kind.def();
            rep.workers_needed += d.workers;
            // вместимость: дом без энергии/воды — 40%, небоскрёб без лифтов — 20%
            let idle_pct = if b.kind == crate::defs::BuildingKind::Skyscraper { 20 } else { 40 };
            rep.pop_capacity += if active[k] { d.housing } else if connected[k] { d.housing * idle_pct / 100 } else { 0 };
            if active[k] {
                let hf = |x: i64| if half[k] { x / 2 } else { x };
                rep.workers_used += d.workers;
                for (m, v) in d.io.iter() {
                    // военная экономика: заводы выпускают больше снаряжения
                    let v = if *m == crate::defs::Material::Equipment && *v > 0 && war_economy { v * 3 / 2 } else { *v };
                    let v = if v > 0 { hf(v) } else if half[k] { (v - 1) / 2 } else { v };
                    *rep.materials.entry(*m).or_default() += v;
                    if v > 0 && *m != crate::defs::Material::Food && !b.kind.is_city() {
                        rep.hauls.push((b.id, *m, v));
                    } else {
                        rep.flows.push((depot[k], *m, v));
                    }
                }
                // рудник добывает то, что лежит в клетке
                if b.kind == crate::defs::BuildingKind::Mine {
                    if let Some(dep) = self.map.get(b.hex).and_then(|t| t.deposit) {
                        *rep.materials.entry(dep.material()).or_default() += hf(MINE_OUTPUT);
                        rep.hauls.push((b.id, dep.material(), hf(MINE_OUTPUT)));
                    }
                }
                rep.power_prod += if b.hp * 2 < d.hp && !b.kind.is_city() { pout(d) / 2 } else { pout(d) };
                rep.power_used += if half[k] { (pin(d) + 1) / 2 } else { pin(d) };
                rep.water_prod += d.water_out;
                rep.water_used += d.water_in;
                rep.crude_prod += d.crude_out;
                rep.crude_used += d.crude_in;
                rep.fuel_prod += d.fuel_out;
                rep.fuel_used += d.fuel_in;
                rep.income += hf(d.money);
                rep.buildings_income += hf(d.money);
                let mut sci = hf(d.science);
                if b.kind == crate::defs::BuildingKind::ResearchLab {
                    let n = labs_in.entry(home[k]).or_default();
                    *n += 1;
                    if *n > 3 && !uni_in.contains(&home[k]) {
                        sci /= 2;
                    }
                }
                rep.science += sci;
            } else if connected[k] {
                rep.income += d.money_idle;
                rep.buildings_income += d.money_idle;
            }
            let wrecked = bs[k].hp * 2 < bs[k].kind.def().hp && bs[k].kind.def().housing == 0 && !bs[k].kind.is_city();
            let r = if active[k] && half[k] { Some(if wrecked { "Половина мощности: здание разрушено наполовину" } else { "Половина мощности: мало энергии" }) } else { reason[k] };
            rep.status.insert(b.id, BuildingStatus { active: active[k], reason: r });
        }
        let pop = self.players[player as usize].population.max(0);
        rep.population = pop;
        // налоги: низкие 75%, обычные 100%, высокие 130%; военная экономика −20%;
        // жители захваченных городов платят по лояльности
        let tax = self.players[player as usize].tax;
        let loyal_pop: i64 = if city_pops.is_empty() {
            pop
        } else {
            city_pops.iter().map(|(id, v)| v * self.buildings.get(id).map_or(100, |b| b.loyalty.clamp(0, 100)) as i64 / 100).sum()
        };
        let mut taxes = loyal_pop * [75, 100, 130][tax.min(2) as usize] / 100;
        if war_economy {
            taxes = taxes * 4 / 5;
        }
        rep.taxes = taxes;
        rep.income += rep.taxes;
        // рост — по городам: у каждого своя вместимость и привлекательность
        rep.pop_growth = if pop < rep.pop_capacity {
            ((rep.pop_capacity - pop + 3) / 4).max(1)
        } else if pop > rep.pop_capacity {
            -((pop - rep.pop_capacity) / 2).max(1)
        } else {
            0
        };
        // продовольствие: каждые PEOPLE_PER_FOOD жителей и каждый юнит съедают 1 за ход
        let units = self.units.values().filter(|u| u.owner == player).count() as i64;
        rep.food_prod = rep.materials.get(&crate::defs::Material::Food).copied().unwrap_or(0);
        rep.food_need = (pop + crate::state::PEOPLE_PER_FOOD - 1) / crate::state::PEOPLE_PER_FOOD + units;
        *rep.materials.entry(crate::defs::Material::Food).or_default() -= rep.food_need;
        // рост только при сытости: еды не хватает и запасы малы — роста нет
        let net = rep.food_prod - rep.food_need;
        let hungry = net < 0 && self.players[player as usize].stock.food + net < 10;
        if !city_pops.is_empty() {
            rep.cities = self.city_reports(player, &rep.status, !hungry);
            rep.pop_growth = rep.cities.values().map(|c| c.growth).sum();
        }
        if hungry {
            rep.pop_growth = rep.pop_growth.min(0);
            for c in rep.cities.values_mut() {
                c.growth = c.growth.min(0);
            }
        }
        if self.players[player as usize].knows(crate::tech::Tech::Electronics) {
            rep.science = rep.science * 3 / 2;
        }
        // высокие налоги и военная экономика тормозят рост, низкие — ускоряют
        let adjust = |g: i64| {
            if g <= 0 {
                g
            } else if tax == 2 || war_economy {
                (g + 1) / 2
            } else if tax == 0 {
                g + 1
            } else {
                g
            }
        };
        if rep.cities.is_empty() {
            rep.pop_growth = adjust(rep.pop_growth);
        } else {
            for c in rep.cities.values_mut() {
                c.growth = adjust(c.growth);
            }
            rep.pop_growth = rep.cities.values().map(|c| c.growth).sum();
        }
        // содержание армии растёт быстрее её размера: большая армия разоряет
        let army: Vec<_> = self.units.values().filter(|u| u.owner == player).collect();
        let n = army.len() as i64;
        rep.army_upkeep = army.iter().map(|u| u.kind.def().upkeep).sum();
        rep.army_size_upkeep = n * n / 20;
        rep.upkeep = rep.army_upkeep + rep.army_size_upkeep;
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
        st.players[0].techs = crate::tech::Tech::ALL.into_iter().collect();
        st.players[0].stock.steel = 1000;
        st.players[0].population = 50;
        let ch = st.players[0].city_hall;
        let oil = ch.neighbor(5).neighbor(5);
        let mid = ch.neighbor(5);
        let pump_hex = ch.neighbor(2);
        // дороги + ЛЭП + трубы
        for h in [ch, mid, oil, pump_hex] {
            for k in Infra::ALL {
                let _ = st.exec(0, &Command::PlaceInfra { kind: k, hex: h });
            }
        }
        let b = |st: &mut GameState, kind, hex, slot| st.exec(0, &Command::PlaceBuilding { kind, hex, slot }).unwrap();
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
        st.exec(0, &Command::ClearInfra { hex: mid }).unwrap();
        let rep = st.economy(0);
        assert!(rep.status.values().filter(|s| !s.active).count() >= 1);
    }
}
