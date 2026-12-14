//! Планирование без микроменеджмента: маршруты юнитов на несколько ходов,
//! точки сбора и постоянный выпуск войск у баз, история показателей для
//! графиков и хроники.

use crate::command::{Command, GameEvent};
use crate::defs::{BuildingKind, UnitKind};
use crate::hex::Hex;
use crate::map::Slot;
use crate::state::*;

type R<T = ()> = Result<T, String>;

impl GameState {
    pub(crate) fn set_waypoint(&mut self, p: PlayerId, unit: u32, hex: Option<Hex>) -> R<Vec<GameEvent>> {
        let u = self.units.get_mut(&unit).filter(|u| u.owner == p).ok_or("Это не ваш юнит")?;
        u.waypoint = hex.map(|h| self.map.canon(h));
        Ok(vec![])
    }

    pub(crate) fn set_rally(&mut self, p: PlayerId, building: u32, hex: Option<Hex>, produce: Option<Option<UnitKind>>) -> R<Vec<GameEvent>> {
        let canon = hex.map(|h| self.map.canon(h));
        let b = self.buildings.get_mut(&building).filter(|b| b.owner == p && matches!(b.kind, BuildingKind::MilitaryBase | BuildingKind::Shipyard)).ok_or("Нужна своя военная база или верфь")?;
        if hex.is_some() {
            b.rally = canon;
        }
        if let Some(k) = produce {
            b.produce = k;
        }
        Ok(vec![])
    }

    /// Начало хода: постоянный выпуск у баз и движение по маршрутам.
    pub(crate) fn planning_round(&mut self, p: PlayerId) -> Vec<GameEvent> {
        let mut ev = Vec::new();
        if self.is_realtime() {
            return ev;
        }
        let bases: Vec<(u32, Hex, UnitKind)> = self.buildings.values().filter(|b| b.owner == p).filter_map(|b| Some((b.id, b.hex, b.produce?))).collect();
        for (bid, h, kind) in bases {
            let spot = h.range(1).map(|x| self.map.canon(x)).flat_map(|x| (0..6u8).map(move |k| (x, k))).find(|&(x, k)| self.check_buy_unit(p, kind, x, k as usize).is_ok());
            if let Some((x, k)) = spot {
                if let Ok(e) = self.exec(p, &Command::BuyUnit { kind, hex: x, slot: k }) {
                    ev.extend(e);
                    let rally = self.buildings.get(&bid).and_then(|b| b.rally);
                    if let Some(u) = self.units.values_mut().filter(|u| u.owner == p && u.hex == x && u.slot == k).max_by_key(|u| u.id) {
                        u.waypoint = rally;
                    }
                }
            }
        }
        let ids: Vec<u32> = self.units.values().filter(|u| u.owner == p && u.waypoint.is_some() && u.aboard.is_none()).map(|u| u.id).collect();
        for id in ids {
            let (goal, here) = {
                let u = &self.units[&id];
                (u.waypoint.unwrap(), u.hex)
            };
            if here == goal {
                self.units.get_mut(&id).unwrap().waypoint = None;
                continue;
            }
            let reach = self.reachable(id);
            let best = reach
                .keys()
                .filter_map(|h| (0..6u8).find(|k| self.slot(*h, *k as usize) == Some(Slot::Empty)).map(|k| (self.map.dist(*h, goal), *h, k)))
                .min();
            if let Some((d, h, k)) = best {
                if d < self.map.dist(here, goal) {
                    if let Ok(e) = self.exec(p, &Command::MoveUnit { unit: id, hex: h, slot: k }) {
                        ev.extend(e);
                    }
                }
                if h == goal {
                    if let Some(u) = self.units.get_mut(&id) {
                        u.waypoint = None;
                    }
                }
            }
        }
        ev
    }

    /// Записать показатели хода (для графиков).
    pub(crate) fn record_history(&mut self) {
        let n = self.players.len() as PlayerId;
        let mut s = TurnStats { turn: self.turn, ..Default::default() };
        for p in 0..n {
            let pl = &self.players[p as usize];
            s.money.push(pl.money);
            s.pop.push(pl.population.max(0));
            s.army.push(self.units.values().filter(|u| u.owner == p).map(|u| (u.kind.def().atk.max(1) as i64) * u.hp as i64).sum());
            s.science.push(if pl.defeated { 0 } else { self.economy(p).science });
            s.score.push(self.score(p));
        }
        s.cities = self.buildings.values().filter(|b| b.kind.is_city()).map(|b| (b.owner, b.hex)).collect();
        self.history.push(s);
    }
}

#[cfg(test)]
mod tests {
    use crate::*;

    #[test]
    fn waypoints_and_history() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        let id = *st.units.iter().find(|(_, u)| u.owner == 0).unwrap().0;
        let start = st.units[&id].hex;
        let goal = st.map.hexes().filter(|h| st.map.dist(*h, start) == 4 && st.map.get(*h).is_some_and(|t| t.terrain.move_cost() == Some(2))).find(|h| st.find_path(id, *h).is_some()).unwrap();
        st.apply(0, &Command::SetWaypoint { unit: id, hex: Some(goal) }).unwrap();
        for _ in 0..4 {
            st.apply(0, &Command::EndTurn).unwrap();
            st.apply(1, &Command::EndTurn).unwrap();
        }
        assert!(st.map.dist(st.units[&id].hex, goal) < st.map.dist(start, goal), "юнит идёт по маршруту сам");
        assert!(st.history.len() >= 4);
    }
}
