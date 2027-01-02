//! Everybody who talks with this person now, in a call or in a room: one
//! microphone, one pair of speakers, and a [`Voice`] for each of the others.
//!
//! Between computers everybody sends to everybody. A phone's browser can only
//! talk to one computer, so that one passes on: the phone gets all the others,
//! and they get the phone together with whoever sits at the computer.
use crate::{FRAME, Frame, How, Voice, hold};
use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
};

/// Louder than this is speaking, not breathing. The noise is gone before.
const SPEAKS: f32 = 0.008;
/// Frames that somebody is still said to speak: between words nobody stops.
const HOLDS: u32 = 30;
/// Frames that wait to be passed on. Two clocks never run alike.
const PASSED: usize = 4;
/// The loudest somebody can be made.
const LOUDEST: f32 = 2.;

fn loud(frame: &Frame) -> f32 {
    (frame.iter().map(|x| x * x).sum::<f32>() / FRAME as f32).sqrt()
}
#[derive(Default)]
struct Speaks(u32);
impl Speaks {
    fn feel(&mut self, frame: &Frame) {
        self.0 = match loud(frame) > SPEAKS {
            true => HOLDS,
            false => self.0.saturating_sub(1),
        };
    }
}
struct Seat {
    who: String,
    voice: Arc<Voice>,
    /// It hears the others only through this device.
    phone: bool,
    volume: f32,
    speaks: Speaks,
    /// What goes to it besides the microphone.
    more: VecDeque<Frame>,
}
#[derive(Default)]
pub struct Table {
    seats: Mutex<Vec<Seat>>,
    muted: AtomicBool,
    /// Nobody is heard here, and nothing is said.
    deaf: AtomicBool,
    /// Nothing is said unless the key is held.
    push: AtomicBool,
    held: AtomicBool,
    mic: AtomicBool,
    over: AtomicBool,
    speaks: Mutex<Speaks>,
    /// How loud the microphone is, for a meter.
    level: AtomicU32,
    /// How much everything is turned down, so that many voices do not tear.
    press: Mutex<Option<f32>>,
}
impl Table {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }
    /// Somebody sits down, or comes back.
    pub fn sit(&self, who: &str, voice: Arc<Voice>, phone: bool, volume: f32) {
        let mut seats = hold(&self.seats);
        seats.retain(|s| s.who != who);
        seats.push(Seat {
            who: who.into(),
            voice,
            phone,
            volume: volume.clamp(0., LOUDEST),
            speaks: Speaks::default(),
            more: VecDeque::new(),
        });
    }
    /// `voice` is not needed any more. Another one of the same device stays.
    pub fn stand_up(&self, voice: &Arc<Voice>) {
        hold(&self.seats).retain(|s| !Arc::ptr_eq(&s.voice, voice));
        voice.end();
    }
    /// How loud somebody is here, 1 being as they are.
    pub fn volume(&self, who: &str, volume: f32) {
        if let Some(s) = hold(&self.seats).iter_mut().find(|s| s.who == who) {
            s.volume = volume.clamp(0., LOUDEST);
        }
    }
    /// What the microphone heard. When nothing is to be said silence goes out
    /// instead, so the others still know that this one is there.
    pub fn say(&self, frame: &Frame) {
        if self.over.load(Relaxed) {
            return;
        }
        self.level.store(loud(frame).to_bits(), Relaxed);
        let quiet = [0.; FRAME];
        let frame = if self.silent() { &quiet } else { frame };
        hold(&self.speaks).feel(frame);
        for s in hold(&self.seats).iter_mut() {
            match s.more.pop_front() {
                Some(mut more) => {
                    more.iter_mut().zip(frame).for_each(|(a, b)| *a += b);
                    press(&mut more, &mut None);
                    s.voice.say(&more);
                }
                None => s.voice.say(frame),
            }
        }
    }
    /// The next 10 ms for the speakers. There is always something.
    pub fn hear(&self, out: &mut Frame) -> How {
        out.fill(0.);
        let mut best = How::Waiting;
        if self.over.load(Relaxed) {
            return best;
        }
        let mut seats = hold(&self.seats);
        let phones = seats.iter().any(|s| s.phone);
        let mut all = Vec::with_capacity(if phones { seats.len() } else { 0 });
        for s in seats.iter_mut() {
            let mut one = [0.; FRAME];
            let how = s.voice.hear(&mut one);
            s.speaks.feel(&one);
            if best == How::Waiting || how == How::Heard {
                best = how;
            }
            (out.iter_mut().zip(&one)).for_each(|(a, b)| *a += b * s.volume);
            if phones {
                all.push((one, s.phone));
            }
        }
        for (i, s) in seats.iter_mut().enumerate().filter(|_| phones) {
            let mut sum = [0.; FRAME];
            let mut any = false;
            for (n, (one, phone)) in all.iter().enumerate() {
                if n != i && (s.phone || *phone) {
                    any = true;
                    sum.iter_mut().zip(one).for_each(|(a, b)| *a += b);
                }
            }
            if any {
                if s.more.len() == PASSED {
                    s.more.pop_front();
                }
                s.more.push_back(sum);
            }
        }
        drop(seats);
        if self.deaf() {
            out.fill(0.);
        }
        press(out, &mut hold(&self.press));
        best
    }
    pub fn mute(&self, on: bool) {
        self.muted.store(on, Relaxed);
    }
    pub fn muted(&self) -> bool {
        self.muted.load(Relaxed)
    }
    pub fn deafen(&self, on: bool) {
        self.deaf.store(on, Relaxed);
    }
    pub fn deaf(&self) -> bool {
        self.deaf.load(Relaxed)
    }
    /// Only say something while the key is held.
    pub fn push_to_talk(&self, on: bool) {
        self.push.store(on, Relaxed);
    }
    pub fn key(&self, held: bool) {
        self.held.store(held, Relaxed);
    }
    fn silent(&self) -> bool {
        self.muted() || self.deaf() || self.push.load(Relaxed) && !self.held.load(Relaxed)
    }
    /// Whether there is a microphone right now. Whoever opens the devices says
    /// so, before anybody talks and whenever it changes. Without one the person
    /// can still listen.
    pub fn set_mic(&self, there: bool) {
        self.mic.store(there, Relaxed);
    }
    pub fn mic(&self) -> bool {
        self.mic.load(Relaxed)
    }
    /// How loud the microphone is, from 0 to 1, muted or not.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Relaxed))
    }
    /// Who speaks right now. This person is the empty one.
    pub fn speaking(&self) -> Vec<String> {
        let me = (hold(&self.speaks).0 > 0).then(String::new);
        let seats = hold(&self.seats);
        let others = seats.iter().filter(|s| s.speaks.0 > 0);
        me.into_iter()
            .chain(others.map(|s| s.who.clone()))
            .collect()
    }
    /// It is over: nothing goes out any more, whatever still runs.
    pub fn end(&self) {
        self.over.store(true, Relaxed);
        for s in hold(&self.seats).drain(..) {
            s.voice.end();
        }
    }
}
/// Turns down what is too loud for the speakers, at once, and up again slowly.
fn press(frame: &mut Frame, gain: &mut Option<f32>) {
    let peak = frame.iter().fold(0f32, |a, x| a.max(x.abs()));
    let before = gain.unwrap_or(1.);
    let wants = if peak > 0.98 { 0.98 / peak } else { 1. };
    let after = wants.min(before + 0.01);
    if before < 1. || after < 1. {
        let from = before.min(wants);
        for (i, x) in frame.iter_mut().enumerate() {
            *x *= from + (after - from) * i as f32 / FRAME as f32;
        }
    }
    *gain = Some(after);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Lane;
    use std::sync::{OnceLock, Weak};

    fn tone(hz: f32, n: usize) -> Frame {
        std::array::from_fn(|i| {
            let t = (n * FRAME + i) as f32 / 48_000.;
            let turn = std::f32::consts::TAU * t;
            0.2 * (0.6 + 0.4 * (3. * turn).sin()) * (hz * turn).sin()
        })
    }
    /// How much of this tone is in there.
    fn has(all: &[f32], hz: f32) -> f32 {
        let turn = |i: usize| std::f32::consts::TAU * hz * i as f32 / 48_000.;
        let (a, b) = all.iter().enumerate().fold((0., 0.), |(a, b), (i, x)| {
            (a + x * turn(i).cos(), b + x * turn(i).sin())
        });
        (a * a + b * b).sqrt() / all.len() as f32
    }
    /// Links two tables with a line that loses nothing.
    fn link(a: (&str, &Table, bool), b: (&str, &Table, bool)) {
        let end = |to: Arc<OnceLock<Weak<Voice>>>| {
            let send = move |n, opus: &[u8]| {
                if let Some(v) = to.get().and_then(Weak::upgrade) {
                    v.take(n, opus);
                }
            };
            let lane = if a.2 || b.2 { Lane::Rtc } else { Lane::Quick };
            Voice::new(lane, Box::new(send)).unwrap()
        };
        let (to_a, to_b) = (Arc::default(), Arc::default());
        let (va, vb) = (end(Arc::clone(&to_b)), end(Arc::clone(&to_a)));
        let _ = to_a.set(Arc::downgrade(&va));
        let _ = to_b.set(Arc::downgrade(&vb));
        a.1.sit(b.0, va, b.2, 1.);
        b.1.sit(a.0, vb, a.2, 1.);
    }
    /// Everybody hums for two seconds, each their own tone. Gives what each one
    /// heard in the last one.
    fn hum(all: &[&Table], tones: &[f32]) -> Vec<Vec<f32>> {
        let mut heard = vec![vec![]; all.len()];
        let start = std::time::Instant::now();
        for n in 0..200 {
            let next = start + crate::TIME * n;
            std::thread::sleep(next.saturating_duration_since(std::time::Instant::now()));
            for ((t, hz), to) in all.iter().zip(tones).zip(&mut heard) {
                t.say(&tone(*hz, n as usize));
                let mut out = [0.; FRAME];
                t.hear(&mut out);
                if n >= 100 {
                    to.extend(out);
                }
            }
        }
        heard
    }
    const TONES: [f32; 4] = [300., 440., 610., 830.];

    #[test]
    fn everybody_hears_everybody_else_and_not_themselves() {
        let all: Vec<_> = (0..4).map(|_| Table::new()).collect();
        let names = ["a", "b", "c", "d"];
        // The last one is a phone, and only knows the first.
        for i in 0..3 {
            for j in i + 1..3 {
                link((names[i], &all[i], false), (names[j], &all[j], false));
            }
        }
        link(("a", &all[0], false), ("d", &all[3], true));
        all[1].volume("c", 0.);
        let all: Vec<&Table> = all.iter().map(|t| &**t).collect();
        let heard = hum(&all, &TONES);
        for (i, heard) in heard.iter().enumerate() {
            for (j, hz) in TONES.iter().enumerate() {
                let there = has(heard, *hz) > 0.01;
                let wants = i != j && !(i == 1 && j == 2);
                assert_eq!(there, wants, "{} in {}: {}", j, i, has(heard, *hz));
            }
        }
        assert_eq!(all[0].speaking(), ["", "b", "c", "d"]);
        // A phone and whoever sits at its computer are one voice to others.
        assert_eq!(all[1].speaking(), ["", "a", "c"]);
    }
    #[test]
    fn muted_deaf_or_without_the_key_nothing_is_said() {
        let (a, b) = (Table::new(), Table::new());
        link(("a", &a, false), ("b", &b, false));
        let quiet = |what: &str| {
            let heard = hum(&[&a, &b], &TONES);
            assert!(has(&heard[1], TONES[0]) < 1e-3, "{what}");
            assert_eq!(b.speaking(), [""], "{what}");
            assert!(a.level() > 0.02, "the meter still shows it");
            heard
        };
        a.mute(true);
        assert!(has(&quiet("muted")[0], TONES[1]) > 0.01, "still listening");
        a.mute(false);
        a.deafen(true);
        assert!(has(&quiet("deaf")[0], TONES[1]) < 1e-6);
        a.deafen(false);
        a.push_to_talk(true);
        quiet("not held");
        a.key(true);
        assert!(has(&hum(&[&a, &b], &TONES)[1], TONES[0]) > 0.01);
    }
    #[test]
    fn many_loud_voices_do_not_tear() {
        let mut gain = None;
        let mut most = 0f32;
        for n in 0..200 {
            let mut f = tone(200., n).map(|x| x * if n < 100 { 20. } else { 1. });
            press(&mut f, &mut gain);
            most = f.iter().fold(most, |a, x| a.max(x.abs()));
        }
        assert!((0.9..=0.99).contains(&most), "{most}");
        assert_eq!(gain, Some(1.), "as loud as before in the end");
    }
}
