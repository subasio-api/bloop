//! One conversation with this computer, under Level 4: lines, terminals and what
//! came of them. What may run is decided by `reach-policy` alone.
use super::{
    timeline::{RUNNING, Timeline, keep_private},
    *,
};
use policy::{
    ActionCard, Ended, Finish, Keys, Level4Operator, Listener, OpenCard, Opens, Shell, Stop,
};
use protocol::reach::{Block, Now};
use serde::Deserialize;
use serde_json::Value;

/// Beside the record, where nothing a model runs can read.
pub(super) const BOOK: &str = "told.json";
const ALLOWED: &str = "allowed.json";
/// How long after the person allowed a device its first key counts by itself.
pub(super) const FRESH: Duration = Duration::from_secs(10 * 60);
/// Nobody types faster, and nobody pastes more at once.
const TYPED: usize = 16 * 1024;

pub(super) type Operator = Arc<Session<Level4Operator>>;

/// One program that runs, and the way to it.
#[derive(Default)]
struct Live {
    keys: Keys,
    stop: Option<Stop>,
    stopped: bool,
}
/// Everything there is while Level 4 is allowed to anybody.
pub(super) struct Work {
    pub line: Arc<Timeline>,
    folder: Mutex<PathBuf>,
    lives: Mutex<HashMap<String, Live>>,
    pub mind: mind::Mind,
}
/// Hears one program and writes down what it says.
struct Hears {
    work: Arc<Work>,
    id: String,
}
impl Listener for Hears {
    fn heard(&self, bytes: &[u8]) {
        self.work.line.wrote(&self.id, bytes, false);
    }
    fn ended(&self, how: Result<Finish, Denied>) {
        self.work.lives().remove(&self.id);
        let (state, code) = match how {
            Err(_) => ("failed", None),
            Ok(f) if f.how == Ended::Itself => ("ended", f.code),
            Ok(f) => ("stopped", f.code),
        };
        self.work.line.end(&self.id, state, code);
    }
}
/// A line that only goes somewhere: Bloop does that itself, since a folder ends with
/// the shell that changed to it.
fn goes(line: &str) -> Option<String> {
    let line = line.trim();
    let rest = line.strip_prefix("cd")?;
    let rest = match rest.trim() {
        "" => return Some("~".into()),
        _ => rest.strip_prefix([' ', '\t'])?.trim(),
    };
    let quoted = |q: char| rest.strip_prefix(q)?.strip_suffix(q);
    let inner = quoted('"').or_else(|| quoted('\''));
    let special = |c: char| "\"'`$;|&<>*?(){}[]!\n\r".contains(c);
    match inner {
        Some(all) => (!all.contains(special)).then(|| all.into()),
        None if rest.starts_with('-') || rest.contains(special) => None,
        // `cd My\ Folder`, and on Windows this is how folders are written.
        None if cfg!(windows) => Some(rest.into()),
        None => {
            let plain = rest.replace("\\ ", "\u{0}");
            (!plain.contains([' ', '\\'])).then(|| plain.replace('\u{0}', " "))
        }
    }
}
/// A path as people write it, without what Windows puts before the real one.
pub(super) fn shown(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    let plain = text.strip_prefix(r"\\?\").filter(|p| !p.starts_with("UNC"));
    plain.unwrap_or(&text).into()
}
pub(super) fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

impl Work {
    pub fn new(folder: &std::path::Path) -> Arc<Work> {
        Arc::new(Work {
            line: Arc::new(Timeline::load(folder.join(BOOK))),
            folder: Mutex::new(home()),
            lives: Mutex::default(),
            mind: mind::Mind::new(folder),
        })
    }
    fn lives(&self) -> std::sync::MutexGuard<'_, HashMap<String, Live>> {
        self.lives.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn running(&self) -> usize {
        self.lives().len() + usize::from(self.mind.task().is_some())
    }
    pub fn folder(&self) -> PathBuf {
        self.folder.lock().unwrap().clone()
    }
    /// The real folder a person means, from where they are.
    pub fn resolve(&self, path: &str) -> Option<PathBuf> {
        let path = path.trim();
        let at = match path.strip_prefix('~') {
            Some("") => home(),
            Some(rest) => home().join(rest.strip_prefix(['/', '\\'])?),
            None => self.folder().join(path),
        };
        let real = at.canonicalize().ok().filter(|p| p.is_dir())?;
        // Not readable is not a place to be.
        fs::read_dir(&real).ok()?;
        Some(PathBuf::from(shown(&real)))
    }
    fn go(&self, path: &str) -> Answer {
        let Some(folder) = self.resolve(path) else {
            return Answer::no("no-folder");
        };
        *self.folder.lock().unwrap() = folder;
        self.line.news.send_replace(());
        Answer::Done
    }
    /// Adds a block and starts what belongs to it. When that is refused, there never
    /// was a block.
    pub fn start(
        self: &Arc<Self>,
        block: Block,
        keys: Keys,
        begin: impl FnOnce(Keys, Arc<dyn Listener>) -> Result<Stop, Denied>,
    ) -> Result<String, Denied> {
        let id = self.line.add(Block {
            state: RUNNING.into(),
            ..block
        });
        let live = Live {
            keys: keys.clone(),
            ..Default::default()
        };
        self.lives().insert(id.clone(), live);
        let hears = Hears {
            work: self.clone(),
            id: id.clone(),
        };
        match begin(keys, Arc::new(hears)) {
            Ok(stop) => {
                // It may have ended already, or was stopped meanwhile.
                if let Some(live) = self.lives().get_mut(&id) {
                    if live.stopped {
                        stop.stop();
                    }
                    live.stop = Some(stop);
                }
                Ok(id)
            }
            Err(why) => {
                self.lives().remove(&id);
                self.line.remove(&id);
                Err(why)
            }
        }
    }
    pub fn stop(&self, id: &str) -> bool {
        let mut lives = self.lives();
        let Some(live) = lives.get_mut(id) else {
            return false;
        };
        live.stopped = true;
        if let Some(stop) = &live.stop {
            stop.stop();
        }
        true
    }
    fn keys(&self, id: &str) -> Option<Keys> {
        self.lives().get(id).map(|l| l.keys.clone())
    }
    fn now(&self) -> Now {
        let shell = policy::line_program("", true).map(|(p, _)| p);
        let shell = shell.as_deref().map(program_name).unwrap_or_default();
        Now {
            folder: shown(&self.folder()),
            home: shown(&home()),
            system: match std::env::consts::OS {
                "macos" => "mac",
                other => other,
            }
            .into(),
            shell: match shell.to_lowercase().trim_end_matches(".exe") {
                "pwsh" | "powershell" => "PowerShell".into(),
                plain => plain.into(),
            },
            task: self.mind.task(),
            model: self.mind.view(),
        }
    }
}
fn program_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).into()
}
fn read<T: serde::de::DeserializeOwned>(what: Value, or: Denied) -> Result<T, Denied> {
    serde_json::from_value(what).map_err(|_| or)
}
fn card(card: impl Serialize) -> Result<Value, Denied> {
    serde_json::to_value(card).map_err(|_| Denied::Broken)
}
fn risk_name(line: &str) -> String {
    let why = policy::risk(line, Shell::HERE).unwrap_or(policy::Risk::Unclear);
    let name = serde_json::to_value(why).ok();
    let name = name.as_ref().and_then(|n| n.as_str());
    name.unwrap_or("unclear").into()
}

/// What outlives a restart: the devices the person allowed until they say
/// otherwise, and the keys that say yes for them. It gives nobody a right by itself:
/// it is read once when Reach begins, and only for devices that are still the
/// person's own.
#[derive(Clone, Serialize, Deserialize)]
struct Saved {
    device: String,
    #[serde(default)]
    key: Option<Key>,
    /// It may see all of the screen. Whoever was allowed before there was such a thing
    /// is asked about it.
    #[serde(default)]
    screen: bool,
}
impl Desk {
    pub(super) fn works(&self) -> bool {
        let work = &self.work;
        self.board.running() > 0 || work.mind.task().is_some() || work.line.runs()
    }
}
impl Reach {
    fn allowed_file(&self) -> PathBuf {
        self.store.join(RECORD).join(ALLOWED)
    }
    fn saved(&self) -> Vec<Saved> {
        let bytes = fs::read(self.allowed_file()).ok();
        (bytes.and_then(|b| serde_json::from_slice(&b).ok())).unwrap_or_default()
    }
    fn save(&self, all: &[Saved]) -> Result<(), Denied> {
        let file = self.allowed_file();
        if all.is_empty() {
            return match fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Denied::Audit),
                _ => Ok(()),
            };
        }
        let bytes = serde_json::to_vec(all).map_err(|_| Denied::Broken)?;
        keep_private(&file, &bytes).map_err(|_| Denied::Audit)
    }
    /// Only while the desk is held, as for all that changes this file.
    pub(super) fn remember(&self, device: &str, key: Option<&Key>) -> Result<(), Denied> {
        let mut all = self.saved();
        let old = all.iter().position(|s| s.device == device);
        let old = old.map(|at| all.remove(at));
        all.push(Saved {
            device: device.into(),
            screen: old.as_ref().is_some_and(|o| o.screen),
            key: key.cloned().or(old.and_then(|o| o.key)),
        });
        self.save(&all)
    }
    pub(super) fn remember_screen(&self, device: &str, yes: bool) -> Result<(), Denied> {
        let mut all = self.saved();
        match all.iter_mut().find(|s| s.device == device) {
            Some(s) if s.screen == yes => return Ok(()),
            Some(s) => s.screen = yes,
            None if yes => return Err(Denied::NoLease),
            None => return Ok(()),
        }
        self.save(&all)
    }
    pub(super) fn forget(&self, device: Option<&str>) {
        let mut all = self.saved();
        let before = all.len();
        all.retain(|s| device.is_some_and(|d| s.device != d));
        if all.len() != before
            && let Err(e) = self.save(&all)
        {
            eprintln!("A permission for Reach is still saved: {e}");
        }
    }
    /// Gives back what was allowed until the person says otherwise, once after
    /// Bloop began. `own`: whether it is still a device of theirs. May wait for the
    /// disk.
    pub fn restore(self: &Arc<Self>, own: impl Fn(&str) -> bool) {
        if self.restored.swap(true, SeqCst) {
            return;
        }
        let stops = self.stops.load(SeqCst);
        for s in self.saved() {
            if !own(&s.device) {
                let _desk = self.desk.lock();
                self.forget(Some(&s.device));
                continue;
            }
            // A stop meanwhile took all of it back.
            if self.stops.load(SeqCst) != stops {
                return;
            }
            let given = self.allow_since(&s.device, May::All, Duration::ZERO, stops);
            // The person said yes to this long ago, so a new key needs one of its own.
            let _ = peer_key(&s.device).map(|p| self.desk(|d| Ok(d.fresh.remove(&p))));
            let given = given.and_then(|()| {
                let peer = peer_key(&s.device)?;
                if let Some(key) = &s.key {
                    self.take_key(peer, key.clone())?;
                }
                if s.screen {
                    self.desk(|d| {
                        d.yes_screen(peer);
                        Ok(())
                    })?;
                }
                Ok(())
            });
            if let Err(e) = given {
                eprintln!("Reach did not allow a device again: {e:#}");
            }
        }
    }
    /// A key that counts from now on for this device, in the place of any other.
    pub(super) fn take_key(&self, peer: PeerKey, key: Key) -> Result<(), Denied> {
        let checked = check_key(&key)?;
        self.desk(|d| {
            d.offers.retain(|o| o.peer != peer || o.taken);
            d.offers.push(Offer {
                peer,
                key: key.clone(),
                checked,
                taken: false,
            });
            d.accept(peer, &key.id)?;
            match d.has(peer, Scope::Level4Operator) {
                true => self.remember(&peer.0.to_string(), Some(&key)),
                false => Ok(()),
            }
        })
    }

    /// The lease of the person at this computer itself, which is open. Only for code
    /// that acts for the window here.
    pub fn here(self: &Arc<Self>) -> Result<String> {
        let me = self.host.0.to_string();
        *self.here_at.lock().unwrap() = Some(Instant::now());
        let find = |d: &mut Desk| {
            let mine = d.owner.leases();
            let mine = mine.iter().find(|g| g.peer == self.host);
            Ok(mine.map(|g| g.id))
        };
        if let Ok(Some(id)) = self.desk(find) {
            return Ok(id.to_string());
        }
        self.allow(&me, May::All, Duration::ZERO)?;
        let id = self.desk(find)?.ok_or(Denied::NoLease)?;
        self.desk(|d| d.owner.open_here(id))?;
        Ok(id.to_string())
    }
    /// What the window at this computer asks, as a device would. It has no lease of its
    /// own to name. May wait for the disk.
    pub fn ask_here(self: &Arc<Self>, mut ask: Value) -> Answer {
        match self.here() {
            Ok(lease) => ask["lease"] = lease.into(),
            Err(e) => return e.downcast_ref().map_or(Answer::no("broken"), |d| why(*d)),
        }
        match serde_json::from_value(ask) {
            Ok(ask) => self.answer(self.host, ask),
            Err(_) => Answer::no("not-understood"),
        }
    }
    /// Tells that window of everything that happens, until it reads no more.
    pub async fn tell_here(
        self: &Arc<Self>,
        book: String,
        after: u64,
        mut to: mpsc::Sender<Answer>,
    ) -> Result<()> {
        let me = self.clone();
        let lease = spawn_blocking(move || me.here()).await??;
        (self.tell(self.host, &lease, book, after, || true, &mut to)).await
    }
    /// Something is being done that this computer should stay awake for. An open
    /// terminal alone is no reason.
    pub fn works(&self) -> bool {
        self.desk(|d| Ok(d.works())).unwrap_or(false)
    }
    pub(super) fn is_here(&self, peer: PeerKey) -> bool {
        peer == self.host
    }

    // What a device asks under Level 4.

    fn operator(&self, peer: PeerKey, lease: &str) -> Result<(Operator, Arc<Work>), Denied> {
        self.desk(|d| Ok((d.session::<Level4Operator>(peer, lease)?, d.work.clone())))
    }
    pub(super) fn operate(self: &Arc<Self>, peer: PeerKey, ask: Ask) -> Result<Answer, Denied> {
        let here = self.is_here(peer);
        match ask {
            Ask::UnlockCard { lease, terminal } => {
                let (session, _) = self.operator(peer, &lease)?;
                let opens = match terminal {
                    true => Opens::Terminal,
                    false => Opens::Session,
                };
                let card = card(session.ask_open(opens)?)?;
                Ok(Answer::Card { card })
            }
            Ask::Unlock {
                lease,
                card,
                approval,
            } => {
                let (session, _) = self.operator(peer, &lease)?;
                let card: OpenCard = read(card, Denied::CardChanged)?;
                session.open(&card, &read(approval, Denied::BadSignature)?)?;
                self.change();
                Ok(Answer::Done)
            }
            Ask::Lock { lease } => {
                let (session, _) = self.operator(peer, &lease)?;
                if !here {
                    session.lock()?;
                    self.desk(|d| Ok(d.tidy()))?;
                    self.change();
                }
                Ok(Answer::Done)
            }
            Ask::Here { lease } => {
                self.operator(peer, &lease)?.0.used()?;
                Ok(Answer::Done)
            }
            Ask::Command { lease, line, sure } => {
                let (session, work) = self.operator(peer, &lease)?;
                if let Some(to) = goes(&line) {
                    session.used()?;
                    return Ok(work.go(&to));
                }
                let folder = work.folder();
                // The rules say the same again. Here it keeps a line that will not run
                // from showing up as one that does.
                session.is_open()?;
                if policy::risk(&line, Shell::HERE).is_some() && !(sure && here) {
                    return Ok(Answer::Asks {
                        why: risk_name(&line),
                        card: match here {
                            true => Value::Null,
                            false => card(session.propose(&line, &folder)?)?,
                        },
                        line,
                    });
                }
                let run = work.start(line_block(&line, &folder), Keys::default(), |keys, to| {
                    session.start(&line, &folder, sure && here, keys, to)
                })?;
                Ok(Answer::Started { run })
            }
            Ask::CommandSigned {
                lease,
                card,
                approval,
            } => {
                let (session, work) = self.operator(peer, &lease)?;
                let card: ActionCard = read(card, Denied::CardChanged)?;
                let approval = read(approval, Denied::BadSignature)?;
                let run = work.start_card(&session, &card, &approval, None)?;
                Ok(Answer::Started { run })
            }
            Ask::Terminal {
                lease,
                rows,
                columns,
                card,
                approval,
            } => {
                let (session, work) = self.operator(peer, &lease)?;
                let signed = match here {
                    true => None,
                    false => Some((
                        read::<OpenCard>(card, Denied::CardChanged)?,
                        read::<Approval>(approval, Denied::BadSignature)?,
                    )),
                };
                let folder = work.folder();
                let block = Block {
                    kind: "terminal".into(),
                    text: work.now().shell,
                    folder: shown(&folder),
                    ..Default::default()
                };
                let run = work.start(block, Keys::sized(rows, columns), |keys, to| {
                    let by = signed.as_ref().map(|(card, a)| (card, a));
                    session.start_terminal(by, &folder, keys, to)
                })?;
                Ok(Answer::Started { run })
            }
            Ask::Type { lease, block, text } => {
                let (session, work) = self.operator(peer, &lease)?;
                session.used()?;
                if text.len() > TYPED {
                    return Err(Denied::Text);
                }
                let sent = (work.keys(&block)).is_some_and(|keys| keys.send(text.as_bytes()));
                Ok(match sent {
                    true => Answer::Done,
                    false => Answer::no("not-taken"),
                })
            }
            Ask::Resize {
                lease,
                block,
                rows,
                columns,
            } => {
                let (session, work) = self.operator(peer, &lease)?;
                session.is_open()?;
                if let Some(keys) = work.keys(&block) {
                    keys.size(rows, columns);
                }
                Ok(Answer::Done)
            }
            Ask::Halt { lease, block } => {
                // Ending something needs no more than the lease, also while locked.
                let (_, work) = self.operator(peer, &lease)?;
                if !work.stop_task(&block) {
                    work.stop(&block);
                }
                Ok(Answer::Done)
            }
            Ask::Folder { lease, path } => {
                let (session, work) = self.operator(peer, &lease)?;
                session.used()?;
                Ok(work.go(&path))
            }
            Ask::Clear { lease } => {
                let (session, work) = self.operator(peer, &lease)?;
                session.used()?;
                if work.mind.task().is_some() {
                    return Ok(Answer::no("busy"));
                }
                work.line.clear();
                work.mind.clear();
                Ok(Answer::Done)
            }
            Ask::Say {
                lease,
                text,
                mode,
                net,
            } => {
                let (session, work) = self.operator(peer, &lease)?;
                work.say(self, &session, &text, &mode, net)
            }
            Ask::Review { lease, block } => {
                let (session, work) = self.operator(peer, &lease)?;
                work.review(&session, &block)
            }
            Ask::Agree {
                lease,
                block,
                card,
                approval,
            } => {
                let (session, work) = self.operator(peer, &lease)?;
                let signed = match here {
                    true => None,
                    false => Some((
                        read(card, Denied::CardChanged)?,
                        read(approval, Denied::BadSignature)?,
                    )),
                };
                work.agree(&session, &block, signed)
            }
            Ask::Refuse { lease, block } => {
                let (session, work) = self.operator(peer, &lease)?;
                session.used()?;
                work.refuse(&block)
            }
            Ask::Undo { lease, block } => {
                let (session, work) = self.operator(peer, &lease)?;
                work.undo(&session.task(vec![])?, &block)
            }
            Ask::Model { lease, act, name } => {
                let (session, work) = self.operator(peer, &lease)?;
                work.model(&session, &act, &name)
            }
            _ => Ok(Answer::no("not-understood")),
        }
    }
    /// Tells of everything that happened and happens, until one side leaves.
    pub(super) async fn tell(
        self: &Arc<Self>,
        peer: PeerKey,
        lease: &str,
        mut book: String,
        mut after: u64,
        own: impl Fn() -> bool,
        to: &mut impl To,
    ) -> Result<()> {
        let found = self.operator(peer, lease);
        let (session, work) = match found {
            Ok(found) => found,
            Err(no) => return to.say(&why(no)).await,
        };
        let mut news = work.line.news.subscribe();
        let mut last = None;
        loop {
            news.borrow_and_update();
            if self.is_here(peer) {
                *self.here_at.lock().unwrap() = Some(Instant::now());
            }
            // Asked each time, before anything leaves.
            if let Err(no) = session.is_open() {
                return to.say(&why(no)).await;
            }
            if !own() {
                return to.say(&Answer::no("not-yours")).await;
            }
            work.look_after_model();
            let (name, events, next, more) = work.line.after(&book, after);
            let now = Some(work.now()).filter(|now| last.as_ref() != Some(now));
            if !events.is_empty() || now.is_some() || name != book {
                last = now.clone().or(last);
                let answer = Answer::Events {
                    book: name.clone(),
                    events,
                    now,
                };
                to.say(&answer).await?;
            }
            (book, after) = (name, next);
            if more {
                continue;
            }
            tokio::select! {
                _ = to.gone() => return Ok(()),
                more = news.changed() => more?,
                // It may have been locked without a word.
                _ = tokio::time::sleep(TICK) => continue,
            }
            // What a program writes in one go is told in one go.
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    }
}
pub(super) fn line_block(line: &str, folder: &std::path::Path) -> Block {
    Block {
        kind: "run".into(),
        text: line.trim().into(),
        folder: shown(folder),
        ..Default::default()
    }
}
impl Work {
    /// Starts a signed line. The line is the last argument its shell is given.
    pub fn start_card(
        self: &Arc<Self>,
        session: &Operator,
        card: &ActionCard,
        approval: &Approval,
        of: Option<String>,
    ) -> Result<String, Denied> {
        let line = card.args.last().cloned().unwrap_or_default();
        let block = Block {
            of,
            ..line_block(&line, std::path::Path::new(&card.cwd))
        };
        self.start(block, Keys::default(), |keys, to| {
            session.start_signed(card, approval, keys, to)
        })
    }
}

/// Where answers go: to another device, or to the window here.
pub(super) trait To: Send {
    fn say(&mut self, answer: &Answer) -> impl Future<Output = Result<()>> + Send;
    /// Ready once nobody reads any more.
    fn gone(&mut self) -> impl Future<Output = ()> + Send;
}
impl To for iroh::endpoint::SendStream {
    async fn say(&mut self, answer: &Answer) -> Result<()> {
        timeout(ANSWER, wire::put(self, answer)).await?
    }
    async fn gone(&mut self) {
        let _ = self.stopped().await;
    }
}
impl To for mpsc::Sender<Answer> {
    async fn say(&mut self, answer: &Answer) -> Result<()> {
        Ok(self.send(answer.clone()).await?)
    }
    async fn gone(&mut self) {
        self.closed().await;
    }
}

#[cfg(test)]
mod tests {
    use super::goes;

    #[test]
    fn only_a_line_that_just_goes_somewhere_is_ours() {
        for (line, to) in [
            ("cd", Some("~")),
            (" cd ~/work ", Some("~/work")),
            ("cd \"My Folder\"", Some("My Folder")),
            ("cd ..", Some("..")),
            ("cd a && ls", None),
            ("cd $HOME", None),
            ("cd \"$HOME\"", None),
            ("cd -", None),
            ("cdrecord", None),
            ("cd a; rm b", None),
            ("cd a\nrm b", None),
            ("ls", None),
        ] {
            assert_eq!(goes(line).as_deref(), to, "{line}");
        }
        #[cfg(unix)]
        assert_eq!(goes("cd My\\ Folder").as_deref(), Some("My Folder"));
        #[cfg(windows)]
        assert_eq!(goes("cd C:\\My Folder").as_deref(), Some("C:\\My Folder"));
    }
}
