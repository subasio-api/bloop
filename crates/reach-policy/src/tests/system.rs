//! With real programs: what the system does with an allowed job.
use super::*;
use crate::path::Program;
use crate::run::{MOST_OUTPUT, System, run_for};
use std::time::Instant;

fn real_world() -> World {
    World::running(Box::new(System), Arc::default(), true)
}
fn signed(w: &World, program: &str, args: &[&str]) -> Result<RunOutput, Denied> {
    let person = Signer::new(KeyKind::WebCrypto, true, "x");
    let _ = w.owner.remove_approver(KeyKind::WebCrypto, b"x");
    w.owner.add_approver(person.public()).unwrap();
    let s = w.open::<Level2SignedActionCards>();
    let card = s.propose(&Action {
        program: program.into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        cwd: text(&w.work),
    })?;
    s.run_signed(&card, &person.sign(&card))
}

#[test]
fn a_signed_action_gets_its_words_and_no_shell_and_none_of_our_environment() {
    let w = real_world();
    let words = [
        "$(touch made)",
        "; touch made",
        "`touch made`",
        "*",
        "> made",
    ];
    // The shell here is the program that was signed for. It prints its words.
    let print = ["-c", "printf '%s\\n' \"$@\"", "sh"];
    let ran = signed(&w, "/bin/sh", &[&print[..], &words].concat()).unwrap();
    assert_eq!(
        String::from_utf8(ran.stdout).unwrap(),
        words.join("\n") + "\n"
    );
    assert!(!w.work.join("made").exists());
    let ran = signed(&w, "/bin/sh", &["-c", "env"]).unwrap();
    assert_eq!(ran.code, Some(0));
    // Ours, then what the shell and the Mac add themselves.
    let known = [
        "PATH",
        "LC_ALL",
        "HOME",
        "TMPDIR",
        "PWD",
        "OLDPWD",
        "SHLVL",
        "_",
        "__CF_USER_TEXT_ENCODING",
    ];
    for line in String::from_utf8(ran.stdout).unwrap().lines() {
        assert!(known.contains(&line.split('=').next().unwrap()), "{line}");
    }
}

#[test]
fn the_kill_switch_ends_a_program_and_what_it_started() {
    let w = real_world();
    let kill = w.kill.clone();
    let mark = w.work.join("started");
    std::thread::scope(|scope| {
        let running = scope.spawn(|| {
            // The second one would write after the first is gone.
            let script = "(sleep 2; echo late > late) & echo > started; sleep 60";
            signed(&w, "/bin/sh", &["-c", script])
        });
        let wait = Instant::now();
        while !mark.exists() {
            assert!(wait.elapsed() < Duration::from_secs(20) && !running.is_finished());
            std::thread::sleep(Duration::from_millis(5));
        }
        let killed = Instant::now();
        kill.kill().unwrap();
        assert_eq!(running.join().unwrap().unwrap().how, Ended::Stopped);
        assert!(killed.elapsed() < Duration::from_secs(2));
    });
    std::thread::sleep(Duration::from_millis(2500));
    assert!(!w.work.join("late").exists());
}

#[test]
fn a_program_that_runs_or_writes_without_end_is_cut() {
    let w = real_world();
    let job = |program: &str, args: &[&str]| Job {
        program: Program::read(Path::new(program)).unwrap(),
        args: args.iter().map(|a| a.to_string()).collect(),
        cwd: w.work.clone(),
        bounds: Bounds::None,
        typed: false,
    };
    let limit = Duration::from_millis(300);
    let ran = run_for(
        &job(
            "/bin/sh",
            &["-c", "x=$(printf %4000s y); while :; do echo \"$x\"; done"],
        ),
        &|| false,
        limit,
    )
    .unwrap();
    assert_eq!((ran.how, ran.code, ran.cut), (Ended::Late, None, true));
    assert_eq!(ran.stdout.len(), MOST_OUTPUT);
    // Stopped before it could begin.
    let ran = run_for(&job("/bin/sh", &["-c", "sleep 60"]), &|| true, limit).unwrap();
    assert_eq!(ran.how, Ended::Stopped);
}

/// Starts a shell with these words, signed for, as a live program.
fn live(w: &World, script: &str) -> (Arc<Heard>, Stop) {
    let person = Signer::new(KeyKind::WebCrypto, true, "x");
    let _ = w.owner.remove_approver(KeyKind::WebCrypto, b"x");
    w.owner.add_approver(person.public()).unwrap();
    let s = Arc::new(w.open::<Level2SignedActionCards>());
    let card = s.propose(&Action {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), script.into()],
        cwd: text(&w.work),
    });
    let (card, heard) = (card.unwrap(), Arc::<Heard>::default());
    let stop = s.start_signed(&card, &person.sign(&card), heard.clone());
    (heard, stop.unwrap())
}

#[test]
fn a_live_program_is_heard_while_it_runs_and_cannot_be_typed_into() {
    let w = real_world();
    let go = w.work.join("go");
    let script = "test -t 1 && echo terminal; cat; while [ ! -e go ]; do sleep 0.05; done; exit 3";
    let (heard, _) = live(&w, script);
    // `cat` finds an end and not a keyboard.
    heard.until(|h| h.text().contains("terminal").then_some(()));
    assert!(heard.end.lock().unwrap().is_none());
    std::fs::write(go, "").unwrap();
    let end = heard.end().unwrap();
    assert_eq!((end.how, end.code), (Ended::Itself, Some(3)));
}

#[test]
fn nothing_a_live_program_wrote_last_is_lost() {
    let w = real_world();
    for _ in 0..10 {
        let (heard, _) = live(&w, "seq 1 20000; echo the end");
        assert_eq!(heard.end().unwrap().code, Some(0));
        let text = heard.text();
        assert_eq!(text.lines().count(), 20_001);
        assert!(
            text.ends_with("the end\r\n"),
            "{:?}",
            text.get(text.len() - 40..)
        );
    }
}

#[test]
fn a_live_program_ends_by_its_stop_its_lease_and_the_kill_switch() {
    let script = "(sleep 2; echo late > late) & echo started; sleep 60";
    let ends: [fn(&World, &Stop); 3] = [
        |_, stop| stop.stop(),
        |w, _| w.owner.revoke_device(PEER).unwrap(),
        |w, _| w.kill.kill().unwrap(),
    ];
    for end in ends {
        let w = real_world();
        let (heard, stop) = live(&w, script);
        heard.until(|h| h.text().contains("started").then_some(()));
        let since = Instant::now();
        end(&w, &stop);
        assert_eq!(heard.end().unwrap().how, Ended::Stopped);
        assert!(since.elapsed() < Duration::from_secs(1), "{since:?}");
        std::thread::sleep(Duration::from_millis(2300));
        assert!(!w.work.join("late").exists());
        audit::verify(&w.log, None).unwrap();
    }
}

/// The sandbox by itself, given programs that the rules would never let in.
#[cfg(target_os = "macos")]
mod sandbox {
    use super::*;

    fn boxed(w: &World, program: &str, args: &[&str]) -> RunOutput {
        let job = Job {
            program: Program::read(Path::new(program)).unwrap(),
            args: args.iter().map(|a| a.to_string()).collect(),
            cwd: w.work.clone(),
            bounds: Bounds::Reads(vec![w.work.clone()]),
            typed: false,
        };
        run_for(&job, &|| false, Duration::from_secs(20)).unwrap()
    }

    #[test]
    fn level_1_reads_its_folders_for_real() {
        let w = real_world();
        let mut grant = w.grant(Scope::Level1SandboxedOperator);
        let rule = |program: &str| ProgramRule {
            program: program.into(),
            args: vec![],
            more_paths: true,
        };
        grant.programs = vec![rule("/bin/cat"), rule("/bin/ls"), rule("/usr/bin/wc")];
        let lease = w.owner.grant(&grant).unwrap();
        let s = w.gate.open::<Level1SandboxedOperator>(PEER, lease).unwrap();
        for (program, path, says) in [
            ("/bin/cat", "a.txt", "a"),
            ("/bin/cat", "inside/b.txt", "b"),
            ("/bin/ls", "sub", "b.txt\nup\n"),
        ] {
            let mut ask = w.ask("", &[path]);
            ask.program = program.into();
            let Ok(Outcome::Ran(ran)) = s.run(&ask) else {
                panic!("{program}")
            };
            let error = String::from_utf8_lossy(&ran.stderr);
            assert_eq!(String::from_utf8_lossy(&ran.stdout), says, "{error}");
        }
    }

    #[test]
    fn nothing_leaves_the_sandbox() {
        let w = real_world();
        let secret = text(w.outside.join("secret.txt"));
        for path in [
            &secret,
            "out/secret.txt",
            "/etc/passwd",
            "/private/etc/hosts",
        ] {
            let ran = boxed(&w, "/bin/cat", &[path]);
            assert!(ran.stdout.is_empty() && ran.code != Some(0), "{path}");
        }
        // Outside the sandbox each of these works, so it is the sandbox.
        let made = w.work.join("made");
        for (program, args) in [
            ("/usr/bin/touch", vec![text(&made)]),
            ("/bin/cp", vec![text(w.work.join("a.txt")), text(&made)]),
            (
                "/bin/zsh",
                vec!["-c".into(), format!("echo x > {}", text(&made))],
            ),
            (
                "/bin/bash",
                vec!["-c".into(), format!("echo x > {}", text(&made))],
            ),
        ] {
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            boxed(&w, program, &args);
            assert!(!made.exists(), "{program}");
            signed(&w, program, &args).unwrap();
            assert!(made.exists(), "{program}");
            std::fs::remove_file(&made).unwrap();
        }
        // A shell in there lives, but starts nothing: no copy, no program.
        let alive = boxed(&w, "/bin/bash", &["-c", "echo alive"]);
        assert_eq!(alive.stdout, b"alive\n");
        for script in [
            "/bin/echo x",
            "(echo x)",
            "exec /bin/echo x",
            "echo $(echo x)",
        ] {
            let ran = boxed(&w, "/bin/bash", &["-c", script]);
            assert!(!ran.stdout.contains(&b'x'), "{script}");
        }
    }

    #[test]
    fn no_network_in_the_sandbox() {
        let w = real_world();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port().to_string();
        let call = ["-z", "-w", "2", "127.0.0.1", &port];
        let ran = boxed(&w, "/usr/bin/nc", &call);
        assert_ne!(ran.code, Some(0));
        assert!(listener.accept().is_err());
        assert_eq!(signed(&w, "/usr/bin/nc", &call).unwrap().code, Some(0));
        assert!(listener.accept().is_ok());
    }
}
