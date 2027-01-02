use super::{raw::*, *};
use crate::{Build, Encoded, How};
use std::ffi::c_void;

type Session = *mut c_void;
type Status = i32;
type Hdl = *mut c_void;
type Param = Block<26>;

const BUSY: Status = 2;
/// Numbers of the library: "on", "off", and names of four letters.
const ON: u16 = 0x10;
const OFF: u16 = 0x20;
const fn name(n: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*n)
}
const SLOTS: u8 = 2;
/// Where the settings of the encoder are in [`Param`].
mod at {
    pub const FRAME: usize = 48;
    pub const RATE: usize = 136;
}

#[derive(Clone, Copy)]
struct Calls {
    init: unsafe extern "C" fn(*mut u8, *mut Session) -> Status,
    close: unsafe extern "C" fn(Session) -> Status,
    handle: unsafe extern "C" fn(Session, i32, Hdl) -> Status,
    allocator: unsafe extern "C" fn(Session, *mut Allocator) -> Status,
    begin: unsafe extern "C" fn(Session, *mut u8) -> Status,
    reset: unsafe extern "C" fn(Session, *mut u8) -> Status,
    param: unsafe extern "C" fn(Session, *mut u8) -> Status,
    end: unsafe extern "C" fn(Session) -> Status,
    encode: unsafe extern "C" fn(Session, *mut u8, *mut u8, *mut u8, *mut Hdl) -> Status,
    sync: unsafe extern "C" fn(Session, Hdl, u32) -> Status,
}
impl Calls {
    fn load() -> Option<Self> {
        // The first is for chips up to the tenth generation, the second for newer.
        [w!("libmfxhw64.dll"), w!("libmfx64-gen.dll")]
            .into_iter()
            .find_map(|dll| {
                let l = library(dll)?;
                // SAFETY: the types are those of Intel's header.
                unsafe {
                    Some(Self {
                        init: function(l, s!("MFXInitEx"))?,
                        close: function(l, s!("MFXClose"))?,
                        handle: function(l, s!("MFXVideoCORE_SetHandle"))?,
                        allocator: function(l, s!("MFXVideoCORE_SetFrameAllocator"))?,
                        begin: function(l, s!("MFXVideoENCODE_Init"))?,
                        reset: function(l, s!("MFXVideoENCODE_Reset"))?,
                        param: function(l, s!("MFXVideoENCODE_GetVideoParam"))?,
                        end: function(l, s!("MFXVideoENCODE_Close"))?,
                        encode: function(l, s!("MFXVideoENCODE_EncodeFrameAsync"))?,
                        sync: function(l, s!("MFXVideoCORE_SyncOperation"))?,
                    })
                }
            })
    }
}
/// Through this the library asks which texture a picture is.
#[repr(C)]
struct Allocator {
    reserved: [u32; 4],
    this: Hdl,
    alloc: unsafe extern "C" fn(Hdl, *mut u8, *mut u8) -> Status,
    lock: unsafe extern "C" fn(Hdl, Hdl, *mut u8) -> Status,
    unlock: unsafe extern "C" fn(Hdl, Hdl, *mut u8) -> Status,
    find: unsafe extern "C" fn(Hdl, Hdl, *mut [Hdl; 2]) -> Status,
    free: unsafe extern "C" fn(Hdl, *mut u8) -> Status,
}
const _: () = assert!(size_of::<Allocator>() == 64);
/// It is to make its own pictures itself.
unsafe extern "C" fn no_alloc(_: Hdl, _: *mut u8, _: *mut u8) -> Status {
    -3
}
unsafe extern "C" fn no_lock(_: Hdl, _: Hdl, _: *mut u8) -> Status {
    -3
}
unsafe extern "C" fn no_free(_: Hdl, _: *mut u8) -> Status {
    0
}
unsafe extern "C" fn find(_: Hdl, id: Hdl, to: *mut [Hdl; 2]) -> Status {
    // SAFETY: every picture is handed over with the address of such a pair, which
    // lives as long as the encoder.
    unsafe { to.write(id.cast::<[Hdl; 2]>().read()) };
    0
}

/// Intel's encoder, called directly.
pub struct QuickSync {
    calls: Calls,
    session: Session,
    // Both are known to the library by their address.
    _allocator: Box<Allocator>,
    param: Box<Param>,
    #[expect(clippy::vec_box, reason = "the library knows each by its address")]
    _more: Vec<Box<Block<64>>>,
    /// The pictures it was given, and how it knows them.
    known: Vec<(ID3D11Texture2D, Box<[Hdl; 2]>)>,
    /// For pictures whose height it doesn't take as it is.
    own: Option<Surface>,
    context: ID3D11DeviceContext,
    size: (u32, u32),
    slots: u8,
    set: (u32, u32),
    made: u32,
    most: u32,
    /// Its numbers have only 16 bits, so all of them are times this.
    times: u64,
    /// What is in it at first, and how much fits.
    buffer: (u16, u16),
    n: u32,
    /// The number of the last full picture, and of the one in each slot.
    kept: [Option<u32>; SLOTS as usize],
    room: Vec<u8>,
}
// SAFETY: used by one thread at a time.
unsafe impl Send for QuickSync {}

fn ok(status: Status, what: &str) -> Win<()> {
    // Above zero are only remarks.
    if status >= 0 {
        return Ok(());
    }
    Err(Error::new(
        E_FAIL,
        format!("Intel's encoder said {status} when asked to {what}"),
    ))
}
impl QuickSync {
    pub fn open(gpu: &Gpu, codec: Codec, w: u32, h: u32, per_second: u32, kbps: u32) -> Win<Self> {
        let id = match codec {
            Codec::H264 => name(b"AVC "),
            Codec::Hevc => name(b"HEVC"),
            Codec::Av1 => return Err(E_NOTIMPL.into()),
        };
        let calls = Calls::load().ok_or(Error::from(E_NOTIMPL))?;
        let mut session = std::ptr::null_mut();
        let mut init = Block::<10>::new();
        // Any Intel chip, through Direct3D 11, version 1.16 or newer.
        init.set(0, 0x0304i32).set(4, 16u16).set(6, 1u16);
        let mut allocator = Box::new(Allocator {
            reserved: [0; 4],
            this: std::ptr::null_mut(),
            alloc: no_alloc,
            lock: no_lock,
            unlock: no_lock,
            find,
            free: no_free,
        });
        // SAFETY: blocks as the library expects them, which outlive the calls or, as
        // the allocator, the session.
        unsafe {
            ok((calls.init)(init.ptr(), &mut session), "begin")?;
            let ready = ok(
                (calls.handle)(session, 3, gpu.device.as_raw()),
                "use this chip",
            )
            .and_then(|()| {
                ok(
                    (calls.allocator)(session, &mut *allocator),
                    "use our pictures",
                )
            });
            if let Err(e) = ready {
                (calls.close)(session);
                return Err(e);
            }
        }
        let high = h.next_multiple_of(16);
        let own = if high == h && w.is_multiple_of(16) {
            None
        } else {
            let bind = D3D11_BIND_RENDER_TARGET.0 as u32;
            Some(gpu.picture(w.next_multiple_of(16), high, D3D11_USAGE_DEFAULT, bind, 0))
        };
        let mut new = Self {
            calls,
            session,
            _allocator: allocator,
            param: Block::new(),
            _more: vec![],
            known: vec![],
            own: None,
            context: gpu.context.clone(),
            size: (w, h),
            // Its HEVC can't keep pictures.
            slots: if codec == Codec::H264 { SLOTS } else { 0 },
            set: (0, 0),
            made: per_second,
            times: 1,
            buffer: (0, 0),
            // Nobody has more, and `times` stays within five.
            most: (super::encode::most(w, h, per_second).max(kbps)).min(300_000),
            n: 0,
            kept: [None; SLOTS as usize],
            room: vec![],
        };
        // From here on `drop` closes it.
        new.own = own.transpose()?;
        new.shape(id);
        let most = new.most;
        // One picture's share of the second.
        new.times = u64::from(most.div_ceil(60_000).max(1));
        // It wants the buffer to stay the same, but counts it in parts that depend on
        // the rate: whole, halves, thirds, up to `times`. So all of them must fit.
        let fits = [1, 1, 2, 6, 12, 60][new.times as usize] / new.times;
        let share = u64::from(most / 8 / per_second.max(1)) / new.times + 1;
        let share = share.next_multiple_of(fits) as u16;
        // Less than two pictures it doesn't take.
        new.buffer = (share, share * 2);
        new.rate(most, per_second);
        // The part of the chip that does nothing else is quicker. Not every one has
        // it for everything.
        let mut last = Ok(());
        for low_power in [ON, OFF] {
            new.param.set(44, low_power);
            // SAFETY: as above.
            last = ok(
                unsafe { (calls.begin)(session, new.param.ptr()) },
                "begin with these settings",
            );
            if last.is_ok() {
                break;
            }
        }
        last?;
        let mut is = Param::new();
        // SAFETY: as above.
        ok(
            unsafe { (calls.param)(session, is.ptr()) },
            "say its settings",
        )?;
        // It fills in and rounds some, and wants to see them again just so.
        new.buffer = (is.get(138), is.get(140));
        // A large picture may not have as much as was asked for.
        new.times = u64::from(is.get::<u16>(46).max(1));
        let takes = u64::from(is.get::<u16>(144)) * new.times;
        new.most = new.most.min(takes.max(1) as u32);
        let more = (new.param.get::<u64>(192), new.param.get::<u64>(200));
        is.set(192, more.0).set(200, more.1);
        let most = usize::from(is.get::<u16>(140)) * usize::from(is.get::<u16>(46).max(1)) * 1000;
        new.room = vec![0; most.max((w * h) as usize)];
        new.param = is;
        Ok(new)
    }
    fn shape(&mut self, codec: u32) {
        let p = &mut self.param;
        // One picture at a time, from the memory of the chip.
        p.set(14, 1u16).set(186, 1u16);
        self.frame(at::FRAME);
        let p = &mut self.param;
        p.set(116, codec)
            .set(120, if codec == name(b"HEVC") { 1u16 } else { 100 });
        // As quick as it can, no pictures between others, full ones as seldom as
        // it can count.
        p.set(126, 7u16).set(128, u16::MAX).set(130, 1u16);
        p.set(
            134,
            if codec == name(b"HEVC") {
                0u16
            } else {
                u16::MAX
            },
        );
        // A steady rate. One slice. One picture to build on, and the kept ones. Its
        // HEVC can only change a rate that isn't steady.
        p.set(at::RATE, if codec == name(b"HEVC") { 2u16 } else { 1 })
            .set(146, 1u16)
            .set(148, 1 + u16::from(self.slots));
        let mut one = Block::<64>::new();
        one.set(0, name(b"CDOP")).set(4, 64u32);
        // Nothing that makes a decoder wait: no buffer model, no pauses.
        one.set(34, OFF)
            .set(38, OFF)
            .set(62, OFF)
            .set(60, OFF)
            .set(56, OFF)
            .set(54, 1 + u16::from(self.slots));
        let mut two = Block::<64>::new();
        two.set(0, name(b"CDO2"))
            .set(4, 68u32)
            .set(38, OFF)
            .set(36, 1u16);
        let mut three = Block::<64>::new();
        three.set(0, name(b"CDO3")).set(4, 512u32);
        for i in 0..8 {
            three.set(106 + i * 2, 1u16);
        }
        let mut all = vec![one, two, three];
        // The list of their addresses is a block of its own.
        let mut list = Block::<64>::new();
        for (i, b) in all.iter_mut().enumerate() {
            list.set(i * 8, b.ptr());
        }
        let n = all.len() as u16;
        self.param.set(192, list.ptr()).set(200, n);
        all.push(list);
        self._more = all;
    }
    /// What kind of pictures, at `at` of the settings.
    fn frame(&mut self, at: usize) {
        let (w, h) = self.size;
        let p = &mut self.param;
        Self::kind(p, at, w, h, self.made);
    }
    fn kind<const N: usize>(p: &mut Block<N>, at: usize, w: u32, h: u32, per_second: u32) {
        p.set(at + 32, name(b"NV12"));
        p.set(at + 36, w.next_multiple_of(16) as u16);
        p.set(at + 38, h.next_multiple_of(16) as u16);
        p.set(at + 44, w as u16).set(at + 46, h as u16);
        p.set(at + 48, per_second).set(at + 52, 1u32);
        // Whole pictures, 4:2:0.
        p.set(at + 62, 1u16).set(at + 64, 1u16);
    }
    /// Whether anything changed.
    fn rate(&mut self, kbps: u32, per_second: u32) -> bool {
        let close = kbps.abs_diff(self.set.0) < kbps / 20;
        if close && per_second == self.set.1 {
            return false;
        }
        self.set = (kbps, per_second);
        // It counts with the pictures a second it was made for.
        let share = u64::from(kbps) * u64::from(self.made) / u64::from(per_second.max(1));
        // While it runs it takes any rate up to the one it began with, and no
        // other buffer. So it begins with the highest there is any use for.
        let most = u64::from(self.most);
        let times = self.times.max(1);
        let rate = (share.min(most) / times) as u16;
        self.param
            .set(46, times as u16)
            .set(138, self.buffer.0)
            .set(140, self.buffer.1)
            .set(142, rate)
            .set(144, rate);
        true
    }
    /// The picture as the library knows it.
    fn hand(&mut self, s: &Surface) -> Hdl {
        let s = match &self.own {
            Some(own) => {
                let (w, h) = self.size;
                let part = D3D11_BOX {
                    right: w,
                    bottom: h,
                    back: 1,
                    ..Default::default()
                };
                // SAFETY: a box within both pictures.
                unsafe {
                    let part = Some(&raw const part);
                    self.context.CopySubresourceRegion(
                        &own.texture,
                        0,
                        0,
                        0,
                        0,
                        &s.texture,
                        s.index,
                        part,
                    );
                    self.context.Flush();
                }
                own
            }
            None => s,
        };
        let index = s.index as usize as Hdl;
        let same = |k: &(ID3D11Texture2D, Box<[Hdl; 2]>)| k.0 == s.texture && k.1[1] == index;
        let at = self.known.iter().position(same).unwrap_or_else(|| {
            if self.known.len() == 64 {
                self.known.remove(0);
            }
            let pair = Box::new([s.texture.as_raw(), index]);
            self.known.push((s.texture.clone(), pair));
            self.known.len() - 1
        });
        (&raw mut *self.known[at].1).cast()
    }
    fn picture(&mut self, s: &Surface, how: How) -> Win<Encoded> {
        if self.rate(how.kbps, how.per_second) {
            // SAFETY: the same settings as at the beginning but for the rate.
            let reset = |p: &mut Param| unsafe { (self.calls.reset)(self.session, p.ptr()) };
            let got = reset(&mut self.param);
            ok(got, "change its rate")?;
        }
        let mut surface = Block::<23>::new();
        Self::kind(&mut surface, 16, self.size.0, self.size.1, self.made);
        surface.set(168, self.hand(s)).set(128, self.n);
        surface.set(120, u64::from(self.n) * 90_000 / u64::from(self.made));
        let mut control = Block::<7>::new();
        let mut refs = Block::<134>::new();
        refs.set(0, name(b"RLST")).set(4, 1068u32);
        let mut list = [refs.ptr()];
        let build = match how.build {
            Build::Kept { slot, .. } => self.kept.get(usize::from(slot)).copied().flatten(),
            _ => None,
        };
        let full = how.build == Build::Full || (build.is_none() && how.build != Build::Last);
        if full {
            // Full, begins anew, and others may build on it.
            control.set(32, 0x00C1u16);
            self.kept = [None; SLOTS as usize];
        }
        // Lists of pictures, 16 bytes for each: its number, that it is whole, and
        // its slot. What isn't used says so.
        for i in 0..64 {
            refs.set(12 + i * 16, u32::MAX);
        }
        let entry = |refs: &mut Block<134>, at: usize, n: u32, slot: u16| {
            refs.set(at, n).set(at + 4, 1u16).set(at + 8, slot);
        };
        let mut lists = false;
        // One that was kept is no longer the first it would build on, so it is named.
        let last = self.n.wrapping_sub(1);
        if !full && build.is_none() && self.kept.contains(&Some(last)) {
            entry(&mut refs, 12, last, 0);
            refs.set(8, 1u16);
            lists = true;
        }
        if let Some(kept) = build {
            entry(&mut refs, 12, kept, 0);
            refs.set(8, 1u16);
            lists = true;
        }
        if let Some(slot) = how.keep.filter(|s| *s < self.slots) {
            // The library doesn't itself let go of the one that was in that slot.
            if let Some(old) = self.kept[usize::from(slot)].filter(|o| Some(*o) != build) {
                entry(&mut refs, 524, old, 0);
            }
            entry(&mut refs, 780, self.n, u16::from(slot));
            refs.set(1036, 1u16);
            self.kept[usize::from(slot)] = Some(self.n);
            lists = true;
        }
        if lists {
            control.set(34, 1u16).set(40, list.as_mut_ptr());
        }
        let mut bits = Block::<9>::new();
        bits.set(40, self.room.as_mut_ptr())
            .set(56, self.room.len() as u32);
        let mut wait: Hdl = std::ptr::null_mut();
        // SAFETY: all blocks live until the picture is finished, below.
        unsafe {
            loop {
                let (c, s, b) = (control.ptr(), surface.ptr(), bits.ptr());
                match (self.calls.encode)(self.session, c, s, b, &mut wait) {
                    BUSY => std::thread::yield_now(),
                    status => break ok(status, "encode")?,
                }
            }
            if wait.is_null() {
                return Err(Error::new(E_FAIL, "Intel's encoder kept a picture back"));
            }
            ok((self.calls.sync)(self.session, wait, 1_000), "finish")?;
        }
        self.n += 1;
        let (from, len): (u32, u32) = (bits.get(48), bits.get(52));
        let bytes = self.room.get(from as usize..(from + len) as usize);
        Ok(Encoded {
            bytes: bytes.ok_or(Error::from(E_FAIL))?.to_vec(),
            full: bits.get::<u16>(62) & 0x80 != 0,
        })
    }
}
impl super::encode::Direct for QuickSync {
    fn slots(&self) -> u8 {
        self.slots
    }
    fn encode(&mut self, picture: &Surface, how: How) -> Win<Encoded> {
        self.picture(picture, how)
    }
}
impl Drop for QuickSync {
    fn drop(&mut self) {
        // SAFETY: nothing uses the session after this.
        unsafe {
            (self.calls.end)(self.session);
            (self.calls.close)(self.session);
        }
    }
}
