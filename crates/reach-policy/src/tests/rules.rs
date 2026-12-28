//! Each rule by itself.
use super::*;
use crate::audit::Event;
use crate::session::{CARD_LASTS, MOST_CARDS, MOST_REFUSALS, MOST_REQUESTS};

type One = Level1SandboxedOperator;
type Two = Level2SignedActionCards;

fn card(outcome: Result<Outcome, Denied>) -> ActionCard {
    match outcome {
        Ok(Outcome::NeedsApproval(card)) => card,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_lease_opens_only_for_its_device_and_its_level() {
    let w = World::new();
    let lease = w.owner.grant(&w.grant(Scope::Level0Observe)).unwrap();
    let wrong = w.gate.open::<Level0Observe>(OTHER, lease).unwrap_err();
    assert_eq!(wrong, Denied::WrongDevice);
    assert_eq!(
        w.gate.open::<One>(PEER, lease).unwrap_err(),
        Denied::WrongLevel
    );
    assert_eq!(
        w.gate.open::<Two>(PEER, lease).unwrap_err(),
        Denied::WrongLevel
    );
    let glass = w.gate.open::<Level3TimeBoxedGlass>(PEER, lease);
    assert_eq!(glass.unwrap_err(), Denied::WrongLevel);
    let made_up = w.gate.open::<Level0Observe>(PEER, Id([1; 16]));
    assert_eq!(made_up.unwrap_err(), Denied::NoLease);
    let session = w.gate.open::<Level0Observe>(PEER, lease).unwrap();
    session.observe("load").unwrap();
    let refused = |e: &&Event| matches!(e, Event::Refused { .. });
    assert_eq!(w.events().iter().filter(refused).count(), 5);
}

#[test]
fn a_lease_ends_by_either_clock_and_no_later_than_its_level_allows() {
    let w = World::new();
    for (wall, steady) in [(20 * 60, 0), (0, 20 * 60)] {
        let s = w.open::<Level3TimeBoxedGlass>();
        let _ = s.input().unwrap();
        w.time.wall.fetch_add(wall, SeqCst);
        w.time.steady.fetch_add(steady, SeqCst);
        assert_eq!(s.input().unwrap_err(), Denied::Expired);
        // Set back again, it stays ended.
        w.time.wall.store(START, SeqCst);
        assert_eq!(s.check(), Err(Denied::Expired));
    }
    for scope in [
        Scope::Level0Observe,
        Scope::Level1SandboxedOperator,
        Scope::Level2SignedActionCards,
        Scope::Level3TimeBoxedGlass,
    ] {
        let mut grant = w.grant(scope);
        grant.lasts = scope.longest();
        w.owner.grant(&grant).unwrap();
        for lasts in [scope.longest() + Duration::from_millis(1), Duration::ZERO] {
            grant.lasts = lasts;
            assert_eq!(w.owner.grant(&grant), Err(Denied::BadGrant));
        }
    }
}

#[test]
fn glass_ends_twenty_minutes_after_the_last_touch_and_after_four_hours_anyway() {
    for steady in [false, true] {
        let w = World::new();
        let s = w.open::<Level3TimeBoxedGlass>();
        let pass = |minutes: u64| match steady {
            true => w.time.steady.fetch_add(minutes * 60, SeqCst),
            false => w.time.wall.fetch_add(minutes * 60, SeqCst),
        };
        // Looking does not count as a touch.
        for _ in 0..19 {
            pass(1);
            s.check().unwrap();
            s.observe("a window").unwrap();
        }
        let _ = s.input().unwrap();
        pass(19);
        let _ = s.input().unwrap();
        pass(20);
        assert_eq!(s.check(), Err(Denied::Expired));
        assert_eq!(s.input().unwrap_err(), Denied::Expired, "a touch too late");

        // Somebody who never stops touching.
        let s = w.open::<Level3TimeBoxedGlass>();
        for _ in 0..23 {
            pass(10);
            let _ = s.input().unwrap();
        }
        pass(9);
        let _ = s.input().unwrap();
        pass(1);
        assert_eq!(s.input().unwrap_err(), Denied::Expired);
    }
}

#[test]
fn a_grant_holds_only_what_fits_its_level_and_safe_folders() {
    let w = World::new();
    let refused = |change: &dyn Fn(&mut Grant), scope| {
        let mut grant = w.grant(scope);
        change(&mut grant);
        assert!(w.owner.grant(&grant).is_err(), "{grant:?}");
    };
    let home = std::env::home_dir().unwrap();
    for folder in [
        PathBuf::from("/"),
        PathBuf::from("relative"),
        home.clone(),
        home.parent().unwrap().into(),
        w.work.join("not-there"),
        w.work.join("a.txt"),
        // Bloop's own folder, one below it and one above it.
        w.log.parent().unwrap().into(),
        w.work.parent().unwrap().into(),
    ] {
        refused(
            &|g| g.folders = vec![Folder::Any(folder.clone())],
            Scope::Level2SignedActionCards,
        );
    }
    refused(&|g| g.folders.clear(), Scope::Level1SandboxedOperator);
    refused(&|g| g.programs.clear(), Scope::Level1SandboxedOperator);
    let programs = w.grant(Scope::Level1SandboxedOperator).programs;
    for scope in [
        Scope::Level0Observe,
        Scope::Level2SignedActionCards,
        Scope::Level3TimeBoxedGlass,
    ] {
        refused(&|g| g.programs = programs.clone(), scope);
    }
    // A Git worktree is one only at its top.
    let tree = |g: &mut Grant| g.folders = vec![Folder::GitWorktree(w.work.clone())];
    refused(&tree, Scope::Level2SignedActionCards);
    std::fs::write(w.work.join(".git"), "gitdir: elsewhere").unwrap();
    let mut grant = w.grant(Scope::Level2SignedActionCards);
    tree(&mut grant);
    w.owner.grant(&grant).unwrap();
    refused(
        &|g| g.folders = vec![Folder::GitWorktree(w.work.join("sub"))],
        Scope::Level2SignedActionCards,
    );
}

/// The folders among these that can be granted, or are refused for another reason.
#[cfg(unix)]
fn not_refused(w: &World, folders: &[(&'static str, PathBuf)]) -> Vec<&'static str> {
    let bad = |folder: &PathBuf| {
        assert!(folder.is_dir(), "{folder:?}");
        let mut grant = w.grant(Scope::Level2SignedActionCards);
        grant.folders = vec![Folder::Any(folder.clone())];
        w.owner.grant(&grant) == Err(Denied::BadGrant)
    };
    let wrong = folders.iter().filter(|(_, folder)| !bad(folder));
    wrong.map(|(name, _)| *name).collect()
}

/// The Mac shows every folder of a person twice: as `/Users` and below
/// `/System/Volumes/Data`. Following links does not make them one.
#[cfg(target_os = "macos")]
#[test]
fn a_second_name_for_a_folder_does_not_make_it_grantable() {
    let w = World::new();
    let data = Path::new("/System/Volumes/Data");
    let again = |path: &Path| data.join(path.strip_prefix("/").unwrap());
    let home = std::fs::canonicalize(std::env::home_dir().unwrap()).unwrap();
    let keys = home.join("Library/Keychains");
    let private = w.log.parent().unwrap();
    let below = private.join("below");
    std::fs::create_dir(&below).unwrap();
    // The two names stay two names, so only the folder itself can tell.
    assert_eq!(std::fs::canonicalize(again(&home)).unwrap(), again(&home));
    let wrong = not_refused(
        &w,
        &[
            ("the data disk", data.into()),
            ("above the data disk", data.parent().unwrap().into()),
            ("home", again(&home)),
            ("above home", again(home.parent().unwrap())),
            ("keys", again(&keys)),
            ("above keys", again(keys.parent().unwrap())),
            ("private", again(private)),
            ("below private", again(&below)),
            ("above private", again(private.parent().unwrap())),
        ],
    );
    assert!(wrong.is_empty(), "can be granted: {wrong:?}");
    // An ordinary folder is fine by either name.
    for folder in [w.work.clone(), again(&w.work)] {
        let mut grant = w.grant(Scope::Level2SignedActionCards);
        grant.folders = vec![Folder::Any(folder)];
        w.owner.grant(&grant).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn a_disk_and_what_holds_one_cannot_be_granted() {
    let w = World::new();
    let mut folders = vec![("the first disk", "/".into()), ("a disk", "/dev".into())];
    if cfg!(target_os = "macos") {
        folders.push(("where disks appear", "/System/Volumes".into()));
    }
    let wrong = not_refused(&w, &folders);
    assert!(wrong.is_empty(), "can be granted: {wrong:?}");
}

#[test]
fn an_ordinary_project_folder_can_be_granted() {
    let w = World::new();
    for folder in [w.work.clone(), w.work.join("sub")] {
        let mut grant = w.grant(Scope::Level1SandboxedOperator);
        grant.folders = vec![Folder::Any(folder)];
        w.owner.grant(&grant).unwrap();
    }
}

#[test]
fn level_1_runs_what_is_listed_with_real_paths_and_in_the_sandbox() {
    let w = World::new();
    let s = w.open::<One>();
    for asked in ["a.txt", "./sub/../a.txt", &text(w.work.join("a.txt"))] {
        let ran = s.run(&w.ask("tool", &["-l", asked])).unwrap();
        assert!(matches!(ran, Outcome::Ran(_)));
        let job = w.ran().pop().unwrap();
        assert_eq!(job.args, ["-l".to_string(), text(w.work.join("a.txt"))]);
        assert_eq!(job.bounds, Bounds::Reads(vec![w.work.clone()]));
    }
    s.run(&w.ask("tool", &["off"])).unwrap();
    s.run(&w.ask("tool", &["-l"])).unwrap();
    assert_eq!(w.ran().len(), 2);
    let secret = text(w.outside.join("secret.txt"));
    for args in [
        &[][..],
        &["-L"],
        &["-l "],
        &["-l", "-l"],
        &["-l", "--"],
        &["on", "off"],
        &["-l", "a.txt; rm -rf ."],
        &["-l", "not-there"],
        &["-l", "../work-outside/secret.txt"],
        &["-l", "~"],
        &["-l", &secret],
    ] {
        let refused = s.run(&w.ask("tool", args));
        assert_eq!(refused, Err(Denied::ArgumentsNotAllowed), "{args:?}");
    }
    let not_listed = s.run(&w.ask("other", &[]));
    assert_eq!(not_listed, Err(Denied::ProgramNotAllowed));
    let mut elsewhere = w.ask("tool", &["-l"]);
    elsewhere.cwd = text(&w.outside);
    assert_eq!(s.run(&elsewhere), Err(Denied::OutsideFolders));
    assert!(w.ran().is_empty());
}

#[test]
fn what_can_start_code_needs_a_signature_and_without_a_sandbox_everything_does() {
    let w = World::new();
    let s = w.open::<One>();
    for (name, args) in [("git", &["status"][..]), ("script", &["a.txt"])] {
        let card = card(s.run(&w.ask(name, args)));
        assert_eq!(card.program, text(w.program(name)));
    }
    // Being signed for does not widen the list.
    let push = s.run(&w.ask("git", &["push"]));
    assert_eq!(push, Err(Denied::ArgumentsNotAllowed));

    let bare = World::with(false);
    let asked = bare.ask("tool", &["-l", "a.txt"]);
    let s = bare.open::<One>();
    let card = card(s.run(&asked));
    assert!(w.ran().is_empty() && bare.ran().is_empty());
    let person = Signer::new(KeyKind::WebCrypto, false, "x");
    bare.owner.add_approver(person.public()).unwrap();
    s.run_signed(&card, &person.sign(&card)).unwrap();
    assert_eq!(bare.ran().pop().unwrap().args, card.args);
}

#[test]
fn a_signed_card_runs_exactly_once_with_every_kind_of_key() {
    let w = World::new();
    let s = w.open::<Two>();
    let hostile = ["$(id)", "a b", "", "; rm -rf /", "`x`", "&&", "*"];
    for person in Signer::all() {
        w.owner.add_approver(person.public()).unwrap();
        let card = s.propose(&w.ask("other", &hostile)).unwrap();
        assert!(w.ran().is_empty());
        let approval = person.sign(&card);
        // As it crosses between devices.
        let json = serde_json::to_string(&(&card, &approval)).unwrap();
        let (card, approval) = serde_json::from_str(&json).unwrap();
        s.run_signed(&card, &approval).unwrap();
        let job = w.ran().pop().unwrap();
        assert_eq!(
            (job.program.path, job.cwd),
            (w.program("other"), w.work.clone())
        );
        assert_eq!(job.args, hostile);
        assert_eq!(s.run_signed(&card, &approval), Err(Denied::CardUsed));
        assert!(w.ran().is_empty());
    }
}

/// A card changed on its way to the person, who then signs what they were shown.
#[test]
fn a_signature_under_a_changed_card_is_worth_nothing() {
    let w = World::new();
    let s = w.open::<Two>();
    let person = Signer::new(KeyKind::WebCrypto, false, "x");
    w.owner.add_approver(person.public()).unwrap();
    let card = s.propose(&w.ask("other", &["a", "b"])).unwrap();
    for what in 0..10 {
        let mut changed = card.clone();
        fuzz::change_card(&mut changed, what, "x");
        assert_ne!(changed, card);
        let why = match what {
            5 => Denied::UnknownCard,
            _ => Denied::CardChanged,
        };
        let ran = s.run_signed(&changed, &person.sign(&changed));
        assert_eq!(ran, Err(why), "{what}");
    }
    assert!(w.ran().is_empty());
}

#[test]
fn text_that_a_person_cannot_see_is_refused_everywhere() {
    let w = World::new();
    let (one, two) = (w.open::<One>(), w.open::<Two>());
    for hidden in [
        "\0",
        "\n",
        "\r",
        "\t",
        "\u{1b}[2K",
        "\u{7f}",
        "\u{85}",
        "\u{a0}",
        "\u{ad}",
        "\u{200b}",
        "\u{202e}",
        "\u{2028}",
        "\u{2066}",
        "\u{feff}",
        "\u{ff0f}",
        "\u{e0041}",
    ] {
        let word = format!("a{hidden}b");
        assert_eq!(one.run(&w.ask("tool", &["-l", &word])), Err(Denied::Text));
        let mut asks = [
            w.ask("other", &[&word]),
            w.ask("other", &[]),
            w.ask("other", &[]),
        ];
        asks[1].program += hidden;
        asks[2].cwd += hidden;
        for ask in asks {
            assert_eq!(two.propose(&ask), Err(Denied::Text), "{ask:?}");
        }
        let mut grant = w.grant(Scope::Level1SandboxedOperator);
        grant.programs[0].args = vec![Arg::Is(word)];
        assert_eq!(w.owner.grant(&grant), Err(Denied::Text));
    }
}

#[test]
fn insecure_pages_wrong_pages_and_absent_people_do_not_approve() {
    let w = World::new();
    let s = w.open::<Two>();
    let mut people = Signer::all();
    // A computer signs on no page.
    people.retain(|p| p.kind != KeyKind::Computer);
    for person in &people {
        w.owner.add_approver(person.public()).unwrap();
    }
    let card = s.propose(&w.ask("other", &[])).unwrap();
    let from = |origin: &str| Say {
        origin: origin.into(),
        ..Say::default()
    };
    for person in &people {
        for origin in [
            "http://subasio-api.github.io",
            "http://localhost",
            "HTTPS://subasio-api.github.io",
            "",
            "null",
        ] {
            let refused = s.run_signed(&card, &person.say(&card, from(origin)));
            assert_eq!(refused, Err(Denied::InsecureOrigin), "{origin}");
        }
        for origin in [
            "https://subasio-api.github.io.evil.example",
            "https://subasio-api.github.io:8443",
            "https://subasio-api.github.io/",
            "https://subasio-api.github.i\u{43e}",
        ] {
            let refused = s.run_signed(&card, &person.say(&card, from(origin)));
            assert_eq!(refused, Err(Denied::WrongOrigin), "{origin}");
        }
    }
    let say = Say::default;
    for (say, why) in [
        (
            Say {
                what: "webauthn.create",
                ..say()
            },
            Denied::BadSignature,
        ),
        (
            Say {
                host: "github.io".into(),
                ..say()
            },
            Denied::WrongOrigin,
        ),
        (
            Say {
                more: r#","crossOrigin":true"#,
                ..say()
            },
            Denied::WrongOrigin,
        ),
        (
            Say {
                more: r#","topOrigin":"https://x.example""#,
                ..say()
            },
            Denied::WrongOrigin,
        ),
        // A second origin does not hide behind the first.
        (
            Say {
                more: r#","origin":"https://x.example""#,
                ..say()
            },
            Denied::BadSignature,
        ),
        (Say { flags: 0, ..say() }, Denied::PersonNotChecked),
        (Say { flags: 1, ..say() }, Denied::PersonNotChecked),
        (Say { flags: 4, ..say() }, Denied::PersonNotChecked),
        (
            Say {
                flags: 0x45,
                ..say()
            },
            Denied::BadSignature,
        ),
    ] {
        assert_eq!(s.run_signed(&card, &people[0].say(&card, say)), Err(why));
    }
    assert!(w.ran().is_empty());
    // None of that used up the card.
    s.run_signed(&card, &people[0].sign(&card)).unwrap();
}

#[test]
fn only_secure_origins_written_as_a_browser_does_can_be_added() {
    for good in [
        "https://a.example",
        "https://192.168.1.4:8443",
        "https://localhost",
    ] {
        assert_eq!(Origin::parse(good).unwrap().as_str(), good);
    }
    for bad in [
        "http://a.example",
        "http://localhost:1420",
        "ws://a",
        "a.example",
        "",
    ] {
        assert_eq!(Origin::parse(bad), Err(Denied::InsecureOrigin), "{bad}");
    }
    for bad in [
        "https://",
        "https://a.example/",
        "https://A.example",
        "https://a@b.example",
        "https://a..b",
        "https://a.example:443",
        "https://a.example:",
        "https://a.example:+1",
        "https://a.example:070",
        "https://a.example:99999",
        "https://\u{430}.example",
        "https://a.example?x",
        "https://a b",
        "https://-a.example",
    ] {
        assert_eq!(Origin::parse(bad), Err(Denied::WrongOrigin), "{bad}");
    }
}

#[test]
fn a_passkey_that_counts_backwards_is_refused() {
    let w = World::new();
    let s = w.open::<Two>();
    let person = Signer::new(KeyKind::Passkey, true, "x");
    w.owner.add_approver(person.public()).unwrap();
    for (count, result) in [
        (0, None),
        (5, None),
        (5, Some(Denied::CopiedPasskey)),
        (4, Some(Denied::CopiedPasskey)),
        (0, Some(Denied::CopiedPasskey)),
        (6, None),
    ] {
        let card = s.propose(&w.ask("other", &[])).unwrap();
        let say = Say {
            count,
            ..Say::default()
        };
        let ran = s.run_signed(&card, &person.say(&card, say));
        assert_eq!(ran.err(), result, "{count}");
    }
}

#[test]
fn bad_approver_keys_cannot_be_added() {
    let w = World::new();
    let secret = ed25519_dalek::SigningKey::from_bytes(&[3; 32]);
    let device = PeerKey::new(secret.verifying_key().to_bytes());
    let person = Signer {
        id: b"x".into(),
        kind: KeyKind::WebCrypto,
        secret: Secret::Ed25519(secret),
    };
    // The device that asks may not also approve, whichever was first.
    let mut grant = w.grant(Scope::Level2SignedActionCards);
    grant.peer = device;
    let lease = w.owner.grant(&grant).unwrap();
    assert_eq!(w.owner.add_approver(person.public()), Err(Denied::BadGrant));
    w.owner.revoke(lease).unwrap();
    let w = World::new();
    w.owner.add_approver(person.public()).unwrap();
    assert_eq!(w.owner.grant(&grant), Err(Denied::BadGrant));
    // The same key or the same id twice.
    assert_eq!(w.owner.add_approver(person.public()), Err(Denied::BadGrant));
    let same_id = Signer::new(KeyKind::WebCrypto, true, "x");
    assert_eq!(
        w.owner.add_approver(same_id.public()),
        Err(Denied::BadGrant)
    );
    // Keys for which anybody can sign: the points of small order.
    let mut one = [0; 32];
    one[0] = 1;
    for weak in [[0; 32], one] {
        let mut key = Signer::new(KeyKind::Passkey, false, "weak").public();
        key.key = PublicKey::Ed25519(weak);
        assert_eq!(w.owner.add_approver(key), Err(Denied::BadGrant));
    }
}

#[test]
fn an_approval_must_come_in_time_and_from_a_key_that_still_counts() {
    let w = World::new();
    let s = w.open::<Two>();
    let person = Signer::new(KeyKind::WebCrypto, true, "x");
    let ask = w.ask("other", &[]);
    let card = s.propose(&ask).unwrap();
    assert_eq!(
        s.run_signed(&card, &person.sign(&card)),
        Err(Denied::UnknownKey)
    );
    w.owner.add_approver(person.public()).unwrap();
    // By either clock.
    w.time.pass(CARD_LASTS - 1);
    s.run_signed(&card, &person.sign(&card)).unwrap();
    for clock in [&w.time.wall, &w.time.steady] {
        let card = s.propose(&ask).unwrap();
        clock.fetch_add(CARD_LASTS, SeqCst);
        assert_eq!(
            s.run_signed(&card, &person.sign(&card)),
            Err(Denied::CardExpired)
        );
    }
    let card = s.propose(&ask).unwrap();
    w.owner.remove_approver(KeyKind::WebCrypto, b"x").unwrap();
    assert_eq!(
        s.run_signed(&card, &person.sign(&card)),
        Err(Denied::UnknownKey)
    );
    assert_eq!(w.ran().len(), 1);
}

#[test]
fn a_card_belongs_to_one_session_and_ends_with_the_program_it_names() {
    let w = World::new();
    let person = Signer::new(KeyKind::WebCrypto, true, "x");
    w.owner.add_approver(person.public()).unwrap();
    let (s, second) = (w.open::<Two>(), w.open::<Two>());
    let card = s.propose(&w.ask("other", &[])).unwrap();
    let approval = person.sign(&card);
    assert_eq!(
        second.run_signed(&card, &approval),
        Err(Denied::UnknownCard)
    );
    program(&w.bin, "other", b"\x7fELF something else");
    assert_eq!(s.run_signed(&card, &approval), Err(Denied::ProgramChanged));
    assert_eq!(s.run_signed(&card, &approval), Err(Denied::CardUsed));

    let one = w.open::<One>();
    program(&w.bin, "tool", b"\x7fELF something else");
    assert_eq!(
        one.run(&w.ask("tool", &["-l"])),
        Err(Denied::ProgramChanged)
    );
    assert!(w.ran().is_empty());
}

#[cfg(unix)]
#[test]
fn a_folder_swapped_for_a_link_is_no_longer_allowed() {
    let w = World::new();
    let person = Signer::new(KeyKind::WebCrypto, true, "x");
    w.owner.add_approver(person.public()).unwrap();
    let (one, two) = (w.open::<One>(), w.open::<Two>());
    let mut ask = w.ask("other", &[]);
    ask.cwd = text(w.work.join("sub"));
    let card = two.propose(&ask).unwrap();
    let swap = |folder: &Path| {
        std::fs::rename(folder, folder.with_extension("old")).unwrap();
        std::os::unix::fs::symlink(&w.outside, folder).unwrap();
    };
    swap(&w.work.join("sub"));
    let ran = two.run_signed(&card, &person.sign(&card));
    assert_eq!(ran, Err(Denied::OutsideFolders));
    swap(&w.work);
    assert!(one.run(&w.ask("tool", &["-l", "secret.txt"])).is_err());
    assert!(two.propose(&w.ask("other", &[])).is_err());
    assert!(w.ran().is_empty());
}

#[test]
fn the_kill_switch_and_revoking_end_open_sessions() {
    let w = World::new();
    let person = Signer::new(KeyKind::WebCrypto, true, "x");
    w.owner.add_approver(person.public()).unwrap();
    let revoked = w.open::<One>();
    w.owner.revoke_device(OTHER).unwrap();
    revoked.check().unwrap();
    w.owner.revoke_device(PEER).unwrap();
    let ask = w.ask("tool", &["-l"]);
    assert_eq!(revoked.run(&ask), Err(Denied::Revoked));

    let (zero, one, two) = (w.open::<Level0Observe>(), w.open::<One>(), w.open::<Two>());
    let glass = w.open::<Level3TimeBoxedGlass>();
    let card = two.propose(&ask).unwrap();
    let approval = person.sign(&card);
    w.kill.clone().kill().unwrap();
    assert!(w.kill.was_used());
    assert_eq!(zero.observe("load"), Err(Denied::Killed));
    assert_eq!(one.run(&ask), Err(Denied::Killed));
    assert_eq!(two.propose(&ask), Err(Denied::Killed));
    assert_eq!(two.run_signed(&card, &approval), Err(Denied::Killed));
    assert_eq!(glass.input().unwrap_err(), Denied::Killed);
    let again = w.owner.grant(&w.grant(Scope::Level0Observe));
    assert_eq!(again, Err(Denied::Killed));
    assert!(w.ran().is_empty());
    let killed = |e: &&Event| **e == Event::Killed;
    w.kill.kill().unwrap();
    assert_eq!(w.events().iter().filter(killed).count(), 1);
}

#[test]
fn a_declined_card_is_worth_nothing_and_written_down() {
    let w = World::new();
    let person = Signer::new(KeyKind::Passkey, true, "x");
    w.owner.add_approver(person.public()).unwrap();
    let s = w.open::<Two>();
    let card = s.propose(&w.ask("other", &["a"])).unwrap();
    // Another session knows nothing of it.
    assert_eq!(
        w.open::<Two>().decline(card.nonce),
        Err(Denied::UnknownCard)
    );
    s.decline(card.nonce).unwrap();
    let signed = person.sign(&card);
    assert_eq!(s.run_signed(&card, &signed), Err(Denied::CardUsed));
    assert_eq!(s.decline(card.nonce), Err(Denied::UnknownCard));
    assert!(w.ran().is_empty());
    let (lease, nonce) = (card.lease, card.nonce);
    let said = w.events().contains(&Event::Declined { lease, nonce });
    assert!(said);
}

#[test]
fn a_live_start_needs_the_same_signature_and_counts_once() {
    let w = World::new();
    let person = Signer::new(KeyKind::WebCrypto, true, "x");
    let s = Arc::new(w.open::<Two>());
    let card = s.propose(&w.ask("other", &["a"])).unwrap();
    let heard = Arc::<Heard>::default();
    let start = |card: &ActionCard| s.start_signed(card, &person.sign(card), heard.clone());
    assert_eq!(start(&card).unwrap_err(), Denied::UnknownKey);
    w.owner.add_approver(person.public()).unwrap();
    let mut changed = card.clone();
    changed.args = vec!["b".into()];
    assert_eq!(start(&changed).unwrap_err(), Denied::CardChanged);
    assert!(w.ran().is_empty() && heard.end.lock().unwrap().is_none());
    start(&card).unwrap();
    assert_eq!(heard.end().unwrap().code, Some(0));
    assert_eq!(heard.text(), "ran");
    assert_eq!(start(&card).unwrap_err(), Denied::CardUsed);
    assert_eq!(w.ran().len(), 1);
    w.kill.kill().unwrap();
    assert_eq!(start(&card).unwrap_err(), Denied::Killed);
}

#[test]
fn a_device_sees_its_own_leases_while_they_hold() {
    let w = World::new();
    let look = w.owner.grant(&w.grant(Scope::Level0Observe)).unwrap();
    let mut other = w.grant(Scope::Level2SignedActionCards);
    other.peer = OTHER;
    let run = w.owner.grant(&other).unwrap();
    let ids = |all: Vec<Given>| all.iter().map(|g| g.id).collect::<Vec<_>>();
    assert_eq!(ids(w.gate.leases_of(PEER)), [look]);
    let given = w.gate.leases_of(OTHER);
    assert_eq!(given[0].folders, [text(&w.work)]);
    assert_eq!(given[0].scope, Scope::Level2SignedActionCards);
    assert_eq!(ids(w.gate.leases_of(HOST)), []);
    assert_eq!(w.owner.leases().len(), 2);
    w.owner.revoke(look).unwrap();
    assert_eq!(ids(w.owner.leases()), [run]);
    w.time.pass(20 * 60);
    assert!(w.owner.leases().is_empty());
}

#[test]
fn only_files_in_the_folders_are_watched_and_nothing_of_them_is_read() {
    let w = World::new();
    let s = w.open::<Level0Observe>();
    let inside = text(w.work.join("a.txt"));
    let file = s.watch_file(&inside).unwrap();
    let (first, size) = s.modified(&file).unwrap().unwrap();
    assert_eq!(size, 1);
    let later = first + Duration::from_secs(5);
    let open = std::fs::File::options().append(true).open(file.path());
    open.unwrap().set_modified(later).unwrap();
    assert_eq!(s.modified(&file).unwrap().unwrap().0, later);
    let mut outside = vec![
        text(w.outside.join("secret.txt")),
        text(w.work.join("../work-outside/secret.txt")),
        "a.txt".into(),
    ];
    if cfg!(unix) {
        outside.push(text(w.work.join("looks-fine.txt")));
        outside.push(text(w.work.join("out/secret.txt")));
    }
    for path in outside {
        assert!(s.watch_file(&path).is_err(), "{path}");
    }
    // Gone, or a link to somewhere else in its place: nothing is said of that.
    std::fs::remove_file(file.path()).unwrap();
    assert_eq!(s.modified(&file), Ok(None));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(w.outside.join("secret.txt"), file.path()).unwrap();
        assert_eq!(s.modified(&file), Ok(None));
    }
    let events = w.events();
    let watched = |e: &&Event| matches!(e, Event::Watching { path, .. } if *path == inside);
    assert_eq!(events.iter().filter(watched).count(), 1);
    // A lease without folders has no files.
    let mut bare = w.grant(Scope::Level0Observe);
    bare.folders.clear();
    let bare = w.owner.grant(&bare).unwrap();
    let bare = w.gate.open::<Level0Observe>(PEER, bare).unwrap();
    assert_eq!(
        bare.watch_file(&inside).unwrap_err(),
        Denied::OutsideFolders
    );
    w.kill.kill().unwrap();
    assert_eq!(s.modified(&file), Err(Denied::Killed));
}

#[test]
fn asking_without_end_ends_the_lease_and_not_the_disk() {
    let w = World::new();
    let two = w.open::<Two>();
    let ask = w.ask("other", &[]);
    for _ in 0..MOST_CARDS {
        two.propose(&ask).unwrap();
    }
    assert_eq!(two.propose(&ask), Err(Denied::TooManyCards));
    w.time.pass(CARD_LASTS);
    two.propose(&ask).unwrap();

    let s = w.open::<Level1SandboxedOperator>();
    let mut huge = w.ask("tool", &[]);
    huge.args = vec!["x".repeat(1 << 20); 100];
    for _ in 0..MOST_REQUESTS {
        assert_eq!(s.run(&huge), Err(Denied::Text));
    }
    for _ in 0..500 {
        assert_eq!(s.run(&huge), Err(Denied::TooManyRequests));
    }
    for _ in 0..MOST_REFUSALS + 500 {
        let made_up = w.gate.open::<Level0Observe>(OTHER, Id([1; 16]));
        assert_eq!(made_up.unwrap_err(), Denied::NoLease);
    }
    let events = w.events();
    let silent = |e: &&Event| matches!(e, Event::RefusalsNotRecorded { .. });
    assert_eq!(events.iter().filter(silent).count(), 2);
    let refused = |e: &&Event| matches!(e, Event::Refused { .. });
    let most = 2 * MOST_REFUSALS as usize;
    assert!(events.iter().filter(refused).count() < most);
    assert!(std::fs::metadata(&w.log).unwrap().len() < 12 << 20);
}

#[test]
fn the_log_tells_the_whole_story_in_order() {
    let w = World::new();
    let person = Signer::new(KeyKind::Passkey, true, "x");
    w.owner.add_approver(person.public()).unwrap();
    let s = w.open::<Two>();
    let card = s.propose(&w.ask("other", &["a"])).unwrap();
    s.run_signed(&card, &person.sign(&card)).unwrap();
    s.run_signed(&card, &person.sign(&card)).unwrap_err();
    w.owner.revoke(card.lease).unwrap();
    s.propose(&w.ask("other", &["a"])).unwrap_err();
    w.kill.kill().unwrap();
    let names: Vec<String> = (w.events().iter())
        .map(|e| {
            serde_json::to_value(e).unwrap()["what"]
                .as_str()
                .unwrap()
                .into()
        })
        .collect();
    assert_eq!(
        names,
        [
            "started",
            "approver-added",
            "granted",
            "opened",
            "card-made",
            "approved",
            "running",
            "finished",
            "refused",
            "revoked",
            "refused",
            "killed"
        ]
    );
}

#[test]
fn a_changed_log_is_found_wherever_it_was_changed() {
    let w = World::new();
    let s = w.open::<Level0Observe>();
    let early = w.owner.log_head().unwrap();
    s.observe("load").unwrap();
    let World {
        log,
        _dir,
        owner,
        gate,
        kill,
        ..
    } = w;
    let end = owner.log_head().unwrap();
    assert_eq!(audit::verify(&log, Some(early)), Ok(end));
    // While it is in use nobody else gets it.
    assert_eq!(Policy::start(HOST, &log).err(), Some(Denied::Audit));
    drop((s, owner, gate, kill));

    let whole = std::fs::read(&log).unwrap();
    let copy = log.with_extension("copy");
    let bad = |bytes: &[u8]| {
        std::fs::write(&copy, bytes).unwrap();
        audit::verify(&copy, None).is_err()
    };
    assert!(!bad(&whole));
    for i in 0..whole.len() {
        let mut changed = whole.clone();
        changed[i] ^= 1 << (i % 8);
        assert!(bad(&changed), "byte {i}");
    }
    let lines: Vec<&[u8]> = whole.split_inclusive(|b| *b == b'\n').collect();
    assert_eq!(lines.len(), 4);
    for i in 0..lines.len() - 1 {
        let (mut missing, mut moved, mut twice) = (lines.clone(), lines.clone(), lines.clone());
        missing.remove(i);
        moved.swap(i, i + 1);
        twice.insert(i, lines[i]);
        for lines in [missing, moved, twice] {
            assert!(bad(&lines.concat()), "line {i}");
        }
    }
    // A line written anew with a hash of its own does not fit the next one.
    let mut entry = audit::read(&log).unwrap().remove(1);
    entry.time += 1;
    let body = serde_json::to_string(&entry).unwrap();
    let hash = audit::hash(body.as_bytes());
    let anew = format!("{hash} {body}\n");
    assert!(bad(
        &[lines[0], anew.as_bytes(), lines[2], lines[3]].concat()
    ));
    // Lines missing at the end show only against an earlier look.
    assert!(!bad(&lines[..3].concat()));
    assert!(audit::verify(&copy, Some(end)).is_err());

    // A changed log is refused and left as it is.
    let mut changed = whole.clone();
    changed[100] ^= 1;
    std::fs::write(&copy, &changed).unwrap();
    assert_eq!(Policy::start(HOST, &copy).err(), Some(Denied::Audit));
    assert_eq!(std::fs::read(&copy).unwrap(), changed);
    // A line cut by a power failure is not a changed log.
    std::fs::write(&copy, &whole[..whole.len() - 9]).unwrap();
    drop(Policy::start(HOST, &copy).unwrap());
    let events = audit::read(&copy).unwrap();
    assert!(matches!(events[3].event, Event::CutLineRemoved { .. }));
    assert!(matches!(events[4].event, Event::Started { .. }));
    audit::verify(&copy, None).unwrap();
}

/// The phone has to make the same bytes. Change these only with a new version
/// in the first line of the signed bytes.
#[test]
fn signed_bytes_stay_the_same() {
    let card = ActionCard {
        host: HOST,
        peer: PEER,
        lease: Id([1; 16]),
        nonce: Id([2; 32]),
        made_at: START,
        expires_at: START + 300,
        program: "/usr/bin/git".into(),
        program_hash: Id([3; 32]),
        args: vec![
            "commit".into(),
            "-m".into(),
            "h\u{e9} \u{430}".into(),
            "".into(),
        ],
        cwd: "/work".into(),
    };
    let bytes = card.signing_bytes();
    let fixed = 19 + 32 + 32 + 16 + 32 + 8 + 8 + 32 + 4;
    assert_eq!(bytes.len(), fixed + 4 * 6 + 12 + 6 + 2 + 6 + 5);
    assert_eq!(&bytes[..21], b"bloop/reach/card/1\n\x07\x07");
    assert_eq!(&bytes[bytes.len() - 9..], b"\0\0\0\x05/work");
    assert_eq!(
        Id(Approval::challenge(&card)).to_string(),
        "d7716caeb34aeda1c6e94aff41d2fc7ddd181a3397ced5f24b1118a7f03b1044"
    );
    assert_eq!(card.shown()[3], r#""h\u{e9} \u{430}""#);
}
