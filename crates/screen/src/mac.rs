//! The Mac. The part that speaks to the system is `mac.m`: ScreenCaptureKit for
//! the picture of one window, whatever lies over it, and VideoToolbox for H.264.
//! ScreenCaptureKit is loaded only when somebody shares.
use crate::*;
use std::{
    collections::HashSet,
    ffi::{CStr, c_char, c_void},
    sync::{Arc, Condvar, Mutex},
};

type FrameTo = extern "C" fn(*mut c_void, *const u8, usize, usize, usize);
type Tell = extern "C" fn(*mut c_void);
type UnitTo = extern "C" fn(*mut c_void, *const u8, usize, i32);
unsafe extern "C" {
    fn free(what: *mut c_void);
    fn bloop_screen_allowed(ask: i32) -> i32;
    fn bloop_windows(one: u32) -> *mut c_char;
    fn bloop_capture_open(
        window: u32,
        w: usize,
        h: usize,
        frame: FrameTo,
        gone: Tell,
        to: *mut c_void,
        why: *mut i32,
    ) -> *mut c_void;
    fn bloop_capture_close(capture: *mut c_void);
    fn bloop_encoder_open(w: i32, h: i32) -> *mut c_void;
    fn bloop_encode(
        e: *mut c_void,
        bgra: *const u8,
        anew: i32,
        kbps: i32,
        unit: UnitTo,
        to: *mut c_void,
    ) -> i32;
    fn bloop_encoder_close(e: *mut c_void);
    fn bloop_tree(
        pid: i32,
        place: *const f64,
        title: *const c_char,
        most: i32,
        why: *mut i32,
    ) -> *mut c_char;
    fn bloop_hands_allowed() -> i32;
    fn bloop_person_watch(notice: Tell, to: *mut c_void) -> *mut c_void;
    fn bloop_person_leave(person: *mut c_void);
    fn bloop_in_front(window: u32, pid: i32, keys: i32, x: f64, y: f64) -> i32;
    fn bloop_to_front(pid: i32);
    fn bloop_mouse(what: i32, button: i32, x: f64, y: f64, clicks: i32) -> i32;
    fn bloop_scroll(x: f64, y: f64, dx: i32, dy: i32) -> i32;
    fn bloop_key(code: u16, down: i32, flags: u64) -> i32;
    fn bloop_text(units: *const u16, len: usize) -> i32;
}

pub struct Mac;

fn list(one: u32) -> Vec<Window> {
    // SAFETY: the text is ours, ends with a zero, and is freed once.
    unsafe {
        let text = bloop_windows(one);
        if text.is_null() {
            return vec![];
        }
        let all = serde_json::from_slice(CStr::from_ptr(text).to_bytes());
        free(text.cast());
        all.unwrap_or_default()
    }
}
impl Eyes for Mac {
    fn windows(&self) -> Result<Vec<Window>, Blind> {
        // SAFETY: these take no pointers. Without the permission the titles are
        // missing, and by them it is judged what is private.
        if unsafe { bloop_screen_allowed(1) } == 0 {
            return Err(Blind::NotAllowed);
        }
        Ok(list(0))
    }
    fn window(&self, id: u32) -> Option<Window> {
        list(id).into_iter().find(|w| w.id == id)
    }
    fn open(&self, window: u32, most: (usize, usize)) -> Result<Box<dyn Source>, Blind> {
        let size = self.window(window).ok_or(Blind::Gone)?.place;
        let mut source = Watched {
            window,
            most,
            size: (size[2], size[3]),
            looked: Instant::now(),
            capture: None,
        };
        source.capture = Some(Capture::open(window, most)?);
        Ok(Box::new(source))
    }
    fn encoder(&self, w: usize, h: usize) -> Result<Box<dyn Encoder>, Blind> {
        // SAFETY: the sizes are even and small, and what it gives is closed once.
        let e = unsafe { bloop_encoder_open(w as i32, h as i32) };
        match e.is_null() {
            true => Err(Blind::Failed),
            false => Ok(Box::new(H264 { e, w, h })),
        }
    }
}

/// The newest picture. An older one nobody took is of no use.
#[derive(Default)]
struct Slot {
    now: Mutex<(Option<Frame>, bool)>,
    news: Condvar,
}
struct Capture {
    capture: *mut c_void,
    slot: Arc<Slot>,
}
// SAFETY: the capture is only closed, once, and that may be on any thread.
unsafe impl Send for Capture {}
extern "C" fn frame(to: *mut c_void, bytes: *const u8, stride: usize, w: usize, h: usize) {
    if stride < w * 4 || w == 0 || h == 0 {
        return;
    }
    // SAFETY: `to` is the slot, which lives until the capture is closed, and
    // nothing calls this after that. The picture is locked while this runs.
    let (slot, all) = unsafe {
        let long = stride * (h - 1) + w * 4;
        (&*to.cast::<Slot>(), std::slice::from_raw_parts(bytes, long))
    };
    let mut bgra = Vec::with_capacity(w * h * 4);
    for line in all.chunks(stride) {
        bgra.extend_from_slice(&line[..w * 4]);
    }
    slot.now.lock().unwrap_or_else(|e| e.into_inner()).0 = Some(Frame { w, h, bgra });
    slot.news.notify_all();
}
extern "C" fn gone(to: *mut c_void) {
    // SAFETY: as above.
    let slot = unsafe { &*to.cast::<Slot>() };
    slot.now.lock().unwrap_or_else(|e| e.into_inner()).1 = true;
    slot.news.notify_all();
}
impl Capture {
    fn open(window: u32, most: (usize, usize)) -> Result<Self, Blind> {
        let slot = Arc::new(Slot::default());
        let mut why = 0;
        let to = Arc::as_ptr(&slot).cast_mut().cast();
        // SAFETY: the slot outlives the capture, see `drop`.
        let capture =
            unsafe { bloop_capture_open(window, most.0, most.1, frame, gone, to, &mut why) };
        if capture.is_null() {
            return Err(match why {
                1 => Blind::NotAllowed,
                2 => Blind::Gone,
                _ => Blind::Failed,
            });
        }
        Ok(Self { capture, slot })
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        // SAFETY: closed once, and afterwards nothing uses the slot.
        unsafe { bloop_capture_close(self.capture) };
    }
}
struct Watched {
    window: u32,
    most: (usize, usize),
    size: (i32, i32),
    looked: Instant,
    capture: Option<Capture>,
}
impl Source for Watched {
    fn next(&mut self, most: Duration) -> Seen {
        // Another size needs another capture.
        if self.looked.elapsed() > Duration::from_millis(300) {
            self.looked = Instant::now();
            let Some(now) = Mac.window(self.window) else {
                return Seen::Gone;
            };
            let size = (now.place[2], now.place[3]);
            if size != self.size {
                self.size = size;
                self.capture = None;
                match Capture::open(self.window, self.most) {
                    Ok(new) => self.capture = Some(new),
                    Err(_) => return Seen::Gone,
                }
            }
        }
        let Some(capture) = &self.capture else {
            return Seen::Gone;
        };
        let slot = &capture.slot;
        let now = slot.now.lock().unwrap_or_else(|e| e.into_inner());
        let empty = |now: &mut (Option<Frame>, bool)| now.0.is_none() && !now.1;
        let waited = slot.news.wait_timeout_while(now, most, empty);
        let mut now = waited.unwrap_or_else(|e| e.into_inner()).0;
        match (now.0.take(), now.1) {
            (_, true) => Seen::Gone,
            (Some(frame), _) => Seen::New(frame),
            (None, _) => Seen::Same,
        }
    }
}

struct H264 {
    e: *mut c_void,
    w: usize,
    h: usize,
}
// SAFETY: it is used by one thread at a time, which may be any.
unsafe impl Send for H264 {}
extern "C" fn unit(to: *mut c_void, bytes: *const u8, len: usize, anew: i32) {
    // SAFETY: `to` is the place in `encode`, which waits for this, and the bytes
    // are there while this runs.
    unsafe {
        *to.cast::<Option<Encoded>>() = Some(Encoded {
            anew: anew != 0,
            bytes: std::slice::from_raw_parts(bytes, len).to_vec(),
        });
    }
}
impl Encoder for H264 {
    fn encode(&mut self, f: &Frame, anew: bool, kbps: u32) -> Option<Encoded> {
        if (f.w, f.h) != (self.w, self.h) || f.bgra.len() != f.w * f.h * 4 {
            return None;
        }
        let mut out: Option<Encoded> = None;
        // SAFETY: the picture has the size the encoder was made for, and `out`
        // is only written before this is back.
        let bad = unsafe {
            let to = (&raw mut out).cast();
            bloop_encode(
                self.e,
                f.bgra.as_ptr(),
                i32::from(anew),
                kbps as i32,
                unit,
                to,
            )
        };
        out.filter(|_| bad == 0)
    }
}
impl Drop for H264 {
    fn drop(&mut self) {
        // SAFETY: once, and nothing uses it afterwards.
        unsafe { bloop_encoder_close(self.e) };
    }
}

impl tree::Reader for Mac {
    fn read(&self, window: &Window) -> Result<Vec<tree::Raw>, Blind> {
        let place = window.place.map(f64::from);
        // A zero in a title would end it early.
        let title = std::ffi::CString::new(window.title.replace('\0', "")).unwrap_or_default();
        let mut why = 3;
        // SAFETY: both pointers outlive the call. The text is ours, ends with a
        // zero, and is freed once.
        let all = unsafe {
            let pid = window.pid as i32;
            let most = tree::MOST as i32;
            let text = bloop_tree(pid, place.as_ptr(), title.as_ptr(), most, &mut why);
            if text.is_null() {
                return Err(match why {
                    1 => Blind::NotAllowed,
                    2 => Blind::Gone,
                    _ => Blind::Failed,
                });
            }
            let all = serde_json::from_slice(CStr::from_ptr(text).to_bytes());
            free(text.cast());
            all
        };
        all.map_err(|_| Blind::Failed)
    }
}

impl Hands for Mac {
    fn begin(&self) -> Result<Box<dyn Grip>, Blind> {
        // SAFETY: takes nothing. The system asks the person the first time.
        if unsafe { bloop_hands_allowed() } == 0 {
            return Err(Blind::NotAllowed);
        }
        let noticed = Arc::new(Mutex::new(None));
        let to = Arc::as_ptr(&noticed).cast_mut().cast();
        // SAFETY: `noticed` lives in the grip, which ends the watch first.
        let watch = unsafe { bloop_person_watch(person, to) };
        if watch.is_null() {
            return Err(Blind::NotAllowed);
        }
        Ok(Box::new(Held_ {
            watch,
            noticed,
            button: None,
            keys: HashSet::new(),
            at: (0., 0.),
            pressed: None,
        }))
    }
}
extern "C" fn person(to: *mut c_void) {
    // SAFETY: see `begin`.
    let noticed = unsafe { &*to.cast::<Mutex<Option<Instant>>>() };
    *noticed.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
}
struct Held_ {
    watch: *mut c_void,
    noticed: Arc<Mutex<Option<Instant>>>,
    /// The button that is down: 0 left, 1 right.
    button: Option<i32>,
    keys: HashSet<u16>,
    at: (f64, f64),
    /// The last press, and how many in a row, for a double click.
    pressed: Option<(Instant, (f64, f64), i32)>,
}
// SAFETY: the watch is only ended, once, on whatever thread.
unsafe impl Send for Held_ {}
fn code(key: Key) -> u16 {
    match key {
        Key::Enter => 36,
        Key::Tab => 48,
        Key::Escape => 53,
        Key::Backspace => 51,
        Key::Delete => 117,
        Key::Left => 123,
        Key::Right => 124,
        Key::Down => 125,
        Key::Up => 126,
        Key::Home => 115,
        Key::End => 119,
        Key::PageUp => 116,
        Key::PageDown => 121,
        Key::A => 0,
        Key::C => 8,
        Key::S => 1,
        Key::V => 9,
        Key::X => 7,
        Key::Z => 6,
    }
}
impl Grip for Held_ {
    fn person(&self) -> Option<Instant> {
        *self.noticed.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn touch(&mut self, window: &Window, touch: &Touch) -> Done {
        let pid = window.pid as i32;
        let place = |x: u16, y: u16| {
            let (x, y) = on_desktop(window.place, x, y);
            (f64::from(x), f64::from(y))
        };
        let (keys, at) = match touch {
            Touch::Move { x, y } | Touch::Press { x, y, .. } | Touch::Scroll { x, y, .. } => {
                (false, place(*x, *y))
            }
            _ => (true, self.at),
        };
        // Letting go is always right: it only ends what began in the window.
        let letting_go = matches!(
            touch,
            Touch::Press { down: false, .. } | Touch::Key { down: false, .. }
        );
        // SAFETY: nothing here takes a pointer but the text, which outlives it.
        let done = unsafe {
            if !letting_go && bloop_in_front(window.id, pid, i32::from(keys), at.0, at.1) == 0 {
                bloop_to_front(pid);
                return Done::NotInFront;
            }
            if !keys {
                self.at = at;
            }
            match touch {
                Touch::Move { .. } => bloop_mouse(0, self.button.unwrap_or(-1), at.0, at.1, 0),
                Touch::Press {
                    down: true, right, ..
                } => {
                    self.let_go();
                    let button = i32::from(*right);
                    let near = |p: (f64, f64)| (p.0 - at.0).abs() < 6. && (p.1 - at.1).abs() < 6.;
                    let clicks = match self.pressed {
                        Some((t, p, n)) if t.elapsed() < Duration::from_millis(450) && near(p) => {
                            n % 3 + 1
                        }
                        _ => 1,
                    };
                    self.pressed = Some((Instant::now(), at, clicks));
                    self.button = Some(button);
                    bloop_mouse(1, button, at.0, at.1, clicks)
                }
                Touch::Press { .. } => match self.button.take() {
                    Some(b) => bloop_mouse(2, b, at.0, at.1, self.pressed.map_or(1, |p| p.2)),
                    None => 1,
                },
                Touch::Scroll { dx, dy, .. } => {
                    bloop_scroll(at.0, at.1, i32::from(*dx), i32::from(*dy))
                }
                Touch::Text { text } => {
                    let units: Vec<u16> = text.encode_utf16().collect();
                    // A longer one is cut off by the system.
                    let mut ok = 1;
                    for some in units.chunks(20) {
                        ok &= bloop_text(some.as_ptr(), some.len());
                    }
                    ok
                }
                Touch::Key { key, down, with } => {
                    let code = code(*key);
                    let flags = u64::from(with.main) << 20
                        | u64::from(with.shift) << 17
                        | u64::from(with.alt) << 19;
                    match down {
                        true => drop(self.keys.insert(code)),
                        false if !self.keys.remove(&code) => return Done::Yes,
                        false => {}
                    }
                    bloop_key(code, i32::from(*down), flags)
                }
            }
        };
        match done {
            0 => Done::Failed,
            _ => Done::Yes,
        }
    }
    fn let_go(&mut self) {
        // SAFETY: takes no pointers.
        unsafe {
            if let Some(b) = self.button.take() {
                bloop_mouse(2, b, self.at.0, self.at.1, 1);
            }
            for code in self.keys.drain() {
                bloop_key(code, 0, 0);
            }
        }
    }
}
impl Drop for Held_ {
    fn drop(&mut self) {
        self.let_go();
        // SAFETY: once. It is back when the watch has ended.
        unsafe { bloop_person_leave(self.watch) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real encoder of this Mac, and no screen.
    #[test]
    fn the_encoder_gives_units_that_a_decoder_can_begin_with() {
        let mut e = Mac.encoder(640, 400).unwrap();
        let shade = |n: usize| Frame {
            w: 640,
            h: 400,
            bgra: (0..640 * 400 * 4)
                .map(|i| ((i / 40 + n * 9) % 251) as u8)
                .collect(),
        };
        let kinds = |bytes: &[u8]| -> Vec<u8> {
            (bytes.windows(5).filter(|w| w[..4] == [0, 0, 0, 1]))
                .map(|w| w[4] & 31)
                .collect()
        };
        for n in 0..6 {
            let unit = e.encode(&shade(n), n == 0 || n == 4, 3000).expect("a unit");
            assert_eq!(unit.anew, n == 0 || n == 4, "{n}");
            let kinds = kinds(&unit.bytes);
            assert_eq!(
                kinds.contains(&7) && kinds.contains(&8),
                unit.anew,
                "{kinds:?}"
            );
            assert_eq!(kinds.contains(&5), unit.anew, "{kinds:?}");
        }
        assert!(
            e.encode(&Frame { w: 10, ..shade(0) }, false, 3000)
                .is_none()
        );
    }
    #[test]
    fn a_window_that_is_not_there_is_none() {
        assert_eq!(Mac.window(u32::MAX), None);
    }
}
