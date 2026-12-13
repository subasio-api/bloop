//! Where received files are saved: the folder the person chose, else Downloads (item 22).
//!
//! The choice is one line in a file in the app's folder. If that folder is gone later (a drive
//! unplugged), files go to Downloads again instead of failing, and the choice comes back by itself
//! when the folder does. "Show in Explorer" only ever reveals a path inside the save folder or
//! Downloads, so the webview cannot make Rust open anything else.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

const FILE: &str = "save-folder.txt";

/// What Settings shows.
#[derive(serde::Serialize, Debug, PartialEq, Eq)]
pub struct SaveView {
    /// Where files go now.
    pub folder: String,
    /// True when the person chose it; false means Downloads.
    pub custom: bool,
}

pub struct SaveFolder {
    file: PathBuf,
    chosen: Mutex<Option<PathBuf>>,
}

impl SaveFolder {
    /// Reads the saved choice (if any) from `dir`, the app's folder.
    pub fn load(dir: &Path) -> Self {
        let file = dir.join(FILE);
        let chosen = std::fs::read_to_string(&file).ok().map(|s| PathBuf::from(s.trim())).filter(|p| p.is_absolute());
        SaveFolder { file, chosen: Mutex::new(chosen) }
    }

    fn chosen(&self) -> Option<PathBuf> {
        self.chosen.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The folder to save into: the chosen one while it exists, else `downloads`.
    pub fn resolve(&self, downloads: PathBuf) -> PathBuf {
        match self.chosen() {
            Some(p) if p.is_dir() => p,
            _ => downloads,
        }
    }

    pub fn view(&self, downloads: PathBuf) -> SaveView {
        let folder = self.resolve(downloads);
        let custom = self.chosen().is_some_and(|p| p == folder);
        SaveView { folder: folder.display().to_string(), custom }
    }

    /// Chooses `folder` (it must be an existing folder) or, with `None`, goes back to Downloads.
    pub fn set(&self, folder: Option<PathBuf>) -> Result<(), String> {
        match &folder {
            Some(p) => {
                if !p.is_absolute() || !p.is_dir() {
                    return Err("that is not a folder".into());
                }
                if let Some(dir) = self.file.parent() {
                    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                }
                std::fs::write(&self.file, p.display().to_string()).map_err(|e| e.to_string())?;
            }
            None => match std::fs::remove_file(&self.file) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.to_string()),
            },
        }
        *self.chosen.lock().unwrap_or_else(PoisonError::into_inner) = folder;
        Ok(())
    }

    /// `path` as a real path if it is a file or folder inside the save folder or Downloads; an error if it
    /// is anywhere else (or is not there).
    pub fn revealable(&self, downloads: PathBuf, path: &str) -> Result<PathBuf, String> {
        let real = Path::new(path).canonicalize().map_err(|_| "that file is no longer there".to_string())?;
        let roots = [Some(downloads), self.chosen()];
        let inside = roots.into_iter().flatten().filter_map(|r| r.canonicalize().ok()).any(|r| real.starts_with(r));
        if inside {
            Ok(real)
        } else {
            Err("that is not in your save folder".into())
        }
    }
}

/// Opens the system file manager with `path` selected.
pub fn reveal(path: &Path) -> Result<(), String> {
    use std::process::Command;
    #[cfg(windows)]
    let status = {
        use std::os::windows::process::CommandExt;
        // Explorer reads its own quoting: `/select,"C:\a b\c.txt"`, so the argument goes in raw. It
        // wants plain backslashes, not the `\\?\` form canonicalizing makes.
        let plain = path.display().to_string();
        let plain = plain.strip_prefix(r"\\?\").unwrap_or(&plain);
        Command::new("explorer.exe").raw_arg(format!("/select,\"{plain}\"")).status()
    };
    #[cfg(target_os = "macos")]
    let status = Command::new("open").arg("-R").arg(path).status();
    #[cfg(all(not(windows), not(target_os = "macos")))]
    let status = Command::new("xdg-open").arg(if path.is_dir() { path } else { path.parent().unwrap_or(path) }).status();
    // Explorer answers 1 even when it worked, so only a program that could not start is an error.
    status.map(|_| ()).map_err(|e| format!("could not open the file manager: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let d = std::env::temp_dir().join(format!("bloop-savefolder-{name}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn downloads_until_a_folder_is_chosen_and_the_choice_survives_a_restart() {
        let app = temp("app");
        let (dl, mine) = (temp("dl"), temp("mine"));
        let s = SaveFolder::load(&app);
        assert_eq!(s.resolve(dl.clone()), dl);
        assert!(!s.view(dl.clone()).custom);
        s.set(Some(mine.clone())).unwrap();
        assert_eq!(s.resolve(dl.clone()), mine);
        assert!(s.view(dl.clone()).custom);
        // A new start reads it back.
        assert_eq!(SaveFolder::load(&app).resolve(dl.clone()), mine);
        // Going back to Downloads sticks too.
        s.set(None).unwrap();
        assert_eq!(SaveFolder::load(&app).resolve(dl.clone()), dl);
        for d in [app, dl, mine] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn a_missing_folder_falls_back_to_downloads_and_comes_back_with_the_folder() {
        let app = temp("gone-app");
        let (dl, mine) = (temp("gone-dl"), temp("gone-mine"));
        let s = SaveFolder::load(&app);
        s.set(Some(mine.clone())).unwrap();
        std::fs::remove_dir_all(&mine).unwrap();
        assert_eq!(s.resolve(dl.clone()), dl);
        assert!(!s.view(dl.clone()).custom);
        std::fs::create_dir_all(&mine).unwrap();
        assert_eq!(s.resolve(dl.clone()), mine);
        for d in [app, dl, mine] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn only_a_real_folder_can_be_chosen() {
        let app = temp("bad-app");
        let s = SaveFolder::load(&app);
        let file = app.join("a-file.txt");
        std::fs::write(&file, b"x").unwrap();
        assert!(s.set(Some(file)).is_err());
        assert!(s.set(Some(app.join("nope"))).is_err());
        assert!(s.set(Some(PathBuf::from("relative/dir"))).is_err());
        assert!(!app.join(FILE).exists());
        let _ = std::fs::remove_dir_all(app);
    }

    #[test]
    fn reveal_only_inside_the_save_folder_or_downloads() {
        let app = temp("rev-app");
        let (dl, mine, other) = (temp("rev-dl"), temp("rev-mine"), temp("rev-other"));
        let s = SaveFolder::load(&app);
        s.set(Some(mine.clone())).unwrap();
        let (a, b, c) = (dl.join("a.txt"), mine.join("b.txt"), other.join("c.txt"));
        for f in [&a, &b, &c] {
            std::fs::write(f, b"x").unwrap();
        }
        assert!(s.revealable(dl.clone(), a.to_str().unwrap()).is_ok());
        assert!(s.revealable(dl.clone(), b.to_str().unwrap()).is_ok());
        assert!(s.revealable(dl.clone(), mine.to_str().unwrap()).is_ok());
        assert!(s.revealable(dl.clone(), c.to_str().unwrap()).is_err());
        // Out of the folder by `..` is out.
        let sneaky = mine.join("..").join(other.file_name().unwrap()).join("c.txt");
        assert!(s.revealable(dl.clone(), sneaky.to_str().unwrap()).is_err());
        assert!(s.revealable(dl.clone(), mine.join("missing.txt").to_str().unwrap()).is_err());
        for d in [app, dl, mine, other] {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}
