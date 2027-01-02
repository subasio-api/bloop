//! From frames to packets.
use opus::{Encoder, Error, FRAME, Frame, LONG, Spare};

/// How the packets travel, which decides what repairs lost ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    /// Between two computers: QUIC datagrams of 10 ms, with DRED.
    Quick,
    /// To a computer whose Bloop is older than that: 20 ms in each.
    Quic,
    /// To a phone's browser: WebRTC, with FEC, since browsers ignore DRED.
    Rtc,
}
impl Lane {
    /// Samples in one packet.
    pub fn samples(self) -> usize {
        match self {
            Lane::Quick => FRAME,
            Lane::Quic | Lane::Rtc => LONG,
        }
    }
    fn spare(self, lost: u8) -> (u32, Spare) {
        match self {
            // At 40 kb/s DRED reaches back 0.4 s for a sixth of them lost.
            Lane::Quic => (40_000, Spare::Dred(if lost < 20 { 4 } else { 6 })),
            // Small packets need more: at 48 kb/s DRED reaches back 0.1 s, at
            // this 0.2 s and more.
            Lane::Quick if lost < 20 => (64_000, Spare::Dred(4)),
            Lane::Quick => (80_000, Spare::Dred(6)),
            Lane::Rtc => (32_000, Spare::Fec),
        }
    }
}
/// Always ready for some loss: the first gap comes before anybody reports it.
const LEAST: u8 = 10;

pub struct Talker {
    encoder: Encoder,
    lane: Lane,
    next: u32,
    lost: u8,
    /// The first half of a packet that takes two frames.
    half: Vec<f32>,
}
impl Talker {
    pub fn new(lane: Lane) -> Result<Self, Error> {
        let mut this = Self {
            encoder: Encoder::new()?,
            lane,
            next: 0,
            lost: 0,
            half: Vec::with_capacity(LONG),
        };
        this.tune(LEAST)?;
        Ok(this)
    }
    /// The other device misses this much, in percent.
    pub fn tune(&mut self, lost: u8) -> Result<(), Error> {
        let lost = lost.clamp(LEAST, 40);
        if lost != self.lost {
            let (bits, spare) = self.lane.spare(lost);
            self.encoder.tune(bits, lost, spare)?;
            self.lost = lost;
        }
        Ok(())
    }
    /// The number of the packet, and the packet, once there is a whole one.
    pub fn say(&mut self, frame: &Frame) -> Result<Option<(u32, &[u8])>, Error> {
        self.half.extend(frame);
        if self.half.len() < self.lane.samples() {
            return Ok(None);
        }
        let n = self.next;
        // One that fails is a lost one to the other device.
        self.next = n.wrapping_add(1);
        let packet = self.encoder.encode(&self.half);
        self.half.clear();
        Ok(Some((n, packet?)))
    }
}

/// A voice packet as a QUIC datagram: what it is, its number, the Opus bytes.
const VOICE: u8 = 1;
pub fn seal_packet(n: u32, opus: &[u8]) -> Vec<u8> {
    let mut all = Vec::with_capacity(5 + opus.len());
    all.push(VOICE);
    all.extend(n.to_be_bytes());
    all.extend(opus);
    all
}
/// `None` for anything else, such as what a later version sends.
pub fn open_packet(all: &[u8]) -> Option<(u32, &[u8])> {
    let (head, opus) = all.split_at_checked(5)?;
    let n = u32::from_be_bytes(head[1..].try_into().ok()?);
    (head[0] == VOICE && !opus.is_empty()).then_some((n, opus))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_open_again_and_nonsense_does_not() {
        let sealed = seal_packet(7, b"abc");
        assert_eq!(open_packet(&sealed), Some((7, &b"abc"[..])));
        for n in 0..=5 {
            assert_eq!(open_packet(&sealed[..n]), None);
        }
        assert_eq!(open_packet(&[2, 0, 0, 0, 1, 9]), None, "something newer");
    }
}
