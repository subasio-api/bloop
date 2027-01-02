//! The words of a lane's server: STUN (RFC 8489) and TURN (RFC 8656), as far as one
//! lane needs them. Only bytes in and out; [`super`] has the sockets.
use md5::{Digest, Md5};
use ring::hmac;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

const COOKIE: u32 = 0x2112_a442;
/// Longer than anything that is sent through it.
pub const LONGEST: usize = 2048;

pub mod ask {
    pub const BINDING: u16 = 0x001;
    pub const ALLOCATE: u16 = 0x003;
    pub const REFRESH: u16 = 0x004;
    pub const PERMIT: u16 = 0x008;
    pub const CHANNEL: u16 = 0x009;
    pub const SEND: u16 = 0x006;
    pub const DATA: u16 = 0x007;
}
pub mod has {
    pub const USER: u16 = 0x0006;
    pub const PROOF: u16 = 0x0008;
    pub const ERROR: u16 = 0x0009;
    pub const CHANNEL: u16 = 0x000c;
    pub const LIFETIME: u16 = 0x000d;
    pub const PEER: u16 = 0x0012;
    pub const DATA: u16 = 0x0013;
    pub const REALM: u16 = 0x0014;
    pub const NONCE: u16 = 0x0015;
    pub const RELAYED: u16 = 0x0016;
    pub const TRANSPORT: u16 = 0x0019;
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Ask,
    Tell,
    Done,
    Refused,
}
pub type Id = [u8; 12];

/// Who asks. The server says what else belongs to it when it is asked the first time.
#[derive(Clone, Default)]
pub struct Proof {
    pub user: String,
    pub pass: String,
    pub realm: Vec<u8>,
    pub nonce: Vec<u8>,
}
impl Proof {
    fn key(&self) -> hmac::Key {
        // The protocol wants this one. It guards no content, only who may use the server.
        let mut all = Md5::new();
        all.update(self.user.as_bytes());
        all.update(b":");
        all.update(&self.realm);
        all.update(b":");
        all.update(self.pass.as_bytes());
        hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &all.finalize())
    }
}
/// Something to say to the server, or that it said.
#[derive(Debug, PartialEq)]
pub struct Words<'a> {
    pub kind: Kind,
    pub what: u16,
    pub id: Id,
    pub all: Vec<(u16, &'a [u8])>,
}
impl<'a> Words<'a> {
    pub fn read(m: &'a [u8]) -> Option<Self> {
        let two = |at: usize| Some(u16::from_be_bytes(m.get(at..at + 2)?.try_into().ok()?));
        let (what, long) = (two(0)?, two(2)? as usize);
        if what >> 14 != 0 || m.get(4..8)? != COOKIE.to_be_bytes() || m.len() < 20 + long {
            return None;
        }
        let kind = match what & 0x0110 {
            0x0000 => Kind::Ask,
            0x0010 => Kind::Tell,
            0x0100 => Kind::Done,
            _ => Kind::Refused,
        };
        let (mut at, mut all) = (20, vec![]);
        while at + 4 <= 20 + long {
            let n = two(at + 2)? as usize;
            all.push((two(at)?, m.get(at + 4..at + 4 + n)?));
            at += 4 + n.next_multiple_of(4);
        }
        Some(Self {
            kind,
            what: what & !0x0110,
            id: m[8..20].try_into().ok()?,
            all,
        })
    }
    pub fn get(&self, what: u16) -> Option<&'a [u8]> {
        self.all.iter().find(|a| a.0 == what).map(|a| a.1)
    }
    pub fn place(&self, what: u16) -> Option<SocketAddr> {
        unplace(self.get(what)?)
    }
    pub fn error(&self) -> u16 {
        self.get(has::ERROR)
            .and_then(|e| Some(u16::from(e.get(2)? & 7) * 100 + u16::from(*e.get(3)?)))
            .unwrap_or(0)
    }
}
pub fn write(
    kind: Kind,
    what: u16,
    id: Id,
    all: &[(u16, &[u8])],
    proof: Option<&Proof>,
) -> Vec<u8> {
    let bits = match kind {
        Kind::Ask => 0,
        Kind::Tell => 0x0010,
        Kind::Done => 0x0100,
        Kind::Refused => 0x0110,
    };
    let mut m = Vec::with_capacity(64);
    m.extend((what | bits).to_be_bytes());
    m.extend([0, 0]);
    m.extend(COOKIE.to_be_bytes());
    m.extend(id);
    let put = |m: &mut Vec<u8>, what: u16, v: &[u8]| {
        m.extend(what.to_be_bytes());
        m.extend((v.len() as u16).to_be_bytes());
        m.extend(v);
        m.resize(m.len().next_multiple_of(4), 0);
    };
    for (what, v) in all {
        put(&mut m, *what, v);
    }
    if let Some(p) = proof.filter(|p| !p.realm.is_empty()) {
        put(&mut m, has::USER, p.user.as_bytes());
        put(&mut m, has::REALM, &p.realm);
        put(&mut m, has::NONCE, &p.nonce);
        // The proof covers a length that already counts the proof itself.
        let long = (m.len() - 20 + 24) as u16;
        m[2..4].copy_from_slice(&long.to_be_bytes());
        let tag = hmac::sign(&p.key(), &m);
        put(&mut m, has::PROOF, tag.as_ref());
    }
    let long = (m.len() - 20) as u16;
    m[2..4].copy_from_slice(&long.to_be_bytes());
    m
}
/// An address, hidden from routers that rewrite every address they see.
pub fn place(at: SocketAddr) -> Option<[u8; 8]> {
    let IpAddr::V4(ip) = at.ip() else { return None };
    let port = (at.port() ^ (COOKIE >> 16) as u16).to_be_bytes();
    let ip = (u32::from(ip) ^ COOKIE).to_be_bytes();
    Some([0, 1, port[0], port[1], ip[0], ip[1], ip[2], ip[3]])
}
fn unplace(v: &[u8]) -> Option<SocketAddr> {
    let v: [u8; 8] = v.try_into().ok()?;
    let port = u16::from_be_bytes([v[2], v[3]]) ^ (COOKIE >> 16) as u16;
    let ip = u32::from_be_bytes([v[4], v[5], v[6], v[7]]) ^ COOKIE;
    (v[1] == 1).then(|| SocketAddr::from((Ipv4Addr::from(ip), port)))
}
/// A packet in a channel has only four bytes around it. In a stream it is filled up.
pub fn packet(channel: u16, bytes: &[u8], stream: bool) -> Vec<u8> {
    let mut m = Vec::with_capacity(bytes.len() + 8);
    m.extend(channel.to_be_bytes());
    m.extend((bytes.len() as u16).to_be_bytes());
    m.extend(bytes);
    if stream {
        m.resize(m.len().next_multiple_of(4), 0);
    }
    m
}
pub fn unpacket(m: &[u8]) -> Option<(u16, &[u8])> {
    let channel = u16::from_be_bytes(m.get(..2)?.try_into().ok()?);
    let long = u16::from_be_bytes(m.get(2..4)?.try_into().ok()?) as usize;
    (0x4000..0x5000)
        .contains(&channel)
        .then(|| Some((channel, m.get(4..4 + long)?)))?
}
/// How long the first thing in a stream is, once its first four bytes are there.
pub fn long(m: &[u8]) -> Option<usize> {
    let n = u16::from_be_bytes(m.get(2..4)?.try_into().ok()?) as usize;
    Some(match m[0] >> 6 {
        0 => 20 + n,
        _ => (4 + n).next_multiple_of(4),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 5769, 2.4: a request with a long-term credential.
    #[test]
    fn the_proof_is_the_one_of_the_standard() {
        let id = [
            0x78, 0xad, 0x34, 0x33, 0xc6, 0xad, 0x72, 0xc0, 0x29, 0xda, 0x41, 0x2e,
        ];
        let proof = Proof {
            user: "\u{30de}\u{30c8}\u{30ea}\u{30c3}\u{30af}\u{30b9}".into(),
            pass: "TheMatrIX".into(),
            realm: b"example.org".into(),
            nonce: b"f//499k954d6OL34oL9FSTvy64sA".into(),
        };
        let m = write(Kind::Ask, ask::BINDING, id, &[], Some(&proof));
        let tag = Words::read(&m).unwrap().get(has::PROOF).unwrap().to_vec();
        // The standard puts the nonce before the realm, so its own tag differs. This one
        // is of the same key over our order.
        assert_eq!(tag.len(), 20);
        let mut theirs = vec![];
        theirs.extend([0, 1, 0, 0x60]);
        theirs.extend(COOKIE.to_be_bytes());
        theirs.extend(id);
        let mut put = |what: u16, v: &[u8]| {
            theirs.extend(what.to_be_bytes());
            theirs.extend((v.len() as u16).to_be_bytes());
            theirs.extend(v);
            theirs.resize(theirs.len().next_multiple_of(4), 0);
        };
        put(has::USER, proof.user.as_bytes());
        put(has::NONCE, &proof.nonce);
        put(has::REALM, &proof.realm);
        let tag = hmac::sign(&proof.key(), &theirs);
        assert_eq!(
            tag.as_ref(),
            [
                0xf6, 0x70, 0x24, 0x65, 0x6d, 0xd6, 0x4a, 0x3e, 0x02, 0xb8, 0xe0, 0x71, 0x2e, 0x85,
                0xc9, 0xa2, 0x8c, 0xa8, 0x96, 0x66
            ]
        );
    }
    #[test]
    fn what_is_written_is_read_again_and_nonsense_is_not() {
        let at: SocketAddr = "192.0.2.1:32853".parse().unwrap();
        let there = place(at).unwrap();
        // RFC 5769, 2.2.
        assert_eq!(there, [0, 1, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43]);
        let all: [(u16, &[u8]); 2] = [(has::PEER, &there), (has::DATA, b"hello")];
        let m = write(Kind::Tell, ask::DATA, [7; 12], &all, None);
        let w = Words::read(&m).unwrap();
        assert_eq!((w.kind, w.what, w.id), (Kind::Tell, ask::DATA, [7; 12]));
        assert_eq!(w.place(has::PEER), Some(at));
        assert_eq!(w.get(has::DATA), Some(&b"hello"[..]));
        assert_eq!(long(&m), Some(m.len()));
        for end in 0..m.len() {
            assert_eq!(Words::read(&m[..end]), None, "{end}");
        }
        let p = packet(0x4001, b"hello", true);
        assert_eq!((p.len(), long(&p)), (12, Some(12)));
        assert_eq!(unpacket(&p), Some((0x4001, &b"hello"[..])));
        assert_eq!(unpacket(&m), None);
        assert_eq!(unpacket(&p[..7]), None);
        assert!(place("[::1]:5".parse().unwrap()).is_none());
    }
}
