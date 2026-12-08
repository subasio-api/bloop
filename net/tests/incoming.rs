//! Receiving parts without a network (C6): parts arrive in any order and make the file; a part
//! is taken once, nothing is taken after an error, and a file that changed after listing never
//! shows.

mod common;

use std::fs;

use bloop_net::{CHUNK_LEN, DiskError, FileError, FileKey, IncomingFiles, Outgoing, OutgoingFiles, PART_CHUNKS};
use common::wire::{Rec, part_starts, records, two_files};
use common::{TempDir, tree};

/// Delivers `recs` (one lane's worth) to `incoming` the way `receive_files` does.
fn deliver(incoming: &mut IncomingFiles, recs: &[Rec]) -> Result<(), DiskError> {
    let mut current = None;
    for rec in recs {
        match rec {
            Rec::Frame(frame) if !incoming.has_manifest() => incoming.open_manifest(frame)?,
            Rec::Part(part) => current = Some((*part, incoming.start(*part)?)),
            Rec::Frame(frame) => {
                let (part, sink) = current.as_mut().expect("a part started");
                if let Some(handle) = sink.write(frame)? {
                    let part = *part;
                    current = None;
                    if incoming.part_done(part)? {
                        handle.sync_all()?;
                        drop(handle);
                        incoming.place(part.file)?;
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
fn a_file_that_changes_after_listing_stops_both_sides() {
    let (src, dst) = (TempDir::new("chg-src"), TempDir::new("chg-dst"));
    let key = FileKey::random().unwrap();
    fs::write(src.path().join("a"), vec![1u8; CHUNK_LEN + 10]).unwrap();
    let mut files = OutgoingFiles::new(&key, vec![Outgoing::file(src.path().join("a"), &["a"])]).unwrap();
    let mut incoming = IncomingFiles::new(dst.path(), &key);
    for frame in files.take_manifest() {
        incoming.open_manifest(&frame).unwrap();
    }
    let next = files.next_part().unwrap();
    let mut source = next.open(&key).unwrap();
    let mut sink = incoming.start(next.part).unwrap();
    assert!(sink.write(&source.next_frame().unwrap().unwrap()).unwrap().is_none()); // the first chunk
    fs::write(src.path().join("a"), vec![1u8; CHUNK_LEN]).unwrap();
    assert!(matches!(source.next_frame(), Err(DiskError::Changed)));
    // The stream ends there; the receiver deletes what it had.
    drop(sink);
    assert!(matches!(incoming.finish(), Err(DiskError::File(FileError::Truncated))));
    assert!(tree(dst.path()).is_empty(), "{:?}", tree(dst.path()));
}

#[test]
fn parts_after_the_last_file_or_after_an_error_are_refused() {
    let (src, dst) = (TempDir::new("after-src"), TempDir::new("after-dst"));
    let key = FileKey::random().unwrap();
    let (recs, first, _) = two_files(src.path(), &key);
    let mut incoming = IncomingFiles::new(dst.path(), &key);
    deliver(&mut incoming, &recs).unwrap();
    assert!(incoming.is_complete());
    let Rec::Part(first) = recs[first] else { panic!("a part") };
    assert!(matches!(incoming.start(first), Err(DiskError::BadPart)), "a saved file's part again");
    assert!(matches!(incoming.start(first), Err(DiskError::Stopped)), "nothing after an error");
    assert!(matches!(incoming.finish(), Err(DiskError::Stopped)));
    assert_eq!(tree(dst.path()), ["first.txt", "second.bin"], "files saved before stay");
}

#[test]
fn parts_can_arrive_in_any_order_and_a_part_sink_refuses_frames_past_its_end() {
    let (src, dst) = (TempDir::new("order-src"), TempDir::new("order-dst"));
    let key = FileKey::random().unwrap();
    let len = 3 * PART_CHUNKS as usize * CHUNK_LEN - 9;
    let data: Vec<u8> = (0..len).map(|i| (i % 251) as u8).collect();
    fs::write(src.path().join("big"), &data).unwrap();
    let recs = records(&key, vec![Outgoing::file(src.path().join("big"), &["big.bin"])]);
    let starts = part_starts(&recs);
    assert_eq!(starts.len(), 3, "three parts");
    let part = |n: usize| recs[starts[n]..starts.get(n + 1).copied().unwrap_or(recs.len())].to_vec();

    let mut incoming = IncomingFiles::new(dst.path(), &key);
    deliver(&mut incoming, &recs[..starts[0]]).unwrap();
    assert!(incoming.has_manifest());
    // Parts 2 and 0 first, with part 1 still to come: nothing shows yet.
    deliver(&mut incoming, &part(2)).unwrap();
    deliver(&mut incoming, &part(0)).unwrap();
    assert!(!incoming.is_complete());
    assert!(tree(dst.path()).iter().all(|n| n.ends_with(".part")), "{:?}", tree(dst.path()));
    // A part's end frame twice: the second is past its end.
    let Rec::Part(p1) = recs[starts[1]] else { panic!("a part") };
    let mut sink = incoming.start(p1).unwrap();
    let frames: Vec<_> = part(1)[1..].iter().map(|r| if let Rec::Frame(f) = r { f.clone() } else { panic!() }).collect();
    for frame in &frames[..frames.len() - 1] {
        assert!(sink.write(frame).unwrap().is_none());
    }
    let handle = sink.write(frames.last().unwrap()).unwrap().expect("the part checked out");
    assert!(matches!(sink.write(frames.last().unwrap()), Err(DiskError::File(FileError::AfterEnd))));
    assert!(incoming.part_done(p1).unwrap(), "the last part to finish");
    handle.sync_all().unwrap();
    drop(handle);
    assert_eq!(incoming.place(0).unwrap(), dst.path().join("big.bin"));
    assert!(fs::read(dst.path().join("big.bin")).unwrap() == data, "the parts put together");
    assert!(incoming.is_complete());
    assert!(matches!(incoming.part_done(p1), Err(DiskError::BadPart)), "a part finishes once");
    assert_eq!(tree(dst.path()), ["big.bin"]);
}
