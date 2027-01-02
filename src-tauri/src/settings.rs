//! What the person chose, and reading and writing it.
use crate::*;

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Settings {
    #[serde(default)]
    pub(crate) schema: u8,
    #[serde(flatten)]
    pub(crate) extra: std::collections::BTreeMap<String, Value>,
    #[serde(default)]
    pub(crate) groups: std::collections::BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub(crate) alias: String,
    #[serde(default)]
    pub(crate) last: Option<String>,
    #[serde(default)]
    pub(crate) beam: bool,

    pub(crate) offline: bool,
    pub(crate) light: bool,
    /// Follow the computer's appearance instead of `light`.
    #[serde(default)]
    pub(crate) system_theme: bool,
    pub(crate) folder: Option<PathBuf>,
    pub(crate) trusted: Vec<String>,
    #[serde(default)]
    pub(crate) routes: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) saved: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) login: bool,
    #[serde(default)]
    pub(crate) labels: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) pinned: Vec<String>,
    /// Blocked devices and the names they used.
    #[serde(default)]
    pub(crate) blocked: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) known_only: bool,
    #[serde(default)]
    pub(crate) no_history: bool,
    /// No "Send with Bloop" in the menu of files.
    #[serde(default)]
    pub(crate) no_file_menu: bool,
    /// Whether Bloop starts with the computer was decided: by the person, or once by Bloop.
    #[serde(default)]
    pub(crate) login_decided: bool,
    #[serde(default)]
    pub(crate) colors: std::collections::BTreeMap<String, String>,
    /// Saved devices that are phones, so they get a phone icon. Only a label
    /// for display; it grants nothing.
    #[serde(default)]
    pub(crate) phones: Vec<String>,
    /// Seconds a request waits before a trusted friend's files are held.
    /// `0`, or anything not offered, means the 60 s default.
    #[serde(default)]
    pub(crate) hold_after_secs: u64,
    /// The personal relay typed into Settings, as `personal_relay_choice`
    /// keeps it. Empty means the relays this build lists. No token: the relay
    /// admits devices by identity (its allowlist).
    #[serde(default)]
    pub(crate) relay: String,
    /// The optional modules turned on. Left out while all are off, so the
    /// file is then the one 0.6.0 writes.
    #[serde(default, skip_serializing_if = "Modules::is_off")]
    pub(crate) modules: Modules,
    /// How this person talks. Left out until they choose something.
    #[serde(default, skip_serializing_if = "Talking::is_new")]
    pub(crate) sound: Talking,
}
/// The choices about calls.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Talking {
    pub(crate) mic: Option<String>,
    pub(crate) speakers: Option<String>,
    /// Leave the microphone as it is.
    pub(crate) raw: bool,
    /// Only talk while this key is held, if there is one.
    pub(crate) key: Option<String>,
    /// How loud a device is here, where that is not 1.
    pub(crate) volumes: std::collections::BTreeMap<String, f32>,
}
impl Talking {
    fn is_new(&self) -> bool {
        *self == Self::default()
    }
}
/// A module switch as the window sends it: the state wanted, so a repeat
/// changes nothing. An unfinished module can be turned off, never on.
pub(crate) fn switch_module(modules: Modules, change: &str) -> Result<Modules> {
    #[derive(Deserialize)]
    struct Change {
        name: String,
        on: bool,
    }
    let change: Change = serde_json::from_str(change)?;
    let module = Module::parse(&change.name).context("Unknown setting")?;
    anyhow::ensure!(
        module.built() || !change.on,
        "This version of Bloop doesn't have that yet."
    );
    let mut next = modules;
    next.set(module, change.on);
    Ok(next)
}
impl Settings {
    pub(crate) fn display_name(&self) -> String {
        if self.alias.is_empty() {
            name()
        } else {
            self.alias.clone()
        }
    }
    /// Received files get their own folder unless another one was chosen.
    pub(crate) fn inbox(&self) -> PathBuf {
        self.folder
            .clone()
            .unwrap_or_else(|| downloads().join("Bloop"))
    }
    /// The people behind the saved devices. The flat lists still decide which
    /// keys are saved and blocked; the `people` entry adds grouping and tiers.
    pub(crate) fn people(&self) -> people::People {
        serde_json::to_value(self)
            .map(|v| people::People::load(&v))
            .unwrap_or_default()
    }
    /// These settings with `people` written back into both forms.
    pub(crate) fn with_people(&self, people: &people::People) -> Result<Settings> {
        let mut v = serde_json::to_value(self)?;
        people.store(&mut v)?;
        Ok(serde_json::from_value(v)?)
    }
    /// Hand the engine the rules about who may send here. They come from the
    /// people model, so a group never saves without asking unless every one
    /// of its devices may, and an unconfirmed key change gains nothing.
    pub(crate) fn apply(&self, n: &Node) {
        let book = self.people();
        let rules = book.legacy();
        // Who may have files held here when nobody answers, and how much.
        *n.people.lock().unwrap() = book;
        *n.trusted.lock().unwrap() = rules.trusted;
        *n.known.lock().unwrap() = rules.saved.into_keys().collect();
        *n.blocked.lock().unwrap() = rules.blocked.into_keys().collect();
        n.known_only
            .store(self.known_only, std::sync::atomic::Ordering::Relaxed);
        n.keep_history(!self.no_history);
        *n.hold_after.lock().unwrap() = hold::hold_after_secs(self.hold_after_secs);
        n.people_loaded();
        // Whoever is no longer the person's own device loses what it was allowed.
        n.reach_only_own();
    }
    pub(crate) fn forget(&mut self, id: &str) {
        self.saved.remove(id);
        self.routes.remove(id);
        self.labels.remove(id);
        self.colors.remove(id);
        self.phones.retain(|v| v != id);
        self.groups.remove(id);
        self.pinned.retain(|v| v != id);
        self.trusted.retain(|v| v != id);
        if self.last.as_deref() == Some(id) {
            self.last = None
        }
    }
    pub(crate) fn persist(&self) -> Result<()> {
        settings_file::save(&home(), &serde_json::to_vec(self)?, SCHEMA.into())
    }
}

/// The settings schema this build writes. Raising it means writing the
/// upgrade below; `settings_file` keeps the older file recoverable.
pub(crate) const SCHEMA: u8 = 1;
#[cfg(test)]
pub(crate) fn load_settings(dir: &std::path::Path) -> Result<Settings> {
    load_settings_noting(dir).map(|(p, _)| p)
}
/// Like `load_settings`, plus a plain notice when the pre-update backup could
/// not be written (so the file was left as it was and saves are paused).
pub(crate) fn load_settings_noting(dir: &std::path::Path) -> Result<(Settings, Option<String>)> {
    let path = dir.join(settings_file::SETTINGS);
    let mut notice = None;
    match std::fs::read(&path) {
        Ok(bytes) => {
            let mut p: Settings = serde_json::from_slice(&bytes)?;
            anyhow::ensure!(
                p.schema <= SCHEMA,
                "This settings file requires a newer Bloop"
            );
            if p.schema < SCHEMA {
                // Keep the file exactly as it was before upgrading it, so a
                // failed or undone update can always go back to it.
                let from = p.schema.into();
                p.schema = SCHEMA;
                if let Err(e) = settings_file::upgrade(dir, &bytes, from, &serde_json::to_vec(&p)?)
                {
                    // No room for the backup: open these settings anyway and
                    // leave the file as it was. Saves are refused until the
                    // backup can be written, so nothing is lost.
                    eprintln!("Settings opened without upgrading the file: {e:#}");
                    notice = Some(
                        "Your settings opened, but Bloop couldn't save a backup of them first. \
                         Changes won't be saved until there is free disk space."
                            .to_string(),
                    );
                }
            }
            Ok((p, notice))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok((
            Settings {
                schema: SCHEMA,
                system_theme: true,
                ..Default::default()
            },
            None,
        )),
        Err(e) => Err(e.into()),
    }
}
/// Bad settings must never keep Bloop from opening. Keep the file, open the
/// newest sound copy (see `settings_file`), and say so. Starting fresh is the
/// last resort and safe: it trusts no one.
pub(crate) fn settings_or_default(dir: &std::path::Path) -> (Settings, Option<String>) {
    let error = match load_settings_noting(dir) {
        Ok(loaded) => return loaded,
        Err(e) => e,
    };
    eprintln!("Could not load settings: {error:#}");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let recovered = settings_file::recover(
        dir,
        SCHEMA.into(),
        |b| serde_json::from_slice::<Settings>(b).is_ok(),
        now,
    );
    let settings = recovered
        .bytes
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Settings {
            schema: SCHEMA,
            ..Default::default()
        });
    (settings, Some(recovered.notice))
}
