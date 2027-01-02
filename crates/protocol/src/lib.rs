//! What two Bloop devices say to each other. The desktop engine and the phone
//! web app both use this crate, so the two cannot drift apart.
mod browser;
pub mod call;
pub mod direct;
mod files;
pub mod group;
pub mod lines;
pub mod messages;
mod more;
pub mod msg;
pub mod note;
pub mod pairing;
pub mod ratchet;
pub mod reach;
mod routes;
pub mod screen;
pub mod steady;

pub use browser::*;
pub use files::*;
pub use more::*;
pub use note::Note;
pub use routes::*;

pub const ALPN: &[u8] = b"bloop/1";
/// Transfers without up-front hashing, offered beside [`ALPN`]. Either side
/// that knows only `bloop/1` carries on with that.
pub const ALPN2: &[u8] = b"bloop/2";
pub const PRESENCE_ALPN: &[u8] = b"bloop/presence/1";
/// Two paired devices agree on a direct WebRTC channel.
pub const DIRECT_ALPN: &[u8] = b"bloop/direct/1";
/// Replies and quick notes between saved devices (see [`note`]). v0.4.2 does
/// not offer it, so it simply refuses the handshake.
pub const NOTE_ALPN: &[u8] = b"bloop/note/1";
/// Messages between trusted friends. Offered only while that module is on, so
/// everyone else refuses the handshake and gets a note instead.
pub const MSG_ALPN: &[u8] = b"bloop/msg/1";
/// The person's own devices ask how this computer is doing, or to run what the
/// person approves (see [`reach`]). Offered only while that module is on.
pub const REACH_ALPN: &[u8] = b"bloop/reach/1";
/// Calls between trusted friends and the person's own devices (see [`call`]).
/// Offered only while that module is on.
pub const INTERACT_ALPN: &[u8] = b"bloop/interact/1";
