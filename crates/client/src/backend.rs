//! Источник состояния игры: локальная партия (с ИИ и/или hotseat) или сетевой сервер.
//! Интерфейс работает с обоими одинаково — через `send(Command)` и `poll()`.

use buildastrat_core::protocol::{ClientMsg, ServerMsg, DEFAULT_PORT, PROTOCOL_VERSION};
use buildastrat_core::{Command, GameConfig, GameEvent, GameState};
use buildastrat_server::secure::{self, SecureWriter};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::Duration;

pub enum Feedback {
    Events(Vec<GameEvent>),
    Error(String),
    Info(String),
}

#[derive(Clone, Debug, Default)]
pub struct LobbyInfo {
    pub players: Vec<String>,
    pub ai: usize,
    pub max: usize,
    pub host: bool,
    pub seats: Vec<String>,
    /// Настройки партии от хоста.
    pub info: String,
}

enum NetIn {
    Connected(SecureWriter),
    Msg(ServerMsg),
    Lost(String),
}

pub struct NetClient {
    addr: String,
    name: String,
    password: String,
    token: Option<String>,
    retry_at: Option<std::time::Instant>,
    pub reconnecting: bool,
    pub attempts: u32,
    state: Option<GameState>,
    me: Option<u8>,
    writer: Option<SecureWriter>,
    pending: Vec<ClientMsg>,
    rx: Receiver<NetIn>,
    pub status: String,
    pub lobby: Option<LobbyInfo>,
    pub lost: bool,
    inbox: Vec<Feedback>,
    spectate: bool,
    /// Реальное время: сетевая игра на паузе.
    pub paused: bool,
}

pub enum Backend {
    /// `view` — то, что видит текущий игрок: мир + его приказы в очереди.
    /// `speed` — множитель времени в реальном режиме (0 — пауза).
    Local { state: Box<GameState>, view: Box<GameState>, inbox: Vec<Feedback>, speed: f32 },
    Net(Box<NetClient>),
}

/// "host" или "host:port" -> адрес с портом по умолчанию.
pub fn with_port(addr: &str) -> String {
    let a = addr.trim();
    if a.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok()) && !a.ends_with(']') {
        a.to_string()
    } else {
        format!("{a}:{DEFAULT_PORT}")
    }
}

impl Backend {
    pub fn local(cfg: &GameConfig) -> Self {
        let mut state = Box::new(GameState::new(cfg));
        let ev = state.run_ai();
        let view = Box::new(state.projected(state.current).into_view(state.current));
        Backend::Local { state, view, inbox: vec![Feedback::Events(ev)], speed: 1.0 }
    }

    /// Пересчитать то, что видит игрок (после прямых правок состояния).
    pub fn refresh_view(&mut self) {
        if let Backend::Local { state, view, .. } = self {
            **view = state.projected(state.current).into_view(state.current);
        }
    }

    /// Полное состояние локальной партии (для сохранения).
    pub fn real_state(&self) -> Option<&GameState> {
        match self {
            Backend::Local { state, .. } => Some(state),
            Backend::Net(_) => None,
        }
    }

    /// Локальная игра из сохранения: все люди играют за этим ПК.
    pub fn local_state(mut state: GameState) -> Self {
        for p in state.players.iter_mut() {
            p.away = false;
        }
        let ev = state.run_ai();
        let view = Box::new(state.projected(state.current).into_view(state.current));
        Backend::Local { state: Box::new(state), view, inbox: vec![Feedback::Events(ev)], speed: 1.0 }
    }

    /// Подключение идёт в фоне — интерфейс не зависает.
    pub fn connect(addr: &str, name: &str, password: &str) -> Self {
        Self::connect_ex(addr, name, password, false)
    }

    /// Войти зрителем: без державы, вся карта с задержкой в 2 хода.
    pub fn spectate(addr: &str, name: &str, password: &str) -> Self {
        Self::connect_ex(addr, name, password, true)
    }

    fn connect_ex(addr: &str, name: &str, password: &str, spectate: bool) -> Self {
        let addr = with_port(addr);
        let rx = spawn_conn(addr.clone(), name.to_string(), None, password.to_string(), spectate);
        Backend::Net(Box::new(NetClient {
            status: format!("Подключение к {addr}…"),
            addr,
            name: name.to_string(),
            password: password.to_string(),
            token: None,
            retry_at: None,
            reconnecting: false,
            attempts: 0,
            state: None,
            me: None,
            writer: None,
            pending: Vec::new(),
            rx,
            lobby: None,
            lost: false,
            inbox: Vec::new(),
            spectate,
            paused: false,
        }))
    }

    pub fn state(&self) -> Option<&GameState> {
        match self {
            Backend::Local { view, .. } => Some(view),
            Backend::Net(n) => n.state.as_ref(),
        }
    }

    /// От чьего лица показываем игру.
    pub fn viewer(&self) -> Option<u8> {
        match self {
            Backend::Local { state, .. } if state.is_realtime() => Some(state.players.iter().position(|p| !p.ai).unwrap_or(0) as u8),
            // во время хода ботов (и если партия кончилась на ходу бота) смотрим глазами человека:
            // иначе капитуляция врага на его ходу показала бы «Поражение»
            Backend::Local { state, .. } if state.players.get(state.current as usize).is_some_and(|p| p.ai) => {
                let human = |alive: bool| state.players.iter().position(|p| !p.ai && (!alive || !p.defeated));
                Some(human(true).or_else(|| human(false)).unwrap_or(state.current as usize) as u8)
            }
            Backend::Local { state, .. } => Some(state.current),
            Backend::Net(n) => n.me,
        }
    }

    pub fn is_local(&self) -> bool {
        matches!(self, Backend::Local { .. })
    }

    pub fn net(&self) -> Option<&NetClient> {
        match self {
            Backend::Net(n) => Some(n),
            _ => None,
        }
    }

    pub fn status(&self) -> &str {
        match self {
            Backend::Local { .. } => "",
            Backend::Net(n) => &n.status,
        }
    }

    pub fn send(&mut self, cmd: Command) {
        match self {
            Backend::Local { state, view, inbox, .. } => {
                // в реальном времени командует тот, кто за компьютером (первый человек)
                let p = if state.is_realtime() { state.players.iter().position(|p| !p.ai).unwrap_or(0) as u8 } else { state.current };
                inbox.push(match state.apply(p, &cmd) {
                    Ok(mut ev) => {
                        ev.extend(state.run_ai());
                        Feedback::Events(ev)
                    }
                    Err(e) => Feedback::Error(e),
                });
                **view = state.projected(state.current).into_view(state.current);
            }
            Backend::Net(n) => n.send(ClientMsg::Command(cmd)),
        }
    }

    /// Перекрасить державы (палитра для дальтоников) — только то, что видит игрок.
    pub fn recolor(&mut self, pal: &[[u8; 3]]) {
        let st = match self {
            Backend::Local { view, .. } => Some(&mut **view),
            Backend::Net(n) => n.state.as_mut(),
        };
        if let Some(st) = st {
            for (i, p) in st.players.iter_mut().enumerate() {
                if let Some(c) = pal.get(i) {
                    p.color = *c;
                }
            }
        }
    }

    /// Скорость времени (реальный режим, только локально).
    pub fn speed(&self) -> Option<f32> {
        match self {
            Backend::Local { state, speed, .. } if state.is_realtime() => Some(*speed),
            _ => None,
        }
    }

    pub fn set_speed(&mut self, v: f32) {
        if let Backend::Local { speed, .. } = self {
            *speed = v;
        }
    }

    /// Сетевая игра в реальном времени: попросить паузу или продолжить.
    pub fn request_pause(&mut self, on: bool) {
        if let Backend::Net(nc) = self {
            nc.send(ClientMsg::Pause(on));
        }
    }

    /// Хост меняет число ботов в лобби.
    pub fn set_bots(&mut self, n: usize) {
        if let Backend::Net(nc) = self {
            nc.send(ClientMsg::SetBots(n));
        }
    }

    /// Хост начинает сетевую игру.
    pub fn start_game(&mut self) {
        if let Backend::Net(n) = self {
            n.send(ClientMsg::Start);
        }
    }

    pub fn poll(&mut self) -> Vec<Feedback> {
        match self {
            Backend::Local { state, view, inbox, speed } => {
                if state.is_realtime() && *speed > 0.0 {
                    let ev = state.tick(macroquad::time::get_frame_time() * *speed);
                    if !ev.is_empty() {
                        inbox.push(Feedback::Events(ev));
                    }
                    let me = state.players.iter().position(|p| !p.ai).unwrap_or(0) as u8;
                    **view = state.projected(me).into_view(me);
                }
                std::mem::take(inbox)
            }
            Backend::Net(n) => {
                if n.retry_at.is_some_and(|t| std::time::Instant::now() >= t) {
                    n.retry_at = None;
                    n.attempts += 1;
                    n.status = format!("Переподключение к {} (попытка {})…", n.addr, n.attempts);
                    n.rx = spawn_conn(n.addr.clone(), n.name.clone(), n.token.clone(), n.password.clone(), n.spectate);
                }
                let mut queue: Vec<NetIn> = Vec::new();
                while let Ok(msg) = n.rx.try_recv() {
                    queue.push(msg);
                }
                let mut i = 0;
                while i < queue.len() {
                    let msg = std::mem::replace(&mut queue[i], NetIn::Lost(String::new()));
                    i += 1;
                    match msg {
                        // сжатый снимок — распаковать и обработать как обычное сообщение
                        NetIn::Msg(ServerMsg::Packed(data)) => match buildastrat_core::protocol::unpack(&data) {
                            Ok(m) => queue.insert(i, NetIn::Msg(m)),
                            Err(e) => n.inbox.push(Feedback::Error(format!("Ошибка данных от сервера: {e}"))),
                        },
                        NetIn::Msg(ServerMsg::Paused { by, on }) => {
                            n.paused = on;
                            n.inbox.push(Feedback::Info(if on { format!("{by} поставил игру на паузу") } else { format!("{by} продолжил игру") }));
                        }
                        NetIn::Connected(w) => {
                            n.writer = Some(w);
                            if !n.reconnecting {
                                n.status = "Подключено, ожидание лобби…".into();
                                for m in std::mem::take(&mut n.pending) {
                                    n.send(m);
                                }
                            }
                        }
                        NetIn::Msg(ServerMsg::Lobby { players, ai, max, host, seats, info }) => {
                            n.status = format!("В лобби {}/{}", players.len(), max);
                            n.lobby = Some(LobbyInfo { players, ai, max, host, seats, info });
                        }
                        NetIn::Msg(ServerMsg::Welcome { you, token }) => {
                            n.me = Some(you);
                            n.token = Some(token);
                            if n.reconnecting {
                                n.reconnecting = false;
                                n.attempts = 0;
                                n.status = "Соединение восстановлено".into();
                                n.inbox.push(Feedback::Info("Соединение восстановлено".into()));
                                // команды, отданные во время обрыва, могли устареть — не отправляем
                                n.pending.clear();
                            }
                        }
                        NetIn::Msg(ServerMsg::Snapshot(s)) => n.state = Some(*s),
                        NetIn::Msg(ServerMsg::Events(ev)) => n.inbox.push(Feedback::Events(ev)),
                        NetIn::Msg(ServerMsg::Units { clock, turn, units }) => {
                            if let Some(st) = &mut n.state {
                                st.units = units.into_iter().map(|u| (u.id, u)).collect();
                                st.clock = clock;
                                st.turn = turn;
                                st.version += 1;
                            }
                        }
                        NetIn::Msg(ServerMsg::Rejected(e)) => n.inbox.push(Feedback::Error(e)),
                        NetIn::Lost(e) => {
                            n.writer = None;
                            if n.state.is_some() {
                                // в игре — пытаемся вернуться на своё место
                                if !n.reconnecting {
                                    n.inbox.push(Feedback::Error(format!("Связь с сервером потеряна: {e}")));
                                }
                                n.reconnecting = true;
                                n.status = format!("Нет связи ({e}). Повтор через 3 с…");
                                n.retry_at = Some(std::time::Instant::now() + Duration::from_secs(3));
                            } else {
                                n.lost = true;
                                n.status = e.clone();
                                n.inbox.push(Feedback::Error(e));
                            }
                        }
                    }
                }
                std::mem::take(&mut n.inbox)
            }
        }
    }
}

fn spawn_conn(addr: String, name: String, token: Option<String>, password: String, spectate: bool) -> Receiver<NetIn> {
    let (tx, rx) = channel();
    let hello = ClientMsg::Hello { name, protocol: PROTOCOL_VERSION, token, rules: buildastrat_core::protocol::rules_fingerprint(), spectate };
    thread::spawn(move || {
        let stream = (|| {
            let sa = addr.to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or("адрес не найден")?;
            let s = TcpStream::connect_timeout(&sa, Duration::from_secs(6)).map_err(|e| e.to_string())?;
            s.set_nodelay(true).ok();
            Ok::<_, String>(s)
        })();
        let stream = match stream {
            Ok(s) => s,
            Err(e) => {
                let _ = tx.send(NetIn::Lost(format!("не удалось подключиться к {addr}: {e}")));
                return;
            }
        };
        // зашифрованный канал (Noise); пароль комнаты проверяется здесь
        let (mut w, mut r) = match secure::connect(stream, &password, PROTOCOL_VERSION) {
            Ok(x) => x,
            Err(e) => {
                let _ = tx.send(NetIn::Lost(e.to_string()));
                return;
            }
        };
        if w.send_json(&hello).is_err() {
            let _ = tx.send(NetIn::Lost("сервер закрыл соединение".into()));
            return;
        }
        let _ = tx.send(NetIn::Connected(w));
        loop {
            match r.recv_json::<ServerMsg>() {
                Ok(m) => {
                    if tx.send(NetIn::Msg(m)).is_err() {
                        return;
                    }
                }
                Err(e) => {
                    let msg = if e.kind() == std::io::ErrorKind::UnexpectedEof { "сервер закрыл соединение".to_string() } else { e.to_string() };
                    let _ = tx.send(NetIn::Lost(msg));
                    return;
                }
            }
        }
    });
    rx
}

impl NetClient {
    fn send(&mut self, m: ClientMsg) {
        match &mut self.writer {
            Some(w) => {
                if let Err(e) = w.send_json(&m) {
                    self.inbox.push(Feedback::Error(format!("Ошибка сети: {e}")));
                }
            }
            None => self.pending.push(m),
        }
    }
}

impl Drop for NetClient {
    fn drop(&mut self) {
        // закрыть сокет, чтобы поток чтения и сервер узнали об уходе
        if let Some(w) = &self.writer {
            w.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use buildastrat_server::{start, ServerConfig};

    fn pump(b: &mut Backend, secs: u64, until: impl Fn(&Backend) -> bool) -> bool {
        let end = std::time::Instant::now() + Duration::from_secs(secs);
        while std::time::Instant::now() < end {
            b.poll();
            if until(b) {
                return true;
            }
            thread::sleep(Duration::from_millis(20));
        }
        false
    }

    #[test]
    fn client_reconnects_after_drop() {
        let srv = start(ServerConfig { port: 0, max_humans: 2, auto_start: true, log: false, password: "пароль".into(), ..Default::default() }).unwrap();
        let addr = format!("127.0.0.1:{}", srv.port);
        let mut a = Backend::connect(&addr, "Аня", "пароль");
        let mut b = Backend::connect(&addr, "Боря", "пароль");
        assert!(pump(&mut a, 10, |x| x.state().is_some()));
        assert!(pump(&mut b, 10, |x| x.state().is_some() && x.viewer().is_some()));
        // подключения асинхронные — места могут достаться в любом порядке
        let pb = b.viewer().unwrap() as usize;

        // обрыв связи у Бори
        if let Backend::Net(n) = &b {
            n.writer.as_ref().unwrap().shutdown();
        }
        assert!(pump(&mut b, 5, |x| x.net().is_some_and(|n| n.reconnecting)), "клиент должен заметить обрыв");
        assert!(pump(&mut a, 5, |x| x.state().is_some_and(|s| s.players[pb].away)));
        // через ~3 с клиент сам вернётся на своё место
        assert!(pump(&mut b, 10, |x| x.net().is_some_and(|n| !n.reconnecting)), "клиент должен переподключиться");
        assert_eq!(b.viewer(), Some(pb as u8));
        assert!(pump(&mut a, 5, |x| x.state().is_some_and(|s| !s.players[pb].away)));
    }
}
