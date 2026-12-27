//! Pair two devices with a short spoken code such as `4821-violet-lantern-moss`.
//!
//! The number picks a temporary meeting address that anyone could work out, so
//! nothing about it is trusted. The words never leave either device. They feed
//! SPAKE2, and both sides then prove they got the same key *for this exact TLS
//! session*. Someone in the middle holds two different sessions, so relaying
//! messages does not help: each try is one guess in 16.7 million, and a code
//! ends after `TRIES` of them. Identities are exchanged only after that proof.
use crate::routes::{fingerprint, parse_device};
use anyhow::{Context, Result, ensure};
use iroh::{
    Endpoint, EndpointId, SecretKey,
    endpoint::{Connection, RecvStream, SendStream},
};
use n0_future::time::{Duration, timeout};
use serde::{Deserialize, Serialize};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use tokio::io::AsyncReadExt;

pub const PAIR_ALPN: &[u8] = b"bloop/pair/1";
pub const NO_MATCH: &str =
    "Those words did not match. Check them, or ask for a new code on the other device.";
/// Wrong words a code survives.
pub const TRIES: usize = 3;
/// How long a code can be used.
pub const CODE_LIFE: Duration = Duration::from_secs(600);

pub fn words() -> Vec<&'static str> {
    include_str!("words.txt").split_whitespace().collect()
}

#[derive(Clone, PartialEq, Debug)]
pub struct PairCode {
    number: u16,
    pub words: [&'static str; 3],
}
impl PairCode {
    pub fn generate() -> Self {
        let words = words();
        let pick: [u8; 3] = rand::random();
        Self {
            number: 1 + rand::random::<u16>() % 9999,
            words: pick.map(|i| words[i as usize]),
        }
    }
    /// Read a code the way people type it: capitals, spaces and commas are fine.
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.to_lowercase();
        let parts: Vec<_> = text
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|p| !p.is_empty())
            .collect();
        let [number, a, b, c] = parts[..] else {
            anyhow::bail!("A code is a number and three words, such as 4821-violet-lantern-moss.")
        };
        let number = number.parse().unwrap_or(0);
        ensure!(
            (1..=9999).contains(&number),
            "The code starts with a number from 1 to 9999."
        );
        let list = words();
        let known = |w: &str| {
            list.iter()
                .copied()
                .find(|x| *x == w)
                .with_context(|| format!("“{w}” is not one of Bloop’s words. Check the spelling."))
        };
        Ok(Self {
            number,
            words: [known(a)?, known(b)?, known(c)?],
        })
    }
    /// The meeting address. It depends on the number only, never on the words.
    pub fn meeting(&self) -> SecretKey {
        SecretKey::from_bytes(&blake3::derive_key(
            "bloop pair v1 meeting address",
            &self.number.to_be_bytes(),
        ))
    }
    fn password(&self) -> Password {
        Password::new(self.words.join("-"))
    }
}
impl std::fmt::Display for PairCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}-{}", self.number, self.words.join("-"))
    }
}

/// The other device, proven to hold both the code and its own identity key.
#[derive(Clone, Debug)]
pub struct Paired {
    pub id: EndpointId,
    pub name: String,
    /// Device code with its current addresses.
    pub route: String,
    /// It says it is a phone. Older versions never say, and then it is `false`.
    pub phone: bool,
}
#[derive(Serialize, Deserialize)]
struct Card {
    route: String,
    name: String,
    proof: Vec<u8>,
}
/// Follows a phone's card. Versions before 1.0 read the card and ignore it.
const PHONE: u8 = 1;

pub async fn put(s: &mut SendStream, bytes: &[u8]) -> Result<()> {
    s.write_all(&(bytes.len() as u16).to_be_bytes()).await?;
    s.write_all(bytes).await?;
    Ok(())
}
pub async fn take(r: &mut RecvStream) -> Result<Vec<u8>> {
    let n = r.read_u16().await? as usize;
    ensure!(n <= 8192, "Oversized pairing message");
    let mut bytes = vec![0; n];
    r.read_exact(&mut bytes).await?;
    Ok(bytes)
}
pub fn start(code: &PairCode, shows: bool) -> (Spake2<Ed25519Group>, Vec<u8>) {
    let shower = Identity::new(format!("bloop pair v1 shower {}", code.number).as_bytes());
    let joiner = Identity::new(format!("bloop pair v1 joiner {}", code.number).as_bytes());
    if shows {
        Spake2::start_a(&code.password(), &shower, &joiner)
    } else {
        Spake2::start_b(&code.password(), &shower, &joiner)
    }
}
/// A value both ends of this TLS session share, and nobody else.
pub fn session(c: &Connection) -> Result<[u8; 32]> {
    let mut out = [0; 32];
    c.export_keying_material(&mut out, b"EXPORTER-bloop-pair-1", b"")
        .map_err(|_| anyhow::anyhow!("Could not secure the pairing connection"))?;
    Ok(out)
}
pub fn proof(key: &[u8], role: &[u8], session: &[u8; 32]) -> blake3::Hash {
    let key = blake3::derive_key("bloop pair v1 confirm", key);
    blake3::keyed_hash(&key, &[role, session].concat())
}
/// Compared in constant time by `blake3::Hash`.
pub fn check(received: &[u8], expected: blake3::Hash) -> Result<()> {
    let received: [u8; 32] = received.try_into().ok().context(NO_MATCH)?;
    ensure!(blake3::Hash::from(received) == expected, NO_MATCH);
    Ok(())
}
fn signed(role: &[u8], session: &[u8; 32]) -> Vec<u8> {
    [b"bloop pair v1 identity ", role, session].concat()
}

/// What a device tells the other one about itself, once the words matched.
pub struct Me<'a> {
    pub secret: &'a SecretKey,
    pub route: String,
    pub name: &'a str,
    /// This is a phone, so that another phone knows neither can hold a port open.
    pub phone: bool,
}
impl Me<'_> {
    pub fn card(&self, role: &[u8], session: &[u8; 32]) -> Result<Vec<u8>> {
        let mut card = postcard::to_stdvec(&Card {
            route: self.route.clone(),
            name: self.name.to_owned(),
            proof: self.secret.sign(&signed(role, session)).to_bytes().to_vec(),
        })?;
        if self.phone {
            card.push(PHONE);
        }
        Ok(card)
    }
    pub fn read_card(&self, bytes: &[u8], role: &[u8], session: &[u8; 32]) -> Result<Paired> {
        let (card, rest): (Card, _) = postcard::take_from_bytes(bytes)?;
        let addr = parse_device(&card.route)?;
        let signature: [u8; 64] = card.proof.try_into().ok().context("Invalid identity")?;
        addr.id
            .verify(
                &signed(role, session),
                &iroh::Signature::from_bytes(&signature),
            )
            .map_err(|_| anyhow::anyhow!("The other device could not prove its identity."))?;
        ensure!(
            addr.id != self.secret.public(),
            "That is this device. Enter the code on the other one."
        );
        let name: String = card
            .name
            .chars()
            .filter(|c| !c.is_control())
            .take(50)
            .collect();
        Ok(Paired {
            id: addr.id,
            name: if name.trim().is_empty() {
                fingerprint(addr.id)
            } else {
                name
            },
            route: card.route,
            phone: rest.first() == Some(&PHONE),
        })
    }
    /// The side that types the code.
    pub async fn join(&self, c: &Connection, code: &PairCode) -> Result<Paired> {
        let session = session(c)?;
        let (mut s, mut r) = c.open_bi().await?;
        let (spake, message) = start(code, false);
        put(&mut s, &message).await?;
        let theirs = take(&mut r)
            .await
            .context("That code has ended. Ask for a new one.")?;
        let key = spake
            .finish(&theirs)
            .map_err(|_| anyhow::anyhow!(NO_MATCH))?;
        put(&mut s, proof(&key, b"join", &session).as_bytes()).await?;
        // A device that disagrees hangs up here instead of answering.
        let answer = take(&mut r).await.map_err(|_| anyhow::anyhow!(NO_MATCH))?;
        check(&answer, proof(&key, b"show", &session))?;
        put(&mut s, &self.card(b"join", &session)?).await?;
        let paired = self.read_card(&take(&mut r).await?, b"show", &session)?;
        s.finish()?;
        Ok(paired)
    }
    /// The side that shows the code, for one try. `true` in the error means a
    /// guess at the words was used up.
    pub async fn show(
        &self,
        c: &Connection,
        code: &PairCode,
    ) -> std::result::Result<Paired, (bool, anyhow::Error)> {
        let early = |e: anyhow::Error| (false, e);
        let guess = |e: anyhow::Error| (true, e);
        let session = session(c).map_err(early)?;
        let (mut s, mut r) = c.accept_bi().await.map_err(|e| early(e.into()))?;
        let theirs = take(&mut r).await.map_err(early)?;
        let (spake, message) = start(code, true);
        let key = spake
            .finish(&theirs)
            .map_err(|_| guess(anyhow::anyhow!(NO_MATCH)))?;
        // From here on the other side can test one guess, so it always counts.
        async {
            put(&mut s, &message).await?;
            check(&take(&mut r).await?, proof(&key, b"join", &session))?;
            put(&mut s, proof(&key, b"show", &session).as_bytes()).await?;
            let paired = self.read_card(&take(&mut r).await?, b"join", &session)?;
            put(&mut s, &self.card(b"show", &session)?).await?;
            s.finish()?;
            let _ = timeout(Duration::from_secs(5), c.closed()).await;
            Ok(paired)
        }
        .await
        .map_err(guess)
    }
}
/// Answer at a code's meeting address until somebody knew the words. Ends after
/// too many wrong tries or `CODE_LIFE`. `me` is asked anew for each try, because
/// addresses change. Closing `meeting` is the caller's.
pub async fn answer<'a>(
    meeting: &Endpoint,
    code: &PairCode,
    me: impl Fn() -> Me<'a>,
) -> Result<Paired> {
    let work = async {
        let mut tries = 0;
        // One at a time, so nobody can test many guesses in parallel.
        while let Some(incoming) = meeting.accept().await {
            let Ok(Ok(c)) = timeout(Duration::from_secs(10), incoming).await else {
                continue;
            };
            let used = match timeout(Duration::from_secs(15), me().show(&c, code)).await {
                Ok(Ok(paired)) => return Ok(paired),
                Ok(Err((used, _))) => used,
                Err(_) => true,
            };
            c.close(1u32.into(), b"no match");
            tries += usize::from(used);
            ensure!(
                tries < TRIES,
                "The words were wrong three times, so this code has ended. Make a new one."
            );
        }
        anyhow::bail!("Pairing stopped.")
    };
    (timeout(CODE_LIFE, work).await)
        .unwrap_or_else(|_| Err(anyhow::anyhow!("This code has expired. Make a new one.")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_says_so_and_older_versions_still_read_its_card() {
        let (a, b) = (SecretKey::generate(), SecretKey::generate());
        let me = |secret, phone| Me {
            secret,
            route: format!("{}", SecretKey::public(secret)),
            name: "Mine",
            phone,
        };
        let session = [7; 32];
        for phone in [true, false] {
            let bytes = me(&a, phone).card(b"join", &session).unwrap();
            let read = me(&b, true).read_card(&bytes, b"join", &session).unwrap();
            assert_eq!((read.id, read.phone), (a.public(), phone));
            // What 0.6.0 does with it.
            let old: Card = postcard::from_bytes(&bytes).unwrap();
            assert_eq!(old.name, "Mine");
        }
    }
}
