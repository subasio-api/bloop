//! Reachability is an authenticated connection, not an mDNS advertisement.
use super::*;
use iroh::endpoint::ConnectOptions;

#[derive(Clone, Serialize)]
pub struct Presence {
    pub state: &'static str,
    pub route: String,
    pub rtt: u64,
}
pub(super) struct Entry {
    result: Presence,
    checked: Instant,
    hint: EndpointAddr,
    running: bool,
}
impl Node {
    /// Merge fresh LAN discoveries with the stored hint; never use relays in direct-only mode.
    pub(super) fn route_to(&self, mut addr: EndpointAddr) -> EndpointAddr {
        if let Some(peer) = self.peers.lock().unwrap().get(&addr.id.to_string())
            && let Ok(fresh) = parse_device(&peer.route)
        {
            addr.addrs.extend(fresh.addrs);
        }
        if self.offline {
            addr.addrs.retain(|a| a.is_ip());
        }
        addr
    }

    /// Explicitly refresh discovery after a failed attempt. An identity-only
    /// dial can otherwise reuse the engine's cached old relay/IP routes.
    pub(super) async fn fresh_route(&self, id: EndpointId) -> EndpointAddr {
        let mut addr = self.route_to(EndpointAddr::new(id));
        if let Ok(lookup) = self.endpoint.address_lookup() {
            let mut stream = Box::pin(lookup.resolve(id));
            let _ = timeout(Duration::from_secs(4), async {
                while let Some(result) = stream.next().await {
                    if let Ok(Ok(item)) = result {
                        let fresh = item.into_endpoint_addr();
                        if fresh.id == id {
                            addr.addrs.extend(
                                fresh
                                    .addrs
                                    .into_iter()
                                    .filter(|a| match a {
                                        TransportAddr::Ip(_) => true,
                                        TransportAddr::Relay(r) => {
                                            !self.offline && allowed_relay(r)
                                        }
                                        _ => false,
                                    })
                                    .take(20),
                            );
                            if self.offline && !addr.is_empty() {
                                break;
                            }
                        }
                    }
                }
            })
            .await;
        }
        addr
    }

    /// Check a peer without starting a transfer or granting access to any files.
    /// Negotiate the old transfer ALPN as a compatibility fallback.
    pub async fn probe(&self, addr: EndpointAddr) -> Result<Presence> {
        let addr = self.route_to(addr);
        let id = addr.id;
        let connect = |a| async {
            let c = self
                .endpoint
                .connect_with_opts(
                    a,
                    PRESENCE_ALPN,
                    ConnectOptions::new().with_additional_alpns(vec![ALPN.to_vec()]),
                )
                .await?
                .await?;
            Ok::<_, anyhow::Error>(c)
        };
        let c = match timeout(Duration::from_secs(12), connect(addr)).await {
            Ok(Ok(c)) => c,
            _ => timeout(Duration::from_secs(12), connect(self.fresh_route(id).await)).await??,
        };
        let (route, rtt) = connection_path(&c);
        c.close(0u32.into(), b"presence");
        Ok(Presence {
            state: "Reachable",
            route,
            rtt,
        })
    }

    /// Polling the UI schedules bounded, asynchronous checks. A slow/offline
    /// computer cannot block the UI or create an unbounded number of tasks.
    pub fn check_devices(
        self: &Arc<Self>,
        targets: Vec<EndpointAddr>,
        force: bool,
    ) -> BTreeMap<String, Presence> {
        let mut entries = self.presence.lock().unwrap();
        let target_ids: std::collections::BTreeSet<_> =
            targets.iter().map(|a| a.id.to_string()).collect();
        entries.retain(|id, e| e.running || target_ids.contains(id));
        let mut slots = 8usize.saturating_sub(entries.values().filter(|e| e.running).count());
        // Oldest/unprobed targets first, so larger address books don't starve.
        let mut targets = targets;
        targets.sort_by_key(|a| entries.get(&a.id.to_string()).map(|e| e.checked));
        for addr in targets {
            if slots == 0 {
                break;
            }
            if addr.id == self.endpoint.id() {
                continue;
            }
            let id = addr.id.to_string();
            if entries.get(&id).is_some_and(|e| {
                e.running
                    || (!force && e.hint == addr && e.checked.elapsed() < Duration::from_secs(18))
            }) {
                continue;
            }
            slots -= 1;
            entries.insert(
                id.clone(),
                Entry {
                    result: Presence {
                        state: "Checking",
                        route: String::new(),
                        rtt: 0,
                    },
                    checked: Instant::now(),
                    hint: addr.clone(),
                    running: true,
                },
            );
            let node = self.clone();
            tokio::spawn(async move {
                let result = tokio::select! {
                    r = node.probe(addr) => r,
                    _ = node.endpoint.closed() => return,
                };
                if let Some(e) = node.presence.lock().unwrap().get_mut(&id) {
                    e.running = false;
                    e.checked = Instant::now();
                    e.result = result.unwrap_or(Presence {
                        state: "Unreachable",
                        route: String::new(),
                        rtt: 0,
                    });
                }
            });
        }
        entries
            .iter()
            .filter(|(id, _)| target_ids.contains(*id))
            .map(|(id, e)| (id.clone(), e.result.clone()))
            .collect()
    }
}

pub(super) fn connection_path(c: &Connection) -> (String, u64) {
    if let Some(path) = c.paths().iter().find(|x| x.is_selected()) {
        let route = match path.remote_addr() {
            TransportAddr::Ip(_) => "Direct",
            TransportAddr::Relay(_) => "Encrypted relay",
            _ => "Connected",
        };
        (route.into(), path.rtt().as_millis() as u64)
    } else {
        ("Connected".into(), 0)
    }
}
