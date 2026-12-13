//! Автообновление через GitHub Releases.
//!
//! В фоне запрашивает последний релиз, и если его версия новее текущей —
//! скачивает бинарник `buildastrat-linux-x86_64`, проверяет его и атомарно
//! подменяет текущий исполняемый файл. После этого UI предлагает перезапуск.
//! Сеть — через системный `curl`, чтобы не тащить TLS-стек в игру.

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

pub const REPO: &str = "BooperFlow/BuildAStrat";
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

pub struct Updater {
    status: Arc<Mutex<UpdateStatus>>,
    exe: Option<PathBuf>,
}

fn parse_ver(s: &str) -> Vec<u64> {
    s.trim_start_matches('v').split(['.', '-']).map_while(|p| p.parse().ok()).collect()
}

fn curl(args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new("curl")
        .args(["-fsSL", "--max-time", "120", "-H", "User-Agent: buildastrat-updater"])
        .args(args)
        .output()
        .map_err(|e| format!("curl недоступен: {e}"))?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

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
        .ok_or("в релизе нет бинарника для Linux")?
        .to_string();
    *status.lock().unwrap() = UpdateStatus::Downloading(tag.clone());

    let tmp = exe.with_extension("update");
    curl(&["-o", tmp.to_str().ok_or("путь")?, &asset_url])?;
    let data = std::fs::read(&tmp).map_err(|e| e.to_string())?;
    if data.len() < 100_000 || !data.starts_with(b"\x7fELF") {
        let _ = std::fs::remove_file(&tmp);
        return Err("скачанный файл повреждён".into());
    }
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    // rename атомарен; запущенный процесс продолжает работать со старым inode.
    std::fs::rename(&tmp, &exe).map_err(|e| format!("нет прав на запись: {e}"))?;
    Ok(UpdateStatus::Ready(tag))
}

impl Updater {
    pub fn start(enabled: bool) -> Self {
        let exe = std::env::current_exe().ok();
        let initial = if enabled && exe.is_some() { UpdateStatus::Checking } else { UpdateStatus::Disabled };
        let status = Arc::new(Mutex::new(initial.clone()));
        if initial == UpdateStatus::Checking {
            let (st, path) = (status.clone(), exe.clone().unwrap());
            thread::spawn(move || {
                let res = run(&st, path).unwrap_or_else(UpdateStatus::Failed);
                *st.lock().unwrap() = res;
            });
        }
        Updater { status, exe }
    }

    pub fn status(&self) -> UpdateStatus {
        self.status.lock().unwrap().clone()
    }

    /// Перезапуск в новую версию с теми же аргументами.
    pub fn restart(&self) -> String {
        use std::os::unix::process::CommandExt;
        let Some(exe) = &self.exe else { return "неизвестен путь к игре".into() };
        let err = Command::new(exe).args(std::env::args().skip(1)).exec();
        format!("Не удалось перезапустить: {err}")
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
