//! Who may talk to the companion, and the encryption of what is said (see
//! "Link" in `docs/phone-link.md`).
//!
//! The key is shown once, inside the code the phone reads from the monitor.
//! From then on both ends prove they have it and derive new keys for each
//! connection. The other end is
//! `android/app/src/main/java/app/vrcam/phone/link/Secure.kt`.

use aes_gcm::aead::{AeadInOut, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce, Tag};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};

pub const VERSION: u8 = 1;
pub const MAC_SIZE: usize = 32;
pub const TAG_SIZE: usize = 16;
pub const NONCE_SIZE: usize = 16;
/// `"VRCP" | version | id | nonce`.
pub const HELLO_SIZE: usize = 4 + 1 + 8 + NONCE_SIZE;
/// `"VRCQ" | version | id | nonce`.
pub const QUESTION_SIZE: usize = HELLO_SIZE;
/// `"VP" | session | counter`.
pub const DATAGRAM_HEAD: usize = 2 + 4 + 8;

/// Bytes nobody can guess, from Windows.
pub fn random<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    let status = unsafe { BCryptGenRandom(None, &mut out, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    // Going on with bytes that are not random would leave the link open.
    assert!(status.is_ok(), "Windows gave no random numbers");
    out
}

/// What the code on the monitor carries: which companion it is and its key.
#[derive(Clone, PartialEq, Eq)]
pub struct Identity {
    pub id: [u8; 8],
    pub key: [u8; 32],
}

impl std::fmt::Debug for Identity {
    /// The key is never written anywhere by accident.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Identity")
    }
}

impl Identity {
    pub fn random() -> Identity {
        Identity { id: random(), key: random() }
    }

    fn mac(&self, parts: &[&[u8]]) -> Hmac<Sha256> {
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(&self.key).expect("any length is valid");
        for part in parts {
            mac.update(part);
        }
        mac
    }

    fn sign(&self, parts: &[&[u8]]) -> [u8; MAC_SIZE] {
        self.mac(parts).finalize().into_bytes().into()
    }

    /// Compares in constant time.
    fn check(&self, parts: &[&[u8]], signature: &[u8]) -> bool {
        self.mac(parts).verify_slice(signature).is_ok()
    }

    /// The answer to a phone that asks where its companion is, if the question
    /// is for this one.
    pub fn answer(&self, question: &[u8], port: u16) -> Option<Vec<u8>> {
        if question.len() != QUESTION_SIZE || &question[..4] != b"VRCQ" || question[4] != VERSION || question[5..13] != self.id {
            return None;
        }
        let port = port.to_le_bytes();
        let mut out = b"VRCA".to_vec();
        out.push(VERSION);
        out.extend_from_slice(&port);
        out.extend_from_slice(&self.sign(&[b"answer", &question[13..], &port]));
        Some(out)
    }
}

/// The start of a connection, from the side of the companion.
pub struct Handshake {
    said: Vec<u8>,
    nonces: [u8; NONCE_SIZE * 2],
    pub session: [u8; 4],
}

impl Handshake {
    /// Answers the first message of a phone. `None` if it does not concern this companion.
    pub fn accept(identity: &Identity, hello: &[u8; HELLO_SIZE]) -> Option<(Handshake, Vec<u8>)> {
        Handshake::accept_with(identity, hello, random(), random())
    }

    fn accept_with(identity: &Identity, hello: &[u8; HELLO_SIZE], session: [u8; 4], nonce: [u8; NONCE_SIZE]) -> Option<(Handshake, Vec<u8>)> {
        if &hello[..4] != b"VRCP" || hello[4] != VERSION || hello[5..13] != identity.id {
            return None;
        }
        let mut reply = b"VRCP".to_vec();
        reply.push(VERSION);
        reply.extend_from_slice(&session);
        reply.extend_from_slice(&nonce);
        let mut said = hello.to_vec();
        said.extend_from_slice(&reply);
        reply.extend_from_slice(&identity.sign(&[b"pc", &said]));
        let mut nonces = [0u8; NONCE_SIZE * 2];
        nonces[..NONCE_SIZE].copy_from_slice(&hello[13..]);
        nonces[NONCE_SIZE..].copy_from_slice(&nonce);
        Some((Handshake { said, nonces, session }, reply))
    }

    /// The phone proves that it has the key; from here there are keys for the connection.
    pub fn finish(self, identity: &Identity, proof: &[u8; MAC_SIZE]) -> Option<Keys> {
        identity.check(&[b"phone", &self.said], proof).then(|| Keys::derive(identity, &self.nonces, self.session))
    }
}

/// One direction of the connection: each message with a counter of its own.
pub struct Lane {
    cipher: Aes256Gcm,
    next: u64,
}

fn nonce(counter: u64) -> Nonce<aes_gcm::aead::consts::U12> {
    let mut bytes = [0u8; 12];
    bytes[4..].copy_from_slice(&counter.to_be_bytes());
    bytes.into()
}

impl Lane {
    fn new(key: &[u8]) -> Lane {
        Lane { cipher: Aes256Gcm::new_from_slice(key).expect("32 bytes"), next: 0 }
    }

    /// One that opens nothing, to put in the place of another.
    #[cfg(test)]
    pub fn broken() -> Lane {
        Lane::new(&[0; 32])
    }

    /// `length | ciphertext | tag`, for TCP.
    pub fn seal(&mut self, message: &[u8]) -> Vec<u8> {
        let length = ((message.len() + TAG_SIZE) as u32).to_le_bytes();
        let mut out = Vec::with_capacity(4 + message.len() + TAG_SIZE);
        out.extend_from_slice(&length);
        out.extend_from_slice(message);
        let tag = self.cipher.encrypt_inout_detached(&nonce(self.next), &length, (&mut out[4..]).into()).expect("the message fits");
        self.next += 1;
        out.extend_from_slice(&tag);
        out
    }

    /// Opens what came after a length: the ciphertext and its tag, in place.
    pub fn open(&mut self, length: [u8; 4], sealed: &mut Vec<u8>) -> bool {
        let counter = self.next;
        self.next += 1;
        self.open_at(counter, &length, sealed)
    }

    fn open_at(&self, counter: u64, extra: &[u8], sealed: &mut Vec<u8>) -> bool {
        let Some(size) = sealed.len().checked_sub(TAG_SIZE) else { return false };
        let tag: [u8; TAG_SIZE] = sealed[size..].try_into().expect("the size of a tag");
        sealed.truncate(size);
        self.cipher.decrypt_inout_detached(&nonce(counter), extra, sealed.as_mut_slice().into(), &Tag::from(tag)).is_ok()
    }

    /// `"VP" | session | counter | ciphertext | tag`, for UDP.
    pub fn seal_datagram(&mut self, session: [u8; 4], message: &[u8]) -> Vec<u8> {
        let mut out = b"VP".to_vec();
        out.extend_from_slice(&session);
        out.extend_from_slice(&self.next.to_be_bytes());
        out.extend_from_slice(message);
        let (head, body) = out.split_at_mut(DATAGRAM_HEAD);
        let tag = self.cipher.encrypt_inout_detached(&nonce(self.next), head, body.into()).expect("the message fits");
        self.next += 1;
        out.extend_from_slice(&tag);
        out
    }

    /// Opens a datagram of that session. The ones that arrive late, after a
    /// newer one, or twice, are dropped.
    pub fn open_datagram(&mut self, session: [u8; 4], datagram: &[u8]) -> Option<Vec<u8>> {
        let (head, body) = datagram.split_at_checked(DATAGRAM_HEAD)?;
        if &head[..2] != b"VP" || head[2..6] != session {
            return None;
        }
        let counter = u64::from_be_bytes(head[6..].try_into().expect("eight bytes"));
        if counter < self.next || counter == u64::MAX {
            return None;
        }
        let mut message = body.to_vec();
        if !self.open_at(counter, head, &mut message) {
            return None;
        }
        self.next = counter + 1;
        Some(message)
    }
}

/// The four directions of a connection.
pub struct Keys {
    pub from_phone: Lane,
    pub to_phone: Lane,
    pub datagrams_from_phone: Lane,
    pub datagrams_to_phone: Lane,
    pub session: [u8; 4],
}

impl Keys {
    fn derive(identity: &Identity, nonces: &[u8], session: [u8; 4]) -> Keys {
        let mut bytes = [0u8; 128];
        Hkdf::<Sha256>::new(Some(nonces), &identity.key).expand(b"vrcam phone 1", &mut bytes).expect("128 bytes are allowed");
        Keys {
            from_phone: Lane::new(&bytes[..32]),
            to_phone: Lane::new(&bytes[32..64]),
            datagrams_from_phone: Lane::new(&bytes[64..96]),
            datagrams_to_phone: Lane::new(&bytes[96..]),
            session,
        }
    }
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64 for addresses, without padding.
pub fn base64url(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let bits = (chunk[0] as u32) << 16 | (*chunk.get(1).unwrap_or(&0) as u32) << 8 | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..=chunk.len() {
            out.push(ALPHABET[(bits >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

pub fn from_base64url(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut count) = (0u32, 0);
    for c in text.bytes() {
        bits = bits << 6 | ALPHABET.iter().position(|&a| a == c)? as u32;
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    // What is left over is padding: fewer than a byte, and zero.
    (count < 6 && bits == 0).then_some(out)
}

#[cfg(test)]
pub mod tests {
    use super::super::wire::tests::vector;
    use super::*;

    /// The other end, for the tests that take the place of the phone.
    pub struct PhoneSide {
        identity: Identity,
        said: Vec<u8>,
        nonce: [u8; NONCE_SIZE],
    }

    impl PhoneSide {
        pub fn start(identity: &Identity, nonce: [u8; NONCE_SIZE]) -> PhoneSide {
            let mut said = b"VRCP".to_vec();
            said.push(VERSION);
            said.extend_from_slice(&identity.id);
            said.extend_from_slice(&nonce);
            PhoneSide { identity: identity.clone(), said, nonce }
        }

        pub fn hello(&self) -> [u8; HELLO_SIZE] {
            self.said.as_slice().try_into().unwrap()
        }

        /// Checks the answer and gives the proof and the keys, seen from the companion's names.
        pub fn finish(mut self, reply: &[u8]) -> Option<([u8; MAC_SIZE], Keys)> {
            let (open, signature) = reply.split_at(reply.len() - MAC_SIZE);
            self.said.extend_from_slice(open);
            if !self.identity.check(&[b"pc", &self.said], signature) {
                return None;
            }
            let mut nonces = self.nonce.to_vec();
            nonces.extend_from_slice(&open[9..]);
            let proof = self.identity.sign(&[b"phone", &self.said]);
            Some((proof, Keys::derive(&self.identity, &nonces, open[5..9].try_into().unwrap())))
        }
    }

    fn identity() -> Identity {
        // Not a secret: the one of the shared test vectors.
        Identity { id: [1, 2, 3, 4, 5, 6, 7, 8], key: std::array::from_fn(|i| i as u8) }
    }

    #[test]
    fn both_ends_agree_and_match_the_shared_vectors() {
        let id = identity();
        let phone = PhoneSide::start(&id, [0x11; 16]);
        assert_eq!(phone.hello().to_vec(), vector("hello"));
        let (handshake, reply) = Handshake::accept_with(&id, &phone.hello(), [9, 8, 7, 6], [0x22; 16]).unwrap();
        assert_eq!(reply, vector("reply"));
        let (proof, mut theirs) = phone.finish(&reply).unwrap();
        assert_eq!(proof.to_vec(), vector("proof"));
        let mut ours = handshake.finish(&id, &proof).unwrap();
        // Two messages: the counter moves.
        let first = theirs.from_phone.seal(b"one");
        let second = theirs.from_phone.seal(b"two");
        assert_eq!(first, vector("sealed_one"));
        assert_eq!(second, vector("sealed_two"));
        for (sealed, plain) in [(first, b"one"), (second, b"two")] {
            let mut body = sealed[4..].to_vec();
            assert!(ours.from_phone.open(sealed[..4].try_into().unwrap(), &mut body));
            assert_eq!(body, plain);
        }
        let datagram = theirs.datagrams_from_phone.seal_datagram([9, 8, 7, 6], b"pose");
        assert_eq!(datagram, vector("datagram"));
        assert_eq!(ours.datagrams_from_phone.open_datagram([9, 8, 7, 6], &datagram).unwrap(), b"pose");
        assert_eq!(id.answer(&vector("question"), 29570).unwrap(), vector("answer"));
    }

    #[test]
    fn strangers_and_repeated_messages_are_rejected() {
        let id = identity();
        let other = Identity { key: [7; 32], ..id.clone() };
        // Another key: the phone does not trust the companion, nor the companion the phone.
        let phone = PhoneSide::start(&other, [1; 16]);
        let (handshake, reply) = Handshake::accept(&id, &phone.hello()).unwrap();
        assert!(phone.finish(&reply).is_none());
        assert!(handshake.finish(&id, &[0; 32]).is_none());
        // Another companion.
        let stranger = Identity { id: [0; 8], ..id.clone() };
        assert!(Handshake::accept(&id, &PhoneSide::start(&stranger, [1; 16]).hello()).is_none());
        assert!(id.answer(&[b'x'; QUESTION_SIZE], 1).is_none());

        let phone = PhoneSide::start(&id, random());
        let (handshake, reply) = Handshake::accept(&id, &phone.hello()).unwrap();
        let (proof, mut theirs) = phone.finish(&reply).unwrap();
        let mut ours = handshake.finish(&id, &proof).unwrap();
        let session = ours.session;
        let (first, second) = (theirs.datagrams_from_phone.seal_datagram(session, b"1"), theirs.datagrams_from_phone.seal_datagram(session, b"2"));
        let mut open = |d: &[u8]| ours.datagrams_from_phone.open_datagram(session, d);
        let mut touched = second.clone();
        *touched.last_mut().unwrap() ^= 1;
        assert_eq!(open(&touched), None);
        assert_eq!(open(&second).as_deref(), Some(&b"2"[..]));
        assert_eq!(open(&second), None);
        assert_eq!(open(&first), None);
        assert_eq!(open(&first[..5]), None);
        // A TCP message out of place.
        let sealed = theirs.from_phone.seal(b"x");
        let next = theirs.from_phone.seal(b"y");
        assert!(!ours.from_phone.open(next[..4].try_into().unwrap(), &mut next[4..].to_vec()));
        let _ = sealed;
        assert!(!ours.from_phone.open([0; 4], &mut vec![1, 2, 3]));
    }

    #[test]
    fn base64_round_trip() {
        for data in [&b""[..], b"a", b"ab", b"abc", b"\xFB\xFF\xFE\x01"] {
            assert_eq!(from_base64url(&base64url(data)).unwrap(), data);
        }
        assert_eq!(base64url(b"\xFB\xFF\xFE"), "-__-");
        assert_eq!(from_base64url("a"), None);
        assert_eq!(from_base64url("ab+c"), None);
        assert_ne!(random::<16>(), random::<16>());
        assert_eq!(format!("{:?}", identity()), "Identity");
    }
}
