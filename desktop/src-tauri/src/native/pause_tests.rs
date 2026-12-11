//! Pause, resume and cancel through the commands' work, between two apps on loopback (item 40).

use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use super::event::{Direction, State, TransferEvent};
use super::tests::{TempDir, app, names};

const LIMIT: Duration = Duration::from_secs(90);
const MIB: usize = 1 << 20;

/// A 200 MiB file (13 parts), different at every place, so a byte out of place shows. Big enough
/// that it is still going at the first progress event (250 ms).
fn big(src: &Path) -> String {
    let path = src.join("movie.bin");
    let data: Vec<u8> = (0..200 * MIB).map(|i| (i as u8).wrapping_mul(13) ^ (i >> 20) as u8).collect();
    fs::write(&path, data).unwrap();
    path.display().to_string()
}

/// How long one wait may last before the test says which wait it was, and what it had seen.
const STEP: Duration = Duration::from_secs(60);

fn story(seen: &Mutex<Vec<TransferEvent>>, id: &str) -> String {
    let events: Vec<_> = seen.lock().unwrap().iter().filter(|e| e.id == id).map(|e| format!("{:?}@{}", e.state, e.done)).collect();
    format!("events for {id}: {events:?}")
}

/// Waits for an event from `id` in `state`; returns it.
async fn until(seen: &Mutex<Vec<TransferEvent>>, id: &str, state: State) -> TransferEvent {
    let wait = async {
        loop {
            if let Some(event) = seen.lock().unwrap().iter().find(|e| e.id == id && e.state == state) {
                return event.clone();
            }
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    };
    match tokio::time::timeout(STEP, wait).await {
        Ok(event) => event,
        Err(_) => panic!("never saw {state:?}; {}", story(seen, id)),
    }
}

/// Waits until `id` has reported more than `bytes` done.
async fn past(seen: &Mutex<Vec<TransferEvent>>, id: &str, bytes: u64) {
    loop {
        if seen.lock().unwrap().iter().any(|e| e.id == id && e.done > bytes) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

fn partials(dir: &Path) -> Vec<String> {
    names(dir).into_iter().filter(|name| name.starts_with(".bloop-")).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_receive_pauses_and_resumes_from_what_it_kept() {
    tokio::time::timeout(LIMIT, async {
        let (src, dst) = (TempDir::new("pause-src"), TempDir::new("pause-dst"));
        let path = big(&src.0);
        let ((sender, sent), (receiver, received)) = (app(), app());
        sender.picked().allow([path.clone().into()]);
        let offer = sender.offer(vec![path.clone()]).await.unwrap();
        let id = receiver.accept(&offer.ticket, dst.0.clone()).await.unwrap();

        past(&received, &id, 0).await;
        assert!(receiver.pause(&id));
        let paused = until(&received, &id, State::Paused).await;
        until(&sent, &offer.id, State::Paused).await;
        assert!(paused.done < offer.bytes, "paused before the end");
        assert!(!partials(&dst.0).is_empty(), "the partial file stays while paused");
        assert!(!names(&dst.0).contains(&"movie.bin".to_owned()));

        assert!(receiver.resume(&id));
        let done = until(&received, &id, State::Done).await;
        assert_eq!(done.done, offer.bytes);
        assert_eq!(fs::read(&path).unwrap(), fs::read(dst.0.join("movie.bin")).unwrap());
        assert_eq!(names(&dst.0), ["movie.bin"]);
        until(&sent, &offer.id, State::Done).await;

        // The resumed go started at what was kept (whole chunks only, so up to one short chunk
        // per lane below where it paused), never from nothing, and only went up from there.
        let events: Vec<_> = received.lock().unwrap().iter().filter(|e| e.id == id).cloned().collect();
        let resumed = &events[events.iter().position(|e| e.state == State::Paused).unwrap() + 1..];
        assert!(resumed[0].done + 4 * MIB as u64 >= paused.done, "resumed at {} after pausing at {}", resumed[0].done, paused.done);
        assert!(resumed[0].done > 0);
        for pair in resumed.windows(2) {
            assert!(pair[1].done >= pair[0].done, "{} after {}", pair[1].done, pair[0].done);
        }
        assert!(!receiver.resume(&"receive-none".to_owned()));
    })
    .await
    .expect("finishes in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_from_either_side_leaves_no_partial_file() {
    tokio::time::timeout(LIMIT, async {
        let src = TempDir::new("cancel-src");
        let path = big(&src.0);
        let ((sender, sent), (receiver, received)) = (app(), app());
        sender.picked().allow([path.clone().into()]);

        // The receiver cancels while it arrives, then while paused.
        for pause_first in [false, true] {
            let dst = TempDir::new("cancel-dst");
            let offer = sender.offer(vec![path.clone()]).await.unwrap();
            let id = receiver.accept(&offer.ticket, dst.0.clone()).await.unwrap();
            past(&received, &id, 0).await;
            if pause_first {
                receiver.pause(&id);
                until(&received, &id, State::Paused).await;
                assert!(!partials(&dst.0).is_empty());
            }
            assert!(receiver.cancel(&id));
            until(&received, &id, State::Cancelled).await;
            assert_eq!(names(&dst.0), Vec::<String>::new(), "pause first: {pause_first}");
            if !pause_first {
                until(&sent, &offer.id, State::Cancelled).await;
            } else {
                // Paused, the sender heard nothing; the webview tells it, and it cancels too.
                assert!(sender.cancel(&offer.id));
                until(&sent, &offer.id, State::Cancelled).await;
            }
        }

        // The sender cancels while it goes.
        let dst = TempDir::new("cancel-dst");
        let offer = sender.offer(vec![path.clone()]).await.unwrap();
        let id = receiver.accept(&offer.ticket, dst.0.clone()).await.unwrap();
        past(&received, &id, 0).await;
        assert!(sender.cancel(&offer.id));
        until(&sent, &offer.id, State::Cancelled).await;
        until(&received, &id, State::Cancelled).await;
        assert_eq!(names(&dst.0), Vec::<String>::new());
        assert!(!sender.cancel(&offer.id), "once");
        assert!(sent.lock().unwrap().iter().all(|e| e.direction == Direction::Send));
    })
    .await
    .expect("finishes in time");
}
