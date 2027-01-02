//! What an H.264 decoder in the graphics chip has to be told about each picture.
//! Only what an encoder in a graphics chip makes: whole pictures, 8 bits, 4:2:0,
//! nothing that waits for a later picture.
use crate::bits::{Bits, parts};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sps {
    /// Both in blocks of 16 points.
    pub wide: u32,
    pub high: u32,
    pub num_bits: u32,
    pub order: u32,
    pub order_bits: u32,
    pub refs: usize,
    pub gaps: bool,
    pub direct_8x8: bool,
}
#[derive(Clone, Debug)]
pub struct Pps {
    sps: usize,
    pub cabac: bool,
    pub order_present: bool,
    pub active: [u32; 2],
    pub weighted: bool,
    pub weighted_b: u32,
    pub qp: i32,
    pub qs: i32,
    pub chroma_qp: [i32; 2],
    pub deblocking: bool,
    pub constrained: bool,
    pub redundant: bool,
    pub transform_8x8: bool,
}
/// A picture that others may build on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ref {
    /// Which surface it is in. None if it never arrived.
    pub surface: Option<usize>,
    pub num: u32,
    pub order: i32,
    /// The slot it is kept in, if it is.
    pub slot: Option<u32>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Forget(u32),
    ForgetSlot(u32),
    Keep { back: u32, slot: u32 },
    Slots(u32),
    ForgetAll,
    KeepThis(u32),
}
#[derive(Clone, Debug)]
pub struct Picture {
    pub sps: Sps,
    pub pps: Pps,
    /// It can be read by itself, and everything before it is forgotten.
    pub full: bool,
    pub intra: bool,
    pub reference: bool,
    pub num: u32,
    pub order: i32,
    pub marks: Vec<Mark>,
    /// Where its parts are, without their beginnings.
    pub slices: Vec<(usize, usize)>,
}
/// What is known so far.
#[derive(Default)]
pub struct Reader {
    sps: [Option<Sps>; 32],
    pps: Vec<(usize, Pps)>,
    refs: Vec<Ref>,
    num: u32,
    /// High and low part of the last number for the order.
    before: (i32, i32),
    offset: u32,
}
type Read<T> = Result<T, &'static str>;
const BROKEN: &str = "it is broken";
const OTHER: &str = "it is of a kind this decoder doesn't take";

fn sps(b: &mut Bits) -> Option<Read<(usize, Sps)>> {
    let profile = b.n(8)?;
    b.n(16)?;
    let id = b.upto(31)? as usize;
    if [100, 110, 122, 244, 44, 83, 86, 118, 128, 138].contains(&profile) {
        let usual = b.ue()? == 1 && b.ue()? == 0 && b.ue()? == 0;
        // Without loss, and tables of its own.
        if !usual || b.one()? || b.one()? {
            return Some(Err(OTHER));
        }
    }
    let num_bits = b.upto(12)? + 4;
    let order = b.upto(2)?;
    if order == 1 {
        return Some(Err(OTHER));
    }
    let order_bits = if order == 0 { b.upto(12)? + 4 } else { 0 };
    let refs = b.upto(16)? as usize;
    let gaps = b.one()?;
    let (wide, high) = (b.upto(1023)? + 1, b.upto(1023)? + 1);
    if !b.one()? {
        return Some(Err(OTHER));
    }
    let direct_8x8 = b.one()?;
    Some(Ok((
        id,
        Sps {
            wide,
            high,
            num_bits,
            order,
            order_bits,
            refs: refs.max(1),
            gaps,
            direct_8x8,
        },
    )))
}
fn pps(b: &mut Bits, end: usize) -> Option<Read<(usize, Pps)>> {
    let id = b.upto(255)? as usize;
    let sps = b.upto(31)? as usize;
    let (cabac, order_present) = (b.one()?, b.one()?);
    if b.ue()? != 0 {
        return Some(Err(OTHER));
    }
    let active = [b.upto(31)?, b.upto(31)?];
    let (weighted, weighted_b) = (b.one()?, b.n(2)?);
    let (qp, qs, chroma) = (b.within(26)?, b.within(26)?, b.within(12)?);
    let (deblocking, constrained, redundant) = (b.one()?, b.one()?, b.one()?);
    let mut new = Pps {
        sps,
        cabac,
        order_present,
        active,
        weighted,
        weighted_b,
        qp,
        qs,
        chroma_qp: [chroma; 2],
        deblocking,
        constrained,
        redundant,
        transform_8x8: false,
    };
    // The rest is only there if there are bits left before the last one.
    if b.at() < end {
        new.transform_8x8 = b.one()?;
        if b.one()? {
            return Some(Err(OTHER));
        }
        new.chroma_qp[1] = b.within(12)?;
    }
    Some(Ok((id, new)))
}
/// Where the last bit that is one stands, which ends every part.
fn end(part: &[u8]) -> usize {
    let b = Bits::new(part);
    let mut at = b.len();
    while at > 0 && !b.is(at - 1) {
        at -= 1;
    }
    at.saturating_sub(1)
}
struct Slice {
    pps: Pps,
    sps: Sps,
    intra: bool,
    num: u32,
    order_low: i32,
    marks: Vec<Mark>,
}
impl Reader {
    /// Pictures that others may still build on.
    pub fn refs(&self) -> &[Ref] {
        &self.refs
    }
    /// Reads what comes before the picture itself.
    pub fn read(&mut self, bytes: &[u8]) -> Read<Picture> {
        let mut first: Option<(Slice, bool, bool)> = None;
        let mut slices = vec![];
        for (from, to) in parts(bytes) {
            let part = &bytes[from + 1..to];
            let reference = bytes[from] >> 5 & 3 != 0;
            let kind = bytes[from] & 31;
            let mut b = Bits::new(part);
            match kind {
                7 => {
                    let (id, new) = sps(&mut b).ok_or(BROKEN)??;
                    self.sps[id] = Some(new);
                }
                8 => {
                    let (id, new) = pps(&mut b, end(part)).ok_or(BROKEN)??;
                    self.pps.retain(|(i, _)| *i != id);
                    self.pps.push((id, new));
                }
                1 | 5 => {
                    if first.is_none() {
                        let slice = self.slice(&mut b, kind == 5, reference).ok_or(BROKEN)??;
                        first = Some((slice, kind == 5, reference));
                    }
                    slices.push((from, to));
                }
                // Parts of a picture split up differently.
                2..=4 => return Err(OTHER),
                _ => {}
            }
        }
        let (s, full, reference) = first.ok_or("there is no picture in it")?;
        if slices.len() > 256 {
            return Err(OTHER);
        }
        if full {
            self.refs.clear();
            self.num = 0;
            self.before = (0, 0);
            self.offset = 0;
        } else {
            self.gap(&s);
        }
        let order = self.order(&s, full, reference);
        Ok(Picture {
            full,
            intra: full || s.intra,
            reference,
            num: s.num,
            order,
            marks: s.marks,
            slices,
            sps: s.sps,
            pps: s.pps,
        })
    }
    fn slice(&self, b: &mut Bits, full: bool, reference: bool) -> Option<Read<Slice>> {
        b.ue()?;
        let kind = b.upto(9)? % 5;
        // Only pictures by themselves, and those that build on earlier ones.
        if kind != 0 && kind != 2 {
            return Some(Err(OTHER));
        }
        let id = b.upto(255)? as usize;
        let Some((_, pps)) = self.pps.iter().find(|(i, _)| *i == id) else {
            return Some(Err("it needs a full picture first"));
        };
        let Some(sps) = &self.sps[pps.sps] else {
            return Some(Err("it needs a full picture first"));
        };
        let num = b.n(sps.num_bits)?;
        if full {
            b.ue()?;
        }
        let mut order_low = 0;
        if sps.order == 0 {
            order_low = b.n(sps.order_bits)? as i32;
            if pps.order_present {
                b.se()?;
            }
        }
        if pps.redundant {
            b.ue()?;
        }
        let mut active = pps.active[0] + 1;
        if kind == 0 {
            if b.one()? {
                active = b.upto(31)? + 1;
            }
            if b.one()? {
                for i in 0.. {
                    if b.upto(3)? == 3 {
                        break;
                    }
                    b.ue()?;
                    if i > 66 {
                        return None;
                    }
                }
            }
            if pps.weighted {
                b.ue()?;
                b.ue()?;
                for _ in 0..active {
                    for n in [2, 4] {
                        if b.one()? {
                            for _ in 0..n {
                                b.se()?;
                            }
                        }
                    }
                }
            }
        }
        let mut marks = vec![];
        if reference && full {
            b.one()?;
            if b.one()? {
                marks.push(Mark::KeepThis(0));
            }
        } else if reference && b.one()? {
            loop {
                marks.push(match b.upto(6)? {
                    0 => break,
                    1 => Mark::Forget(b.ue()?),
                    2 => Mark::ForgetSlot(b.ue()?),
                    3 => Mark::Keep {
                        back: b.ue()?,
                        slot: b.upto(15)?,
                    },
                    4 => Mark::Slots(b.upto(16)?),
                    5 => Mark::ForgetAll,
                    _ => Mark::KeepThis(b.upto(15)?),
                });
                if marks.len() > 66 {
                    return None;
                }
            }
        }
        Some(Ok(Slice {
            pps: pps.clone(),
            sps: sps.clone(),
            intra: kind == 2,
            num,
            order_low,
            marks,
        }))
    }
    /// The numbers of the pictures that never arrived. They push old ones out.
    fn gap(&mut self, s: &Slice) {
        let around = 1 << s.sps.num_bits;
        let missing = s.num.wrapping_sub(self.num).wrapping_sub(1) & (around - 1);
        if s.num == self.num || missing == 0 {
            return;
        }
        // More than fit leave nothing of what was there anyway.
        for back in (0..missing.min(s.sps.refs as u32)).rev() {
            let num = s.num.wrapping_sub(back + 1) & (around - 1);
            self.slide(s.sps.refs, s.num, around);
            self.refs.push(Ref {
                surface: None,
                num,
                order: 0,
                slot: None,
            });
        }
        self.num = s.num.wrapping_sub(1) & (around - 1);
    }
    /// Makes room for one: the oldest that isn't kept goes.
    fn slide(&mut self, most: usize, now: u32, around: u32) {
        while self.refs.len() >= most {
            let age = |r: &Ref| now.wrapping_sub(r.num) & (around - 1);
            let old = (self.refs.iter().enumerate())
                .filter(|(_, r)| r.slot.is_none())
                .max_by_key(|(_, r)| age(r));
            // If all are kept the stream is wrong. Nothing may grow without end.
            let at = old.map_or(0, |(i, _)| i);
            self.refs.remove(at);
        }
    }
    fn order(&mut self, s: &Slice, full: bool, reference: bool) -> i32 {
        let around = 1u32 << s.sps.num_bits;
        if s.sps.order == 2 {
            if !full && s.num < self.num {
                self.offset = self.offset.wrapping_add(around);
            }
            let twice = self.offset.wrapping_add(s.num).wrapping_mul(2) as i32;
            return if full || reference {
                twice
            } else {
                twice.wrapping_sub(1)
            };
        }
        let (high, low) = self.before;
        let most = 1i32 << s.sps.order_bits;
        let high = if s.order_low < low && low - s.order_low >= most / 2 {
            high.wrapping_add(most)
        } else if s.order_low > low && s.order_low - low > most / 2 {
            high.wrapping_sub(most)
        } else {
            high
        };
        if reference {
            self.before = (high, s.order_low);
        }
        high.wrapping_add(s.order_low)
    }
    /// The picture was decoded into `surface`.
    pub fn done(&mut self, p: &Picture, surface: usize) {
        self.num = p.num;
        if !p.reference {
            return;
        }
        let around = 1u32 << p.sps.num_bits;
        let mut this = Ref {
            surface: Some(surface),
            num: p.num,
            order: p.order,
            slot: None,
        };
        let earlier = |back: u32| p.num.wrapping_sub(back).wrapping_sub(1) & (around - 1);
        for mark in &p.marks {
            match *mark {
                Mark::Forget(back) => {
                    let num = earlier(back);
                    self.refs.retain(|r| r.slot.is_some() || r.num != num);
                }
                Mark::ForgetSlot(slot) => self.refs.retain(|r| r.slot != Some(slot)),
                Mark::Keep { back, slot } => {
                    let num = earlier(back);
                    self.refs.retain(|r| r.slot != Some(slot));
                    if let Some(r) =
                        (self.refs.iter_mut()).find(|r| r.slot.is_none() && r.num == num)
                    {
                        r.slot = Some(slot);
                    }
                }
                Mark::Slots(n) => self.refs.retain(|r| r.slot.is_none_or(|s| s < n)),
                Mark::ForgetAll => {
                    self.refs.clear();
                    self.num = 0;
                    self.before = (0, 0);
                    self.offset = 0;
                    this.num = 0;
                    this.order = 0;
                }
                Mark::KeepThis(slot) => {
                    self.refs.retain(|r| r.slot != Some(slot));
                    this.slot = Some(slot);
                }
            }
        }
        self.slide(p.sps.refs, p.num, around);
        self.refs.push(this);
    }
}
