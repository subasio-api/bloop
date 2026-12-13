//! What a receiver needs to fetch an offered transfer: where the sender's endpoint is, a
//! one-time token that names the offer, how many connections to make, and what it holds.
//!
//! A ticket goes from the sender to the receiver only inside an end-to-end encrypted channel
//! the two already share (the room's), never anywhere public: it holds the sender's addresses,
//! and the token is all it takes to fetch the files. The connection itself is checked against
//! the sender's endpoint key in the ticket, so only that endpoint can answer it.

use std::fmt;
use std::net::IpAddr;

use data_encoding::{BASE64URL_NOPAD, HEXLOWER};
use iroh::EndpointAddr;
use serde_json::{Value, json};

use crate::listing::Totals;
use crate::relay_trust::RelayPin;
use crate::transfer::MAX_LANES;

/// Bytes in an offer's token.
pub const TOKEN_LEN: usize = 32;

/// Names one offer; random, used once.
pub type Token = [u8; TOKEN_LEN];

const PREFIX: &str = "bloop-offer1.";
/// The longest encoded ticket read; a real one is a few hundred bytes.
const MAX_ENCODED: usize = 8 * 1024;

/// An offer, as the receiver gets it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    /// The sender's endpoint.
    pub addr: EndpointAddr,
    /// Names the offer.
    pub token: Token,
    /// Connections to make, 1 to [`MAX_LANES`].
    pub lanes: u8,
    /// What the sender says it holds: shown when asking, and the receiver refuses a manifest
    /// that lists more ([`crate::IncomingFiles::within`]).
    pub totals: Totals,
    /// Certificate pins of the home relays `addr` names, by their IP address (item 26): the
    /// receiver trusts such a relay by its pin alone (`crate::relay_trust`). It comes inside the
    /// same encrypted channel as the rest of the ticket.
    pub pins: Vec<(IpAddr, RelayPin)>,
}

/// The most pins a ticket may hold.
pub const MAX_PINS: usize = 4;

/// A ticket that doesn't read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadTicket;

impl fmt::Display for BadTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a bloop offer")
    }
}

impl std::error::Error for BadTicket {}

impl Ticket {
    /// The ticket as one string, opaque to whoever carries it.
    pub fn encode(&self) -> String {
        let mut body = json!({
            "addr": self.addr,
            "token": BASE64URL_NOPAD.encode(&self.token),
            "lanes": self.lanes,
            "files": self.totals.files,
            "folders": self.totals.folders,
            "bytes": self.totals.bytes,
        });
        if !self.pins.is_empty() {
            let pins: Vec<Value> = self.pins.iter().map(|(ip, pin)| json!([ip.to_string(), HEXLOWER.encode(pin)])).collect();
            body["pins"] = Value::Array(pins);
        }
        format!("{PREFIX}{}", BASE64URL_NOPAD.encode(body.to_string().as_bytes()))
    }

    /// Reads a ticket made by [`Ticket::encode`].
    pub fn decode(text: &str) -> Result<Self, BadTicket> {
        if text.len() > MAX_ENCODED {
            return Err(BadTicket);
        }
        let body = text.strip_prefix(PREFIX).ok_or(BadTicket)?;
        let body = BASE64URL_NOPAD.decode(body.as_bytes()).map_err(|_| BadTicket)?;
        let body: Value = serde_json::from_slice(&body).map_err(|_| BadTicket)?;
        let addr: EndpointAddr = serde_json::from_value(body.get("addr").ok_or(BadTicket)?.clone()).map_err(|_| BadTicket)?;
        let token = body.get("token").and_then(Value::as_str).ok_or(BadTicket)?;
        let token: Token = BASE64URL_NOPAD.decode(token.as_bytes()).ok().and_then(|t| t.try_into().ok()).ok_or(BadTicket)?;
        let lanes = number(&body, "lanes")?;
        if !(1..=MAX_LANES as u64).contains(&lanes) {
            return Err(BadTicket);
        }
        let totals = Totals { files: number(&body, "files")?, folders: number(&body, "folders")?, bytes: number(&body, "bytes")? };
        let pins = match body.get("pins") {
            None => Vec::new(),
            Some(pins) => read_pins(pins).ok_or(BadTicket)?,
        };
        Ok(Self { addr, token, lanes: lanes as u8, totals, pins })
    }
}

/// `[[ip, pin hex], ...]`, at most [`MAX_PINS`].
fn read_pins(pins: &Value) -> Option<Vec<(IpAddr, RelayPin)>> {
    let pins = pins.as_array().filter(|pins| pins.len() <= MAX_PINS)?;
    pins.iter()
        .map(|pair| {
            let [ip, pin] = pair.as_array()?.as_slice() else { return None };
            let ip: IpAddr = ip.as_str()?.parse().ok()?;
            let pin: RelayPin = HEXLOWER.decode(pin.as_str()?.as_bytes()).ok()?.try_into().ok()?;
            Some((ip, pin))
        })
        .collect()
}

fn number(body: &Value, name: &str) -> Result<u64, BadTicket> {
    body.get(name).and_then(Value::as_u64).ok_or(BadTicket)
}

/// Length of the request a receiver sends on each connection, alone on a one-way stream:
/// version (1), token, lane number (1), number of lanes (1).
pub(crate) const REQUEST_LEN: usize = 1 + TOKEN_LEN + 2;
const REQUEST_VERSION: u8 = 1;

/// One connection's request for an offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Request {
    pub(crate) token: Token,
    pub(crate) lane: usize,
    pub(crate) lanes: usize,
}

impl Request {
    pub(crate) fn to_bytes(self) -> [u8; REQUEST_LEN] {
        let mut out = [0u8; REQUEST_LEN];
        out[0] = REQUEST_VERSION;
        out[1..=TOKEN_LEN].copy_from_slice(&self.token);
        out[REQUEST_LEN - 2] = self.lane as u8;
        out[REQUEST_LEN - 1] = self.lanes as u8;
        out
    }

    /// A request that reads and names a lane that exists; `None` otherwise.
    pub(crate) fn from_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != REQUEST_LEN || bytes[0] != REQUEST_VERSION {
            return None;
        }
        let token = bytes[1..=TOKEN_LEN].try_into().ok()?;
        let (lane, lanes) = (usize::from(bytes[REQUEST_LEN - 2]), usize::from(bytes[REQUEST_LEN - 1]));
        (lane < lanes && lanes <= MAX_LANES).then_some(Self { token, lane, lanes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::SecretKey;

    fn ticket() -> Ticket {
        let addr = EndpointAddr::new(SecretKey::from_bytes(&[5; 32]).public()).with_ip_addr("127.0.0.1:4433".parse().unwrap());
        Ticket { addr, token: [9; TOKEN_LEN], lanes: 4, totals: Totals { files: 3, folders: 1, bytes: 1 << 40 }, pins: Vec::new() }
    }

    #[test]
    fn home_relay_pins_read_back_and_bad_ones_are_refused() {
        let pins = vec![("203.0.113.9".parse().unwrap(), [7; 32]), ("192.168.1.4".parse().unwrap(), [8; 32])];
        let ticket = Ticket { pins, ..ticket() };
        assert_eq!(Ticket::decode(&ticket.encode()), Ok(ticket.clone()));
        let too_many = Ticket { pins: vec![("10.0.0.1".parse().unwrap(), [1; 32]); MAX_PINS + 1], ..ticket.clone() };
        assert_eq!(Ticket::decode(&too_many.encode()), Err(BadTicket));
        let tamper = |pins: Value| {
            let mut body: Value = serde_json::from_slice(&BASE64URL_NOPAD.decode(ticket.encode()[PREFIX.len()..].as_bytes()).unwrap()).unwrap();
            body["pins"] = pins;
            format!("{PREFIX}{}", BASE64URL_NOPAD.encode(body.to_string().as_bytes()))
        };
        for bad in [json!("x"), json!([["not an ip", "00"]]), json!([["10.0.0.1", "abcd"]]), json!([["10.0.0.1"]])] {
            assert_eq!(Ticket::decode(&tamper(bad.clone())), Err(BadTicket), "{bad}");
        }
    }

    #[test]
    fn a_ticket_reads_back_and_damage_is_refused() {
        let ticket = ticket();
        let text = ticket.encode();
        assert!(text.starts_with(PREFIX));
        assert!(!text.contains("127.0.0.1"), "addresses are not readable at a glance: {text}");
        assert_eq!(Ticket::decode(&text), Ok(ticket.clone()));
        for bad in [String::new(), "bloop-offer1.".into(), text[PREFIX.len()..].to_owned(), format!("{text}!"), "x".repeat(MAX_ENCODED + 1)] {
            assert_eq!(Ticket::decode(&bad), Err(BadTicket), "{bad:.40}");
        }
        for lanes in [0, MAX_LANES as u8 + 1] {
            assert_eq!(Ticket::decode(&Ticket { lanes, ..ticket.clone() }.encode()), Err(BadTicket));
        }
    }

    #[test]
    fn a_request_reads_back_and_damage_is_refused() {
        let request = Request { token: [3; TOKEN_LEN], lane: 2, lanes: 4 };
        let bytes = request.to_bytes();
        assert_eq!(Request::from_bytes(&bytes), Some(request));
        let mut wrong = bytes;
        wrong[0] = 2;
        assert_eq!(Request::from_bytes(&wrong), None, "another version");
        assert_eq!(Request::from_bytes(&bytes[..REQUEST_LEN - 1]), None, "short");
        let lane_past_end = Request { lane: 4, ..request }.to_bytes();
        assert_eq!(Request::from_bytes(&lane_past_end), None);
        let too_many = Request { lane: 0, lanes: MAX_LANES + 1, ..request }.to_bytes();
        assert_eq!(Request::from_bytes(&too_many), None);
    }
}
