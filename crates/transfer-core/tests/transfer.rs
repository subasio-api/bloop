use std::{fs, time::Duration};
use tokio::time::{sleep, timeout};
use transfer_core::*;
#[test]
fn paths() {
    for name in [
        "../evil.txt",
        "/etc/passwd",
        "C:/boot",
        "a/../b",
        "a\\b",
        "..",
    ] {
        assert!(clean(name).is_err())
    }
    assert_eq!(clean("a/b?.txt").unwrap(), "a/b_.txt");
    #[cfg(unix)]
    {
        let d = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("/tmp", d.path().join("link")).unwrap();
        assert!(destination(d.path(), "link/evil", false).is_err());
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn loopback() -> anyhow::Result<()> {
    timeout(Duration::from_secs(40), async {
        let d = tempfile::tempdir()?;
        let root = d.path();
        let out = root.join("out");
        let (a, _) = Node::bind(root.join("a"), out.clone(), true).await?;
        let (b, _) = Node::bind(root.join("b"), out.clone(), true).await?;
        assert!(
            a.endpoint.addr().relay_urls().next().is_none()
                && b.endpoint.addr().relay_urls().next().is_none()
        );
        b.trusted.lock().unwrap().push(a.endpoint.id().to_string());
        let folder = root.join("photos");
        fs::create_dir_all(folder.join("raw/empty"))?;
        let data = vec![13; 24 * CHUNK + 11];
        fs::write(folder.join("raw/a.mov"), &data)?;
        for i in 0..9 {
            fs::write(folder.join(format!("{i}.txt")), vec![i; CHUNK + 3])?;
        }
        let share = prepare(vec![folder.clone()])?;
        let (text, _) = a.share(share.clone())?;
        let mut t = Ticket::parse(&text)?;
        let port = a
            .endpoint
            .bound_sockets()
            .into_iter()
            .find(|a| a.is_ipv4())
            .unwrap()
            .port();
        t.addr = EndpointAddr::new(a.endpoint.id()).with_ip_addr(([127, 0, 0, 1], port).into());
        let job = b.pull(t)?;
        while job.snapshot().done < 12 * CHUNK as u64 {
            sleep(Duration::from_millis(2)).await
        }
        job.disconnect();
        job.wait().await?;
        assert!(job.snapshot().resumed > 0);
        assert!(out.join("photos/raw/empty").is_dir());
        for (e, path) in share.manifest.0.iter().zip(&share.sources) {
            if !e.dir {
                let dst = out.join(&e.name);
                assert_eq!(hash(&dst)?, hash(path)?);
                assert_eq!(fs::read(dst)?, fs::read(path)?);
            }
        }
        a.endpoint.close().await;
        b.endpoint.close().await;
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    Ok(())
}

fn local(node: &Node) -> EndpointAddr {
    let port = node
        .endpoint
        .bound_sockets()
        .iter()
        .find(|a| a.is_ipv4())
        .unwrap()
        .port();
    EndpointAddr::new(node.endpoint.id()).with_ip_addr(([127, 0, 0, 1], port).into())
}
#[tokio::test(flavor = "multi_thread")]
async fn approval_and_push() -> anyhow::Result<()> {
    timeout(Duration::from_secs(30), async {
        let d = tempfile::tempdir()?;
        let dir = d.path();
        let out = dir.join("out");
        let (a, _) = Node::bind(dir.join("tx"), out.clone(), true).await?;
        let (b, mut events) = Node::bind(dir.join("rx"), out.clone(), true).await?;
        let src = dir.join("sample.txt");
        fs::write(&src, vec![41; CHUNK * 3 + 7])?;
        let s = prepare(vec![src.clone()])?;
        let j = a.push(local(&b), s.clone())?;
        assert!(std::sync::Arc::ptr_eq(&j, &a.push(local(&b), s)?));
        let req = events.recv().await.unwrap();
        assert_eq!(req.state, "Request");
        assert_eq!(req.peer, a.endpoint.id().to_string());
        assert_eq!(req.total, (CHUNK * 3 + 7) as u64);
        assert!(!out.join("sample.txt.part").exists());
        b.jobs.lock().unwrap()[&req.id]
            .action
            .send_replace(Action::Accept);
        j.wait().await?;
        assert_eq!(hash(&src)?, hash(&out.join("sample.txt"))?);
        let second = dir.join("private.txt");
        fs::write(&second, b"decline")?;
        let rejected = a.push(local(&b), prepare(vec![second])?)?;
        loop {
            let r = events.recv().await.unwrap();
            if r.state == "Request" {
                b.jobs.lock().unwrap()[&r.id]
                    .action
                    .send_replace(Action::Decline);
                break;
            }
        }
        assert!(rejected.wait().await.is_err());
        assert!(!out.join("private.txt").exists());
        a.endpoint.close().await;
        b.endpoint.close().await;
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    Ok(())
}
#[tokio::test(flavor = "multi_thread")]
async fn restore_and_revoke() -> anyhow::Result<()> {
    timeout(Duration::from_secs(50), async {
        let d = tempfile::tempdir()?;
        let dir = d.path();
        let out = dir.join("out");
        let (a, _) = Node::bind(dir.join("tx"), out.clone(), true).await?;
        let (b, mut events) = Node::bind(dir.join("rx"), out.clone(), true).await?;
        let src = dir.join("restart.mp4");
        fs::write(&src, vec![39; 16 * CHUNK + 7])?;
        let (ticket, sender) = a.share(prepare(vec![src.clone()])?)?;
        let mut t = Ticket::parse(&ticket)?;
        t.addr = local(&a);
        let job = b.pull(t.clone())?;
        let request = events.recv().await.unwrap();
        assert_eq!(request.state, "Request");
        job.action.send_replace(Action::Accept);
        while job.snapshot().done < 2 * CHUNK as u64 {
            sleep(Duration::from_millis(2)).await;
        }
        job.action.send_replace(Action::Pause);
        while job.snapshot().state != "Paused" {
            sleep(Duration::from_millis(5)).await;
        }
        let prior = job.snapshot();
        let id = b.endpoint.id();
        b.endpoint.close().await;
        drop(b);
        let (b, _) = Node::bind(dir.join("rx"), out.clone(), true).await?;
        assert_eq!(id, b.endpoint.id());
        b.restore()?;
        let resumed = b.jobs.lock().unwrap()[&prior.id].clone();
        resumed.wait().await?;
        assert_eq!(resumed.snapshot().resumed, prior.done);
        assert_eq!(hash(&src)?, hash(&out.join("restart.mp4"))?);
        sender.wait().await?;
        assert!(b.pull(t)?.wait().await.is_err());
        a.endpoint.close().await;
        b.endpoint.close().await;
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    Ok(())
}

#[test]
fn checkpoint_rejects_unowned_parts_and_corrupt_chunks() -> anyhow::Result<()> {
    let d = tempfile::tempdir()?;
    let part = d.path().join("input.part");
    let marker = d.path().join("0");
    let bytes = vec![17; 2 * CHUNK];
    fs::write(&part, &bytes)?;
    assert!(Verified::recover(&part, &marker, bytes.len() as u64).is_err());
    atomic(&marker, part.as_os_str().as_encoded_bytes())?;
    let mut v = Verified::default();
    v.append(*blake3::hash(&bytes[..CHUNK]).as_bytes());
    v.append([0; 32]);
    v.checkpoint(&marker)?;
    let ok = Verified::recover(&part, &marker, bytes.len() as u64)?;
    assert_eq!(ok.bits, vec![1]);
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn queued_delivery_after_both_restart() -> anyhow::Result<()> {
    timeout(Duration::from_secs(65), async {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let out = dir.join("received");
        let tx = dir.join("mac");
        let rx = dir.join("pc");
        let (pc, _) = Node::bind(rx.clone(), out.clone(), true).await?;
        let peer = pc.endpoint.id();
        pc.endpoint.close().await;
        drop(pc);
        let (mac, _) = Node::bind(tx.clone(), out.clone(), true).await?;
        let file = dir.join("queued.txt");
        fs::write(&file, b"delivered after login")?;
        let queued = mac.push(EndpointAddr::new(peer), prepare(vec![file.clone()])?)?;
        sleep(Duration::from_millis(350)).await;
        assert_eq!(queued.snapshot().state, "Queued");
        let id = queued.snapshot().id;
        mac.endpoint.close().await;
        drop(mac);
        let (mac, _) = Node::bind(tx, out.clone(), true).await?;
        mac.restore()?;
        let job = mac.jobs.lock().unwrap()[&id].clone();
        let (pc, _) = Node::bind(rx, out.clone(), true).await?;
        pc.trusted
            .lock()
            .unwrap()
            .push(mac.endpoint.id().to_string());
        job.wait().await?;
        assert_eq!(fs::read(file)?, fs::read(out.join("queued.txt"))?);
        pc.endpoint.close().await;
        mac.endpoint.close().await;
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    Ok(())
}

#[test]
fn device_code_retains_cable_addresses_only() -> anyhow::Result<()> {
    let id = iroh::SecretKey::generate().public();
    let addr = EndpointAddr::new(id)
        .with_ip_addr("169.254.4.8:2545".parse()?)
        .with_ip_addr("10.1.0.2:1542".parse()?)
        .with_ip_addr("127.0.0.1:55".parse()?);
    let out = parse_device(&device_code(&addr))?;
    assert_eq!(out.id, id);
    assert_eq!(out.ip_addrs().count(), 2);
    assert!(parse_device(&format!("{id}@127.0.0.1:80")).is_err());
    Ok(())
}

#[test]
fn device_codes_preserve_relay_and_public_campus_ip() -> anyhow::Result<()> {
    let id = iroh::SecretKey::generate().public();
    let relay = iroh::endpoint::default_relay_mode()
        .relay_map()
        .urls::<Vec<_>>()[0]
        .clone();
    let original = EndpointAddr::new(id)
        .with_relay_url(relay.clone())
        .with_ip_addr("128.119.10.20:4567".parse()?);
    let code = device_code(&original);
    let decoded = parse_device(&code)?;
    assert_eq!(decoded, original);
    assert_eq!(parse_device(&id.to_string())?.id, id);
    assert!(parse_device(&format!("{id}@relay=https://example.org")).is_err());
    assert!(parse_device(&format!("{id}@224.0.0.1:4567")).is_err());
    assert!(parse_device(&format!("{id}@[::ffff:127.0.0.1]:4567")).is_err());
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
async fn authenticated_presence_does_not_create_transfer() -> anyhow::Result<()> {
    let d = tempfile::tempdir()?;
    let (a, _) = Node::bind(d.path().join("a"), d.path().join("out"), true).await?;
    let (b, mut events) = Node::bind(d.path().join("b"), d.path().join("out"), true).await?;
    let result = a.probe(local(&b)).await?;
    assert_eq!(result.state, "Reachable");
    assert!(a.jobs.lock().unwrap().is_empty());
    assert!(b.jobs.lock().unwrap().is_empty());
    assert!(events.try_recv().is_err());
    a.endpoint.close().await;
    b.endpoint.close().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "requires access to public iroh relay infrastructure"]
async fn internet_relay_hint_round_trip() -> anyhow::Result<()> {
    timeout(Duration::from_secs(90), async {
        let d = tempfile::tempdir()?;
        let out = d.path().join("out");
        let (a, _) = Node::bind(d.path().join("a"), out.clone(), false).await?;
        let (b, _) = Node::bind(d.path().join("b"), out.clone(), false).await?;
        tokio::join!(a.endpoint.online(), b.endpoint.online());
        assert!(a.online() && b.online());
        let mut route = b.endpoint.addr();
        route.addrs.retain(|a| !a.is_ip());
        assert!(route.relay_urls().next().is_some());
        let route = parse_device(&device_code(&route))?;
        let p = a.probe(route.clone()).await?;
        assert_eq!(p.state, "Reachable");
        b.trusted.lock().unwrap().push(a.endpoint.id().to_string());
        let file = d.path().join("relay-test.txt");
        fs::write(&file, b"authenticated over relay-capable route")?;
        a.push(route, prepare(vec![file.clone()])?)?.wait().await?;
        assert_eq!(hash(&file)?, hash(&out.join("relay-test.txt"))?);
        a.endpoint.close().await;
        b.endpoint.close().await;
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    Ok(())
}
