use crate::{
    Us,
    clock::Clock,
    input::Reads,
    meter::{Meter, Step},
    newest::{Newest, Whole},
    rate::Ear,
    wire::{Datagram, Feel, near},
};
use std::collections::VecDeque;

/// The host hears of the viewer this often at least, and this often at most
/// however much there is to say.
const FEEL: Us = 10_000;
const SOONEST: Us = 1_000;

/// The computer in front of which the person sits.
#[derive(Debug, Default)]
pub struct View {
    newest: Newest,
    ear: Ear,
    clock: Clock,
    pub hand: Reads,
    pub meter: Meter,
    felt: Us,
    told: (u32, u32),
    /// `now` of the last answer and when it came.
    echo: Option<(u32, Us)>,
    calmed: Us,
    /// When what was done, to measure from hand to eye.
    did: VecDeque<(u32, Us)>,
    /// What the last picture shown knew of.
    knew: u32,
}
impl View {
    /// Takes a datagram in.
    pub fn read(&mut self, now: Us, datagram: &[u8]) {
        match Datagram::read(datagram) {
            Some(Datagram::Part(p)) => {
                if let Some(sent) = self.newest.add(now, &p) {
                    self.ear.heard(now, sent, p.picture, datagram.len());
                }
            }
            Some(Datagram::Got(g)) => {
                self.hand.confirmed(g.hand);
                if g.echo == 0 {
                    return;
                }
                let host = self.newest.host_clock();
                let (came, left) = (near(host, g.came), near(host, g.now));
                self.clock.heard(near(now, g.echo), came, left, now);
                self.echo = Some((g.now, now));
            }
            _ => {}
        }
    }
    /// The line takes another way, so what was heard of the old one is forgotten.
    pub fn changed(&mut self) {
        self.ear = Ear::default();
    }
    /// The next picture to decode. Followed by [`View::decoded`] or
    /// [`View::failed`].
    pub fn take(&mut self) -> Option<Whole> {
        self.newest.take()
    }
    /// `began` is when the decoder was given the picture.
    pub fn decoded(&mut self, now: Us, began: Us, w: &Whole) {
        self.newest.decoded(w.picture);
        let ours = |t| self.clock.ours(t);
        let line = ours(w.sent).map(|sent| w.whole.saturating_sub(sent));
        self.meter
            .add(Step::Encode, w.sent.saturating_sub(w.captured));
        self.meter.add(Step::Decode, now.saturating_sub(began));
        if let Some(line) = line {
            self.meter.add(Step::Line, line);
        }
    }
    pub fn failed(&mut self, w: &Whole) {
        self.newest.failed(w.picture);
    }
    /// It is on the screen. `ready` is when it was decoded.
    pub fn shown(&mut self, now: Us, ready: Us, w: &Whole) {
        self.meter.add(Step::Show, now.saturating_sub(ready));
        if let Some(captured) = self.clock.ours(w.captured) {
            self.meter.add(Step::All, now.saturating_sub(captured));
        }
        // The first picture that knows of something shows how long that took.
        if w.hand > self.knew {
            self.knew = w.hand;
            let mut at = None;
            while self.did.front().is_some_and(|(n, _)| *n <= w.hand) {
                at = self.did.pop_front();
            }
            if let Some((_, at)) = at {
                self.meter.add(Step::Hand, now.saturating_sub(at));
            }
        }
    }
    /// What to send now. To be asked after everything that happened, and at
    /// [`View::wake`].
    pub fn due(&mut self, now: Us) -> Vec<Vec<u8>> {
        let mut all = vec![];
        let last = self.hand.last();
        if last > self.did.back().map_or(self.knew, |d| d.0) {
            self.did.push_back((last, now));
            if self.did.len() > 1024 {
                self.did.pop_front();
            }
        }
        all.extend(self.hand.due(now));
        if now >= self.calmed + 1_000_000 {
            self.calmed = now;
            self.newest.calm();
        }
        // A break is told at once, and every new picture, as the host waits for
        // both.
        let is = (self.newest.newest_decoded(), self.newest.broken(now).0);
        let urgent = is != self.told && now >= self.felt + SOONEST;
        if urgent || self.felt == 0 || now >= self.felt + FEEL {
            (self.felt, self.told) = (now, is);
            let (due, came) = self.newest.counted();
            let (echo, waited) = self.echo.map_or((0, 0), |(e, at)| (e, (now - at) as u32));
            all.push(
                Datagram::Feel(Feel {
                    sent: (now as u32).max(1),
                    echo,
                    waited,
                    seen: self.newest.newest_seen(),
                    decoded: is.0,
                    broken: is.1,
                    due,
                    came,
                    queue: self.ear.queue() as u32,
                    width: self.ear.width(),
                    kbps: self.ear.kbps(now),
                    worst: self.newest.worst(),
                })
                .write(),
            );
        }
        all
    }
    /// When to ask [`View::due`] again if nothing happens before.
    pub fn wake(&self, now: Us) -> Us {
        let (_, look) = self.newest.broken(now);
        let all = [Some(self.felt + FEEL), look, self.hand.next()];
        all.into_iter().flatten().min().unwrap_or(now).max(now)
    }
    pub fn tells(&self) -> String {
        let (due, came) = self.newest.counted();
        format!(
            "seen {} decoded {}, came {came} of {due}, {} kbit/s wide, stands {} us",
            self.newest.newest_seen(),
            self.newest.newest_decoded(),
            self.ear.width(),
            self.ear.queue(),
        )
    }
    /// The shortest way there and back lately.
    pub fn trip(&self) -> Option<Us> {
        self.clock.trip()
    }
}
