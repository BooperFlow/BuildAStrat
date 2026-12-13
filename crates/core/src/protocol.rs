//! Сетевой протокол: JSON-сообщения внутри зашифрованного канала Noise
//! (транспорт — `buildastrat_server::secure`).
//! Сервер авторитетный: проверяет команды и рассылает снимок состояния.

use crate::command::{Command, GameEvent};
use crate::state::GameState;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 8;
pub const DEFAULT_PORT: u16 = 7777;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ClientMsg {
    /// `token` — выданный сервером ключ для переподключения к своей державе.
    Hello {
        name: String,
        protocol: u32,
        #[serde(default)]
        token: Option<String>,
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
