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
        let mut receiver = Command::new(bin)
            .env("HOME", &rx)
            .args(["--offline", "receive", ticket.trim()])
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
