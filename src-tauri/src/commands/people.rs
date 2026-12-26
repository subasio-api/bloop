//! Friends & Devices: who may send here, and how they are named.
use crate::*;

/// Apply a Friends & Devices change. Returns the new settings and the keys
/// whose transfers must stop because they were just revoked. Devices that
/// are no longer saved lose their route, pin, groups and shortcut too.
pub(crate) fn change_people(
    p: &Settings,
    action: people::Action,
) -> Result<(Settings, Vec<String>)> {
    let mut book = p.people();
    let before = book.legacy();
    book.apply(action)?;
    let mut next = p.with_people(&book)?;
    for key in before.saved.keys() {
        if !next.saved.contains_key(key) {
            next.forget(key);
        }
    }
    let stopped = next
        .blocked
        .keys()
        .filter(|k| !before.blocked.contains_key(*k))
        .cloned()
        .collect();
    Ok((next, stopped))
}
pub(crate) fn group_names(raw: &str) -> Result<Vec<String>> {
    let mut names: Vec<String> = vec![];
    for item in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        anyhow::ensure!(
            item.chars().count() <= 32 && !item.contains(char::is_control),
            "Use up to 32 characters per group"
        );
        if !names
            .iter()
            .any(|x| x.to_lowercase() == item.to_lowercase())
        {
            names.push(item.to_owned())
        }
    }
    anyhow::ensure!(names.len() <= 16, "Choose up to 16 groups per device");
    Ok(names)
}

pub(crate) async fn run(d: &Desktop, n: &Node, value: String) -> Result<()> {
    let action: people::Action =
        serde_json::from_str(&value).context("Bloop did not understand that change")?;
    let _guard = d.mutations.lock().await;
    let p = d.prefs.lock().unwrap().clone();
    let (next, stopped) = change_people(&p, action)?;
    next.persist()?;
    next.apply(n);
    for key in stopped {
        n.stop_from(&key);
    }
    *d.prefs.lock().unwrap() = next;

    Ok(())
}
