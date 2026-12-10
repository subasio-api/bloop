//! What a paused receiver already has, so the sender sends only the rest (item 40).
//!
//! A receiver that pauses keeps its partial files, and for each part it started remembers how
//! many full chunks it wrote and checked (a short last chunk is not kept: it comes again). On
//! resuming it fetches the same offer again and sends this list after its request on the first
//! connection. The sender skips the parts listed as done and starts the others at their kept
//! chunk, hashing the chunks before it again from its own file, as the receiver does from its
//! partial file; each part's end frame then proves both sides agree on every chunk, so nothing
//! a receiver claims here can make a wrong file come out.

use std::collections::BTreeMap;

use bloop_file_layer::CHUNK_LEN;
use crate::part::{Part, Span};

/// Most parts one list may name (6 MiB on the wire): more than a million files' worth of
/// 16 MiB parts.
pub const MAX_HAVE: usize = 1 << 18;
const ENTRY_LEN: usize = 24;
/// Marks a part the receiver has whole.
const DONE: u64 = u64::MAX;

/// How much of one part the receiver has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// All of it, checked (and, if it was the file's last part, the file is saved).
    Done,
    /// Its first this many chunks, written and checked; the rest is to come.
    Chunks(u64),
}

/// The parts a receiver has, whole or in part. Parts not listed are to come whole.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Have(BTreeMap<Part, Kept>);

impl Have {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records `part`; listing no chunks of it is the same as not listing it.
    pub fn insert(&mut self, part: Part, kept: Kept) {
        if kept == Kept::Chunks(0) {
            self.0.remove(&part);
        } else {
            self.0.insert(part, kept);
        }
    }

    pub fn get(&self, part: Part) -> Option<Kept> {
        self.0.get(&part).copied()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// File bytes the receiver already has, for a file of `size` bytes numbered `file`.
    pub fn bytes_of(&self, file: u64, size: u64) -> u64 {
        let parts = self.0.range(Part { file, index: 0 }..=Part { file, index: u64::MAX });
        parts
            .filter_map(|(part, kept)| part.span(size).map(|span| kept_bytes(span, *kept)))
            .sum()
    }

    /// The list on the wire: a count (4 bytes), then each part's file and index numbers and its
    /// kept chunks ([`u64::MAX`] for done), 8 bytes each, big-endian.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + self.0.len() * ENTRY_LEN);
        out.extend_from_slice(&(self.0.len() as u32).to_be_bytes());
        for (part, kept) in &self.0 {
            out.extend_from_slice(&part.to_bytes());
            let kept = match kept {
                Kept::Done => DONE,
                Kept::Chunks(n) => *n,
            };
            out.extend_from_slice(&kept.to_be_bytes());
        }
        out
    }

    /// Reads a list made by [`Have::to_bytes`]; `None` if it doesn't read, names a part twice
    /// or names more than [`MAX_HAVE`]. Whether each part exists is checked against the listing
    /// when it is used.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let count = u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?) as usize;
        if count > MAX_HAVE || bytes.len() != 4 + count * ENTRY_LEN {
            return None;
        }
        let mut have = BTreeMap::new();
        for entry in bytes[4..].chunks_exact(ENTRY_LEN) {
            let part = Part::from_bytes(entry[..16].try_into().expect("16 bytes"));
            let kept = match u64::from_be_bytes(entry[16..].try_into().expect("8 bytes")) {
                DONE => Kept::Done,
                0 => return None,
                n => Kept::Chunks(n),
            };
            if have.insert(part, kept).is_some() {
                return None;
            }
        }
        Some(Self(have))
    }
}

/// The longest list on the wire.
pub(crate) const MAX_HAVE_LEN: usize = 4 + MAX_HAVE * ENTRY_LEN;

/// File bytes `kept` stands for in a part at `span`.
pub(crate) fn kept_bytes(span: Span, kept: Kept) -> u64 {
    match kept {
        Kept::Done => span.end - span.start,
        Kept::Chunks(n) => n.saturating_mul(CHUNK_LEN as u64).min(span.end - span.start),
    }
}

/// Full chunks of a part at `span` whose first `opened` chunks were written: a short last chunk
/// doesn't count, since resuming reads back whole chunks.
pub(crate) fn full_chunks(span: Span, opened: u64) -> u64 {
    opened.min((span.end - span.start) / CHUNK_LEN as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = CHUNK_LEN as u64;

    #[test]
    fn a_list_reads_back_and_damage_is_refused() {
        let mut have = Have::new();
        assert_eq!(Have::from_bytes(&have.to_bytes()), Some(Have::new()));
        have.insert(Part { file: 0, index: 0 }, Kept::Done);
        have.insert(Part { file: 3, index: 2 }, Kept::Chunks(5));
        have.insert(Part { file: 4, index: 0 }, Kept::Chunks(0));
        let bytes = have.to_bytes();
        assert_eq!(bytes.len(), 4 + 2 * ENTRY_LEN, "no chunks kept is not listed");
        assert_eq!(Have::from_bytes(&bytes), Some(have.clone()));
        assert_eq!(Have::from_bytes(&bytes[..bytes.len() - 1]), None, "short");
        assert_eq!(Have::from_bytes(&[bytes.as_slice(), &[0]].concat()), None, "long");
        assert_eq!(Have::from_bytes(&[]), None);
        let mut twice = bytes.clone();
        twice[4 + ENTRY_LEN..4 + ENTRY_LEN + 16].copy_from_slice(&bytes[4..20]);
        assert_eq!(Have::from_bytes(&twice), None, "a part named twice");
        let mut zero = bytes.clone();
        zero[4 + ENTRY_LEN + 16..].fill(0);
        assert_eq!(Have::from_bytes(&zero), None, "zero kept chunks");
        let mut huge = (MAX_HAVE as u32 + 1).to_be_bytes().to_vec();
        huge.resize(4 + (MAX_HAVE + 1) * ENTRY_LEN, 0);
        assert_eq!(Have::from_bytes(&huge), None, "too many");
    }

    #[test]
    fn counts_the_bytes_kept_and_only_full_chunks() {
        let size = 20 * MIB + 7; // part 0: 16 MiB, part 1: 4 MiB and 7 bytes
        let mut have = Have::new();
        have.insert(Part { file: 1, index: 0 }, Kept::Done);
        have.insert(Part { file: 1, index: 1 }, Kept::Chunks(2));
        have.insert(Part { file: 2, index: 0 }, Kept::Done);
        assert_eq!(have.bytes_of(1, size), 18 * MIB);
        assert_eq!(have.bytes_of(9, size), 0);
        let last = Part { file: 1, index: 1 }.span(size).unwrap();
        assert_eq!(full_chunks(last, 5), 4, "the 7-byte chunk comes again");
        assert_eq!(full_chunks(last, 3), 3);
        assert_eq!(kept_bytes(last, Kept::Chunks(99)), 4 * MIB + 7, "never past the part");
    }
}
