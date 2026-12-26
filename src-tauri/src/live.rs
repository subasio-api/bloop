//! Telling the window about transfers as they move, so it need not keep asking.
//!
//! Only what a tick can safely change travels here: how far a transfer is and
//! how fast. A change of state makes the window ask for the whole picture.
//! Every answer about jobs, pushed or asked for, carries a number from one
//! counter, taken while the jobs are read, so a higher number is never older.
use crate::*;
use std::sync::Weak;
use tauri::Emitter;

/// About 13 a second: smooth to watch, and no more.
const TICK: std::time::Duration = std::time::Duration::from_millis(75);

/// Read something about the jobs and give the reading its place in order.
pub(crate) fn ordered<T>(read: impl FnOnce() -> T) -> (u64, T) {
    static ORDER: Mutex<u64> = Mutex::new(0);
    let mut last = ORDER.lock().unwrap_or_else(|e| e.into_inner());
    let value = read();
    *last += 1;
    (*last, value)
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
        self.changed(seq, json!(jobs))
    }
    fn changed(&mut self, seq: u64, jobs: Value) -> Option<Value> {
        if jobs == self.0 {
            return None;
        }
        self.0 = jobs;
        Some(json!({"seq": seq, "jobs": self.0}))
    }
}

pub(crate) async fn run(app: AppHandle) {
    let mut feed = Feed::default();
    let mut of = Weak::new();
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        // A hidden window asks afresh when it is shown.
        let seen = app
            .get_webview_window("main")
            .is_some_and(|w| w.is_visible().unwrap_or(true));
        if !seen {
            continue;
        }
        let Some(n) = app.state::<Desktop>().node.read().await.clone() else {
            continue;
        };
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
