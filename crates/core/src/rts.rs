//! Режим реального времени (RTS).
//!
//! Юниты не привязаны к слотам: у них есть точка на карте и путь по клеткам,
//! движение занимает время (скорость зависит от юнита и местности). Бой
//! автоматический: юнит бьёт ближайшего врага в радиусе с перезарядкой,
//! приказ «атаковать» заставляет догнать цель. Экономика считается циклами.

use crate::command::GameEvent;
use crate::defs::{Infra, Terrain};
use crate::hex::Hex;
use crate::state::*;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

type R<T = ()> = Result<T, String>;

/// Длина цикла экономики (секунд) — аналог хода.
pub const ROUND_SECS: f32 = 20.0;
/// Как часто думают боты (секунд).
pub const BOT_SECS: f32 = 5.0;
/// Перезарядка между выстрелами (секунд).
pub const COOLDOWN_SECS: f32 = 2.5;
/// Скорость: клеток в секунду на единицу (очки хода / стоимость клетки).
pub const SPEED: f32 = 0.22;
/// Развёртывание после остановки: первый выстрел не раньше чем через столько секунд.
pub const DEPLOY_SECS: f32 = 0.6;

fn hex_xy(h: Hex) -> (f32, f32) {
    h.to_pixel(1.0)
}

impl GameState {
    pub fn is_realtime(&self) -> bool {
        self.mode == GameMode::RealTime
    }

    /// Ширина карты в мировых единицах (для глобуса).
    fn world_w(&self) -> f32 {
        self.map.width as f32 * 3f32.sqrt()
    }

    /// Точка `p`, сдвинутая на копию глобуса, ближайшую к `near`.
    fn near_copy(&self, p: (f32, f32), near: (f32, f32)) -> (f32, f32) {
        if !self.map.wrap {
            return p;
        }
        let w = self.world_w();
        let k = ((near.0 - p.0) / w).round();
        (p.0 + k * w, p.1)
    }

    fn passable_for(&self, u: &Unit, h: Hex) -> Option<f32> {
        let t = self.map.get(h)?;
        let d = u.kind.def();
        if d.naval {
            return match t.terrain {
                Terrain::Water => Some(2.0),
                Terrain::Ocean if d.deep => Some(2.0),
                _ if self.river_boat(u.kind, h) => Some(3.0),
                _ => None,
            };
        }
        let c = t.terrain.move_cost()? as f32 + if t.river && !t.has(Infra::Road) && !t.has(Infra::Rail) { 1.0 } else { 0.0 };
        Some(if t.has(Infra::Rail) { 0.5 } else if t.has(Infra::Road) { 1.0 } else { c })
    }

    /// Путь по клеткам (A*), без учёта очков хода.
    pub fn find_path(&self, unit: u32, goal: Hex) -> Option<Vec<Hex>> {
        let u = self.units.get(&unit)?;
        let goal = self.map.canon(goal);
        let start = u.hex;
        if start == goal {
            return Some(vec![]);
        }
        self.passable_for(u, goal)?;
        let mut best: HashMap<Hex, (f32, Hex)> = HashMap::from([(start, (0.0, start))]);
        let mut heap = BinaryHeap::new();
        heap.push(Reverse((0u32, start)));
        let mut steps = 0;
        while let Some(Reverse((_, h))) = heap.pop() {
            steps += 1;
            if h == goal || steps > 6000 {
                break;
            }
            let g = best[&h].0;
            for n in h.neighbors() {
                let n = self.map.canon(n);
                let Some(c) = self.passable_for(u, n) else { continue };
                if self.building_at(n, 0).is_some_and(|b| b.kind.is_city() && b.owner != u.owner) {
                    continue;
                }
                let ng = g + c;
                if best.get(&n).is_none_or(|(old, _)| ng < *old) {
                    best.insert(n, (ng, h));
                    let f = ng + self.map.dist(n, goal) as f32;
                    heap.push(Reverse(((f * 100.0) as u32, n)));
                }
            }
        }
        if !best.contains_key(&goal) {
            return None;
        }
        let mut path = vec![goal];
        let mut cur = goal;
        while best[&cur].1 != cur {
            cur = best[&cur].1;
            path.push(cur);
        }
        path.pop(); // стартовая клетка
        path.reverse();
        Some(path)
    }

    pub(crate) fn rt_order_move(&mut self, p: PlayerId, unit: u32, to: (f32, f32)) -> R<Vec<GameEvent>> {
        let u = self.units.get(&unit).ok_or("Нет такого юнита")?;
        if u.owner != p {
            return Err("Это не ваш юнит".into());
        }
        if u.aboard.is_some() {
            return Err("Юнит на борту — сначала высадите".into());
        }
        let goal = self.map.canon(Hex::from_pixel(to.0, to.1, 1.0));
        let path = self.find_path(unit, goal).ok_or("Туда не пройти")?;
        let u = self.units.get_mut(&unit).unwrap();
        u.path = path;
        u.goal = Some(to);
        u.target = None;
        Ok(vec![])
    }

    pub(crate) fn rt_order_attack(&mut self, p: PlayerId, unit: u32, target: Target, force: bool) -> R<Vec<GameEvent>> {
        let u = self.units.get(&unit).ok_or("Нет такого юнита")?;
        if u.owner != p {
            return Err("Это не ваш юнит".into());
        }
        if u.kind.def().atk <= 0 {
            return Err("Этот юнит не воюет".into());
        }
        let owner = match target {
            Target::Unit(t) => self.units.get(&t).ok_or("Цель исчезла")?.owner,
            Target::Building(b) => {
                let b = self.buildings.get(&b).ok_or("Цель исчезла")?;
                if b.owner == p && b.kind.is_city() {
                    return Err("Нельзя атаковать свой город".into());
                }
                b.owner
            }
        };
        if (owner == p || self.is_ally(owner, p)) && !force {
            return Err(NEED_CONFIRM.into());
        }
        self.check_hostile_act(p, owner, force)?;
        let ev = self.open_hostilities(p, owner);
        let u = self.units.get_mut(&unit).unwrap();
        u.target = Some(target);
        u.path.clear();
        u.goal = None;
        Ok(ev)
    }

    fn target_hex(&self, t: Target) -> Option<(Hex, PlayerId)> {
        match t {
            Target::Unit(id) => self.units.get(&id).filter(|u| u.aboard.is_none()).map(|u| (u.hex, u.owner)),
            Target::Building(id) => self.buildings.get(&id).map(|b| (b.hex, b.owner)),
        }
    }

    /// Один шаг симуляции реального времени.
    pub fn tick(&mut self, dt: f32) -> Vec<GameEvent> {
        if !self.is_realtime() || self.is_over() {
            return Vec::new();
        }
        let dt = dt.clamp(0.0, 0.5);
        let mut ev = Vec::new();
        self.rt_move(dt);
        self.rt_separate(dt);
        self.rt_combat(dt, &mut ev);
        ev.extend(self.move_convoys(dt / ROUND_SECS));
        self.clock += dt;
        if self.clock >= ROUND_SECS {
            self.clock -= ROUND_SECS;
            ev.extend(self.rt_round());
        }
        self.bot_clock += dt;
        if self.bot_clock >= BOT_SECS {
            self.bot_clock = 0.0;
            for p in 0..self.players.len() as PlayerId {
                if self.is_bot(p) && !self.players[p as usize].defeated && !self.is_over() {
                    ev.extend(crate::ai::take_turn(self, p));
                }
            }
        }
        ev.extend(self.check_eliminations());
        self.update_explored_pub();
        self.version += 1;
        ev
    }

    /// Цикл экономики: итоги всех держав, лечение, заражение.
    fn rt_round(&mut self) -> Vec<GameEvent> {
        let mut ev = Vec::new();
        for p in 0..self.players.len() as PlayerId {
            if !self.players[p as usize].defeated {
                ev.extend(self.settle_pub(p));
            }
        }
        ev.extend(self.new_round_pub());
        self.bots_phase = false;
        ev
    }

    fn rt_move(&mut self, dt: f32) {
        let ids: Vec<u32> = self.units.values().filter(|u| u.aboard.is_none() && (u.goal.is_some() || !u.path.is_empty() || u.target.is_some())).map(|u| u.id).collect();
        for id in ids {
            // преследование цели: идти, пока не в радиусе
            let (target, range, hex) = {
                let u = &self.units[&id];
                (u.target, u.kind.def().range, u.hex)
            };
            if let Some(t) = target {
                match self.target_hex(t) {
                    Some((th, _)) if self.map.dist(hex, th) <= range => {
                        let u = self.units.get_mut(&id).unwrap();
                        if u.is_moving() {
                            // остановиться и развернуться: огонь только стоя
                            u.cooldown = u.cooldown.max(DEPLOY_SECS);
                        }
                        u.path.clear();
                        u.goal = None;
                        continue;
                    }
                    Some((th, _)) => {
                        let need_path = self.units[&id].path.last() != Some(&th);
                        if need_path {
                            if let Some(path) = self.find_path(id, th) {
                                let u = self.units.get_mut(&id).unwrap();
                                u.path = path;
                                u.goal = Some(hex_xy(th));
                            }
                        }
                    }
                    None => {
                        self.units.get_mut(&id).unwrap().target = None;
                    }
                }
            }
            let u = &self.units[&id];
            let Some(pos) = u.pos else { continue };
            let next = match u.path.first() {
                Some(h) => self.near_copy(hex_xy(*h), pos),
                None => match u.goal {
                    Some(g) => self.near_copy(g, pos),
                    None => continue,
                },
            };
            let cost = self.passable_for(u, u.hex).unwrap_or(2.0);
            let speed = u.kind.def().moves as f32 / cost * SPEED;
            let (dx, dy) = (next.0 - pos.0, next.1 - pos.1);
            let dist = (dx * dx + dy * dy).sqrt();
            let step = speed * dt;
            let u = self.units.get_mut(&id).unwrap();
            let mut np = if dist <= step {
                if !u.path.is_empty() {
                    u.path.remove(0);
                } else {
                    u.goal = None;
                }
                if !u.is_moving() {
                    u.cooldown = u.cooldown.max(DEPLOY_SECS);
                }
                next
            } else {
                (pos.0 + dx / dist * step, pos.1 + dy / dist * step)
            };
            // глобус: держать координату в пределах карты
            if self.map.wrap {
                let w = self.map.width as f32 * 3f32.sqrt();
                np.0 = np.0.rem_euclid(w);
            }
            let new_hex = self.map.canon(Hex::from_pixel(np.0, np.1, 1.0));
            let u = self.units.get_mut(&id).unwrap();
            u.pos = Some(np);
            if new_hex != u.hex {
                u.hex = new_hex;
                u.entered = self.turn;
                let (owner, fuel_user, cargo) = (u.owner, u.kind.def().uses_fuel, u.cargo.clone());
                for c in cargo {
                    if let Some(cu) = self.units.get_mut(&c) {
                        cu.hex = new_hex;
                    }
                }
                if fuel_user {
                    let pl = &mut self.players[owner as usize];
                    if pl.fuel > 0 {
                        pl.fuel -= 1;
                    } else {
                        // без топлива техника встаёт
                        let u = self.units.get_mut(&id).unwrap();
                        u.path.clear();
                        u.goal = None;
                    }
                }
            }
        }
    }

    /// Стоящие юниты не слипаются: мягко расталкиваются.
    fn rt_separate(&mut self, dt: f32) {
        const MIN: f32 = 0.22;
        let pts: Vec<(u32, (f32, f32), bool)> = self.units.values().filter(|u| u.aboard.is_none()).filter_map(|u| Some((u.id, u.pos?, u.path.is_empty() && u.goal.is_none()))).collect();
        let mut push: HashMap<u32, (f32, f32)> = HashMap::new();
        for (i, (a, pa, idle_a)) in pts.iter().enumerate() {
            for (b, pb, _) in pts.iter().skip(i + 1) {
                let (dx, dy) = (pb.0 - pa.0, pb.1 - pa.1);
                let d = (dx * dx + dy * dy).sqrt();
                if d < MIN {
                    let (nx, ny) = if d > 1e-4 { (dx / d, dy / d) } else { (((*a + *b) as f32).cos(), ((*a + *b) as f32).sin()) };
                    let k = (MIN - d) * 0.5 * (dt * 6.0).min(1.0);
                    if *idle_a {
                        let e = push.entry(*a).or_default();
                        e.0 -= nx * k;
                        e.1 -= ny * k;
                    }
                    let e = push.entry(*b).or_default();
                    e.0 += nx * k;
                    e.1 += ny * k;
                }
            }
        }
        for (id, (dx, dy)) in push {
            let u = &self.units[&id];
            let Some((x, y)) = u.pos else { continue };
            let np = (x + dx, y + dy);
            let h = self.map.canon(Hex::from_pixel(np.0, np.1, 1.0));
            // не выталкивать на непроходимую клетку
            if h == u.hex || self.passable_for(u, h).is_some() {
                let u = self.units.get_mut(&id).unwrap();
                u.pos = Some(np);
                u.hex = h;
            }
        }
    }

    fn rt_combat(&mut self, dt: f32, ev: &mut Vec<GameEvent>) {
        let ids: Vec<u32> = self.units.keys().copied().collect();
        let vis_all: Vec<Vec<bool>> = (0..self.players.len() as PlayerId).map(|p| self.visible_set(p)).collect();
        for id in ids {
            let Some(u) = self.units.get_mut(&id) else { continue };
            u.cooldown = (u.cooldown - dt).max(0.0);
            if u.cooldown > 0.0 || u.aboard.is_some() {
                continue;
            }
            let u = self.units[&id].clone();
            let d = u.kind.def();
            // стреляют только стоя
            if d.atk <= 0 || u.is_moving() {
                continue;
            }
            // явная цель в радиусе или ближайший враг
            let explicit = u.target.and_then(|t| self.target_hex(t).filter(|(h, _)| self.map.dist(u.hex, *h) <= d.range).map(|_| t));
            let target = explicit.or_else(|| {
                let vis = &vis_all[u.owner as usize];
                // огонь — только по тем, с кем идёт война
                let enemy = |o: PlayerId| o != u.owner && self.at_war(o, u.owner);
                let seen = |h: Hex| self.map.index(h).is_some_and(|i| vis[i]);
                let unit = self
                    .units
                    .values()
                    .filter(|t| t.aboard.is_none() && enemy(t.owner) && seen(t.hex) && self.map.dist(u.hex, t.hex) <= d.range)
                    .filter(|t| !t.kind.def().stealth || self.map.dist(u.hex, t.hex) <= 1)
                    .min_by_key(|t| (self.map.dist(u.hex, t.hex), t.hp, t.id))
                    .map(|t| Target::Unit(t.id));
                unit.or_else(|| {
                    self.buildings
                        .values()
                        .filter(|b| enemy(b.owner) && self.map.dist(u.hex, b.hex) <= d.range)
                        .min_by_key(|b| (self.map.dist(u.hex, b.hex), b.id))
                        .map(|b| Target::Building(b.id))
                })
            });
            let Some(t) = target else { continue };
            self.units.get_mut(&id).unwrap().cooldown = COOLDOWN_SECS;
            self.rt_hit(&u, t, ev);
        }
    }

    fn rt_hit(&mut self, u: &Unit, t: Target, ev: &mut Vec<GameEvent>) {
        let d = u.kind.def();
        let bonus = |h: Hex| self.map.get(h).map_or(0, |t| t.terrain.defense_bonus() + i32::from(t.river));
        match t {
            Target::Unit(tid) => {
                let Some(tu) = self.units.get(&tid).cloned() else { return };
                let td = tu.kind.def();
                let _ = bonus;
                let dmg = damage(self.strike_value(u, Some(tu.kind), tu.hex), self.defense_value(&tu), u.hp, d.hp);
                let friendly = tu.owner == u.owner || self.is_ally(tu.owner, u.owner);
                self.note_attack(u.owner, tu.owner);
                ev.push(GameEvent::Attack { attacker: u.owner, unit: u.kind, target: td.name.into(), damage: dmg, retaliation: 0, hex: tu.hex, from: u.hex, friendly });
                if tu.hp - dmg <= 0 {
                    self.remove_unit(tid);
                    self.on_unit_lost(tu.owner, tu.kind, Some(u.owner), Some(u.id));
                    ev.push(GameEvent::UnitDestroyed { owner: tu.owner, kind: tu.kind, hex: tu.hex });
                } else {
                    self.units.get_mut(&tid).unwrap().hp -= dmg;
                }
            }
            Target::Building(bid) => {
                let Some(b) = self.buildings.get(&bid).cloned() else { return };
                let bd = b.kind.def();
                let dmg = damage(self.strike_value(u, None, b.hex), bd.defense, u.hp, d.hp);
                let friendly = b.owner == u.owner || self.is_ally(b.owner, u.owner);
                self.note_attack(u.owner, b.owner);
                ev.push(GameEvent::Attack { attacker: u.owner, unit: u.kind, target: format!("«{}»", bd.name), damage: dmg, retaliation: 0, hex: b.hex, from: u.hex, friendly });
                if b.hp - dmg <= 0 {
                    self.remove_building(bid);
                    ev.push(GameEvent::BuildingDestroyed { owner: b.owner, kind: b.kind, hex: b.hex });
                    ev.extend(self.on_building_lost(&b, Some(u.owner)));
                    self.recompute_territory();
                } else {
                    self.buildings.get_mut(&bid).unwrap().hp -= dmg;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::*;

    fn rt(players: Vec<PlayerSetup>) -> GameState {
        GameState::new(&GameConfig { mode: GameMode::RealTime, players, ..GameConfig::new(MapSize::Small, 11, vec![]) })
    }

    #[test]
    fn movement_takes_time() {
        let mut st = rt(vec![PlayerSetup::human("a"), PlayerSetup::human("b")]);
        let id = *st.units.iter().find(|(_, u)| u.owner == 0).unwrap().0;
        let start = st.units[&id].hex;
        // клетка в 3 шагах по суше
        let goal = st.map.hexes().filter(|h| st.map.dist(*h, start) == 3 && st.map.get(*h).unwrap().terrain.move_cost().is_some()).find(|h| st.find_path(id, *h).is_some()).unwrap();
        let (x, y) = goal.to_pixel(1.0);
        st.apply(0, &Command::MoveTo { unit: id, x, y }).unwrap();
        st.tick(0.1);
        assert_ne!(st.units[&id].pos, None);
        assert_eq!(st.units[&id].hex, start, "мгновенно не телепортируется");
        for _ in 0..400 {
            st.tick(0.1);
        }
        assert_eq!(st.units[&id].hex, goal, "за 40 с дошёл");
        assert!(st.turn > 1, "циклы экономики идут");
    }

    #[test]
    fn bots_fight_in_real_time() {
        let mut st = rt(vec![PlayerSetup::ai("a"), PlayerSetup::ai("b")]);
        let mut attacks = 0;
        for _ in 0..3000 {
            for e in st.tick(0.2) {
                if matches!(e, GameEvent::Attack { .. }) {
                    attacks += 1;
                }
            }
            if st.winner.is_some() {
                break;
            }
        }
        assert!(st.turn > 20);
        assert!(st.units.values().all(|u| u.pos.is_some() || u.aboard.is_some()));
        println!("RTS: ход {}, атак {attacks}, победитель {:?}", st.turn, st.winner);
    }

    #[test]
    fn units_fire_only_when_standing_and_only_at_war() {
        let mut st = rt(vec![PlayerSetup::human("a"), PlayerSetup::human("b")]);
        let a = *st.units.iter().find(|(_, u)| u.owner == 0).unwrap().0;
        let b = *st.units.iter().find(|(_, u)| u.owner == 1).unwrap().0;
        // свести двух юнитов вплотную
        let ha = st.units[&a].hex;
        let hb = st.map.canon(ha.neighbor(0));
        st.map.get_mut(hb).unwrap().terrain = crate::defs::Terrain::Plains;
        let u = st.units.get_mut(&b).unwrap();
        u.hex = hb;
        u.pos = Some(hb.to_pixel(1.0));
        let hp = st.units[&b].hp;
        for _ in 0..30 {
            st.tick(0.2);
        }
        assert_eq!(st.units[&b].hp, hp, "мир — не стреляют");
        st.exec(0, &Command::DeclareWar { on: 1, force: false }).unwrap();
        // на ходу не стреляет
        let far = st.map.canon(ha.neighbor(3).neighbor(3).neighbor(3));
        let (x, y) = far.to_pixel(1.0);
        if st.find_path(a, far).is_some() {
            st.exec(0, &Command::MoveTo { unit: a, x, y }).unwrap();
            st.units.get_mut(&b).unwrap().cooldown = 100.0;
            st.tick(0.2);
            assert!(st.units[&a].is_moving());
            assert_eq!(st.units[&b].hp, hp, "идущий юнит не стреляет");
            let u = st.units.get_mut(&a).unwrap();
            u.path.clear();
            u.goal = None;
        }
        for _ in 0..30 {
            st.tick(0.2);
        }
        assert!(st.units.get(&b).is_none_or(|u| u.hp < hp), "остановился — стреляет");
    }
}
