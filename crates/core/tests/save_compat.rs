//! Совместимость сохранений: каждый эталонный мир из `tests/saves/`
//! (записанный прошлыми версиями игры) должен загружаться текущей версией
//! и продолжать игру. Файлы-эталоны НЕ редактируются и НЕ перегенерируются —
//! для новой версии формата добавляется новый файл рядом.
//!
//! Новый эталон текущей версии: `cargo test -p buildastrat-core --test save_compat -- --ignored`

use buildastrat_core::save::{parse_save, SaveError, SaveFile, SAVE_FORMAT};
use buildastrat_core::{Command, GameConfig, GameState, MapSize, PlayerSetup};
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/saves")
}

/// Доиграть несколько ходов: правила, экономика, ИИ, туман — без паник и с ходом вперёд.
fn keep_playing(mut st: GameState) {
    let start_turn = st.turn;
    if st.is_realtime() {
        for _ in 0..200 {
            st.tick(0.25);
        }
        assert!(st.turn > start_turn || st.winner.is_some(), "реальное время идёт");
        return;
    }
    for _ in 0..12 {
        if st.winner.is_some() {
            break;
        }
        let p = st.current;
        if !st.players[p as usize].ai {
            st.apply(p, &Command::EndTurn).expect("ход человека");
        }
        st.run_ai();
        for pl in 0..st.players.len() as u8 {
            st.economy(pl);
            st.view_for(pl);
        }
    }
    assert!(st.turn > start_turn || st.winner.is_some(), "игра должна продвигаться");
    // и снова сохраняется/читается
    let json = SaveFile::new(st, "test", 0, String::new(), false).to_json();
    parse_save(&json).expect("повторное чтение");
}

#[test]
fn all_old_saves_load_and_play() {
    let mut n = 0;
    for e in std::fs::read_dir(dir()).unwrap() {
        let path = e.unwrap().path();
        if path.extension().is_none_or(|x| x != "json") {
            continue;
        }
        let json = std::fs::read_to_string(&path).unwrap();
        let f = parse_save(&json).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(f.format, SAVE_FORMAT);
        assert!(!f.state.buildings.is_empty(), "{}", path.display());
        // все слоты указывают на существующие объекты
        for t in &f.state.map.tiles {
            for s in &t.slots {
                match s {
                    buildastrat_core::Slot::Building(id) => assert!(f.state.buildings.contains_key(id)),
                    buildastrat_core::Slot::Unit(id) => assert!(f.state.units.contains_key(id)),
                    _ => {}
                }
            }
        }
        keep_playing(f.state);
        n += 1;
    }
    assert!(n >= 3, "эталонов слишком мало: {n}");
}

#[test]
fn save_from_newer_version_is_refused_clearly() {
    let json = r#"{"format": 999, "game_version": "9.0.0", "state": {}}"#;
    match parse_save(json) {
        Err(SaveError::TooNew { game_version, .. }) => assert_eq!(game_version, "9.0.0"),
        Err(e) => panic!("{e}"),
        Ok(_) => panic!("должен быть отказ"),
    }
    assert!(matches!(parse_save("не json"), Err(SaveError::NotASave(_))));
}

#[test]
fn broken_references_are_repaired() {
    let mut st = GameState::new(&GameConfig::default());
    // испортить: слот на несуществующий юнит, юнит с завышенным здоровьем
    st.map.tiles[0].slots[0] = buildastrat_core::Slot::Unit(99_999);
    let uid = *st.units.keys().next().unwrap();
    st.units.get_mut(&uid).unwrap().hp = 10_000;
    st.explored.clear();
    let json = SaveFile::new(st, "test", 0, String::new(), false).to_json();
    let f = parse_save(&json).unwrap();
    assert_eq!(f.state.map.tiles[0].slots[0], buildastrat_core::Slot::Empty);
    assert!(f.state.units[&uid].hp <= f.state.units[&uid].kind.def().hp);
    assert_eq!(f.state.explored.len(), f.state.players.len());
}

/// Создаёт эталоны текущей версии (не перезаписывает существующие).
#[test]
#[ignore]
fn make_fixtures() {
    let ver = env!("CARGO_PKG_VERSION");
    // середина партии: стройка, сети, войска, туман
    let cfg = GameConfig {
        players: vec![PlayerSetup::human("Синие"), PlayerSetup::ai("Красные"), PlayerSetup::ai("Зелёные")],
        ..GameConfig::new(MapSize::Small, 77, vec![])
    };
    let mut st = GameState::new(&cfg);
    st.players[0].ai = true; // пусть ИИ отыграет и за «человека»
    for _ in 0..15 {
        st.run_ai();
    }
    st.players[0].ai = false;
    // предложение обмена в сохранении (с 0.10)
    let mut offer = buildastrat_core::TradeOffer::default();
    offer.give.food = 10;
    offer.get_money = 25;
    st.trades.insert("1-0".into(), offer);
    // война, пакт, мир, воля, перенос столицы (с 0.11)
    st.apply(1, &Command::DeclareWar { on: 0, force: false }).ok();
    st.war_score.insert("1-0".into(), 30);
    st.peace_offers.insert("1-0".into(), buildastrat_core::war::PeaceTerms { cities: vec![], money: 50 });
    st.pacts.insert("0-2".into(), buildastrat_core::war::Pact { since: st.turn, until: None });
    st.players[0].will = 71;
    st.players[2].assembling.push(st.turn + 2);
    let path = dir().join(format!("v{SAVE_FORMAT}_game-{ver}_midgame.json"));
    if !path.exists() {
        std::fs::write(&path, SaveFile::new(st.clone(), ver, 0, format!("Эталон {ver}"), false).to_json()).unwrap();
    }
    // партия в реальном времени
    let rt_cfg = GameConfig { mode: buildastrat_core::GameMode::RealTime, ..cfg.clone() };
    let mut rt = GameState::new(&rt_cfg);
    for _ in 0..300 {
        rt.tick(0.2);
    }
    let path = dir().join(format!("v{SAVE_FORMAT}_game-{ver}_realtime.json"));
    if !path.exists() {
        std::fs::write(&path, SaveFile::new(rt, ver, 0, format!("Эталон RTS {ver}"), false).to_json()).unwrap();
    }
    // «голое» состояние старого вида: без полей, появившихся в 0.3.0
    let mut v: serde_json::Value = serde_json::to_value(&st).unwrap();
    let o = v.as_object_mut().unwrap();
    o.remove("fog");
    o.remove("explored");
    o.remove("version");
    for p in o["players"].as_array_mut().unwrap() {
        let p = p.as_object_mut().unwrap();
        p.remove("ai");
        p.remove("away");
    }
    let path = dir().join("v0_bare-state_pre-0.3.json");
    if !path.exists() {
        std::fs::write(&path, serde_json::to_string(&v).unwrap()).unwrap();
    }
}

/// Протокол и сохранения не несут ничего, что зависит от способа отрисовки:
/// будущий 3D-клиент играет с 2D на одном сервере. Отпечаток правил стабилен.
#[test]
fn rules_fingerprint_is_stable_within_a_build() {
    use buildastrat_core::protocol::rules_fingerprint;
    assert_eq!(rules_fingerprint(), rules_fingerprint());
    assert_ne!(rules_fingerprint(), 0);
}
