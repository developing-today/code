//! Raw HTTP/1.1 transport for the foreign libsql adapter: HTTPS via
//! rustls when the URL asks for it, one request per connection.
//!
//! Split out of `foreign_libsql` by #16255 slice 13 (production-line
//! guard); the parent re-exports the public surface, so every existing
//! `foreign_libsql::Transport*` / `foreign_libsql::HttpTransport` path
//! is unchanged.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::MAX_RESPONSE_BYTES;

// ---------------------------------------------------------------------------
// Transport: raw HTTP/1.1, HTTPS via rustls when the URL asks for it
// ---------------------------------------------------------------------------

/// One HTTP response from the transport.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportResponse {
    /// HTTP status code.
    pub status: u16,
    /// Response body as text (the pipeline protocol is JSON).
    pub body: String,
}

/// Transport-level failure classes. Messages carry no URL and no token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    /// TCP connect failed.
    Connect(String),
    /// TLS setup failed.
    Tls(String),
    /// Read/write failed mid-request.
    Io(String),
    /// The overall deadline elapsed.
    Timeout,
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Connect(msg) => write!(f, "connect failed: {msg}"),
            Self::Tls(msg) => write!(f, "tls failed: {msg}"),
            Self::Io(msg) => write!(f, "io failed: {msg}"),
            Self::Timeout => write!(f, "deadline elapsed"),
        }
    }
}

impl std::error::Error for TransportError {}

/// The HTTP transport seam. The production implementation is
/// [`HttpTransport`]; tests substitute scripted transports so the
/// protocol, retry, and privacy behaviour have deterministic oracles.
pub trait Transport: Send + Sync {
    /// POST `body` to `{base_url}/v2/pipeline` with a bearer token.
    fn post_pipeline<'a>(
        &'a self,
        base_url: &'a str,
        token: &'a str,
        body: &'a str,
        connect_timeout: Duration,
        deadline: Duration,
    ) -> Pin<Box<dyn Future<Output = Result<TransportResponse, TransportError>> + Send + 'a>>;
}

struct ParsedUrl {
    https: bool,
    host: String,
    port: u16,
    path_prefix: String,
}

fn parse_base_url(base_url: &str) -> Result<ParsedUrl, TransportError> {
    let (https, rest) = if let Some(rest) = base_url.strip_prefix("https://") {
        (true, rest)
    } else if let Some(rest) = base_url.strip_prefix("http://") {
        (false, rest)
    } else {
        return Err(TransportError::Connect(
            "base URL must be http:// or https://".to_owned(),
        ));
    };
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    let (host, port) = match authority.rfind(':') {
        Some(idx) if authority[idx + 1..].chars().all(|c| c.is_ascii_digit()) => (
            authority[..idx].to_owned(),
            authority[idx + 1..]
                .parse::<u16>()
                .map_err(|_| TransportError::Connect("bad port".to_owned()))?,
        ),
        _ => (authority.to_owned(), if https { 443 } else { 80 }),
    };
    if host.is_empty() {
        return Err(TransportError::Connect("empty host".to_owned()));
    }
    Ok(ParsedUrl {
        https,
        host,
        port,
        path_prefix: path.trim_end_matches('/').to_owned(),
    })
}

/// Production transport: HTTP/1.1 over TCP, TLS via rustls + WebPKI roots
/// for https URLs. One request per connection (`Connection: close`), the
/// shape the v2 pipeline endpoint expects.
#[derive(Debug, Default, Clone, Copy)]
pub struct HttpTransport;

impl HttpTransport {
    async fn round_trip(
        base_url: &str,
        token: &str,
        body: &str,
        connect_timeout: Duration,
    ) -> Result<TransportResponse, TransportError> {
        let url = parse_base_url(base_url)?;
        let connect = tokio::net::TcpStream::connect((url.host.as_str(), url.port));
        let tcp = tokio::time::timeout(connect_timeout, connect)
            .await
            .map_err(|_| TransportError::Timeout)?
            .map_err(|e| TransportError::Connect(e.to_string()))?;

        let path = format!("{}/v2/pipeline", url.path_prefix);
        let request = format!(
            "POST {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {token}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            url.host,
            body.len(),
        );

        let raw = if url.https {
            let stream = Self::wrap_tls(&url, tcp).await?;
            Self::exchange(stream, request.as_bytes()).await?
        } else {
            Self::exchange(tcp, request.as_bytes()).await?
        };
        parse_http_response(&raw)
    }

    async fn wrap_tls(
        url: &ParsedUrl,
        tcp: tokio::net::TcpStream,
    ) -> Result<tokio_rustls::client::TlsStream<tokio::net::TcpStream>, TransportError> {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let config = rustls::ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
        let server_name = rustls::pki_types::ServerName::try_from(url.host.clone())
            .map_err(|_| TransportError::Tls("invalid server name".to_owned()))?;
        connector
            .connect(server_name, tcp)
            .await
            .map_err(|e| TransportError::Tls(e.to_string()))
    }

    async fn exchange<S>(mut stream: S, request: &[u8]) -> Result<Vec<u8>, TransportError>
    where
        S: AsyncReadExt + AsyncWriteExt + Unpin,
    {
        stream
            .write_all(request)
            .await
            .map_err(|e| TransportError::Io(e.to_string()))?;
        let mut raw = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let read = stream
                .read(&mut chunk)
                .await
                .map_err(|e| TransportError::Io(e.to_string()))?;
            if read == 0 {
                break;
            }
            raw.extend_from_slice(&chunk[..read]);
            if raw.len() > MAX_RESPONSE_BYTES {
                return Err(TransportError::Io("response too large".to_owned()));
            }
        }
        Ok(raw)
    }
}

impl Transport for HttpTransport {
    fn post_pipeline<'a>(
        &'a self,
        base_url: &'a str,
        token: &'a str,
        body: &'a str,
        connect_timeout: Duration,
        deadline: Duration,
    ) -> Pin<Box<dyn Future<Output = Result<TransportResponse, TransportError>> + Send + 'a>> {
        Box::pin(async move {
            tokio::time::timeout(
                deadline,
                Self::round_trip(base_url, token, body, connect_timeout),
            )
            .await
            .map_err(|_| TransportError::Timeout)?
        })
    }
}

// #8504: chunk framing is parsed on byte slices and the chunk size is a
// byte count — never a string boundary. The old code lossy-decoded the whole
// response first, so a multi-byte UTF-8 sequence split across chunks became
// replacement characters and slicing at the byte count panicked. Only the
// fully assembled body is decoded (lossy, the prior body contract).
pub(crate) fn parse_http_response(raw: &[u8]) -> Result<TransportResponse, TransportError> {
    let head_end = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| TransportError::Io("response has no header block".to_owned()))?;
    let head = String::from_utf8_lossy(&raw[..head_end]);
    let body_bytes = &raw[head_end + 4..];
    let status_line = head.lines().next().unwrap_or_default();
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| TransportError::Io("response has no status code".to_owned()))?;
    let mut transfer_encoding_seen = false;
    let mut chunked = false;
    for line in head.lines().skip(1) {
        // RFC 9112 section 5.2: obs-fold is deprecated and a folded
        // continuation would otherwise be skipped here, letting the
        // unfolded field value smuggle codings past the check below
        // (e.g. "Transfer-Encoding: chunked" folded with ", gzip").
        // Reject any folded header line outright.
        if line.starts_with([' ', '\t']) {
            return Err(TransportError::Io("folded header field".to_owned()));
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if !name.eq_ignore_ascii_case("transfer-encoding") {
            continue;
        }
        transfer_encoding_seen = true;
        for coding in value.split(',') {
            // Only HTTP optional whitespace (SP / HTAB) may surround a
            // transfer coding; str::trim would also strip e.g. VT/FF and
            // accept a malformed field.
            let coding = coding.trim_matches(|c| matches!(c, ' ' | '\t'));
            if !coding.eq_ignore_ascii_case("chunked") || chunked {
                return Err(TransportError::Io(
                    "unsupported transfer encoding".to_owned(),
                ));
            }
            chunked = true;
        }
    }
    if transfer_encoding_seen && !chunked {
        return Err(TransportError::Io(
            "unsupported transfer encoding".to_owned(),
        ));
    }
    let body_bytes = if chunked {
        dechunk(body_bytes)?
    } else {
        body_bytes.to_vec()
    };
    let body = String::from_utf8_lossy(&body_bytes).into_owned();
    Ok(TransportResponse { status, body })
}

fn is_http_token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#'..=b'\'' | b'*' | b'+' | b'-' | b'.' | b'^' | b'_' | b'`' | b'|' | b'~'
        )
}

fn skip_optional_whitespace(mut bytes: &[u8]) -> &[u8] {
    while matches!(bytes.first(), Some(b' ' | b'\t')) {
        bytes = &bytes[1..];
    }
    bytes
}

fn quoted_extension_value_len(bytes: &[u8]) -> Option<usize> {
    if !bytes.starts_with(b"\"") {
        return None;
    }
    let mut index = 1;
    while let Some(&byte) = bytes.get(index) {
        match byte {
            b'"' => return Some(index + 1),
            b'\\' => {
                let escaped = *bytes.get(index + 1)?;
                if !(matches!(escaped, b'\t' | b' ')
                    || (0x21..=0x7e).contains(&escaped)
                    || escaped >= 0x80)
                {
                    return None;
                }
                index += 2;
            }
            b'\t' | b' ' | b'!' | b'#'..=b'[' | b']'..=b'~' => index += 1,
            0x80..=0xff => index += 1,
            _ => return None,
        }
    }
    None
}

fn valid_chunk_extensions(mut bytes: &[u8]) -> bool {
    while !bytes.is_empty() {
        bytes = skip_optional_whitespace(bytes);
        let Some(after_semicolon) = bytes.strip_prefix(b";") else {
            return false;
        };
        bytes = skip_optional_whitespace(after_semicolon);
        let name_len = bytes
            .iter()
            .take_while(|byte| is_http_token_byte(**byte))
            .count();
        if name_len == 0 {
            return false;
        }
        let after_name = &bytes[name_len..];
        if let Some(after_equals) = skip_optional_whitespace(after_name).strip_prefix(b"=") {
            bytes = skip_optional_whitespace(after_equals);
            let value_len = if bytes.starts_with(b"\"") {
                let Some(value_len) = quoted_extension_value_len(bytes) else {
                    return false;
                };
                value_len
            } else {
                bytes
                    .iter()
                    .take_while(|byte| is_http_token_byte(**byte))
                    .count()
            };
            if value_len == 0 {
                return false;
            }
            bytes = &bytes[value_len..];
        } else {
            bytes = after_name;
        }
    }
    true
}

fn valid_trailer_field(line: &[u8]) -> bool {
    let Some(colon) = line.iter().position(|byte| *byte == b':') else {
        return false;
    };
    !line[..colon].is_empty()
        && line[..colon].iter().copied().all(is_http_token_byte)
        && line[colon + 1..].iter().all(|byte| {
            matches!(byte, b'\t' | b' ') || (0x21..=0x7e).contains(byte) || *byte >= 0x80
        })
}

pub(crate) fn dechunk(body: &[u8]) -> Result<Vec<u8>, TransportError> {
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let line_end = rest
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or_else(|| TransportError::Io("bad chunk framing".to_owned()))?;
        let size_line = &rest[..line_end];
        let size_end = size_line
            .iter()
            .position(|byte| !byte.is_ascii_hexdigit())
            .unwrap_or(size_line.len());
        let size_bytes = &size_line[..size_end];
        let size_text = std::str::from_utf8(size_bytes)
            .map_err(|_| TransportError::Io("bad chunk size".to_owned()))?;
        if size_text.is_empty() {
            return Err(TransportError::Io("bad chunk size".to_owned()));
        }
        if !valid_chunk_extensions(&size_line[size_end..]) {
            return Err(TransportError::Io("bad chunk extension".to_owned()));
        }
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| TransportError::Io("bad chunk size".to_owned()))?;
        rest = &rest[line_end + 2..];
        if size == 0 {
            loop {
                let trailer_end = rest
                    .windows(2)
                    .position(|window| window == b"\r\n")
                    .ok_or_else(|| TransportError::Io("bad chunk framing".to_owned()))?;
                if trailer_end == 0 {
                    rest = &rest[2..];
                    break;
                }
                if !valid_trailer_field(&rest[..trailer_end]) {
                    return Err(TransportError::Io("bad chunk trailer".to_owned()));
                }
                rest = &rest[trailer_end + 2..];
            }
            if !rest.is_empty() {
                return Err(TransportError::Io(
                    "extra data after chunked body".to_owned(),
                ));
            }
            return Ok(out);
        }
        if rest.len() < size {
            return Err(TransportError::Io("short chunk".to_owned()));
        }
        out.extend_from_slice(&rest[..size]);
        rest = rest[size..]
            .strip_prefix(b"\r\n")
            .ok_or_else(|| TransportError::Io("bad chunk framing".to_owned()))?;
    }
}
