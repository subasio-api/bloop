//! The Nearby join code (C11, item 54): what one device shows as a QR code so another can join
//! the Wi-Fi network it made and reach it there (`docs/connectivity.md`, "No-network and
//! same-room mode").
//!
//! It holds the network's name and password, this device's one-time Nearby endpoint (its id and
//! its addresses on this network only), and a QR pairing code ([`ShowQr`]: the identity key and
//! a one-time secret). It is shown, never sent: anyone who reads it can join the network and
//! pair. No public IP address is ever put in it, and no relay.
//!
//! Text form: `BLOOPN1` and base32 (QR alphanumeric mode) of
//! `name length, name, password length, password, endpoint id (32), address count, addresses
//! (IPv4 4 + port 2 each), QR pairing bytes (64)`.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};

use data_encoding::BASE32_NOPAD;
use iroh::{EndpointAddr, EndpointId, TransportAddr};
use zeroize::Zeroizing;

use crate::local::on_this_network;
use crate::pairing::{QR_BYTES, ScannedQr, ShowQr};

const PREFIX: &str = "BLOOPN1";
/// Most addresses a code carries; the host's addresses on the Nearby network come first.
pub const MAX_NEARBY_ADDRS: usize = 6;
/// Wi-Fi limits: a network name is 1 to 32 bytes, a WPA2 passphrase 8 to 63 printable characters.
const MAX_SSID: usize = 32;
const PASSWORD: std::ops::RangeInclusive<usize> = 8..=63;

/// A join code that can't be made or read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadNearbyCode {
    /// The network name or password is outside what Wi-Fi allows.
    Network,
    /// The endpoint has no address on this network to put in the code.
    NoAddress,
    /// The text is not a Nearby join code.
    Unreadable,
}

impl std::fmt::Display for BadNearbyCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Network => "the network name or password can't be used",
            Self::NoAddress => "no address on the Nearby network yet",
            Self::Unreadable => "not a bloop Nearby code",
        })
    }
}

impl std::error::Error for BadNearbyCode {}

/// The code's text: what goes in the QR code.
pub(crate) fn encode(ssid: &str, password: &str, addr: &EndpointAddr, qr: &ShowQr) -> Result<String, BadNearbyCode> {
    check_network(ssid, password)?;
    let addrs = link_addrs(addr);
    if addrs.is_empty() {
        return Err(BadNearbyCode::NoAddress);
    }
    let mut bytes = Zeroizing::new(Vec::with_capacity(256));
    for field in [ssid, password] {
        bytes.push(field.len() as u8);
        bytes.extend_from_slice(field.as_bytes());
    }
    bytes.extend_from_slice(addr.id.as_bytes());
    bytes.push(addrs.len() as u8);
    for a in &addrs {
        bytes.extend_from_slice(&a.ip().octets());
        bytes.extend_from_slice(&a.port().to_be_bytes());
    }
    bytes.extend_from_slice(qr.bytes());
    Ok(format!("{PREFIX}{}", BASE32_NOPAD.encode(&bytes)))
}

/// A code read back: the network, the host's endpoint, and the pairing half for the scanner.
pub(crate) struct Read {
    pub ssid: String,
    pub password: String,
    pub addr: EndpointAddr,
    pub qr: ScannedQr,
}

pub(crate) fn decode(text: &str) -> Result<Read, BadNearbyCode> {
    let body = text.trim().strip_prefix(PREFIX).ok_or(BadNearbyCode::Unreadable)?;
    let bytes = Zeroizing::new(BASE32_NOPAD.decode(body.as_bytes()).map_err(|_| BadNearbyCode::Unreadable)?);
    let mut rest: &[u8] = &bytes;
    let ssid = field(&mut rest)?;
    let password = field(&mut rest)?;
    check_network(&ssid, &password)?;
    let id: [u8; 32] = take(&mut rest, 32)?.try_into().map_err(|_| BadNearbyCode::Unreadable)?;
    let id = EndpointId::from_bytes(&id).map_err(|_| BadNearbyCode::Unreadable)?;
    let count = usize::from(take(&mut rest, 1)?[0]);
    if count == 0 || count > MAX_NEARBY_ADDRS {
        return Err(BadNearbyCode::Unreadable);
    }
    let mut addrs = Vec::with_capacity(count);
    for _ in 0..count {
        let a = take(&mut rest, 6)?;
        let ip = Ipv4Addr::new(a[0], a[1], a[2], a[3]);
        if !on_this_network(IpAddr::V4(ip)) {
            return Err(BadNearbyCode::Unreadable);
        }
        addrs.push(TransportAddr::Ip(SocketAddr::V4(SocketAddrV4::new(ip, u16::from_be_bytes([a[4], a[5]])))));
    }
    if rest.len() != QR_BYTES {
        return Err(BadNearbyCode::Unreadable);
    }
    let qr = ScannedQr::from_bytes(rest).map_err(|_| BadNearbyCode::Unreadable)?;
    Ok(Read { ssid, password, addr: EndpointAddr::from_parts(id, addrs), qr })
}

/// The endpoint's IPv4 addresses on this network (private, link-local or loopback), up to
/// [`MAX_NEARBY_ADDRS`]: never a public address, never a relay.
fn link_addrs(addr: &EndpointAddr) -> Vec<SocketAddrV4> {
    let mut out: Vec<SocketAddrV4> = addr
        .ip_addrs()
        .filter_map(|a| match a {
            SocketAddr::V4(v4) if on_this_network(IpAddr::V4(*v4.ip())) => Some(*v4),
            _ => None,
        })
        .collect();
    out.dedup();
    out.truncate(MAX_NEARBY_ADDRS);
    out
}

fn check_network(ssid: &str, password: &str) -> Result<(), BadNearbyCode> {
    let printable = password.bytes().all(|b| (0x20..0x7f).contains(&b));
    if ssid.is_empty() || ssid.len() > MAX_SSID || !PASSWORD.contains(&password.len()) || !printable {
        return Err(BadNearbyCode::Network);
    }
    Ok(())
}

fn take<'a>(rest: &mut &'a [u8], n: usize) -> Result<&'a [u8], BadNearbyCode> {
    let (head, tail) = rest.split_at_checked(n).ok_or(BadNearbyCode::Unreadable)?;
    *rest = tail;
    Ok(head)
}

fn field(rest: &mut &[u8]) -> Result<String, BadNearbyCode> {
    let len = usize::from(take(rest, 1)?[0]);
    String::from_utf8(take(rest, len)?.to_vec()).map_err(|_| BadNearbyCode::Unreadable)
}

#[cfg(test)]
#[path = "nearby_code_tests.rs"]
mod tests;
