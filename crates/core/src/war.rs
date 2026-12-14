//! Война и мир по-настоящему: объявление войны, воля к сопротивлению и
//! капитуляция, перенос столицы и партизаны, мирный договор с военным счётом,
//! перемирие, пакт о ненападении, отношения и доверие, ленд-лиз, условия
//! победы (коалиция, экономика, конец по дате, ядерная зима) и память тумана
//! войны («исследовано» — последнее увиденное, «под наблюдением» — вживую).

use crate::command::GameEvent;
use crate::defs::{BuildingKind, Infra, Material, Stock};
use crate::hex::Hex;
use crate::map::Slot;
use crate::state::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

type R<T = ()> = Result<T, String>;

/// Через сколько ходов временная столица становится постоянной.
pub const TEMP_CAPITAL_TURNS: u32 = 15;
/// Перенос временной столицы — не чаще, чем раз в столько ходов.
pub const MOVE_CAPITAL_EVERY: u32 = 5;
pub const MOVE_CAPITAL_COST: i64 = 100;
pub const REBUILD_COST: i64 = 400;
pub const REBUILD_STEEL: i64 = 60;
/// Перемирие после мира, ходов.
pub const TRUCE_TURNS: u32 = 15;
/// Денонсированный пакт действует ещё столько ходов.
pub const DENOUNCE_TURNS: u32 = 3;
/// Сумма заражения по карте, после которой наступает ядерная зима.
pub const NUCLEAR_WINTER: u32 = 300;
/// Экономический перевес: доля мира (%) и сколько ходов подряд.
pub const ECON_SHARE: i64 = 60;
pub const ECON_TURNS: u32 = 10;
/// Первый год партии: ход 1 — 1900 год.
pub const FIRST_YEAR: u32 = 1899;

/// Ответ проверки: нападение без объявления войны требует подтверждения.
pub const NEED_DECLARE: &str = "Войны с этой державой нет — напасть без объявления войны?";
/// Ответ проверки: объявление войны нарушает пакт или перемирие.
pub const NEED_BREAK: &str = "Действует пакт о ненападении или перемирие — нарушить договор?";

/// Все ответы проверок, на которые интерфейс спрашивает подтверждение.
pub fn needs_confirm(err: &str) -> bool {
    err == NEED_CONFIRM || err == NEED_DECLARE || err == NEED_BREAK
}

/// Условия победы.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VictoryRules {
    /// Реалистичные правила: капитуляция, перенос столицы, объявление войны, мир.
    /// Иначе — классика: потеря мэрии означает поражение.
    pub realistic: bool,
    /// Победа коалиции союзников.
    pub coalition: bool,
    /// Экономическая победа.
    pub economic: bool,
    /// Конец партии в этом году (победа по очкам).
    pub end_year: Option<u16>,
    /// Ядерная зима: все проигрывают.
    pub nuclear_winter: bool,
}

impl Default for VictoryRules {
    /// Старые миры — классические правила.
    fn default() -> Self {
        VictoryRules { realistic: false, coalition: false, economic: false, end_year: None, nuclear_winter: false }
    }
}

impl VictoryRules {
    pub fn realistic() -> Self {
        VictoryRules { realistic: true, coalition: true, economic: false, end_year: Some(2000), nuclear_winter: true }
    }

    pub fn classic() -> Self {
        Self::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VictoryReason {
    /// Остальные выбыли или капитулировали.
    Conquest,
    Coalition,
    Economic,
    /// Конец по дате, победа по очкам.
    Date,
    /// Ядерная зима — проиграли все.
    NuclearWinter,
}

impl VictoryReason {
    pub fn name(self) -> &'static str {
        match self {
            VictoryReason::Conquest => "военная победа",
            VictoryReason::Coalition => "победа коалиции",
            VictoryReason::Economic => "экономическое превосходство",
            VictoryReason::Date => "конец эпохи — победа по очкам",
            VictoryReason::NuclearWinter => "ядерная зима — проиграли все",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub winners: Vec<PlayerId>,
    pub reason: VictoryReason,
    /// Очки держав на момент конца партии.
    #[serde(default)]
    pub scores: Vec<(PlayerId, i64)>,
}

/// Условия мира: предлагающий требует у получателя города и репарации
/// (отрицательные — платит сам предлагающий).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PeaceTerms {
    pub cities: Vec<Hex>,
    pub money: i64,
}

impl PeaceTerms {
    /// Цена требований в очках военного счёта.
    pub fn value(&self) -> i64 {
        self.cities.len() as i64 * 25 + self.money.max(0) / 10
    }
}

/// Пакт о ненападении.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pact {
    pub since: u32,
    /// Денонсирован: действует до этого хода.
    #[serde(default)]
    pub until: Option<u32>,
}

/// Ленд-лиз в пути.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shipment {
    pub from: PlayerId,
    pub to: PlayerId,
    pub stock: Stock,
    pub money: i64,
    pub arrive: u32,
}

/// Характер компьютерного правителя.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Personality {
    /// Ищет союзов и коалиций.
    #[default]
    Alliance,
    /// Воюет чаще, легче нарушает договоры.
    Aggressor,
    /// Торгует, воюет неохотно.
    Trader,
    /// Держится особняком.
    Isolationist,
}

impl Personality {
    pub fn for_player(seed: u64, i: usize) -> Self {
        match (seed as usize).wrapping_add(i * 3) % 4 {
            0 => Personality::Aggressor,
            1 => Personality::Trader,
            2 => Personality::Isolationist,
            _ => Personality::Alliance,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Personality::Alliance => "ищет союзников",
            Personality::Aggressor => "агрессор",
            Personality::Trader => "торговец",
            Personality::Isolationist => "изоляционист",
        }
    }
}

/// Что игрок помнит о чужом в клетках вне наблюдения.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeenMemory {
    pub buildings: BTreeMap<u32, Building>,
    /// Индекс клетки → (сети, владелец сетей).
    pub infra: BTreeMap<u32, (u8, Option<PlayerId>)>,
    /// Ход, когда клетку видели в последний раз (индекс клетки → ход).
    pub when: BTreeMap<u32, u32>,
}

/// Ключ пары держав (меньший номер первым).
pub fn pk(a: PlayerId, b: PlayerId) -> String {
    format!("{}-{}", a.min(b), a.max(b))
}

fn pair(a: PlayerId, b: PlayerId) -> (PlayerId, PlayerId) {
    (a.min(b), a.max(b))
}

/// Константа псевдослучайного распределения (как в Dota): шанс k-й попытки
/// = C·k, в среднем выходит номинальный шанс `p`.
pub fn prd_c(p: f64) -> f64 {
    if p <= 0.0 {
        return 0.0;
    }
    if p >= 1.0 {
        return 1.0;
    }
    let avg = |c: f64| {
        // ожидаемое число попыток до успеха
        let (mut e, mut fail) = (0.0, 1.0);
        let mut k = 1.0;
        while fail > 1e-9 && k < 1000.0 {
            let pk = (c * k).min(1.0);
            e += k * fail * pk;
            fail *= 1.0 - pk;
            k += 1.0;
        }
        1.0 / e
    };
    let (mut lo, mut hi) = (0.0, p);
    for _ in 0..60 {
        let mid = (lo + hi) / 2.0;
        if avg(mid) < p {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    (lo + hi) / 2.0
}

impl GameState {
    // ---------- календарь и итог ----------

    pub fn year(&self) -> u32 {
        FIRST_YEAR + self.age()
    }

    /// Лет с начала партии.
    /// Ходы считаются с 1: первый ход — январь 1900 г. (при ходе-годе age == turn).
    pub fn age(&self) -> u32 {
        self.turn.saturating_sub(1) * self.months.max(1) as u32 / 12 + u32::from(self.turn > 0)
    }

    /// Ходов в году: 1 (ход — год), 2 (полгода), 4 (квартал), 12 (месяц).
    pub fn turns_per_year(&self) -> i64 {
        (12 / self.months.max(1) as i64).max(1)
    }

    /// Ход годового бюджета: в конце года (при ходе-годе — каждый ход).
    pub fn budget_turn(&self) -> bool {
        self.turn as i64 % self.turns_per_year() == 0
    }

    /// Ходов до ближайшего бюджета (0 — бюджет в конце этого хода).
    pub fn turns_to_budget(&self) -> i64 {
        let k = self.turns_per_year();
        (k - self.turn as i64 % k) % k
    }

    /// Дата хода для интерфейса: «1925 г.», «1925 г., II полугодие», «1925 г., III кв.».
    pub fn date(&self) -> String {
        let m = self.months.max(1) as u32;
        let part = (self.turn.saturating_sub(1) * m % 12) / m;
        const MONTHS: [&str; 12] = ["январь", "февраль", "март", "апрель", "май", "июнь", "июль", "август", "сентябрь", "октябрь", "ноябрь", "декабрь"];
        const ROMAN: [&str; 12] = ["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII"];
        match m {
            12.. => format!("{} г.", self.year()),
            6 => format!("{} г., {} полугодие", self.year(), ROMAN[part as usize]),
            3 => format!("{} г., {} кв.", self.year(), ROMAN[part as usize]),
            1 => format!("{} {} г.", MONTHS[part as usize], self.year()),
            _ => format!("{} г., {} мес.", self.year(), part + 1),
        }
    }

    /// Сколько ходов строится здание: от полугода (дешёвые) до двух лет (дорогие).
    pub fn construction_turns(&self, kind: BuildingKind) -> u8 {
        if self.instant_build {
            return 0;
        }
        let c = kind.def().cost;
        let half_years = if c <= 45 { 1 } else if c <= 90 { 2 } else if c <= 150 { 3 } else { 4 };
        ((half_years * self.turns_per_year() + 1) / 2).clamp(1, 48) as u8
    }

    /// Строек идёт одновременно.
    pub fn under_construction(&self, p: PlayerId) -> usize {
        self.buildings.values().filter(|b| b.owner == p && b.building > 0).count()
    }

    /// Стройбригад: две у мэрии и по одной у каждого города.
    pub fn crews(&self, p: PlayerId) -> usize {
        1 + self.buildings.values().filter(|b| b.owner == p && b.kind.is_city()).count()
    }

    /// Партия окончена (есть победитель или все проиграли).
    pub fn is_over(&self) -> bool {
        self.winner.is_some() || self.outcome.is_some()
    }

    // ---------- война и мир ----------

    /// Идёт ли война между державами. Классика: все, кроме союзников, — враги.
    pub fn at_war(&self, a: PlayerId, b: PlayerId) -> bool {
        if a == b {
            return false;
        }
        if !self.victory.realistic {
            return !self.is_ally(a, b);
        }
        self.wars.contains(&pair(a, b))
    }

    /// С кем держава воюет.
    pub fn enemies_of(&self, p: PlayerId) -> Vec<PlayerId> {
        (0..self.players.len() as PlayerId).filter(|&e| e != p && !self.players[e as usize].defeated && self.at_war(p, e)).collect()
    }

    pub fn relation(&self, a: PlayerId, b: PlayerId) -> i32 {
        self.relations.get(&pk(a, b)).copied().unwrap_or(0)
    }

    pub(crate) fn add_relation(&mut self, a: PlayerId, b: PlayerId, d: i32) {
        if a == b {
            return;
        }
        let v = self.relations.entry(pk(a, b)).or_insert(0);
        *v = (*v + d).clamp(-100, 100);
    }

    /// Все остальные державы меняют отношение к `p`.
    fn add_relation_all(&mut self, p: PlayerId, d: i32, except: PlayerId) {
        for o in 0..self.players.len() as PlayerId {
            if o != p && o != except {
                self.add_relation(p, o, d);
            }
        }
    }

    pub(crate) fn add_relation_pub(&mut self, a: PlayerId, b: PlayerId, d: i32) {
        self.add_relation(a, b, d)
    }

    pub(crate) fn add_relation_all_pub(&mut self, p: PlayerId, d: i32) {
        self.add_relation_all(p, d, p)
    }

    pub(crate) fn add_trust_pub(&mut self, p: PlayerId, d: i32) {
        self.add_trust(p, d)
    }

    fn add_trust(&mut self, p: PlayerId, d: i32) {
        let t = &mut self.players[p as usize].trust;
        *t = (*t + d).clamp(0, 100);
    }

    /// Перемирие: до какого хода.
    pub fn truce_until(&self, a: PlayerId, b: PlayerId) -> Option<u32> {
        self.truces.get(&pk(a, b)).copied().filter(|&t| t > self.turn)
    }

    pub fn pact(&self, a: PlayerId, b: PlayerId) -> Option<Pact> {
        self.pacts.get(&pk(a, b)).copied()
    }

    /// Пакт или перемирие связывают руки (денонсированный пакт — до конца срока).
    pub fn bound_by_treaty(&self, a: PlayerId, b: PlayerId) -> bool {
        self.truce_until(a, b).is_some() || self.pact(a, b).is_some_and(|p| p.until.is_none_or(|u| u > self.turn))
    }

    /// Есть ли повод для войны: противник недавно нападал на нас или наших союзников.
    pub fn casus_belli(&self, p: PlayerId, on: PlayerId) -> bool {
        let hit = |a: PlayerId, b: PlayerId| self.hostility.get(&format!("{a}-{b}")).is_some_and(|&t| self.turn.saturating_sub(t) < 10);
        let revanche = self.revanche.get(&format!("{p}-{on}")).is_some_and(|&t| t > self.turn);
        revanche || hit(on, p) || (0..self.players.len() as PlayerId).any(|a| self.is_ally(p, a) && hit(on, a))
    }

    /// Нападение на державу, с которой нет войны: нужно подтверждение.
    pub fn check_hostile_act(&self, p: PlayerId, owner: PlayerId, force: bool) -> R {
        if !self.victory.realistic || owner == p || self.is_ally(owner, p) || self.at_war(p, owner) {
            return Ok(());
        }
        if self.players.get(owner as usize).is_none_or(|o| o.defeated) {
            return Ok(());
        }
        if !force {
            return Err(if self.bound_by_treaty(p, owner) { NEED_BREAK } else { NEED_DECLARE }.into());
        }
        Ok(())
    }

    /// Начать боевые действия против `owner`, если войны ещё нет (внезапное нападение).
    pub(crate) fn open_hostilities(&mut self, p: PlayerId, owner: PlayerId) -> Vec<GameEvent> {
        if !self.victory.realistic || owner == p || self.is_ally(owner, p) || self.at_war(p, owner) || self.players.get(owner as usize).is_none_or(|o| o.defeated) {
            return vec![];
        }
        self.start_war(p, owner, true)
    }

    pub fn check_declare_war(&self, p: PlayerId, on: PlayerId, force: bool) -> R {
        if on == p || (on as usize) >= self.players.len() || self.players[on as usize].defeated {
            return Err("Нет такого игрока".into());
        }
        if !self.victory.realistic {
            return Err("В классических правилах война идёт без объявления".into());
        }
        if self.at_war(p, on) {
            return Err("Война уже идёт".into());
        }
        if self.players[p as usize].neutral {
            return Err("Сначала откажитесь от нейтралитета".into());
        }
        if self.is_ally(p, on) {
            return Err("Сначала разорвите союз".into());
        }
        if self.bound_by_treaty(p, on) && !force {
            return Err(NEED_BREAK.into());
        }
        Ok(())
    }

    pub(crate) fn declare_war(&mut self, p: PlayerId, on: PlayerId, force: bool) -> R<Vec<GameEvent>> {
        self.check_declare_war(p, on, force)?;
        Ok(self.start_war(p, on, false))
    }

    /// Война началась: последствия для репутации, воли, союзников.
    fn start_war(&mut self, p: PlayerId, on: PlayerId, surprise: bool) -> Vec<GameEvent> {
        let mut ev = Vec::new();
        let treachery = self.bound_by_treaty(p, on);
        let cb = self.casus_belli(p, on);
        self.wars.insert(pair(p, on));
        self.pacts.remove(&pk(p, on));
        self.truces.remove(&pk(p, on));
        self.peace_offers.remove(&format!("{p}-{on}"));
        self.peace_offers.remove(&format!("{on}-{p}"));
        self.add_relation(p, on, -40);
        if treachery {
            // вероломство: доверие рушится, жертва сплачивается, внезапность
            self.add_trust(p, -30);
            self.add_relation(p, on, -100);
            self.add_relation_all(p, -20, on);
            self.change_will(on, 20);
            for u in self.units.values_mut().filter(|u| u.owner == on) {
                u.entered = self.turn;
            }
            ev.push(GameEvent::TreatyBroken { by: p, with: on });
        }
        if surprise {
            self.add_trust(p, -15);
            self.add_relation(p, on, -40);
            self.add_relation_all(p, -10, on);
            self.change_will(on, 10);
        } else if !cb {
            // война без повода непопулярна дома
            self.add_trust(p, -5);
            self.change_will(p, -5);
        }
        ev.push(GameEvent::WarDeclared { by: p, on, surprise });
        ev.extend(self.war_side_effects(p, on, surprise || treachery || !cb));
        // оборонительный союз: союзники жертвы вступают в войну
        for a in 0..self.players.len() as PlayerId {
            if a != p && a != on && !self.players[a as usize].defeated && self.is_ally(a, on) && !self.is_ally(a, p) && !self.at_war(a, p) && !self.bound_by_treaty(a, p) {
                self.wars.insert(pair(a, p));
                self.add_relation(a, p, -30);
                ev.push(GameEvent::AllyJoinsWar { ally: a, against: p });
            }
        }
        ev
    }

    // ---------- воля к сопротивлению ----------

    pub(crate) fn change_will(&mut self, p: PlayerId, d: i32) {
        if !self.victory.realistic {
            return;
        }
        // удары по воле мягче: держава сдаётся не сразу
        let d = if d < 0 { (d * crate::balance::econ("will_loss_pct", 60) as i32 / 100).min(-1) } else { d };
        if let Some(pl) = self.players.get_mut(p as usize) {
            pl.will = (pl.will + d).clamp(0, 100);
        }
    }

    /// Ежеходовое изменение воли — в пересчёте на год (в коротком ходе меньше), с переносом остатка.
    fn drift_will(&mut self, p: PlayerId, per_year: i32) {
        let m = self.months.max(1) as i32;
        let pl = &mut self.players[p as usize];
        pl.will_carry += per_year * m;
        let whole = pl.will_carry / 12;
        pl.will_carry -= whole * 12;
        if whole != 0 && self.victory.realistic {
            let pl = &mut self.players[p as usize];
            pl.will = (pl.will + whole).clamp(0, 100);
        }
    }

    fn add_score(&mut self, by: PlayerId, against: PlayerId, v: i64) {
        if by != against {
            *self.war_score.entry(format!("{by}-{against}")).or_insert(0) += v.max(1);
        }
    }

    pub fn score_vs(&self, a: PlayerId, b: PlayerId) -> i64 {
        self.war_score.get(&format!("{a}-{b}")).copied().unwrap_or(0)
    }

    /// Юнит погиб: воля, военный счёт, опыт победителя.
    pub(crate) fn on_unit_lost(&mut self, owner: PlayerId, kind: crate::defs::UnitKind, by: Option<PlayerId>, killer: Option<u32>) {
        let d = kind.def();
        // потери бьют по воле пропорционально длине хода: в коротком ходе боёв больше
        self.drift_will(owner, if d.naval { -3 } else { -2 });
        if let Some(a) = by.filter(|a| *a != owner) {
            self.drift_will(a, 1);
            self.add_score(a, owner, d.cost / 10);
        }
        if let Some(k) = killer.and_then(|k| self.units.get_mut(&k)) {
            k.xp += 1;
        }
    }

    /// Здание разрушено: воля, военный счёт, потеря столицы.
    pub(crate) fn on_building_lost(&mut self, b: &Building, by: Option<PlayerId>) -> Vec<GameEvent> {
        let mut ev = Vec::new();
        let v = match b.kind {
            BuildingKind::CityHall => 50,
            BuildingKind::Town => 25,
            k => k.def().cost / 10,
        };
        if let Some(a) = by.filter(|a| *a != b.owner) {
            self.add_score(a, b.owner, v);
        }
        if let Some(t) = self.map.get_mut(b.hex) {
            t.scar = t.scar.max(10);
        }
        if b.kind.is_city() {
            self.city_lost(b);
        }
        match b.kind {
            BuildingKind::CityHall => ev.extend(self.lose_city_hall(b.owner, b.hex)),
            BuildingKind::Town => {
                self.change_will(b.owner, -15);
                let seat = self.players[b.owner as usize].city_hall == b.hex;
                if seat && self.victory.realistic {
                    ev.extend(self.relocate_capital(b.owner));
                }
            }
            _ => {}
        }
        ev
    }

    /// Мэрия разрушена: классика — поражение, иначе — перенос столицы.
    pub(crate) fn lose_city_hall(&mut self, p: PlayerId, hex: Hex) -> Vec<GameEvent> {
        if !self.victory.realistic {
            return self.defeat(p);
        }
        self.change_will(p, -35);
        self.players[p as usize].old_capital = Some(hex);
        self.relocate_capital(p)
    }

    /// Временная столица — в город, дальше всех от врага; нет городов — партизаны.
    fn relocate_capital(&mut self, p: PlayerId) -> Vec<GameEvent> {
        let enemies: Vec<Hex> = self.units.values().filter(|u| u.owner != p && self.at_war(p, u.owner)).map(|u| u.hex).collect();
        let towns: Vec<Hex> = self.buildings.values().filter(|b| b.owner == p && b.kind == BuildingKind::Town).map(|b| b.hex).collect();
        let turn = self.turn;
        let best = towns.into_iter().max_by_key(|h| (enemies.iter().map(|e| self.map.dist(*e, *h)).min().unwrap_or(1000), std::cmp::Reverse(*h)));
        let pl = &mut self.players[p as usize];
        pl.temp_since = Some(turn);
        match best {
            Some(h) => {
                pl.city_hall = h;
                pl.capital_moved = turn;
                vec![GameEvent::CapitalMoved { player: p, hex: h }]
            }
            None => vec![GameEvent::GovernmentInExile { player: p }],
        }
    }

    pub fn check_move_capital(&self, p: PlayerId, hex: Hex) -> R {
        let pl = &self.players[p as usize];
        if pl.temp_since.is_none() {
            return Err("Столица постоянная — переносить незачем".into());
        }
        if !self.building_at(hex, 0).is_some_and(|b| b.owner == p && b.kind == BuildingKind::Town) {
            return Err("Столицу можно перенести только в свой город".into());
        }
        if hex == pl.city_hall {
            return Err("Столица уже здесь".into());
        }
        if pl.capital_moved > 0 && self.turn < pl.capital_moved + MOVE_CAPITAL_EVERY {
            return Err(format!("Переносить столицу можно раз в {MOVE_CAPITAL_EVERY} ходов"));
        }
        if pl.money < MOVE_CAPITAL_COST {
            return Err(format!("Нужно {MOVE_CAPITAL_COST} денег"));
        }
        Ok(())
    }

    pub(crate) fn move_capital(&mut self, p: PlayerId, hex: Hex) -> R<Vec<GameEvent>> {
        self.check_move_capital(p, hex)?;
        let turn = self.turn;
        let pl = &mut self.players[p as usize];
        pl.money -= MOVE_CAPITAL_COST;
        pl.city_hall = hex;
        pl.temp_since = Some(turn);
        pl.capital_moved = turn;
        Ok(vec![GameEvent::CapitalMoved { player: p, hex }])
    }

    pub fn check_rebuild_capital(&self, p: PlayerId) -> R<Hex> {
        let pl = &self.players[p as usize];
        let h = pl.old_capital.ok_or("Мэрия не разрушена")?;
        let t = self.map.get(h).ok_or("За пределами карты")?;
        if t.slots.iter().any(|s| *s != Slot::Empty) {
            return Err("Руины мэрии должны быть свободны (уведите войска из клетки)".into());
        }
        if t.fallout > 0 {
            return Err("Радиоактивное заражение".into());
        }
        if !self.units.values().any(|u| u.owner == p && u.aboard.is_none() && self.map.dist(u.hex, h) <= 1) {
            return Err("Нужен свой отряд у руин мэрии".into());
        }
        if self.units.values().any(|u| u.owner != p && self.at_war(p, u.owner) && self.map.dist(u.hex, h) <= 1) {
            return Err("У руин враг".into());
        }
        if pl.money < REBUILD_COST || pl.stock.steel < REBUILD_STEEL {
            return Err(format!("Нужно {REBUILD_COST} денег и {REBUILD_STEEL} стали"));
        }
        Ok(h)
    }

    pub(crate) fn rebuild_capital(&mut self, p: PlayerId) -> R<Vec<GameEvent>> {
        let h = self.check_rebuild_capital(p)?;
        let turn = self.turn;
        let pl = &mut self.players[p as usize];
        pl.money -= REBUILD_COST;
        pl.stock.add(Material::Steel, -REBUILD_STEEL);
        pl.city_hall = h;
        pl.temp_since = None;
        pl.old_capital = None;
        pl.capital_moved = turn;
        let id = self.alloc_id();
        self.buildings.insert(id, Building { id, kind: BuildingKind::CityHall, owner: p, hex: h, slot: 0, hp: BuildingKind::CityHall.def().hp / 2, pop: 0, loyalty: 100, store: Stock::default(), name: String::new(), rally: None, produce: None, repairing: false, building: 0 });
        let t = self.map.get_mut(h).unwrap();
        t.slots = [Slot::Building(id); 6];
        t.infra_owner = Some(p);
        t.infra |= Infra::Road.bit();
        Ok(vec![GameEvent::CapitalRestored { player: p, hex: h }])
    }

    /// Город становится мэрией (временная столица — постоянной).
    fn promote_to_capital(&mut self, p: PlayerId, hex: Hex) -> Vec<GameEvent> {
        let Some(id) = self.building_at(hex, 0).filter(|b| b.owner == p && b.kind == BuildingKind::Town).map(|b| b.id) else { return vec![] };
        let b = self.buildings.get_mut(&id).unwrap();
        let share = b.hp * 100 / BuildingKind::Town.def().hp.max(1);
        b.kind = BuildingKind::CityHall;
        b.hp = (BuildingKind::CityHall.def().hp * share / 100).max(1);
        let pl = &mut self.players[p as usize];
        pl.city_hall = hex;
        pl.temp_since = None;
        pl.old_capital = None;
        vec![GameEvent::CapitalRestored { player: p, hex }]
    }

    /// Кто выбыл: классика — без мэрии; реализм — ни городов, ни войск.
    pub(crate) fn check_eliminations(&mut self) -> Vec<GameEvent> {
        let mut ev = Vec::new();
        if self.is_over() {
            return ev;
        }
        for p in 0..self.players.len() as PlayerId {
            if self.players[p as usize].defeated {
                continue;
            }
            let out = if self.victory.realistic {
                !self.buildings.values().any(|b| b.owner == p && b.kind.is_city()) && !self.units.values().any(|u| u.owner == p)
            } else {
                !self.buildings.values().any(|b| b.owner == p && b.kind == BuildingKind::CityHall)
            };
            if out {
                ev.extend(self.defeat(p));
            }
        }
        ev.extend(self.check_victory());
        ev
    }

    fn finish(&mut self, reason: VictoryReason, winners: Vec<PlayerId>) -> Vec<GameEvent> {
        self.winner = winners.first().copied();
        let scores = (0..self.players.len() as PlayerId).filter(|p| !self.players[*p as usize].defeated).map(|p| (p, self.score(p))).collect();
        self.outcome = Some(Outcome { winners: winners.clone(), reason, scores });
        let mut ev = Vec::new();
        if let Some(&w) = winners.first() {
            ev.push(GameEvent::Victory { player: w });
        }
        ev.push(GameEvent::GameOver { reason, winners });
        ev
    }

    /// Проверить победу: последний оставшийся, коалиция.
    pub(crate) fn check_victory(&mut self) -> Vec<GameEvent> {
        if self.is_over() || self.players.len() < 2 {
            return vec![];
        }
        let alive: Vec<PlayerId> = self.players.iter().filter(|p| !p.defeated).map(|p| p.id).collect();
        if alive.len() == 1 {
            return self.finish(VictoryReason::Conquest, alive);
        }
        if alive.is_empty() {
            return self.finish(VictoryReason::Conquest, vec![]);
        }
        let someone_out = alive.len() < self.players.len();
        if self.victory.realistic && self.victory.coalition && someone_out {
            let all_allied = alive.iter().all(|a| alive.iter().all(|b| a == b || self.is_ally(*a, *b)));
            if all_allied {
                return self.finish(VictoryReason::Coalition, alive);
            }
        }
        vec![]
    }

    /// Капитуляция: города и постройки — победителю с наибольшим военным счётом.
    pub(crate) fn capitulate(&mut self, p: PlayerId) -> Vec<GameEvent> {
        let to = (0..self.players.len() as PlayerId)
            .filter(|&x| x != p && !self.players[x as usize].defeated && (self.at_war(p, x) || self.score_vs(x, p) > 0))
            .max_by_key(|&x| (self.score_vs(x, p), std::cmp::Reverse(x)));
        let mut ev = vec![GameEvent::Capitulated { player: p, to }];
        let us: Vec<u32> = self.units.values().filter(|u| u.owner == p).map(|u| u.id).collect();
        for id in us {
            self.remove_unit(id);
        }
        match to {
            Some(w) => {
                self.sync_city_pops(p);
                self.sync_city_pops(w);
                for b in self.buildings.values_mut().filter(|b| b.owner == p) {
                    b.owner = w;
                    if b.kind.is_city() {
                        b.loyalty = crate::population::CAPTURED_LOYALTY;
                    }
                    if b.kind == BuildingKind::CityHall {
                        b.kind = BuildingKind::Town;
                        b.hp = b.hp.min(BuildingKind::Town.def().hp);
                    }
                }
                for t in self.map.tiles.iter_mut() {
                    if t.infra != 0 && t.infra_by() == Some(p) {
                        t.infra_owner = Some(w);
                    }
                }
                self.players[w as usize].prestige += 50;
                self.total_from_cities(w);
            }
            None => {
                let bs: Vec<u32> = self.buildings.values().filter(|b| b.owner == p).map(|b| b.id).collect();
                for id in bs {
                    self.remove_building(id);
                }
            }
        }
        let pl = &mut self.players[p as usize];
        pl.capitulated = true;
        pl.defeated = true;
        pl.population = 0;
        self.wars.retain(|(a, b)| *a != p && *b != p);
        self.alliances.retain(|(a, b)| *a != p && *b != p);
        ev.push(GameEvent::PlayerDefeated { player: p });
        ev.extend(self.check_victory());
        ev
    }

    // ---------- мирный договор ----------

    pub fn check_peace(&self, from: PlayerId, to: PlayerId, terms: &PeaceTerms) -> R {
        if to == from || (to as usize) >= self.players.len() || self.players[to as usize].defeated {
            return Err("Нет такого игрока".into());
        }
        if !self.victory.realistic {
            return Err("Мирные договоры — только в реалистичных правилах".into());
        }
        if !self.at_war(from, to) {
            return Err("Войны нет".into());
        }
        let seat = self.players[to as usize].city_hall;
        for h in &terms.cities {
            if !self.building_at(*h, 0).is_some_and(|b| b.owner == to && b.kind == BuildingKind::Town) || *h == seat {
                return Err("Требовать можно только города противника (не столицу)".into());
            }
        }
        let mut uniq = terms.cities.clone();
        uniq.sort();
        uniq.dedup();
        if uniq.len() != terms.cities.len() {
            return Err("Город указан дважды".into());
        }
        if terms.money < 0 && self.players[from as usize].money < -terms.money {
            return Err("Не хватает денег на выплату".into());
        }
        let edge = self.score_vs(from, to) - self.score_vs(to, from);
        if terms.value() > edge.max(0) {
            return Err(format!("Военный перевес ({}) не позволяет таких требований ({})", edge.max(0), terms.value()));
        }
        Ok(())
    }

    pub(crate) fn propose_peace(&mut self, from: PlayerId, to: PlayerId, terms: PeaceTerms) -> R<Vec<GameEvent>> {
        self.check_peace(from, to, &terms)?;
        if self.players[to as usize].ai {
            let accept = crate::ai::accepts_peace(self, to, from, &terms);
            return Ok(if accept {
                self.sign_peace(from, to, &terms)
            } else {
                vec![GameEvent::PeaceProposed { from, to }, GameEvent::PeaceDeclined { from, to }]
            });
        }
        self.peace_offers.insert(format!("{from}-{to}"), terms);
        Ok(vec![GameEvent::PeaceProposed { from, to }])
    }

    pub(crate) fn answer_peace(&mut self, me: PlayerId, from: PlayerId, accept: bool) -> R<Vec<GameEvent>> {
        let terms = self.peace_offers.remove(&format!("{from}-{me}")).ok_or("Предложения нет")?;
        if !accept {
            return Ok(vec![GameEvent::PeaceDeclined { from, to: me }]);
        }
        self.check_peace(from, me, &terms)?;
        Ok(self.sign_peace(from, me, &terms))
    }

    fn sign_peace(&mut self, from: PlayerId, to: PlayerId, terms: &PeaceTerms) -> Vec<GameEvent> {
        for h in &terms.cities {
            self.transfer_city(*h, to, from);
        }
        let (payer, payee, amount) = if terms.money >= 0 { (to, from, terms.money) } else { (from, to, -terms.money) };
        let paid = amount.min(self.players[payer as usize].money.max(0));
        self.players[payer as usize].money -= paid;
        self.players[payee as usize].money += paid;
        self.wars.remove(&pair(from, to));
        self.truces.insert(pk(from, to), self.turn + TRUCE_TURNS);
        for k in [format!("{from}-{to}"), format!("{to}-{from}")] {
            self.war_score.remove(&k);
            self.hostility.remove(&k);
            self.peace_offers.remove(&k);
        }
        self.add_relation(from, to, 10);
        if terms.value() > 0 {
            self.players[from as usize].prestige += 10;
        }
        // жёсткий мир рождает реваншизм: долгая обида и повод для новой войны
        if terms.value() >= 50 {
            self.add_relation(from, to, -40);
            self.revanche.insert(format!("{to}-{from}"), self.turn + 30);
        }
        vec![GameEvent::PeaceSigned { a: from, b: to, cities: terms.cities.len(), money: if terms.money >= 0 { paid } else { -paid } }]
    }

    /// Передать город со всем, что строилось вокруг него.
    pub(crate) fn transfer_city(&mut self, hex: Hex, from: PlayerId, to: PlayerId) {
        let cities: Vec<Hex> = self.buildings.values().filter(|b| b.owner == from && b.kind.is_city()).map(|b| b.hex).collect();
        let mine = |st: &GameState, h: Hex| {
            let d = st.map.dist(h, hex);
            d <= TOWN_RADIUS && cities.iter().all(|c| *c == hex || st.map.dist(*c, h) > d)
        };
        self.sync_city_pops(from);
        self.sync_city_pops(to);
        let ids: Vec<u32> = self.buildings.values().filter(|b| b.owner == from && b.kind != BuildingKind::CityHall && mine(self, b.hex)).map(|b| b.id).collect();
        for id in ids {
            let b = self.buildings.get_mut(&id).unwrap();
            b.owner = to;
            if b.kind.is_city() {
                b.loyalty = crate::population::CAPTURED_LOYALTY;
            }
        }
        self.total_from_cities(from);
        self.total_from_cities(to);
        let hexes: Vec<Hex> = hex.range(TOWN_RADIUS).map(|h| self.map.canon(h)).filter(|h| mine(self, *h)).collect();
        for h in &hexes {
            if let Some(t) = self.map.get_mut(*h) {
                if t.infra != 0 && t.infra_by() == Some(from) {
                    t.infra_owner = Some(to);
                }
            }
        }
        // войска уходят: отряды в отданных клетках демобилизуются
        let us: Vec<u32> = self.units.values().filter(|u| u.owner == from && u.aboard.is_none() && hexes.contains(&u.hex)).map(|u| u.id).collect();
        for id in us {
            let r = self.units[&id].kind.def().recruits;
            let h = self.units[&id].hex;
            self.remove_unit(id);
            if let Some(c) = self.city_for(from, h) {
                self.add_people(from, c, r);
            }
        }
    }

    // ---------- пакт о ненападении ----------

    pub(crate) fn propose_pact(&mut self, me: PlayerId, to: PlayerId) -> R<Vec<GameEvent>> {
        if to == me || (to as usize) >= self.players.len() || self.players[to as usize].defeated {
            return Err("Нет такого игрока".into());
        }
        if self.at_war(me, to) && self.victory.realistic {
            return Err("Идёт война — сначала мир".into());
        }
        if self.pact(me, to).is_some() {
            return Err("Пакт уже есть".into());
        }
        if self.pact_offers.remove(&(to, me)) {
            return Ok(self.sign_pact(me, to));
        }
        if self.players[to as usize].ai {
            return Ok(if crate::ai::accepts_pact(self, to, me) {
                self.sign_pact(me, to)
            } else {
                vec![GameEvent::PactProposed { from: me, to }, GameEvent::PactDeclined { from: me, to }]
            });
        }
        self.pact_offers.insert((me, to));
        Ok(vec![GameEvent::PactProposed { from: me, to }])
    }

    fn sign_pact(&mut self, a: PlayerId, b: PlayerId) -> Vec<GameEvent> {
        self.pacts.insert(pk(a, b), Pact { since: self.turn, until: None });
        self.pact_offers.remove(&(a, b));
        self.pact_offers.remove(&(b, a));
        self.add_relation(a, b, 10);
        vec![GameEvent::PactSigned { a, b }]
    }

    pub(crate) fn answer_pact(&mut self, me: PlayerId, from: PlayerId, accept: bool) -> R<Vec<GameEvent>> {
        if !self.pact_offers.remove(&(from, me)) {
            return Err("Предложения нет".into());
        }
        Ok(if accept { self.sign_pact(from, me) } else { vec![GameEvent::PactDeclined { from, to: me }] })
    }

    pub(crate) fn denounce_pact(&mut self, me: PlayerId, with: PlayerId) -> R<Vec<GameEvent>> {
        let key = pk(me, with);
        let p = self.pacts.get_mut(&key).ok_or("Пакта нет")?;
        if p.until.is_some() {
            return Err("Пакт уже денонсирован".into());
        }
        let until = self.turn + DENOUNCE_TURNS;
        p.until = Some(until);
        self.add_relation(me, with, -10);
        Ok(vec![GameEvent::PactDenounced { by: me, with, until }])
    }

    // ---------- политика и ленд-лиз ----------

    pub(crate) fn set_policy(&mut self, p: PlayerId, tax: u8, war_economy: bool) -> R<Vec<GameEvent>> {
        if tax > 2 {
            return Err("Неверная ставка налогов".into());
        }
        let pl = &mut self.players[p as usize];
        pl.tax = tax;
        pl.war_economy = war_economy;
        Ok(vec![])
    }

    pub fn check_lend_lease(&self, p: PlayerId, to: PlayerId, give: &Stock, money: i64) -> R<u32> {
        if to == p || (to as usize) >= self.players.len() || self.players[to as usize].defeated {
            return Err("Нет такого игрока".into());
        }
        if self.at_war(p, to) && self.victory.realistic {
            return Err("Врагу помощь не отправляют".into());
        }
        let neg = Material::ALL.iter().any(|m| give.get(*m) < 0);
        if neg || money < 0 || (money == 0 && Material::ALL.iter().all(|m| give.get(*m) == 0)) {
            return Err("Пустая или неверная поставка".into());
        }
        let pl = &self.players[p as usize];
        if pl.money < money || Material::ALL.iter().any(|m| pl.stock.get(*m) < give.get(*m)) {
            return Err("Нет столько на складе".into());
        }
        // поставка идёт морем или по дорогам: дольше на большие расстояния
        let d = self.map.dist(self.players[p as usize].city_hall, self.players[to as usize].city_hall);
        Ok(self.turn + 2 + d as u32 / 8)
    }

    pub(crate) fn lend_lease(&mut self, p: PlayerId, to: PlayerId, give: Stock, money: i64) -> R<Vec<GameEvent>> {
        let arrive = self.check_lend_lease(p, to, &give, money)?;
        let pl = &mut self.players[p as usize];
        pl.money -= money;
        for m in Material::ALL {
            pl.stock.add(m, -give.get(m));
        }
        self.shipments.push(Shipment { from: p, to, stock: give, money, arrive });
        Ok(vec![])
    }

    // ---------- очки ----------

    /// Экономический индекс: доход + производство стали и снаряжения + население.
    pub fn econ_index(&self, p: PlayerId) -> i64 {
        if self.players[p as usize].defeated {
            return 0;
        }
        let rep = self.economy(p);
        let made = |m: Material| rep.materials.get(&m).copied().unwrap_or(0).max(0);
        (rep.income.max(0) + 5 * made(Material::Steel) + 5 * made(Material::Equipment) + rep.population).max(0)
    }

    /// Очки для конца партии по дате.
    pub fn score(&self, p: PlayerId) -> i64 {
        let pl = &self.players[p as usize];
        if pl.defeated {
            return 0;
        }
        let cities = self.buildings.values().filter(|b| b.owner == p && b.kind.is_city()).count() as i64;
        pl.population.max(0) + 20 * cities + 10 * pl.techs.len() as i64 + self.econ_index(p) + pl.prestige
    }

    /// Первым в мире: престиж.
    pub(crate) fn first_in_world(&mut self, p: PlayerId, what: &str, prestige: i64) {
        if self.firsts.insert(what.to_string()) {
            self.players[p as usize].prestige += prestige;
        }
    }

    // ---------- новый ход ----------

    /// Мировые часы: воля, договоры, отношения, столицы, победа.
    pub(crate) fn round_update(&mut self) -> Vec<GameEvent> {
        let mut ev = Vec::new();
        if self.is_over() {
            return ev;
        }
        let n = self.players.len() as PlayerId;
        // ленд-лиз в пути
        let (arrived, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.shipments).into_iter().partition(|s| s.arrive <= self.turn);
        self.shipments = rest;
        for s in arrived {
            if self.players[s.to as usize].defeated {
                continue;
            }
            let pl = &mut self.players[s.to as usize];
            pl.money += s.money;
            for m in Material::ALL {
                pl.stock.add(m, s.stock.get(m));
            }
            self.add_relation(s.from, s.to, 5);
            ev.push(GameEvent::AidArrived { from: s.from, to: s.to });
        }
        // ракеты собраны
        for p in 0..n {
            let turn = self.turn;
            let pl = &mut self.players[p as usize];
            let before = pl.assembling.len();
            pl.assembling.retain(|&t| t > turn);
            let done = before - pl.assembling.len();
            if done > 0 {
                pl.nukes += done as u32;
                ev.push(GameEvent::NukeBuilt { player: p });
            }
        }
        // рынок возвращается к обычным ценам
        for v in self.market.values_mut() {
            let gap = 100 - *v;
            *v += if gap.abs() < 7 { gap } else { gap * 15 / 100 };
        }
        self.market.retain(|_, v| *v != 100);
        if !self.victory.realistic {
            return ev;
        }
        ev.extend(self.world_body_round());
        ev.extend(self.ultimatum_round());
        for p in 0..n {
            if !self.players[p as usize].defeated {
                ev.extend(self.intel_round(p));
                ev.extend(self.coup_round(p));
            }
        }
        // договоры истекают
        let turn = self.turn;
        self.truces.retain(|_, t| *t > turn);
        self.pacts.retain(|_, p| p.until.is_none_or(|u| u > turn));
        // отношения: война ссорит, общий враг сближает, старое забывается
        for a in 0..n {
            for b in a + 1..n {
                if self.players[a as usize].defeated || self.players[b as usize].defeated {
                    continue;
                }
                let d = if self.at_war(a, b) {
                    -2
                } else if (0..n).any(|c| c != a && c != b && self.at_war(a, c) && self.at_war(b, c)) {
                    2
                } else {
                    let v = self.relation(a, b);
                    if turn % 2 == 0 { -v.signum() } else { 0 }
                };
                self.add_relation(a, b, d);
            }
        }
        for p in 0..n {
            if self.players[p as usize].defeated {
                continue;
            }
            if turn % 3 == 0 {
                self.add_trust(p, if self.players[p as usize].trust < 50 { 1 } else { 0 });
            }
            // жители захваченных городов привыкают к новой власти
            for b in self.buildings.values_mut().filter(|b| b.owner == p && b.kind.is_city()) {
                b.loyalty = (b.loyalty + 4).min(100);
            }
            // воля к сопротивлению
            let at_war = !self.enemies_of(p).is_empty();
            let mut d = 0;
            if at_war {
                d -= 1; // усталость от войны
                if self.players[p as usize].stock.equipment == 0 {
                    d -= 2;
                }
                let occupiers = self.units.values().filter(|u| u.owner != p && !u.kind.def().naval && self.at_war(p, u.owner) && self.in_reach(p, u.hex)).count() as i32;
                d -= occupiers.min(5);
            } else {
                let attacked = (0..n).any(|e| self.hostility.get(&format!("{e}-{p}")).is_some_and(|&t| turn.saturating_sub(t) < 5));
                if !attacked {
                    d += 3;
                }
            }
            match self.players[p as usize].tax {
                0 => d += 1,
                2 => d -= 1,
                _ => {}
            }
            if self.players[p as usize].war_economy {
                d -= 1;
            }
            self.drift_will(p, d);
            // временная столица становится постоянной
            if let Some(since) = self.players[p as usize].temp_since {
                if turn >= since + TEMP_CAPITAL_TURNS {
                    let seat = self.players[p as usize].city_hall;
                    ev.extend(self.promote_to_capital(p, seat));
                }
            }
        }
        // капитуляция
        for p in 0..n {
            if !self.players[p as usize].defeated && self.players[p as usize].will <= 0 && !self.is_over() {
                ev.extend(self.capitulate(p));
            }
        }
        ev.extend(self.check_eliminations());
        if self.is_over() {
            return ev;
        }
        // ядерная зима
        if self.victory.nuclear_winter {
            let total: u32 = self.map.tiles.iter().map(|t| t.fallout as u32).sum();
            for (mark, pct) in [("winter80", 80u32), ("winter50", 50)] {
                if total * 100 >= NUCLEAR_WINTER * pct && total < NUCLEAR_WINTER {
                    if self.firsts.insert(mark.into()) {
                        ev.push(GameEvent::NuclearWinterWarning { percent: pct });
                    }
                    break;
                }
            }
            if total >= NUCLEAR_WINTER {
                ev.extend(self.finish(VictoryReason::NuclearWinter, vec![]));
                return ev;
            }
        }
        // экономическое превосходство
        let alive: Vec<PlayerId> = (0..n).filter(|&p| !self.players[p as usize].defeated).collect();
        if self.victory.economic && alive.len() > 1 {
            let idx: Vec<(PlayerId, i64)> = alive.iter().map(|&p| (p, self.econ_index(p))).collect();
            let total: i64 = idx.iter().map(|x| x.1).sum::<i64>().max(1);
            for (p, v) in idx {
                let pl = &mut self.players[p as usize];
                pl.econ_streak = if v * 100 >= total * ECON_SHARE { pl.econ_streak + 1 } else { 0 };
                if pl.econ_streak >= ECON_TURNS {
                    ev.extend(self.finish(VictoryReason::Economic, vec![p]));
                    return ev;
                }
            }
        }
        // конец эпохи
        if let Some(y) = self.victory.end_year {
            if self.year() >= y as u32 && alive.len() > 1 {
                let best = alive.iter().copied().max_by_key(|&p| (self.score(p), std::cmp::Reverse(p))).unwrap();
                ev.extend(self.finish(VictoryReason::Date, vec![best]));
            }
        }
        ev
    }

    // ---------- туман войны: память ----------

    /// Обновить память игрока по тому, что он видит сейчас.
    pub(crate) fn update_memory(&mut self, p: PlayerId, vis: &[bool]) {
        let pi = p as usize;
        if self.seen.len() < self.players.len() {
            self.seen.resize(self.players.len(), SeenMemory::default());
        }
        let turn = self.turn;
        let map = &self.map;
        let mem = &mut self.seen[pi];
        mem.buildings.retain(|_, b| !map.index(b.hex).is_some_and(|i| vis[i]));
        for b in self.buildings.values().filter(|b| b.owner != p) {
            if map.index(b.hex).is_some_and(|i| vis[i]) {
                mem.buildings.insert(b.id, b.clone());
            }
        }
        for (i, t) in map.tiles.iter().enumerate() {
            if !vis[i] {
                continue;
            }
            mem.when.insert(i as u32, turn);
            match t.infra_by() {
                Some(o) if o != p => {
                    mem.infra.insert(i as u32, (t.infra, t.infra_owner.or(t.owner)));
                }
                _ => {
                    mem.infra.remove(&(i as u32));
                }
            }
        }
    }

    /// Мир без памяти (старое сохранение): запомнить то, что уже разведано.
    pub(crate) fn seed_memory(&mut self) {
        if !self.fog || !self.seen.is_empty() {
            return;
        }
        for p in 0..self.players.len() as PlayerId {
            let explored: Vec<bool> = (0..self.map.tiles.len()).map(|i| self.is_explored(p, i)).collect();
            self.update_memory(p, &explored);
        }
        for m in self.seen.iter_mut() {
            m.when.clear();
        }
    }

    /// Подменить в копии мира чужое в клетках вне наблюдения на запомненное.
    pub(crate) fn apply_memory(&mut self, p: PlayerId, vis: &[bool]) {
        let mem = self.seen.get(p as usize).cloned().unwrap_or_default();
        let hidden = |st: &GameState, h: Hex| !st.map.index(h).is_some_and(|i| vis[i]);
        // настоящие чужие здания вне наблюдения убрать
        let gone: Vec<u32> = self.buildings.values().filter(|b| b.owner != p && hidden(self, b.hex)).map(|b| b.id).collect();
        for id in gone {
            self.remove_building(id);
        }
        // запомненные поставить на место (если слоты свободны)
        for b in mem.buildings.values() {
            if !hidden(self, b.hex) || self.buildings.contains_key(&b.id) {
                continue;
            }
            let Some(t) = self.map.get(b.hex) else { continue };
            let city = b.kind.is_city();
            let free = if city { t.slots.iter().all(|s| *s == Slot::Empty) } else { t.slots.get(b.slot as usize) == Some(&Slot::Empty) };
            if !free {
                continue;
            }
            let t = self.map.get_mut(b.hex).unwrap();
            if city {
                t.slots = [Slot::Building(b.id); 6];
            } else {
                t.slots[b.slot as usize] = Slot::Building(b.id);
            }
            self.buildings.insert(b.id, b.clone());
        }
        // чужие сети вне наблюдения — как запомнились
        for (i, t) in self.map.tiles.iter_mut().enumerate() {
            if vis[i] {
                continue;
            }
            if t.infra_by().is_some_and(|o| o != p) {
                t.infra = 0;
                t.infra_owner = None;
            }
            if t.infra == 0 {
                if let Some(&(bits, owner)) = mem.infra.get(&(i as u32)) {
                    t.infra = bits;
                    t.infra_owner = owner;
                }
            }
        }
        // чужие залежи вне наблюдения выглядят как в последний раз — неизвестно, сколько выработано
        let _ = Infra::Road;
    }

    /// Сколько ходов назад игрок видел клетку (None — сейчас видна или неизвестно).
    pub fn seen_ago(&self, p: PlayerId, idx: usize) -> Option<u32> {
        self.seen.get(p as usize)?.when.get(&(idx as u32)).map(|t| self.turn.saturating_sub(*t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::state::{GameConfig, PlayerSetup};

    #[test]
    fn prd_constant_matches_nominal_chance() {
        for p in [0.1, 0.35, 0.5, 0.8] {
            let c = prd_c(p);
            assert!(c > 0.0 && c <= p, "{p}: {c}");
        }
        assert!((prd_c(0.25) - 0.0847).abs() < 0.002, "{}", prd_c(0.25));
    }

    fn duel() -> GameState {
        GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() })
    }

    #[test]
    fn war_needs_declaration_and_treaties_bind() {
        let mut st = duel();
        assert!(st.victory.realistic && !st.at_war(0, 1));
        st.exec(0, &Command::ProposePact { to: 1 }).unwrap();
        st.exec(1, &Command::AnswerPact { from: 0, accept: true }).unwrap();
        assert!(st.bound_by_treaty(0, 1));
        assert_eq!(st.check_declare_war(0, 1, false).unwrap_err(), NEED_BREAK);
        // честный выход: денонсация, через 3 хода — война без вероломства
        st.exec(0, &Command::DenouncePact { with: 1 }).unwrap();
        st.turn += DENOUNCE_TURNS;
        assert!(!st.bound_by_treaty(0, 1));
        let trust = st.players[0].trust;
        let ev = st.exec(0, &Command::DeclareWar { on: 1, force: false }).unwrap();
        assert!(ev.iter().any(|e| matches!(e, GameEvent::WarDeclared { surprise: false, .. })));
        assert!(!ev.iter().any(|e| matches!(e, GameEvent::TreatyBroken { .. })));
        assert!(st.at_war(0, 1) && st.players[0].trust >= trust - 5);
    }

    #[test]
    fn treachery_costs_trust_and_rallies_victim() {
        let mut st = duel();
        st.exec(0, &Command::ProposePact { to: 1 }).unwrap();
        st.exec(1, &Command::AnswerPact { from: 0, accept: true }).unwrap();
        st.players[1].will = 50;
        let ev = st.exec(0, &Command::DeclareWar { on: 1, force: true }).unwrap();
        assert!(ev.iter().any(|e| matches!(e, GameEvent::TreatyBroken { by: 0, with: 1 })));
        assert!(st.players[0].trust <= 20 && st.players[1].will >= 70 && st.relation(0, 1) <= -100);
    }

    #[test]
    fn capital_moves_then_becomes_permanent_and_partisans_fight_on() {
        let mut st = duel();
        st.players[0].money = 10_000;
        st.players[0].stock.steel = 500;
        // город игрока 0
        let ch = st.players[0].city_hall;
        let mut spot = ch;
        for _ in 0..5 {
            spot = spot.neighbor(1);
        }
        let spot = st.map.canon(spot);
        let t = st.map.get_mut(spot).unwrap();
        t.terrain = crate::defs::Terrain::Plains;
        t.slots = [Slot::Empty; 6];
        let s = st.spawn_unit(crate::defs::UnitKind::Settlers, 0, spot, 0, true);
        st.players[0].techs.insert(crate::tech::Tech::Urbanization);
        st.exec(0, &Command::FoundCity { unit: s }).unwrap();
        // мэрия разрушена
        let hall = st.building_at(ch, 0).unwrap().clone();
        st.remove_building(hall.id);
        let ev = st.on_building_lost(&hall, Some(1));
        assert!(ev.iter().any(|e| matches!(e, GameEvent::CapitalMoved { player: 0, .. })), "{ev:?}");
        assert!(!st.players[0].defeated && st.players[0].city_hall == spot && st.players[0].will == 100 - 35 * 60 / 100); // удар по воле смягчён до 60%
        assert_eq!(st.score_vs(1, 0), 50);
        assert!(st.check_eliminations().is_empty());
        // через 15 ходов временная столица — мэрия
        st.turn += TEMP_CAPITAL_TURNS;
        st.round_update();
        assert_eq!(st.building_at(spot, 0).unwrap().kind, BuildingKind::CityHall);
        assert!(st.players[0].temp_since.is_none());
        // без городов — партизаны, пока есть войска
        let city = st.building_at(spot, 0).unwrap().clone();
        st.remove_building(city.id);
        st.on_building_lost(&city, Some(1));
        assert!(st.check_eliminations().is_empty(), "войска ещё воюют");
        let us: Vec<u32> = st.units.values().filter(|u| u.owner == 0).map(|u| u.id).collect();
        for id in us {
            st.remove_unit(id);
        }
        let ev = st.check_eliminations();
        assert!(st.players[0].defeated && st.winner == Some(1), "{ev:?}");
    }

    #[test]
    fn classic_rules_lose_on_city_hall() {
        let mut st = duel();
        st.victory = VictoryRules::classic();
        let ch = st.players[0].city_hall;
        let hall = st.building_at(ch, 0).unwrap().clone();
        st.remove_building(hall.id);
        st.on_building_lost(&hall, Some(1));
        assert!(st.players[0].defeated && st.winner == Some(1));
    }

    #[test]
    fn capitulation_hands_cities_to_victor() {
        let mut st = duel();
        st.exec(1, &Command::DeclareWar { on: 0, force: false }).unwrap();
        st.add_score(1, 0, 30);
        st.players[0].will = 1;
        st.players[0].stock.equipment = 0;
        st.turn += 1;
        let ev = st.round_update();
        assert!(ev.iter().any(|e| matches!(e, GameEvent::Capitulated { player: 0, to: Some(1) })), "{ev:?}");
        assert!(st.buildings.values().all(|b| b.owner == 1));
        assert_eq!(st.winner, Some(1));
        assert_eq!(st.outcome.as_ref().unwrap().reason, VictoryReason::Conquest);
    }

    #[test]
    fn peace_needs_war_score_and_gives_truce() {
        let mut st = duel();
        st.exec(0, &Command::DeclareWar { on: 1, force: false }).unwrap();
        st.players[1].money = 500;
        let greedy = PeaceTerms { cities: vec![], money: 300 };
        assert!(st.check_peace(0, 1, &greedy).is_err(), "без перевеса требовать нельзя");
        st.add_score(0, 1, 40);
        st.exec(0, &Command::ProposePeace { to: 1, terms: greedy }).unwrap();
        let ev = st.exec(1, &Command::AnswerPeace { from: 0, accept: true }).unwrap();
        assert!(ev.iter().any(|e| matches!(e, GameEvent::PeaceSigned { .. })));
        assert_eq!(st.players[1].money, 200);
        assert!(!st.at_war(0, 1) && st.truce_until(0, 1).is_some());
        assert_eq!(st.check_declare_war(1, 0, false).unwrap_err(), NEED_BREAK);
    }

    #[test]
    fn coalition_and_nuclear_winter_and_date() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b"), PlayerSetup::human("c")], ..GameConfig::default() });
        st.alliances.insert((0, 1));
        st.players[2].defeated = true;
        let ev = st.check_victory();
        assert!(matches!(st.outcome, Some(Outcome { reason: VictoryReason::Coalition, .. })), "{ev:?}");
        assert_eq!(st.outcome.as_ref().unwrap().winners, vec![0, 1]);

        let mut st = duel();
        for t in st.map.tiles.iter_mut().take(60) {
            t.fallout = 8;
        }
        st.round_update();
        assert!(st.is_over() && st.winner.is_none());
        assert_eq!(st.outcome.as_ref().unwrap().reason, VictoryReason::NuclearWinter);

        let mut st = duel();
        st.players[1].prestige = 1000;
        st.turn = 2000 - FIRST_YEAR;
        st.round_update();
        assert_eq!(st.winner, Some(1));
        assert_eq!(st.outcome.as_ref().unwrap().reason, VictoryReason::Date);
    }

    #[test]
    fn lend_lease_arrives_later() {
        let mut st = duel();
        st.players[0].stock.steel = 50;
        let give = Stock { steel: 20, ..Stock::default() };
        let steel1 = st.players[1].stock.steel;
        st.exec(0, &Command::LendLease { to: 1, give, money: 0 }).unwrap();
        assert_eq!(st.players[0].stock.steel, 30);
        assert_eq!(st.players[1].stock.steel, steel1);
        for _ in 0..12 {
            st.turn += 1;
            st.round_update();
        }
        assert_eq!(st.players[1].stock.steel, steel1 + 20);
    }

    fn place(st: &mut GameState, kind: crate::defs::UnitKind, owner: PlayerId, hex: Hex) -> u32 {
        let hex = st.map.canon(hex);
        let t = st.map.get_mut(hex).unwrap();
        t.terrain = crate::defs::Terrain::Plains;
        t.river = false;
        let k = t.slots.iter().position(|s| *s == Slot::Empty).expect("свободный слот");
        st.spawn_unit(kind, owner, hex, k as u8, true)
    }

    #[test]
    fn fog_remembers_last_seen_buildings() {
        let mut st = duel();
        let enemy = st.players[1].city_hall;
        // разведчик видел столицу противника
        let scout_hex = enemy.neighbor(0).neighbor(0);
        let scout = place(&mut st, crate::defs::UnitKind::Infantry, 0, scout_hex);
        st.update_explored_pub();
        assert!(st.view_for(0).buildings.values().any(|b| b.owner == 1 && b.hex == enemy));
        // ушёл — противник строит дом рядом со столицей
        st.remove_unit(scout);
        st.update_explored_pub();
        let spot = st.map.canon(enemy.neighbor(1));
        let k = st.map.get(spot).unwrap().slots.iter().position(|s| *s == Slot::Empty).unwrap();
        let id = st.alloc_id();
        st.buildings.insert(id, Building { id, kind: BuildingKind::Housing, owner: 1, hex: spot, slot: k as u8, hp: 12, pop: 0, loyalty: 100, store: Stock::default(), name: String::new(), rally: None, produce: None, repairing: false, building: 0 });
        st.map.get_mut(spot).unwrap().slots[k] = Slot::Building(id);
        // а мэрию разрушили
        let hall = st.building_at(enemy, 0).unwrap().id;
        st.remove_building(hall);
        st.update_explored_pub();
        let v = st.view_for(0);
        assert!(!v.buildings.contains_key(&id), "новое здание вне наблюдения не видно");
        assert!(v.buildings.contains_key(&hall), "разрушенная мэрия видна «призраком»");
        assert!(st.seen_ago(0, st.map.index(enemy).unwrap()).is_some());
        // снова увидели — память обновилась
        place(&mut st, crate::defs::UnitKind::Infantry, 0, scout_hex);
        st.update_explored_pub();
        let v = st.view_for(0);
        assert!(v.buildings.contains_key(&id) && !v.buildings.contains_key(&hall));
    }

    #[test]
    fn damaged_building_is_repaired_over_turns_for_money_and_steel() {
        let mut st = duel();
        let hall = st.players[0].city_hall;
        let id = st.building_at(hall, 0).unwrap().id;
        let max = st.buildings[&id].kind.def().hp;
        st.buildings.get_mut(&id).unwrap().hp = max / 4;
        assert!(st.exec(0, &Command::Repair { hex: hall, slot: 0 }).is_ok());
        assert!(st.buildings[&id].repairing);
        st.players[0].money = 1000;
        st.players[0].stock.add(crate::defs::Material::Steel, 100);
        let money = st.players[0].money;
        st.repair_step_pub(0);
        assert_eq!(st.buildings[&id].hp, max / 4 + max / 4);
        assert!(st.players[0].money < money, "ремонт стоит денег");
        for _ in 0..4 {
            st.repair_step_pub(0);
        }
        assert_eq!(st.buildings[&id].hp, max);
        assert!(!st.buildings[&id].repairing, "отремонтировано — ремонт закончен");
        assert!(st.check_repair(0, hall, 0).is_err(), "целое здание не ремонтируют");
    }

    #[test]
    fn abm_intercepts_with_prd_and_victim_strikes_back() {
        let mut st = duel();
        for p in st.players.iter_mut() {
            p.techs = crate::tech::Tech::ALL.into_iter().collect();
            p.money = 100_000;
            p.fuel = 500;
            p.stock = Stock { uranium: 100, steel: 1000, equipment: 100, food: 500, ..Stock::default() };
            p.population = 60;
        }
        st.fog = false;
        st.exec(0, &Command::DeclareWar { on: 1, force: false }).unwrap();
        // шанс растёт с каждым промахом
        let c1 = st.intercept_chance(1, 1);
        st.players[1].abm_fails = 3;
        assert!(st.intercept_chance(1, 1) > c1 * 3.5);
        st.players[1].abm_fails = 0;
        assert!(st.intercept_chance(1, 3) > c1, "несколько систем — больше шанс");
        // у жертвы есть ракета и шахта: ответный удар по столице агрессора
        let (a, b) = (st.players[0].city_hall, st.players[1].city_hall);
        st.players[0].nukes = 1;
        st.players[1].nukes = 1;
        for (p, h) in [(0u8, a), (1u8, b)] {
            let spot = st.map.canon(h.neighbor(2).neighbor(2));
            let t = st.map.get_mut(spot).unwrap();
            t.terrain = crate::defs::Terrain::Plains;
            t.slots = [Slot::Empty; 6];
            t.infra = Infra::Road.bit() | Infra::PowerLine.bit();
            t.infra_owner = Some(p);
            st.map.get_mut(h).unwrap().infra |= Infra::PowerLine.bit();
            let mid = st.map.canon(h.neighbor(2));
            let t = st.map.get_mut(mid).unwrap();
            t.infra |= Infra::Road.bit() | Infra::PowerLine.bit();
            t.infra_owner = Some(p);
            let id = st.alloc_id();
            st.buildings.insert(id, Building { id, kind: BuildingKind::MissileSilo, owner: p, hex: spot, slot: 0, hp: 25, pop: 0, loyalty: 100, store: Stock::default(), name: String::new(), rally: None, produce: None, repairing: false, building: 0 });
            st.map.get_mut(spot).unwrap().slots[0] = Slot::Building(id);
        }
        if st.map.dist(a, b) <= NUKE_RANGE {
            let ev = st.exec(0, &Command::LaunchNuke { target: b, force: true }).unwrap();
            assert!(ev.iter().any(|e| matches!(e, GameEvent::NukeRetaliation { player: 1, .. })), "{ev:?}");
            assert_eq!(st.players[1].nukes, 0);
            assert!(st.firsts.contains("nuked:0-1"));
            // один удар не сносит мэрию целиком
            assert!(!st.players[1].defeated);
        }
    }

    #[test]
    fn anti_tank_beats_tank_and_infantry_digs_in() {
        use crate::defs::UnitKind::*;
        let mut st = duel();
        st.exec(0, &Command::DeclareWar { on: 1, force: false }).unwrap();
        let base = st.map.canon(st.players[0].city_hall.neighbor(0).neighbor(0).neighbor(0));
        let tank = place(&mut st, Tank, 1, base);
        let at = place(&mut st, AntiTank, 0, base.neighbor(1));
        let inf = place(&mut st, Infantry, 0, base.neighbor(1));
        let s = st.units[&at].slot;
        let _ = s;
        let tank_hex = st.units[&tank].hex;
        let tank_slot = st.units[&tank].slot as usize;
        let by_at = st.preview_attack(at, tank_hex, tank_slot).unwrap();
        let by_inf = st.preview_attack(inf, tank_hex, tank_slot).unwrap();
        assert!(by_at.damage >= 3 * by_inf.damage, "ПТО бьёт танк куда сильнее пехоты: {} vs {}", by_at.damage, by_inf.damage);
        // соседи по клетке отвечают огнём вместе
        let pv = st.preview_attack(tank, st.units[&inf].hex, st.units[&inf].slot as usize).unwrap();
        assert!(pv.return_fire.contains(&at), "ПТО в той же клетке отвечает огнём: {pv:?}");
        // окопы: простоявшая пехота защищена лучше
        let d0 = st.defense_value(&st.units[&inf]);
        st.turn += 2;
        assert_eq!(st.defense_value(&st.units[&inf]), d0 + 2);
    }

    #[test]
    fn zone_of_control_stops_movement() {
        use crate::defs::UnitKind::*;
        let mut st = duel();
        let start = st.map.canon(st.players[0].city_hall.neighbor(0).neighbor(0).neighbor(0));
        for h in start.range(4) {
            if let Some(t) = st.map.get_mut(st.map.canon(h)) {
                if t.slots.iter().all(|s| *s == Slot::Empty) {
                    t.terrain = crate::defs::Terrain::Plains;
                    t.river = false;
                }
            }
        }
        let u = place(&mut st, Apc, 0, start);
        st.players[0].fuel = 50;
        place(&mut st, Infantry, 1, start.neighbor(0).neighbor(0));
        let free = st.reachable(u).len();
        st.exec(0, &Command::DeclareWar { on: 1, force: false }).unwrap();
        assert!(st.reachable(u).len() < free, "рядом с врагом не пройти дальше");
    }

    #[test]
    fn deposits_run_out() {
        let mut st = duel();
        let ch = st.players[0].city_hall;
        let iron = ch.neighbor(0).neighbor(0);
        st.players[0].money = 1000;
        st.players[0].population = 30;
        for h in [ch, ch.neighbor(0), iron] {
            let _ = st.exec(0, &Command::PlaceInfra { kind: Infra::Road, hex: h });
            let _ = st.exec(0, &Command::PlaceInfra { kind: Infra::PowerLine, hex: h });
        }
        st.exec(0, &Command::PlaceBuilding { kind: BuildingKind::Mine, hex: iron, slot: 0 }).unwrap();
        let mine = st.building_at(iron, 0).unwrap().id;
        assert!(st.economy(0).status[&mine].active);
        st.map.get_mut(iron).unwrap().mined = crate::defs::Deposit::Iron.capacity();
        assert_eq!(st.economy(0).status[&mine].reason, Some("Залежь выработана"));
    }
}

#[cfg(test)]
mod pace_tests {
    use crate::command::Command;
    use crate::defs::BuildingKind;
    use crate::state::*;

    /// Ход — квартал: календарь, стройка занимает ходы, бригад ограниченно, наука по календарю.
    #[test]
    fn quarter_turns_and_construction() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], months: 3, ..GameConfig::default() });
        st.instant_build = false;
        assert_eq!(st.turns_per_year(), 4);
        st.turn = 1;
        assert!(st.date().starts_with("1900 г., I кв."), "{}", st.date());
        st.turn = 6;
        assert_eq!(st.year(), 1901);
        assert!(st.date().contains("II кв."), "{}", st.date());
        st.players[0].money = 10_000;
        st.players[0].stock.steel = 1_000;
        let ch = st.players[0].city_hall;
        // ферма (дешёвая) строится полгода = 2 хода; дорогое здание — дольше
        assert_eq!(st.construction_turns(BuildingKind::Farm), 2);
        assert!(st.construction_turns(BuildingKind::Shipyard) > 2);
        let spots: Vec<(crate::hex::Hex, u8)> = ch.range(3).filter(|h| st.map.dist(*h, ch) >= 2).flat_map(|h| (0..6u8).map(move |k| (h, k))).filter(|&(h, k)| st.check_build(0, BuildingKind::Housing, h, k as usize).is_ok()).collect();
        let crews = st.crews(0);
        let mut placed = 0;
        for (h, k) in spots.iter().copied() {
            if st.exec(0, &Command::PlaceBuilding { kind: BuildingKind::Housing, hex: h, slot: k }).is_ok() {
                placed += 1;
            }
        }
        assert_eq!(placed, crews, "бригад {crews}");
        let b = st.buildings.values().find(|b| b.owner == 0 && b.kind == BuildingKind::Housing).unwrap().clone();
        assert!(b.building > 0);
        assert_eq!(st.economy(0).status[&b.id].reason, Some("Строится"));
        // бюджет — раз в год, в конце IV квартала
        st.turn = 1;
        assert!(!st.budget_turn() && st.turns_to_budget() == 3);
        st.turn = 4;
        assert!(st.budget_turn() && st.turns_to_budget() == 0);
    }
}
