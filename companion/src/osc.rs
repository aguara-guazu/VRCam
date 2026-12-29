//! Minimal OSC to talk to VRChat: messages with integers, floats, booleans
//! and strings, and incoming bundles.
//!
//! VRChat listens on port 9000 and sends on 9001 by default. Avatar
//! parameters live at `/avatar/parameters/<name>`.

use crate::t;
use std::io;
use std::net::{SocketAddr, UdpSocket};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Int(i32),
    Float(f32),
    Bool(bool),
    Str(String),
}

impl Arg {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Arg::Bool(b) => Some(*b),
            Arg::Int(i) => Some(*i != 0),
            Arg::Float(f) => Some(*f > 0.5),
            Arg::Str(_) => None,
        }
    }

    pub fn as_f32(&self) -> Option<f32> {
        match self {
            Arg::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
            Arg::Int(i) => Some(*i as f32),
            Arg::Float(f) => Some(*f),
            Arg::Str(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    pub addr: String,
    pub args: Vec<Arg>,
}

impl Message {
    pub fn new(addr: &str, arg: Arg) -> Message {
        Message { addr: addr.to_string(), args: vec![arg] }
    }
}

fn push_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
    out.push(0);
    while out.len() % 4 != 0 {
        out.push(0);
    }
}

pub fn encode(msg: &Message) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    push_str(&mut out, &msg.addr);
    let mut tags = String::from(",");
    for a in &msg.args {
        tags.push(match a {
            Arg::Int(_) => 'i',
            Arg::Float(_) => 'f',
            Arg::Bool(true) => 'T',
            Arg::Bool(false) => 'F',
            Arg::Str(_) => 's',
        });
    }
    push_str(&mut out, &tags);
    for a in &msg.args {
        match a {
            Arg::Int(i) => out.extend_from_slice(&i.to_be_bytes()),
            Arg::Float(f) => out.extend_from_slice(&f.to_be_bytes()),
            Arg::Bool(_) => {}
            Arg::Str(s) => push_str(&mut out, s),
        }
    }
    out
}

/// Several messages in one packet: whoever receives them applies them together.
pub fn encode_bundle(messages: &[Message]) -> Vec<u8> {
    // The time 1 means "right away".
    let mut out = b"#bundle\0\0\0\0\0\0\0\0\x01".to_vec();
    for message in messages {
        let body = encode(message);
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(&body);
    }
    out
}

fn read_str(buf: &[u8], at: &mut usize) -> Option<String> {
    let rest = buf.get(*at..)?;
    let end = rest.iter().position(|&b| b == 0)?;
    let s = String::from_utf8_lossy(&rest[..end]).into_owned();
    *at += (end + 4) & !3;
    Some(s)
}

fn decode_message(buf: &[u8], out: &mut Vec<Message>) {
    let mut at = 0usize;
    let Some(addr) = read_str(buf, &mut at) else { return };
    let Some(tags) = read_str(buf, &mut at) else { return };
    if !tags.starts_with(',') {
        return;
    }
    let mut args = Vec::new();
    for t in tags.chars().skip(1) {
        match t {
            'i' => {
                let Some(b) = buf.get(at..at + 4) else { return };
                args.push(Arg::Int(i32::from_be_bytes([b[0], b[1], b[2], b[3]])));
                at += 4;
            }
            'f' => {
                let Some(b) = buf.get(at..at + 4) else { return };
                args.push(Arg::Float(f32::from_be_bytes([b[0], b[1], b[2], b[3]])));
                at += 4;
            }
            'T' => args.push(Arg::Bool(true)),
            'F' => args.push(Arg::Bool(false)),
            's' => {
                let Some(s) = read_str(buf, &mut at) else { return };
                args.push(Arg::Str(s));
            }
            // Unknown type: its size cannot be known, the message is dropped.
            _ => return,
        }
    }
    out.push(Message { addr, args });
}

/// Decodes a packet: a single message or a bundle with several.
pub fn decode(buf: &[u8], out: &mut Vec<Message>) {
    if buf.starts_with(b"#bundle\0") {
        let mut at = 16usize; // marker + time tag
        while at + 4 <= buf.len() {
            let len = u32::from_be_bytes([buf[at], buf[at + 1], buf[at + 2], buf[at + 3]]) as usize;
            at += 4;
            let Some(inner) = buf.get(at..at + len) else { return };
            decode(inner, out);
            at += len;
        }
    } else {
        decode_message(buf, out);
    }
}

/// OSC link with VRChat: a port to listen on and a target to send to.
pub struct Link {
    socket: UdpSocket,
    target: SocketAddr,
    buf: Vec<u8>,
}

impl Link {
    pub fn open(listen: &str, target: &str) -> io::Result<Link> {
        let socket = UdpSocket::bind(listen)?;
        socket.set_nonblocking(true)?;
        let target = target
            .parse()
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, t!("invalid OSC target: {e}", "destino OSC inválido: {e}", "OSCの送信先が正しくありません: {e}")))?;
        Ok(Link { socket, target, buf: vec![0u8; 65536] })
    }

    pub fn send(&self, msg: &Message) -> io::Result<()> {
        self.send_to(msg, self.target)
    }

    /// Sends to a target other than the one in `open`: with OSCQuery, VRChat advertises its own.
    pub fn send_to(&self, msg: &Message, target: SocketAddr) -> io::Result<()> {
        self.socket.send_to(&encode(msg), target).map(|_| ())
    }

    /// Port it listens on. Useful when "any" was requested (port 0).
    pub fn local_port(&self) -> io::Result<u16> {
        self.socket.local_addr().map(|a| a.port())
    }

    /// Returns without waiting everything that has arrived.
    pub fn poll(&mut self, out: &mut Vec<Message>) {
        while out.len() < 4096 {
            match self.socket.recv_from(&mut self.buf) {
                Ok((n, _)) => decode(&self.buf[..n], out),
                Err(_) => return,
            }
        }
    }

    /// Waits up to `timeout` for something to arrive. For diagnostic tools.
    pub fn wait(&mut self, timeout: Duration, out: &mut Vec<Message>) {
        let end = std::time::Instant::now() + timeout;
        loop {
            self.poll(out);
            if !out.is_empty() || std::time::Instant::now() >= end {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let m = Message {
            addr: "/avatar/parameters/VRCam/Page".into(),
            args: vec![Arg::Float(0.07), Arg::Int(-3), Arg::Bool(true), Arg::Bool(false), Arg::Str("hola".into())],
        };
        let b = encode(&m);
        assert_eq!(b.len() % 4, 0);
        let mut out = Vec::new();
        decode(&b, &mut out);
        assert_eq!(out, vec![m]);
    }

    #[test]
    fn known_bytes() {
        // "/a" + ",T": address and tags padded to multiples of four.
        let b = encode(&Message::new("/a", Arg::Bool(true)));
        assert_eq!(b, b"/a\0\0,T\0\0");
    }

    #[test]
    fn bundle() {
        let messages = vec![Message::new("/x", Arg::Int(1)), Message::new("/y", Arg::Float(2.0))];
        let b = encode_bundle(&messages);
        // The mark, the time and the size of the first one, which takes 12 bytes.
        assert_eq!(b[..20], *b"#bundle\0\0\0\0\0\0\0\0\x01\0\0\0\x0C");
        let mut out = Vec::new();
        decode(&b, &mut out);
        assert_eq!(out, messages);
    }

    #[test]
    fn truncated_input_is_ignored() {
        let b = encode(&Message::new("/avatar/parameters/X", Arg::Float(1.0)));
        let mut out = Vec::new();
        decode(&b[..b.len() - 2], &mut out);
        assert!(out.is_empty());
    }
}
