//! Files to and from disk (C6): a file streams from one folder to another, stays under a hidden
//! partial name until it checks out (also across an interruption and a resume), hostile names
//! stay inside the download folder, and nothing already there is ever written over.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use bloop_net::{CHUNK_LEN, DiskError, FileError, FileKey, FileSink, FileSource, Placer};

/// A temp folder named `bloop-…` (so `npm run clean:temp` finds leftovers), removed on drop,
/// including when a test fails.
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
        let dir = std::env::temp_dir().join(format!("bloop-net-{label}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> =
        fs::read_dir(dir).expect("read dir").map(|e| e.expect("entry").file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names
}

fn is_partial(name: &str) -> bool {
    name.starts_with(".bloop-") && name.ends_with(".part") && name.len() == ".bloop-.part".len() + 16
}

fn path(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| (*n).to_owned()).collect()
}

fn write_source(dir: &TempDir, len: usize, seed: u8) -> (PathBuf, Vec<u8>) {
    let data: Vec<u8> = (0..len).map(|i| (i * 7 + i / 999) as u8 ^ seed).collect();
    let file = dir.path().join(format!("source-{seed}.bin"));
    fs::write(&file, &data).unwrap();
    (file, data)
}

/// Sends every frame left in `source` to `sink`; where the file was saved.
fn pump(source: &mut FileSource, sink: &mut FileSink) -> Result<Option<PathBuf>, DiskError> {
    let mut saved = None;
    while let Some(frame) = source.next_frame()? {
        saved = sink.write(&frame)?;
    }
    Ok(saved)
}

#[test]
fn a_file_streams_from_disk_to_disk() {
    let (src, dst) = (TempDir::new("disk-src"), TempDir::new("disk-dst"));
    let key = FileKey::random().unwrap();
    for (len, seed) in [(3 * CHUNK_LEN + 12_345, 1), (CHUNK_LEN, 2), (0, 3), (1, 4)] {
        let (file, data) = write_source(&src, len, seed);
        let mut placer = Placer::new(dst.path());
        let name = format!("clip {seed}.mp4");
        let placement = placer.place_file(&path(&["Holiday", &name])).unwrap();
        let mut sink = FileSink::create(placement, 1, len as u64, &key).unwrap();
        let mut source = FileSource::open(&file, len as u64, &key, 1).unwrap();
        let saved = pump(&mut source, &mut sink).unwrap().expect("saved");
        assert!(fs::read(&saved).unwrap() == data, "{len} bytes");
        let folder = saved.parent().unwrap();
        assert_eq!(names_in(folder), [name], "only the file is left");
    }
    assert_eq!(names_in(dst.path()), ["Holiday", "Holiday (1)", "Holiday (2)", "Holiday (3)"]);
}

#[test]
fn an_interrupted_file_never_shows_under_its_real_name() {
    let src = TempDir::new("resume-src");
    let key = FileKey::random().unwrap();
    let (file, data) = write_source(&src, 5 * CHUNK_LEN + 100, 9);
    let size = data.len() as u64;
    // Cut off after 0, 1, 3 and all 6 chunks (only the end frame lost), with and without a
    // half-written chunk left at the end of the partial file.
    for (stop, torn) in [(0, false), (1, true), (3, false), (3, true), (6, false)] {
        let dst = TempDir::new("resume-dst");
        let placement = Placer::new(dst.path()).place_file(&path(&["movie.mkv"])).unwrap();
        let mut sink = FileSink::create(placement.clone(), 0, size, &key).unwrap();
        let mut source = FileSource::open(&file, size, &key, 0).unwrap();
        for _ in 0..stop {
            assert_eq!(sink.write(&source.next_frame().unwrap().unwrap()).unwrap(), None);
        }
        let partial = sink.partial_path().to_owned();
        drop((sink, source));
        let names = names_in(dst.path());
        assert!(names.len() == 1 && is_partial(&names[0]), "{stop}: {names:?}");
        if torn {
            let mut bytes = fs::read(&partial).unwrap();
            bytes.extend_from_slice(&[0xAA; 1000]);
            fs::write(&partial, bytes).unwrap();
        }

        let mut sink = FileSink::resume(placement, partial, 0, size, &key).unwrap();
        assert_eq!(sink.next_index(), stop.min(5) as u64, "a short last chunk is sent again");
        let mut source = FileSource::resume(&file, size, &key, 0, sink.next_index()).unwrap();
        let saved = pump(&mut source, &mut sink).unwrap().expect("saved");
        assert_eq!(saved, dst.path().join("movie.mkv"));
        assert!(fs::read(&saved).unwrap() == data, "{stop} {torn}");
        assert_eq!(names_in(dst.path()), ["movie.mkv"]);
    }
}

#[test]
fn a_damaged_file_is_never_saved() {
    let (src, dst) = (TempDir::new("damage-src"), TempDir::new("damage-dst"));
    let key = FileKey::random().unwrap();
    let (file, data) = write_source(&src, 3 * CHUNK_LEN + 5, 2);
    let size = data.len() as u64;
    let placement = Placer::new(dst.path()).place_file(&path(&["tax return.pdf"])).unwrap();

    // A frame changed on the way: it and everything after it is refused.
    let mut sink = FileSink::create(placement.clone(), 0, size, &key).unwrap();
    let mut source = FileSource::open(&file, size, &key, 0).unwrap();
    sink.write(&source.next_frame().unwrap().unwrap()).unwrap();
    let mut bad = source.next_frame().unwrap().unwrap();
    bad[100] ^= 1;
    assert!(matches!(sink.write(&bad), Err(DiskError::File(FileError::Refused))));
    while let Some(frame) = source.next_frame().unwrap() {
        assert!(matches!(sink.write(&frame), Err(DiskError::File(_))));
    }
    assert!(!dst.path().join("tax return.pdf").exists());
    sink.discard().unwrap();
    assert!(names_in(dst.path()).is_empty(), "discard leaves nothing");

    // A kept chunk changed on disk before resuming: the end check fails and nothing is saved.
    let mut sink = FileSink::create(placement.clone(), 0, size, &key).unwrap();
    let mut source = FileSource::open(&file, size, &key, 0).unwrap();
    for _ in 0..2 {
        sink.write(&source.next_frame().unwrap().unwrap()).unwrap();
    }
    let partial = sink.partial_path().to_owned();
    drop(sink);
    let mut bytes = fs::read(&partial).unwrap();
    bytes[CHUNK_LEN + 7] ^= 1;
    fs::write(&partial, bytes).unwrap();
    let mut sink = FileSink::resume(placement, partial, 0, size, &key).unwrap();
    let mut source = FileSource::resume(&file, size, &key, 0, sink.next_index()).unwrap();
    assert!(matches!(pump(&mut source, &mut sink), Err(DiskError::File(FileError::Mismatch))));
    assert!(!dst.path().join("tax return.pdf").exists());
    sink.discard().unwrap();
    assert!(names_in(dst.path()).is_empty());
}

#[test]
fn nothing_already_there_is_written_over() {
    let (src, dst) = (TempDir::new("keep-src"), TempDir::new("keep-dst"));
    let key = FileKey::random().unwrap();
    fs::write(dst.path().join("report.pdf"), b"original").unwrap();
    fs::create_dir(dst.path().join("Photos")).unwrap();
    fs::write(dst.path().join("Photos").join("a.jpg"), b"old photo").unwrap();
    let (file, data) = write_source(&src, 2000, 5);

    // One transfer: the same name twice, a top-level folder that exists, and an empty folder.
    let mut placer = Placer::new(dst.path());
    let entries = [path(&["report.pdf"]), path(&["report.pdf"]), path(&["Photos", "a.jpg"]), path(&["Photos", "b.jpg"])];
    let mut saved = Vec::new();
    for (number, entry) in entries.iter().enumerate() {
        let placement = placer.place_file(entry).unwrap();
        let mut sink = FileSink::create(placement, number as u64, 2000, &key).unwrap();
        let mut source = FileSource::open(&file, 2000, &key, number as u64).unwrap();
        saved.push(pump(&mut source, &mut sink).unwrap().unwrap());
    }
    let empty = placer.make_folder(&path(&["Photos", "Empty"])).unwrap();
    let rel: Vec<_> = saved.iter().map(|p| p.strip_prefix(dst.path()).unwrap().to_owned()).collect();
    let expected: Vec<PathBuf> = vec![
        "report (1).pdf".into(),
        "report (2).pdf".into(),
        Path::new("Photos (1)").join("a.jpg"),
        Path::new("Photos (1)").join("b.jpg"),
    ];
    assert_eq!(rel, expected);
    assert_eq!(empty, dst.path().join("Photos (1)").join("Empty"));
    assert_eq!(fs::read(dst.path().join("report.pdf")).unwrap(), b"original");
    assert_eq!(fs::read(dst.path().join("Photos").join("a.jpg")).unwrap(), b"old photo");
    assert_eq!(names_in(&dst.path().join("Photos")), ["a.jpg"]);
    assert!(saved.iter().all(|p| fs::read(p).unwrap() == data));
}

#[test]
fn hostile_names_stay_inside_the_download_folder() {
    let (src, outer) = (TempDir::new("names-src"), TempDir::new("names-outer"));
    let root = outer.path().join("downloads");
    fs::create_dir(&root).unwrap();
    let key = FileKey::random().unwrap();
    let (file, _) = write_source(&src, 10, 6);
    // Raw paths, as if a manifest's own checks were bypassed.
    let cases: [(&[&str], &[&str]); 12] = [
        (&[".."], &["_"]),
        // The file `_` above takes the name, so this transfer's folder `_` is `_ (1)`.
        (&["..", "..", "etc", "passwd"], &["_ (1)", "_", "etc", "passwd"]),
        (&["/etc/passwd"], &["_etc_passwd"]),
        (&["C:\\Windows\\win.ini"], &["C__Windows_win.ini"]),
        (&["\\\\server\\share\\x"], &["__server_share_x"]),
        (&["CON"], &["_CON"]),
        (&["nul.txt"], &["_nul.txt"]),
        (&["a:b"], &["a_b"]),
        (&["invoice\u{202E}fdp.exe"], &["invoicefdp.exe"]),
        (&["dir. ", "x. "], &["dir", "x"]),
        (&["", "x"], &["_ (1)", "x"]),
        (&["what?.txt"], &["what_.txt"]),
    ];
    let mut placer = Placer::new(&root);
    for (number, (hostile, expected)) in cases.iter().enumerate() {
        let placement = placer.place_file(&path(hostile)).unwrap();
        let mut sink = FileSink::create(placement, number as u64, 10, &key).unwrap();
        let mut source = FileSource::open(&file, 10, &key, number as u64).unwrap();
        let saved = pump(&mut source, &mut sink).unwrap().unwrap();
        let want: PathBuf = expected.iter().collect();
        assert_eq!(saved.strip_prefix(&root).unwrap(), want, "{hostile:?}");
        assert!(fs::canonicalize(&saved).unwrap().starts_with(fs::canonicalize(&root).unwrap()));
    }
    assert_eq!(names_in(outer.path()), ["downloads"], "nothing outside the download folder");
    assert!(matches!(placer.place_file(&[]), Err(DiskError::BadPath)));
    assert!(matches!(placer.make_folder(&[]), Err(DiskError::BadPath)));
}

#[test]
fn a_sender_lying_about_the_size_is_refused() {
    let (src, dst) = (TempDir::new("size-src"), TempDir::new("size-dst"));
    let key = FileKey::random().unwrap();
    let (big, _) = write_source(&src, 2 * CHUNK_LEN, 7);
    let placement = Placer::new(dst.path()).place_file(&path(&["small.txt"])).unwrap();

    // Listed as 10 bytes, sent as 2 MiB: refused at the first chunk, before it is written.
    let mut sink = FileSink::create(placement.clone(), 0, 10, &key).unwrap();
    let mut source = FileSource::open(&big, 2 * CHUNK_LEN as u64, &key, 0).unwrap();
    assert!(matches!(sink.write(&source.next_frame().unwrap().unwrap()), Err(DiskError::WrongSize)));
    assert!(matches!(sink.write(&source.next_frame().unwrap().unwrap()), Err(DiskError::Stopped)));
    assert_eq!(fs::metadata(sink.partial_path()).unwrap().len(), 0);
    sink.discard().unwrap();

    // Listed as 3 MiB, sent as 2 MiB: refused at the end.
    let mut sink = FileSink::create(placement, 0, 3 * CHUNK_LEN as u64, &key).unwrap();
    let mut source = FileSource::open(&big, 2 * CHUNK_LEN as u64, &key, 0).unwrap();
    assert!(matches!(pump(&mut source, &mut sink), Err(DiskError::WrongSize)));
    sink.discard().unwrap();
    assert!(names_in(dst.path()).is_empty());
}

#[test]
fn a_file_that_changed_is_not_sent() {
    let src = TempDir::new("changed-src");
    let key = FileKey::random().unwrap();
    let (file, _) = write_source(&src, 2 * CHUNK_LEN + 3, 8);
    let size = 2 * CHUNK_LEN as u64 + 3;
    assert!(matches!(FileSource::open(&file, size + 1, &key, 0), Err(DiskError::Changed)));
    assert!(matches!(FileSource::resume(&file, size, &key, 0, 3), Err(DiskError::BadResume)));
    assert!(matches!(FileSource::resume(&file, size, &key, 0, u64::MAX), Err(DiskError::BadResume)));

    // Cut short while being sent.
    let mut source = FileSource::open(&file, size, &key, 0).unwrap();
    source.next_frame().unwrap().unwrap();
    fs::OpenOptions::new().write(true).open(&file).unwrap().set_len(CHUNK_LEN as u64 + 10).unwrap();
    assert!(matches!(source.next_frame(), Err(DiskError::Changed)));
}
