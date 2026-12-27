//! For trying the real microphone and speakers by hand, with headphones on:
//! ten seconds of hearing yourself a moment later. Opens the microphone.
use std::sync::{Arc, OnceLock};
use voice::{Lane, Sound, Voice};

fn main() {
    let back: Arc<OnceLock<Arc<Voice>>> = Arc::default();
    let to = back.clone();
    let send = move |n, opus: &[u8]| {
        if let Some(voice) = to.get() {
            voice.take(n, opus);
        }
    };
    let voice = Voice::new(Lane::Quic, Box::new(send)).unwrap();
    let _ = back.set(voice.clone());
    let open = sound::Devices::default().open(voice.clone());
    match open {
        Ok(_open) => {
            println!("Microphone: {}", voice.mic());
            std::thread::sleep(std::time::Duration::from_secs(10));
            println!("{:?}", voice.tally());
        }
        Err(e) => println!("{e}"),
    }
}
