use serde::{Deserialize, Serialize};

/// Why something did not happen. It never says whether a file outside the
/// allowed folders exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Denied {
    /// The kill switch was used.
    Killed,
    /// The log could not be written or is damaged.
    Audit,
    /// Something inside failed. Nothing more is allowed.
    Broken,
    NoLease,
    Revoked,
    Expired,
    WrongDevice,
    WrongLevel,
    TooManyRequests,
    TooManyCards,
    TooManyRunning,
    /// Too long, empty, or with characters nobody can see.
    Text,
    ProgramNotAllowed,
    ProgramChanged,
    ArgumentsNotAllowed,
    /// Outside the allowed folders, or not there at all.
    OutsideFolders,
    UnknownCard,
    CardChanged,
    CardUsed,
    CardExpired,
    InsecureOrigin,
    WrongOrigin,
    UnknownKey,
    BadSignature,
    /// The passkey did not check that the person was there.
    PersonNotChecked,
    /// A passkey counted backwards: there may be a copy of it.
    CopiedPasskey,
    /// The owner asked for a lease or key that is not allowed to exist.
    BadGrant,
    /// The program could not be started.
    CouldNotStart,
    /// The person has to say first that it is them.
    Locked,
    /// The line needs a yes of its own.
    AsksFirst,
}

impl std::fmt::Display for Denied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Denied::Killed => "everything was stopped on this computer",
            Denied::Audit => "the log cannot be written",
            Denied::Broken => "something went wrong inside, so nothing is allowed",
            Denied::NoLease => "there is no such permission",
            Denied::Revoked => "the permission was taken back",
            Denied::Expired => "the permission has ended",
            Denied::WrongDevice => "the permission is for another device",
            Denied::WrongLevel => "the permission is for something else",
            Denied::TooManyRequests => "too many requests",
            Denied::TooManyCards => "too many actions wait for approval",
            Denied::TooManyRunning => "too many programs are running",
            Denied::Text => "the request has text that is not allowed",
            Denied::ProgramNotAllowed => "the program is not allowed",
            Denied::ProgramChanged => "the program changed since it was allowed",
            Denied::ArgumentsNotAllowed => "the arguments are not allowed",
            Denied::OutsideFolders => "not in an allowed folder",
            Denied::UnknownCard => "this approval belongs to nothing that was asked",
            Denied::CardChanged => "the action differs from the one that was asked",
            Denied::CardUsed => "this approval was already used",
            Denied::CardExpired => "this approval came too late",
            Denied::InsecureOrigin => "approvals need a secure page",
            Denied::WrongOrigin => "the approval came from another page",
            Denied::UnknownKey => "the approval came from an unknown key",
            Denied::BadSignature => "the signature is wrong",
            Denied::PersonNotChecked => "the passkey did not check who was there",
            Denied::CopiedPasskey => "the passkey may have been copied",
            Denied::BadGrant => "this cannot be allowed",
            Denied::CouldNotStart => "the program could not be started",
            Denied::Locked => "it is locked",
            Denied::AsksFirst => "it needs a yes first",
        })
    }
}
impl std::error::Error for Denied {}
