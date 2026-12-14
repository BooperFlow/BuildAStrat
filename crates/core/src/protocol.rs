//! Сетевой протокол: JSON-сообщения внутри зашифрованного канала Noise
//! (транспорт — `buildastrat_server::secure`).
//! Сервер авторитетный: проверяет команды и рассылает снимок состояния.

use crate::command::{Command, GameEvent};
use crate::state::GameState;
use serde::{de::DeserializeOwned, Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 13;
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
        /// Зритель: без державы, видит всю карту с задержкой в 2 хода.
        #[serde(default)]
        spectate: bool,
    },
    /// Реальное время: попросить паузу (у каждого — 3 паузы за партию) или продолжить.
    Pause(bool),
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
        /// Настройки партии, выбранные хостом (видны всем в лобби).
        #[serde(default)]
        info: String,
    },
    Welcome { you: u8, token: String },
    Snapshot(Box<GameState>),
    Events(Vec<GameEvent>),
    /// Реальное время: лёгкое обновление — видимые юниты и часы цикла.
    Units { clock: f32, turn: u32, units: Vec<crate::state::Unit> },
    Rejected(String),
    /// Сжатое сообщение (deflate + base64): большие снимки мира.
    Packed(String),
    /// Реальное время: пауза в сетевой игре.
    Paused { by: String, on: bool },
}

/// Сжать сообщение сервера (снимки мира в десятки раз меньше).
pub fn pack(msg: &ServerMsg) -> ServerMsg {
    let json = serde_json::to_vec(msg).expect("serialize");
    if json.len() < 2048 {
        return msg.clone();
    }
    ServerMsg::Packed(b64_encode(&miniz_oxide::deflate::compress_to_vec(&json, 6)))
}

/// Распаковать сообщение сервера.
pub fn unpack(data: &str) -> Result<ServerMsg, String> {
    let raw = b64_decode(data).ok_or("повреждённые данные")?;
    let json = miniz_oxide::inflate::decompress_to_vec_with_limit(&raw, 256 << 20).map_err(|_| "не удалось распаковать".to_string())?;
    serde_json::from_slice(&json).map_err(|e| e.to_string())
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                out.push(B64[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| B64.iter().position(|x| *x == c).map(|v| v as u32);
    let bytes: Vec<u8> = s.bytes().filter(|b| *b != b'=').collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for c in bytes.chunks(4) {
        let mut n = 0u32;
        for (k, b) in c.iter().enumerate() {
            n |= val(*b)? << (18 - 6 * k);
        }
        for k in 0..c.len().saturating_sub(1) {
            out.push((n >> (16 - 8 * k)) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_snapshot_roundtrip_is_much_smaller() {
        let st = crate::state::GameState::new(&crate::state::GameConfig::default());
        let msg = ServerMsg::Snapshot(Box::new(st));
        let raw = serde_json::to_string(&msg).unwrap().len();
        let ServerMsg::Packed(p) = pack(&msg) else { panic!("должен сжаться") };
        assert!(p.len() * 4 < raw, "{} vs {raw}", p.len());
        assert!(matches!(unpack(&p).unwrap(), ServerMsg::Snapshot(_)));
        for n in 0..5 {
            let v: Vec<u8> = (0..n).collect();
            assert_eq!(b64_decode(&b64_encode(&v)).unwrap(), v);
        }
    }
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
