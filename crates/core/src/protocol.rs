//! Сетевой протокол: JSON по строкам поверх TCP.
//! Сервер авторитетный: проверяет команды и рассылает снимок состояния.

use crate::command::{Command, GameEvent};
use crate::state::GameState;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 2;
pub const DEFAULT_PORT: u16 = 7777;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ClientMsg {
    Hello { name: String, protocol: u32 },
    /// Хост (первый подключившийся) начинает игру с теми, кто уже в лобби.
    Start,
    Command(Command),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ServerMsg {
    /// Лобби: кто подключён, сколько будет компьютеров, мест для людей, вы ли хост.
    Lobby { players: Vec<String>, ai: usize, max: usize, host: bool },
    Welcome { you: u8 },
    Snapshot(Box<GameState>),
    Events(Vec<GameEvent>),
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
