//! The 6-digit safety number both screens show after pairing.
//!
//! It comes from the two identity keys alone, in either order, so it stays the same for a pair
//! and can be compared again later. If someone sat in the middle of pairing, each device holds a
//! different key for the other and the numbers differ.
//!
//! Six digits are only 20 bits, so on its own the number could be matched by trying about a
//! million keys. A man in the middle must first beat SPAKE2 (one guess at the code per pairing)
//! or have seen the QR code, and must do the search during that pairing, after both keys are
//! known. The hash is repeated many times to make each try slow, as Signal does for its numbers.

use std::fmt;

use iroh::PublicKey;
use sha2::{Digest, Sha512};

const CONTEXT: &[u8] = b"bloop/safety-number/v1";
/// Rounds of SHA-512 per number (Signal's fingerprint uses the same count).
const ROUNDS: usize = 5200;
const DIGITS: u64 = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SafetyNumber(u32);

impl SafetyNumber {
    /// The number for two identity keys; the same whichever is passed first.
    pub fn new(a: &PublicKey, b: &PublicKey) -> Self {
        let (low, high) = if a < b { (a, b) } else { (b, a) };
        let (low, high) = (low.as_bytes(), high.as_bytes());
        let mut hash = Sha512::new().chain_update(CONTEXT).chain_update(low).chain_update(high);
        let mut digest = hash.finalize_reset();
        for _ in 1..ROUNDS {
            hash.update(digest);
            hash.update(low);
            hash.update(high);
            digest = hash.finalize_reset();
        }
        let first: [u8; 8] = digest[..8].try_into().expect("SHA-512 gives 64 bytes");
        // 2^64 is so much larger than a million that the leftover bias is about 1 in 10^13.
        Self((u64::from_be_bytes(first) % DIGITS) as u32)
    }

    /// The six digits, with leading zeros.
    pub fn digits(&self) -> String {
        format!("{:06}", self.0)
    }
}

/// Shown as two groups of three, the way a person reads it out: `042 917`.
impl fmt::Display for SafetyNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let digits = self.digits();
        write!(f, "{} {}", &digits[..3], &digits[3..])
    }
}
