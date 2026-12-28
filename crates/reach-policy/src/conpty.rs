//! A terminal for one live program on Windows, which it finds as if a window were
//! there (a "pseudoconsole"). The standard library cannot start a program in one, so
//! this does, together with the job object that ends all it started.
use crate::run::{Bounds, Ended, Finish, Job, Keys, Listener};
use std::{
    ffi::OsStr,
    fs::File,
    io::{Error, Read as _, Result, Write as _},
    os::windows::{ffi::OsStrExt as _, io::FromRawHandle as _},
    ptr::{null, null_mut},
    sync::Arc,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
    System::{Console::*, JobObjects::*, Pipes::CreatePipe, Threading::*},
};

struct Console(HPCON);
impl Drop for Console {
    fn drop(&mut self) {
        // SAFETY: made in `run` and closed only here. Its output is read until it
        // ends, which this waits for.
        unsafe { ClosePseudoConsole(self.0) }
    }
}
// SAFETY: the system lets any thread use it.
unsafe impl Send for Console {}
unsafe impl Sync for Console {}

/// What is typed, and the size.
pub(crate) struct Line {
    to: File,
    console: Arc<Console>,
}
impl Line {
    pub fn send(&mut self, piece: &[u8]) -> bool {
        self.to.write_all(piece).is_ok()
    }
    pub fn size(&self, rows: u16, columns: u16) {
        // SAFETY: open as long as this is.
        unsafe { ResizePseudoConsole(self.console.0, place(rows, columns)) };
    }
}
fn place(rows: u16, columns: u16) -> COORD {
    COORD {
        X: columns as i16,
        Y: rows as i16,
    }
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: owned, and closed only here.
        unsafe { CloseHandle(self.0) };
    }
}
fn good(done: i32) -> Result<()> {
    match done {
        0 => Err(Error::last_os_error()),
        _ => Ok(()),
    }
}
fn pipe() -> Result<(HANDLE, HANDLE)> {
    let (mut read, mut write) = (null_mut(), null_mut());
    // SAFETY: room for two handles.
    good(unsafe { CreatePipe(&mut read, &mut write, null(), 0) })?;
    Ok((read, write))
}
fn wide(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain([0]).collect()
}
/// One line that a program cuts into the same words again, by the rules nearly all
/// programs on Windows share.
fn words(program: &OsStr, args: &[String]) -> Vec<u16> {
    let mut line = format!("\"{}\"", program.to_string_lossy());
    for arg in args {
        line.push_str(" \"");
        let mut slashes = 0;
        for c in arg.chars() {
            match c {
                '\\' => slashes += 1,
                '"' => {
                    line.extend(std::iter::repeat_n('\\', slashes + 1));
                    slashes = 0;
                }
                _ => slashes = 0,
            }
            line.push(c);
        }
        line.extend(std::iter::repeat_n('\\', slashes));
        line.push('"');
    }
    wide(OsStr::new(&line))
}

pub(crate) fn run(
    job: &Job,
    stop: &dyn Fn() -> bool,
    keys: &Keys,
    to: &Arc<dyn Listener>,
) -> Result<Finish> {
    // There is no sandbox here, so nothing that needs one starts.
    if job.bounds != Bounds::None {
        return Err(Error::other("no sandbox"));
    }
    let (rows, columns) = keys.first_size();
    let (their_in, our_in) = pipe()?;
    let (our_in, their_in) = (Handle(our_in), Handle(their_in));
    let (our_out, their_out) = pipe()?;
    let (our_out, their_out) = (Handle(our_out), Handle(their_out));
    let mut console = 0 as HPCON;
    // SAFETY: two open pipes and room for one handle. It keeps copies of the pipes.
    let made = unsafe {
        CreatePseudoConsole(
            place(rows, columns),
            their_in.0,
            their_out.0,
            0,
            &mut console,
        )
    };
    if made != 0 {
        return Err(Error::from_raw_os_error(made));
    }
    let console = Arc::new(Console(console));
    drop((their_in, their_out));
    // SAFETY: both are ours alone from here on.
    let (our_in, mut our_out) = unsafe {
        let files = (
            File::from_raw_handle(our_in.0),
            File::from_raw_handle(our_out.0),
        );
        std::mem::forget((our_in, our_out));
        files
    };
    let hears = to.clone();
    // It ends when the console is closed, which `Console` does.
    let reader = std::thread::Builder::new().spawn(move || {
        let mut buffer = [0; 8192];
        while let Ok(read @ 1..) = our_out.read(&mut buffer) {
            hears.heard(&buffer[..read]);
        }
    })?;
    let ran = in_console(job, stop, to, &console, || {
        keys.begin(Line {
            to: our_in,
            console: console.clone(),
        })
    });
    keys.end();
    drop(console);
    let _ = reader.join();
    ran
}

fn in_console(
    job: &Job,
    stop: &dyn Fn() -> bool,
    to: &Arc<dyn Listener>,
    console: &Console,
    ready: impl FnOnce(),
) -> Result<Finish> {
    let program = wide(job.program.path.as_os_str());
    let mut line = words(job.program.path.as_os_str(), &job.args);
    let folder = wide(job.cwd.as_os_str());
    // SAFETY: every structure has the size it says and outlives the calls that read
    // it. The program does not run before it is in its job, so nothing it starts
    // can be outside.
    unsafe {
        let group = CreateJobObjectW(null(), null());
        if group.is_null() {
            return Err(Error::last_os_error());
        }
        let group = Handle(group);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        good(SetInformationJobObject(
            group.0,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        ))?;

        let mut size = 0;
        InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size);
        // In whole numbers, so that it begins where one may.
        let mut room = vec![0usize; size.div_ceil(size_of::<usize>())];
        let list = room.as_mut_ptr().cast();
        good(InitializeProcThreadAttributeList(list, 1, 0, &mut size))?;
        let set = UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
            console.0 as *const _,
            size_of::<HPCON>(),
            null_mut(),
            null(),
        );
        let mut start: STARTUPINFOEXW = std::mem::zeroed();
        start.StartupInfo.cb = size_of_val(&start) as u32;
        // With none given here, it does not take Bloop's own instead.
        start.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        start.lpAttributeList = list;
        let mut made: PROCESS_INFORMATION = std::mem::zeroed();
        let started = good(set).and_then(|()| {
            good(CreateProcessW(
                program.as_ptr(),
                line.as_mut_ptr(),
                null(),
                null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_SUSPENDED,
                null(),
                folder.as_ptr(),
                (&raw const start).cast(),
                &mut made,
            ))
        });
        DeleteProcThreadAttributeList(list);
        started?;
        let (process, thread) = (Handle(made.hProcess), Handle(made.hThread));
        if let Err(e) = good(AssignProcessToJobObject(group.0, process.0)) {
            TerminateProcess(process.0, 1);
            return Err(e);
        }
        ready();
        ResumeThread(thread.0);
        let finish = loop {
            if stop() {
                break Finish {
                    how: Ended::Stopped,
                    code: None,
                };
            }
            if WaitForSingleObject(process.0, 10) == WAIT_OBJECT_0 {
                let mut code = 0;
                good(GetExitCodeProcess(process.0, &mut code))?;
                break Finish {
                    how: Ended::Itself,
                    code: Some(code as i32),
                };
            }
            to.tick();
        };
        TerminateJobObject(group.0, 1);
        Ok(finish)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_quoted_so_that_they_come_back_the_same() {
        let line = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            let mut line = words(OsStr::new("p"), &args);
            line.pop();
            String::from_utf16(&line).unwrap()
        };
        assert_eq!(line(&["a b", ""]), r#""p" "a b" """#);
        assert_eq!(line(&[r#"say "x""#]), r#""p" "say \"x\"""#);
        assert_eq!(line(&[r"c:\a\", r#"\""#]), r#""p" "c:\a\\" "\\\"""#);
    }
}
