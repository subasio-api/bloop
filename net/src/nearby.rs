//! Reaching a device over the Nearby link (C11, item 54): the host shows a join code
//! ([`NearbyHost`]), the other device reads it ([`NearbyJoin`]), joins the host's Wi-Fi network
//! (the app's job) and dials the host's one-time Nearby endpoint at the addresses in the code,
//! with no relay, DHT, Nostr or internet involved.
//!
//! On that connection (ALPN [`NEARBY_ALPN`]) the two first pair with the code's QR half, so each
//! learns the other's identity key and they share a pair secret, then prove who they are with
//! that secret, bound to this connection's TLS session ([`authenticate`]). The connection, a
//! [`NearbyLink`], then carries offer tickets (one per one-way stream); the files themselves are
//! fetched as everywhere else ([`crate::fetch`]), from the sender's Nearby endpoint.

use iroh::endpoint::{Connection, VarInt};
use iroh::{Endpoint, EndpointAddr, PublicKey};

use crate::auth::{AuthError, Role, authenticate};
use crate::identity::IdentityKey;
use crate::nearby_code::{self, BadNearbyCode};
use crate::pairing::{Exchange, PairError, Paired, ScannedQr, ShowQr};
use crate::safety::SafetyNumber;
use crate::ticket::Ticket;

/// The protocol a Nearby endpoint speaks besides offers ([`crate::ALPN`]): pairing over the link.
pub const NEARBY_ALPN: &[u8] = b"bloop/nearby/1";
/// Longest pairing message read (a real one is 124 bytes).
const MAX_PAIR_MESSAGE: usize = 512;
/// Longest ticket read from the link.
const MAX_TICKET: usize = 8 * 1024;
/// QUIC close code: the device that dialed in could not pair with the code.
const NOT_PAIRED: u32 = 0x4e50;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NearbyError {
    Code(BadNearbyCode),
    /// The other side does not hold this code's secret, or is not the device that showed it.
    Pair(PairError),
    /// Pairing worked but the proof on this connection did not.
    Auth(AuthError),
    /// The connection failed or closed, or a message was too long.
    Connection,
    /// What came over the link is not a ticket for the linked device's endpoint.
    BadOffer,
}

impl std::fmt::Display for NearbyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Code(e) => write!(f, "{e}"),
            Self::Pair(e) => write!(f, "pairing over the Nearby link failed: {e:?}"),
            Self::Auth(e) => write!(f, "the Nearby device could not prove who it is: {e:?}"),
            Self::Connection => f.write_str("the Nearby link closed"),
            Self::BadOffer => f.write_str("the Nearby device sent something that is not an offer"),
        }
    }
}

impl std::error::Error for NearbyError {}

/// The device that made the network and shows the code.
pub struct NearbyHost {
    qr: ShowQr,
    code: String,
}

impl NearbyHost {
    /// A code for network `ssid` / `password` and this device's Nearby endpoint at `addr`
    /// (only its addresses on this network go in). New each time: its secret works once.
    pub fn new(identity: &IdentityKey, ssid: &str, password: &str, addr: &EndpointAddr) -> Result<Self, NearbyError> {
        let qr = ShowQr::new(identity).map_err(NearbyError::Pair)?;
        let code = nearby_code::encode(ssid, password, addr, &qr).map_err(NearbyError::Code)?;
        Ok(Self { qr, code })
    }

    /// The text for the QR code. It holds secrets: show it, never send it.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Pairs with the device that dialed in on `conn` (ALPN [`NEARBY_ALPN`]). On failure the
    /// connection is closed; the code stays good for the right device.
    pub async fn accept(&self, conn: Connection, identity: &IdentityKey) -> Result<NearbyLink, NearbyError> {
        let exchange = self.qr.exchange(identity).map_err(NearbyError::Pair)?;
        link(conn, exchange, Role::Acceptor, identity).await
    }
}

/// A code read from the host's screen.
pub struct NearbyJoin {
    ssid: String,
    password: String,
    addr: EndpointAddr,
    qr: ScannedQr,
}

impl NearbyJoin {
    pub fn parse(code: &str) -> Result<Self, NearbyError> {
        let read = nearby_code::decode(code).map_err(NearbyError::Code)?;
        Ok(Self { ssid: read.ssid, password: read.password, addr: read.addr, qr: read.qr })
    }

    /// The network to join first.
    pub fn ssid(&self) -> &str {
        &self.ssid
    }

    pub fn password(&self) -> &str {
        &self.password
    }

    /// The host's Nearby endpoint: its id and its addresses on the Nearby network, nothing else.
    pub fn addr(&self) -> &EndpointAddr {
        &self.addr
    }

    /// Dials the host from `endpoint` (once on its network) and pairs. Fails unless the device
    /// that answers is the one that showed the code.
    pub async fn connect(&self, endpoint: &Endpoint, identity: &IdentityKey) -> Result<NearbyLink, NearbyError> {
        let conn = endpoint.connect(self.addr.clone(), NEARBY_ALPN).await.map_err(|_| NearbyError::Connection)?;
        let exchange = self.qr.exchange(identity).map_err(NearbyError::Pair)?;
        link(conn, exchange, Role::Dialer, identity).await
    }
}

/// A paired, proven connection to the other device over the Nearby link.
pub struct NearbyLink {
    conn: Connection,
    paired: Paired,
    safety: SafetyNumber,
}

impl NearbyLink {
    /// The other device's identity key.
    pub fn peer(&self) -> PublicKey {
        self.paired.peer
    }

    /// The pair secret both devices now share (to save them as contacts).
    pub fn pair_secret(&self) -> &[u8; 32] {
        &self.paired.pair_secret
    }

    /// The 6-digit number both screens show.
    pub fn safety_number(&self) -> &SafetyNumber {
        &self.safety
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// Hands the other device an offer made on this device's Nearby endpoint.
    pub async fn send_offer(&self, ticket: &Ticket) -> Result<(), NearbyError> {
        let mut send = self.conn.open_uni().await.map_err(|_| NearbyError::Connection)?;
        send.write_all(ticket.encode().as_bytes()).await.map_err(|_| NearbyError::Connection)?;
        send.finish().map_err(|_| NearbyError::Connection)
    }

    /// The next offer from the other device. Only a ticket for the endpoint at the other end of
    /// this link is taken, so the link can't send this device to fetch from anywhere else.
    pub async fn next_offer(&self) -> Result<Ticket, NearbyError> {
        let mut recv = self.conn.accept_uni().await.map_err(|_| NearbyError::Connection)?;
        let text = recv.read_to_end(MAX_TICKET).await.map_err(|_| NearbyError::Connection)?;
        let ticket = std::str::from_utf8(&text).ok().and_then(|t| Ticket::decode(t).ok()).ok_or(NearbyError::BadOffer)?;
        if ticket.addr.id != self.conn.remote_id() {
            return Err(NearbyError::BadOffer);
        }
        Ok(ticket)
    }

    /// Ends the link.
    pub fn close(&self) {
        self.conn.close(VarInt::from_u32(0), b"done");
    }
}

/// Pairs over `conn`, then proves both identities bound to it; closes it on any failure.
async fn link(conn: Connection, exchange: Exchange, role: Role, identity: &IdentityKey) -> Result<NearbyLink, NearbyError> {
    let paired = match pair(&conn, exchange, role).await {
        Ok(paired) => paired,
        Err(e) => {
            conn.close(VarInt::from_u32(NOT_PAIRED), b"not paired");
            return Err(e);
        }
    };
    authenticate(&conn, role, identity, &paired.pair_secret, &paired.peer).await.map_err(NearbyError::Auth)?;
    let safety = SafetyNumber::new(&identity.public(), &paired.peer);
    Ok(NearbyLink { conn, paired, safety })
}

/// One stream, opened by the dialer: each side sends its sealed identity, then reads the other's.
async fn pair(conn: &Connection, exchange: Exchange, role: Role) -> Result<Paired, NearbyError> {
    let (mut send, mut recv) = match role {
        Role::Dialer => conn.open_bi().await,
        Role::Acceptor => conn.accept_bi().await,
    }
    .map_err(|_| NearbyError::Connection)?;
    let message = exchange.message();
    send.write_all(&(message.len() as u16).to_be_bytes()).await.map_err(|_| NearbyError::Connection)?;
    send.write_all(message).await.map_err(|_| NearbyError::Connection)?;
    send.finish().map_err(|_| NearbyError::Connection)?;
    let mut len = [0u8; 2];
    recv.read_exact(&mut len).await.map_err(|_| NearbyError::Connection)?;
    let len = usize::from(u16::from_be_bytes(len));
    if len > MAX_PAIR_MESSAGE {
        return Err(NearbyError::Connection);
    }
    let mut theirs = vec![0u8; len];
    recv.read_exact(&mut theirs).await.map_err(|_| NearbyError::Connection)?;
    exchange.finish(&theirs).map_err(NearbyError::Pair)
}
