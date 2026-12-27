//! Optional parts of Bloop, each off until the person turns it on.
//!
//! A module that is off costs nothing: its protocol is not offered, no task
//! or file of its own exists, and the window shows nothing of it. The switch
//! here comes before what a person is allowed (see [`crate::Node::may`]).
//!
//! A module that is not finished ([`Module::built`]) stays off whatever the
//! settings say, and Settings never lists it.
use crate::people::What;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Module {
    /// Messages between trusted friends.
    Message,
    /// Calls and screen sharing. The voice works; it has no screen yet, and
    /// nothing is shared yet.
    Interact,
    /// Your own devices look after this computer, as far as you allow it.
    Reach,
}

impl Module {
    pub const ALL: [Module; 3] = [Module::Message, Module::Interact, Module::Reach];

    /// The name in `settings.json` and between the window and the core.
    pub const fn name(self) -> &'static str {
        match self {
            Module::Message => "message",
            Module::Interact => "interact",
            Module::Reach => "reach",
        }
    }
    pub fn parse(name: &str) -> Option<Module> {
        Module::ALL.into_iter().find(|m| m.name() == name)
    }
    /// Whether this version has the whole module: engine, tested screen and
    /// all. Only then can it be turned on or seen.
    pub const fn built(self) -> bool {
        match self {
            Module::Message | Module::Reach => true,
            Module::Interact => false,
        }
    }
    /// The protocol it speaks, for a module that has one.
    const fn alpn(self) -> Option<&'static [u8]> {
        match self {
            Module::Message => Some(protocol::MSG_ALPN),
            Module::Reach => Some(protocol::REACH_ALPN),
            Module::Interact => Some(protocol::INTERACT_ALPN),
        }
    }
    /// The module a permission belongs to. The others are part of the core.
    pub const fn of(what: What) -> Option<Module> {
        match what {
            What::Message => Some(Module::Message),
            What::Call => Some(Module::Interact),
            What::Thumbnails | What::Notes | What::Clipboard => None,
        }
    }
    /// The names of the modules Settings may offer.
    pub fn offered() -> Vec<&'static str> {
        (Module::ALL.into_iter())
            .filter(|m| m.built())
            .map(Module::name)
            .collect()
    }
}

/// The switches, as saved. Anything missing is off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Modules {
    pub message: bool,
    pub interact: bool,
    pub reach: bool,
}

impl Modules {
    pub const NONE: Modules = Modules {
        message: false,
        interact: false,
        reach: false,
    };
    /// No switch is on. Such settings are saved exactly as 0.6.0 saves them.
    pub fn is_off(&self) -> bool {
        *self == Self::NONE
    }
    pub fn set(&mut self, m: Module, on: bool) {
        match m {
            Module::Message => self.message = on,
            Module::Interact => self.interact = on,
            Module::Reach => self.reach = on,
        }
    }
    pub fn on(&self, m: Module) -> bool {
        match m {
            Module::Message => self.message,
            Module::Interact => self.interact,
            Module::Reach => self.reach,
        }
    }
    /// The same switches, with every module this version has not finished off.
    /// [`crate::Node::bind_modules`] starts with these, whatever was saved.
    pub fn finished(mut self) -> Self {
        for m in Module::ALL {
            self.set(m, self.on(m) && m.built());
        }
        self
    }
    /// The protocols to offer besides the core ones.
    pub(crate) fn alpns(&self) -> Vec<Vec<u8>> {
        (Module::ALL.into_iter())
            .filter(|m| self.on(*m))
            .filter_map(|m| m.alpn().map(<[u8]>::to_vec))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY: Modules = Modules {
        message: true,
        interact: true,
        reach: true,
    };

    #[test]
    fn everything_starts_off_and_settings_without_modules_stay_off() {
        assert!(Modules::default().is_off());
        assert!(serde_json::from_str::<Modules>("{}").unwrap().is_off());
        // An unknown name from a later version is no reason to fail.
        let later: Modules = serde_json::from_str(r#"{"later":true}"#).unwrap();
        assert!(later.is_off());
        assert!(Modules::NONE.alpns().is_empty());
    }

    #[test]
    fn an_unfinished_module_stays_off_whatever_the_settings_say() {
        for m in Module::ALL {
            assert_eq!(EVERY.finished().on(m), m.built(), "{m:?}");
            assert_eq!(Module::offered().contains(&m.name()), m.built(), "{m:?}");
        }
        // Changing this line is a decision to release it.
        assert!(!Module::Interact.built());
    }

    #[test]
    fn names_round_trip_and_a_switch_moves_alone() {
        for m in Module::ALL {
            assert_eq!(Module::parse(m.name()), Some(m));
            let mut one = Modules::NONE;
            one.set(m, true);
            let saved = serde_json::to_value(one).unwrap();
            for other in Module::ALL {
                assert_eq!(saved[other.name()], other == m);
            }
            one.set(m, false);
            assert!(one.is_off());
        }
        assert_eq!(Module::parse("Message"), None);
        assert_eq!(Module::parse(""), None);
    }
}
