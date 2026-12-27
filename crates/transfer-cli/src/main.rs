mod bench;
use anyhow::{Result, bail};
use std::{sync::Arc, time::Duration};
use tokio::time::{sleep, timeout};
use transfer_core::*;
#[tokio::main]
async fn main() -> Result<()> {
    let mut args: Vec<_> = std::env::args().skip(1).collect();
    // Before anything opens this computer's own identity.
    if args.first().is_some_and(|a| a == "bench") {
        return bench::main(&args[1..]).await;
    }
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
                    p.peer.parse().map(fingerprint).unwrap_or_default(),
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
                eprintln!("{} {:?} {}", p.state, p.file, p.error);
                for note in &p.notes {
                    eprintln!("  {note}")
                }
            }
        }
    });
    let job: Arc<Job> = match args.first().map(String::as_str) {
        Some("watch") if args.len() == 4 && args[2] == "--to" => {
            return watch_folder(
                node,
                std::path::Path::new(&args[1]),
                parse_device(&args[3])?,
                &home().join("cli"),
            )
            .await;
        }
        Some("send") if args.get(1).is_some_and(|a| a == "--to") && args.len() >= 4 => node.push(
            parse_device(&args[2])?,
            list(args[3..].iter().map(Into::into).collect())?,
        )?,
        Some("send") if args.len() > 1 && args[1] != "--to" => {
            let share = list(args[1..].iter().map(Into::into).collect())?;
            if !offline {
                let _ = timeout(Duration::from_secs(6), node.endpoint.online()).await;
            }
            let (ticket, j) = node.share(share)?;
            println!("{ticket}");
            j
        }
        Some("receive") if args.len() == 2 => node.pull(Ticket::parse(&args[1])?)?,
        Some("doctor") if args.len() <= 2 => {
            if !offline {
                let _ = timeout(Duration::from_secs(6), node.endpoint.online()).await;
            }
            println!(
                "Mode: {}",
                if offline { "direct only" } else { "automatic" }
            );
            println!(
                "Internet relay: {}",
                if node.online() {
                    "connected"
                } else if offline {
                    "disabled"
                } else {
                    "unavailable"
                }
            );
            println!(
                "Local discovery: {}",
                if node.discovery_available {
                    "listening"
                } else {
                    "unavailable"
                }
            );
            println!("Device code: {}", device_code(&node.endpoint.addr()));
            let result = if let Some(code) = args.get(1) {
                let p = node.probe(parse_device(code)?).await?;
                println!("Peer: {} · {} · {} ms", p.state, p.route, p.rtt);
                Ok(())
            } else {
                Ok(())
            };
            node.endpoint.close().await;
            return result;
        }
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
        _ => bail!(
            "Usage: bloop [--offline] send [--to DEVICE] <path...> | watch DIR --to DEVICE | receive <ticket> | nearby | doctor [DEVICE] | bench [OPTIONS]"
        ),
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

// Treat the directory as a durable queue. Coalesce OS events while a job is active.
async fn watch_folder(
    node: Arc<Node>,
    dir: &std::path::Path,
    destination: EndpointAddr,
    store: &std::path::Path,
) -> Result<()> {
    use notify::{RecursiveMode, Watcher};
    let dir = dir.canonicalize()?;
    anyhow::ensure!(
        dir.is_dir()
            && dir.parent().is_some()
            && dir != downloads().canonicalize().unwrap_or_else(|_| downloads()),
        "Choose a dedicated outbox"
    );
    anyhow::ensure!(
        destination.id != node.endpoint.id(),
        "Choose a different device"
    );
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if !matches!(&event,Ok(e) if e.kind.is_access()) {
            let _ = tx.try_send(event.map(|_| ()));
        }
    })?;
    watcher.watch(&dir, RecursiveMode::NonRecursive)?;
    let receipts = store.join("sent").join(destination.id.to_string());
    std::fs::create_dir_all(&receipts)?;
    eprintln!(
        "Watching for completed files for {}. Press Ctrl+C to stop.",
        fingerprint(destination.id)
    );
    let mut previous = std::collections::HashMap::new();
    loop {
        let mut scanned = std::collections::HashMap::new();
        for item in std::fs::read_dir(&dir)? {
            let item = item?;
            let name = item.file_name();
            let name = name.to_string_lossy();
            if !item.file_type()?.is_file()
                || name.starts_with('.')
                || [".part", ".tmp", ".crdownload", ".download", ".bloop"]
                    .iter()
                    .any(|ext| name.to_ascii_lowercase().ends_with(ext))
            {
                continue;
            }
            let path = item.path();
            let m = item.metadata()?;
            let stamp = (m.len(), m.modified()?);
            if scanned.len() < 10000 {
                scanned.insert(path.clone(), stamp);
            }
            if previous.get(&path) == Some(&stamp) {
                continue;
            }
            let share = tokio::task::spawn_blocking(move || list(vec![path])).await??;
            let receipt = receipts.join(share.manifest.id());
            if receipt.try_exists()? {
                continue;
            }
            node.push(destination.clone(), share)?.wait().await?;
            atomic(&receipt, b"verified")?;
        }
        previous = scanned;
        rx.recv()
            .await
            .ok_or_else(|| anyhow::anyhow!("Watcher stopped"))??;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// The same folder watch as `watch_sends_completed_files_only` in
    /// `tests/friends.rs`, over loopback, so no firewall can decide the result.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_watched_folder_sends_completed_files_only() -> Result<()> {
        let root = tempfile::tempdir()?;
        let folder = root.path().join("Outbox");
        let out = root.path().join("Received");
        let store = root.path().join("sender");
        fs::create_dir(&folder)?;
        fs::write(folder.join("draft.part"), b"unfinished")?;
        let (receiver, mut events) =
            Node::bind(root.path().join("receiver"), out.clone(), true).await?;
        let (sender, _sent) = Node::bind(store.clone(), out.clone(), true).await?;
        let id = receiver.endpoint.id();
        let port = receiver
            .endpoint
            .bound_sockets()
            .iter()
            .find(|a| a.is_ipv4())
            .unwrap()
            .port();
        let to = EndpointAddr::new(id).with_ip_addr(([127, 0, 0, 1], port).into());
        let watching = tokio::spawn({
            let (sender, folder, store) = (sender.clone(), folder.clone(), store.clone());
            async move { watch_folder(sender, &folder, to, &store).await }
        });
        timeout(Duration::from_secs(35), async {
            for file in ["first.txt", "second.txt"] {
                let draft = folder.join("staging.tmp");
                fs::write(&draft, file)?;
                fs::rename(draft, folder.join(file))?;
                loop {
                    let event = events.recv().await.unwrap();
                    assert_eq!(event.file, file);
                    if event.state == "Request" {
                        receiver.jobs.lock().unwrap()[&event.id]
                            .action
                            .send_replace(Action::Accept);
                    }
                    if event.state == "Complete" {
                        break;
                    }
                }
                assert_eq!(fs::read_to_string(out.join(file))?, file);
            }
            // One receipt each is what keeps a file from being sent again.
            let receipts = store.join("sent").join(id.to_string());
            while fs::read_dir(&receipts)?.count() < 2 {
                sleep(Duration::from_millis(10)).await;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await??;
        assert!(!watching.is_finished());
        watching.abort();
        sender.endpoint.close().await;
        receiver.endpoint.close().await;
        Ok(())
    }
}
