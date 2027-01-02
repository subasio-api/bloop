//! What a model can use. Each of these asks the rules first and shows what it does
//! as a block of its own.
use super::*;
use policy::{Bound, Keys};
use std::sync::OnceLock;

/// The most a tool tells the model at once, in letters.
const TOLD: usize = 6000;
const READ: u64 = 2 * 1024 * 1024;
const WRITE: usize = 512 * 1024;
/// A program that writes nothing for so long may wait for an answer that never comes.
const QUIET: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 150 });
/// The same if the last it wrote looks like a question: nobody can type into what runs
/// for a model.
const ASKED: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });
const RUNS: Duration = Duration::from_secs(20 * 60);
/// How long a task waits for a yes.
const WAITS: Duration = Duration::from_secs(30 * 60);
/// Copying fails for this many bytes in files one by one.
const SHOWN: usize = 4000;

#[derive(Clone)]
pub(super) struct Hands {
    reach: Weak<Reach>,
    pub work: Arc<Work>,
    pub job: Arc<Job>,
    pub task: policy::Task,
    pub mode: Mode,
    pub net: bool,
    pub folder: PathBuf,
    asked: Arc<str>,
    scratch: Arc<tempfile::TempDir>,
    copy: Arc<Mutex<Option<undo::Copy>>>,
}
type Told = Result<String, String>;

fn said(no: Denied) -> String {
    match no {
        Denied::OutsideFolders | Denied::BadGrant => {
            "Not allowed: it is outside your folder, private, or not there".into()
        }
        Denied::Text => "Not allowed: the text is empty, too long or has odd characters".into(),
        no => format!("Not possible: {no}"),
    }
}
fn clip(text: &str, most: usize) -> String {
    let n = text.chars().count();
    if n <= most {
        return text.into();
    }
    let first: String = text.chars().take(most / 3).collect();
    let last: String = text.chars().skip(n - most * 2 / 3).collect();
    format!("{first}\n[... {} letters left out ...]\n{last}", n - most)
}
/// What a terminal would show in the end, without colors.
fn bare(text: &str) -> String {
    static CODES: OnceLock<regex::Regex> = OnceLock::new();
    let codes = CODES.get_or_init(|| {
        regex::Regex::new(
            "\u{1b}\\[[0-?]*[ -/]*[@-~]|\u{1b}\\][^\u{7}\u{1b}]*(\u{7}|\u{1b}\\\\)|\u{1b}.",
        )
        .expect("a pattern")
    });
    let text = codes.replace_all(text, "").replace("\r\n", "\n");
    let line = |l: &str| {
        l.trim_end_matches('\r')
            .rsplit('\r')
            .next()
            .unwrap_or("")
            .to_owned()
    };
    let lines: Vec<String> = text.split('\n').map(line).collect();
    (lines.join("\n").chars())
        .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
        .collect()
}
fn size(bytes: u64) -> String {
    match bytes {
        n if n < 1000 => format!("{n} B"),
        n if n < 1_000_000 => format!("{:.0} KB", n as f64 / 1e3),
        n if n < 1_000_000_000 => format!("{:.1} MB", n as f64 / 1e6),
        n => format!("{:.1} GB", n as f64 / 1e9),
    }
}
/// What the model should know about a file it just wrote, if that is no use.
fn broken(at: &Path, text: &str) -> String {
    let json = at
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    match json.then(|| serde_json::from_str::<Value>(text)) {
        Some(Err(e)) => format!(". But it is not valid JSON, so put it right: {e}"),
        _ => String::new(),
    }
}
/// Year, month and day of a moment, in seconds since 1970.
fn day(seconds: u64) -> String {
    let z = (seconds / 86400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (
        doy - (153 * mp + 2) / 5 + 1,
        if mp < 10 { mp + 3 } else { mp - 9 },
    );
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y}-{m:02}-{d:02}")
}

impl Hands {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        reach: &Arc<Reach>,
        work: &Arc<Work>,
        job: Arc<Job>,
        task: policy::Task,
        mode: Mode,
        net: bool,
        folder: PathBuf,
        scratch: tempfile::TempDir,
    ) -> Hands {
        let asked = work.line.get(&job.id).map(|b| b.text).unwrap_or_default();
        Hands {
            reach: Arc::downgrade(reach),
            work: work.clone(),
            job,
            task,
            mode,
            net,
            folder,
            asked: asked.to_lowercase().into(),
            scratch: Arc::new(scratch),
            copy: Arc::default(),
        }
    }
    pub fn id(&self) -> &str {
        &self.job.id
    }
    pub fn boxed(&self) -> bool {
        self.task.boxed()
    }
    pub fn today(&self) -> String {
        day(now_ms() / 1000)
    }
    /// A block of this task that runs until it is ended.
    pub fn block(&self, kind: &str, text: &str, more: &str) -> String {
        self.work.line.add(Block {
            kind: kind.into(),
            of: Some(self.job.id.clone()),
            state: RUNNING.into(),
            text: text.into(),
            more: more.into(),
            ..Default::default()
        })
    }
    /// One that is over already.
    fn did(&self, kind: &str, text: &str, more: &str) {
        let id = self.block(kind, text, more);
        self.work.line.end(&id, "ended", None);
    }
    /// What the model is told it can use.
    pub fn offered(&self) -> Value {
        let tool = |name: &str, about: &str, args: &[(&str, &str)], needed: usize| {
            let all: serde_json::Map<String, Value> = (args.iter())
                .map(|(n, d)| ((*n).into(), json!({"type": "string", "description": d})))
                .collect();
            let needed: Vec<&str> = args.iter().take(needed).map(|a| a.0).collect();
            json!({"type": "function", "function": {
                "name": name, "description": about,
                "parameters": {"type": "object", "properties": all, "required": needed},
            }})
        };
        let mut all = vec![
            tool(
                "run",
                "Run one command in the shell, also to rename, move, copy, sort, count or make \
                 folders. It starts in your folder every time.",
                &[("command", "The command")],
                1,
            ),
            tool(
                "list",
                "Show what is in a folder, with sizes and dates",
                &[("path", "The folder")],
                1,
            ),
            tool("read", "Read a text file", &[("path", "The file")], 1),
            tool(
                "computer",
                "How this computer is doing: processor, memory, disk, busy programs, and which \
                 windows are open",
                &[],
                0,
            ),
            tool(
                "read_window",
                "Read the text in an open window of an app",
                &[("app", "The name of the app or window")],
                1,
            ),
        ];
        if self.mode != Mode::Plan {
            all.extend([
                tool(
                    "write",
                    "Write the text of a file in your folder. What was in it is replaced. Not for \
                     renaming, moving or making folders.",
                    &[("path", "The file"), ("content", "All of the new text")],
                    2,
                ),
                tool(
                    "edit",
                    "Replace one piece of a text file in your folder",
                    &[
                        ("path", "The file"),
                        ("find", "The exact piece of text, which is there once"),
                        ("replace", "What to put there"),
                    ],
                    3,
                ),
                tool(
                    "trash",
                    "Move a file or folder from your folder to the trash",
                    &[("path", "The file or folder")],
                    1,
                ),
                tool(
                    "open",
                    "Start an app that is installed, or show a web page to the person",
                    &[("what", "The name of the app, or an address with https://")],
                    1,
                ),
                tool(
                    "outside",
                    "Ask the person for a yes to one exact command that you may not run yourself",
                    &[
                        ("command", "The command"),
                        ("why", "One short sentence for the person"),
                    ],
                    2,
                ),
            ]);
        }
        Value::Array(all)
    }
    pub async fn call(&self, call: &ollama::Call) -> String {
        let args = call.args.clone();
        let arg = move |name: &str| match &args[name] {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        };
        let changes = ["write", "edit", "trash", "open", "outside"];
        let me = self.clone();
        let told = match call.name.as_str() {
            name if self.mode == Mode::Plan && changes.contains(&name) => {
                Err("Not now: you only make a plan. Answer with it.".into())
            }
            "run" | "outside" => {
                let line = arg("command");
                let opened = match opens(&line, cfg!(windows)) {
                    Some(what) if self.mode != Mode::Plan => Some(self.open(&what).await),
                    _ => None,
                };
                match opened {
                    // Windows starts more by name than the apps in its menu.
                    Some(told) if !cfg!(windows) || told.is_ok() => told,
                    _ if call.name == "run" => self.run(&line).await,
                    _ => self.outside(&line, &arg("why")).await,
                }
            }
            "open" => self.open(&arg("what")).await,
            "list" => blocking(move || me.list(&arg_path(&arg("path")))).await,
            "read" => blocking(move || me.read(&arg("path"))).await,
            "write" => blocking(move || me.write(&arg("path"), &arg("content"))).await,
            "edit" => {
                let edit = move || me.edit(&arg("path"), &arg("find"), &arg("replace"));
                blocking(edit).await
            }
            "trash" => blocking(move || me.trash(&arg("path"))).await,
            "computer" => blocking(move || me.computer()).await,
            "read_window" => blocking(move || me.read_window(&arg("app"))).await,
            _ => Err("There is no such tool".into()),
        };
        clip(&told.unwrap_or_else(|no| format!("ERROR: {no}")), TOLD)
    }

    fn at(&self, path: &str) -> PathBuf {
        match path.strip_prefix('~') {
            Some("") => work::home(),
            Some(rest) if rest.starts_with(['/', '\\']) => work::home().join(&rest[1..]),
            _ => self.folder.join(path),
        }
    }
    /// How the person knows it: from the folder, or from home.
    fn short(&self, path: &Path) -> String {
        if let Ok(name) = path.strip_prefix(&self.folder) {
            return match name.as_os_str().is_empty() {
                true => shown(&self.folder),
                false => shown(name),
            };
        }
        match path.strip_prefix(work::home()) {
            Ok(name) => format!("~/{}", shown(name)),
            Err(_) => shown(path),
        }
    }
    fn bound(&self) -> Bound {
        Bound {
            folder: (self.mode != Mode::Plan).then(|| self.folder.clone()),
            scratch: self.scratch.path().into(),
            net: self.net,
        }
    }
    /// Makes sure that what is about to change can be put back.
    fn copied(&self, whole: bool, file: Option<&Path>) -> Result<(), String> {
        const NO: &str = "No copy could be made to undo this later";
        let mut copy = self.copy.lock().map_err(|_| NO)?;
        if copy.is_none() {
            let asked = self.work.line.get(&self.job.id).ok_or(NO)?;
            let at = self.work.mind.copy_of(&asked);
            undo::tidy_old(&self.work.mind.folder.join(COPIES));
            let whole_one = undo::Copy::whole(&at, &self.folder);
            let made = match whole_one {
                Err(_) if !whole => undo::Copy::single(&at, &self.folder),
                made => made,
            };
            *copy = Some(made.map_err(|_| NO)?);
            self.work.line.change(&self.job.id, |b| b.undo = true);
        }
        let copy = copy.as_mut().ok_or(NO)?;
        if whole && !copy.is_whole() {
            return Err(NO.into());
        }
        let Some(file) = file else { return Ok(()) };
        if !file.is_dir() {
            return copy.keep(file).map_err(|_| NO.into());
        }
        for f in walkdir::WalkDir::new(file) {
            let f = f.map_err(|_| NO)?;
            if !f.file_type().is_dir() {
                copy.keep(f.path()).map_err(|_| NO)?;
            }
        }
        Ok(())
    }
    /// The task is over: note what it changed.
    pub fn finish(&self) {
        let copy = self.copy.lock().unwrap_or_else(|e| e.into_inner()).take();
        let Some(copy) = copy else { return };
        let changed = copy.finish();
        self.work.line.change(&self.job.id, |b| match changed {
            Ok(None) => b.undo = false,
            Ok(Some(n)) => b.changed = n as u64,
            Err(e) => {
                b.undo = false;
                eprintln!("What a task changed is not known: {e:#}");
            }
        });
    }

    async fn run(&self, line: &str) -> Told {
        let line = line.trim();
        let looks = self.task.looks(line, &self.folder);
        if !looks && !self.boxed() {
            return match self.mode {
                Mode::Plan => Err("Only commands that look at things".into()),
                _ => {
                    self.outside(line, "This command may change something")
                        .await
                }
            };
        }
        if !looks && self.mode != Mode::Plan {
            let me = self.clone();
            if let Err(why) = blocking(move || me.copied(true, None)).await {
                return self.outside(line, &why).await;
            }
        }
        let run = Block {
            of: Some(self.job.id.clone()),
            ..work::line_block(line, &self.folder)
        };
        let (me, line) = (self.clone(), line.to_owned());
        let id = blocking(move || {
            let begun = me.work.start(run, Keys::default(), |keys, to| {
                (me.task).start(&line, &me.folder, &me.bound(), keys, to)
            });
            begun.map_err(said)
        })
        .await?;
        self.wait(&id).await
    }
    /// Until a program ends, and what it wrote.
    async fn wait(&self, id: &str) -> Told {
        let mut news = self.work.line.news.subscribe();
        let (began, mut last) = (Instant::now(), (Instant::now(), 0));
        let mut why = "";
        let block = loop {
            news.borrow_and_update();
            let block = self.work.line.get(id).ok_or("It is gone")?;
            if block.state != RUNNING {
                break block;
            }
            let wrote = self.work.line.wrote_in_all(id);
            if wrote != last.1 {
                last = (Instant::now(), wrote);
            }
            if last.0.elapsed() > ASKED && asks(&bare(&self.work.line.tail(id, 400).0)) {
                why = "NOT DONE. It asked something and nobody can answer here. If it is about \
                       something outside your folder, use `outside` with this command. ";
                self.work.stop(id);
            } else if last.0.elapsed() > QUIET {
                why = "NOT DONE. It wrote nothing for a long time, maybe waiting for an \
                       answer. ";
                self.work.stop(id);
            } else if began.elapsed() > RUNS {
                why = "NOT DONE. It took too long. ";
                self.work.stop(id);
            }
            let _ = timeout(Duration::from_millis(300), news.changed()).await;
        };
        let (text, cut) = self.work.line.tail(id, 64 * 1024);
        let text = bare(&text);
        let how = match (block.state.as_str(), block.code) {
            ("ended", Some(0)) => "It worked (exit code 0).".into(),
            ("ended", Some(n)) => format!("It failed (exit code {n})."),
            _ => "It was ended before it was done.".into(),
        };
        let cut = if cut { "[the start is left out]\n" } else { "" };
        Ok(match text.trim() {
            "" => format!("{why}{how} It wrote nothing."),
            text => format!("{why}{how} It wrote:\n{cut}{text}"),
        })
    }
    /// Something the rules do not let a model do: the person decides.
    async fn outside(&self, line: &str, about: &str) -> Told {
        let line = line.trim().to_owned();
        if self.mode == Mode::Plan {
            return Err("Not now: you only make a plan".into());
        }
        if line.is_empty() || line.len() > 4000 || line.chars().any(policy::hidden) {
            return Err(said(Denied::Text));
        }
        self.task.doing("ask", &line).map_err(said)?;
        let id = self.work.line.add(Block {
            kind: "asks".into(),
            of: Some(self.job.id.clone()),
            state: WAITING.into(),
            text: line.clone(),
            more: plain(about, 300),
            folder: shown(&self.folder),
            ..Default::default()
        });
        let (tell, told) = oneshot::channel();
        let waits = self.mode == Mode::Normal;
        self.work.want(
            id.clone(),
            Wanted {
                line,
                folder: self.folder.clone(),
                of: self.job.id.clone(),
                tell: waits.then_some(tell),
            },
        );
        if !waits {
            return Ok(
                "Not done. It is on the list for the person, who decides later. Go on \
                       with the rest."
                    .into(),
            );
        }
        match timeout(WAITS, told).await {
            Ok(Ok(Some(run))) => Ok(format!(
                "The person said yes, and it ran. {}",
                self.wait(&run).await?
            )),
            Ok(_) => Ok("The person said no. Do not try it another way.".into()),
            Err(_) => Ok("The person has not answered. Go on without it.".into()),
        }
    }

    fn list(&self, path: &str) -> Told {
        let at = self.task.readable(&self.at(path)).map_err(said)?;
        (self.task.doing("list", &shown(&at))).map_err(said)?;
        let read = fs::read_dir(&at).map_err(|e| format!("Not readable: {e}"))?;
        let mut all: Vec<(String, String)> = vec![];
        for f in read.flatten() {
            let name = plain(&f.file_name().to_string_lossy(), 200);
            let about = f.metadata().map(|m| {
                let at = m.modified().ok();
                let at = at.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
                let at = at.map(|t| day(t.as_secs())).unwrap_or_default();
                match m.is_dir() {
                    true => format!("folder  {at}"),
                    false => format!("{}  {at}", size(m.len())),
                }
            });
            all.push((name, about.unwrap_or_default()));
        }
        all.sort();
        self.did("did", &format!("Looked in {}", self.short(&at)), "");
        let n = all.len();
        let lines: Vec<String> = (all.iter().take(150))
            .map(|(name, about)| format!("{name}  ({about})"))
            .collect();
        let more = match n > lines.len() {
            true => format!("\n[and {} more]", n - lines.len()),
            false => String::new(),
        };
        Ok(format!(
            "{n} in {}:\n{}{more}",
            shown(&at),
            lines.join("\n")
        ))
    }
    fn read(&self, path: &str) -> Told {
        use std::io::Read as _;
        let at = self.task.readable(&self.at(path)).map_err(said)?;
        if at.is_dir() {
            return Err("It is a folder. Use list.".into());
        }
        (self.task.doing("read", &shown(&at))).map_err(said)?;
        let mut bytes = vec![];
        let file = fs::File::open(&at).map_err(|e| format!("Not readable: {e}"))?;
        // A pipe or a device would never end.
        if !file.metadata().is_ok_and(|m| m.is_file()) {
            return Err("It is no file".into());
        }
        (file.take(READ).read_to_end(&mut bytes)).map_err(|e| format!("Not readable: {e}"))?;
        self.did("did", &format!("Read {}", self.short(&at)), "");
        match String::from_utf8(bytes) {
            Ok(text) => Ok(format!("What is in {}:\n{text}", shown(&at))),
            Err(_) => Err("It is not text".into()),
        }
    }
    /// Puts text in a file in one step, with the rights the old one had.
    fn put(&self, at: &Path, text: &str) -> Result<(), String> {
        let fail = |e: std::io::Error| format!("Not written: {e}");
        let up = at.parent().ok_or("No folder")?;
        fs::create_dir_all(up).map_err(fail)?;
        let mut new = tempfile::NamedTempFile::new_in(up).map_err(fail)?;
        std::io::Write::write_all(&mut new, text.as_bytes()).map_err(fail)?;
        let rights = fs::metadata(at).map(|m| m.permissions()).ok();
        #[cfg(unix)]
        let rights = rights.or_else(|| Some(std::os::unix::fs::PermissionsExt::from_mode(0o644)));
        if let Some(rights) = rights {
            new.as_file().set_permissions(rights).map_err(fail)?;
        }
        new.persist(at).map_err(|e| fail(e.error))?;
        Ok(())
    }
    fn changing(&self, act: &'static str, path: &str) -> Result<PathBuf, String> {
        let at = (self.task.writable(&self.bound(), &self.at(path))).map_err(said)?;
        self.copied(false, Some(&at))?;
        self.task.doing(act, &shown(&at)).map_err(said)?;
        Ok(at)
    }
    fn write(&self, path: &str, text: &str) -> Told {
        if text.len() > WRITE {
            return Err("Too much for one file".into());
        }
        let at = self.changing("write", path)?;
        let was = at.exists();
        self.put(&at, text)?;
        let what = if was { "Rewrote" } else { "Made" };
        let lines: Vec<String> = text.lines().take(60).map(|l| format!("+{l}")).collect();
        let more = clip(&lines.join("\n"), SHOWN);
        self.did("did", &format!("{what} {}", self.short(&at)), &more);
        Ok(format!(
            "Written: {}, {}{}",
            shown(&at),
            size(text.len() as u64),
            broken(&at, text),
        ))
    }
    fn edit(&self, path: &str, find: &str, new: &str) -> Told {
        let at = self.task.readable(&self.at(path)).map_err(said)?;
        let long = fs::metadata(&at).is_ok_and(|m| m.len() > READ);
        let text = (!long).then(|| fs::read_to_string(&at).ok()).flatten();
        let text = text.ok_or("It is not a text file")?;
        match text.matches(find).count() {
            _ if find.is_empty() => return Err("`find` is empty".into()),
            0 => return Err("That piece is not in the file. Read it again.".into()),
            1 => {}
            n => return Err(format!("That piece is there {n} times. Take a longer one.")),
        }
        let at = self.changing("edit", path)?;
        let text = text.replacen(find, new, 1);
        self.put(&at, &text)?;
        let part = |sign: &str, s: &str| {
            s.lines()
                .take(40)
                .map(|l| format!("{sign}{l}"))
                .collect::<Vec<_>>()
        };
        let more = [part("-", find), part("+", new)].concat().join("\n");
        let more = clip(&more, SHOWN);
        self.did("did", &format!("Changed {}", self.short(&at)), &more);
        Ok(format!("Changed{}", broken(&at, &text)))
    }
    fn trash(&self, path: &str) -> Told {
        let at = self.changing("trash", path)?;
        at.symlink_metadata().map_err(|_| "It is not there")?;
        to_trash(&at)?;
        self.did(
            "did",
            &format!("Moved {} to the trash", self.short(&at)),
            "",
        );
        Ok("It is in the trash".into())
    }

    async fn open(&self, what: &str) -> Told {
        let what = what.trim();
        if let Some(rest) = ["https://", "http://"]
            .iter()
            .find_map(|s| what.strip_prefix(s))
        {
            let odd =
                |c: char| c.is_whitespace() || c.is_control() || "\"'`$\\;|&<>^%(){}".contains(c);
            let address = what.replace(['&', '%'], "");
            if rest.is_empty() || address.contains(odd) || what.len() > 2000 {
                return Err("Not an address".into());
            }
            // An address can carry words out. Without the internet for this task only
            // a place the person named themself is opened.
            let host = rest.split(['/', '?', '#', ':']).next().unwrap_or_default();
            let mut parts = host.rsplit('.').skip(1).filter(|p| p.len() > 2);
            let named = parts
                .next()
                .is_some_and(|p| self.asked.contains(&p.to_lowercase()));
            if rest.contains('@') || !(self.net || named) {
                let line = match cfg!(windows) {
                    true => format!("Start-Process '{what}'"),
                    false => format!("open '{what}'"),
                };
                return self.outside(&line, "Show this web page").await;
            }
            self.task.doing("open", what).map_err(said)?;
            let (me, address) = (self.clone(), what.to_owned());
            return blocking(move || {
                show(&address)?;
                me.did("opened", &address, "page");
                Ok("It is shown on the computer".into())
            })
            .await;
        }
        let (me, name) = (self.clone(), what.to_owned());
        blocking(move || {
            let (name, app) = find_app(&name).ok_or("No app of that name is installed")?;
            me.task.doing("open", &name).map_err(said)?;
            start_app(&app)?;
            me.did("opened", &name, "app");
            Ok(format!("{name} was started"))
        })
        .await
    }

    fn computer(&self) -> Told {
        (self
            .task
            .doing("look", "load, memory, disk and names of programs"))
        .map_err(said)?;
        let reach = self.reach.upgrade().ok_or("Reach ended")?;
        let mut look =
            pulse::Sampler::new(reach.store.clone(), reach.windows).ok_or("Not known")?;
        let p = look.look();
        self.did("did", "Looked at how the computer is doing", "");
        let busy: Vec<String> = (p.busy.iter())
            .map(|b| format!("{} ({:.0}% processor, {})", b.name, b.cpu, size(b.memory)))
            .collect();
        let mut out = format!(
            "Processor: {:.0}% of {} cores\nMemory: {} of {} used\nDisk: {} of {} free\nOn since: \
             {:.1} hours\nBusiest programs: {}",
            p.cpu,
            p.cores,
            size(p.memory[0]),
            size(p.memory[1]),
            size(p.disk[0]),
            size(p.disk[1]),
            p.up as f64 / 3600.,
            busy.join(", "),
        );
        if let Some(open) = p.windows {
            out += &format!("\nApps with a window: {}", open.join(", "));
        }
        Ok(out)
    }
    fn read_window(&self, app: &str) -> Told {
        let reach = self.reach.upgrade().ok_or("Reach ended")?;
        let (eyes, reader) = (reach.eyes().zip(reach.reader())).ok_or("Not possible here")?;
        self.task.doing("read-window", app).map_err(said)?;
        let blind = |_| "The system does not let Bloop read windows".to_owned();
        let want = app.trim().to_lowercase();
        let windows = eyes.windows().map_err(blind)?;
        let fits = |w: &&screen::Window| {
            !want.is_empty()
                && (w.app.to_lowercase().contains(&want) || w.title.to_lowercase().contains(&want))
        };
        let window = windows
            .iter()
            .find(fits)
            .ok_or("No window of that name is open")?;
        let private = "That window is private and cannot be read";
        if !screen::privacy::may_show(window, false) {
            return Err(private.into());
        }
        let raw = reader.read(window).map_err(blind)?;
        // It may have turned to something private while it was read.
        let now = eyes.window(window.id).ok_or("It was closed")?;
        if !screen::privacy::may_show(&now, false) || now.title != window.title {
            return Err(private.into());
        }
        let tree = screen::tree::shape(window, &raw, policy::hidden);
        self.did(
            "did",
            &format!("Read the window of {}", plain(&window.app, 80)),
            "",
        );
        let lines: Vec<String> = (tree.items.iter())
            .filter(|i| !(i.name.is_empty() && i.value.is_empty()))
            .map(|i| format!("{}: {} {}", i.role, i.name.bare(), i.value.bare()))
            .collect();
        Ok(format!(
            "The window of {} says:\n{}",
            plain(&window.app, 80),
            lines.join("\n")
        ))
    }
}
fn arg_path(path: &str) -> String {
    match path.trim() {
        "" => ".".into(),
        path => path.into(),
    }
}
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    spawn_blocking(f).await.map_err(|_| "broken".to_owned())?
}
/// Runs one of the system's own programs to its end.
fn system(program: &str, args: &[&str]) -> Result<String, String> {
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        // No black window for a moment.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
    }
    let done = command
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("Not possible: {e}"))?;
    match done.status.success() {
        true => Ok(String::from_utf8_lossy(&done.stdout).into_owned()),
        false => Err(plain(&String::from_utf8_lossy(&done.stderr), 300)),
    }
}

#[cfg(target_os = "macos")]
fn show(address: &str) -> Result<(), String> {
    system("/usr/bin/open", &[address]).map(|_| ())
}
#[cfg(target_os = "macos")]
fn start_app(app: &str) -> Result<(), String> {
    system("/usr/bin/open", &["-a", app]).map(|_| ())
}
/// The app the person knows by this name. Only where a model cannot put one.
#[cfg(target_os = "macos")]
fn find_app(name: &str) -> Option<(String, String)> {
    let want = name.trim().to_lowercase();
    let want = want.strip_suffix(".app").unwrap_or(&want);
    if want.is_empty() {
        return None;
    }
    let folders = [
        "/Applications",
        "/Applications/Utilities",
        "/System/Applications",
        "/System/Applications/Utilities",
        "/System/Library/CoreServices",
    ];
    let mut all = vec![];
    for f in folders.iter().flat_map(fs::read_dir).flatten().flatten() {
        let file = f.file_name().to_string_lossy().into_owned();
        if let Some(app) = file.strip_suffix(".app") {
            all.push((app.to_owned(), f.path().to_string_lossy().into_owned()));
        }
    }
    best(want, all)
}
#[cfg(windows)]
fn powershell(line: &str) -> Result<String, String> {
    let (program, args) = policy::line_program(line, false).ok_or("No PowerShell")?;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    system(&program, &args)
}
#[cfg(windows)]
fn show(address: &str) -> Result<(), String> {
    system("rundll32.exe", &["url.dll,FileProtocolHandler", address]).map(|_| ())
}
/// Text that PowerShell takes as nothing but text. It ends one at any of these signs.
#[cfg(windows)]
fn quoted(text: &str) -> String {
    let ends = ['\'', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'];
    let twice = |c: char| std::iter::repeat_n(c, 1 + usize::from(ends.contains(&c)));
    format!("'{}'", text.chars().flat_map(twice).collect::<String>())
}
/// From the Start menu, by the name the system has for it.
#[cfg(windows)]
fn find_app(name: &str) -> Option<(String, String)> {
    let all = powershell("Get-StartApps | ConvertTo-Json -Compress").ok()?;
    let all: Vec<Value> = serde_json::from_str(&all).ok()?;
    let all = all.iter().filter_map(|a| {
        Some((
            a["Name"].as_str()?.to_owned(),
            a["AppID"].as_str()?.to_owned(),
        ))
    });
    best(&name.trim().to_lowercase(), all.collect())
}
#[cfg(windows)]
fn start_app(app: &str) -> Result<(), String> {
    std::process::Command::new("explorer.exe")
        .arg(format!("shell:AppsFolder\\{app}"))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Not possible: {e}"))
}
#[cfg(not(any(target_os = "macos", windows)))]
fn show(address: &str) -> Result<(), String> {
    system("xdg-open", &[address]).map(|_| ())
}
#[cfg(not(any(target_os = "macos", windows)))]
fn find_app(_: &str) -> Option<(String, String)> {
    None
}
#[cfg(not(any(target_os = "macos", windows)))]
fn start_app(_: &str) -> Result<(), String> {
    Err("Not possible here".into())
}
/// Whether a program that wrote this waits for somebody to type.
fn asks(wrote: &str) -> bool {
    !wrote.ends_with('\n') && wrote.trim_end().ends_with(['?', ':', ')', ']'])
}
/// What a line opens, if it does nothing else: an app, by its name, or a web address.
/// Small models write such a line although they have `open`, and a boxed command can
/// start no app.
fn opens(line: &str, windows: bool) -> Option<String> {
    let mut words = vec![];
    let (mut word, mut quote, mut within) = (String::new(), None, false);
    let mut letters = line.trim().chars();
    while let Some(c) = letters.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (_, '$' | '`') if quote != Some('\'') => return None,
            (Some('"'), '\\') if !windows => return None,
            (Some(_), c) => word.push(c),
            (None, '\'' | '"') => (quote, within) = (Some(c), true),
            (None, '\\') if !windows => {
                (word, within) = (word + letters.next()?.to_string().as_str(), true)
            }
            (None, ' ') => {
                if std::mem::take(&mut within) {
                    words.push(std::mem::take(&mut word));
                }
            }
            (None, c) if c.is_control() || ";|&<>(){}*~#%^".contains(c) => return None,
            (None, c) => {
                word.push(c);
                within = true;
            }
        }
    }
    if quote.is_some() {
        return None;
    }
    if within {
        words.push(word);
    }
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let page = |w: &str| w.starts_with("https://") || w.starts_with("http://");
    let name = |w: &str| !w.is_empty() && !w.contains(['/', '\\', ':']) && !w.starts_with('-');
    match (words[..].split_first()?, windows) {
        ((&"open", [what]), false) if page(what) => Some((*what).into()),
        ((&"open", ["-a", app]), false) if name(app) => Some((*app).into()),
        ((&"open", [at]), false) => {
            let app = at.trim_end_matches('/').strip_suffix(".app")?;
            let app = app.rsplit('/').next()?;
            name(app).then(|| app.into())
        }
        ((first, [what]), true)
            if ["start", "start-process", "saps"].contains(&first.to_lowercase().as_str()) =>
        {
            let small = what.to_lowercase();
            let app = small.strip_suffix(".exe").unwrap_or(&small);
            match page(what) {
                true => Some((*what).into()),
                false => (name(app) && !app.contains('.')).then(|| app.into()),
            }
        }
        _ => None,
    }
}
/// The same name, else one that begins with it, else the shortest that has it.
#[cfg(any(target_os = "macos", windows, test))]
fn best(want: &str, mut all: Vec<(String, String)>) -> Option<(String, String)> {
    all.sort_by_key(|(name, _)| name.len());
    let small = |n: &str| n.to_lowercase();
    let by = |f: &dyn Fn(&str) -> bool| all.iter().find(|(n, _)| f(&small(n))).cloned();
    if want.is_empty() {
        return None;
    }
    by(&|n| n == want)
        .or_else(|| by(&|n| n.starts_with(want)))
        .or_else(|| by(&|n| want.len() > 2 && n.contains(want)))
}

#[cfg(target_os = "macos")]
fn to_trash(at: &Path) -> Result<(), String> {
    const TRASH: &str = "/usr/bin/trash";
    if Path::new(TRASH).is_file() {
        let at = at.to_str().ok_or("An odd name")?;
        return system(TRASH, &[at]).map(|_| ());
    }
    // Before macOS 15: the same by hand, under a name that is free.
    let name = at.file_name().ok_or("No name")?.to_string_lossy();
    let to = format!("{name} {}", now_ms());
    fs::rename(at, work::home().join(".Trash").join(to)).map_err(|e| format!("Not moved: {e}"))
}
#[cfg(windows)]
fn to_trash(at: &Path) -> Result<(), String> {
    let kind = if at.is_dir() { "Directory" } else { "File" };
    let at = quoted(&shown(at));
    powershell(&format!(
        "Add-Type -AssemblyName Microsoft.VisualBasic; \
         [Microsoft.VisualBasic.FileIO.FileSystem]::Delete{kind}({at}, 'OnlyErrorDialogs', \
         'SendToRecycleBin')"
    ))
    .map(|_| ())
}
#[cfg(not(any(target_os = "macos", windows)))]
fn to_trash(at: &Path) -> Result<(), String> {
    let at = at.to_str().ok_or("An odd name")?;
    system("gio", &["trash", at]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model names files as it likes, and must not run anything by that.
    #[cfg(windows)]
    #[test]
    fn a_name_is_never_a_command() {
        let names = ["\u{2019}", "\u{2018}", "\u{201a}", "\u{201b}", "'"]
            .map(|q| format!("Leo{q}s, {q}+[char]65+{q}; $x.txt"));
        for name in names {
            let line = format!(
                "[Console]::OutputEncoding=[Text.Encoding]::UTF8; [Console]::Write({})",
                quoted(&name)
            );
            assert_eq!(powershell(&line).as_deref(), Ok(name.as_str()));
        }
    }
    #[test]
    fn a_question_is_told_from_other_words() {
        for q in [
            "rm: override? ",
            "a\nPassword:",
            "Go on? [y/N] ",
            "Sure (yes/no)",
        ] {
            assert!(asks(q), "{q}");
        }
        for no in ["", "ok\n", "Really?\n", "50%", "Building"] {
            assert!(!asks(no), "{no}");
        }
    }
    #[test]
    fn a_line_that_only_opens_something_is_known_for_it() {
        for (line, what) in [
            ("open -a Calculator", "Calculator"),
            ("open -a 'Visual Studio Code'", "Visual Studio Code"),
            ("open -a Visual\\ Studio\\ Code", "Visual Studio Code"),
            ("open /System/Applications/Calculator.app", "Calculator"),
            ("open \"/Applications/Google Chrome.app/\"", "Google Chrome"),
            (
                "open 'https://example.com/?a=1&b=2'",
                "https://example.com/?a=1&b=2",
            ),
        ] {
            assert_eq!(opens(line, false).as_deref(), Some(what), "{line}");
        }
        for (line, what) in [
            ("Start-Process notepad", "notepad"),
            ("start chrome.exe", "chrome"),
            ("Start-Process 'https://example.com'", "https://example.com"),
        ] {
            assert_eq!(opens(line, true).as_deref(), Some(what), "{line}");
        }
        // Whatever does more, or opens a file, is a command like any other.
        for line in [
            "open",
            "open .",
            "open notes.txt",
            "open -a Preview photo.jpg",
            "open -a Calculator && rm -rf x",
            "open -a Calculator; ls",
            "open -a $(whoami)",
            "open -a \"$X\"",
            "open -a Calculator > out",
            "open -a Calculator\nls",
            "open -n -a Calculator",
            "open file:///etc/passwd",
            "open -a 'Calculator",
            "sudo open -a Calculator",
        ] {
            assert_eq!(opens(line, false), None, "{line}");
        }
        for line in [
            "start .\\setup.exe",
            "start C:\\x\\setup.exe",
            "Start-Process notepad -Verb RunAs",
            "start report.pdf",
            "start powershell; ls",
        ] {
            assert_eq!(opens(line, true), None, "{line}");
        }
    }

    #[test]
    fn a_model_reads_what_a_terminal_would_show() {
        let wrote = "\u{1b}[31mred\u{1b}[0m\r\n10%\r50%\r100%\r\n\u{1b}]0;title\u{7}ok\r\n";
        assert_eq!(bare(wrote), "red\n100%\nok\n");
        assert_eq!(clip("abc", 3), "abc");
        assert!(clip(&"x".repeat(100), 30).contains("70 letters left out"));
        assert_eq!(
            (day(0), day(1_798_416_000)),
            ("1970-01-01".into(), "2026-12-28".into())
        );
    }
    #[test]
    fn an_app_is_found_by_the_name_people_use() {
        let all = || {
            let names = ["Google Chrome", "Notes", "Note Taker", "Photos"];
            names.map(|n| (n.to_owned(), n.to_owned())).to_vec()
        };
        let find = |n: &str| best(n, all()).map(|a| a.0);
        assert_eq!(find("notes").as_deref(), Some("Notes"));
        assert_eq!(find("chrome").as_deref(), Some("Google Chrome"));
        assert_eq!(find("photo").as_deref(), Some("Photos"));
        assert_eq!((find("zzz"), find("")), (None, None));
        #[cfg(target_os = "macos")]
        assert_eq!(find_app("calculator").unwrap().0, "Calculator");
    }
}
