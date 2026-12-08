//! Resuming a file (C6): a transfer cut off at any chunk picks up from there, on a new path and
//! even with the other cipher, and ends with the same verified file; a receiver whose kept
//! chunks don't match the sender's, or two sides that disagree on where to start, are refused.

use bloop_net::{
    CHUNK_LEN, Entry, EntryKind, FileError, FileKey, Frame, ManifestOpener, ManifestSealer, Opener, Sealer, Suite,
    Summary, chunk_hash,
};

const SUITES: [Suite; 2] = [Suite::Aes256Gcm, Suite::XChaCha20Poly1305];

fn file_of(len: usize, seed: u8) -> Vec<u8> {
    (0..len).map(|i| (i * 31 + i / CHUNK_LEN) as u8 ^ seed).collect()
}

/// What a receiver keeps on disk: the opened bytes and each chunk's hash.
#[derive(Default)]
struct Kept {
    data: Vec<u8>,
    hashes: Vec<[u8; 32]>,
}

impl Kept {
    /// The hashes to resume from: full chunks only, so a short last chunk is dropped and
    /// received again.
    fn full_hashes(&mut self) -> Vec<[u8; 32]> {
        let full = self.data.len() / CHUNK_LEN;
        self.data.truncate(full * CHUNK_LEN);
        self.hashes.truncate(full);
        self.hashes.clone()
    }

    fn keep(&mut self, frame: Frame) -> Option<Summary> {
        match frame {
            Frame::Chunk(chunk) => {
                assert_eq!(chunk.offset, self.data.len() as u64);
                assert_eq!(chunk.index, self.hashes.len() as u64);
                self.data.extend_from_slice(&chunk.data);
                self.hashes.push(chunk.hash);
                None
            }
            Frame::End(summary) => Some(summary),
        }
    }
}

/// The sender's side of a try: seals `data` from chunk `from`, after hashing the chunks before.
fn send_from(key: &FileKey, file: u64, suite: Suite, data: &[u8], from: usize) -> Vec<Vec<u8>> {
    let earlier: Vec<_> = data.chunks(CHUNK_LEN).take(from).map(chunk_hash).collect();
    let mut sealer = Sealer::resume(key, file, suite, &earlier).unwrap();
    assert_eq!(sealer.next_index(), from as u64);
    let mut frames: Vec<_> = data.chunks(CHUNK_LEN).skip(from).map(|c| sealer.seal_chunk(c).unwrap()).collect();
    frames.push(sealer.finish().unwrap().0);
    frames
}

/// The full first try's summary, as an uninterrupted transfer would end.
fn whole(key: &FileKey, data: &[u8]) -> Summary {
    let mut opener = Opener::new(key, 0);
    for frame in send_from(key, 0, Suite::for_this_cpu(), data, 0) {
        opener.open(&frame).unwrap();
    }
    opener.finish().unwrap()
}

#[test]
fn a_file_resumes_from_every_chunk_with_either_cipher() {
    let key = FileKey::random().unwrap();
    let data = file_of(4 * CHUNK_LEN + 1234, 0);
    let expected = whole(&key, &data);
    for (first, second) in [(SUITES[0], SUITES[1]), (SUITES[1], SUITES[0]), (SUITES[0], SUITES[0])] {
        // Cut off after `got` chunks arrived (all 5 means only the end frame was lost).
        for got in 0..=5 {
            let mut kept = Kept::default();
            let mut opener = Opener::new(&key, 0);
            for frame in &send_from(&key, 0, first, &data, 0)[..got] {
                kept.keep(opener.open(frame).unwrap());
            }
            // A new path: both sides start again from what the receiver kept.
            let earlier = kept.full_hashes();
            let mut opener = Opener::resume(&key, 0, &earlier).unwrap();
            assert_eq!(opener.next_index(), earlier.len() as u64);
            let mut summary = None;
            for frame in send_from(&key, 0, second, &data, earlier.len()) {
                summary = kept.keep(opener.open(&frame).unwrap());
            }
            assert_eq!(summary, Some(expected), "{first:?}→{second:?} after {got}");
            assert!(kept.data == data, "{first:?}→{second:?} after {got}: bytes differ");
            assert_eq!(opener.finish().unwrap(), expected);
        }
    }
}

#[test]
fn a_file_resumes_again_and_again() {
    let key = FileKey::random().unwrap();
    let data = file_of(6 * CHUNK_LEN - 7, 3);
    let suite = Suite::for_this_cpu();
    let mut kept = Kept::default();
    for stop in [1, 2, 4, 6] {
        let earlier = kept.full_hashes();
        let mut opener = Opener::resume(&key, 0, &earlier).unwrap();
        let frames = send_from(&key, 0, suite, &data, earlier.len());
        let mut summary = None;
        for frame in &frames[..(stop - earlier.len()).min(frames.len())] {
            summary = kept.keep(opener.open(frame).unwrap());
        }
        if stop == 6 {
            assert_eq!(summary, None, "the end frame is still to come");
            assert_eq!(kept.keep(opener.open(frames.last().unwrap()).unwrap()), Some(whole(&key, &data)));
        }
    }
    assert!(kept.data == data);
}

#[test]
fn a_kept_chunk_that_changed_on_disk_fails_the_file() {
    let key = FileKey::random().unwrap();
    let data = file_of(3 * CHUNK_LEN + 99, 5);
    let mut kept = Kept::default();
    let mut opener = Opener::new(&key, 0);
    for frame in &send_from(&key, 0, Suite::for_this_cpu(), &data, 0)[..2] {
        kept.keep(opener.open(frame).unwrap());
    }
    // The receiver hashes its partial file again before resuming, and one byte had changed.
    kept.data[CHUNK_LEN + 10] ^= 1;
    let earlier: Vec<_> = kept.data.chunks(CHUNK_LEN).map(chunk_hash).collect();
    let mut opener = Opener::resume(&key, 0, &earlier).unwrap();
    let frames = send_from(&key, 0, Suite::for_this_cpu(), &data, 2);
    for frame in &frames[..frames.len() - 1] {
        opener.open(frame).unwrap();
    }
    assert_eq!(opener.open(frames.last().unwrap()).unwrap_err(), FileError::Mismatch);
    assert_eq!(opener.finish().unwrap_err(), FileError::Truncated);
}

#[test]
fn both_sides_must_start_at_the_same_chunk() {
    let key = FileKey::random().unwrap();
    let data = file_of(4 * CHUNK_LEN, 7);
    let hashes: Vec<_> = data.chunks(CHUNK_LEN).map(chunk_hash).collect();
    for (receiver, sender) in [(1, 2), (2, 1), (0, 3)] {
        let mut opener = Opener::resume(&key, 0, &hashes[..receiver]).unwrap();
        let frames = send_from(&key, 0, Suite::for_this_cpu(), &data, sender);
        assert_eq!(opener.open(&frames[0]).unwrap_err(), FileError::Refused, "{receiver} vs {sender}");
        assert_eq!(opener.next_index(), receiver as u64);
    }
    // Resuming file 0's place in file 1 doesn't open either.
    let mut opener = Opener::resume(&key, 1, &hashes[..2]).unwrap();
    assert_eq!(opener.open(&send_from(&key, 0, Suite::for_this_cpu(), &data, 2)[0]).unwrap_err(), FileError::Refused);
}

#[test]
fn a_transfer_with_a_manifest_resumes_in_the_middle() {
    let key = FileKey::random().unwrap();
    let files = [file_of(CHUNK_LEN + 5, 1), file_of(5 * CHUNK_LEN + 17, 2), file_of(300, 3)];
    let names = ["notes.txt", "video.mp4", "small.bin"];
    let mut sealer = ManifestSealer::new(&key);
    let mut wire = Vec::new();
    wire.extend(sealer.add(&Entry::folder(&["Shared"])).unwrap());
    for (name, data) in names.iter().zip(&files) {
        wire.extend(sealer.add(&Entry::file(&["Shared", name], data.len() as u64)).unwrap());
    }
    wire.extend(sealer.finish().unwrap());

    let mut manifest = ManifestOpener::new(&key);
    let listed: Vec<_> = wire.iter().flat_map(|f| manifest.open(f).unwrap()).collect();
    assert_eq!(manifest.finish().unwrap(), 4);
    let mut received = Vec::new();
    for (number, entry) in listed {
        let EntryKind::File { size } = entry.kind else { continue };
        let data = &files[number as usize - 1];
        assert_eq!(size, data.len() as u64);
        let mut kept = Kept::default();
        // The middle file (stream 2) is cut off after 3 chunks and resumed on another path.
        let cut = if number == 2 { 3 } else { usize::MAX };
        let mut opener = Opener::new(&key, number);
        let mut done = None;
        for frame in send_from(&key, number, Suite::Aes256Gcm, data, 0).iter().take(cut) {
            done = kept.keep(opener.open(frame).unwrap());
        }
        if done.is_none() {
            let mut opener = Opener::resume(&key, number, &kept.full_hashes()).unwrap();
            for frame in send_from(&key, number, Suite::XChaCha20Poly1305, data, kept.full_hashes().len()) {
                done = kept.keep(opener.open(&frame).unwrap());
            }
        }
        assert_eq!(done.unwrap().len, size);
        assert!(&kept.data == data, "stream {number}");
        received.push(entry.path.join("/"));
    }
    assert_eq!(received, ["Shared/notes.txt", "Shared/video.mp4", "Shared/small.bin"]);
}
