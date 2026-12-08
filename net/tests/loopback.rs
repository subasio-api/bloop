//! Two endpoints on this machine, no relay and no traffic beyond loopback. The port mapper
//! is off in every test, so a test run never asks the router to forward a port.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bloop_net::{ALPN, POST_QUANTUM, builder, key_exchange};
use iroh::endpoint::{Builder, Connection, PortmapperConfig};
use iroh::{Endpoint, RelayMode};
use rustls::NamedGroup;
use rustls::crypto::aws_lc_rs;

const LIMIT: Duration = Duration::from_secs(20);

/// Binds on one loopback address only.
async fn bind_on(builder: Builder, address: &str) -> Endpoint {
    builder
        .portmapper_config(PortmapperConfig::Disabled)
        .clear_ip_transports()
        .bind_addr(address)
        .expect("loopback address")
        .bind()
        .await
        .expect("endpoint binds")
}

async fn bind(builder: Builder) -> Endpoint {
    bind_on(builder, "127.0.0.1:0").await
}

/// Connects `client` to `server`, echoes a message, and returns each side's connection.
async fn echo(server: &Endpoint, client: &Endpoint) -> (Connection, Connection) {
    let accept = {
        let server = server.clone();
        tokio::spawn(async move {
            let conn = server.accept().await.expect("incoming").await.expect("accepted");
            let (mut send, mut recv) = conn.accept_bi().await.expect("stream");
            let message = recv.read_to_end(1024).await.expect("read");
            send.write_all(&message).await.expect("write");
            send.finish().expect("finish");
            conn
        })
    };
    let conn = client.connect(server.addr(), ALPN).await.expect("connects");
    let (mut send, mut recv) = conn.open_bi().await.expect("open stream");
    send.write_all(b"bloop").await.expect("write");
    send.finish().expect("finish");
    assert_eq!(recv.read_to_end(1024).await.expect("echo"), b"bloop");
    let server_conn = accept.await.expect("server task");
    assert_eq!(server_conn.remote_id(), client.id());
    assert_eq!(conn.remote_id(), server.id());
    (server_conn, conn)
}

#[tokio::test]
async fn two_endpoints_connect_with_post_quantum_key_exchange() {
    tokio::time::timeout(LIMIT, async {
        let server = bind(builder(RelayMode::Disabled)).await;
        let client = bind(builder(RelayMode::Disabled)).await;
        let (server_conn, client_conn) = echo(&server, &client).await;

        let groups = (key_exchange(&client_conn), key_exchange(&server_conn));
        println!("key exchange: client {:?}, server {:?}", groups.0, groups.1);
        assert_eq!(groups, (Some(POST_QUANTUM), Some(POST_QUANTUM)));

        client_conn.close(0u32.into(), b"done");
        tokio::join!(client.close(), server.close());
    })
    .await
    .expect("finishes in time");
}

#[tokio::test]
async fn two_endpoints_connect_over_ipv6() {
    tokio::time::timeout(LIMIT, async {
        let server = bind_on(builder(RelayMode::Disabled), "[::1]:0").await;
        let client = bind_on(builder(RelayMode::Disabled), "[::1]:0").await;
        // IPv6 is the only way in or out, so the echo cannot have gone over IPv4.
        for endpoint in [&server, &client] {
            let sockets = endpoint.bound_sockets();
            assert!(!sockets.is_empty() && sockets.iter().all(SocketAddr::is_ipv6), "{sockets:?}");
        }
        assert!(server.addr().ip_addrs().all(SocketAddr::is_ipv6), "{:?}", server.addr());

        let (_server_conn, client_conn) = echo(&server, &client).await;
        assert_eq!(key_exchange(&client_conn), Some(POST_QUANTUM));

        client_conn.close(0u32.into(), b"done");
        tokio::join!(client.close(), server.close());
    })
    .await
    .expect("finishes in time");
}

/// The tests above choose their own sockets; this is what the app gets.
#[tokio::test]
async fn the_builder_listens_on_ipv4_and_ipv6() {
    tokio::time::timeout(LIMIT, async {
        let endpoint = builder(RelayMode::Disabled)
            .portmapper_config(PortmapperConfig::Disabled)
            .bind()
            .await
            .expect("endpoint binds");
        let sockets = endpoint.bound_sockets();
        assert!(sockets.iter().any(SocketAddr::is_ipv4), "{sockets:?}");
        assert!(sockets.iter().any(SocketAddr::is_ipv6), "{sockets:?}");
        endpoint.close().await;
    })
    .await
    .expect("finishes in time");
}

/// Shows the check above reads the real handshake: a classical-only client gets X25519.
#[tokio::test]
async fn a_classical_only_client_is_reported_as_classical() {
    tokio::time::timeout(LIMIT, async {
        let mut classical = aws_lc_rs::default_provider();
        classical.kx_groups.retain(|group| group.name() == NamedGroup::X25519);
        let server = bind(builder(RelayMode::Disabled)).await;
        let client = bind(builder(RelayMode::Disabled).crypto_provider(Arc::new(classical))).await;
        let (server_conn, client_conn) = echo(&server, &client).await;

        assert_eq!(key_exchange(&client_conn), Some(NamedGroup::X25519));
        assert_eq!(key_exchange(&server_conn), Some(NamedGroup::X25519));

        client_conn.close(0u32.into(), b"done");
        tokio::join!(client.close(), server.close());
    })
    .await
    .expect("finishes in time");
}
