//! Real places on disk: every link followed before anything is compared.
use crate::{Denied, Id, disks, text};
use std::{
    fs::File,
    io::Read as _,
    path::{Path, PathBuf},
};

/// The real path behind an absolute one. It must exist, and what it leads to
/// must be plain text too.
pub(crate) fn real(path: &Path) -> Result<PathBuf, Denied> {
    text::path(path.to_str().ok_or(Denied::Text)?)?;
    if !path.is_absolute() {
        return Err(Denied::OutsideFolders);
    }
    let real = tidy(std::fs::canonicalize(path).map_err(|_| Denied::OutsideFolders)?)?;
    text::path(real.to_str().ok_or(Denied::Text)?)?;
    Ok(real)
}

#[cfg(not(windows))]
fn tidy(real: PathBuf) -> Result<PathBuf, Denied> {
    Ok(real)
}
/// `\\?\C:\x` as `C:\x`, which programs understand. Names that mean something
/// else in that form are refused, and so are network places.
#[cfg(windows)]
fn tidy(real: PathBuf) -> Result<PathBuf, Denied> {
    let text = real.to_str().ok_or(Denied::Text)?;
    let plain = text.strip_prefix(r"\\?\").unwrap_or(text);
    let mut parts = plain.split('\\');
    let drive = parts.next().unwrap_or_default().as_bytes();
    let odd = |p: &str| p.ends_with(['.', ' ']) || p.contains([':', '/']);
    if drive.len() != 2
        || drive[1] != b':'
        || !drive[0].is_ascii_alphabetic()
        || parts.any(odd)
        || plain.len() > 240
    {
        return Err(Denied::OutsideFolders);
    }
    Ok(PathBuf::from(plain))
}

pub(crate) fn text_of(path: &Path) -> String {
    // Only paths from `real` get here, and those are UTF-8.
    path.to_string_lossy().into_owned()
}

/// The folders of a lease, as they really are.
#[derive(Clone, Debug, Default)]
pub(crate) struct Folders(pub Vec<PathBuf>);

/// Folders with keys and passwords, below the person's home.
pub(crate) const SECRET: [&str; 6] = [
    ".ssh",
    ".gnupg",
    ".aws",
    ".config/gh",
    "Library/Keychains",
    "Library/Application Support/Bloop",
];
/// More of the person's home that a model may not read: what other programs keep
/// to be let in somewhere, and what people write to each other.
pub(crate) const PRIVATE: &[&str] = &[
    ".azure",
    ".config/gcloud",
    ".config/op",
    ".docker",
    ".kube",
    ".netrc",
    ".git-credentials",
    ".npmrc",
    ".pypirc",
    ".cargo/credentials",
    ".cargo/credentials.toml",
    ".password-store",
    ".zsh_history",
    ".zsh_sessions",
    ".bash_history",
    ".python_history",
    ".psql_history",
    ".claude",
    ".claude.json",
    ".codex",
    ".mozilla",
    ".config/google-chrome",
    "Library/Accounts",
    "Library/Application Support/1Password",
    "Library/Application Support/AddressBook",
    "Library/Application Support/Arc",
    "Library/Application Support/BraveSoftware",
    "Library/Application Support/Chromium",
    "Library/Application Support/com.apple.TCC",
    "Library/Application Support/Firefox",
    "Library/Application Support/Google",
    "Library/Application Support/Microsoft Edge",
    "Library/Application Support/Vivaldi",
    "Library/Calendars",
    "Library/Containers",
    "Library/Cookies",
    "Library/Group Containers",
    "Library/HTTPStorages",
    "Library/IdentityServices",
    "Library/Mail",
    "Library/Messages",
    "Library/Safari",
    "Library/WebKit",
];
/// The same on Windows.
#[cfg(windows)]
pub(crate) const WINDOWS: &[&str] = &[
    "NTUSER.DAT",
    "AppData/Local/1Password",
    "AppData/Local/BraveSoftware",
    "AppData/Local/Chromium",
    "AppData/Local/ConnectedDevicesPlatform",
    "AppData/Local/Google",
    "AppData/Local/Microsoft/Credentials",
    "AppData/Local/Microsoft/Edge",
    "AppData/Local/Microsoft/Olk",
    "AppData/Local/Microsoft/Outlook",
    "AppData/Local/Microsoft/TokenBroker",
    "AppData/Local/Microsoft/Vault",
    "AppData/Local/Microsoft/Windows/INetCookies",
    "AppData/Local/Packages",
    "AppData/Local/Vivaldi",
    "AppData/Roaming/1Password",
    "AppData/Roaming/Bitwarden",
    "AppData/Roaming/Claude",
    "AppData/Roaming/GitHub CLI",
    "AppData/Roaming/KeePass",
    "AppData/Roaming/Microsoft/Credentials",
    "AppData/Roaming/Microsoft/Crypto",
    "AppData/Roaming/Microsoft/Protect",
    "AppData/Roaming/Microsoft/SystemCertificates",
    "AppData/Roaming/Microsoft/UserSecrets",
    "AppData/Roaming/Microsoft/Vault",
    "AppData/Roaming/Microsoft/Windows/PowerShell/PSReadLine",
    "AppData/Roaming/Mozilla",
    "AppData/Roaming/NuGet",
    "AppData/Roaming/Opera Software",
    "AppData/Roaming/Signal",
    "AppData/Roaming/Telegram Desktop",
    "AppData/Roaming/Thunderbird",
    "AppData/Roaming/gcloud",
];
#[cfg(not(windows))]
pub(crate) const WINDOWS: &[&str] = &[];

impl Folders {
    /// Refuses a whole disk or a folder with one in it, the home folder or
    /// anything above it, folders with keys, and any folder that touches
    /// `private`, where Bloop keeps its own. Without a home folder to compare
    /// with, everything is refused. Another name for one of these is
    /// refused as well.
    pub fn check(folder: &Path, private: &Path) -> Result<PathBuf, Denied> {
        Self::check_for(folder, private, std::env::home_dir())
    }
    fn check_for(folder: &Path, private: &Path, home: Option<PathBuf>) -> Result<PathBuf, Denied> {
        let folder = real(folder)?;
        let touches = |other: &Path| disks::within(&folder, other) || disks::within(other, &folder);
        // Without a list of the disks, nothing can be granted.
        let disk = || disks::all(&folder).map_or(true, |all| disks::holds_one(&folder, &all));
        if !folder.is_dir() || folder.parent().is_none() || touches(private) || disk() {
            return Err(Denied::BadGrant);
        }
        // Without it nobody knows which folders have keys in them.
        let home = home.and_then(|h| std::fs::canonicalize(h).ok());
        let home = home.ok_or(Denied::BadGrant)?;
        #[cfg(windows)]
        let home = tidy(home)?;
        let secret = |s: &str| {
            let secret = home.join(s);
            touches(&std::fs::canonicalize(&secret).unwrap_or(secret))
        };
        if disks::within(&home, &folder) || SECRET.iter().any(|s| secret(s)) {
            return Err(Denied::BadGrant);
        }
        Ok(folder)
    }
    /// The real path, if it is in one of the folders now. `base` is a real
    /// folder for paths that do not start at the top.
    pub fn find(&self, path: &str, base: Option<&Path>) -> Result<PathBuf, Denied> {
        text::path(path)?;
        let full = match base {
            Some(base) => base.join(path),
            None => PathBuf::from(path),
        };
        let found = real(&full)?;
        let inside = |root: &PathBuf| {
            // A folder that was replaced by a link since is not the one allowed.
            found.starts_with(root) && std::fs::canonicalize(root).is_ok_and(|r| same(&r, root))
        };
        match self.0.iter().any(inside) {
            true => Ok(found),
            false => Err(Denied::OutsideFolders),
        }
    }
    pub fn find_folder(&self, path: &str) -> Result<PathBuf, Denied> {
        let found = self.find(path, None)?;
        match found.is_dir() {
            true => Ok(found),
            false => Err(Denied::OutsideFolders),
        }
    }
}

fn same(canonical: &Path, root: &Path) -> bool {
    tidy(canonical.to_path_buf()).is_ok_and(|c| c == root)
}

/// One program file, with what was in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Program {
    pub path: PathBuf,
    pub hash: Id<32>,
    /// It may start other code, so the sandbox alone is not trusted with it.
    pub starts_code: bool,
}

impl Program {
    pub fn read(path: &Path) -> Result<Program, Denied> {
        let path = real(path).map_err(|e| match e {
            Denied::Text => Denied::Text,
            _ => Denied::ProgramNotAllowed,
        })?;
        // Letters from another alphabet have no business in a program's path.
        if !text_of(&path).is_ascii() {
            return Err(Denied::Text);
        }
        let open = || -> std::io::Result<Option<Program>> {
            // Asked before opening: opening a pipe would wait for good.
            let meta = std::fs::metadata(&path)?;
            if !meta.is_file() || !may_run(&path, &meta) {
                return Ok(None);
            }
            let mut file = File::open(&path)?;
            let mut start = Vec::new();
            (&mut file).take(4).read_to_end(&mut start)?;
            let mut hash = blake3::Hasher::new();
            hash.update(&start);
            hash.update_reader(file)?;
            Ok(Some(Program {
                hash: Id(*hash.finalize().as_bytes()),
                starts_code: !native(&start) || raises(&meta) || known_to_start_code(&path),
                path: path.clone(),
            }))
        };
        open().ok().flatten().ok_or(Denied::ProgramNotAllowed)
    }
    /// The file is still there, still itself and still the same inside.
    pub fn unchanged(&self) -> Result<(), Denied> {
        match Program::read(&self.path) {
            Ok(now) if now == *self => Ok(()),
            _ => Err(Denied::ProgramChanged),
        }
    }
}

#[cfg(unix)]
fn may_run(_: &Path, meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    meta.permissions().mode() & 0o111 != 0
}
/// Not `.bat` or `.cmd`: those give their arguments to a shell.
#[cfg(windows)]
fn may_run(path: &Path, _: &std::fs::Metadata) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
}

/// Runs as somebody else than the person.
fn raises(meta: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        meta.permissions().mode() & 0o6000 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = meta;
        false
    }
}

/// Machine code, and not a script that starts an interpreter.
fn native(start: &[u8]) -> bool {
    matches!(
        start,
        [0xcf | 0xce, 0xfa, 0xed, 0xfe]
            | [0xca, 0xfe, 0xba, 0xbe | 0xbf]
            | [0x7f, b'E', b'L', b'F']
            | [b'M', b'Z', ..]
    )
}

/// Shells, interpreters, build tools and whatever else runs what it is given.
/// The list only spares a person from surprises: a program missing here still
/// cannot start another one, because the sandbox does not let it.
const STARTS_CODE: &[&str] = &[
    "ant",
    "ash",
    "at",
    "awk",
    "bash",
    "batch",
    "bazel",
    "brew",
    "bun",
    "bunx",
    "busybox",
    "bwrap",
    "c++",
    "cargo",
    "cc",
    "chroot",
    "clang",
    "cmake",
    "cmd",
    "code",
    "composer",
    "corepack",
    "cron",
    "crontab",
    "cscript",
    "csh",
    "curl",
    "dash",
    "deno",
    "docker",
    "doas",
    "dotnet",
    "ed",
    "emacs",
    "env",
    "ex",
    "expect",
    "fd",
    "find",
    "fish",
    "flock",
    "forfiles",
    "g++",
    "gawk",
    "gcc",
    "gdb",
    "gem",
    "gh",
    "git",
    "gmake",
    "go",
    "gradle",
    "ionice",
    "irb",
    "java",
    "javac",
    "jshell",
    "julia",
    "just",
    "ksh",
    "launchctl",
    "ld",
    "ldd",
    "less",
    "lldb",
    "login",
    "lua",
    "luajit",
    "make",
    "man",
    "mawk",
    "meson",
    "more",
    "mshta",
    "msbuild",
    "msiexec",
    "mvn",
    "nano",
    "nawk",
    "nc",
    "ncat",
    "netcat",
    "nice",
    "ninja",
    "node",
    "nodejs",
    "nohup",
    "npm",
    "npx",
    "nsenter",
    "open",
    "osascript",
    "parallel",
    "perl",
    "php",
    "pip",
    "pipx",
    "pnpm",
    "podman",
    "poetry",
    "powershell",
    "pry",
    "pwsh",
    "pytest",
    "python",
    "pythonw",
    "rake",
    "rbash",
    "reg",
    "regsvr",
    "rsync",
    "ruby",
    "rundll",
    "runuser",
    "rustc",
    "rustup",
    "sandbox-exec",
    "schtasks",
    "scp",
    "screen",
    "script",
    "sed",
    "setsid",
    "sftp",
    "sh",
    "socat",
    "sqlite",
    "ssh",
    "start",
    "stdbuf",
    "strace",
    "su",
    "sudo",
    "swift",
    "swiftc",
    "systemctl",
    "systemd-run",
    "tar",
    "tcc",
    "tclsh",
    "tcsh",
    "tee",
    "telnet",
    "time",
    "timeout",
    "tmux",
    "tsx",
    "unshare",
    "uv",
    "uvx",
    "vi",
    "view",
    "vim",
    "wget",
    "wish",
    "wmic",
    "wscript",
    "wsl",
    "xargs",
    "xcodebuild",
    "xcrun",
    "yarn",
    "zip",
    "zsh",
];

fn known_to_start_code(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = name.to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    // `python3.12` and `clang-17` are `python` and `clang`.
    let bare = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-');
    STARTS_CODE.contains(&name) || STARTS_CODE.contains(&bare)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without the home folder nobody knows which folders have keys in them.
    #[test]
    fn nothing_can_be_granted_when_the_home_folder_is_not_known() {
        let dir = tempfile::tempdir().unwrap();
        let top = real(dir.path()).unwrap();
        let make = |name: &str| {
            std::fs::create_dir(top.join(name)).unwrap();
            top.join(name)
        };
        let (work, private, home) = (make("work"), make("private"), make("home"));
        let check = |home| Folders::check_for(&work, &private, home);
        assert_eq!(check(Some(home)), Ok(work.clone()));
        assert_eq!(check(None), Err(Denied::BadGrant));
        assert_eq!(check(Some(top.join("gone"))), Err(Denied::BadGrant));
        assert_eq!(check(Some(PathBuf::new())), Err(Denied::BadGrant));
    }

    #[test]
    fn programs_that_start_code_are_known_by_any_version() {
        for name in [
            "git",
            "GIT",
            "cargo",
            "sh",
            "bash",
            "python3.12",
            "clang-17",
            "node22",
            "cmd.exe",
            "PowerShell.exe",
            "regsvr32.exe",
        ] {
            assert!(known_to_start_code(&Path::new("/x").join(name)), "{name}");
        }
        for name in ["ls", "cat", "wc", "shasum", "gitty"] {
            assert!(!known_to_start_code(&Path::new("/x").join(name)), "{name}");
        }
    }
}
