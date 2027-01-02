use super::{raw::*, *};
use crate::{Build, Encoded, How};
use std::ffi::c_void;

/// Version 10.0 of the library, which every driver since 2020 has.
const API: u32 = 10;
const fn version(of: u32) -> u32 {
    API | of << 16 | 0x7 << 28
}
const MORE: u32 = 1 << 31;
const H264: GUID = GUID::from_u128(0x6bc82762_4e63_4ca4_aa85_1e50f321f6bf);
const HEVC: GUID = GUID::from_u128(0x790cdc88_4522_4d7b_9425_bda9975f7603);
const H264_HIGH: GUID = GUID::from_u128(0xe7cbc309_4f7a_4b89_af2a_d537c92be310);
const HEVC_MAIN: GUID = GUID::from_u128(0xb514c39a_b55b_40fa_878f_f1253b4dfdec);
/// The second quickest of seven. Against the quickest: 0.1 ms more at 1440p, and the
/// same bits look 2 dB better. All slower ones, and two passes, cost 0.7 ms or more.
const QUICK: GUID = GUID::from_u128(0xf581cfb8_88d6_4381_93f0_df13f9c27dab);
const LEAST_DELAY: u32 = 3;
const FOREVER: u32 = u32::MAX;
const SLOTS: u8 = 2;
/// Pictures the driver knows at once.
const KNOWN: usize = 64;

type Handle = *mut c_void;
type Answer = i32;
/// Functions of the list, by their place in it.
mod place {
    pub const CAPS: usize = 64;
    pub const INIT: usize = 96;
    pub const CREATE_BITS: usize = 120;
    pub const DESTROY_BITS: usize = 128;
    pub const ENCODE: usize = 136;
    pub const LOCK: usize = 144;
    pub const UNLOCK: usize = 152;
    pub const MAP: usize = 208;
    pub const UNMAP: usize = 216;
    pub const DESTROY: usize = 224;
    pub const OPEN: usize = 240;
    pub const REGISTER: usize = 248;
    pub const UNREGISTER: usize = 256;
    pub const RECONFIGURE: usize = 264;
    pub const PRESET: usize = 320;
}
/// Where the settings of the codec begin, and those of the rate.
const CODEC: usize = 168;
const RATE: usize = 40;

/// NVIDIA's encoder, called directly.
pub struct Nvenc {
    list: Box<Block<319>>,
    session: Handle,
    codec: Codec,
    bits: Handle,
    config: Box<Block<448>>,
    init: Box<Block<226>>,
    known: Vec<(ID3D11Texture2D, u32, Handle)>,
    slots: u8,
    size: (u32, u32),
    set: (u32, u32),
    /// The pictures a second it counts with.
    made: u32,
    n: u64,
}
// SAFETY: used by one thread at a time, which is all the library asks for.
unsafe impl Send for Nvenc {}

fn ok(answer: Answer, what: &str) -> Win<()> {
    if answer == 0 {
        return Ok(());
    }
    Err(Error::new(
        E_FAIL,
        format!("NVIDIA's encoder said {answer} when asked to {what}"),
    ))
}
impl Nvenc {
    /// A function of the list with one block as its argument.
    fn call<const N: usize>(&self, at: usize, block: &mut Block<N>, what: &str) -> Win<()> {
        type F = Option<unsafe extern "system" fn(Handle, *mut u8) -> Answer>;
        let f: F = self.list.get(at);
        let f = f.ok_or(Error::from(E_NOTIMPL))?;
        // SAFETY: the function at that place takes the session and such a block.
        ok(unsafe { f(self.session, block.ptr()) }, what)
    }
    /// One that takes a handle.
    fn tell(&self, at: usize, handle: Handle) -> Answer {
        type F = Option<unsafe extern "system" fn(Handle, Handle) -> Answer>;
        let f: F = self.list.get(at);
        // SAFETY: the function at that place takes the session and a handle.
        f.map_or(-1, |f| unsafe { f(self.session, handle) })
    }
    pub fn open(gpu: &Gpu, codec: Codec, w: u32, h: u32, per_second: u32, kbps: u32) -> Win<Self> {
        let (id, profile) = match codec {
            Codec::H264 => (H264, H264_HIGH),
            Codec::Hevc => (HEVC, HEVC_MAIN),
            Codec::Av1 => return Err(E_NOTIMPL.into()),
        };
        let mut list = Block::<319>::new();
        list.set(0, version(2));
        let library = library(w!("nvEncodeAPI64.dll")).ok_or(Error::from(E_NOTIMPL))?;
        // SAFETY: the types are those of NVIDIA's header.
        unsafe {
            type Create = unsafe extern "system" fn(*mut u8) -> Answer;
            let create: Create =
                function(library, s!("NvEncodeAPICreateInstance")).ok_or(E_NOTIMPL)?;
            ok(create(list.ptr()), "begin")?;
        }
        let mut open = Block::<194>::new();
        open.set(0, version(1))
            .set(8, gpu.device.as_raw())
            .set(24, API);
        let mut session: Handle = std::ptr::null_mut();
        type Open = Option<unsafe extern "system" fn(*mut u8, *mut Handle) -> Answer>;
        let f: Open = list.get(place::OPEN);
        // SAFETY: as above.
        let opened = unsafe { f.ok_or(E_NOTIMPL)?(open.ptr(), &mut session) };
        let mut new = Self {
            list,
            session,
            codec,
            bits: std::ptr::null_mut(),
            config: Block::new(),
            init: Block::new(),
            known: vec![],
            slots: 0,
            size: (w, h),
            set: (0, 0),
            made: per_second.max(1),
            n: 0,
        };
        // From here on `drop` closes it, also if something below fails.
        ok(opened, "open")?;
        new.slots = if new.can(id, 0x28)? >= i32::from(SLOTS) {
            SLOTS
        } else {
            0
        };
        new.preset(id)?;
        new.shape(profile);
        let init = &mut new.init;
        init.set(0, version(5) | MORE).set(4, id).set(20, QUICK);
        for (at, x) in [
            (36, w),
            (40, h),
            (44, w),
            (48, h),
            (52, per_second),
            (56, 1),
        ] {
            init.set(at, x);
        }
        // It decides itself what kind each picture is, as far as it isn't told.
        init.set(64, 1u32).set(88, new.config.ptr());
        init.set(96, w).set(100, h).set(136, LEAST_DELAY);
        new.rate(kbps, per_second);
        let mut init = std::mem::replace(&mut new.init, Block::new());
        let begun = new.call(place::INIT, &mut init, "begin with these settings");
        new.init = init;
        begun?;
        let mut bits = Block::<97>::new();
        bits.set(0, version(1));
        new.call(place::CREATE_BITS, &mut bits, "make room")?;
        new.bits = bits.get(16);
        Ok(new)
    }
    fn can(&self, codec: GUID, what: u32) -> Win<i32> {
        type F = Option<unsafe extern "system" fn(Handle, GUID, *mut u8, *mut i32) -> Answer>;
        let f: F = self.list.get(place::CAPS);
        let mut ask = Block::<32>::new();
        ask.set(0, version(1)).set(4, what);
        let mut answer = 0;
        // SAFETY: the function at that place takes these.
        ok(
            unsafe { f.ok_or(E_NOTIMPL)?(self.session, codec, ask.ptr(), &mut answer) },
            "say what it can",
        )?;
        Ok(answer)
    }
    /// NVIDIA's own settings for the least delay, to begin with.
    fn preset(&mut self, codec: GUID) -> Win<()> {
        type F = Option<unsafe extern "system" fn(Handle, GUID, GUID, u32, *mut u8) -> Answer>;
        let f: F = self.list.get(place::PRESET);
        let mut preset = Block::<641>::new();
        preset.set(0, version(4) | MORE).set(8, version(7) | MORE);
        // SAFETY: the function at that place takes these.
        ok(
            unsafe { f.ok_or(E_NOTIMPL)?(self.session, codec, QUICK, LEAST_DELAY, preset.ptr()) },
            "say its settings",
        )?;
        for at in (0..3584).step_by(8) {
            self.config.set(at, preset.get::<u64>(8 + at));
        }
        Ok(())
    }
    fn shape(&mut self, profile: GUID) {
        let slots = u32::from(self.slots);
        let c = &mut self.config;
        c.set(0, version(7) | MORE).set(4, profile);
        // Never a full picture nobody asked for, and none that comes later than it
        // was taken.
        c.set(20, FOREVER).set(24, 1i32);
        // A steady rate in one go, nothing held back.
        c.set(RATE, version(1))
            .set(RATE + 4, 2u32)
            .set(RATE + 100, 0u32);
        c.off(RATE + 36, 0x20).flag(RATE + 36, 0x200);
        // A full picture gets no more room than any other.
        c.set(RATE + 92, 1i8);
        // How to read it goes with every full picture. One picture to build on is
        // enough, besides the kept ones. The colors are those of HDTV.
        let vui = match self.codec {
            Codec::H264 => {
                c.flag(CODEC, 0x1000 | if slots > 0 { 0x4000 } else { 0 });
                c.set(CODEC + 8, FOREVER).set(CODEC + 60, 1 + slots);
                c.set(CODEC + 184, slots)
                    .set(CODEC + 188, 0u32)
                    .set(CODEC + 204, 1u32);
                CODEC + 72
            }
            _ => {
                c.flag(CODEC + 16, 0x80 | if slots > 0 { 0x20 } else { 0 });
                c.set(CODEC + 20, FOREVER).set(CODEC + 32, 1 + slots);
                c.set(CODEC + 36, slots)
                    .set(CODEC + 176, 0u32)
                    .set(CODEC + 184, 1u32);
                CODEC + 64
            }
        };
        c.set(vui + 8, 1u32)
            .set(vui + 12, 5u32)
            .set(vui + 16, 0u32)
            .set(vui + 20, 1u32);
        for at in [24, 28, 32] {
            c.set(vui + at, 1u32);
        }
    }
    /// Whether anything changed.
    fn rate(&mut self, kbps: u32, per_second: u32) -> bool {
        let close = kbps.abs_diff(self.set.0) < kbps / 20;
        if close && per_second == self.set.1 {
            return false;
        }
        self.set = (kbps, per_second);
        let per_second = per_second.max(1);
        // Told of another number of pictures a second it would begin anew. So it goes on
        // counting with the one it was made for, and with fewer each may have more.
        let bits = u64::from(kbps) * 1000 * u64::from(self.made) / u64::from(per_second);
        let bits = bits.min(u32::MAX.into()) as u32;
        // A picture gets its share of the second and no more, so a hard one becomes
        // coarser instead of late.
        let share = bits / self.made;
        for (at, x) in [(20, bits), (24, bits), (28, share), (32, share)] {
            self.config.set(RATE + at, x);
        }
        true
    }
    fn register(&mut self, s: &Surface) -> Win<Handle> {
        let same = |k: &&(ID3D11Texture2D, u32, Handle)| k.0 == s.texture && k.1 == s.index;
        if let Some((.., handle)) = self.known.iter().find(same) {
            return Ok(*handle);
        }
        if self.known.len() == KNOWN {
            let (.., old) = self.known.remove(0);
            self.tell(place::UNREGISTER, old);
        }
        let mut r = Block::<192>::new();
        r.set(0, version(3))
            .set(8, self.size.0)
            .set(12, self.size.1);
        // NV12.
        r.set(20, s.index).set(24, s.texture.as_raw()).set(40, 1u32);
        self.call(place::REGISTER, &mut r, "take the picture")?;
        let handle = r.get(32);
        self.known.push((s.texture.clone(), s.index, handle));
        Ok(handle)
    }
    fn picture(&mut self, s: &Surface, how: How) -> Win<Encoded> {
        if self.rate(how.kbps, how.per_second) {
            let mut new = Block::<228>::new();
            new.set(0, version(1) | MORE);
            for at in (0..1808).step_by(8) {
                new.set(8 + at, self.init.get::<u64>(at));
            }
            self.call(place::RECONFIGURE, &mut new, "change its rate")?;
        }
        let mut map = Block::<193>::new();
        map.set(0, version(4)).set(16, self.register(s)?);
        self.call(place::MAP, &mut map, "read the picture")?;
        let input: Handle = map.get(24);
        let done = self.mapped(input, how);
        self.tell(place::UNMAP, input);
        done
    }
    fn mapped(&mut self, input: Handle, how: How) -> Win<Encoded> {
        let mut p = Block::<418>::new();
        p.set(0, version(4) | MORE)
            .set(4, self.size.0)
            .set(8, self.size.1);
        p.set(12, self.size.0)
            .set(24, self.n)
            .set(40, input)
            .set(48, self.bits);
        p.set(64, 1u32).set(68, 1u32);
        // The flags, the slot to keep it in, and the slots to build on.
        let (flags, keep, on) = match self.codec {
            Codec::H264 => (80 + 20, 80 + 56, 80 + 60),
            _ => (80 + 16, 80 + 44, 80 + 48),
        };
        match how.build {
            Build::Full => {
                p.set(16, 2u32 | 4);
            }
            Build::Kept { slot, .. } if slot < self.slots => {
                p.flag(flags, 0x8).set(on, 1u32 << slot);
            }
            // It never kept any.
            Build::Kept { .. } => {
                p.set(16, 2u32 | 4);
            }
            Build::Last => {}
        }
        if let Some(slot) = how.keep.filter(|s| *s < self.slots) {
            p.flag(flags, 0x4).set(keep, u32::from(slot));
        }
        self.n += 1;
        self.call(place::ENCODE, &mut p, "encode")?;
        let mut lock = Block::<193>::new();
        lock.set(0, version(1)).set(8, self.bits);
        // Waits until it is done.
        self.call(place::LOCK, &mut lock, "hand the picture over")?;
        let (at, len): (*const u8, u32) = (lock.get(56), lock.get(36));
        // SAFETY: the library says where it is and how long, until it is unlocked.
        let bytes = unsafe { std::slice::from_raw_parts(at, len as usize) }.to_vec();
        self.tell(place::UNLOCK, self.bits);
        let full = lock.get::<u32>(64) == 3;
        Ok(Encoded { bytes, full })
    }
}
impl super::encode::Direct for Nvenc {
    fn slots(&self) -> u8 {
        self.slots
    }
    fn encode(&mut self, picture: &Surface, how: How) -> Win<Encoded> {
        self.picture(picture, how)
    }
}
impl Drop for Nvenc {
    fn drop(&mut self) {
        if self.session.is_null() {
            return;
        }
        for (.., handle) in std::mem::take(&mut self.known) {
            self.tell(place::UNREGISTER, handle);
        }
        if !self.bits.is_null() {
            self.tell(place::DESTROY_BITS, self.bits);
        }
        type F = Option<unsafe extern "system" fn(Handle) -> Answer>;
        let f: F = self.list.get(place::DESTROY);
        if let Some(f) = f {
            // SAFETY: nothing uses the session after this.
            unsafe { f(self.session) };
        }
    }
}
