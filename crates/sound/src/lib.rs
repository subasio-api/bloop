//! This computer's microphone and speakers, for a call.
//!
//! Nothing here runs or is opened until [`Devices`] is asked to, which happens
//! when somebody begins to talk. All of it closes at the end. On the Mac
//! the system asks the person about the microphone at that moment, once.
//!
//! One thread owns the devices and does the work, since the callbacks of the
//! system must never wait. It turns every kind of sound a device has into the
//! one a call has: 48 kHz, one channel.
mod pace;
mod ring;

use anyhow::{Context, Result};
use cpal::{
    SampleFormat, SizedSample, Stream, StreamConfig, SupportedStreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use pace::{Ahead, Retry, Silence};
use ring::{Rate, Ring};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
        mpsc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use voice::{Cleaner, FRAME, RATE, Sound, Table};

/// The most frames a system may take or give at once. Fewer are a shorter wait.
const BITE: u32 = 256;

/// What the person chose.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    /// By [`Named::id`]. Without one, or while it is not there, it is the one
    /// the system uses.
    pub mic: Option<String>,
    pub speakers: Option<String>,
    /// Leave the microphone as it is, for example with a studio device that
    /// removes its own echo.
    pub raw: bool,
}
/// This computer's microphone and speakers. Copies share the choice, which can
/// change while somebody talks.
#[derive(Clone, Default)]
pub struct Devices(Arc<(Mutex<Choice>, AtomicU32)>);
impl Devices {
    pub fn choose(&self, choice: Choice) {
        let mut now = self.0.0.lock().unwrap_or_else(|e| e.into_inner());
        if *now != choice {
            *now = choice;
            self.0.1.fetch_add(1, Relaxed);
        }
    }
    fn chosen(&self) -> (Choice, u32) {
        let turn = self.0.1.load(Relaxed);
        let now = self.0.0.lock().unwrap_or_else(|e| e.into_inner());
        (now.clone(), turn)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
    pub id: String,
    pub name: String,
}
/// The microphones and the speakers there are. It opens none of them.
pub fn list() -> (Vec<Named>, Vec<Named>) {
    let host = cpal::default_host();
    let named = |d: cpal::Device| {
        Some(Named {
            id: d.id().ok()?.to_string(),
            name: d.description().ok()?.name().to_owned(),
        })
    };
    let mics = host.input_devices().map(|all| all.filter_map(named));
    let speakers = host.output_devices().map(|all| all.filter_map(named));
    (
        mics.map(Iterator::collect).unwrap_or_default(),
        speakers.map(Iterator::collect).unwrap_or_default(),
    )
}
fn by_id(id: &Option<String>) -> Option<cpal::Device> {
    cpal::default_host().device_by_id(&id.as_ref()?.parse().ok()?)
}
impl Sound for Devices {
    fn open(&self, table: Arc<Table>) -> Result<Box<dyn Send>, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let (tell, told) = mpsc::channel();
        let (devices, stopped) = (self.clone(), stop.clone());
        let thread = std::thread::Builder::new()
            .name("bloop-call".into())
            .spawn(move || run(&devices, &table, &stopped, &tell))
            .map_err(|e| e.to_string())?;
        let running = Running {
            stop,
            thread: Some(thread),
        };
        match told.recv().map_err(|e| e.to_string())? {
            Ok(()) => Ok(Box::new(running)),
            Err(e) => Err(format!("{e:#}")),
        }
    }
}
struct Running {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}
impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Side {
    /// Dropping it closes the device.
    _stream: Stream,
    ring: Arc<Ring>,
    rate: Rate,
    /// Set when the device went away or changed.
    gone: Arc<AtomicBool>,
}
/// Calls `$go::<T>` with the type of a device's samples.
macro_rules! by_format {
    ($format:expr, $go:ident ( $($arg:expr),* )) => {
        match $format {
            SampleFormat::F32 => $go::<f32>($($arg),*),
            SampleFormat::I16 => $go::<i16>($($arg),*),
            SampleFormat::U16 => $go::<u16>($($arg),*),
            SampleFormat::I32 => $go::<i32>($($arg),*),
            other => anyhow::bail!("Sound as {other} is not known"),
        }
    };
}
/// Only a real loss counts. The system also reports a missed beat here.
fn on_error(gone: &Arc<AtomicBool>) -> impl FnMut(cpal::Error) + Send + 'static {
    use cpal::ErrorKind::*;
    let gone = gone.clone();
    move |e| {
        if matches!(e.kind(), DeviceNotAvailable | StreamInvalidated) {
            gone.store(true, Relaxed);
        }
    }
}
/// Small bites where the device takes them.
fn small(config: &SupportedStreamConfig) -> StreamConfig {
    let mut small = config.config();
    if let cpal::SupportedBufferSize::Range { min, max } = *config.buffer_size() {
        // In time, not in samples: some have 192 kHz.
        let bite = BITE * config.sample_rate().div_ceil(RATE as u32);
        small.buffer_size = cpal::BufferSize::Fixed(bite.clamp(min, max.max(min)));
    }
    small
}
fn microphone(id: &Option<String>) -> Result<Side> {
    let device = by_id(id)
        .or_else(|| cpal::default_host().default_input_device())
        .context("No microphone")?;
    let config = device.default_input_config()?;
    let gone = Arc::new(AtomicBool::new(false));
    let ring = Arc::new(Ring::new(config.sample_rate() as usize));
    fn start<T: SizedSample + Send + 'static>(
        device: &cpal::Device,
        config: &SupportedStreamConfig,
        ring: &Arc<Ring>,
        gone: &Arc<AtomicBool>,
    ) -> Result<Stream>
    where
        f32: cpal::FromSample<T>,
    {
        let try_with = |config: StreamConfig| {
            let ring = ring.clone();
            let channels = usize::from(config.channels.max(1));
            let hear = move |all: &[T], _: &cpal::InputCallbackInfo| {
                ring.put(all.chunks_exact(channels).map(|one| {
                    let sum: f32 = one.iter().map(|x| x.to_sample::<f32>()).sum();
                    sum / channels as f32
                }));
            };
            device.build_input_stream(config, hear, on_error(gone), None)
        };
        Ok(try_with(small(config)).or_else(|_| try_with(config.config()))?)
    }
    let stream = by_format!(
        config.sample_format(),
        start(&device, &config, &ring, &gone)
    )?;
    stream.play()?;
    Ok(Side {
        _stream: stream,
        ring,
        rate: Rate::new(config.sample_rate(), voice::RATE as u32),
        gone,
    })
}
fn speakers(id: &Option<String>) -> Result<Side> {
    let device = by_id(id)
        .or_else(|| cpal::default_host().default_output_device())
        .context("No speakers")?;
    let config = device.default_output_config()?;
    let gone = Arc::new(AtomicBool::new(false));
    let ring = Arc::new(Ring::new(config.sample_rate() as usize));
    fn start<T: SizedSample + cpal::FromSample<f32> + Send + 'static>(
        device: &cpal::Device,
        config: &SupportedStreamConfig,
        ring: &Arc<Ring>,
        gone: &Arc<AtomicBool>,
    ) -> Result<Stream> {
        let try_with = |config: StreamConfig| {
            let ring = ring.clone();
            let channels = usize::from(config.channels.max(1));
            let play = move |all: &mut [T], _: &cpal::OutputCallbackInfo| {
                ring.wants(all.len() / channels);
                for to in all.chunks_mut(channels) {
                    to.fill(T::from_sample(ring.next().unwrap_or(0.)));
                }
            };
            device.build_output_stream(config, play, on_error(gone), None)
        };
        Ok(try_with(small(config)).or_else(|_| try_with(config.config()))?)
    }
    let stream = by_format!(
        config.sample_format(),
        start(&device, &config, &ring, &gone)
    )?;
    stream.play()?;
    Ok(Side {
        _stream: stream,
        ring,
        rate: Rate::new(voice::RATE as u32, config.sample_rate()),
        gone,
    })
}

fn run(devices: &Devices, table: &Table, stop: &AtomicBool, tell: &mpsc::Sender<Result<()>>) {
    let (mut chosen, mut turn) = devices.chosen();
    let mut out = match speakers(&chosen.speakers) {
        Ok(out) => out,
        Err(e) => {
            let _ = tell.send(Err(e));
            return;
        }
    };
    // Without a microphone the person can still listen.
    let mut mic = microphone(&chosen.mic).ok();
    table.set_mic(mic.is_some());
    let mut ahead = Ahead::default();
    let _ = tell.send(Ok(()));
    let mut cleaner = Cleaner::default();
    let (mut said, mut ready) = (Vec::with_capacity(FRAME * 4), Vec::new());
    let now = Instant::now();
    let mut silence = Silence::default();
    let (mut out_again, mut mic_again) = (Retry::new(now), Retry::new(now));
    while !stop.load(Relaxed) {
        if devices.0.1.load(Relaxed) != turn {
            let before = std::mem::replace(&mut chosen, devices.chosen().0);
            turn = devices.chosen().1;
            if before.speakers != chosen.speakers
                && let Ok(new) = speakers(&chosen.speakers)
            {
                out = new;
            }
            if before.mic != chosen.mic {
                // Two at once may be the same device.
                drop(mic.take());
                mic = microphone(&chosen.mic).ok();
            }
        }
        let raw = chosen.raw;
        // The person took off a headset: go on with what there is now.
        if out_again.due(out.gone.load(Relaxed), Instant::now()) {
            if let Ok(new) = speakers(&chosen.speakers) {
                out = new;
            }
            out_again.tried(Instant::now());
        }
        mic.take_if(|m| m.gone.load(Relaxed));
        if mic_again.due(mic.is_none(), Instant::now()) {
            mic = microphone(&chosen.mic).ok();
            mic_again.tried(Instant::now());
        }
        table.set_mic(mic.is_some());
        // The speakers set the pace.
        let ready_for = ahead.after(out.ring.torn(), Instant::now());
        let ready_for = ready_for.as_micros() as usize * out.rate.to as usize / 1_000_000;
        while out.ring.short(ready_for) {
            let mut frame = [0.; FRAME];
            table.hear(&mut frame);
            if !raw {
                cleaner.heard(&frame);
            }
            ready.clear();
            out.rate.turn(frame.into_iter(), &mut ready);
            out.ring.put(ready.iter().copied());
        }
        if let Some(mic) = &mut mic {
            let ring = mic.ring.clone();
            mic.rate.turn(std::iter::from_fn(|| ring.next()), &mut said);
        }
        // Without a microphone silence is said, so that the other device knows
        // this one is there.
        if silence.due(mic.is_some(), Instant::now()) {
            said.resize(said.len() + FRAME, 0.);
        }
        while said.len() >= FRAME {
            let mut frame = [0.; FRAME];
            frame.copy_from_slice(&said[..FRAME]);
            said.drain(..FRAME);
            if !raw {
                cleaner.clean(&mut frame);
            }
            table.say(&frame);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}
