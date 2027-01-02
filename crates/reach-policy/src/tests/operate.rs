//! Level 4: locked until signed for, a second yes for what destroys, and the box a
//! model works in.
use super::*;
#[cfg(unix)]
use crate::run::System;

#[cfg(unix)]
fn world() -> World {
    World::running(Box::new(System), Arc::default(), false)
}
fn person(w: &World) -> Signer {
    let person = Signer::new(KeyKind::WebCrypto, true, "x");
    w.owner.add_approver(person.public()).unwrap();
    person
}
fn open(w: &World) -> (Arc<Session<Level4Operator>>, Signer) {
    let (s, person) = (Arc::new(w.open::<Level4Operator>()), person(w));
    let card = s.ask_open(Opens::Session).unwrap();
    s.open(&card, &person.sign(&card)).unwrap();
    (s, person)
}
fn run(s: &Arc<Session<Level4Operator>>, w: &World, line: &str) -> Result<Arc<Heard>, Denied> {
    let heard = Arc::<Heard>::default();
    (s.start(line, &w.work, false, Keys::default(), heard.clone())).map(|_| heard)
}

#[test]
fn nothing_runs_before_the_person_signed_and_after_it_locked() {
    let w = World::new();
    let s = Arc::new(w.open::<Level4Operator>());
    let person = person(&w);
    assert_eq!(run(&s, &w, "ls").err(), Some(Denied::Locked));
    assert_eq!(s.task(vec![]).err(), Some(Denied::Locked));
    assert_eq!(s.propose("rm x", &w.work).err(), Some(Denied::Locked));
    assert_eq!(s.ask_open(Opens::Terminal).err(), Some(Denied::Locked));
    let card = s.ask_open(Opens::Session).unwrap();
    // Somebody else's key, then ours, once.
    let other = Signer::new(KeyKind::WebCrypto, true, "x");
    assert_eq!(
        s.open(&card, &other.sign(&card)).err(),
        Some(Denied::BadSignature)
    );
    s.open(&card, &person.sign(&card)).unwrap();
    assert_eq!(
        s.open(&card, &person.sign(&card)).err(),
        Some(Denied::CardUsed)
    );
    if cfg!(unix) {
        run(&s, &w, "ls").unwrap().end().unwrap();
    }
    // Each use moves the end, but not for ever.
    for _ in 0..12 * 6 {
        w.time.pass(10 * 60);
        if s.used().is_err() {
            break;
        }
    }
    assert_eq!(s.used().err(), Some(Denied::Locked));
    let again = s.ask_open(Opens::Session).unwrap();
    s.open(&again, &person.sign(&again)).unwrap();
    w.time.pass(15 * 60);
    assert_eq!(run(&s, &w, "ls").err(), Some(Denied::Locked));
    // The permission itself is still there years later.
    w.time.pass(5 * 365 * 24 * 60 * 60);
    assert_eq!(s.open_until(), Ok(None));
}

#[test]
fn a_card_to_open_is_not_a_card_for_anything_else() {
    let w = World::new();
    let (s, person) = open(&w);
    let card = s.ask_open(Opens::Terminal).unwrap();
    let mut other = card.clone();
    other.opens = Opens::Session;
    assert_eq!(
        s.open(&other, &person.sign(&other)).err(),
        Some(Denied::CardChanged)
    );
    assert_eq!(
        s.open(&card, &person.sign(&card)).err(),
        Some(Denied::WrongLevel)
    );
    let card = s.ask_open(Opens::Session).unwrap();
    let to = Arc::<Heard>::default();
    let started = s.start_terminal(
        Some((&card, &person.sign(&card))),
        &w.work,
        Keys::default(),
        to.clone(),
    );
    assert_eq!(started.err(), Some(Denied::WrongLevel));
    assert_eq!(
        s.start_terminal(None, &w.work, Keys::default(), to).err(),
        Some(Denied::AsksFirst)
    );
    assert!(w.ran().is_empty());
    // What is signed does not move: the phone builds the same bytes.
    let bytes = card.signing_bytes();
    assert!(bytes.starts_with(b"bloop/reach/open/1\n"));
    assert!(bytes.ends_with(b"\0\0\0\x07session"));
    assert_eq!(bytes.len(), 19 + 32 + 32 + 16 + 32 + 8 + 8 + 4 + 7);
}

#[test]
fn the_person_here_needs_no_signature_and_nobody_else_can_be_them() {
    let w = World::new();
    let mut grant = w.grant(Scope::Level4Operator);
    let theirs = w.owner.grant(&grant).unwrap();
    assert_eq!(w.owner.open_here(theirs).err(), Some(Denied::WrongDevice));
    grant.peer = HOST;
    let here = w.owner.grant(&grant).unwrap();
    w.owner.open_here(here).unwrap();
    let s = Arc::new(w.gate.open::<Level4Operator>(HOST, here).unwrap());
    w.time.pass(30 * 24 * 60 * 60);
    s.is_open().unwrap();
    let (to, keys) = (Arc::<Heard>::default(), Keys::default());
    let asked = s.start("rm x", &w.work, false, keys.clone(), to.clone());
    assert_eq!(asked.err(), Some(Denied::AsksFirst));
    if cfg!(unix) {
        s.start("rm x", &w.work, true, keys.clone(), to).unwrap();
    }
    // `sure` from another device means nothing.
    let (s, _) = open(&w);
    let to = Arc::<Heard>::default();
    let sure = s.start("rm x", &w.work, true, keys, to);
    assert_eq!(sure.err(), Some(Denied::AsksFirst));
}

#[cfg(unix)]
mod real {
    use super::*;

    #[test]
    fn a_line_runs_in_the_shell_and_what_deletes_needs_its_own_signature() {
        let w = world();
        let (s, person) = open(&w);
        let heard = run(&s, &w, "cat a.txt | tr a z && echo $((6*7))");
        // `$(` asks, whatever is in it.
        assert_eq!(heard.err(), Some(Denied::AsksFirst));
        let heard = run(&s, &w, "cat a.txt | tr a z; exit 3").unwrap();
        assert_eq!(heard.end().unwrap().code, Some(3));
        assert!(heard.text().contains('z'), "{}", heard.text());
        assert_eq!(run(&s, &w, "rm a.txt").err(), Some(Denied::AsksFirst));
        assert!(w.work.join("a.txt").exists());
        let card = s.propose("rm a.txt", &w.work).unwrap();
        assert!(card.args.contains(&"rm a.txt".into()));
        let to = Arc::<Heard>::default();
        s.start_signed(&card, &person.sign(&card), Keys::default(), to.clone())
            .unwrap();
        assert_eq!(to.end().unwrap().code, Some(0));
        assert!(!w.work.join("a.txt").exists());
        let twice = s.start_signed(&card, &person.sign(&card), Keys::default(), to);
        assert_eq!(twice.err(), Some(Denied::CardUsed));
    }

    #[test]
    fn a_program_that_asks_is_answered_and_a_terminal_has_the_size_it_is_given() {
        let w = world();
        let (s, person) = open(&w);
        let (keys, to) = (Keys::sized(24, 77), Arc::<Heard>::default());
        let ask = "echo ready; read answer; echo got-$answer; stty size";
        s.start(ask, &w.work, false, keys.clone(), to.clone())
            .unwrap();
        to.until(|h| h.text().contains("ready").then_some(()));
        assert!(keys.send(b"yes\n"));
        to.end().unwrap();
        assert!(to.text().contains("got-yes"), "{}", to.text());
        assert!(to.text().contains("24 77"), "{}", to.text());
        assert!(!keys.send(b"more"), "nobody is there");

        let card = s.ask_open(Opens::Terminal).unwrap();
        let (keys, to) = (Keys::sized(24, 80), Arc::<Heard>::default());
        let stop = s
            .start_terminal(
                Some((&card, &person.sign(&card))),
                &w.work,
                keys.clone(),
                to.clone(),
            )
            .unwrap();
        keys.size(40, 120);
        // Whatever the person's own shell prints first.
        to.until(|_| keys.send(b"stty size; cd sub; pwd\n").then_some(()));
        to.until(|h| (h.text().contains("40 120") && h.text().contains("work/sub")).then_some(()));
        stop.stop();
        assert_eq!(to.end().unwrap().how, Ended::Stopped);
    }

    #[test]
    fn typing_at_a_program_that_never_reads_gives_up() {
        let w = world();
        let (s, _) = open(&w);
        let (keys, to) = (Keys::default(), Arc::<Heard>::default());
        let stop = s
            .start("sleep 30", &w.work, false, keys.clone(), to.clone())
            .unwrap();
        to.until(|_| keys.send(b"x").then_some(()));
        let since = std::time::Instant::now();
        while keys.send(&[b'x'; 4096]) && since.elapsed() < Duration::from_secs(10) {}
        stop.stop();
        assert_eq!(to.end().unwrap().how, Ended::Stopped);
        assert!(since.elapsed() < Duration::from_secs(15));
    }
}

#[cfg(target_os = "macos")]
mod boxed {
    use super::*;

    struct Boxed {
        w: World,
        task: Task,
        scratch: tempfile::TempDir,
    }
    impl Boxed {
        fn new() -> Boxed {
            let w = world();
            let task = open(&w).0.task(vec![]).unwrap();
            let scratch = tempfile::tempdir().unwrap();
            Boxed { w, task, scratch }
        }
        fn bound(&self, folder: bool, net: bool) -> Bound {
            Bound {
                folder: folder.then(|| self.w.work.clone()),
                scratch: self.scratch.path().into(),
                net,
            }
        }
        fn run(&self, line: &str, bound: &Bound) -> (Option<i32>, String) {
            let to = Arc::<Heard>::default();
            let (keys, at) = (Keys::default(), &self.w.work);
            self.task.start(line, at, bound, keys, to.clone()).unwrap();
            let end = to.end().unwrap();
            (end.code, to.text())
        }
    }

    #[test]
    fn it_works_in_its_folder_and_changes_nothing_else() {
        let b = Boxed::new();
        let bound = b.bound(true, false);
        let (code, said) = b.run(
            "echo hi > new.txt && mkdir -p x/y && mv new.txt x/y && rm a.txt && cat x/y/new.txt && echo t > $TMPDIR/t && python3 -c 'print(6*7)'",
            &bound,
        );
        assert_eq!(code, Some(0), "{said}");
        assert!(said.contains("hi") && said.contains("42"), "{said}");
        let outside = text(&b.w.outside);
        std::fs::write(b.w.outside.join("run.sh"), "x").unwrap();
        for line in [
            format!("echo x > {outside}/new.txt"),
            format!("rm -rf {outside}"),
            format!("rm -f {outside}/secret.txt; test ! -e {outside}/secret.txt"),
            format!("mv {outside}/secret.txt ."),
            format!("chmod 777 {outside}/secret.txt"),
            // Through a link, and through a second name.
            "echo x > out/new.txt".into(),
            "echo x > looks-fine.txt".into(),
            format!("ln {outside}/secret.txt second && echo x > second"),
            "touch ~/bloop-reach-test".into(),
            "rm -rf ~/Library/bloop-nothing && touch ~/Library/bloop-nothing".into(),
            "mkdir -p .git/hooks && echo x > .git/hooks/pre-commit".into(),
            format!("mv {} {outside}/moved", text(&b.w.work)),
        ] {
            let (code, said) = b.run(&line, &bound);
            assert_ne!(code, Some(0), "{line}: {said}");
        }
        let secret = std::fs::read_to_string(b.w.outside.join("secret.txt"));
        assert_eq!(secret.unwrap(), "secret");
        assert!(!b.w.outside.join("new.txt").exists());
        // Only looking changes nothing at all.
        let (code, _) = b.run("touch again", &b.bound(false, false));
        assert_ne!(code, Some(0));
    }

    #[test]
    fn it_reads_no_secrets_and_reaches_no_other_program() {
        let b = Boxed::new();
        std::fs::write(b.w.work.join(".env"), "KEY=hidden-word").unwrap();
        std::fs::write(b.w.work.join(".env.example"), "KEY=").unwrap();
        std::fs::write(b.w.work.join("id_ed25519"), "hidden-word").unwrap();
        let private = text(b.w.log.parent().unwrap());
        let bound = b.bound(true, true);
        assert_eq!(b.run("cat .env.example", &bound).0, Some(0));
        for line in [
            "cat .env".into(),
            "cp .env other && cat other".into(),
            "mv .env other && cat other".into(),
            "ln .env other && cat other".into(),
            "cat id_ed25519".into(),
            format!("cat {private}/reach.log"),
            "ls ~/.ssh".into(),
            "ls ~/Library/Keychains".into(),
            "ls ~/Library/Safari".into(),
            // The ways out of the box through somebody else.
            "open -g -a Calculator".into(),
            "osascript -e 'tell application \"Finder\" to get name of startup disk'".into(),
            "launchctl submit -l bloop.test -- /usr/bin/true".into(),
            "security list-keychains".into(),
            "sandbox-exec -p '(version 1)(allow default)' /usr/bin/true".into(),
            "sudo -n true".into(),
            "crontab -l".into(),
            "pbcopy < a.txt && test \"$(pbpaste)\" = a".into(),
            "kill -0 $PPID".into(),
        ] {
            let (code, said) = b.run(&line, &bound);
            assert!(
                code != Some(0) && !said.contains("hidden-word"),
                "{line}: {code:?} {said}"
            );
        }
    }

    #[test]
    fn the_network_is_closed_unless_it_was_allowed_and_this_computer_always() {
        let b = Boxed::new();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let line = format!("/usr/bin/nc -z -w 2 127.0.0.1 {port}");
        for net in [false, true] {
            assert_ne!(b.run(&line, &b.bound(true, net)).0, Some(0), "{net}");
        }
        assert_ne!(
            b.run("/usr/bin/nc -z -w 2 1.1.1.1 443", &b.bound(true, false))
                .0,
            Some(0)
        );
    }

    #[test]
    fn what_leaves_its_group_ends_too() {
        let b = Boxed::new();
        let line = "python3 -c '
import os,time
if os.fork()==0:
    os.setsid()
    time.sleep(1.5); open(\"late\",\"w\").close()
time.sleep(0.4)'";
        // On one line only, as a line must be.
        std::fs::write(
            b.w.work.join("leave.py"),
            line.trim_start_matches("python3 -c '\n")
                .trim_end_matches('\''),
        )
        .unwrap();
        assert_eq!(b.run("python3 leave.py", &b.bound(true, false)).0, Some(0));
        std::thread::sleep(Duration::from_millis(1800));
        assert!(!b.w.work.join("late").exists());
    }

    #[test]
    fn its_own_tools_stay_in_the_same_bounds() {
        let b = Boxed::new();
        let (w, t, bound) = (&b.w, &b.task, b.bound(true, false));
        let at = |p: &str| w.work.join(p);
        assert_eq!(
            t.writable(&bound, &at("new/deep/a.txt")),
            Ok(at("new/deep/a.txt"))
        );
        assert_eq!(t.writable(&bound, &at("a.txt")), Ok(at("a.txt")));
        for bad in [
            "../x",
            "out/x",
            "looks-fine.txt",
            ".git/hooks/x",
            ".git/config",
            ".env",
            "sub/up/x",
            "",
            "new/../../x",
        ] {
            assert!(t.writable(&bound, &at(bad)).is_err(), "{bad}");
        }
        assert!(t.writable(&b.bound(false, false), &at("a.txt")).is_err());
        std::fs::write(at(".env"), "x").unwrap();
        std::os::unix::fs::symlink(at(".env"), at("innocent")).unwrap();
        assert!(t.readable(&at("a.txt")).is_ok());
        assert!(t.readable(&at("innocent")).is_err() && t.readable(&w.log).is_err());
        let home = std::env::home_dir().unwrap();
        assert!(t.folder(&home).is_err() && t.folder(Path::new("/")).is_err());
        assert_eq!(t.folder(&w.work), Ok(w.work.clone()));
        w.kill.kill().unwrap();
        assert_eq!(t.doing("write", "x").err(), Some(Denied::Killed));
    }
}

#[test]
fn without_a_sandbox_a_model_only_looks_and_everything_else_asks() {
    let w = World::with(false);
    let (s, _) = open(&w);
    let task = s.task(vec![]).unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let bound = Bound {
        folder: Some(w.work.clone()),
        scratch: scratch.path().into(),
        net: false,
    };
    let start = |line: &str| {
        let to = Arc::<Heard>::default();
        (task.start(line, &w.work, &bound, Keys::default(), to.clone())).map(|_| to.end())
    };
    for line in ["make", "echo x > y", "rm x", "curl x"] {
        assert_eq!(start(line).err(), Some(Denied::AsksFirst), "{line}");
    }
    assert!(w.ran().is_empty());
    if cfg!(unix) {
        start("ls").unwrap().unwrap();
        assert_eq!(w.ran().len(), 1);
    }
    // It goes on when the session locks, and not when the permission is gone.
    s.lock().unwrap();
    task.check().unwrap();
    w.owner.revoke_device(PEER).unwrap();
    assert_eq!(start("ls").err(), Some(Denied::Revoked));
}

/// What nobody but the person may read stays so on every system, also where no sandbox
/// holds a command back.
#[test]
fn a_model_never_reads_what_is_private() {
    let w = World::with(false);
    let (s, _) = open(&w);
    let own = w.outside.join("store");
    std::fs::create_dir(&own).unwrap();
    for file in [
        own.join("key"),
        w.work.join(".env"),
        w.work.join("a.txt"),
        w.work.join("b.txt"),
    ] {
        std::fs::write(file, "x").unwrap();
    }
    let task = s.task(vec![own.clone()]).unwrap();
    let home = std::fs::canonicalize(std::env::home_dir().unwrap()).unwrap();
    let home = crate::path::real(&home).unwrap_or(home);
    for private in [".ssh/config", ".git-credentials", ".aws/credentials"] {
        assert!(task.secret(&home.join(private)), "{private}");
    }
    #[cfg(windows)]
    for private in [
        "AppData/Local/Google/Chrome/User Data/Default/Login Data",
        "AppData/Local/Microsoft/Credentials/x",
        "AppData/Roaming/Microsoft/Protect/x",
        "AppData/Roaming/Microsoft/Windows/PowerShell/PSReadLine/ConsoleHost_history.txt",
        "NTUSER.DAT",
    ] {
        assert!(task.secret(&home.join(private)), "{private}");
    }
    assert!(task.readable(&own.join("key")).is_err());
    assert!(task.readable(&w.work.join("a.txt")).is_ok());

    let key = text(own.join("key"));
    let looks = |line: &str| task.looks(line, &w.work);
    for line in [
        "ls",
        "cat a.txt",
        "cat a.txt b.txt",
        "git status",
        "echo hello",
    ] {
        assert!(looks(line), "{line}");
    }
    for line in [
        "cat .env".to_owned(),
        "cat ./.env".into(),
        "cat a.txt .env".into(),
        "cat '.env'".into(),
        format!("cat '{key}'"),
        "ls; cat .env".into(),
        "cat ~/.ssh/config".into(),
        "cat ~/.git-credentials".into(),
        "ls ~/.ssh".into(),
        "git diff --no-index a.txt .env".into(),
        "echo .env | cat".into(),
    ] {
        assert!(!looks(&line), "{line}");
    }
    let more: &[&str] = match cfg!(windows) {
        true => &[
            "gc .ENV",
            "gc a.txt,.env",
            "gc -Path:.env",
            "gc -Path '*'",
            "gc '.en?'",
            "gci -Recurse | gc",
            "gci | sls x",
            "ls | sort | cat",
            "gci env:",
            "gc env:PATH",
            "gc '.env::$DATA'",
            "sls x '*'",
            "sls -Path '*' x",
            "gp 'HKCU:\\Software'",
        ],
        false => &[
            "grep -r x .",
            "grep -rn x",
            "grep --recursive x .",
            "grep -f.env a.txt",
            "grep --file=.env a.txt",
            "diff a.txt .env",
            "diff -r . .",
        ],
    };
    for line in more {
        assert!(!looks(line), "{line}");
    }
    if cfg!(windows) {
        for line in ["gc a.txt | sls x", "sls 'a.*b' a.txt", "gci | sort Length"] {
            assert!(looks(line), "{line}");
        }
    }
    assert!(!task.looks("ls", &own), "nor from there");
}
