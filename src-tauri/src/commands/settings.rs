//! Changing one setting and saving it.
use crate::commands::people::group_names;
use crate::*;

pub(crate) async fn run(
    app: &AppHandle,
    d: &Desktop,
    n: &Arc<Node>,
    op: Op,
    value: String,
) -> Result<()> {
    let folder = async {
        if op != Op::Folder {
            return None;
        }
        rfd::AsyncFileDialog::new().pick_folder().await
    };
    let (folder, _guard) = after_picking(&d.mutations, folder).await;
    let mut p = d.prefs.lock().unwrap().clone();
    let mut restart = true;
    match op {
        Op::Folder => {
            if let Some(f) = folder {
                p.folder = Some(f.path().to_owned());
                *n.folder.lock().unwrap() = f.path().to_owned()
            }
        }
        Op::Login => {
            if p.login {
                app.autolaunch().disable()?
            } else {
                app.autolaunch().enable()?
            }
            p.login = app.autolaunch().is_enabled()?;
            p.login_decided = true;
        }
        Op::Save => {
            let addr = parse_device(&value)?;
            let id = addr.id.to_string();
            anyhow::ensure!(
                id != n.endpoint.id().to_string(),
                "Enter the other computer's device key"
            );
            let route = if addr.is_empty() {
                n.peers
                    .lock()
                    .unwrap()
                    .get(&id)
                    .map(|peer| peer.route.clone())
                    .or_else(|| p.routes.get(&id).cloned())
                    .unwrap_or_else(|| device_code(&addr))
            } else {
                device_code(&addr)
            };
            p.routes.insert(id.clone(), route);
            let label = n
                .peers
                .lock()
                .unwrap()
                .get(&id)
                .map(|p| p.name.clone())
                .unwrap_or_else(|| format!("Computer {}", id[..6].to_uppercase()));
            p.blocked.remove(&id);
            if !p.saved.contains_key(&id) {
                let mut book = p.people();
                book.pair(&id, &label, people::Kind::Computer);
                p = p.with_people(&book)?;
            }
        }
        Op::Forget => p.forget(&value),
        Op::Block => {
            let id = value.parse::<EndpointId>()?.to_string();
            if p.blocked.remove(&id).is_none() {
                let name = p
                    .labels
                    .get(&id)
                    .or_else(|| p.saved.get(&id))
                    .cloned()
                    .or_else(|| n.peers.lock().unwrap().get(&id).map(|x| x.name.clone()))
                    .unwrap_or_else(|| "Unknown device".into());
                p.forget(&id);
                p.blocked.insert(id, name);
            }
        }
        Op::KnownOnly => p.known_only = !p.known_only,
        Op::KeepHistory => p.no_history = !p.no_history,
        Op::FileMenu => {
            menu::offer(p.no_file_menu)?;
            p.no_file_menu = !p.no_file_menu;
        }
        Op::HoldAfter => {
            let secs: u64 = value.trim().parse().context("Choose a wait")?;
            anyhow::ensure!(
                hold::HOLD_AFTER_CHOICES.contains(&secs),
                "Choose one of the offered waits"
            );
            p.hold_after_secs = secs;
        }
        Op::Relay => {
            // Checked first, so a refused address changes nothing.
            let chosen = personal_relay_choice(&value)?;
            // Switching restarts the connections, the same rule as
            // moving between relays: never under a moving transfer
            // or a request someone is answering.
            anyhow::ensure!(
                !n.home_move_blocked(),
                "Wait until no files are moving, no request is waiting and no call goes on, then save the relay again."
            );
            p.relay = chosen;
        }
        Op::Module => {
            let next = switch_module(p.modules, &value)?;
            if next == p.modules {
                return Ok(());
            }
            // Taking Reach back never waits for anything.
            let stopping = p.modules.on(Module::Reach) && !next.on(Module::Reach);
            if stopping {
                reach::off(app, d);
            }
            // Neither does hanging up.
            if !next.on(Module::Interact) {
                n.hang_up().await;
            }
            // Offered protocols are fixed when the network starts, so this
            // restarts it, under the same rule as changing the relay.
            let busy = n.home_move_blocked();
            anyhow::ensure!(
                !busy || stopping,
                "Wait until no files are moving, no request is waiting and no call goes on, then try again."
            );
            restart = !busy;
            p.modules = next;
        }
        Op::Alias => {
            anyhow::ensure!(value.len() <= 120, "Name too long");
            p.alias = value.trim().to_owned();
        }
        Op::Beam => {
            set_beam(app, !p.beam)?;
            p.beam = !p.beam;
        }
        Op::Theme => {
            p.system_theme = value == "system";
            p.light = value == "light";
        }
        Op::Offline => {
            anyhow::ensure!(!n.in_call(), "Hang up before changing connection mode.");
            anyhow::ensure!(
                n.jobs.lock().unwrap().values().all(|j| {
                    let state = j.snapshot().state;
                    matches!(state.as_str(), "Queued" | "Reconnecting") || at_rest(&state)
                }),
                "Finish or cancel active transfers and tickets before changing connection mode."
            );
            p.offline = !p.offline;
        }
        Op::Label | Op::Pin | Op::Color | Op::PhoneMark => {
            let data: serde_json::Value = serde_json::from_str(&value)?;
            let id = data["id"].as_str().context("Missing device ID")?.to_owned();
            match op {
                Op::PhoneMark => {
                    // Set or clear, never toggle, so a repeat is harmless.
                    p.phones.retain(|item| item != &id);
                    if data["phone"].as_bool() == Some(true) {
                        p.phones.push(id);
                    }
                }
                Op::Label => {
                    let groups = group_names(data["groups"].as_str().unwrap_or_default())?;
                    if groups.is_empty() {
                        p.groups.remove(&id);
                    } else {
                        p.groups.insert(id.clone(), groups);
                    }
                    let label = data["label"].as_str().unwrap_or("").trim();
                    if label.is_empty() {
                        p.labels.remove(&id);
                    } else {
                        p.labels.insert(id, label.chars().take(48).collect());
                    }
                }
                Op::Pin => {
                    if p.pinned.contains(&id) {
                        p.pinned.retain(|item| item != &id);
                    } else {
                        p.pinned.push(id);
                    }
                }
                _ => {
                    let color = data["color"].as_str().unwrap_or("blue");
                    if color == "blue" {
                        p.colors.remove(&id);
                    } else {
                        p.colors.insert(id, color.to_owned());
                    }
                }
            }
        }
        _ => {
            let id = value.parse::<EndpointId>()?.to_string();
            // A person's devices move together, so a group never
            // half-trusts and the switch never silently snaps back.
            let group = p.people().siblings(&id)?;
            if p.trusted.contains(&id) {
                p.trusted.retain(|i| !group.contains(i))
            } else {
                for key in group {
                    if !p.trusted.contains(&key) {
                        p.trusted.push(key)
                    }
                }
            }
        }
    }
    // A grouped device's name and colour belong to its person.
    if matches!(op, Op::Label | Op::Color)
        && let Ok(data) = serde_json::from_str::<Value>(&value)
        && let Some(id) = data["id"].as_str()
    {
        let mut book = p.people();
        let grouped = book
            .device(id)
            .filter(|(x, _)| x.devices.len() > 1)
            .map(|(x, _)| x.id.clone());
        if let Some(person) = grouped {
            let label = data["label"].as_str().unwrap_or("").trim();
            if op == Op::Color {
                book.set_color(&person, data["color"].as_str().unwrap_or("blue"))?;
            } else if !label.is_empty() {
                book.rename(&person, label)?;
            }
            p = p.with_people(&book)?;
        }
    }
    // Keep both forms in step so the next load reads exactly this.
    p = p.with_people(&p.people())?;
    if let Err(e) = p.persist() {
        if op == Op::Beam {
            set_beam(app, !p.beam)?;
        }
        return Err(e);
    }
    p.apply(n);
    if op == Op::Block && p.blocked.contains_key(&value) {
        n.stop_from(&value);
    }
    let relay = p.relay.clone();
    *d.prefs.lock().unwrap() = p;
    if op == Op::Relay {
        // Saved above, so the next launch uses the same relay.
        use_personal_relay(&relay);
    }
    if matches!(op, Op::Offline | Op::Relay | Op::Module) {
        if restart {
            start(app, d).await?;
        } else {
            tauri::async_runtime::spawn(restart_when_quiet(app.clone()));
        }
    }

    Ok(())
}

/// Reach was turned off while files were moving. It is over already; the network
/// lets go of its name once that harms nothing.
async fn restart_when_quiet(app: AppHandle) {
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        let d = app.state::<Desktop>();
        let _guard = d.mutations.lock().await;
        let wanted = d.prefs.lock().unwrap().modules.finished();
        let Some(n) = d.node.read().await.clone() else {
            return;
        };
        if n.modules() == wanted {
            return;
        }
        if !n.home_move_blocked() {
            drop(n);
            if let Err(e) = start(&app, &d).await {
                eprintln!("Bloop network restart failed: {e:#}");
            }
            return;
        }
    }
}
