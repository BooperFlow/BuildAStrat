//! Команды игрока и игровые события. Это единственный способ изменить состояние,
//! поэтому для мультиплеера достаточно пересылать `Command` и применять их на сервере.

use crate::defs::{BuildingKind, Infra, Material, UnitKind};
use crate::hex::Hex;
use crate::state::{GameState, TradeOffer};
use crate::tech::Tech;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Command {
    PlaceBuilding { kind: BuildingKind, hex: Hex, slot: u8 },
    PlaceInfra { kind: Infra, hex: Hex },
    /// Снести все сети в клетке.
    ClearInfra { hex: Hex },
    Demolish { hex: Hex, slot: u8 },
    BuyUnit { kind: UnitKind, hex: Hex, slot: u8 },
    MoveUnit { unit: u32, hex: Hex, slot: u8 },
    /// `force` — подтверждённая атака своих (огонь по своим).
    Attack {
        unit: u32,
        hex: Hex,
        slot: u8,
        #[serde(default)]
        force: bool,
    },
    /// Человек: «Готово» (ждём остальных). Компьютер: конец своего хода.
    EndTurn,
    /// Колонисты основывают город там, где стоят.
    FoundCity { unit: u32 },
    /// Юнит уничтожает чужие коммуникации в своей клетке.
    Sabotage { unit: u32 },
    SetResearch { tech: Tech },
    ProposeAlliance { to: u8 },
    AnswerAlliance { from: u8, accept: bool },
    BreakAlliance { with: u8 },
    /// Собрать ядерную ракету в своей ракетной шахте.
    BuyNuke,
    /// `force` — подтверждён удар, задевающий своих или союзников.
    LaunchNuke { target: Hex, force: bool },
    /// Отменить свой последний приказ в очереди хода.
    UndoOrder,
    /// Присоединить ничейную клетку к своей территории.
    ClaimTile { hex: Hex },
    /// Отказаться от своей клетки.
    ReleaseTile { hex: Hex },
    /// Захватить чужую клетку юнитом, который стоит в ней с прошлого хода.
    Capture { unit: u32 },
    /// Посадить юнит на свой транспорт по соседству.
    Embark { unit: u32, transport: u32 },
    /// Высадить юнит с транспорта на соседнюю сушу.
    Disembark { unit: u32, hex: Hex, slot: u8 },
    /// Реальное время: идти в точку карты (в размерах гекса).
    MoveTo { unit: u32, x: f32, y: f32 },
    /// Реальное время: атаковать юнит (догнать и бить).
    AttackUnit { unit: u32, target: u32, force: bool },
    /// Мировой рынок: купить (amount > 0) или продать (amount < 0) материал.
    Market { material: Material, amount: i64 },
    /// Предложить игроку обмен (заменяет прежнее предложение ему).
    OfferTrade { to: u8, offer: TradeOffer },
    /// Ответить на предложение обмена от игрока `from`.
    AnswerTrade { from: u8, accept: bool },
    /// Отозвать своё предложение игроку `to`.
    CancelTrade { to: u8 },
}

impl Command {
    /// Короткое описание приказа для уведомлений.
    pub fn label(&self) -> String {
        match self {
            Command::PlaceBuilding { kind, .. } => format!("постройка «{}»", kind.def().name),
            Command::PlaceInfra { kind, .. } => format!("прокладка «{}»", kind.name()),
            Command::ClearInfra { .. } => "снос сетей".into(),
            Command::Demolish { .. } => "снос здания".into(),
            Command::BuyUnit { kind, .. } => format!("покупка «{}»", kind.def().name),
            Command::MoveUnit { .. } => "передвижение юнита".into(),
            Command::Attack { .. } => "атака".into(),
            Command::EndTurn => "конец хода".into(),
            Command::FoundCity { .. } => "основание города".into(),
            Command::Sabotage { .. } => "уничтожение сетей".into(),
            Command::SetResearch { .. } => "выбор исследования".into(),
            Command::ProposeAlliance { .. } | Command::AnswerAlliance { .. } | Command::BreakAlliance { .. } => "дипломатия".into(),
            Command::BuyNuke => "сборка ракеты".into(),
            Command::LaunchNuke { .. } => "ядерный удар".into(),
            Command::UndoOrder => "отмена приказа".into(),
            Command::Market { amount, material } if *amount > 0 => format!("покупка: {}", material.name()),
            Command::Market { material, .. } => format!("продажа: {}", material.name()),
            Command::OfferTrade { .. } | Command::AnswerTrade { .. } | Command::CancelTrade { .. } => "торговля".into(),
            Command::ClaimTile { .. } => "присоединение клетки".into(),
            Command::ReleaseTile { .. } => "отказ от клетки".into(),
            Command::Capture { .. } => "захват клетки".into(),
            Command::Embark { .. } => "посадка на корабль".into(),
            Command::Disembark { .. } => "высадка".into(),
            Command::MoveTo { .. } => "передвижение".into(),
            Command::AttackUnit { .. } => "атака".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum GameEvent {
    Built { player: u8, kind: BuildingKind, hex: Hex },
    UnitBought { player: u8, kind: UnitKind, hex: Hex },
    Attack {
        attacker: u8,
        unit: UnitKind,
        target: String,
        damage: i32,
        retaliation: i32,
        hex: Hex,
        #[serde(default)]
        from: Hex,
        #[serde(default)]
        friendly: bool,
    },
    UnitDestroyed { owner: u8, kind: UnitKind, hex: Hex },
    BuildingDestroyed { owner: u8, kind: BuildingKind, hex: Hex },
    PlayerDefeated { player: u8 },
    Victory { player: u8 },
    TurnEnded { player: u8, money: i64, fuel: i64 },
    TurnStarted { player: u8, turn: u32 },
    PlayerLeft { player: u8 },
    PlayerReturned { player: u8 },
    PlayerReady { player: u8 },
    CityFounded { player: u8, hex: Hex },
    InfraDestroyed { by: u8, owner: u8, hex: Hex },
    TechLearned { player: u8, tech: Tech },
    AllianceProposed { from: u8, to: u8 },
    AllianceFormed { a: u8, b: u8 },
    AllianceDeclined { from: u8, to: u8 },
    AllianceBroken { by: u8, with: u8 },
    NukeBuilt { player: u8 },
    NukeLaunched { player: u8, target: Hex },
    /// Приказ не выполнен: конфликт с более ранним приказом другого игрока.
    OrderCancelled { player: u8, what: String, reason: String },
    TileCaptured { by: u8, from: u8, hex: Hex, buildings: usize },
    /// Голод: продовольствия не хватило на `deficit` порций.
    Famine { player: u8, deficit: i64, died: i64 },
    TradeOffered { from: u8, to: u8 },
    TradeDone { from: u8, to: u8 },
    TradeDeclined { from: u8, to: u8 },
}

impl GameEvent {
    /// Текст для ленты уведомлений.
    pub fn describe(&self, st: &GameState) -> String {
        let name = |p: &u8| st.players.get(*p as usize).map(|p| p.name.as_str()).unwrap_or("?");
        let signed = |v: i64| if v >= 0 { format!("+{v}") } else { v.to_string() };
        match self {
            GameEvent::Built { player, kind, .. } => format!("{}: построено «{}»", name(player), kind.def().name),
            GameEvent::UnitBought { player, kind, .. } => format!("{}: куплен юнит «{}»", name(player), kind.def().name),
            GameEvent::Attack { unit, target, damage, retaliation, friendly, .. } => {
                let pre = if *friendly { "Огонь по своим! " } else { "" };
                if *retaliation > 0 {
                    format!("{pre}{} атакует {}: −{} (ответ −{})", unit.def().name, target, damage, retaliation)
                } else {
                    format!("{pre}{} атакует {}: −{}", unit.def().name, target, damage)
                }
            }
            GameEvent::UnitDestroyed { owner, kind, .. } => format!("Уничтожен юнит «{}» ({})", kind.def().name, name(owner)),
            GameEvent::BuildingDestroyed { owner, kind, .. } => format!("Разрушено «{}» ({})", kind.def().name, name(owner)),
            GameEvent::PlayerDefeated { player } => format!("{} потерял мэрию и выбывает!", name(player)),
            GameEvent::Victory { player } => format!("Победа: {}!", name(player)),
            GameEvent::TurnEnded { player, money, fuel } => {
                format!("{}: итог хода {} $, {} топлива", name(player), signed(*money), signed(*fuel))
            }
            GameEvent::TurnStarted { player, turn } => format!("Ход {}: {}", turn, name(player)),
            GameEvent::PlayerLeft { player } => format!("{} отключился — пока им управляет компьютер", name(player)),
            GameEvent::PlayerReturned { player } => format!("{} вернулся в игру", name(player)),
            GameEvent::PlayerReady { player } => format!("{} завершил ход", name(player)),
            GameEvent::CityFounded { player, .. } => format!("{} основал новый город", name(player)),
            GameEvent::InfraDestroyed { by, owner, .. } => format!("{} уничтожил коммуникации игрока {}", name(by), name(owner)),
            GameEvent::TechLearned { player, tech } => format!("{}: изучено «{}»", name(player), tech.def().name),
            GameEvent::AllianceProposed { from, to } => format!("{} предлагает союз игроку {}", name(from), name(to)),
            GameEvent::AllianceFormed { a, b } => format!("Союз: {} и {}", name(a), name(b)),
            GameEvent::AllianceDeclined { from, to } => format!("{} отклонил союз с {}", name(to), name(from)),
            GameEvent::AllianceBroken { by, with } => format!("{} разорвал союз с {}", name(by), name(with)),
            GameEvent::NukeBuilt { player } => format!("{} собрал ядерную ракету", name(player)),
            GameEvent::NukeLaunched { player, .. } => format!("☢ {} нанёс ядерный удар!", name(player)),
            GameEvent::OrderCancelled { what, reason, .. } => format!("Приказ отменён ({what}): {reason}"),
            GameEvent::Famine { player, deficit, died } => format!("Голод у {}: не хватило {deficit} еды — жителей меньше на {died}, войска слабеют", name(player)),
            GameEvent::TradeOffered { from, to } => format!("{} предлагает обмен игроку {}", name(from), name(to)),
            GameEvent::TradeDone { from, to } => format!("Обмен состоялся: {} и {}", name(from), name(to)),
            GameEvent::TradeDeclined { from, to } => format!("{} отклонил обмен с {}", name(to), name(from)),
            GameEvent::TileCaptured { by, from, buildings, .. } => {
                if *buildings > 0 {
                    format!("{} захватил клетку у {} вместе с постройками ({})", name(by), name(from), buildings)
                } else {
                    format!("{} захватил клетку у {}", name(by), name(from))
                }
            }
        }
    }
}
