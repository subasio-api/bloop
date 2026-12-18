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
}
impl Drop for Bridge {
    fn drop(&mut self) {
        self.stop.cancel()
    }
}
struct Session {
    stop: CancellationToken,
    folder: PathBuf,
    files: Vec<PathBuf>,
    versions: Vec<(u64, std::time::SystemTime, String)>,
}
impl Bridge {
    pub async fn lan(folder: PathBuf, files: Vec<PathBuf>) -> Result<Self> {
        let ip = local_ip_address::local_ip().or_else(|_| {
            local_ip_address::list_afinet_netifas()?
                .into_iter()
                .map(|(_, ip)| ip)
                .find(|ip| matches!(ip,IpAddr::V4(v) if v.is_private()))
                .ok_or(local_ip_address::Error::LocalIpAddressNotFound)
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
        for f in files {
            ensure!(
                f.is_file() && !f.is_symlink(),
                "Stage individual files for the browser"
            );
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
        let routes = Router::new()
            .route("/", get(index))
            .route("/file/{i}", get(download))
            .route("/preview/{i}", get(preview))
            .route("/upload/{name}", put(upload))
            .with_state(Arc::new(Session {
                stop: stop.clone(),
                folder,
                files: paths,
                versions,
            }));
        let app = Router::new()
            .nest(&format!("/{token}/"), routes)
            .layer(axum::middleware::map_response(headers));
        let shutdown = stop.clone().cancelled_owned();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(shutdown)
                .await;
        });
        Ok(Self { url, stop })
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
            format!(r#"<li class="item" data-kind="{kind}"><label><input type="checkbox" class="pick" checked value="{i}"><span><strong>{name}</strong><small>{}</small></span></label><div class="item-actions">{}<a class="download" href="file/{i}" download>Download</a></div></li>"#,
                if photo { "Photo · preview to save to Photos" } else { "File" },
                if photo { format!(r#"<a class="preview" href="preview/{i}" target="_blank" rel="noopener">View photo</a>"#) } else { String::new() }
            )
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
        "jpg" | "jpeg" | "png" | "gif" | "heic" | "webp" | "tif" | "tiff"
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
    let len = f.metadata().await.map_err(|_| StatusCode::NOT_FOUND)?.len();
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
    let mut f = File::open(p).await.map_err(|_| StatusCode::NOT_FOUND)?;
    let info = f.metadata().await.map_err(|_| StatusCode::NOT_FOUND)?;
    let (len, modified, tag) = &session.versions[i];
    if info.len() != *len || info.modified().ok() != Some(*modified) {
        return Err(StatusCode::PRECONDITION_FAILED);
    }
    let len = *len;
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
    let name = p.file_name().unwrap().to_string_lossy();
    let mut response = (
        [
            ("content-type", "application/octet-stream".to_string()),
            ("content-length", (end - start).to_string()),
            ("accept-ranges", "bytes".to_owned()),
            ("etag", tag.clone()),
            (
                "content-disposition",
                format!(
                    "attachment; filename*=UTF-8''{}",
                    utf8_percent_encode(&name, NON_ALPHANUMERIC)
                ),
            ),
        ],
        Body::from_stream(
            ReaderStream::with_capacity(f.take(end - start), 256 * 1024)
                .take_until(session.stop.clone().cancelled_owned()),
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
    path.persist_noclobber(session.folder.join(name))
        .map_err(|_| StatusCode::CONFLICT)?;
    Ok(StatusCode::CREATED)
}
