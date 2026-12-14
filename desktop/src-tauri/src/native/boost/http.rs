//! Just enough HTTP/1.1 for LAN Boost: requests with a `Content-Length` body (no chunked
//! uploads: Safari can't stream a request body), keep-alive, and plain responses. Heads are
//! parsed with `httparse` and capped in size; bodies are capped by the caller.

use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Longest request head.
const MAX_HEAD: usize = 16 * 1024;
/// Most headers in one request.
const MAX_HEADERS: usize = 32;
/// How long a connection may sit idle between requests, or stall inside one.
pub const IDLE: Duration = Duration::from_secs(60);
/// The header that carries the API token.
pub const TOKEN_HEADER: &str = "x-bloop-boost";

/// One request's head.
#[derive(Debug, PartialEq, Eq)]
pub struct Head {
    pub method: String,
    pub path: String,
    pub token: Option<String>,
    pub length: usize,
    /// The client asked to close the connection after this request.
    pub close: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum HttpError {
    /// The connection closed, failed or stalled.
    Gone,
    /// Not HTTP this server takes (answered with 400, then closed).
    Bad,
    /// A body longer than the route allows (answered with 413, then closed).
    TooLarge,
}

/// A connection's bytes read past the last request.
#[derive(Default)]
pub struct Buffer(Vec<u8>);

/// Reads the next request's head; `Ok(None)` if the client closed between requests.
pub async fn read_head<S: AsyncRead + Unpin>(stream: &mut S, buf: &mut Buffer) -> Result<Option<Head>, HttpError> {
    loop {
        if let Some((head, used)) = parse(&buf.0)? {
            buf.0.drain(..used);
            return Ok(Some(head));
        }
        if buf.0.len() >= MAX_HEAD {
            return Err(HttpError::Bad);
        }
        let mut more = [0u8; 4096];
        let n = tokio::time::timeout(IDLE, stream.read(&mut more)).await.map_err(|_| HttpError::Gone)?.map_err(|_| HttpError::Gone)?;
        if n == 0 {
            return if buf.0.is_empty() { Ok(None) } else { Err(HttpError::Gone) };
        }
        buf.0.extend_from_slice(&more[..n]);
    }
}

/// Reads a body of `head.length` bytes, at most `max`.
pub async fn read_body<S: AsyncRead + Unpin>(stream: &mut S, buf: &mut Buffer, length: usize, max: usize) -> Result<Vec<u8>, HttpError> {
    if length > max {
        return Err(HttpError::TooLarge);
    }
    let have = buf.0.len().min(length);
    let mut body: Vec<u8> = buf.0.drain(..have).collect();
    body.resize(length, 0);
    if have < length {
        tokio::time::timeout(IDLE, stream.read_exact(&mut body[have..])).await.map_err(|_| HttpError::Gone)?.map_err(|_| HttpError::Gone)?;
    }
    Ok(body)
}

fn parse(bytes: &[u8]) -> Result<Option<(Head, usize)>, HttpError> {
    let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
    let mut request = httparse::Request::new(&mut headers);
    let used = match request.parse(bytes) {
        Ok(httparse::Status::Complete(used)) => used,
        Ok(httparse::Status::Partial) => return Ok(None),
        Err(_) => return Err(HttpError::Bad),
    };
    let (Some(method), Some(path)) = (request.method, request.path) else { return Err(HttpError::Bad) };
    let mut head = Head { method: method.to_owned(), path: path.to_owned(), token: None, length: 0, close: request.version == Some(0) };
    for header in request.headers.iter() {
        let value = std::str::from_utf8(header.value).map_err(|_| HttpError::Bad)?.trim();
        if header.name.eq_ignore_ascii_case("content-length") {
            head.length = value.parse().map_err(|_| HttpError::Bad)?;
        } else if header.name.eq_ignore_ascii_case("transfer-encoding") {
            return Err(HttpError::Bad);
        } else if header.name.eq_ignore_ascii_case(TOKEN_HEADER) {
            head.token = Some(value.to_owned());
        } else if header.name.eq_ignore_ascii_case("connection") {
            head.close = value.eq_ignore_ascii_case("close");
        }
    }
    Ok(Some((head, used)))
}

/// A response with a whole body.
pub struct Response {
    pub status: u16,
    pub kind: &'static str,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
}

impl Response {
    pub fn new(status: u16, kind: &'static str, body: Vec<u8>) -> Self {
        Self { status, kind, headers: Vec::new(), body }
    }

    /// An empty answer with only a status.
    pub fn status(status: u16) -> Self {
        Self::new(status, "text/plain; charset=utf-8", Vec::new())
    }

    pub fn json(body: String) -> Self {
        Self::new(200, "application/json", body.into_bytes())
    }

    pub fn header(mut self, name: &'static str, value: String) -> Self {
        self.headers.push((name, value));
        self
    }
}

/// Writes the status line and headers of a response whose body is `length` bytes.
pub async fn write_head<S: AsyncWrite + Unpin>(
    stream: &mut S,
    status: u16,
    kind: &str,
    headers: &[(&'static str, String)],
    length: u64,
    close: bool,
) -> std::io::Result<()> {
    let mut head = format!("HTTP/1.1 {status} {}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\n", reason(status));
    // Nothing here is for caching, other sites or guessing types.
    head.push_str("Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n");
    head.push_str("Cross-Origin-Resource-Policy: same-origin\r\nX-Frame-Options: DENY\r\n");
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if close {
        head.push_str("Connection: close\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await
}

pub async fn write<S: AsyncWrite + Unpin>(stream: &mut S, response: &Response, close: bool) -> std::io::Result<()> {
    write_head(stream, response.status, response.kind, &response.headers, response.body.len() as u64, close).await?;
    stream.write_all(&response.body).await?;
    stream.flush().await
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        410 => "Gone",
        413 => "Payload Too Large",
        503 => "Service Unavailable",
        _ => "Error",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reads_pipelined_requests_and_their_bodies() {
        let raw = b"PUT /api/up/x HTTP/1.1\r\nHost: a\r\nX-Bloop-Boost: t0k\r\nContent-Length: 3\r\n\r\nabcGET / HTTP/1.1\r\nConnection: close\r\n\r\n";
        let (mut stream, mut buf) = (&raw[..], Buffer::default());
        let head = read_head(&mut stream, &mut buf).await.unwrap().unwrap();
        assert_eq!((head.method.as_str(), head.path.as_str(), head.token.as_deref(), head.length), ("PUT", "/api/up/x", Some("t0k"), 3));
        assert_eq!(read_body(&mut stream, &mut buf, head.length, 10).await.unwrap(), b"abc");
        let next = read_head(&mut stream, &mut buf).await.unwrap().unwrap();
        assert_eq!((next.method.as_str(), next.close), ("GET", true));
        assert_eq!(read_head(&mut stream, &mut buf).await, Ok(None));
    }

    #[tokio::test]
    async fn refuses_chunked_bodies_long_bodies_and_junk() {
        let chunked = b"PUT / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n";
        assert_eq!(read_head(&mut &chunked[..], &mut Buffer::default()).await, Err(HttpError::Bad));
        assert_eq!(read_head(&mut &b"\x16\x03\x01junk\r\n\r\n"[..], &mut Buffer::default()).await, Err(HttpError::Bad));
        let long = b"PUT / HTTP/1.1\r\nContent-Length: 11\r\n\r\n";
        let (mut stream, mut buf) = (&long[..], Buffer::default());
        let head = read_head(&mut stream, &mut buf).await.unwrap().unwrap();
        assert_eq!(read_body(&mut stream, &mut buf, head.length, 10).await, Err(HttpError::TooLarge));
    }
}
