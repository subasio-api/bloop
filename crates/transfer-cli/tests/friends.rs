// dirs uses HOME on macOS. On Windows, Known Folders would write into the real Downloads.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn standalone_round_trip() -> anyhow::Result<()> {
    use std::{fs, process::Stdio, time::Duration};
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        process::Command,
        time::timeout,
    };
    timeout(Duration::from_secs(40), async {
        let root = tempfile::tempdir()?;
        let tx = root.path().join("sender");
        let rx = root.path().join("receiver");
        fs::create_dir_all(&tx)?;
        fs::create_dir_all(&rx)?;
        let src = tx.join("sample.mov");
        let bytes = vec![19u8; transfer_core::CHUNK * 6 + 31];
        fs::write(&src, &bytes)?;
        let bin = env!("CARGO_BIN_EXE_bloop");
        let mut sender = Command::new(bin)
            .env("HOME", &tx)
            .args(["--offline", "send"])
            .arg(&src)
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()?;
        let mut ticket = String::new();
        BufReader::new(sender.stdout.take().unwrap())
            .read_line(&mut ticket)
            .await?;
        // Also over loopback: a firewall may hold a newly built program's
        // packets at the computer's own network address until someone allows it.
        let mut ticket = transfer_core::Ticket::parse(&ticket)?;
        let port = ticket
            .addr
            .ip_addrs()
            .find(|a| a.is_ipv4())
            .expect("an address in the ticket")
            .port();
        ticket.addr = ticket.addr.with_ip_addr(([127, 0, 0, 1], port).into());
        let ticket = ticket.text()?;
        let mut receiver = Command::new(bin)
            .env("HOME", &rx)
            .args(["--offline", "receive", &ticket])
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .spawn()?;
        receiver.stdin.take().unwrap().write_all(b"y\n").await?;
        assert!(receiver.wait().await?.success());
        assert!(sender.wait().await?.success());
        assert_eq!(fs::read(rx.join("Downloads/sample.mov"))?, bytes);
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    Ok(())
}

#[cfg(target_os = "macos")]
#[tokio::test(flavor = "multi_thread")]
async fn watch_sends_completed_files_only() -> anyhow::Result<()> {
    use std::{fs, time::Duration};
    use transfer_core::*;
    let root = tempfile::tempdir()?;
    let folder = root.path().join("Outbox");
    let out = root.path().join("Received");
    fs::create_dir(&folder)?;
    fs::write(folder.join("draft.part"), b"unfinished")?;
    let (receiver, mut events) =
        Node::bind(root.path().join("receiver"), out.clone(), true).await?;
    if !own_network_open(&receiver) {
        // A device code never names loopback, so nothing is left to test here.
        // `a_watched_folder_sends_completed_files_only` covers the watch itself.
        eprintln!("NOT RUN: a firewall blocks this program; allow it to run this test");
        receiver.endpoint.close().await;
        return Ok(());
    }
    let route = device_code(&receiver.endpoint.addr());
    let _sender = tokio::process::Command::new(env!("CARGO_BIN_EXE_bloop"))
        .env("HOME", root.path())
        .args(["--offline", "watch"])
        .arg(&folder)
        .args(["--to", &route])
        .kill_on_drop(true)
        .spawn()?;
    tokio::time::timeout(Duration::from_secs(35), async {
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
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    receiver.endpoint.close().await;
    Ok(())
}

#[cfg(target_os = "macos")]
/// Can this program hear itself at the computer's own network address? A firewall
/// that asks before a new program may be reached (the Mac's does) drops those
/// packets until someone answers, and every changed build is a new program.
fn own_network_open(node: &transfer_core::Node) -> bool {
    let Some(ip) = node
        .endpoint
        .addr()
        .ip_addrs()
        .map(|a| a.ip())
        .find(|ip| ip.is_ipv4() && !ip.is_loopback())
    else {
        return false;
    };
    let heard = || -> std::io::Result<bool> {
        let here = std::net::UdpSocket::bind("0.0.0.0:0")?;
        here.set_read_timeout(Some(std::time::Duration::from_millis(300)))?;
        let port = here.local_addr()?.port();
        let from = std::net::UdpSocket::bind("0.0.0.0:0")?;
        for _ in 0..3 {
            from.send_to(b"bloop", (ip, port))?;
            if here.recv(&mut [0; 8]).is_ok() {
                return Ok(true);
            }
        }
        Ok(false)
    };
    heard().unwrap_or(false)
}
