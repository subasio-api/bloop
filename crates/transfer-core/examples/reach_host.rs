//! A computer with Bloop Reach on, for `web/e2e/reach-engine.spec.ts` only. It
//! has no socket at all: packets of the phone's direct channel come and go as
//! lines, `p` and base64, and what was touched as `t` and JSON. The other lines stand for the person at the computer.
//!
//!     reach_host <folder> <key of the phone>
//!     reach_host --pilot <folder>             as `bloop --pilot`, for an agent
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::io::{AsyncBufReadExt, BufReader};
use transfer_core::{
    Module, Modules, Node,
    lab::Flow,
    people::{Kind, Tier},
    reach::{May, Reach},
    show::{Blind, Grip, Hands},
};
mod window;

/// It writes down what was touched, and touches nothing.
struct Paper;
impl Hands for Paper {
    fn begin(&self) -> Result<Box<dyn Grip>, Blind> {
        Ok(Box::new(Paper))
    }
}
impl Grip for Paper {
    fn person(&self) -> Option<std::time::Instant> {
        None
    }
    fn touch(&mut self, _: &screen::Window, touch: &screen::Touch) -> screen::Done {
        println!("t {}", serde_json::to_string(touch).unwrap());
        screen::Done::Yes
    }
    fn let_go(&mut self) {}
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args[1] == "--pilot" {
        let runtime = tokio::runtime::Runtime::new()?;
        let store = PathBuf::from(&args[2]).join("store");
        let (from, to) = (tokio::io::stdin(), tokio::io::stdout());
        let done = runtime.block_on(transfer_core::reach::pilot::carry(&store, from, to));
        runtime.shutdown_background();
        return done;
    }
    let (dir, phone) = (PathBuf::from(&args[1]), args[2].clone());
    let runtime = tokio::runtime::Runtime::new()?;
    runtime.block_on(async {
        let mut modules = Modules::NONE;
        modules.set(Module::Reach, true);
        let flow = Flow {
            channels_only: true,
            alone: true,
            ..Default::default()
        };
        let store = dir.join("store");
        let bound = Node::bind_lab_with(store.clone(), dir.join("in"), flow, modules);
        let (node, _events) = bound.await?;
        {
            let mut people = node.people.lock().unwrap();
            people.pair(&phone, "Phone", Kind::Phone);
            people.set_tier(&phone, Tier::Own)?;
        }
        let me = node.endpoint.id();
        let reach = Reach::new(&me, store, None);
        node.set_reach(reach.clone());
        let made = window::Made::default();
        reach.set_glass(Arc::new(made.clone()), Arc::new(Paper));
        reach.set_reader(Arc::new(made.clone()));
        let mut channel = node.lab_attach(phone.parse()?);
        let inlet = channel.inlet();
        println!("id {me}");
        tokio::spawn(async move {
            while let Some(packet) = channel.next().await {
                println!("p {}", STANDARD.encode(packet));
            }
        });
        let mut lines = BufReader::new(tokio::io::stdin()).lines();
        while let Some(line) = lines.next_line().await? {
            let hour = Duration::from_secs(3600);
            let (word, rest) = line.split_once(' ').unwrap_or((&line, ""));
            let (reach, phone) = (reach.clone(), phone.clone());
            let work = dir.join("work");
            let done = match word {
                "p" => {
                    inlet.received(STANDARD.decode(rest)?);
                    continue;
                }
                "glass" => tokio::task::spawn_blocking(move || {
                    reach.allow(&phone, May::Glass, Duration::from_secs(1200))
                }),
                "draw" => {
                    made.draw(rest.parse()?);
                    tokio::task::spawn_blocking(|| Ok(()))
                }
                "look" => tokio::task::spawn_blocking(move || reach.allow(&phone, May::Look, hour)),
                "run" => {
                    tokio::task::spawn_blocking(move || reach.allow(&phone, May::Run(work), hour))
                }
                "agent" => tokio::task::spawn_blocking(move || reach.allow_agent(&phone)),
                "yes" => tokio::task::spawn_blocking(move || {
                    let device = reach.overview().devices.remove(0);
                    let offer = device.offer.expect("a key was offered");
                    reach.answer_offer(&phone, &offer.id, true)
                }),
                _ => tokio::task::spawn_blocking(move || {
                    reach.stop();
                    Ok(())
                }),
            };
            println!("did {word} {:?}", done.await?.err());
        }
        reach.stop_and_wait(Duration::from_secs(3));
        Ok(())
    })
}
