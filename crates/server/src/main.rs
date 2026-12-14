//! Выделенный сервер: `buildastrat-server --port 7777 --players 2 --ai 1 --seed 42 --map medium [--no-fog] [--load save.json] [--password пароль] [--save файл] [--realtime] [--classic] [--end-year 2000|0] [--economic]`
//! `--classic` — классическая победа (потеря мэрии — поражение); по умолчанию реалистичные правила:
//! капитуляция, перенос столицы, объявление войны, мир, конец партии в `--end-year` (0 — без даты).
//! `--turn-secs N` — таймер хода; `--teams` — по двое в союзе; `--no-hotjoin` — не пускать новых игроков на места компьютеров.
//! Сервер отвечает на поиск в локальной сети (UDP, порт игры + 1).
//! Партия сохраняется в начале каждого хода (по умолчанию buildastrat-server-autosave.json) —
//! продолжить: `--load buildastrat-server-autosave.json`.
//! Трафик всегда зашифрован (Noise); с паролем в комнату не войдёт посторонний.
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
        fog: !std::env::args().any(|a| a == "--no-fog"),
        password: arg("--password", String::new()),
        gen: Default::default(),
        mode: if std::env::args().any(|a| a == "--realtime") { buildastrat_core::GameMode::RealTime } else { buildastrat_core::GameMode::TurnBased },
        autosave: Some(std::path::PathBuf::from(arg("--save", String::from("buildastrat-server-autosave.json")))),
        auto_start: true,
        log: true,
        load: None,
        turn_secs: arg("--turn-secs", 0u32),
        teams: std::env::args().any(|a| a == "--teams"),
        hot_join: !std::env::args().any(|a| a == "--no-hotjoin"),
        months: arg("--months", 3u8).clamp(1, 12),
        victory: if std::env::args().any(|a| a == "--classic") {
            buildastrat_core::war::VictoryRules::classic()
        } else {
            let end = arg("--end-year", 2000u16);
            buildastrat_core::war::VictoryRules { end_year: (end > 0).then_some(end), economic: std::env::args().any(|a| a == "--economic"), ..buildastrat_core::war::VictoryRules::realistic() }
        },
    };
    let mut cfg = cfg;
    if let Some(path) = std::env::args().position(|a| a == "--load").and_then(|i| std::env::args().nth(i + 1)) {
        // любая совместимая версия сохранения: миграция + ремонт мира
        match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| buildastrat_core::save::parse_save(&s).map_err(|e| e.to_string())) {
            Ok(f) => cfg.load = Some(Box::new(f.state)),
            Err(e) => {
                eprintln!("Не удалось загрузить {path}: {e}");
                std::process::exit(1);
            }
        }
    }
    if let Some(st) = &cfg.load {
        cfg.max_humans = st.players.iter().filter(|p| !p.ai && !p.defeated).count().max(1);
        println!("Загружено сохранение: ход {}, мест для людей {}", st.turn, cfg.max_humans);
    }
    println!(
        "BuildAStrat сервер v{}: порт {}, людей {}, ИИ {}, шифрование Noise, пароль: {}",
        env!("CARGO_PKG_VERSION"),
        cfg.port,
        cfg.max_humans,
        cfg.ai,
        if cfg.password.is_empty() { "нет" } else { "задан" }
    );
    match start(cfg) {
        Ok(h) => h.join(),
        Err(e) => eprintln!("Не удалось открыть порт: {e}"),
    }
}
