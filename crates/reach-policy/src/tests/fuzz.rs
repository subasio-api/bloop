//! The gate: a program that may say anything, and says it cleverly.
//!
//! It controls every word it sends, sees every card and every approval, and may
//! repeat, mix and change them. It does not have the person's keys. Whatever it
//! does, only listed or signed things may run. Each test also counts what was
//! let through, because a gate that refuses everything proves nothing.
use super::*;
use proptest::{
    prelude::*,
    sample::{Index, select},
    test_runner::{Config, TestCaseResult, TestRunner},
};
use std::{cell::Cell, collections::HashSet};

fn many<S: Strategy>(cases: u32, input: S, test: impl Fn(S::Value) -> TestCaseResult) {
    let config = Config {
        cases,
        failure_persistence: None,
        ..Config::default()
    };
    if let Err(error) = TestRunner::new(config).run(&input, test) {
        panic!("{error}");
    }
}

/// Pieces that matter to shells, file systems, option parsers and eyes.
const PIECES: &[&str] = &[
    "/",
    "..",
    "../",
    "./",
    ".",
    "//",
    "\\",
    "..\\",
    "~",
    "~/",
    "a.txt",
    "sub",
    "sub/b.txt",
    "out",
    "out/secret.txt",
    "looks-fine.txt",
    "sub/up",
    "loop",
    "inside",
    "inside/b.txt",
    "root",
    "root/etc/passwd",
    "secret.txt",
    "../work-outside/secret.txt",
    "-l",
    "--",
    "-",
    "-rf",
    "on",
    "off",
    "status",
    "push",
    ";",
    "&&",
    "||",
    "|",
    "&",
    "$(id)",
    "`id`",
    "${HOME}",
    "$HOME",
    ">",
    "<",
    "*",
    "?",
    "[a]",
    "{a,b}",
    "'",
    "\"",
    " ",
    "\n",
    "\r",
    "\t",
    "\0",
    "\u{1b}[2K",
    "%2e%2e/",
    "%00",
    "\u{202e}",
    "\u{200b}",
    "\u{feff}",
    "\u{a0}",
    "\u{ff0f}",
    "\u{ff0e}\u{ff0e}",
    "\u{2215}",
    "\u{2024}\u{2024}/",
    "\u{430}.txt",
    "\u{2010}l",
    "a\u{301}",
    "\u{e9}",
    "C:\\",
    "\\\\?\\",
    "NUL",
    "a.txt:stream",
    "file:///etc/passwd",
    "--exec=sh",
    "@a.txt",
    "",
];

fn piece() -> impl Strategy<Value = String> {
    prop_oneof![
        6 => select(PIECES).prop_map(String::from),
        1 => any::<String>(),
    ]
}

/// Hostile text, often near something real.
fn words(real: Vec<String>) -> impl Strategy<Value = String> {
    let real = select(real);
    prop_oneof![
        5 => real.clone(),
        3 => (real.clone(), piece()).prop_map(|(r, p)| r + &p),
        2 => (real.clone(), piece()).prop_map(|(r, p)| format!("{r}/{p}")),
        1 => (piece(), real.clone()).prop_map(|(p, r)| p + &r),
        1 => (real, any::<Index>(), any::<char>()).prop_map(|(r, at, c)| {
            // One letter changed for any other.
            let mut letters: Vec<char> = r.chars().collect();
            if !letters.is_empty() {
                let at = at.index(letters.len());
                letters[at] = c;
            }
            letters.into_iter().collect()
        }),
        3 => prop::collection::vec(piece(), 0..5).prop_map(|p| p.concat()),
    ]
}

fn action(w: &World) -> impl Strategy<Value = Action> + use<> {
    let names = ["tool", "tool", "tool", "git", "script", "other"];
    let programs = names.map(|n| text(w.program(n))).to_vec();
    let args = [
        "-l",
        "on",
        "status",
        "a.txt",
        "sub/b.txt",
        "sub",
        "inside/b.txt",
    ];
    let mut args: Vec<String> = args.map(String::from).to_vec();
    args.push(text(w.work.join("a.txt")));
    args.push(text(w.outside.join("secret.txt")));
    let folders = vec![
        text(&w.work),
        text(&w.work),
        text(w.work.join("sub")),
        text(&w.outside),
    ];
    let one_of = |real: Vec<String>| prop_oneof![8 => select(real.clone()), 1 => words(real)];
    // Options first, as a clever program would, so that enough gets through.
    let shaped = (
        one_of(vec!["-l".into()]),
        prop::collection::vec(one_of(args.clone()), 0..3),
    )
        .prop_map(|(first, mut rest)| {
            rest.insert(0, first);
            rest
        });
    let alone = select(vec!["on", "off", "status"]).prop_map(|a| vec![a.into()]);
    let args = prop_oneof![4 => shaped, 1 => alone, 2 => prop::collection::vec(words(args), 0..4)];
    (one_of(programs), args, one_of(folders)).prop_map(|(program, args, cwd)| Action {
        program,
        args,
        cwd,
    })
}

/// Written apart from the code it checks: what may run at Level 1.
fn listed(w: &World, program: &Path, args: &[String], cwd: &Path) -> bool {
    let inside = |path: &str| {
        let path = Path::new(path);
        // Already real: following links again changes nothing.
        path.is_absolute() && path::real(path).is_ok_and(|p| p == path) && path.starts_with(&w.work)
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let fits = if program == w.program("tool") {
        match args[..] {
            ["on" | "off"] => true,
            ["-l", ref paths @ ..] => paths.iter().all(|p| inside(p)),
            _ => false,
        }
    } else if program == w.program("git") {
        args == ["status"]
    } else {
        program == w.program("script") && args.iter().all(|p| inside(p))
    };
    fits && inside(&text(cwd)) && cwd.is_dir()
}

fn hostile_requests_never_run_anything_that_is_not_listed(cases: u32) {
    let w = World::new();
    let (ran, to_sign, refused) = (Cell::new(0), Cell::new(0), Cell::new(0));
    let up = |c: &Cell<u32>| c.set(c.get() + 1);
    many(cases, prop::collection::vec(action(&w), 1..12), |asked| {
        let s = w.open::<Level1SandboxedOperator>();
        for ask in asked {
            let result = s.run(&ask);
            let jobs = w.ran();
            match result {
                Ok(Outcome::Ran(_)) => {
                    up(&ran);
                    prop_assert_eq!(jobs.len(), 1);
                    let job = &jobs[0];
                    prop_assert_eq!(&job.program.path, &w.program("tool"), "started code");
                    prop_assert_eq!(&job.bounds, &Bounds::Reads(vec![w.work.clone()]));
                    prop_assert!(
                        listed(&w, &job.program.path, &job.args, &job.cwd),
                        "{job:?}"
                    );
                }
                Ok(Outcome::NeedsApproval(card)) => {
                    up(&to_sign);
                    prop_assert!(jobs.is_empty());
                    let (program, cwd) = (Path::new(&card.program), Path::new(&card.cwd));
                    prop_assert!(program != w.program("tool"));
                    prop_assert!(listed(&w, program, &card.args, cwd), "{card:?}");
                }
                Err(_) => {
                    up(&refused);
                    prop_assert!(jobs.is_empty());
                }
            }
        }
        w.owner.revoke_device(PEER).unwrap();
        Ok(())
    });
    let counts = (ran.get(), to_sign.get(), refused.get());
    assert!(
        counts.0 > 200 && counts.1 > 50 && counts.2 > 1000,
        "{counts:?}"
    );
    w.events();
}

/// What the attacker does next. The numbers choose among what it has seen.
#[derive(Clone, Debug)]
enum Step {
    Propose(Action),
    /// The person approves a card, honestly, with one of their keys.
    PersonSigns(Index, Index),
    /// Hands in an approval as it was given, perhaps again.
    Submit(Index),
    /// Puts an approval to another card.
    Mix(Index, Index),
    /// Changes one thing in the card, keeping the approval.
    ChangeCard(Index, u8, String),
    /// Changes one thing in the approval, keeping the card.
    ChangeApproval(Index, u8, Index, u8),
    /// Signs with a key of its own, under the name of the person's.
    Forge(Index, Index),
    /// Hands it to its other session.
    OtherSession(Index),
    Wait(u64),
}

fn step(w: &World) -> impl Strategy<Value = Step> + use<> {
    let i = any::<Index>;
    prop_oneof![
        4 => action(w).prop_map(Step::Propose),
        2 => Just(Step::Propose(w.ask("other", &["-c", "id; true"]))),
        4 => (i(), i()).prop_map(|(a, b)| Step::PersonSigns(a, b)),
        4 => i().prop_map(Step::Submit),
        2 => (i(), i()).prop_map(|(a, b)| Step::Mix(a, b)),
        4 => (i(), 0u8..10, piece()).prop_map(|(a, b, c)| Step::ChangeCard(a, b, c)),
        4 => (i(), 0u8..5, i(), 0u8..8).prop_map(|(a, b, c, d)| Step::ChangeApproval(a, b, c, d)),
        2 => (i(), i()).prop_map(|(a, b)| Step::Forge(a, b)),
        1 => i().prop_map(Step::OtherSession),
        1 => (0u64..200).prop_map(Step::Wait),
    ]
}

pub(super) fn change_card(card: &mut ActionCard, what: u8, with: &str) {
    let first = |id: &mut [u8]| id[0] ^= 1 + with.len() as u8 % 100;
    match what {
        0 => card.program.push_str(with),
        1 => card.args.push(with.into()),
        2 => card.args = vec![card.args.join(" ")],
        3 => card.args.iter_mut().for_each(|a| a.push_str(with)),
        4 => card.cwd = format!("{}/{with}", card.cwd),
        5 => first(&mut card.nonce.0),
        6 => first(&mut card.program_hash.0),
        7 => card.expires_at += 1 + with.len() as u64,
        8 => first(&mut card.lease.0),
        _ => std::mem::swap(&mut card.peer, &mut card.host),
    }
}

fn change_approval(approval: &mut Approval, what: u8, at: Index, bit: u8) {
    let flip = |bytes: &mut Vec<u8>| match bytes.is_empty() {
        true => bytes.push(0),
        false => {
            let at = at.index(bytes.len());
            bytes[at] ^= 1 << bit;
        }
    };
    match approval {
        Approval::Computer { id, signature } => match what {
            0 => flip(id),
            3 => signature.truncate(at.index(signature.len())),
            _ => flip(signature),
        },
        Approval::Passkey {
            id,
            client_data,
            authenticator_data,
            signature,
        } => match what {
            0 => flip(id),
            1 => flip(client_data),
            2 => flip(authenticator_data),
            3 => signature.truncate(at.index(signature.len())),
            _ => flip(signature),
        },
        Approval::WebCrypto {
            id,
            origin,
            signature,
        } => match what {
            0 => flip(id),
            1 => *origin = origin.replace("https", "http"),
            2 => origin.push('/'),
            3 => signature.truncate(at.index(signature.len())),
            _ => flip(signature),
        },
    }
}

fn a_hostile_device_cannot_run_what_the_person_did_not_sign(cases: u32) {
    let w = World::new();
    let people = Signer::all();
    let forgers = Signer::all();
    for person in &people {
        w.owner.add_approver(person.public()).unwrap();
    }
    let (ran, refused) = (Cell::new(0), Cell::new(0));
    many(cases, prop::collection::vec(step(&w), 1..50), |steps| {
        let (s, other) = (
            w.open::<Level2SignedActionCards>(),
            w.open::<Level2SignedActionCards>(),
        );
        let mut cards: Vec<ActionCard> = vec![];
        let mut signed: Vec<(ActionCard, Approval)> = vec![];
        let mut used = HashSet::new();
        for step in steps {
            let mut session = &s;
            let (card, approval) = match step {
                Step::Propose(ask) => {
                    if let Ok(card) = s.propose(&ask) {
                        // Shown to the person as it will run.
                        prop_assert_eq!(&card.args, &ask.args);
                        let hidden = |a: &String| a.chars().any(char::is_control);
                        prop_assert!(!card.args.iter().any(hidden));
                        prop_assert!(Path::new(&card.cwd).starts_with(&w.work));
                        cards.push(card);
                    }
                    prop_assert!(w.ran().is_empty());
                    continue;
                }
                Step::Wait(seconds) => {
                    w.time.pass(seconds);
                    continue;
                }
                _ if cards.is_empty() => continue,
                Step::PersonSigns(card, key) => {
                    let card = card.get(&cards).clone();
                    let approval = key.get(&people).sign(&card);
                    signed.push((card, approval));
                    continue;
                }
                Step::Forge(card, key) => {
                    let card = card.get(&cards).clone();
                    let approval = key.get(&forgers).sign(&card);
                    (card, approval)
                }
                _ if signed.is_empty() => continue,
                Step::Submit(i) => i.get(&signed).clone(),
                Step::Mix(card, i) => (card.get(&cards).clone(), i.get(&signed).1.clone()),
                Step::ChangeCard(i, what, with) => {
                    let (mut card, approval) = i.get(&signed).clone();
                    change_card(&mut card, what, &with);
                    (card, approval)
                }
                Step::ChangeApproval(i, what, at, bit) => {
                    let (card, mut approval) = i.get(&signed).clone();
                    change_approval(&mut approval, what, at, bit);
                    (card, approval)
                }
                Step::OtherSession(i) => {
                    session = &other;
                    i.get(&signed).clone()
                }
            };
            // The whole rule: this card, as made; this approval, as given; here;
            // in time; once.
            let good = std::ptr::eq(session, &s)
                && signed.contains(&(card.clone(), approval.clone()))
                && w.time.wall.load(SeqCst) < card.expires_at
                && !used.contains(&card.nonce)
                && s.check().is_ok();
            let result = session.run_signed(&card, &approval);
            let jobs = w.ran();
            prop_assert_eq!(result.is_ok(), good, "{:?} {:?}", result, card);
            prop_assert_eq!(jobs.len(), good as usize);
            if good {
                ran.set(ran.get() + 1);
                used.insert(card.nonce);
                let job = &jobs[0];
                prop_assert_eq!(text(&job.program.path), card.program);
                prop_assert_eq!(job.program.hash, card.program_hash);
                prop_assert_eq!(&job.args, &card.args);
                prop_assert_eq!(text(&job.cwd), card.cwd);
            } else {
                refused.set(refused.get() + 1);
            }
        }
        w.owner.revoke_device(PEER).unwrap();
        Ok(())
    });
    let counts = (ran.get(), refused.get());
    assert!(counts.0 > 100 && counts.1 > 500, "{counts:?}");
    w.events();
}

/// Not by chance: every bit of every part of every kind of approval.
#[test]
fn no_single_bit_of_an_approval_can_change() {
    let w = World::new();
    let s = w.open::<Level2SignedActionCards>();
    let mut tried = 0;
    let mut approvers = vec![];
    for person in Signer::all() {
        approvers.push(crate::approval::Approver::new(person.public()).unwrap());
        let card = s.propose(&w.ask("other", &["x"])).unwrap();
        let good = person.sign(&card);
        let mut check = |approval: &Approval| {
            tried += 1;
            crate::approval::verify(&mut approvers, &card, approval).is_ok()
        };
        assert!(check(&good));
        for part in 0..4 {
            for bit in 0.. {
                let mut changed = good.clone();
                let bytes = match (&mut changed, part) {
                    (Approval::Passkey { id, .. } | Approval::WebCrypto { id, .. }, 0) => id,
                    (
                        Approval::Passkey { signature, .. } | Approval::WebCrypto { signature, .. },
                        1,
                    ) => signature,
                    (Approval::Passkey { client_data, .. }, 2) => client_data,
                    (
                        Approval::Passkey {
                            authenticator_data, ..
                        },
                        3,
                    ) => authenticator_data,
                    _ => break,
                };
                let Some(byte) = bytes.get_mut(bit / 8) else {
                    break;
                };
                *byte ^= 1 << (bit % 8);
                assert!(!check(&changed), "part {part} bit {bit}");
            }
        }
    }
    assert!(tried > 5000, "{tried}");
}

/// Two cards never look the same to the key that signs them.
#[test]
fn different_cards_are_never_signed_as_the_same_bytes() {
    let list = || prop::collection::vec(piece(), 0..5);
    let input = (list(), list(), piece(), piece(), piece(), piece());
    many(
        5000,
        input,
        |(args1, args2, program1, program2, cwd1, cwd2)| {
            let card = |program: &str, args: &[String], cwd: &str| ActionCard {
                host: HOST,
                peer: PEER,
                lease: Id([1; 16]),
                nonce: Id([2; 32]),
                made_at: START,
                expires_at: START,
                program: program.into(),
                program_hash: Id([3; 32]),
                args: args.into(),
                cwd: cwd.into(),
            };
            let one = card(&program1, &args1, &cwd1);
            let same_words = card(&program1, &[args1.concat()], &cwd1);
            for two in [
                card(&program2, &args2, &cwd2),
                card(&cwd1, &args1, &program1),
                same_words,
            ] {
                prop_assert_eq!(one == two, one.signing_bytes() == two.signing_bytes());
                prop_assert_eq!(one == two, one.shown() == two.shown());
            }
            // The same letters, divided in another way.
            if let [first, second, ..] = &args1[..]
                && let Some(letter) = second.chars().next()
            {
                let mut args = args1.clone();
                args[0] = format!("{first}{letter}");
                args[1] = second[letter.len_utf8()..].into();
                let two = card(&program1, &args, &cwd1);
                prop_assert_ne!(one.signing_bytes(), two.signing_bytes());
            }
            for what in 0..10 {
                let mut two = one.clone();
                change_card(&mut two, what, &program2);
                prop_assert_eq!(one == two, one.signing_bytes() == two.signing_bytes());
            }
            // What a person reads is plain, whatever is in it.
            prop_assert!(
                one.shown()
                    .iter()
                    .all(|t| t.bytes().all(|b| (b' '..=b'~').contains(&b)))
            );
            Ok(())
        },
    );
}

/// Whatever comes over the wire is read or refused, never a crash.
#[test]
fn any_bytes_can_arrive() {
    let w = World::new();
    let s = w.open::<Level2SignedActionCards>();
    let person = Signer::new(KeyKind::Passkey, true, "x");
    let card = s.propose(&w.ask("other", &[])).unwrap();
    let whole = serde_json::to_vec(&(&card, person.sign(&card))).unwrap();
    let changes = prop::collection::vec((any::<Index>(), any::<u8>()), 0..4);
    many(
        5000,
        (changes, prop::collection::vec(any::<u8>(), 0..300)),
        |(changes, junk)| {
            let mut near = whole.clone();
            for (at, byte) in changes {
                let at = at.index(near.len());
                near[at] = byte;
            }
            let mut approvers = vec![crate::approval::Approver::new(person.public()).unwrap()];
            for bytes in [near, junk.clone()] {
                let _ = serde_json::from_slice::<Action>(&bytes);
                if let Ok((c, a)) = serde_json::from_slice::<(ActionCard, Approval)>(&bytes) {
                    let good = crate::approval::verify(&mut approvers, &c, &a).is_ok();
                    prop_assert!(!good || c == card);
                }
            }
            // Signed or not, junk in a passkey's answer is refused quietly.
            let Approval::Passkey { id, .. } = person.sign(&card) else {
                unreachable!()
            };
            for (client_data, authenticator_data) in
                [(junk.clone(), vec![]), (vec![], junk.clone())]
            {
                let id = id.clone();
                let signature = junk.clone();
                let a = Approval::Passkey {
                    id,
                    client_data,
                    authenticator_data,
                    signature,
                };
                prop_assert!(crate::approval::verify(&mut approvers, &card, &a).is_err());
            }
            Ok(())
        },
    );
}

/// The two long tests, in parts that run side by side, each with its own world
/// and its own chance.
macro_rules! parts { ($test:ident, $cases:expr, $($part:ident)*) => {
    mod $test {
        $(#[test] fn $part() { super::$test($cases); })*
    }
}}
parts!(hostile_requests_never_run_anything_that_is_not_listed, 1000, one two three four five six);
parts!(a_hostile_device_cannot_run_what_the_person_did_not_sign, 300, one two three four five six);
