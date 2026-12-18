use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
pub const CHUNK: usize = 1024 * 1024;
pub type Digest = [u8; 32];

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub hash: Digest,
    pub dir: bool,
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Manifest(pub Vec<Entry>);
impl Manifest {
    pub fn id(&self) -> String {
        blake3::hash(&serde_json::to_vec(self).unwrap())
            .to_hex()
            .to_string()
    }
    pub fn total(&self) -> u64 {
        self.0.iter().map(|e| e.size).sum()
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.0.is_empty() && self.0.len() <= 50000,
            "Invalid entry count"
        );
        let mut names = HashSet::new();
        let mut total = 0u64;
        for e in &self.0 {
            ensure!(
                e.name.len() <= 4096
                    && clean(&e.name)? == e.name
                    && names.insert(e.name.to_lowercase()),
                "Unsafe or duplicate name"
            );
            ensure!(!e.dir || e.size == 0, "Invalid folder");
            total = total.checked_add(e.size).context("Oversized transfer")?;
        }
        Ok(())
    }
}
pub fn clean(name: &str) -> Result<String> {
    ensure!(
        !name.contains('\\') && name.as_bytes().get(1) != Some(&b':'),
        "Invalid path"
    );
    name.split('/')
        .map(|part| {
            ensure!(
                !part.is_empty() && part != "." && part != "..",
                "Unsafe relative path"
            );
            let s = sanitize_filename::sanitize_with_options(
                part,
                sanitize_filename::Options {
                    windows: true,
                    truncate: true,
                    replacement: "_",
                },
            );
            ensure!(
                !s.is_empty() && !s.to_lowercase().ends_with(".part"),
                "Invalid or reserved file name"
            );
            Ok(s)
        })
        .collect::<Result<Vec<_>>>()
        .map(|v| v.join("/"))
}
pub fn destination(root: &Path, name: &str, dir: bool) -> Result<PathBuf> {
    let mut p = root.to_owned();
    for c in clean(name)?.split('/') {
        p.push(c);
        if let Ok(m) = p.symlink_metadata() {
            ensure!(!link(&m), "Link in destination");
        }
    }
    if dir {
        fs::create_dir_all(&p)?
    } else {
        fs::create_dir_all(p.parent().unwrap())?
    }
    Ok(p)
}
fn link(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        m.is_symlink()
    }
}
pub fn atomic(path: &Path, data: &[u8]) -> Result<()> {
    let mut f = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    f.write_all(data)?;
    f.as_file().sync_all()?;
    f.persist(path)?;
    Ok(())
}
pub fn hash(path: &Path) -> Result<Digest> {
    let mut h = blake3::Hasher::new();
    h.update_reader(File::open(path)?)?;
    Ok(*h.finalize().as_bytes())
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Share {
    pub manifest: Manifest,
    pub sources: Vec<PathBuf>,
    pub token: Digest,
    #[serde(default)]
    pub chunks: Vec<Vec<Digest>>,
}
pub fn prepare(paths: Vec<PathBuf>) -> Result<Share> {
    let mut pairs = vec![];
    for p in paths {
        ensure!(
            !link(&p.symlink_metadata()?),
            "Select original files instead of links"
        );
        let p = p.canonicalize()?;
        let base = p
            .parent()
            .context("Select a folder below the volume root")?;
        for item in walkdir::WalkDir::new(&p).follow_links(false) {
            let item = item?;
            let file = item.path();
            let m = file.symlink_metadata()?;
            ensure!(
                !link(&m) && (m.is_file() || m.is_dir()),
                "Unsupported link or special file"
            );
            let name = clean(
                &file
                    .strip_prefix(base)?
                    .iter()
                    .map(|c| c.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/"),
            )?;
            let mut digests = Vec::new();
            let (size, hash) = if m.is_dir() {
                (0, [0; 32])
            } else {
                let mut source = File::open(file)?;
                let mut h = blake3::Hasher::new();
                let mut buf = vec![0; CHUNK];
                let mut remaining = m.len();
                while remaining > 0 {
                    let n = remaining.min(CHUNK as u64) as usize;
                    source.read_exact(&mut buf[..n])?;
                    h.update(&buf[..n]);
                    digests.push(*blake3::hash(&buf[..n]).as_bytes());
                    remaining -= n as u64;
                }
                (m.len(), *h.finalize().as_bytes())
            };
            pairs.push((
                Entry {
                    name,
                    size,
                    hash,
                    dir: m.is_dir(),
                },
                (file.to_owned(), digests),
            ));
        }
    }
    pairs.sort_by(|a, b| a.0.name.cmp(&b.0.name));
    let (entries, details): (_, Vec<_>) = pairs.into_iter().unzip();
    let (sources, chunks) = details.into_iter().unzip();
    let manifest = Manifest(entries);
    manifest.validate()?;
    Ok(Share {
        manifest,
        sources,
        chunks,
        token: rand::random(),
    })
}
pub fn compress(name: &str) -> bool {
    !matches!(
        name.rsplit('.')
            .next()
            .unwrap()
            .to_ascii_lowercase()
            .as_str(),
        "zip"
            | "gz"
            | "7z"
            | "mp4"
            | "mov"
            | "mkv"
            | "jpg"
            | "jpeg"
            | "png"
            | "webp"
            | "pdf"
            | "dmg"
            | "exe"
            | "heic"
    )
}
// Each stream writes an ordered prefix. A bit is set only after its digest is checked.
#[derive(Default, Serialize, Deserialize)]
pub struct Verified {
    pub bits: Vec<u8>,
    pub hashes: Vec<Digest>,
}
impl Verified {
    pub fn append(&mut self, h: Digest) {
        let i = self.hashes.len();
        if i.is_multiple_of(8) {
            self.bits.push(0)
        }
        self.bits[i / 8] |= 1 << (i % 8);
        self.hashes.push(h)
    }
    // Rewrite only the current 256 MiB page, even for multi-terabyte files.
    const PAGE: usize = 256;
    pub fn checkpoint(&self, meta: &Path) -> Result<()> {
        let block = (self.hashes.len() - 1) / Self::PAGE;
        let base = block * Self::PAGE;
        let bytes = postcard::to_stdvec(&Self {
            bits: self.bits[base / 8..].to_owned(),
            hashes: self.hashes[base..].to_owned(),
        })?;
        let mut f = tempfile::NamedTempFile::new_in(meta.parent().unwrap())?;
        f.write_all(&bytes)?;
        // After a crash recover() verifies the data on disk before trusting any bit.
        f.persist(meta.with_extension(format!("map-{block}")))?;
        Ok(())
    }
    pub fn recover(path: &Path, meta: &Path, size: u64) -> Result<Self> {
        let mut ok = Self::default();
        if !path.exists() {
            return Ok(ok);
        }
        let m = path.symlink_metadata()?;
        ensure!(!link(&m) && m.is_file(), "Unsafe partial file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            ensure!(m.nlink() == 1, "Linked partial file");
        }
        let mut file = File::open(path)?;
        ensure!(
            fs::read(meta).ok().as_deref() == Some(path.as_os_str().as_encoded_bytes()),
            "Unrelated .part file exists. Move it aside and retry."
        );
        let mut buf = vec![0; CHUNK];
        for block in 0.. {
            let Ok(data) = fs::read(meta.with_extension(format!("map-{block}"))) else {
                break;
            };
            let Ok(old) = postcard::from_bytes::<Self>(&data) else {
                break;
            };
            let len = old.hashes.len();
            if len > Self::PAGE {
                break;
            }
            for (i, h) in old.hashes.into_iter().enumerate() {
                let n = size
                    .saturating_sub((ok.hashes.len() * CHUNK) as u64)
                    .min(CHUNK as u64) as usize;
                if n == 0
                    || old
                        .bits
                        .get(i / 8)
                        .is_none_or(|bits| bits & (1 << (i % 8)) == 0)
                    || file.read_exact(&mut buf[..n]).is_err()
                    || blake3::hash(&buf[..n]).as_bytes() != &h
                {
                    return Ok(ok);
                }
                ok.append(h);
            }
            if len < Self::PAGE {
                break;
            }
        }
        Ok(ok)
    }
}
