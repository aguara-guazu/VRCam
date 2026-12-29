//! OSC channel with VRChat.
//!
//! There are two ways to receive what VRChat sends:
//!
//! - **OSCQuery**: the app opens a port of its own, advertises it
//!   (`oscquery::Service`) and VRChat sends to it there. It competes with nobody.
//! - **Fixed port**: the one VRChat uses by default to send (9001). Only one
//!   application can listen on it at a time.
//!
//! The `auto` mode uses OSCQuery and falls back to the fixed port only if
//! VRChat is open and does not get to send to the app's own port. So as not to
//! take 9001 from another application needlessly, it waits before opening it
//! and lets go of it as soon as the first message arrives through OSCQuery or
//! VRChat closes.
//!
//! None of this stops the app: a busy port is reported and retried.

use crate::app::log;
use crate::config::{self, OscMode};
use crate::osc::{Link, Message};
use crate::oscquery::{Mdns, Service};
use crate::{t, ts};
use std::io::ErrorKind;
use std::net::SocketAddr;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(100);
const PORT_RETRY: Duration = Duration::from_secs(3);
const SERVICE_RETRY: Duration = Duration::from_secs(10);

/// While VRChat is open and not sending, the advertisement is repeated: often
/// at first and spaced out afterwards.
const NUDGE_FAST: Duration = Duration::from_secs(5);
const NUDGE_FAST_FOR: Duration = Duration::from_secs(30);
const NUDGE_SLOW: Duration = Duration::from_secs(30);

// Automatic mode: how long to wait, with VRChat open and no messages on the
// app's own port, before also listening on the fixed port.
/// VRChat's service does not show up. Covers the time VRChat takes to load.
const WAIT_UNSEEN: Duration = Duration::from_secs(90);
/// VRChat's service shows up, but VRChat has not read this app's.
const WAIT_SEEN: Duration = Duration::from_secs(30);
/// VRChat read the service and sends nothing: most likely there are no changes
/// to send.
const WAIT_ATTENDED: Duration = Duration::from_secs(120);

/// After an avatar change the values are requested twice: VRChat may take a
/// while to have the new avatar loaded.
const VALUES_AGAIN: Duration = Duration::from_secs(2);

/// Where the latest messages came through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    None,
    OscQuery,
    Port,
}

pub struct Channel {
    mode: OscMode,
    listen: String,
    listen_port: u16,
    send: SocketAddr,
    mdns: Mdns,
    /// Addresses whose values are requested from VRChat when it is found.
    values_prefix: String,
    /// The app's own port, in the modes with OSCQuery.
    own: Option<Link>,
    own_port: u16,
    service: Option<Service>,
    service_retry: Instant,
    service_failed: bool,
    mdns_problem: Option<String>,
    /// Fixed port: the only one in `fixed` mode and the fallback in `auto` mode.
    fixed: Option<Link>,
    fixed_retry: Instant,
    fixed_busy: bool,
    /// Where to send: what VRChat advertises or, failing that, `send`.
    target: SocketAddr,
    via: Via,
    /// Something arrived on the app's own port: VRChat sends through OSCQuery.
    confirmed: bool,
    vrchat_open: bool,
    opened_at: Option<Instant>,
    /// Since when VRChat's service has been known.
    seen_at: Option<Instant>,
    queries_at_open: u64,
    nudge_at: Instant,
    found: Option<SocketAddr>,
    http: Option<SocketAddr>,
    fetch_at: [Option<Instant>; 2],
    values: Vec<Message>,
    tick_at: Instant,
}

pub fn busy(error: &std::io::Error) -> bool {
    matches!(error.kind(), ErrorKind::AddrInUse | ErrorKind::PermissionDenied)
}

pub fn in_use() -> String {
    ts!("another application is using it", "lo usa otra aplicación", "他のアプリが使用中").into()
}

impl Channel {
    /// Opens the channel. `values_prefix` is the start of the addresses whose
    /// current value is worth knowing on connecting (see `take_values`).
    pub fn open(cfg: &config::Osc, values_prefix: &str) -> Result<Channel, String> {
        Channel::open_with(cfg, values_prefix, Mdns::from_environment())
    }

    pub fn open_with(cfg: &config::Osc, values_prefix: &str, mdns: Mdns) -> Result<Channel, String> {
        let mode = cfg.mode();
        let send: SocketAddr = cfg.send.parse().map_err(|e| format!("osc.send = \"{}\": {e}", cfg.send))?;
        let listen: SocketAddr = cfg.listen.parse().map_err(|e| format!("osc.listen = \"{}\": {e}", cfg.listen))?;
        let (own, own_port) = if mode == OscMode::Fixed {
            (None, 0)
        } else {
            let problem = |e: &dyn std::fmt::Display| {
                t!("Could not open a local port for OSC ({e}).", "No se pudo abrir un puerto local para OSC ({e}).", "OSC用のローカルポートを開けませんでした ({e})。")
            };
            let link = Link::open("127.0.0.1:0", &cfg.send).map_err(|e| problem(&e))?;
            let port = link.local_port().map_err(|e| problem(&e))?;
            (Some(link), port)
        };
        let now = Instant::now();
        let mut channel = Channel {
            mode,
            listen: cfg.listen.clone(),
            listen_port: listen.port(),
            send,
            mdns,
            values_prefix: values_prefix.to_string(),
            own,
            own_port,
            service: None,
            service_retry: now,
            service_failed: false,
            mdns_problem: None,
            fixed: None,
            fixed_retry: now,
            fixed_busy: false,
            target: send,
            via: Via::None,
            confirmed: false,
            vrchat_open: false,
            opened_at: None,
            seen_at: None,
            queries_at_open: 0,
            nudge_at: now,
            found: None,
            http: None,
            fetch_at: [None, None],
            values: Vec::new(),
            tick_at: now,
        };
        log(&channel.describe());
        channel.tick(now, false);
        Ok(channel)
    }

    /// How it ended up configured, for the log.
    pub fn describe(&self) -> String {
        match self.mode {
            OscMode::Fixed => t!(
                "OSC: fixed port. Listening on {} and sending to {}.",
                "OSC: puerto fijo. Escucha en {} y envía a {}.",
                "OSC: 固定ポート。{} で受信し、{} へ送信します。",
                self.listen,
                self.send
            ),
            OscMode::OscQuery => t!(
                "OSC: through OSCQuery, on the app's own port {}.",
                "OSC: por OSCQuery, con el puerto propio {}.",
                "OSC: OSCQuery経由。専用ポート {} を使用します。",
                self.own_port
            ),
            OscMode::Auto => t!(
                "OSC: through OSCQuery, on the app's own port {}. If VRChat does not respond, also on the fixed port {}.",
                "OSC: por OSCQuery, con el puerto propio {}. Si VRChat no responde, también por el puerto fijo {}.",
                "OSC: OSCQuery経由。専用ポート {} を使用します。VRChatから応答がない場合は固定ポート {} も使用します。",
                self.own_port,
                self.listen
            ),
        }
    }

    pub fn mode(&self) -> OscMode {
        self.mode
    }

    /// The app's own port advertised through OSCQuery (0 in fixed-port mode).
    pub fn own_port(&self) -> u16 {
        self.own_port
    }

    /// Number of the fixed port, for the texts of the interface.
    pub fn fixed_port(&self) -> u16 {
        self.listen_port
    }

    /// Is it listening on the fixed port?
    pub fn fixed_open(&self) -> bool {
        self.fixed.is_some()
    }

    pub fn via(&self) -> Via {
        self.via
    }

    /// What prevents receiving, in a few words, for the status row.
    pub fn trouble(&self) -> Option<String> {
        if self.fixed_busy {
            Some(t!("OSC port {} busy", "puerto OSC {} ocupado", "OSCポート {} は使用中", self.listen_port))
        } else if self.mode == OscMode::OscQuery && (self.service_failed || self.mdns_problem.is_some()) {
            Some(ts!("OSCQuery unavailable", "OSCQuery no disponible", "OSCQueryを利用できません").into())
        } else {
            None
        }
    }

    /// Where VRChat listens, as far as is known.
    pub fn target(&self) -> SocketAddr {
        if self.own.is_some() { self.target } else { self.send }
    }

    pub fn send(&self, msg: &Message) {
        let _ = match (&self.own, &self.fixed) {
            (Some(own), _) => own.send_to(msg, self.target),
            (None, Some(fixed)) => fixed.send_to(msg, self.send),
            (None, None) => Ok(()),
        };
    }

    /// Gathers, without waiting, whatever has arrived.
    pub fn poll(&mut self, out: &mut Vec<Message>) {
        let before = out.len();
        if let Some(own) = &mut self.own {
            own.poll(out);
            if out.len() > before {
                self.via = Via::OscQuery;
                if !self.confirmed {
                    self.confirmed = true;
                    log(&t!(
                        "OSC: VRChat sends through OSCQuery to the app's own port {}.",
                        "OSC: VRChat envía por OSCQuery al puerto propio {}.",
                        "OSC: VRChatはOSCQuery経由で専用ポート {} に送信しています。",
                        self.own_port
                    ));
                    // VRChat keeps sending to the fixed port: reading both would duplicate every message.
                    if self.fixed.take().is_some() {
                        log(&t!(
                            "OSC: no longer listening on the fixed port {}.",
                            "OSC: se deja de escuchar en el puerto fijo {}.",
                            "OSC: 固定ポート {} での受信を終了しました。",
                            self.listen
                        ));
                    }
                    self.fixed_busy = false;
                }
                return;
            }
        }
        if let Some(fixed) = &mut self.fixed {
            fixed.poll(out);
            if out.len() > before {
                self.via = Via::Port;
            }
        }
    }

    /// Asks VRChat for the current values again (for example, on an avatar change).
    pub fn request_values(&mut self, now: Instant) {
        self.fetch_at = [Some(now), Some(now + VALUES_AGAIN)];
    }

    /// Values VRChat reported through OSCQuery since the last call, as OSC
    /// messages. They are not events: it is the state at the time of the query.
    pub fn take_values(&mut self) -> Vec<Message> {
        std::mem::take(&mut self.values)
    }

    fn open_fixed(&mut self, now: Instant) -> Result<bool, std::io::Error> {
        if self.fixed.is_some() || now < self.fixed_retry {
            return Ok(false);
        }
        self.fixed_retry = now + PORT_RETRY;
        self.fixed = Some(Link::open(&self.listen, &self.send.to_string())?);
        Ok(true)
    }

    /// Maintains the channel: retries, advertisements and, in automatic mode,
    /// the fallback fixed port. `vrchat_open` says whether VRChat is open.
    pub fn tick(&mut self, now: Instant, vrchat_open: bool) {
        if now < self.tick_at {
            return;
        }
        self.tick_at = now + TICK;
        let rose = vrchat_open && !self.vrchat_open;
        let fell = !vrchat_open && self.vrchat_open;
        self.vrchat_open = vrchat_open;
        if fell {
            self.via = Via::None;
        }
        if self.mode == OscMode::Fixed {
            self.tick_fixed(now);
        } else {
            self.tick_query(now, rose, fell);
        }
    }

    fn tick_fixed(&mut self, now: Instant) {
        match self.open_fixed(now) {
            Ok(true) if self.fixed_busy => {
                self.fixed_busy = false;
                log(&t!(
                    "OSC: port {} became free; now listening on it.",
                    "OSC: el puerto {} quedó libre; ya se escucha en él.",
                    "OSC: ポート {} が空いたため、受信を開始しました。",
                    self.listen
                ));
            }
            Ok(_) => {}
            Err(e) => {
                if !self.fixed_busy {
                    self.fixed_busy = true;
                    let why = if busy(&e) { in_use() } else { e.to_string() };
                    log(&t!(
                        "OSC: could not open port {} ({why}). Retrying every {} s; meanwhile the prop's notices do not arrive.",
                        "OSC: no se pudo abrir el puerto {} ({why}). Se reintenta cada {} s; mientras tanto no llegan los avisos del prop.",
                        "OSC: ポート {} を開けませんでした ({why})。{} 秒ごとに再試行します。その間、カメラからの通知は届きません。",
                        self.listen,
                        PORT_RETRY.as_secs()
                    ));
                }
            }
        }
    }

    fn tick_query(&mut self, now: Instant, rose: bool, fell: bool) {
        if self.service.is_none() && now >= self.service_retry {
            match Service::start(self.own_port, self.mdns) {
                Ok(service) => {
                    log(&t!("OSCQuery: service \"{}\" advertised.", "OSCQuery: servicio «{}» anunciado.", "OSCQuery: サービス「{}」を公開しました。", service.name()));
                    self.service = Some(service);
                    self.service_failed = false;
                }
                Err(e) => {
                    self.service_retry = now + SERVICE_RETRY;
                    if !self.service_failed {
                        self.service_failed = true;
                        log(&t!(
                            "OSCQuery: could not start the service ({e}). Retrying every {} s.",
                            "OSCQuery: no se pudo iniciar el servicio ({e}). Se reintenta cada {} s.",
                            "OSCQuery: サービスを開始できませんでした ({e})。{} 秒ごとに再試行します。",
                            SERVICE_RETRY.as_secs()
                        ));
                    }
                }
            }
        }
        let state = self.service.as_ref().map(Service::state).unwrap_or_default();
        if state.problem != self.mdns_problem {
            match &state.problem {
                Some(problem) => log(&t!(
                    "OSCQuery: mDNS cannot be used to advertise ({problem}). Retrying.",
                    "OSCQuery: no se puede usar mDNS para anunciarse ({problem}). Se reintenta.",
                    "OSCQuery: mDNSで公開できません ({problem})。再試行します。"
                )),
                None => log(ts!("OSCQuery: mDNS available.", "OSCQuery: mDNS disponible.", "OSCQuery: mDNSを利用できます。")),
            }
            self.mdns_problem = state.problem.clone();
        }
        if state.vrchat_osc != self.found {
            match state.vrchat_osc {
                Some(address) => log(&t!(
                    "OSCQuery: VRChat found; it receives OSC on {address}.",
                    "OSCQuery: VRChat encontrado; recibe OSC en {address}.",
                    "OSCQuery: VRChatを検出しました。OSCの受信先は {address} です。"
                )),
                // With VRChat closed it is already known; the notice is useful when the window is still there.
                None if self.vrchat_open => log(ts!(
                    "OSCQuery: VRChat stopped advertising itself.",
                    "OSCQuery: VRChat dejó de anunciarse.",
                    "OSCQuery: VRChatの公開が停止しました。"
                )),
                None => {}
            }
            self.found = state.vrchat_osc;
        }
        self.target = state.vrchat_osc.unwrap_or(self.send);
        self.seen_at = match (state.vrchat_osc, self.seen_at) {
            (Some(_), None) => Some(now),
            (Some(_), seen) => seen,
            (None, _) => None,
        };
        if state.vrchat_http != self.http {
            self.http = state.vrchat_http;
            if self.http.is_some() {
                // VRChat only sends what changes: the current state has to be requested.
                self.fetch_at[0] = Some(now);
            }
        }
        if let Some(service) = &self.service {
            for slot in &mut self.fetch_at {
                if slot.is_some_and(|at| now >= at) {
                    *slot = None;
                    let specific = self.values_prefix.trim_end_matches('/');
                    let general = specific.rsplit_once('/').map(|(parent, _)| parent).filter(|p| !p.is_empty()).unwrap_or(specific);
                    service.fetch_values(&[specific, general], &self.values_prefix);
                }
            }
            self.values.extend(service.take_values());
        }

        if rose {
            self.opened_at = Some(now);
            self.queries_at_open = state.queries;
            self.nudge_at = now + NUDGE_FAST;
            if let Some(service) = &self.service {
                service.nudge();
            }
        }
        if fell {
            self.opened_at = None;
            self.confirmed = false;
            self.seen_at = None;
            self.fetch_at = [None, None];
            self.values.clear();
            if let Some(service) = &self.service {
                service.forget();
            }
            if self.fixed.take().is_some() {
                log(&t!(
                    "OSC: VRChat closed; no longer listening on the fixed port {}.",
                    "OSC: VRChat se cerró; se deja de escuchar en el puerto fijo {}.",
                    "OSC: VRChatが終了したため、固定ポート {} での受信を終了しました。",
                    self.listen
                ));
            }
            self.fixed_busy = false;
        }
        let Some(opened) = self.opened_at else { return };
        if self.confirmed {
            return;
        }
        if now >= self.nudge_at {
            self.nudge_at = now + if now.saturating_duration_since(opened) < NUDGE_FAST_FOR { NUDGE_FAST } else { NUDGE_SLOW };
            if let Some(service) = &self.service {
                service.nudge();
            }
        }
        if self.mode != OscMode::Auto || self.fixed.is_some() {
            return;
        }
        // Is the fixed port needed?
        let attended = state.queries > self.queries_at_open;
        let due = if self.service.is_none() || state.problem.is_some() {
            opened
        } else {
            match self.seen_at {
                Some(seen) => seen.max(opened) + if attended { WAIT_ATTENDED } else { WAIT_SEEN },
                None => opened + WAIT_UNSEEN,
            }
        };
        if now < due {
            return;
        }
        match self.open_fixed(now) {
            Ok(true) => {
                self.fixed_busy = false;
                log(&t!(
                    "OSC: VRChat is not sending through OSCQuery yet; also listening on the fixed port {}.",
                    "OSC: VRChat todavía no envía por OSCQuery; se escucha también en el puerto fijo {}.",
                    "OSC: VRChatがまだOSCQuery経由で送信していないため、固定ポート {} でも受信します。",
                    self.listen
                ));
            }
            Ok(false) => {}
            Err(e) => {
                if !self.fixed_busy {
                    self.fixed_busy = true;
                    let why = if busy(&e) { in_use() } else { e.to_string() };
                    log(&t!(
                        "OSC: VRChat is not sending through OSCQuery yet and the fixed port {} could not be opened ({why}). Retrying every {} s.",
                        "OSC: VRChat todavía no envía por OSCQuery y no se pudo abrir el puerto fijo {} ({why}). Se reintenta cada {} s.",
                        "OSC: VRChatがまだOSCQuery経由で送信しておらず、固定ポート {} も開けませんでした ({why})。{} 秒ごとに再試行します。",
                        self.listen,
                        PORT_RETRY.as_secs()
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::osc::{Arg, encode};
    use std::net::UdpSocket;

    const PREFIX: &str = "/avatar/parameters/VRCam/";

    fn free_port() -> u16 {
        UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
    }

    fn config(mode: &str, listen: u16, send: u16) -> config::Osc {
        config::Osc { mode: mode.into(), listen: format!("127.0.0.1:{listen}"), send: format!("127.0.0.1:{send}") }
    }

    fn message(name: &str) -> Message {
        Message::new(&format!("{PREFIX}{name}"), Arg::Bool(true))
    }

    /// Sends a message to the port and waits for the channel to deliver it.
    fn deliver(channel: &mut Channel, from: &UdpSocket, port: u16, name: &str) -> Vec<Message> {
        from.send_to(&encode(&message(name)), ("127.0.0.1", port)).unwrap();
        let mut out = Vec::new();
        let end = Instant::now() + Duration::from_secs(2);
        while out.is_empty() && Instant::now() < end {
            channel.poll(&mut out);
            std::thread::sleep(Duration::from_millis(2));
        }
        out
    }

    #[test]
    fn fixed_mode_waits_for_a_busy_port_and_recovers() {
        // Another application holds the port VRChat sends to.
        let other = UdpSocket::bind("127.0.0.1:0").unwrap();
        let listen = other.local_addr().unwrap().port();
        let vrchat = UdpSocket::bind("127.0.0.1:0").unwrap();
        vrchat.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let cfg = config("fixed", listen, vrchat.local_addr().unwrap().port());
        let mut channel = Channel::open_with(&cfg, PREFIX, Mdns::loopback(free_port())).unwrap();
        assert_eq!(channel.trouble().as_deref(), Some(format!("OSC port {listen} busy").as_str()));
        assert!(!channel.fixed_open());
        let start = Instant::now();
        channel.tick(start + PORT_RETRY + TICK, false);
        assert!(!channel.fixed_open());

        // The other application closes: the channel recovers by itself.
        drop(other);
        channel.tick(start + PORT_RETRY * 3, false);
        assert!(channel.fixed_open());
        assert_eq!(channel.trouble(), None);
        assert_eq!(deliver(&mut channel, &vrchat, listen, "Full"), vec![message("Full")]);
        assert_eq!(channel.via(), Via::Port);
        channel.send(&message("Link"));
        let mut buf = [0u8; 256];
        let (size, _) = vrchat.recv_from(&mut buf).unwrap();
        assert_eq!(&buf[..size], encode(&message("Link")).as_slice());
    }

    #[test]
    fn auto_mode_uses_its_own_port_and_keeps_the_fixed_one_free() {
        let listen = free_port();
        let vrchat = UdpSocket::bind("127.0.0.1:0").unwrap();
        let cfg = config("auto", listen, vrchat.local_addr().unwrap().port());
        let mut channel = Channel::open_with(&cfg, PREFIX, Mdns::loopback(free_port())).unwrap();
        let own = channel.own_port();
        assert_ne!(own, 0);
        assert_ne!(own, listen);
        let start = Instant::now();
        // Without VRChat open the fixed port is not touched, however much time passes.
        channel.tick(start + WAIT_UNSEEN * 3, false);
        assert!(!channel.fixed_open());
        assert!(UdpSocket::bind(("127.0.0.1", listen)).is_ok());

        // VRChat open and sending through OSCQuery: the fixed port stays free.
        let opened = start + WAIT_UNSEEN * 4;
        channel.tick(opened, true);
        assert_eq!(deliver(&mut channel, &vrchat, own, "Half"), vec![message("Half")]);
        assert_eq!(channel.via(), Via::OscQuery);
        channel.tick(opened + WAIT_UNSEEN * 2, true);
        assert!(!channel.fixed_open());
        assert_eq!(channel.trouble(), None);
    }

    #[test]
    fn auto_mode_falls_back_to_the_fixed_port_and_lets_it_go() {
        let listen = free_port();
        let vrchat = UdpSocket::bind("127.0.0.1:0").unwrap();
        let cfg = config("auto", listen, vrchat.local_addr().unwrap().port());
        let mut channel = Channel::open_with(&cfg, PREFIX, Mdns::loopback(free_port())).unwrap();
        let own = channel.own_port();
        let opened = Instant::now() + Duration::from_secs(1);
        channel.tick(opened, true);
        // It is still early: VRChat may be loading.
        channel.tick(opened + WAIT_UNSEEN - Duration::from_secs(1), true);
        assert!(!channel.fixed_open());
        // The deadline passed with no news: the fixed port is listened on as well.
        channel.tick(opened + WAIT_UNSEEN + Duration::from_secs(1), true);
        assert!(channel.fixed_open());
        assert_eq!(deliver(&mut channel, &vrchat, listen, "Full"), vec![message("Full")]);
        assert_eq!(channel.via(), Via::Port);

        // Something arrives on the app's own port: VRChat already sends through OSCQuery and the fixed one is released.
        assert_eq!(deliver(&mut channel, &vrchat, own, "Half"), vec![message("Half")]);
        assert_eq!(channel.via(), Via::OscQuery);
        assert!(!channel.fixed_open());
        assert!(UdpSocket::bind(("127.0.0.1", listen)).is_ok());

        // VRChat closes and opens again: the count starts over.
        let closed = opened + WAIT_UNSEEN * 2;
        channel.tick(closed, false);
        assert_eq!(channel.via(), Via::None);
        channel.tick(closed + Duration::from_secs(1), true);
        channel.tick(closed + WAIT_UNSEEN, true);
        assert!(!channel.fixed_open());
        channel.tick(closed + WAIT_UNSEEN + Duration::from_secs(2), true);
        assert!(channel.fixed_open());
        // With VRChat closed the fixed port is not held.
        channel.tick(closed + WAIT_UNSEEN * 2, false);
        assert!(!channel.fixed_open());
    }

    #[test]
    fn auto_mode_reports_a_busy_fixed_port_only_when_it_needs_it() {
        let other = UdpSocket::bind("127.0.0.1:0").unwrap();
        let listen = other.local_addr().unwrap().port();
        let vrchat = UdpSocket::bind("127.0.0.1:0").unwrap();
        let cfg = config("auto", listen, vrchat.local_addr().unwrap().port());
        let mut channel = Channel::open_with(&cfg, PREFIX, Mdns::loopback(free_port())).unwrap();
        let own = channel.own_port();
        let opened = Instant::now() + Duration::from_secs(1);
        channel.tick(opened, true);
        assert_eq!(channel.trouble(), None);
        channel.tick(opened + WAIT_UNSEEN + Duration::from_secs(1), true);
        assert!(!channel.fixed_open());
        assert!(channel.trouble().is_some());
        // As soon as VRChat sends through OSCQuery, the busy port stops mattering.
        assert_eq!(deliver(&mut channel, &vrchat, own, "On").len(), 1);
        assert_eq!(channel.trouble(), None);
        drop(other);
    }

    #[test]
    fn oscquery_mode_never_opens_the_fixed_port() {
        let listen = free_port();
        let cfg = config("oscquery", listen, free_port());
        let mut channel = Channel::open_with(&cfg, PREFIX, Mdns::loopback(free_port())).unwrap();
        let opened = Instant::now() + Duration::from_secs(1);
        channel.tick(opened, true);
        channel.tick(opened + WAIT_UNSEEN * 10, true);
        assert!(!channel.fixed_open());
        assert_eq!(channel.trouble(), None);
    }
}
