//! What people decide must hold: cancel is final, one bad file never sinks the
//! rest, nothing is overwritten, and both sides learn why something failed.
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    sync::mpsc::UnboundedReceiver,
    time::{sleep, timeout},
};
use transfer_core::*;

struct Pair {
    dir: tempfile::TempDir,
    a: Arc<Node>,
    b: Arc<Node>,
    events: UnboundedReceiver<Progress>,
    out: PathBuf,
}
impl Pair {
    async fn new(trusted: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        fs::create_dir_all(&out).unwrap();
        let (a, _) = Node::bind(dir.path().join("a"), dir.path().join("aout"), true)
            .await
            .unwrap();
        let (b, events) = Node::bind(dir.path().join("b"), out.clone(), true)
            .await
            .unwrap();
        if trusted {
            b.trusted.lock().unwrap().push(a.endpoint.id().to_string());
        }
        Self {
            dir,
            a,
            b,
            events,
            out,
        }
    }
    fn file(&self, name: &str, data: &[u8]) -> PathBuf {
        let p = self.dir.path().join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, data).unwrap();
        p
    }
    fn push(&self, paths: Vec<PathBuf>) -> Arc<Job> {
        let port = self.b.endpoint.bound_sockets();
        let port = port.iter().find(|a| a.is_ipv4()).unwrap().port();
        let to =
            EndpointAddr::new(self.b.endpoint.id()).with_ip_addr(([127, 0, 0, 1], port).into());
        self.a.push(to, prepare(paths).unwrap()).unwrap()
    }
    fn incoming(&self) -> Arc<Job> {
        self.b.jobs.lock().unwrap().values().next().unwrap().clone()
    }
    async fn close(self) {
        self.a.endpoint.close().await;
        self.b.endpoint.close().await;
    }
}
fn noise(n: usize) -> Vec<u8> {
    let mut x = 0x12345678u64;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect()
}
fn list(p: &Path) -> Vec<String> {
    let mut v: Vec<_> = fs::read_dir(p)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}
async fn until(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "timed out waiting for {what}"
        );
        sleep(Duration::from_millis(1)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn receiver_cancel_is_final() {
    let data = noise(64 * CHUNK);
    for _ in 0..12 {
        let mut p = Pair::new(false).await;
        let sent = p.push(vec![p.file("big.mov", &data)]);
        assert_eq!(p.events.recv().await.unwrap().state, "Request");
        p.incoming().action.send_replace(Action::Accept);
        until("progress", || p.incoming().snapshot().done > 4 << 20).await;
        let job = p.incoming();
        job.action.send_replace(Action::Cancel);
        until("sender to stop", || sent.snapshot().state == "Canceled").await;
        assert_eq!(sent.snapshot().error, "Canceled on the other device");
        // Long enough for the retry that used to restart it.
        sleep(Duration::from_millis(1500)).await;
        assert!(Arc::ptr_eq(&job, &p.incoming()), "the transfer restarted");
        assert_eq!(job.snapshot().state, "Canceled");
        assert_eq!(list(&p.out), Vec::<String>::new());
        p.close().await;
    }
}

/// The copy loop can see a cancel and stop before the task watching for it
/// runs. Setting it without waking the watcher makes that order certain.
#[tokio::test(flavor = "multi_thread")]
async fn receiver_cancel_seen_first_by_the_copy_still_reaches_the_sender() {
    let mut p = Pair::new(false).await;
    let sent = p.push(vec![p.file("big.mov", &noise(64 * CHUNK))]);
    assert_eq!(p.events.recv().await.unwrap().state, "Request");
    p.incoming().action.send_replace(Action::Accept);
    until("progress", || p.incoming().snapshot().done > 4 << 20).await;
    let job = p.incoming();
    job.action.send_if_modified(|a| {
        *a = Action::Cancel;
        false
    });
    until("receiver to stop", || job.snapshot().state == "Canceled").await;
    until("sender to stop", || {
        !matches!(
            sent.snapshot().state.as_str(),
            "Transferring" | "Queued" | "Awaiting acceptance"
        )
    })
    .await;
    assert_eq!(sent.snapshot().state, "Canceled");
    assert_eq!(sent.snapshot().error, "Canceled on the other device");
    assert_eq!(list(&p.out), Vec::<String>::new());
    p.close().await;
}

/// A busy computer can lose the word that ends the connection. The sender then
/// calls back, and has to hear that it was canceled, not that it was declined.
#[tokio::test(flavor = "multi_thread")]
async fn a_sender_that_missed_the_cancel_hears_it_when_it_calls_back() {
    let mut p = Pair::new(false).await;
    let file = p.file("big.mov", &noise(64 * CHUNK));
    let first = p.push(vec![file.clone()]);
    assert_eq!(p.events.recv().await.unwrap().state, "Request");
    p.incoming().action.send_replace(Action::Accept);
    until("progress", || p.incoming().snapshot().done > 4 << 20).await;
    let job = p.incoming();
    job.action.send_replace(Action::Cancel);
    until("both to stop", || {
        ended(&job.snapshot().state) && ended(&first.snapshot().state)
    })
    .await;
    // The same offer again at once is what such a sender makes.
    let port = p.b.endpoint.bound_sockets();
    let port = port.iter().find(|a| a.is_ipv4()).unwrap().port();
    let to = EndpointAddr::new(p.b.endpoint.id()).with_ip_addr(([127, 0, 0, 1], port).into());
    let again = p.a.push(to, prepare(vec![file]).unwrap()).unwrap();
    until("the second to stop", || ended(&again.snapshot().state)).await;
    assert_eq!(again.snapshot().state, "Canceled");
    assert_eq!(again.snapshot().error, "Canceled on the other device");
    assert!(Arc::ptr_eq(&job, &p.incoming()), "nobody is asked again");
    assert_eq!(list(&p.out), Vec::<String>::new());
    p.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn sender_cancel_cleans_up_the_receiver() {
    let p = Pair::new(true).await;
    let sent = p.push(vec![p.file("big.mov", &noise(200 * CHUNK))]);
    until("progress", || sent.snapshot().done > 8 << 20).await;
    sent.action.send_replace(Action::Cancel);
    until("receiver to stop", || {
        p.incoming().snapshot().state == "Canceled"
    })
    .await;
    assert_eq!(
        p.incoming().snapshot().error,
        "Canceled on the other device"
    );
    assert_eq!(list(&p.out), Vec::<String>::new());
    // Sending again on purpose is a new decision and works.
    let id = sent.snapshot().id;
    p.a.retry(&id).unwrap().wait().await.unwrap();
    assert_eq!(list(&p.out), ["big.mov"]);
    p.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn name_clash_is_numbered_and_the_batch_arrives() {
    let p = Pair::new(true).await;
    fs::write(p.out.join("IMG_1.jpg"), b"an older photo").unwrap();
    let files: Vec<_> = (1..=8)
        .map(|i| p.file(&format!("src/IMG_{i}.jpg"), &noise(CHUNK + i)))
        .collect();
    // The numbered name is taken by another file in the same batch.
    let decoy = p.file("src/IMG_1 (2).jpg", b"decoy");
    let mut all = files.clone();
    all.push(decoy);
    p.push(all.clone()).wait().await.unwrap();
    assert_eq!(
        fs::read(p.out.join("IMG_1.jpg")).unwrap(),
        b"an older photo"
    );
    assert_eq!(fs::read(p.out.join("IMG_1 (2).jpg")).unwrap(), b"decoy");
    assert_eq!(
        fs::read(p.out.join("IMG_1 (3).jpg")).unwrap(),
        fs::read(&files[0]).unwrap()
    );
    assert_eq!(list(&p.out).len(), 10);
    until("receiver", || p.incoming().snapshot().state == "Complete").await;
    assert_eq!(
        p.incoming().snapshot().notes,
        ["IMG_1.jpg saved as IMG_1 (3).jpg"]
    );
    // Sending the same files again finds them and adds nothing.
    p.push(all).wait().await.unwrap();
    assert_eq!(list(&p.out).len(), 10);
    p.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn one_changed_file_does_not_stop_the_others() {
    let p = Pair::new(true).await;
    let files: Vec<_> = (0..12)
        .map(|i| p.file(&format!("src/{i:02}.bin"), &noise(2 * CHUNK + i)))
        .collect();
    let share = prepare(files.clone()).unwrap();
    fs::write(&files[1], b"edited after selecting").unwrap();
    fs::remove_file(&files[2]).unwrap();
    let to = {
        let port = p.b.endpoint.bound_sockets();
        let port = port.iter().find(|a| a.is_ipv4()).unwrap().port();
        EndpointAddr::new(p.b.endpoint.id()).with_ip_addr(([127, 0, 0, 1], port).into())
    };
    let sent = p.a.push(to, share).unwrap();
    assert!(
        timeout(Duration::from_secs(20), sent.wait())
            .await
            .unwrap()
            .is_err()
    );
    until("receiver", || p.incoming().snapshot().state == "Failed").await;
    let (tx, rx) = (sent.snapshot(), p.incoming().snapshot());
    assert!(
        tx.error.starts_with("Saved 10 of 12 files."),
        "{}",
        tx.error
    );
    assert_eq!(tx.error, rx.error);
    assert_eq!(rx.failed, 2);
    assert!(
        tx.notes
            .iter()
            .any(|n| n == "01.bin: Changed since it was selected. Select it again."),
        "{:?}",
        tx.notes
    );
    assert!(
        tx.notes
            .iter()
            .any(|n| n == "02.bin: It was moved or deleted")
    );
    let saved = list(&p.out);
    assert_eq!(saved.iter().filter(|n| n.ends_with(".bin")).count(), 10);
    // Put the originals back: retry sends only what is missing.
    fs::write(&files[1], noise(2 * CHUNK + 1)).unwrap();
    fs::write(&files[2], noise(2 * CHUNK + 2)).unwrap();
    let again = p.a.retry(&tx.id).unwrap();
    again.wait().await.unwrap();
    assert!(again.snapshot().resumed >= 10 * 2 * CHUNK as u64);
    assert_eq!(list(&p.out).len(), 12);
    p.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn lost_link_resumes_without_reporting_failure() {
    let mut p = Pair::new(true).await;
    let src = p.file("big.mov", &noise(200 * CHUNK));
    let sent = p.push(vec![src.clone()]);
    until("progress", || sent.snapshot().done > 40 << 20).await;
    p.incoming().disconnect();
    sent.wait().await.unwrap();
    assert!(sent.snapshot().resumed > 0);
    assert_eq!(hash(&src).unwrap(), hash(&p.out.join("big.mov")).unwrap());
    let mut states = vec![];
    while let Ok(Some(e)) = timeout(Duration::from_secs(1), p.events.recv()).await {
        states.push(e.state);
    }
    assert_eq!(states, ["Receiving", "Complete"]);
    p.close().await;
}

#[cfg(unix)]
#[test]
fn selection_skips_what_cannot_be_sent() {
    let d = tempfile::tempdir().unwrap();
    let project = d.path().join("project");
    fs::create_dir(&project).unwrap();
    fs::write(project.join("a.txt"), b"a").unwrap();
    std::os::unix::fs::symlink("a.txt", project.join("latest")).unwrap();
    let share = prepare(vec![project.clone()]).unwrap();
    assert_eq!(share.manifest.0.len(), 2);
    assert_eq!(share.skipped, ["project/latest: Links are not sent"]);
    // Same names from different places arrive side by side.
    let mut reports = vec![];
    for dir in ["x", "y"] {
        let dir = d.path().join(dir);
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("report.pdf"), dir.to_string_lossy().as_bytes()).unwrap();
        reports.push(dir.join("report.pdf"));
    }
    reports.push(reports[0].clone());
    let share = prepare(reports).unwrap();
    let names: Vec<_> = share.manifest.0.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["report (2).pdf", "report.pdf"]);
    // Nothing usable is still an error, with the reason.
    let e = prepare(vec![project.join("latest")]).err().unwrap();
    assert!(e.to_string().contains("Links are not sent"), "{e}");
}

#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn received_files_are_quarantined() {
    let p = Pair::new(true).await;
    let src = p.file("run.command", b"#!/bin/sh\necho hi\n");
    p.push(vec![src]).wait().await.unwrap();
    let out = std::process::Command::new("xattr")
        .args(["-p", "com.apple.quarantine"])
        .arg(p.out.join("run.command"))
        .output()
        .unwrap();
    let mark = String::from_utf8_lossy(&out.stdout);
    // flags;time;agent;id. macOS decides whether to fill in the agent name.
    assert_eq!(mark.trim().split(';').count(), 4, "{mark:?}");
    p.close().await;
}

fn address(n: &Node) -> EndpointAddr {
    let port = n.endpoint.bound_sockets();
    let port = port.iter().find(|a| a.is_ipv4()).unwrap().port();
    EndpointAddr::new(n.endpoint.id()).with_ip_addr(([127, 0, 0, 1], port).into())
}
fn requests(n: &Node) -> usize {
    n.jobs
        .lock()
        .unwrap()
        .values()
        .filter(|j| j.snapshot().state == "Request")
        .count()
}

#[tokio::test(flavor = "multi_thread")]
async fn strangers_cannot_bury_you_and_blocking_works() {
    let p = Pair::new(false).await;
    let sent: Vec<_> = (0..20)
        .map(|i| p.push(vec![p.file(&format!("{i}.txt"), &noise(100 + i))]))
        .collect();
    until("a request", || requests(&p.b) == 1).await;
    sleep(Duration::from_secs(2)).await;
    assert_eq!(
        p.b.jobs.lock().unwrap().len(),
        1,
        "one request per stranger"
    );
    // More identities do not help.
    let mut others = vec![];
    for i in 0..5 {
        let store = p.dir.path().join(format!("n{i}"));
        let (n, _) = Node::bind(store.clone(), store, true).await.unwrap();
        n.push(address(&p.b), prepare(vec![p.file("x.txt", b"x")]).unwrap())
            .unwrap();
        others.push(n);
    }
    sleep(Duration::from_secs(2)).await;
    assert_eq!(
        p.b.jobs.lock().unwrap().len(),
        3,
        "three strangers together"
    );
    // Answering one lets the next in.
    let first = p.a.endpoint.id().to_string();
    let mine = || {
        let jobs = p.b.jobs.lock().unwrap();
        jobs.values()
            .find(|j| {
                let s = j.snapshot();
                s.state == "Request" && s.peer == first
            })
            .cloned()
    };
    mine().unwrap().action.send_replace(Action::Accept);
    until("the next request", || {
        requests(&p.b) == 3 && list(&p.out).len() == 1
    })
    .await;
    // Blocking declines what is open and everything after it.
    p.b.blocked.lock().unwrap().push(first.clone());
    p.b.stop_from(&first);
    until("everything to be declined", || {
        sent.iter()
            .filter(|j| j.snapshot().state == "Declined")
            .count()
            == 19
    })
    .await;
    assert!(mine().is_none());
    for n in others {
        n.endpoint.close().await;
    }
    p.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn saved_devices_only_declines_strangers_silently() {
    let p = Pair::new(false).await;
    p.b.known_only
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let sent = p.push(vec![p.file("a.txt", b"a")]);
    until("a decline", || sent.snapshot().state == "Declined").await;
    assert!(p.b.jobs.lock().unwrap().is_empty());
    // A saved device still asks first.
    p.b.known
        .lock()
        .unwrap()
        .push(p.a.endpoint.id().to_string());
    p.push(vec![p.file("b.txt", b"b")]);
    until("a request", || requests(&p.b) == 1).await;
    p.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn too_large_is_refused_before_it_starts() {
    let p = Pair::new(true).await;
    let mut share = prepare(vec![p.file("huge.mov", b"tiny")]).unwrap();
    share.manifest.0[0].size = 1 << 60;
    let sent = p.a.push(address(&p.b), share).unwrap();
    until("a refusal", || sent.snapshot().state == "Failed").await;
    assert_eq!(
        sent.snapshot().error,
        "Not enough free disk space on the receiving computer"
    );
    assert!(list(&p.out).is_empty());
    p.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_shows_its_files_and_programs() {
    let p = Pair::new(false).await;
    p.push(vec![
        p.file("invoice.pdf.exe", b"MZ"),
        p.file("notes.txt", b"hello"),
    ]);
    until("a request", || requests(&p.b) == 1).await;
    let j = p.incoming();
    assert_eq!(j.snapshot().programs, 1);
    assert_eq!(
        j.files(),
        [("invoice.pdf.exe".into(), 2), ("notes.txt".into(), 5)]
    );
    p.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn history_survives_a_restart_only_if_wanted() {
    let p = Pair::new(true).await;
    p.b.keep_history(true);
    for name in ["one.txt", "two.txt"] {
        p.push(vec![p.file(name, name.as_bytes())])
            .wait()
            .await
            .unwrap();
    }
    until("history", || p.b.history().len() == 2).await;
    let before = p.b.history();
    assert_eq!(before[0].file, "one.txt");
    assert!(before[0].at < before[1].at);
    assert_eq!(before[0].peer, p.a.endpoint.id().to_string());
    p.b.endpoint.close().await;
    let store = p.dir.path().join("b");
    let (again, _) = Node::bind(store.clone(), p.out.clone(), true)
        .await
        .unwrap();
    again.keep_history(true);
    assert_eq!(again.history().len(), 2);
    again.keep_history(false);
    assert!(!store.join("history.json").exists());
    again.endpoint.close().await;
    p.a.endpoint.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_history_is_kept_and_reported_at_startup() {
    let d = tempfile::tempdir().unwrap();
    let store = d.path().join("store");
    fs::create_dir_all(&store).unwrap();
    fs::write(store.join("history.json"), b"{ not json").unwrap();
    let (node, _) = Node::bind(store.clone(), d.path().join("out"), true)
        .await
        .unwrap();
    node.keep_history(true);
    // The warning is there as soon as history is turned on, before any UI poll.
    let warnings = node.restore_warnings.lock().unwrap().clone();
    assert!(warnings.iter().any(|w| w.contains("history.damaged.json")));
    assert_eq!(
        fs::read(store.join("history.damaged.json")).unwrap(),
        b"{ not json"
    );
    assert!(node.history().is_empty());
    // Turning it on again does not repeat the warning.
    node.keep_history(true);
    assert_eq!(node.restore_warnings.lock().unwrap().len(), warnings.len());
    node.endpoint.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_history_warning_does_not_replace_earlier_warnings() {
    let d = tempfile::tempdir().unwrap();
    let store = d.path().join("store");
    fs::create_dir_all(&store).unwrap();
    fs::write(store.join("history.json"), b"{ not json").unwrap();
    let (node, _) = Node::bind(store.clone(), d.path().join("out"), true)
        .await
        .unwrap();
    let earlier = "A pending transfer could not be restored.".to_string();
    node.restore_warnings.lock().unwrap().push(earlier.clone());
    node.keep_history(true);
    let warnings = node.restore_warnings.lock().unwrap().clone();
    assert_eq!(warnings.first(), Some(&earlier));
    assert!(warnings.iter().any(|w| w.contains("history.damaged.json")));
    assert!(warnings.len() >= 2);
    node.endpoint.close().await;
}

#[test]
fn preparing_reports_progress_and_can_stop() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("a.bin");
    fs::write(&file, noise(3 * CHUNK)).unwrap();
    let progress = Preparing::default();
    prepare_with(vec![file.clone()], &progress).unwrap();
    let load = |n: &std::sync::atomic::AtomicU64| n.load(std::sync::atomic::Ordering::Relaxed);
    assert_eq!(load(&progress.done), 3 * CHUNK as u64);
    assert_eq!(load(&progress.total), 3 * CHUNK as u64);
    progress
        .cancel
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let e = prepare_with(vec![file], &progress).err().unwrap();
    assert_eq!(e.to_string(), "Preparing canceled");
}

fn modified(p: &Path) -> u64 {
    let t = fs::metadata(p).unwrap().modified().unwrap();
    t.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
}

/// The message and dates travel with any transfer. Only your own devices may
/// make a file runnable.
#[tokio::test(flavor = "multi_thread")]
async fn messages_and_dates_travel_with_files() {
    for own in [true, false] {
        let p = Pair::new(own).await;
        let old = p.file("old.txt", b"from last year");
        let tool = p.file("tool", b"#!/bin/sh\n");
        let date = std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        for f in [&old, &tool] {
            let f = fs::File::options().write(true).open(f).unwrap();
            f.set_modified(date).unwrap();
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let mut share = prepare(vec![old, tool]).unwrap();
        share.extra.message = format!("  Final cut\u{7},\nuse this one {}", "x".repeat(5000));
        let job = p.a.push(address(&p.b), share).unwrap();
        if !own {
            until("a request", || requests(&p.b) == 1).await;
            // It can be read before deciding.
            let message = p.incoming().snapshot().message;
            assert!(message.starts_with("Final cut,\nuse this one x"));
            assert_eq!(message.chars().count(), Extra::MESSAGE);
            p.incoming().action.send_replace(Action::Accept);
        }
        job.wait().await.unwrap();
        assert_eq!(modified(&p.out.join("old.txt")), 1_700_000_000);
        assert_eq!(modified(&p.out.join("tool")), 1_700_000_000);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |n: &str| fs::metadata(p.out.join(n)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode("old.txt"), 0o600);
            assert_eq!(mode("tool"), if own { 0o700 } else { 0o600 });
        }
        until("history", || !p.b.history().is_empty()).await;
        assert!(p.b.history()[0].message.starts_with("Final cut"));
        p.close().await;
    }
}

/// Accepting a friend's files without asking does not make them your device:
/// what they send still cannot run by itself.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn an_auto_accepted_friend_cannot_send_programs() {
    use people::{People, Perm, Tier};
    use std::os::unix::fs::PermissionsExt;
    for (tier, mode) in [(Tier::Own, 0o700), (Tier::Trusted, 0o600)] {
        let p = Pair::new(true).await;
        let key = p.a.endpoint.id().to_string();
        let mut book = People::load(&serde_json::json!({"saved": {(&key): "Sam"}}));
        let sam = book.device(&key).unwrap().0.id.clone();
        book.set_tier(&sam, tier).unwrap();
        book.set_permission(&sam, Perm::AutoAccept, true).unwrap();
        *p.b.people.lock().unwrap() = book;
        let tool = p.file("tool", b"#!/bin/sh\n");
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        p.push(vec![tool]).wait().await.unwrap();
        let got = fs::metadata(p.out.join("tool")).unwrap().permissions();
        assert_eq!(got.mode() & 0o777, mode, "{tier:?}");
        p.close().await;
    }
}

/// Many files at once must arrive complete, and leave nothing behind.
#[tokio::test(flavor = "multi_thread")]
async fn many_small_files_arrive_intact() {
    let p = Pair::new(true).await;
    for i in 0..600 {
        p.file(
            &format!("lots/{}/{i}.txt", i % 7),
            format!("file {i}").as_bytes(),
        );
    }
    p.file("lots/empty", b"");
    p.file("lots/large.bin", &noise(3 * CHUNK + 5));
    let lots = p.dir.path().join("lots");
    p.push(vec![lots.clone()]).wait().await.unwrap();
    let mut seen = 0;
    for i in 0..600 {
        let name = format!("{}/{i}.txt", i % 7);
        let got = fs::read(p.out.join("lots").join(&name)).unwrap();
        assert_eq!(got, format!("file {i}").as_bytes());
        seen += 1;
    }
    assert_eq!(seen, 600);
    assert_eq!(
        hash(&lots.join("large.bin")).unwrap(),
        hash(&p.out.join("lots/large.bin")).unwrap()
    );
    let files = fs::read_dir(p.out.join("lots/0")).unwrap().count();
    assert_eq!(files, 600usize.div_ceil(7), "no partial files remain");
    p.close().await;
}

/// Hashing in parallel must give the ordinary hashes at every boundary.
#[test]
fn parallel_hashes_match() {
    let d = tempfile::tempdir().unwrap();
    for n in [
        0,
        1,
        CHUNK - 1,
        CHUNK,
        CHUNK + 1,
        16 * CHUNK,
        17 * CHUNK + 3,
    ] {
        let file = d.path().join(format!("{n}.bin"));
        let data = noise(n);
        fs::write(&file, &data).unwrap();
        let share = prepare(vec![file.clone()]).unwrap();
        let whole = *blake3::hash(&data).as_bytes();
        assert_eq!(share.manifest.0[0].hash, whole, "{n}");
        assert_eq!(hash(&file).unwrap(), whole, "{n}");
        let chunks: Vec<_> = data
            .chunks(CHUNK)
            .map(|c| *blake3::hash(c).as_bytes())
            .collect();
        assert_eq!(share.chunks[0], chunks, "{n}");
    }
}
