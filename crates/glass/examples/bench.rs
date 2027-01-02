//! A moving picture through the real encoder, a simulated line and the real
//! decoder. Every picture carries its number as printed blocks, so what comes out
//! says itself which one it is.
//!
//!     cargo run --release -p glass --example bench
//!     cargo run --release -p glass --example bench -- 1920x1080 sharp 5 intel
//!
//! Size, `automatic`, `game` or `sharp`, seconds for each line, `h264` or `hevc`,
//! and a part of the graphics chip's name, in any order. The time the line needs
//! is simulated, that of encoding and decoding is real. Showing the picture is
//! not in it.
//! With `ONLY` in the environment it takes the lines with that in their name.
#[path = "../tests/lab/mod.rs"]
mod lab;
use lab::{MS, Report, Setup, Way, run};

struct Asked {
    size: (u32, u32),
    mode: glass::Mode,
    seconds: f64,
    codec: glass::wire::Codec,
    chip: String,
}
fn asked() -> Asked {
    let mut a = Asked {
        size: (2560, 1440),
        mode: glass::Mode::Game,
        seconds: 1.8,
        codec: glass::wire::Codec::H264,
        chip: String::new(),
    };
    for word in std::env::args().skip(1).map(|w| w.to_lowercase()) {
        let size = word.split_once('x');
        match (&*word, size.map(|(w, h)| (w.parse(), h.parse()))) {
            (_, Some((Ok(w), Ok(h)))) => a.size = (w, h),
            ("game", _) => a.mode = glass::Mode::Game,
            ("sharp", _) => a.mode = glass::Mode::Sharp,
            ("automatic", _) => a.mode = glass::Mode::Automatic,
            ("h264", _) => a.codec = glass::wire::Codec::H264,
            ("hevc", _) => a.codec = glass::wire::Codec::Hevc,
            _ => match word.parse() {
                Ok(seconds) => a.seconds = seconds,
                Err(_) => a.chip = word,
            },
        }
    }
    a
}
fn lines() -> Vec<(String, Way)> {
    let mut all = vec![];
    // As measured between two homes, one of them on a phone.
    let phone = Way {
        trip: 45 * MS,
        kbps: 60_000.,
        holds: 300 * MS,
        sways: 15 * MS,
        ..Way::CABLE
    };
    all.push(("phone".into(), phone));
    for trip in [0, 20, 60, 150] {
        for loss in [0., 1., 5., 10.] {
            let way = Way {
                trip: trip * MS,
                loss,
                kbps: if trip == 0 { 1_000_000. } else { 300_000. },
                ..Way::CABLE
            };
            all.push((format!("{trip} ms, {loss} % lost"), way));
        }
    }
    let wifi = Way {
        trip: 6 * MS,
        loss: 1.,
        burst: 3.,
        jitter: 12 * MS,
        overtake: 1.,
        kbps: 200_000.,
        ..Way::CABLE
    };
    all.push(("Wi-Fi, 6 ms, held up".into(), wifi));
    let far = Way {
        trip: 40 * MS,
        loss: 2.,
        burst: 4.,
        jitter: 25 * MS,
        ..wifi
    };
    all.push(("bad Wi-Fi, 40 ms".into(), far));
    let slow = Way {
        trip: 30 * MS,
        kbps: 15_000.,
        ..Way::CABLE
    };
    all.push(("15 Mbit/s, 30 ms".into(), slow));
    let drops = Way {
        trip: 20 * MS,
        kbps: 300_000.,
        then: Some((900 * MS, 20_000.)),
        ..Way::CABLE
    };
    all.push(("300, then 20 Mbit/s".into(), drops));
    for (name, kbps, holds, free) in [
        ("home, 10 Mbit/s", 10_000., 1_000, 0.),
        ("home, 5 Mbit/s", 5_000., 30, 0.),
        ("home, relay 4 Mbit/s", 4_000., 20_000, 2e6),
    ] {
        let way = Way {
            trip: 40 * MS,
            kbps,
            holds: holds * MS,
            free,
            ..Way::CABLE
        };
        all.push((name.into(), way));
    }
    if let Ok(only) = std::env::var("ONLY") {
        all.retain(|(n, _)| n.contains(&only));
    }
    all
}
fn said(name: &str, r: &Report, more: &str) {
    println!(
        "{name:<22} {:>6.1} {:>6.1} {:>6.1} {:>8.1} {:>7.1} {:>6} {:>7.0} {:>6.0}  {more}",
        r.added[0], r.added[1], r.added[2], r.hand, r.per_second, r.stutters, r.gap, r.mbps
    );
    if r.wrong > 0 {
        println!("  {} wrong pictures", r.wrong);
    }
}
fn head() {
    println!(
        "{:<22} {:>6} {:>6} {:>6} {:>8} {:>7} {:>6} {:>7} {:>6}  enc. dec.   sharpness, PSNR",
        "Line, there and back",
        "added",
        "95 %",
        "most",
        "hand-eye",
        "per s",
        "stops",
        "gap ms",
        "Mbit/s"
    );
}
fn setup(a: &Asked, way: Way) -> Setup {
    Setup {
        way,
        mode: a.mode,
        size: a.size,
        per_second: 120,
        time: ((a.seconds + 0.4) * 1e6) as u64,
        settle: 400 * MS,
        seed: 7,
    }
}

#[cfg(not(windows))]
fn main() {
    let a = asked();
    println!(
        "There is no encoder for this system yet, so it only pretends: 3.5 ms to encode, 2.5 to decode."
    );
    head();
    for (name, way) in lines() {
        said(
            &name,
            &run(&setup(&a, way), &mut lab::Pretend::default()),
            "-",
        );
    }
}
#[cfg(windows)]
fn main() -> glass::Result<()> {
    let a = asked();
    let _awake = glass::win::Awake::new();
    let gpu = (glass::win::gpus()?.into_iter())
        .find(|g| g.name.to_lowercase().contains(&a.chip))
        .ok_or("There is no such graphics chip.")?;
    println!(
        "{}, {:?} {}x{}, {:?}, 120 pictures a second",
        gpu.name, a.codec, a.size.0, a.size.1, a.mode
    );
    head();
    let scene = real::Scene::new(&gpu, a.size.0 as usize, a.size.1 as usize)?;
    for (name, way) in lines() {
        let mut codec = real::Real::new(&gpu, &scene, a.codec)?;
        let r = run(&setup(&a, way), &mut codec);
        said(&name, &r, &codec.said());
    }
    Ok(())
}

#[cfg(windows)]
mod real {
    use crate::lab::Codec;
    use glass::{Build, Decode, Encode, Encoded, How, Us, win::*, wire};
    use std::time::Instant;
    use windows::Win32::Graphics::Direct3D11::*;

    /// Blocks of this many points, one for each bit of the number.
    const BLOCK: usize = 32;
    const BITS: usize = 8;
    /// The pictures begin again after so many. They are all on the chip from the
    /// start, as painting them in between would let it go to sleep.
    const LOOP: usize = 48;
    /// Looked at closely after each line.
    const SAMPLES: usize = 14;

    /// Something like a game: a detailed ground that moves, things that move
    /// against it, and small writing that stays where it is.
    pub struct Scene {
        w: usize,
        h: usize,
        paints: Vec<Vec<u8>>,
        pictures: Vec<Surface>,
    }
    /// Back and forth, so that the loop has no jump.
    fn swing(t: usize, most: usize) -> usize {
        most * (LOOP / 2 - (t % LOOP).abs_diff(LOOP / 2)) / (LOOP / 2)
    }
    fn ground(wide: usize, high: usize) -> Vec<u8> {
        let mut dice = crate::lab::Dice::new(1);
        let mut ground = vec![20u8; wide * high];
        // Rough shapes with finer ones on them, and a little grain.
        for (size, much) in [(128, 70.), (48, 50.), (16, 40.), (5, 30.)] {
            let across = wide / size + 2;
            let grid: Vec<f32> = (0..across * (high / size + 2))
                .map(|_| dice.roll() as f32 * much)
                .collect();
            for y in 0..high {
                for x in 0..wide {
                    let (gx, gy) = (x / size, y / size);
                    let fx = (x % size) as f32 / size as f32;
                    let fy = (y % size) as f32 / size as f32;
                    let at = |a: usize, b: usize| grid[(gy + b) * across + gx + a];
                    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * fx;
                    let low = at(0, 1) + (at(1, 1) - at(0, 1)) * fx;
                    ground[y * wide + x] += (top + (low - top) * fy) as u8;
                }
            }
        }
        (ground.iter_mut()).for_each(|p| *p += (dice.roll() * 6.) as u8);
        ground
    }
    impl Scene {
        pub fn new(gpu: &Gpu, w: usize, h: usize) -> glass::Result<Self> {
            let wide = w + 512;
            let ground = ground(wide, h + 256);
            let paints: Vec<_> = (0..LOOP).map(|t| paint(&ground, wide, w, h, t)).collect();
            let mut pictures = vec![];
            for p in &paints {
                let target = D3D11_BIND_RENDER_TARGET.0 as u32;
                let s = (gpu.picture(w as u32, h as u32, D3D11_USAGE_DEFAULT, target, 0))
                    .map_err(|e| e.message())?;
                let (from, line, all) = (p.as_ptr().cast(), w as u32, (w * h) as u32);
                // SAFETY: the bytes are a whole NV12 picture of that size.
                unsafe {
                    gpu.context
                        .UpdateSubresource(&s.texture, 0, None, from, line, all)
                };
                pictures.push(s);
            }
            gpu.finish();
            Ok(Self {
                w,
                h,
                paints,
                pictures,
            })
        }
    }
    /// Picture `t` as NV12.
    fn paint(ground: &[u8], wide: usize, w: usize, h: usize, t: usize) -> Vec<u8> {
        let mut to = vec![128; w * h * 3 / 2];
        let (left, top) = (swing(t, 312), swing(t, 96));
        for y in 0..h {
            let from = (y + top) * wide + left;
            to[y * w..][..w].copy_from_slice(&ground[from..][..w]);
        }
        for i in 0..8 {
            let x = swing(t + i * 5, 300 + i * 90) + i * 60;
            let y = swing(t + i * 11, 200 + i * 40) + i * 30;
            for row in 0..160 {
                to[(y + row) * w + x..][..160].fill((40 + i * 25 + row / 4) as u8);
            }
        }
        // Writing: strokes of a few points.
        for row in 0..(h / 6) {
            for x in 0..w / 4 {
                let ink = row % 14 < 9 && (x * 7 + (x / 9) * (row % 14) * 5) % 9 < 3;
                to[(h - h / 6 + row) * w + x] = if ink { 230 } else { 24 };
            }
        }
        for row in 0..BLOCK {
            for bit in 0..BITS {
                let light = if t >> bit & 1 == 1 { 235 } else { 16 };
                to[row * w + bit * BLOCK..][..BLOCK].fill(light);
            }
        }
        // The color moves too.
        for y in 0..h / 2 {
            let c = (100 + (y + top / 2) / 8 % 56) as u8;
            let line = &mut to[(h + y) * w..][..w];
            (line.as_chunks_mut::<2>().0.iter_mut()).for_each(|p| *p = [c, 228 - c]);
        }
        to
    }

    pub struct Real<'a> {
        gpu: &'a Gpu,
        scene: &'a Scene,
        encoder: Encoder,
        decoder: Decoder,
        /// The decoded picture as the viewer would draw it.
        drawn: Surface,
        number: Surface,
        samples: Vec<(usize, Surface)>,
        sampled: usize,
        newest: u32,
        seen: usize,
        times: [Vec<Us>; 2],
        full: u32,
        kept: u32,
        failed: u32,
        why: String,
    }
    fn since(from: Instant) -> Us {
        from.elapsed().as_micros() as Us
    }
    impl<'a> Real<'a> {
        pub fn new(gpu: &'a Gpu, scene: &'a Scene, codec: wire::Codec) -> glass::Result<Self> {
            let (w, h) = (scene.w as u32, scene.h as u32);
            let read = || {
                let cpu = D3D11_CPU_ACCESS_READ.0 as u32;
                gpu.picture(w, h, D3D11_USAGE_STAGING, 0, cpu)
                    .map_err(|e| e.message())
            };
            let shown = D3D11_BIND_SHADER_RESOURCE.0 as u32;
            Ok(Self {
                gpu,
                scene,
                encoder: Encoder::new(gpu, codec, w, h, 120, 20_000)?,
                decoder: Decoder::new(gpu, codec, w, h)?,
                drawn: (gpu.picture(w, h, D3D11_USAGE_DEFAULT, shown, 0))
                    .map_err(|e| e.message())?,
                number: read()?,
                samples: (0..SAMPLES)
                    .map(|_| Ok((0, read()?)))
                    .collect::<glass::Result<_>>()?,
                sampled: 0,
                newest: 0,
                seen: 0,
                times: [vec![], vec![]],
                full: 0,
                kept: 0,
                failed: 0,
                why: String::new(),
            })
        }
        /// How long the chip took and how much the pictures differ.
        pub fn said(&mut self) -> String {
            let mut sharp = vec![];
            for (t, s) in &self.samples[..self.sampled.min(SAMPLES)] {
                sharp.push(self.differs(*t, s));
            }
            sharp.sort_by(f64::total_cmp);
            let took = self.times.each_mut().map(|all| {
                all.sort_unstable();
                all.get(all.len() / 2).map_or(0., |t| *t as f64 / 1000.)
            });
            let mut said = format!(
                "{:>4.1} {:>4.1}   {:.1} dB, least {:.1}; {} full, {} mended",
                took[0],
                took[1],
                sharp.get(sharp.len() / 2).unwrap_or(&0.),
                sharp.first().unwrap_or(&0.),
                self.full,
                self.kept
            );
            if self.failed > 0 {
                said += &format!("; {} not readable: {}", self.failed, self.why);
            }
            said
        }
        fn differs(&self, t: usize, s: &Surface) -> f64 {
            let (w, h) = (self.scene.w, self.scene.h);
            let mut off = 0u64;
            self.lines(s, |line| {
                for y in 0..h {
                    let was = &self.scene.paints[t][y * w..][..w];
                    off += (line(y).iter().zip(was))
                        .map(|(a, b)| u64::from(a.abs_diff(*b)).pow(2))
                        .sum::<u64>();
                }
            });
            let off = (off as f64 / (w * h) as f64).max(1e-6);
            10. * (255. * 255. / off).log10()
        }
        fn lines<'b>(&self, s: &'b Surface, mut read: impl FnMut(&dyn Fn(usize) -> &'b [u8])) {
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            // SAFETY: lines within the picture, read only while it is mapped.
            unsafe {
                let c = &self.gpu.context;
                c.Map(&s.texture, 0, D3D11_MAP_READ, 0, Some(&mut map))
                    .expect("a picture to read");
                read(&|y| {
                    let at = map.pData.cast::<u8>().add(y * map.RowPitch as usize);
                    std::slice::from_raw_parts(at, self.scene.w)
                });
                c.Unmap(&s.texture, 0);
            }
        }
        fn copy(&self, from: &Surface, to: &Surface, h: usize) {
            // The decoder's pictures are a little higher than ours.
            let part = D3D11_BOX {
                right: self.scene.w as u32,
                bottom: h as u32,
                back: 1,
                ..Default::default()
            };
            // SAFETY: a box within both pictures.
            unsafe {
                let (to, index) = (&to.texture, from.index);
                (self.gpu.context).CopySubresourceRegion(
                    to,
                    0,
                    0,
                    0,
                    0,
                    &from.texture,
                    index,
                    Some(&part),
                );
            }
        }
        /// The number in the picture. Some are kept to be looked at later.
        fn look(&mut self) -> Option<u32> {
            self.copy(&self.drawn, &self.number, BLOCK);
            let mut t = 0;
            self.lines(&self.number, |line| {
                let middle = line(BLOCK / 2);
                let light = |b: &usize| middle[b * BLOCK + BLOCK / 2] > 125;
                t = (0..BITS).filter(light).fold(0, |t, b| t | 1 << b);
            });
            self.seen += 1;
            if self.seen.is_multiple_of(16) {
                let at = self.sampled % SAMPLES;
                self.copy(&self.drawn, &self.samples[at].1, self.scene.h);
                self.samples[at].0 = t.min(LOOP - 1);
                self.sampled += 1;
            }
            // The latest picture with that number.
            let back = (self.newest as usize + LOOP * 8 - t) % LOOP;
            self.newest.checked_sub(back as u32).filter(|_| t < LOOP)
        }
    }
    impl Codec for Real<'_> {
        fn slots(&self) -> u8 {
            self.encoder.slots()
        }
        fn encode(&mut self, n: u32, how: How) -> (Encoded, Us) {
            self.newest = n;
            self.kept += u32::from(matches!(how.build, Build::Kept { .. }));
            let from = Instant::now();
            let picture = &self.scene.pictures[n as usize % LOOP];
            let picture = self.encoder.encode(picture, how).expect("encodes");
            let took = since(from);
            self.times[0].push(took);
            self.full += u32::from(picture.full);
            (picture, took)
        }
        fn decode(&mut self, bytes: &[u8]) -> (Option<u32>, Us) {
            let from = Instant::now();
            let picture = self.decoder.decode(bytes);
            // Decoding goes on beside everything else on the chip. Only a copy of
            // the picture waits for it.
            if let Ok(p) = &picture {
                self.copy(p, &self.drawn, self.scene.h);
            }
            self.gpu.finish();
            let took = since(from);
            self.times[1].push(took);
            match picture {
                Ok(_) => (self.look(), took),
                Err(e) => {
                    self.failed += 1;
                    self.why = e;
                    (None, took)
                }
            }
        }
    }
}
