//! LAN Boost (H5): fast, end-to-end encrypted files between this computer and a phone that has
//! only a browser, when the usual route is a slow relay (eduroam and other networks that keep
//! devices apart). This computer starts its Nearby network (the Wi-Fi Direct access point) and
//! serves a tiny web app over plain HTTP on it, plus on the shared Wi-Fi in case that one lets
//! devices see each other. The phone joins the network (Wi-Fi QR code), opens the link (second
//! QR code), and the two send files at Wi-Fi speed.
//!
//! The link is `http://<address>:<port>/#<secret>`. The secret never reaches the network: the
//! browser keeps the fragment, derives the API token and each transfer's key from it (HKDF, in
//! plain JS, since an `http://` page has no `crypto.subtle`), and seals and opens every frame with
//! the file layer's WebAssembly. Plain HTTP means no self-signed certificate for Safari to refuse.

pub mod addr;
mod http;
mod inbound;
pub mod keys;
pub mod outbound;
pub mod server;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use self::addr::Picked;
use self::keys::BoostSecret;
use self::outbound::Outbound;
use self::server::{Assets, BoostEmit, SaveDir, Shared};
use super::Listen;
use super::nearby::NearbySwitch;

/// How long the access point's address gets to show up.
const ADDRESS_WAIT: Duration = Duration::from_secs(6);

/// What the webview shows: the two QR codes and the links.
#[derive(Serialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BoostView {
    pub on: bool,
    /// The Nearby network, when it is up: its name, password and Wi-Fi QR text.
    pub ssid: Option<String>,
    pub password: Option<String>,
    pub wifi: Option<String>,
    /// The link on the Nearby network (or on loopback, in tests).
    pub link: Option<String>,
    /// The link on the shared Wi-Fi, for networks that let devices see each other.
    pub lan: Option<String>,
    /// Why the Nearby network is missing, if it is.
    pub note: Option<String>,
}

/// What an offer to the phone holds.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BoostOffer {
    pub bytes: u64,
}

struct Running {
    view: BoostView,
    shared: Arc<Shared>,
    tasks: Vec<JoinHandle<()>>,
    /// Boost started the access point, so it takes it down again.
    started_point: bool,
}

pub struct Boost {
    switch: Arc<NearbySwitch>,
    /// True while a Nearby link is hosting on the access point (then Boost leaves it up).
    point_in_use: Box<dyn Fn() -> bool + Send + Sync>,
    assets: Assets,
    save_dir: SaveDir,
    emit: BoostEmit,
    listen: Listen,
    running: tokio::sync::Mutex<Option<Running>>,
}

impl Boost {
    pub fn new(
        switch: Arc<NearbySwitch>,
        point_in_use: Box<dyn Fn() -> bool + Send + Sync>,
        assets: Assets,
        save_dir: SaveDir,
        emit: BoostEmit,
        listen: Listen,
    ) -> Self {
        Self { switch, point_in_use, assets, save_dir, emit, listen, running: tokio::sync::Mutex::new(None) }
    }

    pub async fn view(&self) -> BoostView {
        self.running.lock().await.as_ref().map(|r| r.view.clone()).unwrap_or_default()
    }

    /// Starts Boost (or shows the running one): the access point if this system has one, then
    /// a listener on each picked address, all on one port.
    pub async fn start(&self) -> Result<BoostView, String> {
        let mut running = self.running.lock().await;
        if let Some(r) = running.as_ref() {
            return Ok(r.view.clone());
        }
        let secret = BoostSecret::generate()?;
        let mut view = BoostView { on: true, ..BoostView::default() };
        let mut started_point = false;
        let picked = match self.listen {
            Listen::Loopback => Picked { nearby: Some(Ipv4Addr::LOCALHOST), lan: None },
            Listen::Network => {
                let was_up = self.switch.status().on;
                let switch = self.switch.clone();
                match tokio::task::spawn_blocking(move || switch.start()).await.map_err(|e| e.to_string())? {
                    Ok(network) => {
                        started_point = !was_up;
                        view.wifi = Some(wifi_qr(network.ssid.as_deref().unwrap_or(""), network.password.as_deref().unwrap_or("")));
                        (view.ssid, view.password) = (network.ssid, network.password);
                    }
                    Err(e) => view.note = Some(e),
                }
                settled_addresses(view.ssid.is_some()).await
            }
        };
        let listeners = match bind([picked.nearby, picked.lan].into_iter().flatten().collect()).await {
            Ok(listeners) => listeners,
            Err(e) => {
                self.release_point(started_point).await;
                return Err(e);
            }
        };
        let fragment = secret.fragment();
        let link = |ip: Option<Ipv4Addr>| {
            let addr = listeners.iter().map(|(_, a)| *a).find(|a| Some(a.ip()) == ip.map(IpAddr::V4))?;
            Some(format!("http://{addr}/#{fragment}"))
        };
        (view.link, view.lan) = (link(picked.nearby), link(picked.lan));
        let shared = Shared::new(secret, self.assets.clone(), self.save_dir.clone(), self.emit.clone());
        let tasks = listeners.into_iter().map(|(listener, _)| tokio::spawn(server::serve(listener, shared.clone()))).collect();
        *running = Some(Running { view: view.clone(), shared, tasks, started_point });
        Ok(view)
    }

    /// Stops Boost: every connection ends, unfinished uploads are deleted, and the access point
    /// goes down if Boost started it and no Nearby link uses it.
    pub async fn stop(&self) -> Result<BoostView, String> {
        let Some(running) = self.running.lock().await.take() else { return Ok(BoostView::default()) };
        for task in running.tasks {
            task.abort();
        }
        let shared = running.shared;
        tokio::task::spawn_blocking(move || shared.discard()).await.map_err(|e| e.to_string())?;
        self.release_point(running.started_point).await;
        Ok(BoostView::default())
    }

    /// Offers picked `paths` to the phone, in place of any earlier offer.
    pub async fn offer(&self, paths: Vec<PathBuf>) -> Result<BoostOffer, String> {
        let shared = self.running.lock().await.as_ref().map(|r| r.shared.clone()).ok_or("Boost is off")?;
        tokio::task::spawn_blocking(move || {
            let outbound = Outbound::offer(shared.secret(), &paths)?;
            let offer = BoostOffer { bytes: outbound.bytes };
            shared.set_offer(outbound);
            Ok(offer)
        })
        .await
        .map_err(|e| e.to_string())?
    }

    async fn release_point(&self, started: bool) {
        if started && !(self.point_in_use)() {
            let switch = self.switch.clone();
            let _ = tokio::task::spawn_blocking(move || switch.stop()).await;
        }
    }
}

/// The picked addresses once the access point's has appeared (or after [`ADDRESS_WAIT`]).
async fn settled_addresses(want_nearby: bool) -> Picked {
    let deadline = Instant::now() + ADDRESS_WAIT;
    loop {
        let picked = tokio::task::spawn_blocking(|| addr::pick(&addr::adapters())).await.unwrap_or_default();
        if !want_nearby || picked.nearby.is_some() || Instant::now() >= deadline {
            return picked;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

/// One listener per address, each bound to exactly that address, all on one port if it is free
/// on every one of them.
pub async fn bind(ips: Vec<Ipv4Addr>) -> Result<Vec<(TcpListener, SocketAddr)>, String> {
    let mut listeners = Vec::new();
    let mut port = 0;
    for ip in ips {
        let listener = match TcpListener::bind((ip, port)).await {
            Ok(listener) => listener,
            Err(_) if port != 0 => match TcpListener::bind((ip, 0)).await {
                Ok(listener) => listener,
                Err(_) => continue,
            },
            Err(_) => continue,
        };
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        port = addr.port();
        listeners.push((listener, addr));
    }
    if listeners.is_empty() {
        return Err("no network to boost on: join a Wi-Fi network, or use a computer that can make a Nearby network".into());
    }
    Ok(listeners)
}

/// The text of a Wi-Fi QR code (the format phone cameras join from).
pub fn wifi_qr(ssid: &str, password: &str) -> String {
    let escape = |s: &str| s.chars().fold(String::new(), |mut out, c| {
        if matches!(c, '\\' | ';' | ',' | ':' | '"') {
            out.push('\\');
        }
        out.push(c);
        out
    });
    format!("WIFI:T:WPA;S:{};P:{};;", escape(ssid), escape(password))
}

#[cfg(test)]
mod tests;
