//! Авторитетный сервер: ждёт N игроков, затем принимает команды только от того,
//! чей сейчас ход, проверяет их ядром и рассылает всем снимок состояния.
//!
//! Запуск: `buildastrat-server --port 7777 --players 2 --seed 42`

use buildastrat_core::protocol::{decode, encode, ClientMsg, ServerMsg, DEFAULT_PORT, PROTOCOL_VERSION};
use buildastrat_core::{GameConfig, GameState};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;

fn arg<T: std::str::FromStr>(name: &str, default: T) -> T {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn send(w: &mut TcpStream, msg: &ServerMsg) {
    let _ = w.write_all(encode(msg).as_bytes());
}

fn main() -> std::io::Result<()> {
    let port: u16 = arg("--port", DEFAULT_PORT);
    let players: usize = arg("--players", 2usize).clamp(1, 4);
    let seed: u64 = arg("--seed", 2026u64);
    let listener = TcpListener::bind(("0.0.0.0", port))?;
    println!("BuildAStrat сервер v{} на порту {port}, ждём игроков: {players}", env!("CARGO_PKG_VERSION"));

    let (tx, rx) = mpsc::channel::<(u8, Option<ClientMsg>)>();
    let mut writers: Vec<TcpStream> = Vec::new();
    let mut names: Vec<String> = Vec::new();

    while writers.len() < players {
        let (stream, addr) = listener.accept()?;
        stream.set_nodelay(true)?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let mut w = stream;
        let name = match decode::<ClientMsg>(&line) {
            Ok(ClientMsg::Hello { name, protocol }) if protocol == PROTOCOL_VERSION => name,
            Ok(ClientMsg::Hello { .. }) => {
                send(&mut w, &ServerMsg::Rejected("Несовместимая версия протокола — обновите игру".into()));
                continue;
            }
            _ => continue,
        };
        let pid = writers.len() as u8;
        println!("Игрок {pid} «{name}» подключился с {addr}");
        names.push(name);
        writers.push(w);
        let tx = tx.clone();
        thread::spawn(move || {
            for line in reader.lines() {
                match line {
                    Ok(l) => match decode::<ClientMsg>(&l) {
                        Ok(m) => {
                            let _ = tx.send((pid, Some(m)));
                        }
                        Err(e) => eprintln!("Плохое сообщение от {pid}: {e}"),
                    },
                    Err(_) => break,
                }
            }
            let _ = tx.send((pid, None));
        });
        let lobby = ServerMsg::Lobby { joined: names.clone(), needed: players };
        writers.iter_mut().for_each(|w| send(w, &lobby));
    }

    let mut state = GameState::new(&GameConfig { seed, players: names, ..GameConfig::default() });
    let snapshot = ServerMsg::Snapshot(Box::new(state.clone()));
    for (pid, w) in writers.iter_mut().enumerate() {
        send(w, &ServerMsg::Welcome { you: pid as u8 });
        send(w, &snapshot);
    }
    println!("Игра началась");

    while let Ok((pid, msg)) = rx.recv() {
        match msg {
            Some(ClientMsg::Command(cmd)) => match state.apply(pid, &cmd) {
                Ok(events) => {
                    let snap = ServerMsg::Snapshot(Box::new(state.clone()));
                    let ev = ServerMsg::Events(events);
                    for w in writers.iter_mut() {
                        send(w, &snap);
                        send(w, &ev);
                    }
                }
                Err(e) => send(&mut writers[pid as usize], &ServerMsg::Rejected(e)),
            },
            Some(ClientMsg::Hello { .. }) => {}
            None => println!("Игрок {pid} отключился"),
        }
    }
    Ok(())
}
