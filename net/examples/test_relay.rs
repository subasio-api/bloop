//! A real iroh relay on loopback for the browser tests (item 70): browsers reach it over a plain
//! WebSocket (`ws://127.0.0.1:<port>/relay`), as they reach n0's public relays over `wss://`.
//! It speaks only relay protocol v3, so a client must sign the challenge together with this URL.
//!
//! `cargo run --example test_relay --manifest-path net/Cargo.toml -- <port>`
//! Prints `bloop test relay: http://127.0.0.1:<port>/` once it listens, and runs until killed.

use std::net::{Ipv4Addr, SocketAddr, TcpListener};

use iroh_relay::http::ProtocolVersion;
use iroh_relay::server::{RelayConfig, RelayUrls, Server, ServerConfig};

#[tokio::main(flavor = "multi_thread")]
async fn main() {
    let port: u16 = std::env::args().nth(1).and_then(|p| p.parse().ok()).unwrap_or(7449);
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port))).expect("the port is free");
    let url = format!("http://127.0.0.1:{port}/");
    let mut relay = RelayConfig::from_http_listener(listener).expect("a listening socket");
    relay.min_protocol_version = ProtocolVersion::V3;
    relay.relay_urls = Some(RelayUrls::new([url.parse().expect("a relay URL")]).expect("one relay URL"));
    let mut config = ServerConfig::default();
    config.relay = Some(relay);
    let _server = Server::spawn(config).await.expect("the relay starts");
    println!("bloop test relay: {url}");
    // Runs until the test runner ends the process.
    std::future::pending::<()>().await;
}
