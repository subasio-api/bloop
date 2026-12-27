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
    /// The folders it may read, for a job in the sandbox. None without one.
    pub sandbox: Option<Vec<PathBuf>>,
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

/// `group`: it leads a process group of its own.
fn command(job: &Job, #[cfg_attr(windows, expect(unused))] group: bool) -> Command {
    let mut command = match &job.sandbox {
        None => Command::new(&job.program.path),
        // `Runner::has_sandbox` is asked first; elsewhere this file is missing
        // and nothing starts.
        Some(folders) => {
            let (text, names) = profile(&job.program.path, folders);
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
        command.env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin");
        command.env("LC_ALL", "C");
    }
    // A signed action works on the person's own things, so it knows their home.
    let keep: &[&str] = match (&job.sandbox, cfg!(windows)) {
        (Some(_), _) => &[],
        (None, false) => &["HOME", "TMPDIR"],
        (None, true) => &["SystemRoot", "SystemDrive", "USERPROFILE", "TEMP", "TMP"],
    };
    for name in keep {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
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
    #[cfg(windows)]
    job: windows_sys::Win32::Foundation::HANDLE,
}

impl Family {
    #[cfg(not(windows))]
    fn start(mut command: Command) -> std::io::Result<Family> {
        let child = command.spawn()?;
        Ok(Family { child })
    }
    /// Something the program starts in the instant before it is in the job
    /// could escape it.
    #[cfg(windows)]
    fn start(mut command: Command) -> std::io::Result<Family> {
        use std::os::windows::io::AsRawHandle as _;
        use windows_sys::Win32::{Foundation::CloseHandle, System::JobObjects::*};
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
    fn end(&mut self) {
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
        let limit = match job.sandbox {
            Some(_) => SANDBOXED_FOR,
            None => SIGNED_FOR,
        };
        run_for(job, stop, limit)
    }
    fn run_live(
        &self,
        job: &Job,
        stop: &dyn Fn() -> bool,
        to: &Arc<dyn Listener>,
    ) -> std::io::Result<Finish> {
        let (command, from) = live(job)?;
        let mut family = Family::start(command)?;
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
            to.tick();
            std::thread::sleep(LOOK_EVERY);
        };
        drop(family);
        for _ in 0..readers {
            let _ = all.recv_timeout(Duration::from_millis(500));
        }
        *open.lock().unwrap_or_else(PoisonError::into_inner) = false;
        Ok(finish)
    }
}

/// The program with a terminal to write to, so that it writes line by line as
/// it goes, and the end of that terminal to read from. It cannot be typed into:
/// what is typed was never signed. The program is ended with the terminal, so
/// nothing is left running if Bloop itself is killed.
#[cfg(unix)]
fn live(job: &Job) -> std::io::Result<(Command, Option<std::fs::File>)> {
    use std::os::{
        fd::{AsRawFd as _, FromRawFd as _, OwnedFd},
        unix::process::CommandExt as _,
    };
    let (mut ours, mut theirs) = (0, 0);
    let mut size = libc::winsize {
        ws_row: 50,
        ws_col: 100,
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
    let mut command = command(job, false);
    command.env("TERM", "dumb");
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
fn live(job: &Job) -> std::io::Result<(Command, Option<std::fs::File>)> {
    Ok((command(job, true), None))
}

pub(crate) fn run_for(
    job: &Job,
    stop: &dyn Fn() -> bool,
    limit: Duration,
) -> std::io::Result<RunOutput> {
    let mut family = Family::start(command(job, true))?;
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
