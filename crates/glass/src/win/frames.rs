use super::*;
use crate::Us;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::*, DirectX::Direct3D11::IDirect3DDevice, DirectX::DirectXPixelFormat, SizeInt32,
    },
    Win32::{
        Graphics::Gdi::HMONITOR,
        System::WinRT::{Direct3D11::*, Graphics::Capture::*},
    },
};

/// Windows Graphics Capture, for computers where Duplication is refused, such as
/// some with two graphics chips.
pub(super) struct Frames {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    device: IDirect3DDevice,
    came: Arc<(Mutex<bool>, Condvar)>,
    size: SizeInt32,
    /// The picture belongs to it.
    held: Option<Direct3D11CaptureFrame>,
}
impl Frames {
    pub fn new(gpu: &Gpu, monitor: HMONITOR) -> Win<Self> {
        let device: IDXGIDevice = gpu.device.cast()?;
        // SAFETY: the device lives, and Windows checks the monitor.
        let (device, item) = unsafe {
            let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&device)?.cast()?;
            let from = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = from.CreateForMonitor(monitor)?;
            (device, item)
        };
        let size = item.Size()?;
        let format = DirectXPixelFormat::B8G8R8A8UIntNormalized;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, format, 2, size)?;
        let came = Arc::new((Mutex::new(false), Condvar::new()));
        let tell = came.clone();
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            *tell.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
            tell.1.notify_one();
            Ok(())
        }))?;
        let session = pool.CreateCaptureSession(&item)?;
        session.SetIsCursorCaptureEnabled(false)?;
        // Newer Windows only: no colored border, and more than 60 a second.
        let _ = session.SetIsBorderRequired(false);
        let _ = session.SetMinUpdateInterval(windows::Foundation::TimeSpan { Duration: 10_000 });
        session.StartCapture()?;
        Ok(Self {
            pool,
            session,
            device,
            came,
            size,
            held: None,
        })
    }
    pub fn newest(&mut self, wait: Us) -> Win<Option<(ID3D11Texture2D, Us)>> {
        if let Some(old) = self.held.take() {
            old.Close()?;
        }
        {
            let came = self.came.0.lock().unwrap_or_else(|e| e.into_inner());
            let wait = Duration::from_micros(wait);
            let (mut came, _) = (self.came.1)
                .wait_timeout_while(came, wait, |c| !*c)
                .unwrap_or_else(|e| e.into_inner());
            if !std::mem::take(&mut *came) {
                return Ok(None);
            }
        }
        let mut newest: Option<Direct3D11CaptureFrame> = None;
        while let Ok(next) = self.pool.TryGetNextFrame() {
            if let Some(old) = newest.replace(next) {
                old.Close()?;
            }
        }
        let Some(frame) = newest else {
            return Ok(None);
        };
        let size = frame.ContentSize()?;
        if size != self.size {
            return Err(Error::new(E_FAIL, "the screen has another size now"));
        }
        let on_chip: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        // SAFETY: the surface lives as long as the frame, which is kept.
        let picture = unsafe { on_chip.GetInterface()? };
        // In tenths of microseconds, by the same clock.
        let made = (frame.SystemRelativeTime()?.Duration.max(0) / 10) as Us;
        self.held = Some(frame);
        Ok(Some((picture, made)))
    }
}
impl Drop for Frames {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
        let _ = self.device.Close();
    }
}
