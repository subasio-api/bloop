//! Mandatory updates: whether a signed release must be installed before this
//! copy of Bloop keeps sending and pairing.
//!
//! The update feed (`latest.json` on GitHub Releases) is not signed itself;
//! only the downloads are. So nothing in the feed can make an update
//! mandatory. The rule lives in this build instead:
//!
//! - every newer release is required, a patch as well (the owner's decision for
//!   1.0.0; until 0.6.0 a patch was optional and installed on Quit);
//! - the release must be signed for exactly the version the feed names, so a
//!   feed cannot pass an old signed download off as a newer one.
//!
//! An update only counts as required after its download has been checked
//! against the public key built into Bloop. A feed that cannot be reached, or
//! that names a release with no valid signature, never blocks anything.
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::Serialize;

/// A release number, `major.minor.patch`, with an optional leading `v` and an
/// optional `-rc.N` for a release candidate, which is older than its release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Release {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
    /// The candidate number, or `FINAL`. Last, so that ordering puts every
    /// candidate before its release.
    pub rc: u32,
}

impl Release {
    /// The `rc` of a release that is not a candidate.
    pub const FINAL: u32 = u32::MAX;
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text.strip_prefix('v').unwrap_or(text);
        let number = |part: &str| -> Option<u32> {
            (!part.is_empty() && part.len() <= 9 && part.bytes().all(|b| b.is_ascii_digit()))
                .then(|| part.parse().ok())
                .flatten()
        };
        let (text, rc) = match text.split_once("-rc.") {
            Some((base, candidate)) => (base, number(candidate)?),
            None => (text, Self::FINAL),
        };
        let mut parts = text.split('.');
        let mut next = || number(parts.next()?);
        let release = Release {
            major: next()?,
            minor: next()?,
            patch: next()?,
            rc,
        };
        parts.next().is_none().then_some(release)
    }
    /// The release line: releases on one line work together.
    pub fn line(self) -> (u32, u32) {
        (self.major, self.minor)
    }
}

impl std::fmt::Display for Release {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if self.rc != Self::FINAL {
            write!(f, "-rc.{}", self.rc)?;
        }
        Ok(())
    }
}

/// What an offered update means for this copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// Not newer than this copy; ignored.
    None,
    /// Newer: this copy is below the minimum supported release.
    Required,
}

/// The version a Tauri updater signature is bound to. The signature is the
/// base64 of a minisign signature file; its trusted comment names the
/// version (`version:0.5.0`), and the trusted comment is covered by the
/// signature the updater checks when it downloads.
pub fn signed_version(signature: &str) -> Option<Release> {
    let bytes = STANDARD.decode(signature.trim()).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let comment = text
        .lines()
        .find_map(|line| line.strip_prefix("trusted comment:"))?;
    let mut versions = comment
        .split('\t')
        .filter_map(|field| field.trim().strip_prefix("version:"));
    let version = Release::parse(versions.next()?)?;
    // Two different version fields would be ambiguous.
    versions
        .all(|other| Release::parse(other) == Some(version))
        .then_some(version)
}

/// Waits for a download as long as it gets on, however slow the line is. `None`: nothing
/// came for `patience`.
pub async fn unless_stuck<T>(
    work: impl Future<Output = T>,
    done: impl Fn() -> u64,
    patience: std::time::Duration,
) -> Option<T> {
    tokio::pin!(work);
    loop {
        let before = done();
        match tokio::time::timeout(patience, &mut work).await {
            Ok(got) => return Some(got),
            Err(_) if done() == before => return None,
            Err(_) => {}
        }
    }
}

/// Judge an offered update before downloading it.
pub fn judge(running: &str, offered: &str, signature: &str) -> Result<Need> {
    let running = Release::parse(running).context("This copy has no release number")?;
    let offered = Release::parse(offered).context("The update has no release number")?;
    let signed = signed_version(signature)
        .context("The update is not signed for a release number. Bloop kept this version.")?;
    ensure!(
        signed == offered,
        "The update is signed for {signed}, not {offered}. Bloop kept this version."
    );
    Ok(if offered <= running {
        Need::None
    } else {
        Need::Required
    })
}

/// Where the updater is, as the window shows it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    #[default]
    Idle,
    Checking,
    Downloading,
    Ready,
    Installing,
    Failed,
}

/// The updater's state. `required` is set only once a required release has
/// been downloaded and its signature checked, and stays set for this run:
/// a failed install or a lost connection afterwards never unblocks sending
/// with an outdated copy, it only offers to try again.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct UpdateStatus {
    pub phase: Phase,
    /// The release being fetched or ready; empty when there is none.
    pub version: String,
    pub required: bool,
    pub done: u64,
    pub total: u64,
    pub error: String,
}

impl UpdateStatus {
    /// A check starts. A required release already known stays named.
    pub fn checking(&mut self) {
        self.phase = Phase::Checking;
        self.error.clear();
    }
    /// The feed offered nothing newer, or nothing usable.
    pub fn nothing(&mut self) {
        if self.required {
            // Keep the known requirement; the download must be tried again.
            self.phase = Phase::Failed;
            self.error =
                "The required update is no longer offered. Download Bloop from GitHub.".into();
        } else {
            *self = Self::default();
        }
    }
    pub fn downloading(&mut self, version: Release) {
        self.phase = Phase::Downloading;
        self.version = version.to_string();
        self.done = 0;
        self.total = 0;
        self.error.clear();
    }
    pub fn progress(&mut self, chunk: u64, total: Option<u64>) {
        self.done = self.done.saturating_add(chunk);
        if let Some(total) = total {
            self.total = total;
        }
    }
    /// The download passed its signature check.
    pub fn ready(&mut self, version: Release, need: Need) {
        self.phase = Phase::Ready;
        self.version = version.to_string();
        self.required |= need == Need::Required;
        self.error.clear();
    }
    /// Checking, downloading or installing went wrong. One that was
    /// not verified yet goes quiet and is tried again; a required one stays.
    pub fn failed(&mut self, error: impl Into<String>) {
        if self.required {
            self.phase = Phase::Failed;
            self.error = error.into();
        } else {
            *self = Self::default();
        }
    }
    pub fn installing(&mut self) -> Result<()> {
        ensure!(self.phase == Phase::Ready, "The update is not ready yet");
        self.phase = Phase::Installing;
        Ok(())
    }
    /// The install did not complete. The old copy and every local file stay
    /// as they were; the download is gone and must be fetched again.
    pub fn install_failed(&mut self) {
        self.phase = Phase::Failed;
        self.error = "The update did not install. Your files, history and devices are unchanged. \
                      Try again, or download Bloop from GitHub."
            .into();
    }
    /// Sending and pairing stop until the required release is installed.
    pub fn blocks(&self) -> bool {
        self.required
    }
}

/// May an update install now? Never in the middle of a transfer or a call, or
/// while a phone is using this computer, so installing interrupts nothing.
pub fn may_install(
    status: &UpdateStatus,
    transfers: usize,
    sharing: bool,
    talking: bool,
) -> Result<()> {
    if status.phase != Phase::Ready {
        bail!("The update is not ready yet");
    }
    ensure!(
        transfers == 0,
        "Wait for {} to finish, then update.",
        if transfers == 1 {
            "1 transfer".to_string()
        } else {
            format!("{transfers} transfers")
        }
    );
    ensure!(!sharing, "Stop phone sharing, then update.");
    ensure!(!talking, "Hang up, then update.");
    Ok(())
}

/// The oldest peer release this build still works with. It stays 0.4.2 until
/// the owner raises it; raising it is one edit here, and every check below
/// follows. A peer's release is known from what it says after an offer to a
/// saved device (see `protocol::decode_release`, which leaves every existing
/// wire struct as it was) and from the capability labels saved for its device
/// (`0.4.2`, `0.5.0`, `pwa`, ...). v0.4.2 says nothing and is never guessed.
pub const MIN_PEER: Release = Release {
    major: 0,
    minor: 4,
    patch: 2,
    rc: Release::FINAL,
};

/// The newest release a device's capability labels name, if any label is a
/// release number. Labels such as `pwa` or `msg` are not releases.
pub fn peer_release<'a>(caps: impl IntoIterator<Item = &'a str>) -> Option<Release> {
    caps.into_iter().filter_map(Release::parse).max()
}

/// Is a peer with these capability labels new enough? A peer whose release is
/// not known (a phone page, or a device not yet heard from) is never judged
/// old on a guess; only a release it names itself can fall below `minimum`.
pub fn peer_supported<'a>(caps: impl IntoIterator<Item = &'a str>, minimum: Release) -> bool {
    peer_release(caps).is_none_or(|r| r >= minimum)
}

/// The sentence shown beside a device that is below the minimum, or `None`.
pub fn peer_notice<'a>(
    caps: impl IntoIterator<Item = &'a str>,
    minimum: Release,
) -> Option<String> {
    let release = peer_release(caps).filter(|r| *r < minimum)?;
    Some(format!(
        "This device runs Bloop {release}. Update it to {minimum} or newer to send and receive with it. Its saved files and history are untouched."
    ))
}

/// The release a peer is judged by: the one it said on this connection (see
/// `protocol::decode_release`), else the newest saved for its device. A peer
/// that never said one is not judged at all.
pub fn judged_release<'a>(
    said: Option<&str>,
    caps: impl IntoIterator<Item = &'a str>,
) -> Option<Release> {
    said.and_then(Release::parse).or_else(|| peer_release(caps))
}

/// Why files from a peer that said it runs an outdated release are turned
/// away, as the sender's own window shows it. `None` when it may send.
pub fn refuse_offer<'a>(
    said: Option<&str>,
    caps: impl IntoIterator<Item = &'a str>,
    minimum: Release,
) -> Option<String> {
    let release = judged_release(said, caps).filter(|r| *r < minimum)?;
    Some(format!(
        "The other device needs Bloop {minimum} or newer; this one runs {release}. Update Bloop, then send again."
    ))
}

/// Refuse to start sending to a device known to run an outdated release.
/// Its saved files and history are untouched; only new sending waits.
pub fn ensure_peer_current<'a>(
    said: Option<&str>,
    caps: impl IntoIterator<Item = &'a str>,
    minimum: Release,
) -> Result<()> {
    if let Some(release) = judged_release(said, caps).filter(|r| *r < minimum) {
        bail!(
            "That device runs Bloop {release}. Update it to {minimum} or newer, then send again."
        );
    }
    Ok(())
}

/// Desktop commands that start something new with a peer: sends, retries,
/// quick notes, pairing and phone sharing. Replies, receiving, held files,
/// history and settings are not listed, so they keep working.
pub const GATED_OPS: &[&str] = &[
    "send",
    "send-again",
    "retry",
    "quick-note",
    "message-send",
    "share-ticket",
    "pair-show",
    "pair-join",
    "phone",
];

/// Is this command refused while a required update waits?
pub fn gated(op: &str) -> bool {
    GATED_OPS.contains(&op)
}

/// Refuse new sending and pairing while a required update waits.
pub fn ensure_current(status: &UpdateStatus) -> Result<()> {
    ensure!(
        !status.blocks(),
        "Update Bloop to {} to keep sending and pairing.",
        status.version
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A release has to arrive on a slow line too, or that computer never gets one.
    #[tokio::test]
    async fn a_slow_download_arrives_and_a_stuck_one_is_given_up() {
        use std::{
            sync::atomic::{AtomicU64, Ordering::Relaxed},
            time::Duration,
        };
        let done = AtomicU64::new(0);
        let some = async |pieces: u64| {
            for _ in 0..pieces {
                tokio::time::sleep(Duration::from_millis(50)).await;
                done.fetch_add(1000, Relaxed);
            }
        };
        let patience = Duration::from_millis(500);
        let at = || done.load(Relaxed);
        assert!(unless_stuck(some(30), at, patience).await.is_some());
        let stuck = async {
            some(5).await;
            std::future::pending::<()>().await
        };
        assert!(unless_stuck(stuck, at, patience).await.is_none());
    }

    /// A Tauri updater signature as the release workflow writes it.
    fn signature(comment: &str) -> String {
        STANDARD.encode(format!(
            "untrusted comment: signature from tauri secret key\n\
             RUTmNoe3cJpz7Q==\n\
             trusted comment: {comment}\n\
             c2lnbmF0dXJl\n"
        ))
    }

    #[test]
    fn a_release_candidate_is_older_than_its_release() {
        let rc = |text: &str| Release::parse(text).expect(text);
        assert_eq!(rc("0.6.0-rc.1").to_string(), "0.6.0-rc.1");
        assert_eq!(rc("0.6.0-rc.1").line(), (0, 6));
        assert!(rc("0.5.9") < rc("0.6.0-rc.1"));
        assert!(rc("0.6.0-rc.1") < rc("0.6.0-rc.2"));
        assert!(rc("0.6.0-rc.2") < rc("0.6.0"));
        for bad in [
            "0.6.0-rc",
            "0.6.0-rc.",
            "0.6.0-rc.x",
            "0.6.0-rc.1.2",
            "0.6-rc.1",
        ] {
            assert_eq!(Release::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn release_numbers_are_strict() {
        assert_eq!(
            Release::parse("v0.5.0"),
            Some(Release {
                major: 0,
                minor: 5,
                patch: 0,
                rc: Release::FINAL
            })
        );
        assert_eq!(Release::parse(" 1.20.3 ").unwrap().to_string(), "1.20.3");
        for bad in [
            "",
            "0.5",
            "0.5.0.1",
            "0.5.x",
            "0.5.0-beta",
            "-1.0.0",
            "0..1",
            "1.2.3 4",
        ] {
            assert_eq!(Release::parse(bad), None, "{bad}");
        }
        assert!(Release::parse("0.10.0") > Release::parse("0.9.9"));
    }

    #[test]
    fn the_signed_version_comes_from_the_trusted_comment() {
        let sig = signature("timestamp:1767000000\tfile:Bloop.app.tar.gz\tversion:0.5.0");
        assert_eq!(signed_version(&sig), Release::parse("0.5.0"));
        // An untrusted comment never counts.
        let untrusted = STANDARD.encode("untrusted comment: version:9.9.9\nabc\n");
        assert_eq!(signed_version(&untrusted), None);
        assert_eq!(signed_version(&signature("timestamp:1\tfile:x")), None);
        assert_eq!(
            signed_version(&signature("version:0.5.0\tversion:0.6.0")),
            None
        );
        assert_eq!(signed_version("not base64 at all!"), None);
    }

    #[test]
    fn every_newer_release_is_required() -> Result<()> {
        let sig = |v: &str| signature(&format!("timestamp:1\tfile:Bloop.app.tar.gz\tversion:{v}"));
        assert_eq!(judge("0.4.2", "0.5.0", &sig("0.5.0"))?, Need::Required);
        assert_eq!(judge("0.4.2", "1.0.0", &sig("1.0.0"))?, Need::Required);
        assert_eq!(judge("1.0.0", "1.0.1", &sig("1.0.1"))?, Need::Required);
        assert_eq!(judge("1.0.0-rc.1", "1.0.0", &sig("1.0.0"))?, Need::Required);
        // Never a downgrade, never the same release again.
        assert_eq!(judge("0.5.0", "0.5.0", &sig("0.5.0"))?, Need::None);
        assert_eq!(judge("0.5.1", "0.4.9", &sig("0.4.9"))?, Need::None);
        Ok(())
    }

    #[test]
    fn a_feed_cannot_relabel_a_signed_download() {
        // An old signed download offered as a new release is refused.
        let old = signature("timestamp:1\tfile:Bloop.app.tar.gz\tversion:0.4.2");
        assert!(judge("0.4.1", "0.5.0", &old).is_err());
        // A signature with no bound version is refused too.
        assert!(judge("0.4.2", "0.5.0", &signature("timestamp:1\tfile:x")).is_err());
        assert!(judge("0.4.2", "not a release", &old).is_err());
    }

    #[test]
    fn only_a_verified_required_download_blocks() {
        let v = Release::parse("0.5.0").unwrap();
        let mut s = UpdateStatus::default();
        s.checking();
        s.downloading(v);
        s.progress(10, Some(100));
        s.progress(15, None);
        assert_eq!((s.done, s.total), (25, 100));
        assert!(
            !s.blocks(),
            "nothing blocks before the signature is checked"
        );
        // A failed download of a not-yet-verified release goes quiet.
        s.failed("Download failed");
        assert_eq!(s, UpdateStatus::default());
        assert!(ensure_current(&s).is_ok());

        s.downloading(v);
        s.ready(v, Need::Required);
        assert!(s.blocks());
        assert!(
            ensure_current(&s)
                .unwrap_err()
                .to_string()
                .contains("0.5.0")
        );
        // Losing the connection or the release afterwards keeps the block.
        s.checking();
        s.failed("Offline");
        assert!(s.blocks());
        assert_eq!(s.phase, Phase::Failed);
        s.nothing();
        assert!(s.blocks());
        assert_eq!(s.phase, Phase::Failed);
    }

    #[test]
    fn a_required_update_stops_new_sends_pairing_and_phone_sharing_only() {
        let v = Release::parse("0.5.0").unwrap();
        let mut s = UpdateStatus::default();
        s.downloading(v);
        s.ready(v, Need::Required);
        for op in [
            "send",
            "send-again",
            "retry",
            "quick-note",
            "message-send",
            "share-ticket",
            "pair-show",
            "pair-join",
            "phone",
        ] {
            assert!(gated(op), "{op} must stop");
            assert!(ensure_current(&s).is_err());
        }
        for op in [
            "reply",
            "messages",
            "receive",
            "accept-only",
            "unpack-held",
            "discard-held",
            "snapshot",
            "update-install",
            "update-check",
            "reveal",
            "folder",
            "relay",
            "pair-end",
            "cancel-prepare",
        ] {
            assert!(!gated(op), "{op} must keep working");
        }
    }

    #[test]
    fn peers_below_the_minimum_are_named_and_unknown_peers_are_not_guessed() {
        let min = Release::parse("0.5.0").unwrap();
        assert!(!peer_supported(["0.4.2"], min));
        assert!(
            peer_supported(["0.4.2", "0.5.0"], min),
            "the newest label counts"
        );
        assert!(peer_supported(["0.5.1"], min));
        // No release label: a phone page or a device not heard from yet.
        assert!(peer_supported(["pwa", "msg"], min));
        assert!(peer_supported([], min));
        assert_eq!(
            peer_release(["pwa", "0.4.2", "0.4.9"]),
            Release::parse("0.4.9")
        );
        let notice = peer_notice(["0.4.2"], min).unwrap();
        assert!(
            notice.contains("0.4.2") && notice.contains("0.5.0"),
            "{notice}"
        );
        assert!(notice.contains("untouched"));
        assert_eq!(peer_notice(["0.5.0"], min), None);
        assert_eq!(peer_notice(["pwa"], min), None);
    }

    #[test]
    fn the_current_minimum_still_accepts_v042() {
        assert_eq!(MIN_PEER.to_string(), "0.4.2");
        assert!(peer_supported(["0.4.2"], MIN_PEER));
        assert!(peer_notice(["0.4.2"], MIN_PEER).is_none());
        assert!(!peer_supported(["0.4.1"], MIN_PEER));
    }

    #[test]
    fn what_a_peer_says_on_the_wire_wins_over_what_was_saved() {
        let min = Release::parse("0.5.0").unwrap();
        // Said on this connection beats an older saved label, both ways.
        assert_eq!(
            judged_release(Some("0.5.1"), ["0.4.2"]),
            Release::parse("0.5.1")
        );
        assert_eq!(
            judged_release(Some("0.4.9"), ["0.5.0"]),
            Release::parse("0.4.9")
        );
        // Nothing usable said: the saved label decides; nothing at all: no judgement.
        assert_eq!(
            judged_release(Some("v9"), ["0.4.2"]),
            Release::parse("0.4.2")
        );
        assert_eq!(judged_release(None, ["pwa"]), None);

        assert!(refuse_offer(Some("0.5.0"), [], min).is_none());
        let why = refuse_offer(Some("0.4.9"), ["pwa"], min).unwrap();
        assert!(why.contains("0.5.0") && why.contains("0.4.9"), "{why}");
        assert!(refuse_offer(None, ["0.4.2"], min).is_some());
        assert!(refuse_offer(None, ["pwa"], min).is_none(), "never a guess");
        assert!(
            refuse_offer(None, [], min).is_none(),
            "a v0.4.2 peer says nothing"
        );

        assert!(ensure_peer_current(None, ["0.5.0"], min).is_ok());
        let e = ensure_peer_current(None, ["0.4.2"], min)
            .unwrap_err()
            .to_string();
        assert!(e.contains("0.4.2") && e.contains("0.5.0"), "{e}");
        assert!(ensure_peer_current(Some("0.5.0"), ["0.4.2"], min).is_ok());
    }

    /// The phone page judges and states releases with the numbers in
    /// `protocol`; they must never drift from the desktop's.
    #[test]
    fn the_phone_and_desktop_share_one_minimum_and_one_release() {
        assert_eq!(MIN_PEER.to_string(), protocol::MIN_PEER_RELEASE);
        let desktop = include_str!("../../../src-tauri/Cargo.toml");
        let version = desktop
            .lines()
            .find_map(|l| l.strip_prefix("version = \""))
            .and_then(|l| l.strip_suffix('"'))
            .expect("the desktop package names its version");
        assert_eq!(
            version,
            protocol::RELEASE,
            "bump protocol::RELEASE with the app"
        );
        let conf = include_str!("../../../src-tauri/tauri.conf.json");
        assert!(
            conf.contains(&format!("\"version\": \"{}\"", protocol::RELEASE)),
            "tauri.conf.json names the same release"
        );
    }

    #[test]
    fn the_current_minimum_refuses_nobody_that_speaks_v042() {
        for said in [None, Some("0.4.2"), Some("0.5.0")] {
            assert!(refuse_offer(said, ["0.4.2"], MIN_PEER).is_none());
            assert!(ensure_peer_current(said, ["0.4.2"], MIN_PEER).is_ok());
        }
        assert!(refuse_offer(Some("0.4.1"), [], MIN_PEER).is_some());
    }

    /// A download of a required release cut off part way (a lost connection,
    /// or no room for it): nothing half-fetched can be installed, the block
    /// and the release stay named, and the retry starts from zero.
    #[test]
    fn an_interrupted_required_download_keeps_the_block_and_retries_cleanly() -> Result<()> {
        let v = Release::parse("0.5.0").unwrap();
        let mut s = UpdateStatus::default();
        s.downloading(v);
        s.ready(v, Need::Required);
        // The first download was lost with a failed install; fetch again.
        s.installing()?;
        s.install_failed();
        s.checking();
        s.downloading(v);
        s.progress(40, Some(100));
        s.failed("Bloop could not download the update. Check the connection and try again.");
        assert_eq!(s.phase, Phase::Failed);
        assert!(s.blocks());
        assert_eq!(s.version, "0.5.0");
        assert!(s.error.contains("try again"), "{}", s.error);
        assert!(
            may_install(&s, 0, false, false).is_err(),
            "nothing partial installs"
        );
        assert!(s.installing().is_err());
        assert!(
            ensure_current(&s)
                .unwrap_err()
                .to_string()
                .contains("0.5.0")
        );
        // The retry counts from zero, not from the bytes that were lost.
        s.checking();
        assert!(s.error.is_empty());
        s.downloading(v);
        assert_eq!((s.done, s.total), (0, 0));
        s.progress(100, Some(100));
        s.ready(v, Need::Required);
        may_install(&s, 0, false, false)?;
        Ok(())
    }

    #[test]
    fn installing_waits_for_transfers_and_failure_can_be_retried() -> Result<()> {
        let v = Release::parse("0.5.0").unwrap();
        let mut s = UpdateStatus::default();
        assert!(
            may_install(&s, 0, false, false).is_err(),
            "nothing to install"
        );
        s.downloading(v);
        s.ready(v, Need::Required);
        let call = may_install(&s, 0, false, true).unwrap_err().to_string();
        assert!(call.contains("Hang up"), "{call}");
        let busy = may_install(&s, 2, false, false).unwrap_err().to_string();
        assert!(busy.contains("2 transfers"), "{busy}");
        assert!(
            may_install(&s, 1, false, false)
                .unwrap_err()
                .to_string()
                .contains("1 transfer")
        );
        assert!(
            may_install(&s, 0, true, false)
                .unwrap_err()
                .to_string()
                .contains("phone")
        );
        may_install(&s, 0, false, false)?;
        s.installing()?;
        assert!(s.installing().is_err(), "one install at a time");
        s.install_failed();
        assert_eq!(s.phase, Phase::Failed);
        assert!(s.error.contains("unchanged"));
        assert!(s.blocks(), "a failed install keeps the requirement");
        assert!(
            may_install(&s, 0, false, false).is_err(),
            "download again first"
        );
        s.checking();
        s.downloading(v);
        s.ready(v, Need::Required);
        may_install(&s, 0, false, false)?;
        Ok(())
    }
}
