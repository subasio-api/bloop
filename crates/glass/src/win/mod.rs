//! Windows: Direct3D 11 surfaces, encoded and decoded through Media Foundation,
//! which hands them to the graphics chip's own encoder.
mod awake;
mod clip;
mod decode;
mod direct;
mod ears;
mod encode;
mod frames;
mod hands;
mod hosting;
mod media;
mod media_decode;
mod nvenc;
mod pointer;
mod quicksync;
mod raw;
mod screen;
mod show;
mod time;
mod turn;
mod viewing;
mod window;

pub use crate::wire::Shut;
pub use awake::Awake;
pub use clip::{Clip, Copied};
pub use decode::Decoder;
pub use ears::{Hears, Plays};
pub use encode::{Encoder, Through};
pub use hands::{Fingers, shut};
pub use hosting::{Hosting, May, Said, Wanted};
pub use pointer::{Pointed, Pointer, Shape};
pub use screen::{By, Eye, Monitor, monitors};
pub use show::{Shower, gpu_of};
pub use time::{Urgent, now};
pub use viewing::{Out, Viewing};
pub use window::{Did, Looks, Window};

use time::from_ticks;

use crate::wire::Codec;
use std::sync::Once;
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Direct3D::*, Direct3D11::*, Dxgi::Common::*, Dxgi::*},
        Media::MediaFoundation::*,
        System::Com::*,
    },
    core::*,
};

type Win<T> = windows::core::Result<T>;

/// A graphics chip.
pub struct Gpu {
    pub name: String,
    vendor: u32,
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    manager: IMFDXGIDeviceManager,
    done: ID3D11Query,
}
// SAFETY: Direct3D devices may be used by any thread, and the context was told to
// guard itself.
unsafe impl Send for Gpu {}
// SAFETY: as above.
unsafe impl Sync for Gpu {}
/// A picture on the chip. Some decoders keep many in one texture.
pub struct Surface {
    pub texture: ID3D11Texture2D,
    pub index: u32,
    /// The decoder does not use it again while this is here.
    _held: Option<Held>,
}
enum Held {
    Media(#[allow(dead_code)] IMFSample),
    Direct(#[allow(dead_code)] std::sync::Arc<()>),
}
impl Surface {
    pub fn new(texture: ID3D11Texture2D) -> Self {
        Self {
            texture,
            index: 0,
            _held: None,
        }
    }
}

/// Every graphics chip that is not only software, in the order of Windows.
pub fn gpus() -> crate::Result<Vec<Gpu>> {
    all().map_err(|e| format!("Windows gives no access to the graphics chip: {e}"))
}
fn all() -> Win<Vec<Gpu>> {
    static START: Once = Once::new();
    // SAFETY: plain calls of the system. Media Foundation stays started for as
    // long as the program runs, so nothing made with it outlives it.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mut started = Ok(());
        START.call_once(|| started = MFStartup(MF_VERSION, MFSTARTUP_LITE));
        started?;
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let mut all = vec![];
        for i in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(i) else {
                break;
            };
            let about = adapter.GetDesc1()?;
            if about.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            all.extend(open(&adapter, &about));
        }
        Ok(all)
    }
}
unsafe fn open(adapter: &IDXGIAdapter1, about: &DXGI_ADAPTER_DESC1) -> Win<Gpu> {
    // SAFETY: every pointer is to a local that outlives the call.
    unsafe {
        let (mut device, mut context) = (None, None);
        D3D11CreateDevice(
            adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let (device, context) = (some(device)?, some(context)?);
        // The encoder uses it from threads of its own.
        let _ = context
            .cast::<ID3D11Multithread>()?
            .SetMultithreadProtected(true);
        let (mut token, mut manager) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
        let manager = some(manager)?;
        manager.ResetDevice(&device, token)?;
        let event = D3D11_QUERY_DESC {
            Query: D3D11_QUERY_EVENT,
            MiscFlags: 0,
        };
        let mut done = None;
        device.CreateQuery(&event, Some(&mut done))?;
        Ok(Gpu {
            name: words(&about.Description),
            vendor: about.VendorId,
            device,
            context,
            manager,
            done: some(done)?,
        })
    }
}
impl Gpu {
    /// An empty picture in the format encoders take.
    pub fn picture(&self, w: u32, h: u32, usage: D3D11_USAGE, bind: u32, cpu: u32) -> Win<Surface> {
        let like = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_NV12,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: usage,
            BindFlags: bind,
            CPUAccessFlags: cpu,
            MiscFlags: 0,
        };
        let mut texture = None;
        // SAFETY: both pointers are to locals.
        unsafe {
            self.device
                .CreateTexture2D(&like, None, Some(&mut texture))?
        };
        Ok(Surface::new(some(texture)?))
    }
    /// Waits until the chip has done everything it was told so far.
    pub fn finish(&self) {
        // SAFETY: `done` is as large as the four bytes the query gives.
        unsafe {
            self.context.End(&self.done);
            self.context.Flush();
            let mut done = BOOL(0);
            while !done.as_bool() {
                let to = Some((&raw mut done).cast());
                if self.context.GetData(&self.done, to, 4, 0).is_err() {
                    return;
                }
                std::hint::spin_loop();
            }
        }
    }
}

fn some<T>(x: Option<T>) -> Win<T> {
    x.ok_or_else(|| E_FAIL.into())
}
fn words(w: &[u16]) -> String {
    String::from_utf16_lossy(w.split(|c| *c == 0).next().unwrap_or(&[]))
}
fn subtype(codec: Codec) -> GUID {
    match codec {
        Codec::H264 => MFVideoFormat_H264,
        Codec::Hevc => MFVideoFormat_HEVC,
        Codec::Av1 => MFVideoFormat_AV1,
    }
}
fn two(a: u32, b: u32) -> u64 {
    u64::from(a) << 32 | u64::from(b)
}
/// A kind of picture for Media Foundation.
fn kind(format: &GUID, w: u32, h: u32, per_second: u32) -> Win<IMFMediaType> {
    // SAFETY: only sets values of an object made here.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, format)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, two(w, h))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, two(per_second, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, two(1, 1))?;
        let whole = MFVideoInterlace_Progressive.0 as u32;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, whole)?;
        Ok(t)
    }
}
/// What this Windows can encode or decode with, the best first.
fn find(category: GUID, flags: MFT_ENUM_FLAG, from: GUID, to: GUID) -> Win<Vec<IMFActivate>> {
    let video = |format| MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: format,
    };
    let (from, to) = (video(from), video(to));
    let (mut list, mut n) = (std::ptr::null_mut(), 0);
    // SAFETY: Windows gives a list of `n`, each entry ours to release, and the
    // list itself ours to free.
    unsafe {
        let flags = flags | MFT_ENUM_FLAG_SORTANDFILTER;
        MFTEnumEx(category, flags, Some(&from), Some(&to), &mut list, &mut n)?;
        let all = (0..n as usize).filter_map(|i| list.add(i).read()).collect();
        CoTaskMemFree(Some(list.cast()));
        Ok(all)
    }
}
/// The next finished sample. `room` is for those that want the memory given.
fn output(from: &IMFTransform) -> Win<IMFSample> {
    // SAFETY: what is put into the buffer is taken out of it again exactly once.
    unsafe {
        let about = from.GetOutputStreamInfo(0)?;
        let own = MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0;
        let mut mine = None;
        if about.dwFlags & own as u32 == 0 {
            let sample = MFCreateSample()?;
            sample.AddBuffer(&MFCreateMemoryBuffer(about.cbSize.max(1 << 20))?)?;
            mine = Some(sample);
        }
        let mut all = [MFT_OUTPUT_DATA_BUFFER {
            pSample: std::mem::ManuallyDrop::new(mine),
            ..Default::default()
        }];
        let result = from.ProcessOutput(0, &mut all, &mut 0);
        let [mut one] = all;
        let sample = std::mem::ManuallyDrop::take(&mut one.pSample);
        drop(std::mem::ManuallyDrop::take(&mut one.pEvents));
        result?;
        some(sample)
    }
}
