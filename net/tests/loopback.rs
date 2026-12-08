//! Two endpoints on this machine, no relay and no network beyond loopback.

use std::sync::Arc;
use std::time::Duration;

use bloop_net::{ALPN, POST_QUANTUM, builder, key_exchange};
use iroh::endpoint::{Builder, Connection};
use iroh::{Endpoint, RelayMode};
use rustls::NamedGroup;
use rustls::crypto::aws_lc_rs;

const LIMIT: Duration = Duration::from_secs(20);

async fn bind(builder: Builder) -> Endpoint {
    builder
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .expect("loopback address")
        .bind()
        .await
        .expect("endpoint binds")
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
