use super::{pointer::Shape, screen::fit, *};
use crate::keys;
use std::{
    cell::RefCell,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc,
    },
    thread::JoinHandle,
};
use windows::Win32::{
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, Input::*, Shell::*, WindowsAndMessaging::*},
};

/// What the person does in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Did {
    /// The mouse itself went this far, while a program there holds the pointer.
    Moved {
        x: i32,
        y: i32,
    },
    /// The pointer is here on the picture, from 0 to 65535 both ways.
    At {
        x: u16,
        y: u16,
    },
    Wheel {
        x: i32,
        y: i32,
    },
    Button {
        button: u8,
        down: bool,
    },
    Key {
        key: u8,
        down: bool,
    },
    /// All that came in one go is told. A mouse can report 8,000 times a second.
    Rest,
    /// The person went to another window: nothing may stay pressed.
    Left,
    /// Closed, or Ctrl+Alt+Shift+K.
    Ended,
}
/// Movements go out together at most this often.
const TOGETHER_MS: u32 = 1;
const LOOK: u32 = WM_APP + 1;
const CLOSE: u32 = WM_APP + 2;
const CLASS: PCWSTR = w!("BloopGlass");

#[derive(Default)]
struct Wish {
    title: Option<String>,
    shape: Option<Shape>,
    hidden: bool,
}
struct Shared {
    /// Width and height inside, as two halves of one number.
    size: AtomicU64,
    picture: AtomicU64,
    wish: Mutex<Wish>,
    /// Files that were dropped into it.
    dropped: Mutex<Vec<PathBuf>>,
    /// The person wants the other computer's next screen.
    other: AtomicBool,
}
/// What only the window's own thread uses.
struct Inner {
    window: HWND,
    shared: Arc<Shared>,
    did: Box<dyn FnMut(Did)>,
    cursor: Option<HCURSOR>,
    hidden: bool,
    /// The mouse belongs to the picture alone.
    locked: bool,
    front: bool,
    /// Where it was before it filled the screen.
    before: Option<WINDOWPLACEMENT>,
    hook: Option<HHOOK>,
    moved: bool,
    last_place: Option<(i32, i32)>,
    held_buttons: u8,
}
thread_local! {
    static INNER: RefCell<Option<Inner>> = const { RefCell::new(None) };
}
/// Calls that Windows makes in the middle of another one find nothing, and need
/// nothing.
fn with<T>(does: impl FnOnce(&mut Inner) -> T) -> Option<T> {
    INNER.with(|i| i.try_borrow_mut().ok()?.as_mut().map(does))
}
fn halves(x: u64) -> (u32, u32) {
    ((x >> 32) as u32, x as u32)
}
fn guard<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The window the other computer is seen in. It has a thread of its own, so that
/// the mouse never waits for a picture nor a picture for the mouse.
pub struct Window {
    handle: isize,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}
pub struct Looks<'a> {
    pub title: &'a str,
    /// Of the picture, in points.
    pub picture: (u32, u32),
    /// Of the window at first, inside. None fills the screen.
    pub size: Option<(u32, u32)>,
    /// Not in anybody's picture of this screen, so that a test on one computer
    /// doesn't see itself without end.
    pub unseen: bool,
    /// Comes to the front. Otherwise it lies there without taking the keys.
    pub front: bool,
}
impl Window {
    pub fn open(looks: &Looks, did: impl FnMut(Did) + Send + 'static) -> crate::Result<Self> {
        let shared = Arc::new(Shared {
            size: AtomicU64::new(0),
            picture: AtomicU64::new(two(looks.picture.0, looks.picture.1)),
            wish: Mutex::default(),
            dropped: Mutex::default(),
            other: AtomicBool::new(false),
        });
        let (tell, told) = mpsc::channel();
        let (inner, title) = (shared.clone(), HSTRING::from(looks.title));
        let (size, unseen, front) = (looks.size, looks.unseen, looks.front);
        let thread = std::thread::Builder::new()
            .name("glass window".into())
            .spawn(move || run(title, size, unseen, front, inner, Box::new(did), &tell))
            .map_err(|e| e.to_string())?;
        let handle = told
            .recv()
            .map_err(|_| "The window could not be opened.".to_owned())?
            .map_err(|e: Error| format!("The window could not be opened: {}", e.message()))?;
        Ok(Self {
            handle,
            shared,
            thread: Some(thread),
        })
    }
    pub(super) fn handle(&self) -> HWND {
        HWND(self.handle as *mut _)
    }
    /// Inside, in points of the screen. 0 while it is minimized.
    pub fn size(&self) -> (u32, u32) {
        halves(self.shared.size.load(Relaxed))
    }
    /// The picture has another size now.
    pub fn picture(&self, w: u32, h: u32) {
        self.shared.picture.store(two(w, h), Relaxed);
    }
    pub fn pointer(&self, shape: Shape) {
        guard(&self.shared.wish).shape = Some(shape);
        self.post(LOOK);
    }
    /// A program there hid the pointer, so the mouse itself counts from now on.
    pub fn hidden(&self, hidden: bool) {
        guard(&self.shared.wish).hidden = hidden;
        self.post(LOOK);
    }
    /// Files that were dropped into it since this was asked last.
    pub fn dropped(&self) -> Vec<PathBuf> {
        std::mem::take(&mut guard(&self.shared.dropped))
    }
    /// Whether Ctrl+Alt+Shift+S was pressed since this was asked last.
    pub fn next_screen(&self) -> bool {
        self.shared.other.swap(false, Relaxed)
    }
    /// Whether the person uses it, and nothing else, right now. Can be asked anywhere.
    pub fn is_front(&self) -> impl Fn() -> bool + Send + 'static {
        let handle = self.handle;
        // SAFETY: only asks.
        move || unsafe { GetForegroundWindow() }.0 as isize == handle
    }
    pub fn title(&self, title: &str) {
        guard(&self.shared.wish).title = Some(title.into());
        self.post(LOOK);
    }
    fn post(&self, what: u32) {
        // SAFETY: a window that is gone only makes this fail.
        let _ = unsafe { PostMessageW(Some(self.handle()), what, WPARAM(0), LPARAM(0)) };
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        self.post(CLOSE);
        if let Some(t) = self.thread.take()
            && t.thread().id() != std::thread::current().id()
        {
            let _ = t.join();
        }
    }
}

fn run(
    title: HSTRING,
    size: Option<(u32, u32)>,
    unseen: bool,
    front: bool,
    shared: Arc<Shared>,
    did: Box<dyn FnMut(Did)>,
    tell: &mpsc::Sender<Win<isize>>,
) {
    super::screen::real_points();
    let _urgent = Urgent::new();
    let made = (|| {
        // SAFETY: plain calls of the system on this thread's own window.
        unsafe {
            let program: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(answer),
                hInstance: program,
                lpszClassName: CLASS,
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            };
            // Fails the second time, when it is already there.
            RegisterClassExW(&class);
            let style = WS_OVERLAPPEDWINDOW;
            let mut around = RECT::default();
            let (w, h) = size.unwrap_or((1280, 720));
            (around.right, around.bottom) = (w as i32, h as i32);
            AdjustWindowRectEx(&mut around, style, false, WINDOW_EX_STYLE(0))?;
            let (at, extra) = (CW_USEDEFAULT, WINDOW_EX_STYLE(0));
            let (wide, high) = (around.right - around.left, around.bottom - around.top);
            let name = PCWSTR(title.as_ptr());
            let window = CreateWindowExW(
                extra,
                CLASS,
                name,
                style,
                at,
                at,
                wide,
                high,
                None,
                None,
                Some(program),
                None,
            )?;
            if unseen {
                let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
            }
            // The mouse itself, before Windows makes it quicker or slower, and keys by
            // their place. Only while this window is in front.
            let devices = [2, 6].map(|usage| RAWINPUTDEVICE {
                usUsagePage: 1,
                usUsage: usage,
                dwFlags: RAWINPUTDEVICE_FLAGS(0),
                hwndTarget: window,
            });
            RegisterRawInputDevices(&devices, size_of::<RAWINPUTDEVICE>() as u32)?;
            DragAcceptFiles(window, true);
            Ok(window)
        }
    })();
    let window = match made {
        Ok(window) => window,
        Err(e) => {
            let _ = tell.send(Err(e));
            return;
        }
    };
    INNER.with(|i| {
        *i.borrow_mut() = Some(Inner {
            window,
            shared,
            did,
            cursor: None,
            hidden: false,
            locked: false,
            front: false,
            before: None,
            hook: None,
            moved: false,
            last_place: None,
            held_buttons: 0,
        });
    });
    // SAFETY: this thread's own window and messages.
    unsafe {
        let _ = ShowWindow(window, if front { SW_SHOW } else { SW_SHOWNOACTIVATE });
        if front {
            let _ = SetForegroundWindow(window);
        }
        with(Inner::measure);
        if size.is_none() {
            fill(window);
        }
        let _ = tell.send(Ok(window.0 as isize));
        let mut m = MSG::default();
        'all: loop {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_QUIT {
                    break 'all;
                }
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            let moved = with(|i| {
                let moved = std::mem::take(&mut i.moved);
                if moved {
                    (i.did)(Did::Rest);
                }
                moved
            });
            if moved == Some(true) {
                // The next ones go together.
                std::thread::sleep(std::time::Duration::from_millis(TOGETHER_MS.into()));
            } else {
                let _ = WaitMessage();
            }
        }
    }
    if let Some(mut inner) = INNER.with(|i| i.borrow_mut().take()) {
        inner.leave();
        inner.forget_cursor();
        (inner.did)(Did::Ended);
    }
}
impl Inner {
    fn measure(&mut self) {
        let mut r = RECT::default();
        // SAFETY: writes one RECT.
        let _ = unsafe { GetClientRect(self.window, &mut r) };
        let size = two(r.right.max(0) as u32, r.bottom.max(0) as u32);
        self.shared.size.store(size, Relaxed);
        if self.locked {
            self.hold();
        }
    }
    /// Where the picture is inside the window.
    fn place(&self) -> RECT {
        place(
            halves(self.shared.size.load(Relaxed)),
            halves(self.shared.picture.load(Relaxed)),
        )
    }
    fn at(&mut self, x: i32, y: i32) {
        // Windows also says it when only something below the pointer changed.
        if self.locked || self.last_place.replace((x, y)) == Some((x, y)) {
            return;
        }
        let p = self.place();
        let part = |at: i32, from: i32, to: i32| {
            let most = (to - from - 1).max(1);
            ((at - from).clamp(0, most) as i64 * 65_535 / i64::from(most)) as u16
        };
        let (x, y) = (part(x, p.left, p.right), part(y, p.top, p.bottom));
        (self.did)(Did::At { x, y });
        self.moved = true;
    }
    fn button(&mut self, button: u8, down: bool) {
        // Windows already swapped them for a left hand. The other one does it again.
        // SAFETY: only asks.
        let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
        let button = match button {
            b @ (0 | 1) if swapped => 1 - b,
            b => b,
        };
        let bit = 1 << button;
        let before = self.held_buttons;
        self.held_buttons = if down { before | bit } else { before & !bit };
        // SAFETY: on the window's own thread. So a button is also let go when the
        // pointer has left the window.
        unsafe {
            if before == 0 && down {
                SetCapture(self.window);
            } else if self.held_buttons == 0 {
                let _ = ReleaseCapture();
            }
        }
        (self.did)(Did::Button { button, down });
        (self.did)(Did::Rest);
    }
    fn key(&mut self, key: u8, down: bool) {
        (self.did)(Did::Key { key, down });
        (self.did)(Did::Rest);
    }
    fn raw(&mut self, input: &RAWINPUT) {
        // SAFETY: which of them it is stands in the header.
        unsafe {
            if input.header.dwType == RIM_TYPEMOUSE.0 {
                let m = input.data.mouse;
                // Some give a place and not a movement, as over a remote desktop.
                let relative = m.usFlags.0 & MOUSE_MOVE_ABSOLUTE.0 == 0;
                if self.locked && relative && (m.lLastX, m.lLastY) != (0, 0) {
                    let (x, y) = (m.lLastX, m.lLastY);
                    (self.did)(Did::Moved { x, y });
                    self.moved = true;
                }
            } else if input.header.dwType == RIM_TYPEKEYBOARD.0 {
                let k = input.data.keyboard;
                let down = u32::from(k.Flags) & RI_KEY_BREAK == 0;
                let set = (
                    u32::from(k.Flags) & RI_KEY_E0 != 0,
                    u32::from(k.Flags) & RI_KEY_E1 != 0,
                );
                if let Some(key) = place_of(k.MakeCode, set, k.VKey) {
                    self.pressed(key, down);
                }
            }
        }
    }
    fn pressed(&mut self, key: u8, down: bool) {
        const K: u8 = 0x0E;
        const F: u8 = 0x09;
        const S: u8 = 0x16;
        // SAFETY: only asks.
        let held = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0.into()) } < 0;
        let ours = || held(VK_CONTROL) && held(VK_MENU) && held(VK_SHIFT);
        if down && key == S && ours() {
            self.shared.other.store(true, Relaxed);
            return;
        }
        if down && matches!(key, K | F) && ours() {
            // SAFETY: this window's own messages.
            let _ = unsafe {
                let what = if key == K { CLOSE } else { WM_SYSCOMMAND };
                PostMessageW(Some(self.window), what, WPARAM(FILL), LPARAM(0))
            };
            return;
        }
        self.key(key, down);
    }
    /// Does what the other computer's pointer does.
    fn look(&mut self) {
        let (shape, hidden) = {
            let mut wish = guard(&self.shared.wish);
            (wish.shape.take(), wish.hidden)
        };
        if let Some(cursor) = shape.as_ref().and_then(cursor) {
            self.forget_cursor();
            self.cursor = Some(cursor);
        }
        self.hidden = hidden;
        self.hold();
        self.draw();
    }
    /// Takes the mouse for the picture alone, or gives it back.
    fn hold(&mut self) {
        let lock = self.hidden && self.front;
        // SAFETY: on the window's own thread, with locals as arguments.
        unsafe {
            if lock {
                let p = self.place();
                let (mut a, mut b) = (
                    POINT {
                        x: p.left,
                        y: p.top,
                    },
                    POINT {
                        x: p.right,
                        y: p.bottom,
                    },
                );
                let _ = ClientToScreen(self.window, &mut a);
                let _ = ClientToScreen(self.window, &mut b);
                let inside = RECT {
                    left: a.x,
                    top: a.y,
                    right: b.x,
                    bottom: b.y,
                };
                let _ = ClipCursor(Some(&inside));
            } else if self.locked {
                let _ = ClipCursor(None);
                self.last_place = None;
            }
        }
        self.locked = lock;
    }
    fn draw(&self) {
        // SAFETY: a pointer made here, or none.
        unsafe {
            let mut at = POINT::default();
            let _ = GetCursorPos(&mut at);
            if WindowFromPoint(at) == self.window {
                self.set();
            }
        }
    }
    fn set(&self) {
        // SAFETY: as above.
        unsafe {
            if self.hidden {
                SetCursor(None);
            } else if self.cursor.is_some() {
                SetCursor(self.cursor);
            } else {
                SetCursor(LoadCursorW(None, IDC_ARROW).ok());
            }
        }
    }
    fn forget_cursor(&mut self) {
        if let Some(old) = self.cursor.take() {
            // SAFETY: made here and used nowhere else after this.
            unsafe {
                SetCursor(None);
                let _ = DestroyCursor(old);
            }
        }
    }
    fn came(&mut self) {
        self.front = true;
        self.hold();
        self.watch();
    }
    fn leave(&mut self) {
        self.front = false;
        self.hold();
        self.watch();
        self.held_buttons = 0;
        (self.did)(Did::Left);
        (self.did)(Did::Rest);
    }
    /// Full screen: the Windows key and Alt+Tab belong to the other computer too.
    fn watch(&mut self) {
        let want = self.front && self.before.is_some();
        // SAFETY: the hook runs on this thread and ends with it.
        unsafe {
            if want && self.hook.is_none() {
                self.hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(system_keys), None, 0).ok();
            } else if !want && let Some(old) = self.hook.take() {
                let _ = UnhookWindowsHookEx(old);
            }
        }
    }
}
/// Where a picture goes in a window: as large as fits, in the middle.
pub(super) fn place(window: (u32, u32), picture: (u32, u32)) -> RECT {
    let (w, h) = window;
    // As if the picture were huge, so it is also made larger.
    let larger = (picture.0.saturating_mul(64), picture.1.saturating_mul(64));
    let (mut a, mut b) = fit(larger, (w.max(2), h.max(2)));
    // One point too few is not worth a black line.
    if w.abs_diff(a) <= 2 {
        a = w;
    }
    if h.abs_diff(b) <= 2 {
        b = h;
    }
    let (left, top) = (w.saturating_sub(a) / 2, h.saturating_sub(b) / 2);
    RECT {
        left: left as i32,
        top: top as i32,
        right: (left + a) as i32,
        bottom: (top + b) as i32,
    }
}
/// The key at this place, from what the keyboard itself says.
fn place_of(code: u16, (second, third): (bool, bool), key: u16) -> Option<u8> {
    let scan = match (code, second, third) {
        // Pause sends two codes, of which the first counts.
        (0x1D, _, true) => 0x45,
        (0x45, false, _) if key == VK_NUMLOCK.0 => 0xE045,
        (0x45, false, _) => return None,
        // Shift that nobody pressed, around some keys of the second set.
        (0x2A | 0x36, true, _) => return None,
        // Print Screen together with Alt.
        (0x54, false, _) => 0xE037,
        (code, true, _) => 0xE000 | code,
        (code, ..) => code,
    };
    keys::from_windows(scan)
}
/// An own number for "fill the screen or not" among the window's commands.
const FILL: usize = 0x5B10;

unsafe extern "system" fn system_keys(code: i32, what: WPARAM, about: LPARAM) -> LRESULT {
    // SAFETY: with HC_ACTION it points to one KBDLLHOOKSTRUCT.
    unsafe {
        if code == HC_ACTION as i32 {
            let k = *(about.0 as *const KBDLLHOOKSTRUCT);
            let key = VIRTUAL_KEY(k.vkCode as u16);
            let alt = k.flags.0 & LLKHF_ALTDOWN.0 != 0;
            let control = GetAsyncKeyState(VK_CONTROL.0.into()) < 0;
            let ours = matches!(key, VK_LWIN | VK_RWIN)
                || (alt && matches!(key, VK_TAB | VK_ESCAPE | VK_F4))
                || (control && key == VK_ESCAPE);
            // What a program presses, and not the person, is none of its business.
            if ours && k.flags.0 & LLKHF_INJECTED.0 == 0 {
                let second = k.flags.0 & LLKHF_EXTENDED.0 != 0;
                let down = matches!(what.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                if let Some(at) = place_of(k.scanCode as u16, (second, false), key.0) {
                    with(|i| i.key(at, down));
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, what, about)
    }
}
/// Fills the screen without a frame, or goes back.
unsafe fn fill(window: HWND) {
    // SAFETY: on the window's own thread.
    unsafe {
        let before = with(|i| i.before.take()).flatten();
        let style = GetWindowLongPtrW(window, GWL_STYLE);
        let frame = WS_OVERLAPPEDWINDOW.0 as isize;
        if let Some(before) = before {
            SetWindowLongPtrW(window, GWL_STYLE, style | frame);
            let _ = SetWindowPlacement(window, &before);
            let same = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED;
            let _ = SetWindowPos(window, None, 0, 0, 0, 0, same);
        } else {
            let mut before = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            let _ = GetWindowPlacement(window, &mut before);
            let mut screen = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let which = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
            if !GetMonitorInfoW(which, &mut screen).as_bool() {
                return;
            }
            with(|i| i.before = Some(before));
            SetWindowLongPtrW(window, GWL_STYLE, style & !frame);
            let r = screen.rcMonitor;
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let how = SWP_NOOWNERZORDER | SWP_FRAMECHANGED;
            let _ = SetWindowPos(window, Some(HWND_TOP), r.left, r.top, w, h, how);
        }
        with(Inner::measure);
        with(Inner::watch);
    }
}
extern "system" fn answer(window: HWND, what: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let low = |x: isize| i32::from(x as u16 as i16);
    let (x, y) = (low(l.0), low(l.0 >> 16));
    // SAFETY: messages of the window's own thread, read as Windows documents them.
    unsafe {
        match what {
            WM_INPUT => {
                let mut input = RAWINPUT::default();
                let (mut len, head) = (size_of::<RAWINPUT>() as u32, size_of::<RAWINPUTHEADER>());
                let to = Some((&raw mut input).cast());
                let from = HRAWINPUT(l.0 as *mut _);
                if GetRawInputData(from, RID_INPUT, to, &mut len, head as u32) != u32::MAX {
                    with(|i| i.raw(&input));
                }
            }
            WM_MOUSEMOVE => {
                with(|i| i.at(x, y));
                return LRESULT(0);
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN
            | WM_MBUTTONUP | WM_XBUTTONDOWN | WM_XBUTTONUP => {
                let (button, down) = match what {
                    WM_LBUTTONDOWN => (0, true),
                    WM_LBUTTONUP => (0, false),
                    WM_RBUTTONDOWN => (1, true),
                    WM_RBUTTONUP => (1, false),
                    WM_MBUTTONDOWN => (2, true),
                    WM_MBUTTONUP => (2, false),
                    other => (2 + (w.0 >> 16 & 3) as u8, other == WM_XBUTTONDOWN),
                };
                with(|i| {
                    i.at(x, y);
                    i.button(button, down);
                });
                return LRESULT(0);
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let by = low((w.0 >> 16) as isize);
                let (x, y) = if what == WM_MOUSEWHEEL {
                    (0, by)
                } else {
                    (by, 0)
                };
                with(|i| {
                    (i.did)(Did::Wheel { x, y });
                    i.moved = true;
                });
                return LRESULT(0);
            }
            // Keys come above. Here they would only make Windows beep or open a menu.
            WM_KEYDOWN | WM_KEYUP | WM_CHAR | WM_SYSCHAR | WM_SYSKEYUP => return LRESULT(0),
            WM_SYSKEYDOWN if w.0 as u16 != VK_F4.0 => return LRESULT(0),
            WM_SETCURSOR if l.0 as u32 & 0xFFFF == HTCLIENT => {
                with(|i| i.set());
                return LRESULT(1);
            }
            WM_SETFOCUS => {
                with(Inner::came);
            }
            WM_KILLFOCUS => {
                with(Inner::leave);
            }
            WM_SIZE | WM_MOVE => {
                with(Inner::measure);
            }
            WM_DROPFILES => {
                let files = files_of(HDROP(w.0 as *mut _));
                with(|i| guard(&i.shared.dropped).extend(files));
                return LRESULT(0);
            }
            WM_SYSCOMMAND if w.0 == FILL => {
                fill(window);
                return LRESULT(0);
            }
            LOOK => {
                // Not from inside, as Windows calls this window for it.
                let title = with(|i| guard(&i.shared.wish).title.take()).flatten();
                if let Some(title) = title {
                    let _ = SetWindowTextW(window, &HSTRING::from(title));
                }
                with(Inner::look);
                return LRESULT(0);
            }
            CLOSE => {
                let _ = DestroyWindow(window);
                return LRESULT(0);
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(window, what, w, l)
    }
}
/// What was dropped. Windows needs it back.
unsafe fn files_of(drop: HDROP) -> Vec<PathBuf> {
    // SAFETY: Windows gave it with the message, and it is given back once.
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, None);
        let all = (0..count).filter_map(|i| {
            let mut name = vec![0; DragQueryFileW(drop, i, None) as usize + 1];
            let long = DragQueryFileW(drop, i, Some(&mut name)) as usize;
            let name = std::ffi::OsString::from_wide(name.get(..long)?);
            (long > 0).then(|| name.into())
        });
        let all = all.collect();
        DragFinish(drop);
        all
    }
}
/// A pointer of Windows from a shape, so that Windows itself draws it.
fn cursor(s: &Shape) -> Option<HCURSOR> {
    let (w, h) = (usize::from(s.w), usize::from(s.h));
    if w == 0 || h == 0 || w > 256 || h > 256 || s.rgba.len() != w * h * 4 {
        return None;
    }
    let bgra: Vec<u8> = (s.rgba.as_chunks::<4>().0.iter())
        .flat_map(|p| [p[2], p[1], p[0], p[3]])
        .collect();
    // SAFETY: the bytes are as many as the sizes say. Both pictures are copied by
    // Windows and deleted here.
    unsafe {
        let (wide, high) = (w as i32, h as i32);
        let color = CreateBitmap(wide, high, 1, 32, Some(bgra.as_ptr().cast()));
        let clear = vec![0u8; w.div_ceil(16) * 2 * h];
        let mask = CreateBitmap(wide, high, 1, 1, Some(clear.as_ptr().cast()));
        let about = ICONINFO {
            fIcon: false.into(),
            xHotspot: s.x.into(),
            yHotspot: s.y.into(),
            hbmMask: mask,
            hbmColor: color,
        };
        let made = CreateIconIndirect(&about);
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        made.ok().map(|i| HCURSOR(i.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_is_in_the_middle_and_as_large_as_fits() {
        let at = |w, p| {
            let r = place(w, p);
            (r.left, r.top, r.right, r.bottom)
        };
        assert_eq!(at((1920, 1080), (1920, 1080)), (0, 0, 1920, 1080));
        assert_eq!(at((1920, 1080), (2560, 1440)), (0, 0, 1920, 1080));
        assert_eq!(at((1920, 1200), (1920, 1080)), (0, 60, 1920, 1140));
        assert_eq!(at((3840, 1080), (1920, 1080)), (960, 0, 2880, 1080));
        assert_eq!(at((1100, 619), (1920, 1080)), (0, 0, 1100, 619));
        // Minimized.
        let r = place((0, 0), (1920, 1080));
        assert!(r.left >= 0 && r.top >= 0);
    }
    #[test]
    fn a_key_is_known_by_what_the_keyboard_says() {
        let (none, second, third) = ((false, false), (true, false), (false, true));
        for (code, set, key, is) in [
            (0x1E, none, 0x41, Some(0x04)),
            (0x4D, second, VK_RIGHT.0, Some(0x4F)),
            // Pause, of which the second part must not be Num Lock.
            (0x1D, third, VK_PAUSE.0, Some(0x48)),
            (0x45, none, 0xFF, None),
            (0x45, none, VK_NUMLOCK.0, Some(0x53)),
            // Print Screen, with Alt, and the shift that comes with it.
            (0x37, second, VK_SNAPSHOT.0, Some(0x46)),
            (0x54, none, VK_SNAPSHOT.0, Some(0x46)),
            (0x2A, second, 0xFF, None),
        ] {
            assert_eq!(place_of(code, set, key), is, "{code:#x} {set:?}");
        }
    }
    #[test]
    fn a_shape_from_elsewhere_is_only_taken_if_it_fits() {
        let mut s = Shape {
            w: 32,
            h: 32,
            x: 1,
            y: 2,
            rgba: vec![200; 32 * 32 * 4],
        };
        let made = cursor(&s).expect("a pointer");
        // SAFETY: made just now.
        unsafe { DestroyCursor(made).unwrap() };
        s.rgba.pop();
        assert!(cursor(&s).is_none());
        (s.w, s.h) = (60_000, 60_000);
        assert!(cursor(&s).is_none());
    }
}
