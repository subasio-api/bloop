//! What is copied here can be pasted there. Only text and pictures, and never what a
//! password manager marks as private.
use super::*;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::*},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::JoinHandle,
    time::Duration,
};
use windows::Win32::System::{DataExchange::*, Memory::*, Ole::*};

/// What fits into the clipboard of the other computer. Packed, and unpacked.
pub const MOST: usize = 32 << 20;
const MOST_OPEN: usize = 256 << 20;
const LOOK: Duration = Duration::from_millis(200);
/// Programs that keep secrets say so with one of these.
const PRIVATE: [PCWSTR; 2] = [
    w!("ExcludeClipboardContentFromMonitorProcessing"),
    w!("Clipboard Viewer Ignore"),
];

/// Or with a zero in one of these, which are Windows' own.
const KEPT_HERE: [PCWSTR; 2] = [
    w!("CanUploadToCloudClipboard"),
    w!("CanIncludeInClipboardHistory"),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Copied {
    Text(String),
    /// As Windows keeps it: a BITMAPINFO and the points.
    Picture(Vec<u8>),
}
impl Copied {
    pub fn pack(&self) -> Option<Vec<u8>> {
        let (kind, bytes) = match self {
            Self::Text(t) => (0, t.as_bytes()),
            Self::Picture(p) => (1, &p[..]),
        };
        if bytes.is_empty() || bytes.len() > MOST_OPEN {
            return None;
        }
        let mut all = zstd::bulk::compress(bytes, 1).ok()?;
        all.push(kind);
        (all.len() <= MOST).then_some(all)
    }
    pub fn unpack(all: &[u8]) -> Option<Self> {
        let (kind, packed) = all.split_last()?;
        let mut from = zstd::Decoder::new(packed).ok()?;
        let mut bytes = vec![];
        // No more than is allowed, whatever it says about itself.
        let most = MOST_OPEN as u64 + 1;
        std::io::Read::read_to_end(&mut std::io::Read::take(&mut from, most), &mut bytes).ok()?;
        match kind {
            _ if bytes.is_empty() || bytes.len() > MOST_OPEN => None,
            0 => String::from_utf8(bytes).ok().map(Self::Text),
            1 => whole(&bytes).then_some(Self::Picture(bytes)),
            _ => None,
        }
    }
}
/// Whether all points are there that it says it has. Programs trust that.
fn whole(dib: &[u8]) -> bool {
    let number = |at: usize| {
        let four = dib.get(at..at + 4)?;
        Some(i32::from_le_bytes(four.try_into().ok()?))
    };
    let all = || {
        let (head, w, h) = (number(0)?, number(4)?, number(8)?);
        let bits = number(12)? >> 16;
        if !(40..=124).contains(&head) || !matches!(bits, 1 | 4 | 8 | 16 | 24 | 32) {
            return None;
        }
        let table = match (bits, number(32)?) {
            (1..=8, 0) => 4 << bits,
            (_, used) => u64::from(used as u32) * 4,
        };
        // Three masks say where the colors are, in the oldest kind after its head.
        let masks = if head == 40 && number(16)? == 3 {
            12
        } else {
            0
        };
        let row = (u64::from(w.unsigned_abs()) * bits as u64).div_ceil(32) * 4;
        let points = row * u64::from(h.unsigned_abs());
        // BI_RGB and BI_BITFIELDS: the others are packed, and shorter.
        let plain = matches!(number(16)?, 0 | 3);
        Some(w > 0 && h != 0 && plain && head as u64 + masks + table + points <= dib.len() as u64)
    };
    all().unwrap_or(false)
}

/// Open for as long as it is kept.
struct Board;
impl Board {
    fn open() -> Win<Self> {
        let mut last = Ok(());
        // Another program may have it for a moment.
        for _ in 0..10 {
            // SAFETY: closed in `drop`.
            last = unsafe { OpenClipboard(None) };
            if last.is_ok() {
                return Ok(Self);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        last.map(|()| Self)
    }
    fn has(kind: u32) -> bool {
        // SAFETY: only asks.
        unsafe { IsClipboardFormatAvailable(kind) }.is_ok()
    }
    fn bytes(&self, kind: u32) -> Option<Vec<u8>> {
        // SAFETY: what it gives stays there while the clipboard is open, and is as long as
        // it says. It is locked while it is copied.
        unsafe {
            let held = HGLOBAL(GetClipboardData(kind).ok()?.0);
            let (at, long) = (GlobalLock(held), GlobalSize(held));
            if at.is_null() || long > MOST_OPEN {
                return None;
            }
            let all = std::slice::from_raw_parts(at.cast::<u8>(), long).to_vec();
            let _ = GlobalUnlock(held);
            Some(all)
        }
    }
    fn read(&self) -> Option<Copied> {
        // SAFETY: registers names that are there already.
        let private = PRIVATE.map(|name| unsafe { RegisterClipboardFormatW(name) });
        // SAFETY: as above.
        let kept = KEPT_HERE.map(|name| unsafe { RegisterClipboardFormatW(name) });
        let mut kept = kept.into_iter().filter(|kind| Self::has(*kind));
        // What can't be read there is taken for a no.
        let no = |kind| {
            self.bytes(kind)
                .is_none_or(|b| b.iter().take(4).all(|b| *b == 0))
        };
        if private.into_iter().any(Self::has) || kept.any(no) {
            return None;
        }
        if Self::has(CF_UNICODETEXT.0.into()) {
            let all = self.bytes(CF_UNICODETEXT.0.into())?;
            let wide = all
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c));
            let wide: Vec<u16> = wide.take_while(|c| *c != 0).collect();
            return Some(Copied::Text(String::from_utf16_lossy(&wide)));
        }
        if Self::has(CF_DIB.0.into()) {
            return self.bytes(CF_DIB.0.into()).map(Copied::Picture);
        }
        None
    }
    fn write(&self, what: &Copied) -> Win<()> {
        let (kind, bytes) = match what {
            Copied::Text(t) => {
                let wide = t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes);
                (CF_UNICODETEXT, wide.collect())
            }
            Copied::Picture(p) => (CF_DIB, p.clone()),
        };
        // SAFETY: as much room as there are bytes. It belongs to Windows once that has it.
        unsafe {
            let room = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            let at = GlobalLock(room);
            if at.is_null() {
                let _ = GlobalFree(Some(room));
                return Err(Error::from_thread());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), at.cast(), bytes.len());
            let _ = GlobalUnlock(room);
            let given = EmptyClipboard()
                .and_then(|()| SetClipboardData(kind.0.into(), Some(HANDLE(room.0))));
            if given.is_err() {
                let _ = GlobalFree(Some(room));
            }
            given.map(drop)
        }
    }
}
impl Drop for Board {
    fn drop(&mut self) {
        // SAFETY: opened by this thread.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Watches the clipboard until it is dropped, on a thread of its own, as a program may
/// take long to hand over what was copied in it.
pub struct Clip {
    put: Option<Sender<Copied>>,
    off: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}
impl Clip {
    /// `old`: what was copied before counts too. `now` says whether it may be told at
    /// the moment; if not, it is later.
    pub fn open(
        old: bool,
        now: impl Fn() -> bool + Send + 'static,
        tell: impl FnMut(Copied) + Send + 'static,
    ) -> crate::Result<Self> {
        let (put, puts) = mpsc::channel();
        let off = Arc::new(AtomicBool::new(false));
        let ends = off.clone();
        let thread = std::thread::Builder::new()
            .name("glass clipboard".into())
            .spawn(move || run(old, &puts, &ends, now, tell))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            put: Some(put),
            off,
            thread: Some(thread),
        })
    }
    /// Copied there, so it can be pasted here.
    pub fn put(&self, what: Copied) {
        if let Some(put) = &self.put {
            let _ = put.send(what);
        }
    }
}
impl Drop for Clip {
    fn drop(&mut self) {
        self.off.store(true, Release);
        self.put = None;
        // It may hang in another program, which is no reason to hang here.
        if let Some(t) = self.thread.take().filter(|t| t.is_finished()) {
            let _ = t.join();
        }
    }
}
fn run(
    old: bool,
    puts: &Receiver<Copied>,
    off: &AtomicBool,
    now: impl Fn() -> bool,
    mut tell: impl FnMut(Copied),
) {
    // SAFETY: only asks.
    let turn = || unsafe { GetClipboardSequenceNumber() };
    let mut seen = if old { 0 } else { turn() };
    let mut last = None;
    while !off.load(Acquire) {
        match puts.recv_timeout(LOOK) {
            Ok(mut what) => {
                // Only the newest.
                while let Ok(newer) = puts.try_recv() {
                    what = newer;
                }
                if Board::open().and_then(|b| b.write(&what)).is_ok() {
                    // It doesn't go back to where it came from.
                    seen = turn();
                    last = Some(what);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let is = turn();
        if is == seen || !now() {
            continue;
        }
        let Ok(board) = Board::open() else { continue };
        seen = is;
        let found = board.read();
        drop(board);
        if let Some(found) = found
            && last.as_ref() != Some(&found)
            && !off.load(Acquire)
        {
            last = Some(found.clone());
            tell(found);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Board {
        fn mark(&self, name: PCWSTR, number: u32) {
            // SAFETY: room for one number, which belongs to Windows afterwards.
            unsafe {
                let room = GlobalAlloc(GMEM_MOVEABLE, 4).unwrap();
                GlobalLock(room).cast::<u32>().write(number);
                let _ = GlobalUnlock(room);
                SetClipboardData(RegisterClipboardFormatW(name), Some(HANDLE(room.0))).unwrap();
            }
        }
    }
    fn picture() -> Vec<u8> {
        let mut dib = vec![];
        for n in [40i32, 10, 4, 1 | 24 << 16, 0, 0, 0, 0, 0, 0] {
            dib.extend(n.to_le_bytes());
        }
        dib.extend(vec![7; 32 * 4]);
        dib
    }
    #[test]
    fn what_is_copied_is_packed_and_nonsense_is_not_taken() {
        for what in [Copied::Text("Grüße 👋".into()), Copied::Picture(picture())] {
            let packed = what.pack().unwrap();
            assert_eq!(Copied::unpack(&packed), Some(what));
        }
        assert_eq!(Copied::Text(String::new()).pack(), None);
        for bad in [&[][..], &[0], &[1, 2, 3, 0]] {
            assert_eq!(Copied::unpack(bad), None);
        }
        // It says it is larger than it is.
        let mut short = picture();
        short.pop();
        let packed = Copied::Picture(short).pack().unwrap();
        assert_eq!(Copied::unpack(&packed), None);
        let mut huge = picture();
        huge[4..8].copy_from_slice(&i32::MAX.to_le_bytes());
        assert!(!whole(&huge));
        // With up to 8 bits for a point a table of colors stands before the points.
        let mut few = picture();
        few[14] = 8;
        few.truncate(40 + 12 * 4);
        assert!(!whole(&few));
        few.extend([0; 256 * 4]);
        assert!(whole(&few));
        few[32] = 3;
        few.truncate(40 + 3 * 4 + 12 * 4);
        assert!(whole(&few));
        few[32..36].fill(255);
        assert!(!whole(&few));
        let mut much = zstd::bulk::compress(&vec![0; MOST_OPEN + 10], 1).unwrap();
        much.push(0);
        assert_eq!(Copied::unpack(&much), None);
    }
    /// Uses the real clipboard and puts back the text that was in it:
    /// `cargo test -p glass --lib -- --ignored copied_here`.
    #[test]
    #[ignore = "uses the clipboard"]
    fn copied_here_is_told_once_and_what_came_is_not_sent_back() {
        let before = Board::open().unwrap().read();
        let (tell, told) = mpsc::channel();
        let clip = Clip::open(false, || true, move |c| drop(tell.send(c))).unwrap();
        std::thread::sleep(LOOK);
        clip.put(Copied::Text("from there".into()));
        std::thread::sleep(LOOK * 3);
        assert!(told.try_recv().is_err());
        let text = |t: &str| Copied::Text(t.into());
        assert_eq!(Board::open().unwrap().read(), Some(text("from there")));
        for what in [text("from here"), Copied::Picture(picture())] {
            Board::open().unwrap().write(&what).unwrap();
            let Copied::Picture(_) = what else {
                assert_eq!(told.recv_timeout(LOOK * 5), Ok(what));
                continue;
            };
            assert!(matches!(
                told.recv_timeout(LOOK * 5),
                Ok(Copied::Picture(_))
            ));
        }
        assert!(told.recv_timeout(LOOK * 3).is_err());
        // A password: Windows itself wouldn't take it to another device.
        let board = Board::open().unwrap();
        board.write(&text("secret")).unwrap();
        board.mark(KEPT_HERE[0], 0);
        drop(board);
        assert!(told.recv_timeout(LOOK * 5).is_err());
        drop(clip);
        if let Some(before) = before {
            Board::open().unwrap().write(&before).unwrap();
        }
    }
}
