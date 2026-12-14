//! Дерево исследований: от электрификации 1900-х до ядерного века.
//! Очки науки дают мэрия, города и НИИ; технология открывает здания и войска.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Tech {
    Electrification,
    WaterSupply,
    OilDrilling,
    MilitaryScience,
    Refining,
    Motorization,
    Urbanization,
    Armor,
    AtomicPhysics,
    Services,
    NuclearWeapons,
    NuclearPower,
    Electronics,
    Photovoltaics,
    Shipbuilding,
    NavalWarfare,
    HeavyNavy,
    Fortification,
    AntiTank,
    HighRise,
    Rocketry,
    MissileDefense,
}

pub struct TechDef {
    pub name: &'static str,
    pub year: u32,
    pub cost: i64,
    pub requires: &'static [Tech],
    pub desc: &'static str,
}

impl Tech {
    pub const ALL: [Tech; 22] = [
        Tech::Electrification,
        Tech::WaterSupply,
        Tech::OilDrilling,
        Tech::MilitaryScience,
        Tech::Refining,
        Tech::Motorization,
        Tech::Urbanization,
        Tech::Armor,
        Tech::AtomicPhysics,
        Tech::Services,
        Tech::NuclearWeapons,
        Tech::NuclearPower,
        Tech::Electronics,
        Tech::Photovoltaics,
        Tech::Shipbuilding,
        Tech::NavalWarfare,
        Tech::HeavyNavy,
        Tech::Fortification,
        Tech::AntiTank,
        Tech::HighRise,
        Tech::Rocketry,
        Tech::MissileDefense,
    ];

    /// Известна с начала игры.
    pub const START: [Tech; 1] = [Tech::Electrification];

    pub fn def(self) -> TechDef {
        let (name, year, requires, desc): (&str, u32, &'static [Tech], &str) = match self {
            Tech::Electrification => ("Электрификация", 1900, &[], "ЛЭП, ТЭС, ГЭС, жильё, НИИ, рудники, сталь, военные заводы, пехота."),
            Tech::WaterSupply => ("Водоснабжение", 1905, &[Tech::Electrification], "Водопровод и гидронасосы."),
            Tech::OilDrilling => ("Нефтедобыча", 1910, &[Tech::Electrification], "Нефтевышки и нефтепроводы."),
            Tech::MilitaryScience => ("Военное дело", 1914, &[Tech::Electrification], "Военные базы и артиллерия."),
            Tech::Refining => ("Нефтепереработка", 1920, &[Tech::OilDrilling, Tech::WaterSupply], "НПЗ: топливо из нефти."),
            Tech::Motorization => ("Моторизация", 1928, &[Tech::Refining, Tech::MilitaryScience], "Бронетранспортёры."),
            Tech::Urbanization => ("Урбанизация", 1935, &[Tech::WaterSupply], "Колонисты: основание новых городов."),
            Tech::Armor => ("Бронетехника", 1940, &[Tech::Motorization], "Танки."),
            Tech::AtomicPhysics => ("Атомная физика", 1945, &[Tech::Refining, Tech::Urbanization], "Путь к атомной энергии и оружию."),
            Tech::Services => ("Сфера услуг", 1950, &[Tech::Urbanization], "Бизнес-центры."),
            Tech::NuclearWeapons => ("Ядерное оружие", 1955, &[Tech::AtomicPhysics, Tech::Rocketry], "Ракетные шахты и ядерные ракеты."),
            Tech::NuclearPower => ("Атомная энергетика", 1956, &[Tech::AtomicPhysics], "АЭС: много энергии без топлива."),
            Tech::Electronics => ("Электроника", 1970, &[Tech::Services, Tech::NuclearPower], "Наука +50%."),
            Tech::Photovoltaics => ("Фотовольтаика", 1985, &[Tech::Electronics], "Солнечные станции."),
            Tech::Shipbuilding => ("Судостроение", 1906, &[Tech::Electrification], "Верфи, порты, катера и десантные корабли."),
            Tech::NavalWarfare => ("Военно-морской флот", 1916, &[Tech::Shipbuilding, Tech::MilitaryScience], "Эсминцы и подводные лодки."),
            Tech::HeavyNavy => ("Тяжёлый флот", 1938, &[Tech::NavalWarfare, Tech::Refining], "Крейсеры."),
            Tech::Fortification => ("Фортификация", 1916, &[Tech::MilitaryScience], "ДОТы: +3 к защите своих войск в клетке."),
            Tech::AntiTank => ("Противотанковая оборона", 1936, &[Tech::Motorization], "Противотанковые пушки."),
            Tech::HighRise => ("Высотное строительство", 1930, &[Tech::Electrification, Tech::WaterSupply], "Небоскрёбы в центре городов."),
            Tech::Rocketry => ("Ракетная техника", 1944, &[Tech::Motorization], "Путь к ракетам дальнего действия и ПРО."),
            Tech::MissileDefense => ("Противоракетная оборона", 1962, &[Tech::Rocketry, Tech::Electrification], "Системы ПРО перехватывают ядерные ракеты."),
        };
        TechDef { name, year, cost: 20 + (year as i64 - 1900) * 8 / 5, requires, desc }
    }
}
