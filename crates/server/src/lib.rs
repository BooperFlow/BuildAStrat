//! Авторитетный сервер BuildAStrat.
//!
//! Работает и отдельной программой (`buildastrat-server`), и внутри игры
//! (кнопка «Создать сервер»). Клиенты присылают команды, сервер проверяет их
//! ядром и рассылает всем снимок состояния. Свободные места занимает ИИ,
//! отключившегося игрока подхватывает компьютер.

use buildastrat_core::protocol::{decode, encode, ClientMsg, ServerMsg, PROTOCOL_VERSION};
use buildastrat_core::{GameConfig, GameEvent, GameState, MapSize, PlayerSetup};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub port: u16,
    /// Мест для людей (1–4).
    pub max_humans: usize,
    /// Сколько компьютерных игроков добавить.
    pub ai: usize,
    pub seed: u64,
    pub map: MapSize,
    /// Начать автоматически, когда места заполнены.
    pub auto_start: bool,
    pub log: bool,
}

impl Default for ServerConfig {
    fn default() -> Self {
        ServerConfig { port: buildastrat_core::protocol::DEFAULT_PORT, max_humans: 2, ai: 0, seed: 2026, map: MapSize::Medium, auto_start: true, log: true }
    }
}

enum Ev {
    Join(TcpStream, String, BufReader<TcpStream>),
    Msg(usize, ClientMsg),
    Gone(usize),
    Stop,
}

struct Conn {
    writer: TcpStream,
    name: String,
    alive: bool,
    pid: Option<u8>,
}

/// Запущенный сервер. При уничтожении останавливается.
pub struct ServerHandle {
    pub port: u16,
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
        // разбудить accept()
        let _ = TcpStream::connect_timeout(&([127, 0, 0, 1], self.port).into(), Duration::from_millis(300));
    }

    /// Ждать завершения (для отдельной программы).
    pub fn join(mut self) {
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        if self.thread.is_some() {
            self.stop();
        }
    }
}

fn send(w: &mut TcpStream, msg: &ServerMsg) {
    let _ = w.write_all(encode(msg).as_bytes());
}

/// Открыть порт и запустить сервер в фоне.
pub fn start(cfg: ServerConfig) -> std::io::Result<ServerHandle> {
    let listener = TcpListener::bind(("0.0.0.0", cfg.port))?;
    let port = listener.local_addr()?.port();
    let (tx, rx) = channel::<Ev>();
    let stop = Arc::new(AtomicBool::new(false));

    {
        let (tx, stop) = (tx.clone(), stop.clone());
        thread::spawn(move || {
            for stream in listener.incoming() {
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let tx = tx.clone();
                thread::spawn(move || handshake(stream, tx));
            }
        });
    }

    let log = cfg.log;
    let tx_loop = tx.clone();
    let thread = thread::spawn(move || {
        let tx = tx_loop;
        let mut conns: Vec<Conn> = Vec::new();
        let mut state: Option<GameState> = None;
        let say = |m: String| {
            if log {
                println!("{m}");
            }
        };
        while let Ok(ev) = rx.recv() {
            match ev {
                Ev::Stop => break,
                Ev::Join(mut writer, name, reader) => {
                    let alive = conns.iter().filter(|c| c.alive).count();
                    if state.is_some() {
                        send(&mut writer, &ServerMsg::Rejected("Игра уже идёт".into()));
                        continue;
                    }
                    if alive >= cfg.max_humans {
                        send(&mut writer, &ServerMsg::Rejected("Свободных мест нет".into()));
                        continue;
                    }
                    let idx = conns.len();
                    say(format!("Подключился «{name}»"));
                    conns.push(Conn { writer, name, alive: true, pid: None });
                    let tx = tx.clone();
                    thread::spawn(move || {
                        for line in reader.lines() {
                            let Ok(l) = line else { break };
                            if let Ok(m) = decode::<ClientMsg>(&l) {
                                if tx.send(Ev::Msg(idx, m)).is_err() {
                                    return;
                                }
                            }
                        }
                        let _ = tx.send(Ev::Gone(idx));
                    });
                    broadcast_lobby(&mut conns, &cfg);
                    if cfg.auto_start && conns.iter().filter(|c| c.alive).count() >= cfg.max_humans {
                        state = Some(begin(&mut conns, &cfg));
                        say("Игра началась".into());
                    }
                }
                Ev::Msg(idx, ClientMsg::Start) => {
                    let host = conns.iter().position(|c| c.alive);
                    if state.is_none() && host == Some(idx) {
                        state = Some(begin(&mut conns, &cfg));
                        say("Хост начал игру".into());
                    }
                }
                Ev::Msg(idx, ClientMsg::Command(cmd)) => {
                    let (Some(st), Some(pid)) = (state.as_mut(), conns[idx].pid) else { continue };
                    match st.apply(pid, &cmd) {
                        Ok(mut events) => {
                            events.extend(st.run_ai());
                            publish(&mut conns, st, events);
                        }
                        Err(e) => send(&mut conns[idx].writer, &ServerMsg::Rejected(e)),
                    }
                }
                Ev::Msg(_, ClientMsg::Hello { .. }) => {}
                Ev::Gone(idx) => {
                    conns[idx].alive = false;
                    say(format!("Отключился «{}»", conns[idx].name));
                    match (state.as_mut(), conns[idx].pid) {
                        (Some(st), Some(pid)) => {
                            st.players[pid as usize].ai = true;
                            let mut events = vec![GameEvent::PlayerLeft { player: pid }];
                            events.extend(st.run_ai());
                            publish(&mut conns, st, events);
                        }
                        _ => broadcast_lobby(&mut conns, &cfg),
                    }
                    if conns.iter().all(|c| !c.alive) && state.is_some() {
                        say("Все игроки вышли, сервер остановлен".into());
                        break;
                    }
                }
            }
        }
        for c in conns.iter_mut() {
            let _ = c.writer.shutdown(std::net::Shutdown::Both);
        }
    });

    Ok(ServerHandle { port, tx, stop, thread: Some(thread) })
}

fn handshake(stream: TcpStream, tx: Sender<Ev>) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let Ok(read) = stream.try_clone() else { return };
    let mut reader = BufReader::new(read);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let mut w = stream;
    match decode::<ClientMsg>(&line) {
        Ok(ClientMsg::Hello { name, protocol }) if protocol == PROTOCOL_VERSION => {
            let _ = w.set_read_timeout(None);
            let name: String = name.trim().chars().take(24).collect();
            let name = if name.is_empty() { "Игрок".to_string() } else { name };
            let _ = tx.send(Ev::Join(w, name, reader));
        }
        Ok(ClientMsg::Hello { .. }) => send(&mut w, &ServerMsg::Rejected("Разные версии игры — обновитесь".into())),
        _ => {}
    }
}

fn broadcast_lobby(conns: &mut [Conn], cfg: &ServerConfig) {
    let players: Vec<String> = conns.iter().filter(|c| c.alive).map(|c| c.name.clone()).collect();
    let host = conns.iter().position(|c| c.alive);
    for (i, c) in conns.iter_mut().enumerate().filter(|(_, c)| c.alive) {
        let msg = ServerMsg::Lobby { players: players.clone(), ai: cfg.ai, max: cfg.max_humans, host: host == Some(i) };
        send(&mut c.writer, &msg);
    }
}

fn begin(conns: &mut [Conn], cfg: &ServerConfig) -> GameState {
    let mut setups = Vec::new();
    for c in conns.iter_mut().filter(|c| c.alive) {
        c.pid = Some(setups.len() as u8);
        setups.push(PlayerSetup::human(c.name.clone()));
    }
    for i in 0..cfg.ai {
        if setups.len() >= buildastrat_core::state::MAX_PLAYERS {
            break;
        }
        setups.push(PlayerSetup::ai(format!("Компьютер {}", i + 1)));
    }
    let mut st = GameState::new(&GameConfig::new(cfg.map, cfg.seed, setups));
    let events = st.run_ai();
    for c in conns.iter_mut().filter(|c| c.alive) {
        send(&mut c.writer, &ServerMsg::Welcome { you: c.pid.unwrap() });
    }
    publish(conns, &st, events);
    st
}

fn publish(conns: &mut [Conn], st: &GameState, events: Vec<GameEvent>) {
    let snap = ServerMsg::Snapshot(Box::new(st.clone()));
    let ev = ServerMsg::Events(events);
    for c in conns.iter_mut().filter(|c| c.alive) {
        send(&mut c.writer, &snap);
        send(&mut c.writer, &ev);
    }
}
