//! Mouse and keys the whole way through Windows: sent like those of a viewer, and
//! received by the viewer's own window.
//!
//! It takes the front for a moment and moves the real pointer, so it only runs
//! when asked: `cargo test -p glass --test hand -- --ignored --nocapture`
#![cfg(windows)]
use glass::{input::Touch, win::*};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};
use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::*};

const F24: u8 = 0x73;

#[test]
#[ignore = "moves the real pointer"]
fn what_is_done_there_arrives_in_the_window() {
    let monitor = monitors().unwrap().remove(0);
    let (w, h) = monitor.size();
    let (tell, told) = mpsc::channel();
    let mut before = POINT::default();
    // SAFETY: writes one point.
    unsafe { GetCursorPos(&mut before).unwrap() };
    let looks = Looks {
        title: "Bloop test",
        picture: (w, h),
        size: None,
        unseen: true,
        front: true,
    };
    let window = Window::open(&looks, move |did| {
        let _ = tell.send((did, Instant::now()));
    })
    .unwrap();
    std::thread::sleep(Duration::from_millis(400));
    // Only what was asked for: the window tells of more, such as `Rest`.
    let wait = |want: &dyn Fn(Did) -> bool| {
        let until = Instant::now() + Duration::from_millis(500);
        while let Ok((did, at)) = told.recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            if want(did) {
                return Some((did, at));
            }
        }
        None
    };
    let mut fingers = Fingers::new(&monitor);
    println!("shut: {:?}", shut());

    // A place on the screen is the same place in a picture that fills it.
    let mut took = vec![];
    for (x, y) in [(30_000, 30_000), (40_000, 20_000), (32_768, 32_768)] {
        let from = Instant::now();
        fingers.touch(&[Touch::At { x, y }]).unwrap();
        let near = |a: u16, b: u16| a.abs_diff(b) < 70;
        let got = wait(&|d| matches!(d, Did::At { x: a, y: b } if near(a, x) && near(b, y)));
        let Some((_, at)) = got else {
            panic!("the pointer didn't arrive. Was another window in front?");
        };
        took.push(at - from);
    }
    println!("place: {took:?}");
    let mut took = vec![];
    for down in [true, false].repeat(5) {
        let from = Instant::now();
        fingers.touch(&[Touch::Key { key: F24, down }]).unwrap();
        let (_, at) = wait(&|d| d == Did::Key { key: F24, down }).expect("the key");
        took.push(at - from);
    }
    println!("key: {took:?}");
    for (button, down) in [(0, true), (0, false), (4, true), (4, false)] {
        fingers.touch(&[Touch::Button { button, down }]).unwrap();
        wait(&|d| d == Did::Button { button, down }).expect("the button");
    }
    fingers.touch(&[Touch::Wheel { x: 0, y: -120 }]).unwrap();
    wait(&|d| d == Did::Wheel { x: 0, y: -120 }).expect("the wheel");

    // A program there hides the pointer: then the mouse itself counts, however
    // far the pointer could still go.
    window.hidden(true);
    std::thread::sleep(Duration::from_millis(50));
    let mut took = vec![];
    for x in [3, -3, 2, -2, 500, -500] {
        let from = Instant::now();
        fingers.touch(&[Touch::Move { x, y: 1 }]).unwrap();
        let (_, at) = wait(&|d| d == Did::Moved { x, y: 1 }).expect("the movement");
        took.push(at - from);
    }
    println!("movement: {took:?}");
    window.hidden(false);

    // What is held is let go when it ends, however it ends.
    fingers
        .touch(&[Touch::Key {
            key: F24,
            down: true,
        }])
        .unwrap();
    wait(&|d| {
        d == Did::Key {
            key: F24,
            down: true,
        }
    })
    .expect("the key");
    drop(fingers);
    let up = Did::Key {
        key: F24,
        down: false,
    };
    wait(&|d| d == up).expect("the key is let go");
    drop(window);
    // SAFETY: only puts it back.
    unsafe { SetCursorPos(before.x, before.y).unwrap() };
}
