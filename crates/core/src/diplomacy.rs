//! Дипломатия сверх войны и мира: форма правления, международная
//! организация (Лига Наций → ООН) с Советом Безопасности и правом вето,
//! санкции, разведка (сети агентов, данные с погрешностью, кража
//! технологий), передача технологий союзнику, ультиматумы, гарантии
//! независимости, нейтралитет, «горячая линия» между игроками.

use crate::command::GameEvent;
use crate::state::*;
use crate::tech::Tech;
use crate::war::PeaceTerms;
use serde::{Deserialize, Serialize};

type R<T = ()> = Result<T, String>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Government {
    /// Войну без повода объявить трудно, усталость от войны сильнее, демократии доверяют друг другу.
    #[default]
    Democracy,
    /// Войны по своей воле, но риск переворота после поражений; демократии не доверяют.
    Dictatorship,
}

impl Government {
    pub fn name(self) -> &'static str {
        match self {
            Government::Democracy => "демократия",
            Government::Dictatorship => "диктатура",
        }
    }
}

/// Международная организация.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldBody {
    /// 0 — Лига Наций (1920), 1 — ООН (1945).
    pub stage: u8,
    /// Постоянные члены Совета Безопасности (право вето).
    pub permanent: Vec<PlayerId>,
}

impl WorldBody {
    pub fn name(&self) -> &'static str {
        if self.stage == 0 {
            "Лига Наций"
        } else {
            "ООН"
        }
    }
}

/// Ультиматум с крайним сроком.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ultimatum {
    pub terms: PeaceTerms,
    pub deadline: u32,
}

pub const ULTIMATUM_TURNS: u32 = 3;
pub const SANCTION_TURNS: u32 = 10;

impl GameState {
    // ---------- форма правления ----------

    pub(crate) fn set_government(&mut self, p: PlayerId, g: Government) -> R<Vec<GameEvent>> {
        if self.turn > 3 {
            return Err("Форму правления выбирают в начале партии".into());
        }
        self.players[p as usize].government = g;
        Ok(vec![])
    }

    /// Демократия и диктатура доверяют друг другу меньше.
    pub fn regime_trust(&self, a: PlayerId, b: PlayerId) -> i32 {
        let (ga, gb) = (self.players[a as usize].government, self.players[b as usize].government);
        if ga == gb {
            10
        } else {
            -10
        }
    }

    // ---------- международная организация ----------

    /// Основание Лиги Наций (1920) и ООН (1945); санкции против агрессоров.
    pub(crate) fn world_body_round(&mut self) -> Vec<GameEvent> {
        let mut ev = Vec::new();
        let year = self.year();
        let alive: Vec<PlayerId> = (0..self.players.len() as PlayerId).filter(|p| !self.players[*p as usize].defeated).collect();
        let stage = if year >= 1945 { Some(1) } else if year >= 1920 { Some(0) } else { None };
        if let Some(st) = stage {
            if self.world.as_ref().is_none_or(|w| w.stage < st) {
                // постоянные члены: ядерные державы, иначе сильнейшие
                let mut by: Vec<(i64, PlayerId)> = alive.iter().map(|p| (self.score(*p), *p)).collect();
                by.sort_by(|a, b| b.cmp(a));
                let mut permanent: Vec<PlayerId> = alive.iter().copied().filter(|p| self.players[*p as usize].knows(Tech::NuclearWeapons)).collect();
                for (_, p) in by {
                    if permanent.len() >= 2 {
                        break;
                    }
                    if !permanent.contains(&p) {
                        permanent.push(p);
                    }
                }
                permanent.sort();
                let w = WorldBody { stage: st, permanent };
                ev.push(GameEvent::WorldBodyFounded { name: w.name().into() });
                self.world = Some(w);
            }
        }
        let Some(w) = self.world.clone() else { return ev };
        // агрессия: нападение без объявления или вероломство за последние 3 хода
        let aggressors: Vec<PlayerId> = self.aggressions.iter().filter(|(_, t)| self.turn.saturating_sub(**t) <= 3).map(|(p, _)| *p).collect();
        for a in aggressors {
            if self.players[a as usize].defeated || self.players[a as usize].sanctions_until > self.turn {
                continue;
            }
            // вето: постоянный член за себя или за союзника
            let veto = w.permanent.iter().copied().find(|v| *v == a || self.is_ally(*v, a));
            match veto {
                Some(v) => ev.push(GameEvent::SanctionsVetoed { against: a, by: v }),
                None => {
                    self.players[a as usize].sanctions_until = self.turn + SANCTION_TURNS;
                    for o in alive.iter().copied().filter(|o| *o != a) {
                        self.add_relation_pub(a, o, -10);
                    }
                    ev.push(GameEvent::Sanctions { against: a, until: self.turn + SANCTION_TURNS });
                }
            }
            self.aggressions.remove(&a);
        }
        ev
    }

    pub fn sanctioned(&self, p: PlayerId) -> bool {
        self.players[p as usize].sanctions_until > self.turn
    }

    // ---------- разведка ----------

    pub(crate) fn set_intel(&mut self, p: PlayerId, target: PlayerId, budget: u8) -> R<Vec<GameEvent>> {
        if target == p || (target as usize) >= self.players.len() {
            return Err("Нет такого игрока".into());
        }
        if budget > 3 {
            return Err("Бюджет разведки — от 0 до 3".into());
        }
        if budget == 0 {
            self.players[p as usize].intel_budget.remove(&target);
        } else {
            self.players[p as usize].intel_budget.insert(target, budget);
        }
        Ok(vec![])
    }

    /// Уровень агентурной сети `p` в державе `q` (0–100).
    pub fn intel(&self, p: PlayerId, q: PlayerId) -> i32 {
        self.players[p as usize].intel.get(&q).copied().unwrap_or(0)
    }

    /// Ход разведки: сеть растёт за деньги, агентов могут поймать.
    pub(crate) fn intel_round(&mut self, p: PlayerId) -> Vec<GameEvent> {
        let mut ev = Vec::new();
        let budgets: Vec<(PlayerId, u8)> = self.players[p as usize].intel_budget.iter().map(|(k, v)| (*k, *v)).collect();
        for (q, b) in budgets {
            let cost = 10 * b as i64;
            if self.players[p as usize].money < cost || self.players[q as usize].defeated {
                continue;
            }
            self.players[p as usize].money -= cost;
            let lvl = self.players[p as usize].intel.entry(q).or_insert(0);
            *lvl = (*lvl + 5 * b as i32).min(100);
            // контрразведка: чем шире сеть и активнее работа, тем выше риск провала
            let risk = 0.02 * b as f64 + self.intel(p, q) as f64 / 2000.0 + 0.02 * self.players[q as usize].intel_budget.values().map(|x| *x as f64).sum::<f64>();
            if self.roll_pub() < risk {
                let lvl = self.players[p as usize].intel.entry(q).or_insert(0);
                *lvl /= 2;
                self.add_relation_pub(p, q, -10);
                ev.push(GameEvent::SpyCaught { spy: p, by: q });
            }
        }
        ev
    }

    /// Округлить число так, как его видит разведка с этим уровнем.
    pub fn intel_estimate(level: i32, v: i64) -> i64 {
        let step = if level >= 90 {
            1
        } else if level >= 60 {
            5
        } else {
            10
        };
        (v + step / 2) / step * step
    }

    pub fn check_steal_tech(&self, p: PlayerId, from: PlayerId) -> R<Tech> {
        if self.intel(p, from) < 70 {
            return Err("Нужна агентурная сеть не меньше 70%".into());
        }
        if self.players[p as usize].last_theft + 5 > self.turn && self.players[p as usize].last_theft > 0 {
            return Err("Операция возможна раз в 5 ходов".into());
        }
        Tech::ALL
            .iter()
            .copied()
            .filter(|t| self.players[from as usize].knows(*t) && !self.players[p as usize].knows(*t) && t.def().requires.iter().all(|r| self.players[p as usize].knows(*r)))
            .min_by_key(|t| t.def().year)
            .ok_or_else(|| "Красть нечего".into())
    }

    pub(crate) fn steal_tech(&mut self, p: PlayerId, from: PlayerId) -> R<Vec<GameEvent>> {
        let t = self.check_steal_tech(p, from)?;
        self.players[p as usize].last_theft = self.turn;
        if self.roll_pub() < 0.5 {
            let turn = self.turn;
            let pl = &mut self.players[p as usize];
            pl.techs.insert(t);
            pl.learned.insert(t, turn);
            Ok(vec![GameEvent::TechStolen { by: p, from, tech: t }])
        } else {
            self.players[p as usize].intel.insert(from, 0);
            self.add_relation_pub(p, from, -30);
            Ok(vec![GameEvent::SpyCaught { spy: p, by: from }])
        }
    }

    /// Передать технологию союзнику (как миссия Тизарда).
    pub(crate) fn give_tech(&mut self, p: PlayerId, to: PlayerId, t: Tech) -> R<Vec<GameEvent>> {
        if !self.is_ally(p, to) {
            return Err("Технологии передают только союзникам".into());
        }
        if !self.players[p as usize].knows(t) || self.players[to as usize].knows(t) || t == Tech::NuclearWeapons {
            return Err("Эту технологию передать нельзя".into());
        }
        let turn = self.turn;
        self.players[to as usize].techs.insert(t);
        self.players[to as usize].learned.insert(t, turn);
        self.add_relation_pub(p, to, 10);
        Ok(vec![GameEvent::TechGiven { from: p, to, tech: t }])
    }

    // ---------- ультиматумы, гарантии, нейтралитет ----------

    pub(crate) fn ultimatum(&mut self, p: PlayerId, to: PlayerId, terms: PeaceTerms) -> R<Vec<GameEvent>> {
        if to == p || (to as usize) >= self.players.len() || self.players[to as usize].defeated {
            return Err("Нет такого игрока".into());
        }
        if self.at_war(p, to) && self.victory.realistic {
            return Err("Уже идёт война".into());
        }
        let seat = self.players[to as usize].city_hall;
        if terms.cities.iter().any(|h| !self.building_at(*h, 0).is_some_and(|b| b.owner == to && b.kind == crate::defs::BuildingKind::Town) || *h == seat) || terms.money < 0 {
            return Err("Требовать можно города (не столицу) и деньги".into());
        }
        if terms.value() == 0 {
            return Err("Ультиматум без требований".into());
        }
        let u = Ultimatum { terms, deadline: self.turn + ULTIMATUM_TURNS };
        if self.players[to as usize].ai {
            return Ok(if crate::ai::accepts_ultimatum(self, to, p, &u.terms) {
                self.fulfil_ultimatum(p, to, &u.terms)
            } else {
                self.reject_ultimatum(p, to)
            });
        }
        self.ultimatums.insert(format!("{p}-{to}"), u);
        Ok(vec![GameEvent::UltimatumIssued { from: p, to }])
    }

    fn fulfil_ultimatum(&mut self, from: PlayerId, to: PlayerId, terms: &PeaceTerms) -> Vec<GameEvent> {
        for h in &terms.cities {
            if self.building_at(*h, 0).is_some_and(|b| b.owner == to) {
                self.transfer_city(*h, to, from);
            }
        }
        let paid = terms.money.min(self.players[to as usize].money.max(0));
        self.players[to as usize].money -= paid;
        self.players[from as usize].money += paid;
        self.add_relation_pub(from, to, -30);
        self.revanche.insert(format!("{to}-{from}"), self.turn + 30);
        vec![GameEvent::UltimatumAccepted { from, to }]
    }

    fn reject_ultimatum(&mut self, from: PlayerId, to: PlayerId) -> Vec<GameEvent> {
        // отказ — законный повод для войны
        self.hostility.insert(format!("{to}-{from}"), self.turn);
        vec![GameEvent::UltimatumRejected { from, to }]
    }

    pub(crate) fn answer_ultimatum(&mut self, me: PlayerId, from: PlayerId, accept: bool) -> R<Vec<GameEvent>> {
        let u = self.ultimatums.remove(&format!("{from}-{me}")).ok_or("Ультиматума нет")?;
        Ok(if accept { self.fulfil_ultimatum(from, me, &u.terms) } else { self.reject_ultimatum(from, me) })
    }

    /// Истёкшие ультиматумы — отклонены.
    pub(crate) fn ultimatum_round(&mut self) -> Vec<GameEvent> {
        let turn = self.turn;
        let expired: Vec<String> = self.ultimatums.iter().filter(|(_, u)| u.deadline <= turn).map(|(k, _)| k.clone()).collect();
        let mut ev = Vec::new();
        for k in expired {
            self.ultimatums.remove(&k);
            if let Some((a, b)) = k.split_once('-') {
                if let (Ok(a), Ok(b)) = (a.parse(), b.parse()) {
                    ev.extend(self.reject_ultimatum(a, b));
                }
            }
        }
        ev
    }

    pub(crate) fn guarantee(&mut self, p: PlayerId, target: PlayerId) -> R<Vec<GameEvent>> {
        if target == p || (target as usize) >= self.players.len() || self.players[target as usize].defeated {
            return Err("Нет такого игрока".into());
        }
        if !self.guarantees.insert((p, target)) {
            self.guarantees.remove(&(p, target));
            return Ok(vec![]);
        }
        self.add_relation_pub(p, target, 10);
        Ok(vec![GameEvent::Guaranteed { by: p, target }])
    }

    pub(crate) fn set_neutral(&mut self, p: PlayerId, on: bool) -> R<Vec<GameEvent>> {
        if on && !self.enemies_of(p).is_empty() && self.victory.realistic {
            return Err("Нейтралитет объявляют в мирное время".into());
        }
        self.players[p as usize].neutral = on;
        if on {
            self.alliances.retain(|(a, b)| *a != p && *b != p);
        }
        Ok(vec![GameEvent::Neutrality { player: p, on }])
    }

    /// Последствия нападения на `on` для гарантов и международной репутации.
    pub(crate) fn war_side_effects(&mut self, p: PlayerId, on: PlayerId, unprovoked: bool) -> Vec<GameEvent> {
        let mut ev = Vec::new();
        if self.players[on as usize].neutral {
            self.add_trust_pub(p, -20);
            self.add_relation_all_pub(p, -10);
        }
        if unprovoked {
            self.aggressions.insert(p, self.turn);
        }
        let guarantors: Vec<PlayerId> = self.guarantees.iter().filter(|(_, t)| *t == on).map(|(g, _)| *g).collect();
        for g in guarantors {
            if g != p && !self.players[g as usize].defeated && !self.is_ally(g, p) && !self.at_war(g, p) {
                self.wars.insert((g.min(p), g.max(p)));
                ev.push(GameEvent::GuaranteeHonored { by: g, against: p });
            }
        }
        // демократия, начавшая войну без повода, платит волей
        if unprovoked && self.players[p as usize].government == Government::Democracy {
            self.change_will(p, -5);
        }
        ev
    }

    /// Переворот в диктатуре после поражений.
    pub(crate) fn coup_round(&mut self, p: PlayerId) -> Vec<GameEvent> {
        let pl = &self.players[p as usize];
        if pl.government != Government::Dictatorship || pl.will >= 20 || self.enemies_of(p).is_empty() {
            return vec![];
        }
        if self.roll_pub() < 0.15 {
            // новая хунта: воля поднята страхом, казна разграблена
            let pl = &mut self.players[p as usize];
            pl.will = (pl.will + 25).min(100);
            pl.money /= 2;
            return vec![GameEvent::Coup { player: p }];
        }
        vec![]
    }

    pub(crate) fn message(&mut self, p: PlayerId, to: PlayerId, text: &str) -> R<Vec<GameEvent>> {
        if to == p || (to as usize) >= self.players.len() {
            return Err("Нет такого игрока".into());
        }
        let text: String = text.chars().filter(|c| !c.is_control()).take(200).collect();
        if text.trim().is_empty() {
            return Err("Пустое сообщение".into());
        }
        Ok(vec![GameEvent::HotLine { from: p, to, text }])
    }

    /// Блоки: группы союзников; глава — сильнейший.
    pub fn blocs(&self) -> Vec<(PlayerId, Vec<PlayerId>)> {
        let n = self.players.len() as PlayerId;
        let mut seen = vec![false; n as usize];
        let mut out = Vec::new();
        for s in 0..n {
            if seen[s as usize] || self.players[s as usize].defeated {
                continue;
            }
            let mut group = vec![s];
            seen[s as usize] = true;
            let mut i = 0;
            while i < group.len() {
                let a = group[i];
                for b in 0..n {
                    if !seen[b as usize] && self.is_ally(a, b) {
                        seen[b as usize] = true;
                        group.push(b);
                    }
                }
                i += 1;
            }
            if group.len() > 1 {
                let leader = *group.iter().max_by_key(|p| (self.score(**p), std::cmp::Reverse(**p))).unwrap();
                group.sort();
                out.push((leader, group));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::state::{GameConfig, PlayerSetup};

    fn three() -> GameState {
        GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b"), PlayerSetup::human("c")], ..GameConfig::default() })
    }

    #[test]
    fn un_sanctions_aggressor_unless_veto() {
        let mut st = three();
        st.turn = 1950 - crate::war::FIRST_YEAR;
        st.world_body_round();
        let w = st.world.clone().unwrap();
        assert_eq!(w.stage, 1);
        // агрессор — не постоянный член: санкции
        let outsider = (0..3u8).find(|p| !w.permanent.contains(p)).unwrap();
        let victim = (0..3u8).find(|p| *p != outsider).unwrap();
        st.exec(outsider, &Command::DeclareWar { on: victim, force: false }).unwrap();
        let ev = st.world_body_round();
        assert!(ev.iter().any(|e| matches!(e, GameEvent::Sanctions { .. })), "{ev:?}");
        assert!(st.check_market(outsider, crate::defs::Material::Food, 10).is_err());
        // постоянный член — вето
        let member = w.permanent[0];
        let other = (0..3u8).find(|p| *p != member && *p != outsider).unwrap();
        st.exec(member, &Command::DeclareWar { on: other, force: false }).unwrap();
        let ev = st.world_body_round();
        assert!(ev.iter().any(|e| matches!(e, GameEvent::SanctionsVetoed { .. })), "{ev:?}");
    }

    #[test]
    fn intel_reveals_estimates_and_guarantees_bring_wars() {
        let mut st = three();
        st.players[1].money = 437;
        assert_eq!(st.view_for(0).players[1].money, 0);
        st.players[0].intel.insert(1, 65);
        assert_eq!(st.view_for(0).players[1].money, 435, "разведка видит с точностью до 5");
        // гарантия: нападение на подопечного — война с гарантом
        st.exec(2, &Command::Guarantee { target: 1 }).unwrap();
        let ev = st.exec(0, &Command::DeclareWar { on: 1, force: false }).unwrap();
        assert!(ev.iter().any(|e| matches!(e, GameEvent::GuaranteeHonored { by: 2, .. })), "{ev:?}");
        assert!(st.at_war(0, 2));
        // ультиматум: отказ даёт повод для войны
        let mut st = three();
        let town_terms = crate::war::PeaceTerms { cities: vec![], money: 50 };
        st.exec(0, &Command::Ultimatum { to: 1, terms: town_terms }).unwrap();
        st.exec(1, &Command::AnswerUltimatum { from: 0, accept: false }).unwrap();
        assert!(st.casus_belli(0, 1));
    }
}
