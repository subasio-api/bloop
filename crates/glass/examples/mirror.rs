//! The whole way on one computer: its real screen, the real encoder, decoder and
//! window. Only the line is missing, which hands every packet over at once.
//!
//!     cargo run --release -p glass --example mirror
//!     cargo run --release -p glass --example mirror -- 8 game hevc
//!
//! Seconds, `automatic`, `game` or `sharp`, `h264` or `hevc`, `full` to fill the
//! screen, `touch` to let the mouse through. A small window with something moving
//! makes the screen change. What is on the screen stays in the graphics chip:
//! nothing of it is written down.
#[cfg(not(windows))]
fn main() {
    println!("Only on Windows so far.");
}
#[cfg(windows)]
fn main() -> glass::Result<()> {
    real::main()
}
#[cfg(windows)]
mod real {
    use glass::{Mode, meter::Step, win::*, wire::Codec};
    use std::sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc,
    };
    use std::time::{Duration, Instant};
    use windows::Win32::Graphics::Direct3D11::*;

    /// Something that moves, as often as the screen can show it.
    fn moving(over: Arc<AtomicBool>) -> glass::Result<()> {
        const W: usize = 640;
        const H: usize = 360;
        let looks = Looks {
            title: "Something that moves",
            picture: (W as u32, H as u32),
            size: Some((W as u32, H as u32)),
            unseen: false,
            front: false,
        };
        let window = Arc::new(Window::open(&looks, |_| {})?);
        let gpu = Arc::new(gpu_of(&window)?);
        let mut pictures = vec![];
        for t in 0..60 {
            let mut p = vec![128u8; W * H * 3 / 2];
            for y in 0..H {
                for x in 0..W {
                    let (a, b) = ((x + t * 32) / 32 % 20, y / 24);
                    p[y * W + x] = (40 + (a * 53 + b * 97) % 170) as u8;
                }
            }
            let bind = D3D11_BIND_RENDER_TARGET.0 as u32;
            let s = (gpu.picture(W as u32, H as u32, D3D11_USAGE_DEFAULT, bind, 0))
                .map_err(|e| e.message())?;
            // SAFETY: the bytes are a whole NV12 picture of that size.
            unsafe {
                let from = p.as_ptr().cast();
                (gpu.context).UpdateSubresource(&s.texture, 0, None, from, W as u32, 0);
            }
            pictures.push(s);
        }
        let mut shower = Shower::new(gpu, window, Mode::Sharp)?;
        for p in pictures.iter().cycle() {
            if over.load(Relaxed) {
                break;
            }
            shower.draw(p, (W as u32, H as u32))?;
        }
        Ok(())
    }
    pub fn main() -> glass::Result<()> {
        let (mut seconds, mut mode, mut codec) = (6., Mode::Game, Codec::H264);
        let (mut full, mut touch) = (false, false);
        for word in std::env::args().skip(1) {
            match &*word {
                "automatic" => mode = Mode::Automatic,
                "game" => mode = Mode::Game,
                "sharp" => mode = Mode::Sharp,
                "h264" => codec = Codec::H264,
                "hevc" => codec = Codec::Hevc,
                "full" => full = true,
                "touch" => touch = true,
                other => seconds = other.parse().unwrap_or(seconds),
            }
        }
        let monitor = monitors()?.into_iter().next().ok_or("no screen")?;
        let size = monitor.size();
        println!(
            "{size:?} at {} a second, {mode:?}, {codec:?}",
            monitor.refresh
        );
        let over = Arc::new(AtomicBool::new(false));
        let ends = over.clone();
        let moving = std::thread::spawn(move || moving(ends));

        let (to_view, for_view) = mpsc::channel::<Vec<u8>>();
        let (to_host, for_host) = mpsc::channel::<Vec<u8>>();
        let bytes = Arc::new(AtomicU64::new(0));
        let sent = bytes.clone();
        let there: Out = Arc::new(move |all| {
            for p in all {
                sent.fetch_add(p.len() as u64, Relaxed);
                let _ = to_view.send(p);
            }
        });
        let back: Out = Arc::new(move |all| {
            for p in all {
                let _ = to_host.send(p);
            }
        });
        let looks = Looks {
            title: "Bloop",
            picture: size,
            size: (!full).then_some((size.0 * 2 / 3, size.1 * 2 / 3)),
            unseen: true,
            front: full || touch,
        };
        let viewing = Arc::new(Viewing::open(&looks, codec, mode, back)?);
        let wanted = Wanted {
            screen: monitor.id,
            codec,
            mode,
            most: size,
            per_second: 120,
            room: 1200,
        };
        let may = touch.then(|| Arc::new(|_| true) as May);
        let (seen, ended) = (Arc::downgrade(&viewing), Arc::new(OnceLock::new()));
        let end = ended.clone();
        let hosting = Arc::new(Hosting::open(&wanted, there, may, move |said| {
            let Some(view) = seen.upgrade() else { return };
            match said {
                Said::Kind { codec, w, h } => view.kind(codec, w, h),
                Said::Pointer(s) => view.window().pointer(s),
                Said::Hidden(h) => view.window().hidden(h),
                Said::Shut(s) => println!("shut: {:?}", s.map(Shut::words)),
                Said::Over(why) => drop(end.set(why)),
            }
        })?);
        let (a, b) = (viewing.clone(), hosting.clone());
        let one = std::thread::spawn(move || {
            let _urgent = Urgent::new();
            for_view.into_iter().for_each(|p| a.read(&p));
        });
        let two = std::thread::spawn(move || {
            let _urgent = Urgent::new();
            for_host.into_iter().for_each(|p| b.read(&p));
        });
        let from = Instant::now();
        let mut settled = 0;
        while from.elapsed().as_secs_f64() < seconds && viewing.over().is_none() {
            std::thread::sleep(Duration::from_millis(50));
            if from.elapsed() < Duration::from_secs(1) {
                settled = bytes.load(Relaxed);
            }
        }
        for step in [
            Step::Encode,
            Step::Line,
            Step::Decode,
            Step::Show,
            Step::All,
            Step::Hand,
        ] {
            if let Some(t) = viewing.took(step) {
                println!("{step:?}: {t:?}");
            }
        }
        let mbps = (bytes.load(Relaxed) - settled) as f64 * 8e-6 / (seconds - 1.).max(0.1);
        println!(
            "{mbps:.1} Mbit/s, may take {}; {} pictures shown",
            hosting.kbps()() / 1000,
            viewing.shown()
        );
        println!("over: {:?} {:?}", viewing.over(), ended.get());
        over.store(true, Relaxed);
        drop((hosting, viewing));
        let _ = moving.join();
        drop((one, two));
        Ok(())
    }
}
