//! Механики поверх базовых правил: динамические ходы, исследования,
//! дипломатия, дочерние города, диверсии на коммуникациях, опорные пункты
//! и ядерное оружие.

use crate::command::GameEvent;
use crate::defs::{BuildingKind, Infra, UnitKind};
use crate::hex::Hex;
use crate::map::Slot;
use crate::state::*;
use crate::tech::Tech;

type R<T = ()> = Result<T, String>;

fn pair(a: PlayerId, b: PlayerId) -> (PlayerId, PlayerId) {
    (a.min(b), a.max(b))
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
        if self.winner.is_some() || pl.defeated {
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
        if self.winner.is_some() {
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

    pub(crate) fn new_round_pub(&mut self) -> Vec<GameEvent> {
        self.new_round()
    }

    /// Итоги хода игрока: доход, топливо, население, наука.
    fn settle(&mut self, p: PlayerId) -> Vec<GameEvent> {
        let rep = self.economy(p);
        let pl = &mut self.players[p as usize];
        pl.money += rep.money_delta();
        pl.fuel = (pl.fuel + rep.fuel_delta()).max(0);
        // голод: еды на складе и с полей не хватает — жители уходят, войска слабеют
        let food = pl.stock.food + rep.materials.get(&crate::defs::Material::Food).copied().unwrap_or(0);
        let mut famine = None;
        if food < 0 {
            let deficit = -food;
            let died = (deficit * PEOPLE_PER_FOOD).min(pl.population).max(1).min(pl.population.max(0));
            pl.population -= died;
            famine = Some((deficit, died));
        } else {
            pl.population = (pl.population + rep.pop_growth).max(0);
        }
        for (m, d) in rep.materials.iter() {
            pl.stock.add(*m, *d);
        }
        let mut ev = vec![GameEvent::TurnEnded { player: p, money: rep.money_delta(), fuel: rep.fuel_delta() }];
        if let Some((deficit, died)) = famine {
            for u in self.units.values_mut().filter(|u| u.owner == p) {
                u.hp = (u.hp - 1).max(1);
            }
            ev.push(GameEvent::Famine { player: p, deficit, died });
        }
        ev.extend(self.advance_research(p, rep.science));
        ev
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
                if self.winner.is_none() {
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
        !pl.knows(t) && t.def().requires.iter().all(|r| pl.knows(*r))
    }

    pub(crate) fn set_research(&mut self, p: PlayerId, t: Tech) -> R<Vec<GameEvent>> {
        if !self.can_research(p, t) {
            return Err("Это исследование пока недоступно".into());
        }
        self.players[p as usize].research = Some(t);
        Ok(vec![])
    }

    fn advance_research(&mut self, p: PlayerId, science: i64) -> Vec<GameEvent> {
        let pl = &mut self.players[p as usize];
        pl.science += science;
        let Some(t) = pl.research else { return vec![] };
        if pl.science < t.def().cost {
            return vec![];
        }
        pl.science -= t.def().cost;
        pl.techs.insert(t);
        pl.research = None;
        vec![GameEvent::TechLearned { player: p, tech: t }]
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
        if self.players[to as usize].ai {
            // ИИ соглашается, если его давно не атаковали
            let attacked = self.hostility.get(&format!("{me}-{to}")).is_some_and(|&t| self.turn.saturating_sub(t) < 10);
            return Ok(if attacked {
                vec![GameEvent::AllianceProposed { from: me, to }, GameEvent::AllianceDeclined { from: me, to }]
            } else {
                self.alliances.insert(pair(me, to));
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
        self.remove_unit(unit);
        let id = self.alloc_id();
        self.buildings.insert(id, Building { id, kind: BuildingKind::Town, owner: p, hex, slot: 0, hp: BuildingKind::Town.def().hp });
        let t = self.map.get_mut(hex).unwrap();
        t.slots = [Slot::Building(id); 6];
        if t.infra == 0 {
            t.infra_owner = Some(p);
        }
        t.infra |= Infra::Road.bit();
        self.recompute_territory();
        Ok(vec![GameEvent::CityFounded { player: p, hex }])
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
        if self.buildings.values().any(|b| b.owner == owner && b.kind.is_city() && self.map.dist(b.hex, u.hex) <= 1) {
            return Err("Коммуникации у самого города защищены".into());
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

    pub(crate) fn buy_nuke(&mut self, p: PlayerId) -> R<Vec<GameEvent>> {
        self.check_buy_nuke(p)?;
        let pl = &mut self.players[p as usize];
        pl.money -= NUKE_COST;
        pl.fuel -= NUKE_FUEL;
        pl.stock.add(crate::defs::Material::Uranium, -NUKE_URANIUM);
        pl.stock.add(crate::defs::Material::Steel, -NUKE_STEEL);
        pl.nukes += 1;
        Ok(vec![GameEvent::NukeBuilt { player: p }])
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

    pub fn check_launch(&self, p: PlayerId, target: Hex, force: bool) -> R<NukeBlast> {
        let pl = &self.players[p as usize];
        if pl.nukes == 0 {
            return Err("Нет ядерных ракет".into());
        }
        if pl.nuke_turn == self.turn {
            return Err("Не больше одного пуска за ход".into());
        }
        let idx = self.map.index(target).ok_or("За пределами карты")?;
        if !self.is_explored(p, idx) {
            return Err("Цель не разведана".into());
        }
        if !self.active_silos(p).iter().any(|s| self.map.dist(*s, target) <= NUKE_RANGE) {
            return Err(format!("Нет работающей шахты в радиусе {NUKE_RANGE} клеток"));
        }
        let blast = self.nuke_blast(p, target);
        if blast.hits_friends && !force {
            return Err(NEED_CONFIRM.into());
        }
        Ok(blast)
    }

    pub(crate) fn launch_nuke(&mut self, p: PlayerId, target: Hex, force: bool) -> R<Vec<GameEvent>> {
        let blast = self.check_launch(p, target, force)?;
        self.players[p as usize].nukes -= 1;
        self.players[p as usize].nuke_turn = self.turn;
        let mut ev = vec![GameEvent::NukeLaunched { player: p, target }];
        let mut defeated = Vec::new();
        for h in &blast.hexes {
            let slots = self.map.get(*h).unwrap().slots;
            for s in slots {
                match s {
                    Slot::Unit(id) => {
                        if let Some(u) = self.units.get(&id).cloned() {
                            self.note_attack(p, u.owner);
                            self.remove_unit(id);
                            ev.push(GameEvent::UnitDestroyed { owner: u.owner, kind: u.kind, hex: *h });
                        }
                    }
                    Slot::Building(id) => {
                        let Some(b) = self.buildings.get(&id).cloned() else { continue };
                        self.note_attack(p, b.owner);
                        // города выдерживают удар с тяжёлым уроном, остальное — в пыль
                        let dmg = if b.kind.is_city() { if *h == target { 45 } else { 25 } } else { 1000 };
                        if b.hp - dmg <= 0 {
                            self.remove_building(id);
                            ev.push(GameEvent::BuildingDestroyed { owner: b.owner, kind: b.kind, hex: *h });
                            if b.kind == BuildingKind::CityHall {
                                defeated.push(b.owner);
                            }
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
        }
        for d in defeated {
            ev.extend(self.defeat(d));
        }
        self.recompute_territory();
        Ok(ev)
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

    /// Цена за единицу на мировом рынке: покупка дороже, продажа дешевле.
    pub fn market_price(m: crate::defs::Material, buy: bool) -> i64 {
        if buy {
            (m.price() * MARKET_BUY + 99) / 100
        } else {
            (m.price() * MARKET_SELL / 100).max(1)
        }
    }

    /// Изменение денег от сделки на рынке (amount > 0 — покупка).
    pub fn check_market(&self, p: PlayerId, m: crate::defs::Material, amount: i64) -> R<i64> {
        if amount == 0 || amount.abs() > 500 {
            return Err("Неверное количество".into());
        }
        if m == crate::defs::Material::Uranium && amount > 0 {
            return Err("Уран на мировом рынке не продаётся".into());
        }
        let pl = &self.players[p as usize];
        if amount > 0 {
            let cost = Self::market_price(m, true) * amount;
            if pl.money < cost {
                return Err(format!("Нужно {cost} денег"));
            }
            Ok(-cost)
        } else {
            if pl.stock.get(m) < -amount {
                return Err(format!("На складе нет столько: {}", m.name()));
            }
            Ok(Self::market_price(m, false) * -amount)
        }
    }

    pub(crate) fn market(&mut self, p: PlayerId, m: crate::defs::Material, amount: i64) -> R<Vec<GameEvent>> {
        let money = self.check_market(p, m, amount)?;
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
