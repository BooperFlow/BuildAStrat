//! Наука сверх дерева: параллельные исследования (2–5 направлений, больше с
//! НИИ и университетами) и национальные проекты — многоходовые программы
//! за деньги и ресурсы: атомный проект (единственный путь к бомбе),
//! космическая программа (престиж и спутниковая съёмка), канал.

use crate::command::GameEvent;
use crate::defs::{BuildingKind, Material, Terrain};
use crate::hex::Hex;
use crate::map::Slot;
use crate::state::*;
use crate::tech::Tech;
use serde::{Deserialize, Serialize};

type R<T = ()> = Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Project {
    /// Атомный проект: даёт «Ядерное оружие».
    AtomicBomb,
    /// Космическая программа: престиж и спутниковая съёмка всей карты.
    SpaceProgram,
    /// Канал: суша между двумя водоёмами становится проливом.
    Canal(Hex),
}

/// Идущий национальный проект.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectState {
    pub kind: Project,
    pub done_at: u32,
}

impl Project {
    pub fn name(self) -> &'static str {
        match self {
            Project::AtomicBomb => "Атомный проект",
            Project::SpaceProgram => "Космическая программа",
            Project::Canal(_) => "Канал",
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            Project::AtomicBomb => "Секретная программа: учёные, уран и годы работы. Итог — ядерное оружие (другого пути к бомбе нет).",
            Project::SpaceProgram => "Спутник на орбите: престиж и снимки всей планеты.",
            Project::Canal(_) => "Прорыть канал через перешеек: кораблям — короткий путь.",
        }
    }

    /// Деньги, сталь, уран, ходов; нужные технологии.
    pub fn cost(self) -> (i64, i64, i64, u32, &'static [Tech]) {
        match self {
            Project::AtomicBomb => (600, 80, 20, 6, &[Tech::AtomicPhysics, Tech::Rocketry]),
            Project::SpaceProgram => (900, 100, 0, 8, &[Tech::Rocketry, Tech::Electronics]),
            Project::Canal(_) => (700, 100, 0, 5, &[Tech::HeavyNavy]),
        }
    }
}

impl GameState {
    /// Сколько исследований идёт одновременно: 2, +1 за каждые 3 НИИ и за университет, до 5.
    pub fn research_slots(&self, p: PlayerId) -> usize {
        let labs = self.buildings.values().filter(|b| b.owner == p && b.kind == BuildingKind::ResearchLab).count();
        let unis = self.buildings.values().filter(|b| b.owner == p && b.kind == BuildingKind::University).count();
        (2 + labs / 3 + unis).min(5)
    }

    /// Все идущие исследования игрока (первое — основное).
    pub fn researching(&self, p: PlayerId) -> Vec<Tech> {
        let pl = &self.players[p as usize];
        pl.research.into_iter().chain(pl.parallel.iter().copied()).collect()
    }

    /// Накоплено очков к технологии.
    pub fn progress_of(&self, p: PlayerId, t: Tech) -> i64 {
        let pl = &self.players[p as usize];
        if pl.research == Some(t) {
            pl.science
        } else {
            pl.progress.get(&t).copied().unwrap_or(0)
        }
    }

    /// Выбрать исследование: новое — в свободное направление, уже идущее — снять.
    pub(crate) fn toggle_research(&mut self, p: PlayerId, t: Tech) -> R<Vec<GameEvent>> {
        let slots = self.research_slots(p);
        let pl = &mut self.players[p as usize];
        if let Some(i) = pl.parallel.iter().position(|x| *x == t) {
            pl.parallel.remove(i);
            return Ok(vec![]);
        }
        if pl.research == Some(t) {
            return Ok(vec![]);
        }
        if !self.can_research(p, t) {
            return Err("Это исследование пока недоступно".into());
        }
        let pl = &mut self.players[p as usize];
        match pl.research {
            None => {
                pl.research = Some(t);
                pl.science += pl.progress.remove(&t).unwrap_or(0);
            }
            Some(old) if pl.parallel.len() + 1 >= slots => {
                // все направления заняты — основное меняется, накопленное сохраняется
                let acc = std::mem::take(&mut pl.science);
                pl.progress.insert(old, acc);
                pl.research = Some(t);
                pl.science = pl.progress.remove(&t).unwrap_or(0);
            }
            Some(_) => pl.parallel.push(t),
        }
        Ok(vec![])
    }

    /// Наука за ход делится между направлениями; готовые технологии — изучены.
    pub(crate) fn advance_parallel(&mut self, p: PlayerId, science: i64) -> (i64, Vec<Tech>) {
        let n = self.researching(p).len().max(1) as i64;
        let share = science / n;
        let mut done = Vec::new();
        let list: Vec<Tech> = self.players[p as usize].parallel.clone();
        for t in list {
            let cost = self.research_cost(p, t);
            let pl = &mut self.players[p as usize];
            let v = pl.progress.entry(t).or_insert(0);
            *v += share;
            if *v >= cost {
                pl.progress.remove(&t);
                pl.parallel.retain(|x| *x != t);
                done.push(t);
            }
        }
        // основному — остаток
        (science - share * (n - 1), done)
    }

    // ---------- национальные проекты ----------

    pub fn check_project(&self, p: PlayerId, kind: Project) -> R {
        let pl = &self.players[p as usize];
        if pl.project.is_some() {
            return Err("Уже идёт национальный проект".into());
        }
        let (money, steel, uranium, _, techs) = kind.cost();
        if let Some(t) = techs.iter().find(|t| !pl.knows(**t)) {
            return Err(format!("Нужно «{}»", t.def().name));
        }
        match kind {
            Project::AtomicBomb if pl.knows(Tech::NuclearWeapons) => return Err("Бомба уже есть".into()),
            Project::SpaceProgram if self.firsts.contains(&format!("space:{p}")) => return Err("Спутник уже на орбите".into()),
            Project::Canal(h) => {
                let t = self.map.get(h).ok_or("За пределами карты")?;
                if t.terrain.is_water() || !self.in_reach(p, h) {
                    return Err("Канал роют на своей суше у городов".into());
                }
                if t.slots.iter().any(|s| *s != Slot::Empty) {
                    return Err("Клетка должна быть пустой".into());
                }
                let waters = h.neighbors().iter().filter(|n| self.map.get(**n).is_some_and(|x| x.terrain.is_water())).count();
                if waters < 2 {
                    return Err("Канал соединяет два водоёма: рядом нужна вода с двух сторон".into());
                }
            }
            _ => {}
        }
        if pl.money < money || pl.stock.steel < steel || pl.stock.uranium < uranium {
            return Err(format!("Нужно {money} денег, {steel} стали{}", if uranium > 0 { format!(", {uranium} урана") } else { String::new() }));
        }
        Ok(())
    }

    pub(crate) fn start_project(&mut self, p: PlayerId, kind: Project) -> R<Vec<GameEvent>> {
        self.check_project(p, kind)?;
        let (money, steel, uranium, turns, _) = kind.cost();
        // срок проекта — в годах: в коротком ходе ходов больше
        let done_at = self.turn + turns * self.turns_per_year() as u32;
        let pl = &mut self.players[p as usize];
        pl.money -= money;
        pl.stock.add(Material::Steel, -steel);
        pl.stock.add(Material::Uranium, -uranium);
        pl.project = Some(ProjectState { kind, done_at });
        Ok(vec![])
    }

    /// Завершить проекты, срок которых настал.
    pub(crate) fn finish_projects(&mut self) -> Vec<GameEvent> {
        let mut ev = Vec::new();
        for p in 0..self.players.len() as PlayerId {
            let Some(ps) = self.players[p as usize].project else { continue };
            if self.turn < ps.done_at || self.players[p as usize].defeated {
                continue;
            }
            self.players[p as usize].project = None;
            match ps.kind {
                Project::AtomicBomb => {
                    self.players[p as usize].techs.insert(Tech::NuclearWeapons);
                    self.first_in_world(p, "NuclearWeapons", 20);
                }
                Project::SpaceProgram => {
                    self.firsts.insert(format!("space:{p}"));
                    self.players[p as usize].prestige += 20;
                    self.first_in_world(p, "space", 20);
                    // спутниковая съёмка: вся карта разведана
                    if let Some(e) = self.explored.get_mut(p as usize) {
                        e.iter_mut().for_each(|w| *w = u64::MAX);
                    }
                }
                Project::Canal(h) => {
                    if let Some(t) = self.map.get_mut(h) {
                        if t.slots.iter().all(|s| *s == Slot::Empty) {
                            t.terrain = Terrain::Water;
                            t.infra = 0;
                            t.infra_owner = None;
                            t.deposit = None;
                            t.oil = false;
                        }
                    }
                }
            }
            ev.push(GameEvent::ProjectDone { player: p, project: ps.kind });
        }
        ev
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{GameConfig, PlayerSetup};

    #[test]
    fn parallel_research_and_atomic_project() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        assert_eq!(st.research_slots(0), 2);
        st.toggle_research(0, Tech::WaterSupply).unwrap();
        st.toggle_research(0, Tech::OilDrilling).unwrap();
        assert_eq!(st.researching(0), vec![Tech::WaterSupply, Tech::OilDrilling]);
        // бомбу не изучить — только проектом
        st.players[0].techs = Tech::ALL.into_iter().filter(|t| *t != Tech::NuclearWeapons).collect();
        assert!(!st.can_research(0, Tech::NuclearWeapons));
        st.players[0].money = 5000;
        st.players[0].stock.steel = 500;
        st.players[0].stock.uranium = 50;
        st.start_project(0, Project::AtomicBomb).unwrap();
        assert!(st.check_project(0, Project::SpaceProgram).is_err(), "один проект за раз");
        st.turn += 6;
        let ev = st.finish_projects();
        assert!(ev.iter().any(|e| matches!(e, GameEvent::ProjectDone { .. })));
        assert!(st.players[0].knows(Tech::NuclearWeapons));
        assert!(st.view_for(1).players[0].project.is_none(), "чужие проекты не видны");
    }
}
