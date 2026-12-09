//! A Nearby network's name and password, made new each time it starts.

/// 32 characters with no look-alikes (no 0/O, 1/I/l), so a 5-bit slice of a random byte picks
/// one without bias.
const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// Characters in the password: 16 × 5 bits = 80 bits, well past what WPA2 guessing can reach.
const PASSWORD_LEN: usize = 16;
/// Characters after "Bloop-" in the name.
const NAME_LEN: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credentials {
    ssid: String,
    password: String,
}

impl Credentials {
    pub fn generate() -> Result<Self, String> {
        let mut bytes = [0u8; NAME_LEN + PASSWORD_LEN];
        getrandom::fill(&mut bytes).map_err(|e| format!("no randomness for the network password: {e}"))?;
        let pick = |range: &[u8]| -> String { range.iter().map(|b| ALPHABET[usize::from(b & 31)] as char).collect() };
        Ok(Self { ssid: format!("Bloop-{}", pick(&bytes[..NAME_LEN])), password: pick(&bytes[NAME_LEN..]) })
    }

    pub fn ssid(&self) -> &str {
        &self.ssid
    }

    pub fn password(&self) -> &str {
        &self.password
    }
}
