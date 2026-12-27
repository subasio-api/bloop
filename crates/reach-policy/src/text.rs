//! Text from another device, before anything is done with it.
use crate::Denied;

pub(crate) const MOST_PATH: usize = 1024;
pub(crate) const MOST_ARG: usize = 4096;
pub(crate) const MOST_ARGS: usize = 64;
pub(crate) const MOST_ARGS_TOGETHER: usize = 8192;

/// A character that a person approving an action could not see, or that shows
/// the text around it in another order. Also the full-width forms, which some
/// Windows programs turn into plain quotes and slashes.
pub fn hidden(c: char) -> bool {
    c.is_control()
        || (c.is_whitespace() && c != ' ')
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}' | '\u{ff00}'..='\u{ffff}' | '\u{e0000}'..='\u{e0fff}')
}

pub(crate) fn visible(text: &str) -> Result<(), Denied> {
    if text.chars().any(hidden) {
        return Err(Denied::Text);
    }
    Ok(())
}

pub(crate) fn path(text: &str) -> Result<(), Denied> {
    if text.is_empty() || text.len() > MOST_PATH {
        return Err(Denied::Text);
    }
    visible(text)
}

pub(crate) fn args(args: &[String]) -> Result<(), Denied> {
    if args.len() > MOST_ARGS
        || args.iter().any(|a| a.len() > MOST_ARG)
        || args.iter().map(String::len).sum::<usize>() > MOST_ARGS_TOGETHER
    {
        return Err(Denied::Text);
    }
    args.iter().try_for_each(|a| visible(a))
}

/// Text in quotes with every character that is not plain ASCII spelled out, so
/// that a Cyrillic "а" does not pass for a Latin "a".
pub(crate) fn shown(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            ' '..='~' => out.push(c),
            _ => out.extend(c.escape_unicode()),
        }
    }
    out.push('"');
    out
}

/// The start of a text, for the log.
pub(crate) fn clip(text: &str) -> String {
    const MOST: usize = 200;
    if text.len() <= MOST {
        return text.into();
    }
    let end = text.floor_char_boundary(MOST);
    format!("{}... ({} bytes)", &text[..end], text.len())
}
