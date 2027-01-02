use super::*;
use crate::Decode;
use windows::Win32::System::Variant::VARIANT;

/// The graphics chip's own decoder.
pub struct MediaDecoder {
    one: IMFActivate,
    decoder: IMFTransform,
    n: i64,
}
// SAFETY: used by one thread at a time. Media Foundation lets that be any.
unsafe impl Send for MediaDecoder {}
impl MediaDecoder {
    pub fn open(gpu: &Gpu, codec: Codec, w: u32, h: u32) -> Win<Self> {
        let format = subtype(codec);
        let any = MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_HARDWARE;
        let all = find(MFT_CATEGORY_VIDEO_DECODER, any, format, MFVideoFormat_NV12)?;
        // SAFETY: calls on objects that live here, with locals as arguments.
        unsafe {
            for one in all {
                let decoder: IMFTransform = one.ActivateObject()?;
                let about = decoder.GetAttributes()?;
                if about.GetUINT32(&MF_SA_D3D11_AWARE).unwrap_or(0) == 0 {
                    let _ = one.ShutdownObject();
                    continue;
                }
                let _ = about.SetUINT32(&MF_LOW_LATENCY, 1);
                if let Ok(api) = decoder.cast::<ICodecAPI>() {
                    let _ = api.SetValue(&CODECAPI_AVLowLatencyMode, &VARIANT::from(true));
                }
                let manager = gpu.manager.as_raw() as usize;
                decoder.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager)?;
                decoder.SetInputType(0, &kind(&format, w, h, 120)?, 0)?;
                let new = Self { one, decoder, n: 0 };
                new.choose()?;
                new.decoder
                    .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
                return Ok(new);
            }
        }
        Err(Error::new(E_FAIL, "there is no decoder for it"))
    }
    /// NV12, the format the chip itself uses.
    fn choose(&self) -> Win<()> {
        // SAFETY: ends with an error when there are no more kinds.
        unsafe {
            for i in 0.. {
                let t = self.decoder.GetOutputAvailableType(0, i)?;
                if t.GetGUID(&MF_MT_SUBTYPE)? == MFVideoFormat_NV12 {
                    return self.decoder.SetOutputType(0, &t, 0);
                }
            }
        }
        Ok(())
    }
    unsafe fn picture(&mut self, bytes: &[u8]) -> Win<Surface> {
        // SAFETY: the buffer is as long as what is copied into it.
        unsafe {
            let buffer = MFCreateMemoryBuffer(bytes.len() as u32)?;
            let mut at = std::ptr::null_mut();
            buffer.Lock(&mut at, None, None)?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(bytes.len() as u32)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(self.n * 83_333)?;
            self.n += 1;
            self.decoder.ProcessInput(0, &sample, 0)?;
            // One goes in and one comes out. If there are more, the last counts.
            let mut newest = None;
            loop {
                match output(&self.decoder) {
                    Ok(sample) => newest = Some(sample),
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => self.choose()?,
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                    Err(e) => return Err(e),
                }
            }
            let sample = some(newest)?;
            let on_chip: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast()?;
            let mut texture: Option<ID3D11Texture2D> = None;
            on_chip.GetResource(&ID3D11Texture2D::IID, (&raw mut texture).cast())?;
            Ok(Surface {
                texture: some(texture)?,
                index: on_chip.GetSubresourceIndex()?,
                _held: Some(Held::Media(sample)),
            })
        }
    }
}
impl Decode for MediaDecoder {
    type Surface = Surface;
    fn decode(&mut self, bytes: &[u8]) -> crate::Result<Surface> {
        // SAFETY: everything it uses is its own.
        unsafe { self.picture(bytes) }
            .map_err(|e| format!("The picture could not be read: {}", e.message()))
    }
}
impl Drop for MediaDecoder {
    fn drop(&mut self) {
        // SAFETY: nothing uses it after this.
        let _ = unsafe { self.one.ShutdownObject() };
    }
}
