//! `bloop/2`, its fallback to `bloop/1`, and resuming.
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::time::{sleep, timeout};
use transfer_core::{lab::Flow, *};

struct Side {
    node: Arc<Node>,
    out: PathBuf,
}
async fn side(dir: &Path, name: &str, old: bool) -> Side {
    let out = dir.join(format!("{name}-out"));
    fs::create_dir_all(&out).unwrap();
    let flow = Flow {
        old,
        ..Flow::default()
    };
    let (node, _) = Node::bind_lab(dir.join(name), out.clone(), flow)
        .await
        .unwrap();
    Side { node, out }
}
fn trust(receiver: &Side, sender: &Side) {
    let id = sender.node.endpoint.id().to_string();
    receiver.node.trusted.lock().unwrap().push(id);
}
fn local(node: &Node) -> EndpointAddr {
    let sockets = node.endpoint.bound_sockets();
    let port = sockets.iter().find(|a| a.is_ipv4()).unwrap().port();
    EndpointAddr::new(node.endpoint.id()).with_ip_addr(([127, 0, 0, 1], port).into())
}
fn noise(len: usize, seed: u64) -> Vec<u8> {
    let mut out = vec![0; len];
    blake3::Hasher::new()
        .update(&seed.to_le_bytes())
        .finalize_xof()
        .fill(&mut out);
    out
}
/// A folder with empty, tiny, bundle-sized, unbundled and multi-piece files,
/// some of which compress.
fn selection(dir: &Path) -> (PathBuf, BTreeMap<String, Vec<u8>>) {
    let root = dir.join("Trip");
    fs::create_dir_all(root.join("sub")).unwrap();
    let mut files = BTreeMap::new();
    for i in 0..90 {
        files.insert(format!("sub/{i:02}.dat"), noise(700 + i * 37, i as u64));
    }
    files.insert("empty.txt".into(), vec![]);
    files.insert("words.log".into(), b"the same line\n".repeat(40_000));
    files.insert("middle.bin".into(), noise(600 * 1024, 200));
    files.insert("large.bin".into(), noise(5 * CHUNK + 123, 201));
    files.insert("large.log".into(), b"again and again\n".repeat(300_000));
    for (name, bytes) in &files {
        fs::write(root.join(name), bytes).unwrap();
    }
    (root, files)
}
fn check(out: &Path, files: &BTreeMap<String, Vec<u8>>) {
    for (name, bytes) in files {
        let got = fs::read(out.join("Trip").join(name)).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            blake3::hash(&got),
            blake3::hash(bytes),
            "{name} arrived different"
        );
    }
}
async fn done(job: &Job) {
    timeout(Duration::from_secs(60), job.wait())
        .await
        .expect("stalled")
        .unwrap();
}

async fn send_between(old_sender: bool, old_receiver: bool, listed: bool) {
    let d = tempfile::tempdir().unwrap();
    let a = side(d.path(), "a", old_sender).await;
    let b = side(d.path(), "b", old_receiver).await;
    trust(&b, &a);
    let (root, files) = selection(d.path());
    let share = if listed {
        list(vec![root]).unwrap()
    } else {
        prepare(vec![root]).unwrap()
    };
    let sent = a.node.push(local(&b.node), share).unwrap();
    done(&sent).await;
    check(&b.out, &files);
    // Sending the same again finds everything there and adds nothing.
    let again = a
        .node
        .push(
            local(&b.node),
            if listed {
                list(vec![d.path().join("Trip")]).unwrap()
            } else {
                prepare(vec![d.path().join("Trip")]).unwrap()
            },
        )
        .unwrap();
    done(&again).await;
    assert_eq!(walk(&b.out), walk(&d.path().join("Trip")) + 1);
}
fn walk(p: &Path) -> usize {
    fs::read_dir(p)
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|p| if p.is_dir() { 1 + walk(&p) } else { 1 })
        .sum()
}

#[tokio::test(flavor = "multi_thread")]
async fn both_new() {
    send_between(false, false, true).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn a_listed_send_reaches_an_old_receiver() {
    send_between(false, true, true).await;
}
#[tokio::test(flavor = "multi_thread")]
async fn an_old_sender_reaches_a_new_receiver() {
    send_between(true, false, false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn tickets_work_in_every_pairing() {
    for (old_sender, old_receiver) in [(false, false), (false, true), (true, false)] {
        let d = tempfile::tempdir().unwrap();
        let a = side(d.path(), "a", old_sender).await;
        let b = side(d.path(), "b", old_receiver).await;
        let (root, files) = selection(d.path());
        let share = if old_sender {
            prepare(vec![root])
        } else {
            list(vec![root])
        };
        let (ticket, _) = a.node.share(share.unwrap()).unwrap();
        let mut ticket = Ticket::parse(&ticket).unwrap();
        ticket.addr = local(&a.node);
        let job = b.node.pull(ticket).unwrap();
        while job.snapshot().state != "Request" {
            sleep(Duration::from_millis(5)).await;
        }
        job.accept(None);
        done(&job).await;
        check(&b.out, &files);
    }
}

/// A file that changed or went away leaves the others in its bundle alone.
#[tokio::test(flavor = "multi_thread")]
async fn one_bad_file_in_a_bundle_fails_alone() {
    let d = tempfile::tempdir().unwrap();
    let a = side(d.path(), "a", false).await;
    let b = side(d.path(), "b", false).await;
    trust(&b, &a);
    let (root, mut files) = selection(d.path());
    let share = list(vec![root.clone()]).unwrap();
    fs::write(root.join("sub/10.dat"), b"edited after selecting").unwrap();
    fs::remove_file(root.join("sub/11.dat")).unwrap();
    fs::write(root.join("large.bin"), b"now much shorter").unwrap();
    for gone in ["sub/10.dat", "sub/11.dat", "large.bin"] {
        files.remove(gone);
    }
    let sent = a.node.push(local(&b.node), share).unwrap();
    let end = timeout(Duration::from_secs(60), sent.wait()).await.unwrap();
    assert!(end.is_err());
    let p = sent.snapshot();
    assert!(p.error.starts_with("Saved 92 of 95 files."), "{}", p.error);
    for expected in [
        "Trip/sub/10.dat: Changed since it was selected. Select it again.",
        "Trip/sub/11.dat: It was moved or deleted",
        "Trip/large.bin: Changed since it was selected. Select it again.",
    ] {
        assert!(p.notes.iter().any(|n| n == expected), "{:?}", p.notes);
    }
    check(&b.out, &files);
    for gone in ["sub/10.dat", "sub/11.dat", "large.bin", "large.bin.part"] {
        assert!(!b.out.join("Trip").join(gone).exists(), "{gone}");
    }
}

fn receiving(node: &Node) -> Option<Arc<Job>> {
    node.jobs.lock().unwrap().values().next().cloned()
}

/// The same name, size and date over different contents: what was kept is not
/// the beginning of this file, so it starts again from nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_beginning_that_differs_restarts_at_zero() {
    let d = tempfile::tempdir().unwrap();
    let a = side(d.path(), "a", false).await;
    let b = side(d.path(), "b", false).await;
    trust(&b, &a);
    let src = d.path().join("big.bin");
    fs::write(&src, noise(200 * CHUNK, 1)).unwrap();
    let when = fs::metadata(&src).unwrap().modified().unwrap();
    let sent = a
        .node
        .push(local(&b.node), list(vec![src.clone()]).unwrap())
        .unwrap();
    while receiving(&b.node).is_none_or(|j| j.snapshot().done < 40 << 20) {
        sleep(Duration::from_millis(1)).await;
    }
    let there = receiving(&b.node).unwrap();
    there.action.send_replace(Action::Pause);
    while there.snapshot().state != "Paused" {
        sleep(Duration::from_millis(1)).await;
    }
    let new = noise(200 * CHUNK, 2);
    fs::write(&src, &new).unwrap();
    fs::File::options()
        .write(true)
        .open(&src)
        .unwrap()
        .set_modified(when)
        .unwrap();
    there.disconnect();
    done(&sent).await;
    let got = fs::read(b.out.join("big.bin")).unwrap();
    assert_eq!(blake3::hash(&got), blake3::hash(&new));
    assert_eq!(receiving(&b.node).unwrap().snapshot().resumed, 0);
}

/// Cut the connection again and again at random points; what arrives is exact.
#[tokio::test(flavor = "multi_thread")]
async fn random_cuts_still_arrive_exactly() {
    for (round, old) in [(0, false), (1, false), (2, false), (3, true)] {
        let d = tempfile::tempdir().unwrap();
        let a = side(d.path(), "a", false).await;
        let b = side(d.path(), "b", old).await;
        trust(&b, &a);
        let (root, mut files) = selection(d.path());
        let big = noise(150 * CHUNK + round, round as u64 + 7);
        fs::write(root.join("huge.bin"), &big).unwrap();
        files.insert("huge.bin".into(), big);
        let total: u64 = files.values().map(|f| f.len() as u64).sum();
        let sent = a
            .node
            .push(local(&b.node), list(vec![root]).unwrap())
            .unwrap();
        for _ in 0..3 {
            let at = rand::random::<u64>() % (total * 3 / 4);
            let waited = tokio::time::Instant::now();
            while sent.snapshot().state != "Complete"
                && receiving(&b.node).is_none_or(|j| j.snapshot().done < at)
                && waited.elapsed() < Duration::from_secs(20)
            {
                sleep(Duration::from_millis(1)).await;
            }
            if let Some(j) = receiving(&b.node) {
                j.disconnect();
            }
        }
        done(&sent).await;
        check(&b.out, &files);
        let left = fs::read_dir(b.out.join("Trip"))
            .unwrap()
            .filter(|e| {
                let name = e.as_ref().unwrap().file_name();
                name.to_string_lossy().ends_with(".part")
            })
            .count();
        assert_eq!(left, 0, "round {round} left unfinished files");
    }
}
