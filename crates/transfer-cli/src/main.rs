use anyhow::{Result, bail};
use std::{sync::Arc, time::Duration};
use tokio::time::{sleep, timeout};
use transfer_core::*;
#[tokio::main]
async fn main() -> Result<()> {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    let offline = args.first().is_some_and(|a| a == "--offline");
    if offline {
        args.remove(0);
    }
    let (node, mut events) = Node::bind(home().join("cli"), downloads(), offline).await?;
    eprintln!("{} · {}", name(), fingerprint(node.endpoint.id()));
    let n = node.clone();
    tokio::spawn(async move {
        while let Some(p) = events.recv().await {
            if p.state == "Request" {
                eprintln!(
                    "{} offers {:?} ({} files, {} bytes). Accept into {:?}? [y/N]",
                    p.peer[..6].to_uppercase(),
                    p.file,
                    p.count,
                    p.total,
                    downloads()
                );
                let yes = tokio::task::spawn_blocking(|| {
                    let mut s = String::new();
                    std::io::stdin().read_line(&mut s).is_ok() && s.trim().eq_ignore_ascii_case("y")
                })
                .await
                .unwrap_or(false);
                if let Some(j) = n.jobs.lock().unwrap().get(&p.id) {
                    j.action
                        .send_replace(if yes { Action::Accept } else { Action::Decline });
                }
            } else {
                eprintln!("{} {:?} {}", p.state, p.file, p.error)
            }
        }
    });
    let job: Arc<Job> = match args.first().map(String::as_str) {
        Some("send") if args.len() > 1 => {
            let share = prepare(args[1..].iter().map(Into::into).collect())?;
            if !offline {
                let _ = timeout(Duration::from_secs(6), node.endpoint.online()).await;
            }
            let (ticket, j) = node.share(share)?;
            println!("{ticket}");
            j
        }
        Some("receive") if args.len() == 2 => node.pull(Ticket::parse(&args[1])?)?,
        Some("nearby") => {
            let mut last = vec![];
            eprintln!("Listening for nearby devices. Ctrl+C to exit.");
            loop {
                let peers: Vec<_> = node
                    .peers
                    .lock()
                    .unwrap()
                    .values()
                    .map(|p| format!("{:?} · {}", p.name, fingerprint(p.id)))
                    .collect();
                if peers != last {
                    println!("{}", peers.join("\n"));
                    last = peers
                }
                sleep(Duration::from_secs(2)).await;
            }
        }
        _ => bail!("Usage: bloop [--offline] send <path...> | receive <ticket> | nearby"),
    };
    let result = loop {
        tokio::select! {r=job.wait()=>break r,_=sleep(Duration::from_secs(1))=>{
        let p=job.snapshot();
        if p.state!="Request"{eprintln!("{} · {} / {} bytes · {:.1} MB/s · {}",p.state,p.done,p.total,p.speed,p.route)}
        }}
    };
    node.endpoint.close().await;
    result
}
