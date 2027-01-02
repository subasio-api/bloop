//! Messages of `bloop/1`, each with its length in front.
use crate::{Digest, Extra, Manifest, More};
use anyhow::{Result, ensure};
use iroh::endpoint::{RecvStream, SendStream};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Serialize, Deserialize)]
pub enum Hello {
    Get(Digest),
    Offer(Manifest),
}
// Why a connection was closed. QUIC carries this beside the message format, so
// older versions simply see a closed connection.
pub const CANCELED: u32 = 10;
pub const FAILED: u32 = 11;
pub const BUSY: u32 = 12;
/// Asked for in place of a file position: the receiver is keeping the files
/// in its holding area until its person reviews them. Only sent to senders
/// whose [`More`] said `held_ok`, which read it as a notice, not a file.
/// v0.4.2 senders never get it.
pub const HELD: u32 = u32::MAX;
/// Asked for in place of a file position: the receiver says on this stream, again and
/// again, how many bytes are there and how many of them were there before, as two
/// numbers of 8 bytes. Only sent to senders that said their release. Older ones
/// take it for a file that they do not have, and go on.
pub const TOLD: u32 = u32::MAX - 2;
/// The same between two computers of one person: what both say to get onto a fast lane.
pub const HELP: u32 = u32::MAX - 3;

/// The largest message either side writes or reads.
pub const LIMIT: usize = 16 << 20;

/// The bytes of one message, without its length. Send `(message, &extra)` to
/// add the extra after it: postcard writes a pair as one value followed by
/// the other, so the message bytes stay exactly what v0.4.2 expects.
pub fn encode<T: Serialize>(x: &T) -> Result<Vec<u8>> {
    let bytes = postcard::to_stdvec(x)?;
    ensure!(bytes.len() <= LIMIT, "Manifest too large");
    Ok(bytes)
}
/// A message and what may follow it. Older versions send nothing after it,
/// and anything that does not read as [`Extra`] counts as no extra at all.
pub fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<(T, Extra)> {
    let (message, extra, _) = decode_more(bytes)?;
    Ok((message, extra))
}
/// A message, its [`Extra`] and the [`More`] after that. Anything missing or
/// unreadable after the message reads as empty, never as an error. Send
/// `(message, &extra, &more)` to write all three, and leave `more` off when
/// [`More::is_empty`], so the bytes stay exactly as before.
pub fn decode_more<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<(T, Extra, More)> {
    let (message, extra, more, _) = decode_release(bytes)?;
    Ok((message, extra, more))
}
/// [`decode_more`], with the sender's release number when it wrote one (see
/// [`release_label`](crate::release_label)). Send
/// `(message, &extra, &more, release)` to write it; it only ever follows a
/// `More` of version 1 or later, so v0.4.2 and earlier 0.5 builds read the
/// message, note and previews exactly as before.
pub fn decode_release<T: serde::de::DeserializeOwned>(
    bytes: &[u8],
) -> Result<(T, Extra, More, Option<String>)> {
    let (message, rest) = postcard::take_from_bytes(bytes)?;
    let Ok((extra, rest)) = postcard::take_from_bytes::<Extra>(rest) else {
        return Ok((message, Extra::default(), More::default(), None));
    };
    let Some((more, rest)) = postcard::take_from_bytes::<More>(rest)
        .ok()
        .filter(|(m, _)| m.v >= 1)
    else {
        return Ok((message, extra, More::default(), None));
    };
    let release = postcard::take_from_bytes::<String>(rest)
        .ok()
        .and_then(|(r, _)| crate::release_label(&r));
    Ok((message, extra, more, release))
}

pub async fn send<T: Serialize>(s: &mut SendStream, x: &T) -> Result<()> {
    let bytes = encode(x)?;
    s.write_u32(bytes.len() as u32).await?;
    s.write_all(&bytes).await?;
    Ok(())
}
/// Read a message and what may follow it. Older versions send nothing after it
/// and skip what we add, so both directions keep working.
pub async fn read<T: serde::de::DeserializeOwned>(r: &mut RecvStream) -> Result<(T, Extra)> {
    let (message, extra, _) = read_more(r).await?;
    Ok((message, extra))
}
/// [`read`], with the [`More`] block too. Check it with [`More::checked`].
pub async fn read_more<T: serde::de::DeserializeOwned>(
    r: &mut RecvStream,
) -> Result<(T, Extra, More)> {
    let (message, extra, more, _) = read_release(r).await?;
    Ok((message, extra, more))
}
/// [`read_more`], with the sender's release number when it said one.
pub async fn read_release<T: serde::de::DeserializeOwned>(
    r: &mut RecvStream,
) -> Result<(T, Extra, More, Option<String>)> {
    let n = r.read_u32().await? as usize;
    ensure!(n <= LIMIT, "Oversized message");
    let mut bytes = vec![0; n];
    r.read_exact(&mut bytes).await?;
    decode_release(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Entry;

    fn manifest() -> Manifest {
        Manifest(vec![
            Entry {
                name: "Trip".into(),
                size: 0,
                hash: [0; 32],
                dir: true,
            },
            Entry {
                name: "Trip/a.jpg".into(),
                size: 1234,
                hash: [7; 32],
                dir: false,
            },
        ])
    }
    fn extra(message: &str) -> Extra {
        Extra {
            message: message.into(),
            modified: vec![0, 1_700_000_000],
            executable: vec![false, false],
        }
    }
    fn offer_name(h: Hello) -> Vec<String> {
        match h {
            Hello::Offer(m) => m.0.into_iter().map(|e| e.name).collect(),
            Hello::Get(_) => panic!("expected an offer"),
        }
    }

    /// The note never widens a wire struct: the bytes of the offer are the
    /// same with or without it, and the note only follows them.
    #[test]
    fn a_note_only_trails_the_offer() {
        let plain = encode(&Hello::Offer(manifest())).unwrap();
        let noted = encode(&(Hello::Offer(manifest()), &extra("Final cut"))).unwrap();
        assert!(noted.len() > plain.len());
        assert_eq!(&noted[..plain.len()], &plain[..]);
        assert_eq!(
            &noted[plain.len()..],
            &encode(&extra("Final cut")).unwrap()[..]
        );

        // The same holds for the reply a sender gives to a `Get`.
        let plain = encode(&manifest()).unwrap();
        let noted = encode(&(&manifest(), &extra("hi"))).unwrap();
        assert_eq!(&noted[..plain.len()], &plain[..]);
    }

    /// A v0.4.2 reader takes the message alone and never sees the note.
    #[test]
    fn an_older_reader_skips_the_note() {
        let noted = encode(&(Hello::Offer(manifest()), &extra("Final cut"))).unwrap();
        let old: Hello = postcard::from_bytes(&noted).unwrap();
        assert_eq!(offer_name(old), ["Trip", "Trip/a.jpg"]);
        let noted = encode(&(&manifest(), &extra("hi"))).unwrap();
        let old: Manifest = postcard::from_bytes(&noted).unwrap();
        assert_eq!(old.0.len(), 2);
    }

    /// The note arrives whole, with dates and flags beside it.
    #[test]
    fn a_note_round_trips() {
        let note = "Final cut,\nuse this one 🎬";
        let noted = encode(&(Hello::Offer(manifest()), &extra(note))).unwrap();
        let (hello, got): (Hello, Extra) = decode(&noted).unwrap();
        assert_eq!(offer_name(hello).len(), 2);
        assert_eq!(got.message, note);
        assert_eq!(got.modified, [0, 1_700_000_000]);
        assert_eq!(got.executable, [false, false]);
    }

    /// A v0.4.2 sender writes no extra; we read an empty one, not an error.
    #[test]
    fn an_older_sender_means_no_note() {
        let plain = encode(&Hello::Offer(manifest())).unwrap();
        let (hello, got): (Hello, Extra) = decode(&plain).unwrap();
        assert_eq!(offer_name(hello).len(), 2);
        assert!(got.message.is_empty() && got.modified.is_empty());
        let plain = encode(&Hello::Get([3; 32])).unwrap();
        let (hello, _): (Hello, Extra) = decode(&plain).unwrap();
        assert!(matches!(hello, Hello::Get(d) if d == [3; 32]));
    }

    /// Trailing bytes from some later version that do not read as an extra
    /// still leave the transfer working, just without a note.
    #[test]
    fn unreadable_trailing_bytes_are_ignored() {
        let mut bytes = encode(&Hello::Offer(manifest())).unwrap();
        bytes.extend_from_slice(&[0xff; 9]);
        let (hello, got): (Hello, Extra) = decode(&bytes).unwrap();
        assert_eq!(offer_name(hello).len(), 2);
        assert!(got.message.is_empty());
    }

    fn more() -> More {
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xe0];
        jpeg.resize(More::THUMB_BYTES, 9);
        More {
            held_ok: true,
            expiry_hint: 3600,
            note_preview: "Final cut".into(),
            thumbs: vec![crate::Thumb {
                entry: 1,
                bytes: jpeg,
            }],
            ..More::new()
        }
    }

    /// Previews and intent only trail the note: the offer and the note are
    /// byte for byte what they were, so v0.4.2 and earlier 0.5 builds read
    /// them as before, in both directions of a transfer.
    #[test]
    fn previews_only_trail_the_note() {
        let noted = encode(&(Hello::Offer(manifest()), &extra("Final cut"))).unwrap();
        let full = encode(&(Hello::Offer(manifest()), &extra("Final cut"), &more())).unwrap();
        assert!(full.len() > noted.len() + More::THUMB_BYTES);
        assert_eq!(&full[..noted.len()], &noted[..]);

        // v0.4.2 reads the offer alone.
        let old: Hello = postcard::from_bytes(&full).unwrap();
        assert_eq!(offer_name(old), ["Trip", "Trip/a.jpg"]);
        // A build that knows the note but not previews reads the note.
        let (hello, got) = decode::<Hello>(&full).unwrap();
        assert_eq!(offer_name(hello).len(), 2);
        assert_eq!(got.message, "Final cut");

        // The same for the reply to a `Get`, which a v0.4.2 receiver reads.
        let full = encode(&(&manifest(), &extra("hi"), &more())).unwrap();
        let old: Manifest = postcard::from_bytes(&full).unwrap();
        assert_eq!(old.0.len(), 2);
        // A full block of previews stays far below the message limit.
        assert!(full.len() < LIMIT / 16);
    }

    #[test]
    fn previews_and_intent_round_trip() {
        let full = encode(&(Hello::Offer(manifest()), &extra("Final cut"), &more())).unwrap();
        let (hello, note, got) = decode_more::<Hello>(&full).unwrap();
        let Hello::Offer(m) = hello else {
            panic!("expected an offer")
        };
        assert_eq!(note.message, "Final cut");
        assert_eq!(got, more());
        let got = got.checked(&m, true);
        assert_eq!(got.thumbs.len(), 1);
        assert!(got.held_ok && got.expiry_hint == 3600);
    }

    /// v0.4.2 and earlier 0.5 senders write no block; that is no block, not
    /// an error, and so is a block from a later version that cannot be read.
    #[test]
    fn a_missing_or_unreadable_block_is_empty() {
        for bytes in [
            encode(&Hello::Offer(manifest())).unwrap(),
            encode(&(Hello::Offer(manifest()), &extra("hi"))).unwrap(),
            {
                let mut b = encode(&(Hello::Offer(manifest()), &extra("hi"))).unwrap();
                b.extend_from_slice(&[0xff; 9]);
                b
            },
        ] {
            let (hello, _, got) = decode_more::<Hello>(&bytes).unwrap();
            assert_eq!(offer_name(hello).len(), 2);
            assert_eq!(got, More::default());
            assert!(got.is_empty());
        }
    }

    /// A later version adds fields at the end of the block. This one reads
    /// what it knows and ignores the rest.
    #[test]
    fn a_later_block_with_more_fields_still_reads() {
        let later = (more(), 42u32, "new field");
        let full = encode(&(Hello::Offer(manifest()), &extra("hi"), &later)).unwrap();
        let (_, note, got) = decode_more::<Hello>(&full).unwrap();
        assert_eq!(note.message, "hi");
        assert_eq!(got, more());
        // A later version number is still read, never refused.
        let v2 = More { v: 2, ..more() };
        let full = encode(&(Hello::Offer(manifest()), &extra("hi"), &v2)).unwrap();
        assert_eq!(decode_more::<Hello>(&full).unwrap().2.v, 2);
    }

    /// A frozen copy of the v0.4.2 message types, kept apart from this
    /// build's own so that widening `Entry`, `Manifest` or `Hello` here makes
    /// the tests below fail instead of agreeing with themselves.
    mod v042 {
        use serde::{Deserialize, Serialize};
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        pub struct Entry {
            pub name: String,
            pub size: u64,
            pub hash: [u8; 32],
            pub dir: bool,
        }
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        pub struct Manifest(pub Vec<Entry>);
        #[derive(Serialize, Deserialize, Debug, PartialEq)]
        pub enum Hello {
            Get([u8; 32]),
            Offer(Manifest),
        }
        /// How v0.4.2 reads one message off a stream: a big-endian length,
        /// that many bytes, then the message from the front of them. Returns
        /// the message and the unread rest of the stream.
        pub fn read<T: serde::de::DeserializeOwned>(stream: &[u8]) -> (T, &[u8]) {
            let n = u32::from_be_bytes(stream[..4].try_into().unwrap()) as usize;
            let (frame, rest) = stream[4..].split_at(n);
            (postcard::from_bytes(frame).unwrap(), rest)
        }
        /// How v0.4.2 writes one: its length, then the message alone.
        pub fn frame<T: Serialize>(x: &T) -> Vec<u8> {
            let bytes = postcard::to_stdvec(x).unwrap();
            let mut out = (bytes.len() as u32).to_be_bytes().to_vec();
            out.extend(bytes);
            out
        }
    }

    fn one_file() -> Manifest {
        Manifest(vec![Entry {
            name: "a".into(),
            size: 300,
            hash: [7; 32],
            dir: false,
        }])
    }
    /// What [`send`] puts on the stream: the length, then the bytes.
    fn framed(bytes: Vec<u8>) -> Vec<u8> {
        let mut out = (bytes.len() as u32).to_be_bytes().to_vec();
        out.extend(bytes);
        out
    }

    /// The offer's bytes are pinned by hand, as v0.4.2 lays them out, so the
    /// front of a 0.5 frame cannot drift from what older peers parse.
    #[test]
    fn the_offer_keeps_its_v042_bytes() {
        let mut want = vec![1, 1, 1, b'a', 0xac, 0x02];
        want.extend([7; 32]);
        want.push(0);
        assert_eq!(encode(&Hello::Offer(one_file())).unwrap(), want);
        let full = encode(&(Hello::Offer(one_file()), &extra("hi"), &more())).unwrap();
        assert_eq!(&full[..want.len()], &want[..]);
        let mut get = vec![0];
        get.extend([3; 32]);
        assert_eq!(encode(&Hello::Get([3; 32])).unwrap(), get);
    }

    /// A v0.4.2 receiver reads a 0.5 offer carrying a note, intent and a full
    /// preview, ignores what trails it, and the next message on the stream
    /// still lines up. The same for the manifest a 0.5 sender gives a v0.4.2
    /// receiver that asked with `Get`.
    #[test]
    fn a_v042_reader_takes_a_full_frame_and_stays_in_step() {
        let mut stream =
            framed(encode(&(Hello::Offer(one_file()), &extra("hi"), &more())).unwrap());
        stream.extend(framed(
            encode(&(&one_file(), &extra("hi"), &more())).unwrap(),
        ));
        stream.extend(framed(encode(&Hello::Get([5; 32])).unwrap()));

        let want = v042::Manifest(vec![v042::Entry {
            name: "a".into(),
            size: 300,
            hash: [7; 32],
            dir: false,
        }]);
        let (hello, rest) = v042::read::<v042::Hello>(&stream);
        let v042::Hello::Offer(got) = hello else {
            panic!("expected an offer")
        };
        assert_eq!(got, want);
        let (got, rest) = v042::read::<v042::Manifest>(rest);
        assert_eq!(got, want);
        let (hello, rest) = v042::read::<v042::Hello>(rest);
        assert_eq!(hello, v042::Hello::Get([5; 32]));
        assert!(rest.is_empty());
    }

    /// The other way round: what a v0.4.2 peer writes reads here as the same
    /// files, with no note and no preview block, and never as an error.
    #[test]
    fn a_v042_writer_reads_as_no_extras() {
        let old = v042::Manifest(vec![v042::Entry {
            name: "a".into(),
            size: 300,
            hash: [7; 32],
            dir: false,
        }]);
        let offer = v042::frame(&v042::Hello::Offer(old));
        let bytes = &offer[4..];
        assert_eq!(bytes, &encode(&Hello::Offer(one_file())).unwrap()[..]);
        let (hello, note, got) = decode_more::<Hello>(bytes).unwrap();
        assert_eq!(offer_name(hello), ["a"]);
        assert!(note.message.is_empty() && note.modified.is_empty());
        assert!(got.is_empty() && got.thumbs.is_empty() && !got.held_ok);
    }

    /// The release number only trails the preview block: every earlier byte
    /// is unchanged, v0.4.2 still reads the offer and stays in step on the
    /// stream, and a build that knows `More` but not the release reads the
    /// same previews and intent.
    #[test]
    fn the_release_only_trails_the_block() {
        let full = encode(&(Hello::Offer(one_file()), &extra("hi"), &more())).unwrap();
        let said = encode(&(Hello::Offer(one_file()), &extra("hi"), &more(), "0.5.0")).unwrap();
        assert_eq!(&said[..full.len()], &full[..]);
        assert_eq!(&said[full.len()..], &[5, b'0', b'.', b'5', b'.', b'0']);

        let mut stream = framed(said.clone());
        stream.extend(framed(encode(&Hello::Get([5; 32])).unwrap()));
        let (hello, rest) = v042::read::<v042::Hello>(&stream);
        assert!(matches!(hello, v042::Hello::Offer(m) if m.0.len() == 1));
        let (hello, rest) = v042::read::<v042::Hello>(rest);
        assert_eq!(hello, v042::Hello::Get([5; 32]));
        assert!(rest.is_empty());

        // An earlier 0.5 build: the same note and block, release ignored.
        let (_, note, got) = decode_more::<Hello>(&said).unwrap();
        assert_eq!((note.message.as_str(), got), ("hi", more()));
        let (_, _, got, release) = decode_release::<Hello>(&said).unwrap();
        assert_eq!(got, more());
        assert_eq!(release.as_deref(), Some("0.5.0"));
    }

    /// v0.4.2 has no release parser: it takes the message from the front of
    /// the frame and drops the rest, so a candidate number cannot upset it.
    #[test]
    fn v042_still_reads_an_offer_that_states_a_release_candidate() {
        let offer = encode(&(
            Hello::Offer(one_file()),
            &extra("hi"),
            &more(),
            "0.6.0-rc.1",
        ))
        .unwrap();
        let mut stream = framed(offer.clone());
        stream.extend(framed(encode(&Hello::Get([7; 32])).unwrap()));
        let (hello, rest) = v042::read::<v042::Hello>(&stream);
        assert!(matches!(hello, v042::Hello::Offer(m) if m.0.len() == 1));
        let (hello, rest) = v042::read::<v042::Hello>(rest);
        assert_eq!(hello, v042::Hello::Get([7; 32]));
        assert!(rest.is_empty());
        let (_, _, _, release) = decode_release::<Hello>(&offer).unwrap();
        assert_eq!(release.as_deref(), Some("0.6.0-rc.1"));
    }

    /// Nothing said, or something that is not a release number, is "not
    /// said": never an error, and never a guess.
    #[test]
    fn a_missing_or_odd_release_is_not_said() {
        let quiet = [
            v042::frame(&v042::Hello::Offer(v042::Manifest(vec![])))[4..].to_vec(),
            encode(&(Hello::Offer(one_file()), &extra("hi"))).unwrap(),
            encode(&(Hello::Offer(one_file()), &extra("hi"), &more())).unwrap(),
            encode(&(Hello::Offer(one_file()), &extra("hi"), &more(), "v9")).unwrap(),
            encode(&(Hello::Offer(one_file()), &extra("hi"), &more(), "9.9.9.9")).unwrap(),
            encode(&(Hello::Offer(one_file()), &extra("hi"), &more(), 42u32, "x")).unwrap(),
            // A release after an empty block (version 0) is not read either.
            encode(&(
                Hello::Offer(one_file()),
                &extra("hi"),
                &More::default(),
                "0.5.0",
            ))
            .unwrap(),
        ];
        for bytes in quiet {
            let (_, _, _, release) = decode_release::<Hello>(&bytes).unwrap();
            assert_eq!(release, None);
        }
        // Later fields after the release are ignored too.
        let later = encode(&(
            Hello::Offer(one_file()),
            &extra("hi"),
            &more(),
            "1.2.3",
            7u8,
        ))
        .unwrap();
        assert_eq!(
            decode_release::<Hello>(&later).unwrap().3.as_deref(),
            Some("1.2.3")
        );
    }

    /// The phone page has no previews or intent to send, so it states its
    /// release after a block with nothing in it. v0.4.2 still reads the offer
    /// and stays in step, an earlier 0.5 build reads an empty block, and a
    /// current one reads the release.
    #[test]
    fn the_phone_states_its_release_after_an_empty_block() {
        let plain = encode(&(Hello::Offer(one_file()), &extra(""))).unwrap();
        let said = encode(&(
            Hello::Offer(one_file()),
            &extra(""),
            &More::new(),
            crate::RELEASE,
        ))
        .unwrap();
        assert_eq!(&said[..plain.len()], &plain[..]);

        let mut stream = framed(said.clone());
        stream.extend(framed(encode(&Hello::Get([3; 32])).unwrap()));
        let (hello, rest) = v042::read::<v042::Hello>(&stream);
        assert!(matches!(hello, v042::Hello::Offer(m) if m.0.len() == 1));
        let (hello, rest) = v042::read::<v042::Hello>(rest);
        assert_eq!(hello, v042::Hello::Get([3; 32]));
        assert!(rest.is_empty());

        let (_, _, got) = decode_more::<Hello>(&said).unwrap();
        assert!(got.is_empty() && !got.held_ok && got.thumbs.is_empty());
        let (_, _, _, release) = decode_release::<Hello>(&said).unwrap();
        assert_eq!(release.as_deref(), Some(crate::RELEASE));
    }

    /// A broken message itself is still refused.
    #[test]
    fn a_broken_message_is_refused() {
        assert!(decode::<Hello>(&[]).is_err());
        assert!(decode::<Hello>(&[9]).is_err(), "unknown kind");
        let plain = encode(&Hello::Offer(manifest())).unwrap();
        assert!(decode::<Hello>(&plain[..plain.len() - 1]).is_err());
    }

    /// v0.4.2 numbers the kinds of hello in this order. Reordering them would
    /// break every older peer, so the first byte is pinned.
    #[test]
    fn hello_kinds_keep_their_numbers() {
        assert_eq!(encode(&Hello::Get([0; 32])).unwrap()[0], 0);
        assert_eq!(encode(&Hello::Offer(manifest())).unwrap()[0], 1);
    }

    /// What a peer says about its own note is cleaned before anyone sees it.
    #[test]
    fn a_received_note_is_checked() {
        let raw = format!("  hi\u{7}\u{1b}[31m\nthere {}  ", "x".repeat(5000));
        let noted = encode(&(Hello::Offer(manifest()), &extra(&raw))).unwrap();
        let (_, got): (Hello, Extra) = decode(&noted).unwrap();
        let got = got.checked(2);
        assert!(got.message.starts_with("hi[31m\nthere x"));
        assert!(!got.message.chars().any(|c| c.is_control() && c != '\n'));
        assert_eq!(got.message.chars().count(), Extra::MESSAGE);
        assert_eq!(
            got.modified.len(),
            2,
            "dates kept when they match the files"
        );

        let bad = Extra {
            modified: vec![1],
            executable: vec![true, true, true],
            ..extra("ok")
        };
        let bad = bad.checked(2);
        assert!(bad.modified.is_empty() && bad.executable.is_empty());
        assert_eq!(bad.message, "ok");
    }
}
