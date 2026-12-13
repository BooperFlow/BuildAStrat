//! Источник состояния игры: локальная партия (hotseat) или сетевой сервер.
//! UI работает с обоими одинаково — через `send(Command)` и `poll()`.

use buildastrat_core::protocol::{decode, encode, ClientMsg, ServerMsg, PROTOCOL_VERSION};
use buildastrat_core::{Command, GameConfig, GameEvent, GameState};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::mpsc::{channel, Receiver};
use std::thread;

pub enum Feedback {
    Events(Vec<GameEvent>),
    Error(String),
}

pub struct NetClient {
    state: Option<GameState>,
    me: Option<u8>,
    writer: TcpStream,
    rx: Receiver<Result<ServerMsg, String>>,
    pub status: String,
    inbox: Vec<Feedback>,
}

pub enum Backend {
    Local { state: Box<GameState>, inbox: Vec<Feedback> },
    Net(NetClient),
}

impl Backend {
    pub fn local(cfg: &GameConfig) -> Self {
        Backend::Local { state: Box::new(GameState::new(cfg)), inbox: Vec::new() }
    }

    pub fn connect(addr: &str, name: &str) -> Result<Self, String> {
        let stream = TcpStream::connect(addr).map_err(|e| format!("Не удалось подключиться к {addr}: {e}"))?;
        stream.set_nodelay(true).ok();
        let mut writer = stream.try_clone().map_err(|e| e.to_string())?;
        writer
            .write_all(encode(&ClientMsg::Hello { name: name.to_string(), protocol: PROTOCOL_VERSION }).as_bytes())
            .map_err(|e| e.to_string())?;
        let (tx, rx) = channel();
        thread::spawn(move || {
            for line in BufReader::new(stream).lines() {
                let msg = match line {
                    Ok(l) => decode::<ServerMsg>(&l),
                    Err(e) => Err(e.to_string()),
                };
                let stop = msg.is_err();
                if tx.send(msg).is_err() || stop {
                    return;
                }
            }
            let _ = tx.send(Err("Сервер закрыл соединение".into()));
        });
        Ok(Backend::Net(NetClient { state: None, me: None, writer, rx, status: format!("Подключено к {addr}, ожидание…"), inbox: Vec::new() }))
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

    /// Только для отладочной сцены (BUILDASTRAT_SCREENSHOT).
    pub fn local_state_mut(&mut self) -> Option<&mut GameState> {
        match self {
            Backend::Local { state, .. } => Some(state),
            Backend::Net(_) => None,
        }
    }

    pub fn is_local(&self) -> bool {
        matches!(self, Backend::Local { .. })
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
                    Ok(ev) => Feedback::Events(ev),
                    Err(e) => Feedback::Error(e),
                });
            }
            Backend::Net(n) => {
                if let Err(e) = n.writer.write_all(encode(&ClientMsg::Command(cmd)).as_bytes()) {
                    n.inbox.push(Feedback::Error(format!("Ошибка сети: {e}")));
                }
            }
        }
    }

    pub fn poll(&mut self) -> Vec<Feedback> {
        match self {
            Backend::Local { inbox, .. } => std::mem::take(inbox),
            Backend::Net(n) => {
                while let Ok(msg) = n.rx.try_recv() {
                    match msg {
                        Ok(ServerMsg::Lobby { joined, needed }) => {
                            n.status = format!("Игроки {}/{}: {}", joined.len(), needed, joined.join(", "));
                        }
                        Ok(ServerMsg::Welcome { you }) => n.me = Some(you),
                        Ok(ServerMsg::Snapshot(s)) => n.state = Some(*s),
                        Ok(ServerMsg::Events(ev)) => n.inbox.push(Feedback::Events(ev)),
                        Ok(ServerMsg::Rejected(e)) => n.inbox.push(Feedback::Error(e)),
                        Err(e) => {
                            n.status = format!("Соединение потеряно: {e}");
                            n.inbox.push(Feedback::Error(n.status.clone()));
                        }
                    }
                }
                std::mem::take(&mut n.inbox)
            }
        }
    }
}
