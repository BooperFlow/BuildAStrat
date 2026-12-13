//! Зашифрованный транспорт поверх TCP на протоколе Noise
//! (`Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s`, как в WireGuard).
//!
//! * Каждое соединение получает свежие ключи (X25519), весь трафик шифруется
//!   и аутентифицируется ChaCha20-Poly1305: подслушать или незаметно изменить
//!   ходы, токены переподключения и имена нельзя.
//! * Пароль комнаты превращается в общий ключ (PSK). Без верного пароля
//!   рукопожатие не проходит — посторонний не войдёт, а подменить хоста
//!   «посередине» без пароля нельзя. Без пароля канал всё равно зашифрован,
//!   но от активной подмены не защищён.
//! * Перед рукопожатием — открытая преамбула с версией протокола, чтобы
//!   разные версии игры получали понятную ошибку.

use blake2::{Blake2s256, Digest};
use serde::{de::DeserializeOwned, Serialize};
use snow::{Builder, StatelessTransportState};
use std::io::{self, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

const MAGIC: &[u8; 4] = b"BAS\x01";
const PATTERN: &str = "Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s";
/// Кусок открытого текста в одном Noise-сообщении (лимит Noise — 65535 с тегом).
const CHUNK: usize = 60_000;
/// Защита от переполнения памяти злонамеренным пиром.
pub const MAX_MESSAGE: usize = 32 << 20;
const TAG: usize = 16;

fn err(kind: io::ErrorKind, m: impl Into<String>) -> io::Error {
    io::Error::new(kind, m.into())
}

/// Ключ комнаты из пароля: соль + 100 000 раундов BLAKE2s (замедляет перебор).
pub fn room_key(password: &str) -> [u8; 32] {
    let pw = password.trim().as_bytes();
    let mut k = Blake2s256::new().chain_update(b"BuildAStrat room key v1\0").chain_update(pw).finalize();
    for _ in 0..100_000 {
        k = Blake2s256::new().chain_update(k).chain_update(pw).finalize();
    }
    k.into()
}

fn write_frame(s: &mut impl Write, data: &[u8]) -> io::Result<()> {
    let mut b = Vec::with_capacity(data.len() + 2);
    b.extend_from_slice(&(data.len() as u16).to_be_bytes());
    b.extend_from_slice(data);
    s.write_all(&b)
}

fn read_frame(s: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut len = [0u8; 2];
    s.read_exact(&mut len)?;
    let mut buf = vec![0u8; u16::from_be_bytes(len) as usize];
    s.read_exact(&mut buf)?;
    Ok(buf)
}

pub struct SecureWriter {
    stream: TcpStream,
    st: Arc<StatelessTransportState>,
    nonce: u64,
}

pub struct SecureReader {
    stream: BufReader<TcpStream>,
    st: Arc<StatelessTransportState>,
    nonce: u64,
}

impl SecureWriter {
    pub fn send(&mut self, data: &[u8]) -> io::Result<()> {
        let chunks: Vec<&[u8]> = if data.is_empty() { vec![&[][..]] } else { data.chunks(CHUNK).collect() };
        let mut out = Vec::with_capacity(data.len() + chunks.len() * (3 + TAG));
        let mut ct = vec![0u8; CHUNK + 1 + TAG];
        for (i, c) in chunks.iter().enumerate() {
            let mut pt = Vec::with_capacity(c.len() + 1);
            pt.push(u8::from(i + 1 < chunks.len())); // 1 — продолжение следует
            pt.extend_from_slice(c);
            let n = self.st.write_message(self.nonce, &pt, &mut ct).map_err(|e| err(io::ErrorKind::Other, e.to_string()))?;
            self.nonce += 1;
            out.extend_from_slice(&(n as u16).to_be_bytes());
            out.extend_from_slice(&ct[..n]);
        }
        self.stream.write_all(&out)
    }

    pub fn send_json<T: Serialize>(&mut self, msg: &T) -> io::Result<()> {
        let data = serde_json::to_vec(msg).map_err(|e| err(io::ErrorKind::InvalidData, e.to_string()))?;
        self.send(&data)
    }

    pub fn shutdown(&self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

impl SecureReader {
    pub fn recv(&mut self) -> io::Result<Vec<u8>> {
        let mut msg = Vec::new();
        loop {
            let ct = read_frame(&mut self.stream)?;
            let mut pt = vec![0u8; ct.len()];
            let n = self
                .st
                .read_message(self.nonce, &ct, &mut pt)
                .map_err(|_| err(io::ErrorKind::InvalidData, "повреждённое или подделанное сообщение"))?;
            self.nonce += 1;
            if n == 0 {
                return Err(err(io::ErrorKind::InvalidData, "пустой блок"));
            }
            msg.extend_from_slice(&pt[1..n]);
            if msg.len() > MAX_MESSAGE {
                return Err(err(io::ErrorKind::InvalidData, "слишком большое сообщение"));
            }
            if pt[0] == 0 {
                return Ok(msg);
            }
        }
    }

    pub fn set_read_timeout(&self, t: Option<Duration>) -> io::Result<()> {
        self.stream.get_ref().set_read_timeout(t)
    }

    pub fn recv_json<T: DeserializeOwned>(&mut self) -> io::Result<T> {
        let data = self.recv()?;
        serde_json::from_slice(&data).map_err(|e| err(io::ErrorKind::InvalidData, e.to_string()))
    }
}

fn split(stream: TcpStream, st: StatelessTransportState) -> io::Result<(SecureWriter, SecureReader)> {
    stream.set_read_timeout(None)?;
    let st = Arc::new(st);
    let r = stream.try_clone()?;
    Ok((SecureWriter { stream, st: st.clone(), nonce: 0 }, SecureReader { stream: BufReader::new(r), st, nonce: 0 }))
}

/// Клиентская сторона: преамбула + рукопожатие.
pub fn connect(mut stream: TcpStream, password: &str, protocol: u32) -> io::Result<(SecureWriter, SecureReader)> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut pre = MAGIC.to_vec();
    pre.extend_from_slice(&protocol.to_be_bytes());
    stream.write_all(&pre)?;
    let mut status = [0u8; 1];
    stream.read_exact(&mut status).map_err(|_| err(io::ErrorKind::InvalidData, "это не сервер BuildAStrat"))?;
    if status[0] != 0 {
        return Err(err(io::ErrorKind::InvalidData, "на сервере другая версия игры — обновитесь"));
    }
    let key = room_key(password);
    let mut hs = Builder::new(PATTERN.parse().unwrap()).psk(0, &key).build_initiator().map_err(|e| err(io::ErrorKind::Other, e.to_string()))?;
    let mut buf = vec![0u8; 1024];
    let n = hs.write_message(&[], &mut buf).map_err(|e| err(io::ErrorKind::Other, e.to_string()))?;
    write_frame(&mut stream, &buf[..n])?;
    let reply = read_frame(&mut stream).map_err(|_| err(io::ErrorKind::PermissionDenied, "неверный пароль комнаты"))?;
    hs.read_message(&reply, &mut buf).map_err(|_| err(io::ErrorKind::PermissionDenied, "неверный пароль комнаты"))?;
    let st = hs.into_stateless_transport_mode().map_err(|e| err(io::ErrorKind::Other, e.to_string()))?;
    split(stream, st)
}

/// Серверная сторона: проверка преамбулы и рукопожатие.
pub fn accept(mut stream: TcpStream, key: &[u8; 32], protocol: u32) -> io::Result<(SecureWriter, SecureReader)> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut pre = [0u8; 8];
    stream.read_exact(&mut pre)?;
    if &pre[..4] != MAGIC {
        return Err(err(io::ErrorKind::InvalidData, "чужой протокол"));
    }
    if u32::from_be_bytes([pre[4], pre[5], pre[6], pre[7]]) != protocol {
        let _ = stream.write_all(&[1]);
        return Err(err(io::ErrorKind::InvalidData, "другая версия протокола"));
    }
    stream.write_all(&[0])?;
    let mut hs = Builder::new(PATTERN.parse().unwrap()).psk(0, key).build_responder().map_err(|e| err(io::ErrorKind::Other, e.to_string()))?;
    let mut buf = vec![0u8; 1024];
    let first = read_frame(&mut stream)?;
    hs.read_message(&first, &mut buf).map_err(|_| err(io::ErrorKind::PermissionDenied, "неверный пароль"))?;
    let n = hs.write_message(&[], &mut buf).map_err(|e| err(io::ErrorKind::Other, e.to_string()))?;
    write_frame(&mut stream, &buf[..n])?;
    let st = hs.into_stateless_transport_mode().map_err(|e| err(io::ErrorKind::Other, e.to_string()))?;
    split(stream, st)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn pair(server_pw: &str, client_pw: &str) -> (io::Result<(SecureWriter, SecureReader)>, io::Result<(SecureWriter, SecureReader)>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let key = room_key(server_pw);
        let t = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            accept(s, &key, 9)
        });
        let c = connect(TcpStream::connect(("127.0.0.1", port)).unwrap(), client_pw, 9);
        (t.join().unwrap(), c)
    }

    #[test]
    fn roundtrip_big_message_both_ways() {
        let (s, c) = pair("секрет", "секрет");
        let (mut sw, mut sr) = s.unwrap();
        let (mut cw, mut cr) = c.unwrap();
        let big: Vec<u8> = (0..250_000u32).map(|i| (i * 7) as u8).collect();
        sw.send(&big).unwrap();
        assert_eq!(cr.recv().unwrap(), big);
        cw.send(b"hello").unwrap();
        cw.send(b"").unwrap();
        assert_eq!(sr.recv().unwrap(), b"hello");
        assert_eq!(sr.recv().unwrap(), b"");
    }

    #[test]
    fn wrong_password_is_rejected() {
        let (s, c) = pair("верный", "неверный");
        assert!(s.is_err());
        assert_eq!(c.err().unwrap().kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn version_mismatch_is_reported() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let t = std::thread::spawn(move || accept(l.accept().unwrap().0, &room_key(""), 9));
        let c = connect(TcpStream::connect(("127.0.0.1", port)).unwrap(), "", 8);
        assert!(c.err().unwrap().to_string().contains("версия"));
        assert!(t.join().unwrap().is_err());
    }

    #[test]
    fn tampering_is_detected() {
        let (s, c) = pair("", "");
        let (mut sw, _) = s.unwrap();
        let (_, mut cr) = c.unwrap();
        // отправить шифротекст с испорченным байтом напрямую в сокет
        let mut ct = vec![0u8; 64];
        let n = sw.st.write_message(sw.nonce, b"\x00move", &mut ct).unwrap();
        ct[3] ^= 0x55;
        write_frame(&mut sw.stream, &ct[..n]).unwrap();
        assert!(cr.recv().is_err());
    }
}
