//! What a started, idle Bloop engine costs, printed as JSON. The script
//! `scripts/footprint.mjs` builds this same file against v0.6.0 and against
//! this version, runs both here, and compares them. So it uses only what
//! v0.6.0 already had, and reads the numbers without another dependency.
use std::{collections::BTreeSet, path::Path, time::Duration};
use transfer_core::Node;

fn main() -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let dir = tempfile::tempdir()?;
        let store = dir.path().join("store");
        let (node, _events) = Node::bind_named(
            store.clone(),
            dir.path().join("out"),
            true,
            "Footprint".into(),
        )
        .await?;
        node.restore()?;
        // Something passing, such as news from the network, takes a task for a
        // moment. What is always there is in the lowest of several readings.
        let (mut tasks, mut open) = (usize::MAX, usize::MAX);
        tokio::time::sleep(Duration::from_secs(2)).await;
        for _ in 0..10 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            tasks = tasks.min(
                tokio::runtime::Handle::current()
                    .metrics()
                    .num_alive_tasks(),
            );
            open = open.min(open_files());
        }
        let seen = serde_json::json!({
            "tasks": tasks,
            "threads": threads(),
            "open": open,
            "libraries": libraries(),
            "files": files(&store, &store)?,
        });
        println!("{seen}");
        node.endpoint.close().await;
        anyhow::Ok(())
    })
}

fn files(root: &Path, at: &Path) -> anyhow::Result<BTreeSet<String>> {
    let mut all = BTreeSet::new();
    for entry in std::fs::read_dir(at)? {
        let path = entry?.path();
        all.insert(path.strip_prefix(root)?.to_string_lossy().into_owned());
        if path.is_dir() {
            all.extend(files(root, &path)?);
        }
    }
    Ok(all)
}

#[cfg(target_os = "macos")]
fn threads() -> usize {
    let me = std::process::id().to_string();
    let out = std::process::Command::new("/bin/ps")
        .args(["-M", "-p", &me])
        .output()
        .expect("ps runs");
    String::from_utf8_lossy(&out.stdout).lines().count() - 1
}
#[cfg(target_os = "macos")]
fn open_files() -> usize {
    // One of them is this listing itself, in both versions alike.
    std::fs::read_dir("/dev/fd").map_or(0, |d| d.count())
}
#[cfg(target_os = "macos")]
fn libraries() -> BTreeSet<String> {
    unsafe extern "C" {
        fn _dyld_image_count() -> u32;
        fn _dyld_get_image_name(index: u32) -> *const std::ffi::c_char;
    }
    // The first image is this program.
    (1..unsafe { _dyld_image_count() })
        .filter_map(|i| {
            let name = unsafe { _dyld_get_image_name(i) };
            (!name.is_null()).then(|| {
                unsafe { std::ffi::CStr::from_ptr(name) }
                    .to_string_lossy()
                    .into_owned()
            })
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn threads() -> usize {
    std::fs::read_dir("/proc/self/task").map_or(0, |d| d.count())
}
#[cfg(target_os = "linux")]
fn open_files() -> usize {
    std::fs::read_dir("/proc/self/fd").map_or(0, |d| d.count())
}
#[cfg(target_os = "linux")]
fn libraries() -> BTreeSet<String> {
    std::fs::read_to_string("/proc/self/maps")
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_whitespace().nth(5))
        .filter(|p| p.contains(".so"))
        .map(str::to_owned)
        .collect()
}

// Not measured on Windows: it needs calls no present dependency offers.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn threads() -> usize {
    0
}
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn open_files() -> usize {
    0
}
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn libraries() -> BTreeSet<String> {
    BTreeSet::new()
}
