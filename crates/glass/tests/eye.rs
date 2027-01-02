//! The screen of the computer this runs on. Where none can be read, as on GitHub's
//! computers, this checks nothing and says so. What is on it is never written
//! down.
#![cfg(windows)]
use glass::{Build, Capture, Encode, How, win::*, wire::Codec};

#[test]
fn the_screen_is_seen_and_encoded_both_ways() {
    let Some(monitor) = monitors().unwrap_or_default().into_iter().next() else {
        println!("no screen");
        return;
    };
    println!("{:?} at {} a second", monitor.size(), monitor.refresh);
    for by in [By::Duplication, By::Capture] {
        let mut eye = match Eye::with(Some(by), monitor.id, (1280, 1280)) {
            Ok(eye) => eye,
            Err(e) => {
                println!("{by:?}: {e}");
                continue;
            }
        };
        assert_eq!(eye.by(), by);
        // The first one comes although nothing changes.
        let Some((picture, made)) = eye.newest(1_000_000).unwrap() else {
            println!("{by:?}: nothing came, the screen may be off");
            continue;
        };
        assert!(made <= now());
        let (w, h) = eye.size();
        assert!(w <= 1280 && h <= 1280);
        let Ok(mut encoder) = Encoder::new(eye.gpu(), Codec::H264, w, h, 60, 10_000) else {
            println!("{by:?}: no encoder");
            continue;
        };
        let how = How {
            build: Build::Full,
            keep: None,
            kbps: 10_000,
            per_second: 60,
        };
        let e = encoder.encode(&picture, how).unwrap();
        assert!(e.full && e.bytes.len() > 100);
        println!(
            "{by:?}: {w}x{h}, {} bytes, {:?}",
            e.bytes.len(),
            encoder.through
        );
    }
}

/// Host and viewer as they run in the app, with a line that loses every twentieth
/// packet. A screen where nothing moves gives one picture at least.
#[test]
fn the_screen_arrives_in_the_window() {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::{Duration, Instant};
    let Some(monitor) = monitors().unwrap_or_default().into_iter().next() else {
        println!("no screen");
        return;
    };
    let line = || {
        let (to, from) = mpsc::channel::<Vec<u8>>();
        let n = Mutex::new(0u32);
        let out: Out = Arc::new(move |all| {
            for p in all {
                let mut n = n.lock().unwrap();
                *n += 1;
                if !n.is_multiple_of(20) {
                    let _ = to.send(p);
                }
            }
        });
        (out, from)
    };
    let ((there, for_view), (back, for_host)) = (line(), line());
    let looks = Looks {
        title: "Bloop test",
        // Not what comes: the host says so.
        picture: (640, 360),
        size: Some((480, 270)),
        unseen: true,
        front: false,
    };
    let viewing = match Viewing::open(&looks, Codec::H264, glass::Mode::Automatic, back) {
        Ok(v) => Arc::new(v),
        Err(e) => {
            println!("no window: {e}");
            return;
        }
    };
    let wanted = Wanted {
        screen: monitor.id,
        codec: Codec::H264,
        mode: glass::Mode::Automatic,
        most: (1280, 1280),
        per_second: 60,
        room: 1200,
    };
    let (tell, told) = mpsc::channel();
    let hosting = match Hosting::open(&wanted, there, None, move |s| drop(tell.send(s))) {
        Ok(h) => Arc::new(h),
        Err(e) => {
            println!("no host: {e}");
            return;
        }
    };
    let (a, b) = (viewing.clone(), hosting.clone());
    std::thread::spawn(move || for_view.into_iter().for_each(|p| a.read(&p)));
    std::thread::spawn(move || for_host.into_iter().for_each(|p| b.read(&p)));
    let from = Instant::now();
    while from.elapsed() < Duration::from_millis(1500) {
        match told.recv_timeout(Duration::from_millis(20)) {
            Ok(Said::Kind { codec, w, h }) => viewing.kind(codec, w, h),
            Ok(Said::Pointer(s)) => viewing.window().pointer(s),
            Ok(Said::Hidden(h)) => viewing.window().hidden(h),
            Ok(Said::Over(why)) => panic!("{why}"),
            _ => {}
        }
    }
    assert_eq!(viewing.over(), None);
    println!("{} pictures", viewing.shown());
    // Off or asleep, it has nothing to show.
    if hosting.sees() {
        assert!(viewing.shown() > 0);
    }
}
