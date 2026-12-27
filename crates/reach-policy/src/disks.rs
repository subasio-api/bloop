//! Where disks appear, and whether two names are the same folder.
use std::{
    io,
    path::{Path, PathBuf},
};

/// What the system calls a folder, whatever name led to it. The Mac shows
/// `/Users` below `/System/Volumes/Data` too, and following links does not
/// make them one.
#[cfg(unix)]
fn id(path: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt as _;
    std::fs::metadata(path).ok().map(|m| (m.dev(), m.ino()))
}
/// Only names are compared here; `SPEC.md` says so.
#[cfg(not(unix))]
fn id(_: &Path) -> Option<(u64, u64)> {
    None
}

/// `path` is `folder` or in it, by name or by what the folders on the way are.
/// What does not exist yet is compared by name, and the folders above it by both.
pub(crate) fn within(path: &Path, folder: &Path) -> bool {
    let folder_id = id(folder);
    path.starts_with(folder) || folder_id.is_some() && path.ancestors().any(|p| id(p) == folder_id)
}

/// The folder is where one of these disks appears, or has one of them in it.
/// The disks themselves are not asked: one that is gone may never answer.
pub(crate) fn holds_one(folder: &Path, disks: &[PathBuf]) -> bool {
    let above = |disk: &PathBuf| disk.parent().is_some_and(|p| within(p, folder));
    disks.iter().any(|d| d.starts_with(folder) || above(d))
}

/// Where every disk appears now.
#[cfg(target_os = "macos")]
pub(crate) fn all(folder: &Path) -> io::Result<Vec<PathBuf>> {
    use std::{
        ffi::{CStr, CString, OsStr},
        os::unix::ffi::OsStrExt as _,
    };
    let place = |disk: &libc::statfs| {
        // SAFETY: the system ends this name with a zero, inside the array.
        let name = unsafe { CStr::from_ptr(disk.f_mntonname.as_ptr()) };
        PathBuf::from(OsStr::from_bytes(name.to_bytes()))
    };
    let name = CString::new(folder.as_os_str().as_bytes())?;
    // SAFETY: plain numbers and letters, for which zero is a value.
    let empty: libc::statfs = unsafe { std::mem::zeroed() };
    let mut own = empty;
    // SAFETY: a name that ends with a zero, and room for one answer.
    if unsafe { libc::statfs(name.as_ptr(), &mut own) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let own = place(&own);
    let mut disks = Vec::new();
    if id(&own).is_some_and(|own| Some(own) == id(folder)) {
        disks.push(folder.to_path_buf());
    }
    disks.push(own);
    let mut room = 64;
    loop {
        let mut list = vec![empty; room];
        let size = libc::c_int::try_from(std::mem::size_of_val(&list[..]));
        let size = size.map_err(io::Error::other)?;
        // SAFETY: `size` is how many bytes `list` has.
        let found = unsafe { libc::getfsstat(list.as_mut_ptr(), size, libc::MNT_NOWAIT) };
        let found = usize::try_from(found).map_err(|_| io::Error::last_os_error())?;
        // A full list may have been cut.
        if found < room {
            disks.extend(list[..found].iter().map(place));
            return Ok(disks);
        }
        room *= 2;
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn all(_: &Path) -> io::Result<Vec<PathBuf>> {
    mountinfo(&std::fs::read("/proc/self/mountinfo")?)
}

/// The fifth word of each line, where a space is written as `\040`.
#[cfg(all(unix, any(test, not(target_os = "macos"))))]
fn mountinfo(text: &[u8]) -> io::Result<Vec<PathBuf>> {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt as _};
    let place = |line: &[u8]| {
        let word = line.split(|b| *b == b' ').nth(4)?;
        let mut name = Vec::new();
        let mut at = 0;
        while at < word.len() {
            let code = word.get(at + 1..at + 4).filter(|_| word[at] == b'\\');
            let code = code.and_then(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 8).ok());
            name.push(code.unwrap_or(word[at]));
            at += if code.is_some() { 4 } else { 1 };
        }
        Some(PathBuf::from(OsString::from_vec(name)))
    };
    let lines = text.split(|b| *b == b'\n').filter(|l| !l.is_empty());
    let disks: Option<Vec<_>> = lines.map(place).collect();
    // There is always at least one disk.
    disks
        .filter(|d| !d.is_empty())
        .ok_or_else(|| io::ErrorKind::InvalidData.into())
}

/// Only the disk this folder is on: a drive, or a disk that appears in a folder.
#[cfg(windows)]
pub(crate) fn all(folder: &Path) -> io::Result<Vec<PathBuf>> {
    use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
    use windows_sys::Win32::Storage::FileSystem::GetVolumePathNameW;
    let name: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut disk = vec![0u16; name.len() + 260];
    // SAFETY: a name that ends with a zero, and room of the length given.
    if unsafe { GetVolumePathNameW(name.as_ptr(), disk.as_mut_ptr(), disk.len() as u32) } == 0 {
        return Err(io::Error::last_os_error());
    }
    disk.truncate(disk.iter().position(|c| *c == 0).unwrap_or(0));
    Ok(vec![std::ffi::OsString::from_wide(&disk).into()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_holds_the_disks_at_it_and_in_it_and_no_others() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path();
        for name in ["work/disk", "work-2", "other"] {
            std::fs::create_dir_all(top.join(name)).unwrap();
        }
        let disks = [PathBuf::from("/"), top.join("work/disk")];
        for name in ["", "work", "work/disk"] {
            assert!(holds_one(&top.join(name), &disks), "{name}");
        }
        for name in ["work-2", "other", "work/disk/project"] {
            assert!(!holds_one(&top.join(name), &disks), "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_is_known_by_any_name() {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path();
        std::fs::create_dir_all(top.join("work/disk")).unwrap();
        std::os::unix::fs::symlink("work", top.join("again")).unwrap();
        // A link stands in for a second name that cannot be followed.
        let again = top.join("again");
        assert!(within(&top.join("work/disk"), &again));
        assert!(within(&top.join("again/not-there/yet"), &top.join("work")));
        assert!(!within(&again, &top.join("work/disk")));
        assert!(holds_one(&again, &[top.join("work/disk")]));
    }

    #[cfg(unix)]
    #[test]
    fn the_list_of_linux_is_read_with_its_odd_names() {
        let text = b"22 1 8:1 / / rw - ext4 /dev/sda1 rw\n\
            30 22 8:2 / /media/My\\040Disk\\134 rw shared:1 - ext4 /dev/sdb1 rw\n";
        let disks = mountinfo(text).unwrap();
        assert_eq!(disks, [Path::new("/"), Path::new("/media/My Disk\\")]);
        assert!(mountinfo(b"").is_err());
        assert!(mountinfo(b"22 1 8:1\n").is_err());
    }

    #[test]
    fn the_disk_of_a_folder_is_listed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = crate::path::real(dir.path()).unwrap();
        let disks = all(&folder).unwrap();
        assert!(
            disks.iter().any(|d| folder.starts_with(d) && *d != folder),
            "{disks:?}"
        );
        assert!(!holds_one(&folder, &disks));
        assert!(holds_one(folder.ancestors().last().unwrap(), &disks));
    }
}
