//! Ядро BuildAStrat: детерминированная пошаговая логика без графики.
//! Используется и клиентом (локальная игра), и сервером (сетевая игра).

pub mod ai;
pub mod balance;
pub mod air;
pub mod army;
pub mod command;
pub mod defs;
pub mod diplomacy;
pub mod economy;
pub mod hex;
pub mod logistics;
pub mod map;
pub mod navy;
pub mod planning;
pub mod population;
pub mod protocol;
pub mod research;
pub mod rng;
pub mod rts;
pub mod rules;
pub mod save;
pub mod state;
pub mod tech;
pub mod terrain;
pub mod war;

pub use command::{Command, GameEvent};
pub use defs::{BuildingKind, Infra, Terrain, UnitKind};
pub use economy::EconomyReport;
pub use hex::Hex;
pub use map::{Map, MapGen, Slot, Tile, WorldType};
pub use state::{AttackPreview, GameMode, Target, Building, GameConfig, GameState, MapSize, Player, PlayerSetup, TradeOffer, Unit, NEED_CONFIRM};
