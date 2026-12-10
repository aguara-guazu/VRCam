//! DNS messages, just enough to announce and look for services on the local
//! network: mDNS (RFC 6762) and DNS-SD (RFC 6763). The message format is the
//! one in section 4 of RFC 1035.
//!
//! When writing, names are not compressed (it is optional); when reading,
//! compression pointers are followed, which is what other applications send.

use std::net::Ipv4Addr;

pub const TYPE_A: u16 = 1;
pub const TYPE_PTR: u16 = 12;
pub const TYPE_TXT: u16 = 16;
pub const TYPE_SRV: u16 = 33;
pub const TYPE_ANY: u16 = 255;

const CLASS_IN: u16 = 1;
/// High bit of the class. In a question: a direct answer is accepted, without
/// multicast. In a record: it replaces what the receiver had stored.
const CLASS_TOP_BIT: u16 = 0x8000;
const FLAG_RESPONSE: u16 = 0x8000;
const FLAG_AUTHORITATIVE: u16 = 0x0400;
const OPCODE_MASK: u16 = 0x7800;
const RCODE_MASK: u16 = 0x000F;
const HEADER: usize = 12;
const MAX_LABEL: usize = 63;
const MAX_NAME: usize = 255;
/// Compression jumps followed before taking the name as invalid.
const MAX_JUMPS: usize = 32;
/// Records read from a message, at most.
const MAX_RECORDS: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub name: String,
    pub kind: u16,
    /// Whoever asks accepts a direct answer.
    pub unicast: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    A(Ipv4Addr),
    Ptr(String),
    Txt(Vec<String>),
    Srv { port: u16, target: String },
    /// Type that is not interpreted. It cannot be written.
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub name: String,
    /// Seconds of validity. Zero says the record ceases to exist.
    pub ttl: u32,
    pub data: Data,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Packet {
    pub response: bool,
    pub questions: Vec<Question>,
    pub answers: Vec<Record>,
    /// Authority and additional sections, together.
    pub extra: Vec<Record>,
}

/// DNS names are case-insensitive.
pub fn same_name(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

fn put_u16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_be_bytes());
}

/// Writes a name as labels separated by dots. A label of more than 63 bytes
/// is cut: whoever builds the names has to respect the limit.
fn put_name(out: &mut Vec<u8>, name: &str) {
    for label in name.split('.').filter(|label| !label.is_empty()) {
        let bytes = &label.as_bytes()[..label.len().min(MAX_LABEL)];
        out.push(bytes.len() as u8);
        out.extend_from_slice(bytes);
    }
    out.push(0);
}

fn put_record(out: &mut Vec<u8>, record: &Record) {
    let kind = match record.data {
        Data::A(_) => TYPE_A,
        Data::Ptr(_) => TYPE_PTR,
        Data::Txt(_) => TYPE_TXT,
        Data::Srv { .. } => TYPE_SRV,
        Data::Other => return,
    };
    put_name(out, &record.name);
    put_u16(out, kind);
    put_u16(out, CLASS_IN);
    out.extend_from_slice(&record.ttl.to_be_bytes());
    let length_at = out.len();
    put_u16(out, 0);
    match &record.data {
        Data::A(address) => out.extend_from_slice(&address.octets()),
        Data::Ptr(target) => put_name(out, target),
        Data::Txt(texts) => {
            for text in texts {
                let bytes = &text.as_bytes()[..text.len().min(255)];
                out.push(bytes.len() as u8);
                out.extend_from_slice(bytes);
            }
            if texts.is_empty() {
                // A TXT without data still carries an empty text (RFC 6763, section 6.1).
                out.push(0);
            }
        }
        Data::Srv { port, target } => {
            put_u16(out, 0); // priority
            put_u16(out, 0); // weight
            put_u16(out, *port);
            put_name(out, target);
        }
        Data::Other => {}
    }
    let length = (out.len() - length_at - 2) as u16;
    out[length_at..length_at + 2].copy_from_slice(&length.to_be_bytes());
}

pub fn encode(packet: &Packet) -> Vec<u8> {
    let writable = |records: &[Record]| records.iter().filter(|r| r.data != Data::Other).count() as u16;
    let mut out = Vec::with_capacity(512);
    put_u16(&mut out, 0); // in mDNS the identifier is zero
    put_u16(&mut out, if packet.response { FLAG_RESPONSE | FLAG_AUTHORITATIVE } else { 0 });
    put_u16(&mut out, packet.questions.len() as u16);
    put_u16(&mut out, writable(&packet.answers));
    put_u16(&mut out, 0);
    put_u16(&mut out, writable(&packet.extra));
    for question in &packet.questions {
        put_name(&mut out, &question.name);
        put_u16(&mut out, question.kind);
        put_u16(&mut out, CLASS_IN | if question.unicast { CLASS_TOP_BIT } else { 0 });
    }
    for record in packet.answers.iter().chain(&packet.extra) {
        put_record(&mut out, record);
    }
    out
}

fn get_u16(buf: &[u8], at: usize) -> Option<u16> {
    let bytes = buf.get(at..at + 2)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn get_u32(buf: &[u8], at: usize) -> Option<u32> {
    let bytes = buf.get(at..at + 4)?;
    Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// Reads a name that starts at `at`. Returns the name and the position that
/// follows it in the message (not in the place a pointer may have jumped to).
fn get_name(buf: &[u8], at: usize) -> Option<(String, usize)> {
    let mut name = String::new();
    let mut at = at;
    let mut after = None;
    let mut jumps = 0;
    loop {
        let length = *buf.get(at)? as usize;
        match length & 0xC0 {
            0x00 if length == 0 => {
                at += 1;
                break;
            }
            0x00 => {
                let label = buf.get(at + 1..at + 1 + length)?;
                if !name.is_empty() {
                    name.push('.');
                }
                name.push_str(&String::from_utf8_lossy(label));
                if name.len() > MAX_NAME {
                    return None;
                }
                at += 1 + length;
            }
            0xC0 => {
                let low = *buf.get(at + 1)? as usize;
                after.get_or_insert(at + 2);
                jumps += 1;
                if jumps > MAX_JUMPS {
                    return None;
                }
                at = ((length & 0x3F) << 8) | low;
            }
            _ => return None,
        }
    }
    Some((name, after.unwrap_or(at)))
}

fn get_record(buf: &[u8], at: usize) -> Option<(Record, usize)> {
    let (name, at) = get_name(buf, at)?;
    let kind = get_u16(buf, at)?;
    let ttl = get_u32(buf, at + 4)?;
    let length = get_u16(buf, at + 8)? as usize;
    let start = at + 10;
    let end = start + length;
    let rdata = buf.get(start..end)?;
    let data = match kind {
        TYPE_A if length == 4 => Data::A(Ipv4Addr::new(rdata[0], rdata[1], rdata[2], rdata[3])),
        TYPE_PTR => Data::Ptr(get_name(buf, start).filter(|(_, after)| *after <= end)?.0),
        TYPE_SRV if length >= 7 => {
            let port = get_u16(buf, start + 4)?;
            let target = get_name(buf, start + 6).filter(|(_, after)| *after <= end)?.0;
            Data::Srv { port, target }
        }
        TYPE_TXT => {
            let mut texts = Vec::new();
            let mut i = 0;
            while i < rdata.len() {
                let n = rdata[i] as usize;
                let text = rdata.get(i + 1..i + 1 + n)?;
                if n > 0 {
                    texts.push(String::from_utf8_lossy(text).into_owned());
                }
                i += 1 + n;
            }
            Data::Txt(texts)
        }
        _ => Data::Other,
    };
    Some((Record { name, ttl, data }, end))
}

/// Parses a message. `None` if it is malformed or is neither a common query
/// nor a common answer.
pub fn decode(buf: &[u8]) -> Option<Packet> {
    if buf.len() < HEADER {
        return None;
    }
    let flags = get_u16(buf, 2)?;
    if flags & OPCODE_MASK != 0 || flags & RCODE_MASK != 0 {
        return None;
    }
    let counts = [get_u16(buf, 4)?, get_u16(buf, 6)?, get_u16(buf, 8)?, get_u16(buf, 10)?].map(usize::from);
    if counts.iter().sum::<usize>() > MAX_RECORDS {
        return None;
    }
    let mut packet = Packet { response: flags & FLAG_RESPONSE != 0, ..Default::default() };
    let mut at = HEADER;
    for _ in 0..counts[0] {
        let (name, after) = get_name(buf, at)?;
        let kind = get_u16(buf, after)?;
        let class = get_u16(buf, after + 2)?;
        packet.questions.push(Question { name, kind, unicast: class & CLASS_TOP_BIT != 0 });
        at = after + 4;
    }
    for section in 1..4 {
        for _ in 0..counts[section] {
            let (record, after) = get_record(buf, at)?;
            if section == 1 { packet.answers.push(record) } else { packet.extra.push(record) }
            at = after;
        }
    }
    Some(packet)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_response() -> Packet {
        let instance = "VRCam-1A2B3C._oscjson._tcp.local";
        let host = "VRCam-1A2B3C.oscjson.local";
        Packet {
            response: true,
            questions: Vec::new(),
            answers: vec![Record { name: "_oscjson._tcp.local".into(), ttl: 120, data: Data::Ptr(instance.into()) }],
            extra: vec![
                Record { name: instance.into(), ttl: 120, data: Data::Srv { port: 51234, target: host.into() } },
                Record { name: instance.into(), ttl: 120, data: Data::Txt(vec!["txtvers=1".into()]) },
                Record { name: host.into(), ttl: 120, data: Data::A(Ipv4Addr::LOCALHOST) },
            ],
        }
    }

    #[test]
    fn query_has_the_known_bytes() {
        let query = Packet {
            questions: vec![Question { name: "_osc._udp.local".into(), kind: TYPE_PTR, unicast: false }],
            ..Default::default()
        };
        let mut expected = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        expected.extend_from_slice(b"\x04_osc\x04_udp\x05local\x00");
        expected.extend_from_slice(&[0, 12, 0, 1]);
        assert_eq!(encode(&query), expected);
        assert_eq!(decode(&expected), Some(query));
    }

    #[test]
    fn response_round_trip() {
        let packet = sample_response();
        let bytes = encode(&packet);
        // Authoritative answer, no questions, one answer and three additional.
        assert_eq!(&bytes[..12], &[0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 3]);
        assert_eq!(decode(&bytes), Some(packet));
    }

    #[test]
    fn unicast_bit_and_empty_txt() {
        let packet = Packet {
            response: false,
            questions: vec![Question { name: "a.local".into(), kind: TYPE_ANY, unicast: true }],
            answers: vec![Record { name: "a.local".into(), ttl: 0, data: Data::Txt(Vec::new()) }],
            extra: Vec::new(),
        };
        let bytes = encode(&packet);
        assert_eq!(decode(&bytes), Some(packet));
        // The empty TXT takes one byte.
        assert_eq!(&bytes[bytes.len() - 3..], &[0, 1, 0]);
    }

    #[test]
    fn compressed_names_are_followed() {
        // Answer built by hand, as a library that compresses writes it: the PTR
        // points to an instance whose end is a pointer to the service name, and
        // the SRV uses pointers for its name and its target.
        let mut b = vec![0, 0, 0x84, 0, 0, 0, 0, 1, 0, 0, 0, 2];
        let service_at = b.len();
        b.extend_from_slice(b"\x04_osc\x04_udp\x05local\x00");
        b.extend_from_slice(&[0, 12, 0, 1, 0, 0, 0, 120]);
        let instance = b"\x14VRChat-Client-ABCDEF";
        b.extend_from_slice(&((instance.len() + 2) as u16).to_be_bytes());
        let instance_at = b.len();
        b.extend_from_slice(instance);
        b.extend_from_slice(&[0xC0, service_at as u8]);
        // SRV: name = pointer to the instance; target = "pc" + pointer to "local".
        b.extend_from_slice(&[0xC0, instance_at as u8, 0, 33, 0x80, 1, 0, 0, 0, 120]);
        let local_at = service_at + 10;
        b.extend_from_slice(&[0, 11, 0, 0, 0, 0, 0x23, 0x28, 2, b'p', b'c', 0xC0, local_at as u8]);
        // A: name = pointer to the SRV target.
        let target_at = b.len() - 5;
        b.extend_from_slice(&[0xC0, target_at as u8, 0, 1, 0x80, 1, 0, 0, 0, 120, 0, 4, 127, 0, 0, 1]);
        let packet = decode(&b).expect("valid message");
        assert_eq!(packet.answers, vec![Record { name: "_osc._udp.local".into(), ttl: 120, data: Data::Ptr("VRChat-Client-ABCDEF._osc._udp.local".into()) }]);
        assert_eq!(
            packet.extra,
            vec![
                Record { name: "VRChat-Client-ABCDEF._osc._udp.local".into(), ttl: 120, data: Data::Srv { port: 9000, target: "pc.local".into() } },
                Record { name: "pc.local".into(), ttl: 120, data: Data::A(Ipv4Addr::LOCALHOST) },
            ]
        );
    }

    #[test]
    fn broken_input_is_rejected_without_panicking() {
        let bytes = encode(&sample_response());
        for cut in 0..bytes.len() {
            assert_eq!(decode(&bytes[..cut]), None, "cut at {cut}");
        }
        // A pointer that points to itself.
        let mut looped = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0xC0, 12, 0, 12, 0, 1];
        assert_eq!(decode(&looped), None);
        // Operation code other than query.
        looped[2] = 0x28;
        assert_eq!(decode(&looped), None);
        // Arbitrary bytes: it must not panic.
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        for _ in 0..2000 {
            let mut noise = bytes.clone();
            for _ in 0..4 {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                let at = (seed as usize) % noise.len();
                noise[at] = (seed >> 24) as u8;
            }
            let _ = decode(&noise);
        }
    }

    #[test]
    fn unknown_types_are_kept_but_not_written() {
        // An AAAA record (type 28) between two known ones.
        let mut b = vec![0, 0, 0x84, 0, 0, 0, 0, 2, 0, 0, 0, 0];
        b.extend_from_slice(b"\x01a\x05local\x00");
        b.extend_from_slice(&[0, 28, 0, 1, 0, 0, 0, 9, 0, 16]);
        b.extend_from_slice(&[0; 16]);
        b.extend_from_slice(b"\x01a\x05local\x00");
        b.extend_from_slice(&[0, 1, 0, 1, 0, 0, 0, 9, 0, 4, 10, 0, 0, 7]);
        let packet = decode(&b).unwrap();
        assert_eq!(packet.answers[0].data, Data::Other);
        assert_eq!(packet.answers[1].data, Data::A(Ipv4Addr::new(10, 0, 0, 7)));
        let again = decode(&encode(&packet)).unwrap();
        assert_eq!(again.answers, vec![packet.answers[1].clone()]);
        assert!(same_name("_OSC._udp.Local", "_osc._udp.local"));
    }
}
