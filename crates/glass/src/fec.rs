//! Pictures as packets, with spare ones that stand for any that get lost.
//!
//! A picture of `count` parts with `spares` spare ones is whole as soon as any
//! `count` of them are there. So a loss costs no trip there and back.
use crate::wire::{Datagram, HEAD, LONGEST, Part};

/// What is the same in every packet of a picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Head {
    pub picture: u32,
    pub builds_on: u32,
    pub captured: u32,
    pub sent: u32,
    pub hand: u32,
}

/// More are never sent or accepted.
pub fn most_spares(count: usize) -> usize {
    (count + 8).min(8192)
}

/// How many spare packets it takes so that at most one picture in `one_in` is
/// beyond help, when `loss` of all packets get lost, each on its own.
pub fn spares(count: usize, loss: f64, one_in: f64) -> usize {
    let loss = loss.clamp(0.0005, 0.5);
    // Packets lost before `count` arrived: one after the other, exactly.
    let first = (count as f64 * (1. - loss).ln()).exp();
    let (mut now, mut all, mut n) = (first, first, 0);
    let most = most_spares(count);
    if first < f64::MIN_POSITIVE {
        return ((count as f64 * loss * 2.) as usize).clamp(1, most);
    }
    while 1. - all > 1. / one_in && n < most {
        now *= (count + n) as f64 / (n + 1) as f64 * loss;
        all += now;
        n += 1;
    }
    n.clamp(1, most)
}

/// Packets of at most `room` bytes, the spare ones last. None for a picture that
/// is empty or too long.
pub fn cut(head: Head, picture: &[u8], room: usize, spares: usize) -> Vec<Vec<u8>> {
    let most = room.saturating_sub(HEAD).clamp(64, 8192) & !1;
    let size = most.min(picture.len().next_multiple_of(2));
    let count = picture.len().div_ceil(size.max(2));
    if picture.is_empty() || picture.len() > LONGEST || count > usize::from(u16::MAX) / 2 {
        return vec![];
    }
    let mut last = picture[(count - 1) * size..].to_vec();
    last.resize(size, 0);
    let parts: Vec<&[u8]> = (picture.chunks_exact(size).take(count - 1))
        .chain([&last[..]])
        .collect();
    let spares = spares.min(most_spares(count));
    let more = if spares == 0 {
        vec![]
    } else {
        reed_solomon_simd::encode(count, spares, &parts).unwrap_or_default()
    };
    (parts.into_iter())
        .chain(more.iter().map(Vec::as_slice))
        .enumerate()
        .map(|(index, bytes)| {
            Datagram::Part(Part {
                picture: head.picture,
                index: index as u16,
                count: count as u16,
                spares: more.len() as u16,
                size: size as u16,
                len: picture.len() as u32,
                builds_on: head.builds_on,
                captured: head.captured,
                sent: head.sent,
                hand: head.hand,
                bytes,
            })
            .write()
        })
        .collect()
}

/// The packets of one picture as they come in.
#[derive(Debug)]
pub struct Gather {
    count: usize,
    spares: usize,
    size: usize,
    len: usize,
    builds_on: u32,
    parts: Vec<Option<Box<[u8]>>>,
    here: usize,
    done: bool,
}
impl Gather {
    pub fn new(p: &Part) -> Self {
        let (count, spares) = (usize::from(p.count), usize::from(p.spares));
        Self {
            count,
            spares,
            size: usize::from(p.size),
            len: p.len as usize,
            builds_on: p.builds_on,
            parts: vec![None; count + spares],
            here: 0,
            done: false,
        }
    }
    /// Packets that belong to it, and how many of them came.
    pub fn counted(&self) -> (usize, usize) {
        (self.parts.len(), self.here)
    }
    /// The picture, the one time it becomes whole. What does not fit to the first
    /// packet of it is ignored, as are repeats.
    pub fn add(&mut self, p: &Part) -> Option<Vec<u8>> {
        let same = usize::from(p.count) == self.count
            && usize::from(p.spares) == self.spares
            && usize::from(p.size) == self.size
            && p.len as usize == self.len
            && p.builds_on == self.builds_on;
        let slot = self.parts.get_mut(usize::from(p.index)).filter(|_| same)?;
        if slot.is_some() {
            return None;
        }
        // Once it is whole only who came is counted.
        *slot = Some(if self.done {
            [][..].into()
        } else {
            p.bytes.into()
        });
        self.here += 1;
        if self.done || self.here < self.count {
            return None;
        }
        self.done = true;
        let picture = self.join();
        self.parts.iter_mut().flatten().for_each(|b| *b = [].into());
        picture
    }
    fn join(&self) -> Option<Vec<u8>> {
        let (parts, spares) = self.parts.split_at(self.count);
        let here = |all: &'_ [Option<Box<[u8]>>]| -> Vec<(usize, Box<[u8]>)> {
            (all.iter().enumerate())
                .filter_map(|(i, p)| Some((i, p.clone()?)))
                .collect()
        };
        let mended = if parts.iter().all(Option::is_some) {
            Default::default()
        } else {
            reed_solomon_simd::decode(self.count, self.spares, here(parts), here(spares)).ok()?
        };
        let mut all = Vec::with_capacity(self.count * self.size);
        for (i, part) in parts.iter().enumerate() {
            all.extend_from_slice(part.as_deref().or(mended.get(&i).map(Vec::as_slice))?);
        }
        all.truncate(self.len);
        Some(all)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 31 % 251) as u8).collect()
    }
    fn gather<'a>(packets: impl IntoIterator<Item = &'a Vec<u8>>) -> Option<Vec<u8>> {
        let mut g: Option<Gather> = None;
        packets.into_iter().find_map(|p| {
            let Some(Datagram::Part(p)) = Datagram::read(p) else {
                panic!("no part")
            };
            g.get_or_insert_with(|| Gather::new(&p)).add(&p)
        })
    }
    const HERE: Head = Head {
        picture: 7,
        builds_on: 6,
        captured: 1,
        sent: 2,
        hand: 3,
    };

    #[test]
    fn any_packets_are_enough_if_there_are_as_many_as_the_picture_has() {
        for len in [1, 2, 63, 64, 1167, 1168, 1169, 50_001, 1 << 20] {
            let all = picture(len);
            let packets = cut(HERE, &all, 1200, 9);
            assert!(packets.iter().all(|p| p.len() <= 1200));
            let count = packets.len() - 9.min(most_spares(packets.len()));
            assert_eq!(gather(&packets).unwrap(), all, "nothing lost, {len}");
            // The first ones, some in the middle, or in another order.
            assert_eq!(gather(packets.iter().skip(9)).unwrap(), all, "{len}");
            assert_eq!(gather(packets.iter().rev()).unwrap(), all, "{len}");
            let holes = (packets.iter().enumerate())
                .filter(|(i, _)| i % 7 != 3 || i / 7 >= 9)
                .map(|(_, p)| p);
            assert_eq!(gather(holes).unwrap(), all, "{len}");
            assert!(gather(packets.iter().take(count - 1)).is_none());
        }
    }
    #[test]
    fn repeats_and_strangers_change_nothing() {
        let all = picture(9000);
        let packets = cut(HERE, &all, 1200, 2);
        let other = cut(HERE, &picture(5000), 1200, 2);
        let mixed: Vec<_> = (packets.iter())
            .flat_map(|p| [p.clone(), p.clone(), other[0].clone()])
            .collect();
        assert_eq!(gather(&mixed).unwrap(), all);
    }
    #[test]
    fn a_picture_that_is_empty_or_too_long_is_not_sent() {
        assert!(cut(HERE, &[], 1200, 2).is_empty());
        assert!(cut(HERE, &vec![0; LONGEST + 1], 1200, 2).is_empty());
        assert!(!cut(HERE, &vec![0; LONGEST], 1200, 2).is_empty());
    }
    /// Counted with dice, not with the formula the number comes from.
    #[test]
    fn there_are_as_many_spares_as_the_loss_needs_and_not_many_more() {
        let mut dice = 9u64;
        let mut roll = || {
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            (dice >> 11) as f64 / (1u64 << 53) as f64
        };
        for (count, loss) in [(5, 0.01), (50, 0.01), (50, 0.05), (130, 0.1), (400, 0.05)] {
            let n = spares(count, loss, 200.);
            let mut bad = |n: usize| {
                let beyond = |_: &i32| (0..count + n).filter(|_| roll() < loss).count() > n;
                (0..20_000).filter(beyond).count()
            };
            assert!(bad(n) < 160, "{count} at {loss}: {n}");
            assert!(n == 1 || bad(n - 1) > 60, "{count} at {loss}: {n}");
        }
        assert_eq!(spares(10, 0., 100.), 1);
        assert!(spares(3500, 0.5, 1000.) <= most_spares(3500));
    }
}
