//! What a program or a file has to do for its device to be told. Plain rules,
//! decided the same way every time: nothing here asks a model, opens a file or
//! starts anything.
use protocol::reach::Rules;
use reach_policy::{Ended, Finish};
use regex::bytes::{Regex, RegexBuilder};
use std::time::{Duration, Instant};

const LONGEST_PATTERN: usize = 200;
/// How much of a line is looked at.
const LINE: usize = 4096;
/// After this many lines a pattern says nothing more.
pub(super) const MOST_LINES: usize = 20;
const QUIET: std::ops::RangeInclusive<u64> = 5..=60 * 60;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Seen {
    Line(String),
    Quiet(u64),
    End(String),
}

/// The rules for one running program, and what they saw of it.
pub(super) struct Watch {
    line: Option<Regex>,
    end: bool,
    quiet: Option<Duration>,
    /// The line being written.
    part: Vec<u8>,
    lines: usize,
    spoke: Instant,
    /// The quiet was told of, until it writes again.
    told: bool,
}

impl Watch {
    /// `None` if a rule makes no sense.
    pub fn new(rules: &Rules, now: Instant) -> Option<Watch> {
        let line = match rules.line.as_deref().filter(|p| !p.is_empty()) {
            None => None,
            Some(p) if p.len() > LONGEST_PATTERN => return None,
            // This kind of pattern takes time in step with the text, whatever
            // it says, and this bounds its size.
            Some(p) => Some(RegexBuilder::new(p).size_limit(1 << 18).build().ok()?),
        };
        if rules.quiet.is_some_and(|s| !QUIET.contains(&s)) {
            return None;
        }
        Some(Watch {
            line,
            end: rules.end,
            quiet: rules.quiet.map(Duration::from_secs),
            part: vec![],
            lines: 0,
            spoke: now,
            told: false,
        })
    }
    pub fn heard(&mut self, bytes: &[u8], now: Instant) -> Vec<Seen> {
        (self.spoke, self.told) = (now, false);
        if self.line.is_none() || self.lines >= MOST_LINES {
            return vec![];
        }
        let mut seen = vec![];
        for piece in bytes.split_inclusive(|b| *b == b'\n') {
            let room = LINE - self.part.len();
            let words = piece.strip_suffix(b"\n").unwrap_or(piece);
            self.part.extend(&words[..words.len().min(room)]);
            if piece.ends_with(b"\n") {
                seen.extend(self.look());
            }
        }
        seen
    }
    /// The line is whole.
    fn look(&mut self) -> Option<Seen> {
        let part = std::mem::take(&mut self.part);
        let line = part.strip_suffix(b"\r").unwrap_or(&part);
        if self.lines >= MOST_LINES || !self.line.as_ref()?.is_match(line) {
            return None;
        }
        self.lines += 1;
        Some(Seen::Line(super::plain(
            &String::from_utf8_lossy(line),
            200,
        )))
    }
    pub fn tick(&mut self, now: Instant) -> Option<Seen> {
        let quiet = self.quiet?;
        if self.told || now.saturating_duration_since(self.spoke) < quiet {
            return None;
        }
        self.told = true;
        Some(Seen::Quiet(quiet.as_secs()))
    }
    pub fn ended(&mut self, how: Option<Finish>) -> Vec<Seen> {
        let mut seen = vec![];
        if !self.part.is_empty() {
            seen.extend(self.look());
        }
        if self.end {
            seen.push(Seen::End(match how {
                Some(Finish { code: Some(c), .. }) => c.to_string(),
                Some(Finish {
                    how: Ended::Stopped,
                    ..
                }) => "stopped".into(),
                _ => String::new(),
            }));
        }
        seen
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watch(rules: Rules, now: Instant) -> Watch {
        Watch::new(&rules, now).unwrap()
    }
    fn lines(pattern: &str) -> Rules {
        Rules {
            line: Some(pattern.into()),
            ..Rules::default()
        }
    }

    #[test]
    fn a_line_is_matched_whole_however_it_arrives() {
        let now = Instant::now();
        let text = b"compiling\r\nerror: no\r\nerrors: 0\nerror at the end";
        for size in 1..text.len() {
            let mut w = watch(lines("^error(:| at)"), now);
            let mut seen = vec![];
            for piece in text.chunks(size) {
                seen.extend(w.heard(piece, now));
            }
            seen.extend(w.ended(None));
            let want = ["error: no", "error at the end"].map(|s| Seen::Line(s.into()));
            assert_eq!(seen, want, "{size}");
        }
    }

    #[test]
    fn a_program_cannot_flood_or_hide() {
        let now = Instant::now();
        let mut w = watch(lines("x"), now);
        let seen = w.heard(&b"x\n".repeat(1000), now);
        assert_eq!(seen.len(), MOST_LINES);
        // Not one byte more is kept of a line without end.
        let mut w = watch(lines("x"), now);
        for _ in 0..100 {
            w.heard(&[b'a'; 5000], now);
        }
        assert_eq!(w.part.len(), LINE);
        let odd = w.heard("\n\u{1b}[31mx\u{202e}\n".as_bytes(), now);
        assert_eq!(odd, [Seen::Line("[31mx".into())]);
    }

    #[test]
    fn quiet_is_told_once_until_it_speaks_again() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let quiet = Some(10);
        let mut w = watch(
            Rules {
                quiet,
                ..Rules::default()
            },
            start,
        );
        assert_eq!(w.tick(at(9)), None);
        assert_eq!(w.tick(at(10)), Some(Seen::Quiet(10)));
        assert_eq!(w.tick(at(60)), None);
        assert!(w.heard(b"still here", at(60)).is_empty());
        assert_eq!(w.tick(at(69)), None);
        assert_eq!(w.tick(at(70)), Some(Seen::Quiet(10)));
    }

    #[test]
    fn the_end_says_how() {
        let now = Instant::now();
        let end = |how, code| {
            let rules = Rules {
                end: true,
                ..Rules::default()
            };
            watch(rules, now).ended(Some(Finish { how, code }))
        };
        assert_eq!(end(Ended::Itself, Some(3)), [Seen::End("3".into())]);
        let stopped = [Seen::End("stopped".into())];
        assert_eq!(end(Ended::Stopped, None), stopped);
        // Nobody asked, so nothing is said.
        assert!(watch(Rules::default(), now).ended(None).is_empty());
    }

    #[test]
    fn rules_that_make_no_sense_are_refused() {
        let now = Instant::now();
        let quiet = |s| Rules {
            quiet: Some(s),
            ..Rules::default()
        };
        for bad in [
            lines("("),
            lines(&"a".repeat(201)),
            lines("(a{500}){500}"),
            quiet(0),
            quiet(u64::MAX),
        ] {
            assert!(Watch::new(&bad, now).is_none(), "{bad:?}");
        }
        // Slow in other languages; here only a pattern.
        let mut w = watch(lines("(a+)+$"), now);
        let since = Instant::now();
        w.heard(&[&[b'a'; 4000][..], b"!\n"].concat(), now);
        assert!(since.elapsed() < Duration::from_secs(1));
    }
}
