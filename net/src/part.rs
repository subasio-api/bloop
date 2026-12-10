//! Cutting files into parts, so one transfer can run over several connections at once
//! (`docs/connectivity.md`, "File layer").
//!
//! Every file is cut the same way on both sides, from its size alone: part `n` holds chunks
//! `n * PART_CHUNKS` up to the next part (the last part ends with the file). A file of up to
//! [`PART_CHUNKS`] chunks, and an empty one, is one part. Each part is sealed as a run of the
//! file's own chunk frames, numbered by their place in the whole file, with an end frame of its
//! own, so a part only opens where it belongs, and a whole file sent as one part is exactly the
//! file as [`crate::Sealer`] seals it.

use bloop_file_layer::CHUNK_LEN;

/// Chunks in every part but a file's last.
pub const PART_CHUNKS: u64 = 16;
/// Length of a part's header on the wire.
pub const PART_HEAD_LEN: usize = 16;

/// One part of one file of a transfer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Part {
    /// The file's entry number in the manifest.
    pub file: u64,
    /// Which part, from 0.
    pub index: u64,
}

/// Where a part lies in its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    /// Its first chunk's index in the file.
    pub first: u64,
    /// Where its bytes start.
    pub start: u64,
    /// Where they end (exclusive).
    pub end: u64,
}

impl Span {
    /// All of a file of `size` bytes, as one part.
    pub fn whole(size: u64) -> Self {
        Self { first: 0, start: 0, end: size }
    }
}

/// How many parts a file of `size` bytes is cut into: at least one.
pub fn part_count(size: u64) -> u64 {
    size.div_ceil(PART_CHUNKS * CHUNK_LEN as u64).max(1)
}

impl Part {
    /// Where this part lies in a file of `size` bytes, or `None` if the file has no such part.
    pub fn span(self, size: u64) -> Option<Span> {
        if self.index >= part_count(size) {
            return None;
        }
        let first = self.index * PART_CHUNKS;
        let start = first * CHUNK_LEN as u64;
        // Saturating: a manifest may claim a size near u64::MAX (its last part then fails to open).
        let end = start.saturating_add(PART_CHUNKS * CHUNK_LEN as u64).min(size);
        Some(Span { first, start, end })
    }

    /// The header that starts the part on the wire: the file's number, then the part's.
    pub fn to_bytes(self) -> [u8; PART_HEAD_LEN] {
        let mut head = [0u8; PART_HEAD_LEN];
        head[..8].copy_from_slice(&self.file.to_be_bytes());
        head[8..].copy_from_slice(&self.index.to_be_bytes());
        head
    }

    /// Reads a header written by [`Part::to_bytes`].
    pub fn from_bytes(head: [u8; PART_HEAD_LEN]) -> Self {
        Self {
            file: u64::from_be_bytes(head[..8].try_into().expect("8 bytes")),
            index: u64::from_be_bytes(head[8..].try_into().expect("8 bytes")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = CHUNK_LEN as u64;

    #[test]
    fn files_are_cut_into_parts_that_tile_them() {
        assert_eq!(part_count(0), 1);
        assert_eq!(Part { file: 3, index: 0 }.span(0), Some(Span::whole(0)));
        assert_eq!(Part { file: 3, index: 1 }.span(0), None);
        assert_eq!(part_count(PART_CHUNKS * MIB), 1);
        assert_eq!(part_count(PART_CHUNKS * MIB + 1), 2);
        for size in [1, MIB, 5 * MIB + 3, PART_CHUNKS * MIB, 3 * PART_CHUNKS * MIB - 1, 40 * PART_CHUNKS * MIB + 7] {
            let mut next = 0;
            for index in 0..part_count(size) {
                let span = Part { file: 0, index }.span(size).unwrap();
                assert_eq!(span.start, next, "{size}: parts follow each other");
                assert_eq!(span.start, span.first * MIB, "{size}: parts start on a chunk");
                assert!(span.end > span.start, "{size}: no empty part");
                next = span.end;
            }
            assert_eq!(next, size, "{size}: the last part ends with the file");
            assert_eq!(Part { file: 0, index: part_count(size) }.span(size), None);
        }
        assert_eq!(Part { file: 0, index: 0 }.span(7 * MIB), Some(Span::whole(7 * MIB)));
    }

    #[test]
    fn a_part_header_reads_back() {
        let part = Part { file: 0x0102_0304_0506_0708, index: u64::MAX - 1 };
        assert_eq!(Part::from_bytes(part.to_bytes()), part);
    }
}
