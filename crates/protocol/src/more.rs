//! What may follow [`Extra`](crate::Extra) after an offer: small previews of
//! images and what the sender intends for the transfer.
//!
//! It never widens a wire struct. On the wire an offer reads
//! `message, Extra, More`, each written by postcard one after the other, so:
//! - v0.4.2 reads the message and ignores everything after it;
//! - builds that know `Extra` but not `More` read `Extra` and ignore the rest;
//! - later versions add fields at the end of `More`, which this one ignores.
//!
//! Nothing here is trusted. [`More::checked`] drops what does not fit the
//! rules, and previews are dropped unless the sender is a saved device.
use crate::Manifest;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// One preview for one file of the manifest.
#[derive(Clone, Default, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Thumb {
    /// The file's position among all manifest entries, folders included.
    pub entry: u32,
    /// A complete JPEG, PNG or WebP image, made by the sender.
    pub bytes: Vec<u8>,
}

#[derive(Clone, Default, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct More {
    /// 0 means "nothing here", which is also what a missing block reads as.
    pub v: u8,
    /// The sender agrees that the files may wait in the receiver's holding
    /// area if nobody answers in time.
    pub held_ok: bool,
    /// How long the sender would like held files kept, in seconds. 0 when
    /// they have no wish. The receiver's own limit always wins.
    pub expiry_hint: u64,
    /// A short line of the note for notifications. The full note is
    /// `Extra::message`.
    pub note_preview: String,
    pub thumbs: Vec<Thumb>,
}

impl More {
    pub const VERSION: u8 = 1;
    /// The most bytes of one preview. **[Default]** 32 KB.
    pub const THUMB_BYTES: usize = 32 * 1024;
    /// The most previews in one offer.
    pub const THUMBS: usize = 12;
    /// The longest note preview, in characters.
    pub const PREVIEW: usize = 140;
    /// The longest expiry a sender may hint at: 30 days.
    pub const EXPIRY: u64 = 30 * 24 * 60 * 60;

    /// A block of this version with nothing in it yet.
    pub fn new() -> Self {
        Self {
            v: Self::VERSION,
            ..Self::default()
        }
    }
    /// Nothing worth sending: the offer is then written exactly as before.
    pub fn is_empty(&self) -> bool {
        self.v == 0
            || (!self.held_ok
                && self.expiry_hint == 0
                && self.note_preview.is_empty()
                && self.thumbs.is_empty())
    }
    /// Never trust what another device says. `saved` is whether the sender
    /// is a device this one has saved: strangers never get previews shown.
    pub fn checked(self, m: &Manifest, saved: bool) -> Self {
        if self.v == 0 {
            return Self::default();
        }
        let note_preview = self
            .note_preview
            .chars()
            .filter(|c| !c.is_control())
            .take(Self::PREVIEW)
            .collect::<String>()
            .trim()
            .to_owned();
        let mut seen = HashSet::new();
        let thumbs = if saved {
            self.thumbs
                .into_iter()
                .filter(|t| {
                    t.bytes.len() <= Self::THUMB_BYTES
                        && image_kind(&t.bytes).is_some()
                        && m.0.get(t.entry as usize).is_some_and(|e| !e.dir)
                        && seen.insert(t.entry)
                })
                .take(Self::THUMBS)
                .collect()
        } else {
            vec![]
        };
        Self {
            v: self.v,
            held_ok: self.held_ok,
            expiry_hint: self.expiry_hint.min(Self::EXPIRY),
            note_preview,
            thumbs,
        }
    }
    /// The preview for this manifest entry, if one passed the checks.
    pub fn thumb(&self, entry: usize) -> Option<&Thumb> {
        self.thumbs.iter().find(|t| t.entry as usize == entry)
    }
}

/// The longest release label read from another device.
pub const RELEASE_LEN: usize = 16;

/// The first field written after [`More`]: the sender's release number, as
/// `major.minor.patch`. Byte for byte it is a later field at the end of
/// `More`, so every reader above ignores it. Only a strict release number
/// counts; anything else reads as "not said", never as an error.
pub fn release_label(text: &str) -> Option<String> {
    let number = |p: &str| !p.is_empty() && p.len() <= 4 && p.bytes().all(|b| b.is_ascii_digit());
    let (base, candidate) = match text.split_once("-rc.") {
        Some((base, candidate)) => (base, Some(candidate)),
        None => (text, None),
    };
    let parts: Vec<&str> = base.split('.').collect();
    (text.len() <= RELEASE_LEN
        && parts.len() == 3
        && parts.iter().all(|p| number(p))
        && candidate.is_none_or(number))
    .then(|| text.to_owned())
}

/// The release of this Bloop build. The phone page states it after its offers
/// (the desktop states its package version, which a test keeps equal).
pub const RELEASE: &str = "0.6.0-rc.1";
/// The oldest peer release this build works with, for the phone page. The
/// desktop's `transfer_core::update::MIN_PEER` is the same number, which a test
/// keeps equal; raising the minimum is the owner's decision.
pub const MIN_PEER_RELEASE: &str = "0.4.2";

/// A strict release number as comparable parts. A release candidate sorts
/// before its release.
fn release_parts(text: &str) -> Option<(u32, u32, u32, u32)> {
    let text = release_label(text)?;
    let (base, candidate) = match text.split_once("-rc.") {
        Some((base, candidate)) => (base, candidate.parse().ok()?),
        None => (text.as_str(), u32::MAX),
    };
    let mut p = base.split('.').map(|p| p.parse::<u32>().ok());
    Some((p.next()??, p.next()??, p.next()??, candidate))
}

/// Is `release` a strict release number below `minimum`? Anything that is not
/// a release number is never judged old.
pub fn release_below(release: &str, minimum: &str) -> bool {
    match (release_parts(release), release_parts(minimum)) {
        (Some(r), Some(m)) => r < m,
        _ => false,
    }
}

/// Why the phone turns away a computer that said it runs an outdated release,
/// or `None`. A computer that said nothing (v0.4.2) is never guessed at.
pub fn outdated_peer(said: Option<&str>, minimum: &str) -> Option<String> {
    let said = said.filter(|r| release_below(r, minimum))?;
    Some(format!(
        "That computer runs Bloop {said}. Update Bloop there to {minimum} or newer, then try again. Nothing was transferred or changed."
    ))
}

/// The image type, read from the bytes themselves and never from a name.
pub fn image_kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 4 && bytes[..3] == [0xff, 0xd8, 0xff] {
        Some("image/jpeg")
    } else if bytes.len() >= 8 && bytes[..8] == *b"\x89PNG\r\n\x1a\n" {
        Some("image/png")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Standard base64 with padding, for handing previews to a web page.
pub fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (c.get(1).copied().unwrap_or(0) as u32) << 8
            | c.get(2).copied().unwrap_or(0) as u32;
        out.push(ABC[(n >> 18) as usize & 63] as char);
        out.push(ABC[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            ABC[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            ABC[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Entry;

    fn jpeg(n: usize) -> Vec<u8> {
        let mut b = vec![0xff, 0xd8, 0xff, 0xe0];
        b.resize(n.max(4), 7);
        b
    }
    fn png() -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
        b.extend([0; 8]);
        b
    }
    fn webp() -> Vec<u8> {
        let mut b = b"RIFF\0\0\0\0WEBPVP8 ".to_vec();
        b.extend([0; 4]);
        b
    }
    fn manifest() -> Manifest {
        let e = |name: &str, dir: bool| Entry {
            name: name.into(),
            size: if dir { 0 } else { 10 },
            hash: [0; 32],
            dir,
        };
        Manifest(vec![
            e("Trip", true),
            e("Trip/a.jpg", false),
            e("Trip/b.png", false),
            e("Trip/c.webp", false),
        ])
    }
    fn thumb(entry: u32, bytes: Vec<u8>) -> Thumb {
        Thumb { entry, bytes }
    }

    #[test]
    fn image_types_come_from_the_bytes() {
        assert_eq!(image_kind(&jpeg(10)), Some("image/jpeg"));
        assert_eq!(image_kind(&png()), Some("image/png"));
        assert_eq!(image_kind(&webp()), Some("image/webp"));
        assert_eq!(image_kind(b"<svg onload=alert(1)>"), None);
        assert_eq!(image_kind(b"GIF89a......"), None);
        assert_eq!(image_kind(b"RIFF\0\0\0\0WAVEfmt "), None, "audio, not WebP");
        assert_eq!(image_kind(&[]), None);
        assert_eq!(image_kind(&[0xff, 0xd8]), None, "cut short");
    }

    #[test]
    fn good_previews_from_a_saved_device_pass() {
        let more = More {
            thumbs: vec![thumb(1, jpeg(100)), thumb(2, png()), thumb(3, webp())],
            ..More::new()
        };
        let got = more.clone().checked(&manifest(), true);
        assert_eq!(got.thumbs, more.thumbs);
        assert_eq!(got.thumb(2).map(|t| t.bytes.clone()), Some(png()));
        assert!(got.thumb(0).is_none());
    }

    #[test]
    fn a_stranger_never_gets_previews_shown() {
        let more = More {
            held_ok: true,
            thumbs: vec![thumb(1, jpeg(100))],
            ..More::new()
        };
        let got = more.checked(&manifest(), false);
        assert!(got.thumbs.is_empty());
        assert!(got.held_ok, "the rest is still read");
    }

    #[test]
    fn malicious_previews_are_dropped() {
        let more = More {
            thumbs: vec![
                thumb(1, jpeg(More::THUMB_BYTES + 1)),     // oversized
                thumb(2, b"<svg onload=alert(1)>".into()), // wrong type
                thumb(0, jpeg(10)),                        // a folder
                thumb(4, jpeg(10)),                        // past the end
                thumb(u32::MAX, jpeg(10)),                 // far past the end
                thumb(3, webp()),
                thumb(3, jpeg(10)), // a second for the same file
            ],
            ..More::new()
        };
        let got = more.checked(&manifest(), true);
        assert_eq!(got.thumbs, vec![thumb(3, webp())]);
        // Exactly at the cap is fine.
        let edge = More {
            thumbs: vec![thumb(1, jpeg(More::THUMB_BYTES))],
            ..More::new()
        };
        assert_eq!(edge.checked(&manifest(), true).thumbs.len(), 1);
    }

    #[test]
    fn at_most_twelve_previews() {
        let m = Manifest(
            (0..40)
                .map(|i| Entry {
                    name: format!("{i}.jpg"),
                    size: 1,
                    hash: [0; 32],
                    dir: false,
                })
                .collect(),
        );
        let more = More {
            thumbs: (0..40).map(|i| thumb(i, jpeg(8))).collect(),
            ..More::new()
        };
        let got = more.checked(&m, true);
        assert_eq!(got.thumbs.len(), More::THUMBS);
        assert_eq!(got.thumbs[0].entry, 0);
    }

    #[test]
    fn intent_is_cleaned_and_bounded() {
        let more = More {
            held_ok: true,
            expiry_hint: u64::MAX,
            note_preview: format!("  hi\u{7}\u{1b}[31m {}", "x".repeat(500)),
            ..More::new()
        };
        let got = more.checked(&manifest(), true);
        assert!(got.held_ok);
        assert_eq!(got.expiry_hint, More::EXPIRY);
        assert!(got.note_preview.starts_with("hi[31m x"));
        assert!(got.note_preview.chars().count() <= More::PREVIEW);
        assert!(!got.note_preview.chars().any(char::is_control));
    }

    #[test]
    fn version_zero_means_nothing() {
        let more = More {
            v: 0,
            held_ok: true,
            thumbs: vec![thumb(1, jpeg(10))],
            ..More::default()
        };
        assert!(more.is_empty());
        assert_eq!(more.checked(&manifest(), true), More::default());
        assert!(More::new().is_empty());
        assert!(
            !More {
                held_ok: true,
                ..More::new()
            }
            .is_empty()
        );
    }

    #[test]
    fn only_strict_release_numbers_are_read() {
        assert_eq!(release_label("0.5.0").as_deref(), Some("0.5.0"));
        assert_eq!(release_label("10.20.300").as_deref(), Some("10.20.300"));
        for bad in [
            "",
            "0.5",
            "0.5.0.1",
            "v0.5.0",
            "0.5.0-beta",
            " 0.5.0",
            "0..0",
            "0.5.x",
            "99999.0.0",
            "0.5.0\n",
        ] {
            assert_eq!(release_label(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_release_candidate_can_be_said_and_is_older_than_its_release() {
        assert_eq!(release_label("0.6.0-rc.1").as_deref(), Some("0.6.0-rc.1"));
        assert!(release_below("0.6.0-rc.1", "0.6.0"));
        assert!(release_below("0.6.0-rc.1", "0.6.0-rc.2"));
        assert!(!release_below("0.6.0-rc.1", "0.5.0"));
        for bad in ["0.6.0-rc", "0.6.0-rc.", "0.6.0-rc.x", "0.6.0-rc.1.2"] {
            assert_eq!(release_label(bad), None, "{bad}");
        }
    }

    #[test]
    fn releases_compare_by_number_and_unknown_is_never_old() {
        assert!(release_below("0.4.1", "0.4.2"));
        assert!(release_below("0.9.9", "0.10.0"));
        assert!(!release_below("0.4.2", "0.4.2"));
        assert!(!release_below("0.5.0", "0.4.2"));
        for odd in ["", "0.4", "v0.1.0", "0.1.0-beta", "x"] {
            assert!(!release_below(odd, "0.4.2"), "{odd:?}");
        }
        assert!(!release_below("0.1.0", "not a release"));
        assert!(release_label(RELEASE).is_some());
        assert!(
            !release_below(RELEASE, MIN_PEER_RELEASE),
            "this build accepts itself"
        );
    }

    #[test]
    fn the_phone_refuses_only_a_computer_that_said_an_old_release() {
        assert_eq!(outdated_peer(None, "0.5.0"), None, "v0.4.2 says nothing");
        assert_eq!(outdated_peer(Some("0.5.0"), "0.5.0"), None);
        assert_eq!(outdated_peer(Some("junk"), "0.5.0"), None);
        let why = outdated_peer(Some("0.4.9"), "0.5.0").unwrap();
        assert!(why.contains("0.4.9") && why.contains("0.5.0"), "{why}");
        assert!(why.contains("Nothing was transferred"));
        // The current minimum refuses no computer that speaks v0.4.2.
        assert_eq!(outdated_peer(Some("0.4.2"), MIN_PEER_RELEASE), None);
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe, 0xfd]), "//79");
    }
}
