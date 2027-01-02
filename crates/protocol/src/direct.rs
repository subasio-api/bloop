//! A direct route for browsers. They cannot open UDP sockets, but they can open
//! a WebRTC data channel. The ordinary Bloop connection then runs inside it:
//! same messages, same keys and same encryption, and the relay stays as a spare.
//!
//! This file only passes packets between iroh and a channel. Making the channel
//! is different in a browser and on a computer.
use bytes::{Buf, BufMut, Bytes, BytesMut};
use iroh::{
    EndpointId, TransportAddr,
    endpoint::transports::{CustomEndpoint, CustomSender, CustomTransport, RecvInfo, Transmit},
};
use iroh_base::CustomAddr;
use std::{
    collections::HashMap,
    io,
    sync::{Arc, Mutex},
    task::{Context, Poll},
};
use tokio::sync::mpsc;

/// Packets travel in bundles of about this size, each packet with its length in
/// front. One message per packet would cost far more on both ends.
const BUNDLE: usize = 16 * 1024;
/// "BLOOPRTC", so nothing else is mistaken for this route.
const ROUTE: u64 = 0x424c_4f4f_5052_5443;
/// Packets waiting in each direction. When full, packets are dropped the way a
/// network drops them, and QUIC slows down and sends them again.
const QUEUE: usize = 512;
/// Helps devices learn their public address. It sees that address, nothing else.
pub const STUN: &str = "stun.cloudflare.com:3478";

type Packet = (CustomAddr, Bytes);

/// The open channels of one endpoint, by the device at the other end.
#[derive(Clone)]
pub struct Direct(Arc<Inner>);
struct Inner {
    links: Mutex<HashMap<CustomAddr, mpsc::Sender<Bytes>>>,
    inbox: mpsc::Sender<Packet>,
    outbox: Mutex<Option<mpsc::Receiver<Packet>>>,
    /// Always empty: a channel exists only between two devices.
    announced: n0_watcher::Watchable<Vec<CustomAddr>>,
}
impl std::fmt::Debug for Direct {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Direct")
    }
}
fn address(id: EndpointId) -> CustomAddr {
    CustomAddr::from_parts(ROUTE, id.as_bytes())
}
impl Default for Direct {
    fn default() -> Self {
        let (inbox, outbox) = mpsc::channel(QUEUE);
        Self(Arc::new(Inner {
            links: Default::default(),
            inbox,
            outbox: Mutex::new(Some(outbox)),
            announced: n0_watcher::Watchable::new(vec![]),
        }))
    }
}
impl Direct {
    /// The direct address of a device, while a channel to it is open.
    pub fn route(&self, id: EndpointId) -> Option<TransportAddr> {
        let addr = address(id);
        let open = self.0.links.lock().unwrap().contains_key(&addr);
        open.then_some(TransportAddr::Custom(addr))
    }
    /// Use an open channel. `id` must come from an authenticated connection.
    /// A newer channel to the same device replaces the older one.
    pub fn attach(&self, id: EndpointId) -> Link {
        let (sender, packets) = mpsc::channel(QUEUE);
        let addr = address(id);
        self.0
            .links
            .lock()
            .unwrap()
            .insert(addr.clone(), sender.clone());
        Link {
            packets,
            inlet: Inlet {
                addr: addr.clone(),
                inbox: self.0.inbox.clone(),
            },
            _open: Open {
                direct: self.clone(),
                addr,
                sender: sender.downgrade(),
            },
        }
    }
}
/// One open channel. Dropping it closes the route.
pub struct Link {
    packets: mpsc::Receiver<Bytes>,
    inlet: Inlet,
    _open: Open,
}
impl Link {
    /// What to put on the channel next, or `None` once a newer channel took over.
    ///
    /// The channel must deliver everything, in any order. Packets are split over
    /// several network packets, and on a channel that may give up on one of them
    /// the leftovers pile up at the receiver until it stops.
    pub async fn next(&mut self) -> Option<Bytes> {
        let mut bundle = BytesMut::with_capacity(BUNDLE + 2048);
        let mut packet = self.packets.recv().await?;
        loop {
            bundle.put_u16(packet.len() as u16);
            bundle.put_slice(&packet);
            if bundle.len() >= BUNDLE {
                break;
            }
            match self.packets.try_recv() {
                Ok(next) => packet = next,
                Err(_) => break,
            }
        }
        Some(bundle.freeze())
    }
    pub fn inlet(&self) -> Inlet {
        self.inlet.clone()
    }
}
/// Where packets that arrived on a channel go.
#[derive(Clone)]
pub struct Inlet {
    addr: CustomAddr,
    inbox: mpsc::Sender<Packet>,
}
impl Inlet {
    pub fn received(&self, bundle: impl Into<Bytes>) {
        let mut bundle = bundle.into();
        while bundle.len() > 2 {
            let len = bundle.get_u16() as usize;
            if len > bundle.len() {
                return;
            }
            let packet = bundle.split_to(len);
            let _ = self.inbox.try_send((self.addr.clone(), packet));
        }
    }
}
struct Open {
    direct: Direct,
    addr: CustomAddr,
    // A replaced link must not keep its own receive queue open.
    sender: mpsc::WeakSender<Bytes>,
}
impl Drop for Open {
    fn drop(&mut self) {
        let mut links = self.direct.0.links.lock().unwrap();
        if self.sender.upgrade().is_some_and(|sender| {
            links
                .get(&self.addr)
                .is_some_and(|s| s.same_channel(&sender))
        }) {
            links.remove(&self.addr);
        }
    }
}

impl CustomTransport for Direct {
    fn bind(&self) -> io::Result<Box<dyn CustomEndpoint>> {
        let outbox = self.0.outbox.lock().unwrap().take();
        Ok(Box::new(Bound {
            direct: self.clone(),
            outbox: outbox.ok_or_else(|| io::Error::other("Already in use"))?,
        }))
    }
}
#[derive(Debug)]
struct Bound {
    direct: Direct,
    outbox: mpsc::Receiver<Packet>,
}
impl CustomEndpoint for Bound {
    fn watch_local_addrs(&self) -> n0_watcher::Direct<Vec<CustomAddr>> {
        self.direct.0.announced.watch()
    }
    fn create_sender(&self) -> Arc<dyn CustomSender> {
        Arc::new(self.direct.clone())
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
            let (from, packet) = match self.outbox.poll_recv(cx) {
                Poll::Ready(Some(next)) => next,
                Poll::Ready(None) => return Poll::Ready(Err(io::Error::other("Closed"))),
                Poll::Pending if filled == 0 => return Poll::Pending,
                Poll::Pending => break,
            };
            // Larger than anything iroh sends, so not ours.
            if packet.is_empty() || packet.len() > bufs[filled].len() {
                continue;
            }
            bufs[filled][..packet.len()].copy_from_slice(&packet);
            metas[filled].len = packet.len();
            metas[filled].stride = packet.len();
            infos[filled] = RecvInfo::new(from, None);
            filled += 1;
        }
        Poll::Ready(Ok(filled))
    }
    /// iroh bundles no more on any of its ways than the least of them takes. With the
    /// usual 1 every packet to every computer was a call of the system of its own.
    /// `poll_send` takes bundles apart.
    fn max_transmit_segments(&self) -> std::num::NonZeroUsize {
        std::num::NonZeroUsize::new(64).unwrap_or(std::num::NonZeroUsize::MIN)
    }
}
impl CustomSender for Direct {
    fn is_valid_send_addr(&self, addr: &CustomAddr) -> bool {
        addr.id() == ROUTE
    }
    fn poll_send(
        &self,
        _: &mut Context,
        to: &CustomAddr,
        _: Option<&CustomAddr>,
        transmit: &Transmit<'_>,
    ) -> Poll<io::Result<()>> {
        if let Some(link) = self.0.links.lock().unwrap().get(to) {
            let size = transmit.segment_size.unwrap_or(transmit.contents.len());
            for packet in transmit.contents.chunks(size.max(1)) {
                if link.try_send(Bytes::copy_from_slice(packet)).is_err() {
                    break;
                }
            }
        }
        Poll::Ready(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::SecretKey;

    #[tokio::test]
    async fn packets_cross_a_channel_whole() {
        let id = SecretKey::from_bytes(&[7; 32]).public();
        let (here, there) = (Direct::default(), Direct::default());
        assert!(here.route(id).is_none(), "no channel yet");
        let mut link = here.attach(id);
        assert!(here.route(id).is_some());
        let packets: Vec<Vec<u8>> = (1..60).map(|n| vec![n as u8; n * 24]).collect();
        let sender = here.0.links.lock().unwrap()[&address(id)].clone();
        for p in &packets {
            sender.try_send(p.clone().into()).unwrap();
        }
        let end = there.attach(id);
        let mut arrived = there.0.outbox.lock().unwrap().take().unwrap();
        let mut bundles = 0;
        for p in &packets {
            if arrived.is_empty() {
                let bundle = link.next().await.unwrap();
                assert!(bundle.len() < BUNDLE + 2048);
                end.inlet().received(bundle);
                bundles += 1;
            }
            assert_eq!(&arrived.try_recv().unwrap().1[..], &p[..]);
        }
        assert!(bundles < 5, "{bundles}");
        // Nonsense from the other side is dropped, not trusted.
        for bad in [&[][..], &[9], &[0, 5, 1], &[255, 255, 0, 0]] {
            end.inlet().received(bad.to_vec());
        }
        assert!(arrived.try_recv().is_err());
    }
    /// With less, iroh sent every packet to every computer by itself.
    #[test]
    fn packets_are_taken_in_bundles() {
        let bound = Direct::default().bind().unwrap();
        // As many as QUIC ever puts into one.
        assert!(bound.max_transmit_segments().get() >= 10);
    }
    #[tokio::test]
    async fn the_newest_channel_wins() {
        let id = SecretKey::from_bytes(&[7; 32]).public();
        let direct = Direct::default();
        let mut old = direct.attach(id);
        let new = direct.attach(id);
        assert!(old.next().await.is_none(), "told to stop");
        drop(old);
        assert!(direct.route(id).is_some(), "the new one stays open");
        drop(new);
        assert!(direct.route(id).is_none());
    }
}
