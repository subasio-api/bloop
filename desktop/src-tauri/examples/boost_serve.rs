//! LAN Boost on loopback, for the browser benchmark (`e2e/bench/boost.spec.ts`): serves the built
//! Boost page from a web build's folder on 127.0.0.1 and prints `LINK <url>`; with a third
//! argument, offers that file to the page. Prints `RECEIVED <path>` for every saved upload, and
//! stops (deleting unfinished uploads) when its input closes.
//!
//! `cargo run --release --example boost_serve -- <web/dist> <save folder> [file to offer]`

use std::io::BufRead;
use std::path::PathBuf;
use std::sync::Arc;

use bloop_desktop_lib::native::Listen;
use bloop_desktop_lib::native::boost::server::{self, BoostEvent};
use bloop_desktop_lib::native::boost::Boost;
use bloop_desktop_lib::native::nearby::{AccessPoint, Credentials, NearbySwitch};

/// Loopback needs no access point.
struct NoPoint;

impl AccessPoint for NoPoint {
    fn start(&mut self, _: &Credentials) -> Result<(), String> {
        Err("loopback only".into())
    }
    fn stop(&mut self) -> Result<(), String> {
        Ok(())
    }
}

#[tokio::main]
async fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dist, save, ..] = args.as_slice() else { return Err("usage: boost_serve <web dist> <save folder> [file to offer]".into()) };
    let (dist, save) = (PathBuf::from(dist), PathBuf::from(save));
    let assets: server::Assets = Arc::new(move |name| std::fs::read(dist.join(name)).ok());
    let emit: server::BoostEmit = Arc::new(|event| {
        if let BoostEvent::Received { path, .. } = event {
            println!("RECEIVED {path}");
        }
    });
    let switch = Arc::new(NearbySwitch::new(Box::new(NoPoint)));
    let boost = Boost::new(switch, Box::new(|| false), assets, Arc::new(move || Ok(save.clone())), emit, Listen::Loopback);
    let view = boost.start().await?;
    if let Some(file) = args.get(2) {
        boost.offer(vec![PathBuf::from(file)]).await?;
    }
    println!("LINK {}", view.link.ok_or("no link")?);
    tokio::task::spawn_blocking(|| for _ in std::io::stdin().lock().lines().map_while(Result::ok) {}).await.map_err(|e| e.to_string())?;
    boost.stop().await?;
    Ok(())
}
