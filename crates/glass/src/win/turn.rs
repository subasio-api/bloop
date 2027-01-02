use super::*;
use std::mem::ManuallyDrop;

/// Which way the colors go. On the way they are those of HDTV.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Colors {
    /// From the screen to what an encoder takes.
    In,
    /// From the decoder to the window.
    Out,
}
/// Changes colors and size on the part of the chip made for it, so that nothing
/// leaves the chip and a game's own work is not in the way.
pub(super) struct Turner {
    video: ID3D11VideoDevice,
    context: ID3D11VideoContext,
    what: ID3D11VideoProcessorEnumerator,
    turner: ID3D11VideoProcessor,
}
impl Turner {
    pub fn new(gpu: &Gpu, from: (u32, u32), to: (u32, u32), colors: Colors) -> Win<Self> {
        let rate = DXGI_RATIONAL {
            Numerator: 120,
            Denominator: 1,
        };
        let about = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: from.0,
            InputHeight: from.1,
            OutputFrameRate: rate,
            OutputWidth: to.0,
            OutputHeight: to.1,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
        };
        // SAFETY: calls on objects that live here, with locals as arguments.
        unsafe {
            let video: ID3D11VideoDevice = gpu.device.cast()?;
            let context: ID3D11VideoContext = gpu.context.cast()?;
            let what = video.CreateVideoProcessorEnumerator(&about)?;
            let turner = video.CreateVideoProcessor(&what, 0)?;
            // Nothing that is meant to make films look better.
            context.VideoProcessorSetStreamAutoProcessingMode(&turner, 0, false);
            let rgb = DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709;
            let yuv = DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709;
            let (from, to) = match colors {
                Colors::In => (rgb, yuv),
                Colors::Out => (yuv, rgb),
            };
            let new: ID3D11VideoContext1 = context.cast()?;
            new.VideoProcessorSetStreamColorSpace1(&turner, 0, from);
            new.VideoProcessorSetOutputColorSpace1(&turner, to);
            Ok(Self {
                video,
                context,
                what,
                turner,
            })
        }
    }
    /// Screens can stand on their side.
    pub fn rotate(&self, how: DXGI_MODE_ROTATION) {
        let how = match how {
            DXGI_MODE_ROTATION_ROTATE90 => D3D11_VIDEO_PROCESSOR_ROTATION_90,
            DXGI_MODE_ROTATION_ROTATE180 => D3D11_VIDEO_PROCESSOR_ROTATION_180,
            DXGI_MODE_ROTATION_ROTATE270 => D3D11_VIDEO_PROCESSOR_ROTATION_270,
            _ => return,
        };
        // SAFETY: sets a value of an object that lives here.
        unsafe {
            (self.context).VideoProcessorSetStreamRotation(&self.turner, 0, true, how);
        }
    }
    /// Which part is taken, and where it goes. The rest becomes black.
    pub fn place(&self, from: RECT, to: RECT) {
        // SAFETY: as above.
        unsafe {
            let (c, t) = (&self.context, &self.turner);
            c.VideoProcessorSetStreamSourceRect(t, 0, true, Some(&from));
            c.VideoProcessorSetStreamDestRect(t, 0, true, Some(&to));
        }
    }
    /// What it can write to.
    pub fn target(&self, to: &ID3D11Texture2D) -> Win<ID3D11VideoProcessorOutputView> {
        let which = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
            ..Default::default()
        };
        let mut view = None;
        // SAFETY: as above.
        unsafe {
            (self.video).CreateVideoProcessorOutputView(to, &self.what, &which, Some(&mut view))?;
        }
        some(view)
    }
    pub fn turn(
        &self,
        from: &ID3D11Texture2D,
        index: u32,
        to: &ID3D11VideoProcessorOutputView,
    ) -> Win<()> {
        let which = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPIV {
                    MipSlice: 0,
                    ArraySlice: index,
                },
            },
        };
        let mut view = None;
        // SAFETY: as above. The view is let go of exactly once, after its use.
        unsafe {
            (self.video).CreateVideoProcessorInputView(
                from,
                &self.what,
                &which,
                Some(&mut view),
            )?;
            let mut stream = [D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(view),
                ..Default::default()
            }];
            let done = self.context.VideoProcessorBlt(&self.turner, to, 0, &stream);
            ManuallyDrop::drop(&mut stream[0].pInputSurface);
            done
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Build, Decode, Encode, How};

    /// Not whole blocks high, so that the decoder's pictures are higher.
    const W: u32 = 320;
    const H: u32 = 180;
    /// Blue, green, red.
    const COLORS: [[u8; 3]; 8] = [
        [0, 0, 0],
        [255, 255, 255],
        [0, 0, 255],
        [0, 255, 0],
        [255, 0, 0],
        [128, 128, 128],
        [40, 160, 220],
        [20, 20, 20],
    ];
    fn picture(gpu: &Gpu, usage: D3D11_USAGE, bind: i32, cpu: i32) -> ID3D11Texture2D {
        let like = D3D11_TEXTURE2D_DESC {
            Width: W,
            Height: H,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: usage,
            BindFlags: bind as u32,
            CPUAccessFlags: cpu as u32,
            MiscFlags: 0,
        };
        let mut t = None;
        // SAFETY: both pointers are to locals.
        unsafe { (gpu.device.CreateTexture2D(&like, None, Some(&mut t))).unwrap() };
        t.unwrap()
    }
    fn whole(w: u32, h: u32) -> RECT {
        RECT {
            right: w as i32,
            bottom: h as i32,
            ..Default::default()
        }
    }
    /// The way of every picture: from the screen's colors through encoder and
    /// decoder back to the screen's.
    #[test]
    fn colors_and_edges_come_out_as_they_went_in() {
        for gpu in gpus().unwrap() {
            let mut from = vec![0u8; (W * H * 4) as usize];
            for (i, p) in from.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (i as u32 % W, i as u32 / W);
                let c = COLORS[((x / 80) + (y / 90) * 4) as usize];
                *p = [c[0], c[1], c[2], 255];
            }
            let target = D3D11_BIND_RENDER_TARGET.0;
            let screen = picture(&gpu, D3D11_USAGE_DEFAULT, target, 0);
            // SAFETY: the bytes are a whole picture of that size.
            unsafe {
                let at = from.as_ptr().cast();
                (gpu.context).UpdateSubresource(&screen, 0, None, at, W * 4, 0);
            }
            let turner = Turner::new(&gpu, (W, H), (W, H), Colors::In).unwrap();
            turner.place(whole(W, H), whole(W, H));
            let bind = target as u32;
            let sent = (gpu.picture(W, H, D3D11_USAGE_DEFAULT, bind, 0)).unwrap();
            turner
                .turn(&screen, 0, &turner.target(&sent.texture).unwrap())
                .unwrap();
            for codec in [Codec::H264, Codec::Hevc] {
                let Ok(mut encoder) = Encoder::new(&gpu, codec, W, H, 60, 20_000) else {
                    continue;
                };
                let mut decoder = Decoder::new(&gpu, codec, W, H).unwrap();
                let how = |build| How {
                    build,
                    keep: None,
                    kbps: 20_000,
                    per_second: 60,
                };
                let mut came = None;
                for build in [Build::Full, Build::Last, Build::Last] {
                    let e = encoder.encode(&sent, how(build)).unwrap();
                    came = Some(decoder.decode(&e.bytes).unwrap());
                }
                let came = came.unwrap();
                let mut like = D3D11_TEXTURE2D_DESC::default();
                // SAFETY: writes one structure.
                unsafe { came.texture.GetDesc(&mut like) };
                let size = (like.Width, like.Height);
                let back = Turner::new(&gpu, size, (W, H), Colors::Out).unwrap();
                back.place(whole(W, H), whole(W, H));
                let window = picture(&gpu, D3D11_USAGE_DEFAULT, target, 0);
                back.turn(&came.texture, came.index, &back.target(&window).unwrap())
                    .unwrap();
                let read = picture(&gpu, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0);
                let mut map = D3D11_MAPPED_SUBRESOURCE::default();
                // SAFETY: lines within the picture, read only while it is mapped.
                unsafe {
                    let c = &gpu.context;
                    c.CopyResource(&read, &window);
                    c.Map(&read, 0, D3D11_MAP_READ, 0, Some(&mut map)).unwrap();
                    for (i, color) in COLORS.iter().enumerate() {
                        // The middle, and close to the edges of the picture.
                        let (left, top) = (i as u32 % 4 * 80, i as u32 / 4 * 90);
                        let edge = if top == 0 { 1 } else { 88 };
                        for (x, y) in [(40, 45), (40, edge)] {
                            let at = (top + y) * map.RowPitch + (left + x) * 4;
                            let p = map.pData.cast::<u8>().add(at as usize);
                            for (n, was) in color.iter().enumerate() {
                                let is = p.add(n).read();
                                assert!(
                                    is.abs_diff(*was) <= 8,
                                    "{} {codec:?}: {color:?} became {is} in {n} at {x},{y}",
                                    gpu.name
                                );
                            }
                        }
                    }
                    c.Unmap(&read, 0);
                }
                println!("{} {codec:?}: right", gpu.name);
            }
        }
    }
}
