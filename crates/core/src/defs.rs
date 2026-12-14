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
    /// Мелководье: моря у берега, озёра.
    Water,
    /// Глубокий океан — только для крупных кораблей.
    Ocean,
}

impl Terrain {
    pub fn is_water(self) -> bool {
        matches!(self, Terrain::Water | Terrain::Ocean)
    }

    pub fn name(self) -> &'static str {
        match self {
            Terrain::Plains => "Равнина",
            Terrain::Forest => "Лес",
            Terrain::Hills => "Холмы",
            Terrain::Desert => "Пустыня",
            Terrain::Mountains => "Горы",
            Terrain::Water => "Мелководье",
            Terrain::Ocean => "Океан",
        }
    }

    /// Стоимость входа в полу-очках движения; `None` — непроходимо.
    pub fn move_cost(self) -> Option<i32> {
        match self {
            Terrain::Plains | Terrain::Desert => Some(2),
            Terrain::Forest | Terrain::Hills => Some(4),
            Terrain::Mountains | Terrain::Water | Terrain::Ocean => None,
        }
    }

    pub fn buildable(self) -> bool {
        !matches!(self, Terrain::Mountains | Terrain::Water | Terrain::Ocean)
    }

    pub fn defense_bonus(self) -> i32 {
        match self {
            Terrain::Forest | Terrain::Hills => 2,
            _ => 0,
        }
    }
}

/// Полезные ископаемые в клетке (нефть — отдельно, `Tile::oil`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Deposit {
    Iron,
    Coal,
    Uranium,
}

impl Deposit {
    pub fn name(self) -> &'static str {
        match self {
            Deposit::Iron => "Железная руда",
            Deposit::Coal => "Уголь",
            Deposit::Uranium => "Уран",
        }
    }

    /// Запасы залежи (единиц сырья).
    pub fn capacity(self) -> u16 {
        match self {
            Deposit::Iron | Deposit::Coal => 240,
            Deposit::Uranium => 90,
        }
    }

    pub fn material(self) -> Material {
        match self {
            Deposit::Iron => Material::Ore,
            Deposit::Coal => Material::Coal,
            Deposit::Uranium => Material::Uranium,
        }
    }
}

/// Сырьё и продукция на национальном складе (как в Hearts of Iron:
/// из сырья делается сталь, из стали — снаряжение и корабли).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Material {
    Ore,
    Coal,
    Uranium,
    Steel,
    Equipment,
    /// Продовольствие: едят жители и войска.
    Food,
}

impl Material {
    pub const ALL: [Material; 6] = [Material::Food, Material::Ore, Material::Coal, Material::Uranium, Material::Steel, Material::Equipment];

    pub fn name(self) -> &'static str {
        match self {
            Material::Ore => "Руда",
            Material::Coal => "Уголь",
            Material::Uranium => "Уран",
            Material::Steel => "Сталь",
            Material::Equipment => "Снаряжение",
            Material::Food => "Продовольствие",
        }
    }

    /// Базовая цена на мировом рынке (за единицу).
    pub fn price(self) -> i64 {
        match self {
            Material::Food => 3,
            Material::Ore => 4,
            Material::Coal => 4,
            Material::Uranium => 25,
            Material::Steel => 9,
            Material::Equipment => 12,
        }
    }
}

/// Склад материалов игрока.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stock {
    pub ore: i64,
    pub coal: i64,
    pub uranium: i64,
    pub steel: i64,
    pub equipment: i64,
    pub food: i64,
}

impl Stock {
    pub fn get(&self, m: Material) -> i64 {
        match m {
            Material::Ore => self.ore,
            Material::Coal => self.coal,
            Material::Uranium => self.uranium,
            Material::Steel => self.steel,
            Material::Equipment => self.equipment,
            Material::Food => self.food,
        }
    }

    pub fn add(&mut self, m: Material, v: i64) {
        let f = match m {
            Material::Ore => &mut self.ore,
            Material::Coal => &mut self.coal,
            Material::Uranium => &mut self.uranium,
            Material::Steel => &mut self.steel,
            Material::Equipment => &mut self.equipment,
            Material::Food => &mut self.food,
        };
        *f = (*f + v).max(0);
    }
}

/// Сети прокладываются по большим клеткам и соединяют соседние клетки с той же сетью.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Infra {
    Road,
    PowerLine,
    WaterPipe,
    OilPipe,
    /// Железная дорога: быстрые поезда с грузом, войска по ней идут вдвое быстрее дороги.
    Rail,
}

impl Infra {
    pub const ALL: [Infra; 5] = [Infra::Road, Infra::Rail, Infra::PowerLine, Infra::WaterPipe, Infra::OilPipe];

    pub fn bit(self) -> u8 {
        match self {
            Infra::Road => 1,
            Infra::PowerLine => 2,
            Infra::WaterPipe => 4,
            Infra::OilPipe => 8,
            Infra::Rail => 16,
        }
    }

    /// Сталь на прокладку одной клетки.
    pub fn steel(self) -> i64 {
        match self {
            Infra::Rail => 2,
            _ => 0,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Infra::Road => "Дорога",
            Infra::PowerLine => "ЛЭП",
            Infra::WaterPipe => "Водопровод",
            Infra::OilPipe => "Нефтепровод",
            Infra::Rail => "Железная дорога",
        }
    }

    pub fn cost(self) -> i64 {
        match self {
            Infra::Road => 5,
            Infra::PowerLine => 8,
            Infra::WaterPipe => 8,
            Infra::OilPipe => 10,
            Infra::Rail => 15,
        }
    }

    pub fn tech(self) -> Tech {
        match self {
            Infra::Road | Infra::PowerLine | Infra::Rail => Tech::Electrification,
            Infra::WaterPipe => Tech::WaterSupply,
            Infra::OilPipe => Tech::OilDrilling,
        }
    }

    pub fn desc(self) -> &'static str {
        match self {
            Infra::Road => "Здания работают, только если их клетка связана дорогой с мэрией. По дорогам войска ходят вдвое быстрее, а грузовики везут товары со складов городов в столицу.",
            Infra::PowerLine => "Объединяет клетки в энергосеть: электростанции питают потребителей в той же сети.",
            Infra::WaterPipe => "Объединяет клетки в водосеть: насосы снабжают жильё и НПЗ.",
            Infra::OilPipe => "Доставляет сырую нефть от вышек к НПЗ.",
            Infra::Rail => "Поезд везёт со складов городов в столицу до 40 единиц груза за раз и быстро; войска по рельсам идут вдвое быстрее, чем по дороге. Стоит сталь.",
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
    Mine,
    SteelMill,
    MilitaryFactory,
    Shipyard,
    Port,
    /// Ферма: продовольствие на плодородной земле.
    Farm,
    /// Рыбный промысел на побережье.
    Fishery,
    /// Угольная ТЭС.
    CoalPlant,
    /// Небоскрёб: много жителей в центре города.
    Skyscraper,
    /// Система противоракетной обороны.
    Abm,
    /// ДОТ: укрепление для войск в клетке.
    Bunker,
    /// Склад: больше места для товаров города.
    Warehouse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Requirement {
    None,
    NearWater,
    OnOil,
    /// На клетке с залежью (рудник).
    OnDeposit,
    /// На побережье: рядом море или океан.
    Coastal,
    /// Плодородная земля: равнина или клетка с рекой.
    Fertile,
    /// Центр города: рядом с городом или мэрией.
    Downtown,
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
    /// Стоимость постройки в стали.
    pub steel: i64,
    /// Переработка материалов за ход: (материал, −расход / +выпуск).
    pub io: &'static [(Material, i64)],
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
    steel: 5,
    io: &[],
};

const CITY_HALL: BuildingDef = BuildingDef {
    name: "Мэрия",
    desc: "Центр управления: доход, немного энергии, продовольствия и стали (кустарное производство — хватит на первый завод). Строить можно в 3 клетках от мэрии. Если мэрию разрушат, столица переедет в другой город, а воля к сопротивлению упадёт (в классических правилах — поражение).",
    hp: 60,
    defense: 6,
    power_out: 4,
    money: 15,
    science: 2,
    priority: 0,
    tech: None,
    housing: 6,
    steel: 0,
    workers: 2,
    io: &[(Material::Food, 6), (Material::Steel, 2)],
    ..BASE
};
const TOWN: BuildingDef = BuildingDef {
    name: "Город",
    desc: "Дочерний город: доход, немного энергии, еды и стали; строить можно в 2 клетках от него. Дороги можно вести к нему, как к мэрии. Потеря города — не поражение.",
    hp: 35,
    defense: 4,
    power_out: 2,
    money: 6,
    science: 1,
    priority: 0,
    tech: None,
    housing: 4,
    steel: 0,
    workers: 1,
    io: &[(Material::Food, 3), (Material::Steel, 1)],
    ..BASE
};
const SUPPLY_DEPOT: BuildingDef = BuildingDef {
    name: "Опорный пункт",
    desc: "Юниты в этой же клетке восстанавливают здоровье — только если к пункту подведена дорога. Можно ставить где угодно на своей дороге, даже далеко от городов.",
    cost: 45,
    hp: 15,
    defense: 3,
    priority: 4,
    workers: 1,
    steel: 5,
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
    steel: 10,
    ..BASE
};
const NUCLEAR_PLANT: BuildingDef = BuildingDef {
    name: "АЭС",
    desc: "Атомная электростанция: очень много энергии; нужны вода и 1 уран за ход.",
    cost: 200,
    hp: 25,
    water_in: 2,
    power_out: 25,
    priority: 3,
    tech: Some(Tech::NuclearPower),
    workers: 3,
    steel: 40,
    io: &[(Material::Uranium, -1)],
    ..BASE
};
const MINE: BuildingDef = BuildingDef {
    name: "Рудник",
    desc: "Добывает то, что лежит в клетке: железную руду, уголь или уран (3 за ход на склад).",
    cost: 50,
    power_in: 1,
    workers: 2,
    req: Requirement::OnDeposit,
    priority: 2,
    steel: 0,
    ..BASE
};
const STEEL_MILL: BuildingDef = BuildingDef {
    name: "Сталелитейный завод",
    desc: "Руда и уголь → сталь. Сталь нужна для зданий и кораблей.",
    cost: 80,
    hp: 18,
    power_in: 3,
    workers: 3,
    priority: 3,
    steel: 10,
    io: &[(Material::Ore, -2), (Material::Coal, -1), (Material::Steel, 3)],
    ..BASE
};
const MILITARY_FACTORY: BuildingDef = BuildingDef {
    name: "Военный завод",
    desc: "Сталь → снаряжение. Снаряжение нужно для сухопутных войск.",
    cost: 90,
    hp: 18,
    power_in: 2,
    workers: 3,
    priority: 4,
    steel: 15,
    io: &[(Material::Steel, -2), (Material::Equipment, 3)],
    ..BASE
};
const SHIPYARD: BuildingDef = BuildingDef {
    name: "Верфь",
    desc: "Строит корабли на соседней воде. Только на побережье.",
    cost: 110,
    hp: 22,
    defense: 3,
    power_in: 2,
    workers: 3,
    req: Requirement::Coastal,
    priority: 4,
    steel: 25,
    tech: Some(Tech::Shipbuilding),
    ..BASE
};
const FARM: BuildingDef = BuildingDef {
    name: "Ферма",
    desc: "Продовольствие для жителей и войск (+6 за ход). Только на плодородной земле: равнина или река.",
    cost: 35,
    hp: 10,
    workers: 2,
    req: Requirement::Fertile,
    priority: 1,
    steel: 2,
    tech: None,
    io: &[(Material::Food, 6)],
    ..BASE
};
const FISHERY: BuildingDef = BuildingDef {
    name: "Рыбный промысел",
    desc: "Продовольствие с моря (+4 за ход). Только на побережье.",
    cost: 40,
    hp: 10,
    workers: 1,
    req: Requirement::Coastal,
    priority: 1,
    steel: 3,
    tech: None,
    io: &[(Material::Food, 4)],
    ..BASE
};
const PORT: BuildingDef = BuildingDef {
    name: "Порт",
    desc: "Торговля и рыболовство (+доход); рядом ремонтируются корабли. Только на побережье.",
    cost: 70,
    hp: 18,
    money: 6,
    workers: 2,
    req: Requirement::Coastal,
    priority: 5,
    steel: 10,
    tech: Some(Tech::Shipbuilding),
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
    steel: 15,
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
    steel: 40,
    ..BASE
};
const HOUSING: BuildingDef = BuildingDef {
    name: "Жилой дом",
    desc: "Дом на 5 жителей (с энергией и водой; без них — на 2). Жители платят налоги и работают в зданиях.",
    cost: 60,
    power_in: 1,
    water_in: 1,
    money: 2,
    money_idle: 1,
    priority: 7,
    housing: 5,
    ..BASE
};
const COAL_PLANT: BuildingDef = BuildingDef {
    name: "Угольная ТЭС",
    desc: "Электростанция на угле из рудников: 10 энергии за 1 уголь в ход. Дымит.",
    cost: 80,
    hp: 16,
    power_out: 10,
    priority: 2,
    workers: 2,
    steel: 12,
    io: &[(Material::Coal, -1)],
    ..BASE
};
const SKYSCRAPER: BuildingDef = BuildingDef {
    name: "Небоскрёб",
    desc: "Высотный дом на 30 жителей в центре города (рядом с мэрией или городом). Без энергии лифты стоят — вмещает лишь пятую часть.",
    cost: 260,
    hp: 30,
    power_in: 5,
    water_in: 3,
    money: 4,
    money_idle: 1,
    priority: 7,
    housing: 30,
    steel: 45,
    req: Requirement::Downtown,
    tech: Some(Tech::HighRise),
    ..BASE
};
const ABM: BuildingDef = BuildingDef {
    name: "ПРО",
    desc: "Противоракетная оборона: перехватывает ядерные ракеты, летящие в радиус 5 клеток (шанс 35%, несколько систем складываются). Неудачи копятся: каждый промах повышает шанс следующего перехвата.",
    cost: 180,
    hp: 20,
    defense: 4,
    power_in: 3,
    priority: 4,
    workers: 2,
    steel: 30,
    tech: Some(Tech::MissileDefense),
    ..BASE
};
const BUNKER: BuildingDef = BuildingDef {
    name: "ДОТ",
    desc: "Долговременная огневая точка: свои войска в этой клетке получают +3 к защите. Можно ставить на своей дороге далеко от городов.",
    cost: 50,
    hp: 30,
    defense: 8,
    priority: 9,
    steel: 15,
    tech: Some(Tech::Fortification),
    ..BASE
};
const WAREHOUSE: BuildingDef = BuildingDef {
    name: "Склад",
    desc: "Хранилище города: +120 места для каждого товара (у столицы — для общего склада державы +200). Без складов излишки пропадают.",
    cost: 40,
    hp: 14,
    priority: 6,
    workers: 1,
    steel: 5,
    tech: None,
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
    steel: 15,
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
    steel: 15,
    ..BASE
};
const SOLAR: BuildingDef = BuildingDef {
    name: "Солнечная станция",
    desc: "Немного энергии без топлива.",
    cost: 55,
    power_out: 3,
    priority: 1,
    tech: Some(Tech::Photovoltaics),
    steel: 10,
    workers: 1,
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
    steel: 8,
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
    steel: 10,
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
    steel: 20,
    ..BASE
};
const MILITARY_BASE: BuildingDef = BuildingDef {
    name: "Военная база",
    desc: "Позволяет покупать технику рядом с собой; юниты в её клетке восстанавливают здоровье. Нужна энергия.",
    cost: 80,
    hp: 20,
    defense: 4,
    power_in: 2,
    priority: 4,
    tech: Some(Tech::MilitaryScience),
    workers: 2,
    steel: 15,
    ..BASE
};

impl BuildingKind {
    /// Что продаётся в магазине.
    pub const SHOP: [BuildingKind; 25] = [
        BuildingKind::Warehouse,
        BuildingKind::Housing,
        BuildingKind::Skyscraper,
        BuildingKind::Farm,
        BuildingKind::Fishery,
        BuildingKind::ResearchLab,
        BuildingKind::SupplyDepot,
        BuildingKind::HydroPlant,
        BuildingKind::Mine,
        BuildingKind::SteelMill,
        BuildingKind::MilitaryFactory,
        BuildingKind::Shipyard,
        BuildingKind::Port,
        BuildingKind::Office,
        BuildingKind::SolarPlant,
        BuildingKind::CoalPlant,
        BuildingKind::PowerPlant,
        BuildingKind::WaterPump,
        BuildingKind::OilWell,
        BuildingKind::Refinery,
        BuildingKind::MilitaryBase,
        BuildingKind::Bunker,
        BuildingKind::NuclearPlant,
        BuildingKind::MissileSilo,
        BuildingKind::Abm,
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
            BuildingKind::Mine => &MINE,
            BuildingKind::SteelMill => &STEEL_MILL,
            BuildingKind::MilitaryFactory => &MILITARY_FACTORY,
            BuildingKind::Shipyard => &SHIPYARD,
            BuildingKind::Port => &PORT,
            BuildingKind::Farm => &FARM,
            BuildingKind::Fishery => &FISHERY,
            BuildingKind::CoalPlant => &COAL_PLANT,
            BuildingKind::Skyscraper => &SKYSCRAPER,
            BuildingKind::Abm => &ABM,
            BuildingKind::Bunker => &BUNKER,
            BuildingKind::Warehouse => &WAREHOUSE,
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
    AntiTank,
    PatrolBoat,
    Transport,
    Destroyer,
    Submarine,
    Cruiser,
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
    /// Корабль (ходит по воде).
    pub naval: bool,
    /// Может выходить в открытый океан.
    pub deep: bool,
    /// Стоимость в снаряжении (сухопутные) и стали (корабли).
    pub equipment: i64,
    pub steel: i64,
    /// Сколько сухопутных юнитов перевозит.
    pub capacity: usize,
    /// Скрытный: враг видит только вплотную.
    pub stealth: bool,
    /// Бронебойность: сила удара по бронированным целям.
    pub pierce: i32,
    /// Бронированная цель (танки, БТР, крупные корабли).
    pub armored: bool,
}

const LAND: UnitDef = UnitDef {
    name: "",
    desc: "",
    cost: 0,
    hp: 10,
    atk: 0,
    def: 0,
    range: 1,
    moves: 4,
    uses_fuel: false,
    upkeep: 1,
    needs_base: false,
    recruits: 1,
    sight: 2,
    tech: None,
    naval: false,
    deep: false,
    equipment: 0,
    steel: 0,
    capacity: 0,
    stealth: false,
    pierce: 0,
    armored: false,
};

const INFANTRY: UnitDef = UnitDef {
    name: "Пехота",
    desc: "Дешёвая и универсальная, сильна в обороне (окопы, лес, город). Танк ей почти не пробить — против брони нужны ПТО, артиллерия или свои танки.",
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
    naval: false,
    deep: false,
    equipment: 2,
    steel: 0,
    capacity: 0,
    stealth: false,
    pierce: 1,
    armored: false,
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
    naval: false,
    deep: false,
    equipment: 4,
    steel: 0,
    capacity: 0,
    stealth: false,
    pierce: 3,
    armored: true,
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
    naval: false,
    deep: false,
    equipment: 8,
    steel: 0,
    capacity: 0,
    stealth: false,
    pierce: 8,
    armored: true,
};
const ARTILLERY: UnitDef = UnitDef {
    name: "Артиллерия",
    desc: "Бьёт на 2 клетки; отвечает огнём на обстрел своих в радиусе (контрбатарейная борьба). Слабая защита.",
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
    naval: false,
    deep: false,
    equipment: 5,
    steel: 0,
    capacity: 0,
    stealth: false,
    pierce: 4,
    armored: false,
};

const SETTLERS: UnitDef = UnitDef {
    name: "Колонисты",
    desc: "Четверо жителей уходят основывать новый город на свободной земле (не ближе 4 клеток к другим городам) и становятся его первыми жителями. Не воюют.",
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
    recruits: 4,
    naval: false,
    deep: false,
    equipment: 1,
    steel: 0,
    capacity: 0,
    stealth: false,
    pierce: 0,
    armored: false,
};

const ANTI_TANK: UnitDef = UnitDef {
    name: "Противотанковая пушка",
    desc: "Дешёвое и смертельно опасное для танков орудие. Против пехоты слабое. Покупается у военной базы.",
    cost: 50,
    hp: 8,
    atk: 2,
    def: 3,
    pierce: 11,
    moves: 4,
    upkeep: 1,
    needs_base: true,
    sight: 2,
    tech: Some(Tech::AntiTank),
    equipment: 4,
    ..LAND
};
const PATROL_BOAT: UnitDef = UnitDef {
    name: "Катер",
    desc: "Быстрый прибрежный катер. Только мелководье.",
    cost: 40,
    hp: 10,
    atk: 4,
    def: 3,
    moves: 8,
    uses_fuel: true,
    recruits: 1,
    tech: Some(Tech::Shipbuilding),
    naval: true,
    steel: 10,
    needs_base: true,
    pierce: 3,
    armored: false,
    ..LAND
};
const TRANSPORT: UnitDef = UnitDef {
    name: "Десантный корабль",
    desc: "Перевозит 2 сухопутных юнита (посадка и высадка — с соседней клетки). Только мелководье.",
    cost: 50,
    hp: 12,
    def: 2,
    range: 0,
    moves: 6,
    uses_fuel: true,
    recruits: 1,
    tech: Some(Tech::Shipbuilding),
    naval: true,
    steel: 15,
    capacity: 2,
    needs_base: true,
    pierce: 0,
    armored: false,
    ..LAND
};
const DESTROYER: UnitDef = UnitDef {
    name: "Эсминец",
    desc: "Основной боевой корабль: бьёт на 2 клетки, ходит по океану.",
    cost: 90,
    hp: 18,
    atk: 7,
    def: 5,
    range: 2,
    moves: 8,
    uses_fuel: true,
    upkeep: 2,
    recruits: 2,
    sight: 3,
    tech: Some(Tech::NavalWarfare),
    naval: true,
    deep: true,
    steel: 25,
    needs_base: true,
    pierce: 7,
    armored: true,
    ..LAND
};
const SUBMARINE: UnitDef = UnitDef {
    name: "Подлодка",
    desc: "Скрытная: враг видит её только вплотную. Сильный удар, слабая защита.",
    cost: 90,
    hp: 12,
    atk: 9,
    def: 3,
    moves: 6,
    uses_fuel: true,
    upkeep: 2,
    recruits: 2,
    tech: Some(Tech::NavalWarfare),
    naval: true,
    deep: true,
    steel: 25,
    stealth: true,
    needs_base: true,
    pierce: 9,
    armored: false,
    ..LAND
};
const CRUISER: UnitDef = UnitDef {
    name: "Крейсер",
    desc: "Тяжёлый корабль: обстрел берега на 3 клетки.",
    cost: 160,
    hp: 30,
    atk: 10,
    def: 8,
    range: 3,
    moves: 6,
    uses_fuel: true,
    upkeep: 3,
    recruits: 3,
    sight: 3,
    tech: Some(Tech::HeavyNavy),
    naval: true,
    deep: true,
    steel: 45,
    needs_base: true,
    pierce: 10,
    armored: true,
    ..LAND
};

impl UnitKind {
    pub const SHOP: [UnitKind; 11] = [
        UnitKind::Infantry,
        UnitKind::AntiTank,
        UnitKind::Apc,
        UnitKind::Tank,
        UnitKind::Artillery,
        UnitKind::Settlers,
        UnitKind::PatrolBoat,
        UnitKind::Transport,
        UnitKind::Destroyer,
        UnitKind::Submarine,
        UnitKind::Cruiser,
    ];

    pub fn def(self) -> &'static UnitDef {
        match self {
            UnitKind::Infantry => &INFANTRY,
            UnitKind::Apc => &APC,
            UnitKind::Tank => &TANK,
            UnitKind::Artillery => &ARTILLERY,
            UnitKind::Settlers => &SETTLERS,
            UnitKind::AntiTank => &ANTI_TANK,
            UnitKind::PatrolBoat => &PATROL_BOAT,
            UnitKind::Transport => &TRANSPORT,
            UnitKind::Destroyer => &DESTROYER,
            UnitKind::Submarine => &SUBMARINE,
            UnitKind::Cruiser => &CRUISER,
        }
    }
}
