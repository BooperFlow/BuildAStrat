//! Сквозные тесты сервера через настоящие TCP-сокеты.

use buildastrat_core::protocol::{ClientMsg, ServerMsg, PROTOCOL_VERSION};
use buildastrat_core::{Command, GameConfig, GameState, PlayerSetup};
use buildastrat_server::secure::{self, SecureReader, SecureWriter};
use buildastrat_server::{start, ServerConfig};
use std::net::TcpStream;
use std::time::Duration;

struct Client {
    w: SecureWriter,
    r: SecureReader,
}

impl Client {
    fn join(port: u16, name: &str, token: Option<String>) -> Client {
        Self::join_pw(port, name, token, "").unwrap()
    }
    fn join_pw(port: u16, name: &str, token: Option<String>, pw: &str) -> std::io::Result<Client> {
        let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (w, r) = secure::connect(s, pw, PROTOCOL_VERSION)?;
        r.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut c = Client { w, r };
        c.send(ClientMsg::Hello { name: name.into(), protocol: PROTOCOL_VERSION, token, rules: buildastrat_core::protocol::rules_fingerprint(), spectate: false });
        Ok(c)
    }
    fn send(&mut self, m: ClientMsg) {
        self.w.send_json(&m).unwrap();
    }
    fn next(&mut self) -> ServerMsg {
        match self.r.recv_json().unwrap() {
            ServerMsg::Packed(p) => buildastrat_core::protocol::unpack(&p).unwrap(),
            m => m,
        }
    }
    fn welcome(&mut self) -> (u8, String) {
        loop {
            if let ServerMsg::Welcome { you, token } = self.next() {
                return (you, token);
            }
        }
    }
    fn snapshot_where(&mut self, f: impl Fn(&GameState) -> bool) -> GameState {
        loop {
            if let ServerMsg::Snapshot(s) = self.next() {
                if f(&s) {
                    return *s;
                }
            }
        }
    }
    /// Дождаться сообщения лобби (подключение принято).
    fn lobby(&mut self) {
        loop {
            if let ServerMsg::Lobby { .. } = self.next() {
                return;
            }
        }
    }
    fn rejected(&mut self) -> String {
        loop {
            match self.next() {
                ServerMsg::Rejected(e) => return e,
                _ => continue,
            }
        }
    }
    fn close(self) {
        self.w.shutdown();
    }
}

fn cfg(port: u16) -> ServerConfig {
    ServerConfig { port, max_humans: 2, ai: 0, auto_start: true, log: false, ..Default::default() }
}

#[test]
fn fog_filtering_and_reconnect() {
    let srv = start(cfg(0)).unwrap();
    let port = srv.port;
    let mut a = Client::join(port, "Аня", None);
    a.lobby();
    let mut b = Client::join(port, "Боря", None);
    let (pa, _) = a.welcome();
    let (pb, tok_b) = b.welcome();
    assert_eq!((pa, pb), (0, 1));

    // туман: Аня не видит юнитов и денег Бори
    let sa = a.snapshot_where(|_| true);
    assert!(sa.units.values().all(|u| u.owner == 0), "враги должны быть скрыты");
    assert_eq!(sa.players[1].money, 0);
    let full = srv.snapshot().unwrap();
    assert!(full.units.values().any(|u| u.owner == 1));

    // Боря уходит в свой ход — за него играет ИИ, ход возвращается к Ане
    a.send(ClientMsg::Command(Command::EndTurn));
    a.snapshot_where(|s| s.current == 1);
    b.close();
    let s = a.snapshot_where(|s| s.current == 0 && s.turn == 2);
    assert!(s.players[1].away);

    // возврат по токену
    let mut b2 = Client::join(port, "кто угодно", Some(tok_b.clone()));
    let (pb2, tok2) = b2.welcome();
    assert_eq!((pb2, tok2), (1, tok_b));
    let s = a.snapshot_where(|s| !s.players[1].away);
    assert!(!s.players[1].away);

    // повторный уход и возврат по имени
    b2.close();
    a.snapshot_where(|s| s.players[1].away);
    let mut b3 = Client::join(port, "Боря", None);
    assert_eq!(b3.welcome().0, 1);

    // чужое имя во время игры — отказ с подсказкой
    let mut x = Client::join(port, "Чужак", None);
    assert!(x.rejected().contains("свободных мест нет"));
}

#[test]
fn continue_from_save_by_name() {
    let mut st = GameState::new(&GameConfig { players: vec![PlayerSetup::human("Аня"), PlayerSetup::human("Боря"), PlayerSetup::ai("ИИ")], ..GameConfig::default() });
    st.apply(0, &Command::EndTurn).unwrap();
    st.apply(1, &Command::EndTurn).unwrap();
    st.run_ai();
    let turn = st.turn;
    let srv = start(ServerConfig { port: 0, max_humans: 2, auto_start: false, log: false, load: Some(Box::new(st)), ..Default::default() }).unwrap();
    let port = srv.port;
    // Боря заходит первым (он хост), Аня — вторая
    let mut b = Client::join(port, "Боря", None);
    b.lobby();
    let mut a = Client::join(port, "аня", None);
    a.lobby();
    // посторонний не может занять место в сохранённой партии
    let mut x = Client::join(port, "Чужак", None);
    assert!(x.rejected().contains("сохранённой"));
    b.send(ClientMsg::Start);
    assert_eq!(b.welcome().0, 1, "Боря должен получить своё место из сохранения");
    assert_eq!(a.welcome().0, 0);
    let s = a.snapshot_where(|_| true);
    assert_eq!(s.turn, turn);
    assert!(s.players.iter().all(|p| !p.away));
}

#[test]
fn room_password_required() {
    let srv = start(ServerConfig { port: 0, password: "дача-42".into(), log: false, ..Default::default() }).unwrap();
    let wrong = Client::join_pw(srv.port, "Вор", None, "123");
    assert_eq!(wrong.err().unwrap().kind(), std::io::ErrorKind::PermissionDenied);
    let none = Client::join_pw(srv.port, "Вор", None, "");
    assert!(none.is_err());
    let mut ok = Client::join_pw(srv.port, "Аня", None, " дача-42 ").unwrap();
    ok.lobby();
}
