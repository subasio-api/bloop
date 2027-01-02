//! How fast a file goes over lines of all kinds, with real connections and made-up time.
//!
//! Nothing waits for a clock here, so the results are the same on every computer.

use bytes::{Bytes, BytesMut};
use noq_proto::{rustls::pki_types::*, *};
use protocol::steady::{LATE, OVERTAKES, SteadyConfig};
use std::{
    cmp::{Ordering, Reverse},
    collections::{BinaryHeap, VecDeque},
    num::NonZeroUsize,
    sync::Arc,
    time::{Duration, Instant},
};

/// What a line is like.
#[derive(Clone, Copy)]
struct Line {
    /// Milliseconds there and back.
    trip: f64,
    /// How many of a hundred packets are lost.
    loss: f64,
    mbit: f64,
    /// Milliseconds worth of packets that can wait before the slowest part.
    queue: f64,
    /// Each packet takes up to so many milliseconds longer.
    uneven: f64,
    /// A computer's clock wakes it up to so many milliseconds late.
    late: f64,
}

/// One direction of it.
struct Way {
    line: Line,
    free: f64,
    random: u64,
    sent: u64,
    /// Packets that were too many for it.
    full: u64,
}
impl Way {
    fn random(&mut self) -> f64 {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        (self.random >> 11) as f64 / (1u64 << 53) as f64
    }
    /// When a packet that is handed over at `now` arrives, if it does.
    fn carry(&mut self, now: f64, bytes: usize) -> Option<f64> {
        self.sent += 1;
        if self.random() < self.line.loss / 100. {
            return None;
        }
        self.free = self.free.max(now);
        if (self.free - now) * 1000. > self.line.queue {
            self.full += 1;
            return None;
        }
        self.free += (bytes + 28) as f64 * 8. / self.line.mbit / 1e6;
        Some(self.free + (self.line.trip / 2. + self.line.uneven * self.random()) / 1000.)
    }
}

struct End {
    endpoint: Endpoint,
    connection: Option<(ConnectionHandle, Connection)>,
    stream: Option<StreamId>,
    wake: f64,
}

/// Something that happens at a time.
struct At<T>(f64, u64, T);
impl<T> PartialEq for At<T> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl<T> Eq for At<T> {}
impl<T> PartialOrd for At<T> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl<T> Ord for At<T> {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.0.total_cmp(&other.0)).then(self.1.cmp(&other.1))
    }
}

fn config() -> Arc<TransportConfig> {
    let mut config = TransportConfig::default();
    config
        .stream_receive_window((48u32 << 20).into())
        .receive_window((64u32 << 20).into())
        .send_window(64 << 20)
        .congestion_controller_factory(Arc::new(SteadyConfig))
        .packet_threshold(OVERTAKES)
        .time_threshold(LATE)
        .initial_mtu(1452);
    Arc::new(config)
}

/// The bytes of one file that arrived by each of `until`, in seconds, read in order. And the
/// share of its packets that were too many for the line.
fn carries<const N: usize>(line: Line, seed: u64, until: [f64; N]) -> ([f64; N], f64) {
    let key = rcgen::generate_simple_self_signed(vec!["x".into()]).unwrap();
    let cert: CertificateDer<'static> = key.cert.der().clone();
    let mut roots = rustls::RootCertStore::empty();
    roots.add(cert.clone()).unwrap();
    let mut client = ClientConfig::with_root_certificates(Arc::new(roots)).unwrap();
    client.transport_config(config());
    let secret = PrivateKeyDer::Pkcs8(key.signing_key.serialize_der().into());
    let mut server = ServerConfig::with_single_cert(vec![cert], secret).unwrap();
    server.transport_config(config());

    let begin = Instant::now();
    let clock = |now: f64| begin + Duration::from_secs_f64(now);
    let address = ["10.0.0.1:1", "10.0.0.2:2"].map(|a| a.parse().unwrap());
    let end = |server| End {
        endpoint: Endpoint::new(Arc::new(EndpointConfig::default()), server, true),
        connection: None,
        stream: None,
        wake: f64::MAX,
    };
    let mut ends = [end(None), end(Some(Arc::new(server)))];
    let connection = (ends[0].endpoint)
        .connect(clock(0.), client, address[1], "x")
        .unwrap();
    (ends[0].connection, ends[0].wake) = (Some(connection), 0.);
    let way = |random| Way {
        line,
        free: 0.,
        random,
        sent: 0,
        full: 0,
    };
    let mut ways = [
        way(0x9E37_79B9_7F4A_7C15 ^ (seed * 0x1234_5678_9ABC)),
        way(0xD1B5_4A32_D192_ED03 ^ (seed * 0x9_8765_4321)),
    ];
    let mut under_way: BinaryHeap<Reverse<At<(usize, BytesMut)>>> = BinaryHeap::new();
    let (mut count, mut buffer) = (0, Vec::new());
    let block = Bytes::from(vec![7; 1 << 20]);
    let (mut got, mut result) = (0u64, [0.; N]);
    loop {
        let arrives = under_way.peek().map_or(f64::MAX, |next| next.0.0);
        let now = arrives.min(ends[0].wake).min(ends[1].wake);
        for (i, until) in until.iter().enumerate() {
            if now <= *until {
                result[i] = got as f64;
            }
        }
        if until.iter().all(|until| now > *until) {
            return (result, ways[0].full as f64 / ways[0].sent as f64);
        }
        let mut events = VecDeque::new();
        let mut side = usize::from(ends[1].wake <= now);
        if arrives <= now {
            let Reverse(At(.., (to, packet))) = under_way.pop().unwrap();
            side = to;
            let from = FourTuple::new(address[1 - to], None);
            let endpoint = &mut ends[to].endpoint;
            match endpoint.handle(clock(now), from, None, packet, &mut buffer) {
                Some(DatagramEvent::ConnectionEvent(_, event)) => events.push_back(event),
                Some(DatagramEvent::NewConnection(incoming)) => {
                    let accepted = endpoint.accept(incoming, clock(now), &mut buffer, None);
                    ends[to].connection = accepted.ok();
                }
                _ => {}
            }
        }
        let end = &mut ends[side];
        let Some((handle, connection)) = &mut end.connection else {
            continue;
        };
        events
            .drain(..)
            .for_each(|event| connection.handle_event(event));
        connection.handle_timeout(clock(now));
        while let Some(event) = connection.poll_endpoint_events() {
            if let Some(event) = end.endpoint.handle_event(*handle, event) {
                connection.handle_event(event);
            }
        }
        while let Some(event) = connection.poll() {
            match event {
                Event::ConnectionLost { reason } => panic!("ended after {now:.2} s: {reason}"),
                Event::Connected if side == 0 => end.stream = connection.streams().open(Dir::Uni),
                Event::Stream(StreamEvent::Opened { dir }) => {
                    end.stream = connection.streams().accept(dir)
                }
                _ => {}
            }
        }
        if let Some(stream) = end.stream {
            if side == 0 {
                while connection.send_stream(stream).write(&block).is_ok() {}
            } else if let Ok(mut chunks) = connection.recv_stream(stream).read(true) {
                while let Ok(Some(chunk)) = chunks.next(1 << 20) {
                    got += chunk.bytes.len() as u64;
                }
                let _ = chunks.finalize();
            }
        }
        loop {
            buffer.clear();
            let most = NonZeroUsize::new(10).unwrap();
            let Some(sent) = connection.poll_transmit(clock(now), most, &mut buffer) else {
                break;
            };
            for packet in buffer[..sent.size].chunks(sent.segment_size.unwrap_or(sent.size)) {
                if let Some(at) = ways[side].carry(now, packet.len()) {
                    count += 1;
                    under_way.push(Reverse(At(at, count, (1 - side, packet.into()))));
                }
            }
        }
        buffer.clear();
        // A computer's clock wakes at whole milliseconds, and sometimes late.
        let late = ways[side].random().powi(3) * line.late / 1000.;
        end.wake = connection.poll_timeout().map_or(f64::MAX, |at| {
            let at = at.saturating_duration_since(begin).as_secs_f64();
            ((at * 1000.).ceil() / 1000. + late).max(now + 1e-7)
        });
    }
}

/// The share of what the line can carry that a file got, from the start and once it runs.
fn shares(line: Line) -> (f64, f64) {
    let can = line.mbit / 8. * 1e6 * (1. - line.loss / 100.) * 1415. / 1480.;
    let ([early, late], _) = carries(line, 0, [2., 5.]);
    let shares = (early / 2. / can, (late - early) / 3. / can);
    println!("{:.2} then {:.2}", shares.0, shares.1);
    shares
}

/// Mobile networks and busy Wi-Fi hand packets over in another order than they were sent in.
/// Those that came late were thrown away, and half the line stayed unused.
#[test]
fn packets_out_of_order_cost_nothing() {
    let (start, then) = shares(Line {
        trip: 20.,
        loss: 0.5,
        mbit: 300.,
        queue: 50.,
        uneven: 10.,
        late: 0.,
    });
    assert!(start > 0.8 && then > 0.9, "{start:.2} then {then:.2}");
}

/// With a lot lost on a long way, many pieces are missing at once. That ended the connection,
/// and before that the sender took each loss for a full line and used a quarter of it.
#[test]
fn a_long_way_that_loses_a_lot_goes_on() {
    let (_, then) = shares(Line {
        trip: 100.,
        loss: 10.,
        mbit: 500.,
        queue: 50.,
        uneven: 0.,
        late: 0.,
    });
    assert!(then > 0.7, "{then:.2}");
}

/// A fast line across the ocean is found out within seconds.
#[test]
fn a_fast_long_line_fills_quickly() {
    let (start, then) = shares(Line {
        trip: 90.,
        loss: 0.05,
        mbit: 500.,
        queue: 60.,
        uneven: 0.,
        late: 0.,
    });
    assert!(start > 0.55 && then > 0.9, "{start:.2} then {then:.2}");
}

/// An ordinary one at home is used whole from the first second.
#[test]
fn a_plain_line_is_full_from_the_start() {
    let (start, then) = shares(Line {
        trip: 15.,
        loss: 0.,
        mbit: 100.,
        queue: 30.,
        uneven: 0.,
        late: 0.,
    });
    assert!(start > 0.9 && then > 0.95, "{start:.2} then {then:.2}");
}

/// Some lines let hardly anything wait, and then a file must not throw its own packets and
/// those of others away. It happens all the more with a clock that wakes late. One run says
/// little here, so it is the average of many.
#[test]
fn a_line_where_nothing_can_wait_is_not_overfilled() {
    const RUNS: u64 = 24;
    let (mbit, until) = (40., 6.);
    let runs = (0..RUNS).map(|seed| {
        std::thread::spawn(move || {
            let line = Line {
                trip: 30.,
                loss: 0.,
                mbit,
                queue: 5.,
                uneven: 0.,
                late: 4.,
            };
            let ([got], full) = carries(line, seed, [until]);
            (got / until / (mbit / 8. * 1e6) * 1480. / 1415., full)
        })
    });
    let runs: Vec<_> = runs.collect();
    let (mut share, mut full) = (0., 0.);
    for run in runs {
        let (got, lost) = run.join().unwrap();
        share += got / RUNS as f64;
        full += lost / RUNS as f64;
    }
    println!("{share:.2}, too many {full:.3}");
    assert!(share > 0.9 && full < 0.04, "{share:.2}, {full:.3}");
}
