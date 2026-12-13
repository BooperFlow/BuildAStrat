//! Выделенный сервер: `buildastrat-server --port 7777 --players 2 --ai 1 --seed 42 --map medium`
//! Игра начинается, когда подключатся все игроки-люди.

use buildastrat_core::MapSize;
use buildastrat_server::{start, ServerConfig};

fn arg<T: std::str::FromStr>(name: &str, default: T) -> T {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn main() {
    let map = match arg("--map", String::from("medium")).as_str() {
        "small" => MapSize::Small,
        "large" => MapSize::Large,
        _ => MapSize::Medium,
    };
    let cfg = ServerConfig {
        port: arg("--port", buildastrat_core::protocol::DEFAULT_PORT),
        max_humans: arg("--players", 2usize).clamp(1, 4),
        ai: arg("--ai", 0usize).min(3),
        seed: arg("--seed", 2026u64),
        map,
        auto_start: true,
        log: true,
    };
    println!("BuildAStrat сервер v{}: порт {}, людей {}, ИИ {}", env!("CARGO_PKG_VERSION"), cfg.port, cfg.max_humans, cfg.ai);
    match start(cfg) {
        Ok(h) => h.join(),
        Err(e) => eprintln!("Не удалось открыть порт: {e}"),
    }
}
