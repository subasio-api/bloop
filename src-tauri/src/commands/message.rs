//! Bloop Message: what the thread shows, and what is written in it. The core
//! refuses all of it while messages are off, or not allowed for a person.
use super::transfer::address;
use crate::*;
use transfer_core::message::{
    group,
    store::{Message, NEWS},
};

/// The most messages one answer carries.
const PAGE: usize = 2000;
/// The most messages a search finds.
const FOUND: usize = 50;
/// The most of them with each person when everyone is searched.
const FOUND_EACH: usize = 8;

fn hex(id: &[u8]) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}
fn message_id(hex: &str) -> Result<[u8; 16]> {
    // The parser alone would also take a sign.
    let plain = hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_hexdigit());
    u128::from_str_radix(hex, 16)
        .ok()
        .filter(|_| plain)
        .map(u128::to_be_bytes)
        .context("That message is no longer here.")
}
/// A message as the window shows it. `me` is this computer's own key.
fn view(m: &Message, me: &[u8; 32]) -> Value {
    json!({
        "seq": m.seq,
        "id": hex(&m.id),
        "mine": m.author.is_empty(),
        "author": m.author,
        // Something a later version may send, which this one cannot show.
        // Said by the device itself: who came, who left.
        "news": m.kind == NEWS || m.kind == 4,
        "known": m.kind == 0 || m.kind == NEWS || m.kind == 4 || m.files.is_some() || m.voice.is_some() || m.gone,
        "text": if m.kind == 4 { "left" } else { m.text.as_str() },
        "at": m.at,
        "voice": m.voice,
        "quote": m.quote.as_ref().map(|q| json!({
            "mine": q.author.is_empty(),
            "author": q.author,
            "text": q.text,
        })),
        "to": m.to,
        "edited": m.edited,
        "gone": m.gone,
        "reactions": m.reactions,
        "follows": m.follows,
        "files": m.files.as_ref().map(|f| json!({
            "transfer": hex(&f.transfer),
            "to": hex(&f.to),
            // In a group they went to one device of everybody.
            "here": (f.to != [0; 32]).then(|| f.to == *me),
            "name": f.name,
            "count": f.count,
            "total": f.total,
            "preview": thumb_view(&Thumb { entry: 0, bytes: f.preview.clone() }),
        })),
    })
}

/// The largest picture that is read to make a small one of it.
const PICTURE: u64 = 40_000_000;
/// A small picture of the first image among `files`, as a JPEG without
/// anything else the original said, such as where it was taken. Empty when
/// there is none, or it cannot be read: a preview is never a reason to fail.
fn preview(files: &[PathBuf]) -> Vec<u8> {
    let image = files.iter().find(|p| {
        let ext = p.extension().unwrap_or_default().to_ascii_lowercase();
        ["jpg", "jpeg", "png"].iter().any(|x| ext == *x)
            && p.metadata()
                .is_ok_and(|m| m.is_file() && m.len() <= PICTURE)
    });
    image.and_then(|p| shrink(p).ok()).unwrap_or_default()
}
fn shrink(path: &std::path::Path) -> Result<Vec<u8>> {
    use image::{DynamicImage, ImageDecoder, ImageReader, codecs::jpeg::JpegEncoder};
    let mut from = ImageReader::open(path)?
        .with_guessed_format()?
        .into_decoder()?;
    // A phone writes down how it was held instead of turning the picture.
    let turned = from.orientation()?;
    let mut picture = DynamicImage::from_decoder(from)?;
    picture.apply_orientation(turned);
    for side in [360, 240, 120] {
        let small = match picture.width().max(picture.height()) > side {
            true => picture.thumbnail(side, side),
            false => picture.clone(),
        };
        // JPEG has no transparency, and black would hide a dark drawing.
        let mut paper =
            image::RgbImage::from_pixel(small.width(), small.height(), image::Rgb([255, 255, 255]));
        for (x, y, p) in small.to_rgba8().enumerate_pixels() {
            let a = u16::from(p[3]);
            let over = |c: u8| ((u16::from(c) * a + 255 * (255 - a)) / 255) as u8;
            paper.put_pixel(x, y, image::Rgb([over(p[0]), over(p[1]), over(p[2])]));
        }
        let mut out = vec![];
        JpegEncoder::new_with_quality(&mut out, 75).encode_image(&paper)?;
        if out.len() <= More::THUMB_BYTES {
            return Ok(out);
        }
    }
    anyhow::bail!("Too detailed for a small picture")
}

#[derive(Deserialize)]
struct Ask {
    /// Empty only for a search that goes through everyone.
    #[serde(default)]
    person: String,
    #[serde(default)]
    text: String,
    /// The message this one answers.
    #[serde(default)]
    re: Option<String>,
    /// Show the messages around this one.
    #[serde(default)]
    around: Option<i64>,
    #[serde(default)]
    limit: usize,
    /// Search instead of listing.
    #[serde(default)]
    find: Option<String>,
    /// The voice note to play, by its author and its id.
    #[serde(default)]
    author: String,
    #[serde(default)]
    note: String,
    /// The newest message that was looked at.
    #[serde(default)]
    seq: i64,
    #[serde(default)]
    change: Option<Change>,
}
/// What is done with a group. `group` is its key.
#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
enum With {
    Make {
        name: String,
        people: Vec<String>,
    },
    Change {
        group: String,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        add: Vec<String>,
        /// One device of each person to take out.
        #[serde(default)]
        without: Vec<String>,
    },
    Mute {
        group: String,
        on: bool,
    },
    Leave {
        group: String,
    },
    Forget {
        group: String,
    },
    /// Look who is there.
    Look {
        group: String,
    },
}
/// What is done to the message at `seq`.
#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
enum Change {
    React { emoji: String, on: bool },
    Edit { text: String },
    Delete,
}

/// Nothing said is a question without details.
fn asked(value: &str) -> Result<Ask> {
    let value = if value.is_empty() { "{}" } else { value };
    serde_json::from_str(value).context("Bloop did not understand that.")
}
pub(crate) async fn run(
    d: &Desktop,
    n: Arc<Node>,
    op: Op,
    value: String,
    paths: Vec<PathBuf>,
) -> Result<Value> {
    if op == Op::MessageHold {
        // The state wanted, so a repeat changes nothing.
        n.set_holds_messages(value == "on").await?;
        return Ok(Value::Null);
    }
    if op == Op::MessageRing {
        n.set_rings_phones(value == "on").await?;
        return Ok(Value::Null);
    }
    if op == Op::Group {
        match serde_json::from_str(&value).context("Bloop did not understand that.")? {
            With::Make { name, people } => {
                let me = d.prefs.lock().unwrap().display_name();
                return Ok(json!(n.make_group(&me, &name, &people).await?));
            }
            With::Change {
                group,
                name,
                add,
                without,
            } => {
                let name = name.as_deref();
                n.change_group(&group, name, &add, &without).await?;
            }
            With::Mute { group, on } => n.mute_group(&group, on).await?,
            With::Leave { group } => n.leave_group(&group).await?,
            With::Forget { group } => n.forget_group(&group).await?,
            With::Look { group } => n.look_at_group(&group).await?,
        }
        return Ok(Value::Null);
    }
    let ask = asked(&value)?;
    let person = ask.person.as_str();
    let me = *n.endpoint.id().as_bytes();
    let of = |person: &str, m: &Message| {
        let mut shown = view(m, &me);
        shown["person"] = json!(person);
        shown
    };
    // Everybody and every group there is something of.
    let mut everyone: Vec<String> = {
        let people = d.prefs.lock().unwrap().people();
        people.people.into_iter().map(|p| p.id).collect()
    };
    if matches!(op, Op::MessageLatest | Op::Messages) {
        everyone.extend(n.groups().await?.iter().map(|g| group::key(&g.id)));
    }
    match op {
        Op::MessageLatest => {
            let mut latest = vec![];
            for p in everyone {
                let last = n.message_thread(&p, None, 1).await?;
                latest.extend(last.iter().map(|m| of(&p, m)));
            }
            return Ok(json!(latest));
        }
        Op::Messages => {
            if let (Some(typed), "") = (&ask.find, person) {
                let mut found = vec![];
                for p in everyone {
                    let some = n.search_messages(&p, typed, FOUND_EACH).await?;
                    found.extend(some.into_iter().map(|m| (p.clone(), m)));
                }
                found.sort_by_key(|(_, m)| std::cmp::Reverse(m.at));
                found.truncate(FOUND);
                let found: Vec<_> = found.iter().map(|(p, m)| of(p, m)).collect();
                return Ok(json!({"messages": found, "more": false}));
            }
            if let Some(typed) = ask.find {
                let found = n.search_messages(person, &typed, FOUND).await?;
                let found: Vec<_> = found.iter().rev().map(|m| view(m, &me)).collect();
                return Ok(json!({"messages": found, "more": false}));
            }
            // One more than asked for says whether there are earlier ones.
            let limit = ask.limit.clamp(1, PAGE);
            let mut page = match ask.around {
                Some(seq) => n.messages_around(person, seq, limit + 1).await?,
                None => n.message_thread(person, None, limit + 1).await?,
            };
            let more = page.len() > limit;
            if more {
                page.remove(0);
            }
            let page: Vec<_> = page.iter().map(|m| view(m, &me)).collect();
            return Ok(json!({"messages": page, "more": more}));
        }
        Op::MessageSend => {
            let re = ask.re.as_deref().map(message_id).transpose()?;
            if paths.is_empty() {
                let id = n.write_message(person, &ask.text, re).await?;
                return Ok(json!(hex(&id)));
            }
            let to = n.files_devices(person).await?;
            let to = to
                .iter()
                .map(|to| address(d, &n, to))
                .collect::<Result<_>>()?;
            let share = prepare_shown(&d.preparing, paths).await?;
            let sources = share.sources.clone();
            let preview = tokio::task::spawn_blocking(move || preview(&sources)).await;
            let id = n
                .write_files(
                    person,
                    to,
                    share,
                    &ask.text,
                    re,
                    preview.unwrap_or_default(),
                )
                .await?;
            return Ok(json!(hex(&id)));
        }
        Op::MessageVoice => {
            let (kind, data) = n.voice_note(&ask.author, message_id(&ask.note)?).await?;
            return Ok(json!({"type": kind, "data": data}));
        }
        Op::MessageRead => n.read_messages(person, ask.seq).await?,
        Op::MessageAlter => {
            use transfer_core::message::Change as To;
            let change = match ask.change.context("Bloop did not understand that.")? {
                Change::React { emoji, on } => To::React { emoji, on },
                Change::Edit { text } => To::Edit { text },
                Change::Delete => To::Delete,
            };
            n.alter_message(ask.seq, change).await?;
        }
        Op::MessageTyping => n.typing_to(person).await?,
        _ => anyhow::bail!("Unknown action"),
    }
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_asked_for_without_a_word() {
        // As the window does it: cmd("message-latest").
        assert!(asked("").unwrap().person.is_empty());
        assert!(asked("nonsense").is_err());
    }

    #[test]
    fn ids_go_to_the_window_and_back() {
        let id = std::array::from_fn(|i| i as u8);
        assert_eq!(message_id(&hex(&id)).unwrap(), id);
        for bad in [
            "",
            "00",
            "+0000000000000000000000000000001",
            &"g".repeat(32),
        ] {
            assert!(message_id(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_large_picture_becomes_a_small_one_and_others_none() -> Result<()> {
        let dir = tempfile::tempdir()?;
        // Noise is the hardest thing to make small.
        let mut seed = 1u32;
        let noise = image::RgbaImage::from_fn(1600, 1200, |_, _| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let b = seed.to_be_bytes();
            image::Rgba([b[0], b[1], b[2], 255])
        });
        let (png, jpg) = (dir.path().join("a.PNG"), dir.path().join("b.jpg"));
        noise.save_with_format(&png, image::ImageFormat::Png)?;
        image::DynamicImage::from(noise).to_rgb8().save(&jpg)?;
        let text = dir.path().join("c.txt");
        std::fs::write(&text, "no picture")?;
        for p in [&png, &jpg] {
            let small = preview(&[text.clone(), p.clone()]);
            assert!(!small.is_empty() && small.len() <= More::THUMB_BYTES);
            let back = image::load_from_memory(&small)?;
            assert!(back.width() <= 360 && back.width() > back.height());
        }
        // Clear parts become paper, not black.
        let clear = dir.path().join("d.png");
        image::RgbaImage::new(8, 8).save(&clear)?;
        let small = image::load_from_memory(&preview(&[clear]))?.to_rgb8();
        assert!(small.pixels().all(|p| p.0.iter().all(|c| *c > 250)));
        // Damaged, no picture, or nothing at all: no preview, and no failure.
        let broken = dir.path().join("e.jpg");
        std::fs::write(&broken, [0xff, 0xd8, 0xff, 0xe0, 9])?;
        for none in [vec![broken], vec![text], vec![]] {
            assert!(preview(&none).is_empty());
        }
        Ok(())
    }

    #[test]
    fn the_window_gets_no_key_material_and_knows_what_it_cannot_show() {
        let mut m = Message {
            seq: 4,
            id: [1; 16],
            author: "ab".repeat(32),
            kind: 9,
            text: String::new(),
            re: None,
            quote: None,
            files: None,
            voice: None,
            at: 5,
            to: vec![],
            edited: false,
            gone: false,
            reactions: vec![],
            follows: vec![],
        };
        let shown = view(&m, &[2; 32]);
        assert_eq!(
            (&shown["known"], &shown["mine"]),
            (&json!(false), &json!(false))
        );
        m.kind = 0;
        assert_eq!(view(&m, &[2; 32])["known"], true);
        assert!(view(&m, &[2; 32])["files"].is_null());
    }
}
