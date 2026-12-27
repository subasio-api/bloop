//! What the microphone hears besides the person: the other person coming out
//! of the speakers, and noise.
//!
//! # Why `sonora`
//!
//! It is WebRTC's audio processing, with its third echo canceller (AEC3),
//! written again in plain Rust. Looked at besides it, December 2026:
//!
//! - `webrtc-audio-processing`: the C++ original. Building it needs Meson,
//!   Ninja and a C++ compiler on every computer and in CI.
//! - `aec3`: only the echo canceller, also in Rust. Noise and loudness would
//!   need something else beside it.
//! - What the systems have themselves: three different ones, reached in three
//!   ways, and none that could be tested without a microphone.
//!
//! `cargo run --release -p voice --example echo` measures it on this computer.
use opus::{FRAME, Frame};
use sonora::{
    AudioProcessing, Config, StreamConfig,
    config::{EchoCanceller, GainController2, HighPassFilter, NoiseSuppression},
};

/// It works on 10 ms at a time.
const HALF: usize = FRAME / 2;

pub struct Cleaner {
    apm: AudioProcessing,
    /// Frames that went through as they were because it failed.
    failed: u32,
}
impl Default for Cleaner {
    fn default() -> Self {
        let sound = StreamConfig::new(opus::RATE as u32, 1);
        let config = Config {
            high_pass_filter: Some(HighPassFilter::default()),
            echo_canceller: Some(EchoCanceller::default()),
            noise_suppression: Some(NoiseSuppression::default()),
            gain_controller2: Some(GainController2::default()),
            ..Default::default()
        };
        let apm = AudioProcessing::builder()
            .config(config)
            .capture_config(sound)
            .render_config(sound)
            .build();
        Self { apm, failed: 0 }
    }
}
impl Cleaner {
    /// This is about to come out of the speakers. Said before the microphone
    /// can hear it.
    pub fn heard(&mut self, frame: &Frame) {
        let mut unused = [0.; HALF];
        for half in frame.as_chunks::<HALF>().0 {
            let _ = self.apm.process_render_f32(&[half], &mut [&mut unused]);
        }
    }
    /// Leaves the person at the microphone. If it fails, the frame stays as it
    /// was: an echo is better than silence.
    pub fn clean(&mut self, frame: &mut Frame) {
        for half in frame.as_chunks_mut::<HALF>().0 {
            let mut out = [0.; HALF];
            let done = self.apm.process_capture_f32(&[&*half], &mut [&mut out]);
            if done.is_ok() && out.iter().all(|x| x.is_finite()) {
                half.copy_from_slice(&out);
            } else {
                self.failed += 1;
            }
        }
    }
    pub fn failed(&self) -> u32 {
        self.failed
    }
}

/// For the test and the measurement: two people and a room with an echo.
#[doc(hidden)]
pub mod room {
    use super::*;

    /// Someone talking, about: syllables of a buzz whose pitch moves.
    pub fn person(pitch: f32, frames: usize) -> Vec<f32> {
        let (mut turn, mut seed) = (0f32, 1u32);
        (0..frames * FRAME)
            .map(|i| {
                let t = i as f32 / opus::RATE as f32;
                let moving = pitch * (1. + 0.15 * (std::f32::consts::TAU * 0.7 * t).sin());
                turn = (turn + moving / opus::RATE as f32).fract();
                let loud = (std::f32::consts::TAU * (2.3 + pitch / 400.) * t)
                    .sin()
                    .max(0.);
                let buzz: f32 = (1..20)
                    .map(|h| (std::f32::consts::TAU * turn * h as f32).sin() / h as f32)
                    .sum();
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let breath = (seed >> 16) as f32 / 65_536. - 0.5;
                loud * (0.12 * buzz + 0.03 * breath)
            })
            .collect()
    }
    /// What of it comes back into the microphone: 45 ms later and three times
    /// more from the walls.
    pub fn echo(far: &[f32]) -> Vec<f32> {
        let ms = opus::RATE / 1000;
        (0..far.len())
            .map(|i| {
                [(45, 0.4), (52, 0.2), (68, -0.12), (90, 0.06)]
                    .iter()
                    .filter_map(|(late, part)| Some(far[i.checked_sub(late * ms)?] * part))
                    .sum()
            })
            .collect()
    }
    /// Runs a call through a cleaner and gives what is left.
    pub fn run(cleaner: &mut Cleaner, far: &[f32], mic: &[f32]) -> Vec<f32> {
        let mut left = Vec::with_capacity(mic.len());
        for (far, mic) in far
            .as_chunks::<FRAME>()
            .0
            .iter()
            .zip(mic.as_chunks::<FRAME>().0)
        {
            cleaner.heard(far);
            let mut frame: Frame = *mic;
            cleaner.clean(&mut frame);
            left.extend(frame);
        }
        left
    }
    pub fn decibels(a: &[f32], b: &[f32]) -> f32 {
        let power = |x: &[f32]| x.iter().map(|x| x * x).sum::<f32>() / x.len() as f32 + 1e-12;
        10. * (power(a) / power(b)).log10()
    }
}

#[cfg(test)]
mod tests {
    use super::{room::*, *};

    #[test]
    fn the_echo_goes_and_the_person_stays() {
        let frames = 12 * 50;
        let last = 6 * 50 * FRAME..;
        let far = person(120., frames);
        let back = echo(&far);
        let left = run(&mut Cleaner::default(), &far, &back);
        let gone = decibels(&back[last.clone()], &left[last.clone()]);
        assert!(gone > 20., "only {gone:.1} dB of the echo went");

        // Both talk at once.
        let near = person(210., frames);
        let mic: Vec<f32> = near.iter().zip(&back).map(|(a, b)| a + b).collect();
        let mut cleaner = Cleaner::default();
        let left = run(&mut cleaner, &far, &mic);
        let kept = decibels(&left[last.clone()], &near[last]);
        assert!(kept > -9., "the person got {kept:.1} dB");
        assert_eq!(cleaner.failed(), 0);
    }
}
