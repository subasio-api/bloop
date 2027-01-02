use super::*;
use crate::{Build, Encoded, How};
use windows::Win32::System::Variant::VARIANT;

/// The encoder a graphics driver gives to Windows. Every maker has one, but not
/// always a quick one.
pub struct Media {
    one: IMFActivate,
    encoder: IMFTransform,
    events: IMFMediaEventGenerator,
    api: ICodecAPI,
    slots: u8,
    /// Pictures it is ready to take.
    wants: u32,
    n: i64,
    set: (u32, u32),
    /// Pictures a second it was made for.
    made: u32,
    /// How to read the pictures. Some encoders don't put it into them.
    header: Vec<u8>,
}
// SAFETY: used by one thread at a time. Media Foundation lets that be any.
unsafe impl Send for Media {}
impl Media {
    pub fn open(gpu: &Gpu, codec: Codec, w: u32, h: u32, per_second: u32, kbps: u32) -> Win<Self> {
        let (vendor, format) = (format!("VEN_{:04X}", gpu.vendor), subtype(codec));
        let all = find(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE,
            MFVideoFormat_NV12,
            format,
        )?;
        // SAFETY: calls on objects that live here, with locals as arguments.
        unsafe {
            let its = |a: &IMFActivate| {
                let mut name = [0u16; 64];
                a.GetString(&MFT_ENUM_HARDWARE_VENDOR_ID_Attribute, &mut name, None)
                    .is_ok_and(|()| words(&name).starts_with(&vendor))
            };
            let none = || Error::new(E_FAIL, "it has no encoder for that");
            let one = all.into_iter().find(its).ok_or_else(none)?;
            let encoder: IMFTransform = one.ActivateObject()?;
            let about = encoder.GetAttributes()?;
            about.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            let _ = about.SetUINT32(&MF_LOW_LATENCY, 1);
            encoder.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, gpu.manager.as_raw() as usize)?;
            let api: ICodecAPI = encoder.cast()?;
            let steady = eAVEncCommonRateControlMode_CBR.0 as u32;
            for (key, value) in [
                (&CODECAPI_AVLowLatencyMode, VARIANT::from(true)),
                (&CODECAPI_AVEncCommonRateControlMode, steady.into()),
                (&CODECAPI_AVEncCommonQualityVsSpeed, 0u32.into()),
                (&CODECAPI_AVEncMPVDefaultBPictureCount, 0u32.into()),
                // Never a full picture that nobody asked for.
                (&CODECAPI_AVEncMPVGOPSize, u32::MAX.into()),
            ] {
                let _ = api.SetValue(key, &value);
            }
            // Two to keep, chosen by us.
            let keeps = api.IsSupported(&CODECAPI_AVEncVideoUseLTRFrame).is_ok()
                && api
                    .SetValue(&CODECAPI_AVEncVideoLTRBufferControl, &0x1_0002u32.into())
                    .is_ok();
            let to = kind(&format, w, h, per_second)?;
            to.SetUINT32(&MF_MT_AVG_BITRATE, kbps.saturating_mul(1000))?;
            if codec == Codec::H264 {
                let high = eAVEncH264VProfile_High.0 as u32;
                to.SetUINT32(&MF_MT_MPEG2_PROFILE, high)?;
            }
            encoder.SetOutputType(0, &to, 0)?;
            encoder.SetInputType(0, &kind(&MFVideoFormat_NV12, w, h, per_second)?, 0)?;
            let events = encoder.cast()?;
            encoder.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            encoder.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            let mut new = Self {
                one,
                encoder,
                events,
                api,
                slots: if keeps { 2 } else { 0 },
                wants: 0,
                n: 0,
                set: (0, 0),
                made: per_second,
                header: vec![],
            };
            new.rate(kbps, per_second);
            Ok(new)
        }
    }
    /// A picture gets its share of the second and no more, so a hard one becomes
    /// coarser instead of late.
    fn rate(&mut self, kbps: u32, per_second: u32) {
        let close = kbps.abs_diff(self.set.0) < kbps / 20;
        if close && per_second == self.set.1 {
            return;
        }
        self.set = (kbps, per_second);
        // It goes on counting with the pictures a second it was made for. With
        // fewer, each may have more.
        let bits = kbps.saturating_mul(1000);
        let share = u64::from(self.made) * u64::from(bits) / u64::from(per_second.max(1));
        for (key, value) in [
            (
                &CODECAPI_AVEncCommonMeanBitRate,
                share.min(u32::MAX.into()) as u32,
            ),
            (&CODECAPI_AVEncCommonBufferSize, bits / per_second.max(1)),
        ] {
            // SAFETY: a number, as both expect.
            let _ = unsafe { self.api.SetValue(key, &value.into()) };
        }
    }
    unsafe fn picture(&mut self, picture: &Surface, how: How) -> Win<Encoded> {
        self.rate(how.kbps, how.per_second);
        // SAFETY: calls on objects that live here, with locals as arguments.
        unsafe {
            while self.wants == 0 {
                self.event()?;
            }
            self.wants -= 1;
            match how.build {
                Build::Full => {
                    let key = &CODECAPI_AVEncVideoForceKeyFrame;
                    self.api.SetValue(key, &1u32.into())?;
                }
                Build::Kept { slot, .. } => {
                    // The upper half: nothing after it builds on anything
                    // before it. NVIDIA takes it no other way.
                    let key = &CODECAPI_AVEncVideoUseLTRFrame;
                    self.api.SetValue(key, &(1u32 << 16 | 1 << slot).into())?;
                }
                Build::Last => {}
            }
            if let Some(slot) = how.keep.filter(|_| self.slots > 0) {
                let key = &CODECAPI_AVEncVideoMarkLTRFrame;
                self.api.SetValue(key, &u32::from(slot).into())?;
            }
            let sample = MFCreateSample()?;
            let (texture, index) = (&picture.texture, picture.index);
            sample.AddBuffer(&MFCreateDXGISurfaceBuffer(
                &ID3D11Texture2D::IID,
                texture,
                index,
                false,
            )?)?;
            let long = 10_000_000 / i64::from(how.per_second.max(1));
            sample.SetSampleTime(self.n * long)?;
            sample.SetSampleDuration(long)?;
            self.n += 1;
            self.encoder.ProcessInput(0, &sample, 0)?;
            loop {
                if !self.event()? {
                    continue;
                }
                match output(&self.encoder) {
                    Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        let new = self.encoder.GetOutputAvailableType(0, 0)?;
                        self.encoder.SetOutputType(0, &new, 0)?;
                    }
                    sample => return self.bytes(&sample?),
                }
            }
        }
    }
    /// Waits for the encoder. Whether a picture is finished.
    unsafe fn event(&mut self) -> Win<bool> {
        // SAFETY: a plain call.
        let event = unsafe {
            self.events
                .GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0))?
        };
        // SAFETY: as above.
        let (kind, status) = unsafe { (event.GetType()?, event.GetStatus()?) };
        status.ok()?;
        let kind = MF_EVENT_TYPE(kind as i32);
        self.wants += u32::from(kind == METransformNeedInput);
        Ok(kind == METransformHaveOutput)
    }
    unsafe fn bytes(&mut self, sample: &IMFSample) -> Win<Encoded> {
        // SAFETY: the buffer says how long it is, and stays locked while it is
        // read.
        unsafe {
            let full = sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) == 1;
            let buffer = sample.ConvertToContiguousBuffer()?;
            let (mut at, mut len) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut at, None, Some(&mut len))?;
            let read = std::slice::from_raw_parts(at, len as usize);
            let mut bytes = Vec::with_capacity(read.len() + 256);
            if full {
                self.read_header();
                if !read.starts_with(&self.header) {
                    bytes.extend(&self.header);
                }
            }
            bytes.extend(read);
            buffer.Unlock()?;
            Ok(Encoded { bytes, full })
        }
    }
    unsafe fn read_header(&mut self) {
        let mut header = vec![0; 1024];
        let mut len = 0;
        // SAFETY: Windows is told how long the memory is.
        let read = unsafe {
            self.encoder
                .GetOutputCurrentType(0)
                .and_then(|t| t.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut header, Some(&mut len)))
        };
        if read.is_ok() {
            header.truncate(len as usize);
            self.header = header;
        }
    }
}
impl super::encode::Direct for Media {
    fn slots(&self) -> u8 {
        self.slots
    }
    fn encode(&mut self, picture: &Surface, how: How) -> Win<Encoded> {
        // SAFETY: the surface belongs to the same chip as the encoder.
        unsafe { self.picture(picture, how) }
    }
}
impl Drop for Media {
    fn drop(&mut self) {
        // SAFETY: nothing uses it after this.
        let _ = unsafe { self.one.ShutdownObject() };
    }
}
