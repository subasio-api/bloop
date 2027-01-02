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
/// Can this program hear itself at the computer's own network address? A firewall
/// that asks before a new program may be reached (the Mac's does) drops those
/// packets until someone answers, and every changed build is a new program.
fn own_network_open(node: &Node) -> bool {
    let Some(ip) = node
        .endpoint
        .addr()
        .ip_addrs()
        .map(|a| a.ip())
        .find(|ip| ip.is_ipv4() && !ip.is_loopback())
    else {
        return false;
    };
    let heard = || -> std::io::Result<bool> {
        let here = std::net::UdpSocket::bind("0.0.0.0:0")?;
        here.set_read_timeout(Some(Duration::from_millis(300)))?;
        let port = here.local_addr()?.port();
        let from = std::net::UdpSocket::bind("0.0.0.0:0")?;
        for _ in 0..3 {
            from.send_to(b"bloop", (ip, port))?;
            if here.recv(&mut [0; 8]).is_ok() {
                return Ok(true);
            }
        }
        Ok(false)
    };
    heard().unwrap_or(false)
}
/// Whether the system lets a program call to all computers around and hear it itself, which
/// is how they find each other. Asked without anything of Bloop: GitHub's Macs forbid it.
fn calls_to_all_are_heard() -> bool {
    use std::net::{Ipv4Addr, UdpSocket};
    let heard = || -> std::io::Result<bool> {
        let all = Ipv4Addr::new(224, 0, 0, 251);
        let here = UdpSocket::bind("0.0.0.0:0")?;
        here.join_multicast_v4(&all, &Ipv4Addr::UNSPECIFIED)?;
        here.set_read_timeout(Some(Duration::from_millis(300)))?;
        let port = here.local_addr()?.port();
        let from = UdpSocket::bind("0.0.0.0:0")?;
        from.set_multicast_loop_v4(true)?;
        for _ in 0..3 {
            from.send_to(b"bloop", (all, port))?;
            if here.recv(&mut [0; 8]).is_ok() {
                return Ok(true);
            }
        }
        Ok(false)
    };
    heard().unwrap_or(false)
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
/// Stage 3 gates (b) and (e), live: the receiver ticks some files, only those
/// are asked for and saved, and the sender finishes normally without the
/// rest. Unticked files, and folders holding only unticked files, never
/// appear. A choice that does not fit the request declines it.
#[tokio::test(flavor = "multi_thread")]
async fn only_ticked_files_are_fetched() -> anyhow::Result<()> {
    timeout(Duration::from_secs(30), async {
        let d = tempfile::tempdir()?;
        let dir = d.path();
        let out = dir.join("out");
        let (a, _) = Node::bind(dir.join("tx"), out.clone(), true).await?;
        let (b, mut events) = Node::bind(dir.join("rx"), out.clone(), true).await?;
        let trip = dir.join("trip");
        fs::create_dir_all(trip.join("skip"))?;
        fs::write(trip.join("keep.txt"), b"keep me")?;
        fs::write(trip.join("big.mov"), vec![7; 2 * CHUNK + 5])?;
        fs::write(trip.join("leave.txt"), vec![9; CHUNK + 1])?;
        fs::write(trip.join("skip/also.txt"), b"not wanted")?;
        let sender = a.push(local(&b), prepare(vec![trip.clone()])?)?;
        let req = loop {
            let r = events.recv().await.unwrap();
            if r.state == "Request" {
                break r;
            }
        };
        let job = b.jobs.lock().unwrap()[&req.id].clone();
        let files = job.files();
        assert_eq!(files.len(), 4);
        let wanted = ["trip/big.mov", "trip/keep.txt"];
        let only: Vec<u32> = (0..files.len() as u32)
            .filter(|&k| wanted.contains(&files[k as usize].0.as_str()))
            .collect();
        assert_eq!(only.len(), 2);
        job.accept(Some(only));
        // The sender is not left waiting for files nobody asked for.
        sender.wait().await?;
        job.wait().await?;
        let got = job.snapshot();
        assert_eq!(got.count, 2);
        assert_eq!(got.total, (2 * CHUNK + 5 + 7) as u64);
        assert_eq!(got.done, got.total);
        assert_eq!(fs::read(out.join("trip/keep.txt"))?, b"keep me");
        assert_eq!(
            hash(&out.join("trip/big.mov"))?,
            hash(&trip.join("big.mov"))?
        );
        for gone in ["trip/leave.txt", "trip/leave.txt.part", "trip/skip"] {
            assert!(!out.join(gone).exists(), "{gone} must not appear");
        }
        let left: Vec<_> = fs::read_dir(dir.join("rx"))?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".only") || n.ends_with(".approved"))
            .collect();
        assert!(left.is_empty(), "choice and approval are cleared: {left:?}");

        // Choosing nothing, or a file that is not there, declines.
        let other = dir.join("other.txt");
        for bad in [vec![], vec![5]] {
            fs::write(&other, format!("never {}", bad.len()))?;
            let refused = a.push(local(&b), prepare(vec![other.clone()])?)?;
            let req = loop {
                let r = events.recv().await.unwrap();
                if r.state == "Request" {
                    break r;
                }
            };
            b.jobs.lock().unwrap()[&req.id].clone().accept(Some(bad));
            assert!(refused.wait().await.is_err());
            assert!(!out.join("other.txt").exists());
        }
        a.endpoint.close().await;
        b.endpoint.close().await;
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    Ok(())
}
/// The receiver treats `sender` as a trusted friend who may leave files.
fn trust_to_hold(receiver: &Node, sender: &Node, quota: Option<u64>) {
    use transfer_core::people::{People, Perm, Tier};
    let key = sender.endpoint.id().to_string();
    let mut book = People::load(&serde_json::json!({ "saved": { (key.clone()): "Sam" } }));
    let id = book.device(&key).unwrap().0.id.clone();
    book.set_tier(&id, Tier::Trusted).unwrap();
    book.set_permission(&id, Perm::AwayHold, true).unwrap();
    if let Some(q) = quota {
        book.set_hold_limits(&id, q, 2 * 60 * 60 * 1000).unwrap();
    }
    receiver.known.lock().unwrap().push(key);
    *receiver.people.lock().unwrap() = book;
}
/// Stage 3 gate (a), live, both ways: with preview data after the offer, a
/// transfer still arrives byte for byte. The receiver keeps each preview with
/// its own file, ready for its request card, and files without one get none.
/// (The v0.4.2 side, which sends and reads no such block, is covered by the
/// unblocked senders in `unanswered_requests_are_held` and the protocol tests.)
#[tokio::test(flavor = "multi_thread")]
async fn previews_ride_along_both_ways() -> anyhow::Result<()> {
    timeout(Duration::from_secs(40), async {
        let d = tempfile::tempdir()?;
        let dir = d.path();
        let (a, mut a_events) = Node::bind(dir.join("a"), dir.join("a-out"), true).await?;
        let (b, mut b_events) = Node::bind(dir.join("b"), dir.join("b-out"), true).await?;
        // Each side has saved the other, so previews are offered and kept.
        a.known.lock().unwrap().push(b.endpoint.id().to_string());
        b.known.lock().unwrap().push(a.endpoint.id().to_string());
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe0];
        jpeg.resize(3000, 5);
        for (from, to, events, out) in [
            (&a, &b, &mut b_events, dir.join("b-out")),
            (&b, &a, &mut a_events, dir.join("a-out")),
        ] {
            let name = from.endpoint.id().to_string();
            let src = dir.join(&name[..8]);
            fs::create_dir_all(&src)?;
            fs::write(src.join("pic.jpg"), &jpeg)?;
            fs::write(src.join("notes.txt"), b"plain words")?;
            fs::write(src.join("fake.png"), b"<svg onload=alert(1)>")?;
            let sender = from.push(local(to), prepare(vec![src.clone()])?)?;
            let req = until(events, |p| p.state == "Request").await;
            let job = to.jobs.lock().unwrap()[&req.id].clone();
            let files = job.files();
            let at = |n: &str| files.iter().position(|f| f.0.ends_with(n)).unwrap() as u32;
            let seen = job.previews();
            assert_eq!(seen.len(), 1, "only the real image has a preview");
            assert_eq!(seen[0].entry, at("pic.jpg"));
            assert_eq!(seen[0].bytes, jpeg);
            assert!(thumb_view(&seen[0]).is_some());
            job.accept(None);
            sender.wait().await?;
            job.wait().await?;
            let base = out.join(src.file_name().unwrap());
            assert_eq!(fs::read(base.join("pic.jpg"))?, jpeg);
            assert_eq!(fs::read(base.join("notes.txt"))?, b"plain words");
        }
        a.endpoint.close().await;
        b.endpoint.close().await;
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    Ok(())
}
async fn until(
    events: &mut tokio::sync::mpsc::UnboundedReceiver<Progress>,
    want: impl Fn(&Progress) -> bool,
) -> Progress {
    loop {
        let p = events.recv().await.unwrap();
        if want(&p) {
            return p;
        }
    }
}
/// Stage 3 gates (c), (d) and (e), live: a trusted friend's request nobody
/// answers moves into the encrypted holding area after the wait instead of
/// timing out. The sender finishes normally and is told it is held; nothing
/// reaches the save folder until the person unpacks it, and then only the
/// ticked files. A sender that sends no extension block, as v0.4.2 does, is
/// held too and never gets the notice. A request too big for the quota stays
/// an ordinary request.
#[tokio::test(flavor = "multi_thread")]
async fn unanswered_requests_are_held() -> anyhow::Result<()> {
    timeout(Duration::from_secs(40), async {
        let d = tempfile::tempdir()?;
        let dir = d.path();
        let out = dir.join("out");
        let (a, _) = Node::bind(dir.join("tx"), out.clone(), true).await?;
        let (b, mut events) = Node::bind(dir.join("rx"), out.clone(), true).await?;
        trust_to_hold(&b, &a, None);
        *b.hold_after.lock().unwrap() = Duration::from_millis(300);
        // The sender saved the receiver, so it offers holding (0.5).
        a.known.lock().unwrap().push(b.endpoint.id().to_string());
        let trip = dir.join("trip");
        fs::create_dir_all(&trip)?;
        let secret = "the quarterly numbers ".repeat(400);
        fs::write(trip.join("notes.txt"), &secret)?;
        fs::write(trip.join("big.mov"), vec![7; 2 * CHUNK + 5])?;
        fs::write(trip.join("empty.txt"), b"")?;
        let sender = a.push(local(&b), prepare(vec![trip.clone()])?)?;
        until(&mut events, |p| p.state == "Request").await;
        until(&mut events, |p| p.state == "Holding").await;
        let held_job = until(&mut events, |p| ended(&p.state)).await;
        assert_eq!(held_job.state, "Held");
        assert!(held_job.held);
        sender.wait().await?;
        let sent = sender.snapshot();
        assert_eq!(sent.state, "Complete");
        assert!(sent.held);
        assert!(
            sent.notes
                .iter()
                .any(|n| n.starts_with("Held for recipient"))
        );
        assert!(!out.exists(), "nothing reaches the save folder while held");

        let held = b.held();
        assert_eq!(held.len(), 1);
        let h = &held[0];
        assert_eq!(h.peer, a.endpoint.id().to_string());
        let vault = dir.join("rx/Held.noindex").join(&h.id);
        for f in fs::read_dir(&vault)?.flatten() {
            let raw = fs::read(f.path())?;
            assert!(
                !raw.windows(9).any(|w| w == b"quarterly"),
                "held bytes are encrypted"
            );
        }
        // Unpack only the notes; the movie's bytes are deleted unseen.
        let notes = h
            .manifest
            .0
            .iter()
            .position(|e| e.name == "trip/notes.txt")
            .unwrap();
        let got = b.unpack_held(&h.id, &[notes].into())?;
        assert!(got.refused.is_empty());
        assert_eq!(fs::read_to_string(out.join("trip/notes.txt"))?, secret);
        for gone in ["trip/big.mov", "trip/empty.txt"] {
            assert!(!out.join(gone).exists(), "{gone} must not appear");
        }
        assert!(b.held().is_empty() && !vault.exists());

        // A sender that sends no extension block is held all the same,
        // finishes normally, and hears nothing it would not understand.
        a.known.lock().unwrap().clear();
        let old = dir.join("old.txt");
        fs::write(&old, b"from an older sender")?;
        let sender = a.push(local(&b), prepare(vec![old.clone()])?)?;
        until(&mut events, |p| p.state == "Request").await;
        let end = until(&mut events, |p| ended(&p.state)).await;
        assert_eq!(end.state, "Held");
        sender.wait().await?;
        assert!(!sender.snapshot().held);
        let held = b.held();
        assert_eq!(held.len(), 1);
        b.discard_held(&held[0].id)?;
        assert!(b.held().is_empty());
        assert!(!out.join("old.txt").exists());

        // Over the person's quota: not held, still a request, nothing kept.
        trust_to_hold(&b, &a, Some(10));
        let big = dir.join("big.bin");
        fs::write(&big, vec![1; 64])?;
        let sender = a.push(local(&b), prepare(vec![big.clone()])?)?;
        let req = until(&mut events, |p| {
            p.notes.iter().any(|n| n.starts_with("Not held"))
        })
        .await;
        assert_eq!(req.state, "Request");
        assert!(b.held().is_empty());
        b.jobs.lock().unwrap()[&req.id]
            .action
            .send_replace(Action::Decline);
        assert!(sender.wait().await.is_err());
        assert!(!out.join("big.bin").exists());
        let left = fs::read_dir(dir.join("rx/Held.noindex"))?.count();
        assert_eq!(left, 1, "only the do-not-index marker");
        a.endpoint.close().await;
        b.endpoint.close().await;
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    Ok(())
}
/// Stage 3 gate (c), idle: with the full 60-second wait in place, a request
/// left waiting is held as soon as the computer is reported idle for that
/// long, and one arriving at an idle computer is held at once. Once someone
/// uses the computer again, requests are asked as before.
#[tokio::test(flavor = "multi_thread")]
async fn idle_computers_hold_without_waiting() -> anyhow::Result<()> {
    timeout(Duration::from_secs(30), async {
        let d = tempfile::tempdir()?;
        let dir = d.path();
        let out = dir.join("out");
        let (a, _) = Node::bind(dir.join("tx"), out.clone(), true).await?;
        let (b, mut events) = Node::bind(dir.join("rx"), out.clone(), true).await?;
        trust_to_hold(&b, &a, None);
        assert_eq!(*b.hold_after.lock().unwrap(), Duration::from_secs(60));
        a.known.lock().unwrap().push(b.endpoint.id().to_string());
        b.set_idle(Duration::from_secs(5));
        assert!(!b.is_away());

        // Waiting while someone is here, then left alone.
        let first = dir.join("first.txt");
        fs::write(&first, b"left while you were here")?;
        let sender = a.push(local(&b), prepare(vec![first])?)?;
        let req = until(&mut events, |p| p.state == "Request").await;
        sleep(Duration::from_millis(300)).await;
        assert_eq!(b.jobs.lock().unwrap()[&req.id].snapshot().state, "Request");
        b.set_idle(Duration::from_secs(61));
        assert!(b.is_away());
        let end = until(&mut events, |p| p.id == req.id && ended(&p.state)).await;
        assert_eq!(end.state, "Held");
        sender.wait().await?;
        assert!(sender.snapshot().held);

        // Arriving while nobody is here.
        let second = dir.join("second.txt");
        fs::write(&second, b"left while you were away")?;
        let sender = a.push(local(&b), prepare(vec![second])?)?;
        let end = until(&mut events, |p| ended(&p.state)).await;
        assert_eq!(end.state, "Held");
        sender.wait().await?;
        assert_eq!(b.held().len(), 2);
        assert!(!out.exists(), "nothing reaches the save folder while held");

        // Back at the computer: asked again, not held.
        b.set_idle(Duration::ZERO);
        assert!(!b.is_away());
        let third = dir.join("third.txt");
        fs::write(&third, b"asked")?;
        let sender = a.push(local(&b), prepare(vec![third])?)?;
        let req = until(&mut events, |p| p.state == "Request").await;
        sleep(Duration::from_millis(300)).await;
        let job = b.jobs.lock().unwrap()[&req.id].clone();
        assert_eq!(job.snapshot().state, "Request");
        job.action.send_replace(Action::Decline);
        assert!(sender.wait().await.is_err());
        assert_eq!(b.held().len(), 2);
        a.endpoint.close().await;
        b.endpoint.close().await;
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    Ok(())
}
/// The receiver's job for `id` reaches `state`.
async fn reaches(node: &Node, id: &str, state: &str) {
    while node.jobs.lock().unwrap()[id].snapshot().state != state {
        sleep(Duration::from_millis(5)).await
    }
}
/// Stage 3 gate (c), interrupted: a held transfer whose connection drops part
/// way keeps what arrived, encrypted and out of sight, and carries on into
/// the holding area when the sender dials again, without asking again or
/// fetching stored pieces twice. If the receiver stops it while waiting for
/// the sender, everything that arrived is removed.
#[tokio::test(flavor = "multi_thread")]
async fn interrupted_holds_carry_on() -> anyhow::Result<()> {
    timeout(Duration::from_secs(60), async {
        let d = tempfile::tempdir()?;
        let dir = d.path();
        let out = dir.join("out");
        let (a, _) = Node::bind(dir.join("tx"), out.clone(), true).await?;
        let (b, mut events) = Node::bind(dir.join("rx"), out.clone(), true).await?;
        trust_to_hold(&b, &a, None);
        a.known.lock().unwrap().push(b.endpoint.id().to_string());
        b.set_idle(Duration::from_secs(61));
        let vault = dir.join("rx/Held.noindex");
        let size = 48 * CHUNK + 17;
        let bytes: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();

        // Cut off part way, while held.
        let src = dir.join("big.bin");
        fs::write(&src, &bytes)?;
        let sender = a.push(local(&b), prepare(vec![src.clone()])?)?;
        let id = until(&mut events, |p| p.state == "Holding").await.id;
        let first = b.jobs.lock().unwrap()[&id].clone();
        while first.snapshot().done < 3 * CHUNK as u64 {
            sleep(Duration::from_millis(2)).await
        }
        sender.action.send_replace(Action::Pause);
        sleep(Duration::from_millis(300)).await;
        let part = first.snapshot();
        assert_eq!(part.state, "Holding");
        assert!(part.done < part.total);
        sender.disconnect();
        reaches(&b, &id, "Reconnecting").await;
        assert_eq!(fs::read_dir(&vault)?.count(), 2, "what arrived is kept");
        assert!(b.held().is_empty(), "nothing to accept yet");

        // The sender dials again: held to the end, never asked.
        sender.action.send_replace(Action::Run);
        let end = loop {
            let p = events.recv().await.unwrap();
            assert_ne!(p.state, "Request", "a resumed hold is not asked again");
            if p.id == id && ended(&p.state) {
                break p;
            }
        };
        assert_eq!(end.state, "Held");
        assert!(end.held);
        assert!(
            end.resumed >= 3 * CHUNK as u64,
            "stored pieces are not fetched again"
        );
        sender.wait().await?;
        assert!(sender.snapshot().held);
        assert!(!out.exists(), "nothing reaches the save folder while held");
        let held = b.held();
        assert_eq!(held.len(), 1);
        assert_eq!(fs::read_dir(&vault)?.count(), 2);
        let got = b.unpack_held(&held[0].id, &[0].into())?;
        assert!(got.refused.is_empty());
        assert_eq!(fs::read(out.join("big.bin"))?, bytes);
        assert_eq!(
            fs::read_dir(&vault)?.count(),
            1,
            "only the do-not-index marker"
        );

        // Stopped while waiting for the sender: nothing is kept.
        let src = dir.join("again.bin");
        fs::write(&src, &bytes[..size - 1])?;
        let sender = a.push(local(&b), prepare(vec![src])?)?;
        let id = until(&mut events, |p| p.state == "Holding").await.id;
        let job = b.jobs.lock().unwrap()[&id].clone();
        while job.snapshot().done < 2 * CHUNK as u64 {
            sleep(Duration::from_millis(2)).await
        }
        sender.action.send_replace(Action::Pause);
        sleep(Duration::from_millis(300)).await;
        sender.disconnect();
        reaches(&b, &id, "Reconnecting").await;
        assert_eq!(fs::read_dir(&vault)?.count(), 2);
        job.action.send_replace(Action::Cancel);
        let end = until(&mut events, |p| p.id == id && ended(&p.state)).await;
        assert_eq!(end.state, "Canceled");
        assert_eq!(fs::read_dir(&vault)?.count(), 1, "what arrived is removed");
        sender.action.send_replace(Action::Run);
        assert!(sender.wait().await.is_err());
        assert!(b.held().is_empty());
        assert!(!out.join("again.bin").exists());
        a.endpoint.close().await;
        b.endpoint.close().await;
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    Ok(())
}
/// A slow computer still has the end of a file to read when the connection
/// goes. It then has all of it but cannot say so, and keeps it for when the
/// sender dials again, instead of having it all sent a second time.
#[tokio::test(flavor = "multi_thread")]
async fn a_hold_read_to_its_end_after_the_link_went_is_kept() -> anyhow::Result<()> {
    timeout(Duration::from_secs(60), async {
        let d = tempfile::tempdir()?;
        let dir = d.path();
        let out = dir.join("out");
        let (a, _) = Node::bind(dir.join("tx"), out.clone(), true).await?;
        let (b, mut events) = Node::bind(dir.join("rx"), out.clone(), true).await?;
        trust_to_hold(&b, &a, None);
        a.known.lock().unwrap().push(b.endpoint.id().to_string());
        b.set_idle(Duration::from_secs(61));
        let vault = dir.join("rx/Held.noindex");
        // So even that all of it fits into what waits to be read.
        let bytes = vec![7; 24 * CHUNK + 17];
        let src = dir.join("even.bin");
        fs::write(&src, &bytes)?;
        let sender = a.push(local(&b), prepare(vec![src])?)?;
        let id = until(&mut events, |p| p.state == "Holding").await.id;
        let job = b.jobs.lock().unwrap()[&id].clone();
        job.action.send_replace(Action::Pause);
        // The sender shows what was read there, and not what it has sent. Time enough to
        // send all of it; that it was enough is seen at the end, where nothing is resent.
        sleep(Duration::from_millis(1500)).await;
        assert!(sender.snapshot().done < bytes.len() as u64, "the truth");
        assert!(job.snapshot().done < bytes.len() as u64, "still reading");
        // It reads on, and the connection goes right after.
        job.action.send_replace(Action::Run);
        sleep(Duration::from_millis(5)).await;
        sender.action.send_replace(Action::Pause);
        sender.disconnect();
        reaches(&b, &id, "Reconnecting").await;
        assert_eq!(job.snapshot().done, bytes.len() as u64, "all was read");
        assert_eq!(fs::read_dir(&vault)?.count(), 2, "what arrived is kept");
        sender.action.send_replace(Action::Run);
        let end = until(&mut events, |p| p.id == id && ended(&p.state)).await;
        assert_eq!(end.state, "Held");
        assert_eq!(end.resumed, bytes.len() as u64, "nothing is sent twice");
        sender.wait().await?;
        let held = b.held();
        assert_eq!(held.len(), 1);
        b.unpack_held(&held[0].id, &[0].into())?;
        assert_eq!(fs::read(out.join("even.bin"))?, bytes);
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
        // The queue knows only who the other device is; local discovery says
        // where. With this program shut off from the network, say it here.
        if !own_network_open(&pc) || !calls_to_all_are_heard() {
            eprintln!("This system keeps programs from finding each other: the address is given");
            mac.endpoint
                .address_lookup()?
                .add(iroh::address_lookup::memory::MemoryLookup::from_endpoint_info([local(&pc)]));
        }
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
async fn without_internet_help_no_relay_is_the_home() -> anyhow::Result<()> {
    let d = tempfile::tempdir()?;
    let (a, _) = Node::bind(d.path().join("a"), d.path().join("out"), true).await?;
    assert_eq!(a.home, protocol::Home::None);
    assert_eq!(a.relay_diagnostic(), "Disabled");
    assert_eq!(a.endpoint.addr().relay_urls().count(), 0);
    assert!(!a.home_move_blocked());
    let id = a.endpoint.id();
    a.endpoint.close().await;
    // Moving after a dropped own relay keeps the identity, and internet
    // help off still means no relay at all.
    let (b, _) = Node::bind_home(
        d.path().join("a"),
        d.path().join("out"),
        true,
        "Bloop".into(),
        true,
    )
    .await?;
    assert_eq!(b.endpoint.id(), id);
    assert_eq!(b.home, protocol::Home::None);
    assert_eq!(b.endpoint.addr().relay_urls().count(), 0);
    b.endpoint.close().await;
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
