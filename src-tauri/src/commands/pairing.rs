//! Pairing a new computer with a short code.
use crate::*;

/// A pairing in progress or just finished, as the window shows it.
#[derive(Default, Serialize)]
pub(crate) struct Pairing {
    pub(crate) code: String,
    /// Set once the other computer is saved.
    pub(crate) peer: Option<String>,
    pub(crate) error: String,
    #[serde(skip)]
    pub(crate) task: Option<Waiting>,
}
/// Closing the screen drops this, which ends the code.
pub(crate) struct Waiting(tauri::async_runtime::JoinHandle<()>);
impl Drop for Waiting {
    fn drop(&mut self) {
        self.0.abort()
    }
}
/// Save a device that just proved who it is. Trust is a separate choice.
pub(crate) async fn save_paired(d: &Desktop, n: &Node, peer: Paired) -> Result<String> {
    let _guard = d.mutations.lock().await;
    let mut p = d.prefs.lock().unwrap().clone();
    let id = peer.id.to_string();
    p.blocked.remove(&id);
    p.routes.insert(id.clone(), peer.route);
    // A new key that looks like a known device is held apart with a warning.
    let mut book = p.people();
    book.pair(&id, &peer.name, people::Kind::Computer);
    let mut p = p.with_people(&book)?;
    // A phone says what it is, whichever side typed the code.
    if peer.phone && !p.phones.contains(&id) {
        p.phones.push(id.clone());
    }
    p.persist()?;
    p.apply(n);
    *d.prefs.lock().unwrap() = p;
    Ok(id)
}

pub(crate) async fn run(
    app: &AppHandle,
    d: &Desktop,
    n: Arc<Node>,
    op: Op,
    value: String,
) -> Result<()> {
    match op {
        Op::PairShow => {
            // The old code ends before a new one begins.
            d.pairing.lock().unwrap().take();
            let showing = n.pair_show().await?;
            let code = showing.code.to_string();
            let handle = app.clone();
            let shown = code.clone();
            let mut pairing = d.pairing.lock().unwrap();
            let task = tauri::async_runtime::spawn(async move {
                let d = handle.state::<Desktop>();
                let result = match showing.wait(&n).await {
                    Ok(peer) => save_paired(&d, &n, peer).await,
                    Err(e) => Err(e),
                };
                // A newer code may be on screen by now.
                if let Some(p) = d
                    .pairing
                    .lock()
                    .unwrap()
                    .as_mut()
                    .filter(|p| p.code == shown)
                {
                    p.task = None;
                    match result {
                        Ok(id) => p.peer = Some(id),
                        Err(e) => p.error = e.to_string(),
                    }
                }
            });
            *pairing = Some(Pairing {
                code,
                task: Some(Waiting(task)),
                ..Default::default()
            });
        }
        Op::PairJoin => {
            let peer = n.pair_join(&value).await?;
            let id = save_paired(d, &n, peer).await?;
            *d.pairing.lock().unwrap() = Some(Pairing {
                peer: Some(id),
                ..Default::default()
            });
        }
        Op::PairEnd => {
            d.pairing.lock().unwrap().take();
        }
        _ => anyhow::bail!("Unknown action"),
    }
    Ok(())
}
