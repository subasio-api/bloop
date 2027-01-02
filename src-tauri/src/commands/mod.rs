//! What the window asks for, one module per subject.
use crate::*;
pub(crate) mod held;
pub(crate) mod message;
pub(crate) mod pairing;
pub(crate) mod people;
mod settings;
pub(crate) mod transfer;

pub(crate) async fn execute(
    app: AppHandle,
    d: &Desktop,
    op: Op,
    value: String,
    paths: Vec<PathBuf>,
) -> Result<Value> {
    if op == Op::Init {
        let _guard = d.mutations.lock().await;
        if d.node.read().await.is_none() {
            start(&app, d).await?;
            if !cfg!(debug_assertions) {
                tauri::async_runtime::spawn(check_update(app));
            }
        }
        return Ok(Value::Null);
    }
    // The updater works even when the network engine did not start, so a
    // broken copy can still be replaced.
    match op {
        Op::UpdateCheck => {
            anyhow::ensure!(
                !d.prefs.lock().unwrap().offline,
                "Turn internet help back on to download the update."
            );
            run_update_check(&app).await;
            return Ok(json!(*d.update_status.lock().unwrap()));
        }
        Op::UpdateInstall => {
            install_update(&app)?;
            return Ok(Value::Null);
        }
        Op::OpenLink => {
            app.opener().open_url(web_address(&value)?, None::<&str>)?;
            return Ok(Value::Null);
        }
        Op::UpdateManual => {
            app.opener().open_url(RELEASES_PAGE, None::<&str>)?;
            return Ok(Value::Null);
        }
        // Nothing new starts with an outdated copy once a required release
        // has been verified. Running transfers, held files, history and
        // replies keep working.
        _ => {}
    }
    if transfer_core::update::gated(op.name()) {
        transfer_core::update::ensure_current(&d.update_status.lock().unwrap())?;
    }
    let n = d
        .node
        .read()
        .await
        .as_ref()
        .context("Network unavailable. Restart Bloop.")?
        .clone();
    match op {
        Op::DeviceCode => {
            // Give a newly started relay time to register. Local-only use
            // must never wait for external infrastructure.
            if !n.offline && !n.online() {
                let _ =
                    tokio::time::timeout(std::time::Duration::from_secs(6), n.endpoint.online())
                        .await;
            }
            return Ok(json!(device_code(&n.endpoint.addr())));
        }
        Op::ReviewDevice => {
            let addr = parse_device(&value)?;
            anyhow::ensure!(
                addr.id != n.endpoint.id(),
                "Enter the other computer's device code"
            );
            return Ok(json!({"id":addr.id.to_string(),"safety":fingerprint(addr.id)}));
        }
        Op::Pick => {
            let dialog = rfd::AsyncFileDialog::new();
            let paths = if value == "folders" {
                dialog.pick_folders().await
            } else {
                dialog.pick_files().await
            };
            return Ok(json!(
                paths
                    .unwrap_or_default()
                    .into_iter()
                    .map(|f| f.path().to_owned())
                    .collect::<Vec<_>>()
            ));
        }
        Op::TicketFile => {
            use std::io::Read;
            let mut bytes = Vec::new();
            let file = std::fs::File::open(value)?;
            anyhow::ensure!(file.metadata()?.is_file(), "Choose a ticket file");
            file.take(8192).read_to_end(&mut bytes)?;
            return Ok(json!(Ticket::parse(std::str::from_utf8(&bytes)?)?.text()?));
        }
        // Sizes for the list. A folder has none: adding it up could take minutes.
        Op::Measure => {
            return Ok(json!(
                paths
                    .iter()
                    .filter_map(|p| Some((p, p.metadata().ok()?)))
                    .map(|(p, m)| (p, if m.is_dir() { None } else { Some(m.len()) }))
                    .collect::<Vec<_>>()
            ));
        }
        Op::Paste => return Ok(json!(tokio::task::spawn_blocking(paste).await??)),
        Op::Text => {
            anyhow::ensure!(value.len() <= 1_000_000, "Text is limited to 1 MB");
            let dir = home().join("clipboard");
            std::fs::create_dir_all(&dir)?;
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_millis();
            let path = dir.join(format!("Text-{now}.txt"));
            atomic(&path, value.as_bytes())?;
            return Ok(json!(path));
        }
        Op::PhoneApp => {
            // Not configured: say so rather than show a QR code that goes nowhere.
            return match phone_app_address(option_env!("BLOOP_WEB_ORIGIN")) {
                Some(address) => {
                    let mut qr = code(address)?;
                    qr["configured"] = json!(true);
                    Ok(qr)
                }
                None => Ok(json!({"configured": false})),
            };
        }
        Op::PhoneInterfaces => {
            return Ok(json!(web_bridge::Bridge::local_addresses()?));
        }
        Op::Phone => {
            let _guard = d.mutations.lock().await;
            if let Some(bridge) = d.bridge.lock().unwrap().as_ref().filter(|b| b.active()) {
                return code(bridge.url.clone());
            }
            anyhow::ensure!(
                value != "existing",
                "Session ended. Start a new phone session."
            );
            let folder = n.folder.lock().unwrap().clone();
            let bridge = if value.is_empty() {
                web_bridge::Bridge::lan(folder, paths).await?
            } else {
                let ip = value.parse()?;
                anyhow::ensure!(
                    web_bridge::Bridge::local_addresses()?
                        .iter()
                        .any(|(_, candidate)| *candidate == ip),
                    "Network interface changed. Reopen phone sharing and choose a current network."
                );
                web_bridge::Bridge::start(ip, folder, paths).await?
            };
            let qr = code(bridge.url.clone())?;
            if let Some(uploads) = bridge.take_uploads() {
                watch_uploads(app.clone(), uploads);
            }
            *d.bridge.lock().unwrap() = Some(bridge);
            return Ok(qr);
        }
        Op::Stop => {
            let _guard = d.mutations.lock().await;
            d.bridge.lock().unwrap().take();
        }
        Op::ClearHistory => n.clear_history(),
        Op::CancelPrepare => {
            for p in d.preparing.lock().unwrap().iter() {
                p.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
        Op::Copy => {
            arboard::Clipboard::new()?.set_text(value)?;
        }
        // One file of a history entry's list, by position: the page never
        // names a path, so it can only reveal what the history recorded.
        Op::RevealFile => {
            let data: Value = serde_json::from_str(&value)?;
            let at = data["at"]
                .as_u64()
                .context("That transfer is no longer in the history")?;
            let i = data["i"].as_u64().context("That file is not listed")?;
            let path = n.history_file(at, usize::try_from(i)?)?;
            app.opener().reveal_item_in_dir(path)?;
        }
        Op::Reveal | Op::CopyText => {
            let at: u64 = value.parse()?;
            let info = n
                .history()
                .into_iter()
                .find(|p| p.at == at)
                .context("That transfer is no longer in the history")?;
            let path = info.path.context("No saved file")?;
            anyhow::ensure!(path.exists(), "That file was moved or deleted.");
            if op == Op::Reveal {
                app.opener().reveal_item_in_dir(path)?;
            } else {
                anyhow::ensure!(
                    !info.sending
                        && info.count == 1
                        && path
                            .extension()
                            .is_some_and(|x| x.eq_ignore_ascii_case("txt")),
                    "Only text files can be copied"
                );
                anyhow::ensure!(
                    path.metadata()?.len() <= 1_000_000,
                    "Text is too large to copy"
                );
                arboard::Clipboard::new()?.set_text(std::fs::read_to_string(path)?)?;
            }
        }
        Op::Snapshot | Op::RefreshNetwork => {
            return snapshot::snapshot(&app, d, &n, op == Op::RefreshNetwork).await;
        }
        Op::Beam
        | Op::Alias
        | Op::Forget
        | Op::Folder
        | Op::Theme
        | Op::Offline
        | Op::Trust
        | Op::Save
        | Op::Login
        | Op::Label
        | Op::Pin
        | Op::Color
        | Op::PhoneMark
        | Op::Block
        | Op::KnownOnly
        | Op::KeepHistory
        | Op::FileMenu
        | Op::HoldAfter
        | Op::Relay
        | Op::Module => settings::run(&app, d, &n, op, value).await?,
        // Kept by the core alone. The window learns only whether there is one.
        Op::Lane => n.set_lane_key(&value).await?,
        Op::People => people::run(d, &n, value).await?,
        Op::PairShow | Op::PairJoin | Op::PairEnd => pairing::run(&app, d, n, op, value).await?,
        Op::Messages
        | Op::MessageLatest
        | Op::MessageSend
        | Op::MessageRead
        | Op::MessageAlter
        | Op::MessageTyping
        | Op::MessageHold
        | Op::MessageRing
        | Op::MessageVoice
        | Op::Group => {
            return message::run(d, n, op, value, paths).await;
        }
        Op::ReachAllow
        | Op::ReachEnd
        | Op::ReachAnswer
        | Op::ReachRunStop
        | Op::ReachStop
        | Op::ReachRecord
        | Op::ReachAgent
        | Op::ReachScreen => reach::run(d, &n, op, value).await?,
        Op::Sound => return interact::sound(&app, d, &n, &value).await,
        Op::Call
        | Op::CallAnswer
        | Op::CallEnd
        | Op::CallMute
        | Op::CallDeafen
        | Op::Room
        | Op::CallWindows
        | Op::CallShare
        | Op::CallUnshare
        | Op::CallPoint
        | Op::CallBlind => return interact::run(d, &n, op, value).await,
        Op::UnpackHeld | Op::DiscardHeld => return held::run(n, op, value).await,
        Op::ShareTicket
        | Op::Retry
        | Op::Receive
        | Op::Send
        | Op::SendAgain
        | Op::Reply
        | Op::QuickNote
        | Op::AcceptOnly
        | Op::Pause
        | Op::Resume
        | Op::Cancel
        | Op::Accept
        | Op::Decline => return transfer::run(d, n, op, value, paths).await,
        Op::Init | Op::UpdateCheck | Op::UpdateInstall | Op::UpdateManual | Op::OpenLink => {
            unreachable!("answered above")
        }
    }
    Ok(Value::Null)
}

/// The address of a web page somebody wrote in a message, checked again here:
/// nothing else may be opened that way, such as a file or another program.
fn web_address(typed: &str) -> Result<String> {
    let url = tauri::Url::parse(typed).context("That is not a web address.")?;
    anyhow::ensure!(
        ["http", "https"].contains(&url.scheme())
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none(),
        "Bloop opens only web addresses."
    );
    Ok(url.into())
}

#[tauri::command]
pub(crate) async fn command(
    app: AppHandle,
    d: State<'_, Desktop>,
    op: Op,
    value: String,
    paths: Vec<PathBuf>,
) -> Result<Value, String> {
    execute(app, &d, op, value, paths)
        .await
        .map_err(|e| format!("{e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_opens_a_web_page_and_nothing_else() {
        for good in ["https://example.com/a?b=c#d", "http://localhost:3000/"] {
            assert_eq!(web_address(good).unwrap(), good);
        }
        for bad in [
            "",
            "example.com",
            "file:///etc/passwd",
            "smb://server/share",
            "javascript:alert(1)",
            "ms-settings:privacy",
            "https://bank.example@evil.example/",
        ] {
            assert!(web_address(bad).is_err(), "{bad}");
        }
    }
}
