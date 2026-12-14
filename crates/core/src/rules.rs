//! Механики поверх базовых правил: динамические ходы, исследования,
//! дипломатия, дочерние города, диверсии на коммуникациях, опорные пункты
//! и ядерное оружие.

use crate::command::GameEvent;
use crate::defs::{BuildingKind, Infra, Material, UnitKind};
use crate::hex::Hex;
use crate::map::Slot;
use crate::state::*;
use crate::tech::Tech;

type R<T = ()> = Result<T, String>;

fn pair(a: PlayerId, b: PlayerId) -> (PlayerId, PlayerId) {
    (a.min(b), a.max(b))
}

/// Откуда летит ядерный удар.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Launcher {
    Silo,
    Submarine(u32),
    Bomber(u32),
}

/// Что заденет ядерный удар.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NukeBlast {
    pub hexes: Vec<Hex>,
    pub units: usize,
    pub buildings: usize,
    /// Задеты свои или союзные объекты — нужно подтверждение.
    pub hits_friends: bool,
}

impl GameState {
    // ---------- динамические ходы ----------

    /// Ходит за компьютер: настоящий ИИ или отключившийся человек.
    pub fn is_bot(&self, p: PlayerId) -> bool {
        self.players.get(p as usize).is_some_and(|pl| pl.ai || pl.away)
    }

    pub fn can_act(&self, p: PlayerId) -> bool {
        let Some(pl) = self.players.get(p as usize) else { return false };
        if self.is_over() || pl.defeated {
            return false;
        }
        if self.is_realtime() {
            return true;
        }
        if self.bots_phase {
            self.current == p && self.is_bot(p)
        } else {
            !self.is_bot(p) && !self.ready.get(p as usize).copied().unwrap_or(false)
        }
    }

    /// Люди, которые ещё не нажали «Готово».
    pub fn waiting_humans(&self) -> Vec<PlayerId> {
        (0..self.players.len() as PlayerId).filter(|&p| !self.players[p as usize].defeated && !self.is_bot(p) && !self.ready[p as usize]).collect()
    }

    /// Привести фазу хода в согласие с состоянием (после ухода/возврата игроков).
    pub fn sync_phase(&mut self) {
        self.ready.resize(self.players.len(), false);
        if self.is_over() {
            return;
        }
        if !self.bots_phase {
            let waiting = self.waiting_humans();
            if let Some(&p) = waiting.first() {
                self.current = p;
            } else {
                // последний ждавший ушёл — выполняем приказы и передаём ход ботам
                self.resolve_orders();
                for h in 0..self.players.len() as PlayerId {
                    if !self.players[h as usize].defeated && self.ready[h as usize] {
                        self.settle(h);
                    }
                }
                self.begin_bots(None);
            }
        } else if !self.is_bot(self.current) || self.players[self.current as usize].defeated {
            self.begin_bots(Some(self.current));
        }
    }

    /// Ход переходит к следующему компьютеру после `after` (или первому), иначе — новый круг.
    fn begin_bots(&mut self, after: Option<PlayerId>) -> Vec<GameEvent> {
        let start = after.map_or(0, |a| a as usize + 1);
        let next = (start..self.players.len()).find(|&i| !self.players[i].defeated && self.is_bot(i as PlayerId));
        match next {
            Some(b) => {
                self.bots_phase = true;
                self.current = b as PlayerId;
                vec![]
            }
            None => self.new_round(),
        }
    }

    pub(crate) fn settle_pub(&mut self, p: PlayerId) -> Vec<GameEvent> {
        self.settle(p)
    }

    #[cfg(test)]
    pub(crate) fn begin_bots_pub(&mut self) -> Vec<GameEvent> {
        self.begin_bots(None)
    }

    #[cfg(test)]
    pub(crate) fn repair_step_pub(&mut self, p: PlayerId) {
        self.repair_step(p)
    }

    pub(crate) fn new_round_pub(&mut self) -> Vec<GameEvent> {
        self.new_round()
    }

    /// Итоги хода игрока: доход, топливо, население, наука.
    fn settle(&mut self, p: PlayerId) -> Vec<GameEvent> {
        // стройки продвигаются
        for b in self.buildings.values_mut().filter(|b| b.owner == p && b.building > 0) {
            b.building -= 1;
        }
        // годовой бюджет: доходы, выпуск, еда, рост и наука — раз в год (в конце IV квартала);
        // в остальные ходы — только перевозки и ремонт
        if !self.budget_turn() {
            self.dispatch(p);
            self.repair_step(p);
            return vec![];
        }
        self.sync_city_pops(p);
        let rep = self.economy(p);
        let pl = &mut self.players[p as usize];
        pl.money += rep.money_delta();
        pl.fuel = (pl.fuel + rep.fuel_delta()).max(0);
        // товары — по складам: городские ждут отправки в столицу
        self.apply_flows(p, &rep.flows);
        self.haul(p, &rep.hauls);
        let pl = &mut self.players[p as usize];
        // голод: еды на общем складе не хватает — жители уходят, войска слабеют
        let food = pl.stock.food - rep.food_need;
        let mut famine = None;
        if food < 0 {
            let deficit = -food;
            let died = (deficit * PEOPLE_PER_FOOD).min(pl.population).max(1).min(pl.population.max(0));
            pl.population -= died;
            famine = Some((deficit, died));
        } else if rep.cities.is_empty() {
            pl.population = (pl.population + rep.pop_growth).max(0);
        }
        // по городам: рост каждого города, голод — поровну, затем переезды
        if !rep.cities.is_empty() {
            if famine.is_some() {
                let target = self.players[p as usize].population;
                let _ = target;
                self.sync_city_pops(p);
            } else {
                for (id, c) in &rep.cities {
                    if let Some(b) = self.buildings.get_mut(id) {
                        b.pop = (b.pop + c.growth).max(0);
                    }
                }
                self.total_from_cities(p);
            }
            let reps = self.economy(p).cities;
            self.migrate(p, &reps);
        }
        let pl = &mut self.players[p as usize];
        pl.stock.food = food.max(0);
        let mut ev = vec![GameEvent::TurnEnded { player: p, money: rep.money_delta(), fuel: rep.fuel_delta() }];
        if let Some((deficit, died)) = famine {
            for u in self.units.values_mut().filter(|u| u.owner == p) {
                u.hp = (u.hp - 1).max(1);
            }
            self.change_will(p, -5);
            ev.push(GameEvent::Famine { player: p, deficit, died });
        }
        ev.extend(self.overflow(p));
        self.dispatch(p);
        // залежи конечны: рудники выбирают запасы
        let mines: Vec<Hex> = self
            .buildings
            .values()
            .filter(|b| b.owner == p && b.kind == BuildingKind::Mine && rep.status.get(&b.id).is_some_and(|s| s.active))
            .map(|b| b.hex)
            .collect();
        for h in mines {
            if let Some(t) = self.map.get_mut(h) {
                let Some(dep) = t.deposit else { continue };
                let before = t.mined;
                t.mined = (t.mined + crate::economy::MINE_OUTPUT as u16).min(dep.capacity());
                if before < dep.capacity() && t.mined >= dep.capacity() {
                    ev.push(GameEvent::DepositExhausted { player: p, hex: h });
                }
            }
        }
        ev.extend(self.advance_research(p, rep.science));
        self.repair_step(p);
        ev
    }

    /// Ремонт: каждый ход +25% прочности за деньги и сталь; рядом враг — ремонт стоит.
    fn repair_step(&mut self, p: PlayerId) {
        let ids: Vec<u32> = self.buildings.values().filter(|b| b.owner == p && b.repairing).map(|b| b.id).collect();
        for id in ids {
            let Some(b) = self.buildings.get(&id) else { continue };
            let (kind, hex, max) = (b.kind, b.hex, b.kind.def().hp);
            if b.hp >= max {
                self.buildings.get_mut(&id).unwrap().repairing = false;
                continue;
            }
            let enemy_near = self.units.values().any(|u| u.aboard.is_none() && self.at_war(p, u.owner) && self.map.dist(u.hex, hex) <= 1);
            let (money, steel) = GameState::repair_step_cost(kind);
            let pl = &self.players[p as usize];
            if enemy_near || pl.money < money || pl.stock.get(Material::Steel) < steel {
                continue;
            }
            let pl = &mut self.players[p as usize];
            pl.money -= money;
            pl.stock.add(Material::Steel, -steel);
            let b = self.buildings.get_mut(&id).unwrap();
            b.hp = (b.hp + (max / 4).max(1)).min(max);
            if b.hp >= max {
                b.repairing = false;
            }
        }
    }

    pub(crate) fn end_turn(&mut self, p: PlayerId) -> Vec<GameEvent> {
        if self.bots_phase {
            let mut ev = self.settle(p);
            ev.extend(self.begin_bots(Some(p)));
            return ev;
        }
        self.ready[p as usize] = true;
        let mut ev = vec![GameEvent::PlayerReady { player: p }];
        match self.waiting_humans().first() {
            Some(&next) => self.current = next,
            None => {
                // все готовы: выполнить приказы, подвести итоги людей, затем боты
                ev.extend(self.resolve_orders());
                for h in 0..self.players.len() as PlayerId {
                    if !self.players[h as usize].defeated && self.ready[h as usize] {
                        ev.extend(self.settle(h));
                    }
                }
                if !self.is_over() {
                    ev.extend(self.begin_bots(None));
                }
            }
        }
        ev
    }

    fn new_round(&mut self) -> Vec<GameEvent> {
        self.turn += 1;
        self.bots_phase = false;
        self.ready = vec![false; self.players.len()];
        let mut ev = Vec::new();
        // заражение
        let mut hurt = Vec::new();
        for u in self.units.values() {
            if self.map.get(u.hex).is_some_and(|t| t.fallout > 0) {
                hurt.push(u.id);
            }
        }
        for id in hurt {
            let u = self.units.get_mut(&id).unwrap();
            u.hp -= 3;
            if u.hp <= 0 {
                let (owner, kind, hex) = (u.owner, u.kind, u.hex);
                self.remove_unit(id);
                ev.push(GameEvent::UnitDestroyed { owner, kind, hex });
            }
        }
        for t in self.map.tiles.iter_mut() {
            t.fallout = t.fallout.saturating_sub(1);
        }
        for p in 0..self.players.len() as PlayerId {
            if !self.players[p as usize].defeated {
                self.refresh_units(p);
            }
        }
        if !self.is_realtime() {
            ev.extend(self.move_convoys(1.0));
        }
        ev.extend(self.finish_projects());
        self.land_round();
        for p in 0..self.players.len() as PlayerId {
            if !self.players[p as usize].defeated {
                self.climate_attrition(p);
            }
        }
        ev.extend(self.naval_round());
        self.record_history();
        ev.extend(self.round_update());
        if self.is_over() {
            return ev;
        }
        for p in 0..self.players.len() as PlayerId {
            if !self.players[p as usize].defeated {
                ev.extend(self.planning_round(p));
            }
        }
        match self.waiting_humans().first() {
            Some(&p) => self.current = p,
            None => {
                // одни компьютеры — сразу их фаза
                if let Some(b) = (0..self.players.len()).find(|&i| !self.players[i].defeated) {
                    self.bots_phase = true;
                    self.current = b as PlayerId;
                }
            }
        }
        ev.push(GameEvent::TurnStarted { player: self.current, turn: self.turn });
        ev
    }

    /// Новый ход для войск игрока: очки хода и лечение у снабжения.
    fn refresh_units(&mut self, p: PlayerId) {
        let road = self.road_connected(p);
        let supply: Vec<(Hex, bool)> = self
            .buildings
            .values()
            .filter(|b| b.owner == p && matches!(b.kind, BuildingKind::SupplyDepot | BuildingKind::MilitaryBase | BuildingKind::Port))
            // опорному пункту нужна дорога; база и порт снабжают всегда
            .filter(|b| b.kind != BuildingKind::SupplyDepot || self.map.index(b.hex).is_some_and(|i| road[i]))
            .map(|b| (b.hex, b.kind == BuildingKind::Port))
            .collect();
        // лечение расходует снаряжение: 1 за каждые HEAL_AT_SUPPLY очков (корабли чинятся сталью)
        let mut equipment = self.players[p as usize].stock.equipment;
        let mut steel = self.players[p as usize].stock.steel;
        let mut ids: Vec<u32> = self.units.values().filter(|u| u.owner == p).map(|u| u.id).collect();
        // сначала самые раненые
        ids.sort_by_key(|id| self.units[id].hp * 100 / self.units[id].kind.def().hp.max(1));
        for id in ids {
            let u = self.units.get_mut(&id).unwrap();
            let d = u.kind.def();
            // сухопутные лечатся только в клетке опорного пункта или базы; корабли — у порта
            let at_supply = supply.iter().any(|(h, port)| *port == d.naval && self.map.dist(*h, u.hex) <= if d.naval { 1 } else { 0 });
            let pool = if d.naval { &mut steel } else { &mut equipment };
            if at_supply && u.hp < d.hp && *pool > 0 {
                u.hp = (u.hp + HEAL_AT_SUPPLY).min(d.hp);
                *pool -= 1;
            }
            u.moves = d.moves;
            u.attacked = false;
        }
        self.players[p as usize].stock.equipment = equipment;
        self.players[p as usize].stock.steel = steel;
        self.refresh_air(p);
    }

    #[cfg(test)]
    pub(crate) fn refresh_units_pub(&mut self, p: PlayerId) {
        self.refresh_units(p)
    }

    /// Лечится ли юнит в начале следующего хода (для подсказок).
    pub fn is_supplied(&self, unit_id: u32) -> bool {
        let Some(u) = self.units.get(&unit_id) else { return false };
        let road = self.road_connected(u.owner);
        let naval = u.kind.def().naval;
        self.buildings.values().any(|b| {
            b.owner == u.owner
                && if naval { b.kind == BuildingKind::Port } else { matches!(b.kind, BuildingKind::SupplyDepot | BuildingKind::MilitaryBase) }
                && self.map.dist(b.hex, u.hex) <= if naval { 1 } else { 0 }
                && (b.kind != BuildingKind::SupplyDepot || self.map.index(b.hex).is_some_and(|i| road[i]))
        })
    }

    // ---------- исследования ----------

    pub fn can_research(&self, p: PlayerId, t: Tech) -> bool {
        let pl = &self.players[p as usize];
        // бомба — только через атомный проект
        t != Tech::NuclearWeapons && !pl.knows(t) && t.def().requires.iter().all(|r| pl.knows(*r))
    }

    pub(crate) fn set_research(&mut self, p: PlayerId, t: Tech) -> R<Vec<GameEvent>> {
        self.toggle_research(p, t)
    }

    /// Цена исследования для игрока: дороже, если опережать своё время
    /// (+10% за год, до ×3), дешевле, если технологию уже знают другие
    /// (−20% за каждого, до −50%).
    pub fn research_cost(&self, p: PlayerId, t: Tech) -> i64 {
        let d = t.def();
        let ahead = d.year.saturating_sub(self.year()) as i64;
        let known = self.players.iter().filter(|o| o.id != p && !o.defeated && o.knows(t)).count() as i64;
        // отстающим дешевле: старая технология уже описана, её проще повторить
        let behind = self.year().saturating_sub(d.year) as i64;
        let mut c = d.cost * (100 + crate::balance::econ("tech_ahead_pct", 10) * ahead).min(300) / 100;
        c = c * (100 - crate::balance::econ("tech_behind_pct", 3) * behind).max(40) / 100;
        c = c * (100 - 20 * known).max(50) / 100;
        c.max(1)
    }

    fn advance_research(&mut self, p: PlayerId, science: i64) -> Vec<GameEvent> {
        let (science, mut done) = self.advance_parallel(p, science);
        if let Some(t) = self.players[p as usize].research {
            let cost = self.research_cost(p, t);
            let pl = &mut self.players[p as usize];
            pl.science += science;
            if pl.science >= cost {
                pl.science -= cost;
                pl.research = None;
                // следующее направление становится основным
                if !pl.parallel.is_empty() {
                    let n = pl.parallel.remove(0);
                    pl.research = Some(n);
                    pl.science += pl.progress.remove(&n).unwrap_or(0);
                }
                done.push(t);
            }
        } else {
            self.players[p as usize].science += science;
        }
        let mut ev = Vec::new();
        for t in done {
            let turn = self.turn;
            let pl = &mut self.players[p as usize];
            pl.techs.insert(t);
            pl.learned.insert(t, turn);
            match t {
                Tech::NuclearPower => self.first_in_world(p, &format!("{t:?}"), 20),
                Tech::Electronics | Tech::MissileDefense | Tech::JetAviation => self.first_in_world(p, &format!("{t:?}"), 10),
                _ => {}
            }
            ev.push(GameEvent::TechLearned { player: p, tech: t });
        }
        ev
    }

    // ---------- дипломатия ----------

    pub fn is_ally(&self, a: PlayerId, b: PlayerId) -> bool {
        a != b && self.alliances.contains(&pair(a, b))
    }

    pub(crate) fn note_attack(&mut self, attacker: PlayerId, target: PlayerId) {
        if attacker != target {
            self.hostility.insert(format!("{attacker}-{target}"), self.turn);
        }
    }

    fn check_other(&self, me: PlayerId, other: PlayerId) -> R {
        if other == me || (other as usize) >= self.players.len() || self.players[other as usize].defeated {
            return Err("Нет такого игрока".into());
        }
        Ok(())
    }

    pub(crate) fn propose_alliance(&mut self, me: PlayerId, to: PlayerId) -> R<Vec<GameEvent>> {
        self.check_other(me, to)?;
        if self.is_ally(me, to) {
            return Err("Вы уже союзники".into());
        }
        // встречное предложение — сразу союз
        if self.proposals.remove(&(to, me)) {
            self.alliances.insert(pair(me, to));
            return Ok(vec![GameEvent::AllianceFormed { a: me, b: to }]);
        }
        if self.at_war(me, to) && self.victory.realistic {
            return Err("Идёт война — сначала мир".into());
        }
        if self.players[me as usize].neutral || self.players[to as usize].neutral {
            return Err("Нейтральная держава не вступает в союзы".into());
        }
        if self.players[to as usize].ai {
            // ИИ решает по отношениям, доверию и своему характеру
            return Ok(if !crate::ai::accepts_alliance(self, to, me) {
                vec![GameEvent::AllianceProposed { from: me, to }, GameEvent::AllianceDeclined { from: me, to }]
            } else {
                self.alliances.insert(pair(me, to));
                self.add_relation(me, to, 20);
                vec![GameEvent::AllianceFormed { a: me, b: to }]
            });
        }
        self.proposals.insert((me, to));
        Ok(vec![GameEvent::AllianceProposed { from: me, to }])
    }

    pub(crate) fn answer_alliance(&mut self, me: PlayerId, from: PlayerId, accept: bool) -> R<Vec<GameEvent>> {
        if !self.proposals.remove(&(from, me)) {
            return Err("Предложения нет".into());
        }
        if accept {
            self.alliances.insert(pair(me, from));
            self.add_relation(me, from, 20);
            Ok(vec![GameEvent::AllianceFormed { a: from, b: me }])
        } else {
            Ok(vec![GameEvent::AllianceDeclined { from, to: me }])
        }
    }

    pub(crate) fn break_alliance(&mut self, me: PlayerId, with: PlayerId) -> R<Vec<GameEvent>> {
        self.check_other(me, with)?;
        self.proposals.remove(&(me, with));
        if !self.alliances.remove(&pair(me, with)) {
            return Err("Союза нет".into());
        }
        self.add_relation(me, with, -25);
        Ok(vec![GameEvent::AllianceBroken { by: me, with }])
    }

    // ---------- дочерние города ----------

    pub fn check_found_city(&self, p: PlayerId, unit: u32) -> R<Hex> {
        let u = self.units.get(&unit).ok_or("Нет такого юнита")?;
        if u.owner != p || u.kind != UnitKind::Settlers {
            return Err("Города основывают только колонисты".into());
        }
        if u.moves <= 0 {
            return Err("Нет очков хода".into());
        }
        let t = self.map.get(u.hex).ok_or("За пределами карты")?;
        if !t.terrain.buildable() || t.fallout > 0 {
            return Err("Здесь нельзя строить город".into());
        }
        if self.foreign_buildings(p, u.hex) {
            return Err("В клетке чужие постройки".into());
        }
        if self.buildings.values().any(|b| b.kind.is_city() && self.map.dist(b.hex, u.hex) < CITY_SPACING) {
            return Err(format!("Слишком близко к другому городу (нужно {CITY_SPACING} клетки)"));
        }
        if t.slots.iter().any(|s| !matches!(s, Slot::Empty) && *s != Slot::Unit(unit)) {
            return Err("Клетка должна быть пустой".into());
        }
        Ok(u.hex)
    }

    pub(crate) fn found_city(&mut self, p: PlayerId, unit: u32) -> R<Vec<GameEvent>> {
        let hex = self.check_found_city(p, unit)?;
        let settlers = self.units[&unit].kind.def().recruits;
        self.remove_unit(unit);
        self.sync_city_pops(p);
        let id = self.alloc_id();
        // колонисты и есть первые жители города
        let name = crate::terrain::city_name(self.seed, id);
        self.buildings.insert(id, Building { id, kind: BuildingKind::Town, owner: p, hex, slot: 0, hp: BuildingKind::Town.def().hp, pop: settlers, loyalty: 100, store: crate::defs::Stock::default(), name, rally: None, produce: None, repairing: false, building: 0 });
        self.survey_area(p, hex, TOWN_RADIUS);
        self.players[p as usize].population += settlers;
        let t = self.map.get_mut(hex).unwrap();
        t.slots = [Slot::Building(id); 6];
        if t.infra == 0 {
            t.infra_owner = Some(p);
        }
        t.infra |= Infra::Road.bit();
        self.recompute_territory();
        let mut ev = vec![GameEvent::CityFounded { player: p, hex }];
        // правительство в изгнании получает новую (временную) столицу
        let seat = self.players[p as usize].city_hall;
        if self.victory.realistic && !self.building_at(seat, 0).is_some_and(|b| b.owner == p && b.kind.is_city()) {
            let turn = self.turn;
            let pl = &mut self.players[p as usize];
            pl.city_hall = hex;
            pl.temp_since = Some(turn);
            pl.capital_moved = turn;
            ev.push(GameEvent::CapitalMoved { player: p, hex });
        }
        Ok(ev)
    }

    // ---------- диверсии на коммуникациях ----------

    /// Юнит может уничтожить чужие коммуникации в своей клетке
    /// (кроме клеток прямо у чужих городов).
    pub fn check_sabotage(&self, p: PlayerId, unit: u32) -> R<Hex> {
        let u = self.units.get(&unit).ok_or("Нет такого юнита")?;
        if u.owner != p {
            return Err("Это не ваш юнит".into());
        }
        if u.attacked || u.moves <= 0 {
            return Err("Юнит уже действовал".into());
        }
        let t = self.map.get(u.hex).ok_or("За пределами карты")?;
        let owner = t.infra_by().ok_or("Здесь нет коммуникаций")?;
        if owner == p {
            return Err("Это ваши коммуникации".into());
        }
        if u.kind != UnitKind::Saboteur && self.buildings.values().any(|b| b.owner == owner && b.kind.is_city() && self.map.dist(b.hex, u.hex) <= 1) {
            return Err("Коммуникации у самого города защищены".into());
        }
        if self.victory.realistic && !self.at_war(p, owner) {
            return Err("Диверсии — только против тех, с кем идёт война".into());
        }
        Ok(u.hex)
    }

    pub(crate) fn sabotage(&mut self, p: PlayerId, unit: u32) -> R<Vec<GameEvent>> {
        let hex = self.check_sabotage(p, unit)?;
        let t = self.map.get_mut(hex).unwrap();
        let owner = t.infra_by().unwrap();
        t.infra = 0;
        t.infra_owner = None;
        let u = self.units.get_mut(&unit).unwrap();
        u.attacked = true;
        u.moves = 0;
        self.note_attack(p, owner);
        Ok(vec![GameEvent::InfraDestroyed { by: p, owner, hex }])
    }

    // ---------- ядерное оружие ----------

    fn active_silos(&self, p: PlayerId) -> Vec<Hex> {
        let rep = self.economy(p);
        self.buildings
            .values()
            .filter(|b| b.owner == p && b.kind == BuildingKind::MissileSilo && rep.status.get(&b.id).is_some_and(|s| s.active))
            .map(|b| b.hex)
            .collect()
    }

    pub fn check_buy_nuke(&self, p: PlayerId) -> R {
        let pl = &self.players[p as usize];
        if !pl.knows(Tech::NuclearWeapons) {
            return Err("Нужно исследование «Ядерное оружие»".into());
        }
        if self.active_silos(p).is_empty() {
            return Err("Нужна работающая ракетная шахта".into());
        }
        if pl.money < NUKE_COST || pl.fuel < NUKE_FUEL || pl.stock.uranium < NUKE_URANIUM || pl.stock.steel < NUKE_STEEL {
            return Err(format!("Нужно {NUKE_COST} денег, {NUKE_FUEL} топлива, {NUKE_URANIUM} урана и {NUKE_STEEL} стали"));
        }
        Ok(())
    }

    /// Ракета собирается несколько ходов.
    pub(crate) fn buy_nuke(&mut self, p: PlayerId) -> R<Vec<GameEvent>> {
        self.check_buy_nuke(p)?;
        let ready = self.turn + NUKE_ASSEMBLY;
        let pl = &mut self.players[p as usize];
        pl.money -= NUKE_COST;
        pl.fuel -= NUKE_FUEL;
        pl.stock.add(crate::defs::Material::Uranium, -NUKE_URANIUM);
        pl.stock.add(crate::defs::Material::Steel, -NUKE_STEEL);
        pl.assembling.push(ready);
        Ok(vec![])
    }

    pub fn nuke_blast(&self, p: PlayerId, target: Hex) -> NukeBlast {
        let mut b = NukeBlast { hexes: target.range(1).filter(|h| self.map.get(*h).is_some()).collect(), ..Default::default() };
        let friend = |o: PlayerId| o == p || self.is_ally(o, p);
        for h in &b.hexes {
            for s in self.map.get(*h).unwrap().slots {
                match s {
                    Slot::Unit(id) => {
                        b.units += 1;
                        b.hits_friends |= friend(self.units[&id].owner);
                    }
                    Slot::Building(id) => {
                        b.buildings += 1;
                        b.hits_friends |= friend(self.buildings[&id].owner);
                    }
                    Slot::Empty => {}
                }
            }
        }
        b.buildings = b.buildings.min(b.hexes.len() * 6);
        b
    }

    /// Чьи объекты задевает удар (кроме самого стреляющего).
    fn blast_owners(&self, p: PlayerId, hexes: &[Hex]) -> Vec<PlayerId> {
        let mut out: Vec<PlayerId> = hexes
            .iter()
            .filter_map(|h| self.map.get(*h))
            .flat_map(|t| t.slots)
            .filter_map(|s| match s {
                Slot::Unit(id) => self.units.get(&id).map(|u| u.owner),
                Slot::Building(id) => self.buildings.get(&id).map(|b| b.owner),
                Slot::Empty => None,
            })
            .filter(|o| *o != p)
            .collect();
        out.sort();
        out.dedup();
        out
    }

    pub fn check_launch(&self, p: PlayerId, target: Hex, force: bool) -> R<NukeBlast> {
        let pl = &self.players[p as usize];
        if pl.nukes == 0 {
            return Err(if pl.assembling.is_empty() { "Нет ядерных ракет".into() } else { "Ракета ещё собирается".into() });
        }
        if pl.nuke_turn == self.turn {
            return Err("Не больше одного пуска за ход".into());
        }
        let idx = self.map.index(target).ok_or("За пределами карты")?;
        if !self.is_explored(p, idx) {
            return Err("Цель не разведана".into());
        }
        if self.launch_from(p, target).is_none() {
            return Err(format!("Нет работающей шахты в радиусе {NUKE_RANGE} клеток, подлодки рядом или бомбардировщика в радиусе"));
        }
        let blast = self.nuke_blast(p, target);
        if blast.hits_friends && !force {
            return Err(NEED_CONFIRM.into());
        }
        for o in self.blast_owners(p, &blast.hexes) {
            self.check_hostile_act(p, o, force)?;
        }
        Ok(blast)
    }

    /// Системы ПРО, прикрывающие клетку: (владелец, сколько систем).
    pub fn abm_cover(&self, attacker: PlayerId, target: Hex) -> Option<(PlayerId, usize)> {
        let mut by: std::collections::BTreeMap<PlayerId, usize> = Default::default();
        let mut reps: std::collections::BTreeMap<PlayerId, crate::economy::EconomyReport> = Default::default();
        for b in self.buildings.values().filter(|b| b.kind == BuildingKind::Abm && b.owner != attacker && !self.is_ally(b.owner, attacker)) {
            if self.map.dist(b.hex, target) > ABM_RADIUS {
                continue;
            }
            let rep = reps.entry(b.owner).or_insert_with(|| self.economy(b.owner));
            if rep.status.get(&b.id).is_some_and(|s| s.active) {
                *by.entry(b.owner).or_default() += 1;
            }
        }
        by.into_iter().max_by_key(|(o, n)| (*n, std::cmp::Reverse(*o)))
    }

    /// Шанс перехвата сейчас: 1 − (1 − p)^n, с накоплением промахов (PRD).
    pub fn intercept_chance(&self, defender: PlayerId, systems: usize) -> f64 {
        let nominal = 1.0 - (1.0 - ABM_CHANCE).powi(systems as i32);
        let c = crate::war::prd_c(nominal);
        (c * (self.players[defender as usize].abm_fails as f64 + 1.0)).min(1.0)
    }

    pub(crate) fn roll_pub(&mut self) -> f64 {
        self.roll()
    }

    fn roll(&mut self) -> f64 {
        self.rolls = self.rolls.wrapping_add(1);
        let mut r = crate::rng::Rng::new(self.rolls ^ (self.turn as u64) << 32 ^ self.next_id as u64);
        r.f32() as f64
    }

    pub(crate) fn launch_nuke(&mut self, p: PlayerId, target: Hex, force: bool) -> R<Vec<GameEvent>> {
        self.check_launch(p, target, force)?;
        self.players[p as usize].nukes -= 1;
        self.players[p as usize].nuke_turn = self.turn;
        if let Some(Launcher::Bomber(b)) = self.launch_from(p, target) {
            // бомбардировщик могут сбить: ПРО против него бессильна, работает ПВО
            self.units.get_mut(&b).unwrap().attacked = true;
            if let Some(by) = self.air_intercept(p, target) {
                self.remove_unit(b);
                self.on_unit_lost(p, crate::defs::UnitKind::Bomber, Some(by), None);
                return Ok(vec![GameEvent::PlaneShotDown { owner: p, by, kind: crate::defs::UnitKind::Bomber, hex: target }]);
            }
            return Ok(self.strike(p, target, true, false));
        }
        Ok(self.strike(p, target, true, true))
    }

    /// Чем нанести удар: шахта, ракетный подводный крейсер, бомбардировщик.
    pub fn launch_from(&self, p: PlayerId, target: Hex) -> Option<Launcher> {
        if self.active_silos(p).iter().any(|s| self.map.dist(*s, target) <= NUKE_RANGE) {
            return Some(Launcher::Silo);
        }
        if let Some(s) = self.units.values().find(|u| u.owner == p && u.kind == crate::defs::UnitKind::Ssbn && self.map.dist(u.hex, target) <= 10) {
            return Some(Launcher::Submarine(s.id));
        }
        self.nuke_bomber(p, target).map(Launcher::Bomber)
    }

    /// Полёт ракеты: перехват ПРО, взрыв, ответный удар.
    fn strike(&mut self, p: PlayerId, target: Hex, allow_retaliation: bool, abm: bool) -> Vec<GameEvent> {
        let mut ev = vec![GameEvent::NukeLaunched { player: p, target }];
        let blast = self.nuke_blast(p, target);
        let victims = self.blast_owners(p, &blast.hexes);
        for &o in &victims {
            ev.extend(self.open_hostilities(p, o));
        }
        // ПРО
        if let Some((def, n)) = self.abm_cover(p, target).filter(|_| abm) {
            let chance = self.intercept_chance(def, n);
            if self.roll() < chance {
                self.players[def as usize].abm_fails = 0;
                ev.push(GameEvent::NukeIntercepted { owner: def, target });
                return ev;
            }
            self.players[def as usize].abm_fails += 1;
        }
        // ответный удар по предупреждению: кто может ответить — решается до взрыва
        let seat = self.players[p as usize].city_hall;
        let retaliator = if allow_retaliation {
            victims.iter().copied().find(|&o| !self.players[o as usize].defeated && self.players[o as usize].nukes > 0 && !self.is_ally(o, p) && self.launch_from(o, seat).is_some())
        } else {
            None
        };
        // мир осуждает ядерный удар
        if !self.firsts.contains("nuke_used") {
            self.firsts.insert("nuke_used".into());
        }
        self.add_relation_all_pub(p, -20);
        self.add_trust_pub(p, -20);
        for &o in &victims {
            self.firsts.insert(format!("nuked:{p}-{o}"));
            self.add_relation_pub(p, o, -60);
            self.change_will(o, -20);
            self.note_attack(p, o);
        }
        let mut city_hit = Vec::new();
        for h in &blast.hexes {
            let mut slots = self.map.get(*h).unwrap().slots.to_vec();
            // город занимает все 6 слотов — бьём его один раз
            slots.dedup();
            for s in slots {
                match s {
                    Slot::Unit(id) => {
                        if let Some(u) = self.units.get(&id).cloned() {
                            self.remove_unit(id);
                            self.on_unit_lost(u.owner, u.kind, Some(p), None);
                            ev.push(GameEvent::UnitDestroyed { owner: u.owner, kind: u.kind, hex: *h });
                        }
                    }
                    Slot::Building(id) => {
                        let Some(b) = self.buildings.get(&id).cloned() else { continue };
                        if b.kind.is_city() && !city_hit.contains(&(b.owner, b.id)) {
                            city_hit.push((b.owner, b.id));
                        }
                        // города выдерживают удар с тяжёлым уроном, остальное — в пыль
                        let dmg = if b.kind.is_city() { if *h == target { 45 } else { 25 } } else { 1000 };
                        if b.hp - dmg <= 0 {
                            self.remove_building(id);
                            ev.push(GameEvent::BuildingDestroyed { owner: b.owner, kind: b.kind, hex: *h });
                            ev.extend(self.on_building_lost(&b, Some(p)));
                        } else {
                            self.buildings.get_mut(&id).unwrap().hp -= dmg;
                        }
                    }
                    Slot::Empty => {}
                }
            }
            let t = self.map.get_mut(*h).unwrap();
            if !t.slots.iter().any(|s| matches!(s, Slot::Building(_))) {
                t.infra = 0;
                t.infra_owner = None;
            }
            t.fallout = FALLOUT_TURNS;
            t.scar = 20;
        }
        // удар по городу уносит половину его жителей
        for (o, id) in city_hit {
            self.sync_city_pops(o);
            if let Some(b) = self.buildings.get_mut(&id) {
                b.pop -= b.pop.max(0) / 2;
                self.total_from_cities(o);
            }
        }
        self.recompute_territory();
        // ответный удар: у жертвы была готовая ракета и шахта, достающая до столицы агрессора
        if let Some(o) = retaliator {
            if !self.players[o as usize].defeated && !self.players[p as usize].defeated && self.players[o as usize].nukes > 0 {
                self.players[o as usize].nukes -= 1;
                self.players[o as usize].nuke_turn = self.turn;
                ev.push(GameEvent::NukeRetaliation { player: o, target: seat });
                ev.extend(self.strike(o, seat, false, true));
            }
        }
        ev
    }

    // ---------- границ нет (с 0.10) ----------
    // Команды присоединения/отказа/захвата оставлены ради старых сохранений и протокола.

    pub fn check_claim(&self, _p: PlayerId, _hex: Hex) -> R<i64> {
        Err("Границ в игре больше нет: стройте рядом со своими городами".into())
    }

    pub(crate) fn claim_tile(&mut self, p: PlayerId, hex: Hex) -> R<Vec<GameEvent>> {
        self.check_claim(p, hex).map(|_| vec![])
    }

    pub fn check_release(&self, _p: PlayerId, _hex: Hex) -> R {
        Err("Границ в игре больше нет".into())
    }

    pub(crate) fn release_tile(&mut self, p: PlayerId, hex: Hex) -> R<Vec<GameEvent>> {
        self.check_release(p, hex).map(|_| vec![])
    }

    pub fn check_capture(&self, _p: PlayerId, _unit: u32) -> R<Hex> {
        Err("Границ в игре больше нет — постройки противника можно только разрушить".into())
    }

    pub(crate) fn capture(&mut self, p: PlayerId, unit: u32) -> R<Vec<GameEvent>> {
        self.check_capture(p, unit).map(|_| vec![])
    }

    // ---------- торговля ----------

    /// Базовая цена за единицу на мировом рынке при обычном спросе:
    /// покупка дороже, продажа дешевле.
    pub fn market_price(m: crate::defs::Material, buy: bool) -> i64 {
        if buy {
            (m.price() * MARKET_BUY + 99) / 100
        } else {
            (m.price() * MARKET_SELL / 100).max(1)
        }
    }

    /// Текущий уровень цены материала, % от обычного (спрос и предложение).
    pub fn market_level(&self, m: crate::defs::Material) -> i32 {
        self.market.get(&m).copied().unwrap_or(100)
    }

    /// Сколько стоит сделка на рынке сейчас: цена сдвигается по ходу сделки
    /// (крупная покупка дорожает, распродажа дешевеет).
    pub fn market_deal(&self, m: crate::defs::Material, amount: i64) -> (i64, i32) {
        let lvl = self.market_level(m) as i64;
        let shift = amount * 2 / 5;
        let after = (lvl + shift).clamp(40, 250);
        let mid = (lvl + after) / 2;
        let unit = Self::market_price(m, amount > 0);
        ((unit * mid * amount.abs() + 50) / 100, after as i32)
    }

    /// Изменение денег от сделки на рынке (amount > 0 — покупка).
    pub fn check_market(&self, p: PlayerId, m: crate::defs::Material, amount: i64) -> R<i64> {
        if amount == 0 || amount.abs() > 500 {
            return Err("Неверное количество".into());
        }
        if m == crate::defs::Material::Uranium && amount > 0 {
            return Err("Уран на мировом рынке не продаётся".into());
        }
        if self.sanctioned(p) {
            return Err("Санкции: мировой рынок закрыт".into());
        }
        let pl = &self.players[p as usize];
        let (sum, _) = self.market_deal(m, amount);
        if amount > 0 {
            if pl.money < sum {
                return Err(format!("Нужно {sum} денег"));
            }
            if pl.stock.get(m) + amount > self.national_cap(p) {
                return Err("Общий склад полон — постройте склад у столицы".into());
            }
            Ok(-sum)
        } else {
            if pl.stock.get(m) < -amount {
                return Err(format!("На складе нет столько: {}", m.name()));
            }
            Ok(sum.max(1))
        }
    }

    pub(crate) fn market(&mut self, p: PlayerId, m: crate::defs::Material, amount: i64) -> R<Vec<GameEvent>> {
        let money = self.check_market(p, m, amount)?;
        let (_, after) = self.market_deal(m, amount);
        self.market.insert(m, after);
        let pl = &mut self.players[p as usize];
        pl.money += money;
        pl.stock.add(m, amount);
        Ok(vec![])
    }

    fn has_goods(&self, p: PlayerId, stock: &crate::defs::Stock, money: i64) -> bool {
        let pl = &self.players[p as usize];
        pl.money >= money && crate::defs::Material::ALL.iter().all(|m| pl.stock.get(*m) >= stock.get(*m))
    }

    pub(crate) fn offer_trade(&mut self, me: PlayerId, to: PlayerId, offer: TradeOffer) -> R<Vec<GameEvent>> {
        self.check_other(me, to)?;
        let neg = |s: &crate::defs::Stock| crate::defs::Material::ALL.iter().any(|m| s.get(*m) < 0);
        if self.victory.realistic && self.at_war(me, to) {
            return Err("С врагом не торгуют".into());
        }
        if self.sanctioned(me) || self.sanctioned(to) {
            return Err("Санкции: торговля запрещена".into());
        }
        if offer.is_empty() || neg(&offer.give) || neg(&offer.get) || offer.give_money < 0 || offer.get_money < 0 {
            return Err("Пустое или неверное предложение".into());
        }
        if !self.has_goods(me, &offer.give, offer.give_money) {
            return Err("У вас нет того, что вы предлагаете".into());
        }
        self.trades.insert(format!("{me}-{to}"), offer);
        Ok(vec![GameEvent::TradeOffered { from: me, to }])
    }

    pub(crate) fn answer_trade(&mut self, me: PlayerId, from: PlayerId, accept: bool) -> R<Vec<GameEvent>> {
        let offer = self.trades.remove(&format!("{from}-{me}")).ok_or("Предложения нет")?;
        if !accept {
            return Ok(vec![GameEvent::TradeDeclined { from, to: me }]);
        }
        if !self.has_goods(from, &offer.give, offer.give_money) {
            return Err("У предлагающего уже нет обещанного".into());
        }
        if !self.has_goods(me, &offer.get, offer.get_money) {
            return Err("У вас нет того, что просят взамен".into());
        }
        for m in crate::defs::Material::ALL {
            let (g, r) = (offer.give.get(m), offer.get.get(m));
            self.players[from as usize].stock.add(m, r - g);
            self.players[me as usize].stock.add(m, g - r);
        }
        self.players[from as usize].money += offer.get_money - offer.give_money;
        self.players[me as usize].money += offer.give_money - offer.get_money;
        self.add_relation_pub(from, me, 4);
        Ok(vec![GameEvent::TradeDone { from, to: me }])
    }

    // ---------- флот: посадка и высадка ----------

    pub fn check_embark(&self, p: PlayerId, unit: u32, transport: u32) -> R {
        let u = self.units.get(&unit).ok_or("Нет такого юнита")?;
        let t = self.units.get(&transport).ok_or("Нет такого корабля")?;
        if u.owner != p || t.owner != p {
            return Err("Не ваши юниты".into());
        }
        if u.kind.def().naval || u.aboard.is_some() {
            return Err("Садятся только сухопутные юниты".into());
        }
        if t.kind.def().capacity == 0 {
            return Err("Это не транспорт".into());
        }
        if t.cargo.len() >= t.kind.def().capacity {
            return Err("Транспорт заполнен".into());
        }
        if self.map.dist(u.hex, t.hex) > 1 {
            return Err("Транспорт должен стоять рядом".into());
        }
        if u.moves <= 0 {
            return Err("Нет очков хода".into());
        }
        Ok(())
    }

    pub(crate) fn embark(&mut self, p: PlayerId, unit: u32, transport: u32) -> R<Vec<GameEvent>> {
        self.check_embark(p, unit, transport)?;
        let (h, k) = (self.units[&unit].hex, self.units[&unit].slot);
        if self.map.get(h).is_some_and(|t| t.slots[k as usize] == Slot::Unit(unit)) {
            self.map.get_mut(h).unwrap().slots[k as usize] = Slot::Empty;
        }
        let th = self.units[&transport].hex;
        let u = self.units.get_mut(&unit).unwrap();
        u.aboard = Some(transport);
        u.hex = th;
        u.moves = 0;
        self.units.get_mut(&transport).unwrap().cargo.push(unit);
        Ok(vec![])
    }

    pub fn check_disembark(&self, p: PlayerId, unit: u32, hex: Hex, slot: usize) -> R {
        let u = self.units.get(&unit).ok_or("Нет такого юнита")?;
        if u.owner != p {
            return Err("Это не ваш юнит".into());
        }
        let tr = u.aboard.ok_or("Юнит не на борту")?;
        let t = &self.units[&tr];
        if self.map.dist(t.hex, hex) > 1 {
            return Err("Высадка только на соседнюю клетку".into());
        }
        let tile = self.map.get(hex).ok_or("За пределами карты")?;
        if tile.terrain.move_cost().is_none() {
            return Err("Высадка только на сушу".into());
        }
        if !self.is_realtime() && (slot >= 6 || tile.slots[slot] != Slot::Empty) {
            return Err("Клетка занята".into());
        }
        if self.has_enemy_unit(hex, p) {
            return Err("Там враг".into());
        }
        Ok(())
    }

    pub(crate) fn disembark(&mut self, p: PlayerId, unit: u32, hex: Hex, slot: u8) -> R<Vec<GameEvent>> {
        self.check_disembark(p, unit, hex, slot as usize)?;
        let tr = self.units[&unit].aboard.unwrap();
        self.units.get_mut(&tr).unwrap().cargo.retain(|c| *c != unit);
        let turn = self.turn;
        let u = self.units.get_mut(&unit).unwrap();
        u.aboard = None;
        u.hex = hex;
        u.slot = slot;
        u.moves = 0;
        u.entered = turn;
        u.landed = turn;
        if self.is_realtime() {
            let (x, y) = hex.to_pixel(1.0);
            let u = self.units.get_mut(&unit).unwrap();
            u.pos = Some((x, y));
            u.path.clear();
            u.goal = None;
        } else {
            self.map.get_mut(hex).unwrap().slots[slot as usize] = Slot::Unit(unit);
        }
        Ok(vec![])
    }
}
