//! A voice on its way between two devices, 10 ms at a time.
//!
//! [`Voice`] is one end of the way to one other device, and a [`Table`] is all of
//! them. Whoever has the microphone gives it frames ([`Table::say`]) and whoever
//! has the speakers takes some ([`Table::hear`]). It opens no device and no connection itself and has no thread, so it costs
//! nothing while there is no call.
mod clean;
#[doc(hidden)]
pub use clean::room;
mod listen;
mod table;
mod talk;

pub use clean::Cleaner;
pub use listen::{How, Listener, Tally};
pub use opus::{Error, FRAME, Frame, LONG, PACKET, RATE};
pub use table::Table;
pub use talk::{Lane, Talker, open_packet, seal_packet};

use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU8, Ordering::Relaxed},
    },
    time::Instant,
};

/// How long one frame is.
pub const TIME: std::time::Duration = std::time::Duration::from_millis(10);

type Send_ = Box<dyn Fn(u32, &[u8]) + Send + Sync>;

/// One end of the way to one other device.
pub struct Voice {
    talk: Mutex<Talker>,
    listen: Mutex<Listener>,
    /// Puts a packet on its way: its number and the Opus bytes.
    send: Send_,
    over: AtomicBool,
    theirs: AtomicU8,
}
fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
impl Voice {
    pub fn new(lane: Lane, send: Send_) -> Result<Arc<Self>, Error> {
        Ok(Arc::new(Self {
            talk: Mutex::new(Talker::new(lane)?),
            listen: Mutex::new(Listener::new(lane.samples())?),
            send,
            over: AtomicBool::new(false),
            theirs: AtomicU8::new(0),
        }))
    }
    /// What goes to the other device, silence too, so that it knows that this
    /// one is there.
    pub fn say(&self, frame: &Frame) {
        if self.over.load(Relaxed) {
            return;
        }
        let mut talk = hold(&self.talk);
        if let Ok(Some((n, packet))) = talk.say(frame) {
            (self.send)(n, packet);
        }
    }
    /// The next 10 ms for the speakers. There is always something.
    pub fn hear(&self, out: &mut Frame) -> How {
        if self.over.load(Relaxed) {
            out.fill(0.);
            return How::Waiting;
        }
        hold(&self.listen).hear(Instant::now(), out)
    }
    /// A packet arrived. After the call nobody would hear it.
    pub fn take(&self, n: u32, packet: &[u8]) {
        if self.over.load(Relaxed) {
            return;
        }
        hold(&self.listen).take(n, packet, Instant::now());
    }
    /// How much of what the other device sent did not arrive, in percent.
    pub fn lost(&self) -> u8 {
        hold(&self.listen).lost()
    }
    /// The other device misses this much of what is sent from here.
    pub fn they_lose(&self, percent: u8) {
        self.theirs.store(percent, Relaxed);
        let _ = hold(&self.talk).tune(percent);
    }
    /// What was last said with [`Voice::they_lose`].
    pub fn theirs(&self) -> u8 {
        self.theirs.load(Relaxed)
    }
    pub fn tally(&self) -> Tally {
        hold(&self.listen).tally()
    }
    /// The call is over: nothing goes out any more, whatever still runs.
    pub fn end(&self) {
        self.over.store(true, Relaxed);
    }
}

/// What opens this computer's microphone and speakers. The app has it; tests
/// have one without any device.
pub trait Sound: Send + Sync {
    /// Called when somebody begins to talk, and not before. Dropping what it
    /// gives lets go of every device. Whether there is a microphone is told
    /// with [`Table::set_mic`].
    fn open(&self, table: Arc<Table>) -> Result<Box<dyn Send>, String>;
}

/// Whether so much is lost that the person should know. One look sees less than a second,
/// in which a fair line easily loses twice its usual share, so several of them count.
#[derive(Default)]
pub struct Weak(Option<f32>);
impl Weak {
    /// Told every second what [`Voice::lost`] says.
    pub fn feel(&mut self, lost: u8) -> bool {
        let lost = f32::from(lost);
        let now = self
            .0
            .map_or(lost, |before| before + (lost - before) * 0.25);
        self.0 = Some(now);
        now > 10.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Five in a hundred are lost by chance, which nobody hears, and then a third.
    #[test]
    fn a_line_is_weak_only_if_it_stays_so() {
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut looks = |percent: u64| {
            let gone = (0..88).filter(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                seed % 100 < percent
            });
            (gone.count() * 100).div_ceil(88) as u8
        };
        let mut weak = Weak::default();
        let wrong = (0..2_000).filter(|_| weak.feel(looks(5))).count();
        assert_eq!(wrong, 0, "of 2000 looks");
        let soon = (1..9).find(|_| weak.feel(looks(33)));
        assert!(soon.is_some_and(|n| n <= 2), "{soon:?}");
        let over = (1..20).find(|_| !weak.feel(looks(2)));
        assert!(over.is_some_and(|n| n <= 8), "{over:?}");
        assert!(Weak::default().feel(40), "bad from the beginning");
    }

    /// The channel to a phone keeps the voice of the last call, and the phone
    /// may go on sending.
    #[test]
    fn after_the_call_nothing_is_kept() {
        let voice = Voice::new(Lane::Rtc, Box::new(|_, _| {})).unwrap();
        voice.take(0, &[1; 60]);
        assert_eq!(hold(&voice.listen).waiting(), 1);
        voice.end();
        for n in 1..5_000 {
            voice.take(n, &[1; 60]);
        }
        assert_eq!(hold(&voice.listen).waiting(), 1);
    }
}
