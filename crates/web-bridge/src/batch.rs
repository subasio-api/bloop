use super::*;
use axum::{Json, extract::DefaultBodyLimit};
use std::{
    collections::HashSet,
    io::{Read, Write},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use zip::{ZipWriter, write::SimpleFileOptions};

pub(super) struct Batch {
    token: String,
    selection: Vec<usize>,
    state: Mutex<Stage>,
    prefix: AtomicU64,
}
enum Stage {
    Preparing,
    Ready {
        archive: Option<tempfile::NamedTempFile>,
        size: u64,
    },
    Failed,
}

pub(super) fn routes() -> Router<Arc<Session>> {
    Router::new()
        .route("/batch", axum::routing::post(prepare))
        .route("/progress/{token}", get(progress))
        .route("/get/{token}", get(fetch))
        .layer(DefaultBodyLimit::max(128 * 1024))
}

async fn prepare(
    State(session): Shared,
    Json(ids): Json<Vec<usize>>,
) -> Result<String, StatusCode> {
    if ids.is_empty()
        || ids.len() > 10000
        || ids.iter().any(|&i| i >= session.files.len())
        || ids.iter().collect::<HashSet<_>>().len() != ids.len()
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut slot = session.batch.lock().unwrap();
    if let Some(old) = slot.as_ref() {
        let state = old.state.lock().unwrap();
        if old.selection == ids && matches!(*state, Stage::Preparing) {
            return Ok(old.token.clone());
        }
        if matches!(*state, Stage::Preparing) || Arc::strong_count(old) > 1 {
            return Err(StatusCode::CONFLICT);
        }
    }
    let token = format!("{:032x}", rand::random::<u128>());
    let job = Arc::new(Batch {
        token: token.clone(),
        selection: ids,
        state: Mutex::new(Stage::Preparing),
        prefix: AtomicU64::new(0),
    });
    *slot = Some(job.clone());
    let source = session.clone();
    tokio::task::spawn_blocking(move || {
        let result = build(&source, &job.selection);
        *job.state.lock().unwrap() = result.unwrap_or(Stage::Failed);
    });
    Ok(token)
}

fn original(s: &Session, i: usize) -> Result<std::fs::File> {
    let path = &s.files[i];
    ensure!(path.canonicalize()? == *path, "Source link changed");
    let file = std::fs::File::open(path)?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.len() == s.versions[i].0 && meta.modified()? == s.versions[i].1,
        "Source changed"
    );
    Ok(file)
}

fn build(s: &Session, ids: &[usize]) -> Result<Stage> {
    if ids.len() == 1 {
        let size = original(s, ids[0])?.metadata()?.len();
        return Ok(Stage::Ready {
            archive: None,
            size,
        });
    }
    let mut tmp = tempfile::NamedTempFile::new()?;
    let mut writer = ZipWriter::new(tmp.as_file_mut());
    let mut names = HashSet::new();
    let mut buf = vec![0; 256 * 1024];
    for &i in ids {
        let mut file = original(s, i)?;
        let path = &s.files[i];
        let mut name = transfer_core::clean(&path.file_name().unwrap().to_string_lossy())?;
        if !names.insert(name.to_lowercase()) {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let ext = path
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default();
            let mut n = i + 1;
            loop {
                name = transfer_core::clean(&format!("{n}-{stem}{ext}"))?;
                if names.insert(name.to_lowercase()) {
                    break;
                }
                n += 1;
            }
        }
        let size = s.versions[i].0;
        writer.start_file(
            name,
            SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored)
                .large_file(size >= u32::MAX as u64),
        )?;
        let mut remaining = size;
        while remaining > 0 {
            ensure!(!s.stop.is_cancelled(), "Session stopped");
            let count = remaining.min(buf.len() as u64) as usize;
            file.read_exact(&mut buf[..count])?;
            writer.write_all(&buf[..count])?;
            remaining -= count as u64;
        }
        ensure!(
            file.metadata()?.modified()? == s.versions[i].1,
            "Source changed"
        );
    }
    writer.finish()?;
    let size = tmp.as_file().metadata()?.len();
    Ok(Stage::Ready {
        archive: Some(tmp),
        size,
    })
}

/// Pack a folder as `<name>.zip` inside `dir`. Links are left out.
pub(super) fn zip_folder(folder: &FsPath, dir: &FsPath) -> Result<PathBuf> {
    let folder = folder.canonicalize()?;
    let name = folder
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("Select a folder below the volume root"))?
        .to_string_lossy()
        .into_owned();
    std::fs::create_dir_all(dir)?;
    let target = dir.join(format!("{name}.zip"));
    let mut writer = ZipWriter::new(std::io::BufWriter::new(std::fs::File::create(&target)?));
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for item in walkdir::WalkDir::new(&folder).follow_links(false) {
        let item = item?;
        let inside = item
            .path()
            .strip_prefix(&folder)?
            .iter()
            .map(|c| c.to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        let inside = format!("{name}/{inside}");
        if item.file_type().is_dir() {
            writer.add_directory(inside, options)?;
        } else if item.file_type().is_file() {
            let mut file = std::fs::File::open(item.path())?;
            let large = file.metadata()?.len() >= u32::MAX as u64;
            writer.start_file(inside, options.large_file(large))?;
            std::io::copy(&mut file, &mut writer)?;
        }
    }
    writer.finish()?.into_inner()?;
    Ok(target)
}

fn current(s: &Session, token: &str) -> Result<Arc<Batch>, StatusCode> {
    s.batch
        .lock()
        .unwrap()
        .as_ref()
        .filter(|b| b.token == token)
        .cloned()
        .ok_or(StatusCode::GONE)
}
async fn progress(
    State(session): Shared,
    Path(token): Path<String>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let job = current(&session, &token)?;
    let prefix = job.prefix.load(Ordering::Relaxed);
    let (state, total) = match *job.state.lock().unwrap() {
        Stage::Preparing => ("preparing", 0),
        Stage::Failed => ("failed", 0),
        Stage::Ready { size, .. } => (
            if prefix >= size && prefix > 0 {
                "sent"
            } else if prefix > 0 {
                "sending"
            } else {
                "ready"
            },
            size,
        ),
    };
    Ok(Json(
        serde_json::json!({"state":state,"bytes":prefix.min(total),"total":total}),
    ))
}
async fn fetch(
    State(session): Shared,
    Path(token): Path<String>,
    headers: HeaderMap,
    method: axum::http::Method,
) -> Result<Response, StatusCode> {
    let job = current(&session, &token)?;
    let (file, size, name) = {
        let state = job.state.lock().unwrap();
        let Stage::Ready { archive, size } = &*state else {
            return Err(StatusCode::CONFLICT);
        };
        if let Some(tmp) = archive {
            (
                tmp.reopen().map_err(|_| StatusCode::GONE)?,
                *size,
                "Bloop.zip".to_owned(),
            )
        } else {
            let i = job.selection[0];
            (
                original(&session, i).map_err(|_| StatusCode::PRECONDITION_FAILED)?,
                *size,
                session.files[i]
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned(),
            )
        }
    };
    let mut response = stream_file(
        File::from_std(file),
        size,
        &name,
        &format!("\"{token}\""),
        headers,
        session.stop.clone(),
        (method == axum::http::Method::GET).then_some(job),
    )
    .await?;
    if response.status().is_success() && name == "Bloop.zip" {
        response.headers_mut().insert(
            "content-disposition",
            "attachment; filename=\"Bloop.zip\"".parse().unwrap(),
        );
        response
            .headers_mut()
            .insert("content-type", "application/zip".parse().unwrap());
    }
    Ok(response)
}

impl Batch {
    pub(super) fn record(&self, start: u64, end: u64) {
        let _ = self
            .prefix
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |p| {
                (p >= start).then_some(p.max(end.max(1)))
            });
    }
}
