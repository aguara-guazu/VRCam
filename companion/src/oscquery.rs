//! OSCQuery: the app advertises itself on the local network and VRChat sends
//! its OSC messages to a port of the app's own, instead of depending on the
//! 9001 that every OSC application shares.
//!
//! What VRChat asks for (github.com/vrchat-community/osc/wiki/OSCQuery): an
//! `_oscjson._tcp` service advertised over mDNS that, over HTTP, delivers
//! `HOST_INFO` with the OSC port and an address tree containing something
//! VRChat knows how to send. With `/avatar` come `/avatar/change` and the
//! avatar parameters.
//!
//! The details of the format come from two implementations that work with
//! VRChat: the reference library (github.com/vrchat-community/vrc-oscquery-lib)
//! and `oyasumivr_oscquery` (github.com/Raphiiko/oyasumivr_oscquery). From the
//! first comes what VRChat looks at when discovering a service: a record with
//! the service name among the answers and, in the same message, the SRV (its
//! first label is the instance name and the rest has to be the service name,
//! in lowercase) and an A record. Also, that it does not update an instance it
//! already knows: that is why the name changes on every start and a goodbye
//! is sent on exit. From the second, the shape of the JSON and that VRChat's
//! services are called `VRChat-Client-…`.

use crate::dns::{self, Data, Packet, Question, Record, same_name};
use crate::osc::{Arg, Message};
use socket2::{Domain, Protocol, SockAddr, SockRef, Socket, Type};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const SERVICE_JSON: &str = "_oscjson._tcp.local";
pub const SERVICE_OSC: &str = "_osc._udp.local";
/// Name used to ask which service types exist (RFC 6763, section 9).
const SERVICE_LIST: &str = "_services._dns-sd._udp.local";
const VRCHAT_PREFIX: &str = "VRChat-Client-";
const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 251);
const RECORD_TTL: u32 = 120;

/// Announcements in a row at startup and every time it is requested (`Service::nudge`).
const ANNOUNCEMENTS: u32 = 3;
const ANNOUNCE_GAP: Duration = Duration::from_secs(1);
/// The same query arrives once per network interface: it is answered only once.
const ANSWER_GAP: Duration = Duration::from_millis(250);
const QUERY_GAP_MIN: Duration = Duration::from_secs(1);
const QUERY_GAP_MAX: Duration = Duration::from_secs(60);
const INTERFACE_CHECK: Duration = Duration::from_secs(10);
const SOCKET_RETRY: Duration = Duration::from_secs(10);
const RECEIVE_WAIT: Duration = Duration::from_millis(100);
const HTTP_WAIT: Duration = Duration::from_millis(500);
const HTTP_MAX_REQUEST: usize = 8192;
const HTTP_MAX_RESPONSE: usize = 4 << 20;

const AVATAR_NODE: &str = r#"{"DESCRIPTION":"VRChat Avatar Parameters","FULL_PATH":"/avatar","ACCESS":2}"#;

/// Where mDNS is spoken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mdns {
    pub bind: SocketAddrV4,
    /// Only the loopback interface. For tests: nothing goes out to the network
    /// and the Windows firewall does not ask.
    pub loopback: bool,
}

impl Mdns {
    pub const PORT: u16 = 5353;

    /// The real one: every network interface, port 5353.
    pub fn network() -> Mdns {
        Mdns { bind: SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, Mdns::PORT), loopback: false }
    }

    pub fn loopback(port: u16) -> Mdns {
        Mdns { bind: SocketAddrV4::new(Ipv4Addr::LOCALHOST, port), loopback: true }
    }

    /// The one for normal use. In development builds only, the variable
    /// `VRCAM_MDNS_LOOPBACK=PORT` leaves it on loopback to test against a
    /// simulated VRChat (`tools/dev/vrchat_sim.py`). The release build does not
    /// look at the variable.
    pub fn from_environment() -> Mdns {
        let test_port = if cfg!(debug_assertions) { std::env::var("VRCAM_MDNS_LOOPBACK").ok().and_then(|v| v.parse().ok()) } else { None };
        test_port.map(Mdns::loopback).unwrap_or_else(Mdns::network)
    }
}

/// What is known about VRChat and about the app's own service.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// Where VRChat receives OSC, if it was found.
    pub vrchat_osc: Option<SocketAddr>,
    /// VRChat's OSCQuery service (HTTP), if it was found.
    pub vrchat_http: Option<SocketAddr>,
    /// HTTP queries served: someone (VRChat) read the service.
    pub queries: u64,
    /// Why mDNS cannot be used, if that happens.
    pub problem: Option<String>,
}

// ---- Announcement and search, without sockets ------------------------------

struct Advert {
    service: &'static str,
    /// `<name>.<service>`
    instance: String,
    host: String,
    port: u16,
    answered_at: Option<Instant>,
}

impl Advert {
    fn new(service: &'static str, short: &str, name: &str, port: u16) -> Advert {
        Advert { service, instance: format!("{name}.{service}"), host: format!("{name}.{short}.local"), port, answered_at: None }
    }

    /// The PTR goes as an answer and the rest as additional data, the same as
    /// in the reference library.
    fn packet(&self, ttl: u32) -> Packet {
        let record = |name: &str, data: Data| Record { name: name.to_string(), ttl, data };
        Packet {
            response: true,
            questions: Vec::new(),
            answers: vec![record(self.service, Data::Ptr(self.instance.clone()))],
            extra: vec![
                record(&self.instance, Data::Srv { port: self.port, target: self.host.clone() }),
                record(&self.instance, Data::Txt(vec!["txtvers=1".into()])),
                // VRChat only talks to applications on the same machine.
                record(&self.host, Data::A(Ipv4Addr::LOCALHOST)),
            ],
        }
    }

    fn wanted_by(&self, q: &Question) -> bool {
        let any = q.kind == dns::TYPE_ANY;
        (same_name(&q.name, self.service) && (any || q.kind == dns::TYPE_PTR))
            || (same_name(&q.name, &self.instance) && (any || q.kind == dns::TYPE_SRV || q.kind == dns::TYPE_TXT))
            || (same_name(&q.name, &self.host) && (any || q.kind == dns::TYPE_A))
    }
}

/// The app's own services and what was found out about VRChat.
struct Directory {
    adverts: [Advert; 2],
    list_answered_at: Option<Instant>,
    /// Instance name and port.
    vrchat_osc: Option<(String, u16)>,
    vrchat_http: Option<(String, u16)>,
}

impl Directory {
    fn new(name: &str, osc_port: u16, http_port: u16) -> Directory {
        Directory {
            adverts: [Advert::new(SERVICE_JSON, "oscjson", name, http_port), Advert::new(SERVICE_OSC, "osc", name, osc_port)],
            list_answered_at: None,
            vrchat_osc: None,
            vrchat_http: None,
        }
    }

    /// The two questions used to look for VRChat.
    fn queries() -> [Packet; 2] {
        [SERVICE_OSC, SERVICE_JSON].map(|service| Packet {
            questions: vec![Question { name: service.into(), kind: dns::TYPE_PTR, unicast: false }],
            ..Default::default()
        })
    }

    /// Answers that correspond to a query.
    fn answer(&mut self, query: &Packet, now: Instant) -> Vec<Packet> {
        let recent = |at: Option<Instant>| at.is_some_and(|at| now.saturating_duration_since(at) < ANSWER_GAP);
        let mut replies = Vec::new();
        for advert in &mut self.adverts {
            if query.questions.iter().any(|q| advert.wanted_by(q)) && !recent(advert.answered_at) {
                advert.answered_at = Some(now);
                replies.push(advert.packet(RECORD_TTL));
            }
        }
        let lists = |q: &Question| same_name(&q.name, SERVICE_LIST) && (q.kind == dns::TYPE_PTR || q.kind == dns::TYPE_ANY);
        if query.questions.iter().any(lists) && !recent(self.list_answered_at) {
            self.list_answered_at = Some(now);
            replies.push(Packet {
                response: true,
                answers: self
                    .adverts
                    .iter()
                    .map(|a| Record { name: SERVICE_LIST.into(), ttl: RECORD_TTL, data: Data::Ptr(a.service.into()) })
                    .collect(),
                ..Default::default()
            });
        }
        replies
    }

    /// Records what an answer says about VRChat. Returns whether anything changed.
    fn learn(&mut self, response: &Packet) -> bool {
        let mut changed = false;
        for record in response.answers.iter().chain(&response.extra) {
            let Data::Srv { port, .. } = &record.data else { continue };
            let Some((instance, service)) = record.name.split_once('.') else { continue };
            if !instance.get(..VRCHAT_PREFIX.len()).is_some_and(|start| start.eq_ignore_ascii_case(VRCHAT_PREFIX)) {
                continue;
            }
            let slot = if same_name(service, SERVICE_OSC) {
                &mut self.vrchat_osc
            } else if same_name(service, SERVICE_JSON) {
                &mut self.vrchat_http
            } else {
                continue;
            };
            let found = if record.ttl > 0 {
                Some((instance.to_string(), *port))
            } else if slot.as_ref().is_some_and(|(known, _)| same_name(known, instance)) {
                // Goodbye of the instance that was known.
                None
            } else {
                continue;
            };
            if *slot != found {
                *slot = found;
                changed = true;
            }
        }
        changed
    }

    fn forget(&mut self) -> bool {
        let known = self.vrchat_osc.is_some() || self.vrchat_http.is_some();
        self.vrchat_osc = None;
        self.vrchat_http = None;
        known
    }
}

// ---- mDNS -------------------------------------------------------------------

/// IPv4 addresses of this machine through which mDNS is spoken.
fn local_addresses(loopback: bool) -> Vec<Ipv4Addr> {
    if loopback {
        return vec![Ipv4Addr::LOCALHOST];
    }
    let mut found: Vec<Ipv4Addr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|interface| !interface.is_loopback() && interface.is_oper_up())
        .filter_map(|interface| match interface.ip() {
            IpAddr::V4(ip) => Some(ip),
            IpAddr::V6(_) => None,
        })
        .collect();
    found.sort();
    found.dedup();
    if found.is_empty() {
        // No network: the loopback interface remains, as the reference library does.
        found.push(Ipv4Addr::LOCALHOST);
    }
    found
}

struct Wire {
    socket: UdpSocket,
    group: SocketAddr,
    loopback: bool,
    interfaces: Vec<Ipv4Addr>,
    check_at: Instant,
}

impl Wire {
    fn open(mdns: Mdns) -> io::Result<Wire> {
        let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        // The mDNS port is shared with Windows and with other applications.
        socket.set_reuse_address(true)?;
        socket.bind(&SockAddr::from(SocketAddr::V4(mdns.bind)))?;
        socket.set_multicast_loop_v4(true)?;
        socket.set_multicast_ttl_v4(255)?;
        socket.set_read_timeout(Some(RECEIVE_WAIT))?;
        let mut wire = Wire {
            socket: socket.into(),
            group: SocketAddr::V4(SocketAddrV4::new(GROUP, mdns.bind.port())),
            loopback: mdns.loopback,
            interfaces: Vec::new(),
            check_at: Instant::now(),
        };
        wire.refresh();
        Ok(wire)
    }

    /// Joins the group on new interfaces and forgets the ones that are gone.
    fn refresh(&mut self) {
        self.check_at = Instant::now() + INTERFACE_CHECK;
        let current = local_addresses(self.loopback);
        for ip in &current {
            if !self.interfaces.contains(ip) {
                let _ = SockRef::from(&self.socket).join_multicast_v4(&GROUP, ip);
            }
        }
        self.interfaces = current;
    }

    fn multicast(&self, bytes: &[u8]) {
        for ip in &self.interfaces {
            if SockRef::from(&self.socket).set_multicast_if_v4(ip).is_ok() {
                let _ = self.socket.send_to(bytes, self.group);
            }
        }
    }

    /// Did the message come from this machine? VRChat only serves local applications.
    fn is_local(&mut self, ip: Ipv4Addr) -> bool {
        if ip.is_loopback() || self.interfaces.contains(&ip) {
            return true;
        }
        // It may be an interface that has just appeared.
        self.refresh();
        self.interfaces.contains(&ip)
    }
}

struct Shared {
    state: Mutex<State>,
    queries: AtomicU64,
    nudge: AtomicBool,
    forget: AtomicBool,
    values: Mutex<Vec<Message>>,
}

impl Shared {
    fn publish(&self, directory: &Directory) {
        let address = |known: &Option<(String, u16)>| known.as_ref().map(|(_, port)| SocketAddr::from((Ipv4Addr::LOCALHOST, *port)));
        let mut state = self.state.lock().unwrap();
        state.vrchat_osc = address(&directory.vrchat_osc);
        state.vrchat_http = address(&directory.vrchat_http);
    }

    fn set_problem(&self, problem: Option<String>) {
        self.state.lock().unwrap().problem = problem;
    }
}

fn run_mdns(mdns: Mdns, mut directory: Directory, shared: Arc<Shared>, stop: Arc<AtomicBool>) {
    let mut wire: Option<Wire> = None;
    let mut retry_at = Instant::now();
    let mut announce_left = 0;
    let mut announce_at = retry_at;
    let mut query_gap = QUERY_GAP_MIN;
    let mut query_at = retry_at;
    let mut buf = vec![0u8; 9000];
    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        let restart = shared.nudge.swap(false, Ordering::AcqRel);
        if shared.forget.swap(false, Ordering::AcqRel) && directory.forget() {
            shared.publish(&directory);
        }
        if wire.is_none() {
            if now < retry_at {
                std::thread::sleep(RECEIVE_WAIT);
                continue;
            }
            match Wire::open(mdns) {
                Ok(opened) => {
                    wire = Some(opened);
                    shared.set_problem(None);
                }
                Err(e) => {
                    shared.set_problem(Some(e.to_string()));
                    retry_at = now + SOCKET_RETRY;
                    continue;
                }
            }
        }
        let w = wire.as_mut().unwrap();
        if restart || announce_left == 0 && directory.adverts[0].answered_at.is_none() {
            announce_left = ANNOUNCEMENTS;
            announce_at = now;
            query_gap = QUERY_GAP_MIN;
            query_at = now;
        }
        if now >= w.check_at {
            w.refresh();
        }
        if announce_left > 0 && now >= announce_at {
            announce_left -= 1;
            announce_at = now + ANNOUNCE_GAP;
            for advert in &mut directory.adverts {
                advert.answered_at = Some(now);
                w.multicast(&dns::encode(&advert.packet(RECORD_TTL)));
            }
        }
        if now >= query_at {
            query_at = now + query_gap;
            query_gap = (query_gap * 2).min(QUERY_GAP_MAX);
            for query in Directory::queries() {
                w.multicast(&dns::encode(&query));
            }
        }
        match w.socket.recv_from(&mut buf) {
            Ok((size, SocketAddr::V4(from))) => {
                if !w.is_local(*from.ip()) {
                    continue;
                }
                let Some(packet) = dns::decode(&buf[..size]) else { continue };
                if packet.response {
                    if directory.learn(&packet) {
                        shared.publish(&directory);
                    }
                    continue;
                }
                for reply in directory.answer(&packet, Instant::now()) {
                    let bytes = dns::encode(&reply);
                    w.multicast(&bytes);
                    if from.port() != w.group.port() {
                        // Whoever asks from another port is not in the group: it is answered directly.
                        let _ = w.socket.send_to(&bytes, from);
                    }
                }
            }
            Ok(_) => {}
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
            // For example, the notice that nobody was listening for a direct answer.
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    // Goodbye, so that VRChat is not left with a service that no longer exists.
    if let Some(w) = &wire {
        for _ in 0..2 {
            for advert in &directory.adverts {
                w.multicast(&dns::encode(&advert.packet(0)));
            }
        }
    }
}

// ---- HTTP -------------------------------------------------------------------

fn host_info(name: &str, osc_port: u16) -> String {
    serde_json::json!({
        "NAME": name,
        "EXTENSIONS": { "ACCESS": true, "VALUE": true, "DESCRIPTION": true },
        "OSC_IP": "127.0.0.1",
        "OSC_PORT": osc_port,
        "OSC_TRANSPORT": "UDP",
    })
    .to_string()
}

fn root_node() -> String {
    format!(r#"{{"DESCRIPTION":"Root Container","FULL_PATH":"/","ACCESS":0,"CONTENTS":{{"avatar":{AVATAR_NODE}}}}}"#)
}

/// Answer to an HTTP request line: status, content type and body.
fn route(request_line: &str, host_info: &str) -> (&'static str, &'static str, String) {
    const JSON: &str = "application/json";
    const TEXT: &str = "text/plain; charset=utf-8";
    let mut parts = request_line.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        return ("400 Bad Request", TEXT, "Bad Request".into());
    };
    if method != "GET" {
        return ("405 Method Not Allowed", TEXT, "Method Not Allowed".into());
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if query.contains("HOST_INFO") {
        return ("200 OK", JSON, host_info.to_string());
    }
    if !query.is_empty() {
        // Query for a single attribute: none is offered.
        return ("204 No Content", TEXT, String::new());
    }
    match path.trim_end_matches('/') {
        "" => ("200 OK", JSON, root_node()),
        "/avatar" => ("200 OK", JSON, AVATAR_NODE.to_string()),
        _ => ("404 Not Found", TEXT, "OSC Path not found".into()),
    }
}

fn serve(mut stream: TcpStream, host_info: &str, shared: &Shared) {
    // The connection inherits the non-blocking mode of the listening port.
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(HTTP_WAIT));
    let _ = stream.set_write_timeout(Some(HTTP_WAIT));
    let mut request = Vec::new();
    let mut chunk = [0u8; 1024];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") && request.len() < HTTP_MAX_REQUEST {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => request.extend_from_slice(&chunk[..n]),
        }
    }
    let text = String::from_utf8_lossy(&request);
    let (status, kind, body) = route(text.lines().next().unwrap_or(""), host_info);
    if status.starts_with("200") {
        shared.queries.fetch_add(1, Ordering::AcqRel);
    }
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nPragma: no-cache\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body.as_bytes());
    let _ = stream.flush();
}

fn run_http(listener: TcpListener, host_info: String, shared: Arc<Shared>, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => serve(stream, &host_info, &shared),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(15)),
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}

/// Requests a path over HTTP and returns the body if the answer is 200.
fn http_get(server: SocketAddr, path: &str) -> Option<String> {
    let mut stream = TcpStream::connect_timeout(&server, HTTP_WAIT).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    stream.set_write_timeout(Some(HTTP_WAIT)).ok()?;
    stream.write_all(format!("GET {path} HTTP/1.1\r\nHost: {server}\r\nAccept: application/json\r\nConnection: close\r\n\r\n").as_bytes()).ok()?;
    let mut response = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => response.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
        if response.len() > HTTP_MAX_RESPONSE {
            return None;
        }
    }
    let split = response.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = String::from_utf8_lossy(&response[..split]).to_ascii_lowercase();
    if !head.lines().next()?.split_whitespace().nth(1).is_some_and(|code| code == "200") {
        return None;
    }
    let body = &response[split + 4..];
    let body = if head.contains("transfer-encoding: chunked") { unchunk(body)? } else { body.to_vec() };
    String::from_utf8(body).ok()
}

/// Undoes the chunked encoding of HTTP/1.1.
fn unchunk(mut body: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line_end = body.windows(2).position(|w| w == b"\r\n")?;
        let size_text = std::str::from_utf8(&body[..line_end]).ok()?;
        let size = usize::from_str_radix(size_text.split(';').next()?.trim(), 16).ok()?;
        body = &body[line_end + 2..];
        if size == 0 {
            return Some(out);
        }
        out.extend_from_slice(body.get(..size)?);
        body = body.get(size + 2..)?;
    }
}

/// Converts an OSCQuery node (with its children) into OSC messages: one for
/// each address that has a value.
fn values_from_json(text: &str) -> Vec<Message> {
    fn walk(node: &serde_json::Value, out: &mut Vec<Message>) {
        let (path, values) = (node.get("FULL_PATH").and_then(|v| v.as_str()), node.get("VALUE").and_then(|v| v.as_array()));
        if let (Some(path), Some(values)) = (path, values) {
            let integer = node.get("TYPE").and_then(|v| v.as_str()).is_some_and(|t| t.starts_with('i'));
            let args: Vec<Arg> = values
                .iter()
                .filter_map(|value| match value {
                    serde_json::Value::Bool(b) => Some(Arg::Bool(*b)),
                    serde_json::Value::Number(n) if integer => n.as_i64().map(|i| Arg::Int(i as i32)).or_else(|| n.as_f64().map(|f| Arg::Int(f.round() as i32))),
                    serde_json::Value::Number(n) => n.as_f64().map(|f| Arg::Float(f as f32)),
                    serde_json::Value::String(s) => Some(Arg::Str(s.clone())),
                    _ => None,
                })
                .collect();
            if !args.is_empty() {
                out.push(Message { addr: path.to_string(), args });
            }
        }
        if let Some(children) = node.get("CONTENTS").and_then(|v| v.as_object()) {
            for child in children.values() {
                walk(child, out);
            }
        }
    }
    let mut out = Vec::new();
    if let Ok(root) = serde_json::from_str::<serde_json::Value>(text) {
        walk(&root, &mut out);
    }
    out
}

// ---- Service ----------------------------------------------------------------

/// Instance name. It changes on every start: VRChat does not update the port
/// of an instance it already knows.
fn instance_name() -> String {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    let mixed = (nanos ^ ((std::process::id() as u64) << 32)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    format!("VRCam-{:06X}", mixed >> 40)
}

/// The running service: mDNS announcement, HTTP server and search for VRChat.
pub struct Service {
    name: String,
    http: SocketAddr,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl Service {
    /// Announces that OSC messages are received on `osc_port` of this machine.
    pub fn start(osc_port: u16, mdns: Mdns) -> io::Result<Service> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let http = listener.local_addr()?;
        let name = instance_name();
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            queries: AtomicU64::new(0),
            nudge: AtomicBool::new(false),
            forget: AtomicBool::new(false),
            values: Mutex::new(Vec::new()),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let info = host_info(&name, osc_port);
        let directory = Directory::new(&name, osc_port, http.port());
        let threads = vec![
            {
                let (shared, stop) = (shared.clone(), stop.clone());
                std::thread::spawn(move || run_http(listener, info, shared, stop))
            },
            {
                let (shared, stop) = (shared.clone(), stop.clone());
                std::thread::spawn(move || run_mdns(mdns, directory, shared, stop))
            },
        ];
        Ok(Service { name, http, shared, stop, threads })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Where the HTTP server listens.
    pub fn http(&self) -> SocketAddr {
        self.http
    }

    pub fn state(&self) -> State {
        let mut state = self.shared.state.lock().unwrap().clone();
        state.queries = self.shared.queries.load(Ordering::Acquire);
        state
    }

    /// Announces itself and searches again right now. For when VRChat has just opened.
    pub fn nudge(&self) {
        self.shared.nudge.store(true, Ordering::Release);
    }

    /// VRChat closed: what was known about its ports no longer holds.
    pub fn forget(&self) {
        self.shared.forget.store(true, Ordering::Release);
        self.shared.values.lock().unwrap().clear();
    }

    /// Asks VRChat, without blocking, for the current values of the parameters
    /// whose address starts with `prefix`. They arrive later through
    /// `take_values`. VRChat only sends over OSC what changes, so without this
    /// the state on connecting is not known. Each path in `paths` is tried
    /// until one answers: from the most specific to the most general.
    pub fn fetch_values(&self, paths: &[&str], prefix: &str) {
        let Some(server) = self.state().vrchat_http else { return };
        let shared = self.shared.clone();
        let paths: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
        let prefix = prefix.to_string();
        std::thread::spawn(move || {
            let Some(body) = paths.iter().find_map(|path| http_get(server, path)) else { return };
            let found: Vec<Message> = values_from_json(&body).into_iter().filter(|m| m.addr.starts_with(&prefix)).collect();
            shared.values.lock().unwrap().extend(found);
        });
    }

    pub fn take_values(&self) -> Vec<Message> {
        std::mem::take(&mut *self.shared.values.lock().unwrap())
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question(name: &str, kind: u16) -> Packet {
        Packet { questions: vec![Question { name: name.into(), kind, unicast: false }], ..Default::default() }
    }

    #[test]
    fn answers_carry_what_vrchat_looks_for() {
        let mut directory = Directory::new("VRCam-00AB12", 50123, 50456);
        let now = Instant::now();
        let replies = directory.answer(&question("_oscjson._tcp.local", dns::TYPE_PTR), now);
        assert_eq!(replies.len(), 1);
        let reply = &replies[0];
        assert!(reply.response);
        // Among the answers, a record with the service name.
        assert_eq!(reply.answers, vec![Record { name: "_oscjson._tcp.local".into(), ttl: 120, data: Data::Ptr("VRCam-00AB12._oscjson._tcp.local".into()) }]);
        // In the same message, the SRV and an A record.
        let srv = reply.extra.iter().find(|r| matches!(r.data, Data::Srv { .. })).unwrap();
        let (instance, service) = srv.name.split_once('.').unwrap();
        assert_eq!((instance, service), ("VRCam-00AB12", "_oscjson._tcp.local"));
        assert_eq!(srv.data, Data::Srv { port: 50456, target: "VRCam-00AB12.oscjson.local".into() });
        assert!(reply.extra.contains(&Record { name: "VRCam-00AB12.oscjson.local".into(), ttl: 120, data: Data::A(Ipv4Addr::LOCALHOST) }));

        // The same query, arriving through another interface, is not answered twice.
        assert!(directory.answer(&question("_OSCJSON._tcp.local", dns::TYPE_PTR), now + Duration::from_millis(50)).is_empty());
        assert_eq!(directory.answer(&question("_oscjson._tcp.local", dns::TYPE_ANY), now + Duration::from_secs(1)).len(), 1);
        // The other service carries the OSC port.
        let osc = directory.answer(&question("_osc._udp.local", dns::TYPE_PTR), now);
        assert!(osc[0].extra.contains(&Record {
            name: "VRCam-00AB12._osc._udp.local".into(),
            ttl: 120,
            data: Data::Srv { port: 50123, target: "VRCam-00AB12.osc.local".into() }
        }));
        // Questions for the instance and for the list of services.
        let later = now + Duration::from_secs(5);
        assert_eq!(directory.answer(&question("VRCam-00AB12._osc._udp.local", dns::TYPE_SRV), later).len(), 1);
        let list = directory.answer(&question("_services._dns-sd._udp.local", dns::TYPE_PTR), later);
        assert_eq!(list[0].answers.len(), 2);
        // What is not for this app is ignored.
        assert!(directory.answer(&question("_http._tcp.local", dns::TYPE_PTR), later + Duration::from_secs(5)).is_empty());
        assert!(directory.answer(&question("_osc._udp.local", dns::TYPE_A), later + Duration::from_secs(5)).is_empty());
    }

    fn vrchat_packet(instance: &str, service: &str, port: u16, ttl: u32) -> Packet {
        let full = format!("{instance}.{service}");
        Packet {
            response: true,
            questions: Vec::new(),
            answers: vec![Record { name: service.into(), ttl, data: Data::Ptr(full.clone()) }],
            extra: vec![
                Record { name: full, ttl, data: Data::Srv { port, target: "pc.local".into() } },
                Record { name: "pc.local".into(), ttl, data: Data::A(Ipv4Addr::new(192, 168, 1, 20)) },
            ],
        }
    }

    #[test]
    fn vrchat_services_are_learned_and_forgotten() {
        let mut directory = Directory::new("VRCam-00AB12", 1, 2);
        // Another OSC application and the app's own announcements do not count.
        assert!(!directory.learn(&vrchat_packet("OyasumiVR-123", SERVICE_OSC, 7000, 120)));
        let own = directory.adverts[1].packet(120);
        assert!(!directory.learn(&own));
        assert!(directory.learn(&vrchat_packet("VRChat-Client-A1B2C3", SERVICE_OSC, 9000, 120)));
        assert!(directory.learn(&vrchat_packet("VRChat-Client-A1B2C3", SERVICE_JSON, 53412, 120)));
        assert_eq!(directory.vrchat_osc, Some(("VRChat-Client-A1B2C3".into(), 9000)));
        assert_eq!(directory.vrchat_http, Some(("VRChat-Client-A1B2C3".into(), 53412)));
        // Repeated: nothing changes.
        assert!(!directory.learn(&vrchat_packet("VRChat-Client-A1B2C3", SERVICE_OSC, 9000, 120)));
        // The goodbye of another instance does not erase the known one; this one's does.
        assert!(!directory.learn(&vrchat_packet("VRChat-Client-FFFFFF", SERVICE_OSC, 9000, 0)));
        assert!(directory.learn(&vrchat_packet("VRChat-Client-A1B2C3", SERVICE_OSC, 9000, 0)));
        assert_eq!(directory.vrchat_osc, None);
        // A new VRChat replaces the previous one.
        assert!(directory.learn(&vrchat_packet("VRChat-Client-0000AA", SERVICE_JSON, 40000, 120)));
        assert_eq!(directory.vrchat_http, Some(("VRChat-Client-0000AA".into(), 40000)));
        assert!(directory.forget());
        assert!(!directory.forget());
    }

    #[test]
    fn http_routes() {
        let info = host_info("VRCam-00AB12", 50123);
        let parsed: serde_json::Value = serde_json::from_str(&info).unwrap();
        assert_eq!(parsed["OSC_PORT"], 50123);
        assert_eq!(parsed["OSC_IP"], "127.0.0.1");
        assert_eq!(parsed["OSC_TRANSPORT"], "UDP");
        assert_eq!(parsed["NAME"], "VRCam-00AB12");

        assert_eq!(route("GET /?HOST_INFO HTTP/1.1", &info), ("200 OK", "application/json", info.clone()));
        assert_eq!(route("GET /avatar?HOST_INFO HTTP/1.1", &info).2, info);
        let (status, kind, body) = route("GET / HTTP/1.1", &info);
        assert_eq!((status, kind), ("200 OK", "application/json"));
        let root: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(root["FULL_PATH"], "/");
        assert_eq!(root["CONTENTS"]["avatar"]["FULL_PATH"], "/avatar");
        // 2 = writable: the app receives what VRChat sends there.
        assert_eq!(root["CONTENTS"]["avatar"]["ACCESS"], 2);
        let (status, _, body) = route("GET /avatar/ HTTP/1.1", &info);
        assert_eq!(status, "200 OK");
        assert_eq!(serde_json::from_str::<serde_json::Value>(&body).unwrap()["ACCESS"], 2);
        assert_eq!(route("GET /tracking HTTP/1.1", &info).0, "404 Not Found");
        assert_eq!(route("GET /avatar?VALUE HTTP/1.1", &info).0, "204 No Content");
        assert_eq!(route("POST / HTTP/1.1", &info).0, "405 Method Not Allowed");
        assert_eq!(route("", &info).0, "400 Bad Request");
    }

    #[test]
    fn values_come_out_of_a_vrchat_tree() {
        let tree = r#"{
          "FULL_PATH": "/avatar/parameters/VRCam", "ACCESS": 0,
          "CONTENTS": {
            "On": {"FULL_PATH": "/avatar/parameters/VRCam/On", "ACCESS": 3, "TYPE": "T", "VALUE": [true]},
            "Sensor": {"FULL_PATH": "/avatar/parameters/VRCam/Sensor", "ACCESS": 3, "TYPE": "i", "VALUE": [4]},
            "Zoom": {"FULL_PATH": "/avatar/parameters/VRCam/Zoom", "ACCESS": 3, "TYPE": "f", "VALUE": [0.5]},
            "C": {"FULL_PATH": "/avatar/parameters/VRCam/C", "ACCESS": 0, "CONTENTS": {
              "ZoomUp": {"FULL_PATH": "/avatar/parameters/VRCam/C/ZoomUp", "ACCESS": 3, "TYPE": "F", "VALUE": [false]}
            }},
            "Empty": {"FULL_PATH": "/avatar/parameters/VRCam/Empty", "ACCESS": 3, "TYPE": "f", "VALUE": []}
          }
        }"#;
        let mut values = values_from_json(tree);
        values.sort_by(|a, b| a.addr.cmp(&b.addr));
        assert_eq!(
            values,
            vec![
                Message::new("/avatar/parameters/VRCam/C/ZoomUp", Arg::Bool(false)),
                Message::new("/avatar/parameters/VRCam/On", Arg::Bool(true)),
                Message::new("/avatar/parameters/VRCam/Sensor", Arg::Int(4)),
                Message::new("/avatar/parameters/VRCam/Zoom", Arg::Float(0.5)),
            ]
        );
        assert!(values_from_json("not JSON").is_empty());
        assert_eq!(unchunk(b"4\r\nhola\r\n3;x=1\r\n123\r\n0\r\n\r\n"), Some(b"hola123".to_vec()));
        assert_eq!(unchunk(b"9\r\ncorto\r\n"), None);
    }

    #[test]
    fn instance_names_are_valid_labels() {
        let name = instance_name();
        assert!(name.starts_with("VRCam-") && name.len() == 12, "{name}");
        assert!(name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    }

    #[test]
    fn interfaces_are_listed() {
        assert_eq!(local_addresses(true), vec![Ipv4Addr::LOCALHOST]);
        // With or without a network, there is always somewhere to talk through.
        assert!(!local_addresses(false).is_empty());
    }

    /// Another mDNS participant on loopback, as VRChat would be.
    struct Peer {
        socket: UdpSocket,
        group: SocketAddr,
    }

    impl Peer {
        fn open(port: u16) -> Peer {
            let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).unwrap();
            socket.set_reuse_address(true).unwrap();
            socket.bind(&SockAddr::from(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))).unwrap();
            socket.join_multicast_v4(&GROUP, &Ipv4Addr::LOCALHOST).unwrap();
            socket.set_multicast_if_v4(&Ipv4Addr::LOCALHOST).unwrap();
            socket.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
            Peer { socket: socket.into(), group: SocketAddr::from((GROUP, port)) }
        }

        fn send(&self, packet: &Packet) {
            self.socket.send_to(&dns::encode(packet), self.group).unwrap();
        }

        /// Waits for a message that meets the condition.
        fn wait_for(&self, what: &str, accept: impl Fn(&Packet) -> bool) -> Packet {
            let end = Instant::now() + Duration::from_secs(5);
            let mut buf = [0u8; 9000];
            while Instant::now() < end {
                if let Ok((size, _)) = self.socket.recv_from(&mut buf) {
                    if let Some(packet) = dns::decode(&buf[..size]).filter(|p| accept(p)) {
                        return packet;
                    }
                }
            }
            panic!("did not arrive: {what}");
        }
    }

    fn wait_until(what: &str, condition: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(5);
        while !condition() {
            assert!(Instant::now() < end, "did not happen: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn service_is_found_and_finds_vrchat_over_loopback() {
        // Everything on loopback and on a port of the test's own.
        let port = 20000 + (std::process::id() % 20000) as u16;
        let peer = Peer::open(port);
        let service = Service::start(45678, Mdns::loopback(port)).unwrap();
        let instance = format!("{}.{SERVICE_JSON}", service.name());
        let ours = |p: &Packet, ttl_zero: bool| {
            p.response && p.answers.iter().any(|r| r.name == SERVICE_JSON && r.data == Data::Ptr(instance.clone()) && (r.ttl == 0) == ttl_zero)
        };

        // It announces itself without anyone asking and answers when asked.
        let announced = peer.wait_for("the announcement", |p| ours(p, false));
        let http_port = announced.extra.iter().find_map(|r| match &r.data {
            Data::Srv { port, .. } if r.name == instance => Some(*port),
            _ => None,
        });
        assert_eq!(http_port, Some(service.http().port()));
        std::thread::sleep(ANSWER_GAP * 2);
        peer.send(&question(SERVICE_JSON, dns::TYPE_PTR));
        peer.wait_for("the answer to the query", |p| ours(p, false));
        // It also looks for VRChat on its own.
        peer.wait_for("the search for VRChat", |p| !p.response && p.questions.iter().any(|q| q.name == SERVICE_OSC && q.kind == dns::TYPE_PTR));

        // What it delivers over HTTP.
        let info = http_get(service.http(), "/?HOST_INFO").expect("HOST_INFO");
        let info: serde_json::Value = serde_json::from_str(&info).unwrap();
        assert_eq!(info["OSC_PORT"], 45678);
        assert_eq!(info["NAME"], service.name());
        assert!(http_get(service.http(), "/").unwrap().contains("\"/avatar\""));
        assert_eq!(http_get(service.http(), "/nada"), None);
        assert_eq!(service.state().queries, 2);

        // VRChat appears and then leaves.
        assert_eq!(service.state().vrchat_osc, None);
        peer.send(&vrchat_packet("VRChat-Client-A1B2C3", SERVICE_OSC, 9000, 120));
        peer.send(&vrchat_packet("VRChat-Client-A1B2C3", SERVICE_JSON, 9123, 120));
        wait_until("encontrar a VRChat", || {
            let state = service.state();
            state.vrchat_osc == Some("127.0.0.1:9000".parse().unwrap()) && state.vrchat_http == Some("127.0.0.1:9123".parse().unwrap())
        });
        service.forget();
        wait_until("olvidar a VRChat", || service.state().vrchat_osc.is_none() && service.state().vrchat_http.is_none());
        assert_eq!(service.state().problem, None);

        // On request, it announces itself again; on finishing, it says goodbye.
        service.nudge();
        peer.wait_for("the requested announcement", |p| ours(p, false));
        drop(service);
        peer.wait_for("the goodbye", |p| ours(p, true));
    }

    #[test]
    fn current_values_are_read_from_vrchat() {
        // A minimal HTTP server in place of VRChat's.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2048];
            let n = stream.read(&mut buf).unwrap();
            let request = String::from_utf8_lossy(&buf[..n]).into_owned();
            let body = r#"{"FULL_PATH":"/avatar/parameters/VRCam","CONTENTS":{"On":{"FULL_PATH":"/avatar/parameters/VRCam/On","TYPE":"T","VALUE":[true]}}}"#;
            // Chunked, as an HTTP/1.1 server may answer.
            let (a, b) = body.split_at(40);
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{a}\r\n{:x}\r\n{b}\r\n0\r\n\r\n",
                a.len(),
                b.len()
            );
            stream.write_all(reply.as_bytes()).unwrap();
            request
        });
        let body = http_get(address, "/avatar/parameters/VRCam").expect("respuesta");
        assert_eq!(values_from_json(&body), vec![Message::new("/avatar/parameters/VRCam/On", Arg::Bool(true))]);
        assert!(server.join().unwrap().starts_with("GET /avatar/parameters/VRCam HTTP/1.1\r\n"));
    }
}
