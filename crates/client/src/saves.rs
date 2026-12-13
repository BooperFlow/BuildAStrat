//! Сохранения: JSON-файлы в папке настроек (`saves/`).
//! Сохранение — это полное `GameState`, так что загрузить его можно и локально,
//! и как сервер для продолжения сетевой партии.

use crate::settings::config_dir;
use buildastrat_core::GameState;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const FORMAT: u32 = 1;
pub const AUTOSAVE: &str = "autosave";

#[derive(Serialize, Deserialize)]
pub struct SaveFile {
    pub format: u32,
    pub game_version: String,
    pub saved_at: u64,
    pub label: String,
    /// Сохранено из сетевой партии.
    pub network: bool,
    pub state: GameState,
}

pub struct SaveInfo {
    pub path: PathBuf,
    pub label: String,
    pub saved_at: u64,
    pub players: Vec<(String, bool, [u8; 3])>,
    pub network: bool,
    pub finished: bool,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn saves_dir() -> Option<PathBuf> {
    config_dir().map(|d| d.join("saves"))
}

/// Записать сохранение. `slot` — имя файла (например, «autosave»), иначе новое.
pub fn save(state: &GameState, network: bool, slot: Option<&str>) -> Result<PathBuf, String> {
    let dir = saves_dir().ok_or("нет папки для сохранений")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ts = now();
    let name = slot.map(|s| s.to_string()).unwrap_or_else(|| format!("save-{ts}"));
    let names: Vec<&str> = state.players.iter().map(|p| p.name.as_str()).collect();
    let label = format!("{}Ход {} — {}", if slot == Some(AUTOSAVE) { "Автосохранение: " } else { "" }, state.turn, names.join(", "));
    let file = SaveFile { format: FORMAT, game_version: crate::updater::VERSION.into(), saved_at: ts, label, network, state: state.clone() };
    let json = serde_json::to_string(&file).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{name}.json"));
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn load(path: &PathBuf) -> Result<SaveFile, String> {
    let s = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let f: SaveFile = serde_json::from_str(&s).map_err(|e| format!("файл повреждён или от другой версии: {e}"))?;
    Ok(f)
}

pub fn delete(path: &PathBuf) -> Result<(), String> {
    std::fs::remove_file(path).map_err(|e| e.to_string())
}

/// Все сохранения, новые сверху.
pub fn list() -> Vec<SaveInfo> {
    let Some(dir) = saves_dir() else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut out: Vec<SaveInfo> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .filter_map(|path| {
            let f = load(&path).ok()?;
            Some(SaveInfo {
                label: f.label,
                saved_at: f.saved_at,
                players: f.state.players.iter().map(|p| (p.name.clone(), p.ai, p.color)).collect(),
                network: f.network,
                finished: f.state.winner.is_some(),
                path,
            })
        })
        .collect();
    out.sort_by(|a, b| b.saved_at.cmp(&a.saved_at));
    out
}

/// «5 мин назад» — без часовых поясов.
pub fn ago(ts: u64) -> String {
    let d = now().saturating_sub(ts);
    match d {
        0..=59 => "только что".into(),
        60..=3599 => format!("{} мин назад", d / 60),
        3600..=86_399 => format!("{} ч назад", d / 3600),
        _ => format!("{} дн назад", d / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use buildastrat_core::{Command, GameConfig};

    #[test]
    fn save_list_load_delete() {
        let dir = std::env::temp_dir().join(format!("bas-test-{}", std::process::id()));
        std::env::set_var("XDG_CONFIG_HOME", &dir);
        let mut st = GameState::new(&GameConfig::default());
        st.apply(0, &Command::EndTurn).unwrap();
        st.run_ai();
        let p = save(&st, false, Some(AUTOSAVE)).unwrap();
        save(&st, true, None).unwrap();
        let l = list();
        assert_eq!(l.len(), 2);
        let f = load(&p).unwrap();
        assert_eq!(f.state.turn, st.turn);
        assert_eq!(f.state.units.len(), st.units.len());
        assert_eq!(f.state.explored, st.explored);
        delete(&p).unwrap();
        assert_eq!(list().len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }
}
