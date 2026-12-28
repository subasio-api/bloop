//! What one of your devices may ask of another, and nothing more.
//!
//! This crate decides and records. It has no network, no screen and no
//! settings; `transfer-core`'s `reach` module connects it to those. It assumes
//! the worst of whoever asks: a program whose every word may be chosen by an
//! attacker.
//!
//! - [`Policy::start`] gives three separate things. [`Owner`] grants and takes
//!   back leases and must stay with the person at this computer. [`Gate`] is all
//!   that code talking to other devices may have: it opens what was granted.
//!   [`KillSwitch`] ends everything at once.
//! - A lease names one device, one [`Scope`], its folders and programs, and an
//!   end. Leases live in memory only, so restarting Bloop ends them all.
//! - [`Gate::open`] gives a [`Session`] whose type is its level. What a level
//!   may not do does not exist on its type.
//! - Everything granted, asked, allowed, refused and ended is in the [`audit`]
//!   log. What cannot be recorded does not happen.
//!
//! | Level | May |
//! |---|---|
//! | [`Level0Observe`] | see that it is allowed to look, and when files in its folders change |
//! | [`Level1SandboxedOperator`] | run listed programs with listed arguments, reading listed folders, in the system's sandbox. They change nothing. Anything that can start other code needs a signed card |
//! | [`Level2SignedActionCards`] | propose one exact action in a listed folder, and run it once a person signed it. If the lease says so, also one exact touch of a window |
//! | [`Level3TimeBoxedGlass`] | get permits for mouse and keyboard, for at most 20 minutes |
//! | [`Level4Operator`] | run the person's own lines, once they said that it is them. What usually destroys something needs a signed card. A model's work runs in the system's sandbox, which lets it change one folder |
//!
//! # What does not compile
//!
//! Looking gives no way to run anything:
//! ```
//! use reach_policy::*;
//! fn look(s: &Session<Level0Observe>) { let _ = s.observe("load"); }
//! ```
//! ```compile_fail,E0599
//! use reach_policy::*;
//! fn run(s: &Session<Level0Observe>, a: &Action) { let _ = s.run(a); }
//! ```
//! ```compile_fail,E0599
//! use reach_policy::*;
//! fn propose(s: &Session<Level0Observe>, a: &Action) { let _ = s.propose(a); }
//! ```
//! ```compile_fail,E0599
//! use reach_policy::*;
//! fn signed(s: &Session<Level0Observe>, c: &ActionCard, a: &Approval) { let _ = s.run_signed(c, a); }
//! ```
//! ```compile_fail,E0599
//! use reach_policy::*;
//! fn start(s: &std::sync::Arc<Session<Level0Observe>>, c: &ActionCard, a: &Approval, l: std::sync::Arc<dyn Listener>) {
//!     let _ = s.start_signed(c, a, l);
//! }
//! ```
//! ```compile_fail,E0599
//! use reach_policy::*;
//! fn input(s: &Session<Level0Observe>) { let _ = s.input(); }
//! ```
//! Neither do the levels between give input, nor does Level 2 run unsigned:
//! ```compile_fail,E0599
//! use reach_policy::*;
//! fn input(s: &Session<Level1SandboxedOperator>) { let _ = s.input(); }
//! ```
//! ```compile_fail,E0599
//! use reach_policy::*;
//! fn input(s: &Session<Level2SignedActionCards>) { let _ = s.input(); }
//! ```
//! ```compile_fail,E0599
//! use reach_policy::*;
//! fn run(s: &Session<Level2SignedActionCards>, a: &Action) { let _ = s.run(a); }
//! ```
//! No other crate can make a session, a permit or a level of its own:
//! ```compile_fail,E0451
//! use reach_policy::*;
//! fn forge(old: Session<Level0Observe>) -> Session<Level2SignedActionCards> {
//!     Session { shared: todo!(), lease: todo!(), terms: todo!(), level: std::marker::PhantomData }
//! }
//! ```
//! ```compile_fail,E0423
//! let permit = reach_policy::InputPermit(std::marker::PhantomData);
//! ```
//! A touch of a window comes only from a signed card, and only once:
//! ```compile_fail,E0423
//! fn forge(touch: reach_policy::Touching) { let _ = reach_policy::TouchPermit(touch); }
//! ```
//! ```compile_fail,E0599
//! fn twice(permit: reach_policy::TouchPermit) { let _ = (permit.clone(), permit); }
//! ```
//! ```compile_fail,E0599
//! use reach_policy::*;
//! fn touch(s: &Session<Level0Observe>, t: &Touching) { let _ = s.propose_touch(t); }
//! ```
//! ```compile_fail,E0277
//! struct Mine;
//! impl reach_policy::Level for Mine {
//!     const SCOPE: reach_policy::Scope = reach_policy::Scope::Level3TimeBoxedGlass;
//! }
//! ```
//! A session cannot be copied, nor changed into another level:
//! ```compile_fail,E0599
//! use reach_policy::*;
//! fn two(s: Session<Level0Observe>) { let _ = (s.clone(), s); }
//! ```

mod approval;
pub mod audit;
mod card;
#[cfg(windows)]
mod conpty;
mod denied;
mod disks;
mod id;
mod lease;
mod operate;
mod path;
mod risk;
mod run;
mod session;
#[cfg(test)]
mod tests;
mod text;
mod touch;

pub use approval::{Approval, ApproverKey, KeyKind, Origin, PublicKey};
pub use card::{Action, ActionCard, Signable};
pub use denied::Denied;
pub use id::{Id, LeaseId, Nonce, PeerKey};
pub use lease::{Arg, Folder, Grant, ProgramRule, Scope};
pub use operate::{Bound, OpenCard, Opens, Task, line_program};
pub use risk::{Risk, Shell, only_reads, risk};
pub use run::{Ended, Finish, Keys, Listener, RunOutput};
pub use session::{
    Gate, Given, InputPermit, KillSwitch, Level, Level0Observe, Level1SandboxedOperator,
    Level2SignedActionCards, Level3TimeBoxedGlass, Level4Operator, Outcome, Owner, Policy, Session,
    Stop, WatchedFile,
};
pub use text::hidden;
pub use touch::{Act, MOST_TYPED, TouchCard, TouchPermit, Touching};
