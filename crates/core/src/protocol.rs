//! Сетевой протокол: JSON-сообщения внутри зашифрованного канала Noise
//! (транспорт — `buildastrat_server::secure`).
//! Сервер авторитетный: проверяет команды и рассылает снимок состояния.

use crate::command::{Command, GameEvent};
use crate::state::GameState;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 9;
pub const DEFAULT_PORT: u16 = 7777;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ClientMsg {
    /// `token` — выданный сервером ключ для переподключения к своей державе.
    Hello {
        name: String,
        protocol: u32,
        #[serde(default)]
        token: Option<String>,
        /// Отпечаток правил (характеристики юнитов, зданий, технологий):
        /// клиенты 2D и будущий 3D обязаны играть по одинаковым цифрам.
        #[serde(default)]
        rules: u64,
    },
    /// Хост (первый подключившийся) начинает игру с теми, кто уже в лобби.
    Start,
    /// Хост меняет число ботов в лобби (до начала новой игры).
    SetBots(usize),
    Command(Command),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ServerMsg {
    /// Лобби: кто подключён, сколько будет компьютеров, мест для людей, вы ли хост.
    /// `seats` — места людей из загруженного сохранения (пусто для новой игры).
    Lobby {
        players: Vec<String>,
        ai: usize,
        max: usize,
        host: bool,
        #[serde(default)]
        seats: Vec<String>,
    },
    Welcome { you: u8, token: String },
    Snapshot(Box<GameState>),
    Events(Vec<GameEvent>),
    /// Реальное время: лёгкое обновление — видимые юниты и часы цикла.
    Units { clock: f32, turn: u32, units: Vec<crate::state::Unit> },
    Rejected(String),
}

pub fn encode<T: Serialize>(msg: &T) -> String {
    let mut s = serde_json::to_string(msg).expect("serialize");
    s.push('\n');
    s
}

pub fn decode<T: DeserializeOwned>(line: &str) -> Result<T, String> {
    serde_json::from_str(line.trim()).map_err(|e| e.to_string())
}

/// Отпечаток правил игры: хэш всех характеристик юнитов, зданий и технологий.
/// Сервер отказывает клиенту с другим отпечатком — разные сборки не разойдутся в расчётах.
pub fn rules_fingerprint() -> u64 {
    use crate::defs::{BuildingKind, UnitKind};
    use crate::tech::Tech;
    let mut text = String::new();
    for k in BuildingKind::SHOP.iter().chain([BuildingKind::CityHall, BuildingKind::Town].iter()) {
        text += &format!("{k:?}{:?}", k.def());
    }
    for k in UnitKind::SHOP {
        text += &format!("{k:?}{:?}", k.def());
    }
    for t in Tech::ALL {
        let d = t.def();
        text += &format!("{t:?}{}{}{:?}", d.year, d.cost, d.requires);
    }
    // FNV-1a: одинаков на всех платформах
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}
