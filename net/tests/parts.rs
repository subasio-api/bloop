//! Files cut into parts (C6, item 36a): each part is sealed and checked on its own, opens only
//! as itself, resumes from any of its chunks on disk, and the parts put together are the file.

mod common;

use std::fs::{self, File};
use std::io::{Seek, SeekFrom, Write};
use std::path::Path;

use bloop_net::{
    CHUNK_LEN, DiskError, FileError, FileKey, FileSource, Opener, PART_CHUNKS, Part, PartSink, Sealer, Span, Suite,
    part_count,
};
use common::TempDir;

/// Two parts: a full one, then 3 full chunks and 100 bytes.
const LEN: usize = (PART_CHUNKS as usize + 3) * CHUNK_LEN + 100;

fn data() -> Vec<u8> {
    (0..LEN).map(|i| (i * 13 + i / 4093) as u8).collect()
}

fn span(index: u64) -> Span {
    Part { file: 2, index }.span(LEN as u64).unwrap()
}

/// Every frame of part `index` of `source`, from chunk `from`.
fn frames(source: &Path, key: &FileKey, index: u64, from: u64) -> Vec<Vec<u8>> {
    let mut source = FileSource::part(source, LEN as u64, key, 2, span(index), from).unwrap();
    std::iter::from_fn(|| source.next_frame().unwrap()).collect()
}

/// Writes `frames` into `sink`; true once the part checked out.
fn write_all(sink: &mut PartSink, frames: &[Vec<u8>]) -> Result<bool, DiskError> {
    let mut done = false;
    for frame in frames {
        done = sink.write(frame)?.is_some();
    }
    Ok(done)
}

fn open_rw(path: &Path) -> File {
    File::options().read(true).write(true).open(path).unwrap()
}

#[test]
fn a_part_resumes_from_every_chunk_on_disk() {
    let (src, dst) = (TempDir::new("parts-src"), TempDir::new("parts-dst"));
    let key = FileKey::random().unwrap();
    let data = data();
    let source = src.path().join("source");
    fs::write(&source, &data).unwrap();
    assert_eq!(part_count(LEN as u64), 2);
    let part1 = frames(&source, &key, 1, span(1).first);
    assert_eq!(part1.len(), 4 + 1, "4 chunks and the end");

    // Cut off after `got` frames of part 1 (4 means only its end frame was lost).
    for got in 0..=4 {
        let partial = dst.path().join(format!("partial {got}"));
        // Part 1 first, then part 0, each through its own handle.
        let mut sink = PartSink::new(File::create(&partial).unwrap(), &key, 2, span(1)).unwrap();
        assert!(!write_all(&mut sink, &part1[..got]).unwrap());
        drop(sink);
        let mut sink = PartSink::new(open_rw(&partial), &key, 2, span(0)).unwrap();
        assert!(write_all(&mut sink, &frames(&source, &key, 0, 0)).unwrap(), "part 0 checks out");

        // The receiver kept the full chunks it got; both sides start again from there.
        let kept = (got as u64).min(3);
        let mut sink = PartSink::resume(open_rw(&partial), &key, 2, span(1), kept).unwrap();
        assert_eq!(sink.next_index(), span(1).first + kept);
        let rest = frames(&source, &key, 1, sink.next_index());
        assert!(write_all(&mut sink, &rest).unwrap(), "after {got}: part 1 checks out");
        drop(sink);
        assert!(fs::read(&partial).unwrap() == data, "after {got}: the parts make the file");
    }
}

#[test]
fn a_kept_chunk_of_a_part_that_changed_on_disk_fails_it() {
    let (src, dst) = (TempDir::new("partchg-src"), TempDir::new("partchg-dst"));
    let key = FileKey::random().unwrap();
    let source = src.path().join("source");
    fs::write(&source, data()).unwrap();
    let partial = dst.path().join("partial");
    let mut sink = PartSink::new(File::create(&partial).unwrap(), &key, 2, span(1)).unwrap();
    write_all(&mut sink, &frames(&source, &key, 1, span(1).first)[..2]).unwrap();
    drop(sink);
    // One byte of part 1's second chunk changes before resuming.
    let mut file = open_rw(&partial);
    file.seek(SeekFrom::Start(span(1).start + CHUNK_LEN as u64 + 7)).unwrap();
    file.write_all(b"!").unwrap();
    drop(file);
    let mut sink = PartSink::resume(open_rw(&partial), &key, 2, span(1), 2).unwrap();
    let rest = frames(&source, &key, 1, span(1).first + 2);
    write_all(&mut sink, &rest[..rest.len() - 1]).unwrap();
    assert!(matches!(sink.write(rest.last().unwrap()), Err(DiskError::File(FileError::Mismatch))));
}

#[test]
fn resuming_outside_a_part_is_refused() {
    let (src, dst) = (TempDir::new("partout-src"), TempDir::new("partout-dst"));
    let key = FileKey::random().unwrap();
    let source = src.path().join("source");
    fs::write(&source, data()).unwrap();
    // Before the part's first chunk, or past its end.
    for from in [span(1).first - 1, span(1).first + 5] {
        let result = FileSource::part(&source, LEN as u64, &key, 2, span(1), from);
        assert!(matches!(result, Err(DiskError::BadResume)), "from {from}");
    }
    let partial = dst.path().join("partial");
    File::create(&partial).unwrap();
    let result = PartSink::resume(open_rw(&partial), &key, 2, span(0), PART_CHUNKS + 1);
    assert!(matches!(result, Err(DiskError::BadResume)));
}

#[test]
fn a_part_opens_only_as_itself() {
    let key = FileKey::random().unwrap();
    let data = data();
    let suite = Suite::for_this_cpu();
    let seal = |file: u64, first: u64, chunks: &[u8]| {
        let mut sealer = Sealer::part(&key, file, suite, first, &[]).unwrap();
        let mut frames: Vec<_> = chunks.chunks(CHUNK_LEN).map(|c| sealer.seal_chunk(c).unwrap()).collect();
        frames.push(sealer.finish().unwrap().0);
        frames
    };
    let (s0, s1) = (span(0), span(1));
    let part1 = seal(2, s1.first, &data[s1.start as usize..]);

    // It opens where it belongs, chunk by chunk, with its own end.
    let mut opener = Opener::part(&key, 2, s1.first, &[]).unwrap();
    for frame in &part1 {
        opener.open(frame).unwrap();
    }
    let summary = opener.finish().unwrap();
    assert_eq!((summary.chunks, summary.len), (s1.first + 4, LEN as u64));

    // Not as the start of the file, another part, another file, or shifted by a chunk.
    for (file, first) in [(2, 0), (2, s0.first + 1), (3, s1.first), (2, s1.first + 1)] {
        let mut opener = Opener::part(&key, file, first, &[]).unwrap();
        assert_eq!(opener.open(&part1[0]).unwrap_err(), FileError::Refused, "file {file} from {first}");
    }
    // A part's end frame doesn't end the whole file, even after every chunk before it.
    let mut whole = Opener::new(&key, 2);
    for frame in seal(2, 0, &data[..s0.end as usize]).iter().take(PART_CHUNKS as usize) {
        whole.open(frame).unwrap();
    }
    for frame in &part1[..4] {
        whole.open(frame).unwrap();
    }
    assert_eq!(whole.open(part1.last().unwrap()).unwrap_err(), FileError::Mismatch);

    // A file of one part is sealed exactly as a whole file.
    let small = &data[..3 * CHUNK_LEN + 1];
    let mut opener = Opener::new(&key, 7);
    for frame in seal(7, 0, small) {
        opener.open(&frame).unwrap();
    }
    assert_eq!(opener.finish().unwrap().len, small.len() as u64);
}
