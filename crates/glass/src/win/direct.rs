use super::{raw::Block, *};
use crate::{Decode, h264, hevc};
use std::sync::Arc;

const H264: GUID = GUID::from_u128(0x1b81be68_a0c7_11d3_b984_00c04f2e73c5);
const HEVC: GUID = GUID::from_u128(0x5b11d51b_2f4c_4452_bcc3_09f2a1160cc0);
/// More than any encoder here makes a picture build on, plus those being shown.
const SURFACES: usize = 20;
/// No earlier picture.
const NONE: u8 = 0xFF;

enum Reader {
    H264(Box<h264::Reader>),
    Hevc(hevc::Reader),
}
/// The part of the graphics chip that decodes, told directly what to do with each
/// picture.
pub struct Direct {
    reader: Reader,
    video: ID3D11VideoContext,
    context: ID3D11DeviceContext,
    decoder: ID3D11VideoDecoder,
    texture: ID3D11Texture2D,
    views: Vec<ID3D11VideoDecoderOutputView>,
    /// Nobody but us has it: it can be written to.
    free: Vec<Arc<()>>,
    size: (u32, u32),
    n: u32,
}
// SAFETY: used by one thread at a time, and the chip's context guards itself.
unsafe impl Send for Direct {}

fn broken(why: &str) -> Error {
    Error::new(E_FAIL, why)
}
/// What is handed over for one picture.
struct Order {
    about: Vec<u8>,
    tables: Vec<u8>,
    slices: Vec<(usize, usize)>,
}
fn copy<const N: usize>(b: &mut Block<N>, len: usize) -> Vec<u8> {
    (0..len).map(|i| b.get::<u8>(i)).collect()
}
impl Direct {
    pub fn open(gpu: &Gpu, codec: Codec, w: u32, h: u32) -> Win<Self> {
        let (kind, reader, step) = match codec {
            Codec::H264 => (H264, Reader::H264(Box::default()), 16),
            Codec::Hevc => (HEVC, Reader::Hevc(hevc::Reader::default()), 128),
            Codec::Av1 => return Err(E_NOTIMPL.into()),
        };
        // Pictures are made of whole blocks, so they are a little larger than what is
        // shown of them.
        let (wide, high) = (w.next_multiple_of(step), h.next_multiple_of(step));
        let video: ID3D11VideoDevice = gpu.device.cast()?;
        let like = D3D11_VIDEO_DECODER_DESC {
            Guid: kind,
            SampleWidth: wide,
            SampleHeight: high,
            OutputFormat: DXGI_FORMAT_NV12,
        };
        // SAFETY: calls on objects that live here, with locals as arguments.
        unsafe {
            if !video
                .CheckVideoDecoderFormat(&kind, DXGI_FORMAT_NV12)?
                .as_bool()
            {
                return Err(broken("the chip can't"));
            }
            let mut config = None;
            for i in 0..video.GetVideoDecoderConfigCount(&like)? {
                let mut c = D3D11_VIDEO_DECODER_CONFIG::default();
                video.GetVideoDecoderConfig(&like, i, &mut c)?;
                // Whole slices as they came, with only their places.
                let raw = if codec == Codec::H264 { 2 } else { 1 };
                if c.ConfigBitstreamRaw == raw {
                    config = Some(c);
                    break;
                }
            }
            let config = config.ok_or(broken("the chip wants it in another way"))?;
            let decoder = video.CreateVideoDecoder(&like, &config)?;
            let about = D3D11_TEXTURE2D_DESC {
                Width: wide,
                Height: high,
                MipLevels: 1,
                ArraySize: SURFACES as u32,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_DECODER.0 as u32,
                ..Default::default()
            };
            let mut texture = None;
            gpu.device
                .CreateTexture2D(&about, None, Some(&mut texture))?;
            let texture = some(texture)?;
            let mut views = vec![];
            for i in 0..SURFACES as u32 {
                let which = D3D11_VIDEO_DECODER_OUTPUT_VIEW_DESC {
                    DecodeProfile: kind,
                    ViewDimension: D3D11_VDOV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_DECODER_OUTPUT_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_VDOV { ArraySlice: i },
                    },
                };
                let mut view = None;
                video.CreateVideoDecoderOutputView(&texture, &which, Some(&mut view))?;
                views.push(some(view)?);
            }
            Ok(Self {
                reader,
                video: gpu.context.cast()?,
                context: gpu.context.clone(),
                decoder,
                texture,
                views,
                free: (0..SURFACES).map(|_| Arc::new(())).collect(),
                size: (w, h),
                n: 0,
            })
        }
    }
    /// One that no picture builds on and nobody shows.
    fn empty(&self, used: &[usize]) -> Win<usize> {
        (0..SURFACES)
            .find(|i| !used.contains(i) && Arc::strong_count(&self.free[*i]) == 1)
            .ok_or(broken("too many pictures are held at once"))
    }
    fn fits(&self, wide: u32, high: u32, step: u32) -> Win<()> {
        let (w, h) = self.size;
        if wide.next_multiple_of(step) != w.next_multiple_of(step)
            || high.next_multiple_of(step) != h.next_multiple_of(step)
        {
            return Err(broken("it has another size"));
        }
        Ok(())
    }
    fn picture(&mut self, bytes: &[u8]) -> Win<Surface> {
        self.n = self.n.wrapping_add(1).max(1);
        let n = self.n;
        let to;
        match &mut self.reader {
            Reader::H264(r) => {
                let p = r.read(bytes).map_err(broken)?;
                let used: Vec<usize> = r.refs().iter().filter_map(|r| r.surface).collect();
                let refs = r.refs().to_vec();
                self.fits(p.sps.wide * 16, p.sps.high * 16, 16)?;
                to = self.empty(&used)?;
                self.order(bytes, to, h264_order(&p, &refs, to, n))?;
                if let Reader::H264(r) = &mut self.reader {
                    r.done(&p, to);
                }
            }
            Reader::Hevc(r) => {
                let p = r.read(bytes).map_err(broken)?;
                let used: Vec<usize> = p.refs.iter().map(|r| r.surface).collect();
                self.fits(p.sps.wide, p.sps.high, 64)?;
                to = self.empty(&used)?;
                self.order(bytes, to, hevc_order(&p, to, n))?;
                if let Reader::Hevc(r) = &mut self.reader {
                    r.done(&p, to);
                }
            }
        }
        Ok(Surface {
            texture: self.texture.clone(),
            index: to as u32,
            _held: Some(Held::Direct(self.free[to].clone())),
        })
    }
    fn order(&self, bytes: &[u8], to: usize, order: Order) -> Win<()> {
        // Every slice with its beginning, one after another, and where each is.
        let mut data = Vec::with_capacity(bytes.len() + 256);
        let mut places = vec![];
        for (from, end) in order.slices {
            let at = data.len() as u32;
            data.extend([0, 0, 1]);
            data.extend(&bytes[from..end]);
            places.extend(at.to_le_bytes());
            places.extend((data.len() as u32 - at).to_le_bytes());
            places.extend([0, 0]);
        }
        // The chip reads whole blocks, and what is behind the end belongs to the
        // last slice.
        let more = data.len().next_multiple_of(128) - data.len();
        data.resize(data.len() + more, 0);
        let last = places.len() - 6;
        let len = u32::from_le_bytes(places[last..last + 4].try_into().expect("four bytes"));
        places[last..last + 4].copy_from_slice(&(len + more as u32).to_le_bytes());
        // SAFETY: calls on objects that live here. Each buffer is written only as far
        // as the chip says it goes.
        unsafe {
            let mut tries = 0;
            // It is still busy with the one before for a moment.
            while let Err(e) =
                (self.video).DecoderBeginFrame(&self.decoder, &self.views[to], 0, None)
            {
                tries += 1;
                if tries > 2_000 {
                    return Err(e);
                }
                std::thread::yield_now();
            }
            let done = self.fill(&order.about, &order.tables, &places, &data);
            let end = self.video.DecoderEndFrame(&self.decoder);
            done?;
            end?;
            // Now, not when there is more to do.
            self.context.Flush();
        }
        Ok(())
    }
    unsafe fn fill(&self, about: &[u8], tables: &[u8], places: &[u8], data: &[u8]) -> Win<()> {
        // SAFETY: as in `order`.
        unsafe {
            let mut all = vec![];
            for (kind, from) in [
                (D3D11_VIDEO_DECODER_BUFFER_PICTURE_PARAMETERS, about),
                (
                    D3D11_VIDEO_DECODER_BUFFER_INVERSE_QUANTIZATION_MATRIX,
                    tables,
                ),
                (D3D11_VIDEO_DECODER_BUFFER_SLICE_CONTROL, places),
                (D3D11_VIDEO_DECODER_BUFFER_BITSTREAM, data),
            ] {
                if from.is_empty() {
                    continue;
                }
                let (mut len, mut at) = (0, std::ptr::null_mut());
                (self.video).GetDecoderBuffer(&self.decoder, kind, &mut len, &mut at)?;
                let fits = from.len() <= len as usize && !at.is_null();
                if fits {
                    std::ptr::copy_nonoverlapping(from.as_ptr(), at.cast(), from.len());
                }
                self.video.ReleaseDecoderBuffer(&self.decoder, kind)?;
                if !fits {
                    return Err(broken("the picture is too large for the chip"));
                }
                all.push(D3D11_VIDEO_DECODER_BUFFER_DESC {
                    BufferType: kind,
                    DataSize: from.len() as u32,
                    ..Default::default()
                });
            }
            self.video.SubmitDecoderBuffers(&self.decoder, &all)
        }
    }
}
fn h264_order(p: &h264::Picture, refs: &[h264::Ref], to: usize, n: u32) -> Order {
    let (sps, pps) = (&p.sps, &p.pps);
    let mut b = Block::<130>::new();
    b.set(0, sps.wide as u16 - 1).set(2, sps.high as u16 - 1);
    b.set(4, to as u8).set(5, sps.refs as u8);
    let bit = |on: bool, at: u16| u16::from(on) << at;
    // 4:2:0, slices in order, whole pictures.
    b.set(
        6,
        1 << 4
            | bit(p.reference, 6)
            | bit(pps.constrained, 7)
            | bit(pps.weighted, 8)
            | (pps.weighted_b as u16) << 9
            | 1 << 11
            | 1 << 12
            | bit(pps.transform_8x8, 13)
            | bit(true, 14)
            | bit(p.intra, 15),
    );
    // Says that the numbers at the end are filled in as well.
    b.set(10, 3u16).set(12, n).set(171, 1u8);
    b.set(32, p.order).set(36, p.order);
    let mut used = 0u32;
    for i in 0..16 {
        b.set(16 + i, NONE);
    }
    for (i, (r, surface)) in (refs.iter())
        .filter_map(|r| Some((r, r.surface?)))
        .take(16)
        .enumerate()
    {
        b.set(16 + i, surface as u8 | u8::from(r.slot.is_some()) << 7);
        b.set(40 + i * 8, r.order).set(44 + i * 8, r.order);
        b.set(176 + i * 2, r.slot.unwrap_or(r.num) as u16);
        used |= 3 << (i * 2);
    }
    b.set(208, used);
    b.set(168, pps.qs as i8).set(172, pps.qp as i8);
    b.set(169, pps.chroma_qp[0] as i8)
        .set(170, pps.chroma_qp[1] as i8);
    b.set(173, pps.active[0] as u8)
        .set(174, pps.active[1] as u8);
    b.set(214, p.num as u16).set(216, sps.num_bits as u8 - 4);
    b.set(217, sps.order as u8);
    b.set(218, sps.order_bits.saturating_sub(4) as u8);
    for (at, on) in [
        (220, sps.direct_8x8),
        (221, pps.cabac),
        (222, pps.order_present),
        (225, pps.deblocking),
        (226, pps.redundant),
    ] {
        b.set(at, u8::from(on));
    }
    Order {
        about: copy(&mut b, 1040),
        // All the same: no tables of its own.
        tables: vec![16; 224],
        slices: p.slices.clone(),
    }
}
fn hevc_order(p: &hevc::Picture, to: usize, n: u32) -> Order {
    let (sps, pps) = (&p.sps, &p.pps);
    let mut b = Block::<29>::new();
    let bit = |on: bool, at: u32| u32::from(on) << at;
    b.set(0, (sps.wide >> sps.block[0]) as u16);
    b.set(2, (sps.high >> sps.block[0]) as u16);
    b.set(4, (1 | (sps.order_bits - 4) << 9) as u16);
    b.set(6, to as u8).set(7, sps.refs as u8);
    for (at, x) in [
        (8, sps.block[0] - 3),
        (9, sps.block[1]),
        (10, sps.transform[0] - 2),
        (11, sps.transform[1]),
        (12, sps.depth[0]),
        (13, sps.depth[1]),
        (14, sps.shorts),
        (15, sps.longs.unwrap_or(0)),
        (16, pps.active[0]),
        (17, pps.active[1]),
        (19, p.made_from),
        (116, pps.qp_delta.unwrap_or(0)),
        (119, pps.merge),
    ] {
        b.set(at, x as u8);
    }
    b.set(18, pps.qp as i8).set(20, p.short_bits as u16);
    b.set(
        24,
        bit(sps.asymmetric, 1)
            | bit(sps.sample_offset, 2)
            | bit(sps.longs.is_some(), 17)
            | bit(sps.motion, 18)
            | bit(sps.smooth, 19)
            | bit(pps.dependent, 20)
            | bit(pps.output_flag, 21)
            | pps.extra_bits << 22
            | bit(pps.sign_hiding, 25)
            | bit(pps.cabac_init, 26),
    );
    b.set(
        28,
        bit(pps.constrained, 0)
            | bit(pps.skip, 1)
            | bit(pps.qp_delta.is_some(), 2)
            | bit(pps.slice_chroma_qp, 3)
            | bit(pps.weighted[0], 4)
            | bit(pps.weighted[1], 5)
            | bit(pps.bypass, 6)
            | bit(pps.sync, 8)
            | bit(pps.filter_across, 11)
            | bit(pps.filter_override, 12)
            | bit(pps.filter_off, 13)
            | bit(pps.lists, 14)
            | bit(pps.extension, 15)
            | bit(p.full, 16)
            | bit(p.full, 17)
            | bit(p.intra, 18),
    );
    b.set(32, pps.chroma_qp[0] as i8)
        .set(33, pps.chroma_qp[1] as i8);
    b.set(117, pps.filter[0] as i8)
        .set(118, pps.filter[1] as i8);
    b.set(120, p.order).set(228, n);
    for i in 0..15 {
        b.set(124 + i, NONE);
    }
    for (i, r) in p.refs.iter().enumerate().take(15) {
        b.set(124 + i, r.surface as u8 | u8::from(r.long) << 7);
        b.set(140 + i * 4, r.order);
    }
    for (at, list) in [(200, &p.before), (208, &p.after), (216, &p.long)] {
        for i in 0..8 {
            // One that never arrived has its place all the same, or the chip would
            // take the wrong one of those behind it.
            let which = list.get(i).map(|x| x.unwrap_or(0));
            let there = which.filter(|_| !p.refs.is_empty());
            b.set(at + i, there.map_or(NONE, |x| x as u8));
        }
    }
    Order {
        about: copy(&mut b, 232),
        tables: vec![],
        slices: p.slices.clone(),
    }
}
impl Decode for Direct {
    type Surface = Surface;
    fn decode(&mut self, bytes: &[u8]) -> crate::Result<Surface> {
        self.picture(bytes)
            .map_err(|e| format!("The picture could not be read: {e}"))
    }
}
