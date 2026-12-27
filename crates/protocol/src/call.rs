//! What two devices say to each other about a call on
//! [`INTERACT_ALPN`](crate::INTERACT_ALPN): one stream of length-framed JSON,
//! opened by the caller, that lasts as long as the call. The voice itself goes
//! beside it, between computers as datagrams of the same connection and to a
//! phone over its WebRTC channel.
//!
//! What a later version adds is not known here, and is skipped.
pub use crate::reach::{put, take};
use serde::{Deserialize, Serialize};

/// How the voice travels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Media {
    /// As datagrams of this connection.
    Quic,
    /// As WebRTC audio on the direct channel the two already have.
    Rtc,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "say", rename_all = "kebab-case")]
pub enum Say {
    /// The first thing the caller says.
    Call {
        media: Media,
    },
    /// It rings there.
    Ringing,
    Accepted,
    Declined,
    /// In another call.
    Busy,
    /// This device may not call.
    Refused,
    /// To a phone there is no direct channel right now.
    NoChannel,
    /// Only with [`Media::Rtc`], once it was accepted: the browser's new
    /// description of the channel, now with a voice.
    Offer {
        sdp: String,
    },
    Answer {
        sdp: String,
    },
    Muted {
        on: bool,
    },
    /// This much of what you say does not arrive, in percent. Said every
    /// second, so silence means that the line is gone.
    Heard {
        lost: u8,
    },
    Bye,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The phone's page writes and reads these.
    #[test]
    fn the_wire_does_not_move() {
        for (text, say) in [
            (
                r#"{"say":"call","media":"rtc"}"#,
                Say::Call { media: Media::Rtc },
            ),
            (r#"{"say":"ringing"}"#, Say::Ringing),
            (r#"{"say":"no-channel"}"#, Say::NoChannel),
            (
                r#"{"say":"offer","sdp":"x"}"#,
                Say::Offer { sdp: "x".into() },
            ),
            (r#"{"say":"muted","on":true}"#, Say::Muted { on: true }),
            (r#"{"say":"heard","lost":7}"#, Say::Heard { lost: 7 }),
            (r#"{"say":"bye"}"#, Say::Bye),
        ] {
            assert_eq!(serde_json::to_string(&say).unwrap(), text);
            assert_eq!(serde_json::from_str::<Say>(text).unwrap(), say);
        }
    }
}
