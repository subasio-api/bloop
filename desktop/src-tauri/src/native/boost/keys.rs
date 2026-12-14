//! LAN Boost's keys, all from the one 128-bit secret in the link's `#` fragment (which a browser
//! never sends to a server). HKDF-SHA256, the same in the micro-app (`web/src/boost/keys.ts`,
//! pure JS: a plain `http://` page has no `crypto.subtle`):
//! - the **token** every API request carries, so nobody without the link can use the server;
//! - one file-layer **transfer key** per transfer id, so every file is sealed end to end
//!   (XChaCha20-Poly1305 or AES-256-GCM frames of `bloop-file-layer`) whatever the network.

use bloop_net::FileKey;
use data_encoding::BASE64URL_NOPAD;
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

/// Bytes in the secret: 128 bits.
pub const SECRET_LEN: usize = 16;
/// Bytes in a transfer id (random, chosen by the side that sends).
pub const TRANSFER_ID_LEN: usize = 16;
const TOKEN_INFO: &[u8] = b"bloop boost v1 token";
const TRANSFER_INFO: &[u8] = b"bloop boost v1 transfer";

/// The secret behind one Boost session. Never written down; gone when the session ends.
pub struct BoostSecret(Zeroizing<[u8; SECRET_LEN]>);

impl BoostSecret {
    /// A new secret from the OS random source.
    pub fn generate() -> Result<Self, String> {
        let mut bytes = Zeroizing::new([0u8; SECRET_LEN]);
        getrandom::fill(bytes.as_mut_slice()).map_err(|e| format!("no random numbers: {e}"))?;
        Ok(Self(bytes))
    }

    pub fn from_bytes(bytes: [u8; SECRET_LEN]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// The fragment of the link: base64url without padding (22 characters).
    pub fn fragment(&self) -> String {
        BASE64URL_NOPAD.encode(self.0.as_slice())
    }

    /// What every API request must carry, as 64 lowercase hex digits.
    pub fn token(&self) -> String {
        hex(self.expand(TOKEN_INFO).as_slice())
    }

    /// The file-layer key of transfer `id`.
    pub fn transfer_key(&self, id: &[u8; TRANSFER_ID_LEN]) -> FileKey {
        let mut info = Vec::with_capacity(TRANSFER_INFO.len() + TRANSFER_ID_LEN);
        info.extend_from_slice(TRANSFER_INFO);
        info.extend_from_slice(id);
        FileKey::from_bytes(*self.expand(&info))
    }

    fn expand(&self, info: &[u8]) -> Zeroizing<[u8; 32]> {
        let mut out = Zeroizing::new([0u8; 32]);
        Hkdf::<Sha256>::new(None, self.0.as_slice()).expand(info, out.as_mut_slice()).expect("32 bytes");
        out
    }
}

/// Lowercase hex.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A transfer id from 32 hex digits.
pub fn transfer_id(text: &str) -> Option<[u8; TRANSFER_ID_LEN]> {
    if text.len() != TRANSFER_ID_LEN * 2 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut id = [0u8; TRANSFER_ID_LEN];
    for (i, byte) in id.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(id)
}

/// Compares two strings in time that depends only on their lengths.
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same vector is checked in `web/src/boost/keys.test.ts`, so both sides derive alike.
    #[test]
    fn keys_match_the_shared_vector() {
        let secret = BoostSecret::from_bytes(core::array::from_fn(|i| i as u8));
        assert_eq!(secret.fragment(), "AAECAwQFBgcICQoLDA0ODw");
        assert_eq!(secret.token(), "b6c07a8064c714ae81a64195f8ac0e469ff54b5e4db58795e4835627a3bc9bd1");
        let id: [u8; 16] = core::array::from_fn(|i| 0xa0 + i as u8);
        assert_eq!(hex(secret.transfer_key(&id).as_bytes()), "4ccc1ed439605feb47f8fb80a1eee82126c009abe9fbb8f922d91f120b507c11");
        assert_ne!(secret.transfer_key(&id).as_bytes(), secret.transfer_key(&[0; 16]).as_bytes());
    }

    #[test]
    fn transfer_ids_parse_only_from_32_hex_digits() {
        assert_eq!(transfer_id("a0a1a2a3a4a5a6a7a8a9aaabacadaeaf"), Some(core::array::from_fn(|i| 0xa0 + i as u8)));
        assert_eq!(transfer_id("a0a1"), None);
        assert_eq!(transfer_id("g0a1a2a3a4a5a6a7a8a9aaabacadaeaf"), None);
        assert_eq!(transfer_id("+0a1a2a3a4a5a6a7a8a9aaabacadaeaf"), None);
    }

    #[test]
    fn same_compares_whole_strings() {
        assert!(same("abc", "abc"));
        assert!(!same("abc", "abd"));
        assert!(!same("abc", "abcd"));
    }
}
