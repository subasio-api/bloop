//! Opening a `.beam` Capsule by double-clicking it (item 28): the installer makes Windows hand the
//! file's path to the app as a launch argument. A first launch keeps the path until the webview
//! has told Rust who the person's people are (a Capsule opens only with a contact's key); a second
//! launch is passed to the running copy, which tells the webview to open it.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::capsule::EXTENSION;

/// The event the webview hears when a second launch brings a Capsule.
pub const EVENT: &str = "capsule-file";

/// The Capsule named in a launch's arguments: the first existing `.beam` file.
pub fn path_in<I: IntoIterator<Item = S>, S: AsRef<str>>(args: I) -> Option<PathBuf> {
    args.into_iter().map(|arg| PathBuf::from(arg.as_ref())).find(|path| is_capsule(path) && path.is_file())
}

fn is_capsule(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}

/// The Capsule waiting to be opened, if any.
#[derive(Default)]
pub struct PendingCapsule(Mutex<Option<PathBuf>>);

impl PendingCapsule {
    pub fn set(&self, path: PathBuf) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(path);
    }

    /// Hands the path over once.
    pub fn take(&self) -> Option<PathBuf> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::TempDir;
    use super::*;

    #[test]
    fn the_capsule_is_the_first_existing_beam_file_in_the_arguments() {
        let dir = TempDir::new("capsule-launch");
        let (one, two, other) = (dir.0.join("one.beam"), dir.0.join("TWO.BEAM"), dir.0.join("note.txt"));
        for file in [&one, &two, &other] {
            std::fs::write(file, b"x").unwrap();
        }
        let args = |list: &[&Path]| list.iter().map(|p| p.display().to_string()).collect::<Vec<_>>();
        let missing = dir.0.join("gone.beam");
        assert_eq!(path_in(args(&[&other, &missing, &two, &one])), Some(two.clone()));
        assert_eq!(path_in(["bloop.exe".to_string(), "--hidden".to_string()]), None);
        assert_eq!(path_in(args(&[&other])), None, "only .beam files");
        assert_eq!(path_in(args(&[&dir.0])), None, "not a folder");
    }

    #[test]
    fn a_pending_capsule_is_handed_over_once() {
        let pending = PendingCapsule::default();
        assert_eq!(pending.take(), None);
        pending.set(PathBuf::from("a.beam"));
        pending.set(PathBuf::from("b.beam"));
        assert_eq!(pending.take(), Some(PathBuf::from("b.beam")));
        assert_eq!(pending.take(), None);
    }
}
