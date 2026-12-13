//! Источник состояния игры: локальная партия (с ИИ и/или hotseat) или сетевой сервер.
//! Интерфейс работает с обоими одинаково — через `send(Command)` и `poll()`.

use buildastrat_core::protocol::{decode, encode, ClientMsg, ServerMsg, DEFAULT_PORT, PROTOCOL_VERSION};
use buildastrat_core::{Command, GameConfig, GameEvent, GameState};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::mpsc::{channel, Receiver};
use std::thread;
use std::time::Duration;

pub enum Feedback {
    Events(Vec<GameEvent>),
    Error(String),
}

#[derive(Clone, Debug, Default)]
pub struct LobbyInfo {
    pub players: Vec<String>,
    pub ai: usize,
    pub max: usize,
    pub host: bool,
}

enum NetIn {
    Connected(TcpStream),
    Msg(ServerMsg),
    Lost(String),
}

pub struct NetClient {
    state: Option<GameState>,
    me: Option<u8>,
    writer: Option<TcpStream>,
    pending: Vec<ClientMsg>,
    rx: Receiver<NetIn>,
    pub status: String,
    pub lobby: Option<LobbyInfo>,
    pub lost: bool,
    inbox: Vec<Feedback>,
}

pub enum Backend {
    Local { state: Box<GameState>, inbox: Vec<Feedback> },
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
        Backend::Local { state, inbox: vec![Feedback::Events(ev)] }
    }

    /// Подключение идёт в фоне — интерфейс не зависает.
    pub fn connect(addr: &str, name: &str) -> Self {
        let addr = with_port(addr);
        let (tx, rx) = channel();
        let hello = ClientMsg::Hello { name: name.to_string(), protocol: PROTOCOL_VERSION };
        let a2 = addr.clone();
        thread::spawn(move || {
            let stream = (|| {
                let sa = a2.to_socket_addrs().map_err(|e| e.to_string())?.next().ok_or("адрес не найден")?;
                let s = TcpStream::connect_timeout(&sa, Duration::from_secs(6)).map_err(|e| e.to_string())?;
                s.set_nodelay(true).ok();
                Ok::<_, String>(s)
            })();
            let mut stream = match stream {
                Ok(s) => s,
                Err(e) => {
                    let _ = tx.send(NetIn::Lost(format!("Не удалось подключиться к {a2}: {e}")));
                    return;
                }
            };
            if stream.write_all(encode(&hello).as_bytes()).is_err() {
                let _ = tx.send(NetIn::Lost("Сервер закрыл соединение".into()));
                return;
            }
            let Ok(w) = stream.try_clone() else { return };
            let _ = tx.send(NetIn::Connected(w));
            for line in BufReader::new(stream).lines() {
                match line.map_err(|e| e.to_string()).and_then(|l| decode::<ServerMsg>(&l)) {
                    Ok(m) => {
                        if tx.send(NetIn::Msg(m)).is_err() {
                            return;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(NetIn::Lost(e));
                        return;
                    }
                }
            }
            let _ = tx.send(NetIn::Lost("Сервер закрыл соединение".into()));
        });
        Backend::Net(Box::new(NetClient {
            state: None,
            me: None,
            writer: None,
            pending: Vec::new(),
            rx,
            status: format!("Подключение к {addr}…"),
            lobby: None,
            lost: false,
            inbox: Vec::new(),
        }))
    }

    pub fn state(&self) -> Option<&GameState> {
        match self {
            Backend::Local { state, .. } => Some(state),
            Backend::Net(n) => n.state.as_ref(),
        }
    }

    /// От чьего лица показываем игру.
    pub fn viewer(&self) -> Option<u8> {
        match self {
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
            Backend::Local { state, inbox } => {
                let p = state.current;
                inbox.push(match state.apply(p, &cmd) {
                    Ok(mut ev) => {
                        ev.extend(state.run_ai());
                        Feedback::Events(ev)
                    }
                    Err(e) => Feedback::Error(e),
                });
            }
            Backend::Net(n) => n.send(ClientMsg::Command(cmd)),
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
            Backend::Local { inbox, .. } => std::mem::take(inbox),
            Backend::Net(n) => {
                while let Ok(msg) = n.rx.try_recv() {
                    match msg {
                        NetIn::Connected(w) => {
                            n.writer = Some(w);
                            n.status = "Подключено, ожидание лобби…".into();
                            for m in std::mem::take(&mut n.pending) {
                                n.send(m);
                            }
                        }
                        NetIn::Msg(ServerMsg::Lobby { players, ai, max, host }) => {
                            n.status = format!("В лобби {}/{}", players.len(), max);
                            n.lobby = Some(LobbyInfo { players, ai, max, host });
                        }
                        NetIn::Msg(ServerMsg::Welcome { you }) => n.me = Some(you),
                        NetIn::Msg(ServerMsg::Snapshot(s)) => n.state = Some(*s),
                        NetIn::Msg(ServerMsg::Events(ev)) => n.inbox.push(Feedback::Events(ev)),
                        NetIn::Msg(ServerMsg::Rejected(e)) => n.inbox.push(Feedback::Error(e)),
                        NetIn::Lost(e) => {
                            n.lost = true;
                            n.status = e.clone();
                            n.inbox.push(Feedback::Error(e));
                        }
                    }
                }
                std::mem::take(&mut n.inbox)
            }
        }
    }
}

impl NetClient {
    fn send(&mut self, m: ClientMsg) {
        match &mut self.writer {
            Some(w) => {
                if let Err(e) = w.write_all(encode(&m).as_bytes()) {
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
            let _ = w.shutdown(std::net::Shutdown::Both);
        }
    }
}
