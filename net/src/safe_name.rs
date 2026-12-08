//! Turning a name from another device into one that is safe to save on any system.
//!
//! The same rules apply everywhere, so a file moved to another system later keeps working:
//! characters Windows forbids or that hide what a name says are replaced or removed, trailing
//! dots and spaces (which Windows drops, so `name.` would become `name`) go, device names like
//! `CON` or `nul.txt` get a `_` in front, and long names are cut so a ` (n)` still fits.

/// Longest saved name in UTF-8 bytes: under every system's 255, with room for ` (n)`.
pub const MAX_SAVED_NAME: usize = 240;

/// Longest extension kept whole when a name is cut.
const MAX_EXTENSION: usize = 16;

const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];

/// Characters that change how text around them is shown (direction marks and overrides): an
/// override can make `exe.txt` read as `txt.exe`.
fn hides_order(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

fn forbidden(c: char) -> bool {
    c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
}

/// Whether Windows treats `name` as a device, whatever follows its first dot.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end_matches(' ').to_ascii_uppercase();
    if DEVICES.contains(&stem.as_str()) {
        return true;
    }
    let (Some(prefix), Some(digit)) = (stem.get(..3), stem.get(3..)) else { return false };
    let is_digit = matches!(digit.as_bytes(), [b'0'..=b'9']) || matches!(digit, "¹" | "²" | "³");
    matches!(prefix, "COM" | "LPT") && is_digit
}

/// `name` made safe to save as one file or folder name. Never empty, `.` or `..`, and never
/// holds a separator.
pub fn clean_name(name: &str) -> String {
    let replaced: String =
        name.chars().filter(|&c| !hides_order(c)).map(|c| if forbidden(c) { '_' } else { c }).collect();
    let trimmed = replaced.trim_start_matches(' ').trim_end_matches(['.', ' ']);
    let mut clean = if trimmed.is_empty() { "_".to_owned() } else { trimmed.to_owned() };
    if is_device(&clean) {
        clean.insert(0, '_');
    }
    shorten(clean)
}

/// Cuts `name` to [`MAX_SAVED_NAME`] bytes on a character boundary, keeping a short extension.
fn shorten(name: String) -> String {
    if name.len() <= MAX_SAVED_NAME {
        return name;
    }
    let extension = match name.rfind('.') {
        Some(dot) if dot > 0 && name.len() - dot <= MAX_EXTENSION => &name[dot..],
        _ => "",
    };
    let mut cut = MAX_SAVED_NAME - extension.len();
    while !name.is_char_boundary(cut) {
        cut -= 1;
    }
    let stem = name[..cut].trim_end_matches(['.', ' ']);
    let stem = if stem.is_empty() { "_" } else { stem };
    format!("{stem}{extension}")
}

/// The `n`th alternative to a taken name: `photo.jpg` → `photo (1).jpg`, or with
/// `keep_extension` false (folders) `My.Folder` → `My.Folder (1)`. `n` 0 is the name itself.
pub(crate) fn numbered(name: &str, n: u32, keep_extension: bool) -> String {
    if n == 0 {
        return name.to_owned();
    }
    match name.rfind('.') {
        Some(dot) if keep_extension && dot > 0 => format!("{} ({n}){}", &name[..dot], &name[dot..]),
        _ => format!("{name} ({n})"),
    }
}

#[cfg(test)]
#[path = "safe_name_tests.rs"]
mod tests;
