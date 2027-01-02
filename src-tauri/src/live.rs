//! Telling the window about transfers as they move, so it need not keep asking.
//!
//! Only what a tick can safely change travels here: how far a transfer is and
//! how fast. A change of state makes the window ask for the whole picture.
//! Every answer about jobs, pushed or asked for, carries a number from one
//! counter, taken while the jobs are read, so a higher number is never older.
use crate::*;
use std::sync::Weak;

/// About 13 a second: smooth to watch, and no more.
const TICK: std::time::Duration = std::time::Duration::from_millis(75);
/// How often to look while no transfer goes on.
const IDLE: std::time::Duration = std::time::Duration::from_millis(600);
/// Somebody opened the window.
pub(crate) static OPENED: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Read something about the jobs and give the reading its place in order.
pub(crate) fn ordered<T>(read: impl FnOnce() -> T) -> (u64, T) {
    static ORDER: Mutex<u64> = Mutex::new(0);
    let mut last = ORDER.lock().unwrap_or_else(|e| e.into_inner());
    let value = read();
    *last += 1;
    (*last, value)
}

/// The part of a transfer that moves. File lists, notes and messages travel
/// only in the whole picture; a transfer that is over just says so.
fn pulse(p: &Progress) -> Value {
    if ended(&p.state) {
        return json!({"id": p.id, "state": p.state});
    }
    json!({
        "id": p.id,
        "state": p.state,
        "total": p.total,
        "done": p.done,
        "speed": p.speed,
        "route": p.route,
        "rtt": p.rtt,
        "error": p.error,
        "stalled": p.stalled,
        "failed": p.failed,
    })
}

/// What was last sent, so that nothing is sent while nothing changes.
#[derive(Default)]
pub(crate) struct Feed(Value);
impl Feed {
    pub(crate) fn next(&mut self, n: &Node) -> Option<Value> {
        let (seq, jobs) = ordered(|| {
            let mut jobs: Vec<Progress> = (n.jobs.lock().unwrap().values())
                .map(|j| j.snapshot())
                .collect();
            jobs.sort_by(|a, b| a.id.cmp(&b.id));
            jobs
        });
        self.changed(seq, jobs.iter().map(pulse).collect())
    }
    fn changed(&mut self, seq: u64, jobs: Value) -> Option<Value> {
        if jobs == self.0 {
            return None;
        }
        self.0 = jobs;
        Some(json!({"seq": seq, "jobs": self.0}))
    }
}

/// Is the window open? It may be behind others.
pub(crate) fn seen(app: &AppHandle) -> bool {
    app.get_webview_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(true))
}
pub(crate) async fn run(app: AppHandle) {
    let mut feed = Feed::default();
    let mut of = Weak::new();
    let mut wait = IDLE;
    loop {
        tokio::time::sleep(wait).await;
        wait = IDLE;
        // A hidden window asks afresh when it is shown, and until then nothing wakes the
        // computer for it.
        if !seen(&app) {
            OPENED.notified().await;
            continue;
        }
        let Some(n) = app.state::<Desktop>().node.read().await.clone() else {
            continue;
        };
        if n.jobs
            .lock()
            .unwrap()
            .values()
            .any(|j| !ended(&j.snapshot().state))
        {
            wait = TICK;
        }
        if !std::ptr::eq(of.as_ptr(), Arc::as_ptr(&n)) {
            (of, feed) = (Arc::downgrade(&n), Feed::default());
        }
        if let Some(payload) = feed.next(&n) {
            let _ = app.emit_to("main", "jobs", payload);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_sent_while_nothing_changes() {
        let mut feed = Feed::default();
        let first = json!([{"id": "a", "done": 1}]);
        assert!(feed.changed(1, first.clone()).is_some());
        assert!(feed.changed(2, first).is_none());
        let next = feed.changed(3, json!([{"id": "a", "done": 2}])).unwrap();
        assert_eq!(next["seq"], 3);
        // The last job leaving is a change too.
        assert!(feed.changed(4, json!([])).is_some());
    }

    /// A tick goes out 13 times a second, so it must not carry file lists,
    /// and transfers that are over cost next to nothing.
    #[test]
    fn a_tick_stays_small_however_much_a_transfer_lists() {
        let long: Vec<PathBuf> = (0..500)
            .map(|i| PathBuf::from(format!("/a/folder/with/a/long/name/photo-{i}.jpg")))
            .collect();
        let mut p = Progress {
            id: "a".into(),
            state: "Transferring".into(),
            done: 7,
            speed: 2.5,
            route: "Direct".into(),
            received: long.clone(),
            sources: long,
            message: "m".repeat(4000),
            notes: vec!["n".repeat(200); 100],
            ..Default::default()
        };
        let going = pulse(&p);
        assert!(going.to_string().len() < 600, "{going}");
        for (key, value) in [
            ("id", json!("a")),
            ("done", json!(7)),
            ("speed", json!(2.5)),
        ] {
            assert_eq!(going[key], value);
        }
        assert_eq!(going["state"], "Transferring");
        p.state = "Complete".into();
        assert_eq!(pulse(&p), json!({"id": "a", "state": "Complete"}));
    }

    #[test]
    fn a_higher_number_is_never_an_older_reading() {
        let moved = std::sync::atomic::AtomicU64::new(0);
        let read = || ordered(|| moved.fetch_add(1, std::sync::atomic::Ordering::SeqCst));
        let mut all: Vec<(u64, u64)> = std::thread::scope(|s| {
            let threads: Vec<_> = (0..4)
                .map(|_| s.spawn(|| (0..500).map(|_| read()).collect::<Vec<_>>()))
                .collect();
            threads
                .into_iter()
                .flat_map(|t| t.join().unwrap())
                .collect()
        });
        all.sort_unstable();
        assert!(all.windows(2).all(|w| w[0].1 < w[1].1));
    }

    #[test]
    fn ticks_come_between_ten_and_fifteen_a_second() {
        let rate = 1.0 / TICK.as_secs_f64();
        assert!((10.0..=15.0).contains(&rate), "{rate}");
    }
}
