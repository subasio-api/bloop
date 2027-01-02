//! Reads the bits of H.264 and HEVC headers. They come from another computer, so
//! everything here has an end and nothing counts on being right.

/// The parts of a picture, without the zeros and the one in front of each.
/// Gives where each begins and ends.
pub fn parts(bytes: &[u8]) -> Vec<(usize, usize)> {
    let mut all: Vec<(usize, usize)> = vec![];
    let mut at = 0;
    while let Some(next) = bytes[at..].windows(3).position(|w| w == [0, 0, 1]) {
        let begins = at + next;
        if let Some(last) = all.last_mut() {
            last.1 = begins;
        }
        at = begins + 3;
        all.push((at, bytes.len()));
    }
    for (from, to) in &mut all {
        // Zeros between two parts belong to neither.
        while to > from && bytes[*to - 1] == 0 {
            *to -= 1;
        }
    }
    all.retain(|(from, to)| to > from);
    all
}

/// A header can be no longer than this.
const LONGEST: usize = 1024;

pub struct Bits {
    bytes: Vec<u8>,
    at: usize,
}
impl Bits {
    /// `part` without the bytes that only keep it from looking like a beginning.
    pub fn new(part: &[u8]) -> Self {
        let mut bytes = Vec::with_capacity(part.len().min(LONGEST));
        let mut zeros = 0;
        for b in part.iter().take(LONGEST) {
            if zeros >= 2 && *b == 3 {
                zeros = 0;
                continue;
            }
            zeros = if *b == 0 { zeros + 1 } else { 0 };
            bytes.push(*b);
        }
        Self { bytes, at: 0 }
    }
    pub fn len(&self) -> usize {
        self.bytes.len() * 8
    }
    pub fn is(&self, at: usize) -> bool {
        self.bytes[at / 8] >> (7 - at % 8) & 1 == 1
    }
    pub fn at(&self) -> usize {
        self.at
    }
    pub fn one(&mut self) -> Option<bool> {
        let byte = self.bytes.get(self.at / 8)?;
        let bit = byte >> (7 - self.at % 8) & 1;
        self.at += 1;
        Some(bit == 1)
    }
    /// Up to 32 bits.
    pub fn n(&mut self, n: u32) -> Option<u32> {
        let mut x = 0u32;
        for _ in 0..n {
            x = x << 1 | u32::from(self.one()?);
        }
        Some(x)
    }
    pub fn skip(&mut self, n: usize) -> Option<()> {
        self.at = self.at.checked_add(n)?;
        (self.at <= self.bytes.len() * 8).then_some(())
    }
    /// A number that takes more bits the larger it is.
    pub fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while !self.one()? {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some(((1u64 << zeros) - 1 + u64::from(self.n(zeros)?)) as u32)
    }
    /// The same, but no more than `most`.
    pub fn upto(&mut self, most: u32) -> Option<u32> {
        self.ue().filter(|x| *x <= most)
    }
    /// The same with a sign.
    pub fn se(&mut self) -> Option<i32> {
        let x = i64::from(self.ue()?);
        Some((if x % 2 == 1 { (x + 1) / 2 } else { -(x / 2) }) as i32)
    }
    pub fn within(&mut self, most: i32) -> Option<i32> {
        self.se().filter(|x| x.abs() <= most)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parts_are_found_and_unpacked() {
        let all = [0, 0, 0, 1, 7, 1, 2, 0, 0, 1, 8, 0, 0, 3, 1, 0, 0, 0, 1];
        assert_eq!(parts(&all), [(4, 7), (10, 15)]);
        let mut b = Bits::new(&all[10..15]);
        assert_eq!(b.n(32), Some(0x0800_0001));
        assert_eq!(b.one(), None);
    }
    #[test]
    fn numbers_of_any_length() {
        // 1, 010, 011, 00100, 00111, then nothing but zeros.
        let mut b = Bits::new(&[0b1010_0110, 0b0100_0011, 0b1000_0000]);
        assert_eq!((b.ue(), b.ue(), b.ue()), (Some(0), Some(1), Some(2)));
        assert_eq!((b.se(), b.se()), (Some(2), Some(-3)));
        assert_eq!(b.ue(), None);
        assert_eq!(Bits::new(&[0; 99]).ue(), None);
    }
}
