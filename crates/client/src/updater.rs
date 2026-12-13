//! Автообновление через GitHub Releases (Linux и Windows).
//!
//! В фоне запрашивает последний релиз; если версия новее — скачивает бинарник
//! для своей ОС, проверяет его и подменяет текущий исполняемый файл.
//! Linux: атомарный rename поверх. Windows: работающий .exe переименовывается
//! в .old (так можно), новый кладётся на его место. Сеть — через системный
//! `curl` (есть в Linux и в Windows 10+), чтобы не тащить TLS в игру.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

pub const REPO: &str = "BooperFlow/BuildAStrat";
#[cfg(windows)]
pub const ASSET: &str = "buildastrat-windows-x86_64.exe";
#[cfg(target_os = "android")]
pub const ASSET: &str = "buildastrat-android.apk";
#[cfg(not(any(windows, target_os = "android")))]
pub const ASSET: &str = "buildastrat-linux-x86_64";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, PartialEq)]
pub enum UpdateStatus {
    Disabled,
    Checking,
    UpToDate,
    Downloading(String),
    Ready(String),
    Failed(String),
}

impl UpdateStatus {
    pub fn describe(&self) -> String {
        match self {
            UpdateStatus::Disabled => "Автообновление выключено".into(),
            UpdateStatus::Checking => "Проверка обновлений…".into(),
            UpdateStatus::UpToDate => "Установлена последняя версия".into(),
            UpdateStatus::Downloading(v) => format!("Загрузка {v}…"),
            UpdateStatus::Ready(v) if cfg!(target_os = "android") => format!("Версия {v} загружена — нажмите «Установить»"),
            UpdateStatus::Ready(v) => format!("Версия {v} загружена — перезапустите игру"),
            UpdateStatus::Failed(e) => format!("Ошибка обновления: {e}"),
        }
    }
}

pub struct Updater {
    status: Arc<Mutex<UpdateStatus>>,
    exe: Option<PathBuf>,
    /// Android: ссылка на APK новой версии.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    apk_url: Arc<Mutex<Option<String>>>,
}

fn parse_ver(s: &str) -> Vec<u64> {
    s.trim_start_matches('v').split(['.', '-']).map_while(|p| p.parse().ok()).collect()
}

fn command(prog: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(prog);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    let out = command("curl")
        .args(["-fsSL", "--max-time", "180", "-H", "User-Agent: buildastrat-updater"])
        .args(args)
        .output()
        .map_err(|e| format!("curl недоступен: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn install(tmp: &Path, exe: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(tmp, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    #[cfg(windows)]
    {
        let old = exe.with_extension("old");
        let _ = std::fs::remove_file(&old);
        std::fs::rename(exe, &old).map_err(|e| format!("нет прав на запись: {e}"))?;
        if let Err(e) = std::fs::rename(tmp, exe) {
            let _ = std::fs::rename(&old, exe);
            return Err(e.to_string());
        }
        return Ok(());
    }
    #[allow(unreachable_code)]
    std::fs::rename(tmp, exe).map_err(|e| format!("нет прав на запись: {e}"))
}

/// Android: проверить версию и сразу скачать APK в фоне; установка — по кнопке
/// «Установить» через системное окно подтверждения.
#[cfg(target_os = "android")]
fn run_android(st: &Arc<Mutex<UpdateStatus>>, apk: &Arc<Mutex<Option<String>>>) -> Result<UpdateStatus, String> {
    // для проверки обновления на тестовой сборке адрес и версию можно подменить при компиляции
    let url = option_env!("BUILDASTRAT_UPDATE_API").map(String::from).unwrap_or_else(|| format!("https://api.github.com/repos/{REPO}/releases/latest"));
    let current = option_env!("BUILDASTRAT_FAKE_VERSION").unwrap_or(VERSION);
    let body = crate::android::http_get(&url)?;
    let json: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let tag = json["tag_name"].as_str().ok_or("нет tag_name")?.to_string();
    if parse_ver(&tag) <= parse_ver(current) {
        return Ok(UpdateStatus::UpToDate);
    }
    let asset_url = json["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"] == ASSET))
        .and_then(|x| x["browser_download_url"].as_str())
        .ok_or("в релизе нет APK")?
        .to_string();
    *apk.lock().unwrap() = Some(asset_url.clone());
    crate::android::update_download(&asset_url)?;
    loop {
        let state = crate::android::update_state();
        if state == "ready" {
            return Ok(UpdateStatus::Ready(tag));
        }
        if let Some(e) = state.strip_prefix("fail: ") {
            return Err(e.to_string());
        }
        let pct = (crate::android::update_progress() * 100.0).round();
        *st.lock().unwrap() = UpdateStatus::Downloading(format!("{tag} — {pct}%"));
        thread::sleep(std::time::Duration::from_millis(300));
    }
}

#[allow(dead_code)]
fn run(status: &Arc<Mutex<UpdateStatus>>, exe: PathBuf) -> Result<UpdateStatus, String> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let body = curl(&["-H", "Accept: application/vnd.github+json", &url])?;
    let json: serde_json::Value = serde_json::from_slice(&body).map_err(|e| e.to_string())?;
    let tag = json["tag_name"].as_str().ok_or("нет tag_name")?.to_string();
    if parse_ver(&tag) <= parse_ver(VERSION) {
        return Ok(UpdateStatus::UpToDate);
    }
    let asset_url = json["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"] == ASSET))
        .and_then(|x| x["browser_download_url"].as_str())
        .ok_or("в релизе нет сборки для этой ОС")?
        .to_string();
    *status.lock().unwrap() = UpdateStatus::Downloading(tag.clone());

    let tmp = exe.with_extension("update");
    curl(&["-o", tmp.to_str().ok_or("путь")?, &asset_url])?;
    let data = std::fs::read(&tmp).map_err(|e| e.to_string())?;
    let magic: &[u8] = if cfg!(windows) { b"MZ" } else { b"\x7fELF" };
    if data.len() < 100_000 || !data.starts_with(magic) {
        let _ = std::fs::remove_file(&tmp);
        return Err("скачанный файл повреждён".into());
    }
    install(&tmp, &exe)?;
    Ok(UpdateStatus::Ready(tag))
}

impl Updater {
    pub fn new() -> Self {
        let exe = std::env::current_exe().ok();
        if let Some(e) = &exe {
            let _ = std::fs::remove_file(e.with_extension("old"));
        }
        Updater { status: Arc::new(Mutex::new(UpdateStatus::Disabled)), exe, apk_url: Arc::new(Mutex::new(None)) }
    }

    /// Запустить проверку в фоне (если не идёт другая).
    pub fn check(&self) {
        let Some(exe) = self.exe.clone() else { return };
        {
            let mut s = self.status.lock().unwrap();
            if matches!(*s, UpdateStatus::Checking | UpdateStatus::Downloading(_) | UpdateStatus::Ready(_)) {
                return;
            }
            *s = UpdateStatus::Checking;
        }
        let st = self.status.clone();
        #[cfg(target_os = "android")]
        {
            let apk = self.apk_url.clone();
            let _ = exe;
            thread::spawn(move || {
                let res = run_android(&st, &apk).unwrap_or_else(UpdateStatus::Failed);
                *st.lock().unwrap() = res;
                crate::android::detach_thread();
            });
        }
        #[cfg(not(target_os = "android"))]
        thread::spawn(move || {
            let res = run(&st, exe).unwrap_or_else(UpdateStatus::Failed);
            *st.lock().unwrap() = res;
        });
    }

    pub fn status(&self) -> UpdateStatus {
        self.status.lock().unwrap().clone()
    }

    /// Перезапуск в новую версию с теми же аргументами.
    pub fn restart(&self) -> String {
        #[cfg(target_os = "android")]
        {
            // APK уже скачан: системное окно «Установить обновление?»
            let e = crate::android::update_install();
            return if e.is_empty() { "Подтвердите установку обновления в окне Android".into() } else { e };
        }
        #[allow(unreachable_code)]
        let Some(exe) = &self.exe else { return "неизвестен путь к игре".into() };
        let args: Vec<String> = std::env::args().skip(1).collect();
        #[cfg(all(unix, not(target_os = "android")))]
        {
            use std::os::unix::process::CommandExt;
            let err = Command::new(exe).args(&args).exec();
            format!("Не удалось перезапустить: {err}")
        }
        #[cfg(any(not(unix), target_os = "android"))]
        {
            match Command::new(exe).args(&args).spawn() {
                Ok(_) => std::process::exit(0),
                Err(e) => format!("Не удалось перезапустить: {e}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_ver;
    #[test]
    fn versions() {
        assert!(parse_ver("v0.2.0") > parse_ver("0.1.9"));
        assert!(parse_ver("v0.1.0") <= parse_ver("0.1.0"));
        assert!(parse_ver("v1.0.0") > parse_ver("0.10.3"));
    }
}
