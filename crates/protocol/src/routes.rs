//! Device codes: who a device is and where it may be reached.
use crate::browser::browser_relay;
use anyhow::{Context as _, Result, ensure};
use iroh::{EndpointAddr, EndpointId, TransportAddr};

pub fn fingerprint(id: EndpointId) -> String {
    let k = id.to_string().to_uppercase();
    format!("{} {} {} {}", &k[..4], &k[4..8], &k[8..12], &k[12..16])
}
/// The owner's own relays, fixed when Bloop is built: a comma-separated list
/// of `https://` addresses in `BLOOP_RELAYS`. Unset means none, and Bloop
/// behaves exactly as before. Desktop and phone both read this one list.
const BUILT_IN_RELAYS: &str = match option_env!("BLOOP_RELAYS") {
    Some(list) => list,
    None => "",
};
/// At most this many own relays are used; a device code carries four.
pub const MAX_BLOOP_RELAYS: usize = 4;

/// Read a relay list. Only `https://` addresses count, each once, and none of
/// the public ones (they are the fallback anyway). Anything else is skipped:
/// a bad entry must not stop Bloop from starting.
pub fn parse_relay_list(list: &str) -> Vec<iroh::RelayUrl> {
    let mut out: Vec<iroh::RelayUrl> = Vec::new();
    for entry in list.split([',', ' ', '\n', '\t']) {
        let entry = entry.trim();
        if entry.len() > 255 || !entry.to_ascii_lowercase().starts_with("https://") {
            continue;
        }
        let Ok(url) = entry.parse::<iroh::RelayUrl>() else {
            continue;
        };
        if out.iter().any(|r| same_relay(r, &url)) || is_public_relay(&url) {
            continue;
        }
        out.push(url);
        if out.len() == MAX_BLOOP_RELAYS {
            break;
        }
    }
    out
}
/// The relays this build lists (`BLOOP_RELAYS`), parsed once.
fn built_in_relays() -> &'static std::sync::Arc<[iroh::RelayUrl]> {
    static RELAYS: std::sync::OnceLock<std::sync::Arc<[iroh::RelayUrl]>> =
        std::sync::OnceLock::new();
    RELAYS.get_or_init(|| parse_relay_list(BUILT_IN_RELAYS).into())
}
/// The personal relay the owner typed into Settings on this device, if any.
/// Only this device's own settings set it (see [`use_personal_relay`]); a
/// relay another device names is never taken from it.
static PERSONAL: std::sync::RwLock<Option<std::sync::Arc<[iroh::RelayUrl]>>> =
    std::sync::RwLock::new(None);
/// Bloop's own relays, in the order they are tried: the personal relay chosen
/// in Settings when there is one, else the ones this build lists.
pub fn bloop_relays() -> std::sync::Arc<[iroh::RelayUrl]> {
    let chosen = PERSONAL.read().unwrap_or_else(|e| e.into_inner()).clone();
    chosen.unwrap_or_else(|| built_in_relays().clone())
}
/// Is this one of the owner's relays (fast), rather than a shared public one?
pub fn is_bloop_relay(relay: &iroh::RelayUrl) -> bool {
    bloop_relays().iter().any(|r| same_relay(r, relay))
}
/// Do these name one relay? Browsers leave out the final dot of its name.
fn same_relay(a: &iroh::RelayUrl, b: &iroh::RelayUrl) -> bool {
    a == b || browser_relay(a) == browser_relay(b)
}
/// This relay exactly as this build lists it, or `None` for one it does not.
/// Only that form is kept or sent on, so a device never holds two connections
/// to one relay, and 0.4.2, which compares names exactly, reads every code.
pub fn listed_relay(relay: &iroh::RelayUrl) -> Option<iroh::RelayUrl> {
    let own = bloop_relays()
        .iter()
        .find(|r| same_relay(r, relay))
        .cloned();
    own.or_else(|| listed_public(relay))
}
fn listed_public(relay: &iroh::RelayUrl) -> Option<iroh::RelayUrl> {
    let public: Vec<iroh::RelayUrl> = iroh::endpoint::default_relay_mode().relay_map().urls();
    public.into_iter().find(|r| same_relay(r, relay))
}
/// Longest personal relay address Settings accepts.
pub const MAX_RELAY_ADDRESS: usize = 255;
/// Check a personal relay address typed into Settings. Empty clears it (the
/// build's list applies again). Otherwise exactly one `https://` address that
/// is not a shared public relay. Returns the address as it is stored.
///
/// No password or token is kept: the relay admits devices by their identity
/// (its `[access]` allowlist), so there is no secret to store or leak.
pub fn personal_relay_choice(input: &str) -> Result<String> {
    let input = input.trim();
    if input.is_empty() {
        return Ok(String::new());
    }
    ensure!(
        input.len() <= MAX_RELAY_ADDRESS,
        "That relay address is too long"
    );
    ensure!(
        !input.contains([',', ' ', '\n', '\t']),
        "Enter one relay address"
    );
    ensure!(
        input.to_ascii_lowercase().starts_with("https://"),
        "Enter an address starting with https://"
    );
    let url: iroh::RelayUrl = input
        .parse()
        .map_err(|_| anyhow::anyhow!("That is not a relay address"))?;
    ensure!(
        !is_public_relay(&url),
        "That is a shared public relay; Bloop already uses those as the fallback"
    );
    Ok(url.to_string())
}
/// The relays in use for a stored choice: the chosen relay alone, or the
/// build's list when nothing usable is stored. A stored value that no longer
/// reads (edited by hand) falls back to the build's list rather than failing.
pub fn relays_for_choice(stored: &str, built_in: &[iroh::RelayUrl]) -> Vec<iroh::RelayUrl> {
    match personal_relay_choice(stored) {
        Ok(chosen) if !chosen.is_empty() => parse_relay_list(&chosen),
        _ => built_in.to_vec(),
    }
}
/// Use the personal relay stored in this device's settings from now on.
/// Call before the endpoint starts, and restart it after a change, so the
/// home relay and the relays tried agree. Returns the relays now in use.
pub fn use_personal_relay(stored: &str) -> std::sync::Arc<[iroh::RelayUrl]> {
    let built_in = built_in_relays();
    let next: Option<std::sync::Arc<[iroh::RelayUrl]>> = match personal_relay_choice(stored) {
        Ok(chosen) if !chosen.is_empty() => Some(relays_for_choice(&chosen, built_in).into()),
        _ => None,
    };
    *PERSONAL.write().unwrap_or_else(|e| e.into_inner()) = next;
    bloop_relays()
}
fn is_public_relay(relay: &iroh::RelayUrl) -> bool {
    listed_public(relay).is_some()
}
/// Every relay a Bloop device can be waiting on: Bloop's own first, then the
/// public ones as the fallback. There are only a few, so a device can be
/// reached by asking each, even on networks that filter the address lookup
/// service.
pub fn public_relays() -> Vec<TransportAddr> {
    let public: Vec<iroh::RelayUrl> = iroh::endpoint::default_relay_mode().relay_map().urls();
    order_relays(&bloop_relays(), public)
}
fn order_relays(own: &[iroh::RelayUrl], public: Vec<iroh::RelayUrl>) -> Vec<TransportAddr> {
    own.iter()
        .cloned()
        .chain(public.into_iter().filter(|r| !own.contains(r)))
        .map(TransportAddr::Relay)
        .collect()
}
/// The relay a device waits on to be reached when no direct path exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Home {
    /// Internet help is off: no relay at all.
    None,
    /// The owner's relays this build lists. Fast, and only for devices on
    /// the relay's allowlist.
    Own,
    /// The shared public relays, because this build lists none of its own.
    Public,
    /// The shared public relays, because the owner's relay could not be
    /// reached (down, blocked, or this device is not on its allowlist).
    Fallback,
}
impl Home {
    /// The name the windows read.
    pub fn as_str(self) -> &'static str {
        match self {
            Home::None => "none",
            Home::Own => "own",
            Home::Public => "public",
            Home::Fallback => "fallback",
        }
    }
}
/// How long a device waits for its own relay at start before it waits on
/// the public ones instead.
pub const OWN_HOME_WAIT: std::time::Duration = std::time::Duration::from_secs(8);
/// The home to try first: the owner's relay when this build lists one.
pub fn first_home(own: &[iroh::RelayUrl], offline: bool) -> Home {
    if offline {
        Home::None
    } else if own.is_empty() {
        Home::Public
    } else {
        Home::Own
    }
}
/// The home after trying: the owner's relay is kept only if it answered.
/// Every other choice stays as it was.
pub fn settle_home(tried: Home, reached: bool) -> Home {
    match (tried, reached) {
        (Home::Own, false) => Home::Fallback,
        (home, _) => home,
    }
}
/// How long the owner's relay may stay unreachable while Bloop runs before
/// the device waits on the public relays instead. Long enough that a brief
/// network change (Wi-Fi to cable, a sleeping laptop waking) does not move it.
pub const OWN_DROP_WAIT: std::time::Duration = std::time::Duration::from_secs(45);
/// Watches the owner's relay after start. It reports when the device should
/// move to the public relays: the home is the owner's relay, it has not been
/// connected for [`OWN_DROP_WAIT`], and nothing is moving or waiting for an
/// answer right now (moving the device restarts its connections). A transfer
/// in progress only delays the move; the drop time is kept.
#[derive(Debug, Default, Clone, Copy)]
pub struct HomeWatch {
    lost_since: Option<std::time::Instant>,
}
impl HomeWatch {
    pub fn observe(
        &mut self,
        home: Home,
        connected: bool,
        busy: bool,
        now: std::time::Instant,
    ) -> bool {
        if home != Home::Own || connected {
            self.lost_since = None;
            return false;
        }
        let since = *self.lost_since.get_or_insert(now);
        !busy && now.saturating_duration_since(since) >= OWN_DROP_WAIT
    }
    /// Since when the owner's relay has been unreachable, if it is.
    pub fn lost_since(&self) -> Option<std::time::Instant> {
        self.lost_since
    }
}
/// How long a device on [`Home::Fallback`] waits before it first asks the
/// owner's relay again. A restart is no longer needed to go back to it.
pub const OWN_RETRY_FIRST: std::time::Duration = std::time::Duration::from_secs(60);
/// The longest wait between two asks: each unanswered ask doubles the wait up
/// to this, so a relay that is down for good (or a device left off its
/// allowlist) costs one short connection attempt every half hour at most.
pub const OWN_RETRY_MAX: std::time::Duration = std::time::Duration::from_secs(30 * 60);
/// Brings a device back to the owner's relay once it answers again. Only a
/// device waiting on the public relays because the owner's relay was not
/// reached ([`Home::Fallback`]) ever asks; every other home resets it. Asking
/// waits while something is moving or a person is being asked, and moving
/// back follows the same rule as moving away ([`blocks_home_move`]).
#[derive(Debug, Default, Clone, Copy)]
pub struct OwnRetry {
    next: Option<std::time::Instant>,
    wait: std::time::Duration,
}
impl OwnRetry {
    /// Should the device ask the owner's relay now?
    pub fn due(&mut self, home: Home, busy: bool, now: std::time::Instant) -> bool {
        if home != Home::Fallback {
            *self = Self::default();
            return false;
        }
        if self.next.is_none() {
            self.wait = OWN_RETRY_FIRST;
            self.next = Some(now + OWN_RETRY_FIRST);
        }
        !busy && self.next.is_some_and(|t| now >= t)
    }
    /// The relay did not answer, or the device could not settle on it: wait
    /// twice as long as last time, up to [`OWN_RETRY_MAX`].
    pub fn missed(&mut self, now: std::time::Instant) {
        self.wait = (self.wait * 2).clamp(OWN_RETRY_FIRST, OWN_RETRY_MAX);
        self.next = Some(now + self.wait);
    }
    /// The relay answered but something began meanwhile: ask again after the
    /// first wait, without counting it as unanswered.
    pub fn soon(&mut self, now: std::time::Instant) {
        self.wait = OWN_RETRY_FIRST;
        self.next = Some(now + OWN_RETRY_FIRST);
    }
    /// When the next ask is due, if one is planned.
    pub fn next_ask(&self) -> Option<std::time::Instant> {
        self.next
    }
}
/// Transfer states during which the device must not restart its connections:
/// files are moving, being held, or a person is being asked. Waiting shares,
/// queued, paused and reconnecting transfers are saved and resume by
/// themselves after a restart.
pub fn blocks_home_move(state: &str) -> bool {
    matches!(state, "Transferring" | "Receiving" | "Holding" | "Request")
}
/// The relays an endpoint waits on for a home. Only the owner's relays for
/// [`Home::Own`], so the device's home is one of them rather than whichever
/// public relay answers fastest. `None` keeps the preset's public relays.
/// Dialing other devices still tries every relay in [`public_relays`].
pub fn home_relay_mode(home: Home, own: &[iroh::RelayUrl]) -> Option<iroh::RelayMode> {
    (home == Home::Own && !own.is_empty())
        .then(|| iroh::RelayMode::Custom(own.iter().cloned().collect::<iroh::RelayMap>()))
}
/// Public identity, direct candidates and approved relay hints, never a file
/// capability. A relay is approved only because this build lists it, never
/// because another device named it.
pub fn allowed_relay(relay: &iroh::RelayUrl) -> bool {
    is_bloop_relay(relay) || is_public_relay(relay)
}
/// May a device code name this relay? Only the public ones. A reader refuses
/// a whole code over one relay its build does not list, and 0.4.2 devices
/// and builds with a different `BLOOP_RELAYS` list none of ours. Devices
/// built with this list already try our relays from `public_relays`, so
/// leaving them out loses nothing. Pairing and saved routes keep working with
/// 0.4.2 once a device waits on its own relay.
fn code_relay(relay: &iroh::RelayUrl) -> bool {
    is_public_relay(relay)
}
pub fn device_code(addr: &EndpointAddr) -> String {
    std::iter::once(addr.id.to_string())
        .chain(
            addr.ip_addrs()
                .filter(|a| direct_candidate(a))
                .take(16)
                .map(ToString::to_string),
        )
        .chain(
            addr.relay_urls()
                .filter(|r| code_relay(r))
                .filter_map(listed_public)
                .take(4)
                .map(|r| format!("relay={r}")),
        )
        .collect::<Vec<_>>()
        .join("@")
}
fn direct_candidate(a: &std::net::SocketAddr) -> bool {
    a.port() != 0
        && !a.ip().is_unspecified()
        && !a.ip().is_loopback()
        && !a.ip().is_multicast()
        && match a.ip() {
            std::net::IpAddr::V4(v) => !v.is_broadcast(),
            std::net::IpAddr::V6(v) => {
                !v.is_unicast_link_local()
                    && v.to_ipv4_mapped().is_none_or(|v| {
                        !v.is_loopback()
                            && !v.is_unspecified()
                            && !v.is_multicast()
                            && !v.is_broadcast()
                    })
            }
        }
}
pub fn parse_device(code: &str) -> Result<EndpointAddr> {
    ensure!(code.len() < 4096, "Device code too long");
    let mut parts = code.trim().split('@');
    let mut addr = EndpointAddr::new(parts.next().unwrap_or_default().parse()?);
    for (i, value) in parts.enumerate() {
        ensure!(i < 20, "Too many device addresses");
        if let Some(value) = value.strip_prefix("relay=") {
            let relay = listed_relay(&value.parse()?);
            addr = addr.with_relay_url(relay.context("Unknown Bloop relay")?);
        } else {
            let candidate = value.parse()?;
            ensure!(direct_candidate(&candidate), "Invalid direct address");
            addr = addr.with_ip_addr(candidate);
        }
    }
    Ok(addr)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn public() -> Vec<iroh::RelayUrl> {
        iroh::endpoint::default_relay_mode().relay_map().urls()
    }

    #[test]
    fn relay_list_keeps_only_https_once_and_bounded() {
        let first = public()[0].to_string();
        let list = format!(
            " https://relay.example.org , http://plain.example.org,ftp://x, not a url,\
             https://relay.example.org,{first},HTTPS://two.example.org\n\
             https://three.example.org https://four.example.org https://five.example.org"
        );
        let got: Vec<String> = parse_relay_list(&list)
            .iter()
            .map(|r| r.to_string())
            .collect();
        assert_eq!(got.len(), MAX_BLOOP_RELAYS, "{got:?}");
        assert!(got[0].starts_with("https://relay.example.org"));
        assert!(got[1].starts_with("https://two.example.org"));
        assert!(got[2].starts_with("https://three.example.org"));
        assert!(got[3].starts_with("https://four.example.org"));
        assert!(
            !got.iter()
                .any(|r| r.contains("plain") || r.contains("five"))
        );
        // The public relays are the fallback, not an own relay.
        assert!(!got.contains(&first));
        assert!(parse_relay_list("").is_empty());
        assert!(parse_relay_list(&format!("https://{}.org", "a".repeat(300))).is_empty());
    }

    #[test]
    fn own_relays_come_first_and_public_ones_stay_as_fallback() {
        let own = parse_relay_list("https://relay.example.org");
        let order = order_relays(&own, public());
        assert_eq!(order.len(), public().len() + 1);
        assert_eq!(order[0], TransportAddr::Relay(own[0].clone()));
        for (i, r) in public().into_iter().enumerate() {
            assert_eq!(order[i + 1], TransportAddr::Relay(r));
        }
        // Without own relays nothing changes from before.
        let unchanged: Vec<_> = public().into_iter().map(TransportAddr::Relay).collect();
        assert_eq!(order_relays(&[], public()), unchanged);
    }

    #[test]
    fn the_own_relay_is_the_home_and_public_relays_stay_the_fallback() {
        let own = parse_relay_list("https://relay.example.org,https://two.example.org");
        // Internet help off: no relay, whatever the build lists.
        assert_eq!(first_home(&own, true), Home::None);
        assert_eq!(first_home(&[], true), Home::None);
        // No own relay: the public ones, exactly as before.
        assert_eq!(first_home(&[], false), Home::Public);
        assert!(home_relay_mode(Home::Public, &own).is_none());
        // An own relay is tried as the home first, and only it.
        assert_eq!(first_home(&own, false), Home::Own);
        let mode = home_relay_mode(Home::Own, &own).unwrap();
        let waits: Vec<iroh::RelayUrl> = mode.relay_map().urls();
        assert_eq!(waits.len(), own.len());
        for r in &own {
            assert!(waits.contains(r), "{waits:?}");
        }
        for r in public() {
            assert!(!mode.relay_map().contains(&r));
        }
        assert!(home_relay_mode(Home::Own, &[]).is_none());
        // Reached: kept. Not reached: the public relays take over.
        assert_eq!(settle_home(Home::Own, true), Home::Own);
        assert_eq!(settle_home(Home::Own, false), Home::Fallback);
        assert!(home_relay_mode(Home::Fallback, &own).is_none());
        // Nothing else changes after trying.
        for h in [Home::None, Home::Public, Home::Fallback] {
            assert_eq!(settle_home(h, false), h);
            assert_eq!(settle_home(h, true), h);
        }
        assert_eq!(
            [Home::None, Home::Own, Home::Public, Home::Fallback].map(Home::as_str),
            ["none", "own", "public", "fallback"]
        );
        assert!(OWN_HOME_WAIT <= std::time::Duration::from_secs(10));
    }

    #[test]
    fn a_dropped_own_relay_moves_the_device_only_after_a_while_and_when_idle() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let mut w = HomeWatch::default();
        // Connected: nothing to do.
        assert!(!w.observe(Home::Own, true, false, t0));
        assert!(w.lost_since().is_none());
        // Dropped: wait, keeping the time of the drop.
        assert!(!w.observe(Home::Own, false, false, t0));
        assert_eq!(w.lost_since(), Some(t0));
        assert!(!w.observe(
            Home::Own,
            false,
            false,
            t0 + OWN_DROP_WAIT - Duration::from_secs(1)
        ));
        // A brief blip that recovers starts the wait again.
        assert!(!w.observe(Home::Own, true, false, t0 + Duration::from_secs(10)));
        assert!(w.lost_since().is_none());
        let t1 = t0 + Duration::from_secs(20);
        assert!(!w.observe(Home::Own, false, false, t1));
        // Long enough, but a transfer is moving: not yet, and the drop time stays.
        assert!(!w.observe(Home::Own, false, true, t1 + OWN_DROP_WAIT));
        assert_eq!(w.lost_since(), Some(t1));
        // Idle again: move now, without another full wait.
        assert!(w.observe(
            Home::Own,
            false,
            false,
            t1 + OWN_DROP_WAIT + Duration::from_secs(1)
        ));
        // Any other home never moves, however long it is disconnected.
        for h in [Home::None, Home::Public, Home::Fallback] {
            let mut w = HomeWatch::default();
            assert!(!w.observe(h, false, false, t0));
            assert!(!w.observe(h, false, false, t0 + OWN_DROP_WAIT * 10));
            assert!(w.lost_since().is_none());
        }
        assert!(OWN_DROP_WAIT > OWN_HOME_WAIT);
        for s in ["Transferring", "Receiving", "Holding", "Request"] {
            assert!(blocks_home_move(s), "{s}");
        }
        for s in [
            "Sharing",
            "Queued",
            "Paused",
            "Reconnecting",
            "Complete",
            "Held",
            "Failed",
        ] {
            assert!(!blocks_home_move(s), "{s}");
        }
    }

    #[test]
    fn a_fallback_device_asks_its_own_relay_again_with_growing_waits() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let mut r = OwnRetry::default();
        // Only a fallback device ever asks.
        for h in [Home::None, Home::Own, Home::Public] {
            assert!(!r.due(h, false, t0));
            assert!(!r.due(h, false, t0 + OWN_RETRY_MAX * 10));
            assert!(r.next_ask().is_none(), "{h:?}");
        }
        // The first ask waits a while after falling back.
        assert!(!r.due(Home::Fallback, false, t0));
        assert_eq!(r.next_ask(), Some(t0 + OWN_RETRY_FIRST));
        assert!(!r.due(
            Home::Fallback,
            false,
            t0 + OWN_RETRY_FIRST - Duration::from_secs(1)
        ));
        // Due, but a transfer is moving: not now, and the plan stays.
        assert!(!r.due(Home::Fallback, true, t0 + OWN_RETRY_FIRST));
        assert_eq!(r.next_ask(), Some(t0 + OWN_RETRY_FIRST));
        let t1 = t0 + OWN_RETRY_FIRST;
        assert!(r.due(Home::Fallback, false, t1));
        // Unanswered: twice the wait each time, never more than the cap.
        r.missed(t1);
        assert_eq!(r.next_ask(), Some(t1 + OWN_RETRY_FIRST * 2));
        assert!(!r.due(Home::Fallback, false, t1 + OWN_RETRY_FIRST));
        r.missed(t1);
        assert_eq!(r.next_ask(), Some(t1 + OWN_RETRY_FIRST * 4));
        for _ in 0..20 {
            r.missed(t1);
        }
        assert_eq!(r.next_ask(), Some(t1 + OWN_RETRY_MAX));
        // Answered but busy meanwhile: back to the first wait.
        r.soon(t1);
        assert_eq!(r.next_ask(), Some(t1 + OWN_RETRY_FIRST));
        r.missed(t1);
        assert_eq!(r.next_ask(), Some(t1 + OWN_RETRY_FIRST * 2));
        // Back on the own relay, or offline: forget everything.
        assert!(!r.due(Home::Own, false, t1));
        assert!(r.next_ask().is_none());
        assert!(!r.due(Home::Fallback, false, t1));
        assert_eq!(r.next_ask(), Some(t1 + OWN_RETRY_FIRST));
        assert!(!r.due(Home::None, false, t1 + OWN_RETRY_MAX));
        assert!(r.next_ask().is_none());
        // The first ask never comes sooner than moving away would.
        assert!(OWN_RETRY_FIRST > OWN_DROP_WAIT);
        assert!(OWN_RETRY_MAX > OWN_RETRY_FIRST);
    }

    #[test]
    fn a_relay_is_approved_by_this_build_not_by_a_device_code() {
        // This build lists no own relay, so a stranger's relay is refused...
        if bloop_relays().is_empty() {
            let id = iroh::SecretKey::generate().public();
            assert!(parse_device(&format!("{id}@relay=https://relay.example.org")).is_err());
            assert!(!allowed_relay(
                &"https://relay.example.org".parse().unwrap()
            ));
        }
        // ...and every public relay and every listed own relay is accepted.
        for r in public().iter().chain(bloop_relays().iter()) {
            assert!(allowed_relay(r));
        }
        assert_eq!(public_relays().len(), bloop_relays().len() + public().len());
    }

    #[test]
    fn device_codes_name_only_relays_every_reader_accepts() {
        let id = iroh::SecretKey::generate().public();
        let own: iroh::RelayUrl = "https://relay.example.org".parse().unwrap();
        let first = public()[0].clone();
        let addr = EndpointAddr::new(id)
            .with_relay_url(own.clone())
            .with_relay_url(first.clone())
            .with_ip_addr("128.119.10.20:4567".parse().unwrap());
        let code = device_code(&addr);
        assert!(!code.contains("relay.example.org"), "{code}");
        // Read as a 0.4.2 device would: every relay named must be public.
        for part in code.split('@').skip(1) {
            if let Some(r) = part.strip_prefix("relay=") {
                assert!(public().contains(&r.parse().unwrap()), "{code}");
            }
        }
        let back = parse_device(&code).unwrap();
        assert_eq!(back.relay_urls().cloned().collect::<Vec<_>>(), vec![first]);
        assert_eq!(back.ip_addrs().count(), 1);
        // A device waiting only on its own relay gives a code without one,
        // which every reader accepts; peers reach it through `public_relays`.
        let own_home = EndpointAddr::new(id).with_relay_url(own);
        assert_eq!(device_code(&own_home), id.to_string());
        assert_eq!(parse_device(&device_code(&own_home)).unwrap().id, id);
        // The relays this build lists are never written into a code either.
        for r in bloop_relays().iter() {
            assert!(!code_relay(r));
        }
    }

    #[test]
    fn a_personal_relay_choice_takes_one_https_address_and_never_a_public_one() {
        // Empty clears the choice.
        assert_eq!(personal_relay_choice("").unwrap(), "");
        assert_eq!(personal_relay_choice("   ").unwrap(), "");
        // One https address, stored in its parsed form.
        let got = personal_relay_choice("  https://relay.example.org  ").unwrap();
        assert!(got.starts_with("https://relay.example.org"), "{got}");
        assert_eq!(personal_relay_choice(&got).unwrap(), got);
        assert!(personal_relay_choice("HTTPS://relay.example.org").is_ok());
        // Refused, each with its own reason.
        let why = |s: &str| personal_relay_choice(s).unwrap_err().to_string();
        assert!(why("http://relay.example.org").contains("https://"));
        assert!(why("relay.example.org").contains("https://"));
        assert!(why("https://a.example.org,https://b.example.org").contains("one"));
        assert!(why("https://a.example.org https://b.example.org").contains("one"));
        assert!(why(&format!("https://{}.org", "a".repeat(300))).contains("too long"));
        assert!(why(&public()[0].to_string()).contains("public"));
        assert!(personal_relay_choice("https://").is_err());
    }

    #[test]
    fn a_stored_choice_replaces_the_build_list_and_a_bad_one_falls_back_to_it() {
        let built = parse_relay_list("https://built.example.org");
        // Nothing chosen: the build's list, unchanged (also when it is empty).
        assert_eq!(relays_for_choice("", &built), built);
        assert!(relays_for_choice("", &[]).is_empty());
        // A choice is the only own relay, so it is the home and tried first.
        let chosen = relays_for_choice("https://mine.example.org", &built);
        assert_eq!(chosen.len(), 1);
        assert!(
            chosen[0]
                .to_string()
                .starts_with("https://mine.example.org")
        );
        assert_eq!(first_home(&chosen, false), Home::Own);
        let order = order_relays(&chosen, public());
        assert_eq!(order[0], TransportAddr::Relay(chosen[0].clone()));
        assert_eq!(order.len(), public().len() + 1);
        // Public relays stay the fallback whatever is chosen.
        for r in public() {
            assert!(order.contains(&TransportAddr::Relay(r)));
        }
        // A settings file edited by hand never stops Bloop or adds a relay.
        for bad in [
            "http://plain.example.org",
            "nonsense",
            "https://a.org,https://b.org",
        ] {
            assert_eq!(relays_for_choice(bad, &built), built, "{bad}");
        }
        let public_choice = public()[0].to_string();
        assert_eq!(
            relays_for_choice(&public_choice, &[]),
            Vec::<iroh::RelayUrl>::new()
        );
    }

    /// Browsers wait on `relay.example.org` while computers write
    /// `relay.example.org.`; both are the same relay.
    #[test]
    fn a_relay_is_recognized_with_or_without_its_final_dot() {
        let id = iroh::SecretKey::from_bytes(&[7; 32]).public();
        let mut computer = EndpointAddr::new(id);
        let mut phone = EndpointAddr::new(id);
        for listed in public() {
            assert!(listed.host_str().unwrap().ends_with('.'), "{listed}");
            let plain: iroh::RelayUrl = listed.as_str().replace("link./", "link/").parse().unwrap();
            assert_ne!(plain, listed);
            assert!(allowed_relay(&plain) && !is_bloop_relay(&plain));
            assert!(personal_relay_choice(plain.as_str()).is_err(), "{plain}");
            assert!(parse_relay_list(plain.as_str()).is_empty());
            computer = computer.with_relay_url(listed);
            phone = phone.with_relay_url(plain);
        }
        // A phone's code names relays the way 0.4.2 knows them, exactly.
        assert_eq!(device_code(&phone), device_code(&computer));
        assert_eq!(device_code(&phone).matches("relay=").count(), 4);
        // A code read in either form gives one address per relay.
        let by_hand = format!(
            "{id}@relay={}",
            public()[0].as_str().replace("link./", "link/")
        );
        let read = parse_device(&by_hand).unwrap();
        assert_eq!(read.relay_urls().next(), Some(&public()[0]));
        // An address that only looks alike stays a stranger's.
        for other in [
            "https://n0.iroh.link",
            "https://use1-1.relay.n0.iroh.link.example.org",
            "https://use1-1.relay.n0.iroh.link:8443",
            "http://use1-1.relay.n0.iroh.link",
        ] {
            assert!(!allowed_relay(&other.parse().unwrap()), "{other}");
        }
        assert_eq!(parse_relay_list("https://a.org,https://a.org.").len(), 1);
    }
}
