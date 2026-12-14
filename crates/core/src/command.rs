//! Команды игрока и игровые события. Это единственный способ изменить состояние,
//! поэтому для мультиплеера достаточно пересылать `Command` и применять их на сервере.

use crate::defs::{BuildingKind, Infra, Material, Stock, UnitKind};
use crate::hex::Hex;
use crate::state::{GameState, TradeOffer};
use crate::tech::Tech;
use crate::war::{PeaceTerms, VictoryReason};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Command {
    PlaceBuilding { kind: BuildingKind, hex: Hex, slot: u8 },
    PlaceInfra { kind: Infra, hex: Hex },
    /// Снести все сети в клетке.
    ClearInfra { hex: Hex },
    Demolish { hex: Hex, slot: u8 },
    /// Начать или прекратить ремонт повреждённого здания.
    Repair { hex: Hex, slot: u8 },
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
    /// Перенести временную столицу в свой город.
    MoveCapital { hex: Hex },
    /// Восстановить мэрию на руинах старой столицы.
    RebuildCapital,
    /// Объявить войну. `force` — подтверждено нарушение пакта или перемирия.
    DeclareWar { on: u8, force: bool },
    /// Предложить мир на условиях.
    ProposePeace { to: u8, terms: PeaceTerms },
    AnswerPeace { from: u8, accept: bool },
    /// Пакт о ненападении.
    ProposePact { to: u8 },
    AnswerPact { from: u8, accept: bool },
    /// Денонсировать пакт: он действует ещё несколько ходов.
    DenouncePact { with: u8 },
    /// Налоги (0–2) и военная экономика.
    SetPolicy { tax: u8, war_economy: bool },
    /// Ленд-лиз: отправить другой державе материалы и деньги (идут несколько ходов).
    LendLease { to: u8, give: Stock, money: i64 },
    /// Кого снабжать энергией первым: 0 — как обычно, 1 — жильё, 2 — промышленность, 3 — армия.
    SetPowerPriority { priority: u8 },
    /// Вылет самолёта: разведка, бомбёжка здания или штурм войск в слоте.
    AirMission { unit: u32, hex: Hex, slot: u8, force: bool },
    /// Перебазировать самолёт на аэродром или авианосец.
    Rebase { unit: u32, to: u32 },
    /// Свести свои отряды в клетке в дивизию.
    FormDivision { hex: Hex },
    DisbandDivision { unit: u32 },
    /// Переместить всю дивизию (по отряду из неё).
    MoveDivision { unit: u32, hex: Hex },
    /// Перевооружить юнит на новейшую модель.
    Modernize { unit: u32 },
    LayMines { unit: u32 },
    ClearMines { unit: u32 },
    /// Диверсанты подрывают здание в своей клетке.
    Raid { unit: u32 },
    SetDoctrine { doctrine: crate::army::Doctrine },
    StartProject { project: crate::research::Project },
    /// Перестроить здание на месте (бараки → дом → панельный дом или небоскрёб).
    Upgrade { hex: Hex, slot: u8, to: BuildingKind },
    SetGovernment { government: crate::diplomacy::Government },
    /// Бюджет разведки против державы (0–3).
    SetIntel { target: u8, budget: u8 },
    StealTech { from: u8 },
    GiveTech { to: u8, tech: Tech },
    Ultimatum { to: u8, terms: PeaceTerms },
    AnswerUltimatum { from: u8, accept: bool },
    /// Гарантия независимости (повторно — отозвать).
    Guarantee { target: u8 },
    SetNeutral { on: bool },
    /// «Горячая линия»: личное сообщение.
    Message { to: u8, text: String },
    /// Геологоразведка отрядом в его клетке и вокруг.
    Survey { unit: u32 },
    /// Осушить болото.
    Drain { hex: Hex },
    /// Маршрут юнита на несколько ходов (None — снять).
    SetWaypoint { unit: u32, hex: Option<Hex> },
    /// Точка сбора и постоянный выпуск у базы или верфи (`produce`: None — не менять).
    SetRally { building: u32, hex: Option<Hex>, produce: Option<Option<UnitKind>> },
    /// Метка на карте для себя и союзников («радиограмма с координатами»).
    Marker { hex: Hex, text: String },
}

impl Command {
    /// Короткое описание приказа для уведомлений.
    pub fn label(&self) -> String {
        match self {
            Command::PlaceBuilding { kind, .. } => format!("постройка «{}»", kind.def().name),
            Command::PlaceInfra { kind, .. } => format!("прокладка «{}»", kind.name()),
            Command::ClearInfra { .. } => "снос сетей".into(),
            Command::Demolish { .. } => "снос здания".into(),
            Command::Repair { .. } => "ремонт здания".into(),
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
            Command::MoveCapital { .. } => "перенос столицы".into(),
            Command::RebuildCapital => "восстановление мэрии".into(),
            Command::DeclareWar { .. } => "объявление войны".into(),
            Command::ProposePeace { .. } | Command::AnswerPeace { .. } => "мирные переговоры".into(),
            Command::ProposePact { .. } | Command::AnswerPact { .. } | Command::DenouncePact { .. } => "пакт о ненападении".into(),
            Command::SetPolicy { .. } => "экономическая политика".into(),
            Command::LendLease { .. } => "ленд-лиз".into(),
            Command::SetPowerPriority { .. } => "приоритет энергоснабжения".into(),
            Command::AirMission { .. } => "вылет".into(),
            Command::Rebase { .. } => "перебазирование".into(),
            Command::FormDivision { .. } | Command::DisbandDivision { .. } => "дивизия".into(),
            Command::MoveDivision { .. } => "марш дивизии".into(),
            Command::Modernize { .. } => "модернизация".into(),
            Command::LayMines { .. } => "минирование".into(),
            Command::ClearMines { .. } => "разминирование".into(),
            Command::Raid { .. } => "подрыв".into(),
            Command::SetDoctrine { .. } => "военная доктрина".into(),
            Command::StartProject { .. } => "национальный проект".into(),
            Command::SetGovernment { .. } => "форма правления".into(),
            Command::SetIntel { .. } | Command::StealTech { .. } => "разведка".into(),
            Command::GiveTech { .. } => "передача технологии".into(),
            Command::Ultimatum { .. } | Command::AnswerUltimatum { .. } => "ультиматум".into(),
            Command::Guarantee { .. } => "гарантия независимости".into(),
            Command::SetNeutral { .. } => "нейтралитет".into(),
            Command::Message { .. } => "сообщение".into(),
            Command::Survey { .. } => "геологоразведка".into(),
            Command::Drain { .. } => "осушение".into(),
            Command::SetWaypoint { .. } => "маршрут".into(),
            Command::SetRally { .. } => "точка сбора".into(),
            Command::Marker { .. } => "метка".into(),
            Command::Upgrade { to, .. } => format!("перестройка в «{}»", to.def().name),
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
    /// Мэрия потеряна — столица перенесена в город.
    CapitalMoved { player: u8, hex: Hex },
    /// Городов не осталось: правительство в изгнании, война партизанами.
    GovernmentInExile { player: u8 },
    /// Столица снова постоянная.
    CapitalRestored { player: u8, hex: Hex },
    Capitulated { player: u8, to: Option<u8> },
    WarDeclared { by: u8, on: u8, surprise: bool },
    /// Союзник вступил в войну на стороне жертвы.
    AllyJoinsWar { ally: u8, against: u8 },
    PeaceProposed { from: u8, to: u8 },
    PeaceSigned { a: u8, b: u8, cities: usize, money: i64 },
    PeaceDeclined { from: u8, to: u8 },
    PactProposed { from: u8, to: u8 },
    PactSigned { a: u8, b: u8 },
    PactDeclined { from: u8, to: u8 },
    PactDenounced { by: u8, with: u8, until: u32 },
    /// Вероломное нарушение пакта или перемирия.
    TreatyBroken { by: u8, with: u8 },
    NukeIntercepted { owner: u8, target: Hex },
    NukeRetaliation { player: u8, target: Hex },
    NuclearWinterWarning { percent: u32 },
    /// Партия окончена: причина и победители (пусто — проиграли все).
    GameOver { reason: VictoryReason, winners: Vec<u8> },
    /// Ленд-лиз прибыл.
    AidArrived { from: u8, to: u8 },
    /// Залежь выработана.
    DepositExhausted { player: u8, hex: Hex },
    /// Склад переполнен: излишки пропали.
    StoreOverflow { player: u8, hex: Hex, lost: i64 },
    /// Груз перехвачен противником.
    ConvoyCaptured { by: u8, owner: u8, hex: Hex, load: i64 },
    PlaneShotDown { owner: u8, by: u8, kind: UnitKind, hex: Hex },
    ReconFlight { player: u8, hex: Hex },
    MineHit { owner: u8, kind: UnitKind, hex: Hex },
    UnitRetreated { owner: u8, kind: UnitKind, hex: Hex },
    ProjectDone { player: u8, project: crate::research::Project },
    /// Береговая батарея обстреляла корабль.
    CoastalFire { owner: u8, target: UnitKind, damage: i32, hex: Hex },
    WorldBodyFounded { name: String },
    Sanctions { against: u8, until: u32 },
    SanctionsVetoed { against: u8, by: u8 },
    SpyCaught { spy: u8, by: u8 },
    TechStolen { by: u8, from: u8, tech: Tech },
    TechGiven { from: u8, to: u8, tech: Tech },
    UltimatumIssued { from: u8, to: u8 },
    UltimatumAccepted { from: u8, to: u8 },
    UltimatumRejected { from: u8, to: u8 },
    Guaranteed { by: u8, target: u8 },
    GuaranteeHonored { by: u8, against: u8 },
    Neutrality { player: u8, on: bool },
    Coup { player: u8 },
    HotLine { from: u8, to: u8, text: String },
    Surveyed { player: u8, hex: Hex },
    /// Метка на карте (видят отправитель и союзники).
    Marker { from: u8, hex: Hex, text: String },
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
            GameEvent::PlayerDefeated { player } => {
                if st.victory.realistic {
                    format!("{} выбывает из игры", name(player))
                } else {
                    format!("{} потерял мэрию и выбывает!", name(player))
                }
            }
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
            GameEvent::CapitalMoved { player, .. } => format!("{} потерял мэрию — столица временно перенесена в другой город", name(player)),
            GameEvent::GovernmentInExile { player } => format!("У {} не осталось городов: правительство в изгнании, война продолжается партизанами", name(player)),
            GameEvent::CapitalRestored { player, .. } => format!("{}: столица снова постоянная", name(player)),
            GameEvent::Capitulated { player, to: Some(to) } => format!("{} капитулирует перед {}!", name(player), name(to)),
            GameEvent::Capitulated { player, to: None } => format!("{} капитулирует!", name(player)),
            GameEvent::WarDeclared { by, on, surprise: true } => format!("⚔ {} напал на {} без объявления войны!", name(by), name(on)),
            GameEvent::WarDeclared { by, on, .. } => format!("⚔ {} объявил войну {}", name(by), name(on)),
            GameEvent::AllyJoinsWar { ally, against } => format!("{} выполняет союзный долг и вступает в войну против {}", name(ally), name(against)),
            GameEvent::PeaceProposed { from, to } => format!("{} предлагает мир {}", name(from), name(to)),
            GameEvent::PeaceSigned { a, b, cities, money } => {
                let mut s = format!("Мир между {} и {}", name(a), name(b));
                if *cities > 0 {
                    s += &format!(": передано городов — {cities}");
                }
                if *money != 0 {
                    s += &format!(", репарации {}", money.abs());
                }
                s
            }
            GameEvent::PeaceDeclined { from, to } => format!("{} отверг мир с {}", name(to), name(from)),
            GameEvent::PactProposed { from, to } => format!("{} предлагает {} пакт о ненападении", name(from), name(to)),
            GameEvent::PactSigned { a, b } => format!("Пакт о ненападении: {} и {}", name(a), name(b)),
            GameEvent::PactDeclined { from, to } => format!("{} отклонил пакт с {}", name(to), name(from)),
            GameEvent::PactDenounced { by, with, until } => format!("{} денонсировал пакт с {} (действует до хода {until})", name(by), name(with)),
            GameEvent::TreatyBroken { by, with } => format!("Вероломство: {} нарушил договор с {}!", name(by), name(with)),
            GameEvent::NukeIntercepted { owner, .. } => format!("ПРО {} перехватила ядерную ракету!", name(owner)),
            GameEvent::NukeRetaliation { player, .. } => format!("☢ Ответный удар: {} запускает ракету по агрессору!", name(player)),
            GameEvent::NuclearWinterWarning { percent } => format!("☢ Учёные предупреждают: до ядерной зимы осталось немного ({percent}% порога)"),
            GameEvent::GameOver { reason, winners } => {
                let names: Vec<&str> = winners.iter().map(name).collect();
                if names.is_empty() {
                    format!("Партия окончена: {}", reason.name())
                } else {
                    format!("Партия окончена ({}): {}", reason.name(), names.join(", "))
                }
            }
            GameEvent::AidArrived { from, to } => format!("Ленд-лиз от {} прибыл к {}", name(from), name(to)),
            GameEvent::DepositExhausted { player, .. } => format!("{}: залежь выработана — рудник встал", name(player)),
            GameEvent::StoreOverflow { player, lost, .. } => format!("{}: склад переполнен — пропало {lost} ед. товаров (постройте склад)", name(player)),
            GameEvent::ConvoyCaptured { by, owner, load, .. } => format!("{} перехватил груз {} ({load} ед.)", name(by), name(owner)),
            GameEvent::PlaneShotDown { owner, by, kind, .. } => format!("ПВО {} сбила «{}» ({})", name(by), kind.def().name, name(owner)),
            GameEvent::ReconFlight { player, .. } => format!("{}: разведчик сфотографировал местность", name(player)),
            GameEvent::MineHit { owner, kind, .. } => format!("«{}» ({}) подорвался на мине", kind.def().name, name(owner)),
            GameEvent::UnitRetreated { owner, kind, .. } => format!("«{}» ({}) разбит и отступил", kind.def().name, name(owner)),
            GameEvent::ProjectDone { player, project } => format!("{}: завершён национальный проект «{}»", name(player), project.name()),
            GameEvent::CoastalFire { owner, target, damage, .. } => format!("Береговая батарея {} бьёт по «{}»: −{damage}", name(owner), target.def().name),
            GameEvent::WorldBodyFounded { name } => format!("Основана {name}: агрессоров ждут санкции (у постоянных членов Совета — право вето)"),
            GameEvent::Sanctions { against, until } => format!("Санкции против {}: торговля закрыта до хода {until}", name(against)),
            GameEvent::SanctionsVetoed { against, by } => format!("{} наложил вето на санкции против {}", name(by), name(against)),
            GameEvent::SpyCaught { spy, by } => format!("Контрразведка {} раскрыла агентов {}", name(by), name(spy)),
            GameEvent::TechStolen { by, from, tech } => format!("Разведка {} добыла у {} секреты: «{}»", name(by), name(from), tech.def().name),
            GameEvent::TechGiven { from, to, tech } => format!("{} передал союзнику {} технологию «{}»", name(from), name(to), tech.def().name),
            GameEvent::UltimatumIssued { from, to } => format!("{} предъявил ультиматум {}", name(from), name(to)),
            GameEvent::UltimatumAccepted { from, to } => format!("{} принял ультиматум {}", name(to), name(from)),
            GameEvent::UltimatumRejected { from, to } => format!("{} отверг ультиматум {} — у того есть повод для войны", name(to), name(from)),
            GameEvent::Guaranteed { by, target } => format!("{} гарантирует независимость {}", name(by), name(target)),
            GameEvent::GuaranteeHonored { by, against } => format!("{} выполняет гарантии и объявляет войну {}", name(by), name(against)),
            GameEvent::Neutrality { player, on: true } => format!("{} объявил нейтралитет", name(player)),
            GameEvent::Neutrality { player, on: false } => format!("{} отказался от нейтралитета", name(player)),
            GameEvent::Coup { player } => format!("Военный переворот у {}!", name(player)),
            GameEvent::Marker { from, text, .. } => format!("Метка от {}: {text}", name(from)),
            GameEvent::Surveyed { player, .. } => format!("{}: геологи обследовали недра", name(player)),
            GameEvent::HotLine { from, text, .. } => format!("Горячая линия от {}: {text}", name(from)),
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
