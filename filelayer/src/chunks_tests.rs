//! Frames only a sender holding the key could make: the public `Sealer` refuses to, so these
//! tests reach into its state to check the receiver refuses them too.

use super::*;

fn key() -> FileKey {
    FileKey::from_bytes([7; 32])
}

#[test]
fn a_chunk_after_a_short_one_is_refused() {
    let mut sealer = Sealer::new(&key(), 0);
    let first = sealer.seal_chunk(&[1; 100]).unwrap();
    assert_eq!(sealer.seal_chunk(&[2; 100]), Err(FileError::AfterShort));
    sealer.progress.short = false;
    let second = sealer.seal_chunk(&[2; 100]).unwrap();

    let mut opener = Opener::new(&key(), 0);
    assert!(matches!(opener.open(&first), Ok(Frame::Chunk(_))));
    assert_eq!(opener.open(&second).unwrap_err(), FileError::AfterShort);
}

#[test]
fn chunks_over_the_limit_or_empty_are_refused() {
    let mut sealer = Sealer::new(&key(), 0);
    assert_eq!(sealer.seal_chunk(&[]), Err(FileError::BadLength));
    assert_eq!(sealer.seal_chunk(&vec![0; CHUNK_LEN + 1]), Err(FileError::BadLength));

    // Sealed by hand around the sealer's checks.
    let big = sealer.seal(KIND_CHUNK, &vec![0; CHUNK_LEN + 1]).unwrap();
    let empty = sealer.seal(KIND_CHUNK, &[]).unwrap();
    let mut opener = Opener::new(&key(), 0);
    assert_eq!(opener.open(&big).unwrap_err(), FileError::BadLength);
    assert_eq!(opener.open(&empty).unwrap_err(), FileError::BadLength);
}

#[test]
fn an_end_frame_that_lies_is_refused() {
    for lie in 0..3 {
        let mut sealer = Sealer::new(&key(), 0);
        let chunk = sealer.seal_chunk(&[5; 1000]).unwrap();
        match lie {
            0 => sealer.progress.next += 1,
            1 => sealer.progress.len += 1,
            _ => {
                sealer.progress.digest.update(b"another chunk's hash");
            }
        }
        // The count is also the end frame's place, so a wrong count doesn't even open.
        let (end, _) = sealer.finish().unwrap();
        let mut opener = Opener::new(&key(), 0);
        opener.open(&chunk).unwrap();
        let expected = if lie == 0 { FileError::Refused } else { FileError::Mismatch };
        assert_eq!(opener.open(&end).unwrap_err(), expected, "lie {lie}");
        assert_eq!(opener.finish().unwrap_err(), FileError::Truncated);
    }
}

#[test]
fn a_file_keeps_one_cipher() {
    let mut aes = Sealer::with_suite(&key(), 0, Suite::Aes256Gcm);
    let mut xchacha = Sealer::with_suite(&key(), 0, Suite::XChaCha20Poly1305);
    let first = aes.seal_chunk(&[1; CHUNK_LEN]).unwrap();
    xchacha.progress.next = 1;
    let second = xchacha.seal_chunk(&[2; 10]).unwrap();

    let mut opener = Opener::new(&key(), 0);
    opener.open(&first).unwrap();
    assert_eq!(opener.open(&second).unwrap_err(), FileError::Malformed);
}

#[test]
fn a_refused_frame_does_not_pick_the_cipher() {
    let mut xchacha = Sealer::with_suite(&key(), 0, Suite::XChaCha20Poly1305);
    let real = xchacha.seal_chunk(&[3; 50]).unwrap();
    let mut forged = real.clone();
    forged[1] = Suite::Aes256Gcm.byte();

    let mut opener = Opener::new(&key(), 0);
    assert_eq!(opener.open(&forged).unwrap_err(), FileError::Refused);
    assert!(matches!(opener.open(&real), Ok(Frame::Chunk(_))));
}

#[test]
fn the_chunk_limit_is_enforced() {
    let mut sealer = Sealer::new(&key(), 0);
    sealer.progress.next = MAX_CHUNKS;
    assert_eq!(sealer.seal_chunk(&[1]), Err(FileError::TooMany));
}
