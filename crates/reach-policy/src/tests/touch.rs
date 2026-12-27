//! Touches of a window: only a person's signature over exactly this one.
use super::*;
use proptest::prelude::*;

fn asked(name: &str) -> Touching {
    Touching {
        window: 7,
        app: "Editor".into(),
        title: "main.rs".into(),
        role: "button".into(),
        name: name.into(),
        at: [100, 65535],
        act: Act::Press,
        text: String::new(),
    }
}
fn open(w: &World) -> Session<Level2SignedActionCards> {
    let mut grant = w.grant(Scope::Level2SignedActionCards);
    grant.touches = true;
    let lease = w.owner.grant(&grant).unwrap();
    w.gate.open(PEER, lease).unwrap()
}

#[test]
fn a_touch_needs_a_signature_and_happens_once() {
    let w = World::new();
    let s = open(&w);
    for (n, person) in Signer::all().into_iter().enumerate() {
        w.owner.add_approver(person.public()).unwrap();
        let card = s.propose_touch(&asked(&format!("Save {n}"))).unwrap();
        let stranger = Signer::new(person.kind, true, &format!("{n}"));
        assert_eq!(
            s.touch_signed(&card, &stranger.sign(&card)).unwrap_err(),
            Denied::UnknownKey
        );
        let good = person.sign(&card);
        // Everything a card says is signed.
        let change: [fn(&mut TouchCard); 10] = [
            |c| c.touch.window += 1,
            |c| c.touch.app.push('x'),
            |c| c.touch.title.push('x'),
            |c| c.touch.role.push('x'),
            |c| c.touch.name.push('x'),
            |c| c.touch.at[0] += 1,
            |c| c.touch.at[1] -= 1,
            |c| c.touch.act = Act::Write,
            |c| c.touch.text.push('x'),
            |c| c.expires_at += 1,
        ];
        for (i, change) in change.iter().enumerate() {
            let mut other = card.clone();
            change(&mut other);
            assert_ne!(other.signing_bytes(), card.signing_bytes(), "{i}");
            let why = s.touch_signed(&other, &person.sign(&other)).unwrap_err();
            assert_eq!(why, Denied::CardChanged, "{i}");
        }
        let permit = s.touch_signed(&card, &good).unwrap();
        assert_eq!(*permit.touch(), card.touch);
        assert_eq!(s.touch_signed(&card, &good).unwrap_err(), Denied::CardUsed);
    }
    assert!(w.ran().is_empty());
}

/// What waits is known from the card and not from the name of an error.
#[test]
fn a_card_waits_until_its_signature_is_used_up() {
    let w = World::new();
    let s = open(&w);
    let person = Signer::new(KeyKind::WebCrypto, true, "p");
    w.owner.add_approver(person.public()).unwrap();
    let touch = s.propose_touch(&asked("Save")).unwrap();
    let run = s.propose(&w.ask("tool", &[])).unwrap();
    assert!(!s.still_waits(Id([9; 32])));
    // Another lease knows nothing of it.
    assert!(!open(&w).still_waits(touch.nonce));

    let why = s.touch_signed(&touch, &person.sign(&run)).unwrap_err();
    assert_eq!(why, Denied::BadSignature);
    let why = s.run_signed(&run, &person.sign(&touch)).unwrap_err();
    assert_eq!(why, Denied::BadSignature);
    assert!(s.still_waits(touch.nonce) && s.still_waits(run.nonce));

    let _ = s.touch_signed(&touch, &person.sign(&touch)).unwrap();
    assert!(!s.still_waits(touch.nonce) && s.still_waits(run.nonce));
    program(&w.bin, "tool", b"\x7fELF another");
    let why = s.run_signed(&run, &person.sign(&run)).unwrap_err();
    assert_eq!(why, Denied::ProgramChanged);
    assert!(!s.still_waits(run.nonce), "used up, and nothing ran");
    let no = s.propose_touch(&asked("Save")).unwrap();
    s.decline(no.nonce).unwrap();
    assert!(!s.still_waits(no.nonce));
    assert!(w.ran().is_empty());
}

#[test]
fn a_signature_for_one_kind_of_card_is_none_for_the_other() {
    let w = World::new();
    let s = open(&w);
    let person = Signer::new(KeyKind::WebCrypto, true, "p");
    w.owner.add_approver(person.public()).unwrap();
    let touch = s.propose_touch(&asked("Save")).unwrap();
    let mut run = s.propose(&w.ask("tool", &[])).unwrap();
    let why = s.touch_signed(&touch, &person.sign(&run)).unwrap_err();
    assert_eq!(why, Denied::BadSignature);
    // The nonce of a touch does not make a command of it.
    run.nonce = touch.nonce;
    let why = s.run_signed(&run, &person.sign(&run)).unwrap_err();
    assert_eq!(why, Denied::CardChanged);
    assert!(w.ran().is_empty());
}

#[test]
fn only_a_lease_that_says_so_may_propose_touches() {
    let w = World::new();
    let s = w.open::<Level2SignedActionCards>();
    assert_eq!(s.propose_touch(&asked("x")), Err(Denied::WrongLevel));
    for scope in [
        Scope::Level0Observe,
        Scope::Level1SandboxedOperator,
        Scope::Level3TimeBoxedGlass,
    ] {
        let mut grant = w.grant(scope);
        grant.touches = true;
        assert_eq!(w.owner.grant(&grant), Err(Denied::BadGrant));
    }
    assert!(!w.events().iter().any(|e| matches!(
        e,
        audit::Event::TouchCardMade { .. } | audit::Event::Granted { touches: true, .. }
    )));
}

#[test]
fn what_nobody_can_read_is_not_offered_to_sign() {
    let w = World::new();
    let s = open(&w);
    let bad: [fn(&mut Touching); 9] = [
        |t| t.name = "Can\u{202e}cel".into(),
        |t| t.title = "a\nb".into(),
        |t| t.app = "".into(),
        |t| t.role = "".into(),
        |t| t.name = "x".repeat(1201),
        |t| t.text = "typed with a press".into(),
        |t| t.act = Act::Write,
        |t| (t.act, t.text) = (Act::Write, "ls\n".into()),
        |t| (t.act, t.text) = (Act::Write, "x".repeat(MOST_TYPED + 1)),
    ];
    for (i, change) in bad.iter().enumerate() {
        let mut t = asked("Save");
        change(&mut t);
        assert_eq!(s.propose_touch(&t), Err(Denied::Text), "{i}");
    }
}

#[test]
fn stopping_time_and_no_make_a_signed_touch_worthless() {
    let person = Signer::new(KeyKind::Passkey, true, "p");
    type End = fn(&World, &Session<Level2SignedActionCards>, Nonce);
    let ends: [(End, Denied); 4] = [
        (|w, _, _| w.kill.kill().unwrap(), Denied::Killed),
        (
            |w, _, _| w.owner.revoke_device(PEER).unwrap(),
            Denied::Revoked,
        ),
        (|w, _, _| w.time.pass(300), Denied::CardExpired),
        (|_, s, n| s.decline(n).unwrap(), Denied::CardUsed),
    ];
    for (end, why) in ends {
        let w = World::new();
        let s = open(&w);
        w.owner.add_approver(person.public()).unwrap();
        let card = s.propose_touch(&asked("Save")).unwrap();
        let signed = person.sign(&card);
        end(&w, &s, card.nonce);
        assert_eq!(s.touch_signed(&card, &signed).unwrap_err(), why);
    }
}

#[test]
fn the_record_says_what_was_touched_but_not_what_was_typed() {
    let w = World::new();
    let s = open(&w);
    let secret = Touching {
        act: Act::Write,
        text: "hunter2 hunter2".into(),
        ..asked("Search")
    };
    s.propose_touch(&secret).unwrap();
    let events = w.events();
    assert!(events.iter().any(
        |e| matches!(e, audit::Event::TouchCardMade { typed: 15, name, .. } if name == "Search")
    ));
    let all = std::fs::read_to_string(&w.log).unwrap();
    assert!(!all.contains("hunter2"));
}

/// The page makes the same bytes: see `web/e2e/phone-agent.spec.ts`.
#[test]
fn signed_bytes_of_a_touch_stay_the_same() {
    let card = TouchCard {
        host: HOST,
        peer: PEER,
        lease: Id([1; 16]),
        nonce: Id([2; 32]),
        made_at: START,
        expires_at: START + 300,
        touch: Touching {
            act: Act::Write,
            text: "h\u{e9}".into(),
            ..asked("Search")
        },
    };
    assert_eq!(
        Id(Approval::challenge(&card)).to_string(),
        "5acf3862f2c9d9619b66b3cd61e23e067ef754f31f55cc370d174ae5b7830fe7"
    );
}

proptest! {
    /// Whatever a screen says, moving a letter from one field to the next gives
    /// other bytes to sign.
    #[test]
    fn fields_never_run_into_each_other(a in "[ -~]{0,20}", b in "[ -~]{0,20}", cut in 0usize..20) {
        let all = format!("{a}{b}");
        let cut = cut.min(all.len());
        let card = |title: &str, role: &str| TouchCard {
            host: HOST, peer: PEER, lease: Id([1; 16]), nonce: Id([2; 32]),
            made_at: 1, expires_at: 2,
            touch: Touching { title: title.into(), role: role.into(), ..asked("n") },
        };
        let (one, two) = (card(&a, &b), card(&all[..cut], &all[cut..]));
        prop_assert_eq!(one == two, one.signing_bytes() == two.signing_bytes());
    }
}
