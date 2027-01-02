//! Everything the window shows, gathered in one answer.
use crate::commands::held::held_view;
use crate::*;

pub(crate) async fn snapshot(
    app: &AppHandle,
    d: &Desktop,
    n: &Arc<Node>,
    only_refresh: bool,
) -> Result<Value> {
    let (seq, jobs) = crate::live::ordered(|| -> Vec<Value> {
        n.jobs
            .lock()
            .unwrap()
            .values()
            .map(|j| {
                let p = j.snapshot();
                let retry = matches!(p.state.as_str(), "Failed" | "Canceled" | "Declined")
                    && n.can_retry(&p.id);
                let request = p.state == "Request";
                let mut p = json!(p);
                p["retry"] = json!(retry);
                if request {
                    p["files"] = json!(j.files());
                    // Previews by position in `files`.
                    let previews: serde_json::Map<String, Value> = (j.previews().iter())
                        .filter_map(|t| Some((t.entry.to_string(), thumb_view(t)?)))
                        .collect();
                    p["previews"] = Value::Object(previews);
                }
                p
            })
            .collect()
    });
    let history = n.history();
    let node = n.clone();
    let held = tokio::task::spawn_blocking(move || held_view(&node.held())).await?;
    let preparing = {
        let all = d.preparing.lock().unwrap();
        let sum = |f: fn(&Preparing) -> &std::sync::atomic::AtomicU64| {
            all.iter()
                .map(|p| f(p).load(std::sync::atomic::Ordering::Relaxed))
                .sum::<u64>()
        };
        (!all.is_empty()).then(|| json!({"done":sum(|p| &p.done),"total":sum(|p| &p.total)}))
    };
    let mut warnings = n.restore_warnings.lock().unwrap().clone();
    warnings.extend(d.warning.clone());
    let peers = n
        .peers
        .lock()
        .unwrap()
        .values()
        .cloned()
        .collect::<Vec<_>>();
    let prefs = d.prefs.lock().unwrap().clone();
    let mut targets = std::collections::BTreeMap::new();
    for id in prefs.saved.keys() {
        let route = prefs.routes.get(id).map(String::as_str).unwrap_or(id);
        if let Ok(addr) = parse_device(route)
            .and_then(|a| {
                anyhow::ensure!(a.id.to_string() == *id, "Saved route identity mismatch");
                Ok(a)
            })
            .or_else(|_| parse_device(id))
        {
            targets.insert(id.clone(), addr);
        }
    }
    for peer in &peers {
        if let Ok(addr) = parse_device(&peer.route) {
            targets
                .entry(peer.id.to_string())
                .and_modify(|a| a.addrs.extend(addr.addrs.clone()))
                .or_insert(addr);
        }
    }
    let presence = n.check_devices(targets.into_values().collect(), only_refresh);
    if only_refresh {
        return Ok(Value::Null);
    }
    let sharing = d
        .bridge
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|b| b.active());
    let args = std::mem::take(&mut *d.args.lock().unwrap());
    let mut book = prefs.people();
    // Remember when saved devices were last reachable. Writes are rare
    // (see `People::observe`) and skipped while another change is
    // being saved; the next poll catches up.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |t| t.as_millis() as u64);
    let sightings: Vec<(String, people::Reach)> = presence
        .iter()
        .filter_map(|(id, p)| match p.state {
            "Reachable" => Some((id.clone(), people::Reach::Online)),
            "Unreachable" => Some((id.clone(), people::Reach::Offline)),
            _ => None,
        })
        .collect();
    // Release numbers saved devices said with their offers, saved with
    // the device so an outdated one is named and refused next time too.
    let releases = n.heard_releases();
    let mut changed = false;
    for (id, reach) in &sightings {
        changed |= book.observe(id, *reach, now);
    }
    for (id, release) in &releases {
        changed |= book.hear_release(id, release);
    }
    if changed && let Ok(_guard) = d.mutations.try_lock() {
        let current = d.prefs.lock().unwrap().clone();
        let mut fresh = current.people();
        for (id, reach) in &sightings {
            fresh.observe(id, *reach, now);
        }
        for (id, release) in &releases {
            fresh.hear_release(id, release);
        }
        if let Ok(next) = current.with_people(&fresh)
            && next.persist().is_ok()
        {
            *d.prefs.lock().unwrap() = next;
            book = fresh;
        }
    }
    let people = json!(book.view());
    let mut snapshot = json!({"update":*d.update_status.lock().unwrap(),"people":people,"sharing":sharing,"version":app.package_info().version.to_string(),"name":prefs.display_name(),"key":device_code(&n.endpoint.addr()),"id":fingerprint(n.endpoint.id()),"online":n.online(),"relayStatus":n.relay_diagnostic(),"relays":bloop_relays().iter().map(ToString::to_string).collect::<Vec<_>>(),"discovery":n.discovery_available,"presence":presence,"warnings":warnings,"pairing":*d.pairing.lock().unwrap(),"history":history,"held":held,"preparing":preparing,"peers":peers,"prefs":prefs,"folder":*n.folder.lock().unwrap(),"jobs":jobs,"args":args});
    // Which relay this computer waits on: "own", "fallback", "public" or "none".
    snapshot["home"] = json!(n.home.as_str());
    // Left out while there is none.
    if n.has_lane_key() {
        snapshot["lane"] = json!(true);
    }
    snapshot["seq"] = json!(seq);
    // The optional modules Settings may offer; left out when there are none.
    let modules = Module::offered();
    if !modules.is_empty() {
        snapshot["modules"] = json!(modules);
    }
    // Only while messages are on; the window shows nothing of them otherwise.
    if let Some(messages) = n.messages_overview().await? {
        snapshot["messages"] = json!(messages);
    }
    if let Some(call) = interact::view(n) {
        snapshot["call"] = call;
    }
    if let Some(reach) = reach::view(d) {
        snapshot["reach"] = reach;
    }
    Ok(snapshot)
}
