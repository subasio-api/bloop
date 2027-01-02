//! Keeps the fast lane free of charge. Its service gives 1,000 GB a month away and takes
//! money for more, counting what it sends to a computer that opened a lane. Bloop stops
//! long before, on each computer by itself, over any 31 days in a row.
use std::{collections::BTreeMap, path::PathBuf, sync::Mutex, time::SystemTime};

/// Two computers together stay under the free amount.
pub const MOST: u64 = 400_000_000_000;
const DAYS: u64 = 31;
/// Written down after so much more.
const NOTED: u64 = 50_000_000;

pub(crate) struct Meter {
    file: Option<PathBuf>,
    /// By the day since 1970, and what is not written down yet.
    days: Mutex<(BTreeMap<u64, u64>, u64)>,
}
impl Default for Meter {
    fn default() -> Self {
        Self::new(None)
    }
}
fn today() -> u64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.map_or(0, |t| t.as_secs() / 86_400)
}
impl Meter {
    pub(crate) fn new(file: Option<PathBuf>) -> Self {
        let kept = file.as_ref().and_then(|f| std::fs::read(f).ok());
        let days = kept.and_then(|b| serde_json::from_slice(&b).ok());
        Self {
            file,
            days: Mutex::new((days.unwrap_or_default(), 0)),
        }
    }
    /// Whether there is anything left.
    pub(crate) fn left(&self) -> bool {
        self.left_on(today())
    }
    fn left_on(&self, day: u64) -> bool {
        let days = &self.days.lock().unwrap().0;
        // A clock that was set back doesn't give anything back.
        let used: u64 = days
            .range((day + 1).saturating_sub(DAYS)..)
            .map(|d| d.1)
            .sum();
        used < MOST
    }
    pub(crate) fn add(&self, bytes: usize) {
        self.add_on(today(), bytes as u64);
    }
    fn add_on(&self, day: u64, bytes: u64) {
        let mut all = self.days.lock().unwrap();
        *all.0.entry(day).or_default() += bytes;
        all.1 += bytes;
        if all.1 >= NOTED {
            all.0.retain(|d, _| d + DAYS > day);
            self.write(&mut all);
        }
    }
    /// At the end of a lane.
    pub(crate) fn write_down(&self) {
        let mut all = self.days.lock().unwrap();
        if all.1 > 0 {
            self.write(&mut all);
        }
    }
    fn write(&self, all: &mut (BTreeMap<u64, u64>, u64)) {
        all.1 = 0;
        let Some(file) = &self.file else { return };
        let done = serde_json::to_vec(&all.0).map(|b| std::fs::write(file, b));
        if !matches!(done, Ok(Ok(()))) {
            eprintln!("What the fast lane used can't be written down");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stops_before_it_costs_and_goes_on_a_month_later() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("lane.used");
        let m = Meter::new(Some(file.clone()));
        m.write_down();
        assert!(!file.exists(), "no trace while nothing was used");
        for day in 100..110 {
            assert!(m.left_on(day));
            m.add_on(day, MOST / 10);
        }
        assert!(!m.left_on(109) && !m.left_on(130));
        // Also after Bloop was closed, and with a clock that was set back.
        let again = Meter::new(Some(file));
        assert!(!again.left_on(109) && !again.left_on(50));
        assert!(again.left_on(131), "the first day is long enough ago");
    }
}
