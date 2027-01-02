use super::{
    turn::{Colors, Turner},
    *,
};
use crate::{Capture, Us};
use std::sync::Arc;
use windows::Win32::{Graphics::Gdi::*, UI::HiDpi::*};

/// A screen of this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub id: u32,
    pub name: String,
    /// Where it is among the others, and how large.
    pub place: RECT,
    pub refresh: u32,
    pub main: bool,
    handle: isize,
}
impl Monitor {
    pub fn size(&self) -> (u32, u32) {
        let p = self.place;
        ((p.right - p.left) as u32, (p.bottom - p.top) as u32)
    }
}
/// Without this Windows tells programs smaller sizes when things are shown larger.
pub(super) fn real_points() {
    // SAFETY: only for this thread.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}
struct Found {
    monitor: Monitor,
    adapter: IDXGIAdapter1,
    output: IDXGIOutput,
    rotation: DXGI_MODE_ROTATION,
}
fn find_all() -> Win<Vec<Found>> {
    real_points();
    let mut all = vec![];
    // SAFETY: plain calls of the system with locals as arguments.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for a in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(a) else {
                break;
            };
            for o in 0.. {
                let Ok(output) = adapter.EnumOutputs(o) else {
                    break;
                };
                let about = output.GetDesc()?;
                if !about.AttachedToDesktop.as_bool() {
                    continue;
                }
                let device = PCWSTR(about.DeviceName.as_ptr());
                let mut now = DEVMODEW {
                    dmSize: size_of::<DEVMODEW>() as u16,
                    ..Default::default()
                };
                let _ = EnumDisplaySettingsW(device, ENUM_CURRENT_SETTINGS, &mut now);
                let mut screen = DISPLAY_DEVICEW {
                    cb: size_of::<DISPLAY_DEVICEW>() as u32,
                    ..Default::default()
                };
                let _ = EnumDisplayDevicesW(device, 0, &mut screen, 0);
                let mut name = words(&screen.DeviceString);
                if name.is_empty() {
                    name = words(&about.DeviceName);
                }
                let p = about.DesktopCoordinates;
                // The number stays the same as long as the screen is plugged in there.
                let id = (about.DeviceName.iter())
                    .fold(17u32, |n, c| n.wrapping_mul(31).wrapping_add((*c).into()));
                all.push(Found {
                    monitor: Monitor {
                        id,
                        name,
                        place: p,
                        // 0 and 1 mean "as the screen likes".
                        refresh: match now.dmDisplayFrequency {
                            0 | 1 => 60,
                            n => n,
                        },
                        main: p.left == 0 && p.top == 0,
                        handle: about.Monitor.0 as isize,
                    },
                    adapter: adapter.clone(),
                    output,
                    rotation: about.Rotation,
                });
            }
        }
    }
    all.sort_by_key(|f| !f.monitor.main);
    Ok(all)
}
/// The screens of this computer, the main one first.
pub fn monitors() -> crate::Result<Vec<Monitor>> {
    let all = find_all().map_err(|e| format!("Windows names no screens: {e}"))?;
    Ok(all.into_iter().map(|f| f.monitor).collect())
}

/// How the screen is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// Desktop Duplication: says at once when there is something new.
    Duplication,
    /// Windows Graphics Capture: also where the first fails, but later.
    Capture,
}
enum Reading {
    Copies {
        copies: IDXGIOutputDuplication,
        /// A picture has to be given back before there is another.
        held: bool,
    },
    Frames(super::frames::Frames),
}
struct Room {
    picture: ID3D11Texture2D,
    to: ID3D11VideoProcessorOutputView,
    free: Arc<()>,
}
/// Pictures the encoder may still hold while the next is made.
const ROOMS: usize = 4;

/// Sees one screen, as pictures an encoder takes. All on the chip the screen hangs
/// on, without the pointer, which the viewer draws.
pub struct Eye {
    monitor: Monitor,
    by: By,
    ask: Option<By>,
    reading: Option<Reading>,
    turner: Option<Turner>,
    rooms: Vec<Room>,
    /// What was asked for, and what is made of the screen.
    most: (u32, u32),
    size: (u32, u32),
    /// The screen's own size, as it is read.
    from: (u32, u32),
    tried: Us,
    // Last, as everything above belongs to it.
    gpu: Arc<Gpu>,
}
// SAFETY: used by one thread at a time. The chip's context guards itself.
unsafe impl Send for Eye {}

/// How often it is tried again to see a screen that can't be seen now.
const AGAIN: Us = 100_000;

/// The size to send: that of the screen, or smaller, in even numbers.
pub(super) fn fit(from: (u32, u32), most: (u32, u32)) -> (u32, u32) {
    let (w, h) = (u64::from(from.0.max(1)), u64::from(from.1.max(1)));
    let (a, b) = (u64::from(most.0), u64::from(most.1));
    let (x, y) = if w <= a && h <= b {
        (w, h)
    } else if a * h <= b * w {
        (a, h * a / w)
    } else {
        (w * b / h, b)
    };
    (((x & !1).max(2)) as u32, ((y & !1).max(2)) as u32)
}
impl Eye {
    /// `most`: how large the pictures may be. A smaller screen is not made larger.
    pub fn new(id: u32, most: (u32, u32)) -> crate::Result<Self> {
        Self::with(None, id, most)
    }
    /// The same with one way of reading only.
    pub fn with(by: Option<By>, id: u32, most: (u32, u32)) -> crate::Result<Self> {
        let open = || -> Win<Self> {
            let all = find_all()?;
            let one = (all.into_iter().find(|f| f.monitor.id == id))
                .ok_or(Error::new(E_FAIL, "there is no such screen"))?;
            // SAFETY: the adapter was just found.
            let gpu = unsafe { super::open(&one.adapter, &one.adapter.GetDesc1()?)? };
            // A game that keeps the chip busy would hold the picture up otherwise.
            if let Ok(d) = gpu.device.cast::<IDXGIDevice>() {
                // SAFETY: Windows refuses it to some programs, and that is all.
                let _ = unsafe { d.SetGPUThreadPriority(7) };
            }
            let mut new = Self {
                monitor: one.monitor,
                by: By::Duplication,
                ask: by,
                reading: None,
                turner: None,
                rooms: vec![],
                most,
                size: (0, 0),
                from: (0, 0),
                tried: 0,
                gpu: Arc::new(gpu),
            };
            new.begin()?;
            Ok(new)
        };
        open().map_err(|e| format!("The screen can't be read: {}", e.message()))
    }
    pub fn gpu(&self) -> &Arc<Gpu> {
        &self.gpu
    }
    /// Of the pictures. Can change while it runs, when the screen does.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }
    pub fn monitor(&self) -> &Monitor {
        &self.monitor
    }
    pub fn by(&self) -> By {
        self.by
    }
    /// Whether there is something to see. Not while Windows asks for an
    /// administrator or is locked.
    pub fn sees(&self) -> bool {
        self.reading.is_some()
    }
    fn begin(&mut self) -> Win<()> {
        real_points();
        self.reading = None;
        let id = self.monitor.id;
        let one = (find_all()?.into_iter().find(|f| f.monitor.id == id))
            .ok_or(Error::new(E_FAIL, "the screen is gone"))?;
        let copied = match self.ask {
            Some(By::Capture) => Err(E_NOTIMPL.into()),
            _ => self.copies(&one.output),
        };
        let (reading, by) = match copied {
            Ok(copies) => {
                let held = false;
                (Reading::Copies { copies, held }, By::Duplication)
            }
            // The screen of Windows itself is up. That is over soon, and nothing else
            // could read it either.
            Err(e) if self.ask == Some(By::Duplication) || e.code() == E_ACCESSDENIED => {
                return Err(e);
            }
            Err(_) => {
                let handle = HMONITOR(one.monitor.handle as *mut _);
                let frames = super::frames::Frames::new(&self.gpu, handle)?;
                (Reading::Frames(frames), By::Capture)
            }
        };
        let from = one.monitor.size();
        let size = fit(from, self.most);
        if self.turner.is_none() || (from, size) != (self.from, self.size) {
            let on_side = [DXGI_MODE_ROTATION_ROTATE90, DXGI_MODE_ROTATION_ROTATE270];
            // Duplication gives a turned screen as it is wired, capture as it is seen.
            let turned = by == By::Duplication && on_side.contains(&one.rotation);
            let (w, h) = if turned { (from.1, from.0) } else { from };
            let turner = Turner::new(&self.gpu, (w, h), size, Colors::In)?;
            if by == By::Duplication {
                turner.rotate(one.rotation);
            }
            let all = |(w, h): (u32, u32)| RECT {
                left: 0,
                top: 0,
                right: w as i32,
                bottom: h as i32,
            };
            turner.place(all((w, h)), all(size));
            self.rooms.clear();
            for _ in 0..ROOMS {
                let bind = (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_VIDEO_ENCODER.0) as u32;
                let p = (self.gpu).picture(size.0, size.1, D3D11_USAGE_DEFAULT, bind, 0)?;
                let to = turner.target(&p.texture)?;
                self.rooms.push(Room {
                    picture: p.texture,
                    to,
                    free: Arc::new(()),
                });
            }
            self.turner = Some(turner);
        }
        (self.from, self.size) = (from, size);
        (self.monitor, self.reading, self.by) = (one.monitor, Some(reading), by);
        Ok(())
    }
    fn copies(&self, output: &IDXGIOutput) -> Win<IDXGIOutputDuplication> {
        // SAFETY: the device belongs to the adapter of the output.
        unsafe {
            // Screens with more light than usual are given with usual colors then.
            if let Ok(new) = output.cast::<IDXGIOutput5>() {
                let usual = [DXGI_FORMAT_B8G8R8A8_UNORM];
                if let Ok(c) = new.DuplicateOutput1(&self.gpu.device, 0, &usual) {
                    return Ok(c);
                }
            }
            output
                .cast::<IDXGIOutput1>()?
                .DuplicateOutput(&self.gpu.device)
        }
    }
    fn turn(&self, from: &ID3D11Texture2D) -> Win<Surface> {
        // One is always free, as whoever encodes holds one, and maybe the last.
        let room = (self.rooms.iter())
            .find(|r| Arc::strong_count(&r.free) == 1)
            .ok_or(Error::new(E_FAIL, "too many pictures are held at once"))?;
        some(self.turner.as_ref())?.turn(from, 0, &room.to)?;
        Ok(Surface {
            texture: room.picture.clone(),
            index: 0,
            _held: Some(Held::Direct(room.free.clone())),
        })
    }
    fn read(&mut self, until: Us) -> Win<Option<(Surface, Us)>> {
        loop {
            let left = until.saturating_sub(now());
            let Some(Reading::Copies { copies, held }) = &mut self.reading else {
                let Some(Reading::Frames(frames)) = &mut self.reading else {
                    return Ok(None);
                };
                let Some((picture, made)) = frames.newest(left)? else {
                    return Ok(None);
                };
                // It says when the picture is due on the screen, which can be a little
                // from now.
                return Ok(Some((self.turn(&picture)?, made.min(now()))));
            };
            let (mut about, mut picture) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
            // SAFETY: calls on objects that live here, with locals as arguments.
            unsafe {
                if std::mem::take(held) {
                    copies.ReleaseFrame()?;
                }
                let wait = left.div_ceil(1000) as u32;
                match copies.AcquireNextFrame(wait, &mut about, &mut picture) {
                    Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
                    other => other?,
                }
                *held = true;
            }
            // Only the pointer moved.
            if about.LastPresentTime == 0 {
                if now() >= until {
                    return Ok(None);
                }
                continue;
            }
            let picture: ID3D11Texture2D = some(picture)?.cast()?;
            let made = from_ticks(about.LastPresentTime);
            let done = self.turn(&picture)?;
            // Windows can go on with it, and the next comes sooner.
            if let Some(Reading::Copies { copies, held }) = &mut self.reading {
                *held = false;
                // SAFETY: as above.
                unsafe { copies.ReleaseFrame()? };
            }
            return Ok(Some((done, made)));
        }
    }
}
impl Capture for Eye {
    type Surface = Surface;
    /// Ends only with an error if the screen is gone. While it can't be seen there is
    /// just nothing new.
    fn newest(&mut self, wait: Us) -> crate::Result<Option<(Surface, Us)>> {
        let until = now() + wait;
        if self.reading.is_none() {
            let left = (self.tried + AGAIN).saturating_sub(now());
            if left > 0 {
                std::thread::sleep(std::time::Duration::from_micros(left.min(wait)));
                return Ok(None);
            }
            self.tried = now();
            if self.begin().is_err() {
                let there = monitors()?.iter().any(|m| m.id == self.monitor.id);
                return if there {
                    Ok(None)
                } else {
                    Err("The screen was unplugged or turned off.".into())
                };
            }
        }
        match self.read(until) {
            Ok(got) => Ok(got),
            // As after a change of its size, or when Windows shows a screen of its own.
            Err(_) => {
                self.reading = None;
                self.tried = 0;
                Ok(None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fit;
    #[test]
    fn pictures_keep_their_shape() {
        assert_eq!(fit((1920, 1080), (3840, 2160)), (1920, 1080));
        assert_eq!(fit((3840, 2160), (2560, 1440)), (2560, 1440));
        assert_eq!(fit((3440, 1440), (1920, 1080)), (1920, 802));
        assert_eq!(fit((1080, 1920), (1920, 1080)), (606, 1080));
        assert_eq!(fit((1367, 769), (4096, 4096)), (1366, 768));
        assert_eq!(fit((0, 0), (0, 0)), (2, 2));
    }
}
