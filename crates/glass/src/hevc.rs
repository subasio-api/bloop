//! The same as [`crate::h264`] for HEVC.
use crate::bits::{Bits, parts};

/// Which earlier pictures are still needed: how far back each is, and whether this
/// one builds on it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Short {
    before: Vec<(i32, bool)>,
    after: Vec<(i32, bool)>,
}
impl Short {
    fn len(&self) -> usize {
        self.before.len() + self.after.len()
    }
}
#[derive(Clone, Debug)]
pub struct Sps {
    pub wide: u32,
    pub high: u32,
    pub order_bits: u32,
    pub refs: u32,
    /// Sizes of blocks, as powers of two: least, up to most, and of the parts
    /// that are transformed, then how deep those are split.
    pub block: [u32; 2],
    pub transform: [u32; 2],
    pub depth: [u32; 2],
    pub asymmetric: bool,
    pub sample_offset: bool,
    pub shorts: u32,
    pub longs: Option<u32>,
    pub motion: bool,
    pub smooth: bool,
    sets: Vec<Short>,
    known: Vec<(u32, bool)>,
}
#[derive(Clone, Debug)]
pub struct Pps {
    sps: usize,
    pub dependent: bool,
    pub output_flag: bool,
    pub extra_bits: u32,
    pub sign_hiding: bool,
    pub cabac_init: bool,
    pub active: [u32; 2],
    pub qp: i32,
    pub constrained: bool,
    pub skip: bool,
    pub qp_delta: Option<u32>,
    pub chroma_qp: [i32; 2],
    pub slice_chroma_qp: bool,
    pub weighted: [bool; 2],
    pub bypass: bool,
    pub sync: bool,
    pub filter_across: bool,
    pub filter_override: bool,
    pub filter_off: bool,
    pub filter: [i32; 2],
    pub lists: bool,
    pub merge: u32,
    pub extension: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ref {
    pub surface: usize,
    pub order: i32,
    pub long: bool,
}
#[derive(Clone, Debug)]
pub struct Picture {
    pub sps: Sps,
    pub pps: Pps,
    pub full: bool,
    pub intra: bool,
    pub order: i32,
    /// Everything that has to stay, and by number which of it this one builds on:
    /// earlier ones, later ones, and kept ones. None for one that never arrived.
    pub refs: Vec<Ref>,
    pub before: Vec<Option<usize>>,
    pub after: Vec<Option<usize>>,
    pub long: Vec<Option<usize>>,
    /// Length of the list of earlier pictures in the header, and of the list it was
    /// made from.
    pub short_bits: u32,
    pub made_from: u32,
    pub slices: Vec<(usize, usize)>,
    base: bool,
}
#[derive(Default)]
pub struct Reader {
    sps: Vec<Option<Sps>>,
    pps: Vec<(usize, Pps)>,
    refs: Vec<Ref>,
    before: i32,
}
type Read<T> = Result<T, &'static str>;
const BROKEN: &str = "it is broken";
const OTHER: &str = "it is of a kind this decoder doesn't take";
const FIRST: &str = "it needs a full picture first";

/// Set `i` of `count`. Gives also how many the one had it was made from.
fn short(b: &mut Bits, i: u32, count: u32, sets: &[Short]) -> Option<(Short, u32)> {
    if i > 0 && b.one()? {
        let back = if i == count { b.upto(i - 1)? + 1 } else { 1 };
        let from = sets.get((i - back) as usize)?;
        let sign = b.one()?;
        let much = b.upto(0x7FFF)? as i32 + 1;
        let shift = if sign { -much } else { much };
        let mut keep = vec![];
        for _ in 0..=from.len() {
            let used = b.one()?;
            keep.push((used, used || b.one()?));
        }
        let olds = (from.before.iter()).chain(&from.after).map(|d| d.0);
        let mut all: Vec<(i32, bool)> = (olds.chain([0]).zip(keep))
            .filter(|(_, (_, there))| *there)
            .map(|(d, (used, _))| (d + shift, used))
            .filter(|(d, _)| *d != 0)
            .collect();
        all.sort_by_key(|(d, _)| *d);
        let mut new = Short::default();
        for d in all {
            if d.0 < 0 {
                new.before.insert(0, d);
            } else {
                new.after.push(d);
            }
        }
        return (new.len() <= 16).then_some((new, from.len() as u32));
    }
    let (before, after) = (b.upto(16)?, b.upto(16)?);
    if before + after > 16 {
        return None;
    }
    let mut new = Short::default();
    let mut at = 0;
    for _ in 0..before {
        at -= b.upto(0x7FFF)? as i32 + 1;
        new.before.push((at, b.one()?));
    }
    at = 0;
    for _ in 0..after {
        at += b.upto(0x7FFF)? as i32 + 1;
        new.after.push((at, b.one()?));
    }
    Some((new, 0))
}
fn sps(b: &mut Bits) -> Option<Read<(usize, Sps)>> {
    b.skip(4)?;
    let layers = b.n(3)?;
    b.one()?;
    // Profile: only the plain one.
    b.skip(3)?;
    let profile = b.n(5)?;
    let also = b.n(32)?;
    if profile != 1 && also >> 30 & 1 == 0 {
        return Some(Err(OTHER));
    }
    b.skip(48 + 8)?;
    let mut there = vec![];
    for _ in 0..layers {
        there.push((b.one()?, b.one()?));
    }
    if layers > 0 {
        b.skip(2 * (8 - layers as usize))?;
    }
    for (profile, level) in there {
        b.skip(if profile { 88 } else { 0 } + if level { 8 } else { 0 })?;
    }
    let id = b.upto(15)? as usize;
    if b.ue()? != 1 {
        return Some(Err(OTHER));
    }
    let (wide, high) = (b.upto(16384)?, b.upto(16384)?);
    if b.one()? {
        for _ in 0..4 {
            b.ue()?;
        }
    }
    if b.ue()? != 0 || b.ue()? != 0 {
        return Some(Err(OTHER));
    }
    let order_bits = b.upto(12)? + 4;
    let all = b.one()?;
    let mut refs = 0;
    for _ in if all { 0 } else { layers }..=layers {
        refs = b.upto(15)?;
        b.ue()?;
        b.ue()?;
    }
    let block = [b.upto(3)? + 3, b.upto(3)?];
    let transform = [b.upto(3)? + 2, b.upto(3)?];
    let depth = [b.upto(4)?, b.upto(4)?];
    // Tables of its own.
    if b.one()? {
        return Some(Err(OTHER));
    }
    let (asymmetric, sample_offset) = (b.one()?, b.one()?);
    if b.one()? {
        return Some(Err(OTHER));
    }
    let shorts = b.upto(64)?;
    let mut sets = vec![];
    for i in 0..shorts {
        let (new, _) = short(b, i, shorts, &sets)?;
        sets.push(new);
    }
    let mut known = vec![];
    let longs = if b.one()? {
        let n = b.upto(32)?;
        for _ in 0..n {
            known.push((b.n(order_bits)?, b.one()?));
        }
        Some(n)
    } else {
        None
    };
    let (motion, smooth) = (b.one()?, b.one()?);
    let least = 1 << block[0];
    if wide == 0 || high == 0 || wide % least != 0 || high % least != 0 {
        return None;
    }
    let new = Sps {
        wide,
        high,
        order_bits,
        refs,
        block,
        transform,
        depth,
        asymmetric,
        sample_offset,
        shorts,
        longs,
        motion,
        smooth,
        sets,
        known,
    };
    Some(Ok((id, new)))
}
fn pps(b: &mut Bits) -> Option<Read<(usize, Pps)>> {
    let id = b.upto(63)? as usize;
    let sps = b.upto(15)? as usize;
    let (dependent, output_flag) = (b.one()?, b.one()?);
    let extra_bits = b.n(3)?;
    let (sign_hiding, cabac_init) = (b.one()?, b.one()?);
    let active = [b.upto(14)?, b.upto(14)?];
    let qp = b.within(26)?;
    let (constrained, skip) = (b.one()?, b.one()?);
    let qp_delta = if b.one()? { Some(b.upto(3)?) } else { None };
    let chroma_qp = [b.within(12)?, b.within(12)?];
    let slice_chroma_qp = b.one()?;
    let weighted = [b.one()?, b.one()?];
    let bypass = b.one()?;
    let (tiles, sync) = (b.one()?, b.one()?);
    if tiles {
        return Some(Err(OTHER));
    }
    let filter_across = b.one()?;
    let (mut filter_override, mut filter_off, mut filter) = (false, false, [0; 2]);
    if b.one()? {
        filter_override = b.one()?;
        filter_off = b.one()?;
        if !filter_off {
            filter = [b.within(6)?, b.within(6)?];
        }
    }
    if b.one()? {
        return Some(Err(OTHER));
    }
    let lists = b.one()?;
    let merge = b.upto(4)?;
    let extension = b.one()?;
    let new = Pps {
        sps,
        dependent,
        output_flag,
        extra_bits,
        sign_hiding,
        cabac_init,
        active,
        qp,
        constrained,
        skip,
        qp_delta,
        chroma_qp,
        slice_chroma_qp,
        weighted,
        bypass,
        sync,
        filter_across,
        filter_override,
        filter_off,
        filter,
        lists,
        merge,
        extension,
    };
    Some(Ok((id, new)))
}
struct Slice {
    sps: Sps,
    pps: Pps,
    intra: bool,
    low: i32,
    short: Short,
    short_bits: u32,
    made_from: u32,
    /// Number, whether only its low part, and whether this one builds on it.
    long: Vec<(i32, bool, bool)>,
}
impl Reader {
    pub fn refs(&self) -> &[Ref] {
        &self.refs
    }
    pub fn read(&mut self, bytes: &[u8]) -> Read<Picture> {
        let mut first: Option<(Slice, u8, bool)> = None;
        let mut slices = vec![];
        for (from, to) in parts(bytes) {
            if to - from < 3 {
                continue;
            }
            let kind = bytes[from] >> 1 & 63;
            let layer = (bytes[from] & 1) << 5 | bytes[from + 1] >> 3;
            if layer != 0 {
                continue;
            }
            let mut b = Bits::new(&bytes[from + 2..to]);
            match kind {
                33 => {
                    let (id, new) = sps(&mut b).ok_or(BROKEN)??;
                    self.sps.resize(16, None);
                    self.sps[id] = Some(new);
                }
                34 => {
                    let (id, new) = pps(&mut b).ok_or(BROKEN)??;
                    self.pps.retain(|(i, _)| *i != id);
                    self.pps.push((id, new));
                }
                0..=9 | 16..=21 => {
                    if first.is_none() {
                        let slice = self.slice(&mut b, kind).ok_or(BROKEN)??;
                        // Those of the lowest layer that others build on.
                        let base = bytes[from + 1] & 7 == 1 && (kind > 9 || kind % 2 == 1);
                        first = Some((slice, kind, base));
                    }
                    slices.push((from, to));
                }
                _ => {}
            }
        }
        let (s, kind, base) = first.ok_or("there is no picture in it")?;
        if slices.len() > 600 {
            return Err(OTHER);
        }
        let full = kind >= 16;
        let most = 1i32 << s.sps.order_bits;
        let low = self.before & (most - 1);
        let high = self.before.wrapping_sub(low);
        let order = if full {
            s.low
        } else if s.low < low && low - s.low >= most / 2 {
            high.wrapping_add(most).wrapping_add(s.low)
        } else if s.low > low && s.low - low > most / 2 {
            high.wrapping_sub(most).wrapping_add(s.low)
        } else {
            high.wrapping_add(s.low)
        };
        if full {
            self.refs.clear();
        }
        let mut stay: Vec<Ref> = vec![];
        let mut find = |is: &dyn Fn(&Ref) -> bool, long: bool| {
            let mut found = *self.refs.iter().find(|r| is(r))?;
            found.long = long;
            let at = stay.iter().position(|r| r.surface == found.surface);
            Some(at.unwrap_or_else(|| {
                stay.push(found);
                stay.len() - 1
            }))
        };
        let mut long = vec![];
        for (number, part, used) in &s.long {
            let whole = order.wrapping_sub(*number);
            let is = |r: &Ref| {
                if *part {
                    r.order & (most - 1) == *number
                } else {
                    r.order == whole
                }
            };
            let at = find(&is, true);
            if *used {
                long.push(at);
            }
        }
        let mut near = |list: &[(i32, bool)]| {
            let mut now = vec![];
            for (back, used) in list {
                let is = |r: &Ref| !r.long && r.order == order.wrapping_add(*back);
                let at = find(&is, false);
                if *used {
                    now.push(at);
                }
            }
            now
        };
        let (before, after) = (near(&s.short.before), near(&s.short.after));
        if before.len() + after.len() + long.len() > 8 || stay.len() > 15 {
            return Err(OTHER);
        }
        Ok(Picture {
            full,
            intra: full || s.intra,
            order,
            refs: stay,
            before,
            after,
            long,
            short_bits: s.short_bits,
            made_from: s.made_from,
            slices,
            base,
            sps: s.sps,
            pps: s.pps,
        })
    }
    fn slice(&self, b: &mut Bits, kind: u8) -> Option<Read<Slice>> {
        let first = b.one()?;
        if kind >= 16 {
            b.one()?;
        }
        let id = b.upto(63)? as usize;
        // The one before it got lost, so this is the middle of a picture.
        if !first {
            return Some(Err(BROKEN));
        }
        let Some((_, pps)) = self.pps.iter().find(|(i, _)| *i == id) else {
            return Some(Err(FIRST));
        };
        let Some(Some(sps)) = self.sps.get(pps.sps) else {
            return Some(Err(FIRST));
        };
        b.skip(pps.extra_bits as usize)?;
        let intra = b.upto(2)? == 2;
        if pps.output_flag {
            b.one()?;
        }
        let mut new = Slice {
            sps: sps.clone(),
            pps: pps.clone(),
            intra,
            low: 0,
            short: Short::default(),
            short_bits: 0,
            made_from: 0,
            long: vec![],
        };
        // A new beginning.
        if kind == 19 || kind == 20 {
            return Some(Ok(new));
        }
        new.low = b.n(sps.order_bits)? as i32;
        if b.one()? {
            let bits = u32::BITS - sps.shorts.saturating_sub(1).leading_zeros();
            new.short = sps.sets.get(b.n(bits)? as usize)?.clone();
        } else {
            let at = b.at();
            let (set, from) = short(b, sps.shorts, sps.shorts, &sps.sets)?;
            (new.short, new.made_from) = (set, from);
            new.short_bits = (b.at() - at) as u32;
        }
        if let Some(known) = sps.longs {
            let listed = if known > 0 { b.upto(known)? } else { 0 };
            let more = b.upto(16)?;
            let bits = u32::BITS - known.saturating_sub(1).leading_zeros();
            let most = 1i32 << sps.order_bits;
            let mut cycles = 0;
            for i in 0..listed + more {
                let (low, used) = if i < listed {
                    *sps.known.get(b.n(bits)? as usize)?
                } else {
                    (b.n(sps.order_bits)?, b.one()?)
                };
                if i == 0 || i == listed {
                    cycles = 0;
                }
                if b.one()? {
                    cycles += b.upto(0xFFFF)? as i32;
                    // How far back it is.
                    let back = cycles
                        .checked_mul(most)?
                        .checked_add(new.low - low as i32)?;
                    new.long.push((back, false, used));
                } else {
                    new.long.push((low as i32, true, used));
                }
            }
        }
        Some(Ok(new))
    }
    pub fn done(&mut self, p: &Picture, surface: usize) {
        self.refs = p.refs.clone();
        self.refs.push(Ref {
            surface,
            order: p.order,
            long: false,
        });
        if p.base || p.full {
            self.before = p.order;
        }
    }
}
