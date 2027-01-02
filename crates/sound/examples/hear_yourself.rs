//! For trying the real microphone and speakers by hand, with headphones on:
//! ten seconds of hearing yourself a moment later. Opens the microphone.
//! With `list` it only says which devices there are.
use std::sync::{Arc, OnceLock};
use voice::{Lane, Sound, Table, Voice};

fn main() {
    if std::env::args().any(|a| a == "list") {
        return println!("{:#?}", sound::list());
    }
    let back: Arc<OnceLock<Arc<Voice>>> = Arc::default();
    let to = back.clone();
    let send = move |n, opus: &[u8]| {
        if let Some(voice) = to.get() {
            voice.take(n, opus);
        }
    };
    let voice = Voice::new(Lane::Quick, Box::new(send)).unwrap();
    let _ = back.set(voice.clone());
    let table = Table::new();
    table.sit("me", voice.clone(), false, 1.);
    match sound::Devices::default().open(table.clone()) {
        Ok(_open) => {
            println!("Microphone: {}", table.mic());
            std::thread::sleep(std::time::Duration::from_secs(10));
            println!("{:?}", voice.tally());
        }
        Err(e) => println!("{e}"),
    }
}
