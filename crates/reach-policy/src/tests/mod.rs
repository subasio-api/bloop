//! A small world to attack: folders, made-up programs, a person with keys, and
//! a runner that only writes down what it was told to run.
mod fuzz;
mod operate;
mod rules;
#[cfg(unix)]
mod system;
mod touch;
#[cfg(windows)]
mod windows;

use crate::approval::{Approval, ApproverKey, KeyKind, Origin, PublicKey};
use crate::run::{Bounds, Ended, Finish, Job, Keys, Listener, RunOutput, Runner};
use crate::session::Clock;
use crate::*;
use ring::signature::{self as rs, KeyPair as _};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::SeqCst},
    },
    time::Duration,
};

const HOST: PeerKey = PeerKey::new([7; 32]);
const PEER: PeerKey = PeerKey::new([8; 32]);
const OTHER: PeerKey = PeerKey::new([9; 32]);
const PAGE: &str = "https://subasio-api.github.io";
const START: u64 = 1_800_000_000;

#[derive(Clone)]
struct Time {
    wall: Arc<AtomicU64>,
    steady: Arc<AtomicU64>,
}
impl Clock for Time {
    fn wall(&self) -> u64 {
        self.wall.load(SeqCst)
    }
    fn steady(&self) -> Duration {
        Duration::from_secs(self.steady.load(SeqCst))
    }
}
impl Time {
    fn pass(&self, seconds: u64) {
        self.wall.fetch_add(seconds, SeqCst);
        self.steady.fetch_add(seconds, SeqCst);
    }
}

#[derive(Clone)]
struct Recorder {
    jobs: Arc<Mutex<Vec<Job>>>,
    sandbox: bool,
}
impl Runner for Recorder {
    fn has_sandbox(&self) -> bool {
        self.sandbox
    }
    fn run(&self, job: &Job, _: &dyn Fn() -> bool) -> std::io::Result<RunOutput> {
        self.jobs.lock().unwrap().push(job.clone());
        Ok(RunOutput {
            how: Ended::Itself,
            code: Some(0),
            stdout: vec![],
            stderr: vec![],
            cut: false,
        })
    }
    fn run_live(
        &self,
        job: &Job,
        _: &dyn Fn() -> bool,
        _: &Keys,
        to: &Arc<dyn Listener>,
    ) -> std::io::Result<Finish> {
        self.jobs.lock().unwrap().push(job.clone());
        to.heard(b"ran");
        Ok(Finish {
            how: Ended::Itself,
            code: Some(0),
        })
    }
}

/// Keeps what a live program said, and how it ended.
#[derive(Default)]
struct Heard {
    said: Mutex<Vec<u8>>,
    end: Mutex<Option<Result<Finish, Denied>>>,
}
impl Listener for Heard {
    fn heard(&self, bytes: &[u8]) {
        assert!(self.end.lock().unwrap().is_none(), "after the end");
        self.said.lock().unwrap().extend(bytes);
    }
    fn ended(&self, how: Result<Finish, Denied>) {
        assert!(self.end.lock().unwrap().replace(how).is_none(), "twice");
    }
}
impl Heard {
    fn until<T>(&self, what: impl Fn(&Self) -> Option<T>) -> T {
        let since = std::time::Instant::now();
        loop {
            if let Some(found) = what(self) {
                return found;
            }
            assert!(since.elapsed() < Duration::from_secs(20), "{}", self.text());
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn end(&self) -> Result<Finish, Denied> {
        self.until(|h| *h.end.lock().unwrap())
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.said.lock().unwrap()).into()
    }
}

struct World {
    owner: Owner,
    gate: Gate,
    kill: KillSwitch,
    time: Time,
    jobs: Arc<Mutex<Vec<Job>>>,
    log: PathBuf,
    /// The allowed folder, with `a.txt`, `sub/b.txt` and hostile links.
    work: PathBuf,
    /// Next to it, with `secret.txt`.
    outside: PathBuf,
    bin: PathBuf,
    _dir: tempfile::TempDir,
}

fn text(path: impl AsRef<Path>) -> String {
    path.as_ref().to_str().unwrap().into()
}

impl World {
    fn new() -> World {
        World::with(true)
    }
    fn with(sandbox: bool) -> World {
        let jobs = Arc::<Mutex<Vec<Job>>>::default();
        let runner = Recorder {
            jobs: jobs.clone(),
            sandbox,
        };
        World::running(Box::new(runner), jobs, false)
    }
    fn running(runner: Box<dyn Runner>, jobs: Arc<Mutex<Vec<Job>>>, waits: bool) -> World {
        let dir = tempfile::tempdir().unwrap();
        let top = path::real(dir.path()).unwrap();
        let make = |name: &str| {
            std::fs::create_dir_all(top.join(name)).unwrap();
            top.join(name)
        };
        let (work, outside, bin) = (make("work"), make("work-outside"), make("bin"));
        let (sub, private) = (make("work/sub"), make("private"));
        std::fs::write(work.join("a.txt"), "a").unwrap();
        std::fs::write(sub.join("b.txt"), "b").unwrap();
        std::fs::write(outside.join("secret.txt"), "secret").unwrap();
        #[cfg(unix)]
        {
            let link = |to: &Path, name: &str| {
                std::os::unix::fs::symlink(to, work.join(name)).unwrap();
            };
            link(&outside, "out");
            link(&outside.join("secret.txt"), "looks-fine.txt");
            link(Path::new("../work-outside"), "sub/up");
            link(Path::new("loop"), "loop");
            link(&sub, "inside");
            link(Path::new("/"), "root");
        }
        for name in ["tool", "git", "other"] {
            program(&bin, name, b"\x7fELF made up");
        }
        program(&bin, "script", b"#!/bin/sh\n");
        let time = Time {
            wall: Arc::new(START.into()),
            steady: Arc::default(),
        };
        let log = private.join("reach.log");
        let (owner, gate, kill) =
            Policy::start_with(HOST, &log, Box::new(time.clone()), runner, waits).unwrap();
        World {
            owner,
            gate,
            kill,
            time,
            jobs,
            log,
            work,
            outside,
            bin,
            _dir: dir,
        }
    }
    fn program(&self, name: &str) -> PathBuf {
        self.bin
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
    }
    fn grant(&self, scope: Scope) -> Grant {
        let rule = |name: &str, args: Vec<Arg>, more_paths| ProgramRule {
            program: self.program(name),
            args,
            more_paths,
        };
        let level1 = scope == Scope::Level1SandboxedOperator;
        Grant {
            peer: PEER,
            scope,
            folders: match scope {
                Scope::Level3TimeBoxedGlass | Scope::Level4Operator => vec![],
                _ => vec![Folder::Any(self.work.clone())],
            },
            programs: match level1 {
                true => vec![
                    rule("tool", vec![Arg::Is("-l".into())], true),
                    rule(
                        "tool",
                        vec![Arg::OneOf(vec!["on".into(), "off".into()])],
                        false,
                    ),
                    rule("git", vec![Arg::Is("status".into())], false),
                    rule("script", vec![], true),
                ],
                false => vec![],
            },
            touches: false,
            lasts: match scope {
                Scope::Level4Operator => scope.longest(),
                _ => Duration::from_secs(20 * 60),
            },
        }
    }
    fn open<L: Level>(&self) -> Session<L> {
        let lease = self.owner.grant(&self.grant(L::SCOPE)).unwrap();
        self.gate.open(PEER, lease).unwrap()
    }
    fn ask(&self, program: &str, args: &[&str]) -> Action {
        Action {
            program: text(self.program(program)),
            args: args.iter().map(|a| a.to_string()).collect(),
            cwd: text(&self.work),
        }
    }
    fn ran(&self) -> Vec<Job> {
        std::mem::take(&mut *self.jobs.lock().unwrap())
    }
    fn events(&self) -> Vec<audit::Event> {
        audit::verify(&self.log, None).unwrap();
        let entries = audit::read(&self.log).unwrap();
        entries.into_iter().map(|e| e.event).collect()
    }
}

fn program(folder: &Path, name: &str, inside: &[u8]) {
    let path = folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&path, inside).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

/// A key as a phone would have it, for tests only.
enum Secret {
    P256(rs::EcdsaKeyPair),
    Ed25519(ed25519_dalek::SigningKey),
}
struct Signer {
    id: Vec<u8>,
    kind: KeyKind,
    secret: Secret,
}

/// What to say in a passkey's answer. The default is an honest one.
struct Say {
    what: &'static str,
    origin: String,
    host: String,
    flags: u8,
    count: u32,
    more: &'static str,
}
impl Default for Say {
    fn default() -> Self {
        Say {
            what: "webauthn.get",
            origin: PAGE.into(),
            host: "subasio-api.github.io".into(),
            flags: 0b1_1101,
            count: 0,
            more: r#","crossOrigin":false"#,
        }
    }
}

impl Signer {
    fn new(kind: KeyKind, p256: bool, id: &str) -> Signer {
        let random = ring::rand::SystemRandom::new();
        let form = match kind {
            KeyKind::Passkey => &rs::ECDSA_P256_SHA256_ASN1_SIGNING,
            KeyKind::WebCrypto | KeyKind::Computer => &rs::ECDSA_P256_SHA256_FIXED_SIGNING,
        };
        let secret = if p256 {
            let made = rs::EcdsaKeyPair::generate_pkcs8(form, &random).unwrap();
            Secret::P256(rs::EcdsaKeyPair::from_pkcs8(form, made.as_ref(), &random).unwrap())
        } else {
            let seed = Id::<32>::random().unwrap().0;
            Secret::Ed25519(ed25519_dalek::SigningKey::from_bytes(&seed))
        };
        Signer {
            id: id.into(),
            kind,
            secret,
        }
    }
    /// One of every kind that counts.
    fn all() -> Vec<Signer> {
        vec![
            Signer::new(KeyKind::Passkey, true, "passkey p256"),
            Signer::new(KeyKind::Passkey, false, "passkey ed25519"),
            Signer::new(KeyKind::WebCrypto, true, "browser p256"),
            Signer::new(KeyKind::WebCrypto, false, "browser ed25519"),
            Signer::new(KeyKind::Computer, false, "computer"),
        ]
    }
    fn public(&self) -> ApproverKey {
        ApproverKey {
            id: self.id.clone(),
            kind: self.kind,
            key: match &self.secret {
                Secret::P256(k) => PublicKey::P256(k.public_key().as_ref().try_into().unwrap()),
                Secret::Ed25519(k) => PublicKey::Ed25519(k.verifying_key().to_bytes()),
            },
            origin: match self.kind {
                KeyKind::Computer => Origin::computer(),
                _ => Origin::parse(PAGE).unwrap(),
            },
        }
    }
    fn raw(&self, message: &[u8]) -> Vec<u8> {
        match &self.secret {
            Secret::P256(k) => {
                let random = ring::rand::SystemRandom::new();
                k.sign(&random, message).unwrap().as_ref().into()
            }
            Secret::Ed25519(k) => {
                use ed25519_dalek::Signer as _;
                k.sign(message).to_bytes().into()
            }
        }
    }
    fn sign(&self, card: &impl Signable) -> Approval {
        self.say(card, Say::default())
    }
    fn say(&self, card: &impl Signable, say: Say) -> Approval {
        let id = self.id.clone();
        if self.kind == KeyKind::Computer {
            let signature = self.raw(&Approval::computer_bytes(card));
            return Approval::Computer { id, signature };
        }
        if self.kind == KeyKind::WebCrypto {
            let signature = self.raw(&Approval::web_crypto_bytes(card, &say.origin));
            let origin = say.origin;
            return Approval::WebCrypto {
                id,
                origin,
                signature,
            };
        }
        let sha = |b: &[u8]| ring::digest::digest(&ring::digest::SHA256, b);
        let challenge = id::base64url::encode(&Approval::challenge(card));
        let client_data = format!(
            r#"{{"type":"{}","challenge":"{challenge}","origin":"{}"{}}}"#,
            say.what, say.origin, say.more
        )
        .into_bytes();
        let mut authenticator_data = sha(say.host.as_bytes()).as_ref().to_vec();
        authenticator_data.push(say.flags);
        authenticator_data.extend(say.count.to_be_bytes());
        let mut message = authenticator_data.clone();
        message.extend(sha(&client_data).as_ref());
        Approval::Passkey {
            id,
            client_data,
            authenticator_data,
            signature: self.raw(&message),
        }
    }
}
