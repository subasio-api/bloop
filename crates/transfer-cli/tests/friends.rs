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
