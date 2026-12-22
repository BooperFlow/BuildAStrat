//! Состояние партии и применение команд.

use crate::command::{Command, GameEvent};
use crate::defs::{BuildingKind, Infra, Material, Requirement, Stock, Terrain, UnitKind};
use crate::hex::Hex;
use crate::map::{Map, MapGen, Slot};
use crate::tech::Tech;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap};

pub type PlayerId = u8;

pub const START_MONEY: i64 = 300;
pub const START_FUEL: i64 = 10;
pub const CITY_RADIUS: i32 = 3;
pub const TOWN_RADIUS: i32 = 2;
/// Минимальное расстояние между центрами городов.
pub const CITY_SPACING: i32 = 4;
pub const NUKE_RANGE: i32 = 14;
pub const NUKE_COST: i64 = 500;
/// Сборка ракеты, ходов.
pub const NUKE_ASSEMBLY: u32 = 3;
/// ПРО: радиус прикрытия и шанс перехвата одной системы.
pub const ABM_RADIUS: i32 = 5;
pub const ABM_CHANCE: f64 = 0.35;
pub const NUKE_FUEL: i64 = 10;
pub const FALLOUT_TURNS: u8 = 8;
pub const HEAL_AT_SUPPLY: i32 = 4;
pub const START_POPULATION: i64 = 6;
pub const START_STOCK: Stock = Stock { ore: 6, coal: 3, uranium: 0, steel: 40, equipment: 15, food: 30 };
/// Сколько жителей кормит единица продовольствия за ход.
pub const PEOPLE_PER_FOOD: i64 = 2;
pub const NUKE_URANIUM: i64 = 5;
pub const NUKE_STEEL: i64 = 40;
/// Наценка и скидка мирового рынка, в процентах от базовой цены.
pub const MARKET_BUY: i64 = 130;
pub const MARKET_SELL: i64 = 70;

fn unset() -> i64 {
    -1
}
pub const BUILDING_RADIUS: i32 = 1;
pub const MAX_PLAYERS: usize = 8;

pub const PLAYER_COLORS: [[u8; 3]; MAX_PLAYERS] = [[45, 120, 230], [215, 55, 50], [40, 175, 85], [225, 175, 30], [150, 70, 200], [30, 170, 180], [230, 110, 30], [120, 120, 120]];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerSetup {
    pub name: String,
    /// Управляется компьютером.
    pub ai: bool,
}

impl PlayerSetup {
    pub fn human(name: impl Into<String>) -> Self {
        PlayerSetup { name: name.into(), ai: false }
    }
    pub fn ai(name: impl Into<String>) -> Self {
        PlayerSetup { name: name.into(), ai: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MapSize {
    Small,
    Medium,
    Large,
    Huge,
    Giant,
}

impl MapSize {
    pub const ALL: [MapSize; 5] = [MapSize::Small, MapSize::Medium, MapSize::Large, MapSize::Huge, MapSize::Giant];

    pub fn dims(self) -> (i32, i32) {
        match self {
            MapSize::Small => (26, 18),
            MapSize::Medium => (34, 24),
            MapSize::Large => (44, 30),
            MapSize::Huge => (60, 40),
            MapSize::Giant => (80, 50),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            MapSize::Small => "Маленькая",
            MapSize::Medium => "Средняя",
            MapSize::Large => "Большая",
            MapSize::Huge => "Огромная",
            MapSize::Giant => "Гигантская",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GameConfig {
    pub width: i32,
    pub height: i32,
    pub seed: u64,
    pub players: Vec<PlayerSetup>,
    /// Туман войны.
    #[serde(default = "yes")]
    pub fog: bool,
    #[serde(default)]
    pub gen: MapGen,
    #[serde(default)]
    pub mode: GameMode,
    /// Условия победы (старые миры — классика).
    #[serde(default)]
    pub victory: crate::war::VictoryRules,
    /// Месяцев в ходе: 12 — год, 6 — полгода, 3 — квартал (старые миры — год).
    #[serde(default = "year_months")]
    pub months: u8,
}

/// Пошаговая игра или стратегия в реальном времени.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum GameMode {
    #[default]
    TurnBased,
    RealTime,
}

/// Цель атаки в реальном времени.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Target {
    Unit(u32),
    Building(u32),
}

pub(crate) fn year_months() -> u8 {
    12
}

fn yes() -> bool {
    true
}

impl GameConfig {
    pub fn new(size: MapSize, seed: u64, players: Vec<PlayerSetup>) -> Self {
        let (width, height) = size.dims();
        GameConfig { width, height, seed, players, fog: true, gen: MapGen::default(), mode: GameMode::TurnBased, victory: crate::war::VictoryRules::realistic(), months: if cfg!(test) { 12 } else { 1 } }
    }
}

impl Default for GameConfig {
    fn default() -> Self {
        GameConfig::new(MapSize::Medium, 2026, vec![PlayerSetup::human("Синие"), PlayerSetup::ai("Красные")])
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Player {
    pub id: PlayerId,
    pub name: String,
    pub color: [u8; 3],
    pub money: i64,
    pub fuel: i64,
    pub defeated: bool,
    pub city_hall: Hex,
    #[serde(default)]
    pub ai: bool,
    /// Человек отключился — пока за него ходит компьютер.
    #[serde(default)]
    pub away: bool,
    /// Изученные технологии.
    #[serde(default)]
    pub techs: BTreeSet<Tech>,
    /// Что исследуется сейчас.
    #[serde(default)]
    pub research: Option<Tech>,
    /// Накоплено очков к текущему исследованию.
    #[serde(default)]
    pub science: i64,
    /// Ядерные ракеты на складе.
    #[serde(default)]
    pub nukes: u32,
    /// Ход последнего ядерного пуска (не чаще раза за ход).
    #[serde(default)]
    pub nuke_turn: u32,
    /// Жители державы (−1 — ещё не посчитано, старое сохранение).
    #[serde(default = "unset")]
    pub population: i64,
    /// Склад сырья и продукции.
    #[serde(default)]
    pub stock: Stock,
    /// Воля к сопротивлению, 0–100: на нуле держава капитулирует.
    #[serde(default = "full_will")]
    pub will: i32,
    /// Дробная часть ежеходового изменения воли (в двенадцатых).
    #[serde(default)]
    pub will_carry: i32,
    /// Руины мэрии (столица перенесена во временную).
    #[serde(default)]
    pub old_capital: Option<Hex>,
    /// С какого хода столица временная (None — постоянная).
    #[serde(default)]
    pub temp_since: Option<u32>,
    /// Ход последнего переноса столицы.
    #[serde(default)]
    pub capital_moved: u32,
    /// Ходов подряд с экономическим перевесом.
    #[serde(default)]
    pub econ_streak: u32,
    /// Престиж: первенство в науке, победы, выгодный мир.
    #[serde(default)]
    pub prestige: i64,
    /// Доверие других держав к слову этой (0–100).
    #[serde(default = "half")]
    pub trust: i32,
    /// ПРО: сколько перехватов подряд не удалось (псевдослучайное распределение).
    #[serde(default)]
    pub abm_fails: u32,
    /// Налоги: 0 — низкие, 1 — обычные, 2 — высокие.
    #[serde(default = "one")]
    pub tax: u8,
    /// Военная экономика: больше снаряжения, меньше налогов и роста.
    #[serde(default)]
    pub war_economy: bool,
    /// Ракеты в сборке: ход готовности каждой.
    #[serde(default)]
    pub assembling: Vec<u32>,
    /// Капитулировала.
    #[serde(default)]
    pub capitulated: bool,
    /// Характер компьютерного правителя.
    #[serde(default)]
    pub personality: crate::war::Personality,
    /// Приоритет энергоснабжения: 0 — обычный, 1 — жильё, 2 — промышленность, 3 — армия.
    #[serde(default)]
    pub power_priority: u8,
    /// ПВО: сколько перехватов самолётов подряд не удалось.
    #[serde(default)]
    pub aa_fails: u32,
    #[serde(default)]
    pub doctrine: Option<crate::army::Doctrine>,
    /// Когда изучена технология (освоение новых моделей).
    #[serde(default)]
    pub learned: BTreeMap<Tech, u32>,
    /// Параллельные исследования и накопленное по ним.
    #[serde(default)]
    pub parallel: Vec<Tech>,
    #[serde(default)]
    pub progress: BTreeMap<Tech, i64>,
    /// Национальный проект.
    #[serde(default)]
    pub project: Option<crate::research::ProjectState>,
    #[serde(default)]
    pub government: crate::diplomacy::Government,
    /// Под санкциями до этого хода.
    #[serde(default)]
    pub sanctions_until: u32,
    /// Агентурные сети в других державах (0–100) и бюджет на них (0–3).
    #[serde(default)]
    pub intel: BTreeMap<PlayerId, i32>,
    #[serde(default)]
    pub intel_budget: BTreeMap<PlayerId, u8>,
    #[serde(default)]
    pub last_theft: u32,
    /// Объявлен нейтралитет.
    #[serde(default)]
    pub neutral: bool,
}

fn full_will() -> i32 {
    100
}
fn half() -> i32 {
    50
}
fn one() -> u8 {
    1
}

impl Unit {
    /// Реальное время: юнит идёт (стрелять на ходу нельзя).
    pub fn is_moving(&self) -> bool {
        !self.path.is_empty() || self.goal.is_some()
    }
}

impl Player {
    pub fn knows(&self, t: Tech) -> bool {
        self.techs.contains(&t)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Building {
    pub id: u32,
    pub kind: BuildingKind,
    pub owner: PlayerId,
    pub hex: Hex,
    pub slot: u8,
    pub hp: i32,
    /// Город: жителей в нём.
    #[serde(default)]
    pub pop: i64,
    /// Город: лояльность жителей (0–100); у захваченных городов низкая.
    #[serde(default = "full_will")]
    pub loyalty: i32,
    /// Город: местный склад (товары ждут отправки в столицу).
    #[serde(default)]
    pub store: Stock,
    /// Город: название.
    #[serde(default)]
    pub name: String,
    /// Военная база: точка сбора новых юнитов.
    #[serde(default)]
    pub rally: Option<Hex>,
    /// Военная база: что выпускать каждый ход, если хватает ресурсов.
    #[serde(default)]
    pub produce: Option<UnitKind>,
    /// Идёт ремонт: каждый ход +25% прочности за деньги и сталь, пока рядом нет врага.
    #[serde(default)]
    pub repairing: bool,
    /// Идёт стройка: столько ходов до готовности (здание пока не работает).
    #[serde(default)]
    pub building: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Unit {
    pub id: u32,
    pub kind: UnitKind,
    pub owner: PlayerId,
    pub hex: Hex,
    pub slot: u8,
    pub hp: i32,
    #[serde(default)]
    pub moves: i32,
    #[serde(default)]
    pub attacked: bool,
    /// Ход, когда юнит вошёл в текущую клетку (для захвата территории).
    #[serde(default)]
    pub entered: u32,
    /// На борту какого транспорта (тогда юнит не занимает слот на карте).
    #[serde(default)]
    pub aboard: Option<u32>,
    /// Груз транспорта.
    #[serde(default)]
    pub cargo: Vec<u32>,
    // --- реальное время ---
    /// Позиция на карте (в размерах гекса); юнит не занимает слот.
    #[serde(default)]
    pub pos: Option<(f32, f32)>,
    /// Путь по клеткам и точка назначения.
    #[serde(default)]
    pub path: Vec<Hex>,
    #[serde(default)]
    pub goal: Option<(f32, f32)>,
    /// Цель атаки (догнать и бить).
    #[serde(default)]
    pub target: Option<Target>,
    /// Секунд до следующего выстрела.
    #[serde(default)]
    pub cooldown: f32,
    /// Боевой опыт: уничтоженные цели.
    #[serde(default)]
    pub xp: u32,
    /// Дивизия (номер — первый отряд дивизии).
    #[serde(default)]
    pub division: Option<u32>,
    /// Поколение модели (модернизация).
    #[serde(default)]
    pub model: u8,
    /// Ход высадки с моря.
    #[serde(default)]
    pub landed: u32,
    /// Маршрут: юнит сам идёт сюда в начале каждого хода.
    #[serde(default)]
    pub waypoint: Option<Hex>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GameState {
    pub map: Map,
    pub players: Vec<Player>,
    pub buildings: BTreeMap<u32, Building>,
    pub units: BTreeMap<u32, Unit>,
    pub next_id: u32,
    /// Месяцев в ходе (12 — год; старые миры — год).
    #[serde(default = "year_months")]
    pub months: u8,
    /// Стройка без ожидания и бригад: только для модульных тестов других механик.
    #[serde(skip)]
    pub(crate) instant_build: bool,
    pub turn: u32,
    pub current: PlayerId,
    pub winner: Option<PlayerId>,
    /// Растёт при каждом изменении — удобно для кэшей на клиенте.
    #[serde(default)]
    pub version: u64,
    #[serde(default)]
    pub fog: bool,
    /// Разведанные клетки каждого игрока (битовая маска по индексу клетки).
    #[serde(default)]
    pub explored: Vec<Vec<u64>>,
    /// Динамические ходы: кто из людей уже нажал «Готово» в этом ходу.
    #[serde(default)]
    pub ready: Vec<bool>,
    /// Люди закончили, ходят компьютеры (по очереди, `current`).
    #[serde(default)]
    pub bots_phase: bool,
    /// Союзы (пары игроков, меньший номер первым).
    #[serde(default)]
    pub alliances: BTreeSet<(PlayerId, PlayerId)>,
    /// Предложения союза: (от кого, кому).
    #[serde(default)]
    pub proposals: BTreeSet<(PlayerId, PlayerId)>,
    /// Очередь приказов людей на этот ход (выполняется после «Готово» всех).
    #[serde(default)]
    pub orders: Vec<Order>,
    #[serde(default)]
    pub order_seq: u64,
    #[serde(default)]
    pub mode: GameMode,
    /// Реальное время: секунд с начала текущего цикла экономики.
    #[serde(default)]
    pub clock: f32,
    /// Реальное время: секунд до следующего решения ботов.
    #[serde(default)]
    pub bot_clock: f32,
    /// Последний ход, когда A атаковал B (для решений ИИ в дипломатии).
    #[serde(default)]
    pub hostility: BTreeMap<String, u32>,
    /// Предложения обмена: ключ «от-кому».
    #[serde(default)]
    pub trades: BTreeMap<String, TradeOffer>,
    /// Условия победы.
    #[serde(default)]
    pub victory: crate::war::VictoryRules,
    /// Итог партии (кто победил и почему).
    #[serde(default)]
    pub outcome: Option<crate::war::Outcome>,
    /// Пары держав в состоянии войны (меньший номер первым).
    #[serde(default)]
    pub wars: BTreeSet<(PlayerId, PlayerId)>,
    /// Военный счёт: ключ «a-b» — успехи a против b.
    #[serde(default)]
    pub war_score: BTreeMap<String, i64>,
    /// Перемирия: ключ пары → до какого хода.
    #[serde(default)]
    pub truces: BTreeMap<String, u32>,
    /// Предложения мира: ключ «от-кому».
    #[serde(default)]
    pub peace_offers: BTreeMap<String, crate::war::PeaceTerms>,
    /// Пакты о ненападении: ключ пары.
    #[serde(default)]
    pub pacts: BTreeMap<String, crate::war::Pact>,
    /// Предложения пакта: (от кого, кому).
    #[serde(default)]
    pub pact_offers: BTreeSet<(PlayerId, PlayerId)>,
    /// Отношения между державами (−100…100): ключ пары.
    #[serde(default)]
    pub relations: BTreeMap<String, i32>,
    /// Что каждый игрок помнит о чужом в клетках, которые сейчас не видит.
    #[serde(default)]
    pub seen: Vec<crate::war::SeenMemory>,
    /// Мировой рынок: цена материала в процентах от базовой.
    #[serde(default)]
    pub market: BTreeMap<Material, i32>,
    /// Достижения «первым в мире» (для престижа).
    #[serde(default)]
    pub firsts: BTreeSet<String>,
    /// Счётчик для псевдослучайных бросков (ПРО).
    #[serde(default)]
    pub rolls: u64,
    /// Ленд-лиз в пути.
    #[serde(default)]
    pub shipments: Vec<crate::war::Shipment>,
    /// Грузовики и поезда, везущие товары со складов городов в столицу.
    #[serde(default)]
    pub convoys: Vec<crate::logistics::Convoy>,
    /// Воздушная разведка: (чья, клетка, до какого хода видна область радиусом 2).
    #[serde(default)]
    pub recon: Vec<(PlayerId, Hex, u32)>,
    /// Лига Наций / ООН.
    #[serde(default)]
    pub world: Option<crate::diplomacy::WorldBody>,
    /// Недавние агрессоры (нападение без повода): ход нападения.
    #[serde(default)]
    pub aggressions: BTreeMap<PlayerId, u32>,
    /// Ультиматумы: ключ «от-кому».
    #[serde(default)]
    pub ultimatums: BTreeMap<String, crate::diplomacy::Ultimatum>,
    /// Гарантии независимости: (гарант, кому).
    #[serde(default)]
    pub guarantees: BTreeSet<(PlayerId, PlayerId)>,
    /// Реванш: ключ «обиженный-обидчик» → до какого хода есть повод для войны.
    #[serde(default)]
    pub revanche: BTreeMap<String, u32>,
    /// Разведанные недра каждого игрока (битовая маска по клеткам).
    #[serde(default)]
    pub surveyed: Vec<Vec<u64>>,
    /// Зерно мира (названия городов).
    #[serde(default)]
    pub seed: u64,
    /// История по ходам: показатели держав (для графиков и хроники).
    #[serde(default)]
    pub history: Vec<TurnStats>,
}

/// Показатели держав за ход.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TurnStats {
    pub turn: u32,
    /// По игрокам: деньги, жители, войска, наука, очки.
    pub money: Vec<i64>,
    pub pop: Vec<i64>,
    pub army: Vec<i64>,
    pub science: Vec<i64>,
    pub score: Vec<i64>,
    /// Города: (владелец, клетка) — для хроники фронтов.
    #[serde(default)]
    pub cities: Vec<(PlayerId, Hex)>,
}

/// Предложение обмена между игроками: что отдаёт предлагающий и что хочет взамен.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TradeOffer {
    pub give: Stock,
    pub give_money: i64,
    pub get: Stock,
    pub get_money: i64,
}

impl TradeOffer {
    pub fn is_empty(&self) -> bool {
        *self == TradeOffer::default()
    }

    /// Рыночная стоимость отдаваемого и получаемого (для решений ИИ).
    pub fn values(&self) -> (i64, i64) {
        let v = |s: &Stock| crate::defs::Material::ALL.iter().map(|m| s.get(*m) * m.price()).sum::<i64>();
        (v(&self.give) + self.give_money, v(&self.get) + self.get_money)
    }
}

type R<T = ()> = Result<T, String>;

/// Приказ игрока в очереди хода.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Order {
    pub seq: u64,
    pub player: PlayerId,
    pub cmd: Command,
}

/// Ответ проверки атаки на своих без подтверждения.
pub const NEED_CONFIRM: &str = "Это ваш отряд — атака своих требует подтверждения";

/// Прогноз исхода атаки.
#[derive(Clone, Debug, PartialEq)]
pub struct AttackPreview {
    pub damage: i32,
    pub retaliation: i32,
    pub target_hp: i32,
    pub target_max: i32,
    pub attacker_hp: i32,
    pub attacker_max: i32,
    /// Цель будет уничтожена.
    pub kills: bool,
    /// Атакующий погибнет от ответного огня.
    pub dies: bool,
    /// Огонь по своим.
    pub friendly: bool,
    pub target_name: String,
    /// Кто отвечает огнём (цель, соседи по клетке, артиллерия в радиусе).
    pub return_fire: Vec<u32>,
}

pub(crate) fn damage(atk: i32, def: i32, hp: i32, max_hp: i32) -> i32 {
    let base = (atk * 2 - def).max(1);
    (base * (hp + max_hp) / (2 * max_hp)).max(1)
}

impl GameState {
    pub fn new(cfg: &GameConfig) -> Self {
        let n = cfg.players.len().clamp(1, MAX_PLAYERS);
        let (map, starts) = Map::generate_with(cfg.width, cfg.height, cfg.seed, n, &cfg.gen);
        let mut st = GameState {
            map,
            players: Vec::new(),
            buildings: BTreeMap::new(),
            units: BTreeMap::new(),
            next_id: 1,
            turn: 1,
            current: 0,
            winner: None,
            version: 0,
            fog: cfg.fog,
            explored: Vec::new(),
            ready: vec![false; n],
            bots_phase: false,
            alliances: BTreeSet::new(),
            proposals: BTreeSet::new(),
            orders: Vec::new(),
            order_seq: 0,
            mode: cfg.mode,
            clock: 0.0,
            bot_clock: 0.0,
            hostility: BTreeMap::new(),
            trades: BTreeMap::new(),
            victory: cfg.victory,
            // в реальном времени экономика тикает сама — календарь годовой
            months: if cfg.mode == GameMode::RealTime { 12 } else { cfg.months.clamp(1, 12) },
            instant_build: cfg!(test),
            outcome: None,
            wars: BTreeSet::new(),
            war_score: BTreeMap::new(),
            truces: BTreeMap::new(),
            peace_offers: BTreeMap::new(),
            pacts: BTreeMap::new(),
            pact_offers: BTreeSet::new(),
            relations: BTreeMap::new(),
            seen: Vec::new(),
            market: BTreeMap::new(),
            firsts: BTreeSet::new(),
            rolls: cfg.seed,
            shipments: Vec::new(),
            convoys: Vec::new(),
            recon: Vec::new(),
            world: None,
            aggressions: BTreeMap::new(),
            ultimatums: BTreeMap::new(),
            guarantees: BTreeSet::new(),
            revanche: BTreeMap::new(),
            surveyed: Vec::new(),
            seed: cfg.seed,
            history: Vec::new(),
        };
        for (i, setup) in cfg.players.iter().take(n).enumerate() {
            let p = i as PlayerId;
            let hex = starts[i];
            st.players.push(Player {
                id: p,
                name: setup.name.clone(),
                color: PLAYER_COLORS[i],
                money: START_MONEY,
                fuel: START_FUEL,
                defeated: false,
                city_hall: hex,
                ai: setup.ai,
                away: false,
                techs: Tech::START.into_iter().collect(),
                research: None,
                science: 0,
                nukes: 0,
                nuke_turn: 0,
                population: START_POPULATION,
                stock: START_STOCK,
                will: 100,
                will_carry: 0,
                old_capital: None,
                temp_since: None,
                capital_moved: 0,
                econ_streak: 0,
                prestige: 0,
                trust: 50,
                abm_fails: 0,
                tax: 1,
                war_economy: false,
                assembling: Vec::new(),
                capitulated: false,
                personality: crate::war::Personality::for_player(cfg.seed, i),
                power_priority: 0,
                aa_fails: 0,
                doctrine: None,
                learned: BTreeMap::new(),
                parallel: Vec::new(),
                progress: BTreeMap::new(),
                project: None,
                government: if setup.ai && crate::war::Personality::for_player(cfg.seed, i) == crate::war::Personality::Aggressor {
                    crate::diplomacy::Government::Dictatorship
                } else {
                    crate::diplomacy::Government::Democracy
                },
                sanctions_until: 0,
                intel: BTreeMap::new(),
                intel_budget: BTreeMap::new(),
                last_theft: 0,
                neutral: false,
            });
            let id = st.alloc_id();
            st.buildings.insert(id, Building { id, kind: BuildingKind::CityHall, owner: p, hex, slot: 0, hp: BuildingKind::CityHall.def().hp, pop: START_POPULATION, loyalty: 100, store: Stock::default(), name: crate::terrain::city_name(cfg.seed, id), rally: None, produce: None, repairing: false, building: 0 });
            // недра вокруг столицы известны с начала
            st.survey_area(p, hex, CITY_RADIUS);
            let t = st.map.get_mut(hex).expect("start on map");
            t.slots = [Slot::Building(id); 6];
            t.infra |= Infra::Road.bit();
            for d in [0usize, 3] {
                st.spawn_unit(UnitKind::Infantry, p, hex.neighbor(d), ((d + 3) % 6) as u8, true);
            }
        }
        st.recompute_territory();
        st.update_explored();
        st.sync_phase();
        st
    }

    pub(crate) fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// Только для отладочных сцен клиента (витрина моделей).
    #[doc(hidden)]
    pub fn spawn_unit_debug(&mut self, kind: UnitKind, owner: PlayerId, hex: Hex, slot: u8) -> u32 {
        self.spawn_unit(kind, owner, hex, slot, true)
    }

    pub(crate) fn spawn_unit(&mut self, kind: UnitKind, owner: PlayerId, hex: Hex, slot: u8, ready: bool) -> u32 {
        let id = self.alloc_id();
        let d = kind.def();
        let entered = self.turn;
        let rt = self.mode == GameMode::RealTime;
        // в реальном времени юнит стоит в точке, а не в слоте
        let pos = rt.then(|| {
            let (x, y) = hex.to_pixel(1.0);
            let (cx, cy) = Hex::corner_offset(slot as usize % 6, 0.45);
            let (dx, dy) = Hex::corner_offset((slot as usize + 1) % 6, 0.45);
            (x + (cx + dx) / 2.0, y + (cy + dy) / 2.0)
        });
        self.units.insert(
            id,
            Unit {
                id,
                kind,
                owner,
                hex,
                slot,
                hp: d.hp,
                moves: if ready { d.moves } else { 0 },
                attacked: !ready,
                entered,
                aboard: None,
                cargo: Vec::new(),
                pos,
                path: Vec::new(),
                goal: None,
                target: None,
                cooldown: 0.0,
                xp: 0,
                division: None,
                model: self.unit_gen(owner, kind),
                landed: 0,
                waypoint: None,
            },
        );
        if !rt {
            self.map.get_mut(hex).expect("hex").slots[slot as usize] = Slot::Unit(id);
        }
        id
    }

    // ---------- запросы ----------

    pub fn slot(&self, hex: Hex, slot: usize) -> Option<Slot> {
        self.map.get(hex).and_then(|t| t.slots.get(slot).copied())
    }

    pub fn building_at(&self, hex: Hex, slot: usize) -> Option<&Building> {
        match self.slot(hex, slot)? {
            Slot::Building(id) => self.buildings.get(&id),
            _ => None,
        }
    }

    pub fn unit_at(&self, hex: Hex, slot: usize) -> Option<&Unit> {
        match self.slot(hex, slot)? {
            Slot::Unit(id) => self.units.get(&id),
            _ => None,
        }
    }

    pub fn has_enemy_unit(&self, hex: Hex, player: PlayerId) -> bool {
        if self.mode == GameMode::RealTime {
            let hex = self.map.canon(hex);
            return self.units.values().any(|u| u.owner != player && u.aboard.is_none() && u.hex == hex);
        }
        self.map.get(hex).is_some_and(|t| {
            t.slots.iter().any(|s| matches!(s, Slot::Unit(id) if self.units.get(id).is_some_and(|u| u.owner != player)))
        })
    }

    fn has_enemy_city_hall(&self, hex: Hex, player: PlayerId) -> bool {
        self.building_at(hex, 0).is_some_and(|b| b.kind.is_city() && b.owner != player)
    }

    /// Может ли игрок сейчас действовать (динамические ходы: все люди
    /// одновременно, потом компьютеры по очереди).
    pub fn is_turn_of(&self, player: PlayerId) -> bool {
        self.can_act(player)
    }

    /// Клетки, куда юнит дойдёт в этот ход, и стоимость пути в очках хода (Дейкстра).
    /// Внутри счёт в четвертях очка: по рельсам шаг вдвое дешевле, чем по дороге.
    pub fn reachable(&self, unit_id: u32) -> HashMap<Hex, i32> {
        let mut out = HashMap::new();
        let Some(u) = self.units.get(&unit_id) else { return out };
        let budget = u.moves * 2;
        let mut heap = BinaryHeap::new();
        out.insert(u.hex, 0);
        heap.push(Reverse((0, u.hex)));
        while let Some(Reverse((cost, h))) = heap.pop() {
            if out.get(&h).is_some_and(|&c| c < cost) {
                continue;
            }
            let road_here = self.map.get(h).is_some_and(|t| t.has(Infra::Road) || t.has(Infra::Rail));
            let rail_here = self.map.get(h).is_some_and(|t| t.has(Infra::Rail));
            let d = u.kind.def();
            for n in h.neighbors() {
                let n = self.map.canon(n);
                let Some(t) = self.map.get(n) else { continue };
                let tc = if d.naval {
                    // корабли: мелководье, океан — только крупные; катера — и по рекам
                    match t.terrain {
                        Terrain::Water => 2,
                        Terrain::Ocean if d.deep => 2,
                        _ if self.river_boat(u.kind, n) => 3,
                        _ => continue,
                    }
                } else {
                    let Some(tc) = t.terrain.move_cost() else { continue };
                    // переправа через реку без моста (дороги) — дольше
                    tc + if t.river && !(road_here && (t.has(Infra::Road) || t.has(Infra::Rail))) { 1 } else { 0 }
                };
                if self.has_enemy_unit(n, u.owner) || self.has_enemy_city_hall(n, u.owner) {
                    continue;
                }
                let step = if !d.naval && rail_here && t.has(Infra::Rail) {
                    1
                } else if !d.naval && road_here && (t.has(Infra::Road) || t.has(Infra::Rail)) {
                    2
                } else {
                    tc * 2
                };
                let nc = cost + step;
                if nc <= budget && out.get(&n).is_none_or(|&c| nc < c) {
                    out.insert(n, nc);
                    // зона контроля: войдя в клетку рядом с врагом, дальше не пройти
                    if !self.in_enemy_zoc(n, u.owner, d.naval) {
                        heap.push(Reverse((nc, n)));
                    }
                }
            }
        }
        // обратно в очки хода (с округлением вверх)
        out.values_mut().for_each(|c| *c = (*c + 1) / 2);
        out
    }

    /// Клетка в зоне контроля врага: рядом его боевой юнит той же стихии.
    pub fn in_enemy_zoc(&self, h: Hex, p: PlayerId, naval: bool) -> bool {
        h.neighbors().iter().any(|n| {
            self.map.get(*n).is_some_and(|t| {
                t.slots.iter().any(|s| {
                    matches!(s, Slot::Unit(id) if self.units.get(id).is_some_and(|e| e.owner != p && e.kind.def().atk > 0 && e.kind.def().naval == naval && self.at_war(p, e.owner)))
                })
            })
        })
    }

    // ---------- проверки (используются и UI для подсказок) ----------

    pub fn check_build(&self, player: PlayerId, kind: BuildingKind, hex: Hex, slot: usize) -> R {
        let d = kind.def();
        if kind.is_city() {
            return Err("Города основывают колонисты".into());
        }
        if let Some(t) = d.tech {
            if !self.players[player as usize].knows(t) {
                return Err(format!("Нужно исследование «{}»", t.def().name));
            }
        }
        let t = self.map.get(hex).ok_or("За пределами карты")?;
        // нефтяная платформа на шельфе
        let offshore = kind == BuildingKind::OilWell && t.terrain == Terrain::Water && t.oil && self.players[player as usize].knows(Tech::Geology);
        if !t.terrain.buildable() && !offshore {
            return Err(format!("Нельзя строить: {}", t.terrain.name()));
        }
        if t.fallout > 0 {
            return Err("Радиоактивное заражение".into());
        }
        // границ нет: строить можно рядом со своими городами; опорный пункт — на своей дороге где угодно
        let forward = matches!(kind, BuildingKind::SupplyDepot | BuildingKind::Bunker) && t.has(Infra::Road) && t.infra_by() == Some(player);
        if !self.in_reach(player, hex) && !forward {
            return Err(if kind == BuildingKind::SupplyDepot {
                format!("Рядом со своим городом (мэрия — {CITY_RADIUS} клетки, город — {TOWN_RADIUS}) или на своей дороге")
            } else {
                format!("Слишком далеко от ваших городов (мэрия — {CITY_RADIUS} клетки, город — {TOWN_RADIUS})")
            });
        }
        if self.foreign_buildings(player, hex) {
            return Err("В клетке чужие постройки".into());
        }
        if slot >= 6 || t.slots[slot] != Slot::Empty {
            return Err("Клетка занята".into());
        }
        match d.req {
            Requirement::NearWater if !self.map.near_water(hex) => return Err("Нужен водоём рядом".into()),
            Requirement::OnOil if !t.oil => return Err("Нужно месторождение нефти".into()),
            Requirement::OnDeposit if t.deposit.is_none() || (t.hidden && !self.surveyed_by(player, hex)) => return Err("Нужна залежь: железо, уголь или уран".into()),
            Requirement::OnOil if t.hidden && !self.surveyed_by(player, hex) => return Err("Нужно месторождение нефти".into()),
            Requirement::Coastal if !self.map.coastal(hex) => return Err("Только на побережье".into()),
            Requirement::Fertile if !(matches!(t.terrain, Terrain::Plains | Terrain::Steppe) || t.river || (t.terrain == Terrain::Desert && t.has(Infra::WaterPipe))) => {
                return Err("Нужна плодородная земля: равнина, степь, река или пустыня с водопроводом (орошение)".into())
            }
            Requirement::River if !t.river => return Err("Только на реке".into()),
            Requirement::OnRail if !t.has(Infra::Rail) => return Err("Только на железной дороге".into()),
            Requirement::Windy if !(t.terrain == Terrain::Hills || self.map.coastal(hex)) => return Err("Нужен ветер: холмы или побережье".into()),
            Requirement::Downtown if !self.buildings.values().any(|b| b.owner == player && b.kind.is_city() && self.map.dist(b.hex, hex) <= 1) => {
                return Err("Только в центре: рядом с мэрией или городом".into())
            }
            _ => {}
        }
        let (busy, crews) = (self.under_construction(player), self.crews(player));
        if busy >= crews && !self.instant_build {
            return Err(format!("Все стройбригады заняты: идёт {busy} строек из {crews} (бригады дают мэрия и города)"));
        }
        if self.players[player as usize].money < d.cost {
            return Err("Недостаточно денег".into());
        }
        if self.players[player as usize].stock.steel < d.steel {
            return Err(format!("Нужно {} стали", d.steel));
        }
        Ok(())
    }

    /// Что можно перестроить из здания на месте.
    pub fn upgrades(from: BuildingKind) -> &'static [BuildingKind] {
        match from {
            BuildingKind::Barracks => &[BuildingKind::Housing],
            BuildingKind::Housing => &[BuildingKind::PanelBlock, BuildingKind::Skyscraper],
            BuildingKind::PanelBlock => &[BuildingKind::Skyscraper],
            BuildingKind::PowerPlant | BuildingKind::CoalPlant => &[BuildingKind::Chp],
            _ => &[],
        }
    }

    /// Перестройка: доплатить разницу, жители и работа остаются.
    /// Можно ли начать ремонт: своё повреждённое здание.
    pub fn check_repair(&self, player: PlayerId, hex: Hex, slot: usize) -> R<()> {
        let b = self.building_at(hex, slot).ok_or("Здесь нет здания")?;
        if b.owner != player {
            return Err("Это не ваше здание".into());
        }
        if b.building > 0 {
            return Err("Здание ещё строится".into());
        }
        if b.hp >= b.kind.def().hp {
            return Err("Здание не повреждено".into());
        }
        Ok(())
    }

    /// Цена одного шага ремонта (+25% прочности): деньги и сталь.
    pub fn repair_step_cost(kind: BuildingKind) -> (i64, i64) {
        let d = kind.def();
        ((d.cost / 8).max(5), (d.steel + 7) / 8)
    }

    pub fn check_upgrade(&self, player: PlayerId, hex: Hex, slot: usize, to: BuildingKind) -> R<(u32, i64, i64)> {
        let b = self.building_at(hex, slot).ok_or("Здесь нет здания")?;
        if b.owner != player {
            return Err("Это не ваше здание".into());
        }
        if !Self::upgrades(b.kind).contains(&to) {
            return Err("Так перестроить нельзя".into());
        }
        let (fd, td) = (b.kind.def(), to.def());
        if let Some(t) = td.tech {
            if !self.players[player as usize].knows(t) {
                return Err(format!("Нужно исследование «{}»", t.def().name));
            }
        }
        if td.req == Requirement::Downtown && !self.buildings.values().any(|c| c.owner == player && c.kind.is_city() && self.map.dist(c.hex, hex) <= 1) {
            return Err("Небоскрёб — только в центре: рядом с мэрией или городом".into());
        }
        let money = (td.cost - fd.cost).max(10);
        let steel = (td.steel - fd.steel).max(0);
        let pl = &self.players[player as usize];
        if pl.money < money || pl.stock.steel < steel {
            return Err(format!("Нужно {money} денег и {steel} стали"));
        }
        Ok((b.id, money, steel))
    }

    pub fn check_infra(&self, player: PlayerId, kind: Infra, hex: Hex) -> R {
        if !self.players[player as usize].knows(kind.tech()) {
            return Err(format!("Нужно исследование «{}»", kind.tech().def().name));
        }
        let t = self.map.get(hex).ok_or("За пределами карты")?;
        // нефтепровод — и по мелководью к шельфовым вышкам
        let shelf = kind == Infra::OilPipe && t.terrain == Terrain::Water && self.players[player as usize].knows(Tech::Geology);
        if !t.terrain.buildable() && !shelf {
            return Err(format!("Нельзя прокладывать: {}", t.terrain.name()));
        }
        if t.fallout > 0 {
            return Err("Радиоактивное заражение".into());
        }
        if t.infra != 0 && t.infra_by() != Some(player) {
            return Err("Здесь чужие коммуникации".into());
        }
        if t.has(kind) {
            return Err(format!("{} уже есть", kind.name()));
        }
        // далеко от городов — только продолжением своей сети (сапёры чинят где угодно)
        if !self.in_reach(player, hex) && !self.sapper_infra_ok(player, kind, hex) {
            let linked = hex.neighbors().iter().any(|n| self.map.get(*n).is_some_and(|nt| nt.has(kind) && nt.infra_by() == Some(player)));
            if !linked {
                return Err("Далеко от городов — только продолжением своей сети".into());
            }
        }
        if self.players[player as usize].money < kind.cost() {
            return Err("Недостаточно денег".into());
        }
        if self.players[player as usize].stock.steel < kind.steel() {
            return Err(format!("Нужно {} стали", kind.steel()));
        }
        Ok(())
    }

    pub fn check_buy_unit(&self, player: PlayerId, kind: UnitKind, hex: Hex, slot: usize) -> R {
        let d = kind.def();
        if let Some(t) = d.tech {
            if !self.players[player as usize].knows(t) {
                return Err(format!("Нужно исследование «{}»", t.def().name));
            }
        }
        if d.air {
            return self.check_buy_plane(player, kind, hex).map(|_| ());
        }
        let t = self.map.get(hex).ok_or("За пределами карты")?;
        if d.naval {
            if !t.terrain.is_water() {
                return Err("Корабль спускается на воду".into());
            }
            if t.terrain == Terrain::Ocean && !d.deep {
                return Err("Этот корабль не ходит по океану".into());
            }
        } else if t.terrain.move_cost().is_none() {
            return Err(format!("Непроходимо: {}", t.terrain.name()));
        }
        if slot >= 6 || t.slots[slot] != Slot::Empty {
            return Err("Клетка занята".into());
        }
        if self.has_enemy_unit(hex, player) {
            return Err("В клетке враг".into());
        }
        if self.people_near(player, hex) < d.recruits {
            return Err(format!("В ближайшем городе не хватает жителей для призыва (нужно {})", d.recruits));
        }
        let near_spawner = self.buildings.values().any(|b| {
            b.owner == player
                && self.map.dist(b.hex, hex) <= 1
                && if d.naval { b.kind == BuildingKind::Shipyard } else { b.kind == BuildingKind::MilitaryBase || (!d.needs_base && b.kind.is_city()) }
        });
        if !near_spawner {
            return Err(if d.naval {
                "Только у верфи"
            } else if d.needs_base {
                "Только рядом с военной базой"
            } else {
                "Только рядом с городом или базой"
            }
            .into());
        }
        if self.players[player as usize].money < self.unit_cost(player, kind) {
            return Err("Недостаточно денег".into());
        }
        let st = &self.players[player as usize].stock;
        if st.equipment < d.equipment {
            return Err(format!("Нужно {} снаряжения (военный завод)", d.equipment));
        }
        if st.steel < d.steel {
            return Err(format!("Нужно {} стали", d.steel));
        }
        Ok(())
    }

    pub fn check_move(&self, player: PlayerId, unit_id: u32, hex: Hex, slot: usize) -> R<i32> {
        let u = self.units.get(&unit_id).ok_or("Нет такого юнита")?;
        if u.owner != player {
            return Err("Это не ваш юнит".into());
        }
        if u.aboard.is_some() {
            return Err("Юнит на борту — сначала высадите".into());
        }
        let t = self.map.get(hex).ok_or("За пределами карты")?;
        if slot >= 6 || t.slots[slot] != Slot::Empty {
            return Err("Клетка занята".into());
        }
        if hex == u.hex {
            return Ok(0);
        }
        let cost = *self.reachable(unit_id).get(&hex).ok_or("Слишком далеко")?;
        if u.kind.def().uses_fuel && self.players[player as usize].fuel < 1 {
            return Err("Нет топлива".into());
        }
        Ok(cost)
    }

    /// Сила удара юнита `a` по цели вида `kind` в клетке `at`: против брони —
    /// бронебойность, по пехоте — обычная атака; опыт добавляет, а танкам
    /// мешают лес, холмы и городская застройка.
    pub fn strike_value(&self, a: &Unit, kind: Option<UnitKind>, at: Hex) -> i32 {
        let d = a.kind.def();
        let armored = kind.is_some_and(|k| k.def().armored);
        let mut v = if armored { d.pierce } else { d.atk };
        v += i32::from(a.xp >= 2) + i32::from(a.xp >= 5);
        if v > 0 {
            v += self.unit_bonus(a).0;
        }
        if d.armored && !d.naval {
            let rough = self.map.get(at).is_some_and(|t| matches!(t.terrain, Terrain::Forest | Terrain::Hills));
            if rough || self.near_city(at) {
                v -= 3;
            }
        }
        v.max(0)
    }

    /// Рядом город (уличные бои).
    fn near_city(&self, h: Hex) -> bool {
        h.range(1).any(|x| self.building_at(self.map.canon(x), 0).is_some_and(|b| b.kind.is_city()))
    }

    /// Окапывание: сухопутный юнит, простоявший на месте, защищён лучше (до +2).
    pub fn entrenchment(&self, u: &Unit) -> i32 {
        if u.kind.def().naval {
            return 0;
        }
        (self.turn.saturating_sub(u.entered) as i32).min(self.max_entrench(u.owner))
    }

    /// Защита юнита на его клетке: местность, река, окопы, ДОТ, город.
    pub fn defense_value(&self, t: &Unit) -> i32 {
        let d = t.kind.def();
        let mut v = d.def + self.unit_bonus(t).1;
        if !d.naval {
            v += self.map.get(t.hex).map_or(0, |x| x.terrain.defense_bonus() + i32::from(x.river));
            v += self.entrenchment(t);
            v += self.bunker_bonus(t.owner, t.hex);
            // высадка с моря: в первый ход уязвимы (кроме морской пехоты)
            if t.landed == self.turn && t.landed > 0 && !self.players[t.owner as usize].knows(Tech::Marines) {
                v -= 2;
            }
            if !d.armored && self.near_city(t.hex) && self.buildings.values().any(|b| b.owner == t.owner && b.kind.is_city() && self.map.dist(b.hex, t.hex) <= 1) {
                v += 2;
            }
        }
        v
    }

    /// Прогноз боя без изменения состояния (его же использует сама атака).
    pub fn preview_attack(&self, unit_id: u32, hex: Hex, slot: usize) -> Option<AttackPreview> {
        let u = self.units.get(&unit_id)?;
        let ud = u.kind.def();
        let dist = self.map.dist(u.hex, hex);
        let (owner, mut pv) = match self.slot(hex, slot)? {
            Slot::Unit(tid) if tid != unit_id => {
                let t = &self.units[&tid];
                let td = t.kind.def();
                let dmg = damage(self.strike_value(u, Some(t.kind), hex), self.defense_value(t), u.hp, ud.hp);
                let left = t.hp - dmg;
                let mut ret = 0;
                let mut fire = Vec::new();
                if left > 0 && td.range >= dist && td.atk > 0 {
                    ret += (damage(self.strike_value(t, Some(u.kind), u.hex), self.defense_value(u), left, td.hp) + 1) / 2;
                    fire.push(tid);
                }
                (
                    t.owner,
                    AttackPreview {
                        damage: dmg,
                        retaliation: ret,
                        target_hp: left.max(0),
                        target_max: td.hp,
                        attacker_hp: u.hp,
                        attacker_max: ud.hp,
                        kills: left <= 0,
                        dies: false,
                        friendly: t.owner == u.owner || self.is_ally(t.owner, u.owner),
                        target_name: td.name.to_string(),
                        return_fire: fire,
                    },
                )
            }
            Slot::Building(bid) => {
                let b = &self.buildings[&bid];
                let bd = b.kind.def();
                let dmg = damage(self.strike_value(u, None, hex), bd.defense, u.hp, ud.hp);
                (
                    b.owner,
                    AttackPreview {
                        damage: dmg,
                        retaliation: 0,
                        target_hp: (b.hp - dmg).max(0),
                        target_max: bd.hp,
                        attacker_hp: u.hp,
                        attacker_max: ud.hp,
                        kills: b.hp - dmg <= 0,
                        dies: false,
                        friendly: b.owner == u.owner || self.is_ally(b.owner, u.owner),
                        target_name: format!("«{}»", bd.name),
                        return_fire: Vec::new(),
                    },
                )
            }
            _ => return None,
        };
        if !pv.friendly {
            let target_id = match self.slot(hex, slot) {
                Some(Slot::Unit(t)) => Some(t),
                _ => None,
            };
            // соседи по клетке поддерживают огнём (как подразделения одной дивизии)
            if let Some(t) = self.map.get(hex) {
                for s in t.slots {
                    let Slot::Unit(id) = s else { continue };
                    if Some(id) == target_id {
                        continue;
                    }
                    let Some(h) = self.units.get(&id).filter(|h| h.owner == owner && h.kind.def().atk > 0 && h.kind.def().range >= dist) else { continue };
                    pv.retaliation += (damage(self.strike_value(h, Some(u.kind), u.hex), self.defense_value(u), h.hp, h.kind.def().hp) + 3) / 4;
                    pv.return_fire.push(id);
                }
            }
            // по стреляющим издалека бьёт артиллерия противника (контрбатарейная борьба)
            if dist >= 2 {
                let best = self
                    .units
                    .values()
                    .filter(|h| h.owner == owner && h.aboard.is_none() && h.hex != hex && h.kind.def().range >= 2 && h.kind.def().atk > 0 && self.map.dist(h.hex, u.hex) <= h.kind.def().range)
                    .map(|h| ((damage(self.strike_value(h, Some(u.kind), u.hex), self.defense_value(u), h.hp, h.kind.def().hp) + 1) / 2, h.id))
                    .max();
                if let Some((d, id)) = best {
                    pv.retaliation += d;
                    pv.return_fire.push(id);
                }
            }
        }
        pv.retaliation = pv.retaliation.min(u.hp);
        pv.attacker_hp = (u.hp - pv.retaliation).max(0);
        pv.dies = pv.retaliation > 0 && u.hp - pv.retaliation <= 0;
        Some(pv)
    }

    /// `force` — игрок подтвердил огонь по своим.
    pub fn check_attack(&self, player: PlayerId, unit_id: u32, hex: Hex, slot: usize, force: bool) -> R {
        let u = self.units.get(&unit_id).ok_or("Нет такого юнита")?;
        if u.owner != player {
            return Err("Это не ваш юнит".into());
        }
        if u.attacked || u.moves <= 0 {
            return Err("Юнит уже действовал".into());
        }
        if u.kind.def().atk <= 0 {
            return Err("Этот юнит не воюет".into());
        }
        if u.aboard.is_some() {
            return Err("Юнит на борту".into());
        }
        if let Some(Slot::Unit(t)) = self.slot(hex, slot) {
            if self.units[&t].kind.def().stealth && self.units[&t].owner != player && self.map.dist(u.hex, hex) > 1 {
                return Err("Подлодку видно только вплотную".into());
            }
        }
        let (owner, city) = match self.slot(hex, slot).ok_or("За пределами карты")? {
            Slot::Unit(id) if id == unit_id => return Err("Нельзя атаковать самого себя".into()),
            Slot::Unit(id) => (self.units[&id].owner, false),
            Slot::Building(id) => (self.buildings[&id].owner, self.buildings[&id].kind.is_city()),
            Slot::Empty => return Err("Нет цели".into()),
        };
        // свои и союзники — только с подтверждением
        let friendly = owner == player || self.is_ally(owner, player);
        if owner == player && city {
            return Err("Нельзя атаковать свой город".into());
        }
        if self.map.dist(u.hex, hex) > self.effective_range(u) {
            return Err("Цель вне досягаемости".into());
        }
        if self.fog && !self.map.index(hex).is_some_and(|i| self.visible_set(player)[i]) {
            return Err("Цель не видна".into());
        }
        if friendly && !force {
            return Err(NEED_CONFIRM.into());
        }
        self.check_hostile_act(player, owner, force)?;
        Ok(())
    }

    // ---------- применение команд ----------

    pub fn apply(&mut self, player: PlayerId, cmd: &Command) -> R<Vec<GameEvent>> {
        if self.is_over() {
            return Err("Игра окончена".into());
        }
        if (player as usize) >= self.players.len() || self.players[player as usize].defeated {
            return Err("Вы выбыли из игры".into());
        }
        // реальное время: все действуют сразу, без очереди и ходов
        if self.mode == GameMode::RealTime {
            if matches!(cmd, Command::EndTurn | Command::UndoOrder) {
                return Ok(vec![]);
            }
            return self.exec(player, cmd);
        }
        // дипломатию и выбор исследования можно в любой момент
        let anytime = matches!(
            cmd,
            Command::ProposeAlliance { .. }
                | Command::AnswerAlliance { .. }
                | Command::BreakAlliance { .. }
                | Command::SetResearch { .. }
                | Command::OfferTrade { .. }
                | Command::AnswerTrade { .. }
                | Command::CancelTrade { .. }
                | Command::ProposePeace { .. }
                | Command::AnswerPeace { .. }
                | Command::ProposePact { .. }
                | Command::AnswerPact { .. }
                | Command::DenouncePact { .. }
                | Command::SetPolicy { .. }
                | Command::SetPowerPriority { .. }
                | Command::SetIntel { .. }
                | Command::Message { .. }
                | Command::AnswerUltimatum { .. }
                | Command::Guarantee { .. }
                | Command::SetGovernment { .. }
                | Command::SetWaypoint { .. }
                | Command::SetRally { .. }
                | Command::Marker { .. }
        );
        if !anytime && !self.can_act(player) {
            return Err(if self.ready.get(player as usize).copied().unwrap_or(false) { "Вы уже завершили ход" } else { "Сейчас не ваш ход" }.into());
        }
        // Люди только планируют: приказ проверяется на «их» проекции мира и
        // встаёт в общую очередь; выполнение — когда все нажмут «Готово».
        if !anytime && !self.bots_phase && !self.is_bot(player) {
            match cmd {
                Command::EndTurn => {}
                Command::UndoOrder => {
                    let i = self.orders.iter().rposition(|o| o.player == player).ok_or("Нет приказов для отмены")?;
                    self.orders.remove(i);
                    self.version += 1;
                    return Ok(vec![]);
                }
                _ => {
                    let mut proj = self.projected(player);
                    proj.exec(player, cmd)?;
                    self.order_seq += 1;
                    self.orders.push(Order { seq: self.order_seq, player, cmd: cmd.clone() });
                    self.version += 1;
                    return Ok(vec![]);
                }
            }
        }
        self.exec(player, cmd)
    }

    /// Мир глазами игрока во время планирования: реальное состояние плюс его
    /// собственные приказы из очереди (чужие приказы не видны).
    pub fn projected(&self, p: PlayerId) -> GameState {
        let mut s = self.clone();
        s.orders.retain(|o| o.player == p);
        let mine = s.orders.clone();
        for o in &mine {
            let _ = s.exec(p, &o.cmd);
        }
        s.orders = mine;
        s
    }

    /// Свои приказы в очереди.
    pub fn orders_of(&self, p: PlayerId) -> usize {
        self.orders.iter().filter(|o| o.player == p).count()
    }

    /// Выполнить очередь приказов: по порядку отдачи. Если приказ уже
    /// невозможен (конфликт с более ранним) — он отменяется с уведомлением.
    pub(crate) fn resolve_orders(&mut self) -> Vec<GameEvent> {
        let mut orders = std::mem::take(&mut self.orders);
        orders.sort_by_key(|o| o.seq);
        let mut ev = Vec::new();
        for o in orders {
            if self.is_over() || self.players[o.player as usize].defeated {
                continue;
            }
            match self.exec(o.player, &o.cmd) {
                Ok(e) => ev.extend(e),
                Err(reason) => ev.push(GameEvent::OrderCancelled { player: o.player, what: o.cmd.label(), reason }),
            }
        }
        ev
    }

    /// Применить команду по правилам (без проверки очереди и фазы хода).
    /// Привести клетки в команде к канонической записи (глобус).
    fn canon_cmd(&self, cmd: &Command) -> Command {
        let c = |h: Hex| self.map.canon(h);
        let mut cmd = cmd.clone();
        match &mut cmd {
            Command::PlaceBuilding { hex, .. }
            | Command::PlaceInfra { hex, .. }
            | Command::ClearInfra { hex }
            | Command::Demolish { hex, .. }
            | Command::Repair { hex, .. }
            | Command::BuyUnit { hex, .. }
            | Command::MoveUnit { hex, .. }
            | Command::Attack { hex, .. }
            | Command::ClaimTile { hex }
            | Command::ReleaseTile { hex }
            | Command::Disembark { hex, .. }
            | Command::MoveCapital { hex }
            | Command::Drain { hex } => *hex = c(*hex),
            Command::LaunchNuke { target, .. } => *target = c(*target),
            _ => {}
        }
        cmd
    }

    pub(crate) fn exec(&mut self, player: PlayerId, cmd: &Command) -> R<Vec<GameEvent>> {
        let cmd = &self.canon_cmd(cmd);
        let ev = match *cmd {
            Command::UndoOrder => return Err("Нечего отменять".into()),
            Command::PlaceBuilding { kind, hex, slot } => {
                self.check_build(player, kind, hex, slot as usize)?;
                self.players[player as usize].money -= kind.def().cost;
                self.players[player as usize].stock.add(Material::Steel, -kind.def().steel);
                let id = self.alloc_id();
                let building = self.construction_turns(kind);
                self.buildings.insert(id, Building { id, kind, owner: player, hex, slot, hp: kind.def().hp, pop: 0, loyalty: 100, store: Stock::default(), name: String::new(), rally: None, produce: None, repairing: false, building });
                self.map.get_mut(hex).unwrap().slots[slot as usize] = Slot::Building(id);
                self.recompute_territory();
                if kind == BuildingKind::Skyscraper {
                    self.first_in_world(player, "skyscraper", 10);
                }
                vec![GameEvent::Built { player, kind, hex }]
            }
            Command::PlaceInfra { kind, hex } => {
                self.check_infra(player, kind, hex)?;
                self.players[player as usize].money -= kind.cost();
                self.players[player as usize].stock.add(Material::Steel, -kind.steel());
                let t = self.map.get_mut(hex).unwrap();
                if t.infra == 0 || t.infra_owner.is_none() {
                    t.infra_owner = Some(player);
                }
                t.infra |= kind.bit();
                vec![]
            }
            Command::ClearInfra { hex } => {
                let city = self.building_at(hex, 0).is_some_and(|b| b.kind.is_city());
                let t = self.map.get_mut(hex).ok_or("За пределами карты")?;
                if t.infra_by() != Some(player) {
                    return Err("Это не ваши коммуникации".into());
                }
                t.infra = if city { Infra::Road.bit() } else { 0 };
                vec![]
            }
            Command::Demolish { hex, slot } => {
                let b = self.building_at(hex, slot as usize).ok_or("Здесь нет здания")?;
                if b.owner != player {
                    return Err("Это не ваше здание".into());
                }
                if b.kind.is_city() {
                    return Err("Город снести нельзя".into());
                }
                let (id, refund) = (b.id, b.kind.def().cost / 4);
                self.remove_building(id);
                self.players[player as usize].money += refund;
                self.recompute_territory();
                vec![]
            }
            Command::Repair { hex, slot } => {
                let on = self.building_at(hex, slot as usize).is_some_and(|b| b.repairing);
                if !on {
                    self.check_repair(player, hex, slot as usize)?;
                }
                let b = self.building_at(hex, slot as usize).ok_or("Здесь нет здания")?;
                if b.owner != player {
                    return Err("Это не ваше здание".into());
                }
                let id = b.id;
                if let Some(b) = self.buildings.get_mut(&id) {
                    b.repairing = !on;
                }
                vec![]
            }
            Command::BuyUnit { kind, hex, slot } => {
                self.check_buy_unit(player, kind, hex, slot as usize)?;
                self.players[player as usize].money -= self.unit_cost(player, kind);
                self.take_people(player, hex, kind.def().recruits);
                self.players[player as usize].stock.add(Material::Equipment, -kind.def().equipment);
                self.players[player as usize].stock.add(Material::Steel, -kind.def().steel);
                if kind.def().air {
                    let base = self.check_buy_plane(player, kind, hex).unwrap_or(0);
                    self.spawn_plane(kind, player, base);
                } else {
                    self.spawn_unit(kind, player, hex, slot, false);
                }
                vec![GameEvent::UnitBought { player, kind, hex }]
            }
            Command::MoveUnit { unit, hex, slot } if self.mode == GameMode::RealTime => {
                let (x, y) = hex.to_pixel(1.0);
                let (cx, cy) = Hex::corner_offset(slot as usize % 6, 0.45);
                let (dx, dy) = Hex::corner_offset((slot as usize + 1) % 6, 0.45);
                self.rt_order_move(player, unit, (x + (cx + dx) / 2.0, y + (cy + dy) / 2.0))?
            }
            Command::MoveTo { unit, x, y } => self.rt_order_move(player, unit, (x, y))?,
            Command::AttackUnit { unit, target, force } => self.rt_order_attack(player, unit, Target::Unit(target), force)?,
            Command::Attack { unit, hex, slot, force } if self.mode == GameMode::RealTime => {
                let t = match self.slot(hex, slot as usize) {
                    Some(Slot::Building(b)) => Target::Building(b),
                    _ => return Err("Нет цели".into()),
                };
                self.rt_order_attack(player, unit, t, force)?
            }
            Command::MoveUnit { unit, hex, slot } => {
                let cost = self.check_move(player, unit, hex, slot as usize)?;
                let u = self.units.get_mut(&unit).unwrap();
                let (from, from_slot) = (u.hex, u.slot);
                if from != hex {
                    u.moves -= cost;
                    if u.kind.def().uses_fuel {
                        self.players[player as usize].fuel -= 1;
                    }
                }
                if from != hex {
                    u.entered = self.turn;
                }
                u.hex = hex;
                u.slot = slot;
                let cargo = u.cargo.clone();
                for c in cargo {
                    if let Some(cu) = self.units.get_mut(&c) {
                        cu.hex = hex;
                    }
                }
                self.map.get_mut(from).unwrap().slots[from_slot as usize] = Slot::Empty;
                self.map.get_mut(hex).unwrap().slots[slot as usize] = Slot::Unit(unit);
                if from != hex {
                    self.mine_check(unit)
                } else {
                    vec![]
                }
            }
            Command::Attack { unit, hex, slot, force } => {
                self.check_attack(player, unit, hex, slot as usize, force)?;
                let owner = self.target_owner(hex, slot as usize).unwrap_or(player);
                let mut ev = self.open_hostilities(player, owner);
                ev.extend(self.attack(unit, hex, slot as usize));
                ev
            }
            Command::EndTurn => self.end_turn(player),
            Command::FoundCity { unit } => self.found_city(player, unit)?,
            Command::Sabotage { unit } => self.sabotage(player, unit)?,
            Command::SetResearch { tech } => self.set_research(player, tech)?,
            Command::ProposeAlliance { to } => self.propose_alliance(player, to)?,
            Command::AnswerAlliance { from, accept } => self.answer_alliance(player, from, accept)?,
            Command::BreakAlliance { with } => self.break_alliance(player, with)?,
            Command::BuyNuke => self.buy_nuke(player)?,
            Command::LaunchNuke { target, force } => self.launch_nuke(player, target, force)?,
            Command::ClaimTile { hex } => self.claim_tile(player, hex)?,
            Command::ReleaseTile { hex } => self.release_tile(player, hex)?,
            Command::Capture { unit } => self.capture(player, unit)?,
            Command::Market { material, amount } => self.market(player, material, amount)?,
            Command::OfferTrade { to, offer } => self.offer_trade(player, to, offer)?,
            Command::AnswerTrade { from, accept } => self.answer_trade(player, from, accept)?,
            Command::CancelTrade { to } => {
                self.trades.remove(&format!("{player}-{to}")).ok_or("Предложения нет")?;
                vec![]
            }
            Command::Embark { unit, transport } => self.embark(player, unit, transport)?,
            Command::Disembark { unit, hex, slot } => self.disembark(player, unit, hex, slot)?,
            Command::MoveCapital { hex } => self.move_capital(player, hex)?,
            Command::RebuildCapital => self.rebuild_capital(player)?,
            Command::DeclareWar { on, force } => self.declare_war(player, on, force)?,
            Command::ProposePeace { to, ref terms } => self.propose_peace(player, to, terms.clone())?,
            Command::AnswerPeace { from, accept } => self.answer_peace(player, from, accept)?,
            Command::ProposePact { to } => self.propose_pact(player, to)?,
            Command::AnswerPact { from, accept } => self.answer_pact(player, from, accept)?,
            Command::DenouncePact { with } => self.denounce_pact(player, with)?,
            Command::SetPolicy { tax, war_economy } => self.set_policy(player, tax, war_economy)?,
            Command::LendLease { to, give, money } => self.lend_lease(player, to, give, money)?,
            Command::AirMission { unit, hex, slot, force } => self.air_mission(player, unit, hex, slot as usize, force)?,
            Command::Rebase { unit, to } => self.rebase(player, unit, to)?,
            Command::FormDivision { hex } => self.form_division(player, hex)?,
            Command::DisbandDivision { unit } => self.disband_division(player, unit)?,
            Command::MoveDivision { unit, hex } => {
                let plan = self.check_move_division(player, unit, hex)?;
                let mut ev = Vec::new();
                for (id, slot) in plan {
                    ev.extend(self.exec(player, &Command::MoveUnit { unit: id, hex, slot })?);
                }
                // дивизия идёт со скоростью самого медленного: после марша ходов нет ни у кого
                let div = self.units.get(&unit).and_then(|u| u.division);
                for u in self.units.values_mut().filter(|u| div.is_some() && u.division == div) {
                    u.moves = 0;
                }
                ev
            }
            Command::Modernize { unit } => self.modernize(player, unit)?,
            Command::LayMines { unit } => self.lay_mines(player, unit)?,
            Command::ClearMines { unit } => self.clear_mines(player, unit)?,
            Command::Raid { unit } => self.raid(player, unit)?,
            Command::SetDoctrine { doctrine } => self.set_doctrine(player, doctrine)?,
            Command::StartProject { project } => self.start_project(player, project)?,
            Command::SetGovernment { government } => self.set_government(player, government)?,
            Command::SetIntel { target, budget } => self.set_intel(player, target, budget)?,
            Command::StealTech { from } => self.steal_tech(player, from)?,
            Command::GiveTech { to, tech } => self.give_tech(player, to, tech)?,
            Command::Ultimatum { to, ref terms } => self.ultimatum(player, to, terms.clone())?,
            Command::AnswerUltimatum { from, accept } => self.answer_ultimatum(player, from, accept)?,
            Command::Guarantee { target } => self.guarantee(player, target)?,
            Command::SetNeutral { on } => self.set_neutral(player, on)?,
            Command::Message { to, ref text } => self.message(player, to, text)?,
            Command::Survey { unit } => self.survey(player, unit)?,
            Command::Drain { hex } => self.drain(player, hex)?,
            Command::SetWaypoint { unit, hex } => self.set_waypoint(player, unit, hex)?,
            Command::SetRally { building, hex, produce } => self.set_rally(player, building, hex, produce)?,
            Command::Marker { hex, ref text } => {
                let text: String = text.chars().filter(|c| !c.is_control()).take(60).collect();
                vec![GameEvent::Marker { from: player, hex, text }]
            }
            Command::Upgrade { hex, slot, to } => {
                let (id, money, steel) = self.check_upgrade(player, hex, slot as usize, to)?;
                let pl = &mut self.players[player as usize];
                pl.money -= money;
                pl.stock.add(Material::Steel, -steel);
                let b = self.buildings.get_mut(&id).unwrap();
                b.kind = to;
                b.hp = to.def().hp;
                if to == BuildingKind::Skyscraper {
                    self.first_in_world(player, "skyscraper", 10);
                }
                vec![GameEvent::Built { player, kind: to, hex }]
            }
            Command::SetPowerPriority { priority } => {
                self.players[player as usize].power_priority = priority.min(3);
                vec![]
            }
        };
        let mut ev = ev;
        ev.extend(self.check_eliminations());
        self.update_explored();
        self.version += 1;
        Ok(ev)
    }

    /// Владелец того, что стоит в слоте.
    pub fn target_owner(&self, hex: Hex, slot: usize) -> Option<PlayerId> {
        match self.slot(hex, slot)? {
            Slot::Unit(t) => self.units.get(&t).map(|u| u.owner),
            Slot::Building(b) => self.buildings.get(&b).map(|b| b.owner),
            Slot::Empty => None,
        }
    }

    fn attack(&mut self, uid: u32, hex: Hex, slot: usize) -> Vec<GameEvent> {
        let Some(pv) = self.preview_attack(uid, hex, slot) else { return Vec::new() };
        let u = self.units[&uid].clone();
        let target_owner = match self.slot(hex, slot) {
            Some(Slot::Unit(t)) => self.units[&t].owner,
            Some(Slot::Building(b)) => self.buildings[&b].owner,
            _ => u.owner,
        };
        self.note_attack(u.owner, target_owner);
        let mut ev = vec![GameEvent::Attack {
            attacker: u.owner,
            unit: u.kind,
            target: pv.target_name.clone(),
            damage: pv.damage,
            retaliation: pv.retaliation,
            hex,
            from: u.hex,
            friendly: pv.friendly,
        }];
        {
            let a = self.units.get_mut(&uid).unwrap();
            a.attacked = true;
            a.moves = 0;
        }
        match self.slot(hex, slot).unwrap() {
            Slot::Unit(tid) => {
                let t = self.units[&tid].clone();
                // крепкий отряд не гибнет разом: разбитый, он отходит
                let spot = if pv.kills && t.hp * 2 >= t.kind.def().hp { self.retreat_spot(tid, u.hex) } else { None };
                if let Some(to) = spot {
                    self.retreat(tid, to);
                    self.change_will(t.owner, -1);
                    ev.push(GameEvent::UnitRetreated { owner: t.owner, kind: t.kind, hex: to.0 });
                } else if pv.kills {
                    self.remove_unit(tid);
                    self.on_unit_lost(t.owner, t.kind, Some(u.owner), Some(uid));
                    ev.push(GameEvent::UnitDestroyed { owner: t.owner, kind: t.kind, hex });
                } else {
                    self.units.get_mut(&tid).unwrap().hp = pv.target_hp;
                }
            }
            Slot::Building(bid) => {
                let b = self.buildings[&bid].clone();
                if pv.kills {
                    self.remove_building(bid);
                    ev.push(GameEvent::BuildingDestroyed { owner: b.owner, kind: b.kind, hex });
                    ev.extend(self.on_building_lost(&b, Some(u.owner)));
                    self.recompute_territory();
                } else {
                    self.buildings.get_mut(&bid).unwrap().hp = pv.target_hp;
                }
            }
            Slot::Empty => {}
        }
        // ответный огонь: цель, её соседи по клетке и контрбатарейная стрельба
        if pv.retaliation > 0 && self.units.contains_key(&uid) {
            if pv.dies {
                let killer = pv.return_fire.first().copied();
                self.remove_unit(uid);
                self.on_unit_lost(u.owner, u.kind, Some(target_owner), killer);
                ev.push(GameEvent::UnitDestroyed { owner: u.owner, kind: u.kind, hex: u.hex });
            } else {
                self.units.get_mut(&uid).unwrap().hp = pv.attacker_hp;
            }
        }
        ev
    }

    pub(crate) fn defeat(&mut self, p: PlayerId) -> Vec<GameEvent> {
        let bs: Vec<u32> = self.buildings.values().filter(|b| b.owner == p).map(|b| b.id).collect();
        bs.into_iter().for_each(|id| self.remove_building(id));
        let us: Vec<u32> = self.units.values().filter(|u| u.owner == p).map(|u| u.id).collect();
        us.into_iter().for_each(|id| self.remove_unit(id));
        self.players[p as usize].defeated = true;
        self.wars.retain(|(a, b)| *a != p && *b != p);
        let mut ev = vec![GameEvent::PlayerDefeated { player: p }];
        ev.extend(self.check_victory());
        ev
    }

    pub(crate) fn remove_unit(&mut self, id: u32) {
        if let Some(u) = self.units.remove(&id) {
            match u.aboard {
                Some(tr) => {
                    if let Some(t) = self.units.get_mut(&tr) {
                        t.cargo.retain(|c| *c != id);
                    }
                }
                None => {
                    if let Some(t) = self.map.get_mut(u.hex) {
                        if t.slots[u.slot as usize] == Slot::Unit(id) {
                            t.slots[u.slot as usize] = Slot::Empty;
                        }
                    }
                }
            }
            // груз тонет вместе с транспортом
            for c in u.cargo {
                self.units.remove(&c);
            }
        }
    }

    pub(crate) fn remove_building(&mut self, id: u32) {
        // самолёты разрушенного аэродрома гибнут на земле
        if self.buildings.get(&id).is_some_and(|b| b.kind == BuildingKind::Airfield) {
            let planes: Vec<u32> = self.units.values().filter(|u| u.aboard == Some(id)).map(|u| u.id).collect();
            for p in planes {
                self.units.remove(&p);
            }
        }
        if let Some(b) = self.buildings.remove(&id) {
            if let Some(t) = self.map.get_mut(b.hex) {
                for s in t.slots.iter_mut() {
                    if *s == Slot::Building(id) {
                        *s = Slot::Empty;
                    }
                }
            }
        }
    }

    /// Границ в игре нет (с 0.10): владельцев клеток не бывает. Старые
    /// сохранения с границами приводятся к этому виду.
    pub fn recompute_territory(&mut self) {
        // коммуникации без явного владельца принадлежали владельцу земли
        // (или города в клетке) — записать это явно, прежде чем снять границы
        let city_owner: HashMap<usize, PlayerId> =
            self.buildings.values().filter(|b| b.kind.is_city()).filter_map(|b| Some((self.map.index(b.hex)?, b.owner))).collect();
        for (i, t) in self.map.tiles.iter_mut().enumerate() {
            if t.infra != 0 && t.infra_owner.is_none() {
                t.infra_owner = t.owner.or(city_owner.get(&i).copied());
            }
            t.owner = None;
        }
    }

    /// Можно ли строить в клетке: рядом со своей мэрией или городом.
    pub fn in_reach(&self, p: PlayerId, hex: Hex) -> bool {
        self.buildings.values().any(|b| {
            b.owner == p
                && match b.kind {
                    BuildingKind::CityHall => self.map.dist(b.hex, hex) <= CITY_RADIUS,
                    BuildingKind::Town => self.map.dist(b.hex, hex) <= TOWN_RADIUS,
                    _ => false,
                }
        })
    }

    /// Есть ли в клетке постройки другого игрока.
    pub fn foreign_buildings(&self, p: PlayerId, hex: Hex) -> bool {
        self.map.get(hex).is_some_and(|t| t.slots.iter().any(|s| matches!(s, Slot::Building(b) if self.buildings.get(b).is_some_and(|b| b.owner != p))))
    }

    /// Сыграть ходы компьютеров (после того как все люди нажали «Готово»).
    /// Не больше одного круга — если людей нет, следующий круг запустит вызывающий.
    pub fn run_ai(&mut self) -> Vec<GameEvent> {
        let mut ev = Vec::new();
        let start_turn = self.turn;
        for _ in 0..self.players.len() * 2 + 2 {
            if self.winner.is_some() || !self.bots_phase || self.turn > start_turn + 1 {
                break;
            }
            let p = self.current;
            if !self.is_bot(p) || self.players[p as usize].defeated {
                self.sync_phase();
                continue;
            }
            ev.extend(crate::ai::take_turn(self, p));
            if self.turn > start_turn && !self.bots_phase {
                break;
            }
        }
        ev
    }

    pub fn human_count(&self) -> usize {
        self.players.iter().filter(|p| !p.ai && !p.defeated).count()
    }

    // ---------- туман войны ----------

    /// Что игрок видит прямо сейчас (по индексу клетки).
    pub fn visible_set(&self, p: PlayerId) -> Vec<bool> {
        let n = self.map.tiles.len();
        if !self.fog {
            return vec![true; n];
        }
        let mut v = vec![false; n];
        let mark = |v: &mut Vec<bool>, h: Hex, r: i32| {
            for x in h.range(r) {
                if let Some(i) = self.map.index(x) {
                    v[i] = true;
                }
            }
        };
        // союзники делятся разведданными: видно и то, что видят они
        let eyes = |o: PlayerId| o == p || self.is_ally(o, p);
        for b in self.buildings.values().filter(|b| eyes(b.owner)) {
            mark(&mut v, b.hex, match b.kind {
                BuildingKind::CityHall => CITY_RADIUS + 1,
                BuildingKind::Town => TOWN_RADIUS + 1,
                _ => 2,
            });
        }
        for u in self.units.values().filter(|u| eyes(u.owner) && !u.kind.def().air) {
            // с холмов видно дальше, горы и холмы закрывают обзор
            let high = self.map.get(u.hex).is_some_and(|t| t.terrain == Terrain::Hills);
            for x in u.hex.range(u.kind.def().sight + i32::from(high)) {
                if let Some(i) = self.map.index(x) {
                    if !v[i] && self.line_of_sight(u.hex, x) {
                        v[i] = true;
                    }
                }
            }
        }
        for r in self.recon.iter().filter(|r| eyes(r.0)) {
            mark(&mut v, r.1, 2);
        }
        v
    }

    pub fn is_explored(&self, p: PlayerId, idx: usize) -> bool {
        !self.fog || self.explored.get(p as usize).and_then(|e| e.get(idx / 64)).is_some_and(|w| w >> (idx % 64) & 1 == 1)
    }

    pub(crate) fn update_explored_pub(&mut self) {
        self.update_explored()
    }

    fn update_explored(&mut self) {
        if !self.fog {
            return;
        }
        let words = self.map.tiles.len().div_ceil(64);
        self.explored.resize(self.players.len(), vec![0; words]);
        for p in 0..self.players.len() {
            if self.players[p].defeated {
                continue;
            }
            let vis = self.visible_set(p as PlayerId);
            let e = &mut self.explored[p];
            e.resize(words, 0);
            for (i, &on) in vis.iter().enumerate() {
                if on {
                    e[i / 64] |= 1 << (i % 64);
                }
            }
            self.update_memory(p as PlayerId, &vis);
        }
    }

    /// Копия состояния глазами игрока: без невидимых вражеских юнитов и чужих
    /// запасов; в клетках вне наблюдения — то, что игрок запомнил («исследовано»),
    /// в неразведанных — ничего. Её сервер и отправляет.
    pub fn view_for(&self, p: PlayerId) -> GameState {
        self.clone().into_view(p)
    }

    /// То же, что `view_for`, без лишней копии.
    pub fn into_view(mut self, p: PlayerId) -> GameState {
        if !self.fog || (p as usize) >= self.players.len() {
            return self;
        }
        let vis = self.visible_set(p);
        let hidden_units: Vec<u32> = {
            let st = &self;
            let near_mine = |h: Hex| st.units.values().any(|m| m.owner == p && st.map.dist(m.hex, h) <= 1) || st.buildings.values().any(|b| b.owner == p && st.map.dist(b.hex, h) <= 1);
            st.units
                .values()
                .filter(|u| u.owner != p && u.aboard.is_none_or(|t| st.units.get(&t).is_none_or(|t| t.owner != p)))
                .filter(|u| !st.map.index(u.hex).is_some_and(|i| vis[i]) || (u.kind.def().stealth && !near_mine(u.hex)))
                .map(|u| u.id)
                .collect()
        };
        for id in hidden_units {
            self.remove_unit(id);
        }
        // вне наблюдения — последнее увиденное; чужие грузы — только на виду
        self.apply_memory(p, &vis);
        let map = &self.map;
        self.convoys.retain(|c| c.owner == p || map.index(c.hex()).is_some_and(|i| vis[i]));
        for b in self.buildings.values_mut().filter(|b| b.owner != p) {
            b.store = Stock::default();
        }
        let mut v = self;
        // чужие залежи и выработка вне наблюдения не видны точно — оставляем как есть
        // чужие запасы известны только через разведку — и с погрешностью
        let levels: Vec<i32> = (0..v.players.len()).map(|q| v.players[p as usize].intel.get(&(q as PlayerId)).copied().unwrap_or(0)).collect();
        for (i, pl) in v.players.iter_mut().enumerate() {
            if i == p as usize {
                continue;
            }
            let lvl = levels[i];
            if lvl >= 30 {
                let est = |x: i64| GameState::intel_estimate(lvl, x);
                pl.money = est(pl.money);
                pl.fuel = est(pl.fuel);
                for m in crate::defs::Material::ALL {
                    let x = pl.stock.get(m);
                    pl.stock.add(m, est(x) - x);
                }
            } else {
                pl.money = 0;
                pl.fuel = 0;
                pl.stock = Stock::default();
            }
            pl.intel.clear();
            pl.intel_budget.clear();
        }
        // чужие предложения обмена не видны
        v.trades.retain(|k, _| k.split('-').any(|x| x == p.to_string()));
        for (i, e) in v.explored.iter_mut().enumerate() {
            if i != p as usize {
                e.clear();
            }
        }
        v.orders.retain(|o| o.player == p);
        for (i, m) in v.seen.iter_mut().enumerate() {
            if i != p as usize {
                *m = Default::default();
            }
        }
        v.peace_offers.retain(|k, _| k.split('-').any(|x| x == p.to_string()));
        for (i, pl) in v.players.iter_mut().enumerate() {
            if i == p as usize {
                continue;
            }
            if levels[i] < 70 {
                pl.project = None;
                pl.assembling.clear();
                pl.nukes = 0;
            }
            if levels[i] < 50 {
                pl.parallel.clear();
                pl.progress.clear();
                pl.research = None;
                pl.science = 0;
            }
        }
        v.ultimatums.retain(|k, _| k.split('-').any(|x| x == p.to_string()));
        let surveyed: Vec<bool> = (0..v.map.tiles.len()).map(|i| v.surveyed.get(p as usize).and_then(|e| e.get(i / 64)).is_some_and(|w| w >> (i % 64) & 1 == 1)).collect();
        for (i, t) in v.map.tiles.iter_mut().enumerate() {
            if t.mines.is_some_and(|o| o != p) {
                t.mines = None;
            }
            // неразведанные недра не видны
            if t.hidden && !surveyed[i] {
                t.deposit = None;
                if t.terrain.is_water() {
                    t.oil = false;
                }
            }
        }
        for (i, e) in v.surveyed.iter_mut().enumerate() {
            if i != p as usize {
                e.clear();
            }
        }
        v.recon.retain(|r| r.0 == p);
        // графики чужих держав — только через разведку
        for h in v.history.iter_mut() {
            for q in 0..h.money.len() {
                if q != p as usize && levels.get(q).copied().unwrap_or(0) < 30 {
                    h.money[q] = 0;
                    h.army[q] = 0;
                    h.science[q] = 0;
                }
            }
        }
        v.pact_offers.retain(|(a, b)| *a == p || *b == p);
        v.shipments.retain(|s| s.from == p || s.to == p);
        v
    }

    // ---------- совместимость сохранений ----------

    /// Привести загруженный мир в порядок для текущей версии правил:
    /// починить связи слотов, пересчитать территорию и разведку, подогнать
    /// характеристики под текущий баланс. Безопасно вызывать на любом мире.
    pub fn normalize(&mut self) {
        // ссылки из слотов на несуществующие объекты — убрать
        for t in self.map.tiles.iter_mut() {
            for s in t.slots.iter_mut() {
                let dead = match *s {
                    Slot::Building(id) => !self.buildings.contains_key(&id),
                    Slot::Unit(id) => !self.units.contains_key(&id),
                    Slot::Empty => false,
                };
                if dead {
                    *s = Slot::Empty;
                }
            }
        }
        // объекты вне карты или без своего слота — убрать
        let n_players = self.players.len() as u8;
        let mut lost_units = Vec::new();
        for u in self.units.values() {
            let ok = u.owner < n_players
                && (u.pos.is_some()
                    || u.aboard.is_some_and(|t| self.units.get(&t).is_some_and(|tr| tr.cargo.contains(&u.id)))
                    || (u.kind.def().air && u.aboard.is_some_and(|t| self.buildings.get(&t).is_some_and(|b| b.kind == BuildingKind::Airfield && b.owner == u.owner)))
                    || ((u.slot as usize) < 6 && self.map.get(u.hex).is_some_and(|t| t.slots[u.slot as usize] == Slot::Unit(u.id))));
            if !ok {
                lost_units.push(u.id);
            }
        }
        for id in lost_units {
            self.remove_unit(id);
        }
        let mut lost_b = Vec::new();
        for b in self.buildings.values() {
            let ok = b.owner < n_players && self.map.get(b.hex).is_some_and(|t| t.slots.contains(&Slot::Building(b.id)));
            if !ok {
                lost_b.push(b.id);
            }
        }
        for id in lost_b {
            self.remove_building(id);
        }
        // баланс мог измениться — подогнать под текущие значения
        for u in self.units.values_mut() {
            let d = u.kind.def();
            u.hp = u.hp.clamp(1, d.hp);
            u.moves = u.moves.clamp(0, d.moves);
        }
        for b in self.buildings.values_mut() {
            b.hp = b.hp.clamp(1, b.kind.def().hp);
        }
        let max_id = self.buildings.keys().chain(self.units.keys()).copied().max().unwrap_or(0);
        self.next_id = self.next_id.max(max_id + 1);
        // выбыл: классика — без мэрии; реализм — ни городов, ни войск
        for p in 0..self.players.len() {
            let out = if self.victory.realistic {
                !self.buildings.values().any(|b| b.owner as usize == p && b.kind.is_city()) && !self.units.values().any(|u| u.owner as usize == p)
            } else {
                !self.buildings.values().any(|b| b.owner as usize == p && b.kind == BuildingKind::CityHall)
            };
            let _ = BUILDING_RADIUS;
            if out {
                self.players[p].defeated = true;
            }
        }
        if (self.current as usize) >= self.players.len() || self.players[self.current as usize].defeated {
            if let Some(p) = self.players.iter().position(|p| !p.defeated) {
                self.current = p as PlayerId;
            }
        }
        let alive: Vec<_> = self.players.iter().filter(|p| !p.defeated).map(|p| p.id).collect();
        if alive.len() == 1 && self.players.len() > 1 {
            self.winner = Some(alive[0]);
        }
        for pl in self.players.iter_mut() {
            pl.will = pl.will.clamp(0, 100);
            pl.tax = pl.tax.min(2);
        }
        self.recompute_territory();
        // разведка: размеры могли устареть; у старых миров её нет — откроем видимое
        let words = self.map.tiles.len().div_ceil(64);
        self.explored.resize(self.players.len(), vec![0; words]);
        for e in self.explored.iter_mut() {
            e.resize(words, 0);
        }
        self.seed_memory();
        for p in 0..self.players.len() as PlayerId {
            self.sync_city_pops(p);
        }
        let seed = self.seed;
        for b in self.buildings.values_mut().filter(|b| b.kind.is_city() && b.name.is_empty()) {
            b.name = crate::terrain::city_name(seed, b.id);
        }
        self.update_explored();
        self.ready.resize(self.players.len(), false);
        // в старых мирах нет залежей — разбросать
        if !self.map.tiles.iter().any(|t| t.deposit.is_some()) {
            self.map.scatter_deposits(self.map.tiles.len() as u64 * 31 + self.next_id as u64);
        }
        // население в старых мирах: заселить по вместимости
        for p in 0..self.players.len() {
            if self.players[p].population < 0 {
                self.players[p].population = 1_000_000;
                let cap = self.economy(p as PlayerId).pop_capacity;
                self.players[p].population = cap.max(START_POPULATION);
            }
        }
        self.sync_phase();
        self.version += 1;
    }

    pub fn terrain(&self, hex: Hex) -> Option<Terrain> {
        self.map.get(hex).map(|t| t.terrain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tech::Tech;

    #[test]
    fn new_game_is_deterministic_and_serializable() {
        let cfg = GameConfig::default();
        let a = serde_json::to_string(&GameState::new(&cfg)).unwrap();
        let b = serde_json::to_string(&GameState::new(&cfg)).unwrap();
        assert_eq!(a, b);
        let back: GameState = serde_json::from_str(&a).unwrap();
        assert_eq!(back.players.len(), 2);
    }

    #[test]
    fn turn_rotation_and_income() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        let money = st.players[0].money;
        // динамические ходы: оба человека действуют одновременно
        assert!(st.can_act(0) && st.can_act(1));
        st.apply(0, &Command::EndTurn).unwrap();
        assert!(!st.can_act(0), "после «Готово» ждём остальных");
        assert!(st.apply(0, &Command::EndTurn).is_err());
        assert_eq!(st.current, 1);
        assert!(st.players[0].money > money - 10);
        st.apply(1, &Command::EndTurn).unwrap();
        assert_eq!((st.current, st.turn), (0, 2));
    }

    #[test]
    fn ai_plays_and_returns_turn() {
        let mut st = GameState::new(&GameConfig::default());
        for _ in 0..30 {
            st.apply(0, &Command::EndTurn).unwrap();
            st.run_ai();
            if st.winner.is_some() {
                break;
            }
            assert_eq!(st.current, 0);
        }
        assert!(st.buildings.values().filter(|b| b.owner == 1).count() > 3, "ИИ должен строиться");
        assert!(st.units.values().filter(|u| u.owner == 1).count() >= 2, "ИИ должен покупать войска");
        let rep = st.economy(1);
        assert!(rep.status.values().filter(|s| s.active).count() >= 3, "{:?}", rep.status);
    }

    #[test]
    fn ai_vs_ai_finishes() {
        let cfg = GameConfig { players: vec![PlayerSetup::ai("a"), PlayerSetup::ai("b")], ..GameConfig::new(MapSize::Small, 7, vec![]) };
        let mut st = GameState::new(&cfg);
        for _ in 0..120 {
            st.run_ai();
            if st.winner.is_some() {
                break;
            }
        }
        // главное — ИИ не ломает правила и не зависает, и налаживает сталь
        assert!(st.turn > 1);
        assert!(st.buildings.values().any(|b| b.kind == BuildingKind::Mine), "ИИ строит рудники");
    }

    #[test]
    fn fog_hides_enemies() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        let enemy_ch = st.players[1].city_hall;
        let i = st.map.index(enemy_ch).unwrap();
        assert!(!st.visible_set(0)[i] && !st.is_explored(0, i));
        let v = st.view_for(0);
        assert!(v.units.values().all(|u| u.owner == 0));
        assert!(v.buildings.values().all(|b| b.owner == 0));
        assert_eq!(v.players[1].money, 0);
        st.fog = false;
        assert!(st.visible_set(0)[i]);
    }

    #[test]
    fn away_player_is_played_by_ai() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        st.players[1].away = true;
        st.apply(0, &Command::EndTurn).unwrap();
        st.run_ai();
        assert_eq!((st.current, st.turn), (0, 2));
    }

    #[test]
    fn friendly_fire_needs_confirmation_and_preview_is_exact() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        let ids: Vec<u32> = st.units.values().filter(|u| u.owner == 0).map(|u| u.id).collect();
        let (a, b) = (ids[0], ids[1]);
        // поставить второго юнита рядом с первым
        let (bh, bs) = (st.units[&b].hex, st.units[&b].slot as usize);
        let target = st.units[&a].hex;
        let free = (0..6).find(|&k| st.map.get(target).unwrap().slots[k] == Slot::Empty).unwrap();
        st.map.get_mut(bh).unwrap().slots[bs] = Slot::Empty;
        st.map.get_mut(target).unwrap().slots[free] = Slot::Unit(b);
        let u = st.units.get_mut(&b).unwrap();
        u.hex = target;
        u.slot = free as u8;
        let a_slot = st.units[&a].slot;

        let no = Command::Attack { unit: b, hex: target, slot: a_slot, force: false };
        assert_eq!(st.apply(0, &no).unwrap_err(), NEED_CONFIRM);
        let pv = st.preview_attack(b, target, a_slot as usize).unwrap();
        assert!(pv.friendly);
        let ev = st.exec(0, &Command::Attack { unit: b, hex: target, slot: a_slot, force: true }).unwrap();
        assert!(matches!(ev[0], GameEvent::Attack { friendly: true, .. }));
        assert_eq!(st.units.get(&a).map_or(0, |u| u.hp), pv.target_hp);
        assert_eq!(st.units.get(&b).map_or(0, |u| u.hp), pv.attacker_hp);

        // свою мэрию — нельзя даже с подтверждением
        let ch = st.players[0].city_hall;
        if let Some(u) = st.units.values().find(|u| u.owner == 0 && st.map.dist(u.hex, ch) <= 1 && !u.attacked) {
            assert!(st.check_attack(0, u.id, ch, 0, true).is_err());
        }
    }

    fn all_techs(st: &mut GameState) {
        for p in st.players.iter_mut() {
            p.techs = Tech::ALL.into_iter().collect();
        }
    }

    #[test]
    fn population_grows_works_and_is_drafted() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        let start = st.players[0].population;
        let rep = st.economy(0);
        assert!(rep.pop_capacity >= start && rep.taxes == start);
        // дом расширяет вместимость, население растёт
        let h = st.players[0].city_hall.neighbor(1);
        for k in [Infra::Road, Infra::PowerLine] {
            st.exec(0, &Command::PlaceInfra { kind: k, hex: h }).unwrap();
        }
        st.exec(0, &Command::PlaceBuilding { kind: BuildingKind::Housing, hex: h, slot: 0 }).unwrap();
        assert!(st.economy(0).pop_capacity > rep.pop_capacity);
        for _ in 0..3 {
            st.apply(0, &Command::EndTurn).unwrap();
            st.apply(1, &Command::EndTurn).unwrap();
        }
        assert!(st.players[0].population > start);
        // призыв забирает жителей; без жителей — нельзя
        let pop = st.players[0].population;
        let ch = st.players[0].city_hall;
        let (hx, k) = ch.range(1).flat_map(|h| (0..6).map(move |k| (h, k))).find(|&(h, k)| st.check_buy_unit(0, UnitKind::Infantry, h, k).is_ok()).unwrap();
        st.exec(0, &Command::BuyUnit { kind: UnitKind::Infantry, hex: hx, slot: k as u8 }).unwrap();
        assert_eq!(st.players[0].population, pop - 1);
        st.players[0].population = 0;
        assert!(st.check_buy_unit(0, UnitKind::Infantry, hx, (k + 1) % 6).unwrap_err().contains("жителей") || st.check_buy_unit(0, UnitKind::Infantry, hx, (k + 1) % 6).is_err());
        // без рабочих НИИ простаивает
        st.players[0].population = 0;
        st.exec(0, &Command::PlaceBuilding { kind: BuildingKind::SupplyDepot, hex: h, slot: 1 }).unwrap();
        let depot = st.buildings.values().find(|b| b.kind == BuildingKind::SupplyDepot).unwrap().id;
        assert_eq!(st.economy(0).status[&depot].reason, Some("Нет рабочих"));
    }

    #[test]
    fn every_world_type_connects_capitals() {
        use crate::map::WorldType;
        for w in WorldType::ALL {
            for seed in 0..6 {
                let gen = MapGen { world: w, water: 2, ..MapGen::default() };
                let cfg = GameConfig { gen, players: vec![PlayerSetup::ai("a"), PlayerSetup::ai("b"), PlayerSetup::ai("c")], ..GameConfig::new(MapSize::Small, seed, vec![]) };
                let st = GameState::new(&cfg);
                let a = st.players[0].city_hall;
                for p in &st.players[1..] {
                    // путь по суше до клетки рядом со столицей
                    let mut seen = std::collections::HashSet::from([a]);
                    let mut q = std::collections::VecDeque::from([a]);
                    let mut ok = false;
                    while let Some(h) = q.pop_front() {
                        if st.map.dist(h, p.city_hall) <= 1 {
                            ok = true;
                            break;
                        }
                        for n in h.neighbors() {
                            if st.map.get(n).is_some_and(|t| t.terrain.move_cost().is_some()) && seen.insert(n) {
                                q.push_back(n);
                            }
                        }
                    }
                    assert!(ok, "{:?} seed {seed}: столицы не связаны", w);
                }
            }
        }
    }

    #[test]
    fn orders_queue_and_conflicts_cancel_the_later_one() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        // свести юнитов двух игроков к одной пустой клетке
        let ua = *st.units.iter().find(|(_, u)| u.owner == 0).unwrap().0;
        let ub = *st.units.iter().find(|(_, u)| u.owner == 1).unwrap().0;
        let target = st.units[&ua].hex.neighbor(0);
        for (id, from) in [(ua, target.neighbor(3)), (ub, target.neighbor(0))] {
            let u = st.units[&id].clone();
            st.map.get_mut(u.hex).unwrap().slots[u.slot as usize] = Slot::Empty;
            let t = st.map.get_mut(from).unwrap();
            t.terrain = crate::defs::Terrain::Plains;
            t.slots[0] = Slot::Unit(id);
            let u = st.units.get_mut(&id).unwrap();
            u.hex = from;
            u.slot = 0;
        }
        st.map.get_mut(target).unwrap().terrain = crate::defs::Terrain::Plains;
        st.map.get_mut(target).unwrap().slots = [Slot::Empty; 6];
        let money = st.players[0].money;
        // оба планируют занять один и тот же слот: А — первым
        st.apply(0, &Command::MoveUnit { unit: ua, hex: target, slot: 2 }).unwrap();
        st.apply(1, &Command::MoveUnit { unit: ub, hex: target, slot: 2 }).unwrap();
        // планы ещё не выполнены, но в проекции А уже на месте
        assert_ne!(st.units[&ua].hex, target);
        assert_eq!(st.projected(0).units[&ua].hex, target);
        assert_eq!(st.orders_of(0), 1);
        // отмена своего последнего приказа и повтор
        st.apply(0, &Command::UndoOrder).unwrap();
        assert_eq!(st.orders_of(0), 0);
        st.apply(1, &Command::UndoOrder).unwrap();
        st.apply(0, &Command::MoveUnit { unit: ua, hex: target, slot: 2 }).unwrap();
        st.apply(1, &Command::MoveUnit { unit: ub, hex: target, slot: 2 }).unwrap();
        st.apply(1, &Command::EndTurn).unwrap();
        let ev = st.apply(0, &Command::EndTurn).unwrap();
        assert_eq!(st.units[&ua].hex, target, "первый приказ выполнен");
        assert_ne!(st.units[&ub].hex, target, "второй — отменён");
        assert!(ev.iter().any(|e| matches!(e, GameEvent::OrderCancelled { player: 1, .. })));
        assert!(st.players[0].money >= money, "доход начислен после исполнения");
        assert_eq!(st.turn, 2);
    }

    fn two_humans() -> GameState {
        GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() })
    }

    #[test]
    fn no_borders_build_reach() {
        let mut st = two_humans();
        st.players[0].money = 10_000;
        let ch = st.players[0].city_hall;
        assert!(st.map.tiles.iter().all(|t| t.owner.is_none()), "владельцев клеток нет");
        // в 3 клетках от мэрии строить можно, дальше — нет
        let near = ch.range(CITY_RADIUS).map(|h| st.map.canon(h)).find(|h| st.map.dist(ch, *h) == CITY_RADIUS && st.map.get(*h).is_some_and(|t| t.terrain.buildable())).unwrap();
        assert!(st.in_reach(0, near));
        let far = ch.range(CITY_RADIUS + 2).map(|h| st.map.canon(h)).find(|h| st.map.dist(ch, *h) == CITY_RADIUS + 1).unwrap();
        assert!(!st.in_reach(0, far));
        assert!(st.check_build(0, BuildingKind::Housing, far, 0).unwrap_err().contains("далеко"));
        assert!(st.check_claim(0, far).is_err() && st.check_capture(1, 0).is_err(), "присоединения и захвата нет");
    }

    #[test]
    fn food_famine_market_trade() {
        use crate::defs::Material;
        let mut st = two_humans();
        // мэрия кормит и даёт сталь
        let rep = st.economy(0);
        assert!(rep.food_prod >= 6 && rep.materials.get(&Material::Steel).copied().unwrap_or(0) >= 2, "{rep:?}");
        // голод: много жителей, нет запасов
        st.players[0].population = 60;
        st.players[0].stock.food = 0;
        let ev = st.settle_pub(0);
        assert!(ev.iter().any(|e| matches!(e, GameEvent::Famine { player: 0, .. })), "{ev:?}");
        assert!(st.players[0].population < 60);
        // рынок
        st.players[0].money = 1000;
        let (cost, _) = st.market_deal(Material::Food, 10);
        st.exec(0, &Command::Market { material: Material::Food, amount: 10 }).unwrap();
        assert_eq!(st.players[0].stock.food, 10);
        assert_eq!(st.players[0].money, 1000 - cost);
        // спрос поднимает цену, потом она возвращается
        assert!(st.market_level(Material::Food) > 100);
        assert!(st.market_deal(Material::Food, 10).0 >= cost);
        assert!(st.exec(0, &Command::Market { material: Material::Steel, amount: -100_000 }).is_err());
        // обмен между игроками: сталь на деньги
        st.players[1].money = 500;
        let steel0 = (st.players[0].stock.steel, st.players[1].stock.steel);
        let mut offer = TradeOffer::default();
        offer.give.steel = 5;
        offer.get_money = 50;
        st.apply(0, &Command::OfferTrade { to: 1, offer }).unwrap();
        assert_eq!(st.view_for(1).trades.len(), 1, "получатель видит предложение");
        st.apply(1, &Command::AnswerTrade { from: 0, accept: true }).unwrap();
        assert_eq!(st.players[0].stock.steel, steel0.0 - 5);
        assert_eq!(st.players[1].stock.steel, steel0.1 + 5);
        assert_eq!(st.players[1].money, 450);
        assert!(st.trades.is_empty());
    }

    #[test]
    fn bots_build_economy_and_keep_peace_early() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::ai("a"), PlayerSetup::ai("b")], fog: false, ..GameConfig::default() });
        let mut famines = 0;
        for _ in 0..200 {
            if st.turn >= 25 {
                break;
            }
            for e in st.run_ai() {
                if matches!(e, GameEvent::Famine { .. }) {
                    famines += 1;
                }
            }
            if !st.bots_phase {
                st.begin_bots_pub();
            }
        }
        assert!(st.turn >= 25, "игра идёт: ход {}", st.turn);
        assert!(st.hostility.is_empty(), "до мирного срока никто не нападает: {:?}", st.hostility);
        for p in 0..2u8 {
            let farms = st.buildings.values().filter(|b| b.owner == p && matches!(b.kind, BuildingKind::Farm | BuildingKind::Fishery)).count();
            let mills = st.buildings.values().filter(|b| b.owner == p && b.kind == BuildingKind::SteelMill).count();
            assert!(farms > 0, "бот {p} кормит людей");
            assert!(mills > 0, "бот {p} построил сталелитейный завод");
            assert!(st.players[p as usize].population > START_POPULATION, "бот {p} растёт");
        }
        assert!(famines <= 4, "голод почти не случается: {famines}");
    }

    #[test]
    fn healing_only_on_supply_hex_costs_equipment() {
        let mut st = two_humans();
        let ch = st.players[0].city_hall;
        let base_hex = ch.neighbor(1).neighbor(1);
        let id = st.alloc_id();
        st.buildings.insert(id, Building { id, kind: BuildingKind::MilitaryBase, owner: 0, hex: base_hex, slot: 0, hp: 20, pop: 0, loyalty: 100, store: Stock::default(), name: String::new(), rally: None, produce: None, repairing: false, building: 0 });
        st.map.get_mut(base_hex).unwrap().slots[0] = Slot::Building(id);
        let on = st.spawn_unit(UnitKind::Infantry, 0, base_hex, 2, true);
        let next = base_hex.neighbor(0);
        let off = st.spawn_unit(UnitKind::Infantry, 0, next, 2, true);
        for u in [on, off] {
            st.units.get_mut(&u).unwrap().hp = 3;
        }
        st.players[0].stock.equipment = 1;
        st.refresh_units_pub(0);
        assert!(st.units[&on].hp > 3, "в клетке базы лечится");
        assert_eq!(st.units[&off].hp, 3, "по соседству — нет");
        assert_eq!(st.players[0].stock.equipment, 0, "лечение тратит снаряжение");
        st.refresh_units_pub(0);
        assert_eq!(st.units[&on].hp, 3 + HEAL_AT_SUPPLY, "без снаряжения не лечится");
    }

    #[test]
    fn mines_make_steel_and_factories_equipment() {
        let mut st = two_humans();
        st.players[0].money = 10_000;
        let ch = st.players[0].city_hall;
        let (iron, coal) = (ch.neighbor(0).neighbor(0), ch.neighbor(3).neighbor(3));
        assert_eq!(st.map.get(iron).unwrap().deposit, Some(crate::defs::Deposit::Iron));
        assert_eq!(st.map.get(coal).unwrap().deposit, Some(crate::defs::Deposit::Coal));
        // дороги и ЛЭП от мэрии к залежам, ГЭС — у озера
        for h in [ch, ch.neighbor(0), iron, ch.neighbor(3), coal, ch.neighbor(2)] {
            for k in [Infra::Road, Infra::PowerLine] {
                let _ = st.exec(0, &Command::PlaceInfra { kind: k, hex: h });
            }
        }
        st.exec(0, &Command::PlaceBuilding { kind: BuildingKind::HydroPlant, hex: ch.neighbor(2), slot: 0 }).unwrap();
        st.exec(0, &Command::PlaceBuilding { kind: BuildingKind::Mine, hex: iron, slot: 0 }).unwrap();
        st.exec(0, &Command::PlaceBuilding { kind: BuildingKind::Mine, hex: coal, slot: 0 }).unwrap();
        st.exec(0, &Command::PlaceBuilding { kind: BuildingKind::SteelMill, hex: ch.neighbor(2), slot: 1 }).unwrap();
        st.exec(0, &Command::PlaceBuilding { kind: BuildingKind::MilitaryFactory, hex: ch.neighbor(0), slot: 1 }).unwrap();
        st.players[0].population = 30;
        let steel0 = st.players[0].stock.steel;
        for _ in 0..4 {
            st.apply(0, &Command::EndTurn).unwrap();
            st.apply(1, &Command::EndTurn).unwrap();
        }
        let s = st.players[0].stock;
        assert!(s.ore > 0 || s.steel > steel0, "добыча и выплавка идут: {s:?}");
        assert!(s.equipment > crate::state::START_STOCK.equipment, "завод делает снаряжение: {s:?}");
        // без снаряжения пехоту не купить
        st.players[0].stock.equipment = 0;
        let spot = ch.range(1).flat_map(|h| (0..6).map(move |k| (h, k))).find(|&(h, k)| st.map.get(h).is_some_and(|t| t.slots[k] == Slot::Empty && t.terrain.move_cost().is_some()));
        if let Some((h, k)) = spot {
            assert!(st.check_buy_unit(0, UnitKind::Infantry, h, k).unwrap_err().contains("снаряжения"));
        }
    }

    #[test]
    fn ships_carry_troops() {
        let mut st = two_humans();
        all_techs(&mut st);
        // найти берег: суша рядом с мелководьем
        let shore = st.map.hexes().find(|h| {
            let t = st.map.get(*h).unwrap();
            t.terrain.move_cost().is_some() && t.slots.iter().all(|s| *s == Slot::Empty) && h.neighbors().iter().any(|n| st.map.get(*n).is_some_and(|w| w.terrain == Terrain::Water && w.slots.iter().all(|s| *s == Slot::Empty)))
        }).unwrap();
        let sea = shore.neighbors().into_iter().map(|n| st.map.canon(n)).find(|n| st.map.get(*n).is_some_and(|w| w.terrain == Terrain::Water)).unwrap();
        let tr = st.spawn_unit(UnitKind::Transport, 0, sea, 0, true);
        let inf = st.spawn_unit(UnitKind::Infantry, 0, shore, 0, true);
        // пехота не ходит по воде, транспорт — не по суше
        assert!(!st.reachable(inf).contains_key(&sea));
        assert!(!st.reachable(tr).contains_key(&shore));
        st.exec(0, &Command::Embark { unit: inf, transport: tr }).unwrap();
        assert_eq!(st.units[&inf].aboard, Some(tr));
        assert_eq!(st.map.get(shore).unwrap().slots[0], Slot::Empty);
        st.units.get_mut(&inf).unwrap().moves = 4;
        st.exec(0, &Command::Disembark { unit: inf, hex: shore, slot: 2 }).unwrap();
        assert_eq!(st.units[&inf].hex, shore);
        // гибель транспорта топит груз
        st.exec(0, &Command::Embark { unit: inf, transport: tr }).ok();
        st.units.get_mut(&inf).unwrap().moves = 4;
        let _ = st.exec(0, &Command::Embark { unit: inf, transport: tr });
        st.remove_unit(tr);
        assert!(st.units.get(&inf).is_none_or(|u| u.aboard.is_none()));
    }

    #[test]
    fn globe_wraps_horizontally() {
        let st = two_humans();
        assert!(st.map.wrap);
        let w = st.map.width;
        let left = Hex::from_offset(0, 10);
        let right = Hex::from_offset(w - 1, 10);
        assert_eq!(st.map.dist(left, right), 1, "края карты — соседи");
        assert_eq!(st.map.index(left.neighbor(3)), st.map.index(right));
        assert_eq!(st.map.canon(left.neighbor(3)), right);
    }

    #[test]
    fn humans_first_then_bots() {
        let cfg = GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::ai("бот"), PlayerSetup::human("b")], ..GameConfig::default() };
        let mut st = GameState::new(&cfg);
        assert!(st.can_act(0) && st.can_act(2) && !st.can_act(1));
        st.apply(2, &Command::EndTurn).unwrap();
        st.apply(0, &Command::EndTurn).unwrap();
        // теперь ход бота
        assert!(st.bots_phase && st.current == 1);
        st.run_ai();
        assert_eq!(st.turn, 2);
        assert!(st.can_act(0) && st.can_act(2));
    }

    #[test]
    fn research_unlocks_buildings() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        st.players[0].money = 10_000;
        let pump = st.players[0].city_hall.neighbor(2);
        assert!(st.check_build(0, BuildingKind::WaterPump, pump, 0).unwrap_err().contains("исследование"));
        assert!(st.apply(0, &Command::SetResearch { tech: Tech::Refining }).is_err(), "нет предпосылок");
        st.apply(0, &Command::SetResearch { tech: Tech::WaterSupply }).unwrap();
        for _ in 0..40 {
            st.apply(0, &Command::EndTurn).ok();
            st.apply(1, &Command::EndTurn).ok();
            if st.players[0].knows(Tech::WaterSupply) {
                break;
            }
        }
        assert!(st.players[0].knows(Tech::WaterSupply));
        assert!(st.check_build(0, BuildingKind::WaterPump, pump, 0).is_ok());
    }

    #[test]
    fn towns_alliances_sabotage_nukes() {
        let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("a"), PlayerSetup::human("b")], ..GameConfig::default() });
        all_techs(&mut st);
        st.players[0].money = 100_000;
        st.players[0].fuel = 100;
        st.players[0].stock = crate::defs::Stock { ore: 0, coal: 0, uranium: 10, steel: 1000, equipment: 100, food: 100 };
        // союз: предложение и принятие
        st.apply(1, &Command::ProposeAlliance { to: 0 }).unwrap();
        st.apply(0, &Command::AnswerAlliance { from: 1, accept: true }).unwrap();
        assert!(st.is_ally(0, 1));
        st.apply(0, &Command::BreakAlliance { with: 1 }).unwrap();
        assert!(!st.is_ally(0, 1));

        // колонисты основывают город в 5 клетках от столицы
        let ch = st.players[0].city_hall;
        let mut spot = ch;
        for _ in 0..5 {
            spot = spot.neighbor(1);
        }
        let ok_tile = st.map.get(spot).is_some_and(|t| t.terrain.buildable());
        if ok_tile {
            for s in st.map.get_mut(spot).unwrap().slots.iter_mut() {
                *s = Slot::Empty;
            }
            st.map.get_mut(spot).unwrap().owner = None;
            let id = st.spawn_unit(UnitKind::Settlers, 0, spot, 0, true);
            st.exec(0, &Command::FoundCity { unit: id }).unwrap();
            assert!(st.buildings.values().any(|b| b.kind == BuildingKind::Town && b.hex == spot));
        }

        // коммуникации вне своей земли и их уничтожение
        let edge = ch.range(4).find(|h| {
            st.map.get(*h).is_some_and(|t| t.owner.is_none() && t.terrain.buildable()) && h.neighbors().iter().any(|n| st.map.get(*n).is_some_and(|t| t.owner == Some(0)))
        });
        if let Some(h) = edge {
            st.exec(0, &Command::PlaceInfra { kind: Infra::Road, hex: h }).unwrap();
            assert_eq!(st.map.get(h).unwrap().infra_by(), Some(0));
            let k = (0..6).find(|&k| st.map.get(h).unwrap().slots[k] == Slot::Empty).unwrap();
            let raider = st.spawn_unit(UnitKind::Infantry, 1, h, k as u8, true);
            st.apply(0, &Command::EndTurn).unwrap();
            st.exec(1, &Command::Sabotage { unit: raider }).unwrap();
            assert_eq!(st.map.get(h).unwrap().infra, 0);
        }

        // ядерный удар по пустому месту в разведанной зоне
        let silo_hex = ch.neighbor(4);
        st.ready = vec![false; 2];
        st.bots_phase = false;
        for h in [ch, silo_hex] {
            for k in [Infra::Road, Infra::PowerLine] {
                let _ = st.exec(0, &Command::PlaceInfra { kind: k, hex: h });
            }
        }
        st.exec(0, &Command::PlaceBuilding { kind: BuildingKind::MissileSilo, hex: silo_hex, slot: 0 }).unwrap();
        st.exec(0, &Command::BuyNuke).unwrap();
        assert!(st.check_launch(0, ch, true).unwrap_err().contains("собирается"));
        st.players[0].assembling.clear();
        st.players[0].nukes = 1;
        st.fog = false;
        let far = st.players[1].city_hall;
        if st.map.dist(far, silo_hex) > NUKE_RANGE {
            assert!(st.check_launch(0, far, true).unwrap_err().contains("радиусе"));
        }
        // по своей территории — только с подтверждением
        assert_eq!(st.check_launch(0, ch, false).unwrap_err(), NEED_CONFIRM);
        let mut target = silo_hex;
        for _ in 0..9 {
            target = target.neighbor(0);
        }
        let blast = st.check_launch(0, target, true).unwrap();
        let ev = st.exec(0, &Command::LaunchNuke { target, force: blast.hits_friends }).unwrap();
        assert!(matches!(ev[0], GameEvent::NukeLaunched { .. }));
        assert!(st.map.get(target).unwrap().fallout > 0);
        assert_eq!(st.players[0].nukes, 0);
        assert!(st.check_launch(0, target, true).is_err());
    }

    #[test]
    fn build_and_move() {
        let mut st = GameState::new(&GameConfig::default());
        let ch = st.players[0].city_hall;
        let h = ch.neighbor(1);
        st.exec(0, &Command::PlaceBuilding { kind: BuildingKind::Housing, hex: h, slot: 0 }).unwrap();
        assert!(st.exec(0, &Command::PlaceBuilding { kind: BuildingKind::Housing, hex: h, slot: 0 }).is_err());
        let uid = *st.units.keys().next().unwrap();
        let u = st.units[&uid].clone();
        let target = u.hex.neighbor(0);
        if st.check_move(0, uid, target, 0).is_ok() {
            st.exec(0, &Command::MoveUnit { unit: uid, hex: target, slot: 0 }).unwrap();
            assert_eq!(st.units[&uid].hex, target);
        }
    }
}
