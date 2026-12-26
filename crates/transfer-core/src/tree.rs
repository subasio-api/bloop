//! A file's BLAKE3 hash, built from the hashes of its pieces, so a transfer
//! that checks every piece gets the whole file's hash without a second pass.
//!
//! A piece is `CHUNK` bytes, a power of two of BLAKE3's own chunks, so each
//! one is a whole subtree of BLAKE3's tree and its chaining value can be
//! combined with its neighbours' into exactly `blake3::hash` of the file.
use blake3::hazmat::{HasherExt, Mode, merge_subtrees_non_root, merge_subtrees_root};
use protocol::{CHUNK, Digest};

/// What one piece is checked against: its chaining value, tied to where it
/// sits, or for a file of one piece simply the file's hash.
pub fn piece_digest(offset: u64, bytes: &[u8], file_len: u64) -> Digest {
    if file_len <= CHUNK as u64 {
        return *blake3::hash(bytes).as_bytes();
    }
    blake3::Hasher::new()
        .set_input_offset(offset)
        .update(bytes)
        .finalize_non_root()
}

/// Combines piece digests, given in order.
#[derive(Clone)]
pub struct Tree {
    len: u64,
    stack: Vec<Digest>,
    pieces: u64,
}
impl Tree {
    pub fn new(len: u64) -> Self {
        Self {
            len,
            stack: Vec::new(),
            pieces: 0,
        }
    }
    pub fn push(&mut self, digest: Digest) {
        // Merging waits until more is known to follow, because the very last
        // merge is made differently.
        while self.stack.len() > self.pieces.count_ones() as usize {
            let right = self.stack.pop().unwrap();
            let left = self.stack.pop().unwrap();
            self.stack
                .push(merge_subtrees_non_root(&left, &right, Mode::Hash));
        }
        self.stack.push(digest);
        self.pieces += 1;
    }
    /// The file's hash, once every piece was pushed.
    pub fn finish(mut self) -> Digest {
        let Some(mut right) = self.stack.pop() else {
            return *blake3::hash(&[]).as_bytes();
        };
        if self.len <= CHUNK as u64 {
            return right;
        }
        while self.stack.len() > 1 {
            let left = self.stack.pop().unwrap();
            right = merge_subtrees_non_root(&left, &right, Mode::Hash);
        }
        match self.stack.pop() {
            Some(left) => *merge_subtrees_root(&left, &right, Mode::Hash).as_bytes(),
            // Fewer pieces than the length calls for: no hash matches this.
            None => right,
        }
    }
}

/// [`Tree`] fed with bytes cut anywhere.
#[cfg(test)]
struct Stream {
    tree: Tree,
    buffer: Vec<u8>,
    at: u64,
}
#[cfg(test)]
impl Stream {
    fn new(len: u64) -> Self {
        Self {
            tree: Tree::new(len),
            buffer: Vec::new(),
            at: 0,
        }
    }
    fn update(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let n = bytes.len().min(CHUNK - self.buffer.len());
            self.buffer.extend_from_slice(&bytes[..n]);
            bytes = &bytes[n..];
            if self.buffer.len() == CHUNK {
                self.flush();
            }
        }
    }
    fn flush(&mut self) {
        let digest = piece_digest(self.at, &self.buffer, self.tree.len);
        self.at += self.buffer.len() as u64;
        self.tree.push(digest);
        self.buffer.clear();
    }
    fn finish(mut self) -> Digest {
        if !self.buffer.is_empty() {
            self.flush();
        }
        self.tree.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(len: usize, seed: u64) -> Vec<u8> {
        let mut out = vec![0; len];
        blake3::Hasher::new()
            .update(&seed.to_le_bytes())
            .finalize_xof()
            .fill(&mut out);
        out
    }

    /// The hash from whole pieces, as both ends of a transfer compute it.
    fn by_pieces(bytes: &[u8]) -> Digest {
        let len = bytes.len() as u64;
        let mut tree = Tree::new(len);
        for (i, piece) in bytes.chunks(CHUNK).enumerate() {
            tree.push(piece_digest((i * CHUNK) as u64, piece, len));
        }
        tree.finish()
    }

    const EDGES: [usize; 17] = [
        0,
        1,
        1023,
        1024,
        1025,
        CHUNK - 1,
        CHUNK,
        CHUNK + 1,
        2 * CHUNK - 1,
        2 * CHUNK,
        2 * CHUNK + 1,
        3 * CHUNK,
        4 * CHUNK + 1023,
        5 * CHUNK + 7,
        8 * CHUNK,
        9 * CHUNK + 1,
        17 * CHUNK + 5,
    ];

    #[test]
    fn pieces_combine_into_the_same_hash_as_the_whole_file() {
        for len in EDGES {
            let bytes = data(len, len as u64);
            assert_eq!(
                by_pieces(&bytes),
                *blake3::hash(&bytes).as_bytes(),
                "{len} bytes"
            );
        }
    }

    #[test]
    fn random_sizes_match() {
        for round in 0..60u64 {
            let len = (rand::random::<u32>() as usize) % (12 * CHUNK);
            let bytes = data(len, round);
            assert_eq!(
                by_pieces(&bytes),
                *blake3::hash(&bytes).as_bytes(),
                "{len} bytes"
            );
        }
    }

    /// Bytes may arrive cut anywhere.
    #[test]
    fn random_splits_match() {
        for (round, len) in EDGES.into_iter().enumerate() {
            let bytes = data(len, round as u64 + 100);
            let mut stream = Stream::new(len as u64);
            let mut left = &bytes[..];
            while !left.is_empty() {
                let n = 1 + (rand::random::<u32>() as usize) % (CHUNK + CHUNK / 2);
                let (now, rest) = left.split_at(n.min(left.len()));
                stream.update(now);
                left = rest;
            }
            assert_eq!(
                stream.finish(),
                *blake3::hash(&bytes).as_bytes(),
                "{len} bytes"
            );
        }
    }

    /// A piece's digest is tied to where it sits, so pieces cannot be swapped.
    #[test]
    fn a_piece_in_the_wrong_place_does_not_check_out() {
        let bytes = data(CHUNK, 1);
        let len = 4 * CHUNK as u64;
        assert_ne!(
            piece_digest(0, &bytes, len),
            piece_digest(CHUNK as u64, &bytes, len)
        );
    }
}
