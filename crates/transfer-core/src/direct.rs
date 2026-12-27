//! The computer's end of a direct channel to a phone's browser.
//!
//! A phone that is already paired sends its WebRTC details over the ordinary
//! encrypted connection and gets ours back. Because that connection proves who
//! is on it, the channel's certificate is known to belong to that device.
use super::*;
use protocol::{
    direct::{Link, STUN},
    pairing::{put, take},
};
use std::net::{IpAddr, SocketAddr};
use str0m::{
    Candidate, Event, IceConnectionState, Input, Output, Rtc, RtcConfig,
    change::SdpOffer,
    channel::ChannelId,
    format::{Codec, PayloadParams},
    media::{Frequency, MediaKind, MediaTime, Mid},
    net::{Protocol, Receive},
};
use tokio::{net::UdpSocket, sync::oneshot, task::JoinSet};

/// How much may wait inside the channel. Enough for a fast home network
/// without piling up seconds of delay on a slow one.
const BUFFER: usize = 1 << 20;
/// A phone that never opens the channel is not waited for.
const OPENING: Duration = Duration::from_secs(20);

/// Set by the browser checks, whose program is not a test build.
pub(super) static ONLY_HERE: AtomicBool = AtomicBool::new(cfg!(test));
/// Addresses a phone could reach, best guesses first.
fn interfaces() -> Vec<IpAddr> {
    // A firewall may stop a test program's traffic on a real network.
    if ONLY_HERE.load(Ordering::Relaxed) {
        return vec![[127, 0, 0, 1].into()];
    }
    let mut ips: Vec<IpAddr> = local_ip_address::list_afinet_netifas()
        .unwrap_or_default()
        .into_iter()
        .map(|(_, ip)| ip)
        .filter(|ip| direct_ip(*ip))
        .collect();
    ips.sort_by_key(|ip| (!ip.is_ipv4(), *ip));
    ips.dedup();
    ips.truncate(8);
    ips
}
fn direct_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => !v.is_loopback() && !v.is_link_local() && !v.is_unspecified(),
        IpAddr::V6(v) => !v.is_loopback() && !v.is_unicast_link_local() && !v.is_unspecified(),
    }
}
/// Ask what address the internet sees for this socket (RFC 8489).
async fn public_address(socket: &UdpSocket, server: SocketAddr) -> Option<SocketAddr> {
    let id: [u8; 12] = rand::random();
    let ask = [&[0, 1, 0, 0, 0x21, 0x12, 0xa4, 0x42][..], &id].concat();
    let mut buf = [0; 512];
    for _ in 0..2 {
        socket.send_to(&ask, server).await.ok()?;
        let answer = timeout(Duration::from_millis(400), socket.recv_from(&mut buf)).await;
        if let Ok(Ok((n, from))) = answer
            && from == server
        {
            return mapped_v4(&buf[..n], &id);
        }
    }
    None
}
/// Read XOR-MAPPED-ADDRESS from a binding answer.
fn mapped_v4(answer: &[u8], id: &[u8; 12]) -> Option<SocketAddr> {
    if answer.get(..2)? != [1, 1] || answer.get(8..20)? != id {
        return None;
    }
    let mut rest = answer.get(20..)?;
    loop {
        let kind = u16::from_be_bytes(rest.get(..2)?.try_into().ok()?);
        let len = u16::from_be_bytes(rest.get(2..4)?.try_into().ok()?) as usize;
        let value = rest.get(4..4 + len)?;
        if kind == 0x20 && len == 8 && value[1] == 1 {
            let port = u16::from_be_bytes([value[2] ^ 0x21, value[3] ^ 0x12]);
            let ip = [
                value[4] ^ 0x21,
                value[5] ^ 0x12,
                value[6] ^ 0xa4,
                value[7] ^ 0x42,
            ];
            return Some((ip, port).into());
        }
        rest = rest.get(4 + len.next_multiple_of(4)..)?;
    }
}
/// Browsers hide a phone's local address behind a random `.local` name that only
/// its own network can look up. Knowing the address lets us call first, which
/// firewalls need to see before they let the phone's packets in.
async fn readable(offer: &str) -> String {
    let mut lines: Vec<String> = vec![];
    for line in offer.lines() {
        let mut words: Vec<_> = line.split(' ').map(str::to_owned).collect();
        if line.starts_with("a=candidate:") && words.get(4).is_some_and(|w| w.ends_with(".local")) {
            let name = words[4].clone();
            let known = name
                .trim_end_matches(".local")
                .bytes()
                .all(|b| b.is_ascii_hexdigit() || b == b'-');
            let look = tokio::net::lookup_host((name, 9));
            let found = match timeout(Duration::from_millis(900), look).await {
                Ok(Ok(mut found)) if known => found.find(|a| direct_ip(a.ip())),
                _ => None,
            };
            let Some(found) = found else { continue };
            words[4] = found.ip().to_string();
        }
        lines.push(words.join(" ") + "\r\n");
    }
    lines.concat()
}

impl Node {
    /// Answer a saved phone that asks for a direct channel.
    pub(super) async fn open_direct(self: &Arc<Self>, c: &Connection) -> Result<()> {
        let id = c.remote_id();
        let peer = id.to_string();
        let saved = |list: &Mutex<Vec<String>>| list.lock().unwrap().contains(&peer);
        // Our addresses are only for devices the person connected.
        ensure!(
            !self.offline && !saved(&self.blocked) && (saved(&self.known) || saved(&self.trusted)),
            "Not a saved device"
        );
        let (mut s, offer) = timeout(Duration::from_secs(10), async {
            let (s, mut r) = c.accept_bi().await?;
            anyhow::Ok((s, take(&mut r).await?))
        })
        .await??;
        let answer = self.make_channel(id, std::str::from_utf8(&offer)?).await?;
        put(&mut s, answer.as_bytes()).await?;
        s.finish()?;
        // The phone hangs up once it has read the answer.
        let _ = timeout(Duration::from_secs(5), c.closed()).await;
        Ok(())
    }
    /// Open a channel to the device `id`, which described its end in `offer`,
    /// and describe this end.
    pub(super) async fn make_channel(
        self: &Arc<Self>,
        id: EndpointId,
        offer: &str,
    ) -> Result<String> {
        let offer = SdpOffer::from_sdp_string(&readable(offer).await)?;

        let mut rtc = RtcConfig::new()
            .set_crypto_provider(Arc::new(str0m::crypto::from_feature_flags()))
            .set_sctp_max_buffered_amount(BUFFER)
            // Only for a voice, which waits for late packets itself.
            .set_reordering_size_audio(2)
            .build(Instant::now());
        let sockets = gather(&mut rtc, !self.offline).await?;
        let answer = rtc.sdp_api().accept_offer(offer)?;

        let node = self.clone();
        let orders = match &self.calls {
            Some(calls) => calls.channel(id),
            None => mpsc::channel(1).1,
        };
        tokio::spawn(async move {
            tokio::select! {
                r = carry(&node.direct, id, rtc, sockets, orders, || {
                    // Something may be waiting for this phone.
                    node.discovered.send_replace(id);
                }) => if let Err(e) = r {
                    eprintln!("Direct channel ended: {e:#}");
                },
                _ = node.endpoint.closed() => {}
            }
        });
        Ok(answer.to_sdp_string())
    }
}
/// Open a socket on every network and tell the channel where they are.
async fn gather(rtc: &mut Rtc, internet: bool) -> Result<Vec<Arc<UdpSocket>>> {
    let server = async {
        let look = timeout(Duration::from_secs(1), tokio::net::lookup_host(STUN));
        look.await.ok()?.ok()?.find(|a| a.is_ipv4())
    };
    let server = if internet { server.await } else { None };
    let mut asking = JoinSet::new();
    for ip in interfaces() {
        let Ok(socket) = UdpSocket::bind((ip, 0)).await else {
            continue;
        };
        asking.spawn(async move {
            let public = match server {
                Some(server) if ip.is_ipv4() => public_address(&socket, server).await,
                _ => None,
            };
            (socket, public)
        });
    }
    let mut sockets = vec![];
    while let Some(Ok((socket, public))) = asking.join_next().await {
        let here = socket.local_addr()?;
        rtc.add_local_candidate(Candidate::host(here, "udp")?);
        if let Some(public) = public.filter(|p| *p != here) {
            rtc.add_local_candidate(Candidate::server_reflexive(public, here, "udp")?);
        }
        sockets.push(Arc::new(socket));
    }
    ensure!(!sockets.is_empty(), "No network");
    Ok(sockets)
}
/// What a call asks of an open channel.
pub(super) enum Order {
    /// Add a voice: the browser's new description, whom to give what is heard,
    /// and where the answer goes.
    Voice(String, Arc<voice::Voice>, oneshot::Sender<Result<String>>),
    /// Say this: its number and the Opus bytes.
    Say(u32, Vec<u8>),
}
fn add_voice(rtc: &mut Rtc, offer: &str) -> Result<String> {
    let offer = SdpOffer::from_sdp_string(offer)?;
    Ok(rtc.sdp_api().accept_offer(offer)?.to_sdp_string())
}
/// Run the channel until it closes, passing packets between it and iroh.
async fn carry(
    direct: &Direct,
    id: EndpointId,
    mut rtc: Rtc,
    sockets: Vec<Arc<UdpSocket>>,
    mut orders: mpsc::Receiver<Order>,
    opened: impl Fn(),
) -> Result<()> {
    let (arrived, mut packets) = mpsc::channel(1024);
    let mut readers = JoinSet::new();
    let mut by_address = BTreeMap::new();
    for socket in sockets {
        let here = socket.local_addr()?;
        by_address.insert(here, socket.clone());
        let arrived = arrived.clone();
        readers.spawn(async move {
            let mut buf = vec![0; 2048];
            loop {
                match socket.recv_from(&mut buf).await {
                    Ok((n, from)) => {
                        if arrived.send((here, from, buf[..n].to_vec())).await.is_err() {
                            return;
                        }
                    }
                    // Windows reports a refused earlier packet here.
                    Err(_) => sleep(Duration::from_millis(20)).await,
                }
            }
        });
    }
    // Without a first tick it only answers, and never calls the phone itself.
    rtc.handle_input(Input::Timeout(Instant::now()))?;
    let opening = tokio::time::Instant::now() + OPENING;
    let mut open: Option<(ChannelId, Link)> = None;
    // The browser keeps one place for a voice and uses it for every call.
    let mut place: Option<Mid> = None;
    let mut hears: Option<Arc<voice::Voice>> = None;
    // The browser has one clock for all calls on this channel, and throws away
    // what is older than the last it heard. So each call begins after the one
    // before it: where this one began, and the latest that was said.
    let (mut began, mut latest) = (0, 0);
    loop {
        let wake = loop {
            match rtc.poll_output()? {
                Output::Timeout(at) => break at,
                Output::Transmit(t) => {
                    if let Some(socket) = by_address.get(&t.source) {
                        // A lost packet is sent again, so a failure is not the end.
                        let _ = socket.send_to(&t.contents, t.destination).await;
                    }
                }
                Output::Event(Event::ChannelOpen(channel, _)) if open.is_none() => {
                    open = Some((channel, direct.attach(id)));
                    opened();
                }
                Output::Event(Event::ChannelData(data)) => {
                    if let Some((_, link)) = &open {
                        link.inlet().received(data.data);
                    }
                }
                Output::Event(Event::MediaAdded(m)) if m.kind == MediaKind::Audio => {
                    place = Some(m.mid);
                }
                Output::Event(Event::MediaData(m)) if Some(m.mid) == place => {
                    if let Some(voice) = &hears {
                        let at = m.time.rebase(Frequency::FORTY_EIGHT_KHZ).numer();
                        voice.take((at / voice::FRAME as u64) as u32, &m.data);
                    }
                }
                Output::Event(
                    Event::ChannelClose(_)
                    | Event::IceConnectionStateChange(IceConnectionState::Disconnected),
                ) => return Ok(()),
                Output::Event(_) => {}
            }
        };
        let is_open = open.is_some();
        tokio::select! {
            Some((here, from, bytes)) = packets.recv() => {
                if let Ok(contents) = bytes.as_slice().try_into() {
                    rtc.handle_input(Input::Receive(Instant::now(), Receive {
                        proto: Protocol::Udp,
                        source: from,
                        destination: here,
                        contents,
                    }))?;
                }
            }
            packet = async { match &mut open {
                Some((_, link)) => link.next().await,
                None => std::future::pending().await,
            }} => {
                // A newer channel to the same phone took over.
                let (Some(packet), Some((channel, _))) = (packet, &open) else { return Ok(()) };
                if let Some(mut channel) = rtc.channel(*channel) {
                    // Full means dropped, as on any network.
                    let _ = channel.write(true, &packet)?;
                }
            }
            Some(order) = orders.recv() => match order {
                Order::Voice(offer, voice, answer) => {
                    hears = Some(voice);
                    began = latest + voice::RATE as u64;
                    let _ = answer.send(add_voice(&mut rtc, &offer));
                }
                Order::Say(n, opus) => {
                    if let Some(to) = place.and_then(|mid| rtc.writer(mid)) {
                        let opus_here = |p: &&PayloadParams| p.spec().codec == Codec::Opus;
                        let pt = to.payload_params().find(opus_here).map(|p| p.pt());
                        latest = began + u64::from(n) * voice::FRAME as u64;
                        let at = MediaTime::new(latest, Frequency::FORTY_EIGHT_KHZ);
                        if let Some(pt) = pt {
                            // Before the channel has agreed on keys it is dropped.
                            let _ = to.write(pt, Instant::now(), at, opus);
                        }
                    }
                }
            },
            _ = tokio::time::sleep_until(wake.into()) => {
                rtc.handle_input(Input::Timeout(Instant::now()))?;
            }
            _ = tokio::time::sleep_until(opening), if !is_open => {
                anyhow::bail!("The phone did not answer")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_public_address() {
        let id = [7; 12];
        let mut answer = vec![1, 1, 0, 20, 0x21, 0x12, 0xa4, 0x42];
        answer.extend(id);
        // An attribute to skip, with padding, then 203.0.113.9:4660.
        answer.extend([0x80, 0x22, 0, 3, b'a', b'b', b'c', 0]);
        answer.extend([0, 0x20, 0, 8, 0, 1, 0x12 ^ 0x21, 0x34 ^ 0x12]);
        answer.extend([203 ^ 0x21, 0x12, 113 ^ 0xa4, 9 ^ 0x42]);
        let expected = Some(([203, 0, 113, 9], 4660).into());
        assert_eq!(mapped_v4(&answer, &id), expected);
        assert_eq!(mapped_v4(&answer, &[8; 12]), None, "someone else's answer");
        for n in 0..answer.len() {
            assert_eq!(mapped_v4(&answer[..n], &id), None, "cut at {n}");
        }
    }
    #[tokio::test]
    async fn hidden_names_that_cannot_be_found_are_left_out() {
        let offer = "v=0\r\na=candidate:1 1 udp 1 not-hex.local 9 typ host\r\na=candidate:2 1 udp 1 192.0.2.1 9 typ host\r\n";
        assert_eq!(
            readable(offer).await,
            "v=0\r\na=candidate:2 1 udp 1 192.0.2.1 9 typ host\r\n"
        );
    }

    /// Plays the browser's part: offer a channel over the ordinary connection.
    async fn dial(secret: &SecretKey, direct: &Direct, computer: &Arc<Node>) -> Result<()> {
        let mut rtc = RtcConfig::new()
            .set_crypto_provider(Arc::new(str0m::crypto::from_feature_flags()))
            .build(Instant::now());
        let sockets = gather(&mut rtc, false).await?;
        let mut api = rtc.sdp_api();
        api.add_channel_with_config(str0m::channel::ChannelConfig {
            label: "bloop".into(),
            ordered: false,
            ..Default::default()
        });
        let (offer, pending) = api.apply().unwrap();
        let port = computer.endpoint.bound_sockets();
        let port = port.iter().find(|a| a.is_ipv4()).unwrap().port();
        let id = computer.endpoint.id();
        let to = EndpointAddr::new(id).with_ip_addr(([127, 0, 0, 1], port).into());
        let ordinary = Endpoint::builder(presets::Minimal)
            .secret_key(secret.clone())
            .bind()
            .await?;
        let c = ordinary.connect(to, DIRECT_ALPN).await?;
        let (mut s, mut r) = c.open_bi().await?;
        put(&mut s, offer.to_sdp_string().as_bytes()).await?;
        let answer = String::from_utf8(take(&mut r).await?)?;
        c.close(0u32.into(), b"");
        ordinary.close().await;
        let answer = str0m::change::SdpAnswer::from_sdp_string(&answer)?;
        rtc.sdp_api().accept_answer(pending, answer)?;
        let direct = direct.clone();
        tokio::spawn(
            async move { carry(&direct, id, rtc, sockets, mpsc::channel(1).1, || ()).await },
        );
        Ok(())
    }
    #[tokio::test]
    async fn only_saved_phones_get_a_channel_and_it_carries_bloop() {
        let dir = tempfile::tempdir().unwrap();
        let bind = |name: &str, offline| {
            Node::bind(dir.path().join(name), dir.path().join("out"), offline)
        };
        let (computer, _) = bind("c", false).await.unwrap();
        let secret = SecretKey::generate();
        let (me, id) = (secret.public(), computer.endpoint.id());
        let direct = Direct::default();
        // Like a browser, this endpoint has no network of its own.
        let phone = Endpoint::builder(presets::Minimal)
            .secret_key(secret.clone())
            .clear_ip_transports()
            .add_custom_transport(Arc::new(direct.clone()))
            .bind()
            .await
            .unwrap();
        assert!(dial(&secret, &direct, &computer).await.is_err(), "stranger");
        computer.known.lock().unwrap().push(me.to_string());
        computer.blocked.lock().unwrap().push(me.to_string());
        assert!(dial(&secret, &direct, &computer).await.is_err(), "blocked");
        computer.blocked.lock().unwrap().clear();
        assert!(computer.direct.route(me).is_none());

        // Saved, but this computer uses the local network only.
        let (local, _) = bind("local", true).await.unwrap();
        local.known.lock().unwrap().push(me.to_string());
        assert!(dial(&secret, &direct, &local).await.is_err(), "local only");
        local.endpoint.close().await;

        dial(&secret, &direct, &computer).await.unwrap();
        let opened = async {
            while direct.route(id).is_none() || computer.direct.route(me).is_none() {
                sleep(Duration::from_millis(20)).await;
            }
        };
        timeout(Duration::from_secs(15), opened).await.unwrap();
        let mut to = EndpointAddr::new(id);
        to.addrs.extend(direct.route(id));
        let connect = phone.connect(to, PRESENCE_ALPN);
        let c = timeout(Duration::from_secs(10), connect).await;
        let c = c.unwrap().unwrap();
        assert_eq!(c.remote_id(), id);
        c.close(0u32.into(), b"");
        phone.close().await;
        computer.endpoint.close().await;
    }

    /// A phone's firewall lets packets in only from an address it has written
    /// to, and so does the computer's. Neither may wait for the other.
    #[tokio::test]
    async fn the_computer_calls_a_phone_that_has_not_called_yet() {
        let config =
            || RtcConfig::new().set_crypto_provider(Arc::new(str0m::crypto::from_feature_flags()));
        let (mut phone, mut computer) = (
            config().build(Instant::now()),
            config().build(Instant::now()),
        );
        let quiet = gather(&mut phone, false).await.unwrap();
        let mut api = phone.sdp_api();
        api.add_channel("bloop".into());
        let (offer, _) = api.apply().unwrap();
        let sockets = gather(&mut computer, false).await.unwrap();
        computer.sdp_api().accept_offer(offer).unwrap();
        let id = SecretKey::generate().public();
        let calling = tokio::spawn(async move {
            let none = mpsc::channel(1).1;
            carry(&Direct::default(), id, computer, sockets, none, || ()).await
        });
        let mut buf = [0; 2048];
        let heard = timeout(Duration::from_secs(5), quiet[0].recv_from(&mut buf)).await;
        calling.abort();
        let (n, _) = heard.expect("the computer never called").unwrap();
        assert!(
            n >= 20 && buf[4..8] == [0x21, 0x12, 0xa4, 0x42],
            "a STUN call"
        );
    }
}
