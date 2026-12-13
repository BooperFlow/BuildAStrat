//! Формат сохранений и их совместимость между версиями игры.
//!
//! Как это устроено:
//! * Файл = [`SaveFile`] с номером формата [`SAVE_FORMAT`]. Номер растёт
//!   **только** при изменении, которое меняет устройство мира (переименование,
//!   удаление, смена смысла данных). Добавление новых полей с `#[serde(default)]`
//!   формат не меняет — старые файлы читаются как есть.
//! * Старый файл проходит цепочку [`MIGRATIONS`]: каждая функция переводит
//!   JSON формата N в формат N+1. Так мир из любой прошлой версии доводится
//!   до текущей.
//! * После загрузки [`GameState::normalize`] пересчитывает производные данные
//!   (территории, разведку, связи слотов) и приводит характеристики к текущему
//!   балансу — смена цифр в `defs.rs` старые миры не ломает.
//! * В `crates/core/tests/saves/` лежат эталонные сохранения прошлых версий;
//!   тест загружает каждое и доигрывает несколько ходов. Если изменение ломает
//!   старые миры, CI упадёт до выпуска.
//!
//! Отказ в загрузке — только если файл из более новой версии игры (формат
//! выше [`SAVE_FORMAT`]) или если для коренного изменения миграция невозможна.

use crate::state::GameState;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Текущий формат сохранений.
pub const SAVE_FORMAT: u32 = 4;

#[derive(Clone, Serialize, Deserialize)]
pub struct SaveFile {
    pub format: u32,
    /// Версия игры, записавшей файл (для справки).
    #[serde(default)]
    pub game_version: String,
    #[serde(default)]
    pub saved_at: u64,
    #[serde(default)]
    pub label: String,
    /// Сохранено из сетевой партии.
    #[serde(default)]
    pub network: bool,
    pub state: GameState,
}

#[derive(Debug, Clone, PartialEq)]
pub enum SaveError {
    /// Не JSON или не сохранение BuildAStrat.
    NotASave(String),
    /// Файл из более новой версии игры.
    TooNew { format: u32, game_version: String },
    /// Миграция или чтение мира не удались.
    Incompatible(String),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::NotASave(e) => write!(f, "это не сохранение BuildAStrat ({e})"),
            SaveError::TooNew { game_version, .. } => {
                write!(f, "сохранение из более новой версии игры {game_version} — обновите игру")
            }
            SaveError::Incompatible(e) => write!(f, "мир несовместим с этой версией: {e}"),
        }
    }
}

type Migration = fn(Value) -> Result<Value, String>;

/// `MIGRATIONS[n]` переводит формат n в n+1.
/// При повышении [`SAVE_FORMAT`] сюда добавляется ровно одна функция.
pub const MIGRATIONS: &[Migration] = &[v0_to_v1, v1_to_v2, v2_to_v3, v3_to_v4];

/// Формат 0: «голое» состояние игры без обёртки (`buildastrat-server --load`
/// в ранних версиях и ручные экспорты).
fn v0_to_v1(state: Value) -> Result<Value, String> {
    Ok(serde_json::json!({
        "format": 1,
        "game_version": "",
        "saved_at": 0,
        "label": "",
        "network": false,
        "state": state,
    }))
}

/// Формат 2 (0.6.0): дерево исследований. В старых мирах всё уже было
/// доступно — даём игрокам все технологии, кроме ядерного оружия, чтобы
/// партия продолжилась по прежним правилам.
fn v1_to_v2(mut v: Value) -> Result<Value, String> {
    use crate::tech::Tech;
    let techs: Vec<Value> = Tech::ALL.iter().filter(|t| **t != Tech::NuclearWeapons).map(|t| serde_json::to_value(t).unwrap()).collect();
    let players = v.pointer_mut("/state/players").and_then(Value::as_array_mut).ok_or("нет списка игроков")?;
    for p in players {
        let o = p.as_object_mut().ok_or("игрок — не объект")?;
        o.entry("techs").or_insert_with(|| Value::Array(techs.clone()));
    }
    v["format"] = Value::from(2);
    Ok(v)
}

/// Формат 3 (0.7.0): сырьё и заводы. Старым державам выдаём запас стали
/// и снаряжения, чтобы партия не встала, пока строятся рудники и заводы.
fn v2_to_v3(mut v: Value) -> Result<Value, String> {
    let players = v.pointer_mut("/state/players").and_then(Value::as_array_mut).ok_or("нет списка игроков")?;
    for p in players {
        let o = p.as_object_mut().ok_or("игрок — не объект")?;
        o.entry("stock").or_insert_with(|| serde_json::json!({ "steel": 150, "equipment": 60 }));
    }
    v["format"] = Value::from(3);
    Ok(v)
}

/// Формат 4 (0.10.0): продовольствие и отказ от границ. Державам выдаём
/// запас еды на первые ходы (фермы ещё не построены); владельцы клеток
/// снимаются при загрузке (`normalize`).
fn v3_to_v4(mut v: Value) -> Result<Value, String> {
    let players = v.pointer_mut("/state/players").and_then(Value::as_array_mut).ok_or("нет списка игроков")?;
    for p in players {
        let o = p.as_object_mut().ok_or("игрок — не объект")?;
        let stock = o.entry("stock").or_insert_with(|| serde_json::json!({}));
        if let Some(st) = stock.as_object_mut() {
            st.insert("food".into(), Value::from(60));
        }
    }
    v["format"] = Value::from(4);
    Ok(v)
}

fn detect_format(v: &Value) -> Option<u32> {
    if let Some(f) = v.get("format").and_then(Value::as_u64) {
        return Some(f as u32);
    }
    // голое состояние
    (v.get("map").is_some() && v.get("players").is_some()).then_some(0)
}

/// Прочитать сохранение любой поддерживаемой версии.
pub fn parse_save(json: &str) -> Result<SaveFile, SaveError> {
    let mut v: Value = serde_json::from_str(json).map_err(|e| SaveError::NotASave(e.to_string()))?;
    let fmt = detect_format(&v).ok_or_else(|| SaveError::NotASave("нет номера формата".into()))?;
    if fmt > SAVE_FORMAT {
        let game_version = v.get("game_version").and_then(Value::as_str).unwrap_or("?").to_string();
        return Err(SaveError::TooNew { format: fmt, game_version });
    }
    for step in fmt..SAVE_FORMAT {
        let m = MIGRATIONS.get(step as usize).ok_or_else(|| SaveError::Incompatible(format!("нет миграции {step}→{}", step + 1)))?;
        v = m(v).map_err(SaveError::Incompatible)?;
    }
    let mut f: SaveFile = serde_json::from_value(v).map_err(|e| SaveError::Incompatible(e.to_string()))?;
    f.format = SAVE_FORMAT;
    f.state.normalize();
    Ok(f)
}

impl SaveFile {
    pub fn new(state: GameState, game_version: &str, saved_at: u64, label: String, network: bool) -> Self {
        SaveFile { format: SAVE_FORMAT, game_version: game_version.into(), saved_at, label, network, state }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("serialize save")
    }
}
