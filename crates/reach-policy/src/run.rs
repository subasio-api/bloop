//! Running one program that was already allowed: never through a shell, with
//! nothing of Bloop's environment, and ended with all it started.
use crate::path::Program;
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, PoisonError, mpsc},
    time::{Duration, Instant},
};

/// The longest a program may run.
const SANDBOXED_FOR: Duration = Duration::from_secs(30);
const SIGNED_FOR: Duration = Duration::from_secs(10 * 60);
/// How much of each of its two outputs is kept.
pub(crate) const MOST_OUTPUT: usize = 256 * 1024;
const LOOK_EVERY: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ended {
    Itself,
    /// It ran too long.
    Late,
    /// The lease ended or the kill switch was used.
    Stopped,
}

/// What a program wrote. It is as untrusted as the program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOutput {
    pub how: Ended,
    /// None if it was ended from outside.
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// More was written than is kept.
    pub cut: bool,
}

/// A decision, ready to be carried out exactly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Job {
    pub program: Program,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub bounds: Bounds,
    /// It has a terminal a person can type into, with colors.
    pub typed: bool,
}

/// What the system's sandbox lets a job do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Bounds {
    /// No sandbox.
    None,
    /// Read these folders, and nothing else.
    Reads(Vec<PathBuf>),
    Works(Works),
}
/// For what a model runs: it reads what is not private, changes one folder, and
/// starts only what is as bound as itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Works {
    /// `None` when it may change nothing.
    pub folder: Option<PathBuf>,
    /// For what programs need for a moment.
    pub scratch: PathBuf,
    /// It may call others on the internet, on the two ports of the web.
    pub net: bool,
    /// Folders and files it cannot read.
    pub private: Vec<PathBuf>,
}

/// The terminal of a live program, to type into and to change its size. Empty
/// before the program is there and once it is gone.
#[derive(Clone, Default)]
pub struct Keys(Arc<Mutex<Typing>>);
#[derive(Default)]
struct Typing {
    line: Option<Line>,
    /// Rows and columns.
    size: Option<(u16, u16)>,
}
#[cfg(unix)]
type Line = std::fs::File;
#[cfg(windows)]
type Line = crate::conpty::Line;
#[cfg(not(any(unix, windows)))]
type Line = std::convert::Infallible;

impl Keys {
    /// With the size its terminal begins with.
    pub fn sized(rows: u16, columns: u16) -> Keys {
        let keys = Keys::default();
        keys.size(rows, columns);
        keys
    }
    fn typing(&self) -> std::sync::MutexGuard<'_, Typing> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    pub(crate) fn begin(&self, line: Line) {
        let mut typing = self.typing();
        typing.line = Some(line);
    }
    pub(crate) fn end(&self) {
        self.typing().line = None;
    }
    pub(crate) fn first_size(&self) -> (u16, u16) {
        self.typing().size.unwrap_or((30, 100))
    }
    /// Types this. `false` if nobody takes it: the program is gone, or has not
    /// read for a second. It may wait that long.
    pub fn send(&self, bytes: &[u8]) -> bool {
        // Not held while it waits, so that a program that reads nothing cannot
        // keep its own end from being told here.
        for piece in bytes.chunks(256) {
            let until = Instant::now() + Duration::from_secs(1);
            loop {
                match self
                    .typing()
                    .line
                    .as_mut()
                    .map(|line| try_send(line, piece))
                {
                    None | Some(Some(false)) => return false,
                    Some(Some(true)) => break,
                    Some(None) if Instant::now() > until => return false,
                    Some(None) => {}
                }
                std::thread::sleep(LOOK_EVERY);
            }
        }
        true
    }
    pub fn size(&self, rows: u16, columns: u16) {
        let (rows, columns) = (rows.clamp(2, 400), columns.clamp(10, 500));
        let mut typing = self.typing();
        typing.size = Some((rows, columns));
        if let Some(line) = &typing.line {
            resize(line, rows, columns);
        }
    }
}
/// Whether it was taken, or `None` when there is no room for it now.
#[cfg(unix)]
fn try_send(line: &mut Line, piece: &[u8]) -> Option<bool> {
    use std::{io::Write as _, os::fd::AsRawFd as _};
    let mut ask = libc::pollfd {
        fd: line.as_raw_fd(),
        events: libc::POLLOUT,
        revents: 0,
    };
    // SAFETY: one open file, and no waiting.
    match unsafe { libc::poll(&mut ask, 1, 0) } {
        0 => None,
        1 if ask.revents & libc::POLLOUT != 0 => Some(line.write_all(piece).is_ok()),
        _ => Some(false),
    }
}
#[cfg(unix)]
fn resize(line: &Line, rows: u16, columns: u16) {
    use std::os::fd::AsRawFd as _;
    let size = libc::winsize {
        ws_row: rows,
        ws_col: columns,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: an open terminal, and a size that is only read.
    unsafe { libc::ioctl(line.as_raw_fd(), libc::TIOCSWINSZ as _, &size) };
}
#[cfg(windows)]
fn try_send(line: &mut Line, piece: &[u8]) -> Option<bool> {
    Some(line.send(piece))
}
#[cfg(windows)]
fn resize(line: &Line, rows: u16, columns: u16) {
    line.size(rows, columns);
}
#[cfg(not(any(unix, windows)))]
fn try_send(line: &mut Line, _: &[u8]) -> Option<bool> {
    match *line {}
}
#[cfg(not(any(unix, windows)))]
fn resize(line: &Line, _: u16, _: u16) {
    match *line {}
}

/// What carries out jobs: the system, or in tests a list.
pub(crate) trait Runner: Send + Sync {
    /// Whether this system has a sandbox that is tested. Without one, nothing
    /// runs unsigned.
    fn has_sandbox(&self) -> bool;
    fn run(&self, job: &Job, stop: &dyn Fn() -> bool) -> std::io::Result<RunOutput>;
    /// The same without a limit of its own, telling `to` what the program
    /// writes while it runs.
    fn run_live(
        &self,
        job: &Job,
        stop: &dyn Fn() -> bool,
        keys: &Keys,
        to: &Arc<dyn Listener>,
    ) -> std::io::Result<Finish>;
}

/// How a program ended, and its code unless it was ended from outside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Finish {
    pub how: Ended,
    pub code: Option<i32>,
}

/// Who hears what a live program does. Everything it writes is as untrusted as
/// the program.
pub trait Listener: Send + Sync {
    /// Both of its outputs, in the order they were written.
    fn heard(&self, bytes: &[u8]);
    /// Many times a second while it runs.
    fn tick(&self) {}
    /// Once, after the last [`Listener::heard`].
    fn ended(&self, how: Result<Finish, crate::Denied>);
}

pub(crate) struct System;

const SANDBOX: &str = "/usr/bin/sandbox-exec";

/// Everything is refused but reading: the system's libraries, the program and
/// the folders. No second program, no copy of itself, no network, no other
/// process, no service of the system.
fn profile(program: &Path, folders: &[PathBuf]) -> (String, Vec<(String, PathBuf)>) {
    let mut names = vec![("PROGRAM".to_string(), program.to_path_buf())];
    let mut text = String::from(
        "(version 1)
(deny default)
(allow process-exec* (literal (param \"PROGRAM\")))
(allow sysctl-read)
(allow file-read* (literal \"/\") (literal (param \"PROGRAM\"))
  (subpath \"/usr/lib\") (subpath \"/usr/share\") (subpath \"/System/Library\")
  (subpath \"/System/Volumes/Preboot/Cryptexes\")
  (literal \"/dev/null\") (literal \"/dev/urandom\"))
(allow file-write-data (literal \"/dev/null\"))
",
    );
    for (i, folder) in folders.iter().enumerate() {
        text += &format!("(allow file-read* (subpath (param \"F{i}\")))\n");
        names.push((format!("F{i}"), folder.clone()));
        // That the folders above exist, not what is in them.
        for (j, above) in folder.ancestors().skip(1).enumerate() {
            text += &format!("(allow file-read-metadata (literal (param \"F{i}A{j}\")))\n");
            names.push((format!("F{i}A{j}"), above.to_path_buf()));
        }
    }
    (text, names)
}

/// The same for a model's work: `(deny default)`, then what programs need to live.
/// It reaches no other program of the person: not the one that opens apps, not the
/// clipboard, no Apple events, and no signal but to what it started itself.
fn working(works: &Works, tty: Option<&str>) -> (String, Vec<(String, PathBuf)>) {
    let mut names = vec![("SCRATCH".to_string(), works.scratch.clone())];
    let mut text = String::from(
        "(version 1)
(deny default)
(allow process-exec* process-fork)
(allow process-info* (target same-sandbox))
(allow signal (target same-sandbox))
(allow sysctl-read)
(allow ipc-posix-sem ipc-posix-shm-read*)
(allow mach-lookup
  (global-name \"com.apple.system.opendirectoryd.libinfo\")
  (global-name \"com.apple.system.logger\")
  (global-name \"com.apple.system.notification_center\"))
(allow file-read*)
(allow file-ioctl (literal \"/dev/null\") (literal \"/dev/tty\"))
(allow file-write* (subpath (param \"SCRATCH\")))
(allow file-write-data (literal \"/dev/null\") (literal \"/dev/zero\") (literal \"/dev/tty\"))
(allow file-read* file-write-data (literal \"/dev/ptmx\"))
",
    );
    if let Some(tty) = tty {
        // Its own terminal and none of the person's.
        text += "(allow file-write-data file-ioctl (literal (param \"TTY\")))\n";
        names.push(("TTY".into(), tty.into()));
    }
    if let Some(folder) = &works.folder {
        text += "(allow file-write* (subpath (param \"FOLDER\")))\n";
        // Git starts what is in these, later and without a sandbox.
        text += "(deny file-write* (regex #\"/\\.git/(hooks|config|info)(/|$)\"))\n";
        // The folder itself stays where it is.
        text += "(deny file-write-unlink (literal (param \"FOLDER\")))\n";
        names.push(("FOLDER".into(), folder.clone()));
    }
    for (i, private) in works.private.iter().enumerate() {
        text += &format!("(deny file-read* file-write* (subpath (param \"P{i}\")))\n");
        names.push((format!("P{i}"), private.clone()));
    }
    // Not moved either: under another name it could be read.
    text += "(deny file-read* file-write* (regex #\"/\\.env(\\.[^/]*)?$\") (regex #\"/id_(rsa|dsa|ecdsa|ed25519)$\") (regex #\"\\.(pem|p12|pfx|key|keychain|keychain-db|kdbx)$\"))
(allow file-read* (regex #\"/\\.env\\.(example|sample|template)$\") (subpath \"/private/etc/ssl\") (subpath \"/opt/homebrew/etc\") (subpath \"/usr/local/etc\"))
";
    if works.net {
        text += "(allow network-outbound (remote tcp \"*:443\") (remote tcp \"*:80\") (literal \"/private/var/run/mDNSResponder\"))
(allow system-socket)
(allow mach-lookup (global-name \"com.apple.trustd\") (global-name \"com.apple.trustd.agent\")
  (global-name \"com.apple.SystemConfiguration.configd\") (global-name \"com.apple.dnssd.service\")
  (global-name \"com.apple.networkd\"))
";
    }
    (text, names)
}

/// `group`: it leads a process group of its own.
fn command(
    job: &Job,
    #[cfg_attr(windows, expect(unused))] group: bool,
    tty: Option<&str>,
) -> Command {
    // `Runner::has_sandbox` is asked first; elsewhere this file is missing and
    // nothing starts.
    let bounds = match &job.bounds {
        Bounds::None => None,
        Bounds::Reads(folders) => Some(profile(&job.program.path, folders)),
        Bounds::Works(works) => Some(working(works, tty)),
    };
    let mut command = match bounds {
        None => Command::new(&job.program.path),
        Some((text, names)) => {
            let mut command = Command::new(SANDBOX);
            for (name, path) in names {
                let mut define = std::ffi::OsString::from(name + "=");
                define.push(path);
                command.arg("-D").arg(define);
            }
            command.arg("-p").arg(text).arg(&job.program.path);
            command
        }
    };
    command.args(&job.args).current_dir(&job.cwd).env_clear();
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        if group {
            command.process_group(0);
        }
        const PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";
        match &job.bounds {
            Bounds::Works(_) => {
                command.env("PATH", format!("/opt/homebrew/bin:/usr/local/bin:{PATH}"));
            }
            _ => {
                command.env("PATH", PATH);
            }
        }
        match job.typed {
            true => command.env("LANG", "en_US.UTF-8"),
            false => command.env("LC_ALL", "C"),
        };
    }
    // A signed action works on the person's own things, so it knows their home.
    // Its own line starts as if in a terminal window.
    let keep: &[&str] = match (&job.bounds, cfg!(windows)) {
        (Bounds::Reads(_), _) => &[],
        (Bounds::Works(_), _) => &["HOME", "USER", "LOGNAME"],
        (Bounds::None, false) if job.typed => &[
            "HOME",
            "TMPDIR",
            "USER",
            "LOGNAME",
            "SHELL",
            "SSH_AUTH_SOCK",
        ],
        (Bounds::None, false) => &["HOME", "TMPDIR"],
        (Bounds::None, true) => &["SystemRoot", "SystemDrive", "USERPROFILE", "TEMP", "TMP"],
    };
    for name in keep {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    if let Bounds::Works(works) = &job.bounds {
        command.env("TMPDIR", &works.scratch);
    }
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        command.env("PATH", Path::new(&root).join("System32"));
    }
    command
}

/// A program and everything it started, ended together when this is dropped.
struct Family {
    child: Child,
    #[cfg(target_os = "macos")]
    seen: seen::Seen,
    #[cfg(windows)]
    job: windows_sys::Win32::Foundation::HANDLE,
}

impl Family {
    #[cfg(not(windows))]
    fn start(mut command: Command) -> std::io::Result<Family> {
        let child = command.spawn()?;
        Ok(Family {
            #[cfg(target_os = "macos")]
            seen: seen::Seen::of(child.id()),
            child,
        })
    }
    /// Something the program starts in the instant before it is in the job
    /// could escape it.
    #[cfg(windows)]
    fn start(mut command: Command) -> std::io::Result<Family> {
        use std::os::windows::{io::AsRawHandle as _, process::CommandExt as _};
        use windows_sys::Win32::{
            Foundation::CloseHandle,
            System::{JobObjects::*, Threading::CREATE_NO_WINDOW},
        };
        // SAFETY: plain calls with a handle that is checked, a structure of the
        // size given, and a child that is alive.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = size_of_val(&limits) as u32;
            let limits = (&raw const limits).cast();
            if SetInformationJobObject(job, JobObjectExtendedLimitInformation, limits, size) == 0 {
                let error = std::io::Error::last_os_error();
                CloseHandle(job);
                return Err(error);
            }
            // Bloop has no console, so each program would open a black window of its own.
            command.creation_flags(CREATE_NO_WINDOW);
            let child = match command.spawn() {
                Ok(child) => child,
                Err(error) => {
                    CloseHandle(job);
                    return Err(error);
                }
            };
            let family = Family { child, job };
            if AssignProcessToJobObject(job, family.child.as_raw_handle()) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(family)
        }
    }
    /// Many times a second while it runs.
    fn look(&mut self) {
        #[cfg(target_os = "macos")]
        self.seen.look();
    }
    fn end(&mut self) {
        // Before its first program is gone, which leaves the others without a
        // parent to know them by.
        #[cfg(target_os = "macos")]
        self.seen.end();
        #[cfg(unix)]
        // SAFETY: the group was made for this child and has its number.
        unsafe {
            libc::killpg(self.child.id() as libc::pid_t, libc::SIGKILL);
        }
        #[cfg(windows)]
        // SAFETY: the handle is open until this is dropped.
        unsafe {
            windows_sys::Win32::System::JobObjects::TerminateJobObject(self.job, 1);
        }
        let _ = self.child.kill();
    }
}
impl Drop for Family {
    fn drop(&mut self) {
        self.end();
        let _ = self.child.wait();
        #[cfg(windows)]
        // SAFETY: opened in `start` and closed only here.
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.job);
        }
    }
}

/// What a program started, and what that started, also when it left the group it
/// began in. Looked at now and then, so one that leaves at once can be missed.
#[cfg(target_os = "macos")]
mod seen {
    use std::time::{Duration, Instant};
    unsafe extern "C" {
        fn proc_listchildpids(parent: i32, to: *mut i32, size: i32) -> i32;
    }
    /// A number is given again, so when it began counts too.
    type Who = (i32, u64);
    pub struct Seen {
        first: i32,
        all: Vec<Who>,
        again: Instant,
    }
    fn began(pid: i32) -> Option<u64> {
        // SAFETY: a plain structure of the size given.
        unsafe {
            let mut info: libc::proc_bsdinfo = std::mem::zeroed();
            let size = size_of_val(&info) as i32;
            let kind = libc::PROC_PIDTBSDINFO;
            let got = libc::proc_pidinfo(pid, kind, 0, (&raw mut info).cast(), size);
            (got == size).then(|| info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec)
        }
    }
    impl Seen {
        pub fn of(pid: u32) -> Seen {
            let pid = pid as i32;
            Seen {
                first: pid,
                all: began(pid).map(|b| (pid, b)).into_iter().collect(),
                again: Instant::now(),
            }
        }
        pub fn look(&mut self) {
            if Instant::now() < self.again {
                return;
            }
            self.again = Instant::now() + Duration::from_millis(50);
            self.all.retain(|(pid, b)| began(*pid) == Some(*b));
            let mut next = 0;
            while let Some((pid, _)) = self.all.get(next).copied() {
                next += 1;
                let mut found = [0i32; 256];
                // SAFETY: room for as many as is said.
                let n = unsafe {
                    proc_listchildpids(pid, found.as_mut_ptr(), size_of_val(&found) as i32)
                };
                for child in found.iter().take(n.clamp(0, 256) as usize) {
                    if let Some(b) = began(*child)
                        && *child > 1
                        && !self.all.contains(&(*child, b))
                        && self.all.len() < 4096
                    {
                        self.all.push((*child, b));
                    }
                }
            }
        }
        pub fn end(&mut self) {
            self.again = Instant::now();
            self.look();
            // The first one is ended with its group, by whoever waits for it.
            for (pid, b) in &self.all {
                if *pid != self.first && began(*pid) == Some(*b) {
                    // SAFETY: a number that is still the program seen before.
                    unsafe { libc::kill(*pid, libc::SIGKILL) };
                }
            }
        }
    }
}

#[derive(Default)]
struct Kept {
    bytes: Vec<u8>,
    cut: bool,
}

/// Reads to the end, so the program never waits for us, and keeps the start.
fn keep(mut from: impl Read + Send + 'static, done: mpsc::Sender<()>) -> Arc<Mutex<Kept>> {
    let kept = Arc::new(Mutex::new(Kept::default()));
    let to = kept.clone();
    std::thread::spawn(move || {
        let mut buffer = [0; 8192];
        while let Ok(read @ 1..) = from.read(&mut buffer) {
            let mut to = to.lock().unwrap_or_else(PoisonError::into_inner);
            let room = read.min(MOST_OUTPUT - to.bytes.len());
            to.bytes.extend(&buffer[..room]);
            to.cut |= room < read;
        }
        let _ = done.send(());
    });
    kept
}

impl Runner for System {
    fn has_sandbox(&self) -> bool {
        cfg!(target_os = "macos") && Path::new(SANDBOX).is_file()
    }
    fn run(&self, job: &Job, stop: &dyn Fn() -> bool) -> std::io::Result<RunOutput> {
        let limit = match job.bounds {
            Bounds::None => SIGNED_FOR,
            _ => SANDBOXED_FOR,
        };
        run_for(job, stop, limit)
    }
    fn run_live(
        &self,
        job: &Job,
        stop: &dyn Fn() -> bool,
        keys: &Keys,
        to: &Arc<dyn Listener>,
    ) -> std::io::Result<Finish> {
        #[cfg(windows)]
        if job.typed {
            return crate::conpty::run(job, stop, keys, to);
        }
        let (command, from) = live(job, keys.first_size())?;
        let mut family = Family::start(command)?;
        #[cfg(unix)]
        if let Some(terminal) = from.as_ref().filter(|_| job.typed) {
            keys.begin(terminal.try_clone()?);
            // It may have been given another size meanwhile.
            let (rows, columns) = keys.first_size();
            keys.size(rows, columns);
        }
        let from: Vec<Box<dyn Read + Send>> = match from {
            Some(terminal) => vec![Box::new(terminal)],
            None => [
                (family.child.stdout.take()).map(|o| Box::new(o) as Box<dyn Read + Send>),
                (family.child.stderr.take()).map(|e| Box::new(e) as Box<dyn Read + Send>),
            ]
            .into_iter()
            .flatten()
            .collect(),
        };
        let readers = from.len();
        let (done, all) = mpsc::channel();
        // Once this is false, a reader that outlives the program says nothing.
        let open = Arc::new(Mutex::new(true));
        for mut from in from {
            let (done, to, open) = (done.clone(), to.clone(), open.clone());
            std::thread::spawn(move || {
                let mut buffer = [0; 8192];
                while let Ok(read @ 1..) = from.read(&mut buffer) {
                    let open = open.lock().unwrap_or_else(PoisonError::into_inner);
                    if !*open {
                        break;
                    }
                    to.heard(&buffer[..read]);
                }
                let _ = done.send(());
            });
        }
        let finish = loop {
            if stop() {
                let how = Ended::Stopped;
                break Finish { how, code: None };
            }
            if let Some(status) = family.child.try_wait()? {
                break Finish {
                    how: Ended::Itself,
                    code: status.code(),
                };
            }
            family.look();
            to.tick();
            std::thread::sleep(LOOK_EVERY);
        };
        keys.end();
        drop(family);
        for _ in 0..readers {
            let _ = all.recv_timeout(Duration::from_millis(500));
        }
        *open.lock().unwrap_or_else(PoisonError::into_inner) = false;
        Ok(finish)
    }
}

/// The program with a terminal to write to, so that it writes line by line as
/// it goes, and the end of that terminal to read from. Unless the job says so it
/// cannot be typed into: what is typed was never signed. The program is ended with the terminal, so
/// nothing is left running if Bloop itself is killed.
#[cfg(unix)]
fn live(job: &Job, size: (u16, u16)) -> std::io::Result<(Command, Option<std::fs::File>)> {
    use std::os::{
        fd::{AsRawFd as _, FromRawFd as _, OwnedFd},
        unix::process::CommandExt as _,
    };
    let (mut ours, mut theirs) = (0, 0);
    let (rows, columns) = match job.typed {
        true => size,
        false => (50, 100),
    };
    let mut size = libc::winsize {
        ws_row: rows,
        ws_col: columns,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let none = std::ptr::null_mut();
    // SAFETY: room for two numbers, no name, no settings, and a size. What it
    // opened belongs to nobody else.
    let (ours, theirs) = unsafe {
        #[allow(clippy::unnecessary_mut_passed)]
        if libc::openpty(&mut ours, &mut theirs, none, none.cast(), &mut size) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        (OwnedFd::from_raw_fd(ours), OwnedFd::from_raw_fd(theirs))
    };
    for end in [&ours, &theirs] {
        // SAFETY: an open file. No other program gets it.
        if unsafe { libc::fcntl(end.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    let tty = {
        let mut name = [0u8; 128];
        // SAFETY: an open terminal, and room for as many letters as is said.
        let got =
            unsafe { libc::ttyname_r(theirs.as_raw_fd(), name.as_mut_ptr().cast(), name.len()) };
        let name = std::ffi::CStr::from_bytes_until_nul(&name).ok();
        name.filter(|_| got == 0)
            .and_then(|n| Some(n.to_str().ok()?.to_owned()))
    };
    let mut command = command(job, false, tty.as_deref());
    match job.typed {
        true => {
            command
                .env("TERM", "xterm-256color")
                .stdin(theirs.try_clone()?);
            // One line shows all it has, and does not wait for somebody to turn pages.
            // A terminal of the person does as they are used to.
            if job.args.len() > 1 {
                command.env("PAGER", "cat").env("GIT_PAGER", "cat");
            }
        }
        false => {
            command.env("TERM", "dumb");
        }
    }
    command.stdout(theirs.try_clone()?).stderr(theirs);
    // SAFETY: two calls to the system, which are allowed between fork and exec.
    unsafe {
        command.pre_exec(|| {
            // A session of its own, which is also a process group of its own.
            if libc::setsid() == -1 || libc::ioctl(1, libc::TIOCSCTTY as _, 0) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    Ok((command, Some(ours.into())))
}
/// Without a terminal: a program here may keep its words until it ends.
#[cfg(not(unix))]
fn live(job: &Job, _: (u16, u16)) -> std::io::Result<(Command, Option<std::fs::File>)> {
    Ok((command(job, true, None), None))
}

pub(crate) fn run_for(
    job: &Job,
    stop: &dyn Fn() -> bool,
    limit: Duration,
) -> std::io::Result<RunOutput> {
    let mut family = Family::start(command(job, true, None))?;
    let (done, both) = mpsc::channel();
    let (out, err) = (family.child.stdout.take(), family.child.stderr.take());
    let out = out.map(|o| keep(o, done.clone()));
    let err = err.map(|e| keep(e, done));
    let start = Instant::now();
    let (how, code) = loop {
        // Asked before the program is: an end from outside always counts.
        if stop() {
            break (Ended::Stopped, None);
        }
        if let Some(status) = family.child.try_wait()? {
            break (Ended::Itself, status.code());
        }
        if start.elapsed() >= limit {
            break (Ended::Late, None);
        }
        family.look();
        std::thread::sleep(LOOK_EVERY);
    };
    // What it left running ends too, which also closes its outputs. Something
    // that got out of the group may still hold them: then do not wait for it.
    drop(family);
    for _ in 0..2 {
        let _ = both.recv_timeout(Duration::from_millis(500));
    }
    let take = |kept: Option<Arc<Mutex<Kept>>>| {
        let kept = kept.unwrap_or_default();
        let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        (std::mem::take(&mut kept.bytes), kept.cut)
    };
    let ((stdout, cut_out), (stderr, cut_err)) = (take(out), take(err));
    Ok(RunOutput {
        how,
        code,
        stdout,
        stderr,
        cut: cut_out || cut_err,
    })
}
