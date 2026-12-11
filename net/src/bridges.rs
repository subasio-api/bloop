//! Tor bridges (C10, item 51): the helper programs that carry Tor's traffic in disguise, the
//! bridge lines they connect to, and the settings that point Arti at them.
//!
//! WebTunnel runs through lyrebird and Snowflake through its own client; both are the Tor
//! Project's programs, shipped beside the desktop app ([`Helpers::beside`]). Arti starts one only
//! when Tor needs it. Snowflake's public bridges are built in ([`BridgeLines::builtin`]); WebTunnel
//! bridges are handed out one by one by bridges.torproject.org, so none are built in and that
//! rung is skipped until some are added.

use std::path::{Path, PathBuf};

use arti_client::config::pt::TransportConfigBuilder;
use arti_client::config::{BoolOrAuto, BridgeConfigBuilder, CfgPath, TorClientConfigBuilder};

use crate::tor::TorError;
use crate::tor_access::TorAccess;

/// Snowflake's two public bridges, as Tor Browser lists them (`tor-browser-build`,
/// `bridges_list.snowflake.txt`; copied from Arti 0.49's Snowflake example). Refresh from there.
const SNOWFLAKE_LINES: &str = include_str!("bridges.snowflake.txt");

/// The helper programs (pluggable transports) found on this computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Helpers {
    /// lyrebird: WebTunnel (and obfs4, which Bloop does not use).
    pub lyrebird: Option<PathBuf>,
    /// Snowflake's client.
    pub snowflake: Option<PathBuf>,
}

impl Helpers {
    /// The helper names, without the platform's program suffix.
    pub const LYREBIRD: &str = "lyrebird";
    pub const SNOWFLAKE: &str = "snowflake-client";

    /// The helpers in `dir`, the app's own folder, where the desktop bundle puts them.
    pub fn beside(dir: &Path) -> Self {
        let find = |name: &str| {
            let path = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            path.is_file().then_some(path)
        };
        Self { lyrebird: find(Self::LYREBIRD), snowflake: find(Self::SNOWFLAKE) }
    }

    /// The helpers in the first of `dirs` that has each one: the app's own folder first, then
    /// the folder a person (or an on-demand fetch) filled in the app's data folder. Nothing is
    /// downloaded here; a helper that is in none of them stays `None` and its rung is skipped.
    pub fn in_dirs(dirs: &[&Path]) -> Self {
        let mut found = Self::default();
        for dir in dirs {
            let here = Self::beside(dir);
            found.lyrebird = found.lyrebird.or(here.lyrebird);
            found.snowflake = found.snowflake.or(here.snowflake);
        }
        found
    }

    /// The file names of the helpers not found, to place in the helpers folder.
    pub fn missing(&self) -> Vec<String> {
        [(&self.lyrebird, Self::LYREBIRD), (&self.snowflake, Self::SNOWFLAKE)]
            .into_iter()
            .filter(|(path, _)| path.is_none())
            .map(|(_, name)| format!("{name}{}", std::env::consts::EXE_SUFFIX))
            .collect()
    }

    fn of(&self, access: TorAccess) -> Option<&Path> {
        match access {
            TorAccess::Plain => None,
            TorAccess::WebTunnel => self.lyrebird.as_deref(),
            TorAccess::Snowflake => self.snowflake.as_deref(),
        }
    }
}

/// Bridge lines by transport, written as Tor Browser and bridges.torproject.org write them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BridgeLines {
    webtunnel: Vec<String>,
    snowflake: Vec<String>,
}

impl BridgeLines {
    /// The built-in lines: Snowflake's public bridges, no WebTunnel bridges.
    pub fn builtin() -> Self {
        let mut lines = Self::default();
        for line in SNOWFLAKE_LINES.lines().filter(|line| !line.trim().is_empty()) {
            lines.add(line).expect("the built-in bridge lines parse");
        }
        lines
    }

    /// Adds one line (a leading `Bridge` is allowed). Only WebTunnel and Snowflake bridges are
    /// taken: a plain bridge would show Tor use, and other transports have no helper here.
    pub fn add(&mut self, line: &str) -> Result<(), TorError> {
        let line = line.trim();
        let _: BridgeConfigBuilder = line.parse().map_err(|e: arti_client::config::BridgeParseError| TorError::Config(e.to_string()))?;
        let body = line.strip_prefix("Bridge ").unwrap_or(line).trim_start();
        let list = match body.split_whitespace().next() {
            Some("webtunnel") => &mut self.webtunnel,
            Some("snowflake") => &mut self.snowflake,
            _ => return Err(TorError::Config("only WebTunnel and Snowflake bridges are used".into())),
        };
        if !list.iter().any(|known| known == body) {
            list.push(body.to_owned());
        }
        Ok(())
    }

    fn of(&self, access: TorAccess) -> &[String] {
        match access {
            TorAccess::Plain => &[],
            TorAccess::WebTunnel => &self.webtunnel,
            TorAccess::Snowflake => &self.snowflake,
        }
    }
}

/// The helpers and bridge lines this install has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bridges {
    pub helpers: Helpers,
    pub lines: BridgeLines,
}

impl Bridges {
    /// The bridges this install can run: a helper and at least one line each, in the order tried.
    pub fn usable(&self) -> Vec<TorAccess> {
        TorAccess::BRIDGES
            .into_iter()
            .filter(|&access| self.helpers.of(access).is_some() && !self.lines.of(access).is_empty())
            .collect()
    }

    /// Points `builder` at `access`: no bridges for plain Tor, else that bridge's lines and helper.
    pub(crate) fn apply(&self, builder: &mut TorClientConfigBuilder, access: TorAccess) -> Result<(), TorError> {
        let config = |error: &dyn std::fmt::Display| TorError::Config(error.to_string());
        let (Some(protocol), Some(helper)) = (access.transport(), self.helpers.of(access)) else {
            if access != TorAccess::Plain {
                return Err(TorError::Config(format!("no {access} helper")));
            }
            builder.bridges().enabled(BoolOrAuto::Explicit(false));
            return Ok(());
        };
        let lines = self.lines.of(access);
        if lines.is_empty() {
            return Err(TorError::Config(format!("no {access} bridge lines")));
        }
        for line in lines {
            builder.bridges().bridges().push(line.parse().map_err(|e: arti_client::config::BridgeParseError| config(&e))?);
        }
        let mut transport = TransportConfigBuilder::default();
        transport
            .protocols(vec![protocol.parse().map_err(|e| config(&e))?])
            .path(CfgPath::new_literal(helper))
            .run_on_startup(false);
        builder.bridges().transports().push(transport);
        builder.bridges().enabled(BoolOrAuto::Explicit(true));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use TorAccess::{Plain, Snowflake, WebTunnel};

    const WEBTUNNEL: &str = "webtunnel [2001:db8::1]:443 0123456789ABCDEF0123456789ABCDEF01234567 url=https://bridge.example/secret-path ver=0.0.1";

    fn helpers(dir: &Path) -> Helpers {
        Helpers { lyrebird: Some(dir.join("lyrebird")), snowflake: Some(dir.join("snowflake-client")) }
    }

    #[test]
    fn built_in_lines_are_snowflake_only() {
        let lines = BridgeLines::builtin();
        assert_eq!(lines.of(Snowflake).len(), 2);
        assert!(lines.of(WebTunnel).is_empty());
    }

    #[test]
    fn only_disguised_bridges_are_taken_once_each() {
        let mut lines = BridgeLines::default();
        lines.add(&format!("Bridge {WEBTUNNEL}")).unwrap();
        lines.add(WEBTUNNEL).unwrap();
        assert_eq!(lines.of(WebTunnel), [WEBTUNNEL]);
        let plain = "192.0.2.83:80 0BAC39417268B96B9F514EF763FA6FBA1A788956";
        assert!(lines.add(plain).is_err(), "a plain bridge shows Tor use");
        assert!(lines.add("obfs4 192.0.2.1:80 0BAC39417268B96B9F514EF763FA6FBA1A788956 cert=x iat-mode=0").is_err());
        assert!(lines.add("webtunnel nonsense").is_err());
    }

    #[test]
    fn a_bridge_needs_its_helper_and_a_line() {
        let dir = Path::new("helpers");
        let mut bridges = Bridges { helpers: helpers(dir), lines: BridgeLines::builtin() };
        assert_eq!(bridges.usable(), [Snowflake], "no WebTunnel line yet");
        bridges.lines.add(WEBTUNNEL).unwrap();
        assert_eq!(bridges.usable(), [WebTunnel, Snowflake]);
        bridges.helpers.snowflake = None;
        assert_eq!(bridges.usable(), [WebTunnel]);
    }

    #[test]
    fn helpers_come_from_the_app_folder_then_the_data_folder() {
        let root = std::env::temp_dir().join(format!("bloop-helpers-dirs-{}", std::process::id()));
        let (app, data) = (root.join("app"), root.join("data"));
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let name = |n: &str| format!("{n}{}", std::env::consts::EXE_SUFFIX);
        std::fs::write(app.join(name("lyrebird")), b"").unwrap();
        std::fs::write(data.join(name("lyrebird")), b"").unwrap();
        std::fs::write(data.join(name("snowflake-client")), b"").unwrap();
        let found = Helpers::in_dirs(&[&app, &data]);
        assert_eq!(found.lyrebird, Some(app.join(name("lyrebird"))), "the app's own copy wins");
        assert_eq!(found.snowflake, Some(data.join(name("snowflake-client"))));
        assert!(found.missing().is_empty());
        let none = Helpers::in_dirs(&[&root.join("nowhere")]);
        assert_eq!(none.missing(), vec![name("lyrebird"), name("snowflake-client")]);
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn helpers_are_found_beside_the_app() {
        let dir = std::env::temp_dir().join(format!("bloop-helpers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lyrebird = dir.join(format!("lyrebird{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&lyrebird, b"").unwrap();
        let found = Helpers::beside(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found, Helpers { lyrebird: Some(lyrebird), snowflake: None });
    }

    #[test]
    fn each_way_sets_arti_up_for_its_bridge() {
        let dir = Path::new("helpers");
        let mut bridges = Bridges { helpers: helpers(dir), lines: BridgeLines::builtin() };
        bridges.lines.add(WEBTUNNEL).unwrap();
        let mut plain = TorClientConfigBuilder::default();
        bridges.apply(&mut plain, Plain).unwrap();
        assert!(plain.bridges().bridges().is_empty() && plain.bridges().transports().is_empty());
        plain.build().expect("Arti takes it");

        for (access, count) in [(WebTunnel, 1), (Snowflake, 2)] {
            let mut builder = TorClientConfigBuilder::default();
            bridges.apply(&mut builder, access).unwrap();
            assert_eq!(builder.bridges().bridges().len(), count, "{access}");
            assert_eq!(builder.bridges().transports().len(), 1, "one helper for {access}");
            builder.build().expect("Arti checks every bridge has its helper");
        }

        bridges.helpers.lyrebird = None;
        assert!(bridges.apply(&mut TorClientConfigBuilder::default(), WebTunnel).is_err());
        bridges.lines = BridgeLines::default();
        assert!(bridges.apply(&mut TorClientConfigBuilder::default(), Snowflake).is_err());
    }
}
