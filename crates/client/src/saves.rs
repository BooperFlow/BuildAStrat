//! Сохранения: JSON-файлы в папке настроек (`saves/`).
//! Сохранение — это полное `GameState`, так что загрузить его можно и локально,
//! и как сервер для продолжения сетевой партии.

use crate::settings::config_dir;
use buildastrat_core::GameState;
use std::path::PathBuf;

pub use buildastrat_core::save::SaveFile;
use buildastrat_core::save::parse_save;

pub const AUTOSAVE: &str = "autosave";

pub struct SaveInfo {
    pub path: PathBuf,
    pub label: String,
    pub saved_at: u64,
    pub players: Vec<(String, bool, [u8; 3])>,
    pub network: bool,
    pub finished: bool,
    /// Версия игры, записавшей файл.
    pub game_version: String,
    /// Файл не читается этой версией — причина.
    pub error: Option<String>,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Папка сохранений — рядом с игрой (`<папка установки>/saves`), чтобы миры
/// было легко найти и скопировать. Если игра лежит в общей папке программ
/// (`…/bin`), сохранения — в `~/.local/share/buildastrat/saves`.
pub fn saves_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("BUILDASTRAT_SAVES") {
        return Some(PathBuf::from(dir));
    }
    #[cfg(target_os = "android")]
    #[allow(clippy::needless_return)]
    return crate::android::files_dir().map(|d| d.join("saves"));
    #[cfg(not(target_os = "android"))]
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    #[cfg(not(target_os = "android"))]
    if exe_dir.file_name().is_some_and(|n| n == "bin") && !cfg!(windows) {
        let home = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
        return Some(home.join("buildastrat").join("saves"));
    }
    #[cfg(not(target_os = "android"))]
    return Some(exe_dir.join("saves"));
}

/// Старое место сохранений (до 0.6.0) — в папке настроек.
fn legacy_saves_dir() -> Option<PathBuf> {
    config_dir().map(|d| d.join("saves"))
}

/// Скопировать сохранения из старой папки в новую (оригиналы остаются).
pub fn migrate_location() -> usize {
    let (Some(old), Some(new)) = (legacy_saves_dir(), saves_dir()) else { return 0 };
    if old == new || !old.is_dir() {
        return 0;
    }
    let Ok(rd) = std::fs::read_dir(&old) else { return 0 };
    if std::fs::create_dir_all(&new).is_err() {
        return 0;
    }
    let mut n = 0;
    for p in rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")) {
        let target = new.join(p.file_name().unwrap());
        if !target.exists() && std::fs::copy(&p, &target).is_ok() {
            n += 1;
        }
    }
    n
}

/// Открыть папку сохранений в файловом менеджере.
pub fn open_folder() {
    let Some(dir) = saves_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(windows)]
    let prog = Some("explorer");
    #[cfg(target_os = "android")]
    let prog: Option<&str> = None;
    #[cfg(not(any(windows, target_os = "android")))]
    let prog = Some("xdg-open");
    if let Some(prog) = prog {
        let _ = std::process::Command::new(prog).arg(&dir).spawn();
    }
}

/// Автосохранение с ротацией: хранится не больше `keep` последних.
pub fn autosave(state: &GameState, network: bool, keep: usize) -> Result<PathBuf, String> {
    let name = format!("{AUTOSAVE}-{}", now());
    let path = save(state, network, Some(&name))?;
    if let Some(dir) = saves_dir() {
        let mut autos: Vec<(u64, PathBuf)> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "json") && p.file_stem().is_some_and(|s| s.to_string_lossy().starts_with(AUTOSAVE)))
                    .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64), p))
                    .collect()
            })
            .unwrap_or_default();
        autos.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, old) in autos.into_iter().skip(keep.max(1)) {
            let _ = std::fs::remove_file(old);
        }
    }
    Ok(path)
}

/// Записать сохранение. `slot` — имя файла (например, «autosave»), иначе новое.
pub fn save(state: &GameState, network: bool, slot: Option<&str>) -> Result<PathBuf, String> {
    let dir = saves_dir().ok_or("нет папки для сохранений")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ts = now();
    let name = slot.map(|s| s.to_string()).unwrap_or_else(|| format!("save-{ts}"));
    let names: Vec<&str> = state.players.iter().map(|p| p.name.as_str()).collect();
    let auto = slot.is_some_and(|s| s.starts_with(AUTOSAVE));
    let label = format!("{}Ход {} — {}", if auto { "Автосохранение: " } else { "" }, state.turn, names.join(", "));
    let json = SaveFile::new(state.clone(), crate::updater::VERSION, ts, label, network).to_json();
    let path = dir.join(format!("{name}.json"));
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Загрузить сохранение любой совместимой версии (с миграцией и ремонтом мира).
pub fn load(path: &PathBuf) -> Result<SaveFile, String> {
    let s = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    parse_save(&s).map_err(|e| e.to_string())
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
        .map(|path| match load(&path) {
            Ok(f) => SaveInfo {
                label: f.label,
                saved_at: f.saved_at,
                players: f.state.players.iter().map(|p| (p.name.clone(), p.ai, p.color)).collect(),
                network: f.network,
                finished: f.state.winner.is_some(),
                game_version: f.game_version,
                error: None,
                path,
            },
            Err(e) => SaveInfo {
                label: path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(),
                saved_at: std::fs::metadata(&path).ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs()),
                players: Vec::new(),
                network: false,
                finished: true,
                game_version: String::new(),
                error: Some(e),
                path,
            },
        })
        .collect();
    // рабочие — сверху (новые первыми), несовместимые — в конце
    out.sort_by(|a, b| (a.error.is_some(), b.saved_at).cmp(&(b.error.is_some(), a.saved_at)));
    out
}

/// Переписать старые сохранения на диске в формат текущей версии.
/// Оригинал каждого файла сначала копируется в `saves/backup/`. Файлы из более
/// новых версий и нечитаемые файлы не трогаются. Возвращает число обновлённых.
pub fn upgrade_all() -> usize {
    saves_dir().map_or(0, |d| upgrade_all_in(&d))
}

pub fn upgrade_all_in(dir: &std::path::Path) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let mut n = 0;
    for path in rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")) {
        let Ok(raw) = std::fs::read_to_string(&path) else { continue };
        // быстрая проверка: уже текущая версия — пропустить
        let head: Option<(u64, String)> = serde_json::from_str::<serde_json::Value>(&raw)
            .ok()
            .and_then(|v| Some((v.get("format")?.as_u64()?, v.get("game_version").and_then(|g| g.as_str()).unwrap_or("").to_string())));
        if let Some((fmt, ver)) = &head {
            if *fmt == buildastrat_core::save::SAVE_FORMAT as u64 && ver == crate::updater::VERSION {
                continue;
            }
        }
        let Ok(mut f) = parse_save(&raw) else { continue }; // новее или испорчен — не трогаем
        let old_ver = head.map(|h| h.1).filter(|v| !v.is_empty()).unwrap_or_else(|| "old".into());
        let backup_dir = dir.join("backup");
        if std::fs::create_dir_all(&backup_dir).is_err() {
            continue;
        }
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let backup = backup_dir.join(format!("{stem}.v{old_ver}.json"));
        if !backup.exists() && std::fs::write(&backup, &raw).is_err() {
            continue; // без резервной копии не переписываем
        }
        f.game_version = crate::updater::VERSION.into();
        let tmp = path.with_extension("tmp");
        if std::fs::write(&tmp, f.to_json()).is_ok() && std::fs::rename(&tmp, &path).is_ok() {
            n += 1;
        }
    }
    n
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
    fn old_saves_are_upgraded_in_place_with_backup() {
        let dir = std::env::temp_dir().join(format!("bas-upg-{}", std::process::id()));
        let saves = dir.join("buildastrat/saves");
        std::fs::create_dir_all(&saves).unwrap();
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/saves");
        std::fs::copy(fixtures.join("v1_game-0.3.0_turn2.json"), saves.join("old.json")).unwrap();
        std::fs::copy(fixtures.join("v0_bare-state_pre-0.3.json"), saves.join("bare.json")).unwrap();
        std::fs::write(saves.join("future.json"), r#"{"format": 99, "game_version": "9.9.9", "state": {}}"#).unwrap();
        std::fs::write(saves.join("broken.json"), "мусор").unwrap();
        upgrade_all_in(&saves);
        for name in ["old.json", "bare.json"] {
            let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(saves.join(name)).unwrap()).unwrap();
            assert_eq!(v["game_version"], crate::updater::VERSION, "{name}");
            assert_eq!(v["format"], buildastrat_core::save::SAVE_FORMAT);
        }
        assert!(saves.join("backup/old.v0.3.0.json").exists());
        assert!(saves.join("backup/bare.vold.json").exists());
        assert!(std::fs::read_to_string(saves.join("future.json")).unwrap().contains("9.9.9"));
        assert_eq!(std::fs::read_to_string(saves.join("broken.json")).unwrap(), "мусор");
        // повторный запуск ничего не трогает
        assert_eq!(upgrade_all_in(&saves), 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn save_list_load_delete() {
        let dir = std::env::temp_dir().join(format!("bas-test-{}", std::process::id()));
        std::env::set_var("BUILDASTRAT_SAVES", dir.join("saves"));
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
