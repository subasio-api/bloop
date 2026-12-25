//! Keeping `settings.json` recoverable across updates.
//!
//! Settings carry a `schema` number. The rules every build follows:
//!
//! - before a build upgrades settings from schema `n`, it writes the file as
//!   it was to `settings-v{n}.backup.json` ([`backup_name`]);
//! - before every save, the last sound file of the current schema is copied
//!   to `settings.previous.json` ([`PREVIOUS`]);
//! - a file that cannot be read, or that a newer Bloop wrote (an update that
//!   was then undone by installing this release again), is never deleted or
//!   overwritten in place: it is set aside under a dated name, and the newest
//!   sound copy this build can read is opened instead.
//!
//! Starting with new settings is the last resort, and it is always said.
use crate::atomic;
use anyhow::Result;
use std::{fs, path::Path};

pub const SETTINGS: &str = "settings.json";
pub const PREVIOUS: &str = "settings.previous.json";

/// The copy kept before settings are upgraded from `schema`.
pub fn backup_name(schema: u64) -> String {
    format!("settings-v{schema}.backup.json")
}

/// The schema a settings file names; `0` when it names none (v0.4.2), and
/// `None` when it is not a JSON object at all.
pub fn schema(bytes: &[u8]) -> Option<u64> {
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let object = value.as_object()?;
    Some(object.get("schema").and_then(|s| s.as_u64()).unwrap_or(0))
}

/// Keep `old`, a settings file of schema `from`, as its backup. Writing the
/// same bytes again (a retry after an interrupted upgrade) changes nothing.
fn keep_backup(dir: &Path, old: &[u8], from: u64) -> Result<()> {
    let backup = dir.join(backup_name(from));
    if fs::read(&backup).is_ok_and(|b| b == old) {
        return Ok(());
    }
    atomic(&backup, old)
}

/// Upgrade `settings.json` from `old` (schema `from`) to `new`. The old file
/// is backed up first; when that fails (a full disk, say) nothing is
/// replaced and the error is returned, so the caller can keep using the
/// upgraded settings in memory and leave the file exactly as it was. An
/// upgrade cut off between the two writes simply runs again next start.
pub fn upgrade(dir: &Path, old: &[u8], from: u64, new: &[u8]) -> Result<()> {
    keep_backup(dir, old, from)?;
    atomic(&dir.join(SETTINGS), new)
}

/// Save settings, keeping the file they replace as [`PREVIOUS`] when it is a
/// sound file of the `current` schema. A file of an older schema is never
/// replaced until its backup exists: if the backup cannot be written, the
/// save fails and the older file stays.
pub fn save(dir: &Path, bytes: &[u8], current: u64) -> Result<()> {
    let path = dir.join(SETTINGS);
    if let Ok(old) = fs::read(&path)
        && old != bytes
    {
        match schema(&old) {
            Some(s) if s == current => {
                // Best effort: a missing previous copy never stops a save.
                let _ = atomic(&dir.join(PREVIOUS), &old);
            }
            Some(s) if s < current => keep_backup(dir, &old, s)?,
            _ => {}
        }
    }
    atomic(&path, bytes)
}

/// What [`recover`] opened.
#[derive(Debug, PartialEq, Eq)]
pub struct Recovered {
    /// The sound copy now in `settings.json`, or `None` to start fresh.
    pub bytes: Option<Vec<u8>>,
    /// What happened, in the words the window shows.
    pub notice: String,
}

/// `settings.json` could not be opened by this build. Set it aside and open
/// the newest sound copy instead. `sound` says whether this build can read a
/// copy; `now` (seconds) names the set-aside file.
pub fn recover(dir: &Path, current: u64, sound: impl Fn(&[u8]) -> bool, now: u64) -> Recovered {
    let path = dir.join(SETTINGS);
    let newer = fs::read(&path)
        .ok()
        .and_then(|b| schema(&b))
        .filter(|s| *s > current);
    let aside = match newer {
        Some(s) => format!("settings-from-newer-bloop-v{s}-{now}.json"),
        None => format!("settings-unreadable-{now}.json"),
    };
    // Never lose the file: move it, or at least copy it, before anything
    // else is written in its place.
    let kept = path.exists()
        && fs::rename(&path, dir.join(&aside))
            .or_else(|_| fs::copy(&path, dir.join(&aside)).map(|_| ()))
            .is_ok();
    let what = match newer {
        Some(_) => "These settings were saved by a newer Bloop",
        None => "Your settings could not be read",
    };
    let kept_text = if kept {
        format!(" The file is kept as {aside}.")
    } else {
        String::new()
    };
    if kept {
        let mut sources = Vec::new();
        if newer.is_some() {
            sources.push(backup_name(current));
        }
        sources.push(PREVIOUS.to_string());
        for source in sources {
            let Ok(bytes) = fs::read(dir.join(&source)) else {
                continue;
            };
            if schema(&bytes) == Some(current) && sound(&bytes) && atomic(&path, &bytes).is_ok() {
                return Recovered {
                    bytes: Some(bytes),
                    notice: format!(
                        "{what}, so Bloop opened the copy kept in {source}. Changes made since then are not in it.{kept_text}"
                    ),
                };
            }
        }
    }
    Recovered {
        bytes: None,
        notice: format!(
            "{what}, so Bloop started with new ones. Add your devices again.{kept_text}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(b: &[u8]) -> bool {
        serde_json::from_slice::<serde_json::Value>(b).is_ok_and(|v| v.get("saved").is_some())
    }
    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    /// The unreadable file can be neither moved nor copied aside (its aside
    /// name is taken by a folder here): it is left in place, never deleted,
    /// and the notice does not claim it was kept under another name.
    #[test]
    fn an_unmovable_unreadable_file_is_left_in_place() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let bytes = b"{broken";
        fs::write(dir.path().join(SETTINGS), bytes)?;
        fs::create_dir(dir.path().join("settings-unreadable-7.json"))?;
        let r = recover(dir.path(), 1, sound, 7);
        assert!(r.bytes.is_none());
        assert!(r.notice.contains("started with new ones"), "{}", r.notice);
        assert!(!r.notice.contains("is kept as"), "{}", r.notice);
        assert_eq!(fs::read(dir.path().join(SETTINGS))?, bytes);
        Ok(())
    }

    #[test]
    fn schemas_are_read_without_trusting_the_rest() {
        assert_eq!(schema(br#"{"saved":{}}"#), Some(0), "v0.4.2 names none");
        assert_eq!(schema(br#"{"schema":1}"#), Some(1));
        assert_eq!(schema(br#"{"schema":"2"}"#), Some(0));
        assert_eq!(schema(b"[1]"), None);
        assert_eq!(schema(b"{broken"), None);
        assert_eq!(backup_name(1), "settings-v1.backup.json");
    }

    #[test]
    fn every_save_keeps_the_file_it_replaces() -> Result<()> {
        let d = tempfile::tempdir()?;
        save(d.path(), br#"{"schema":1,"saved":{"a":"A"}}"#, 1)?;
        assert!(!d.path().join(PREVIOUS).exists(), "nothing to keep yet");
        save(d.path(), br#"{"schema":1,"saved":{"a":"A","b":"B"}}"#, 1)?;
        assert_eq!(
            fs::read(d.path().join(PREVIOUS))?,
            br#"{"schema":1,"saved":{"a":"A"}}"#
        );
        // Saving the same bytes again keeps the older copy.
        save(d.path(), br#"{"schema":1,"saved":{"a":"A","b":"B"}}"#, 1)?;
        assert_eq!(
            fs::read(d.path().join(PREVIOUS))?,
            br#"{"schema":1,"saved":{"a":"A"}}"#
        );
        // A broken or foreign file is never kept as the previous copy.
        fs::write(d.path().join(SETTINGS), b"{broken")?;
        save(d.path(), br#"{"schema":1,"saved":{}}"#, 1)?;
        assert_eq!(
            fs::read(d.path().join(PREVIOUS))?,
            br#"{"schema":1,"saved":{"a":"A"}}"#
        );
        Ok(())
    }

    #[test]
    fn unreadable_settings_reopen_the_previous_copy() -> Result<()> {
        let d = tempfile::tempdir()?;
        let good = br#"{"schema":1,"saved":{"a":"A"}}"#;
        fs::write(d.path().join(PREVIOUS), good)?;
        fs::write(d.path().join(SETTINGS), b"{broken")?;
        let r = recover(d.path(), 1, sound, 7);
        assert_eq!(r.bytes.as_deref(), Some(&good[..]));
        assert!(r.notice.contains("could not be read"), "{}", r.notice);
        assert!(r.notice.contains("settings.previous.json"));
        assert!(r.notice.contains("settings-unreadable-7.json"));
        assert_eq!(fs::read(d.path().join(SETTINGS))?, good);
        assert_eq!(
            fs::read(d.path().join("settings-unreadable-7.json"))?,
            b"{broken"
        );
        Ok(())
    }

    #[test]
    fn settings_from_a_newer_bloop_are_kept_and_the_pre_update_copy_opens() -> Result<()> {
        let d = tempfile::tempdir()?;
        let before = br#"{"schema":1,"saved":{"a":"A"}}"#;
        let newer = br#"{"schema":2,"saved":{"a":"A"},"modules":{"msg":true}}"#;
        // The newer build kept this release's file before upgrading it.
        fs::write(d.path().join(backup_name(1)), before)?;
        // Its own previous copy is of its schema, so never opened here.
        fs::write(d.path().join(PREVIOUS), br#"{"schema":2,"saved":{}}"#)?;
        fs::write(d.path().join(SETTINGS), newer)?;
        let r = recover(d.path(), 1, sound, 9);
        assert_eq!(r.bytes.as_deref(), Some(&before[..]));
        assert!(r.notice.contains("newer Bloop"), "{}", r.notice);
        assert!(r.notice.contains("settings-v1.backup.json"));
        assert_eq!(
            fs::read(d.path().join("settings-from-newer-bloop-v2-9.json"))?,
            newer,
            "the newer settings are untouched for when it is installed again"
        );
        assert_eq!(fs::read(d.path().join(SETTINGS))?, before);
        Ok(())
    }

    /// An update cut off after the backup was written but before
    /// `settings.json` was replaced: the next start upgrades again, and the
    /// backup still holds the file exactly as it was.
    #[test]
    fn an_upgrade_cut_off_after_the_backup_runs_again() -> Result<()> {
        let d = tempfile::tempdir()?;
        let old = br#"{"saved":{"a":"A"}}"#;
        let new = br#"{"schema":1,"saved":{"a":"A"}}"#;
        fs::write(d.path().join(SETTINGS), old)?;
        // What the interrupted start left behind.
        fs::write(d.path().join(backup_name(0)), old)?;
        assert_eq!(schema(&fs::read(d.path().join(SETTINGS))?), Some(0));
        upgrade(d.path(), old, 0, new)?;
        assert_eq!(fs::read(d.path().join(SETTINGS))?, new);
        assert_eq!(fs::read(d.path().join(backup_name(0)))?, old);
        assert_eq!(files(d.path()), ["settings-v0.backup.json", SETTINGS]);
        // A retry of a finished upgrade changes nothing.
        upgrade(d.path(), old, 0, new)?;
        assert_eq!(fs::read(d.path().join(backup_name(0)))?, old);
        Ok(())
    }

    /// When the backup cannot be written (here its name is taken by a
    /// folder, as a full disk would refuse it), the older file is neither
    /// upgraded nor replaced by a later save.
    #[test]
    fn an_older_file_is_never_replaced_without_its_backup() -> Result<()> {
        let d = tempfile::tempdir()?;
        let old = br#"{"saved":{"a":"A"}}"#;
        let new = br#"{"schema":1,"saved":{"a":"A","b":"B"}}"#;
        fs::write(d.path().join(SETTINGS), old)?;
        fs::create_dir(d.path().join(backup_name(0)))?;
        assert!(upgrade(d.path(), old, 0, new).is_err());
        assert_eq!(fs::read(d.path().join(SETTINGS))?, old);
        assert!(save(d.path(), new, 1).is_err());
        assert_eq!(fs::read(d.path().join(SETTINGS))?, old);
        assert!(!d.path().join(PREVIOUS).exists());
        // Once there is room, the save keeps the backup and goes through.
        fs::remove_dir(d.path().join(backup_name(0)))?;
        save(d.path(), new, 1)?;
        assert_eq!(fs::read(d.path().join(backup_name(0)))?, old);
        assert_eq!(fs::read(d.path().join(SETTINGS))?, new);
        Ok(())
    }

    #[test]
    fn with_no_sound_copy_bloop_starts_fresh_and_keeps_everything() -> Result<()> {
        let d = tempfile::tempdir()?;
        fs::write(d.path().join(SETTINGS), br#"{"schema":3}"#)?;
        // A copy this build cannot read is not opened.
        fs::write(d.path().join(backup_name(1)), br#"{"schema":1}"#)?;
        let r = recover(d.path(), 1, sound, 5);
        assert_eq!(r.bytes, None);
        assert!(r.notice.contains("newer Bloop") && r.notice.contains("Add your devices again"));
        assert_eq!(
            files(d.path()),
            [
                "settings-from-newer-bloop-v3-5.json",
                "settings-v1.backup.json"
            ]
        );
        // Nothing there at all: nothing to keep, nothing claimed.
        let empty = tempfile::tempdir()?;
        let r = recover(empty.path(), 1, sound, 5);
        assert_eq!(r.bytes, None);
        assert!(!r.notice.contains("kept as"), "{}", r.notice);
        Ok(())
    }
}
