//! With every optional module off, the engine is the 0.6.0 engine: it offers
//! no other protocol, keeps no other file, and grants nothing. The process
//! itself is compared with 0.6.0 by `npm run test:footprint`.
use std::{path::Path, sync::Arc, time::Duration};
use transfer_core::{lab::Flow, people::What, *};

const EVERY: Modules = Modules {
    message: true,
    interact: true,
    reach: true,
};
async fn node(dir: &Path, modules: Modules) -> Arc<Node> {
    let (store, out) = (dir.join("store"), dir.join("out"));
    Node::bind_modules(store, out, true, "Test".into(), false, modules)
        .await
        .unwrap()
        .0
}
fn local(node: &Node) -> EndpointAddr {
    let sockets = node.endpoint.bound_sockets();
    let port = sockets.iter().find(|a| a.is_ipv4()).unwrap().port();
    EndpointAddr::new(node.endpoint.id()).with_ip_addr(([127, 0, 0, 1], port).into())
}
/// Whether `to` takes a connection for `alpn` from a device it never met.
async fn offers(to: &Node, alpn: &[u8]) -> bool {
    let (from, _channel) = lab::raw(Flow::default(), alpn).await.unwrap();
    let c = tokio::time::timeout(Duration::from_secs(10), from.connect(local(to), alpn))
        .await
        .expect("refused or taken, never left waiting");
    from.close().await;
    c.is_ok()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_module_that_is_off_or_unfinished_offers_no_protocol() {
    for modules in [Modules::NONE, EVERY] {
        let dir = tempfile::tempdir().unwrap();
        let node = node(dir.path(), modules).await;
        for core in [
            "bloop/1",
            "bloop/2",
            "bloop/presence/1",
            "bloop/direct/1",
            "bloop/note/1",
        ] {
            assert!(offers(&node, core.as_bytes()).await, "{core}");
        }
        let message = node.modules().on(Module::Message);
        assert_eq!(offers(&node, b"bloop/msg/1").await, message);
        // Offered only with its switch on. `EVERY` has it on, `NONE` does not.
        assert_eq!(offers(&node, b"bloop/reach/1").await, modules.reach);
        assert_eq!(offers(&node, b"bloop/interact/1").await, modules.interact);
        node.endpoint.close().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_module_that_is_off_keeps_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let node = node(dir.path(), Modules::NONE).await;
    node.restore().unwrap();
    let files: Vec<_> = std::fs::read_dir(dir.path().join("store"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(files, ["identity"]);
    node.endpoint.close().await;
}

/// The global switch comes before anything a person was allowed.
#[tokio::test(flavor = "multi_thread")]
async fn a_switch_that_is_off_overrides_a_trusted_friend() {
    let friend = "a".repeat(64);
    let saved = serde_json::json!({
        "saved": {&friend: "Maya"},
        "people": {"people": [{
            "id": "p1", "name": "Maya", "tier": "trusted",
            "perms": {"message": true, "interact": true},
            "devices": [{"key": &friend, "name": "Maya", "kind": "computer"}],
        }]},
    });
    for modules in [Modules::NONE, EVERY] {
        let dir = tempfile::tempdir().unwrap();
        let node = node(dir.path(), modules).await;
        let book = people::People::load(&saved);
        assert!(book.may(&friend, What::Message) && book.may(&friend, What::Call));
        *node.people.lock().unwrap() = book;
        for (what, module) in [
            (What::Message, Module::Message),
            (What::Call, Module::Interact),
        ] {
            let on = modules.finished().on(module);
            assert_eq!(node.may(&friend, what), on, "{what:?}");
        }
        // The core's own permissions do not depend on any switch.
        assert!(node.may(&friend, What::Notes) && node.may(&friend, What::Thumbnails));
        assert!(!node.may(&"b".repeat(64), What::Notes));
        node.endpoint.close().await;
    }
}
