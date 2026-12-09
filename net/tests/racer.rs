//! The path racer driving a simulated transfer (item 41): the file's real sealed frames travel
//! over pretend routes with their own delay and speed. The transfer starts on the relay, moves to
//! the direct path when it opens without starting over, falls back to the relay when the direct
//! path is cut halfway (losing what was in flight on it), and the receiver's end check passes.

use std::collections::VecDeque;
use std::time::Duration;

use bloop_net::{Action, CHUNK_LEN, FileKey, Frame, Opener, Racer, RacerConfig, Route, Sealer};

/// One simulated step.
const STEP: Duration = Duration::from_millis(10);

/// A pretend route: frames arrive `delay` steps after they leave, at most `per_step` leave per
/// step, and while it is down nothing leaves and what was on its way is lost.
struct Link {
    delay: u64,
    per_step: usize,
    up: bool,
    on_the_way: VecDeque<(u64, usize)>,
}

impl Link {
    fn new(delay: u64, per_step: usize) -> Self {
        Self { delay, per_step, up: false, on_the_way: VecDeque::new() }
    }
}

/// What happened to a transfer.
struct Report {
    plain: Vec<u8>,
    /// Frames each route delivered, relay then direct.
    carried: [usize; 2],
    /// Every route the racer told the sender to use, in order.
    used: Vec<Route>,
    /// True if the receiver ever had to go back to an earlier chunk (a restart).
    went_back: bool,
}

/// Sends `data` (sealed in 1 MiB chunks) with the racer choosing the route. The relay opens at
/// step 2, the direct path at `direct_at`, and the direct path is cut once the receiver has
/// `cut_at` chunks (if given), once. If `comes_back`, it opens again 5 steps after the racer
/// starts it again.
fn transfer(data: &[u8], direct_at: u64, cut_at: Option<u64>, comes_back: bool) -> Report {
    let key = FileKey::random().unwrap();
    let mut sealer = Sealer::new(&key, 7);
    let mut frames: Vec<Vec<u8>> = data.chunks(CHUNK_LEN).map(|chunk| sealer.seal_chunk(chunk).unwrap()).collect();
    frames.push(sealer.finish().unwrap().0);

    let mut opener = Opener::new(&key, 7);
    let mut plain = Vec::new();
    let mut racer = Racer::new(RacerConfig { routes: vec![Route::Direct, Route::PublicRelay], ..RacerConfig::trusted() });
    // Relay: slow and far. Direct: near and fast.
    let mut links = [Link::new(8, 1), Link::new(1, 4)];
    let index_of = |route: Route| if route == Route::Direct { 1 } else { 0 };
    let (mut carried, mut used, mut went_back) = ([0usize; 2], Vec::new(), false);
    let mut next_to_send = 0u64;
    let (mut done, mut cut, mut back_at) = (false, false, None);
    let handle = |actions: Vec<Action>, next_to_send: &mut u64, receiver_next: u64, used: &mut Vec<Route>| {
        for action in actions {
            if let Action::Use(route) = action {
                used.push(route);
                // A new route carries on from the receiver's next chunk: nothing starts over.
                *next_to_send = receiver_next;
            }
        }
    };

    for step in 0..100_000u64 {
        let now = STEP * step as u32;
        if step == 0 {
            racer.start(now);
        }
        if step == 2 {
            links[0].up = true;
            let actions = racer.up(Route::PublicRelay, now);
            handle(actions, &mut next_to_send, opener.next_index(), &mut used);
        }
        if step == direct_at {
            links[1].up = true;
            let actions = racer.up(Route::Direct, now);
            handle(actions, &mut next_to_send, opener.next_index(), &mut used);
        }
        if !cut && cut_at.is_some_and(|at| links[1].up && opener.next_index() >= at) {
            cut = true;
            links[1].up = false;
            links[1].on_the_way.clear();
            let actions = racer.down(Route::Direct, now);
            handle(actions, &mut next_to_send, opener.next_index(), &mut used);
        }
        if racer.tick(now).contains(&Action::Start(Route::Direct)) && comes_back {
            back_at = Some(step + 5);
        }
        if back_at == Some(step) {
            links[1].up = true;
            let actions = racer.up(Route::Direct, now);
            handle(actions, &mut next_to_send, opener.next_index(), &mut used);
        }

        // Send on the route in use.
        if let Some(route) = racer.using() {
            let link = &mut links[index_of(route)];
            for _ in 0..link.per_step {
                if (next_to_send as usize) < frames.len() {
                    link.on_the_way.push_back((step + link.delay, next_to_send as usize));
                    next_to_send += 1;
                }
            }
        }
        // Deliver what has arrived. The receiver takes only its next chunk: anything else is an
        // older copy still on the way from before a switch.
        for (i, link) in links.iter_mut().enumerate() {
            while link.on_the_way.front().is_some_and(|(at, _)| *at <= step) {
                let (_, index) = link.on_the_way.pop_front().unwrap();
                if index as u64 != opener.next_index() {
                    continue;
                }
                let before = opener.next_index();
                match opener.open(&frames[index]).expect("every frame opens where it belongs") {
                    Frame::Chunk(chunk) => plain.extend_from_slice(&chunk.data),
                    Frame::End(_) => done = true,
                }
                went_back |= opener.next_index() < before;
                carried[i] += 1;
            }
        }
        if done {
            break;
        }
    }
    assert!(done, "the transfer finished");
    Report { plain, carried, used, went_back }
}

fn data(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i as u8).wrapping_mul(29) ^ (i >> 20) as u8).collect()
}

#[test]
fn a_transfer_moves_from_the_relay_to_the_direct_path_without_starting_over() {
    let data = data(64 * CHUNK_LEN + 5);
    let report = transfer(&data, 20, None, false);
    assert_eq!(report.plain, data, "every byte, once, in order");
    assert_eq!(report.used, [Route::PublicRelay, Route::Direct]);
    assert!(report.carried[0] > 0 && report.carried[1] > 0, "both routes carried part of it: {:?}", report.carried);
    assert_eq!(report.carried.iter().sum::<usize>(), 66, "each chunk and the end frame opened exactly once");
    assert!(!report.went_back);
}

#[test]
fn a_direct_path_cut_halfway_falls_back_to_the_relay_and_still_verifies() {
    let data = data(64 * CHUNK_LEN + 5);
    let report = transfer(&data, 20, Some(33), false);
    assert_eq!(report.plain, data);
    assert_eq!(report.used, [Route::PublicRelay, Route::Direct, Route::PublicRelay]);
    assert!(report.carried[1] > 0, "direct carried part before the cut");
    assert_eq!(report.carried.iter().sum::<usize>(), 66);
    assert!(!report.went_back);
}

#[test]
fn the_direct_path_coming_back_takes_over_again() {
    // A long one, so the 1 s backoff and the reopening come well before the end.
    let data = data(400 * CHUNK_LEN);
    let report = transfer(&data, 20, Some(33), true);
    assert_eq!(report.plain, data);
    assert_eq!(report.used, [Route::PublicRelay, Route::Direct, Route::PublicRelay, Route::Direct]);
    assert_eq!(report.carried.iter().sum::<usize>(), 401);
    assert!(!report.went_back);
}
