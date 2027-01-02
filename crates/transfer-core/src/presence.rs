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
    pub(super) hint: EndpointAddr,
    running: bool,
}
impl Node {
    /// As after a check that found the device at `hint`.
    #[cfg(test)]
    pub(super) fn found_at(&self, hint: EndpointAddr) {
        let id = hint.id.to_string();
        let result = Presence {
            state: "Reachable",
            route: String::new(),
            rtt: 0,
        };
        let entry = Entry {
            result,
            checked: Instant::now(),
            hint,
            running: false,
        };
        self.presence.lock().unwrap().insert(id.clone(), entry);
        self.nudge(&id);
    }

    /// Whether the last check found this device there.
    pub(super) fn reachable(&self, id: &str) -> bool {
        (self.presence.lock().unwrap().get(id)).is_some_and(|e| e.result.state == "Reachable")
    }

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
        addr.addrs.extend(self.direct.route(addr.id));
        addr
    }

    /// Explicitly refresh discovery after a failed attempt. An identity-only
    /// dial can otherwise reuse the engine's cached old relay/IP routes.
    pub(super) async fn fresh_route(&self, id: EndpointId) -> EndpointAddr {
        let mut addr = self.route_to(EndpointAddr::new(id));
        let mut found = false;
        if let Ok(lookup) = self.endpoint.address_lookup() {
            let mut stream = Box::pin(lookup.resolve(id));
            let _ = timeout(Duration::from_secs(4), async {
                while let Some(result) = stream.next().await {
                    if let Ok(Ok(item)) = result {
                        let fresh = item.into_endpoint_addr();
                        if fresh.id == id {
                            found |= fresh.relay_urls().any(allowed_relay);
                            addr.addrs.extend(
                                fresh
                                    .addrs
                                    .into_iter()
                                    .filter_map(|a| match a {
                                        TransportAddr::Ip(_) => Some(a),
                                        TransportAddr::Relay(r) if !self.offline => {
                                            listed_relay(&r).map(TransportAddr::Relay)
                                        }
                                        _ => None,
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
        // Only then: a normal lookup keeps idle connections off shared relays.
        if !found && !self.offline {
            addr.addrs.extend(public_relays());
        }
        addr
    }

    /// Dial the saved route. If it fails or stays silent for a few seconds, dial
    /// a freshly looked-up one beside it and keep whichever answers first. A
    /// computer that changed networks is then found without a long wait.
    pub(super) async fn dial<F: Future<Output = Result<Connection>>>(
        &self,
        hint: EndpointAddr,
        connect: impl Fn(EndpointAddr) -> F,
    ) -> Result<Connection> {
        let id = hint.id;
        let failed = tokio::sync::Notify::new();
        let saved = async {
            let result = connect(self.route_to(hint)).await;
            if result.is_err() {
                failed.notify_one();
            }
            result
        };
        let fresh = async {
            let _ = timeout(Duration::from_secs(3), failed.notified()).await;
            connect(self.fresh_route(id).await).await
        };
        timeout(Duration::from_secs(25), async {
            tokio::select! {
                Ok(c) = saved => Ok(c),
                Ok(c) = fresh => Ok(c),
                else => anyhow::bail!("Not reachable"),
            }
        })
        .await?
    }

    /// Check a peer without starting a transfer or granting access to any files.
    /// Negotiate the old transfer ALPN as a compatibility fallback.
    pub async fn probe(&self, addr: EndpointAddr) -> Result<Presence> {
        let c = self
            .dial(addr, |a| async {
                Ok(self
                    .endpoint
                    .connect_with_opts(
                        a,
                        PRESENCE_ALPN,
                        ConnectOptions::new().with_additional_alpns(vec![ALPN.to_vec()]),
                    )
                    .await?
                    .await?)
            })
            .await?;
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
            // What is known stays until there is news: a device that sleeps
            // takes 25 seconds to say nothing, and is asked again 18 later.
            let known = entries.get(&id).filter(|_| !force);
            let result = known.map(|e| e.result.clone()).unwrap_or(Presence {
                state: "Checking",
                route: String::new(),
                rtt: 0,
            });
            entries.insert(
                id.clone(),
                Entry {
                    result,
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
                if result.is_ok() {
                    node.nudge(&id);
                }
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
        let route = address_route(path.remote_addr());
        (route.into(), path.rtt().as_millis() as u64)
    } else {
        ("Connected".into(), 0)
    }
}
/// What a way over this address is called.
pub(super) fn address_route(to: &TransportAddr) -> &'static str {
    match to {
        TransportAddr::Ip(a) => ip_route(a.ip()),
        TransportAddr::Custom(_) => DIRECT,
        TransportAddr::Relay(r) => relay_route(r),
        _ => "Connected",
    }
}

/// Route names as the history and the device list show them.
pub const LAN: &str = "LAN";
pub const DIRECT: &str = "Direct";
/// A shared public relay: slow, the last fallback. Older history says this.
pub const RELAY: &str = "Encrypted relay";
/// One of the owner's own relays, listed when Bloop was built.
pub const PERSONAL_RELAY: &str = "Personal relay";

/// Which relay carried a path. Only for showing; both forward the same
/// end-to-end encrypted packets.
pub fn relay_route(relay: &iroh::RelayUrl) -> &'static str {
    if is_bloop_relay(relay) {
        PERSONAL_RELAY
    } else {
        RELAY
    }
}

/// A direct path to an address on this network is the local network; any
/// other direct path crossed the internet. Only for showing: it decides
/// nothing about trust or which path is used.
pub fn ip_route(ip: std::net::IpAddr) -> &'static str {
    use std::net::IpAddr;
    let local = match ip {
        IpAddr::V4(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.is_private() || v4.is_loopback() || v4.is_link_local(),
            None => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
        },
    };
    if local { LAN } else { DIRECT }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_paths_on_this_network_are_named_lan() {
        let route = |s: &str| ip_route(s.parse().unwrap());
        for local in [
            "192.168.1.20",
            "10.0.0.7",
            "172.16.4.2",
            "127.0.0.1",
            "169.254.3.3",
            "::1",
            "fd12:3456::1",
            "fe80::1",
            "::ffff:192.168.1.20",
        ] {
            assert_eq!(route(local), LAN, "{local}");
        }
        for far in [
            "8.8.8.8",
            "100.64.0.1",
            "172.32.0.1",
            "2001:db8::1",
            "::ffff:1.1.1.1",
        ] {
            assert_eq!(route(far), DIRECT, "{far}");
        }
    }

    #[test]
    fn public_relays_are_named_apart_from_own_relays() {
        let public: Vec<iroh::RelayUrl> = iroh::endpoint::default_relay_mode().relay_map().urls();
        for r in public {
            assert_eq!(relay_route(&r), RELAY);
        }
        for r in protocol::bloop_relays().iter() {
            assert_eq!(relay_route(r), PERSONAL_RELAY);
        }
        // A relay this build does not list is never called personal.
        assert_eq!(
            relay_route(&"https://relay.example.org".parse().unwrap()),
            RELAY
        );
    }

    /// A sleeping device takes 25 seconds to stay silent and is asked again
    /// soon after, so without this it would nearly always read "Checking".
    #[tokio::test]
    async fn asking_again_keeps_the_last_answer_until_there_is_a_new_one() {
        let d = tempfile::tempdir().unwrap();
        let (node, _) = Node::bind(d.path().join("a"), d.path().join("out"), false)
            .await
            .unwrap();
        let someone = |n: u8| EndpointAddr::from(iroh::SecretKey::from_bytes(&[n; 32]).public());
        let (old, pressed, new) = (someone(1), someone(2), someone(3));
        for a in [&old, &pressed] {
            node.presence.lock().unwrap().insert(
                a.id.to_string(),
                Entry {
                    result: Presence {
                        state: "Unreachable",
                        route: String::new(),
                        rtt: 0,
                    },
                    checked: Instant::now() - Duration::from_secs(19),
                    hint: a.clone(),
                    running: false,
                },
            );
        }
        let state =
            |all: BTreeMap<String, Presence>, a: &EndpointAddr| all[&a.id.to_string()].state;
        // By itself: what was known stays. Someone never asked has no answer.
        let all = node.check_devices(vec![old.clone(), new.clone()], false);
        assert!(node.presence.lock().unwrap()[&old.id.to_string()].running);
        assert_eq!(state(all.clone(), &old), "Unreachable");
        assert_eq!(state(all, &new), "Checking");
        // The person asked: the answer shows that it is being looked for.
        let all = node.check_devices(vec![pressed.clone()], true);
        assert_eq!(state(all, &pressed), "Checking");
        node.endpoint.close().await;
    }

    /// Saved devices stay reachable after they move, whether or not the address
    /// lookup service answers. Unit tests in internet mode have no local
    /// discovery, so this takes the real path.
    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "requires public iroh relay infrastructure"]
    async fn outdated_routes_recover_over_the_internet() {
        let d = tempfile::tempdir().unwrap();
        let out = d.path().join("out");
        let bind = |n: &str| Node::bind(d.path().join(n), out.clone(), false);
        let (b, _) = bind("b").await.unwrap();
        timeout(Duration::from_secs(15), b.endpoint.online())
            .await
            .unwrap();
        let home: Vec<_> = b.endpoint.addr().relay_urls().cloned().collect();
        let elsewhere = public_relays()
            .into_iter()
            .find(|r| !matches!(r, TransportAddr::Relay(r) if home.contains(r)))
            .unwrap();
        // An old address, and a relay the device is no longer on.
        let mut old =
            EndpointAddr::new(b.endpoint.id()).with_ip_addr(([192, 0, 2, 1], 4242).into());
        old.addrs.insert(elsewhere);
        for (name, route) in [
            ("identity only", EndpointAddr::new(old.id)),
            ("outdated", old),
        ] {
            let file = d.path().join(format!("{name}.txt"));
            fs::write(&file, name).unwrap();
            // A new sender each time: a warm one still knows a working path.
            let (a, _) = bind(name).await.unwrap();
            b.trusted.lock().unwrap().push(a.endpoint.id().to_string());
            let t = Instant::now();
            let job = a.push(route, prepare(vec![file]).unwrap()).unwrap();
            timeout(Duration::from_secs(60), job.wait())
                .await
                .expect(name)
                .unwrap();
            eprintln!("{name}: arrived after {:?}", t.elapsed());
            a.endpoint.close().await;
        }
        assert!(out.join("outdated.txt").exists());
        let fresh = bind("c").await.unwrap().0;
        let p = fresh
            .probe(EndpointAddr::new(b.endpoint.id()))
            .await
            .unwrap();
        assert_eq!(p.state, "Reachable");
    }
}
