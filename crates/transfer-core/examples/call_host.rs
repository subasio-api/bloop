//! A computer with calls on, for `web/e2e/call-engine.spec.ts` only. It has no
//! microphone or speakers: it hums, and tells how loud what it hears is. The
//! channel to the browser is a real one, over loopback.
//!
//!     call_host <folder> <key of the phone>
//!
//! It has one window, made up as well (`window/mod.rs`).
//!
//! Lines in: `offer <base64>`, `answer`, `decline`, `end`, `mute`, `block`,
//! `share`, `draw <n>`, `unshare`, `enter`, `leave`, `now`. Each gives one line back.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::json;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    time::Instant,
};
use tokio::io::{AsyncBufReadExt, BufReader};
use transfer_core::{
    Module, Modules, Node,
    call::{Sound, Table},
    lab::Flow,
    people::{Kind, Tier},
};
use voice::{FRAME, TIME};
mod window;

#[derive(Default)]
struct Hum {
    open: Arc<AtomicU32>,
    /// How loud the last second was, frame by frame.
    loud: Arc<Mutex<Vec<f32>>>,
}
struct Devices(Arc<AtomicBool>, Arc<AtomicU32>);
impl Drop for Devices {
    fn drop(&mut self) {
        self.0.store(true, Relaxed);
        self.1.fetch_sub(1, Relaxed);
    }
}
impl Sound for Hum {
    fn open(&self, table: Arc<Table>) -> Result<Box<dyn Send>, String> {
        table.set_mic(true);
        self.open.fetch_add(1, Relaxed);
        let stop = Arc::new(AtomicBool::new(false));
        let (stopped, loud) = (stop.clone(), self.loud.clone());
        std::thread::spawn(move || {
            let (start, mut out) = (Instant::now(), [0.; FRAME]);
            for n in 0u32.. {
                std::thread::sleep((start + TIME * n).saturating_duration_since(Instant::now()));
                if stopped.load(Relaxed) {
                    return;
                }
                table.say(&std::array::from_fn(|i| {
                    let t = (n as usize * FRAME + i) as f32 / 48_000.;
                    let turn = std::f32::consts::TAU * t;
                    0.2 * (0.6 + 0.4 * (3. * turn).sin()) * (220. * turn).sin()
                }));
                table.hear(&mut out);
                let mut loud = loud.lock().unwrap();
                loud.push(out.iter().map(|x| x * x).sum::<f32>() / FRAME as f32);
                let old = loud.len().saturating_sub(100);
                loud.drain(..old);
            }
        });
        Ok(Box::new(Devices(stop, self.open.clone())))
    }
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let (dir, phone) = (PathBuf::from(&args[1]), args[2].clone());
    tokio::runtime::Runtime::new()?.block_on(async {
        let mut modules = Modules::NONE;
        modules.set(Module::Interact, true);
        modules.set(Module::Message, true);
        let flow = Flow {
            channels_only: true,
            alone: true,
            ..Default::default()
        };
        let bound = Node::bind_lab_with(dir.join("store"), dir.join("in"), flow, modules);
        let (node, _events) = bound.await?;
        let set = |tier| {
            let mut people = node.people.lock().unwrap();
            if people.device(&phone).is_none() {
                people.pair(&phone, "Phone", Kind::Phone);
            }
            people.set_tier(&phone, tier)
        };
        set(Tier::Trusted)?;
        node.people_loaded();
        let hum = Arc::new(Hum::default());
        node.set_sound(hum.clone());
        let screen = window::Made::default();
        node.set_eyes(Arc::new(screen.clone()));
        println!("id {}", node.endpoint.id());
        let group = node.make_group("Ada", "Trip", std::slice::from_ref(&phone));
        let group = group.await?;
        let mut lines = BufReader::new(tokio::io::stdin()).lines();
        while let Some(line) = lines.next_line().await? {
            let (word, rest) = line.split_once(' ').unwrap_or((&line, ""));
            match word {
                "offer" => {
                    let offer = String::from_utf8(STANDARD.decode(rest)?)?;
                    let answer = node.lab_channel(phone.parse()?, &offer).await?;
                    println!("{}", STANDARD.encode(answer));
                    continue;
                }
                "answer" => node.answer_call(),
                "decline" | "end" => node.end_call(),
                "mute" => node.mute_call(true),
                "block" => set(Tier::Guest)?,
                "share" => node.share_window(window::ID, false).expect("a window"),
                "draw" => screen.draw(rest.parse()?),
                // The voice room of a group with the phone.
                "enter" => node.join_room(&group).await?,
                "leave" => node.leave_room(),
                "unshare" => node.stop_sharing(),
                _ => {}
            }
            let loud = hum.loud.lock().unwrap().clone();
            let now = json!({
                "call": node.call_now(),
                "group": group,
                "room": node.room_now(),
                "tally": node.call_tally().map(|t| [t.heard, t.repaired, t.guessed]),
                "loudest": loud.iter().copied().fold(0f32, f32::max),
                "open": hum.open.load(Relaxed),
            });
            println!("{now}");
        }
        Ok(())
    })
}
