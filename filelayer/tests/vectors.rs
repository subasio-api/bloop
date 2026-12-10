//! Shared test vectors between this crate and its WebAssembly build in the browser
//! (`web/src/transfer/fileLayer.test.ts`, through `wasm/`).
//!
//! Each side writes a fixture of frames it sealed and checks both files the same way:
//! - `file_rust.txt` is written here;
//! - `file_web.txt` is written by the browser test.
//!
//! What the frames hold is fixed below (and mirrored in the browser test), so only the frames
//! (random nonces) are stored. To write a fresh fixture, delete it and run the test that writes
//! it (here: `cargo test --manifest-path filelayer/Cargo.toml --test vectors`; there:
//! `npx vitest run fileLayer`).

use std::collections::HashMap;
use std::path::PathBuf;

use bloop_file_layer::{
    CHUNK_LEN, Entry, FileError, FileKey, Frame, ManifestOpener, ManifestSealer, Opener, Sealer, Suite, chunk_hash,
};

const SUITES: [(&str, Suite); 2] = [("aes", Suite::Aes256Gcm), ("xchacha", Suite::XChaCha20Poly1305)];

fn key() -> FileKey {
    FileKey::from_bytes(std::array::from_fn(|i| i as u8))
}

/// The plain bytes the vectors carry: the same function in the browser test.
fn pattern(seed: u32, len: usize) -> Vec<u8> {
    (0..len as u32).map(|i| (i.wrapping_mul(131).wrapping_add(seed * 17) % 256) as u8).collect()
}

/// The full chunks a resumed file already has (2 of them), and its last chunk.
fn resumed_earlier() -> Vec<[u8; 32]> {
    vec![chunk_hash(&pattern(2, CHUNK_LEN)), chunk_hash(&pattern(3, CHUNK_LEN))]
}

fn manifest_entries() -> Vec<Entry> {
    vec![
        Entry::file(&["a.txt"], 2_000_000),
        Entry::folder(&["docs"]),
        Entry::file(&["docs", "b.pdf"], 20),
        Entry::folder(&["docs", "empty"]),
    ]
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex")).collect()
}

fn frames(line: &str) -> Vec<Vec<u8>> {
    line.split(',').map(unhex).collect()
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

fn read(name: &str) -> HashMap<String, String> {
    let text = std::fs::read_to_string(fixture(name)).expect("fixture file");
    text.lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let (key, value) = line.split_once('=').expect("key=value");
            (key.to_owned(), value.to_owned())
        })
        .collect()
}

/// Opens every frame of file `file` after `earlier`; returns the plain bytes and the summary.
fn open_all(file: u64, earlier: &[[u8; 32]], frames: &[Vec<u8>]) -> Result<(Vec<u8>, [u8; 32], u64, u64), FileError> {
    let mut opener = Opener::resume(&key(), file, earlier)?;
    let mut plain = Vec::new();
    for frame in frames {
        if let Frame::Chunk(chunk) = opener.open(frame)? {
            plain.extend_from_slice(&chunk.data);
        }
    }
    let summary = opener.finish()?;
    Ok((plain, summary.digest, summary.chunks, summary.len))
}

/// Everything both sides check on one fixture.
fn check(fixture: &HashMap<String, String>) {
    assert_eq!(fixture["key"], hex(key().as_bytes()));
    for (name, suite) in SUITES {
        let whole = frames(&fixture[&format!("{name}.whole")]);
        assert!(whole.iter().all(|frame| frame[1] == suite_byte(suite)), "{name}: cipher byte");
        let (plain, _, chunks, len) = open_all(0, &[], &whole).expect("whole file opens");
        assert_eq!((plain, chunks, len), (pattern(1, 700), 1, 700));

        let empty = frames(&fixture[&format!("{name}.empty")]);
        assert_eq!(open_all(1, &[], &empty).expect("empty file opens").2, 0);

        let resumed = frames(&fixture[&format!("{name}.resumed")]);
        let (plain, digest, chunks, len) = open_all(5, &resumed_earlier(), &resumed).expect("resumed opens");
        assert_eq!((plain, chunks, len), (pattern(4, 300), 3, 2 * CHUNK_LEN as u64 + 300));
        assert_eq!(hex(&digest), fixture[&format!("{name}.resumed.digest")]);

        // Tampering: a changed byte, another file's number, a missing end, frames out of order,
        // another file's end frame, or other kept chunks are all refused.
        let mut changed = whole.clone();
        let last = changed[0].len() - 1;
        changed[0][last] ^= 1;
        assert_eq!(open_all(0, &[], &changed).unwrap_err(), FileError::Refused);
        assert_eq!(open_all(9, &[], &whole).unwrap_err(), FileError::Refused);
        assert_eq!(open_all(0, &[], &whole[..1]).unwrap_err(), FileError::Truncated);
        assert_eq!(open_all(0, &[], &[whole[1].clone(), whole[0].clone()]).unwrap_err(), FileError::Refused);
        assert_eq!(open_all(0, &[], &[whole[0].clone(), empty[0].clone()]).unwrap_err(), FileError::Refused);
        let other = [chunk_hash(&pattern(2, CHUNK_LEN)), chunk_hash(&pattern(2, CHUNK_LEN))];
        assert_eq!(open_all(5, &other, &resumed).unwrap_err(), FileError::Mismatch);

        let mut reader = ManifestOpener::new(&key());
        let mut entries = Vec::new();
        for frame in frames(&fixture[&format!("{name}.manifest")]) {
            entries.extend(reader.open(&frame).expect("manifest frame opens").into_iter().map(|(_, e)| e));
        }
        assert_eq!(reader.finish(), Ok(4));
        assert_eq!(entries, manifest_entries());
        // A file's frames never open as the manifest.
        assert_eq!(ManifestOpener::new(&key()).open(&whole[0]).unwrap_err(), FileError::Refused);
    }
}

fn suite_byte(suite: Suite) -> u8 {
    match suite {
        Suite::Aes256Gcm => 1,
        Suite::XChaCha20Poly1305 => 2,
    }
}

fn seal_fixture() -> String {
    let mut out = String::from(
        "# Written by filelayer/tests/vectors.rs; read there and by web/src/transfer/fileLayer.test.ts\n",
    );
    out += &format!("key={}\n", hex(key().as_bytes()));
    let line = |frames: Vec<Vec<u8>>| frames.iter().map(|f| hex(f)).collect::<Vec<_>>().join(",");
    for (name, suite) in SUITES {
        let mut whole = Sealer::with_suite(&key(), 0, suite);
        let chunk = whole.seal_chunk(&pattern(1, 700)).unwrap();
        out += &format!("{name}.whole={}\n", line(vec![chunk, whole.finish().unwrap().0]));

        out += &format!("{name}.empty={}\n", line(vec![Sealer::with_suite(&key(), 1, suite).finish().unwrap().0]));

        let mut resumed = Sealer::resume(&key(), 5, suite, &resumed_earlier()).unwrap();
        let chunk = resumed.seal_chunk(&pattern(4, 300)).unwrap();
        let (end, summary) = resumed.finish().unwrap();
        out += &format!("{name}.resumed={}\n", line(vec![chunk, end]));
        out += &format!("{name}.resumed.digest={}\n", hex(&summary.digest));

        let mut manifest = ManifestSealer::with_suite(&key(), suite);
        let mut sealed = Vec::new();
        for entry in manifest_entries() {
            sealed.extend(manifest.add(&entry).unwrap());
        }
        sealed.extend(manifest.finish().unwrap());
        out += &format!("{name}.manifest={}\n", line(sealed));
    }
    out
}

#[test]
fn frames_sealed_here_open_the_same_way_as_the_browser_checks_them() {
    let path = fixture("file_rust.txt");
    if !path.exists() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, seal_fixture()).unwrap();
    }
    check(&read("file_rust.txt"));
}

#[test]
fn frames_the_browser_sealed_open_here() {
    check(&read("file_web.txt"));
}
