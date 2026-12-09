//! The commands' work, end to end between two apps on loopback: offer, accept, progress,
//! withdraw; nothing moves before acceptance, only picked paths go, and no file byte reaches the
//! webview (what the commands return and every event they send).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::event::{Direction, Emit, State, TransferEvent};
use super::{Listen, Native};

const LIMIT: Duration = Duration::from_secs(60);
/// Text that fills the file sent, so any of its bytes in a reply or event would show.
const MARKER: &str = "PRIVATE-FILE-CONTENT-";

/// A temp folder named `bloop-…` (found by `npm run clean:temp`), removed on drop.
pub(super) struct TempDir(pub(super) PathBuf);

impl TempDir {
    pub(super) fn new(label: &str) -> Self {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("bloop-desktop-{label}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// An app on loopback and the events it sent.
pub(super) fn app() -> (Native, Arc<Mutex<Vec<TransferEvent>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let emit: Emit = Arc::new(move |event| sink.lock().unwrap().push(event));
    (Native::new(Listen::Loopback, emit), seen)
}

/// A 6 MiB file of the marker text and a folder holding a small one; their paths.
fn files(src: &Path) -> Vec<PathBuf> {
    let big = src.join("notes.txt");
    fs::write(&big, MARKER.repeat(6 * (1 << 20) / MARKER.len())).unwrap();
    let folder = src.join("Folder");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("small.txt"), MARKER).unwrap();
    vec![big, folder]
}

fn strings(paths: &[PathBuf]) -> Vec<String> {
    paths.iter().map(|path| path.display().to_string()).collect()
}

/// Waits until an event from `id` reaches a final state; all of `id`'s events.
async fn until_over(seen: &Mutex<Vec<TransferEvent>>, id: &str) -> Vec<TransferEvent> {
    loop {
        let events: Vec<_> = seen.lock().unwrap().iter().filter(|e| e.id == id).cloned().collect();
        if events.iter().any(|e| matches!(e.state, State::Done | State::Failed | State::Withdrawn)) {
            return events;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

pub(super) fn names(dir: &Path) -> Vec<String> {
    let mut found: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    found.sort();
    found
}

#[tokio::test(flavor = "multi_thread")]
async fn an_accepted_offer_arrives_with_progress_and_no_file_bytes_in_the_webview() {
    tokio::time::timeout(LIMIT, async {
        let (src, dst) = (TempDir::new("cmd-src"), TempDir::new("cmd-dst"));
        let paths = files(&src.0);
        let ((sender, sent), (receiver, received)) = (app(), app());
        sender.picked().allow(paths.clone());
        let offer = sender.offer(strings(&paths)).await.unwrap();
        let total = fs::metadata(&paths[0]).unwrap().len() + MARKER.len() as u64;
        assert_eq!((offer.files, offer.folders, offer.bytes), (2, 1, total));

        let id = receiver.accept(&offer.ticket, dst.0.clone()).await.unwrap();
        let got = until_over(&received, &id).await;
        let gave = until_over(&sent, &offer.id).await;

        assert_eq!(names(&dst.0), ["Folder", "notes.txt"]);
        assert_eq!(fs::read(dst.0.join("notes.txt")).unwrap(), fs::read(&paths[0]).unwrap());
        assert_eq!(fs::read(dst.0.join("Folder").join("small.txt")).unwrap(), MARKER.as_bytes());

        assert_eq!(gave[0].state, State::Waiting, "an offer starts waiting");
        assert_eq!(gave[0].done, 0);
        let last = gave.last().unwrap();
        assert_eq!((last.direction, last.state, last.done, last.total, last.files), (Direction::Send, State::Done, total, total, 2));
        let last = got.last().unwrap();
        assert_eq!((last.direction, last.state, last.done, last.total), (Direction::Receive, State::Done, total, total));
        assert_eq!(last.saved.len(), 2);
        for events in [&gave, &got] {
            assert!(events.windows(2).all(|w| w[0].done <= w[1].done), "progress never goes back");
        }

        // Everything the webview got: the offer, the accept's id, and every event.
        let mut shown = serde_json::to_string(&offer).unwrap() + &id;
        for event in gave.iter().chain(&got) {
            shown += &serde_json::to_string(event).unwrap();
        }
        assert!(!shown.contains(&MARKER[..8]), "file bytes reached the webview");
    })
    .await
    .expect("finishes in time");
}

/// The download folder already holds files with the same names: they stay as they were, and the
/// arrivals are saved beside them, numbered, as the old path's browser download does.
#[tokio::test(flavor = "multi_thread")]
async fn arrivals_never_replace_what_is_already_in_the_download_folder() {
    tokio::time::timeout(LIMIT, async {
        let (src, dst) = (TempDir::new("cmd-keep-src"), TempDir::new("cmd-keep-dst"));
        let paths = files(&src.0);
        fs::write(dst.0.join("notes.txt"), "mine").unwrap();
        fs::create_dir_all(dst.0.join("Folder")).unwrap();
        fs::write(dst.0.join("Folder").join("small.txt"), "also mine").unwrap();
        let ((sender, _), (receiver, received)) = (app(), app());
        sender.picked().allow(paths.clone());
        let offer = sender.offer(strings(&paths)).await.unwrap();
        let id = receiver.accept(&offer.ticket, dst.0.clone()).await.unwrap();
        let last = until_over(&received, &id).await.pop().unwrap();
        assert_eq!(last.state, State::Done);

        assert_eq!(names(&dst.0), ["Folder", "Folder (1)", "notes (1).txt", "notes.txt"]);
        assert_eq!(fs::read(dst.0.join("notes.txt")).unwrap(), b"mine");
        assert_eq!(fs::read(dst.0.join("Folder").join("small.txt")).unwrap(), b"also mine");
        assert_eq!(fs::read(dst.0.join("notes (1).txt")).unwrap(), fs::read(&paths[0]).unwrap());
        assert_eq!(fs::read(dst.0.join("Folder (1)").join("small.txt")).unwrap(), MARKER.as_bytes());
        // What the webview shows ("In Downloads", with the path) is where they really are.
        let mut saved: Vec<PathBuf> = last.saved.iter().map(PathBuf::from).collect();
        saved.sort();
        assert_eq!(saved, [dst.0.join("Folder (1)").join("small.txt"), dst.0.join("notes (1).txt")]);
    })
    .await
    .expect("finishes in time");
}

#[tokio::test(flavor = "multi_thread")]
async fn only_picked_paths_can_be_offered() {
    let src = TempDir::new("cmd-unpicked");
    let paths = files(&src.0);
    let (sender, sent) = app();
    sender.picked().allow([paths[0].clone()]);
    let refused = sender.offer(strings(&paths)).await;
    assert!(refused.unwrap_err().starts_with("not picked"));
    // A path inside a picked folder, or leading out of one, isn't picked either.
    sender.picked().allow([paths[1].clone()]);
    for sneaky in [paths[1].join("small.txt"), paths[1].join("..").join("notes.txt")] {
        assert!(sender.offer(strings(&[sneaky])).await.is_err());
    }
    assert!(sender.offer(Vec::new()).await.is_err(), "nothing to send");
    assert!(sender.outbox.get().is_none(), "refused before the endpoint even started");
    assert!(sent.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_moves_before_acceptance_and_a_withdrawn_offer_cant_be_fetched() {
    tokio::time::timeout(LIMIT, async {
        let (src, dst) = (TempDir::new("cmd-wait-src"), TempDir::new("cmd-wait-dst"));
        let paths = files(&src.0);
        let ((sender, sent), (receiver, received)) = (app(), app());
        sender.picked().allow(paths.clone());
        let offer = sender.offer(strings(&paths)).await.unwrap();

        tokio::time::sleep(Duration::from_secs(1)).await;
        let events = sent.lock().unwrap().clone();
        assert_eq!(events.len(), 1, "{events:?}");
        assert_eq!((events[0].state, events[0].done), (State::Waiting, 0), "waiting, nothing sent");
        assert!(received.lock().unwrap().is_empty());
        assert!(receiver.outbox.get().is_none(), "the receiver hasn't even started its endpoint");

        assert!(sender.withdraw(&offer.id).await);
        assert!(!sender.withdraw(&offer.id).await, "only once");
        let gave = until_over(&sent, &offer.id).await;
        assert_eq!(gave.last().unwrap().state, State::Withdrawn);

        let id = receiver.accept(&offer.ticket, dst.0.clone()).await.unwrap();
        let got = until_over(&received, &id).await;
        let last = got.last().unwrap();
        assert_eq!(last.state, State::Failed);
        assert_eq!(last.error.as_deref(), Some("the sender has no such offer any more"));
        assert!(names(&dst.0).is_empty(), "nothing arrived");

        assert!(receiver.accept("not a ticket", dst.0.clone()).await.is_err());
        assert!(!sender.withdraw("send-999").await);
    })
    .await
    .expect("finishes in time");
}
