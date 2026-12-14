//! Авторитетный сервер BuildAStrat.
//!
//! Работает и отдельной программой (`buildastrat-server`), и внутри игры
//! («Создать сервер»). Клиенты присылают команды, сервер проверяет их ядром
//! и рассылает каждому его видимую часть состояния (туман войны).
//! Свободные места занимает ИИ. Отключившийся игрок становится «отсутствующим»
//! (за него ходит компьютер) и может вернуться: по токену или по имени.
//! Можно стартовать из сохранения — игроки занимают свои места по имени.
//! Весь трафик зашифрован (см. [`secure`]).

pub mod secure;

use buildastrat_core::protocol::{ClientMsg, ServerMsg, PROTOCOL_VERSION};
use secure::{SecureReader, SecureWriter};
use buildastrat_core::{Command, GameConfig, GameEvent, GameState, MapSize, PlayerSetup};
use std::hash::{BuildHasher, Hasher};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub port: u16,
    /// Мест для людей (1–4). Для сохранения — по числу людей в нём.
    pub max_humans: usize,
    /// Сколько компьютерных игроков добавить (новая игра).
    pub ai: usize,
    pub seed: u64,
    pub map: MapSize,
    pub fog: bool,
    /// Начать автоматически, когда места заполнены.
    pub auto_start: bool,
    pub log: bool,
    /// Продолжить сохранённую партию.
    pub load: Option<Box<GameState>>,
    /// Пароль комнаты (пусто — без пароля, но канал всё равно зашифрован).
    pub password: String,
    /// Настройки генерации карты.
    pub gen: buildastrat_core::map::MapGen,
    /// Куда сохранять партию после каждого хода (выделенный сервер).
    pub autosave: Option<std::path::PathBuf>,
    /// Пошаговый режим или реальное время.
    pub mode: buildastrat_core::GameMode,
    /// Условия победы.
    pub victory: buildastrat_core::war::VictoryRules,
    /// Таймер хода, секунд (0 — без таймера): по истечении ход завершается сам.
    pub turn_secs: u32,
    /// Команды: игроки по двое в союзе с начала (общий обзор, общая победа).
    pub teams: bool,
    /// Новый игрок может занять державу компьютера в идущей партии.
    pub hot_join: bool,
    /// Месяцев в ходе: 1 — месяц, 3 — квартал, 6 — полгода, 12 — год.
    pub months: u8,
}

impl Default for ServerConfig {
    fn default() -> Self {
        ServerConfig {
            port: buildastrat_core::protocol::DEFAULT_PORT,
            max_humans: 2,
            ai: 0,
            seed: 2026,
            map: MapSize::Medium,
            fog: true,
            auto_start: true,
            log: true,
            load: None,
            password: String::new(),
            gen: Default::default(),
            autosave: None,
            mode: Default::default(),
            victory: buildastrat_core::war::VictoryRules::realistic(),
            turn_secs: 0,
            teams: false,
            months: 1,
            hot_join: true,
        }
    }
}

enum Ev {
    Join(SecureWriter, String, Option<String>, SecureReader, bool),
    Msg(usize, ClientMsg),
    Gone(usize),
    Stop,
}

struct Conn {
    writer: SecureWriter,
    name: String,
    alive: bool,
    pid: Option<u8>,
    /// Хэш последнего отправленного снимка (повторы не шлём).
    last: u64,
    spectator: bool,
    pauses: u8,
}

/// Запущенный сервер. При уничтожении останавливается.
pub struct ServerHandle {
    pub port: u16,
    /// Полное состояние партии (для сохранения хостом).
    pub shared: Arc<Mutex<Option<GameState>>>,
    tx: Sender<Ev>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl ServerHandle {
    pub fn stop(&mut self) {
        if self.stop.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = self.tx.send(Ev::Stop);
        let _ = TcpStream::connect_timeout(&([127, 0, 0, 1], self.port).into(), Duration::from_millis(300));
    }

    pub fn join(mut self) {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }

    pub fn snapshot(&self) -> Option<GameState> {
        self.shared.lock().ok()?.clone()
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        if self.thread.is_some() {
            self.stop();
        }
    }
}

/// Имена сравниваются без учёта регистра (в том числе кириллица).
fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn send(w: &mut SecureWriter, msg: &ServerMsg) {
    let _ = w.send_json(msg);
}

fn hash_str(s: &str) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    h.write(s.as_bytes());
    h.finish()
}

/// Видит ли игрок `p` событие (личные сообщения и метки — только адресатам и союзникам).
fn visible_event(st: &GameState, p: u8, e: &GameEvent) -> bool {
    match e {
        GameEvent::OrderCancelled { player, .. } => *player == p,
        GameEvent::HotLine { from, to, .. } => *from == p || *to == p,
        GameEvent::Marker { from, .. } => *from == p || st.is_ally(*from, p),
        GameEvent::SpyCaught { spy, by } => *spy == p || *by == p,
        _ => true,
    }
}

fn new_token() -> String {
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    format!("{:016x}", h.finish())
}

struct Server {
    cfg: ServerConfig,
    conns: Vec<Conn>,
    state: Option<GameState>,
    tokens: Vec<String>,
    shared: Arc<Mutex<Option<GameState>>>,
    tx: Sender<Ev>,
    /// Начало текущего хода (таймер) и его номер.
    turn_start: std::time::Instant,
    turn_seen: u32,
    paused: bool,
    /// Снимки по ходам для зрителей (задержка 2 хода).
    replay: std::collections::VecDeque<GameState>,
    /// Что отвечать на поиск в локальной сети.
    lan: Arc<Mutex<String>>,
}

impl Server {
    fn say(&self, m: String) {
        if self.cfg.log {
            println!("{m}");
        }
    }

    fn alive(&self) -> usize {
        self.conns.iter().filter(|c| c.alive).count()
    }

    /// Места людей в загруженном сохранении.
    fn seats(&self) -> Vec<String> {
        self.cfg.load.as_ref().map(|s| s.players.iter().filter(|p| !p.ai && !p.defeated).map(|p| p.name.clone()).collect()).unwrap_or_default()
    }

    /// Настройки партии одной строкой (для лобби и поиска в сети).
    fn info(&self) -> String {
        let v = &self.cfg.victory;
        let victory = if !v.realistic {
            "классика".to_string()
        } else {
            match v.end_year {
                Some(y) => format!("реализм до {y}"),
                None => "реализм".to_string(),
            }
        };
        let mut s = format!("{} · {} · {}", self.cfg.map.name(), if self.cfg.mode == buildastrat_core::GameMode::RealTime { "реальное время" } else { "пошагово" }, victory);
        if self.cfg.turn_secs > 0 {
            s += &format!(" · таймер {} с", self.cfg.turn_secs);
        }
        if self.cfg.teams {
            s += " · команды";
        }
        if !self.cfg.fog {
            s += " · без тумана";
        }
        s
    }

    fn update_lan(&self) {
        let host = self.conns.iter().find(|c| c.alive && !c.spectator).map_or("Сервер".to_string(), |c| c.name.clone());
        let players = self.conns.iter().filter(|c| c.alive && !c.spectator).count();
        let msg = serde_json::json!({
            "name": host,
            "port": 0,
            "players": players,
            "max": self.cfg.max_humans,
            "started": self.state.is_some(),
            "password": !self.cfg.password.is_empty(),
            "info": self.info(),
        });
        if let Ok(mut l) = self.lan.lock() {
            *l = msg.to_string();
        }
    }

    fn add_conn(&mut self, writer: SecureWriter, name: String, mut reader: SecureReader, pid: Option<u8>) -> usize {
        let idx = self.conns.len();
        self.conns.push(Conn { writer, name, alive: true, pid, last: 0, spectator: false, pauses: 3 });
        let tx = self.tx.clone();
        thread::spawn(move || {
            // любая ошибка (обрыв, подделка, мусор) — разрываем соединение
            while let Ok(m) = reader.recv_json::<ClientMsg>() {
                if tx.send(Ev::Msg(idx, m)).is_err() {
                    return;
                }
            }
            let _ = tx.send(Ev::Gone(idx));
        });
        idx
    }

    fn on_join(&mut self, mut writer: SecureWriter, name: String, token: Option<String>, reader: SecureReader, spectate: bool) {
        // зритель: без державы, видит всё с задержкой
        if spectate {
            self.say(format!("Зритель «{name}»"));
            let idx = self.add_conn(writer, name, reader, None);
            self.conns[idx].spectator = true;
            if let Some(old) = self.replay.front().cloned().or_else(|| self.state.clone()) {
                let mut v = old;
                v.fog = false;
                send(&mut self.conns[idx].writer, &buildastrat_core::protocol::pack(&ServerMsg::Snapshot(Box::new(v))));
            } else {
                self.broadcast_lobby();
            }
            return;
        }
        // идёт игра: возвращение на своё место или (если можно) держава компьютера
        if self.state.is_some() && self.cfg.hot_join {
            let st = self.state.as_ref().unwrap();
            let by_token = token.as_ref().and_then(|t| self.tokens.iter().position(|x| x == t));
            let by_name = st.players.iter().position(|p| !p.ai && p.away && same_name(&p.name, &name));
            if by_token.is_none() && by_name.is_none() {
                if let Some(i) = st.players.iter().position(|p| p.ai && !p.defeated) {
                    let st = self.state.as_mut().unwrap();
                    st.players[i].ai = false;
                    st.players[i].away = true;
                    st.players[i].name = name.clone();
                    self.say(format!("«{name}» занял державу компьютера"));
                }
            }
        }
        if let Some(st) = &self.state {
            let by_token = token.and_then(|t| self.tokens.iter().position(|x| *x == t));
            let by_name = st.players.iter().position(|p| !p.ai && p.away && same_name(&p.name, &name));
            // токен — доказательство личности, даже если сервер ещё не заметил разрыв
            let pid = by_token.or(by_name);
            let Some(pid) = pid.filter(|&p| !st.players[p].defeated) else {
                let free: Vec<String> = st.players.iter().filter(|p| !p.ai && p.away && !p.defeated).map(|p| p.name.clone()).collect();
                let msg = if free.is_empty() { "Игра уже идёт, свободных мест нет".to_string() } else { format!("Игра идёт. Войдите под именем: {}", free.join(", ")) };
                send(&mut writer, &ServerMsg::Rejected(msg));
                return;
            };
            let pid8 = pid as u8;
            for c in self.conns.iter_mut().filter(|c| c.pid == Some(pid8)) {
                c.alive = false;
            }
            self.say(format!("«{name}» вернулся"));
            let idx = self.add_conn(writer, name, reader, Some(pid8));
            let token = self.tokens[pid].clone();
            send(&mut self.conns[idx].writer, &ServerMsg::Welcome { you: pid8, token });
            let st = self.state.as_mut().unwrap();
            st.players[pid].away = false;
            st.sync_phase();
            self.publish(vec![GameEvent::PlayerReturned { player: pid8 }]);
            return;
        }
        let seats = self.seats();
        if !seats.is_empty() && !seats.iter().any(|s| same_name(&s, &name)) && self.alive() > 0 {
            send(&mut writer, &ServerMsg::Rejected(format!("Это продолжение сохранённой игры. Войдите под именем: {}", seats.join(", "))));
            return;
        }
        if self.alive() >= self.cfg.max_humans {
            send(&mut writer, &ServerMsg::Rejected("Свободных мест нет".into()));
            return;
        }
        if self.conns.iter().any(|c| c.alive && same_name(&c.name, &name)) {
            send(&mut writer, &ServerMsg::Rejected("Игрок с таким именем уже в лобби".into()));
            return;
        }
        self.say(format!("Подключился «{name}»"));
        self.add_conn(writer, name, reader, None);
        self.broadcast_lobby();
        if self.cfg.auto_start && self.alive() >= self.cfg.max_humans {
            self.begin();
        }
    }

    fn broadcast_lobby(&mut self) {
        let players: Vec<String> = self.conns.iter().filter(|c| c.alive).map(|c| c.name.clone()).collect();
        let host = self.conns.iter().position(|c| c.alive);
        let seats = self.seats();
        let (ai, max) = (self.cfg.ai, self.cfg.max_humans);
        let info = self.info();
        for (i, c) in self.conns.iter_mut().enumerate().filter(|(_, c)| c.alive) {
            let msg = ServerMsg::Lobby { players: players.clone(), ai, max, host: host == Some(i), seats: seats.clone(), info: info.clone() };
            send(&mut c.writer, &msg);
        }
        self.update_lan();
    }

    fn begin(&mut self) {
        let mut st = if let Some(saved) = self.cfg.load.clone() {
            let mut st = *saved;
            // люди без игрока за компьютером — «отсутствуют», их можно занять позже
            let mut taken = vec![false; st.players.len()];
            for c in self.conns.iter_mut().filter(|c| c.alive) {
                let seat = st
                    .players
                    .iter()
                    .position(|p| !p.ai && !p.defeated && same_name(&p.name, &c.name))
                    .filter(|&i| !taken[i])
                    .or_else(|| (0..st.players.len()).find(|&i| !taken[i] && !st.players[i].ai && !st.players[i].defeated));
                if let Some(i) = seat {
                    taken[i] = true;
                    c.pid = Some(i as u8);
                }
            }
            for (i, p) in st.players.iter_mut().enumerate() {
                if !p.ai {
                    p.away = !taken[i];
                }
            }
            st
        } else {
            let mut setups = Vec::new();
            for c in self.conns.iter_mut().filter(|c| c.alive) {
                c.pid = Some(setups.len() as u8);
                setups.push(PlayerSetup::human(c.name.clone()));
            }
            for i in 0..self.cfg.ai {
                if setups.len() >= buildastrat_core::state::MAX_PLAYERS {
                    break;
                }
                setups.push(PlayerSetup::ai(format!("Компьютер {}", i + 1)));
            }
            GameState::new(&GameConfig { fog: self.cfg.fog, gen: self.cfg.gen, mode: self.cfg.mode, victory: self.cfg.victory, months: self.cfg.months, ..GameConfig::new(self.cfg.map, self.cfg.seed, setups) })
        };
        self.tokens = (0..st.players.len()).map(|_| new_token()).collect();
        // команды: по двое в союзе с начала партии
        if self.cfg.teams && self.cfg.load.is_none() {
            let n = st.players.len() as u8;
            for a in (0..n).step_by(2) {
                if a + 1 < n {
                    st.alliances.insert((a, a + 1));
                }
            }
        }
        let events = st.run_ai();
        for c in self.conns.iter_mut().filter(|c| c.alive) {
            if let Some(p) = c.pid {
                send(&mut c.writer, &ServerMsg::Welcome { you: p, token: self.tokens[p as usize].clone() });
            }
        }
        self.state = Some(st);
        self.turn_start = std::time::Instant::now();
        self.say("Игра началась".into());
        self.update_lan();
        self.publish(events);
    }

    /// Реальное время: шаг симуляции и лёгкая рассылка юнитов.
    fn rt_step(&mut self, dt: f32, full: bool) {
        if self.paused {
            return;
        }
        let Some(st) = self.state.as_mut() else { return };
        if !st.is_realtime() {
            return;
        }
        let events = st.tick(dt);
        if full || events.iter().any(|e| !matches!(e, GameEvent::Attack { .. })) {
            self.publish(events);
            return;
        }
        let st = self.state.as_ref().unwrap();
        for c in self.conns.iter_mut().filter(|c| c.alive) {
            let Some(p) = c.pid else { continue };
            let view = st.view_for(p);
            let units = view.units.into_values().collect();
            send(&mut c.writer, &ServerMsg::Units { clock: st.clock, turn: st.turn, units });
            let mine: Vec<GameEvent> = events.iter().filter(|e| visible_event(st, p, e)).cloned().collect();
            if !mine.is_empty() {
                send(&mut c.writer, &ServerMsg::Events(mine));
            }
        }
    }

    fn publish(&mut self, events: Vec<GameEvent>) {
        let Some(st) = &self.state else { return };
        if let Ok(mut s) = self.shared.lock() {
            *s = Some(st.clone());
        }
        // выделенный сервер: сохранять партию в начале каждого хода
        if let Some(path) = &self.cfg.autosave {
            if events.iter().any(|e| matches!(e, GameEvent::TurnStarted { .. })) {
                let f = buildastrat_core::save::SaveFile::new(st.clone(), env!("CARGO_PKG_VERSION"), 0, format!("Сервер: ход {}", st.turn), true);
                let tmp = path.with_extension("tmp");
                if std::fs::write(&tmp, f.to_json()).is_ok() {
                    let _ = std::fs::rename(&tmp, path);
                }
            }
        }
        // новый ход: таймер заново, снимок для зрителей
        if st.turn != self.turn_seen {
            self.turn_seen = st.turn;
            self.turn_start = std::time::Instant::now();
            let mut snap = st.clone();
            snap.fog = false;
            self.replay.push_back(snap);
            while self.replay.len() > 3 {
                self.replay.pop_front();
            }
        }
        let delayed = self.replay.front().cloned();
        for c in self.conns.iter_mut().filter(|c| c.alive) {
            if c.spectator {
                if let Some(d) = &delayed {
                    let json = serde_json::to_string(d).unwrap_or_default();
                    let h = hash_str(&json);
                    if h != c.last {
                        c.last = h;
                        send(&mut c.writer, &buildastrat_core::protocol::pack(&ServerMsg::Snapshot(Box::new(d.clone()))));
                    }
                }
                continue;
            }
            let Some(p) = c.pid else { continue };
            let mine: Vec<GameEvent> = events.iter().filter(|e| visible_event(st, p, e)).cloned().collect();
            let ev = ServerMsg::Events(mine);
            // проекция: мир + свои приказы в очереди, с туманом войны; сжато и без повторов
            let view = st.projected(p).into_view(p);
            let json = serde_json::to_string(&view).unwrap_or_default();
            let h = hash_str(&json);
            if h != c.last {
                c.last = h;
                send(&mut c.writer, &buildastrat_core::protocol::pack(&ServerMsg::Snapshot(Box::new(view))));
            }
            send(&mut c.writer, &ev);
        }
    }
}

/// Открыть порт и запустить сервер в фоне.
pub fn start(cfg: ServerConfig) -> std::io::Result<ServerHandle> {
    let listener = TcpListener::bind(("0.0.0.0", cfg.port))?;
    let port = listener.local_addr()?.port();
    let (tx, rx) = channel::<Ev>();
    let stop = Arc::new(AtomicBool::new(false));
    let shared = Arc::new(Mutex::new(None));
    let key = Arc::new(secure::room_key(&cfg.password));

    {
        let (tx, stop) = (tx.clone(), stop.clone());
        thread::spawn(move || {
            for stream in listener.incoming() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let (tx, key) = (tx.clone(), key.clone());
                thread::spawn(move || handshake(stream, &key, tx));
            }
        });
    }

    let lan = Arc::new(Mutex::new(String::new()));
    lan_responder(port, lan.clone(), stop.clone());
    let mut srv = Server {
        cfg,
        conns: Vec::new(),
        state: None,
        tokens: Vec::new(),
        shared: shared.clone(),
        tx: tx.clone(),
        turn_start: std::time::Instant::now(),
        turn_seen: 0,
        paused: false,
        replay: Default::default(),
        lan,
    };
    srv.update_lan();
    let thread = thread::spawn(move || {
        let mut last = std::time::Instant::now();
        let mut last_full = std::time::Instant::now();
        loop {
            // реальное время: тик 10 раз в секунду, полный снимок — раз в секунду
            let ev = match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(ev) => Some(ev),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                Err(_) => break,
            };
            if last.elapsed() >= Duration::from_millis(100) {
                let dt = last.elapsed().as_secs_f32();
                last = std::time::Instant::now();
                let full = last_full.elapsed() >= Duration::from_secs(1);
                if full {
                    last_full = std::time::Instant::now();
                }
                srv.rt_step(dt, full);
                // таймер хода: время вышло — ход людей завершается сам
                let timeout = srv.cfg.turn_secs > 0 && srv.turn_start.elapsed() >= Duration::from_secs(srv.cfg.turn_secs as u64);
                if let (true, Some(st)) = (timeout, srv.state.as_mut()) {
                    if !st.is_realtime() && !st.is_over() {
                        let mut events = Vec::new();
                        for p in st.waiting_humans() {
                            if let Ok(e) = st.apply(p, &Command::EndTurn) {
                                events.extend(e);
                            }
                        }
                        events.extend(st.run_ai());
                        srv.turn_start = std::time::Instant::now();
                        srv.publish(events);
                    }
                }
            }
            let Some(ev) = ev else { continue };
            match ev {
                Ev::Stop => break,
                Ev::Join(w, name, token, reader, spectate) => srv.on_join(w, name, token, reader, spectate),
                Ev::Msg(idx, ClientMsg::Pause(on)) => {
                    let rt = srv.state.as_ref().is_some_and(|s| s.is_realtime());
                    let c = &mut srv.conns[idx];
                    if rt && c.alive && !c.spectator && (!on || c.pauses > 0) && srv.paused != on {
                        if on {
                            c.pauses -= 1;
                        }
                        let by = c.name.clone();
                        srv.paused = on;
                        for c in srv.conns.iter_mut().filter(|c| c.alive) {
                            send(&mut c.writer, &ServerMsg::Paused { by: by.clone(), on });
                        }
                    }
                }
                Ev::Msg(idx, ClientMsg::Start) => {
                    let host = srv.conns.iter().position(|c| c.alive);
                    if srv.state.is_none() && host == Some(idx) {
                        srv.begin();
                    }
                }
                Ev::Msg(idx, ClientMsg::Command(cmd)) => {
                    if !srv.conns[idx].alive {
                        continue;
                    }
                    let (Some(st), Some(pid)) = (srv.state.as_mut(), srv.conns[idx].pid) else { continue };
                    match st.apply(pid, &cmd) {
                        Ok(mut events) => {
                            events.extend(st.run_ai());
                            srv.publish(events);
                        }
                        Err(e) => send(&mut srv.conns[idx].writer, &ServerMsg::Rejected(e)),
                    }
                }
                Ev::Msg(idx, ClientMsg::SetBots(n)) => {
                    let host = srv.conns.iter().position(|c| c.alive);
                    if srv.state.is_none() && srv.cfg.load.is_none() && host == Some(idx) {
                        // людей и ботов вместе — не больше 4
                        srv.cfg.ai = n.min(buildastrat_core::state::MAX_PLAYERS - srv.alive());
                        srv.broadcast_lobby();
                    }
                }
                Ev::Msg(_, ClientMsg::Hello { .. }) => {}
                Ev::Gone(idx) => {
                    if !srv.conns[idx].alive {
                        continue; // уже заменён переподключением
                    }
                    srv.conns[idx].alive = false;
                    srv.say(format!("Отключился «{}»", srv.conns[idx].name));
                    let pid = srv.conns[idx].pid;
                    match (srv.state.as_mut(), pid) {
                        (Some(st), Some(p)) => {
                            st.players[p as usize].away = true;
                            st.sync_phase();
                            let mut events = vec![GameEvent::PlayerLeft { player: p }];
                            events.extend(st.run_ai());
                            srv.publish(events);
                        }
                        _ => srv.broadcast_lobby(),
                    }
                }
            }
        }
        for c in srv.conns.iter() {
            c.writer.shutdown();
        }
    });

    Ok(ServerHandle { port, shared, tx, stop, thread: Some(thread) })
}

fn handshake(stream: TcpStream, key: &[u8; 32], tx: Sender<Ev>) {
    let _ = stream.set_nodelay(true);
    // шифрованный канал; неверный пароль или чужая версия — соединение закрывается
    let Ok((mut w, mut r)) = secure::accept(stream, key, PROTOCOL_VERSION) else { return };
    let _ = r.set_read_timeout(Some(Duration::from_secs(10)));
    match r.recv_json::<ClientMsg>() {
        Ok(ClientMsg::Hello { protocol, rules, .. }) if protocol == PROTOCOL_VERSION && rules != buildastrat_core::protocol::rules_fingerprint() => {
            send(&mut w, &ServerMsg::Rejected("Правила игры на сервере и у вас различаются — обновите игру".into()))
        }
        Ok(ClientMsg::Hello { name, protocol, token, spectate, .. }) if protocol == PROTOCOL_VERSION => {
            let _ = r.set_read_timeout(None);
            let name: String = name.trim().chars().filter(|c| !c.is_control()).take(24).collect();
            let name = if name.is_empty() { "Игрок".to_string() } else { name };
            let token = token.filter(|t| t.len() <= 64);
            let _ = tx.send(Ev::Join(w, name, token, r, spectate));
        }
        Ok(ClientMsg::Hello { .. }) => send(&mut w, &ServerMsg::Rejected("Разные версии игры — обновитесь".into())),
        _ => {}
    }
}

/// Порт для поиска серверов в локальной сети (на 1 больше игрового).
pub fn lan_port(game_port: u16) -> u16 {
    game_port.wrapping_add(1)
}

/// Запрос поиска в локальной сети.
pub const LAN_QUERY: &[u8] = b"BUILDASTRAT?";

/// Отвечать на поиск в локальной сети: имя хоста, места, настройки.
fn lan_responder(port: u16, info: Arc<Mutex<String>>, stop: Arc<AtomicBool>) {
    let Ok(sock) = std::net::UdpSocket::bind(("0.0.0.0", lan_port(buildastrat_core::protocol::DEFAULT_PORT))).or_else(|_| std::net::UdpSocket::bind(("0.0.0.0", lan_port(port)))) else { return };
    let _ = sock.set_read_timeout(Some(Duration::from_millis(500)));
    thread::spawn(move || {
        let mut buf = [0u8; 64];
        while !stop.load(Ordering::SeqCst) {
            if let Ok((n, from)) = sock.recv_from(&mut buf) {
                if &buf[..n] == LAN_QUERY {
                    let text = info.lock().map(|s| s.clone()).unwrap_or_default();
                    let reply = text.replace("\"port\":0", &format!("\"port\":{port}"));
                    let _ = sock.send_to(reply.as_bytes(), from);
                }
            }
        }
    });
}

/// Найти серверы в локальной сети (ждёт ответов ~1 с).
pub fn discover() -> Vec<(std::net::SocketAddr, serde_json::Value)> {
    let Ok(sock) = std::net::UdpSocket::bind(("0.0.0.0", 0)) else { return vec![] };
    let _ = sock.set_broadcast(true);
    let _ = sock.set_read_timeout(Some(Duration::from_millis(250)));
    let target = ("255.255.255.255", lan_port(buildastrat_core::protocol::DEFAULT_PORT));
    let _ = sock.send_to(LAN_QUERY, target);
    let _ = sock.send_to(LAN_QUERY, ("127.0.0.1", lan_port(buildastrat_core::protocol::DEFAULT_PORT)));
    let mut out = Vec::new();
    let end = std::time::Instant::now() + Duration::from_millis(1000);
    let mut buf = [0u8; 2048];
    while std::time::Instant::now() < end {
        if let Ok((n, from)) = sock.recv_from(&mut buf) {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&buf[..n]) {
                let port = v.get("port").and_then(|p| p.as_u64()).unwrap_or(buildastrat_core::protocol::DEFAULT_PORT as u64) as u16;
                let addr = std::net::SocketAddr::new(from.ip(), port);
                if !out.iter().any(|(a, _)| *a == addr) {
                    out.push((addr, v));
                }
            }
        }
    }
    out
}
