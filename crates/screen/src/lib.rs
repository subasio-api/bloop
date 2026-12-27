//! One window of this computer as a picture for another device. Calls (Bloop
//! Interact) and looking after a computer (Bloop Reach) both use it, and there
//! is no other way to a picture of the screen.
//!
//! - While something moves, the window goes out as H.264 with 4:2:0 color, in
//!   packets that may get lost ([`packet`]).
//! - What stood still for [`sharpen::STILL`] follows as exact pixels over a line
//!   that loses nothing ([`sharpen`]), so small text is never left blurred, and no
//!   device needs a decoder for 4:4:4.
//! - What may never be shown is decided in [`privacy`], before anything is
//!   captured and again for every picture.
//! - What a window says, in words and only when asked, is read in [`tree`], and
//!   [`still`] takes one picture of a part of it. Neither can touch anything.
//! - On a weak line the picture gives way to the voice ([`pace`]).
//!
//! Nothing here opens anything until [`Eyes::open`] is called, and dropping what
//! that gives closes it.
#[cfg(all(feature = "capture", target_os = "macos"))]
mod mac;
pub mod pace;
pub mod packet;
pub mod patch;
#[cfg(any(test, all(feature = "capture", windows)))]
mod pixels;
pub mod privacy;
pub mod sharpen;
pub mod still;
pub mod tree;
#[cfg(all(feature = "capture", windows))]
mod windows;

use std::time::{Duration, Instant};

/// A window that is on the screen now.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Window {
    pub id: u32,
    /// The program's name for people.
    pub app: String,
    /// What the system calls the program: a bundle identifier on the Mac, the
    /// name of its file on Windows.
    pub program: String,
    /// Empty when the system does not say.
    pub title: String,
    /// Where it is on the desktop: left, top, width, height.
    pub place: [i32; 4],
    pub pid: u32,
}

/// One picture, four bytes a point: blue, green, red and one that is not used.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    /// `w * h * 4` bytes, without gaps between the lines.
    pub bgra: Vec<u8>,
}

/// Why there is no picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Blind {
    /// The person has to allow it in the system's settings first.
    NotAllowed,
    /// The window is closed.
    Gone,
    /// This window is never shown.
    Private,
    /// The system could not do it, or this one cannot at all.
    Failed,
}

pub enum Seen {
    New(Frame),
    /// Nothing changed within the time given.
    Same,
    Gone,
}

/// A window that is being captured. Dropping it ends that.
pub trait Source: Send {
    /// Waits at most this long for a change.
    fn next(&mut self, most: Duration) -> Seen;
}
/// Turns pictures into H.264, one unit for each, with start codes. A unit that
/// begins anew carries what a decoder needs to begin there.
pub trait Encoder: Send {
    fn encode(&mut self, frame: &Frame, anew: bool, kbps: u32) -> Option<Encoded>;
}
pub struct Encoded {
    pub anew: bool,
    pub bytes: Vec<u8>,
}

/// What can see this computer's windows.
pub trait Eyes: Send + Sync {
    /// The windows on the screen, the front one first.
    fn windows(&self) -> Result<Vec<Window>, Blind>;
    /// One of them as it is now, or `None` when it is gone.
    fn window(&self, id: u32) -> Option<Window> {
        self.windows().ok()?.into_iter().find(|w| w.id == id)
    }
    /// `most` is the largest picture wanted. Larger windows are made smaller.
    fn open(&self, window: u32, most: (usize, usize)) -> Result<Box<dyn Source>, Blind>;
    fn encoder(&self, w: usize, h: usize) -> Result<Box<dyn Encoder>, Blind>;
}

/// Something done with a finger, mouse or key on the picture of a window.
/// Places go from 0 to 65535 across it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum Touch {
    Move {
        x: u16,
        y: u16,
    },
    Press {
        x: u16,
        y: u16,
        down: bool,
        right: bool,
    },
    Scroll {
        x: u16,
        y: u16,
        dx: i16,
        dy: i16,
    },
    /// Written as it is, whatever the keyboard there looks like.
    Text {
        text: String,
    },
    Key {
        key: Key,
        down: bool,
        with: Held,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Key {
    Enter,
    Tab,
    Escape,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    /// These only make sense with another key held.
    A,
    C,
    S,
    V,
    X,
    Z,
}
/// `main` is Command on the Mac and Ctrl elsewhere.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Held {
    pub main: bool,
    pub shift: bool,
    pub alt: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    Yes,
    /// The window is not in front, so it would have gone somewhere else. It was
    /// asked to come to the front.
    NotInFront,
    Failed,
}

/// What can use this computer's mouse and keyboard.
pub trait Hands: Send + Sync {
    /// Begins to notice the person at this computer. If that is not possible
    /// nothing may be touched, so this is an error then.
    fn begin(&self) -> Result<Box<dyn Grip>, Blind>;
}
/// While this exists the mouse and keyboard can be used. Dropping it lets go of
/// every button and key it holds.
pub trait Grip: Send {
    /// When the person at this computer last moved the mouse or pressed a key.
    /// What came from here does not count.
    fn person(&self) -> Option<Instant>;
    fn touch(&mut self, window: &Window, touch: &Touch) -> Done;
    fn let_go(&mut self);
}

/// This computer's own eyes, if Bloop knows how here.
#[cfg(feature = "capture")]
pub fn eyes() -> Option<std::sync::Arc<dyn Eyes>> {
    #[cfg(target_os = "macos")]
    return Some(std::sync::Arc::new(mac::Mac));
    #[cfg(windows)]
    return Some(std::sync::Arc::new(windows::Pc));
    #[cfg(not(any(target_os = "macos", windows)))]
    None
}
#[cfg(feature = "capture")]
pub fn hands() -> Option<std::sync::Arc<dyn Hands>> {
    #[cfg(target_os = "macos")]
    return Some(std::sync::Arc::new(mac::Mac));
    #[cfg(windows)]
    return Some(std::sync::Arc::new(windows::Pc));
    #[cfg(not(any(target_os = "macos", windows)))]
    None
}

/// A place on the desktop for a place on the picture of a window.
pub fn on_desktop(place: [i32; 4], x: u16, y: u16) -> (i32, i32) {
    let at = |from: i32, long: i32, x: u16| {
        let long = long.max(1);
        from + ((i64::from(long) * i64::from(x)) / 65536).clamp(0, i64::from(long - 1)) as i32
    };
    (at(place[0], place[2], x), at(place[1], place[3], y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_touch_lands_outside_the_window() {
        let place = [-100, 50, 200, 30];
        assert_eq!(on_desktop(place, 0, 0), (-100, 50));
        assert_eq!(on_desktop(place, u16::MAX, u16::MAX), (99, 79));
        assert_eq!(on_desktop(place, 32768, 32768), (0, 65));
        assert_eq!(on_desktop([5, 5, 0, 0], 9, 9), (5, 5));
    }
}
