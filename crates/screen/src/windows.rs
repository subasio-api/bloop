//! Windows. The picture comes from DXGI Desktop Duplication, which copies the
//! whole monitor: only the part with the window is taken from it, and whatever
//! lies over the window is blacked out before anything else sees it.
//!
//! H.264 comes from Media Foundation, which offers the graphics card's own
//! encoder. NVIDIA's (NVENC) is taken first, then any other in hardware, then the
//! one in software that every Windows has.
use crate::*;
use ::windows::{
    Win32::{
        Foundation::*,
        Graphics::{Direct3D::*, Direct3D11::*, Dwm::*, Dxgi::Common::*, Dxgi::*, Gdi::*},
        Media::MediaFoundation::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    core::{BOOL, Interface, PWSTR, Result},
};
use std::{
    collections::HashSet,
    ffi::c_void,
    mem::{ManuallyDrop, size_of},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc,
    },
    thread::JoinHandle,
};

pub struct Pc;

fn handle(id: u32) -> HWND {
    // Windows keeps to 32 bits for these on every system.
    HWND(id as i32 as isize as *mut c_void)
}
/// What one sees of it, without the invisible border.
fn bounds(window: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    let size = size_of::<RECT>() as u32;
    // SAFETY: writes one RECT into `r`.
    unsafe {
        DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut r).cast(),
            size,
        )
    }
    .ok()?;
    (r.right > r.left && r.bottom > r.top).then_some(r)
}
fn on_screen(window: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: a window that is gone only makes these fail; one u32 is written.
    unsafe {
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() && cloaked == 0
    }
}
fn describe(window: HWND) -> Option<Window> {
    let place = bounds(window)?;
    let mut title = [0u16; 512];
    let mut pid = 0;
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    // SAFETY: every buffer is passed with its length, and the process is closed.
    let title = unsafe {
        let n = GetWindowTextW(window, &mut title);
        GetWindowThreadProcessId(window, Some(&mut pid));
        if let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let to = PWSTR(path.as_mut_ptr());
            if QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, to, &mut len).is_err() {
                len = 0;
            }
            let _ = CloseHandle(process);
        } else {
            len = 0;
        }
        String::from_utf16_lossy(&title[..n.max(0) as usize])
    };
    let path = String::from_utf16_lossy(&path[..len as usize]);
    let program = path.rsplit('\\').next().unwrap_or_default().to_owned();
    let app = program.strip_suffix(".exe").unwrap_or(&program).to_owned();
    Some(Window {
        id: window.0 as isize as u32,
        app,
        program,
        title,
        place: [
            place.left,
            place.top,
            place.right - place.left,
            place.bottom - place.top,
        ],
        pid,
    })
}
/// The windows on the screen, the front one first.
fn every() -> Vec<HWND> {
    extern "system" fn each(window: HWND, to: LPARAM) -> BOOL {
        if on_screen(window) {
            // SAFETY: `to` is the list below, on this same thread.
            unsafe { (*(to.0 as *mut Vec<HWND>)).push(window) };
        }
        true.into()
    }
    let mut all: Vec<HWND> = vec![];
    // SAFETY: see above.
    let _ = unsafe { EnumWindows(Some(each), LPARAM((&raw mut all) as isize)) };
    all
}
impl Eyes for Pc {
    fn windows(&self) -> std::result::Result<Vec<Window>, Blind> {
        Ok((every().into_iter().filter_map(describe))
            .filter(|w| !w.title.is_empty() && w.place[2] >= 60 && w.place[3] >= 40)
            .collect())
    }
    fn window(&self, id: u32) -> Option<Window> {
        // SAFETY: only asks whether there is one.
        (unsafe { IsWindow(Some(handle(id))) }.as_bool()).then(|| describe(handle(id)))?
    }
    fn open(&self, id: u32, most: (usize, usize)) -> std::result::Result<Box<dyn Source>, Blind> {
        let window = handle(id);
        if bounds(window).is_none() {
            return Err(Blind::Gone);
        }
        let monitor = Monitor::with(window).map_err(|_| Blind::Failed)?;
        Ok(Box::new(Copied {
            window,
            most,
            monitor: Some(monitor),
            failed: 0,
        }))
    }
    fn encoder(&self, w: usize, h: usize) -> std::result::Result<Box<dyn Encoder>, Blind> {
        let mut e = Mf {
            w,
            h,
            kbps: 0,
            made: None,
            n: 0,
        };
        // Now rather than at the first picture, to know whether there is one.
        e.make(3000).map_err(|_| Blind::Failed)?;
        Ok(Box::new(e))
    }
}

struct Monitor {
    which: HMONITOR,
    place: RECT,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    copies: IDXGIOutputDuplication,
}
impl Monitor {
    fn with(window: HWND) -> Result<Self> {
        // SAFETY: plain COM calls; every object is released when dropped.
        unsafe {
            let which = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
            let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
            for a in 0.. {
                let adapter = factory.EnumAdapters1(a)?;
                for o in 0.. {
                    let Ok(output) = adapter.EnumOutputs(o) else {
                        break;
                    };
                    let about = output.GetDesc()?;
                    if about.Monitor != which {
                        continue;
                    }
                    if ![DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED]
                        .contains(&about.Rotation)
                    {
                        return Err(E_NOTIMPL.into());
                    }
                    let (mut device, mut context) = (None, None);
                    D3D11CreateDevice(
                        &adapter,
                        D3D_DRIVER_TYPE_UNKNOWN,
                        HMODULE::default(),
                        D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                        None,
                        D3D11_SDK_VERSION,
                        Some(&mut device),
                        None,
                        Some(&mut context),
                    )?;
                    let (Some(device), Some(context)) = (device, context) else {
                        return Err(E_FAIL.into());
                    };
                    let copies = output.cast::<IDXGIOutput1>()?.DuplicateOutput(&device)?;
                    return Ok(Self {
                        which,
                        place: about.DesktopCoordinates,
                        device,
                        context,
                        copies,
                    });
                }
            }
        }
        Err(E_FAIL.into())
    }
    /// The part of the monitor at `at`. `None` when nothing changed in time.
    fn copy(&self, at: RECT, most: Duration) -> Result<Option<Frame>> {
        // SAFETY: plain COM calls. The mapped memory is read while it is mapped,
        // line by line, each as long as the texture is wide.
        unsafe {
            let (mut about, mut now) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
            match self
                .copies
                .AcquireNextFrame(most.as_millis() as u32, &mut about, &mut now)
            {
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
                other => other?,
            }
            let taken = (|| {
                let Some(now) = now else { return Ok(None) };
                let now: ID3D11Texture2D = now.cast()?;
                let mut like = D3D11_TEXTURE2D_DESC::default();
                now.GetDesc(&mut like);
                if like.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
                    return Err(E_NOTIMPL.into());
                }
                let (w, h) = ((at.right - at.left) as usize, (at.bottom - at.top) as usize);
                let mut out = Frame {
                    w,
                    h,
                    bgra: vec![0; w * h * 4],
                };
                // The part of the window that is on this monitor.
                let left = (at.left - self.place.left).max(0);
                let top = (at.top - self.place.top).max(0);
                let right = (at.right - self.place.left).min(like.Width as i32);
                let bottom = (at.bottom - self.place.top).min(like.Height as i32);
                if left >= right || top >= bottom {
                    return Ok(Some(out));
                }
                like.Width = (right - left) as u32;
                like.Height = (bottom - top) as u32;
                like.MipLevels = 1;
                like.ArraySize = 1;
                like.Usage = D3D11_USAGE_STAGING;
                like.BindFlags = 0;
                like.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                like.MiscFlags = 0;
                let mut here = None;
                self.device.CreateTexture2D(&like, None, Some(&mut here))?;
                let here = here.ok_or(E_FAIL)?;
                let part = D3D11_BOX {
                    left: left as u32,
                    top: top as u32,
                    front: 0,
                    right: right as u32,
                    bottom: bottom as u32,
                    back: 1,
                };
                self.context
                    .CopySubresourceRegion(&here, 0, 0, 0, 0, &now, 0, Some(&part));
                let mut map = D3D11_MAPPED_SUBRESOURCE::default();
                self.context
                    .Map(&here, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
                let line = like.Width as usize * 4;
                let x = (left + self.place.left - at.left) as usize;
                let y = (top + self.place.top - at.top) as usize;
                for row in 0..like.Height as usize {
                    let from = map.pData.cast::<u8>().add(row * map.RowPitch as usize);
                    let to = ((y + row) * w + x) * 4;
                    out.bgra[to..to + line].copy_from_slice(std::slice::from_raw_parts(from, line));
                }
                self.context.Unmap(&here, 0);
                Ok(Some(out))
            })();
            let _ = self.copies.ReleaseFrame();
            taken
        }
    }
}
/// What lies over a window, or `None` when the window is not on the screen.
fn above(window: HWND) -> Option<Vec<RECT>> {
    let all = every();
    let at = all.iter().position(|w| *w == window)?;
    Some(all[..at].iter().filter_map(|w| bounds(*w)).collect())
}
struct Copied {
    window: HWND,
    most: (usize, usize),
    monitor: Option<Monitor>,
    failed: u32,
}
// SAFETY: used by one thread at a time. The device was made free-threaded, and
// the window is only a number.
unsafe impl Send for Copied {}
impl Source for Copied {
    fn next(&mut self, most: Duration) -> Seen {
        // SAFETY: only asks.
        if !unsafe { IsWindow(Some(self.window)) }.as_bool() {
            return Seen::Gone;
        }
        let (Some(at), Some(over)) = (bounds(self.window), above(self.window)) else {
            // Minimized. It may come back.
            std::thread::sleep(most);
            return Seen::Same;
        };
        // SAFETY: only asks.
        let which = unsafe { MonitorFromWindow(self.window, MONITOR_DEFAULTTONEAREST) };
        if self.monitor.as_ref().is_none_or(|m| m.which != which) {
            self.monitor = None;
            match Monitor::with(self.window) {
                Ok(m) => (self.monitor, self.failed) = (Some(m), 0),
                // Also while the screen is locked, or a program has it alone.
                Err(_) if self.failed < 200 => {
                    self.failed += 1;
                    std::thread::sleep(Duration::from_millis(50));
                    return Seen::Same;
                }
                Err(_) => return Seen::Gone,
            }
        }
        let Some(monitor) = &self.monitor else {
            return Seen::Same;
        };
        match monitor.copy(at, most) {
            Ok(None) => Seen::Same,
            // Lost, as after a change of the monitor's size. Made again.
            Err(_) => {
                self.monitor = None;
                Seen::Same
            }
            Ok(Some(mut frame)) => {
                // If anything moved while it was copied, nobody can say what is
                // in it. The next one will do.
                if bounds(self.window) != Some(at) || above(self.window).as_ref() != Some(&over) {
                    return Seen::Same;
                }
                for r in over {
                    let cover = [
                        r.left - at.left,
                        r.top - at.top,
                        r.right - at.left,
                        r.bottom - at.top,
                    ];
                    crate::pixels::black(&mut frame, cover);
                }
                Seen::New(crate::pixels::fit(frame, self.most))
            }
        }
    }
}

/// Media Foundation, as long as anything uses it.
struct Started;
impl Started {
    fn new() -> Result<Self> {
        // SAFETY: may be called on any thread and any number of times.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        }
        Ok(Started)
    }
}
impl Drop for Started {
    fn drop(&mut self) {
        // SAFETY: once for each start.
        let _ = unsafe { MFShutdown() };
    }
}
struct Made {
    e: IMFTransform,
    /// There while the encoder works by itself, as those in hardware do.
    events: Option<IMFMediaEventGenerator>,
    /// The encoder brings its own memory for what it gives.
    gives: bool,
    size: u32,
    /// Pictures it took and did not ask for yet.
    asked: u32,
    _started: Started,
}
struct Mf {
    w: usize,
    h: usize,
    kbps: u32,
    made: Option<Made>,
    n: i64,
}
// SAFETY: used by one thread at a time; Media Foundation's objects are free-threaded.
unsafe impl Send for Mf {}

const NVIDIA: &str = "VEN_10DE";
/// The encoders there are, the best first.
fn encoders() -> Result<Vec<IMFActivate>> {
    let info = |sub| MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: sub,
    };
    let (from, to) = (info(MFVideoFormat_NV12), info(MFVideoFormat_H264));
    let find = |flags: MFT_ENUM_FLAG| -> Result<Vec<IMFActivate>> {
        let (mut list, mut n) = (std::ptr::null_mut(), 0);
        // SAFETY: the list has `n` entries that are ours, each is taken out
        // once, and then its memory is freed.
        unsafe {
            let sorted = flags | MFT_ENUM_FLAG_SORTANDFILTER;
            MFTEnumEx(
                MFT_CATEGORY_VIDEO_ENCODER,
                sorted,
                Some(&from),
                Some(&to),
                &mut list,
                &mut n,
            )?;
            let all = (0..n as usize).filter_map(|i| list.add(i).read()).collect();
            CoTaskMemFree(Some(list.cast()));
            Ok(all)
        }
    };
    let vendor = |a: &IMFActivate| {
        let mut name = [0u16; 32];
        // SAFETY: the buffer is passed with its length.
        let ok = unsafe { a.GetString(&MFT_ENUM_HARDWARE_VENDOR_ID_Attribute, &mut name, None) };
        ok.is_ok() && String::from_utf16_lossy(&name).starts_with(NVIDIA)
    };
    let mut all = find(MFT_ENUM_FLAG_HARDWARE).unwrap_or_default();
    all.sort_by_key(|a| !vendor(a));
    all.extend(find(MFT_ENUM_FLAG_SYNCMFT)?);
    Ok(all)
}
impl Mf {
    fn make(&mut self, kbps: u32) -> Result<()> {
        self.made = None;
        let started = Started::new()?;
        let mut last = E_FAIL.into();
        for one in encoders()? {
            match self.try_make(&one, kbps) {
                Ok((e, events, gives, size)) => {
                    self.made = Some(Made {
                        e,
                        events,
                        gives,
                        size,
                        asked: 0,
                        _started: started,
                    });
                    self.kbps = kbps;
                    return Ok(());
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    }
    fn try_make(
        &self,
        one: &IMFActivate,
        kbps: u32,
    ) -> Result<(IMFTransform, Option<IMFMediaEventGenerator>, bool, u32)> {
        let two = |a: usize, b: usize| (a as u64) << 32 | b as u64;
        // SAFETY: plain COM calls with values of the types they want.
        unsafe {
            let e: IMFTransform = one.ActivateObject()?;
            let mut by_itself = false;
            if let Ok(a) = e.GetAttributes() {
                by_itself = a.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) == 1;
                if by_itself {
                    a.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
                }
                let _ = a.SetUINT32(&MF_LOW_LATENCY, 1);
            }
            let kind = |sub: &::windows::core::GUID| -> Result<IMFMediaType> {
                let t = MFCreateMediaType()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                t.SetGUID(&MF_MT_SUBTYPE, sub)?;
                t.SetUINT64(&MF_MT_FRAME_SIZE, two(self.w, self.h))?;
                t.SetUINT64(&MF_MT_FRAME_RATE, two(30, 1))?;
                t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, two(1, 1))?;
                t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
                t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
                Ok(t)
            };
            let to = kind(&MFVideoFormat_H264)?;
            to.SetUINT32(&MF_MT_AVG_BITRATE, kbps.saturating_mul(1000))?;
            to.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
            // Only at the beginning; see `encode`.
            to.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, 1 << 20)?;
            e.SetOutputType(0, &to, 0)?;
            e.SetInputType(0, &kind(&MFVideoFormat_NV12)?, 0)?;
            let about = e.GetOutputStreamInfo(0)?;
            let own =
                MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0;
            e.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            e.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            let events = by_itself.then(|| e.cast()).transpose()?;
            let size = about.cbSize.max((self.w * self.h) as u32);
            Ok((e, events, about.dwFlags & own as u32 != 0, size))
        }
    }
    fn put(&mut self, f: &Frame) -> Result<Vec<u8>> {
        let nv12 = crate::pixels::nv12(f);
        self.n += 1;
        let at = self.n * 333_333;
        let made = self.made.as_mut().ok_or(E_FAIL)?;
        // SAFETY: the memory is as long as asked for and is filled while locked.
        unsafe {
            let sample = MFCreateSample()?;
            let buffer = MFCreateMemoryBuffer(nv12.len() as u32)?;
            let mut to = std::ptr::null_mut();
            buffer.Lock(&mut to, None, None)?;
            std::ptr::copy_nonoverlapping(nv12.as_ptr(), to, nv12.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(nv12.len() as u32)?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(at)?;
            sample.SetSampleDuration(333_333)?;
            let Some(events) = made.events.clone() else {
                made.e.ProcessInput(0, &sample, 0)?;
                return made.get();
            };
            let (mut given, until) = (false, Instant::now() + Duration::from_millis(150));
            loop {
                if !given && made.asked > 0 {
                    made.asked -= 1;
                    made.e.ProcessInput(0, &sample, 0)?;
                    given = true;
                }
                match events.GetEvent(MF_EVENT_FLAG_NO_WAIT) {
                    Ok(event) => match MF_EVENT_TYPE(event.GetType()? as i32) {
                        kind if kind == METransformNeedInput => made.asked += 1,
                        kind if kind == METransformHaveOutput => return made.get(),
                        _ => {}
                    },
                    Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => {
                        if Instant::now() > until {
                            return Err(E_FAIL.into());
                        }
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    Err(e) => return Err(e),
                }
            }
        }
    }
}
impl Made {
    fn get(&mut self) -> Result<Vec<u8>> {
        // SAFETY: what comes out is released below, whether it is ours or the
        // encoder's. The bytes are copied while they are locked.
        unsafe {
            let mut sample = None;
            if !self.gives {
                let mine = MFCreateSample()?;
                mine.AddBuffer(&MFCreateMemoryBuffer(self.size)?)?;
                sample = Some(mine);
            }
            let mut out = [MFT_OUTPUT_DATA_BUFFER {
                pSample: ManuallyDrop::new(sample),
                ..Default::default()
            }];
            let mut status = 0;
            let ok = self.e.ProcessOutput(0, &mut out, &mut status);
            let [mut out] = out;
            let sample = ManuallyDrop::take(&mut out.pSample);
            drop(ManuallyDrop::take(&mut out.pEvents));
            ok?;
            let buffer = sample.ok_or(E_FAIL)?.ConvertToContiguousBuffer()?;
            let (mut from, mut len) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut from, None, Some(&mut len))?;
            let bytes = std::slice::from_raw_parts(from, len as usize).to_vec();
            buffer.Unlock()?;
            Ok(bytes)
        }
    }
    /// What a decoder needs first, for an encoder that does not say it itself.
    fn head(&self) -> Vec<u8> {
        let mut bytes = vec![0; 1024];
        let mut len = 0;
        // SAFETY: the buffer is passed with its length.
        let ok = unsafe {
            (self.e.GetOutputCurrentType(0))
                .and_then(|t| t.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut bytes, Some(&mut len)))
        };
        bytes.truncate(if ok.is_ok() { len as usize } else { 0 });
        bytes
    }
}
impl Encoder for Mf {
    fn encode(&mut self, f: &Frame, anew: bool, kbps: u32) -> Option<Encoded> {
        if (f.w, f.h) != (self.w, self.h) || f.bgra.len() != f.w * f.h * 4 {
            return None;
        }
        // A new encoder begins anew by itself. Not every one can be told to, or
        // to change how much it writes.
        let far = kbps > self.kbps * 3 / 2 || kbps < self.kbps * 2 / 3;
        if anew && self.n > 0 || far || self.made.is_none() {
            self.make(kbps).ok()?;
        }
        let bytes = match self.put(f) {
            Ok(bytes) => bytes,
            Err(_) => {
                self.made = None;
                return None;
            }
        };
        let kinds = crate::pixels::kinds(&bytes);
        let anew = kinds.contains(&5);
        let bytes = match anew && !kinds.contains(&7) {
            true => [self.made.as_ref()?.head(), bytes].concat(),
            false => bytes,
        };
        Some(Encoded { anew, bytes })
    }
}

/// When the person at this computer did something, in ms since `START`, plus 1.
static PERSON: AtomicU64 = AtomicU64::new(0);
static START: OnceLock<Instant> = OnceLock::new();
fn noticed() {
    let ms = START.get_or_init(Instant::now).elapsed().as_millis() as u64;
    PERSON.store(ms + 1, Relaxed);
}
extern "system" fn mouse(code: i32, what: WPARAM, about: LPARAM) -> LRESULT {
    // SAFETY: for this code Windows gives one of these. What programs make
    // is marked by Windows itself.
    unsafe {
        if code == HC_ACTION as i32
            && (*(about.0 as *const MSLLHOOKSTRUCT)).flags & LLMHF_INJECTED == 0
        {
            noticed();
        }
        CallNextHookEx(None, code, what, about)
    }
}
extern "system" fn keyboard(code: i32, what: WPARAM, about: LPARAM) -> LRESULT {
    // SAFETY: as above.
    unsafe {
        if code == HC_ACTION as i32
            && !(*(about.0 as *const KBDLLHOOKSTRUCT))
                .flags
                .contains(LLKHF_INJECTED)
        {
            noticed();
        }
        CallNextHookEx(None, code, what, about)
    }
}
struct Hand {
    thread: Option<JoinHandle<()>>,
    id: u32,
    right: Option<bool>,
    keys: HashSet<u16>,
}
/// One at a time, as the mouse is one.
static ONE: Mutex<bool> = Mutex::new(false);
/// COM on this thread for as long as this is there.
struct Com(bool);
impl Com {
    fn begin() -> Com {
        // SAFETY: undone once below, on this same thread, if it was done.
        Com(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: see above.
            unsafe { CoUninitialize() };
        }
    }
}
/// Reads through UI Automation. It only ever reads: nothing here sets a
/// value or presses something, and every handle is gone afterwards.
impl tree::Reader for Pc {
    fn read(&self, window: &Window) -> std::result::Result<Vec<tree::Raw>, Blind> {
        let _com = Com::begin();
        let mut out = vec![];
        // SAFETY: COM is there until all of these are dropped, before `_com`.
        unsafe {
            if !IsWindow(Some(handle(window.id))).as_bool() {
                return Err(Blind::Gone);
            }
            let mut read = || -> Result<()> {
                let all: IUIAutomation =
                    CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
                if let Ok(timed) = all.cast::<IUIAutomation2>() {
                    let _ = timed.SetConnectionTimeout(1000);
                    let _ = timed.SetTransactionTimeout(1000);
                }
                let cache = all.CreateCacheRequest()?;
                for what in [
                    UIA_NamePropertyId,
                    UIA_ControlTypePropertyId,
                    UIA_BoundingRectanglePropertyId,
                    UIA_IsEnabledPropertyId,
                    UIA_IsPasswordPropertyId,
                    UIA_IsOffscreenPropertyId,
                ] {
                    cache.AddProperty(what)?;
                }
                let walker = all.ControlViewWalker()?;
                let top = all.ElementFromHandleBuildCache(handle(window.id), &cache)?;
                let until = Instant::now() + Duration::from_secs(4);
                gather(&walker, &cache, &top, 0, &mut out, until);
                Ok(())
            };
            read().map_err(|_| Blind::Failed)?;
        }
        Ok(out)
    }
}
/// SAFETY: only while COM is there on this thread.
unsafe fn gather(
    walker: &IUIAutomationTreeWalker,
    cache: &IUIAutomationCacheRequest,
    e: &IUIAutomationElement,
    depth: u16,
    out: &mut Vec<tree::Raw>,
    until: Instant,
) {
    if depth > 60 || out.len() >= tree::MOST || Instant::now() > until {
        return;
    }
    // SAFETY: as promised above.
    unsafe {
        // What was scrolled away is not on the screen. What it is in may still
        // say so while its parts are there.
        let away = e.CachedIsOffscreen().is_ok_and(|b| b.as_bool());
        // Not knowing counts as a password.
        let secret =
            e.CachedIsPassword().is_ok_and(|b| b.as_bool()) || e.CachedIsPassword().is_err();
        if !away {
            let r = e.CachedBoundingRectangle().unwrap_or_default();
            // Asked for only now, so that a password is never even read.
            let value = match secret {
                true => String::new(),
                false => (e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId))
                    .and_then(|v| v.CurrentValue())
                    .map(|v| v.to_string().chars().take(2000).collect())
                    .unwrap_or_default(),
            };
            out.push(tree::Raw {
                depth,
                role: e.CachedControlType().unwrap_or_default().0.to_string(),
                name: (e.CachedName().unwrap_or_default().to_string())
                    .chars()
                    .take(2000)
                    .collect(),
                value,
                place: [r.left, r.top, r.right - r.left, r.bottom - r.top],
                enabled: e.CachedIsEnabled().is_ok_and(|b| b.as_bool()),
                secret,
            });
        }
        if secret {
            return;
        }
        let mut next = walker.GetFirstChildElementBuildCache(e, cache).ok();
        while let Some(child) = next {
            gather(walker, cache, &child, depth + 1, out, until);
            if out.len() >= tree::MOST || Instant::now() > until {
                return;
            }
            next = walker.GetNextSiblingElementBuildCache(&child, cache).ok();
        }
    }
}

impl Hands for Pc {
    fn begin(&self) -> std::result::Result<Box<dyn Grip>, Blind> {
        let mut one = ONE.lock().map_err(|_| Blind::Failed)?;
        if *one {
            return Err(Blind::Failed);
        }
        let (tell, told) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            // SAFETY: the hooks belong to this thread, which hears their
            // messages until it is told to end, and takes them away.
            unsafe {
                let me = GetModuleHandleW(None).ok().map(|m| HINSTANCE(m.0));
                let a = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), me, 0);
                let b = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), me, 0);
                let mut m = MSG::default();
                // Makes the queue, so that the end can be told.
                let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE);
                let both = a.is_ok() && b.is_ok();
                let _ = tell.send((both, GetCurrentThreadId()));
                while both && GetMessageW(&mut m, None, 0, 0).0 > 0 {}
                for hook in [a, b].into_iter().flatten() {
                    let _ = UnhookWindowsHookEx(hook);
                }
            }
        });
        match told.recv() {
            Ok((true, id)) => {
                *one = true;
                PERSON.store(0, Relaxed);
                Ok(Box::new(Hand {
                    thread: Some(thread),
                    id,
                    right: None,
                    keys: HashSet::new(),
                }))
            }
            _ => Err(Blind::Failed),
        }
    }
}
fn virtual_key(key: Key) -> VIRTUAL_KEY {
    match key {
        Key::Enter => VK_RETURN,
        Key::Tab => VK_TAB,
        Key::Escape => VK_ESCAPE,
        Key::Backspace => VK_BACK,
        Key::Delete => VK_DELETE,
        Key::Left => VK_LEFT,
        Key::Right => VK_RIGHT,
        Key::Up => VK_UP,
        Key::Down => VK_DOWN,
        Key::Home => VK_HOME,
        Key::End => VK_END,
        Key::PageUp => VK_PRIOR,
        Key::PageDown => VK_NEXT,
        Key::A => VK_A,
        Key::C => VK_C,
        Key::S => VK_S,
        Key::V => VK_V,
        Key::X => VK_X,
        Key::Z => VK_Z,
    }
}
fn send(all: &[INPUT]) -> bool {
    // SAFETY: the list is passed with the size of its entries.
    unsafe { SendInput(all, size_of::<INPUT>() as i32) as usize == all.len() }
}
fn key(vk: VIRTUAL_KEY, unit: u16, more: KEYBD_EVENT_FLAGS, down: bool) -> INPUT {
    let up = if down {
        KEYBD_EVENT_FLAGS(0)
    } else {
        KEYEVENTF_KEYUP
    };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: unit,
                dwFlags: more | up,
                ..Default::default()
            },
        },
    }
}
fn mouse_input(flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                mouseData: data as u32,
                ..Default::default()
            },
        },
    }
}
impl Hand {
    fn button(right: bool, down: bool) -> INPUT {
        let flags = match (right, down) {
            (false, true) => MOUSEEVENTF_LEFTDOWN,
            (false, false) => MOUSEEVENTF_LEFTUP,
            (true, true) => MOUSEEVENTF_RIGHTDOWN,
            (true, false) => MOUSEEVENTF_RIGHTUP,
        };
        mouse_input(flags, 0)
    }
}
impl Grip for Hand {
    fn person(&self) -> Option<Instant> {
        let ms = PERSON.load(Relaxed).checked_sub(1)?;
        Some(*START.get()? + Duration::from_millis(ms))
    }
    fn touch(&mut self, window: &Window, touch: &Touch) -> Done {
        let target = handle(window.id);
        let letting_go = matches!(
            touch,
            Touch::Press { down: false, .. } | Touch::Key { down: false, .. }
        );
        // SAFETY: these ask about windows and move the pointer.
        unsafe {
            let there = match touch {
                Touch::Move { x, y } | Touch::Press { x, y, .. } | Touch::Scroll { x, y, .. } => {
                    let (x, y) = on_desktop(window.place, *x, *y);
                    let under = GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT);
                    let ok = under == target;
                    if ok && SetCursorPos(x, y).is_err() {
                        return Done::Failed;
                    }
                    ok
                }
                _ => GetForegroundWindow() == target,
            };
            if !there && !letting_go {
                let _ = SetForegroundWindow(target);
                return Done::NotInFront;
            }
        }
        let ok = match touch {
            // Moving the pointer by hand tells nobody. This does.
            Touch::Move { .. } => send(&[mouse_input(MOUSEEVENTF_MOVE, 0)]),
            Touch::Press {
                down: true, right, ..
            } => {
                self.let_go();
                self.right = Some(*right);
                send(&[Self::button(*right, true)])
            }
            Touch::Press { .. } => self
                .right
                .take()
                .is_none_or(|r| send(&[Self::button(r, false)])),
            Touch::Scroll { dx, dy, .. } => send(&[
                mouse_input(MOUSEEVENTF_WHEEL, i32::from(*dy)),
                mouse_input(MOUSEEVENTF_HWHEEL, -i32::from(*dx)),
            ]),
            Touch::Text { text } => {
                let one =
                    |unit| [true, false].map(|d| key(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE, d));
                send(&text.encode_utf16().flat_map(one).collect::<Vec<_>>())
            }
            Touch::Key { key: k, down, with } => {
                let vk = virtual_key(*k);
                if !down && !self.keys.remove(&vk.0) {
                    return Done::Yes;
                }
                let held: Vec<VIRTUAL_KEY> = [
                    (with.main, VK_CONTROL),
                    (with.shift, VK_SHIFT),
                    (with.alt, VK_MENU),
                ]
                .into_iter()
                .filter_map(|(on, vk)| on.then_some(vk))
                .collect();
                let none = KEYBD_EVENT_FLAGS(0);
                let mut all: Vec<INPUT> = vec![];
                if *down {
                    self.keys.insert(vk.0);
                    all.extend(held.iter().map(|vk| key(*vk, 0, none, true)));
                }
                all.push(key(vk, 0, none, *down));
                if *down {
                    // Not held longer than for this one key.
                    all.extend(held.iter().rev().map(|vk| key(*vk, 0, none, false)));
                }
                send(&all)
            }
        };
        if ok { Done::Yes } else { Done::Failed }
    }
    fn let_go(&mut self) {
        if let Some(right) = self.right.take() {
            send(&[Self::button(right, false)]);
        }
        for vk in std::mem::take(&mut self.keys) {
            send(&[key(VIRTUAL_KEY(vk), 0, KEYBD_EVENT_FLAGS(0), false)]);
        }
    }
}
impl Drop for Hand {
    fn drop(&mut self) {
        self.let_go();
        // SAFETY: the thread is there until it hears this.
        let _ = unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        *ONE.lock().unwrap_or_else(|e| e.into_inner()) = false;
    }
}
