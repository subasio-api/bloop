use super::{media::Media, nvenc::Nvenc, quicksync::QuickSync, *};
use crate::{Encode, Encoded, How};

/// What the ways to an encoder have in common.
pub(super) trait Direct: Send {
    fn slots(&self) -> u8;
    fn encode(&mut self, picture: &Surface, how: How) -> Win<Encoded>;
}
/// How the graphics chip's encoder is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Through {
    /// NVIDIA's own library.
    Nvenc,
    /// Intel's own library.
    QuickSync,
    /// Media Foundation, part of Windows. For AMD, and when the others fail.
    Windows,
}
/// Three bits for ten points.
pub(super) fn most(w: u32, h: u32, per_second: u32) -> u32 {
    (u64::from(w) * u64::from(h) * u64::from(per_second) * 3 / 10_000).min(u32::MAX.into()) as u32
}
/// The graphics chip's own encoder.
pub struct Encoder {
    pub through: Through,
    /// More than this doesn't make it look better, and some refuse it.
    most: u32,
    inner: Box<dyn Direct>,
}
const NVIDIA: u32 = 0x10DE;
const INTEL: u32 = 0x8086;
impl Encoder {
    /// The quickest way to it that works here.
    pub fn new(
        gpu: &Gpu,
        codec: Codec,
        w: u32,
        h: u32,
        per_second: u32,
        kbps: u32,
    ) -> crate::Result<Self> {
        let direct = match gpu.vendor {
            NVIDIA => Some(Through::Nvenc),
            INTEL => Some(Through::QuickSync),
            _ => None,
        };
        let mut why = String::new();
        for through in direct.into_iter().chain([Through::Windows]) {
            match Self::with(through, gpu, codec, w, h, per_second, kbps) {
                Ok(new) => return Ok(new),
                Err(e) => why = e,
            }
        }
        Err(why)
    }
    pub fn with(
        through: Through,
        gpu: &Gpu,
        codec: Codec,
        w: u32,
        h: u32,
        per_second: u32,
        kbps: u32,
    ) -> crate::Result<Self> {
        let made: Win<Box<dyn Direct>> = match through {
            Through::Nvenc => {
                Nvenc::open(gpu, codec, w, h, per_second, kbps).map(|e| Box::new(e) as _)
            }
            Through::QuickSync => {
                QuickSync::open(gpu, codec, w, h, per_second, kbps).map(|e| Box::new(e) as _)
            }
            Through::Windows => {
                Media::open(gpu, codec, w, h, per_second, kbps).map(|e| Box::new(e) as _)
            }
        };
        let inner =
            made.map_err(|e| format!("{} can't encode {w}x{h}: {}", gpu.name, e.message()))?;
        let most = most(w, h, per_second).max(kbps);
        Ok(Self {
            through,
            most,
            inner,
        })
    }
}
impl Encode for Encoder {
    type Surface = Surface;
    fn slots(&self) -> u8 {
        self.inner.slots()
    }
    fn encode(&mut self, picture: &Surface, mut how: How) -> crate::Result<Encoded> {
        how.kbps = how.kbps.min(self.most);
        (self.inner.encode(picture, how))
            .map_err(|e| format!("The picture could not be encoded: {}", e.message()))
    }
}
