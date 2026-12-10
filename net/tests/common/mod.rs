//! Helpers for the transfer tests: temp folders that clean up after themselves, two connected
//! endpoints on loopback, and free disk space.

#![allow(dead_code)]

pub mod censor;
pub mod fake_tor;
pub mod nostr_relay;
pub mod relay_net;
pub mod wire;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use bloop_net::{ALPN, builder};
use iroh::endpoint::{Connection, PortmapperConfig};
use iroh::{Endpoint, RelayMode};

/// A temp folder named `bloop-…` (so `npm run clean:temp` finds leftovers), removed on drop,
/// including when a test fails.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(label: &str) -> Self {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock").as_nanos();
        let dir = std::env::temp_dir().join(format!("bloop-net-{label}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("temp dir");
        Self(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Two endpoints on 127.0.0.1 with no relay, lookup or port mapping, and connections between
/// them: (sender's endpoint and connection, receiver's endpoint and connection), and with
/// [`Pair::lanes`] more connections, the same ones in the same order on each side.
pub struct Pair {
    pub sender: Endpoint,
    pub receiver: Endpoint,
    pub to_receiver: Connection,
    pub from_sender: Connection,
    pub out: Vec<Connection>,
    pub inc: Vec<Connection>,
}

pub async fn bind() -> Endpoint {
    builder(RelayMode::Disabled)
        .portmapper_config(PortmapperConfig::Disabled)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .expect("loopback address")
        .bind()
        .await
        .expect("endpoint binds")
}

impl Pair {
    pub async fn connect() -> Self {
        Self::lanes(1).await
    }

    /// `n` connections between the two endpoints, made one after another so both sides list
    /// them in the same order.
    pub async fn lanes(n: usize) -> Self {
        let (sender, receiver) = (bind().await, bind().await);
        let (mut out, mut inc) = (Vec::new(), Vec::new());
        for _ in 0..n {
            let accept = {
                let receiver = receiver.clone();
                tokio::spawn(async move { receiver.accept().await.expect("incoming").await.expect("accepted") })
            };
            out.push(sender.connect(receiver.addr(), ALPN).await.expect("connects"));
            inc.push(accept.await.expect("accept task"));
        }
        let (to_receiver, from_sender) = (out[0].clone(), inc[0].clone());
        Self { sender, receiver, to_receiver, from_sender, out, inc }
    }

    pub async fn close(self) {
        for conn in &self.out {
            conn.close(0u32.into(), b"done");
        }
        tokio::join!(self.sender.close(), self.receiver.close());
    }
}

/// Every name in `dir` and below, as `/`-separated paths, sorted.
pub fn tree(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((at, prefix)) = stack.pop() {
        for entry in fs::read_dir(&at).expect("read dir") {
            let entry = entry.expect("entry");
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if entry.file_type().expect("type").is_dir() {
                stack.push((entry.path(), format!("{name}/")));
            }
            found.push(name);
        }
    }
    found.sort();
    found
}

/// Bytes free for this user on the drive holding `dir`, if the system says.
#[cfg(windows)]
pub fn free_bytes(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, free: *mut u64, total: *mut u64, total_free: *mut u64) -> i32;
    }
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free = 0u64;
    // SAFETY: `wide` is a NUL-terminated UTF-16 path that outlives the call; the two optional
    // outputs may be null.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(free)
}

/// Bytes free for this user on the drive holding `dir`, if the system says.
#[cfg(not(windows))]
pub fn free_bytes(dir: &Path) -> Option<u64> {
    let out = std::process::Command::new("df").arg("-Pk").arg(dir).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let kib: u64 = text.lines().nth(1)?.split_whitespace().nth(3)?.parse().ok()?;
    Some(kib * 1024)
}
