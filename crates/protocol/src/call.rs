//! What two devices say to each other about a call on
//! [`INTERACT_ALPN`](crate::INTERACT_ALPN): one stream of length-framed JSON,
//! opened by the caller, that lasts as long as the call. The voice itself goes
//! beside it, between computers as datagrams of the same connection and to a
//! phone over its WebRTC channel.
//!
//! The room of a group has no server either. Whoever goes in tells the device of
//! everybody in the group with [`Say::Join`]. Who is inside accepts, and the two
//! talk like in a call. Who is not only remembers it for a while.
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
        /// It can hear packets of 10 ms.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        quick: bool,
    },
    /// It rings there.
    Ringing,
    Accepted {
        /// Packets of 10 ms from now on, both ways.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        quick: bool,
        /// Only in a room: as in [`Say::Join`].
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stay: Option<u32>,
    },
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
    /// They do not hear anybody right now.
    Deaf {
        on: bool,
    },
    /// This much of what you say does not arrive, in percent. Said every
    /// second, so silence means that the line is gone.
    Heard {
        lost: u8,
    },
    Bye,
    /// The first thing somebody says who is in the room of this group.
    Join {
        group: String,
        media: Media,
        /// Made up each time somebody goes in. A new one means that what there
        /// was before is gone.
        stay: u32,
    },
    /// Asks whether that device is in the room.
    Look {
        group: String,
    },
    Inside,
    Outside,
    /// The device is not in that room any more.
    Left {
        group: String,
    },
    /// These devices are there too, but only through the one that says it.
    /// To a phone these are all the others.
    With {
        devices: Vec<String>,
    },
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
                Say::Call {
                    media: Media::Rtc,
                    quick: false,
                },
            ),
            (
                r#"{"say":"call","media":"quic","quick":true}"#,
                Say::Call {
                    media: Media::Quic,
                    quick: true,
                },
            ),
            (
                r#"{"say":"accepted"}"#,
                Say::Accepted {
                    quick: false,
                    stay: None,
                },
            ),
            (
                r#"{"say":"join","group":"0f","media":"rtc","stay":7}"#,
                Say::Join {
                    group: "0f".into(),
                    media: Media::Rtc,
                    stay: 7,
                },
            ),
            (
                r#"{"say":"with","devices":["a"]}"#,
                Say::With {
                    devices: vec!["a".into()],
                },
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
        // What 1.0 says and hears: it knows neither of the new words, and
        // passes over them.
        #[derive(Debug, PartialEq, Deserialize)]
        #[serde(tag = "say", rename_all = "kebab-case")]
        enum Old {
            Call { media: Media },
            Accepted,
        }
        let old = |say: &Say| serde_json::from_str::<Old>(&serde_json::to_string(say).unwrap());
        let call = Say::Call {
            media: Media::Quic,
            quick: true,
        };
        assert_eq!(old(&call).unwrap(), Old::Call { media: Media::Quic });
        let yes = Say::Accepted {
            quick: true,
            stay: None,
        };
        assert_eq!(old(&yes).unwrap(), Old::Accepted);
    }
}
