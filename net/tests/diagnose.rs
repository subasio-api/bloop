//! The connection test (item 60) on loopback: local STUN responders, listeners and closed ports
//! stand in for the network, so each answer (UDP, IPv6, NAT type, relays, Tor) is checked both ways.

use std::net::SocketAddr;
use std::time::Duration;

use bloop_net::{Nat, Report, Targets, run_connection_test};
use tokio::net::{TcpListener, UdpSocket};

const MAGIC: [u8; 4] = [0x21, 0x12, 0xA4, 0x42];

/// A STUN server that always says the client's port is `says` (so two of them can disagree, as a
/// hard NAT makes real ones do). Returns its address.
async fn stun(bind: &str, says: u16) -> Option<String> {
    let socket = UdpSocket::bind(bind).await.ok()?;
    let at = socket.local_addr().ok()?;
    tokio::spawn(async move {
        let mut buf = [0u8; 576];
        while let Ok((n, from)) = socket.recv_from(&mut buf).await {
            if n < 20 || buf[..2] != [0, 1] {
                continue;
            }
            let mut out = vec![0x01, 0x01, 0, 12, MAGIC[0], MAGIC[1], MAGIC[2], MAGIC[3]];
            out.extend_from_slice(&buf[8..20]);
            // XOR-MAPPED-ADDRESS, IPv4 192.0.2.1 (a documentation address, never a real one).
            out.extend_from_slice(&[0x00, 0x20, 0, 8, 0, 1]);
            out.extend_from_slice(&(says ^ 0x2112).to_be_bytes());
            out.extend_from_slice(&[0xC0 ^ MAGIC[0], MAGIC[1], 2 ^ MAGIC[2], 1 ^ MAGIC[3]]);
            let _ = socket.send_to(&out, from).await;
        }
    });
    Some(at.to_string())
}

/// A TCP port something listens on, and one nothing does.
async fn open_and_closed() -> (String, String) {
    let open = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let (open_at, closed_at): (SocketAddr, SocketAddr) = (open.local_addr().unwrap(), closed.local_addr().unwrap());
    drop(closed);
    tokio::spawn(async move { while open.accept().await.is_ok() {} });
    (open_at.to_string(), closed_at.to_string())
}

fn targets(stun: Vec<String>, relays: Vec<String>, tor: Vec<String>) -> Targets {
    Targets { stun, relays, tor, wait: Duration::from_millis(600) }
}

#[tokio::test]
async fn an_easy_network_with_everything_reachable() {
    let (open, _) = open_and_closed().await;
    let servers = vec![stun("127.0.0.1:0", 40000).await.unwrap(), stun("127.0.0.1:0", 40000).await.unwrap()];
    let report = run_connection_test(&targets(servers, vec![open.clone()], vec![open])).await;
    assert!(report.udp_v4);
    assert_eq!(report.nat, Nat::Easy);
    assert_eq!((report.relays_tried, report.relays_reached), (1, 1));
    assert!(report.relay_ms.is_some());
    assert!(report.tor_reachable);
}

#[tokio::test]
async fn a_new_mapping_per_destination_is_a_hard_nat() {
    let servers = vec![stun("127.0.0.1:0", 40000).await.unwrap(), stun("127.0.0.1:0", 40001).await.unwrap()];
    let report = run_connection_test(&targets(servers, vec![], vec![])).await;
    assert!(report.udp_v4);
    assert_eq!(report.nat, Nat::Hard);
}

#[tokio::test]
async fn one_answering_server_cannot_tell_the_nat() {
    let dead = UdpSocket::bind("127.0.0.1:0").await.unwrap(); // takes packets, never answers
    let servers = vec![stun("127.0.0.1:0", 40000).await.unwrap(), dead.local_addr().unwrap().to_string()];
    let report = run_connection_test(&targets(servers, vec![], vec![])).await;
    assert!(report.udp_v4);
    assert_eq!(report.nat, Nat::Unknown);
}

#[tokio::test]
async fn blocked_udp_blocked_relays_and_blocked_tor_show_as_no() {
    let dead = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let (open, closed) = open_and_closed().await;
    let report = run_connection_test(&targets(
        vec![dead.local_addr().unwrap().to_string()],
        vec![closed.clone(), open],
        vec![closed],
    ))
    .await;
    assert!(!report.udp_v4);
    assert!(!report.udp_v6);
    assert_eq!(report.nat, Nat::Unknown);
    assert_eq!((report.relays_tried, report.relays_reached), (2, 1));
    assert!(!report.tor_reachable);
}

#[tokio::test]
async fn ipv6_is_told_apart_from_ipv4() {
    let Some(v6) = stun("[::1]:0", 40000).await else { return }; // no IPv6 loopback here
    let v4 = stun("127.0.0.1:0", 40000).await.unwrap();
    let only_v4 = run_connection_test(&targets(vec![v4.clone()], vec![], vec![])).await;
    assert!(only_v4.udp_v4 && !only_v4.udp_v6);
    let only_v6 = run_connection_test(&targets(vec![v6], vec![], vec![])).await;
    assert!(only_v6.udp_v6 && !only_v6.udp_v4);
}

#[tokio::test]
async fn a_report_is_kept_on_the_device_and_holds_no_address() {
    let servers = vec![stun("127.0.0.1:0", 40000).await.unwrap(), stun("127.0.0.1:0", 40000).await.unwrap()];
    let (open, _) = open_and_closed().await;
    let report = run_connection_test(&targets(servers, vec![open], vec![])).await;
    let dir = std::env::temp_dir().join(format!("bloop-diagnose-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("connection-test.txt");
    report.save(&file).unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("192.0.2") && !text.contains("127.0.0.1"), "{text}");
    assert_eq!(Report::load(&file), Some(report));
    std::fs::write(&file, "udp_v4=maybe").unwrap();
    assert_eq!(Report::load(&file), None);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Whether `text` holds something that reads as an IPv4 address (four dotted numbers) or IPv6
/// (two colons in a row, or three or more colon-separated hex groups).
fn has_address(text: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == ':')).any(|word| {
        let dotted = word.split('.').filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())).count();
        dotted >= 4 || word.contains("::") || word.matches(':').count() >= 2
    })
}

#[tokio::test]
async fn the_text_report_says_each_answer_and_holds_no_address() {
    assert!(has_address("192.0.2.1") && has_address("fe80::1") && !has_address("quickest 12 ms, 2 of 3"));
    let servers = vec![stun("127.0.0.1:0", 40000).await.unwrap(), stun("127.0.0.1:0", 40001).await.unwrap()];
    let (open, closed) = open_and_closed().await;
    let report = run_connection_test(&targets(servers, vec![open, closed.clone()], vec![closed])).await;
    let text = report.text();
    assert!(text.contains("UDP out over IPv4: yes"), "{text}");
    assert!(text.contains("NAT: hard"), "{text}");
    assert!(text.contains("Relays: 1 of 2 reached, quickest"), "{text}");
    assert!(text.contains("Tor reachable without bridges: no"), "{text}");
    assert!(!has_address(&text), "{text}");
    let blocked = Report { udp_v4: false, udp_v6: false, nat: Nat::Unknown, relays_tried: 3, relays_reached: 0, relay_ms: None, tor_reachable: false };
    let text = blocked.text();
    assert!(text.contains("UDP out over IPv4: no") && text.contains("Relays: 0 of 3 reached") && text.contains("could not be told"), "{text}");
    assert!(!has_address(&text), "{text}");
}
