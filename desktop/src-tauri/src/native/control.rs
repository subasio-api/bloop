//! Steering transfers already under way: withdraw an offer, pause, resume or cancel.

use super::receiving::Receiving;
use super::{Native, lock};

impl Native {
    /// Takes back offer `id` if the other side hasn't come for it. False otherwise.
    pub async fn withdraw(&self, id: &str) -> bool {
        let Some((outbox, token)) = lock(&self.offers).remove(id) else { return false };
        outbox.withdraw(&token)
    }

    /// Pauses receive `id`, keeping what arrived. False if there is no such receive.
    pub fn pause(&self, id: &str) -> bool {
        self.steer(id, Receiving::pause)
    }

    /// Resumes paused receive `id` from what it kept. False if there is no such receive.
    pub fn resume(&self, id: &str) -> bool {
        self.steer(id, Receiving::resume)
    }

    /// Cancels transfer `id`, either way: a receive deletes its partial files, a send stops
    /// (waiting, paused or going) and the receiver deletes its own. False if nothing had that id.
    pub fn cancel(&self, id: &str) -> bool {
        if self.steer(id, Receiving::cancel) {
            return true;
        }
        let Some((outbox, token)) = lock(&self.offers).remove(id) else { return false };
        outbox.cancel(&token)
    }

    fn steer(&self, id: &str, how: impl FnOnce(&Receiving)) -> bool {
        let Some(receiving) = lock(&self.receiving).get(id).cloned() else { return false };
        how(&receiving);
        true
    }
}
