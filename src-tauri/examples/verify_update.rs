// Verify exactly the release artifacts against the public key embedded in Bloop.
use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use minisign_verify::{PublicKey, Signature};
use std::{fs, path::PathBuf};
fn decode(data: &str) -> Result<String> {
    Ok(String::from_utf8(STANDARD.decode(data.trim())?)?)
}
fn main() -> Result<()> {
    let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json"))?;
    let key = PublicKey::decode(&decode(
        config["plugins"]["updater"]["pubkey"].as_str().unwrap(),
    )?)?;
    let version = env!("CARGO_PKG_VERSION");
    ensure!(
        config["version"] == version,
        "App and updater versions differ"
    );
    let paths: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    ensure!(!paths.is_empty(), "Provide the installer paths");
    for path in paths {
        let mut sig = path.as_os_str().to_owned();
        sig.push(".sig");
        let signature = Signature::decode(&decode(&fs::read_to_string(sig)?)?)?;
        key.verify(&fs::read(&path)?, &signature, true)?;
        let signed = signature
            .trusted_comment()
            .split('\t')
            .find_map(|value| value.strip_prefix("version:"));
        ensure!(
            signed == Some(version),
            "Signature does not bind v{version}"
        );
        println!("Verified {} for v{version}", path.display());
    }
    Ok(())
}
