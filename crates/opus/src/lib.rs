//! Opus for a voice: 48 kHz, one channel, 10 or 20 ms in a packet.
//!
//! Lost packets are repaired in two ways. FEC puts a rough copy of the packet
//! before into each packet, which browsers understand too. DRED (Deep
//! REDundancy, libopus 1.5 and later) puts a very small description of up to a
//! second of what was said before into each packet, so one packet that arrives
//! repairs many before it.
//!
//! This is the only place that calls C, and every pointer stays in here.
use std::ffi::{c_int, c_uchar};

pub const RATE: usize = 48_000;
/// Samples in one frame, 10 ms: what a microphone gives and speakers take.
pub const FRAME: usize = RATE / 100;
/// Samples in a packet of 20 ms, for browsers and older versions.
pub const LONG: usize = 2 * FRAME;
pub type Frame = [f32; FRAME];
/// Larger than any packet this makes. One always fits a network packet.
pub const PACKET: usize = 1000;
/// The furthest back DRED can describe, in samples.
const DRED_MOST: usize = RATE;

#[repr(C)]
struct RawEncoder([u8; 0]);
#[repr(C)]
struct RawDecoder([u8; 0]);
#[repr(C)]
struct RawDredDecoder([u8; 0]);
#[repr(C)]
struct RawDred([u8; 0]);

const VOIP: c_int = 2048;
const SET_BITRATE: c_int = 4002;
const SET_COMPLEXITY: c_int = 4010;
const SET_FEC: c_int = 4012;
const SET_LOSS: c_int = 4014;
const SET_SIGNAL: c_int = 4024;
const SIGNAL_VOICE: c_int = 3001;
const SET_DRED: c_int = 4050;

unsafe extern "C" {
    fn opus_encoder_create(rate: i32, ch: c_int, app: c_int, e: *mut c_int) -> *mut RawEncoder;
    fn opus_encoder_destroy(st: *mut RawEncoder);
    fn opus_encoder_ctl(st: *mut RawEncoder, request: c_int, ...) -> c_int;
    fn opus_encode_float(
        st: *mut RawEncoder,
        pcm: *const f32,
        samples: c_int,
        out: *mut c_uchar,
        most: i32,
    ) -> i32;
    fn opus_decoder_create(rate: i32, ch: c_int, e: *mut c_int) -> *mut RawDecoder;
    fn opus_decoder_destroy(st: *mut RawDecoder);
    fn opus_decoder_ctl(st: *mut RawDecoder, request: c_int, ...) -> c_int;
    fn opus_decode_float(
        st: *mut RawDecoder,
        data: *const c_uchar,
        len: i32,
        pcm: *mut f32,
        samples: c_int,
        fec: c_int,
    ) -> c_int;
    fn opus_packet_has_lbrr(data: *const c_uchar, len: i32) -> c_int;
    fn opus_packet_get_nb_samples(data: *const c_uchar, len: i32, rate: i32) -> c_int;
    fn opus_dred_decoder_create(e: *mut c_int) -> *mut RawDredDecoder;
    fn opus_dred_decoder_destroy(st: *mut RawDredDecoder);
    fn opus_dred_alloc(e: *mut c_int) -> *mut RawDred;
    fn opus_dred_free(st: *mut RawDred);
    fn opus_dred_parse(
        dec: *mut RawDredDecoder,
        dred: *mut RawDred,
        data: *const c_uchar,
        len: i32,
        most: i32,
        rate: i32,
        end: *mut c_int,
        defer: c_int,
    ) -> c_int;
    fn opus_decoder_dred_decode_float(
        st: *mut RawDecoder,
        dred: *const RawDred,
        offset: i32,
        pcm: *mut f32,
        samples: i32,
    ) -> c_int;
}

/// libopus says no. The number is its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Error(pub i32);
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Opus error {}", self.0)
    }
}
impl std::error::Error for Error {}
fn ok(code: c_int) -> Result<usize, Error> {
    usize::try_from(code).map_err(|_| Error(code))
}

/// What goes along with the voice against loss.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spare {
    /// The packet before, roughly. Browsers use it.
    Fec,
    /// Up to this many tenths of a second before. Only Bloop uses it.
    Dred(u8),
}

pub struct Encoder {
    st: *mut RawEncoder,
    out: Box<[u8; PACKET]>,
}
// SAFETY: the C state is plain memory with one owner, and `&mut` is needed to
// use it.
unsafe impl Send for Encoder {}
impl Encoder {
    pub fn new() -> Result<Self, Error> {
        let mut e = 0;
        // SAFETY: `e` outlives the call; the result is checked before use.
        let st = unsafe { opus_encoder_create(RATE as i32, 1, VOIP, &mut e) };
        if st.is_null() || e != 0 {
            return Err(Error(e));
        }
        let mut this = Self {
            st,
            out: Box::new([0; PACKET]),
        };
        this.set(SET_SIGNAL, SIGNAL_VOICE)?;
        this.set(SET_COMPLEXITY, 6)?;
        Ok(this)
    }
    fn set(&mut self, request: c_int, value: c_int) -> Result<(), Error> {
        // SAFETY: every request used here takes exactly one int.
        ok(unsafe { opus_encoder_ctl(self.st, request, value) }).map(drop)
    }
    /// Bits a second for everything, and how much of the packets gets lost, in
    /// percent, which decides how many of the bits are spare.
    pub fn tune(&mut self, bits: u32, lost: u8, spare: Spare) -> Result<(), Error> {
        self.set(SET_BITRATE, bits.clamp(8_000, 128_000) as c_int)?;
        self.set(SET_LOSS, lost.min(60).into())?;
        let (fec, dred) = match spare {
            Spare::Fec => (1, 0),
            // libopus counts in 10 ms.
            Spare::Dred(tenths) => (0, c_int::from(tenths.min(10)) * 10),
        };
        self.set(SET_FEC, fec)?;
        self.set(SET_DRED, dred)
    }
    /// `FRAME` or `LONG` samples as one packet.
    pub fn encode(&mut self, frame: &[f32]) -> Result<&[u8], Error> {
        // SAFETY: both buffers are as long as is said.
        let n = ok(unsafe {
            opus_encode_float(
                self.st,
                frame.as_ptr(),
                frame.len() as c_int,
                self.out.as_mut_ptr(),
                PACKET as i32,
            )
        })?;
        Ok(&self.out[..n])
    }
}
impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: made by `opus_encoder_create`, and freed only here.
        unsafe { opus_encoder_destroy(self.st) }
    }
}

pub struct Decoder {
    st: *mut RawDecoder,
    parser: *mut RawDredDecoder,
    dred: *mut RawDred,
}
// SAFETY: as for `Encoder`.
unsafe impl Send for Decoder {}
impl Decoder {
    pub fn new() -> Result<Self, Error> {
        let (mut a, mut b, mut c) = (0, 0, 0);
        // SAFETY: the numbers outlive the calls; all results are checked before
        // use, and `Drop` frees those that were made.
        let this = unsafe {
            Self {
                st: opus_decoder_create(RATE as i32, 1, &mut a),
                parser: opus_dred_decoder_create(&mut b),
                dred: opus_dred_alloc(&mut c),
            }
        };
        if this.st.is_null() || this.parser.is_null() || this.dred.is_null() {
            return Err(Error([a, b, c].into_iter().find(|e| *e != 0).unwrap_or(-7)));
        }
        // From 5 on, gaps are filled by the small network that knows voices.
        // SAFETY: the request takes one int.
        ok(unsafe { opus_decoder_ctl(this.st, SET_COMPLEXITY, 5 as c_int) })?;
        Ok(this)
    }
    fn run(&mut self, packet: Option<&[u8]>, fec: bool, out: &mut [f32]) -> Result<(), Error> {
        let (data, len) = packet.map_or((std::ptr::null(), 0), |p| (p.as_ptr(), p.len()));
        // SAFETY: `len` is the length of `data`, `out` is as long as is said.
        let n = ok(unsafe {
            opus_decode_float(
                self.st,
                data,
                len as i32,
                out.as_mut_ptr(),
                out.len() as c_int,
                fec.into(),
            )
        })?;
        let n = n.min(out.len());
        out[n..].fill(0.);
        Ok(())
    }
    /// The frame that is in this packet.
    pub fn decode(&mut self, packet: &[u8], out: &mut [f32]) -> Result<(), Error> {
        // To libopus an empty packet means a lost one.
        if !sound(packet, out.len()) {
            return Err(Error(-4));
        }
        self.run(Some(packet), false, out)
    }
    /// The frame before the one in this packet, from its FEC. `false` when it
    /// has none, and then nothing changed.
    pub fn before(&mut self, packet: &[u8], out: &mut [f32]) -> bool {
        // SAFETY: the length is that of the packet.
        let has = sound(packet, out.len())
            && unsafe { opus_packet_has_lbrr(packet.as_ptr(), packet.len() as i32) } == 1;
        has && self.run(Some(packet), true, out).is_ok()
    }
    /// The frame that came `back` frames before the one in this packet, from
    /// its DRED. `false` when that does not reach so far.
    pub fn earlier(&mut self, packet: &[u8], back: usize, out: &mut [f32]) -> bool {
        let offset = back * out.len();
        if back == 0 || offset > DRED_MOST || !sound(packet, out.len()) {
            return false;
        }
        let mut end = 0;
        // SAFETY: the states were made by libopus and are ours, the length is
        // that of the packet, `out` is as long as is said.
        unsafe {
            let have = opus_dred_parse(
                self.parser,
                self.dred,
                packet.as_ptr(),
                packet.len() as i32,
                DRED_MOST as i32,
                RATE as i32,
                &mut end,
                0,
            );
            // It has to reach the start of that frame, and not end before it.
            have >= offset as c_int
                && end < offset as c_int
                && opus_decoder_dred_decode_float(
                    self.st,
                    self.dred,
                    offset as i32,
                    out.as_mut_ptr(),
                    out.len() as i32,
                ) == out.len() as c_int
        }
    }
    /// Something that fits after what was heard last. It fades to silence.
    pub fn guess(&mut self, out: &mut [f32]) {
        if self.run(None, false, out).is_err() {
            out.fill(0.);
        }
    }
}
/// Samples in 10 ms for two ears, left and right in turn.
pub const BOTH: usize = 2 * FRAME;
const LOW_DELAY: c_int = 2051;

/// All that a computer plays, for two ears, 10 ms in a packet. Without what makes
/// voices small, so it waits 2.5 ms and not 6.5.
pub struct MusicEncoder(Encoder);
impl MusicEncoder {
    pub fn new() -> Result<Self, Error> {
        let mut e = 0;
        // SAFETY: as in `Encoder::new`.
        let st = unsafe { opus_encoder_create(RATE as i32, 2, LOW_DELAY, &mut e) };
        if st.is_null() || e != 0 {
            return Err(Error(e));
        }
        let mut this = Encoder {
            st,
            out: Box::new([0; PACKET]),
        };
        this.set(SET_COMPLEXITY, 8)?;
        Ok(Self(this))
    }
    /// Bits a second.
    pub fn tune(&mut self, bits: u32) -> Result<(), Error> {
        self.0
            .set(SET_BITRATE, bits.clamp(16_000, 256_000) as c_int)
    }
    pub fn encode(&mut self, both: &[f32; BOTH]) -> Result<&[u8], Error> {
        // SAFETY: both buffers are as long as is said, two samples for each moment.
        let n = ok(unsafe {
            opus_encode_float(
                self.0.st,
                both.as_ptr(),
                FRAME as c_int,
                self.0.out.as_mut_ptr(),
                PACKET as i32,
            )
        })?;
        Ok(&self.0.out[..n])
    }
}
pub struct MusicDecoder(*mut RawDecoder);
// SAFETY: as for `Encoder`.
unsafe impl Send for MusicDecoder {}
impl MusicDecoder {
    pub fn new() -> Result<Self, Error> {
        let mut e = 0;
        // SAFETY: as in `Encoder::new`.
        let st = unsafe { opus_decoder_create(RATE as i32, 2, &mut e) };
        if st.is_null() || e != 0 {
            return Err(Error(e));
        }
        Ok(Self(st))
    }
    /// What is in this packet. Without one, or with one that makes no sense, something
    /// that fits after what came last. It fades to silence.
    pub fn decode(&mut self, packet: Option<&[u8]>, both: &mut [f32; BOTH]) {
        let packet = packet.filter(|p| sound(p, FRAME));
        let (data, len) = packet.map_or((std::ptr::null(), 0), |p| (p.as_ptr(), p.len()));
        // SAFETY: `len` is the length of `data`, and there is room for two samples for
        // each moment.
        let done = ok(unsafe {
            opus_decode_float(
                self.0,
                data,
                len as i32,
                both.as_mut_ptr(),
                FRAME as c_int,
                0,
            )
        });
        both[2 * done.unwrap_or(0).min(FRAME)..].fill(0.);
    }
}
impl Drop for MusicDecoder {
    fn drop(&mut self) {
        // SAFETY: made by libopus, freed only here.
        unsafe { opus_decoder_destroy(self.0) }
    }
}
/// Whether libopus can read the start of it, and it holds exactly this much.
/// Everything here comes from another device.
fn sound(packet: &[u8], samples: usize) -> bool {
    // SAFETY: the length is that of the packet, which is not empty.
    (1..=1500).contains(&packet.len())
        && unsafe { opus_packet_get_nb_samples(packet.as_ptr(), packet.len() as i32, RATE as i32) }
            == samples as c_int
}
impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: made by libopus, freed only here; it takes null for all three.
        unsafe {
            if !self.st.is_null() {
                opus_decoder_destroy(self.st);
            }
            if !self.parser.is_null() {
                opus_dred_decoder_destroy(self.parser);
            }
            if !self.dred.is_null() {
                opus_dred_free(self.dred);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_ears_hear_two_things_and_a_gap_is_filled() {
        let (mut enc, mut dec) = (MusicEncoder::new().unwrap(), MusicDecoder::new().unwrap());
        enc.tune(128_000).unwrap();
        // A tone on the left only.
        let tone = |i: usize| (i as f32 * 440. * std::f32::consts::TAU / RATE as f32).sin() * 0.5;
        let (mut both, mut out, mut loud) = ([0.; BOTH], [0.; BOTH], [0f32; 2]);
        let power = |out: &[f32; BOTH], ear: usize| {
            out.iter().skip(ear).step_by(2).map(|x| x * x).sum::<f32>() / FRAME as f32
        };
        for f in 0..50 {
            (0..FRAME).for_each(|i| both[2 * i] = tone(f * FRAME + i));
            let packet = enc.encode(&both).unwrap().to_vec();
            assert!(packet.len() < 400);
            dec.decode(Some(&packet), &mut out);
            loud = [power(&out, 0), power(&out, 1)];
        }
        assert!(
            (loud[0] - 0.125).abs() < 0.02 && loud[1] < 0.001,
            "{loud:?}"
        );
        dec.decode(None, &mut out);
        assert!(power(&out, 0) > 0.02);
        dec.decode(Some(b"nonsense that is no packet"), &mut out);
    }

    /// Something like a voice: a low buzz with overtones that comes and goes.
    fn voice(n: usize, long: usize) -> Vec<f32> {
        let one = |i| {
            let t = (n * long + i) as f32 / RATE as f32;
            let pitch = std::f32::consts::TAU * 140. * t;
            let loud = 0.6 + 0.4 * (std::f32::consts::TAU * 3. * t).sin();
            let buzz: f32 = (1..12).map(|h| (pitch * h as f32).sin() / h as f32).sum();
            0.15 * loud * buzz
        };
        (0..long).map(one).collect()
    }
    fn energy(f: &[f32]) -> f32 {
        f.iter().map(|x| x * x).sum::<f32>() / f.len() as f32
    }
    fn packets(spare: Spare, n: usize, long: usize) -> Vec<Vec<u8>> {
        let mut e = Encoder::new().unwrap();
        e.tune(if long == LONG { 40_000 } else { 64_000 }, 15, spare)
            .unwrap();
        (0..n)
            .map(|i| e.encode(&voice(i, long)).unwrap().to_vec())
            .collect()
    }

    #[test]
    fn one_packet_repairs_many_before_it() {
        [LONG, FRAME].into_iter().for_each(one_repairs_many);
    }
    fn one_repairs_many(long: usize) {
        let sent = packets(Spare::Dred(4), 100, long);
        assert!(sent.iter().all(|p| p.len() < 400), "small packets");
        let (mut with, mut without) = (Decoder::new().unwrap(), Decoder::new().unwrap());
        let mut out = vec![0.; long];
        for p in &sent[..80] {
            with.decode(p, &mut out).unwrap();
            without.decode(p, &mut out).unwrap();
        }
        let normal = energy(&out);
        // Ten in a row are gone, and the next one that describes them arrives.
        // About four of five do.
        let mut other = Decoder::new().unwrap();
        let at = (90..100)
            .find(|at| (80..90).all(|lost| other.earlier(&sent[*at], at - lost, &mut out)))
            .unwrap();
        let mut last = (0., 0.);
        for lost in 80..90 {
            assert!(with.earlier(&sent[at], at - lost, &mut out), "{lost}");
            last.0 = energy(&out);
            without.guess(&mut out);
            last.1 = energy(&out);
        }
        assert!(last.0 > normal / 10., "still a voice: {last:?} of {normal}");
        // How much is left of it differs a little from one kind of processor to another.
        assert!(last.1 < last.0 / 5., "a guess has faded: {last:?}");
        with.decode(&sent[at], &mut out).unwrap();
        assert!(
            !with.earlier(&sent[at], 60 * LONG / long, &mut out),
            "not that far back"
        );
    }
    #[test]
    fn fec_repairs_the_one_before() {
        let sent = packets(Spare::Fec, 60, LONG);
        let mut d = Decoder::new().unwrap();
        let mut out = [0.; LONG];
        for p in &sent[..50] {
            d.decode(p, &mut out).unwrap();
        }
        let normal = energy(&out);
        assert!(d.before(&sent[51], &mut out));
        assert!(energy(&out) > normal / 10.);
        assert!(!d.earlier(&sent[51], 1, &mut out), "no DRED in it");
    }
    #[test]
    fn nonsense_is_an_error_and_nothing_worse() {
        let mut d = Decoder::new().unwrap();
        let mut out = [0.; FRAME];
        assert!(d.decode(&[], &mut out).is_err());
        let good = packets(Spare::Dred(10), 60, FRAME);
        let mut seed = 7u32;
        for (i, p) in good.iter().enumerate() {
            let mut bad = p.clone();
            for _ in 0..1 + i % 9 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let at = (seed >> 8) as usize % bad.len();
                bad[at] = seed as u8;
            }
            bad.truncate(1 + (seed >> 4) as usize % bad.len());
            let _ = d.decode(&bad, &mut out);
            d.before(&bad, &mut out);
            d.earlier(&bad, 1 + i % 50, &mut out);
            assert!(out.iter().all(|x| x.is_finite()));
        }
        d.decode(&good[59], &mut out).unwrap();
    }
}
