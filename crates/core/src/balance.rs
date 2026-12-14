//! Файл баланса: числа войск и зданий лежат в `crates/core/balance.json`, а не в коде правил.
//! Файл встраивается в игру при сборке; его содержимое входит в отпечаток правил
//! (`protocol::rules_fingerprint`), поэтому игроки с разным балансом не попадут в одну сетевую игру.
//! Поле, которого нет в файле, берётся из кода (`base_def`).

use crate::defs::{BuildingDef, Material, UnitDef};
use serde_json::Value;
use std::sync::OnceLock;

/// Содержимое файла баланса.
pub const BALANCE_JSON: &str = include_str!("../balance.json");

/// Числовые поля зданий, которые можно задать в файле.
pub const BUILDING_FIELDS: [&str; 18] = [
    "cost", "steel", "hp", "defense", "workers", "housing", "money", "money_idle", "science", "power_in", "power_out", "water_in", "water_out", "crude_in", "crude_out", "fuel_in", "fuel_out", "priority",
];

/// Числовые поля войск, которые можно задать в файле.
pub const UNIT_FIELDS: [&str; 13] = ["cost", "equipment", "steel", "upkeep", "recruits", "hp", "atk", "def", "pierce", "range", "moves", "sight", "aa"];

fn data() -> &'static Value {
    static D: OnceLock<Value> = OnceLock::new();
    D.get_or_init(|| serde_json::from_str(BALANCE_JSON).expect("balance.json: ошибка разбора"))
}

fn entry(section: &str, name: &str) -> Option<&'static serde_json::Map<String, Value>> {
    data().get(section)?.get(name)?.as_object()
}

macro_rules! set_fields {
    ($d:expr, $o:expr, $($f:ident),*) => {
        $(
            if let Some(v) = $o.get(stringify!($f)).and_then(|v| v.as_i64()) {
                $d.$f = v as _;
            }
        )*
    };
}

pub(crate) fn apply_building(name: &str, d: &mut BuildingDef) {
    let Some(o) = entry("buildings", name) else { return };
    set_fields!(d, o, cost, steel, hp, defense, workers, housing, money, money_idle, science, power_in, power_out, water_in, water_out, crude_in, crude_out, fuel_in, fuel_out, priority);
    // сырьё: {"Ore": -2, "Coal": -1, "Steel": 2}
    if let Some(io) = o.get("io").and_then(|v| v.as_object()) {
        let list: Vec<(Material, i64)> = io.iter().filter_map(|(k, v)| Some((Material::ALL.into_iter().find(|m| format!("{m:?}") == *k)?, v.as_i64()?))).collect();
        d.io = Box::leak(list.into_boxed_slice());
    }
}

pub(crate) fn apply_unit(name: &str, d: &mut UnitDef) {
    let Some(o) = entry("units", name) else { return };
    set_fields!(d, o, cost, equipment, steel, upkeep, recruits, hp, atk, def, pierce, range, moves, sight, aa);
}

/// Значение из раздела `economy` файла баланса (или значение по умолчанию).
pub fn econ(key: &str, default: i64) -> i64 {
    data().get("economy").and_then(|e| e.get(key)).and_then(|v| v.as_i64()).unwrap_or(default)
}

/// Записи журнала изменений баланса: (версия, текст) — для справочника.
pub fn changelog() -> Vec<(String, String)> {
    data()
        .get("changelog")
        .and_then(|c| c.as_array())
        .map(|a| a.iter().filter_map(|e| Some((e.get("version")?.as_str()?.to_string(), e.get("text")?.as_str()?.to_string()))).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::defs::{BuildingKind, UnitKind};

    #[test]
    fn balance_file_parses_and_names_exist() {
        let d = data();
        let units: Vec<String> = UnitKind::SHOP.iter().map(|k| format!("{k:?}")).collect();
        let buildings: Vec<String> = BuildingKind::SHOP.iter().chain([BuildingKind::CityHall, BuildingKind::Town].iter()).map(|k| format!("{k:?}")).collect();
        for (k, v) in d["units"].as_object().unwrap() {
            assert!(units.contains(k), "неизвестный юнит в balance.json: {k}");
            for f in v.as_object().unwrap().keys() {
                assert!(UNIT_FIELDS.contains(&f.as_str()), "неизвестное поле {k}.{f}");
            }
        }
        for (k, v) in d["buildings"].as_object().unwrap() {
            assert!(buildings.contains(k), "неизвестное здание в balance.json: {k}");
            for f in v.as_object().unwrap().keys() {
                assert!(BUILDING_FIELDS.contains(&f.as_str()) || f == "io", "неизвестное поле {k}.{f}");
            }
        }
    }

    /// Выгрузить текущие числа из кода в balance.json (запускать вручную при добавлении полей).
    #[test]
    #[ignore]
    fn dump_balance() {
        let mut units = serde_json::Map::new();
        for k in UnitKind::SHOP {
            let d = k.base_def();
            let vals: [i64; 13] = [d.cost, d.equipment, d.steel, d.upkeep, d.recruits, d.hp as i64, d.atk as i64, d.def as i64, d.pierce as i64, d.range as i64, d.moves as i64, d.sight as i64, d.aa as i64];
            units.insert(format!("{k:?}"), Value::Object(UNIT_FIELDS.iter().zip(vals).map(|(f, v)| (f.to_string(), Value::from(v))).collect()));
        }
        let mut buildings = serde_json::Map::new();
        for k in BuildingKind::SHOP.iter().chain([BuildingKind::CityHall, BuildingKind::Town].iter()) {
            let d = k.base_def();
            let vals: [i64; 18] = [
                d.cost,
                d.steel,
                d.hp as i64,
                d.defense as i64,
                d.workers,
                d.housing,
                d.money,
                d.money_idle,
                d.science,
                d.power_in as i64,
                d.power_out as i64,
                d.water_in as i64,
                d.water_out as i64,
                d.crude_in as i64,
                d.crude_out as i64,
                d.fuel_in,
                d.fuel_out,
                d.priority as i64,
            ];
            let mut o: serde_json::Map<String, Value> = BUILDING_FIELDS.iter().zip(vals).map(|(f, v)| (f.to_string(), Value::from(v))).collect();
            if !d.io.is_empty() {
                o.insert("io".into(), Value::Object(d.io.iter().map(|(m, v)| (format!("{m:?}"), Value::from(*v))).collect()));
            }
            buildings.insert(format!("{k:?}"), Value::Object(o));
        }
        let mut root = serde_json::Map::new();
        root.insert("_comment".into(), Value::from("Баланс BuildAStrat: числа войск и зданий. Поле, которого нет, берётся из кода."));
        root.insert("changelog".into(), data().get("changelog").cloned().unwrap_or(Value::Array(vec![])));
        root.insert("economy".into(), data().get("economy").cloned().unwrap_or(Value::Object(Default::default())));
        root.insert("units".into(), Value::Object(units));
        root.insert("buildings".into(), Value::Object(buildings));
        let text = serde_json::to_string_pretty(&Value::Object(root)).unwrap();
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/balance.json"), text + "\n").unwrap();
    }
}
