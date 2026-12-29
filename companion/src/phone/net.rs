//! The network side of the link: finding each other, connecting and sending
//! what matters first (see "Link" in `docs/phone-link.md`).
//!
//! One phone at a time. The last one that proves it has the key takes the
//! place of the one before: a phone that lost the Wi-Fi comes back without
//! waiting for the old connection to be given up.

use super::flow::{Flow, Held};
use super::secure::{HELLO_SIZE, Handshake, Identity, Keys, Lane, MAC_SIZE, QUESTION_SIZE};
use super::wire::{self, FromPhone};
use super::{Input, clock};
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::os::windows::io::AsRawSocket;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::IO::CancelIoEx;

/// Connections that have not proved anything yet, at once.
const MOST_STRANGERS: usize = 6;
const STRANGER_TIME: Duration = Duration::from_secs(4);
/// The phone says something at least every two seconds.
const SILENCE: Duration = Duration::from_secs(8);
const WRITE_TIME: Duration = Duration::from_secs(5);
/// Nothing a phone sends is larger.
const LARGEST: usize = 64 * 1024;
/// Images waiting to go out before the network is considered too slow.
const MOST_IMAGES: usize = 6;
/// Files waiting to go out.
const MOST_PARCELS: usize = 8;
/// Pieces of a file that go for each image the phone says it has: a photo does
/// not fill the way of the images.
const PIECES: usize = 2;
/// Without images for this long, files have the way for themselves.
const ALONE: Duration = Duration::from_millis(400);
/// Bytes left in the hands of Windows: little, so that what is urgent does not
/// wait behind a photo.
const SEND_BUFFER: usize = 128 * 1024;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic while holding one of these locks leaves nothing half done.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A file on its way.
struct Parcel {
    number: u32,
    data: Arc<Vec<u8>>,
    sent: usize,
}

/// What waits to be sent, by importance.
#[derive(Default)]
struct Outbox {
    urgent: VecDeque<Vec<u8>>,
    images: VecDeque<Vec<u8>>,
    parcels: VecDeque<Parcel>,
    /// Images are dropped until the next one that stands on its own.
    broken: bool,
    closed: bool,
    /// Pieces of files since the phone last said something of the images.
    pieces: usize,
    image_at: Option<Instant>,
}

impl Outbox {
    fn next(&mut self) -> Option<Vec<u8>> {
        if let Some(message) = self.urgent.pop_front().or_else(|| self.images.pop_front()) {
            return Some(message);
        }
        if self.pieces >= PIECES && self.image_at.is_some_and(|at| at.elapsed() < ALONE) {
            return None;
        }
        let parcel = self.parcels.front_mut()?;
        self.pieces += 1;
        let end = (parcel.sent + wire::FILE_PIECE).min(parcel.data.len());
        let message = wire::file(parcel.number, parcel.sent as u32, parcel.data.len() as u32, &parcel.data[parcel.sent..end]);
        parcel.sent = end;
        if end == parcel.data.len() {
            self.parcels.pop_front();
        }
        Some(message)
    }

    /// Returns `false` if the image was not taken: a key frame is needed.
    fn image(&mut self, key: bool, message: Vec<u8>) -> bool {
        if self.images.len() >= MOST_IMAGES {
            // Late images are of no use to anyone.
            self.images.clear();
            self.broken = true;
        }
        if self.broken && !key {
            return false;
        }
        self.broken = false;
        self.image_at = Some(Instant::now());
        self.images.push_back(message);
        true
    }
}

struct Connection {
    number: u64,
    peer: SocketAddr,
    stream: TcpStream,
    outbox: Mutex<Outbox>,
    ready: Condvar,
    flow: Mutex<Flow>,
    session: [u8; 4],
    /// The UDP side: what comes and what goes.
    datagrams: Mutex<(Lane, Lane)>,
}

impl Connection {
    fn post(&self, message: Vec<u8>) {
        lock(&self.outbox).urgent.push_back(message);
        self.ready.notify_one();
    }

    fn close(&self) {
        lock(&self.outbox).closed = true;
        self.ready.notify_all();
        let _ = self.stream.shutdown(Shutdown::Both);
        // In Windows a read that is already waiting does not notice: it would
        // go on taking what the other end says.
        unsafe {
            let _ = CancelIoEx(HANDLE(self.stream.as_raw_socket() as *mut _), None);
        }
    }

    /// Sends what is waiting until the connection closes.
    fn write(&self, mut lane: Lane) {
        let mut stream = &self.stream;
        loop {
            let message = {
                let mut outbox = lock(&self.outbox);
                loop {
                    if outbox.closed {
                        return;
                    }
                    if let Some(message) = outbox.next() {
                        break message;
                    }
                    // What waits for the images to go may wait for nothing.
                    let most = if outbox.parcels.is_empty() { Duration::from_secs(3600) } else { ALONE / 4 };
                    outbox = self.ready.wait_timeout(outbox, most).unwrap_or_else(|e| e.into_inner()).0;
                }
            };
            if stream.write_all(&lane.seal(&message)).is_err() {
                self.close();
                return;
            }
        }
    }
}

struct Shared {
    identity: Mutex<Identity>,
    events: Sender<Input>,
    current: Mutex<Option<Arc<Connection>>>,
    strangers: AtomicUsize,
    number: AtomicU64,
    stop: AtomicBool,
    port: u16,
}

impl Shared {
    fn current(&self) -> Option<Arc<Connection>> {
        lock(&self.current).clone()
    }

    /// What a phone says once it was decrypted. A ping is answered here, before
    /// anything else delays it.
    fn receive(&self, from: &Connection, message: &[u8], arrival: u64, answer: impl FnOnce(Vec<u8>)) {
        match wire::decode(message) {
            Some(FromPhone::Ping { number, time_ns }) => answer(wire::pong(number, time_ns, arrival, clock::ns())),
            Some(FromPhone::Seen { arrived, shown }) => {
                lock(&from.flow).seen(arrived, shown, clock::now());
                lock(&from.outbox).pieces = 0;
                from.ready.notify_one();
            }
            Some(what) => {
                let _ = self.events.send(Input::Phone(from.number, what));
            }
            // From a newer version, perhaps: the rest still serves.
            None => {}
        }
    }

    fn serve(self: &Arc<Self>, stream: TcpStream, peer: SocketAddr) {
        let keys = self.greet(&stream);
        self.strangers.fetch_sub(1, Ordering::AcqRel);
        let Some(keys) = keys.ok().flatten() else { return };
        let Keys { from_phone, to_phone, datagrams_from_phone, datagrams_to_phone, session } = keys;
        let connection = Arc::new(Connection {
            number: self.number.fetch_add(1, Ordering::AcqRel) + 1,
            peer,
            stream,
            outbox: Mutex::default(),
            ready: Condvar::new(),
            flow: Mutex::default(),
            session,
            datagrams: Mutex::new((datagrams_from_phone, datagrams_to_phone)),
        });
        if let Some(old) = lock(&self.current).replace(connection.clone()) {
            old.close();
        }
        let _ = self.events.send(Input::Connected(connection.number, peer));
        let writer = {
            let connection = connection.clone();
            std::thread::spawn(move || connection.write(to_phone))
        };
        let _ = self.read(&connection, from_phone);
        connection.close();
        let _ = writer.join();
        let mut current = lock(&self.current);
        if current.as_ref().is_some_and(|c| c.number == connection.number) {
            *current = None;
        }
        drop(current);
        let _ = self.events.send(Input::Disconnected(connection.number));
    }

    fn greet(&self, mut stream: &TcpStream) -> io::Result<Option<Keys>> {
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(STRANGER_TIME))?;
        stream.set_write_timeout(Some(WRITE_TIME))?;
        let _ = socket2::SockRef::from(stream).set_send_buffer_size(SEND_BUFFER);
        let mut hello = [0u8; HELLO_SIZE];
        stream.read_exact(&mut hello)?;
        let identity = lock(&self.identity).clone();
        let Some((handshake, reply)) = Handshake::accept(&identity, &hello) else { return Ok(None) };
        stream.write_all(&reply)?;
        let mut proof = [0u8; MAC_SIZE];
        stream.read_exact(&mut proof)?;
        stream.set_read_timeout(Some(SILENCE))?;
        Ok(handshake.finish(&identity, &proof))
    }

    fn read(&self, connection: &Connection, mut lane: Lane) -> io::Result<()> {
        let mut stream = &connection.stream;
        loop {
            let mut length = [0u8; 4];
            stream.read_exact(&mut length)?;
            let size = u32::from_le_bytes(length) as usize;
            if size > LARGEST {
                return Ok(());
            }
            let mut message = vec![0u8; size];
            stream.read_exact(&mut message)?;
            let arrival = clock::ns();
            if !lane.open(length, &mut message) {
                return Ok(());
            }
            self.receive(connection, &message, arrival, |pong| connection.post(pong));
        }
    }

    fn datagrams(&self, socket: &UdpSocket) {
        let mut buffer = [0u8; 2048];
        while !self.stop.load(Ordering::Acquire) {
            // Among the errors there is "nobody listens at that port", about
            // an earlier answer: it says nothing about the next datagram.
            let Ok((size, from)) = socket.recv_from(&mut buffer) else { continue };
            let arrival = clock::ns();
            let datagram = &buffer[..size];
            if datagram.starts_with(b"VRCQ") {
                if size == QUESTION_SIZE {
                    let identity = lock(&self.identity).clone();
                    if let Some(answer) = identity.answer(datagram, self.port) {
                        let _ = socket.send_to(&answer, from);
                    }
                }
                continue;
            }
            let Some(connection) = self.current() else { continue };
            // The phone may change its port, not its address.
            if from.ip() != connection.peer.ip() {
                continue;
            }
            let opened = lock(&connection.datagrams).0.open_datagram(connection.session, datagram);
            if let Some(message) = opened {
                self.receive(&connection, &message, arrival, |pong| {
                    let sealed = lock(&connection.datagrams).1.seal_datagram(connection.session, &pong);
                    let _ = socket.send_to(&sealed, from);
                });
            }
        }
    }
}

pub struct Net {
    shared: Arc<Shared>,
    local: SocketAddr,
    threads: Vec<JoinHandle<()>>,
}

impl Net {
    /// Listens at that address, over TCP and UDP. The events go to `events`.
    pub fn open(listen: SocketAddr, identity: Identity, events: Sender<Input>) -> io::Result<Net> {
        // With port 0, one that is free for both.
        let mut attempt = 0;
        let (listener, socket) = loop {
            let listener = TcpListener::bind(listen)?;
            match UdpSocket::bind(listener.local_addr()?) {
                Ok(socket) => break (listener, socket),
                Err(_) if listen.port() == 0 && attempt < 20 => attempt += 1,
                Err(e) => return Err(e),
            }
        };
        let local = listener.local_addr()?;
        // Windows loses the datagram that arrives just as a wait ends: few of them.
        socket.set_read_timeout(Some(Duration::from_secs(2)))?;
        let shared = Arc::new(Shared {
            identity: Mutex::new(identity),
            events,
            current: Mutex::new(None),
            strangers: AtomicUsize::new(0),
            number: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            port: local.port(),
        });
        let accepting = {
            let shared = shared.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    if shared.stop.load(Ordering::Acquire) {
                        return;
                    }
                    let Ok(stream) = stream else {
                        std::thread::sleep(Duration::from_millis(50));
                        continue;
                    };
                    let Ok(peer) = stream.peer_addr() else { continue };
                    if shared.strangers.fetch_add(1, Ordering::AcqRel) >= MOST_STRANGERS {
                        shared.strangers.fetch_sub(1, Ordering::AcqRel);
                        continue;
                    }
                    let shared = shared.clone();
                    std::thread::spawn(move || shared.serve(stream, peer));
                }
            })
        };
        let receiving = {
            let shared = shared.clone();
            std::thread::spawn(move || shared.datagrams(&socket))
        };
        Ok(Net { shared, local, threads: vec![accepting, receiving] })
    }

    pub fn port(&self) -> u16 {
        self.local.port()
    }

    /// Sends an event to the phone, before anything else that waits.
    pub fn post(&self, message: Vec<u8>) {
        if let Some(connection) = self.shared.current() {
            connection.post(message);
        }
    }

    /// Sends a file, a piece at a time and only when there is nothing better to
    /// send. The ones that were asked for before go first.
    pub fn send_file(&self, number: u32, data: Arc<Vec<u8>>) {
        if let Some(connection) = self.shared.current() {
            let mut outbox = lock(&connection.outbox);
            if !data.is_empty() && outbox.parcels.len() < MOST_PARCELS && outbox.parcels.iter().all(|p| p.number != number) {
                outbox.parcels.push_back(Parcel { number, data, sent: 0 });
                connection.ready.notify_one();
            }
        }
    }

    /// Who may connect from now on. The phone that was connected is let go.
    pub fn set_identity(&self, identity: Identity) {
        *lock(&self.shared.identity) = identity;
        self.drop_phone();
    }

    pub fn drop_phone(&self) {
        if let Some(connection) = self.shared.current() {
            connection.close();
        }
    }

    /// The exit for the images, for the thread that makes them.
    pub fn images(&self) -> Images {
        Images(self.shared.clone())
    }
}

impl Drop for Net {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.drop_phone();
        // Wakes up the thread that waits for connections, and the one of the datagrams.
        let ip = if self.local.ip().is_unspecified() { Ipv4Addr::LOCALHOST.into() } else { self.local.ip() };
        let here = SocketAddr::new(ip, self.local.port());
        let _ = TcpStream::connect_timeout(&here, Duration::from_millis(500));
        let _ = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).and_then(|s| s.send_to(&[], here));
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

#[derive(Clone)]
pub struct Images(Arc<Shared>);

impl Images {
    /// Whether one more image is worth making, with that many still inside the
    /// encoder: if there are enough on their way, it would only wait.
    pub fn room(&self, inside: usize) -> bool {
        self.0.current().is_none_or(|c| lock(&c.flow).room(inside, clock::now()))
    }

    /// The ones there was no room for since the last time.
    pub fn held(&self) -> Held {
        self.0.current().map(|c| lock(&c.flow).held()).unwrap_or_default()
    }

    /// Returns `false` if the image was dropped: the network does not keep up,
    /// and the next one that is taken has to stand on its own.
    pub fn push(&self, number: u32, key: bool, message: Vec<u8>) -> bool {
        let Some(connection) = self.0.current() else { return true };
        let taken = lock(&connection.outbox).image(key, message);
        if taken {
            lock(&connection.flow).sent(number, clock::now());
        }
        connection.ready.notify_one();
        taken
    }
}

#[cfg(test)]
pub mod tests {
    use super::super::secure::tests::PhoneSide;
    use super::super::secure::random;
    use super::*;
    use std::sync::mpsc::{self, channel};
    use std::time::Instant;

    /// Where images go when no phone is connected.
    pub fn nowhere() -> Images {
        Images(Arc::new(Shared {
            identity: Mutex::new(Identity::random()),
            events: channel().0,
            current: Mutex::new(None),
            strangers: AtomicUsize::new(0),
            number: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            port: 0,
        }))
    }

    /// A phone, for the tests.
    pub struct Phone {
        pub stream: TcpStream,
        pub socket: UdpSocket,
        keys: Keys,
        server: SocketAddr,
    }

    /// The part of a phone that sends datagrams.
    pub struct Sender {
        socket: UdpSocket,
        lane: Lane,
        session: [u8; 4],
        server: SocketAddr,
    }

    impl Sender {
        pub fn send_datagram(&mut self, message: &[u8]) {
            let sealed = self.lane.seal_datagram(self.session, message);
            let _ = self.socket.send_to(&sealed, self.server);
        }
    }

    /// The part that listens.
    pub struct Receiver {
        stream: TcpStream,
        lane: Lane,
    }

    impl Receiver {
        pub fn receive(&mut self) -> Option<Vec<u8>> {
            let mut length = [0u8; 4];
            self.stream.read_exact(&mut length).ok()?;
            let mut message = vec![0u8; u32::from_le_bytes(length) as usize];
            self.stream.read_exact(&mut message).ok()?;
            assert!(self.lane.open(length, &mut message), "a message that cannot be decrypted");
            Some(message)
        }
    }

    impl Phone {
        pub fn connect(server: SocketAddr, identity: &Identity) -> Option<Phone> {
            let mut stream = TcpStream::connect(server).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            stream.set_nodelay(true).unwrap();
            let side = PhoneSide::start(identity, random());
            stream.write_all(&side.hello()).unwrap();
            let mut reply = [0u8; 4 + 1 + 4 + 16 + MAC_SIZE];
            stream.read_exact(&mut reply).ok()?;
            let (proof, keys) = side.finish(&reply)?;
            stream.write_all(&proof).unwrap();
            let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            Some(Phone { stream, socket, keys, server })
        }

        /// Takes away the part that sends datagrams: from here on, it is the only one.
        pub fn sender(&mut self) -> Sender {
            let lane = std::mem::replace(&mut self.keys.datagrams_from_phone, Lane::broken());
            Sender { socket: self.socket.try_clone().unwrap(), lane, session: self.keys.session, server: self.server }
        }

        /// The same with the part that listens.
        pub fn receiver(&mut self) -> Receiver {
            let lane = std::mem::replace(&mut self.keys.to_phone, Lane::broken());
            Receiver { stream: self.stream.try_clone().unwrap(), lane }
        }

        pub fn send(&mut self, message: &[u8]) {
            assert!(self.try_send(message));
        }

        /// `false` if the companion is no longer there.
        pub fn try_send(&mut self, message: &[u8]) -> bool {
            let sealed = self.keys.from_phone.seal(message);
            self.stream.write_all(&sealed).is_ok()
        }

        pub fn send_datagram(&mut self, message: &[u8]) {
            let sealed = self.keys.datagrams_from_phone.seal_datagram(self.keys.session, message);
            self.socket.send_to(&sealed, self.server).unwrap();
        }

        pub fn receive(&mut self) -> Option<Vec<u8>> {
            let mut length = [0u8; 4];
            self.stream.read_exact(&mut length).ok()?;
            let mut message = vec![0u8; u32::from_le_bytes(length) as usize];
            self.stream.read_exact(&mut message).ok()?;
            assert!(self.keys.to_phone.open(length, &mut message), "a message that cannot be decrypted");
            Some(message)
        }

        fn receive_datagram(&mut self) -> Vec<u8> {
            let mut buffer = [0u8; 2048];
            let (size, _) = self.socket.recv_from(&mut buffer).unwrap();
            self.keys.datagrams_to_phone.open_datagram(self.keys.session, &buffer[..size]).unwrap()
        }
    }

    fn open() -> (Net, Identity, mpsc::Receiver<Input>, SocketAddr) {
        let identity = Identity::random();
        let (tx, rx) = channel();
        let net = Net::open("127.0.0.1:0".parse().unwrap(), identity.clone(), tx).unwrap();
        let address = net.local;
        (net, identity, rx, address)
    }

    fn next(rx: &mpsc::Receiver<Input>) -> Input {
        rx.recv_timeout(Duration::from_secs(5)).expect("no event")
    }

    #[test]
    fn a_phone_connects_and_both_talk() {
        let (net, identity, rx, address) = open();
        let mut phone = Phone::connect(address, &identity).unwrap();
        let Input::Connected(number, peer) = next(&rx) else { panic!() };
        assert!(peer.ip().is_loopback());
        phone.send(br#"{"do":"hello"}"#.iter().fold(vec![wire::TEXT], |mut v, b| { v.push(*b); v }).as_slice());
        assert!(matches!(next(&rx), Input::Phone(n, FromPhone::Text(t)) if n == number && t == r#"{"do":"hello"}"#));
        // The same by the two ways, and the ping answered by the one it came.
        phone.send_datagram(&[&[wire::TEXT][..], b"udp"].concat());
        assert!(matches!(next(&rx), Input::Phone(_, FromPhone::Text(t)) if t == "udp"));
        let ping = [&[wire::PING][..], &7u32.to_le_bytes(), &5u64.to_le_bytes()].concat();
        phone.send_datagram(&ping);
        phone.send(&ping);
        for pong in [phone.receive_datagram(), phone.receive().unwrap()] {
            assert_eq!((pong[0], &pong[1..13]), (wire::PONG, &ping[1..13]));
        }
        net.post(wire::event(&serde_json::json!({ "is": "welcome" })));
        assert_eq!(phone.receive().unwrap(), [&[wire::EVENT][..], br#"{"is":"welcome"}"#].concat());
        // A second one takes its place.
        let _other = Phone::connect(address, &identity).unwrap();
        let mut seen = vec![next(&rx), next(&rx)];
        seen.sort_by_key(|e| matches!(e, Input::Disconnected(_)));
        assert!(matches!(seen[0], Input::Connected(n, _) if n == number + 1));
        assert!(matches!(seen[1], Input::Disconnected(n) if n == number));
        assert!(phone.receive().is_none());
    }

    #[test]
    fn strangers_get_nothing() {
        let (net, identity, rx, address) = open();
        assert!(Phone::connect(address, &Identity::random()).is_none());
        let other = Identity { key: [1; 32], ..identity.clone() };
        assert!(Phone::connect(address, &other).is_none());
        let mut noise = TcpStream::connect(address).unwrap();
        noise.write_all(&[0xAA; 300]).unwrap();
        let mut rest = Vec::new();
        noise.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let _ = noise.read_to_end(&mut rest);
        assert!(rest.is_empty());
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
        // After "Forget phones" the old key is one more stranger.
        let mut phone = Phone::connect(address, &identity).unwrap();
        assert!(matches!(next(&rx), Input::Connected(..)));
        net.set_identity(Identity::random());
        assert!(phone.receive().is_none());
        assert!(Phone::connect(address, &identity).is_none());
    }

    #[test]
    fn a_paired_phone_finds_the_computer() {
        let (_net, identity, _rx, address) = open();
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.set_read_timeout(Some(Duration::from_millis(1500))).unwrap();
        let ask = |id: &[u8; 8]| [&b"VRCQ\x01"[..], id, &[0x33; 16]].concat();
        let mut buffer = [0u8; 128];
        socket.send_to(&ask(&identity.id), address).unwrap();
        let (size, _) = socket.recv_from(&mut buffer).unwrap();
        assert_eq!(buffer[..size], identity.answer(&ask(&identity.id), address.port()).unwrap());
        socket.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
        socket.send_to(&ask(&[9; 8]), address).unwrap();
        assert!(socket.recv_from(&mut buffer).is_err());
    }

    #[test]
    fn what_is_urgent_goes_first_and_late_images_are_dropped() {
        let mut outbox = Outbox { parcels: [Parcel { number: 4, data: Arc::new(vec![5; wire::FILE_PIECE + 10]), sent: 0 }].into(), ..Default::default() };
        assert!(outbox.image(false, vec![1]));
        outbox.urgent.push_back(vec![2]);
        assert_eq!(outbox.next().unwrap(), [2]);
        assert_eq!(outbox.next().unwrap(), [1]);
        assert_eq!(outbox.next().unwrap().len(), wire::FILE_PIECE + 13);
        assert_eq!(outbox.next().unwrap().len(), 10 + 13);
        assert_eq!(outbox.next(), None);
        for _ in 0..MOST_IMAGES {
            assert!(outbox.image(false, vec![1]));
        }
        // One too many: they all go, and until the next key frame none enters.
        assert!(!outbox.image(false, vec![1]));
        assert!(!outbox.image(false, vec![1]) && outbox.images.is_empty());
        assert!(outbox.image(true, vec![9]) && outbox.image(false, vec![1]));
        assert_eq!(outbox.next().unwrap(), [9]);
        assert_eq!(outbox.next().unwrap(), [1]);
        // A photo goes little by little while there are images, as the phone gets them.
        outbox.parcels.push_back(Parcel { number: 8, data: Arc::new(vec![7; wire::FILE_PIECE * 9]), sent: 0 });
        outbox.pieces = 0;
        assert_eq!((0..5).filter(|_| outbox.next().is_some()).count(), PIECES);
        outbox.pieces = 0;
        assert!(outbox.next().is_some());
        // And in one go when there are none.
        outbox.image_at = None;
        assert_eq!((0..9).filter(|_| outbox.next().is_some()).count(), 9 - PIECES - 1);
    }

    #[test]
    fn files_and_images_arrive_whole() {
        let (net, identity, rx, address) = open();
        let mut phone = Phone::connect(address, &identity).unwrap();
        assert!(matches!(next(&rx), Input::Connected(..)));
        let data: Arc<Vec<u8>> = Arc::new((0..300_000u32).map(|i| (i * 7 % 251) as u8).collect());
        net.send_file(3, data.clone());
        let images = net.images();
        let started = Instant::now();
        for i in 0..5u32 {
            images.push(i, i == 0, vec![wire::VIDEO; 20_000]);
        }
        let (mut got, mut shown) = (vec![0u8; data.len()], 0);
        let mut left = data.len();
        while left > 0 || shown < 5 {
            let message = phone.receive().unwrap();
            if message[0] == wire::VIDEO {
                shown += 1;
                continue;
            }
            let at = u32::from_le_bytes(message[5..9].try_into().unwrap()) as usize;
            got[at..at + message.len() - 13].copy_from_slice(&message[13..]);
            left -= message.len() - 13;
        }
        assert_eq!(got, *data);
        assert!(started.elapsed() < Duration::from_secs(3));
    }
}
