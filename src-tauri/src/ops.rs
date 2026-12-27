//! Everything the window can ask for. `ui/ops.ts` lists the same names, and a
//! test keeps the two the same.
macro_rules! ops {
    ($($variant:ident = $name:literal,)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Deserialize)]
        pub(crate) enum Op {
            $(#[serde(rename = $name)] $variant,)*
        }
        impl Op {
            pub(crate) fn name(self) -> &'static str {
                match self { $(Op::$variant => $name,)* }
            }
            #[cfg(test)]
            pub(crate) const ALL: &[Op] = &[$(Op::$variant,)*];
        }
    };
}
ops! {
    Init = "init",
    UpdateCheck = "update-check",
    UpdateInstall = "update-install",
    UpdateManual = "update-manual",
    Snapshot = "snapshot",
    RefreshNetwork = "refresh-network",
    DeviceCode = "device-code",
    ReviewDevice = "review-device",
    Pick = "pick",
    TicketFile = "ticket-file",
    Measure = "measure",
    Paste = "paste",
    Text = "text",
    Beam = "beam",
    Alias = "alias",
    Forget = "forget",
    Folder = "folder",
    Theme = "theme",
    Offline = "offline",
    Trust = "trust",
    Save = "save",
    Login = "login",
    Label = "label",
    Pin = "pin",
    Color = "color",
    PhoneMark = "phone-mark",
    Block = "block",
    KnownOnly = "known-only",
    KeepHistory = "keep-history",
    HoldAfter = "hold-after",
    Relay = "relay",
    Module = "module",
    People = "people",
    PhoneApp = "phone-app",
    PhoneInterfaces = "phone-interfaces",
    Phone = "phone",
    Stop = "stop",
    ShareTicket = "share-ticket",
    ClearHistory = "clear-history",
    PairShow = "pair-show",
    PairJoin = "pair-join",
    PairEnd = "pair-end",
    CancelPrepare = "cancel-prepare",
    Retry = "retry",
    Receive = "receive",
    Send = "send",
    SendAgain = "send-again",
    Reply = "reply",
    QuickNote = "quick-note",
    Messages = "messages",
    MessageSend = "message-send",
    MessageRead = "message-read",
    MessageTyping = "message-typing",
    MessageHold = "message-hold",
    MessageRing = "message-ring",
    MessageVoice = "message-voice",
    ReachAllow = "reach-allow",
    ReachEnd = "reach-end",
    ReachAnswer = "reach-answer",
    ReachRunStop = "reach-run-stop",
    ReachStop = "reach-stop",
    ReachRecord = "reach-record",
    ReachAgent = "reach-agent",
    Call = "call",
    CallAnswer = "call-answer",
    CallEnd = "call-end",
    CallMute = "call-mute",
    CallWindows = "call-windows",
    CallShare = "call-share",
    CallUnshare = "call-unshare",
    CallPoint = "call-point",
    CallBlind = "call-blind",
    Copy = "copy",
    RevealFile = "reveal-file",
    Reveal = "reveal",
    CopyText = "copy-text",
    AcceptOnly = "accept-only",
    UnpackHeld = "unpack-held",
    DiscardHeld = "discard-held",
    Pause = "pause",
    Resume = "resume",
    Cancel = "cancel",
    Accept = "accept",
    Decline = "decline",
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_knows_the_same_operations() {
        let ts = include_str!("../../ui/ops.ts");
        let listed: Vec<&str> = ts.split('"').skip(1).step_by(2).collect();
        let here: Vec<&str> = Op::ALL.iter().map(|o| o.name()).collect();
        assert_eq!(listed, here);
    }
}
