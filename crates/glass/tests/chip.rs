//! What only a real graphics chip can show. Where there is none, as on GitHub's
//! computers, this checks nothing and says so.
#![cfg(windows)]
use glass::{Build, Decode, Encode, How, win::*, wire::Codec};
use windows::Win32::Graphics::Direct3D11::*;

const W: usize = 1280;
const H: usize = 720;

/// No two of them look alike.
fn paint(t: usize) -> Vec<u8> {
    let mut all = vec![128; W * H * 3 / 2];
    for y in 0..H {
        for x in 0..W {
            let (a, b) = ((x + t * 40) / 32, (y + t * 24) / 32);
            all[y * W + x] = (30 + (a * 37 + b * 91 + t * 13) % 190) as u8;
        }
    }
    all
}
/// The mean difference between a decoded picture and the painted one.
fn differs(gpu: &Gpu, s: &Surface, t: usize) -> u64 {
    let cpu = D3D11_CPU_ACCESS_READ.0 as u32;
    let read = gpu
        .picture(W as u32, H as u32, D3D11_USAGE_STAGING, 0, cpu)
        .unwrap();
    let part = D3D11_BOX {
        right: W as u32,
        bottom: H as u32,
        back: 1,
        ..Default::default()
    };
    let was = paint(t);
    let mut map = D3D11_MAPPED_SUBRESOURCE::default();
    // SAFETY: a box within both pictures, and lines within the one that is mapped.
    unsafe {
        let c = &gpu.context;
        c.CopySubresourceRegion(&read.texture, 0, 0, 0, 0, &s.texture, s.index, Some(&part));
        c.Map(&read.texture, 0, D3D11_MAP_READ, 0, Some(&mut map))
            .unwrap();
        let mut off = 0;
        for y in 0..H {
            let at = map.pData.cast::<u8>().add(y * map.RowPitch as usize);
            let line = std::slice::from_raw_parts(at, W);
            off += (line.iter().zip(&was[y * W..]))
                .map(|(a, b)| u64::from(a.abs_diff(*b)))
                .sum::<u64>();
        }
        c.Unmap(&read.texture, 0);
        off / (W * H) as u64
    }
}
/// Pictures get lost, and the next one builds on a kept one: it has to look as
/// if nothing had happened, and so have all after it.
#[test]
fn a_picture_built_on_a_kept_one_is_whole() {
    let _awake = Awake::new();
    let mut checked = 0;
    for gpu in gpus().unwrap() {
        let (w, h) = (W as u32, H as u32);
        let pictures: Vec<_> = (0..34)
            .map(|t| {
                let bind = D3D11_BIND_RENDER_TARGET.0 as u32;
                let s = gpu.picture(w, h, D3D11_USAGE_DEFAULT, bind, 0).unwrap();
                let p = paint(t);
                // SAFETY: the bytes are a whole NV12 picture of that size.
                unsafe {
                    let from = p.as_ptr().cast();
                    gpu.context
                        .UpdateSubresource(&s.texture, 0, None, from, w, w * h);
                }
                s
            })
            .collect();
        let ways = [Through::Nvenc, Through::QuickSync, Through::Windows];
        let all = (ways.iter())
            .flat_map(|t| [(*t, Codec::H264), (*t, Codec::Hevc)])
            .flat_map(|(t, c)| [(t, c, true), (t, c, false)]);
        for (through, codec, direct) in all {
            let mut encoder = match Encoder::with(through, &gpu, codec, w, h, 120, 40_000) {
                Ok(e) => e,
                Err(e) => {
                    println!("{through:?} {codec:?}, direct {direct}: {e}");
                    continue;
                }
            };
            let decoder = if direct {
                Decoder::directly(&gpu, codec, w, h)
            } else {
                Decoder::through_windows(&gpu, codec, w, h)
            };
            let Ok(mut decoder) = decoder else {
                println!(
                    "{} {through:?} {codec:?}, direct {direct}: no decoder here",
                    gpu.name
                );
                continue;
            };
            // One that keeps none has to be right as long as nothing gets lost.
            let keeps = encoder.slots() == 2;
            // The number it builds on and the slot, as `Host` does it: 3 is kept,
            // 5 to 8 get lost, 9 builds on 3 and is kept itself, 12 to 15 get
            // lost, 16 builds on 9, 20 gets lost, 21 builds on 16 and takes its place, and 23 to 26 are all kept.
            // From 11 on the rate is lower, 27 is a new beginning, 31 builds on 28.
            for (n, painted) in pictures.iter().enumerate().take(34).skip(1) {
                let build = match n {
                    1 | 27 => Build::Full,
                    9 => Build::Kept {
                        slot: 0,
                        picture: 3,
                    },
                    16 => Build::Kept {
                        slot: 1,
                        picture: 9,
                    },
                    // One that takes the place of the one it builds on.
                    21 => Build::Kept {
                        slot: 0,
                        picture: 16,
                    },
                    31 => Build::Kept {
                        slot: 0,
                        picture: 28,
                    },
                    _ => Build::Last,
                };
                let keep = match n {
                    3 | 16 | 21 | 24 | 26 | 28 => Some(0),
                    9 | 23 | 25 => Some(1),
                    _ => None,
                };
                let (build, keep) = match build {
                    Build::Kept { .. } if !keeps => (Build::Last, None),
                    _ => (build, keep.filter(|_| keeps)),
                };
                let how = How {
                    build,
                    keep,
                    kbps: if n < 11 { 40_000 } else { 25_000 },
                    per_second: 120,
                };
                let picture = encoder.encode(painted, how).unwrap();
                assert_eq!(
                    picture.full,
                    n == 1 || n == 27,
                    "{} {through:?} {codec:?}, direct {direct} {n}",
                    gpu.name
                );
                if keeps
                    && ((5..9).contains(&n) || (12..16).contains(&n) || [20, 29, 30].contains(&n))
                {
                    continue;
                }
                let s = decoder
                    .decode(&picture.bytes)
                    .map_err(|e| format!("{n}: {e}"))
                    .unwrap();
                let off = differs(&gpu, &s, n);
                assert!(
                    off < 12,
                    "{} {through:?} {codec:?}, direct {direct}: picture {n} differs by {off}",
                    gpu.name
                );
            }
            println!("{} {through:?} {codec:?}, direct {direct}: right", gpu.name);
            checked += 1;
        }
    }
    println!("{checked} encoders checked");
}
/// The rate of the line goes up and down all the time. At this size some encoders
/// take less than one could ask for.
#[test]
fn a_large_picture_takes_any_rate() {
    for gpu in gpus().unwrap() {
        let (w, h) = (3840, 2160);
        let bind = D3D11_BIND_RENDER_TARGET.0 as u32;
        let s = gpu.picture(w, h, D3D11_USAGE_DEFAULT, bind, 0).unwrap();
        for codec in [Codec::H264, Codec::Hevc] {
            let Ok(mut encoder) = Encoder::new(&gpu, codec, w, h, 120, 20_000) else {
                continue;
            };
            for (n, kbps) in [
                20_000, 90_000, 1_000, 115_000, 139_000, 200_000, 60_000, 250_000, 300_000,
                2_000_000, 5_000, 130_000,
            ]
            .into_iter()
            .enumerate()
            {
                let how = How {
                    build: if n == 0 { Build::Full } else { Build::Last },
                    keep: None,
                    kbps,
                    per_second: 120,
                };
                let e = encoder.encode(&s, how);
                let e = e.map_err(|e| format!("{} {codec:?} {kbps}: {e}", gpu.name));
                assert_eq!(e.unwrap().full, n == 0);
            }
        }
    }
}
/// On a slow line rate and pictures a second change all the time. A picture that begins
/// anew for that is large and coarse, just when there is no room for it.
#[test]
fn another_rate_or_fewer_pictures_never_begin_anew() {
    for gpu in gpus().unwrap() {
        let (w, h) = (W as u32, H as u32);
        let bind = D3D11_BIND_RENDER_TARGET.0 as u32;
        let s = gpu.picture(w, h, D3D11_USAGE_DEFAULT, bind, 0).unwrap();
        for through in [Through::Nvenc, Through::QuickSync, Through::Windows] {
            let made = Encoder::with(through, &gpu, Codec::H264, w, h, 120, 20_000);
            let Ok(mut encoder) = made else {
                continue;
            };
            let full = |n: usize| {
                let how = How {
                    build: if n == 0 { Build::Full } else { Build::Last },
                    keep: None,
                    kbps: [20_000, 3_000, 8_000, 1_000][n / 3 % 4],
                    per_second: [120, 60, 30][n / 5 % 3],
                };
                encoder.encode(&s, how).unwrap().full
            };
            let full: Vec<_> = (0..40).map(full).enumerate().filter(|f| f.1).collect();
            assert_eq!(full, [(0, true)], "{} {through:?}", gpu.name);
            println!("{} {through:?}: fine", gpu.name);
        }
    }
}
