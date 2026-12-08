//! The encrypted manifest (C6): names, sizes and folders arrive intact under the transfer key,
//! nothing of them is readable in the frames, and a changed, reordered or cut-short manifest is
//! refused.

use bloop_net::{
    CHUNK_LEN, Entry, EntryKind, FileError, FileKey, MANIFEST_PAD, MAX_DEPTH, MAX_NAME_LEN, ManifestOpener, ManifestSealer,
    Opener, Suite,
};

const SUITES: [Suite; 2] = [Suite::Aes256Gcm, Suite::XChaCha20Poly1305];

fn seal(key: &FileKey, suite: Suite, entries: &[Entry]) -> Vec<Vec<u8>> {
    let mut sealer = ManifestSealer::with_suite(key, suite);
    let mut frames = Vec::new();
    for entry in entries {
        frames.extend(sealer.add(entry).unwrap());
    }
    assert_eq!(sealer.entries(), entries.len() as u64);
    frames.extend(sealer.finish().unwrap());
    frames
}

fn open(key: &FileKey, frames: &[Vec<u8>]) -> Result<Vec<Entry>, FileError> {
    let mut opener = ManifestOpener::new(key);
    let mut entries = Vec::new();
    for frame in frames {
        for (number, entry) in opener.open(frame)? {
            assert_eq!(number, entries.len() as u64);
            entries.push(entry);
        }
    }
    assert_eq!(opener.finish()?, entries.len() as u64);
    Ok(entries)
}

fn sample() -> Vec<Entry> {
    vec![
        Entry::file(&["Quarterly secret plans.pdf"], 20_971_520),
        Entry::folder(&["Holiday 2026"]),
        Entry::file(&["Holiday 2026", "Strand Mallorca.jpg"], 4_321_987),
        Entry::file(&["Holiday 2026", "Ünïcödé 名前 🎉.txt"], 0),
        Entry::folder(&["Holiday 2026", "empty folder"]),
        Entry::file(&["huge.bin"], u64::MAX),
    ]
}

#[test]
fn names_sizes_and_folders_round_trip_with_both_ciphers() {
    let key = FileKey::random().unwrap();
    for suite in SUITES {
        assert_eq!(open(&key, &seal(&key, suite, &sample())).unwrap(), sample(), "{suite:?}");
        assert_eq!(open(&key, &seal(&key, suite, &[])).unwrap(), Vec::<Entry>::new(), "{suite:?} empty");
    }
}

#[test]
fn twenty_thousand_entries_stream_through_several_chunks() {
    let key = FileKey::random().unwrap();
    let names: Vec<String> = (0..20_000).map(|i| format!("photo number {i:05} from the long trip.jpg")).collect();
    let entries: Vec<Entry> =
        names.iter().enumerate().map(|(i, name)| Entry::file(&["Trip", name.as_str()], i as u64)).collect();
    let mut sealer = ManifestSealer::new(&key);
    let mut opener = ManifestOpener::new(&key);
    let mut frames = 0;
    let mut got = Vec::new();
    // Frames go out as entries are added, and each is read as it arrives.
    for entry in &entries {
        for frame in sealer.add(entry).unwrap() {
            assert!(frame.len() > CHUNK_LEN);
            frames += 1;
            got.extend(opener.open(&frame).unwrap().into_iter().map(|(_, e)| e));
        }
    }
    for frame in sealer.finish().unwrap() {
        frames += 1;
        got.extend(opener.open(&frame).unwrap().into_iter().map(|(_, e)| e));
    }
    assert!(frames >= 3, "{frames} frames");
    assert_eq!(opener.finish().unwrap(), 20_000);
    assert!(got == entries);
}

#[test]
fn no_name_or_size_is_readable_on_the_wire() {
    let key = FileKey::random().unwrap();
    let wire: Vec<u8> = seal(&key, Suite::for_this_cpu(), &sample()).concat();
    for entry in sample() {
        for name in &entry.path {
            let utf16: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            for needle in [name.as_bytes(), &utf16, &name.as_bytes()[..4.min(name.len())]] {
                assert!(!wire.windows(needle.len()).any(|w| w == needle), "{name:?} readable");
            }
        }
        if let EntryKind::File { size } = entry.kind {
            for needle in [size.to_be_bytes(), size.to_le_bytes()] {
                assert!(!wire.windows(8).any(|w| w == needle), "size {size} readable");
            }
        }
    }
}

#[test]
fn frame_lengths_hide_how_long_the_names_are() {
    let key = FileKey::random().unwrap();
    let suite = Suite::for_this_cpu();
    let lengths = |entries: &[Entry]| seal(&key, suite, entries).iter().map(Vec::len).collect::<Vec<_>>();
    let short = lengths(&[Entry::file(&["a"], 1)]);
    assert_eq!(short, lengths(&sample()));
    assert_eq!(short, lengths(&[]));
    let long_name = "n".repeat(MAX_NAME_LEN);
    let name = long_name.as_str();
    let long = lengths(&[Entry::file(&[name; 3], 7)]);
    assert_eq!(long, lengths(&[Entry::file(&[name; 2], 7), Entry::folder(&["x"])]));
    // The plain listing is a whole number of pads.
    let overhead = short[0] - MANIFEST_PAD;
    assert_eq!((long[0] - overhead) % MANIFEST_PAD, 0);
}

#[test]
fn a_changed_reordered_or_cut_short_manifest_is_refused() {
    let key = FileKey::random().unwrap();
    let names: Vec<String> = (0..60_000).map(|i| format!("file {i} with a name long enough to fill chunks")).collect();
    let entries: Vec<Entry> = names.iter().map(|n| Entry::file(&[n.as_str()], 1)).collect();
    let frames = seal(&key, Suite::for_this_cpu(), &entries);
    assert!(frames.len() >= 4);

    let mut flipped = frames.clone();
    flipped[1][40] ^= 1;
    assert_eq!(open(&key, &flipped).unwrap_err(), FileError::Refused);
    let mut swapped = frames.clone();
    swapped.swap(0, 1);
    assert_eq!(open(&key, &swapped).unwrap_err(), FileError::Refused);
    let repeated = [&frames[..1], &frames[..]].concat();
    assert_eq!(open(&key, &repeated).unwrap_err(), FileError::Refused);
    for kept in 0..frames.len() {
        assert_eq!(open(&key, &frames[..kept]).unwrap_err(), FileError::Truncated, "{kept} frames");
    }
    let other = FileKey::random().unwrap();
    assert_eq!(open(&other, &frames).unwrap_err(), FileError::Refused);
    // A manifest frame isn't a file's, nor a file's a manifest's.
    assert_eq!(Opener::new(&key, 0).open(&frames[0]).unwrap_err(), FileError::Refused);
}

#[test]
fn entries_that_would_make_a_path_ambiguous_are_refused_when_added() {
    let key = FileKey::random().unwrap();
    let mut sealer = ManifestSealer::new(&key);
    let deep: Vec<&str> = vec!["d"; MAX_DEPTH + 1];
    let long = "x".repeat(MAX_NAME_LEN + 1);
    let long = long.as_str();
    let bad = [
        Entry::file(&[], 1),
        Entry::file(&[""], 1),
        Entry::file(&["."], 1),
        Entry::folder(&["a", ".."]),
        Entry::file(&["a/b"], 1),
        Entry::file(&["a\\b"], 1),
        Entry::file(&["a\0b"], 1),
        Entry::file(&deep, 1),
        Entry::file(&[long], 1),
    ];
    for entry in &bad {
        assert_eq!(sealer.add(entry).unwrap_err(), FileError::BadManifest, "{entry:?}");
    }
    // Nothing of a refused entry was written: the good one after them reads back alone.
    let ok = Entry::file(&[".hidden", "a..b", "name."], 3);
    assert!(sealer.add(&ok).unwrap().is_empty());
    assert_eq!(sealer.entries(), 1);
    assert_eq!(open(&key, &sealer.finish().unwrap()).unwrap(), vec![ok]);
}
