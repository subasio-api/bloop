//! The whole screen of one's own computer on another one, with the least delay
//! that can be had.
//!
//! - The host's side is [`Host`], the viewer's is [`View`]. Neither opens
//!   anything, waits, or reads a clock: they are told the time in microseconds
//!   and what arrived, and say what to send. So they are tested with a simulated
//!   line, and are the same on every system.
//! - No queue anywhere. Whoever is busy takes the newest picture when done
//!   ([`newest`]).
//! - Lost packets are worked out from spare ones ([`fec`]). If that was not
//!   enough, the next picture builds on one the viewer is known to have.
//! - How much the line takes is judged by growing delay, before anything is lost
//!   ([`rate`]).
//!
//! What captures, encodes, decodes and shows is behind four traits. They pass
//! surfaces of the graphics chip on and never bytes of a picture.
mod bits;
pub mod clock;
pub mod fec;
pub mod h264;
pub mod hevc;
mod host;
pub mod input;
pub mod keys;
pub mod meter;
pub mod newest;
pub mod rate;
pub mod sound;
mod view;
#[cfg(windows)]
pub mod win;
pub mod wire;

pub use host::{Host, LET_GO};
pub use view::View;

/// Microseconds since any moment one likes, as long as it stays the same one.
pub type Us = u64;

/// Says what went wrong in one plain sentence.
pub type Result<T> = std::result::Result<T, String>;

/// What the person chose. There are no more choices than these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    #[default]
    Automatic,
    /// The least delay first, then speed, then sharpness.
    Game,
    /// Text and color first.
    Sharp,
}

/// What the next picture builds on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Build {
    /// On nothing: it can be read by itself.
    Full,
    /// On the one before it.
    Last,
    /// On a picture the encoder was told to keep, which the viewer has.
    Kept { slot: u8, picture: u32 },
}

/// How the next picture should be encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct How {
    pub build: Build,
    /// Keep it in this slot, to build on later.
    pub keep: Option<u8>,
    /// Of the picture alone, without spare packets.
    pub kbps: u32,
    pub per_second: u32,
}

/// One encoded picture.
#[derive(Clone, Debug, Default)]
pub struct Encoded {
    pub bytes: Vec<u8>,
    /// The encoder made a full picture, whether it was asked for one or not.
    pub full: bool,
}

/// Reads the screen.
pub trait Capture {
    type Surface;
    /// The newest picture and when it was made, or none if nothing changed for
    /// `wait` microseconds. Older ones are skipped, never handed over later.
    fn newest(&mut self, wait: Us) -> Result<Option<(Self::Surface, Us)>>;
}
pub trait Encode {
    type Surface;
    /// How many pictures it can keep to build on. With 0 it only ever gets
    /// [`Build::Full`] and [`Build::Last`].
    fn slots(&self) -> u8;
    fn encode(&mut self, picture: &Self::Surface, how: How) -> Result<Encoded>;
}
pub trait Decode {
    type Surface;
    fn decode(&mut self, bytes: &[u8]) -> Result<Self::Surface>;
}
pub trait Show {
    type Surface;
    /// Shows it at the next moment the screen can.
    fn show(&mut self, picture: &Self::Surface) -> Result<()>;
}
