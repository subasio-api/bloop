//! A computer with Bloop Reach on, for `web/e2e/reach-engine.spec.ts` only. It
//! has no socket at all: packets of the phone's direct channel come and go as
//! lines, `p` and base64. The other lines stand for the person at the computer.
//!
//!     reach_host <folder> <key of the phone>
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::{path::PathBuf, time::Duration};
use tokio::io::{AsyncBufReadExt, BufReader};
use transfer_core::{
    Module, Modules, Node,
    lab::Flow,
    people::{Kind, Tier},
    reach::{May, Reach},
};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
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
                "look" => tokio::task::spawn_blocking(move || reach.allow(&phone, May::Look, hour)),
                "run" => {
                    tokio::task::spawn_blocking(move || reach.allow(&phone, May::Run(work), hour))
                }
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
