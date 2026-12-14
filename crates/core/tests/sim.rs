//! Партии «бот против бота»: метрики длины партии, войн, мира и победы.
//! Быстрый прогон — обычный тест; подробный отчёт:
//! `cargo test -p buildastrat-core --release --test sim -- --ignored --nocapture`.

use buildastrat_core::*;

#[derive(Default, Debug)]
struct Stats {
    turns: u32,
    years: u32,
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
    /// Высадки с моря: (юнит, ход высадки).
    landings: std::collections::BTreeSet<(u32, u32)>,
}

fn play(seed: u64, players: usize, max_turns: u32, size: MapSize) -> Stats {
    play_on(seed, players, max_turns, size, None)
}

fn play_on(seed: u64, players: usize, max_turns: u32, size: MapSize, world: Option<WorldType>) -> Stats {
    let setups = (0..players).map(|i| PlayerSetup::ai(format!("bot{i}"))).collect();
    let mut cfg = GameConfig { players: setups, ..GameConfig::new(size, seed, vec![]) };
    if let Some(w) = world {
        cfg.gen.world = w;
    }
    let mut st = GameState::new(&cfg);
    let mut s = Stats::default();
    let mut leader30 = None;
    for _ in 0..max_turns * 3 {
        let ev = st.run_ai();
        for e in &ev {
            match e {
                GameEvent::WarDeclared { .. } => {
                    s.wars += 1;
                    s.first_war.get_or_insert(st.age());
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
        s.landings.extend(st.units.values().filter(|u| u.landed > 0).map(|u| (u.id, u.landed)));
        if st.age() >= 25 * (s.curve.len() as u32 + 1) {
            let alive: Vec<_> = st.players.iter().filter(|p| !p.defeated).collect();
            let n = alive.len().max(1) as i64;
            let army = st.units.values().filter(|u| !st.players[u.owner as usize].defeated).count() / n as usize;
            s.curve.push((25 * (s.curve.len() as u32 + 1), alive.iter().map(|p| p.population).sum::<i64>() / n, alive.iter().map(|p| p.money).sum::<i64>() / n, army));
        }
        if st.age() >= 30 && leader30.is_none() {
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
    s.years = st.age();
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
        let s = play(seed, n, 1201, MapSize::Medium);
        println!("seed {seed}, {n} ботов: ходов {} (лет {}), войн {}, капитуляций {}, первая {:?}, итог {:?}, кривая {:?}, конец {:?}", s.turns, s.years, s.wars, s.capitulations, s.first_war, s.outcome, s.curve, s.end);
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
        println!("год {t}: население {}, деньги {}, войск {}", pop / n, money / n, *army as i64 / n);
    }
    println!("куплено: {bought:?}");
    println!("построено: {built:?}");
    let never_u: Vec<String> = UnitKind::SHOP.iter().map(|k| format!("{k:?}")).filter(|k| !bought.contains_key(k)).collect();
    let never_b: Vec<String> = BuildingKind::SHOP.iter().map(|k| format!("{k:?}")).filter(|k| !built.contains_key(k)).collect();
    println!("ни разу не куплены: {never_u:?}");
    println!("ни разу не построены: {never_b:?}");
}

/// Островные карты: строят ли боты флот и высаживают ли десанты.
/// `cargo test -p buildastrat-core --release --test sim -- --ignored --nocapture islands`
#[test]
#[ignore]
fn islands() {
    let mut bought = std::collections::BTreeMap::<String, u32>::new();
    let mut landed = 0;
    for (seed, n, w) in [(1, 2, WorldType::Continents), (2, 3, WorldType::Continents), (3, 2, WorldType::Archipelago), (4, 3, WorldType::Archipelago)] {
        let s = play_on(seed, n, 120, MapSize::Medium, Some(w));
        println!("seed {seed}, {n} ботов, {w:?}: ходов {}, войн {}, итог {:?}, высадок {}", s.turns, s.wars, s.outcome, s.landings.len());
        for (k, v) in &s.bought {
            *bought.entry(k.clone()).or_default() += v;
        }
        landed += s.landings.len();
    }
    println!("куплено: {bought:?}\nвысадок всего: {landed}");
}

/// Две державы на разных островах воюют с 20-го хода: дойдёт ли до морского десанта.
/// `cargo test -p buildastrat-core --release --test sim -- --ignored --nocapture overseas_war`
#[test]
#[ignore]
fn overseas_war() {
    let mut total = 0;
    let mut games = 0;
    for seed in 1..60 {
        let setups = (0..2).map(|i| PlayerSetup::ai(format!("bot{i}"))).collect();
        let mut cfg = GameConfig { players: setups, ..GameConfig::new(MapSize::Medium, seed, vec![]) };
        cfg.gen.world = WorldType::Archipelago;
        let mut st = GameState::new(&cfg);
        // столицы на разных берегах: по суше не дойти
        let (a, b) = (st.players[0].city_hall, st.players[1].city_hall);
        let mut seen = std::collections::BTreeSet::from([a]);
        let mut q = vec![a];
        while let Some(h) = q.pop() {
            for n in h.neighbors() {
                let n = st.map.canon(n);
                if st.map.get(n).is_some_and(|t| t.terrain.move_cost().is_some()) && seen.insert(n) {
                    q.push(n);
                }
            }
        }
        let overseas = !seen.contains(&b);
        games += 1;
        let mut landings = std::collections::BTreeSet::new();
        let mut transports = 0;
        let mut injected = false;
        for _ in 0..450 {
            if st.turn >= 20 && !injected {
                injected = true;
                // ускорить: флот уже открыт, казна полна
                for pl in st.players.iter_mut() {
                    pl.techs.extend([tech::Tech::Electrification, tech::Tech::Shipbuilding, tech::Tech::MilitaryScience, tech::Tech::NavalWarfare]);
                    pl.money += 3000;
                    pl.stock.steel += 300;
                }
                let r = st.apply(0, &Command::DeclareWar { on: 1, force: true });
                let _ = r;
            }
            for e in st.run_ai() {
                if matches!(e, GameEvent::UnitBought { kind: UnitKind::Transport, .. }) {
                    transports += 1;
                }
            }
            landings.extend(st.units.values().filter(|u| u.landed > 0).map(|u| (u.id, u.landed)));
            if st.is_over() || st.turn >= 150 {
                break;
            }
            if !st.bots_phase {
                st.apply(0, &Command::EndTurn).ok();
            }
        }
        println!("seed {seed} (разные острова: {overseas}): ходов {}, война {}, транспортов {transports}, высадок {}", st.turn, st.at_war(0, 1), landings.len());
        total += landings.len();
        if games >= 4 {
            break;
        }
    }
    println!("партий {games}, высадок всего {total}");
}

#[test]
#[ignore]
fn trace_seed() {
    let seed: u64 = std::env::var("SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(3);
    let n: usize = std::env::var("N").ok().and_then(|v| v.parse().ok()).unwrap_or(4);
    let setups = (0..n).map(|i| PlayerSetup::ai(format!("bot{i}"))).collect();
    let cfg = GameConfig { players: setups, ..GameConfig::new(MapSize::Medium, seed, vec![]) };
    let mut st = GameState::new(&cfg);
    for _ in 0..2000 {
        for e in st.run_ai() {
            match e {
                GameEvent::WarDeclared { .. } | GameEvent::PeaceSigned { .. } | GameEvent::Capitulated { .. } | GameEvent::PlayerDefeated { .. } | GameEvent::GameOver { .. } | GameEvent::CapitalMoved { .. } => {
                    let w: Vec<(i32, usize, i64)> = st.players.iter().map(|p| (p.will, st.units.values().filter(|u| u.owner == p.id).count(), p.population)).collect();
                    println!("т{} {} {e:?} воля/войска/люди {w:?}", st.turn, st.date());
                }
                _ => {}
            }
        }
        if st.is_over() || st.turn >= 400 {
            break;
        }
        if !st.bots_phase {
            st.apply(0, &Command::EndTurn).ok();
        }
    }
}
