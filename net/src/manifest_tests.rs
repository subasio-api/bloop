//! Manifests only a key holder could seal: the public `ManifestSealer` refuses to write them, so
//! these seal raw listings to check the reader refuses them too.

use super::*;
use crate::manifest_entry::{MAX_DEPTH, MAX_NAME_LEN};

fn key() -> FileKey {
    FileKey::from_bytes([9; 32])
}

/// Seals `listing` as the manifest stream, cut into chunks of `chunk` bytes.
fn seal_raw(listing: &[u8], chunk: usize) -> Vec<Vec<u8>> {
    let mut sealer = Sealer::for_stream(&key(), Stream::Manifest, Suite::for_this_cpu(), Progress::new(Stream::Manifest));
    let mut frames: Vec<_> = listing.chunks(chunk).map(|c| sealer.seal_chunk(c).unwrap()).collect();
    frames.push(sealer.finish().unwrap().0);
    frames
}

/// Opens every frame; the first error, or the entries and the count.
fn read(frames: &[Vec<u8>]) -> Result<(Vec<(u64, Entry)>, u64), FileError> {
    let mut opener = ManifestOpener::new(&key());
    let mut entries = Vec::new();
    for frame in frames {
        entries.extend(opener.open(frame)?);
    }
    Ok((entries, opener.finish()?))
}

fn listing(entries: &[Entry], tail: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for entry in entries {
        encode(entry, &mut bytes).unwrap();
    }
    bytes.extend_from_slice(tail);
    bytes
}

#[test]
fn a_listing_split_anywhere_reads_the_same() {
    let entries = [Entry::file(&["Fotos", "Strand é.jpg"], 123_456), Entry::folder(&["leer"]), Entry::file(&["a"], 0)];
    let bytes = listing(&entries, &[0, 0, 0]);
    let numbered: Vec<_> = entries.iter().cloned().enumerate().map(|(n, e)| (n as u64, e)).collect();
    assert_eq!(read(&seal_raw(&bytes, CHUNK_LEN)).unwrap(), (numbered.clone(), 3));
    // Only a stream's last chunk may be short, so chunk boundaries are tried on the reader
    // itself: the same bytes in two pieces, cut at every place.
    for cut in 0..=bytes.len() {
        let mut reader = ManifestOpener::new(&key());
        let mut got = reader.read(&bytes[..cut]).unwrap();
        got.extend(reader.read(&bytes[cut..]).unwrap());
        assert_eq!(got, numbered, "cut at {cut}");
        assert!(reader.listed);
    }
}

#[test]
fn entries_the_format_forbids_are_refused() {
    let name = |name: &[u8]| {
        let mut bytes = vec![1, 0, 0, 0, 0, 0, 0, 0, 5, 1];
        bytes.extend_from_slice(&(name.len() as u16).to_be_bytes());
        bytes.extend_from_slice(name);
        bytes.push(0);
        bytes
    };
    let long = vec![b'a'; MAX_NAME_LEN + 1];
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("unknown type", vec![7, 1, 0, 1, b'a', 0]),
        ("depth 0", vec![2, 0, 0]),
        ("too deep", [vec![2, (MAX_DEPTH + 1) as u8], [0, 1, b'a'].repeat(MAX_DEPTH + 1), vec![0]].concat()),
        ("empty name", name(b"")),
        ("dot", name(b".")),
        ("dot dot", name(b"..")),
        ("slash", name(b"a/b")),
        ("backslash", name(b"a\\b")),
        ("nul", name(b"a\0b")),
        ("not UTF-8", name(&[0xff, 0xfe])),
        ("too long", name(&long)),
        ("bytes after the end", vec![2, 1, 0, 1, b'a', 0, 0, 3]),
        ("no end", vec![2, 1, 0, 1, b'a']),
        ("cut mid-entry", vec![2, 1, 0, 1, b'a', 1, 0, 0]),
    ];
    for (what, bytes) in cases {
        assert_eq!(read(&seal_raw(&bytes, CHUNK_LEN)).unwrap_err(), FileError::BadManifest, "{what}");
    }
    assert_eq!(read(&seal_raw(&name(b"ok"), CHUNK_LEN)).unwrap().1, 1);
}

#[test]
fn a_refused_entry_ends_the_manifest() {
    // A good entry, then an unknown entry type, in a full first chunk.
    let mut bytes = listing(&[Entry::file(&["a"], 1)], &[9]);
    bytes.resize(CHUNK_LEN, 0);
    let mut sealer = Sealer::for_stream(&key(), Stream::Manifest, Suite::for_this_cpu(), Progress::new(Stream::Manifest));
    let first = sealer.seal_chunk(&bytes).unwrap();
    let second = sealer.seal_chunk(&listing(&[Entry::file(&["b"], 2)], &[0])).unwrap();
    let end = sealer.finish().unwrap().0;
    let mut opener = ManifestOpener::new(&key());
    assert_eq!(opener.open(&first).unwrap_err(), FileError::BadManifest);
    assert_eq!(opener.open(&second).unwrap_err(), FileError::BadManifest);
    assert_eq!(opener.open(&end).unwrap_err(), FileError::BadManifest);
    assert_eq!(opener.finish().unwrap_err(), FileError::BadManifest);
}

#[test]
fn padding_is_only_zeros_even_in_later_chunks() {
    let mut bytes = listing(&[Entry::folder(&["x"])], &[0]);
    bytes.resize(CHUNK_LEN + 10, 0);
    assert_eq!(read(&seal_raw(&bytes, CHUNK_LEN)).unwrap().1, 1);
    bytes[CHUNK_LEN + 5] = 1;
    assert_eq!(read(&seal_raw(&bytes, CHUNK_LEN)).unwrap_err(), FileError::BadManifest);
}

#[test]
fn file_and_manifest_frames_never_cross() {
    let manifest = seal_raw(&listing(&[Entry::folder(&["x"])], &[0]), CHUNK_LEN);
    let mut file = Opener::new(&key(), 0);
    assert_eq!(file.open(&manifest[0]).unwrap_err(), FileError::Refused);

    let mut sealer = Sealer::new(&key(), 0);
    let chunk = sealer.seal_chunk(&listing(&[Entry::folder(&["x"])], &[0])).unwrap();
    let mut opener = ManifestOpener::new(&key());
    assert_eq!(opener.open(&chunk).unwrap_err(), FileError::Refused);
    assert!(matches!(Opener::new(&key(), 0).open(&chunk), Ok(Frame::Chunk(_))));
}
