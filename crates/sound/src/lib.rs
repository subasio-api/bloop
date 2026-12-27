//! This computer's microphone and speakers, for a call.
//!
//! Nothing here runs or is opened until [`Devices`] is asked to, which happens
//! when a call was accepted. All of it closes when the call ends. On the Mac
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
use pace::{Retry, Silence};
use ring::{Rate, Ring};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use voice::{Cleaner, FRAME, Sound, Voice};

/// Sound ready for the speakers beyond what they are about to take, in frames
/// of 20 ms. Less would tear, more would delay.
const AHEAD: usize = 2;

/// The default microphone and speakers.
#[derive(Clone, Copy, Debug, Default)]
pub struct Devices {
    /// Leave the microphone as it is, for example with a studio device that
    /// removes its own echo.
    pub raw: bool,
}
impl Sound for Devices {
    fn open(&self, voice: Arc<Voice>) -> Result<Box<dyn Send>, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let (tell, told) = mpsc::channel();
        let (raw, stopped) = (self.raw, stop.clone());
        let thread = std::thread::Builder::new()
            .name("bloop-call".into())
            .spawn(move || run(raw, &voice, &stopped, &tell))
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
fn microphone() -> Result<Side> {
    let device = cpal::default_host()
        .default_input_device()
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
        let (ring, config): (_, StreamConfig) = (ring.clone(), config.config());
        let channels = usize::from(config.channels.max(1));
        let hear = move |all: &[T], _: &cpal::InputCallbackInfo| {
            ring.put(all.chunks_exact(channels).map(|one| {
                let sum: f32 = one.iter().map(|x| x.to_sample::<f32>()).sum();
                sum / channels as f32
            }));
        };
        Ok(device.build_input_stream(config, hear, on_error(gone), None)?)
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
fn speakers() -> Result<Side> {
    let device = cpal::default_host()
        .default_output_device()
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
        let (ring, config): (_, StreamConfig) = (ring.clone(), config.config());
        let channels = usize::from(config.channels.max(1));
        let play = move |all: &mut [T], _: &cpal::OutputCallbackInfo| {
            ring.wants(all.len() / channels);
            for to in all.chunks_mut(channels) {
                to.fill(T::from_sample(ring.next().unwrap_or(0.)));
            }
        };
        Ok(device.build_output_stream(config, play, on_error(gone), None)?)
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

fn run(raw: bool, voice: &Voice, stop: &AtomicBool, tell: &mpsc::Sender<Result<()>>) {
    let mut out = match speakers() {
        Ok(out) => out,
        Err(e) => {
            let _ = tell.send(Err(e));
            return;
        }
    };
    // Without a microphone the person can still listen.
    let mut mic = microphone().ok();
    voice.set_mic(mic.is_some());
    let _ = tell.send(Ok(()));
    let mut cleaner = Cleaner::default();
    let (mut said, mut ready) = (Vec::with_capacity(FRAME * 4), Vec::new());
    let now = Instant::now();
    let mut silence = Silence::default();
    let (mut out_again, mut mic_again) = (Retry::new(now), Retry::new(now));
    while !stop.load(Relaxed) {
        // The person took off a headset: go on with what there is now.
        if out_again.due(out.gone.load(Relaxed), Instant::now()) {
            if let Ok(new) = speakers() {
                out = new;
            }
            out_again.tried(Instant::now());
        }
        mic.take_if(|m| m.gone.load(Relaxed));
        if mic_again.due(mic.is_none(), Instant::now()) {
            mic = microphone().ok();
            mic_again.tried(Instant::now());
        }
        voice.set_mic(mic.is_some());
        // The speakers set the pace.
        while out.ring.short(AHEAD * out.rate.to as usize / 50) {
            let mut frame = [0.; FRAME];
            voice.hear(&mut frame);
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
            voice.say(&frame);
        }
        std::thread::sleep(Duration::from_millis(3));
    }
}
