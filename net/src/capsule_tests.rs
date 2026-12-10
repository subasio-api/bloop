//! A Capsule's outer records: what opens, and everything that must not.

use iroh::SecretKey;

use super::*;

const SECRET: [u8; 32] = [42; 32];

fn id(seed: u8) -> PublicKey {
    SecretKey::from_bytes(&[seed; 32]).public()
}

fn bytes(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i as u32).wrapping_mul(2_654_435_761).to_be_bytes()[0]).collect()
}

fn seal_with(data: &[u8], key: &CapsuleKey, suite: Suite) -> Vec<u8> {
    let mut writer = CapsuleWriter::with_suite(Vec::new(), key, suite).unwrap();
    // In uneven pieces, as a caller writes them.
    for piece in data.chunks(7_777) {
        writer.write(piece).unwrap();
    }
    writer.finish().unwrap()
}

fn seal(data: &[u8]) -> Vec<u8> {
    seal_with(data, &CapsuleKey::new(&SECRET, id(1), id(2)), Suite::for_this_cpu())
}

/// The reader's side of [`seal`]: from 1, to 2.
fn mine() -> Vec<CapsuleKey> {
    vec![CapsuleKey::new(&[9; 32], id(3), id(2)), CapsuleKey::new(&SECRET, id(1), id(2))]
}

fn open(capsule: &[u8], keys: &[CapsuleKey], len: usize) -> Result<Vec<u8>, CapsuleError> {
    let mut reader = CapsuleReader::open(capsule, keys)?;
    assert_eq!(reader.from(), id(1));
    let mut out = vec![0u8; len];
    reader.read_exact(&mut out)?;
    reader.finish()?;
    Ok(out)
}

fn record(n: usize) -> std::ops::Range<usize> {
    CAPSULE_SALT_LEN + n * SEALED_RECORD..CAPSULE_SALT_LEN + (n + 1) * SEALED_RECORD
}

#[test]
fn contents_of_any_length_come_back_with_either_cipher() {
    for suite in [Suite::Aes256Gcm, Suite::XChaCha20Poly1305] {
        for len in [0, 1, RECORD_DATA - 1, RECORD_DATA, RECORD_DATA + 1, 3 * RECORD_DATA + 5] {
            let data = bytes(len);
            let capsule = seal_with(&data, &CapsuleKey::new(&SECRET, id(1), id(2)), suite);
            let records = len.div_ceil(RECORD_DATA).max(1);
            assert_eq!(capsule.len(), CAPSULE_SALT_LEN + records * SEALED_RECORD, "{suite:?} {len}: whole records only");
            assert_eq!(open(&capsule, &mine(), len).unwrap(), data, "{suite:?} {len}");
        }
    }
}

#[test]
fn nothing_readable_is_in_a_capsule() {
    let data = vec![b'A'; 3 * RECORD_DATA];
    let capsule = seal(&data);
    for needle in [&id(1).as_bytes()[..], &id(2).as_bytes()[..], &SECRET[..], &data[..32]] {
        assert!(!capsule.windows(needle.len()).any(|w| w == needle), "found {needle:?}");
    }
    assert_ne!(seal(&data)[..64], capsule[..64], "a new salt and key every time");
}

#[test]
fn any_other_key_fails() {
    let capsule = seal(&bytes(100_000));
    let wrong = [
        CapsuleKey::new(&[43; 32], id(1), id(2)),
        CapsuleKey::new(&SECRET, id(2), id(1)),
        CapsuleKey::new(&SECRET, id(1), id(3)),
        CapsuleKey::new(&SECRET, id(3), id(2)),
    ];
    for key in wrong {
        assert!(matches!(CapsuleReader::open(&capsule[..], &[key]), Err(CapsuleError::NotForYou)));
    }
    assert!(matches!(CapsuleReader::open(&capsule[..], &[]), Err(CapsuleError::NotForYou)));
    assert!(matches!(CapsuleReader::open(&b"short"[..], &mine()), Err(CapsuleError::NotForYou)));
}

#[test]
fn a_changed_reordered_or_cut_capsule_is_refused() {
    let len = 3 * RECORD_DATA + 5;
    let capsule = seal(&bytes(len));
    let changed = |at: usize| {
        let mut copy = capsule.clone();
        copy[at] ^= 1;
        copy
    };
    assert!(matches!(open(&changed(3), &mine(), len), Err(CapsuleError::NotForYou)), "salt");
    assert!(matches!(open(&changed(record(0).start + 9), &mine(), len), Err(CapsuleError::NotForYou)));
    assert!(matches!(open(&changed(record(2).end - 1), &mine(), len), Err(CapsuleError::Damaged)), "a tag");
    assert!(matches!(open(&changed(record(3).start), &mine(), len), Err(CapsuleError::Damaged)), "the last record");

    let mut swapped = capsule[..record(1).start].to_vec();
    swapped.extend_from_slice(&capsule[record(2)]);
    swapped.extend_from_slice(&capsule[record(1)]);
    swapped.extend_from_slice(&capsule[record(3)]);
    assert!(matches!(open(&swapped, &mine(), len), Err(CapsuleError::Damaged)), "reordered");

    let mut repeated = capsule[..record(2).end].to_vec();
    repeated.extend_from_slice(&capsule[record(2)]);
    repeated.extend_from_slice(&capsule[record(3)]);
    assert!(matches!(open(&repeated, &mine(), len), Err(CapsuleError::Damaged)), "a record twice");

    for cut in [record(3).start, record(3).end - 1, record(1).start + 100] {
        assert!(matches!(open(&capsule[..cut], &mine(), len), Err(CapsuleError::Truncated)), "cut at {cut}");
    }
    // The last record dropped, and the one before claiming to be last, can't be made without the key.
    let mut longer = capsule.clone();
    longer.push(0);
    assert!(matches!(open(&longer, &mine(), len), Err(CapsuleError::Extra)), "a byte after the end");
    let mut again = capsule.clone();
    again.extend_from_slice(&capsule[record(3)]);
    assert!(matches!(open(&again, &mine(), len), Err(CapsuleError::Extra)), "a record after the last");
}

#[test]
fn contents_left_unread_or_read_past_their_end_are_refused() {
    let capsule = seal(&bytes(RECORD_DATA + 10));
    assert!(matches!(open(&capsule, &mine(), RECORD_DATA + 9), Err(CapsuleError::Extra)));
    assert!(matches!(open(&capsule, &mine(), RECORD_DATA + 11), Err(CapsuleError::Truncated)));
    let empty = seal(&[]);
    assert!(matches!(open(&empty, &mine(), 1), Err(CapsuleError::Truncated)));
}
