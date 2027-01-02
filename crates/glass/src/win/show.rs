use super::{
    turn::{Colors, Turner},
    window::{Window, place},
    *,
};
use crate::{Mode, Show, Us};
use std::sync::Arc;
use windows::Win32::{Graphics::Gdi::*, System::Threading::*};

const FLAGS: DXGI_SWAP_CHAIN_FLAG = DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING;

/// Brings decoded pictures into the window, on the chip alone.
pub struct Shower {
    window: Arc<Window>,
    chain: IDXGISwapChain1,
    /// The chip rings when it has drawn everything it was told to.
    drawn: Bell,
    context: ID3D11DeviceContext3,
    target: Option<(Turner, ID3D11VideoProcessorOutputView)>,
    /// Of the window, the picture on the chip, and the part of it that is meant.
    sizes: [(u32, u32); 3],
    mode: Mode,
    gpu: Arc<Gpu>,
}
// SAFETY: used by one thread at a time. The chip's context guards itself.
unsafe impl Send for Shower {}

/// The chip whose screen the window is on. A picture on another one would have to
/// be copied across.
pub fn gpu_of(window: &Window) -> crate::Result<Gpu> {
    // SAFETY: plain calls of the system with locals as arguments.
    let find = || unsafe {
        let which = MonitorFromWindow(window.handle(), MONITOR_DEFAULTTOPRIMARY);
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for a in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(a) else {
                break;
            };
            for o in 0.. {
                let Ok(output) = adapter.EnumOutputs(o) else {
                    break;
                };
                if output.GetDesc()?.Monitor == which {
                    return super::open(&adapter, &adapter.GetDesc1()?);
                }
            }
        }
        Err(Error::new(E_FAIL, "no graphics chip has this screen"))
    };
    find().map_err(|e: Error| format!("The window can't be drawn: {}", e.message()))
}
impl Shower {
    pub fn new(gpu: Arc<Gpu>, window: Arc<Window>, mode: Mode) -> crate::Result<Self> {
        let open = || -> Win<Self> {
            let (w, h) = window.size();
            let about = DXGI_SWAP_CHAIN_DESC1 {
                Width: w.max(8),
                Height: h.max(8),
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                // One on the screen, one that is next, one to draw into. With two, drawing
                // waits for the screen, and every picture is one turn late for good.
                BufferCount: 3,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                Flags: FLAGS.0 as u32,
                ..Default::default()
            };
            // SAFETY: the window lives as long as this does.
            unsafe {
                let device: IDXGIDevice = gpu.device.cast()?;
                let factory: IDXGIFactory2 = device.GetAdapter()?.GetParent()?;
                let chain =
                    factory.CreateSwapChainForHwnd(&device, window.handle(), &about, None, None)?;
                // Alt+Enter would switch the screen itself.
                factory.MakeWindowAssociation(window.handle(), DXGI_MWA_NO_ALT_ENTER)?;
                let drawn = Bell::new().map_err(|e| Error::new(E_FAIL, e))?;
                Ok(Self {
                    window: window.clone(),
                    chain,
                    drawn,
                    context: gpu.context.cast()?,
                    target: None,
                    sizes: [(0, 0); 3],
                    mode,
                    gpu: gpu.clone(),
                })
            }
        };
        open().map_err(|e| format!("The window can't be drawn: {}", e.message()))
    }
    pub(super) fn drawn(&self) -> &Bell {
        &self.drawn
    }
    /// The number of the picture drawn last.
    pub(super) fn number(&self) -> Option<u32> {
        // SAFETY: only asks.
        unsafe { self.chain.GetLastPresentCount() }.ok()
    }
    /// Which picture is really on the screen, and since when. Known only a little
    /// later, and not always.
    pub(super) fn on_screen(&self) -> Option<(u32, Us)> {
        let mut s = DXGI_FRAME_STATISTICS::default();
        // SAFETY: writes one structure.
        unsafe { self.chain.GetFrameStatistics(&mut s) }.ok()?;
        (s.SyncQPCTime > 0).then(|| (s.PresentCount, from_ticks(s.SyncQPCTime)))
    }
    pub fn mode(&mut self, mode: Mode) {
        self.mode = mode;
    }
    fn fit(&mut self, from: (u32, u32), picture: (u32, u32)) -> Win<bool> {
        let size = self.window.size();
        if size.0 == 0 || size.1 == 0 {
            return Ok(false);
        }
        let sizes = [size, from, picture];
        if self.target.is_some() && self.sizes == sizes {
            return Ok(true);
        }
        // Everything made for the old size has to be gone first.
        self.target = None;
        // SAFETY: nothing holds the chain's pictures any more.
        unsafe {
            self.gpu.context.ClearState();
            let format = DXGI_FORMAT_UNKNOWN;
            (self.chain).ResizeBuffers(0, size.0, size.1, format, FLAGS)?;
            let to: ID3D11Texture2D = self.chain.GetBuffer(0)?;
            let turner = Turner::new(&self.gpu, from, size, Colors::Out)?;
            let all = RECT {
                right: picture.0 as i32,
                bottom: picture.1 as i32,
                ..Default::default()
            };
            turner.place(all, place(size, picture));
            let view = turner.target(&to)?;
            self.target = Some((turner, view));
        }
        self.sizes = sizes;
        Ok(true)
    }
    /// `picture`: how much of the surface is the picture. The rest only fills up
    /// whole blocks.
    pub fn draw(&mut self, from: &Surface, picture: (u32, u32)) -> crate::Result<()> {
        let mut draw = || -> Win<()> {
            let mut like = D3D11_TEXTURE2D_DESC::default();
            // SAFETY: writes one structure.
            unsafe { from.texture.GetDesc(&mut like) };
            let whole = (like.Width, like.Height);
            if !self.fit(whole, (picture.0.min(whole.0), picture.1.min(whole.1)))? {
                return Ok(());
            }
            let (turner, to) = some(self.target.as_ref())?;
            turner.turn(&from.texture, from.index, to)?;
            // Never in line: Windows takes the newest at the screen's next turn, or in a
            // game now, in the middle of it.
            let flags = match self.mode {
                Mode::Game => DXGI_PRESENT_ALLOW_TEARING,
                _ => DXGI_PRESENT(0),
            };
            // SAFETY: a chain that lives here.
            unsafe {
                self.chain.Present(0, flags).ok()?;
                (self.context).Flush1(D3D11_CONTEXT_TYPE_ALL, Some(self.drawn.0));
            }
            Ok(())
        };
        draw().map_err(|e| format!("The picture could not be shown: {}", e.message()))
    }
}
impl Show for Shower {
    type Surface = Surface;
    fn show(&mut self, picture: &Surface) -> crate::Result<()> {
        let mut like = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: writes one structure.
        unsafe { picture.texture.GetDesc(&mut like) };
        self.draw(picture, (like.Width, like.Height))
    }
}
/// Wakes a thread that waits.
pub(super) struct Bell(HANDLE);
// SAFETY: Windows lets any thread use it.
unsafe impl Send for Bell {}
// SAFETY: as above.
unsafe impl Sync for Bell {}
impl Bell {
    pub fn new() -> crate::Result<Self> {
        // SAFETY: a plain call. Goes back to silent by itself.
        unsafe { CreateEventW(None, false, false, None) }
            .map(Self)
            .map_err(|e| e.message())
    }
    pub fn ring(&self) {
        // SAFETY: an own handle.
        let _ = unsafe { SetEvent(self.0) };
    }
    /// Waits for it, or `other`, or as long as `most`. Whether it was `other`.
    pub fn wait(&self, other: &Self, most: Us) -> bool {
        // Rather a little too early than a whole millisecond too late.
        let most = (most / 1000).min(1000) as u32;
        // SAFETY: handles of two that live as long as the call.
        let got = unsafe { WaitForMultipleObjects(&[other.0, self.0], false, most) };
        got == WAIT_OBJECT_0
    }
}
impl Drop for Bell {
    fn drop(&mut self) {
        // SAFETY: an own handle, used nowhere else after this.
        let _ = unsafe { CloseHandle(self.0) };
    }
}
