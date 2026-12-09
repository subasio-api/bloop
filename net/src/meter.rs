//! Counting a transfer's file bytes as they go, for showing progress. Only counts: nothing of
//! the files themselves passes through here.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::chunks::KIND_CHUNK;
use crate::file_key::{Suite, TAG_LEN};

/// File bytes sent (by the sender) or saved (by the receiver) so far, shared with whoever shows
/// the progress. Cloning shares the same count.
#[derive(Clone, Debug, Default)]
pub struct Meter(Arc<AtomicU64>);

impl Meter {
    /// A meter at zero.
    pub fn new() -> Self {
        Self::default()
    }

    /// File bytes counted so far.
    pub fn bytes(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }

    /// Starts again from `bytes` (a resumed transfer, at what the receiver kept).
    pub(crate) fn set(&self, bytes: u64) {
        self.0.store(bytes, Ordering::Relaxed);
    }

    pub(crate) fn add(&self, bytes: u64) {
        self.0.fetch_add(bytes, Ordering::Relaxed);
    }

    /// Counts the file bytes a part's frame carries.
    pub(crate) fn count(&self, frame: &[u8]) {
        let bytes = file_bytes(frame);
        if bytes > 0 {
            self.add(bytes);
        }
    }
}

/// Plain file bytes in a sealed chunk frame of a file; 0 for an end frame or anything else.
/// Only called on frames of parts (never the manifest's, which are chunk frames too).
fn file_bytes(frame: &[u8]) -> u64 {
    if frame.first() != Some(&KIND_CHUNK) {
        return 0;
    }
    let Some(suite) = frame.get(1).copied().and_then(Suite::from_byte) else { return 0 };
    frame.len().saturating_sub(2 + suite.nonce_len() + TAG_LEN) as u64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunks::{CHUNK_LEN, Sealer};
    use crate::file_key::FileKey;

    #[test]
    fn counts_the_plain_bytes_of_chunk_frames_only() {
        let key = FileKey::random().unwrap();
        for suite in [Suite::Aes256Gcm, Suite::XChaCha20Poly1305] {
            let mut sealer = Sealer::with_suite(&key, 0, suite);
            let meter = Meter::new();
            meter.count(&sealer.seal_chunk(&vec![7u8; CHUNK_LEN]).unwrap());
            meter.count(&sealer.seal_chunk(&[7u8; 5]).unwrap());
            let sent = CHUNK_LEN as u64 + 5;
            assert_eq!(meter.bytes(), sent);
            let (end, _) = sealer.finish().unwrap();
            meter.count(&end);
            assert_eq!(meter.bytes(), sent, "an end frame carries no file bytes");
        }
        let meter = Meter::new();
        for junk in [&[][..], &[KIND_CHUNK][..], &[KIND_CHUNK, 9, 0, 0][..], &[KIND_CHUNK, 1, 0][..]] {
            meter.count(junk);
        }
        assert_eq!(meter.bytes(), 0);
        let shared = meter.clone();
        shared.add(3);
        assert_eq!(meter.bytes(), 3, "clones share one count");
    }
}
