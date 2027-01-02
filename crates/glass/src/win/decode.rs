use super::{direct::Direct, media_decode::MediaDecoder, *};
use crate::Decode;

/// The graphics chip's own decoder.
pub struct Decoder {
    /// Told directly what to do. Otherwise through Windows, which is slower and has
    /// no HEVC unless one buys it.
    pub direct: bool,
    inner: Box<dyn Decode<Surface = Surface> + Send>,
}
impl Decoder {
    pub fn new(gpu: &Gpu, codec: Codec, w: u32, h: u32) -> crate::Result<Self> {
        Self::directly(gpu, codec, w, h).or_else(|_| Self::through_windows(gpu, codec, w, h))
    }
    pub fn directly(gpu: &Gpu, codec: Codec, w: u32, h: u32) -> crate::Result<Self> {
        let inner = Direct::open(gpu, codec, w, h)
            .map_err(|e| format!("{} can't decode that: {}", gpu.name, e.message()))?;
        Ok(Self {
            direct: true,
            inner: Box::new(inner),
        })
    }
    pub fn through_windows(gpu: &Gpu, codec: Codec, w: u32, h: u32) -> crate::Result<Self> {
        let inner = MediaDecoder::open(gpu, codec, w, h)
            .map_err(|e| format!("Windows can't decode that here: {}", e.message()))?;
        Ok(Self {
            direct: false,
            inner: Box::new(inner),
        })
    }
}
impl Decode for Decoder {
    type Surface = Surface;
    fn decode(&mut self, bytes: &[u8]) -> crate::Result<Surface> {
        self.inner.decode(bytes)
    }
}
