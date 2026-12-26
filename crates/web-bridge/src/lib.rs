mod batch;
use anyhow::{Result, ensure};
use axum::{
    Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, put},
};
use futures_util::{StreamExt, TryStreamExt};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use std::{
    net::IpAddr,
    path::{Path as FsPath, PathBuf},
    sync::Arc,
};
use tokio::{
    fs::File,
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt, BufWriter},
    net::TcpListener,
};
use tokio_util::io::ReaderStream;
use tokio_util::sync::CancellationToken;

pub struct Bridge {
    pub url: String,
    stop: CancellationToken,
    uploads: std::sync::Mutex<Option<Uploads>>,
}
/// Files saved from the browser: where they landed and their size.
pub type Uploads = tokio::sync::mpsc::UnboundedReceiver<(PathBuf, u64)>;
impl Drop for Bridge {
    fn drop(&mut self) {
        self.stop.cancel()
    }
}
struct Session {
    /// Zipped folders, removed when the session ends.
    _zips: tempfile::TempDir,
    saved: tokio::sync::mpsc::UnboundedSender<(PathBuf, u64)>,
    batch: std::sync::Mutex<Option<Arc<batch::Batch>>>,
    stop: CancellationToken,
    folder: PathBuf,
    files: Vec<PathBuf>,
    versions: Vec<(u64, std::time::SystemTime, String)>,
}
impl Bridge {
    pub fn active(&self) -> bool {
        !self.stop.is_cancelled()
    }
    /// Watch what arrives, so the app can tell the person about it. Works once.
    pub fn take_uploads(&self) -> Option<Uploads> {
        self.uploads.lock().unwrap().take()
    }
    /// Offer real private network interfaces; do not accidentally choose a
    /// public campus address, loopback or a stale interface as the phone URL.
    pub fn local_addresses() -> Result<Vec<(String, IpAddr)>> {
        let mut candidates: Vec<_> = local_ip_address::list_afinet_netifas()?
            .into_iter()
            .filter(|(_, ip)| match ip {
                IpAddr::V4(v) => v.is_private() || v.is_link_local(),
                IpAddr::V6(v) => v.is_unique_local(),
            })
            .collect();
        let preferred = local_ip_address::local_ip().ok();
        candidates.sort_by_key(|(interface, ip)| {
            (
                Some(*ip) != preferred,
                !ip.is_ipv4(),
                interface.clone(),
                *ip,
            )
        });
        let mut seen = std::collections::HashSet::new();
        candidates.retain(|(_, ip)| seen.insert(*ip));
        Ok(candidates)
    }
    pub async fn lan(folder: PathBuf, files: Vec<PathBuf>) -> Result<Self> {
        let ip = Self::local_addresses()?
            .first()
            .map(|(_, ip)| *ip)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "No private network interface. Connect to a private Wi-Fi network or hotspot."
                )
            })?;
        Self::start(ip, folder, files).await
    }
    pub async fn start(ip: IpAddr, folder: PathBuf, files: Vec<PathBuf>) -> Result<Self> {
        ensure!(
            match ip {
                IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
                IpAddr::V6(v) => v.is_unique_local() || v.is_loopback(),
            },
            "Connect to a private Wi-Fi network or hotspot"
        );
        tokio::fs::create_dir_all(&folder).await?;
        let mut paths = vec![];
        let mut versions = vec![];
        let zips = tempfile::tempdir()?;
        for (i, f) in files.into_iter().enumerate() {
            ensure!(!f.is_symlink(), "Links are not sent. Select the original.");
            // Browsers receive files, not folders.
            let f = if f.is_dir() {
                let dir = zips.path().join(i.to_string());
                tokio::task::spawn_blocking(move || batch::zip_folder(&f, &dir)).await??
            } else {
                f
            };
            ensure!(f.is_file(), "Choose files or folders");
            let info = tokio::fs::metadata(&f).await?;
            versions.push((
                info.len(),
                info.modified()?,
                format!("\"{:032x}\"", rand::random::<u128>()),
            ));
            paths.push(f.canonicalize()?);
        }
        let listener = TcpListener::bind((ip, 0)).await?;
        let token = format!("{:032x}", rand::random::<u128>());
        let url = format!("http://{}/{token}/", listener.local_addr()?);
        let stop = CancellationToken::new();
        let (saved, uploads) = tokio::sync::mpsc::unbounded_channel();
        let routes = Router::new()
            .merge(batch::routes())
            .route("/", get(index))
            .route("/file/{i}", get(download))
            .route("/preview/{i}", get(preview))
            .route("/upload/{name}", put(upload))
            .with_state(Arc::new(Session {
                _zips: zips,
                saved,
                stop: stop.clone(),
                batch: Default::default(),
                folder,
                files: paths,
                versions,
            }));
        let app = Router::new()
            .nest(&format!("/{token}/"), routes)
            .layer(axum::middleware::map_response(headers));
        let expiry = stop.clone();
        tokio::spawn(async move {
            tokio::select! {_=expiry.cancelled()=>{},_=tokio::time::sleep(std::time::Duration::from_secs(12*3600))=>expiry.cancel()}
        });
        let shutdown = stop.clone().cancelled_owned();
        let server_stop = stop.clone();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(shutdown)
                .await;
            server_stop.cancel();
        });
        Ok(Self {
            url,
            stop,
            uploads: std::sync::Mutex::new(Some(uploads)),
        })
    }
}
async fn headers(mut r: Response) -> Response {
    for (k, v) in [
        ("cache-control", "no-store"),
        ("referrer-policy", "no-referrer"),
        ("x-content-type-options", "nosniff"),
        (
            "content-security-policy",
            "default-src 'self'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; frame-ancestors 'none'",
        ),
    ] {
        r.headers_mut().insert(k, v.parse().unwrap());
    }
    r
}
type Shared = State<Arc<Session>>;
async fn index(State(session): Shared) -> Html<String> {
    let links = session
        .files
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let name = p
                .file_name()
                .unwrap()
                .to_string_lossy()
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;");
            let photo = is_photo(p);
            let kind = if photo { "photo" } else { "file" };
            format!(r#"<li data-kind="{kind}" data-size="{}"><label><input type="checkbox" value="{i}" checked><span><strong>{name}</strong><small></small></span></label>{}</li>"#,session.versions[i].0,
                if photo { format!(r#"<a href="preview/{i}" target="_blank" rel="noopener">View</a>"#) } else { String::new() })
        })
        .collect::<String>();
    Html(include_str!("phone.html").replace("<!--links-->", &links))
}
fn is_photo(path: &FsPath) -> bool {
    matches!(
        path.extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "jpg" | "jpeg" | "png" | "gif" | "heic" | "heif" | "avif" | "webp" | "tif" | "tiff"
    )
}
fn photo_type(path: &FsPath) -> &'static str {
    match path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "heif" => "image/heif",
        "avif" => "image/avif",
        "tif" | "tiff" => "image/tiff",
        _ => "application/octet-stream",
    }
}
async fn preview(State(session): Shared, Path(i): Path<usize>) -> Result<Response, StatusCode> {
    let p = session.files.get(i).ok_or(StatusCode::NOT_FOUND)?;
    if !is_photo(p) || p.canonicalize().as_ref().ok() != Some(p) {
        return Err(StatusCode::FORBIDDEN);
    }
    let f = File::open(p).await.map_err(|_| StatusCode::NOT_FOUND)?;
    let info = f.metadata().await.map_err(|_| StatusCode::NOT_FOUND)?;
    let len = info.len();
    if len != session.versions[i].0 || info.modified().ok() != Some(session.versions[i].1) {
        return Err(StatusCode::PRECONDITION_FAILED);
    }
    Ok((
        [
            ("content-type", photo_type(p).to_string()),
            ("content-length", len.to_string()),
            ("content-disposition", "inline".to_string()),
        ],
        Body::from_stream(
            ReaderStream::with_capacity(f, 256 * 1024)
                .take_until(session.stop.clone().cancelled_owned()),
        ),
    )
        .into_response())
}
// Return a half-open range, including suffix requests from media clients.
fn byte_range(raw: &str, len: u64) -> Option<(u64, u64)> {
    let (a, b) = raw.strip_prefix("bytes=")?.split_once('-')?;
    let (start, end) = if a.is_empty() {
        (len.saturating_sub(b.parse().ok()?), len)
    } else {
        (
            a.parse().ok()?,
            if b.is_empty() {
                len
            } else {
                b.parse::<u64>().ok()?.saturating_add(1).min(len)
            },
        )
    };
    (start < end).then_some((start, end))
}
async fn download(
    State(session): Shared,
    Path(i): Path<usize>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    let p = session.files.get(i).ok_or(StatusCode::NOT_FOUND)?;
    if p.canonicalize().as_ref().ok() != Some(p) {
        return Err(StatusCode::FORBIDDEN);
    }
    let f = File::open(p).await.map_err(|_| StatusCode::NOT_FOUND)?;
    let info = f.metadata().await.map_err(|_| StatusCode::NOT_FOUND)?;
    let (len, modified, tag) = &session.versions[i];
    if info.len() != *len || info.modified().ok() != Some(*modified) {
        return Err(StatusCode::PRECONDITION_FAILED);
    }
    stream_file(
        f,
        *len,
        &p.file_name().unwrap().to_string_lossy(),
        tag,
        headers,
        session.stop.clone(),
        None,
    )
    .await
}
async fn stream_file(
    mut f: File,
    len: u64,
    name: &str,
    tag: &str,
    headers: HeaderMap,
    stop: CancellationToken,
    job: Option<Arc<batch::Batch>>,
) -> Result<Response, StatusCode> {
    let range = headers.get("range").filter(|_| {
        headers
            .get("if-range")
            .is_none_or(|v| v.as_bytes() == tag.as_bytes())
    });
    let (start, end) = if let Some(raw) = range {
        let Some(pair) = raw.to_str().ok().and_then(|s| byte_range(s, len)) else {
            return Ok((
                StatusCode::RANGE_NOT_SATISFIABLE,
                [("content-range", format!("bytes */{len}"))],
            )
                .into_response());
        };
        pair
    } else {
        (0, len)
    };
    f.seek(std::io::SeekFrom::Start(start))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if len == 0
        && let Some(j) = &job
    {
        j.record(0, 0)
    }
    let mut offset = start;
    let mut response = (
        [
            ("content-type", "application/octet-stream".to_string()),
            ("content-length", (end - start).to_string()),
            ("accept-ranges", "bytes".to_owned()),
            ("etag", tag.to_owned()),
            (
                "content-disposition",
                format!(
                    "attachment; filename*=UTF-8''{}",
                    utf8_percent_encode(name, NON_ALPHANUMERIC)
                ),
            ),
        ],
        Body::from_stream(
            ReaderStream::with_capacity(f.take(end - start), 256 * 1024)
                .inspect_ok(move |chunk| {
                    let next = offset + chunk.len() as u64;
                    if let Some(j) = &job {
                        j.record(offset, next)
                    }
                    offset = next;
                })
                .take_until(stop.cancelled_owned()),
        ),
    )
        .into_response();
    if range.is_some() {
        *response.status_mut() = StatusCode::PARTIAL_CONTENT;
        response.headers_mut().insert(
            "content-range",
            format!("bytes {start}-{}/{len}", end - 1).parse().unwrap(),
        );
    }
    Ok(response)
}
async fn upload(
    State(session): Shared,
    Path(name): Path<String>,
    body: Body,
) -> Result<StatusCode, StatusCode> {
    if name.contains('/') {
        return Err(StatusCode::BAD_REQUEST);
    }
    let name = transfer_core::clean(&name).map_err(|_| StatusCode::BAD_REQUEST)?;
    let tmp = tempfile::NamedTempFile::new_in(&session.folder)
        .map_err(|_| StatusCode::INSUFFICIENT_STORAGE)?;
    let (f, path) = tmp.into_parts();
    let mut f = BufWriter::with_capacity(1024 * 1024, File::from_std(f));
    let mut input =
        tokio_util::io::StreamReader::new(body.into_data_stream().map_err(std::io::Error::other));
    tokio::select! {
        _=session.stop.cancelled()=>return Err(StatusCode::GONE),
        result=tokio::io::copy_buf(&mut input,&mut f)=>{result.map_err(|_|StatusCode::BAD_REQUEST)?;}
    }
    f.flush()
        .await
        .map_err(|_| StatusCode::INSUFFICIENT_STORAGE)?;
    f.get_ref()
        .sync_all()
        .await
        .map_err(|_| StatusCode::INSUFFICIENT_STORAGE)?;
    if session.stop.is_cancelled() {
        return Err(StatusCode::GONE);
    }
    drop(f);
    let target = session.folder.join(name);
    // Never replace a file: a different one with this name keeps it and ours is
    // numbered. Safari can lose a successful response and send the same file again.
    let saved = tokio::task::spawn_blocking(move || {
        let size = path.metadata()?.len();
        transfer_core::mark_received(&path);
        Ok::<_, anyhow::Error>(transfer_core::publish_new(path, &target)?.map(|p| (p, size)))
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .map_err(|_| StatusCode::INSUFFICIENT_STORAGE)?;
    match saved {
        Some(file) => {
            let _ = session.saved.send(file);
            Ok(StatusCode::CREATED)
        }
        None => Ok(StatusCode::NO_CONTENT),
    }
}
