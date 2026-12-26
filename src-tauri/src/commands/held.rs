//! Files kept until the person decides about them.
use crate::*;

/// The most files a held transfer lists for ticking. Bigger ones are taken
/// whole or discarded, like requests.
pub(crate) const HELD_FILES: usize = 500;
/// Held transfers as Ready to Accept shows them. `entry` is each file's
/// position in the manifest, which is what unpacking takes.
pub(crate) fn held_view(held: &[hold::Held]) -> Vec<Value> {
    held.iter()
        .map(|h| {
            let all: Vec<_> = (h.manifest.0.iter().enumerate())
                .filter(|(_, e)| !e.dir)
                .collect();
            let files: Vec<Value> = (all.iter().take(HELD_FILES))
                .map(|(i, e)| {
                    let mut f = json!({"entry": i, "name": e.name, "size": e.size});
                    let thumb = h.thumbs.iter().find(|t| t.entry as usize == *i);
                    if let Some(v) = thumb.and_then(thumb_view) {
                        f["thumb"] = v;
                    }
                    f
                })
                .collect();
            json!({
                "id": h.id,
                "peer": h.peer,
                "heldAt": h.held_at,
                // The sender's own keep-for hint in ms; 0 means none.
                "expiryHint": h.expiry_ms,
                // Replies name the transfer by its manifest.
                "transfer": h.transfer(),
                "message": h.message,
                "total": h.size(),
                "count": all.len(),
                "files": files,
            })
        })
        .collect()
}
/// Which manifest entries to unpack. `null` takes everything; otherwise a
/// list of file positions as [`held_view`] gave them, never folders, never
/// empty, and only when every file was listed.
pub(crate) fn held_choice(
    h: &hold::Held,
    only: &Value,
) -> Result<std::collections::BTreeSet<usize>> {
    let files: Vec<usize> = (h.manifest.0.iter().enumerate())
        .filter(|(_, e)| !e.dir)
        .map(|(i, _)| i)
        .collect();
    if only.is_null() {
        return Ok((0..h.manifest.0.len()).collect());
    }
    let only: std::collections::BTreeSet<usize> =
        serde_json::from_value(only.clone()).context("Bloop did not understand that choice")?;
    anyhow::ensure!(!only.is_empty(), "Tick at least one file, or discard it");
    anyhow::ensure!(
        files.len() <= HELD_FILES,
        "Too many files to choose from. Save them all or discard them."
    );
    anyhow::ensure!(
        only.iter().all(|i| files.contains(i)),
        "Bloop did not understand that choice"
    );
    Ok(only)
}

pub(crate) async fn run(n: Arc<Node>, op: Op, value: String) -> Result<Value> {
    match op {
        // Save the ticked files of a held transfer; the rest are deleted.
        Op::UnpackHeld => {
            let data: Value = serde_json::from_str(&value)?;
            // Decrypting gigabytes takes a while, so not on the threads that
            // keep connections alive.
            let got = tokio::task::spawn_blocking(move || {
                let id = data["id"].as_str().context("Already reviewed")?;
                let held = n
                    .held()
                    .into_iter()
                    .find(|h| h.id == id)
                    .context("Already reviewed")?;
                let chosen = held_choice(&held, &data["only"])?;
                n.unpack_held(id, &chosen)
            })
            .await??;
            return Ok(json!({"saved": got.saved.len(), "refused": got.refused}));
        }
        Op::DiscardHeld => tokio::task::spawn_blocking(move || n.discard_held(&value)).await??,
        _ => anyhow::bail!("Unknown action"),
    }
    Ok(Value::Null)
}
