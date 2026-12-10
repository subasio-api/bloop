//! A network where only a relay's TCP port gets through: a stand-in for n0's public relays on
//! loopback (an iroh relay over HTTPS on one TCP port, no UDP), endpoints that reach it with its
//! pinned certificate, and a UDP "black hole" that swallows every packet, as a network dropping
//! UDP does.

use std::collections::HashMap;
use std::net::{SocketAddr, UdpSocket};
use std::time::Duration;

use bloop_net::{Admitted, HomeRelay, RelayCert, TorPaths, builder, relay_trust, with_tor};
use iroh::endpoint::PortmapperConfig;
use iroh::{Endpoint, RelayMode, RelayUrl, SecretKey};

/// The public relay stand-in, serving every endpoint made with [`Relay::endpoint`].
pub struct Relay {
    relay: HomeRelay,
    pub url: RelayUrl,
    everyone: Admitted,
}

impl Relay {
    pub async fn start() -> Self {
        let everyone = Admitted::default();
        let bind: SocketAddr = "127.0.0.1:0".parse().unwrap();
        let relay = HomeRelay::start(&RelayCert::generate().unwrap(), bind, false, everyone.clone()).await.unwrap();
        let url = format!("https://{}/", relay.local_addr()).parse().unwrap();
        Self { relay, url, everyone }
    }

    /// An endpoint on this relay with `tor` as its last rung. With `udp` it also has a UDP socket
    /// (on 127.0.0.1), as an app on a network that drops UDP still does; without, it has none.
    pub async fn endpoint(&self, tor: TorPaths, udp: bool) -> Endpoint {
        let key = SecretKey::generate();
        self.everyone.insert(key.public());
        let pins = HashMap::from([("127.0.0.1".parse().unwrap(), self.relay.pin())]);
        let mut builder = builder(RelayMode::custom([self.url.clone()]))
            .ca_tls_config(relay_trust(pins))
            .portmapper_config(PortmapperConfig::Disabled)
            .clear_ip_transports();
        if udp {
            builder = builder.bind_addr("127.0.0.1:0").expect("loopback address");
        }
        let endpoint = with_tor(builder, tor).secret_key(key).bind().await.expect("binds");
        tokio::time::timeout(Duration::from_secs(30), endpoint.online()).await.expect("reaches its relay");
        endpoint
    }

    pub async fn stop(self) {
        self.relay.stop().await.unwrap();
    }
}

/// A UDP address that never answers: what a direct path looks like on a network dropping UDP.
pub struct BlackHole(UdpSocket);

impl BlackHole {
    pub fn new() -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").expect("binds");
        socket.set_nonblocking(true).unwrap();
        Self(socket)
    }

    pub fn addr(&self) -> SocketAddr {
        self.0.local_addr().unwrap()
    }

    /// How many packets were sent to it (and dropped) so far.
    pub fn swallowed(&self) -> usize {
        let mut buf = [0u8; 2048];
        std::iter::from_fn(|| self.0.recv(&mut buf).ok()).count()
    }
}
