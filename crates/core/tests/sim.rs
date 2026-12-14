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
    /// Сколько куплено юнитов и построено зданий каждого вида.
    bought: std::collections::BTreeMap<String, u32>,
    built: std::collections::BTreeMap<String, u32>,
    /// Средние по живым державам на ходах 25/50/75/100: население, деньги, войска.
    curve: Vec<(u32, i64, i64, usize)>,
    /// В конце: (знает «Бронетехнику», топливо, снаряжение, наука в ход) по державам.
    end: Vec<(bool, i64, i64, i64)>,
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
                GameEvent::UnitBought { kind, .. } => *s.bought.entry(format!("{kind:?}")).or_default() += 1,
                GameEvent::Built { kind, .. } => *s.built.entry(format!("{kind:?}")).or_default() += 1,
                _ => {}
            }
        }
        if st.turn >= 25 * (s.curve.len() as u32 + 1) {
            let alive: Vec<_> = st.players.iter().filter(|p| !p.defeated).collect();
            let n = alive.len().max(1) as i64;
            let army = st.units.values().filter(|u| !st.players[u.owner as usize].defeated).count() / n as usize;
            s.curve.push((25 * (s.curve.len() as u32 + 1), alive.iter().map(|p| p.population).sum::<i64>() / n, alive.iter().map(|p| p.money).sum::<i64>() / n, army));
        }
        if st.turn >= 30 && leader30.is_none() {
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
    s.end = st.players.iter().map(|p| (p.knows(tech::Tech::Armor), p.fuel, p.stock.equipment, st.economy(p.id).science)).collect();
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
    let mut bought = std::collections::BTreeMap::<String, u32>::new();
    let mut built = std::collections::BTreeMap::<String, u32>::new();
    let mut curves: std::collections::BTreeMap<u32, (i64, i64, usize, u32)> = Default::default();
    let (mut leader_won, mut decided, mut first_war, mut wars, mut turns) = (0, 0, Vec::new(), 0, 0);
    let runs = [(1, 2), (2, 3), (3, 4), (4, 2), (5, 3), (6, 4)];
    for (seed, n) in runs {
        let s = play(seed, n, 101, MapSize::Medium);
        println!("seed {seed}, {n} ботов: ходов {}, войн {}, первая {:?}, итог {:?}, кривая {:?}, конец {:?}", s.turns, s.wars, s.first_war, s.outcome, s.curve, s.end);
        for (k, v) in &s.bought {
            *bought.entry(k.clone()).or_default() += v;
        }
        for (k, v) in &s.built {
            *built.entry(k.clone()).or_default() += v;
        }
        for (t, pop, money, army) in &s.curve {
            let c = curves.entry(*t).or_default();
            c.0 += pop;
            c.1 += money;
            c.2 += army;
            c.3 += 1;
        }
        if let Some(w) = s.leader30_won {
            decided += 1;
            leader_won += u32::from(w);
        }
        first_war.extend(s.first_war);
        wars += s.wars;
        turns += s.turns;
    }
    println!("\n== сводка по {} партиям ==", runs.len());
    println!("средняя длина {} ходов, войн {wars}, первая война в среднем на ходу {}", turns / runs.len() as u32, first_war.iter().sum::<u32>() / first_war.len().max(1) as u32);
    println!("лидер 30-го хода победил в {leader_won} из {decided} решённых партий");
    for (t, (pop, money, army, n)) in &curves {
        let n = *n as i64;
        println!("ход {t}: население {}, деньги {}, войск {}", pop / n, money / n, *army as i64 / n);
    }
    println!("куплено: {bought:?}");
    println!("построено: {built:?}");
    let never_u: Vec<String> = UnitKind::SHOP.iter().map(|k| format!("{k:?}")).filter(|k| !bought.contains_key(k)).collect();
    let never_b: Vec<String> = BuildingKind::SHOP.iter().map(|k| format!("{k:?}")).filter(|k| !built.contains_key(k)).collect();
    println!("ни разу не куплены: {never_u:?}");
    println!("ни разу не построены: {never_b:?}");
}
