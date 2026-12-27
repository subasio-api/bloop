//! A voice on its way between two devices, 20 ms at a time.
//!
//! [`Voice`] is one end of a call. Whoever has the microphone gives it frames
//! ([`Voice::say`]) and whoever has the speakers takes some ([`Voice::hear`]).
//! It opens no device and no connection itself and has no thread, so it costs
//! nothing while there is no call.
mod clean;
#[doc(hidden)]
pub use clean::room;
mod listen;
mod talk;

pub use clean::Cleaner;
pub use listen::{How, Listener, Tally};
pub use opus::{Error, FRAME, Frame, PACKET, RATE};
pub use talk::{Lane, Talker, open_packet, seal_packet};

use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU8, Ordering::Relaxed},
    },
    time::Instant,
};

/// How long one frame is.
pub const TIME: std::time::Duration = std::time::Duration::from_millis(20);

type Send_ = Box<dyn Fn(u32, &[u8]) + Send + Sync>;

/// One end of a call.
pub struct Voice {
    talk: Mutex<Talker>,
    listen: Mutex<Listener>,
    /// Puts a packet on its way: its number and the Opus bytes.
    send: Send_,
    muted: AtomicBool,
    mic: AtomicBool,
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
            listen: Mutex::new(Listener::new()?),
            send,
            muted: AtomicBool::new(false),
            mic: AtomicBool::new(false),
            over: AtomicBool::new(false),
            theirs: AtomicU8::new(0),
        }))
    }
    /// What the microphone heard. While muted, silence goes out instead, so
    /// the other device still knows that this one is there.
    pub fn say(&self, frame: &Frame) {
        if self.over.load(Relaxed) {
            return;
        }
        let quiet = [0.; FRAME];
        let frame = if self.muted() { &quiet } else { frame };
        let mut talk = hold(&self.talk);
        if let Ok((n, packet)) = talk.say(frame) {
            (self.send)(n, packet);
        }
    }
    /// The next 20 ms for the speakers. There is always something.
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
    pub fn mute(&self, on: bool) {
        self.muted.store(on, Relaxed);
    }
    pub fn muted(&self) -> bool {
        self.muted.load(Relaxed)
    }
    /// Whether there is a microphone right now. Whoever opens the devices says
    /// so, before the call begins to talk and whenever it changes. Without one
    /// the person can still listen.
    pub fn set_mic(&self, there: bool) {
        self.mic.store(there, Relaxed);
    }
    pub fn mic(&self) -> bool {
        self.mic.load(Relaxed)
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
    /// Called when a call begins to talk, and not before. Dropping what it
    /// gives lets go of every device. Whether there is a microphone is told
    /// with [`Voice::set_mic`].
    fn open(&self, voice: Arc<Voice>) -> Result<Box<dyn Send>, String>;
}

#[cfg(test)]
mod tests {
    use super::*;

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
