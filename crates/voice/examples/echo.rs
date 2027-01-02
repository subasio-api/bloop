//! How well echo is removed here, and what a second of a call costs.
use std::time::Instant;
use voice::{Cleaner, FRAME, Lane, Listener, Talker, room};

fn main() {
    let frames = 30 * 100;
    let last = 10 * 100 * FRAME..;
    let far = room::person(120., frames);
    let back = room::echo(&far);
    let start = Instant::now();
    let left = room::run(&mut Cleaner::default(), &far, &back);
    let cost = start.elapsed().as_secs_f64() / 30.;
    let gone = room::decibels(&back[last.clone()], &left[last]);
    println!(
        "echo:  {gone:.1} dB removed, {:.2}% of one core",
        cost * 100.
    );

    for lane in [Lane::Quic, Lane::Quick] {
        let start = Instant::now();
        let mut talker = Talker::new(lane).unwrap();
        let packets: Vec<Vec<u8>> = (far.as_chunks::<FRAME>().0.iter())
            .filter_map(|f| Some(talker.say(f).unwrap()?.1.to_vec()))
            .collect();
        let cost = start.elapsed().as_secs_f64() / 0.3;
        let bytes: usize = packets.iter().map(Vec::len).sum();
        println!(
            "{lane:?}: {} bytes a packet, {:.0} kbit/s, {cost:.2}% of one core to say",
            bytes / packets.len(),
            bytes as f64 * 8. / 30_000.,
        );
        let mut listener = Listener::new(lane.samples()).unwrap();
        let (begin, mut out) = (Instant::now(), [0.; FRAME]);
        let step = lane.samples() / FRAME;
        for i in 0..frames {
            let now = begin + voice::TIME * i as u32;
            // Every sixth is lost.
            let n = i / step;
            if i % step == 0 && n % 6 != 3 {
                listener.take(n as u32, &packets[n], now);
            }
            listener.hear(now, &mut out);
        }
        println!(
            "  {:.2}% of one core to hear, {:?}",
            begin.elapsed().as_secs_f64() / 0.3,
            listener.tally()
        );
    }
}
