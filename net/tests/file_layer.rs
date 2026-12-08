//! The file layer (C6): files sealed as 1 MiB chunks under a random transfer key open back to
//! the same bytes, and changed, reordered, repeated, misplaced or cut-short data is refused.

use bloop_net::{CHUNK_LEN, FileError, FileKey, Frame, Opener, Sealer, Suite, Summary};

const SUITES: [Suite; 2] = [Suite::Aes256Gcm, Suite::XChaCha20Poly1305];

/// Bytes that differ from chunk to chunk, so a swapped chunk can't open to the same data.
fn file_of(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i * 31 + i / CHUNK_LEN) as u8).collect()
}

/// Seals `data` as file `file` of a transfer: its chunk frames, the end frame and the summary.
fn seal(key: &FileKey, file: u64, suite: Suite, data: &[u8]) -> (Vec<Vec<u8>>, Vec<u8>, Summary) {
    let mut sealer = Sealer::with_suite(key, file, suite);
    let chunks = data.chunks(CHUNK_LEN).map(|c| sealer.seal_chunk(c).unwrap()).collect();
    let (end, summary) = sealer.finish().unwrap();
    (chunks, end, summary)
}

/// Opens every frame in order and returns the file's bytes and summary.
fn open_all(key: &FileKey, file: u64, frames: &[Vec<u8>]) -> Result<(Vec<u8>, Summary), FileError> {
    let mut opener = Opener::new(key, file);
    let mut data = Vec::new();
    for frame in frames {
        match opener.open(frame)? {
            Frame::Chunk(chunk) => {
                assert_eq!(chunk.offset, data.len() as u64);
                assert_eq!(chunk.hash, *blake3::hash(&chunk.data).as_bytes());
                data.extend_from_slice(&chunk.data);
            }
            Frame::End(_) => {}
        }
    }
    Ok((data, opener.finish()?))
}

fn all_frames(chunks: &[Vec<u8>], end: &[u8]) -> Vec<Vec<u8>> {
    chunks.iter().cloned().chain([end.to_vec()]).collect()
}

#[test]
fn files_of_every_shape_round_trip_with_both_ciphers() {
    let key = FileKey::random().unwrap();
    for suite in SUITES {
        for len in [0, 1, 1000, CHUNK_LEN - 1, CHUNK_LEN, CHUNK_LEN + 1, 3 * CHUNK_LEN + 12_345] {
            let data = file_of(len);
            let (chunks, end, summary) = seal(&key, 4, suite, &data);
            assert_eq!(chunks.len(), len.div_ceil(CHUNK_LEN), "{suite:?} {len}");
            let (opened, theirs) = open_all(&key, 4, &all_frames(&chunks, &end)).unwrap();
            assert!(opened == data, "{suite:?} {len}: bytes differ");
            assert_eq!(theirs, summary);
            assert_eq!(summary.len, len as u64);
            assert_eq!(summary.chunks, chunks.len() as u64);
        }
    }
}

#[test]
fn frames_hide_the_data_and_never_repeat() {
    let key = FileKey::random().unwrap();
    let data = vec![0x41u8; 4096];
    let (a, _, _) = seal(&key, 0, Suite::for_this_cpu(), &data);
    let (b, _, _) = seal(&key, 0, Suite::for_this_cpu(), &data);
    assert_ne!(a[0], b[0], "the same chunk sealed twice must differ (random nonce)");
    assert!(!a[0].windows(16).any(|w| w == &data[..16]), "plain bytes on the wire");
    let nonce_len = match Suite::for_this_cpu() {
        Suite::Aes256Gcm => 12,
        Suite::XChaCha20Poly1305 => 24,
    };
    assert_eq!(a[0].len(), 2 + nonce_len + data.len() + 16);
}

#[test]
fn any_flipped_bit_is_refused() {
    let key = FileKey::random().unwrap();
    for suite in SUITES {
        let (chunks, end, _) = seal(&key, 0, suite, &file_of(300));
        let frames = all_frames(&chunks, &end);
        for (which, frame) in frames.iter().enumerate() {
            for byte in 0..frame.len() {
                for bit in [0x01u8, 0x80] {
                    let mut bad = frames.clone();
                    bad[which][byte] ^= bit;
                    assert!(open_all(&key, 0, &bad).is_err(), "{suite:?} frame {which} byte {byte} bit {bit:#x} opened");
                }
            }
        }
    }
}

#[test]
fn a_changed_chunk_leaves_the_opener_waiting_for_the_real_one() {
    let key = FileKey::random().unwrap();
    let data = file_of(2 * CHUNK_LEN + 10);
    let (chunks, end, _) = seal(&key, 0, Suite::for_this_cpu(), &data);
    let mut opener = Opener::new(&key, 0);
    opener.open(&chunks[0]).unwrap();
    let mut bad = chunks[1].clone();
    let last = bad.len() - 1;
    bad[last] ^= 1;
    assert_eq!(opener.open(&bad).unwrap_err(), FileError::Refused);
    assert_eq!(opener.next_index(), 1);
    opener.open(&chunks[1]).unwrap();
    opener.open(&chunks[2]).unwrap();
    assert!(matches!(opener.open(&end), Ok(Frame::End(_))));
    opener.finish().unwrap();
}

#[test]
fn reordered_chunks_are_refused() {
    let key = FileKey::random().unwrap();
    let (chunks, end, _) = seal(&key, 0, Suite::for_this_cpu(), &file_of(3 * CHUNK_LEN));
    for order in [[1, 0, 2], [0, 2, 1], [2, 1, 0]] {
        let frames: Vec<_> = order.iter().map(|&i| chunks[i].clone()).chain([end.clone()]).collect();
        assert_eq!(open_all(&key, 0, &frames).unwrap_err(), FileError::Refused, "{order:?}");
    }
    // The end frame before the last chunk.
    let early = vec![chunks[0].clone(), chunks[1].clone(), end.clone(), chunks[2].clone()];
    assert_eq!(open_all(&key, 0, &early).unwrap_err(), FileError::Refused);
}

#[test]
fn repeated_frames_are_refused() {
    let key = FileKey::random().unwrap();
    let (chunks, end, _) = seal(&key, 0, Suite::for_this_cpu(), &file_of(2 * CHUNK_LEN + 1));
    let twice = vec![chunks[0].clone(), chunks[0].clone(), chunks[1].clone(), chunks[2].clone(), end.clone()];
    assert_eq!(open_all(&key, 0, &twice).unwrap_err(), FileError::Refused);

    let mut opener = Opener::new(&key, 0);
    for frame in all_frames(&chunks, &end) {
        opener.open(&frame).unwrap();
    }
    assert_eq!(opener.open(&end).unwrap_err(), FileError::AfterEnd);
    assert_eq!(opener.open(&chunks[0]).unwrap_err(), FileError::AfterEnd);
}

#[test]
fn a_file_cut_short_is_refused() {
    let key = FileKey::random().unwrap();
    let (chunks, end, _) = seal(&key, 0, Suite::for_this_cpu(), &file_of(3 * CHUNK_LEN + 5));

    // Stopped before the end frame, at every point.
    for kept in 0..=chunks.len() {
        assert_eq!(open_all(&key, 0, &chunks[..kept]).unwrap_err(), FileError::Truncated, "{kept} chunks");
    }
    // The end frame right after fewer chunks: it is bound to its place, so it doesn't open.
    for kept in 0..chunks.len() {
        let frames: Vec<_> = chunks[..kept].iter().cloned().chain([end.clone()]).collect();
        assert_eq!(open_all(&key, 0, &frames).unwrap_err(), FileError::Refused, "{kept} chunks");
    }
    // A frame missing bytes at its end, or nothing but its header.
    for frame in [&chunks[3], &end] {
        for cut in [1, 16, frame.len() - 2, frame.len() - 1] {
            let mut opener = Opener::new(&key, 0);
            if frame == &end {
                for chunk in &chunks {
                    opener.open(chunk).unwrap();
                }
            } else {
                for chunk in &chunks[..3] {
                    opener.open(chunk).unwrap();
                }
            }
            assert!(opener.open(&frame[..frame.len() - cut]).is_err(), "cut {cut}");
        }
    }
    let mut opener = Opener::new(&key, 0);
    assert_eq!(opener.open(&[]).unwrap_err(), FileError::Malformed);
    assert_eq!(opener.open(&[1]).unwrap_err(), FileError::Malformed);
}

#[test]
fn a_short_chunk_cut_to_look_whole_is_refused() {
    // A full file of two chunks and a file whose last chunk was shorter: neither's frames fit
    // the other, and an end frame for one length never matches chunks of another.
    let key = FileKey::random().unwrap();
    let (long, long_end, _) = seal(&key, 0, Suite::for_this_cpu(), &file_of(2 * CHUNK_LEN));
    let (short, short_end, _) = seal(&key, 0, Suite::for_this_cpu(), &file_of(CHUNK_LEN + 10));
    let mixed = vec![long[0].clone(), short[1].clone(), long_end];
    assert!(open_all(&key, 0, &mixed).is_err());
    let mixed = vec![short[0].clone(), long[1].clone(), short_end];
    assert!(open_all(&key, 0, &mixed).is_err());
}

#[test]
fn frames_from_another_file_key_or_cipher_are_refused() {
    let key = FileKey::random().unwrap();
    let other = FileKey::random().unwrap();
    let data = file_of(CHUNK_LEN + 77);
    let (chunks, end, _) = seal(&key, 1, Suite::for_this_cpu(), &data);
    let frames = all_frames(&chunks, &end);

    assert_eq!(open_all(&key, 2, &frames).unwrap_err(), FileError::Refused, "another file number");
    assert_eq!(open_all(&other, 1, &frames).unwrap_err(), FileError::Refused, "another transfer key");

    // The same file sealed again: each frame is bound to its own nonce, so mixing two seals of
    // the same bytes still opens chunk by chunk, but nothing from file 2 fits into file 1.
    let (chunks2, end2, _) = seal(&key, 2, Suite::for_this_cpu(), &data);
    let mixed = vec![chunks[0].clone(), chunks2[1].clone(), end2];
    assert_eq!(open_all(&key, 1, &mixed).unwrap_err(), FileError::Refused);

    // A frame claiming a cipher it wasn't sealed with, or an unknown one.
    for suite_byte in [0u8, 3, 255] {
        let mut bad = frames.clone();
        bad[0][1] = suite_byte;
        assert_eq!(open_all(&key, 1, &bad).unwrap_err(), FileError::Malformed, "suite {suite_byte}");
    }
    // An unknown frame kind.
    let mut bad = frames.clone();
    bad[0][0] = 9;
    assert_eq!(open_all(&key, 1, &bad).unwrap_err(), FileError::Malformed);
    // A chunk frame relabelled as the end, and the end relabelled as a chunk.
    let mut bad = frames.clone();
    bad[0][0] = 2;
    assert!(open_all(&key, 1, &bad).is_err());
    let mut bad = frames;
    let last = bad.len() - 1;
    bad[last][0] = 1;
    assert!(open_all(&key, 1, &bad).is_err());
}

#[test]
fn keys_travel_only_as_bytes_and_debug_hides_them() {
    let key = FileKey::random().unwrap();
    let copy = FileKey::from_bytes(*key.as_bytes());
    assert_eq!(format!("{key:?}"), "FileKey(..)");
    let (chunks, end, _) = seal(&key, 0, Suite::for_this_cpu(), &file_of(10));
    open_all(&copy, 0, &all_frames(&chunks, &end)).unwrap();
    assert_ne!(FileKey::random().unwrap().as_bytes(), key.as_bytes());
}
