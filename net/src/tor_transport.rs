//! Tor as one of an iroh endpoint's transports (C10): the same QUIC connection, end to end
//! between endpoint keys, can run over onion streams, next to (or instead of) UDP and relays.
//!
//! iroh hands this transport QUIC packets for a custom address, [`TOR_TRANSPORT_ID`] with the
//! contact's 32-byte onion service id. They are written length-first onto one onion stream per
//! contact, opened on first use but only once the racer allowed it ([`TorPaths::open`]), and
//! read back the same way. Streams the owner's own onion service accepts are known by a random
//! token instead (an onion client has no address), and replies go back on the same stream.
//! Like UDP, a packet that cannot go at once is dropped; QUIC sends it again.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use bytes::Bytes;
use iroh::endpoint::transports::{CustomEndpoint, CustomSender, CustomTransport, RecvInfo, Transmit};
use iroh_base::CustomAddr;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;

use crate::transfer::lock;

/// iroh's custom transport id for Tor ("TOR").
pub const TOR_TRANSPORT_ID: u64 = 0x54_4f_52;

/// Packets waiting for one onion stream, and arrived packets waiting for iroh.
const QUEUE: usize = 512;
/// Length of the token naming an accepted stream (shorter than an onion id, so never one).
const TOKEN_LEN: usize = 16;

/// A byte stream through Tor (or a stand-in in tests).
pub trait OnionLink: AsyncRead + AsyncWrite + Send + Unpin + 'static {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin + 'static> OnionLink for T {}

/// Opens a stream to Bloop's port on the onion service with this id.
pub trait OnionDialer: Send + Sync + 'static {
    fn dial(&self, onion: [u8; 32]) -> Pin<Box<dyn Future<Output = io::Result<Box<dyn OnionLink>>> + Send>>;
}

/// The handle the app keeps: which contacts' onion services may be dialed, and where streams
/// accepted by its own service go. Give it to the endpoint builder ([`crate::with_tor`]).
#[derive(Clone)]
pub struct TorPaths(Arc<Inner>);

struct Inner {
    dialer: Arc<dyn OnionDialer>,
    runtime: tokio::runtime::Handle,
    /// Onion ids the racer has opened.
    open: Mutex<HashSet<[u8; 32]>>,
    /// Onion ids being dialed now.
    dialing: Mutex<HashSet<[u8; 32]>>,
    /// Live streams by the address iroh knows them by.
    links: Mutex<HashMap<CustomAddr, mpsc::Sender<Bytes>>>,
    inbox: mpsc::Sender<(CustomAddr, Bytes)>,
    /// Taken by the endpoint when it binds.
    outbox: Mutex<Option<mpsc::Receiver<(CustomAddr, Bytes)>>>,
    local: n0_watcher::Watchable<Vec<CustomAddr>>,
}

impl std::fmt::Debug for TorPaths {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TorPaths")
    }
}

/// The custom address of the onion service with this id.
pub fn tor_addr(onion: [u8; 32]) -> CustomAddr {
    CustomAddr::from_parts(TOR_TRANSPORT_ID, &onion)
}

fn onion_of(addr: &CustomAddr) -> Option<[u8; 32]> {
    (addr.id() == TOR_TRANSPORT_ID).then(|| addr.data().try_into().ok()).flatten()
}

impl TorPaths {
    /// Call inside a tokio runtime; streams are pumped on it. `own` is the app's own onion id,
    /// if its service runs.
    pub fn new(dialer: Arc<dyn OnionDialer>, own: Option<[u8; 32]>) -> Self {
        let (inbox, outbox) = mpsc::channel(QUEUE);
        let local = own.map(tor_addr).into_iter().collect();
        Self(Arc::new(Inner {
            dialer,
            runtime: tokio::runtime::Handle::current(),
            open: Mutex::default(),
            dialing: Mutex::default(),
            links: Mutex::default(),
            inbox,
            outbox: Mutex::new(Some(outbox)),
            local: n0_watcher::Watchable::new(local),
        }))
    }

    /// The racer started Tor for this contact: packets to its onion service may now open a
    /// stream.
    pub fn open(&self, onion: [u8; 32]) {
        lock(&self.0.open).insert(onion);
    }

    /// The racer stopped Tor for this contact: its stream closes and no new one opens.
    pub fn close(&self, onion: [u8; 32]) {
        lock(&self.0.open).remove(&onion);
        lock(&self.0.links).remove(&tor_addr(onion));
    }

    /// Whether a stream to this contact's onion service is up.
    pub fn is_linked(&self, onion: [u8; 32]) -> bool {
        lock(&self.0.links).contains_key(&tor_addr(onion))
    }

    /// A stream the app's own onion service accepted.
    pub fn accept(&self, link: Box<dyn OnionLink>) {
        let mut token = [0u8; TOKEN_LEN];
        getrandom::fill(&mut token).expect("the OS random source");
        self.0.attach(CustomAddr::from_parts(TOR_TRANSPORT_ID, &token), link);
    }
}

impl Inner {
    /// Pumps `link` both ways under `addr` until either side ends.
    fn attach(self: &Arc<Self>, addr: CustomAddr, link: Box<dyn OnionLink>) {
        let (tx, mut rx) = mpsc::channel::<Bytes>(QUEUE);
        lock(&self.links).insert(addr.clone(), tx);
        let (mut reader, mut writer) = tokio::io::split(link);
        let inner = Arc::clone(self);
        self.runtime.spawn(async move {
            let write = async {
                while let Some(packet) = rx.recv().await {
                    writer.write_all(&(packet.len() as u16).to_be_bytes()).await?;
                    writer.write_all(&packet).await?;
                    if rx.is_empty() {
                        writer.flush().await?;
                    }
                }
                io::Result::Ok(())
            };
            let read = async {
                loop {
                    let mut len = [0u8; 2];
                    reader.read_exact(&mut len).await?;
                    let mut packet = vec![0u8; usize::from(u16::from_be_bytes(len))];
                    reader.read_exact(&mut packet).await?;
                    if inner.inbox.send((addr.clone(), packet.into())).await.is_err() {
                        return io::Result::Ok(());
                    }
                }
            };
            tokio::select! { _ = write => {}, _ = read => {} }
            let mut links = lock(&inner.links);
            if links.get(&addr).is_some_and(mpsc::Sender::is_closed) {
                links.remove(&addr);
            }
        });
    }

    /// Opens a stream to `onion` in the background, if allowed and not already under way.
    fn dial(self: &Arc<Self>, onion: [u8; 32]) {
        if !lock(&self.open).contains(&onion) || !lock(&self.dialing).insert(onion) {
            return;
        }
        let inner = Arc::clone(self);
        self.runtime.spawn(async move {
            let result = inner.dialer.dial(onion).await;
            lock(&inner.dialing).remove(&onion);
            match result {
                Ok(link) if lock(&inner.open).contains(&onion) => inner.attach(tor_addr(onion), link),
                Ok(_) => {}
                Err(error) => tracing::debug!(%error, "onion dial failed"),
            }
        });
    }
}

impl CustomTransport for TorPaths {
    fn bind(&self) -> io::Result<Box<dyn CustomEndpoint>> {
        let outbox = lock(&self.0.outbox).take().ok_or_else(|| io::Error::other("Tor paths already bound"))?;
        Ok(Box::new(TorEndpoint { paths: self.clone(), outbox }))
    }
}

#[derive(Debug)]
struct TorEndpoint {
    paths: TorPaths,
    outbox: mpsc::Receiver<(CustomAddr, Bytes)>,
}

impl CustomEndpoint for TorEndpoint {
    fn watch_local_addrs(&self) -> n0_watcher::Direct<Vec<CustomAddr>> {
        self.paths.0.local.watch()
    }

    fn create_sender(&self) -> Arc<dyn CustomSender> {
        Arc::new(self.paths.clone())
    }

    fn poll_recv(
        &mut self,
        cx: &mut Context,
        bufs: &mut [io::IoSliceMut<'_>],
        metas: &mut [noq_udp::RecvMeta],
        infos: &mut [RecvInfo],
    ) -> Poll<io::Result<usize>> {
        let mut filled = 0;
        while filled < bufs.len() {
            let next = match self.outbox.poll_recv(cx) {
                Poll::Ready(Some(next)) => next,
                Poll::Ready(None) => return Poll::Ready(Err(io::Error::other("Tor paths closed"))),
                Poll::Pending if filled == 0 => return Poll::Pending,
                Poll::Pending => break,
            };
            let (from, packet) = next;            if packet.len() > bufs[filled].len() {
                continue; // Larger than iroh ever sends: not a QUIC packet.
            }
            bufs[filled][..packet.len()].copy_from_slice(&packet);
            metas[filled].len = packet.len();
            metas[filled].stride = packet.len();
            infos[filled] = RecvInfo::new(from, None);
            filled += 1;
        }
        Poll::Ready(Ok(filled))
    }
}

impl CustomSender for TorPaths {
    fn is_valid_send_addr(&self, addr: &CustomAddr) -> bool {
        addr.id() == TOR_TRANSPORT_ID
    }

    fn poll_send(&self, _cx: &mut Context, dst: &CustomAddr, _src: Option<&CustomAddr>, transmit: &Transmit<'_>) -> Poll<io::Result<()>> {
        let link = lock(&self.0.links).get(dst).cloned();        let Some(link) = link else {
            if let Some(onion) = onion_of(dst) {
                self.0.dial(onion);
            }
            return Poll::Ready(Ok(())); // Dropped, as UDP would; QUIC resends.
        };
        let size = transmit.segment_size.unwrap_or(transmit.contents.len()).max(1);
        for packet in transmit.contents.chunks(size) {
            if link.try_send(Bytes::copy_from_slice(packet)).is_err() {
                break; // Full or closed: dropped.
            }
        }
        Poll::Ready(Ok(()))
    }
}
