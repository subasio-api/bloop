//! The paths the person picked in the system file picker or dropped on the window. Only these
//! can be offered, so a page in the webview can't send a file the person never chose, whatever
//! it asks for.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

#[derive(Default)]
pub struct Picked(Mutex<HashSet<PathBuf>>);

impl Picked {
    /// Records paths the person chose (from the picker or a drop).
    pub fn allow(&self, paths: impl IntoIterator<Item = PathBuf>) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).extend(paths);
    }

    /// True if the person chose exactly this path (a folder's contents go with it when offered).
    pub fn contains(&self, path: &Path) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).contains(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_chosen_paths_are_allowed() {
        let picked = Picked::default();
        assert!(!picked.contains(Path::new("C:/Users/me/secret.txt")));
        picked.allow([PathBuf::from("C:/Users/me/Photos"), PathBuf::from("C:/Users/me/a.txt")]);
        assert!(picked.contains(Path::new("C:/Users/me/Photos")));
        assert!(picked.contains(Path::new("C:/Users/me/a.txt")));
        assert!(!picked.contains(Path::new("C:/Users/me/Photos/../secret.txt")), "no way out of a picked folder");
        assert!(!picked.contains(Path::new("C:/Users/me/Photos/inside.jpg")), "only what was picked itself");
        assert!(!picked.contains(Path::new("C:/Users/me")));
    }
}
