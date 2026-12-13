//! Справочник: местность, инфраструктура, здания, юниты.
//! Баланс меняется здесь — клиент и сервер берут цифры отсюда.

use crate::tech::Tech;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Terrain {
    Plains,
    Forest,
    Hills,
    Desert,
    Mountains,
    Water,
}

impl Terrain {
    pub fn name(self) -> &'static str {
        match self {
            Terrain::Plains => "Равнина",
            Terrain::Forest => "Лес",
            Terrain::Hills => "Холмы",
            Terrain::Desert => "Пустыня",
            Terrain::Mountains => "Горы",
            Terrain::Water => "Вода",
        }
    }

    /// Стоимость входа в полу-очках движения; `None` — непроходимо.
    pub fn move_cost(self) -> Option<i32> {
        match self {
            Terrain::Plains | Terrain::Desert => Some(2),
            Terrain::Forest | Terrain::Hills => Some(4),
            Terrain::Mountains | Terrain::Water => None,
        }
    }

    pub fn buildable(self) -> bool {
        !matches!(self, Terrain::Mountains | Terrain::Water)
    }

    pub fn defense_bonus(self) -> i32 {
        match self {
            Terrain::Forest | Terrain::Hills => 2,
            _ => 0,
        }
    }
}

/// Сети прокладываются по большим клеткам и соединяют соседние клетки с той же сетью.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Infra {
    Road,
    PowerLine,
    WaterPipe,
    OilPipe,
}

impl Infra {
    pub const ALL: [Infra; 4] = [Infra::Road, Infra::PowerLine, Infra::WaterPipe, Infra::OilPipe];

    pub fn bit(self) -> u8 {
        match self {
            Infra::Road => 1,
            Infra::PowerLine => 2,
            Infra::WaterPipe => 4,
            Infra::OilPipe => 8,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Infra::Road => "Дорога",
            Infra::PowerLine => "ЛЭП",
            Infra::WaterPipe => "Водопровод",
            Infra::OilPipe => "Нефтепровод",
        }
    }

    pub fn cost(self) -> i64 {
        match self {
            Infra::Road => 5,
            Infra::PowerLine => 8,
            Infra::WaterPipe => 8,
            Infra::OilPipe => 10,
        }
    }

    pub fn tech(self) -> Tech {
        match self {
            Infra::Road | Infra::PowerLine => Tech::Electrification,
            Infra::WaterPipe => Tech::WaterSupply,
            Infra::OilPipe => Tech::OilDrilling,
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            Infra::Road => "Здания работают, только если их клетка связана дорогой с мэрией. По дорогам войска ходят вдвое быстрее.",
            Infra::PowerLine => "Объединяет клетки в энергосеть: электростанции питают потребителей в той же сети.",
            Infra::WaterPipe => "Объединяет клетки в водосеть: насосы снабжают жильё и НПЗ.",
            Infra::OilPipe => "Доставляет сырую нефть от вышек к НПЗ.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum BuildingKind {
    CityHall,
    Housing,
    Office,
    PowerPlant,
    SolarPlant,
    WaterPump,
    OilWell,
    Refinery,
    MilitaryBase,
    /// Дочерний город (основывается колонистами).
    Town,
    SupplyDepot,
    ResearchLab,
    NuclearPlant,
    MissileSilo,
    HydroPlant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Requirement {
    None,
    NearWater,
    OnOil,
}

#[derive(Debug)]
pub struct BuildingDef {
    pub name: &'static str,
    pub desc: &'static str,
    pub cost: i64,
    pub hp: i32,
    pub defense: i32,
    pub power_in: i32,
    pub power_out: i32,
    pub water_in: i32,
    pub water_out: i32,
    pub crude_in: i32,
    pub crude_out: i32,
    /// Топливо со склада игрока за ход.
    pub fuel_in: i64,
    /// Топливо на склад игрока за ход.
    pub fuel_out: i64,
    /// Деньги за ход, когда здание работает.
    pub money: i64,
    /// Деньги, когда здание подключено дорогой, но не снабжено.
    pub money_idle: i64,
    pub req: Requirement,
    /// Порядок снабжения: меньше — раньше получает ресурсы.
    pub priority: u8,
    /// Очки науки за ход, когда здание работает.
    pub science: i64,
    /// Нужная технология.
    pub tech: Option<Tech>,
    /// Сколько жителей должно работать в здании.
    pub workers: i64,
    /// Сколько жителей вмещает (жильё и города).
    pub housing: i64,
}

const BASE: BuildingDef = BuildingDef {
    name: "",
    desc: "",
    cost: 0,
    hp: 12,
    defense: 2,
    power_in: 0,
    power_out: 0,
    water_in: 0,
    water_out: 0,
    crude_in: 0,
    crude_out: 0,
    fuel_in: 0,
    fuel_out: 0,
    money: 0,
    money_idle: 0,
    req: Requirement::None,
    priority: 5,
    science: 0,
    tech: Some(Tech::Electrification),
    workers: 0,
    housing: 0,
};

const CITY_HALL: BuildingDef = BuildingDef {
    name: "Мэрия",
    desc: "Центр управления. Занимает всю клетку, даёт территорию, доход и немного энергии. Потеря мэрии — поражение.",
    hp: 60,
    defense: 6,
    power_out: 4,
    money: 15,
    science: 2,
    priority: 0,
    tech: None,
    housing: 6,
    ..BASE
};
const TOWN: BuildingDef = BuildingDef {
    name: "Город",
    desc: "Дочерний город: своя территория, доход и немного энергии. Дороги можно вести к нему, как к мэрии. Потеря города — не поражение.",
    hp: 35,
    defense: 4,
    power_out: 2,
    money: 6,
    science: 1,
    priority: 0,
    tech: None,
    housing: 4,
    ..BASE
};
const SUPPLY_DEPOT: BuildingDef = BuildingDef {
    name: "Опорный пункт",
    desc: "Юниты рядом с ним (и с военной базой) восстанавливают здоровье — только если к пункту подведена дорога. Можно ставить и на ничейной земле у своей дороги.",
    cost: 45,
    hp: 15,
    defense: 3,
    priority: 4,
    workers: 1,
    ..BASE
};
const RESEARCH_LAB: BuildingDef = BuildingDef {
    name: "НИИ",
    desc: "Научно-исследовательский институт: очки исследований. Нужна энергия.",
    cost: 60,
    power_in: 2,
    science: 4,
    priority: 5,
    workers: 2,
    ..BASE
};
const NUCLEAR_PLANT: BuildingDef = BuildingDef {
    name: "АЭС",
    desc: "Атомная электростанция: очень много энергии без топлива, нужна вода.",
    cost: 200,
    hp: 25,
    water_in: 2,
    power_out: 25,
    priority: 3,
    tech: Some(Tech::NuclearPower),
    workers: 3,
    ..BASE
};
const HYDRO_PLANT: BuildingDef = BuildingDef {
    name: "ГЭС",
    desc: "Гидроэлектростанция: энергия без топлива. Строится у водоёма.",
    cost: 75,
    hp: 18,
    power_out: 6,
    req: Requirement::NearWater,
    priority: 1,
    workers: 1,
    ..BASE
};
const MISSILE_SILO: BuildingDef = BuildingDef {
    name: "Ракетная шахта",
    desc: "Хранит и запускает ядерные ракеты (дальность 14 клеток). Нужна энергия.",
    cost: 220,
    hp: 25,
    defense: 5,
    power_in: 3,
    priority: 4,
    tech: Some(Tech::NuclearWeapons),
    workers: 2,
    ..BASE
};
const HOUSING: BuildingDef = BuildingDef {
    name: "Жилой дом",
    desc: "Дом на 5 жителей (с энергией и водой; без них — на 2). Жители платят налоги и работают в зданиях.",
    cost: 40,
    power_in: 1,
    water_in: 1,
    money: 2,
    money_idle: 1,
    priority: 7,
    housing: 5,
    ..BASE
};
const OFFICE: BuildingDef = BuildingDef {
    name: "Бизнес-центр",
    desc: "Крупный доход, но много электричества.",
    cost: 70,
    power_in: 3,
    money: 11,
    priority: 6,
    tech: Some(Tech::Services),
    workers: 3,
    ..BASE
};
const POWER_PLANT: BuildingDef = BuildingDef {
    name: "ТЭС",
    desc: "Тепловая электростанция: сжигает топливо со склада и даёт много энергии.",
    cost: 90,
    hp: 16,
    fuel_in: 1,
    power_out: 12,
    priority: 3,
    workers: 2,
    ..BASE
};
const SOLAR: BuildingDef = BuildingDef {
    name: "Солнечная станция",
    desc: "Немного энергии без топлива.",
    cost: 55,
    power_out: 3,
    priority: 1,
    tech: Some(Tech::Photovoltaics),
    ..BASE
};
const WATER_PUMP: BuildingDef = BuildingDef {
    name: "Гидронасос",
    desc: "Качает воду. Строится рядом с водоёмом, нужна энергия.",
    cost: 50,
    power_in: 2,
    water_out: 8,
    req: Requirement::NearWater,
    priority: 2,
    tech: Some(Tech::WaterSupply),
    workers: 1,
    ..BASE
};
const OIL_WELL: BuildingDef = BuildingDef {
    name: "Нефтевышка",
    desc: "Добывает сырую нефть. Только на клетке с месторождением, нужна энергия.",
    cost: 70,
    power_in: 2,
    crude_out: 4,
    req: Requirement::OnOil,
    priority: 2,
    tech: Some(Tech::OilDrilling),
    workers: 1,
    ..BASE
};
const REFINERY: BuildingDef = BuildingDef {
    name: "НПЗ",
    desc: "Перерабатывает нефть в топливо (на склад). Нужны нефть по нефтепроводу, вода и энергия.",
    cost: 110,
    hp: 18,
    power_in: 3,
    water_in: 2,
    crude_in: 4,
    fuel_out: 4,
    priority: 3,
    tech: Some(Tech::Refining),
    workers: 3,
    ..BASE
};
const MILITARY_BASE: BuildingDef = BuildingDef {
    name: "Военная база",
    desc: "Позволяет покупать технику рядом с собой. Нужна энергия.",
    cost: 80,
    hp: 20,
    defense: 4,
    power_in: 2,
    priority: 4,
    tech: Some(Tech::MilitaryScience),
    workers: 2,
    ..BASE
};

impl BuildingKind {
    /// Что продаётся в магазине.
    pub const SHOP: [BuildingKind; 13] = [
        BuildingKind::Housing,
        BuildingKind::ResearchLab,
        BuildingKind::SupplyDepot,
        BuildingKind::HydroPlant,
        BuildingKind::Office,
        BuildingKind::SolarPlant,
        BuildingKind::PowerPlant,
        BuildingKind::WaterPump,
        BuildingKind::OilWell,
        BuildingKind::Refinery,
        BuildingKind::MilitaryBase,
        BuildingKind::NuclearPlant,
        BuildingKind::MissileSilo,
    ];

    pub fn def(self) -> &'static BuildingDef {
        match self {
            BuildingKind::CityHall => &CITY_HALL,
            BuildingKind::Housing => &HOUSING,
            BuildingKind::Office => &OFFICE,
            BuildingKind::PowerPlant => &POWER_PLANT,
            BuildingKind::SolarPlant => &SOLAR,
            BuildingKind::WaterPump => &WATER_PUMP,
            BuildingKind::OilWell => &OIL_WELL,
            BuildingKind::Refinery => &REFINERY,
            BuildingKind::MilitaryBase => &MILITARY_BASE,
            BuildingKind::Town => &TOWN,
            BuildingKind::SupplyDepot => &SUPPLY_DEPOT,
            BuildingKind::ResearchLab => &RESEARCH_LAB,
            BuildingKind::NuclearPlant => &NUCLEAR_PLANT,
            BuildingKind::MissileSilo => &MISSILE_SILO,
            BuildingKind::HydroPlant => &HYDRO_PLANT,
        }
    }

    /// Центр города (столица или дочерний): занимает всю клетку.
    pub fn is_city(self) -> bool {
        matches!(self, BuildingKind::CityHall | BuildingKind::Town)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UnitKind {
    Infantry,
    Apc,
    Tank,
    Artillery,
    Settlers,
}

#[derive(Debug)]
pub struct UnitDef {
    pub name: &'static str,
    pub desc: &'static str,
    pub cost: i64,
    pub hp: i32,
    pub atk: i32,
    pub def: i32,
    pub range: i32,
    /// Очки движения в полу-шагах (равнина = 2, дорога = 1).
    pub moves: i32,
    /// Каждый переход между клетками тратит 1 топливо со склада.
    pub uses_fuel: bool,
    pub upkeep: i64,
    /// Покупается только у военной базы (иначе — и у мэрии).
    pub needs_base: bool,
    /// Сколько жителей уходит в войска при покупке.
    pub recruits: i64,
    /// Радиус обзора (туман войны).
    pub sight: i32,
    pub tech: Option<Tech>,
}

const INFANTRY: UnitDef = UnitDef {
    name: "Пехота",
    desc: "Дешёвая и универсальная. Покупается у мэрии или базы.",
    cost: 30,
    hp: 10,
    atk: 4,
    def: 3,
    range: 1,
    moves: 4,
    uses_fuel: false,
    upkeep: 1,
    needs_base: false,
    sight: 2,
    tech: None,
    recruits: 1,
};
const APC: UnitDef = UnitDef {
    name: "БТР",
    desc: "Быстрый бронетранспортёр. Тратит топливо.",
    cost: 55,
    hp: 14,
    atk: 5,
    def: 4,
    range: 1,
    moves: 8,
    uses_fuel: true,
    upkeep: 2,
    needs_base: true,
    sight: 3,
    tech: Some(Tech::Motorization),
    recruits: 1,
};
const TANK: UnitDef = UnitDef {
    name: "Танк",
    desc: "Тяжёлая броня и мощный удар. Тратит топливо.",
    cost: 90,
    hp: 20,
    atk: 9,
    def: 7,
    range: 1,
    moves: 6,
    uses_fuel: true,
    upkeep: 3,
    needs_base: true,
    sight: 2,
    tech: Some(Tech::Armor),
    recruits: 1,
};
const ARTILLERY: UnitDef = UnitDef {
    name: "Артиллерия",
    desc: "Бьёт на 2 клетки без ответного огня. Слабая защита.",
    cost: 75,
    hp: 8,
    atk: 8,
    def: 1,
    range: 2,
    moves: 4,
    uses_fuel: false,
    upkeep: 2,
    needs_base: true,
    sight: 3,
    tech: Some(Tech::MilitaryScience),
    recruits: 1,
};

const SETTLERS: UnitDef = UnitDef {
    name: "Колонисты",
    desc: "Основывают новый город на свободной земле (не ближе 4 клеток к другим городам). Не воюют.",
    cost: 80,
    hp: 6,
    atk: 0,
    def: 1,
    range: 0,
    moves: 4,
    uses_fuel: false,
    upkeep: 1,
    needs_base: false,
    sight: 2,
    tech: Some(Tech::Urbanization),
    recruits: 2,
};

impl UnitKind {
    pub const SHOP: [UnitKind; 5] = [UnitKind::Infantry, UnitKind::Apc, UnitKind::Tank, UnitKind::Artillery, UnitKind::Settlers];

    pub fn def(self) -> &'static UnitDef {
        match self {
            UnitKind::Infantry => &INFANTRY,
            UnitKind::Apc => &APC,
            UnitKind::Tank => &TANK,
            UnitKind::Artillery => &ARTILLERY,
            UnitKind::Settlers => &SETTLERS,
        }
    }
}
