//! What a folder was before a model worked in it, to put it back.
//!
//! On a Mac the whole folder is copied before the first change. That takes no space
//! and next to no time, since the disk keeps one copy of what is the same in both.
//! Where that is not possible only files that Bloop itself changes are copied.
//! Putting back touches only what the task changed and nobody changed since, and
//! moves what is there now aside instead of deleting it.
use super::*;
use std::{collections::BTreeMap, path::Path};

/// More than this many files are not copied: looking at them would take too long.
const FILES: usize = 100_000;
/// Copies of this many tasks are kept.
const KEPT: usize = 8;
const LIST: &str = "changes.json";
/// What is known from the beginning, for when Bloop ends in the middle.
const START: &str = "start.json";

/// What tells one state of a file from another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
struct Mark {
    size: u64,
    at: u128,
    link: bool,
}
type Marks = BTreeMap<PathBuf, Mark>;

#[derive(Clone, Serialize, serde::Deserialize)]
struct Change {
    path: PathBuf,
    was: bool,
    now: Option<Mark>,
}
#[derive(Serialize, serde::Deserialize)]
struct List {
    folder: PathBuf,
    changes: Vec<Change>,
    /// Folders that were not there before, and those that are gone.
    made: Vec<PathBuf>,
    lost: Vec<PathBuf>,
}
#[derive(Serialize, serde::Deserialize)]
struct Start {
    folder: PathBuf,
    whole: bool,
    single: BTreeMap<PathBuf, bool>,
}
/// The copy for one task.
pub(super) struct Copy {
    /// Where it is kept: `was` in it, and the list.
    at: PathBuf,
    folder: PathBuf,
    /// The whole folder, or only files one by one.
    before: Option<Marks>,
    /// For single files: whether they were there.
    single: BTreeMap<PathBuf, bool>,
}
/// How many were put back, and how many were left since somebody changed them.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Back {
    pub done: usize,
    pub left: usize,
}

fn mark(path: &Path) -> Option<Mark> {
    let m = fs::symlink_metadata(path).ok()?;
    let at = m.modified().ok()?;
    let at = at.duration_since(std::time::UNIX_EPOCH).ok()?;
    (!m.is_dir()).then(|| Mark {
        size: m.len(),
        at: at.as_nanos(),
        link: m.is_symlink(),
    })
}
/// Every file in the folder, by its name from there.
fn marks(folder: &Path) -> Result<Marks> {
    let mut all = Marks::new();
    for f in walkdir::WalkDir::new(folder).follow_links(false) {
        let f = f?;
        if let Some(m) = mark(f.path()) {
            all.insert(f.path().strip_prefix(folder)?.into(), m);
            ensure!(all.len() <= FILES, "Too many files");
        }
    }
    Ok(all)
}
/// Every folder below it, by its name from there.
fn folders(folder: &Path) -> std::collections::BTreeSet<PathBuf> {
    (walkdir::WalkDir::new(folder)
        .min_depth(1)
        .into_iter()
        .flatten())
    .filter(|f| f.file_type().is_dir())
    .filter_map(|f| Some(f.path().strip_prefix(folder).ok()?.to_path_buf()))
    .collect()
}
#[cfg(target_os = "macos")]
fn clone(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt as _;
    let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes());
    let (from, to) = (c(from)?, c(to)?);
    // Do not follow a link at the end.
    // SAFETY: two paths that outlive the call.
    match unsafe { libc::clonefile(from.as_ptr(), to.as_ptr(), 1) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}
#[cfg(not(target_os = "macos"))]
fn clone(_: &Path, _: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}
fn copy(from: &Path, to: &Path) -> Result<()> {
    if let Some(up) = to.parent() {
        fs::create_dir_all(up)?;
    }
    if clone(from, to).is_ok() {
        return Ok(());
    }
    if fs::symlink_metadata(from)?.is_symlink() {
        #[cfg(unix)]
        std::os::unix::fs::symlink(fs::read_link(from)?, to)?;
        #[cfg(not(unix))]
        anyhow::bail!("A link");
        #[cfg(unix)]
        return Ok(());
    }
    fs::copy(from, to)?;
    if let Ok(at) = fs::metadata(from).and_then(|m| m.modified()) {
        let _ = fs::File::options()
            .append(true)
            .open(to)
            .and_then(|f| f.set_modified(at));
    }
    Ok(())
}

impl Copy {
    /// Copies the whole folder, for programs whose changes nobody knows before.
    pub fn whole(at: &Path, folder: &Path) -> Result<Copy> {
        fs::create_dir_all(at)?;
        let before = marks(folder)?;
        clone(folder, &at.join("was")).inspect_err(|_| {
            let _ = fs::remove_dir_all(at);
        })?;
        let copy = Copy {
            at: at.into(),
            folder: folder.into(),
            before: Some(before),
            single: BTreeMap::new(),
        };
        copy.start()?;
        Ok(copy)
    }
    fn start(&self) -> Result<()> {
        let start = Start {
            folder: self.folder.clone(),
            whole: self.before.is_some(),
            single: self.single.clone(),
        };
        Ok(fs::write(self.at.join(START), serde_json::to_vec(&start)?)?)
    }
    /// The copy of a task that never came to its end.
    fn again(at: &Path) -> Result<Copy> {
        let start: Start = serde_json::from_slice(&fs::read(at.join(START))?)?;
        Ok(Copy {
            at: at.into(),
            folder: start.folder,
            before: start.whole.then(|| marks(&at.join("was"))).transpose()?,
            single: start.single,
        })
    }
    /// Files are copied one by one, each with [`Copy::keep`] before it changes.
    pub fn single(at: &Path, folder: &Path) -> Result<Copy> {
        fs::create_dir_all(at.join("was"))?;
        Ok(Copy {
            at: at.into(),
            folder: folder.into(),
            before: None,
            single: BTreeMap::new(),
        })
    }
    pub fn is_whole(&self) -> bool {
        self.before.is_some()
    }
    pub fn keep(&mut self, file: &Path) -> Result<()> {
        let name = file.strip_prefix(&self.folder)?;
        if self.before.is_some() || self.single.contains_key(name) {
            return Ok(());
        }
        let was = file.symlink_metadata().is_ok();
        if was {
            copy(file, &self.at.join("was").join(name))?;
        }
        self.single.insert(name.into(), was);
        self.start()
    }
    /// Notes what changed, now that the task is over. `None`: nothing did, and the
    /// copy is gone.
    pub fn finish(&self) -> Result<Option<usize>> {
        let mut changes = vec![];
        let changed = |path: &Path, was: Option<&Mark>, now: Option<Mark>| Change {
            path: path.into(),
            was: was.is_some(),
            now,
        };
        match &self.before {
            Some(before) => {
                let mut after = marks(&self.folder)?;
                for (path, was) in before {
                    let now = after.remove(path);
                    if now.as_ref() != Some(was) {
                        changes.push(changed(path, Some(was), now));
                    }
                }
                let new = after.into_iter();
                changes.extend(new.map(|(path, now)| changed(&path, None, Some(now))));
            }
            None => {
                for (path, was) in &self.single {
                    let now = mark(&self.folder.join(path));
                    let old = mark(&self.at.join("was").join(path));
                    if now.is_some() != *was || now != old {
                        changes.push(Change {
                            path: path.clone(),
                            was: *was,
                            now,
                        });
                    }
                }
            }
        }
        let (mut made, mut lost) = (vec![], vec![]);
        if self.before.is_some() {
            let (was, now) = (folders(&self.at.join("was")), folders(&self.folder));
            made = now.difference(&was).cloned().collect();
            lost = was.difference(&now).cloned().collect();
        }
        if changes.is_empty() && made.is_empty() && lost.is_empty() {
            fs::remove_dir_all(&self.at)?;
            return Ok(None);
        }
        let n = changes.len();
        let list = List {
            folder: self.folder.clone(),
            changes,
            made,
            lost,
        };
        fs::write(self.at.join(LIST), serde_json::to_vec(&list)?)?;
        Ok(Some(n))
    }
}
/// Puts back what the task changed, once.
pub(super) fn back(at: &Path) -> Result<Back> {
    ensure!(!at.join("undone").exists(), "It was put back before");
    if !at.join(LIST).exists() && Copy::again(at)?.finish()?.is_none() {
        return Ok(Back::default());
    }
    let list: List = serde_json::from_slice(&fs::read(at.join(LIST))?)?;
    ensure!(list.folder.is_dir(), "The folder is gone");
    // The folder of before, and not a link that was put in its place.
    ensure!(
        list.folder.canonicalize()? == list.folder,
        "The folder moved"
    );
    let aside = at.join("undone");
    let mut back = Back::default();
    for c in &list.changes {
        let there = list.folder.join(&c.path);
        // Below a link everything is somewhere else.
        let up = there
            .ancestors()
            .skip(1)
            .find(|p| p.symlink_metadata().is_ok());
        let inside = up.is_some_and(|up| up.canonicalize().is_ok_and(|p| p == up));
        if !inside || mark(&there) != c.now {
            back.left += 1;
            continue;
        }
        let put = || -> Result<()> {
            if c.now.is_some() {
                let to = aside.join(&c.path);
                copy(&there, &to)?;
                fs::remove_file(&there)?;
            }
            if c.was {
                copy(&at.join("was").join(&c.path), &there)?;
            }
            Ok(())
        };
        match put() {
            Ok(()) => back.done += 1,
            Err(_) => back.left += 1,
        }
    }
    for lost in &list.lost {
        let _ = fs::create_dir_all(list.folder.join(lost));
    }
    // Folders that were made and are empty now, the innermost first.
    let single = (list.changes.iter().filter(|c| !c.was))
        .flat_map(|c| c.path.ancestors().skip(1))
        .filter(|p| !p.as_os_str().is_empty() && !at.join("was").join(p).is_dir());
    let mut made: Vec<&Path> = list.made.iter().map(PathBuf::as_path).collect();
    made.extend(single);
    made.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for empty in made {
        let _ = fs::remove_dir(list.folder.join(empty));
    }
    fs::create_dir_all(&aside)?;
    Ok(back)
}
/// Lets go of the copies of older tasks. Their names begin with the time.
pub(super) fn tidy(all: &Path, most: usize) {
    let mut there: Vec<PathBuf> = (fs::read_dir(all).into_iter().flatten().flatten())
        .map(|e| e.path())
        .collect();
    there.sort();
    let over = there.len().saturating_sub(most);
    for old in &there[..over] {
        let _ = fs::remove_dir_all(old);
    }
}
pub(super) fn tidy_old(all: &Path) {
    tidy(all, KEPT);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(dir: &Path, name: &str, text: &str) {
        let at = dir.join(name);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(at, text).unwrap();
    }
    fn read(dir: &Path, name: &str) -> Option<String> {
        fs::read_to_string(dir.join(name)).ok()
    }
    fn there() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().canonicalize().unwrap();
        let (work, keep) = (real.join("work"), real.join("keep"));
        fs::create_dir(&work).unwrap();
        for (name, text) in [("a", "1"), ("b", "2"), ("in/c", "3"), ("same", "4")] {
            put(&work, name, text);
        }
        (dir, work, keep)
    }
    /// The same changes, and later ones by the person, whichever way they were kept.
    fn round(mut copy: Copy, work: &Path, keep: &Path, ended: bool) {
        for name in ["a", "b", "in/c", "new/deep/d", "e"] {
            copy.keep(&work.join(name)).unwrap();
        }
        put(work, "a", "changed");
        fs::remove_file(work.join("b")).unwrap();
        fs::remove_file(work.join("in/c")).unwrap();
        put(work, "new/deep/d", "new");
        put(work, "e", "new too");
        match ended {
            true => assert_eq!(copy.finish().unwrap(), Some(5)),
            // Bloop ended before the task did.
            false => assert_eq!(Copy::again(keep).unwrap().finish().unwrap(), Some(5)),
        }
        // The person goes on working.
        put(work, "e", "mine now, do not touch");
        put(work, "later", "mine");
        assert_eq!(back(keep).unwrap(), Back { done: 4, left: 1 });
        for (name, text) in [("a", "1"), ("b", "2"), ("in/c", "3"), ("same", "4")] {
            assert_eq!(read(work, name).as_deref(), Some(text));
        }
        assert_eq!(read(work, "e").as_deref(), Some("mine now, do not touch"));
        assert_eq!(read(work, "later").as_deref(), Some("mine"));
        assert!(!work.join("new").exists());
        // What the task made is not lost either, and it happens once.
        let aside = keep.join("undone");
        assert_eq!(read(&aside, "a").as_deref(), Some("changed"));
        assert_eq!(read(&aside, "new/deep/d").as_deref(), Some("new"));
        assert!(back(keep).is_err());
    }
    #[test]
    fn single_files_come_back() {
        let (_dir, work, keep) = there();
        round(Copy::single(&keep, &work).unwrap(), &work, &keep, true);
        let (_dir, work, keep) = there();
        round(Copy::single(&keep, &work).unwrap(), &work, &keep, false);
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn a_whole_folder_comes_back() {
        let (_dir, work, keep) = there();
        round(Copy::whole(&keep, &work).unwrap(), &work, &keep, true);
        let (_dir, work, keep) = there();
        round(Copy::whole(&keep, &work).unwrap(), &work, &keep, false);
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn folders_alone_come_back_too() {
        let (_dir, work, keep) = there();
        fs::create_dir(work.join("empty")).unwrap();
        let copy = Copy::whole(&keep, &work).unwrap();
        fs::remove_dir(work.join("empty")).unwrap();
        fs::create_dir_all(work.join("x/y")).unwrap();
        assert_eq!(copy.finish().unwrap(), Some(0));
        back(&keep).unwrap();
        assert_eq!(
            (work.join("empty").is_dir(), work.join("x").exists()),
            (true, false)
        );
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn nothing_changed_leaves_no_copy() {
        let (_dir, work, keep) = there();
        let copy = Copy::whole(&keep, &work).unwrap();
        assert_eq!(copy.finish().unwrap(), None);
        assert!(!keep.exists());
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn a_link_put_in_the_way_leads_nowhere() {
        let (dir, work, keep) = there();
        let copy = Copy::whole(&keep, &work).unwrap();
        fs::remove_file(work.join("in/c")).unwrap();
        copy.finish().unwrap();
        fs::remove_dir(work.join("in")).unwrap();
        let away = dir.path().join("away");
        fs::create_dir(&away).unwrap();
        std::os::unix::fs::symlink(&away, work.join("in")).unwrap();
        assert_eq!(back(&keep).unwrap(), Back { done: 0, left: 1 });
        assert!(!away.join("c").exists());
    }
}
