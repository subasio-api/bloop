//! Sending, receiving, and everything done to a transfer.
use crate::*;

/// Where a saved computer is now: its saved route, or its code, plus anything
/// discovery has found since.
pub(crate) fn address(d: &Desktop, n: &Node, id: &str) -> Result<EndpointAddr> {
    let saved = d.prefs.lock().unwrap().routes.get(id).cloned();
    let mut addr = saved
        .as_deref()
        .and_then(|route| parse_device(route).ok())
        .map(Ok)
        .unwrap_or_else(|| parse_device(id))?;
    if let Some(peer) = n.peers.lock().unwrap().get(&addr.id.to_string())
        && let Ok(fresh) = parse_device(&peer.route)
    {
        addr.addrs.extend(fresh.addrs);
    }
    Ok(addr)
}

pub(crate) async fn run(
    d: &Desktop,
    n: Arc<Node>,
    op: Op,
    value: String,
    paths: Vec<PathBuf>,
) -> Result<Value> {
    match op {
        Op::ShareTicket => {
            if !n.offline && !n.online() {
                let _ =
                    tokio::time::timeout(std::time::Duration::from_secs(6), n.endpoint.online())
                        .await;
            }
            return Ok(json!({"text": n.ticket_for(&value)?}));
        }
        Op::Retry => {
            n.retry(&value)?;
        }
        Op::Receive => {
            n.pull(Ticket::parse(&value)?)?;
        }
        Op::Send => {
            // The device, then a message on the lines below it.
            let (value, message) = match value.split_once('\n') {
                Some((id, message)) => (id.to_owned(), message.trim().to_owned()),
                None => (value, String::new()),
            };
            anyhow::ensure!(
                message.chars().count() <= Extra::MESSAGE,
                "Keep the message under 1,000 characters."
            );
            let addr = if value.is_empty() {
                None
            } else {
                Some(address(d, &n, &value)?)
            };
            let mut share = prepare_shown(&d.preparing, paths).await?;
            share.extra.message = message;
            let Some(addr) = addr else {
                if !n.offline && !n.online() {
                    let _ = tokio::time::timeout(
                        std::time::Duration::from_secs(6),
                        n.endpoint.online(),
                    )
                    .await;
                }
                return Ok(json!({"text":n.share(share)?.0}));
            };
            let id = addr.id.to_string();
            n.push(addr, share)?;
            let _guard = d.mutations.lock().await;
            let mut p = d.prefs.lock().unwrap();
            let last = p.saved.contains_key(&id).then_some(id);
            if p.last != last {
                p.last = last;
                // The files are on their way. A full disk here must not say otherwise.
                if let Err(e) = p.persist() {
                    eprintln!("Could not remember the last device: {e:#}");
                }
            }
        }
        // Send the files of an earlier send again, to the computer they went
        // to. Files moved or deleted since are left out and named in the
        // answer; if none is left nothing is sent.
        Op::SendAgain => {
            let (at, to) = transfer_core::again_request(&value)?;
            let (entry, found) = n.send_again(at)?;
            anyhow::ensure!(
                !found.present.is_empty(),
                "These files were moved or deleted. Select them again to send."
            );
            // Another computer must be one of the saved ones.
            let target = match to {
                Some(id) => {
                    anyhow::ensure!(
                        d.prefs.lock().unwrap().saved.contains_key(&id),
                        "Send again goes to saved computers only."
                    );
                    id
                }
                None => entry.peer.clone(),
            };
            let addr = address(d, &n, &target)
                .context("That computer is no longer saved. Select the files again.")?;
            let mut share = prepare_shown(&d.preparing, found.present).await?;
            share.extra.message = entry.message;
            n.push(addr, share)?;
            return Ok(json!({"missing": found.missing}));
        }
        // Reply about a history entry, to the computer on the other end.
        Op::Reply => {
            let data: Value = serde_json::from_str(&value)?;
            let text = data["text"].as_str().unwrap_or_default();
            // A request or held transfer has no history entry yet, so it is
            // named by the other computer and the transfer instead.
            if let (Some(peer), Some(re)) = (data["peer"].as_str(), data["transfer"].as_str()) {
                return Ok(json!(n.reply_to(peer, re, text).await?));
            }
            let at = data["at"]
                .as_u64()
                .context("That transfer is no longer in the history")?;
            return Ok(json!(n.reply(at, text).await?));
        }
        // A short note to a saved computer, about no transfer.
        Op::QuickNote => {
            let data: Value = serde_json::from_str(&value)?;
            let id = data["id"].as_str().context("Choose a computer")?;
            let text = data["text"].as_str().unwrap_or_default();
            anyhow::ensure!(
                d.prefs.lock().unwrap().saved.contains_key(id),
                "Quick notes go to saved computers only."
            );
            let addr = address(d, &n, id)?;
            n.quick_note(addr, text).await?;
        }
        // Accept only the ticked files; the others are never asked for.
        Op::AcceptOnly => {
            let data: Value = serde_json::from_str(&value)?;
            let id = data["id"].as_str().context("Transfer ended")?;
            let only: Vec<u32> = serde_json::from_value(data["only"].clone())
                .context("Bloop did not understand that choice")?;
            anyhow::ensure!(!only.is_empty(), "Tick at least one file to accept");
            let j = n
                .jobs
                .lock()
                .unwrap()
                .get(id)
                .context("Transfer ended")?
                .clone();
            // Every file must be listed to choose among them.
            anyhow::ensure!(
                j.files().len() == j.snapshot().count,
                "Too many files to choose from. Accept them all or decline."
            );
            j.accept(Some(only));
        }
        _ => {
            let j = n
                .jobs
                .lock()
                .unwrap()
                .get(&value)
                .context("Transfer ended")?
                .clone();
            j.action.send_replace(match op {
                Op::Pause => Action::Pause,
                Op::Resume => Action::Run,
                Op::Cancel => Action::Cancel,
                Op::Accept => Action::Accept,
                Op::Decline => Action::Decline,
                _ => anyhow::bail!("Unknown action"),
            });
        }
    }
    Ok(Value::Null)
}
