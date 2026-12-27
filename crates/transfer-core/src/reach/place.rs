//! Where the app keeps Reach while it is on.
use super::*;
use std::sync::MutexGuard;

/// [`Reach`] while it is on, with what the app made for it. The person can stop
/// it at any moment and from any thread, so this lock is held only to take
/// something out or put it in: never while Reach works, which may wait for the
/// disk, and never while the app makes something, which may wait for a thread
/// that waits here.
pub struct Place<X>(Mutex<Option<(Arc<Reach>, X)>>);

impl<X> Default for Place<X> {
    fn default() -> Self {
        Place(Mutex::new(None))
    }
}
impl<X> Place<X> {
    fn now(&self) -> MutexGuard<'_, Option<(Arc<Reach>, X)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn reach(&self) -> Option<Arc<Reach>> {
        self.now().as_ref().map(|(reach, _)| reach.clone())
    }
    /// What is there, or what `begin` makes.
    pub fn or_begin(&self, begin: impl FnOnce() -> (Arc<Reach>, X)) -> Arc<Reach> {
        if let Some(reach) = self.reach() {
            return reach;
        }
        let (reach, x) = begin();
        let before = self.now().replace((reach.clone(), x));
        drop(before);
        reach
    }
    /// A short look at what the app keeps beside it.
    pub fn with<T>(&self, look: impl FnOnce(&X) -> T) -> Option<T> {
        self.now().as_ref().map(|(_, x)| look(x))
    }
    /// What the window shows. It may wait for Reach.
    pub fn view<T>(&self, look: impl FnOnce(&X) -> T) -> Option<(Overview, T)> {
        let (reach, seen) = {
            let now = self.now();
            let (reach, x) = now.as_ref()?;
            (reach.clone(), look(x))
        };
        Some((reach.overview(), seen))
    }
    /// [`Reach::stop`]. Whether there was anything.
    pub fn stop(&self) -> bool {
        let reach = self.reach();
        if let Some(reach) = &reach {
            reach.stop();
        }
        reach.is_some()
    }
    /// [`Reach::stop_and_wait`].
    pub fn stop_and_wait(&self, most: Duration) -> bool {
        self.reach().is_none_or(|reach| reach.stop_and_wait(most))
    }
    /// Stops it and gives back what the app has to take away.
    pub fn end(&self) -> Option<X> {
        let (reach, x) = self.now().take()?;
        reach.stop();
        Some(x)
    }
}
