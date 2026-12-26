//! The file list that starts every transfer, and the rules for names.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const CHUNK: usize = 1024 * 1024;
pub type Digest = [u8; 32];

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub hash: Digest,
    pub dir: bool,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Manifest(pub Vec<Entry>);
impl Manifest {
    pub fn id(&self) -> String {
        blake3::hash(&serde_json::to_vec(self).unwrap())
            .to_hex()
            .to_string()
    }
    pub fn total(&self) -> u64 {
        self.0.iter().map(|e| e.size).sum()
    }
    /// The entry indices a receiver fetches. `only` lists positions among the
    /// files alone (folders left out), in the order a receiver shows them;
    /// `None` takes every file. Fetching some is safe with every sender,
    /// v0.4.2 included: senders serve only what is asked for, and finish when
    /// the receiver says it is done.
    pub fn chosen(&self, only: Option<&[u32]>) -> Result<Vec<usize>> {
        let files: Vec<usize> = (self.0.iter().enumerate())
            .filter(|(_, e)| !e.dir)
            .map(|(i, _)| i)
            .collect();
        let Some(only) = only else {
            return Ok(files);
        };
        ensure!(!only.is_empty(), "Choose at least one file");
        let mut picked = Vec::with_capacity(only.len());
        for &k in only {
            let i = *files.get(k as usize).context("Invalid file choice")?;
            // In order and each once, so nothing is fetched twice.
            ensure!(
                !matches!(picked.last(), Some(&last) if last >= i),
                "Invalid file choice"
            );
            picked.push(i);
        }
        Ok(picked)
    }
    /// The bytes these entries hold.
    pub fn size_of(&self, picked: &[usize]) -> u64 {
        picked
            .iter()
            .filter_map(|&i| self.0.get(i))
            .map(|e| e.size)
            .sum()
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.0.is_empty() && self.0.len() <= 50000,
            "Invalid entry count"
        );
        let mut names = HashSet::new();
        let mut total = 0u64;
        for e in &self.0 {
            ensure!(
                e.name.len() <= 4096
                    && clean(&e.name)? == e.name
                    && names.insert(e.name.to_lowercase()),
                "Unsafe or duplicate name"
            );
            ensure!(!e.dir || e.size == 0, "Invalid folder");
            total = total.checked_add(e.size).context("Oversized transfer")?;
        }
        Ok(())
    }
}
pub fn clean(name: &str) -> Result<String> {
    ensure!(
        !name.contains('\\') && name.as_bytes().get(1) != Some(&b':'),
        "Invalid path"
    );
    name.split('/')
        .map(|part| {
            ensure!(
                !part.is_empty() && part != "." && part != "..",
                "Unsafe relative path"
            );
            let s = sanitize_filename::sanitize_with_options(
                part,
                sanitize_filename::Options {
                    windows: true,
                    truncate: true,
                    replacement: "_",
                },
            );
            ensure!(
                !s.is_empty() && !s.to_lowercase().ends_with(".part"),
                "Invalid or reserved file name"
            );
            Ok(s)
        })
        .collect::<Result<Vec<_>>>()
        .map(|v| v.join("/"))
}
/// What travels beside the file list. Versions before 0.5 ignore it.
#[derive(Clone, Default, Serialize, Deserialize, Debug)]
pub struct Extra {
    /// A short message from the sender.
    pub message: String,
    /// When each file last changed, in seconds since 1970. 0 when unknown.
    pub modified: Vec<u64>,
    /// Which files are marked as programs on Mac and Linux.
    pub executable: Vec<bool>,
}
impl Extra {
    pub const MESSAGE: usize = 1000;
    /// Never trust what another device says about its own message.
    pub fn checked(mut self, files: usize) -> Self {
        self.message = self
            .message
            .trim()
            .chars()
            .filter(|c| !c.is_control() || *c == '\n')
            .take(Self::MESSAGE)
            .collect::<String>()
            .trim()
            .to_owned();
        if self.modified.len() != files {
            self.modified.clear();
        }
        if self.executable.len() != files {
            self.executable.clear();
        }
        self
    }
}
/// `name`, or the first of "name (2).ext", "name (3).ext"… that `available` allows.
pub fn free(name: &str, available: impl Fn(&str) -> bool) -> String {
    if available(name) {
        return name.to_owned();
    }
    let (dir, file) = match name.rsplit_once('/') {
        Some((dir, file)) => (format!("{dir}/"), file),
        None => (String::new(), name),
    };
    let (stem, ext) = match file.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && ext.len() <= 32 => (stem, format!(".{ext}")),
        _ => (file, String::new()),
    };
    // Names may be up to 255 bytes. Leave room for the number.
    let mut end = stem.len().min(200);
    while !stem.is_char_boundary(end) {
        end -= 1;
    }
    let stem = &stem[..end];
    (2u64..)
        .map(|n| format!("{dir}{stem} ({n}){ext}"))
        .find(|n| available(n))
        .unwrap()
}
pub fn compress(name: &str) -> bool {
    !matches!(
        name.rsplit('.')
            .next()
            .unwrap()
            .to_ascii_lowercase()
            .as_str(),
        "zip"
            | "gz"
            | "7z"
            | "mp4"
            | "mov"
            | "mkv"
            | "jpg"
            | "jpeg"
            | "png"
            | "webp"
            | "pdf"
            | "dmg"
            | "exe"
            | "heic"
    )
}

#[cfg(test)]
mod chosen_tests {
    use super::*;

    fn entry(name: &str, size: u64, dir: bool) -> Entry {
        Entry {
            name: name.into(),
            size,
            hash: [0; 32],
            dir,
        }
    }
    /// A folder first and one between files, as a computer sends a folder.
    fn bundle() -> Manifest {
        Manifest(vec![
            entry("Trip", 0, true),
            entry("Trip/a.jpg", 10, false),
            entry("Trip/b.jpg", 20, false),
            entry("Trip/More", 0, true),
            entry("Trip/More/c.mov", 40, false),
        ])
    }

    #[test]
    fn everything_is_every_file_and_no_folder() {
        let m = bundle();
        assert_eq!(m.chosen(None).unwrap(), vec![1, 2, 4]);
        assert_eq!(m.size_of(&m.chosen(None).unwrap()), m.total());
    }

    #[test]
    fn positions_skip_folders() {
        let m = bundle();
        let picked = m.chosen(Some(&[0, 2])).unwrap();
        assert_eq!(picked, vec![1, 4]);
        assert_eq!(m.size_of(&picked), 50);
        assert_eq!(m.chosen(Some(&[1])).unwrap(), vec![2]);
    }

    #[test]
    fn bad_choices_are_refused() {
        let m = bundle();
        assert!(m.chosen(Some(&[])).is_err(), "nothing chosen");
        assert!(m.chosen(Some(&[3])).is_err(), "past the last file");
        assert!(m.chosen(Some(&[u32::MAX])).is_err(), "far past the end");
        assert!(m.chosen(Some(&[1, 1])).is_err(), "twice");
        assert!(m.chosen(Some(&[2, 0])).is_err(), "out of order");
    }

    #[test]
    fn size_of_ignores_unknown_entries() {
        assert_eq!(bundle().size_of(&[1, 99]), 10);
    }

    /// Progress runs against the chosen bytes alone, and what is left out is
    /// exactly the rest of the manifest: nothing counted twice or lost.
    #[test]
    fn chosen_and_left_out_add_up_to_the_manifest() {
        let m = bundle();
        for only in [
            vec![0u32],
            vec![1],
            vec![2],
            vec![0, 1],
            vec![0, 2],
            vec![1, 2],
        ] {
            let picked = m.chosen(Some(&only)).unwrap();
            let left: Vec<usize> = (0..m.0.len())
                .filter(|i| !m.0[*i].dir && !picked.contains(i))
                .collect();
            assert_eq!(m.size_of(&picked) + m.size_of(&left), m.total(), "{only:?}");
            assert!(m.size_of(&picked) < m.total() || left.is_empty());
        }
    }

    #[test]
    fn choosing_every_position_equals_taking_all() {
        let m = bundle();
        assert_eq!(m.chosen(Some(&[0, 1, 2])).unwrap(), m.chosen(None).unwrap());
    }

    /// A lost transfer resumes with the same files: the same input always
    /// gives the same picks and the same progress total.
    #[test]
    fn a_choice_is_repeatable() {
        let m = bundle();
        let a = m.chosen(Some(&[1, 2])).unwrap();
        let b = m.chosen(Some(&[1, 2])).unwrap();
        assert_eq!(a, b);
        assert_eq!(m.size_of(&a), m.size_of(&b));
    }

    #[test]
    fn a_choice_never_includes_a_folder() {
        let m = bundle();
        let picked = m.chosen(Some(&[0, 1, 2])).unwrap();
        assert!(picked.iter().all(|&i| !m.0[i].dir));
    }

    /// A folders-only manifest has no file to choose from.
    #[test]
    fn folders_only_offers_nothing_to_choose() {
        let m = Manifest(vec![entry("Empty", 0, true)]);
        assert!(m.chosen(Some(&[0])).is_err());
        assert!(m.chosen(None).unwrap().is_empty());
        assert_eq!(m.size_of(&[]), 0);
    }
}
