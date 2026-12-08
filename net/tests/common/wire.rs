//! A transfer's lanes taken apart, for tests that feed a receiver by hand.

use std::fs;
use std::path::Path;

use bloop_net::{CHUNK_LEN, FILE_KEY_LEN, FileKey, Outgoing, OutgoingFiles, Part};

/// One thing on a lane after its head: a part header or a frame.
#[derive(Clone)]
pub enum Rec {
    Part(Part),
    Frame(Vec<u8>),
}

/// A lane's head as `send_files` writes it.
pub fn head(version: u8, key: &FileKey, lane: u8, lanes: u8) -> Vec<u8> {
    let mut head = vec![version];
    head.extend_from_slice(key.as_bytes());
    head.extend_from_slice(&[lane, lanes]);
    assert_eq!(head.len(), 1 + FILE_KEY_LEN + 2);
    head
}

/// Everything one lane would carry for `items`: the manifest, then every part in order.
pub fn records(key: &FileKey, items: Vec<Outgoing>) -> Vec<Rec> {
    let mut files = OutgoingFiles::new(key, items).unwrap();
    let mut recs: Vec<Rec> = files.take_manifest().into_iter().map(Rec::Frame).collect();
    while let Some(next) = files.next_part() {
        recs.push(Rec::Part(next.part));
        let mut source = next.open(key).unwrap();
        recs.extend(std::iter::from_fn(|| source.next_frame().unwrap()).map(Rec::Frame));
    }
    recs
}

/// Where each part header is in `recs`.
pub fn part_starts(recs: &[Rec]) -> Vec<usize> {
    recs.iter().enumerate().filter(|(_, rec)| matches!(rec, Rec::Part(_))).map(|(i, _)| i).collect()
}

/// A short file `first.txt`, then 3 MiB+ in `second.bin` (one part each): the manifest's
/// frames, `first.txt`'s part header and 2 frames, then `second.bin`'s header, 4 chunks and
/// its end. Also where the two part headers are.
pub fn two_files(src: &Path, key: &FileKey) -> (Vec<Rec>, usize, usize) {
    fs::write(src.join("first"), b"saved before the trouble").unwrap();
    fs::write(src.join("second"), vec![7u8; 3 * CHUNK_LEN + 5]).unwrap();
    let items = vec![Outgoing::file(src.join("first"), &["first.txt"]), Outgoing::file(src.join("second"), &["second.bin"])];
    let recs = records(key, items);
    let starts = part_starts(&recs);
    assert_eq!(starts.len(), 2);
    assert_eq!((starts[1] - starts[0], recs.len() - starts[1]), (3, 6));
    (recs, starts[0], starts[1])
}
