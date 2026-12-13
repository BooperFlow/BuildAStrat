//! Команды игрока и игровые события. Это единственный способ изменить состояние,
//! поэтому для мультиплеера достаточно пересылать `Command` и применять их на сервере.

use crate::defs::{BuildingKind, Infra, UnitKind};
use crate::hex::Hex;
use crate::state::GameState;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Command {
    PlaceBuilding { kind: BuildingKind, hex: Hex, slot: u8 },
    PlaceInfra { kind: Infra, hex: Hex },
    /// Снести все сети в клетке.
    ClearInfra { hex: Hex },
    Demolish { hex: Hex, slot: u8 },
    BuyUnit { kind: UnitKind, hex: Hex, slot: u8 },
    MoveUnit { unit: u32, hex: Hex, slot: u8 },
    /// `force` — подтверждённая атака своих (огонь по своим).
    Attack {
        unit: u32,
        hex: Hex,
        slot: u8,
        #[serde(default)]
        force: bool,
    },
    EndTurn,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum GameEvent {
    Built { player: u8, kind: BuildingKind, hex: Hex },
    UnitBought { player: u8, kind: UnitKind, hex: Hex },
    Attack {
        attacker: u8,
        unit: UnitKind,
        target: String,
        damage: i32,
        retaliation: i32,
        hex: Hex,
        #[serde(default)]
        from: Hex,
        #[serde(default)]
        friendly: bool,
    },
    UnitDestroyed { owner: u8, kind: UnitKind, hex: Hex },
    BuildingDestroyed { owner: u8, kind: BuildingKind, hex: Hex },
    PlayerDefeated { player: u8 },
    Victory { player: u8 },
    TurnEnded { player: u8, money: i64, fuel: i64 },
    TurnStarted { player: u8, turn: u32 },
    PlayerLeft { player: u8 },
    PlayerReturned { player: u8 },
}

impl GameEvent {
    /// Текст для ленты уведомлений.
    pub fn describe(&self, st: &GameState) -> String {
        let name = |p: &u8| st.players.get(*p as usize).map(|p| p.name.as_str()).unwrap_or("?");
        let signed = |v: i64| if v >= 0 { format!("+{v}") } else { v.to_string() };
        match self {
            GameEvent::Built { player, kind, .. } => format!("{}: построено «{}»", name(player), kind.def().name),
            GameEvent::UnitBought { player, kind, .. } => format!("{}: куплен юнит «{}»", name(player), kind.def().name),
            GameEvent::Attack { unit, target, damage, retaliation, friendly, .. } => {
                let pre = if *friendly { "Огонь по своим! " } else { "" };
                if *retaliation > 0 {
                    format!("{pre}{} атакует {}: −{} (ответ −{})", unit.def().name, target, damage, retaliation)
                } else {
                    format!("{pre}{} атакует {}: −{}", unit.def().name, target, damage)
                }
            }
            GameEvent::UnitDestroyed { owner, kind, .. } => format!("Уничтожен юнит «{}» ({})", kind.def().name, name(owner)),
            GameEvent::BuildingDestroyed { owner, kind, .. } => format!("Разрушено «{}» ({})", kind.def().name, name(owner)),
            GameEvent::PlayerDefeated { player } => format!("{} потерял мэрию и выбывает!", name(player)),
            GameEvent::Victory { player } => format!("Победа: {}!", name(player)),
            GameEvent::TurnEnded { player, money, fuel } => {
                format!("{}: итог хода {} $, {} топлива", name(player), signed(*money), signed(*fuel))
            }
            GameEvent::TurnStarted { player, turn } => format!("Ход {}: {}", turn, name(player)),
            GameEvent::PlayerLeft { player } => format!("{} отключился — пока им управляет компьютер", name(player)),
            GameEvent::PlayerReturned { player } => format!("{} вернулся в игру", name(player)),
        }
    }
}
