//! What was asked, done and written, for whoever looks: one book for this
//! computer, shared by the person's own devices. A device says how far it read and
//! is told the rest, so nothing is missed while its screen was off.
//!
//! It is kept for seven days in one file that only the person can read, beside the
//! record. It decides nothing: the record is what the rules wrote down.
use crate::now_ms;
use protocol::reach::{Block, Event, What};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tokio::sync::watch;

/// Of what one block wrote, and of all together, in bytes.
const ONE: usize = 256 * 1024;
const ALL: usize = 4 * 1024 * 1024;
const BLOCKS: usize = 400;
/// The most text of one entry. JSON may need six letters for one.
const PIECE: usize = 8 * 1024;
/// The most of one answer, as JSON. Below what a frame may have.
const ANSWER: usize = 96 * 1024;
const SAVE_AGAIN: Duration = Duration::from_secs(5);
const KEPT: u64 = 7 * 24 * 60 * 60 * 1000;

pub(super) const RUNNING: &str = "running";
pub(super) const WAITING: &str = "waiting";

#[derive(Serialize, Deserialize)]
struct Piece {
    seq: u64,
    at: u64,
    text: String,
    /// Somebody was told of it, so it does not grow any more.
    #[serde(skip)]
    told: bool,
}
#[derive(Serialize, Deserialize)]
struct Entry {
    seq: u64,
    block: Block,
    /// Bytes ever written.
    end: u64,
    out: VecDeque<Piece>,
    /// The start of a letter whose rest did not come yet.
    #[serde(skip)]
    rest: Vec<u8>,
}
impl Entry {
    fn size(&self) -> usize {
        self.out.iter().map(|p| p.text.len()).sum()
    }
    fn live(&self) -> bool {
        [RUNNING, WAITING].contains(&self.block.state.as_str())
    }
}
struct Book {
    name: String,
    seq: u64,
    order: u64,
    all: VecDeque<Entry>,
    changed: bool,
    saved_at: Option<Instant>,
    /// The last number anybody was told.
    told: u64,
    /// Another one may own the file now.
    closed: bool,
}
impl Book {
    fn next(&mut self) -> u64 {
        self.changed = true;
        self.seq += 1;
        self.seq
    }
    /// The oldest goes first, and nothing that still runs.
    fn trim(&mut self) {
        while self.all.len() > BLOCKS
            && let Some(at) = self.all.iter().position(|e| !e.live())
        {
            self.all.remove(at);
        }
        let mut size: usize = self.all.iter().map(Entry::size).sum();
        while size > ALL
            && let Some(at) = (self.all.iter()).position(|e| !e.live() && !e.out.is_empty())
        {
            let seq = self.next();
            let e = &mut self.all[at];
            size -= e.size();
            e.out.clear();
            (e.block.cut, e.seq) = (true, seq);
        }
    }
}
pub(super) struct Timeline {
    file: PathBuf,
    book: Mutex<Book>,
    pub news: watch::Sender<()>,
}
#[derive(Serialize, Deserialize)]
struct Saved {
    seq: u64,
    order: u64,
    all: VecDeque<Entry>,
}

impl Timeline {
    /// With what the file has, if it can be read. What ran then does not any more.
    pub fn load(file: PathBuf) -> Timeline {
        let saved = (fs::read(&file).ok()).and_then(|b| serde_json::from_slice::<Saved>(&b).ok());
        let mut saved = saved.unwrap_or(Saved {
            seq: 0,
            order: 0,
            all: VecDeque::new(),
        });
        let oldest = now_ms().saturating_sub(KEPT);
        saved.all.retain(|e| e.block.began >= oldest);
        for e in &mut saved.all {
            match e.block.state.as_str() {
                RUNNING => e.block.state = "stopped".into(),
                WAITING => e.block.state = "no".into(),
                _ => {}
            }
        }
        Timeline {
            file,
            book: Mutex::new(Book {
                name: format!("{:016x}", rand::random::<u64>()),
                seq: saved.seq,
                order: saved.order,
                all: saved.all,
                changed: false,
                saved_at: None,
                told: 0,
                closed: false,
            }),
            news: watch::channel(()).0,
        }
    }
    fn book(&self) -> MutexGuard<'_, Book> {
        self.book.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Adds a block, and gives it its name, its place and its time.
    pub fn add(&self, mut block: Block) -> String {
        let id = format!("{:016x}", rand::random::<u64>());
        let mut book = self.book();
        let seq = book.next();
        book.order += 1;
        block.id = id.clone();
        block.order = book.order;
        block.began = now_ms();
        book.all.push_back(Entry {
            seq,
            block,
            end: 0,
            out: VecDeque::new(),
            rest: vec![],
        });
        book.trim();
        drop(book);
        self.news.send_replace(());
        id
    }
    /// Changes a block, if it is still there.
    pub fn change(&self, id: &str, f: impl FnOnce(&mut Block)) {
        let mut book = self.book();
        let seq = book.next();
        if let Some(e) = book.all.iter_mut().find(|e| e.block.id == id) {
            f(&mut e.block);
            e.seq = seq;
        }
        drop(book);
        self.news.send_replace(());
    }
    pub fn end(&self, id: &str, state: &str, code: Option<i32>) {
        self.wrote(id, &[], true);
        self.change(id, |b| {
            b.state = state.into();
            b.code = code;
            b.until = Some(now_ms());
        });
    }
    /// It never came to be, although somebody may have been told of it already.
    pub fn remove(&self, id: &str) {
        let mut book = self.book();
        let gone = |e: &Entry| e.block.id == id;
        let told = book.told;
        if let Some(at) = book.all.iter().position(gone) {
            let seen = book.all[at].seq <= told;
            book.all.remove(at);
            if seen {
                // Whoever has it begins again without it.
                book.name = format!("{:016x}", rand::random::<u64>());
            }
        }
        drop(book);
        self.news.send_replace(());
    }
    pub fn get(&self, id: &str) -> Option<Block> {
        let book = self.book();
        (book.all.iter().find(|e| e.block.id == id)).map(|e| e.block.clone())
    }
    /// A block wrote this. `last`: there is no more, also not the rest of a letter.
    pub fn wrote(&self, id: &str, bytes: &[u8], last: bool) {
        let mut book = self.book();
        let first = book.seq;
        let Some(e) = book.all.iter_mut().rev().find(|e| e.block.id == id) else {
            return;
        };
        let mut all = std::mem::take(&mut e.rest);
        all.extend(bytes);
        if let Err(bad) = std::str::from_utf8(&all)
            && bad.error_len().is_none()
            && !last
        {
            e.rest = all.split_off(bad.valid_up_to());
        }
        if all.is_empty() {
            return;
        }
        let text = String::from_utf8_lossy(&all);
        let (mut left, mut seq) = (&*text, first);
        while !left.is_empty() {
            let room = match e.out.back() {
                Some(p) if !p.told => PIECE.saturating_sub(p.text.len()),
                _ => 0,
            };
            // A letter needs at most four.
            if room < 4 {
                seq += 1;
                e.out.push_back(Piece {
                    seq,
                    at: e.end,
                    text: String::new(),
                    told: false,
                });
                continue;
            }
            let (now, later) = left.split_at(left.floor_char_boundary(room));
            let piece = e.out.back_mut().expect("made just now");
            piece.text.push_str(now);
            e.end += now.len() as u64;
            left = later;
        }
        let mut size = e.size();
        while size > ONE
            && let Some(gone) = e.out.pop_front()
        {
            size -= gone.text.len();
            if !e.block.cut {
                seq += 1;
                (e.block.cut, e.seq) = (true, seq);
            }
        }
        book.seq = seq;
        book.changed = true;
        book.trim();
        drop(book);
        self.news.send_replace(());
    }
    pub fn wrote_in_all(&self, id: &str) -> u64 {
        let book = self.book();
        (book.all.iter().find(|e| e.block.id == id)).map_or(0, |e| e.end)
    }
    /// Whether a line runs now.
    pub fn runs(&self) -> bool {
        let runs = |e: &Entry| e.block.kind == "run" && e.block.state == RUNNING;
        self.book().all.iter().any(runs)
    }
    /// The programs that run for a task.
    pub fn running_of(&self, task: &str) -> Vec<String> {
        let book = self.book();
        let of = |b: &Block| b.of.as_deref() == Some(task) && b.state == RUNNING && b.kind == "run";
        (book.all.iter().filter(|e| of(&e.block)))
            .map(|e| e.block.id.clone())
            .collect()
    }
    /// The last `most` bytes a block wrote, and whether there was more.
    pub fn tail(&self, id: &str, most: usize) -> (String, bool) {
        let book = self.book();
        let Some(e) = book.all.iter().find(|e| e.block.id == id) else {
            return Default::default();
        };
        let all: String = e.out.iter().map(|p| p.text.as_str()).collect();
        let from = all.ceil_char_boundary(all.len().saturating_sub(most));
        (all[from..].into(), from > 0 || e.block.cut)
    }
    /// What there is after `after` in the book of that name, in order: the book,
    /// the entries, how far they go, and whether there are more.
    pub fn after(&self, name: &str, after: u64) -> (String, Vec<Event>, u64, bool) {
        let mut book = self.book();
        let after = if name == book.name { after } else { 0 };
        let mut wanted: Vec<(u64, usize, Option<usize>)> = vec![];
        for (at, e) in book.all.iter().enumerate() {
            wanted.extend((e.seq > after).then_some((e.seq, at, None)));
            // The new ones are at the end.
            let new = e.out.iter().enumerate().rev();
            let new = new.take_while(|(_, p)| p.seq > after);
            wanted.extend(new.map(|(i, p)| (p.seq, at, Some(i))));
        }
        wanted.sort_unstable();
        let (mut events, mut size, mut to) = (vec![], 0, after);
        for (seq, at, piece) in &wanted {
            let e = &mut book.all[*at];
            let what = match piece {
                None => What::Block {
                    block: e.block.clone(),
                },
                Some(i) => What::Out {
                    id: e.block.id.clone(),
                    at: e.out[*i].at,
                    text: e.out[*i].text.clone(),
                },
            };
            let event = Event { seq: *seq, what };
            size += serde_json::to_vec(&event).map_or(0, |v| v.len());
            if size > ANSWER && !events.is_empty() {
                return (book.name.clone(), events, to, true);
            }
            if let Some(i) = piece {
                e.out[*i].told = true;
            }
            events.push(event);
            to = *seq;
            book.told = book.told.max(to);
        }
        (book.name.clone(), events, to, false)
    }
    /// Forgets all but what still runs or waits. Whoever reads begins again.
    pub fn clear(&self) {
        let mut book = self.book();
        book.all.retain(Entry::live);
        book.name = format!("{:016x}", rand::random::<u64>());
        book.changed = true;
        drop(book);
        self.news.send_replace(());
        self.save();
    }
    /// [`Timeline::save`], but not all the time while something writes.
    pub fn save_sometimes(&self) {
        let due = (self.book().saved_at).is_none_or(|at| at.elapsed() > SAVE_AGAIN);
        if due {
            self.save();
        }
    }
    /// Writes it down if there is something new.
    pub fn save(&self) {
        let mut book = self.book();
        if !book.changed || book.closed {
            return;
        }
        book.changed = false;
        book.saved_at = Some(Instant::now());
        let oldest = now_ms().saturating_sub(KEPT);
        book.all.retain(|e| e.live() || e.block.began >= oldest);
        let all = std::mem::take(&mut book.all);
        let saved = Saved {
            seq: book.seq,
            order: book.order,
            all,
        };
        let bytes = serde_json::to_vec(&saved);
        book.all = saved.all;
        // Held until it is written, so that an old state never comes last.
        if let Ok(bytes) = bytes
            && let Err(e) = keep_private(&self.file, &bytes)
        {
            eprintln!("What Reach did was not saved: {e}");
        }
    }
    /// The last save: what still ends after this is told to nobody.
    pub fn close(&self) {
        self.save();
        self.book().closed = true;
    }
}

/// Replaces a file in one step, readable for the person alone.
pub(super) fn keep_private(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let new = file.with_extension("new");
    let _ = fs::remove_file(&new);
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    let mut to = opts.open(&new)?;
    to.write_all(bytes)?;
    to.sync_data()?;
    drop(to);
    fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> Block {
        Block {
            kind: "run".into(),
            state: RUNNING.into(),
            text: text.into(),
            ..Default::default()
        }
    }
    fn there() -> (tempfile::TempDir, Timeline) {
        let dir = tempfile::tempdir().unwrap();
        let line = Timeline::load(dir.path().join("t.json"));
        (dir, line)
    }
    /// What somebody who reads in steps has in the end.
    #[derive(Default)]
    struct Reader {
        book: String,
        after: u64,
        blocks: Vec<Block>,
        out: String,
    }
    impl Reader {
        fn read(&mut self, line: &Timeline) {
            loop {
                let (book, events, to, more) = line.after(&self.book, self.after);
                if book != self.book {
                    *self = Reader::default();
                    self.book = book;
                }
                for e in events {
                    assert!(e.seq > self.after);
                    self.after = e.seq;
                    match e.what {
                        What::Block { block } => {
                            self.blocks.retain(|b| b.id != block.id);
                            self.blocks.push(block);
                        }
                        What::Out { at, text, .. } => {
                            assert_eq!(at, self.out.len() as u64);
                            self.out.push_str(&text);
                        }
                    }
                }
                assert_eq!(to, self.after);
                if !more {
                    return;
                }
            }
        }
    }

    #[test]
    fn whoever_reads_in_steps_misses_and_repeats_nothing() {
        let (_dir, line) = there();
        let id = line.add(run("ls"));
        let mut a = Reader::default();
        let mut wrote = String::new();
        for i in 0..300 {
            let text = format!("{i} é😀 {}\n", "x".repeat(i));
            // Torn in the middle of letters.
            for piece in text.as_bytes().chunks(3) {
                line.wrote(&id, piece, false);
            }
            wrote.push_str(&text);
            if i % 7 == 0 {
                a.read(&line);
            }
        }
        line.end(&id, "ended", Some(0));
        a.read(&line);
        assert_eq!(a.out, wrote);
        assert_eq!((a.blocks.len(), a.blocks[0].code), (1, Some(0)));
        // Somebody who comes only now is told the same.
        let mut b = Reader::default();
        b.read(&line);
        assert_eq!((b.out, b.blocks), (a.out, a.blocks));
        // Nothing new is nothing at all.
        assert!(line.after(&a.book, a.after).1.is_empty());
    }

    #[test]
    fn a_torn_letter_at_the_end_is_still_shown() {
        let (_dir, line) = there();
        let id = line.add(run("x"));
        line.wrote(&id, &[b'a', 0xf0, 0x9f], false);
        assert_eq!(line.tail(&id, 100).0, "a");
        line.end(&id, "ended", None);
        assert_eq!(line.tail(&id, 100).0, "a\u{fffd}");
    }

    #[test]
    fn nothing_grows_without_end() {
        let (_dir, line) = there();
        let loud = line.add(run("yes"));
        for _ in 0..200 {
            line.wrote(&loud, &[1; 4096], false);
        }
        let (tail, cut) = line.tail(&loud, usize::MAX);
        assert!(tail.len() <= ONE && cut && line.get(&loud).unwrap().cut);
        for _ in 0..(BLOCKS + 40) {
            let id = line.add(run("a"));
            line.wrote(&id, &[b'x'; 20_000], false);
            line.end(&id, "ended", Some(0));
        }
        let book = line.book();
        assert!(book.all.len() <= BLOCKS);
        assert!(book.all.iter().map(Entry::size).sum::<usize>() <= ALL + ONE);
        assert!(book.all.iter().any(|e| e.block.id == loud), "it still runs");
        drop(book);
        // The worst that can be written still fits a frame.
        let (mut name, mut after) = (String::new(), 0);
        loop {
            let (book, events, to, more) = line.after(&name, after);
            let answer = protocol::reach::Answer::Events {
                book: book.clone(),
                events,
                now: None,
            };
            let size = serde_json::to_vec(&answer).unwrap().len();
            assert!(size < protocol::reach::FRAME - 16 * 1024, "{size}");
            (name, after) = (book, to);
            if !more {
                break;
            }
        }
    }

    #[test]
    fn it_is_there_again_after_a_restart_and_nothing_runs_then() {
        let (dir, line) = there();
        let old = line.add(run("old"));
        line.end(&old, "ended", Some(0));
        line.book().all[0].block.began -= KEPT + 1000;
        let id = line.add(run("ls"));
        line.wrote(&id, b"hello", false);
        line.save();
        let file = dir.path().join("t.json");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let again = Timeline::load(file.clone());
        assert!(again.get(&old).is_none(), "too old");
        assert_eq!(again.get(&id).unwrap().state, "stopped");
        assert_eq!(again.tail(&id, 10).0, "hello");
        // Whoever read the one before begins again.
        assert_ne!(again.book().name, line.book().name);
        // One that was closed never writes over the next one.
        line.close();
        again.clear();
        line.end(&id, "ended", None);
        line.save();
        assert!(Timeline::load(file.clone()).book().all.is_empty());
        // A damaged file is no reason not to start.
        fs::write(&file, "{").unwrap();
        assert!(Timeline::load(file).book().all.is_empty());
    }
}
