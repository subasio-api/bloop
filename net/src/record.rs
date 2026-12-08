//! What a rendezvous record says: how to reach this device right now.
//!
//! The plain record is always padded to [`PLAIN_LEN`] bytes before it is sealed, so every sealed
//! record has the same size. Whether it holds direct addresses (Trusted contacts only, C4 item 28)
//! or just an onion address cannot be told from its length.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use iroh::{PublicKey, RelayUrl};

/// Bytes of every padded plain record: 2 for the body length, then the body, then zeros.
pub(crate) const PLAIN_LEN: usize = 860;
const FORMAT: u8 = 1;
const V4: u8 = 4;
const V6: u8 = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// When it was made, in seconds since 1970: a newer record replaces an older one.
    pub published: u64,
    /// The iroh endpoint id the device answers on now (it changes daily).
    pub endpoint: PublicKey,
    /// Relays it can be reached through, best first.
    pub relays: Vec<RelayUrl>,
    /// Its own IP addresses and ports, only ever for Trusted contacts.
    pub direct: Vec<SocketAddr>,
    /// Its onion service address, for Tor.
    pub onion: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordError {
    /// The record does not fit the fixed size: publish fewer relays or addresses.
    TooLarge,
    /// The bytes are not a record of a format this version reads, or not sealed for this slot.
    BadRecord,
    /// The system's random number source failed.
    Random,
}

impl Record {
    /// The padded plain bytes, always [`PLAIN_LEN`] long.
    pub(crate) fn encode(&self) -> Result<Vec<u8>, RecordError> {
        let mut body = vec![FORMAT];
        body.extend_from_slice(&self.published.to_be_bytes());
        body.extend_from_slice(self.endpoint.as_bytes());
        let relays: Vec<&str> = self.relays.iter().map(|r| r.as_str()).collect();
        put_list(&mut body, &relays, |out, relay| put_text(out, relay))?;
        put_list(&mut body, &self.direct, |out, addr| {
            match addr.ip() {
                IpAddr::V4(ip) => {
                    out.push(V4);
                    out.extend_from_slice(&ip.octets());
                }
                IpAddr::V6(ip) => {
                    out.push(V6);
                    out.extend_from_slice(&ip.octets());
                }
            }
            out.extend_from_slice(&addr.port().to_be_bytes());
            Ok(())
        })?;
        put_text(&mut body, self.onion.as_deref().unwrap_or(""))?;
        if body.len() > PLAIN_LEN - 2 {
            return Err(RecordError::TooLarge);
        }
        let mut plain = Vec::with_capacity(PLAIN_LEN);
        plain.extend_from_slice(&(body.len() as u16).to_be_bytes());
        plain.extend_from_slice(&body);
        plain.resize(PLAIN_LEN, 0);
        Ok(plain)
    }

    pub(crate) fn decode(plain: &[u8]) -> Result<Self, RecordError> {
        if plain.len() != PLAIN_LEN {
            return Err(RecordError::BadRecord);
        }
        let len = usize::from(u16::from_be_bytes([plain[0], plain[1]]));
        let (body, padding) = plain[2..].split_at_checked(len).ok_or(RecordError::BadRecord)?;
        if padding.iter().any(|&b| b != 0) {
            return Err(RecordError::BadRecord);
        }
        let mut r = Reader(body);
        if r.byte()? != FORMAT {
            return Err(RecordError::BadRecord);
        }
        let published = u64::from_be_bytes(r.array()?);
        let endpoint = PublicKey::from_bytes(&r.array()?).map_err(|_| RecordError::BadRecord)?;
        let mut relays = Vec::new();
        for _ in 0..r.byte()? {
            relays.push(r.text()?.parse().map_err(|_| RecordError::BadRecord)?);
        }
        let mut direct = Vec::new();
        for _ in 0..r.byte()? {
            let ip = match r.byte()? {
                V4 => IpAddr::V4(Ipv4Addr::from(r.array::<4>()?)),
                V6 => IpAddr::V6(Ipv6Addr::from(r.array::<16>()?)),
                _ => return Err(RecordError::BadRecord),
            };
            direct.push(SocketAddr::new(ip, u16::from_be_bytes(r.array()?)));
        }
        let onion = Some(r.text()?).filter(|o| !o.is_empty());
        if !r.0.is_empty() {
            return Err(RecordError::BadRecord);
        }
        Ok(Self { published, endpoint, relays, direct, onion })
    }
}

fn put_list<T>(
    out: &mut Vec<u8>,
    items: &[T],
    put: impl Fn(&mut Vec<u8>, &T) -> Result<(), RecordError>,
) -> Result<(), RecordError> {
    out.push(u8::try_from(items.len()).map_err(|_| RecordError::TooLarge)?);
    items.iter().try_for_each(|item| put(out, item))
}

fn put_text(out: &mut Vec<u8>, text: &str) -> Result<(), RecordError> {
    out.push(u8::try_from(text.len()).map_err(|_| RecordError::TooLarge)?);
    out.extend_from_slice(text.as_bytes());
    Ok(())
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], RecordError> {
        let (head, rest) = self.0.split_at_checked(n).ok_or(RecordError::BadRecord)?;
        self.0 = rest;
        Ok(head)
    }
    fn byte(&mut self) -> Result<u8, RecordError> {
        Ok(self.take(1)?[0])
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], RecordError> {
        Ok(self.take(N)?.try_into().expect("took N bytes"))
    }
    fn text(&mut self) -> Result<String, RecordError> {
        let len = usize::from(self.byte()?);
        String::from_utf8(self.take(len)?.to_vec()).map_err(|_| RecordError::BadRecord)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELAY: &str = "https://relay.example/";

    fn sample() -> Record {
        Record {
            published: 7,
            endpoint: iroh::SecretKey::from_bytes(&[3; 32]).public(),
            relays: vec![RELAY.parse().expect("url")],
            direct: vec!["192.0.2.1:9".parse().expect("v4"), "[2001:db8::1]:10".parse().expect("v6")],
            onion: None,
        }
    }

    #[test]
    fn round_trips_at_a_fixed_length() {
        let plain = sample().encode().expect("encode");
        assert_eq!(plain.len(), PLAIN_LEN);
        assert_eq!(Record::decode(&plain), Ok(sample()));
    }

    /// Only the contact can seal a record, but a buggy or hostile contact's bytes still must not
    /// be misread.
    #[test]
    fn refuses_malformed_plain_bytes() {
        let good = sample().encode().expect("encode");
        let body = usize::from(u16::from_be_bytes([good[0], good[1]]));
        let length = |b: &mut Vec<u8>, n: usize| b[0..2].copy_from_slice(&(n as u16).to_be_bytes());
        let first_address = 2 + 1 + 8 + 32 + 1 + 1 + RELAY.len() + 1;
        let edits: [&dyn Fn(&mut Vec<u8>); 7] = [
            &|b| b.truncate(PLAIN_LEN - 1),
            &|b| b[2 + body] = 1,           // something in the padding
            &|b| length(b, PLAIN_LEN),      // a length past the end
            &|b| length(b, body - 1),       // cut short
            &|b| length(b, body + 1),       // a trailing byte
            &|b| b[2] = 2,                  // a format this version doesn't know
            &|b| b[first_address] = 5,      // an address neither IPv4 nor IPv6
        ];
        for (i, edit) in edits.iter().enumerate() {
            let mut bad = good.clone();
            edit(&mut bad);
            assert_eq!(Record::decode(&bad), Err(RecordError::BadRecord), "case {i}");
        }
    }
}
