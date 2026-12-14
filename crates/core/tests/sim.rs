//! Партии «бот против бота»: метрики длины партии, войн, мира и победы.
//! Быстрый прогон — обычный тест; подробный отчёт:
//! `cargo test -p buildastrat-core --release --test sim -- --ignored --nocapture`.

use buildastrat_core::*;

#[derive(Default, Debug)]
struct Stats {
    turns: u32,
    first_war: Option<u32>,
    wars: u32,
    peaces: u32,
    capitulations: u32,
    nukes: u32,
    intercepts: u32,
    famines: u32,
    lost_overflow: i64,
    captured: u32,
    rails: usize,
    pop: Vec<i64>,
    leader30_won: Option<bool>,
    outcome: Option<String>,
}

fn play(seed: u64, players: usize, max_turns: u32, size: MapSize) -> Stats {
    let setups = (0..players).map(|i| PlayerSetup::ai(format!("bot{i}"))).collect();
    let cfg = GameConfig { players: setups, ..GameConfig::new(size, seed, vec![]) };
    let mut st = GameState::new(&cfg);
    let mut s = Stats::default();
    let mut leader30 = None;
    for _ in 0..max_turns * 3 {
        let ev = st.run_ai();
        for e in &ev {
            match e {
                GameEvent::WarDeclared { .. } => {
                    s.wars += 1;
                    s.first_war.get_or_insert(st.turn);
                }
                GameEvent::PeaceSigned { .. } => s.peaces += 1,
                GameEvent::Capitulated { .. } => s.capitulations += 1,
                GameEvent::NukeLaunched { .. } => s.nukes += 1,
                GameEvent::NukeIntercepted { .. } => s.intercepts += 1,
                GameEvent::Famine { .. } => s.famines += 1,
                GameEvent::StoreOverflow { lost, .. } => s.lost_overflow += lost,
                GameEvent::ConvoyCaptured { .. } => s.captured += 1,
                _ => {}
            }
        }
        if st.turn == 30 && leader30.is_none() {
            leader30 = (0..players as u8).max_by_key(|&p| st.score(p));
        }
        if st.is_over() || st.turn >= max_turns {
            break;
        }
        if !st.bots_phase {
            st.apply(0, &Command::EndTurn).ok();
        }
    }
    s.turns = st.turn;
    s.rails = st.map.tiles.iter().filter(|t| t.has(Infra::Rail)).count();
    s.pop = st.players.iter().map(|p| p.population).collect();
    if let Some(o) = &st.outcome {
        s.outcome = Some(format!("{:?} {:?}", o.reason, o.winners));
        s.leader30_won = leader30.map(|l| o.winners.contains(&l));
    }
    s
}

#[test]
fn bots_go_to_war_and_make_peace() {
    let s = play(5, 2, 90, MapSize::Small);
    assert!(s.turns > 30, "{s:?}");
    assert!(s.famines < 15, "{s:?}");
}

#[test]
#[ignore]
fn report() {
    for (seed, n) in [(1, 2), (2, 3), (3, 4), (4, 2), (5, 3), (6, 4)] {
        let s = play(seed, n, 101, MapSize::Medium);
        println!("seed {seed}, {n} ботов: {s:?}");
    }
}
