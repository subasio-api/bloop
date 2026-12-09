//! Talking to Nostr relays (NIP-01) over WebSockets: publish events, and fetch events by author.
//!
//! Only TCP is used, so this works where UDP is blocked. Public relays are reached over `wss://`
//! with the same post-quantum TLS provider as everything else; plain `ws://` is accepted only for
//! a relay on this machine (tests). Every relay is asked at once, each with its own time limit,
//! so a slow or dead relay never holds up the others.
//!
//! In Private mode the TCP connections go out through Tor ([`NostrRelays::through`]): each relay
//! sees a Tor exit's address, never this computer's, and the name is looked up by the exit.

use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use data_encoding::HEXLOWER;
use futures_util::{SinkExt, StreamExt};
use rustls::pki_types::ServerName;
use serde_json::{Value, json};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_websockets::{ClientBuilder, Message, WebSocketStream};
use url::{Host, Url};

use crate::nostr::{KIND, id_of};
use crate::tor_transport::OnionLink;

/// Opens TCP streams to hosts on the open internet some other way than from this computer
/// (through Tor's exits: [`crate::Tor`]).
pub trait OutDialer: Send + Sync + 'static {
    fn connect_out(&self, host: String, port: u16) -> Pin<Box<dyn Future<Output = io::Result<Box<dyn OnionLink>>> + Send>>;
}

/// Public relays that take events without an account (all free, none run by Bloop). Records go
/// to all of them; one answering is enough.
pub const PUBLIC_RELAYS: &[&str] =
    &["wss://relay.damus.io", "wss://nos.lol", "wss://relay.primal.net", "wss://nostr.mom", "wss://offchain.pub"];

/// The most one relay gets for connecting and answering.
const TIMEOUT: Duration = Duration::from_secs(10);

type Socket = WebSocketStream<Box<dyn OnionLink>>;

/// A set of Nostr relays to publish records to and look them up on.
#[derive(Clone)]
pub struct NostrRelays {
    urls: Vec<Url>,
    tls: TlsConnector,
    /// Where connections go out, if not straight from this computer.
    through: Option<Arc<dyn OutDialer>>,
}

impl std::fmt::Debug for NostrRelays {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NostrRelays")
            .field("urls", &self.urls.iter().map(Url::as_str).collect::<Vec<_>>())
            .field("through", &self.through.is_some())
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NostrError {
    /// Not a `wss://` address (or `ws://` on this machine).
    BadUrl(String),
}

fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        Some(Host::Domain(name)) => name == "localhost",
        None => false,
    }
}

impl NostrRelays {
    pub fn new<S: AsRef<str>>(urls: impl IntoIterator<Item = S>) -> Result<Self, NostrError> {
        let urls = urls
            .into_iter()
            .map(|text| {
                let bad = || NostrError::BadUrl(text.as_ref().to_owned());
                let url = Url::parse(text.as_ref()).map_err(|_| bad())?;
                match url.scheme() {
                    "wss" if url.host().is_some() => Ok(url),
                    "ws" if is_loopback(&url) => Ok(url),
                    _ => Err(bad()),
                }
            })
            .collect::<Result<_, _>>()?;
        let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        let config = rustls::ClientConfig::builder_with_provider(crate::tls::crypto_provider())
            .with_safe_default_protocol_versions()
            .expect("aws-lc-rs supports TLS 1.2 and 1.3")
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Self { urls, tls: TlsConnector::from(Arc::new(config)), through: None })
    }

    /// [`PUBLIC_RELAYS`].
    pub fn public() -> Self {
        Self::new(PUBLIC_RELAYS).expect("the public relay list is valid")
    }

    /// The same relays, every connection opened by `dialer` (Tor in Private mode) instead of
    /// from this computer. TLS still runs end to end with the relay.
    pub fn through(self, dialer: Arc<dyn OutDialer>) -> Self {
        Self { through: Some(dialer), ..self }
    }

    /// Whether connections go out through a dialer.
    pub fn is_routed(&self) -> bool {
        self.through.is_some()
    }

    async fn connect(&self, url: &Url) -> Result<Socket, String> {
        let host = match url.host() {
            Some(Host::Domain(name)) => name.to_owned(),
            Some(Host::Ipv4(ip)) => ip.to_string(),
            Some(Host::Ipv6(ip)) => ip.to_string(),
            None => return Err("no host".into()),
        };
        let port = url.port_or_known_default().ok_or("no port")?;
        let stream: Box<dyn OnionLink> = match &self.through {
            Some(dialer) => dialer.connect_out(host.clone(), port).await.map_err(|e| e.to_string())?,
            None => Box::new(TcpStream::connect((host.as_str(), port)).await.map_err(|e| e.to_string())?),
        };
        let stream: Box<dyn OnionLink> = match url.scheme() {
            "wss" => {
                let name = ServerName::try_from(host).map_err(|e| e.to_string())?;
                Box::new(self.tls.connect(name, stream).await.map_err(|e| e.to_string())?)
            }
            _ => stream,
        };
        let builder = ClientBuilder::new().uri(url.as_str()).map_err(|e| e.to_string())?;
        let (socket, _) = builder.connect_on(stream).await.map_err(|e| e.to_string())?;
        Ok(socket)
    }

    /// Sends every event to every relay. For each event, whether at least one relay accepted it.
    pub(crate) async fn publish(&self, events: &[Value]) -> Vec<bool> {
        let tries = self.urls.iter().map(|url| async move {
            let result = tokio::time::timeout(TIMEOUT, self.publish_to(url, events)).await;
            match result {
                Ok(Ok(accepted)) => accepted,
                Ok(Err(e)) => {
                    tracing::debug!("nostr publish to {url} failed: {e}");
                    vec![false; events.len()]
                }
                Err(_) => {
                    tracing::debug!("nostr publish to {url} timed out");
                    vec![false; events.len()]
                }
            }
        });
        let per_relay = n0_future::join_all(tries).await;
        (0..events.len()).map(|i| per_relay.iter().any(|accepted| accepted[i])).collect()
    }

    async fn publish_to(&self, url: &Url, events: &[Value]) -> Result<Vec<bool>, String> {
        let mut socket = self.connect(url).await?;
        let mut waiting: HashMap<String, usize> = HashMap::new();
        for (i, event) in events.iter().enumerate() {
            waiting.insert(id_of(event).ok_or("event without id")?.to_owned(), i);
            socket.send(Message::text(json!(["EVENT", event]).to_string())).await.map_err(|e| e.to_string())?;
        }
        let mut accepted = vec![false; events.len()];
        while !waiting.is_empty() {
            let Some(reply) = next_json(&mut socket).await? else { break };
            if let [kind, id, ok, ..] = reply.as_slice() {
                if kind == "OK" {
                    if let Some(i) = id.as_str().and_then(|id| waiting.remove(id)) {
                        accepted[i] = ok.as_bool() == Some(true);
                    }
                }
            }
        }
        let _ = socket.close().await;
        Ok(accepted)
    }

    /// Every event of [`KIND`] by these authors that any relay holds. Nothing is checked here:
    /// the caller verifies each event and opens its record.
    pub(crate) async fn fetch(&self, authors: &[String]) -> Vec<Value> {
        let tries = self.urls.iter().map(|url| async move {
            match tokio::time::timeout(TIMEOUT, self.fetch_from(url, authors)).await {
                Ok(Ok(events)) => events,
                Ok(Err(e)) => {
                    tracing::debug!("nostr fetch from {url} failed: {e}");
                    Vec::new()
                }
                Err(_) => {
                    tracing::debug!("nostr fetch from {url} timed out");
                    Vec::new()
                }
            }
        });
        n0_future::join_all(tries).await.into_iter().flatten().collect()
    }

    async fn fetch_from(&self, url: &Url, authors: &[String]) -> Result<Vec<Value>, String> {
        let mut socket = self.connect(url).await?;
        let mut id = [0u8; 8];
        getrandom::fill(&mut id).map_err(|e| e.to_string())?;
        let subscription = HEXLOWER.encode(&id);
        let filter = json!({ "kinds": [KIND], "authors": authors, "limit": authors.len() * 2 });
        socket
            .send(Message::text(json!(["REQ", subscription, filter]).to_string()))
            .await
            .map_err(|e| e.to_string())?;
        let mut events = Vec::new();
        while let Some(reply) = next_json(&mut socket).await? {
            match reply.as_slice() {
                [kind, sub, event] if kind == "EVENT" && sub == subscription.as_str() => events.push(event.clone()),
                [kind, sub, ..] if (kind == "EOSE" || kind == "CLOSED") && sub == subscription.as_str() => break,
                _ => {}
            }
        }
        let _ = socket.send(Message::text(json!(["CLOSE", subscription]).to_string())).await;
        let _ = socket.close().await;
        Ok(events)
    }
}

/// The next text message that is a JSON array (relay messages always are), or `None` once the
/// relay closes. Other messages are skipped.
async fn next_json(socket: &mut Socket) -> Result<Option<Vec<Value>>, String> {
    while let Some(message) = socket.next().await {
        let message = message.map_err(|e| e.to_string())?;
        if let Some(Ok(Value::Array(items))) = message.as_text().map(serde_json::from_str::<Value>) {
            return Ok(Some(items));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_wss_or_a_relay_on_this_machine() {
        for good in ["wss://relay.example", "wss://relay.example:444/path", "ws://127.0.0.1:7000", "ws://[::1]:7000", "ws://localhost:7000"] {
            assert!(NostrRelays::new([good]).is_ok(), "{good}");
        }
        for bad in ["ws://relay.example", "ws://192.168.1.2:7000", "https://relay.example", "relay.example", "wss://"] {
            assert_eq!(NostrRelays::new([bad]).map(|_| ()), Err(NostrError::BadUrl(bad.to_owned())), "{bad}");
        }
        assert_eq!(NostrRelays::public().urls.len(), PUBLIC_RELAYS.len());
    }
}
