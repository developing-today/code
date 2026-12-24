//! Streaming blob upload (`POST /api/blobs/upload`) and HTTP byte-range
//! download (`GET`/`HEAD /blob/{hash}`) handlers.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::path::{Path as FsPath, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    body::{Body, Bytes},
    extract::{ConnectInfo, FromRequest, Multipart, Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode, header, response::Builder},
    response::{IntoResponse, Response},
};
use futures_lite::{Stream, StreamExt as _};
use iroh_blobs::api::blobs::ImportMode;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncWriteExt as _, BufWriter};

use super::{
    AppState, BlobQuery,
    file_handlers::{name_rejection_response, register_uploaded_blob},
    get_file_name, mime_to_extension, normalize_upload_filename, safe_blob_content_type,
};
use crate::BlobUploadReject;
use id_sync::fileops::FileOps;

const UPLOAD_IN_MEMORY_CAP_BYTES: usize = 64 * 1024;
const MAX_MULTIPART_RANGES: usize = 64;
const MAX_MULTIPART_BOUNDARY_LEN: usize = 200;
const MAX_MULTIPART_PREAMBLE_BYTES: usize = 64 * 1024;
const MAX_MULTIPART_HEADER_BYTES: usize = 64 * 1024;
const MAX_MULTIPART_EPILOGUE_BYTES: usize = 64 * 1024;
const MAX_BOUNDARY_TRAILING_SPACES: usize = 256;

#[derive(Debug, Deserialize, Default)]
pub(super) struct BlobUploadQuery {
    filename: Option<String>,
}

/// Superset of `UploadResponse` (`hash`, `name`, `url`) adding `contentId`,
/// `size`, and `baoRoot` per the streaming blob upload contract.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct BlobUploadResponse {
    hash: String,
    content_id: String,
    size: u64,
    bao_root: String,
    name: String,
    url: String,
}

/// Resolved inclusive byte range `[start, end_inclusive]` within a blob.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRangeSpec {
    /// Zero-based inclusive start offset.
    pub start: u64,
    /// Zero-based inclusive end offset (`>= start` and `< total_size`).
    pub end_inclusive: u64,
}

/// Result of parsing an HTTP `Range` request header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedByteRange {
    /// Range unit is not `bytes` and must be ignored per RFC 9110 §14.1.2.
    IgnoreUnit,
    /// Syntactically valid `bytes` ranges (may be empty if all unsatisfiable).
    Ranges(Vec<ByteRangeSpec>),
    /// Malformed or oversized `bytes` range header (`416`).
    Malformed,
}

fn parse_ascii_u128(raw: &str) -> Option<u128> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse::<u128>().ok()
}

/// Parse an RFC 9110 `Range` header value against `total_size`.
#[must_use]
pub fn parse_byte_ranges(header_value: &str, total_size: u64) -> ParsedByteRange {
    let trimmed = header_value.trim();
    let Some((unit, spec_list)) = trimmed.split_once('=') else {
        return ParsedByteRange::Malformed;
    };
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return ParsedByteRange::IgnoreUnit;
    }
    let spec_list = spec_list.trim();
    if spec_list.is_empty() {
        return ParsedByteRange::Malformed;
    }

    let mut specs = Vec::new();
    let mut spec_count = 0usize;
    let total_u128 = u128::from(total_size);

    for raw_spec in spec_list.split(',') {
        let spec = raw_spec.trim();
        spec_count += 1;
        if spec.is_empty() || spec_count > MAX_MULTIPART_RANGES {
            return ParsedByteRange::Malformed;
        }
        let Some((start_str, end_str)) = spec.split_once('-') else {
            return ParsedByteRange::Malformed;
        };
        let (start_str, end_str) = (start_str.trim(), end_str.trim());

        if start_str.is_empty() {
            let Some(suffix) = parse_ascii_u128(end_str) else {
                return ParsedByteRange::Malformed;
            };
            if suffix > 0
                && total_size > 0
                && let Ok(start) = u64::try_from(total_u128.saturating_sub(suffix))
            {
                specs.push(ByteRangeSpec {
                    start,
                    end_inclusive: total_size - 1,
                });
            }
        } else if end_str.is_empty() {
            let Some(start) = parse_ascii_u128(start_str) else {
                return ParsedByteRange::Malformed;
            };
            if total_size > 0
                && start < total_u128
                && let Ok(start_u64) = u64::try_from(start)
            {
                specs.push(ByteRangeSpec {
                    start: start_u64,
                    end_inclusive: total_size - 1,
                });
            }
        } else {
            let (Some(start), Some(end)) = (parse_ascii_u128(start_str), parse_ascii_u128(end_str))
            else {
                return ParsedByteRange::Malformed;
            };
            if start > end {
                return ParsedByteRange::Malformed;
            }
            if total_size > 0 && start < total_u128 {
                let clamped_end = end.min(total_u128 - 1);
                if let (Ok(start_u64), Ok(end_u64)) =
                    (u64::try_from(start), u64::try_from(clamped_end))
                {
                    specs.push(ByteRangeSpec {
                        start: start_u64,
                        end_inclusive: end_u64,
                    });
                }
            }
        }
    }

    ParsedByteRange::Ranges(specs)
}

fn if_range_allows(headers: &HeaderMap, strong_etag: &str) -> bool {
    headers
        .get(header::IF_RANGE)
        .is_none_or(|val| val.to_str().is_ok_and(|raw| raw.trim() == strong_etag))
}

fn if_none_match_matches(headers: &HeaderMap, strong_etag: &str) -> bool {
    headers.get_all(header::IF_NONE_MATCH).iter().any(|val| {
        val.to_str().is_ok_and(|raw| {
            raw.split(',').any(|candidate| {
                let trimmed = candidate.trim();
                let normalized = trimmed.strip_prefix("W/").unwrap_or(trimmed);
                trimmed == "*" || normalized == strong_etag
            })
        })
    })
}

/// Split semicolon-delimited HTTP header parameters while respecting quoted values and `\` escapes.
fn split_header_params(raw: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let bytes = raw.as_bytes();
    let mut start = 0usize;
    let mut in_quotes = false;
    let mut escaped = false;
    for (idx, &b) in bytes.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_quotes && b == b'\\' {
            escaped = true;
        } else if b == b'"' {
            in_quotes = !in_quotes;
        } else if b == b';' && !in_quotes {
            parts.push(&raw[start..idx]);
            start = idx + 1;
        }
    }
    parts.push(&raw[start..]);
    parts
}

fn unquote_header_value(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(inner) = trimmed.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            } else {
                out.push(ch);
            }
        }
        out
    } else {
        trimmed.to_owned()
    }
}

fn decode_rfc5987_value(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let (charset, rest) = trimmed.split_once('\'')?;
    let (_lang, encoded) = rest.split_once('\'')?;
    if !charset.eq_ignore_ascii_case("utf-8") && !charset.eq_ignore_ascii_case("utf8") {
        return None;
    }
    let decoded = urlencoding::decode(encoded).ok()?.into_owned();
    let trimmed_decoded = decoded.trim();
    (!trimmed_decoded.is_empty()).then(|| trimmed_decoded.to_owned())
}

fn extract_content_disposition_filename(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::CONTENT_DISPOSITION)?.to_str().ok()?;
    let mut filename = None;
    let mut filename_star = None;
    for part in split_header_params(raw).into_iter().skip(1) {
        let Some((key, val)) = part.trim().split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.eq_ignore_ascii_case("filename*") {
            if let Some(decoded) = decode_rfc5987_value(val) {
                filename_star = Some(decoded);
            }
        } else if key.eq_ignore_ascii_case("filename") {
            let unquoted = unquote_header_value(val);
            let candidate = unquoted.trim();
            if !candidate.is_empty() {
                filename = Some(candidate.to_owned());
            }
        }
    }
    filename_star.or(filename)
}

const fn is_mime_token(c: u8) -> bool {
    matches!(
        c,
        b'a'..=b'z'
            | b'A'..=b'Z'
            | b'0'..=b'9'
            | b'!' | b'#' | b'$' | b'%' | b'&' | b'\'' | b'*' | b'+'
            | b'-' | b'.' | b'^' | b'_' | b'`' | b'|' | b'~'
    )
}

const fn is_mime_restricted_quoted_char(c: u8) -> bool {
    c > 31 && c != 127
}

/// Replicates `mime-0.3.17`'s `parse` + `multer::parse_boundary` verbatim so
/// quoted spaces and raw backslashes match `axum::extract::Multipart` exactly.
fn extract_multipart_boundary(content_type: &str) -> Option<String> {
    if content_type == "*/*" {
        return None;
    }
    let mut iter = content_type.bytes().enumerate();

    // Top-level type
    let slash = loop {
        match iter.next() {
            Some((_, c)) if is_mime_token(c) => {}
            Some((i, b'/')) if i > 0 => break i,
            _ => return None,
        }
    };
    if !content_type[..slash].eq_ignore_ascii_case("multipart") {
        return None;
    }

    // Subtype (must have parameters after ';')
    let mut start = slash + 1;
    let semi = loop {
        match iter.next() {
            Some((i, b';')) if i > start => break i,
            Some((_, c)) if is_mime_token(c) => {}
            _ => return None,
        }
    };
    if !content_type[start..semi].eq_ignore_ascii_case("form-data") {
        return None;
    }

    // Parameters (matches `mime-0.3.17/src/parse.rs:185-305`, returning the first `boundary`).
    start = semi + 1;
    let mut boundary: Option<&str> = None;
    'params: while start < content_type.len() {
        let name = loop {
            match iter.next() {
                Some((i, b' ')) if i == start => {
                    start = i + 1;
                    continue 'params;
                }
                Some((_, c)) if is_mime_token(c) => {}
                Some((i, b'=')) if i > start => {
                    let range = (start, i);
                    start = i + 1;
                    break range;
                }
                _ => return None,
            }
        };

        let mut is_quoted = false;
        let value = loop {
            if is_quoted {
                match iter.next() {
                    Some((i, b'"')) if i > start => break (start, i),
                    Some((_, c)) if is_mime_restricted_quoted_char(c) => {}
                    _ => return None,
                }
            } else {
                match iter.next() {
                    Some((i, b'"')) if i == start => {
                        is_quoted = true;
                        start = i + 1;
                    }
                    Some((_, c)) if is_mime_token(c) => {}
                    Some((i, b';')) if i > start => {
                        let range = (start, i);
                        start = i + 1;
                        break range;
                    }
                    None => {
                        let range = (start, content_type.len());
                        start = content_type.len();
                        break range;
                    }
                    _ => return None,
                }
            }
        };

        if is_quoted {
            loop {
                match iter.next() {
                    Some((i, b';')) => {
                        start = i + 1;
                        break;
                    }
                    Some((_, b' ')) => {}
                    None => {
                        start = content_type.len();
                        break;
                    }
                    _ => return None,
                }
            }
        }

        if boundary.is_none() && content_type[name.0..name.1].eq_ignore_ascii_case("boundary") {
            boundary = Some(&content_type[value.0..value.1]);
        }
    }

    let val = boundary?;
    if val.is_empty()
        || val.len() > MAX_MULTIPART_BOUNDARY_LEN
        || val.bytes().any(|b| matches!(b, b'\r' | b'\n' | b'\0'))
    {
        return None;
    }
    Some(val.to_owned())
}

#[derive(Debug, Clone, Copy)]
enum AfterBoundaryPhase {
    Start,
    OneDash,
    Spaces,
    AwaitLf,
}

#[derive(Debug, Clone, Copy)]
enum GuardState {
    Preamble {
        count: usize,
        match_pos: usize,
    },
    AfterBoundary {
        from_body: bool,
        phase: AfterBoundaryPhase,
        spaces: usize,
        preamble_count: usize,
    },
    Headers {
        count: usize,
        crlf_phase: u8,
    },
    Body {
        match_pos: usize,
    },
    Epilogue {
        count: usize,
    },
}

fn build_kmp_lps(pattern: &[u8]) -> Vec<usize> {
    let mut lps = vec![0usize; pattern.len()];
    let mut len = 0usize;
    for i in 1..pattern.len() {
        while len > 0 && pattern[i] != pattern[len] {
            len = lps[len - 1];
        }
        if pattern[i] == pattern[len] {
            len += 1;
            lps[i] = len;
        }
    }
    lps
}

fn advance_kmp(pattern: &[u8], lps: &[usize], mut pos: usize, b: u8) -> usize {
    while pos > 0 && b != pattern[pos] {
        pos = lps[pos - 1];
    }
    if b == pattern[pos] { pos + 1 } else { 0 }
}

/// Streaming byte guard preventing unbounded preamble, part header, and epilogue
/// buffering in `multer` while passing arbitrarily large part bodies in O(1) RAM.
///
/// State transitions match `multer-3.1.0`:
/// - `Preamble` scans for `--{boundary}` (`multipart.rs:258-259`).
/// - `AfterBoundary` requires `--` or `[ \t]*\r\n` (`multipart.rs:320-367`).
/// - `Headers` requires exact `\r\n\r\n` (`multipart.rs:370`).
/// - `Body` scans for `\r\n--{boundary}` (`buffer.rs:108`).
#[derive(Debug)]
struct MultipartEnvelopeGuard {
    pattern: Vec<u8>,
    lps: Vec<usize>,
    preamble_lps: Vec<usize>,
    state: GuardState,
}

impl MultipartEnvelopeGuard {
    fn new(boundary: &str) -> Self {
        let mut pattern = Vec::with_capacity(boundary.len() + 4);
        pattern.extend_from_slice(b"\r\n--");
        pattern.extend_from_slice(boundary.as_bytes());
        let lps = build_kmp_lps(&pattern);
        let preamble_lps = build_kmp_lps(&pattern[2..]);
        Self {
            pattern,
            lps,
            preamble_lps,
            state: GuardState::Preamble {
                count: 0,
                match_pos: 0,
            },
        }
    }

    fn feed(&mut self, data: &[u8]) -> std::io::Result<()> {
        let mut i = 0usize;
        while i < data.len() {
            if let GuardState::Body { match_pos: 0 } = self.state {
                if let Some(rel) = data[i..].iter().position(|&b| b == b'\r') {
                    i += rel + 1;
                    self.state = GuardState::Body { match_pos: 1 };
                    continue;
                }
                return Ok(());
            }
            let b = data[i];
            i += 1;
            self.state = match self.state {
                GuardState::Preamble { count, match_pos } => {
                    let next_count = count.saturating_add(1);
                    if next_count > MAX_MULTIPART_PREAMBLE_BYTES {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "Multipart preamble exceeds limit",
                        ));
                    }
                    let pre_pattern = &self.pattern[2..];
                    let next_pos = advance_kmp(pre_pattern, &self.preamble_lps, match_pos, b);
                    if next_pos == pre_pattern.len() {
                        GuardState::AfterBoundary {
                            from_body: false,
                            phase: AfterBoundaryPhase::Start,
                            spaces: 0,
                            preamble_count: next_count,
                        }
                    } else {
                        GuardState::Preamble {
                            count: next_count,
                            match_pos: next_pos,
                        }
                    }
                }
                GuardState::AfterBoundary {
                    from_body,
                    phase,
                    spaces,
                    preamble_count,
                } => {
                    let next_preamble = if from_body {
                        preamble_count
                    } else {
                        let c = preamble_count.saturating_add(1);
                        if c > MAX_MULTIPART_PREAMBLE_BYTES {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::InvalidData,
                                "Multipart preamble exceeds limit",
                            ));
                        }
                        c
                    };
                    match (phase, b) {
                        (AfterBoundaryPhase::Start, b'-') => GuardState::AfterBoundary {
                            from_body,
                            phase: AfterBoundaryPhase::OneDash,
                            spaces,
                            preamble_count: next_preamble,
                        },
                        (AfterBoundaryPhase::Start, b' ' | b'\t') => GuardState::AfterBoundary {
                            from_body,
                            phase: AfterBoundaryPhase::Spaces,
                            spaces: 1,
                            preamble_count: next_preamble,
                        },
                        (AfterBoundaryPhase::Start | AfterBoundaryPhase::Spaces, b'\r') => {
                            GuardState::AfterBoundary {
                                from_body,
                                phase: AfterBoundaryPhase::AwaitLf,
                                spaces,
                                preamble_count: next_preamble,
                            }
                        }
                        (AfterBoundaryPhase::AwaitLf, b'\n') => GuardState::Headers {
                            count: 0,
                            crlf_phase: 0,
                        },
                        (AfterBoundaryPhase::Spaces, b' ' | b'\t') => {
                            let next_spaces = spaces.saturating_add(1);
                            if next_spaces > MAX_BOUNDARY_TRAILING_SPACES {
                                return Err(std::io::Error::new(
                                    std::io::ErrorKind::InvalidData,
                                    "Multipart boundary line exceeds limit",
                                ));
                            }
                            GuardState::AfterBoundary {
                                from_body,
                                phase: AfterBoundaryPhase::Spaces,
                                spaces: next_spaces,
                                preamble_count: next_preamble,
                            }
                        }
                        (AfterBoundaryPhase::OneDash, b'-') => GuardState::Epilogue { count: 0 },
                        _ => {
                            return Err(std::io::Error::new(
                                std::io::ErrorKind::InvalidData,
                                "Invalid multipart boundary line",
                            ));
                        }
                    }
                }
                GuardState::Headers { count, crlf_phase } => {
                    let next_count = count.saturating_add(1);
                    if next_count > MAX_MULTIPART_HEADER_BYTES {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "Multipart part headers exceed limit",
                        ));
                    }
                    let next_phase = match (crlf_phase, b) {
                        (0 | 1 | 3, b'\r') => 1,
                        (1, b'\n') => 2,
                        (2, b'\r') => 3,
                        (3, b'\n') => {
                            self.state = GuardState::Body { match_pos: 0 };
                            continue;
                        }
                        _ => 0,
                    };
                    GuardState::Headers {
                        count: next_count,
                        crlf_phase: next_phase,
                    }
                }
                GuardState::Body { match_pos } => {
                    let next_pos = advance_kmp(&self.pattern, &self.lps, match_pos, b);
                    if next_pos == self.pattern.len() {
                        GuardState::AfterBoundary {
                            from_body: true,
                            phase: AfterBoundaryPhase::Start,
                            spaces: 0,
                            preamble_count: 0,
                        }
                    } else {
                        GuardState::Body {
                            match_pos: next_pos,
                        }
                    }
                }
                GuardState::Epilogue { count } => {
                    let next_count = count.saturating_add(1);
                    if next_count > MAX_MULTIPART_EPILOGUE_BYTES {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidData,
                            "Multipart epilogue exceeds limit",
                        ));
                    }
                    GuardState::Epilogue { count: next_count }
                }
            };
        }
        Ok(())
    }
}

/// Private RAII staging file that deletes itself on drop so aborted client
/// uploads never leak temporary files in `iroh-blobs`'s `<blobs>/temp/`.
struct UploadStageFile {
    path: PathBuf,
    armed: bool,
}

impl UploadStageFile {
    fn create_in(stage_dir: Option<&FsPath>) -> std::io::Result<(Self, std::fs::File)> {
        #[cfg(unix)]
        use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};

        static NEXT_STAGE_ID: AtomicU64 = AtomicU64::new(0);
        let dir = if let Some(custom_dir) = stage_dir {
            let mut builder = std::fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            builder.mode(0o700);
            builder.create(custom_dir)?;
            custom_dir.to_path_buf()
        } else {
            std::env::temp_dir()
        };
        loop {
            let seq = NEXT_STAGE_ID.fetch_add(1, Ordering::Relaxed);
            let path = dir.join(format!(
                ".id-upload-stage.{}.{}.tmp",
                std::process::id(),
                seq
            ));
            let mut opts = std::fs::OpenOptions::new();
            opts.read(true).write(true).create_new(true);
            #[cfg(unix)]
            opts.mode(0o600);
            match opts.open(&path) {
                Ok(file) => {
                    return Ok((Self { path, armed: true }, file));
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            }
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for UploadStageFile {
    fn drop(&mut self) {
        if self.armed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

enum StagedUploadStorage {
    Memory(Vec<u8>),
    File {
        guard: UploadStageFile,
        writer: BufWriter<tokio::fs::File>,
    },
}

struct StagedUpload {
    stage_dir: Option<PathBuf>,
    max_bytes: Option<u64>,
    written: u64,
    storage: StagedUploadStorage,
}

impl StagedUpload {
    fn new(stage_dir: Option<PathBuf>, max_bytes: Option<u64>) -> Self {
        Self {
            stage_dir,
            max_bytes,
            written: 0,
            storage: StagedUploadStorage::Memory(Vec::new()),
        }
    }

    async fn push_chunk(&mut self, chunk: &[u8]) -> Result<(), UploadStageError> {
        if chunk.is_empty() {
            return Ok(());
        }
        let next_total = self.written.saturating_add(chunk.len() as u64);
        if let Some(limit) = self.max_bytes
            && next_total > limit
        {
            return Err(UploadStageError::PayloadTooLarge(limit));
        }
        match &mut self.storage {
            StagedUploadStorage::Memory(buf)
                if buf.len().saturating_add(chunk.len()) <= UPLOAD_IN_MEMORY_CAP_BYTES =>
            {
                buf.extend_from_slice(chunk);
            }
            StagedUploadStorage::Memory(buf) => {
                let (guard, std_file) = UploadStageFile::create_in(self.stage_dir.as_deref())
                    .map_err(UploadStageError::Server)?;
                let mut writer = BufWriter::with_capacity(
                    UPLOAD_IN_MEMORY_CAP_BYTES,
                    tokio::fs::File::from_std(std_file),
                );
                if let Err(err) = writer.write_all(buf).await {
                    drop(writer);
                    drop(guard);
                    return Err(UploadStageError::Server(err));
                }
                if let Err(err) = writer.write_all(chunk).await {
                    drop(writer);
                    drop(guard);
                    return Err(UploadStageError::Server(err));
                }
                self.storage = StagedUploadStorage::File { guard, writer };
            }
            StagedUploadStorage::File { writer, .. } => {
                writer
                    .write_all(chunk)
                    .await
                    .map_err(UploadStageError::Server)?;
            }
        }
        self.written = next_total;
        Ok(())
    }
}

enum UploadStageError {
    PayloadTooLarge(u64),
    Client(String),
    Server(std::io::Error),
}

fn resolve_upload_filename(
    query_name: Option<&str>,
    header_or_field_name: Option<&str>,
    content_type: &str,
) -> Result<String, Response> {
    if let Some(raw_query) = query_name {
        let normalized = normalize_upload_filename(raw_query);
        return FileOps::validate_name(normalized)
            .map(|()| normalized.to_owned())
            .map_err(|err| name_rejection_response(&err));
    }
    if let Some(raw_field) = header_or_field_name {
        let normalized = normalize_upload_filename(raw_field);
        if !normalized.is_empty() {
            return FileOps::validate_name(normalized)
                .map(|()| normalized.to_owned())
                .map_err(|err| name_rejection_response(&err));
        }
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    Ok(format!("blob-{ts}.{}", mime_to_extension(content_type)))
}

async fn import_staged_blob(
    blobs: &iroh_blobs::api::blobs::Blobs,
    staged: StagedUpload,
) -> anyhow::Result<iroh_blobs::api::TempTag> {
    match staged.storage {
        StagedUploadStorage::Memory(bytes) => Ok(blobs.add_bytes(bytes).temp_tag().await?),
        StagedUploadStorage::File {
            mut guard,
            mut writer,
        } => {
            writer.flush().await?;
            drop(writer);
            let res = id_store::store::add_path_temp(blobs, &guard.path, ImportMode::Copy).await;
            match tokio::fs::remove_file(&guard.path).await {
                Ok(()) => guard.disarm(),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => guard.disarm(),
                Err(_) => {}
            }
            res
        }
    }
}

fn payload_too_large_response(max_bytes: u64) -> Response {
    (
        StatusCode::PAYLOAD_TOO_LARGE,
        Json(serde_json::json!({
            "error": "upload_too_large",
            "detail": format!("Upload exceeds maximum allowed size of {max_bytes} bytes."),
            "reason": "payload_too_large",
            "max_upload_bytes": max_bytes,
        })),
    )
        .into_response()
}

fn upload_limit_rejected_response(reject: BlobUploadReject) -> Response {
    match reject {
        BlobUploadReject::ConcurrencyLimit { max_in_flight } => (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, "1".to_owned())],
            Json(serde_json::json!({
                "error": "upload_concurrency_limited",
                "detail": format!("Too many concurrent uploads in progress (limit {max_in_flight}). Try again shortly."),
                "reason": "concurrency_limited",
                "retry_after_ms": 1_000_u64,
            })),
        )
            .into_response(),
        BlobUploadReject::RateLimited { retry_after } => {
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
            let secs = (retry_after.as_secs_f64().ceil() as u64).max(1);
            (
                StatusCode::TOO_MANY_REQUESTS,
                [(header::RETRY_AFTER, secs.to_string())],
                Json(serde_json::json!({
                    "error": "upload_rate_limited",
                    "detail": format!("Too many uploads from this source. Try again in {secs}s."),
                    "reason": "rate_limited",
                    "retry_after_ms": secs.saturating_mul(1_000),
                })),
            )
                .into_response()
        }
    }
}

async fn import_and_register(
    state: &AppState,
    intended_name: &str,
    content_type: &str,
    stage_res: Result<(StagedUpload, u64), UploadStageError>,
) -> Response {
    let (staged, streamed_bytes) = match stage_res {
        Ok(pair) => pair,
        Err(UploadStageError::PayloadTooLarge(limit)) => {
            return payload_too_large_response(limit);
        }
        Err(UploadStageError::Client(msg)) => {
            return (StatusCode::BAD_REQUEST, msg).into_response();
        }
        Err(UploadStageError::Server(err)) => {
            tracing::error!("[routes] Failed to stage streamed upload blob: {err}");
            return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to store file").into_response();
        }
    };
    let temp_tag = match import_staged_blob(state.store.blobs(), staged).await {
        Ok(tag) => tag,
        Err(err) => {
            tracing::error!("[routes] Failed to store streamed upload blob: {err}");
            return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to store file").into_response();
        }
    };

    let hash = temp_tag.hash();
    let hash_str = hash.to_string();
    let bao_root = hash.to_hex();
    let content_id = id_store::content_id::from_iroh_hash(&hash).to_string();
    let size = match id_store::store::blob_size(state.store.blobs(), hash).await {
        Ok(Some(n)) => n,
        Ok(None) => streamed_bytes,
        Err(err) => {
            drop(temp_tag);
            tracing::error!("[routes] Failed to stat stored upload blob {hash}: {err}");
            return (StatusCode::INTERNAL_SERVER_ERROR, "Failed to store file").into_response();
        }
    };

    let (stored_name, url) =
        match register_uploaded_blob(state, hash, intended_name, content_type).await {
            Ok(registered) => registered,
            Err(response) => {
                drop(temp_tag);
                return response;
            }
        };
    drop(temp_tag);

    Json(BlobUploadResponse {
        hash: hash_str,
        content_id,
        size,
        bao_root,
        name: stored_name,
        url,
    })
    .into_response()
}

fn strip_mime_params(raw: &str) -> String {
    raw.split(';')
        .next()
        .unwrap_or("application/octet-stream")
        .trim()
        .to_owned()
}

/// Generic streaming upload endpoint (`POST /api/blobs/upload`).
pub(super) async fn blob_upload_handler(
    State(state): State<AppState>,
    Query(query): Query<BlobUploadQuery>,
    req: Request,
) -> Response {
    // Source key comes strictly from listener ConnectInfo (never client-spoofable
    // forwarded headers; security.rs doctrine). Unit tests calling oneshot()
    // without ConnectInfo share the `"local"` key.
    let source = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map_or_else(|| "local".to_owned(), |ci| ci.0.ip().to_string());
    let _upload_permit = match state.blob_upload_limiter.acquire(&source).await {
        Ok(permit) => permit,
        Err(reject) => return upload_limit_rejected_response(reject),
    };
    let max_upload_bytes = state.blob_upload_limiter.max_upload_bytes;

    let raw_ct = req
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_owned();
    let base_mime = strip_mime_params(&raw_ct);

    if base_mime.eq_ignore_ascii_case("multipart/form-data") {
        let Some(boundary) = extract_multipart_boundary(&raw_ct) else {
            return (
                StatusCode::BAD_REQUEST,
                "Invalid multipart request: missing or invalid boundary",
            )
                .into_response();
        };
        let (parts, body) = req.into_parts();
        let data_stream = body.into_data_stream();
        let guarded_stream = futures_lite::stream::unfold(
            (data_stream, MultipartEnvelopeGuard::new(&boundary)),
            |(mut stream, mut guard)| async move {
                let item = stream.next().await?;
                let res = item
                    .map_err(|err| std::io::Error::other(err.to_string()))
                    .and_then(|chunk| {
                        guard.feed(&chunk)?;
                        Ok(chunk)
                    });
                Some((res, (stream, guard)))
            },
        );
        let guarded_req = Request::from_parts(parts, Body::from_stream(guarded_stream));
        let mut multipart = match Multipart::from_request(guarded_req, &state).await {
            Ok(mp) => mp,
            Err(err) => {
                return (
                    StatusCode::BAD_REQUEST,
                    format!("Invalid multipart request: {err}"),
                )
                    .into_response();
            }
        };
        let mut field = loop {
            match multipart.next_field().await {
                Ok(Some(candidate)) => {
                    if candidate.file_name().is_some() || candidate.name() == Some("file") {
                        break candidate;
                    }
                }
                Ok(None) => {
                    return (StatusCode::BAD_REQUEST, "No file field in upload").into_response();
                }
                Err(err) => {
                    return (
                        StatusCode::BAD_REQUEST,
                        format!("Invalid multipart data: {err}"),
                    )
                        .into_response();
                }
            }
        };
        let declared_type =
            strip_mime_params(field.content_type().unwrap_or("application/octet-stream"));
        let intended_name = match resolve_upload_filename(
            query.filename.as_deref(),
            field.file_name(),
            &declared_type,
        ) {
            Ok(name) => name,
            Err(resp) => return resp,
        };
        // Stage the entire client upload into bounded RAM or an RAII temp file
        // (on the store's filesystem volume when configured) before invoking
        // iroh-blobs so aborted client streams never trigger iroh-blobs 0.103.1's
        // temp-file leak (import.rs:322-351) and backend errors always surface as 500.
        let mut staged = StagedUpload::new(state.upload_stage_dir.clone(), max_upload_bytes);
        let stage_res = async {
            while let Some(chunk) = field.chunk().await.map_err(|err| {
                UploadStageError::Client(format!("Failed to read multipart upload stream: {err}"))
            })? {
                staged.push_chunk(&chunk).await?;
            }
            let total = staged.written;
            Ok((staged, total))
        }
        .await;
        import_and_register(&state, &intended_name, &declared_type, stage_res).await
    } else {
        // Fast-path Content-Length check avoids touching disk when a raw upload
        // declares a payload larger than the configured maximum.
        if let Some(limit) = max_upload_bytes
            && let Some(declared) = req
                .headers()
                .get(header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok())
            && declared > limit
        {
            return payload_too_large_response(limit);
        }
        let header_filename = extract_content_disposition_filename(req.headers());
        let intended_name = match resolve_upload_filename(
            query.filename.as_deref(),
            header_filename.as_deref(),
            &base_mime,
        ) {
            Ok(name) => name,
            Err(resp) => return resp,
        };
        let mut data_stream = req.into_body().into_data_stream();
        let mut staged = StagedUpload::new(state.upload_stage_dir.clone(), max_upload_bytes);
        let stage_res = async {
            while let Some(item) = data_stream.next().await {
                let chunk = item.map_err(|err| {
                    UploadStageError::Client(format!("Failed to read upload body: {err}"))
                })?;
                staged.push_chunk(&chunk).await?;
            }
            let total = staged.written;
            Ok((staged, total))
        }
        .await;
        import_and_register(&state, &intended_name, &base_mime, stage_res).await
    }
}

fn multipart_byteranges_stream(
    blobs: iroh_blobs::api::blobs::Blobs,
    hash: iroh_blobs::Hash,
    boundary: String,
    content_type: &'static str,
    total_size: u64,
    ranges: Vec<ByteRangeSpec>,
) -> (
    u64,
    impl Stream<Item = std::io::Result<Bytes>> + Send + 'static,
) {
    let mut parts = VecDeque::with_capacity(ranges.len());
    let mut content_length = 0_u64;
    for (idx, spec) in ranges.into_iter().enumerate() {
        let prefix = if idx == 0 { "" } else { "\r\n" };
        let hdr = format!(
            "{prefix}--{boundary}\r\nContent-Type: {content_type}\r\nContent-Range: bytes {}-{}/{total_size}\r\n\r\n",
            spec.start, spec.end_inclusive
        );
        content_length = content_length
            .saturating_add(hdr.len() as u64)
            .saturating_add(spec.end_inclusive - spec.start + 1);
        parts.push_back((hdr, spec));
    }
    let closing = format!("\r\n--{boundary}--\r\n");
    content_length = content_length.saturating_add(closing.len() as u64);

    struct MultipartState {
        blobs: iroh_blobs::api::blobs::Blobs,
        hash: iroh_blobs::Hash,
        parts: VecDeque<(String, ByteRangeSpec)>,
        closing: Option<String>,
        current: Option<Pin<Box<dyn Stream<Item = std::io::Result<Bytes>> + Send + 'static>>>,
        errored: bool,
    }
    let init = MultipartState {
        blobs,
        hash,
        parts,
        closing: Some(closing),
        current: None,
        errored: false,
    };
    let stream = futures_lite::stream::unfold(init, |mut st| async move {
        if st.errored {
            return None;
        }
        loop {
            if let Some(cur) = st.current.as_mut() {
                if let Some(item) = cur.next().await {
                    if item.is_err() {
                        st.errored = true;
                        st.current = None;
                    }
                    return Some((item, st));
                }
                st.current = None;
            }
            if let Some((hdr, spec)) = st.parts.pop_front() {
                st.current = Some(id_store::store::export_bao_range_stream(
                    &st.blobs,
                    st.hash,
                    spec.start,
                    spec.end_inclusive.saturating_add(1),
                ));
                return Some((Ok(Bytes::from(hdr)), st));
            }
            let tail = st.closing.take()?;
            return Some((Ok(Bytes::from(tail)), st));
        }
    });
    (content_length, stream)
}

fn common_blob_headers(status: StatusCode, etag: &str, inline: bool) -> Builder {
    let builder = Response::builder()
        .status(status)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ETAG, etag)
        .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; sandbox",
        );
    if inline {
        builder
    } else {
        builder.header(header::CONTENT_DISPOSITION, "attachment")
    }
}

fn finish_blob_response(builder: Builder, body: Body) -> Response {
    builder.body(body).unwrap_or_else(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Failed to build response",
        )
            .into_response()
    })
}

/// Streaming blob handler supporting `GET`, `HEAD`, `ETag`/`If-None-Match`,
/// `If-Range`, and single/multi-part RFC 9110 `Range: bytes=...` (`206` / `416`).
pub(super) async fn blob_handler(
    State(state): State<AppState>,
    method: Method,
    Path(hash): Path<String>,
    Query(query): Query<BlobQuery>,
    headers: HeaderMap,
) -> Response {
    let Ok(parsed_hash) = id_core::iroh_hash::parse_hash(&hash) else {
        return (StatusCode::BAD_REQUEST, "Invalid hash format").into_response();
    };
    let total_size = match id_store::store::blob_size(state.store.blobs(), parsed_hash).await {
        Ok(Some(size)) => size,
        Ok(None) => return (StatusCode::NOT_FOUND, "File not found").into_response(),
        Err(err) => {
            tracing::error!("[routes] Failed to stat blob {parsed_hash}: {err}");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Failed to read file metadata",
            )
                .into_response();
        }
    };
    let filename = match query.filename {
        Some(name) => name,
        None => get_file_name(&state.store, &hash)
            .await
            .unwrap_or_else(|| "file.bin".to_owned()),
    };
    let (content_type, inline) = safe_blob_content_type(&filename);
    let etag = format!("\"{parsed_hash}\"");
    let is_head = method == Method::HEAD;

    // RFC 9110 §13.2.2: evaluate If-None-Match (step 3) before If-Range (step 4) and Range (step 5).
    if if_none_match_matches(&headers, &etag) {
        return finish_blob_response(
            common_blob_headers(StatusCode::NOT_MODIFIED, &etag, inline),
            Body::empty(),
        );
    }

    if let Some(range_val) = headers
        .get(header::RANGE)
        .filter(|_| if_range_allows(&headers, &etag))
    {
        let parsed = range_val
            .to_str()
            .map_or(ParsedByteRange::Malformed, |raw| {
                parse_byte_ranges(raw, total_size)
            });
        match parsed {
            ParsedByteRange::IgnoreUnit => {}
            ParsedByteRange::Malformed => {
                return range_not_satisfiable(&etag, inline, total_size);
            }
            ParsedByteRange::Ranges(ranges) if ranges.is_empty() => {
                return range_not_satisfiable(&etag, inline, total_size);
            }
            ParsedByteRange::Ranges(mut ranges) if ranges.len() == 1 => {
                let spec = ranges.swap_remove(0);
                let len = spec.end_inclusive - spec.start + 1;
                let builder = common_blob_headers(StatusCode::PARTIAL_CONTENT, &etag, inline)
                    .header(header::CONTENT_TYPE, content_type)
                    .header(
                        header::CONTENT_RANGE,
                        format!("bytes {}-{}/{total_size}", spec.start, spec.end_inclusive),
                    )
                    .header(header::CONTENT_LENGTH, len.to_string());
                let body = if is_head {
                    Body::empty()
                } else {
                    Body::from_stream(id_store::store::export_bao_range_stream(
                        state.store.blobs(),
                        parsed_hash,
                        spec.start,
                        spec.end_inclusive.saturating_add(1),
                    ))
                };
                return finish_blob_response(builder, body);
            }
            ParsedByteRange::Ranges(ranges) => {
                // RFC 2046 §5.1.1 caps boundary length at 70 chars (38 chars here).
                let boundary = format!("id-br-{}", &parsed_hash.to_hex()[..32]);
                let (content_length, stream) = multipart_byteranges_stream(
                    state.store.blobs().clone(),
                    parsed_hash,
                    boundary.clone(),
                    content_type,
                    total_size,
                    ranges,
                );
                let builder = common_blob_headers(StatusCode::PARTIAL_CONTENT, &etag, inline)
                    .header(
                        header::CONTENT_TYPE,
                        format!("multipart/byteranges; boundary={boundary}"),
                    )
                    .header(header::CONTENT_LENGTH, content_length.to_string());
                let body = if is_head {
                    Body::empty()
                } else {
                    Body::from_stream(stream)
                };
                return finish_blob_response(builder, body);
            }
        }
    }

    let builder = common_blob_headers(StatusCode::OK, &etag, inline)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, total_size.to_string());
    let body = if is_head || total_size == 0 {
        Body::empty()
    } else {
        Body::from_stream(id_store::store::export_bao_range_stream(
            state.store.blobs(),
            parsed_hash,
            0,
            total_size,
        ))
    };
    finish_blob_response(builder, body)
}

fn range_not_satisfiable(etag: &str, inline: bool, total_size: u64) -> Response {
    finish_blob_response(
        common_blob_headers(StatusCode::RANGE_NOT_SATISFIABLE, etag, inline)
            .header(header::CONTENT_RANGE, format!("bytes */{total_size}"))
            .header(header::CONTENT_LENGTH, "0"),
        Body::empty(),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[derive(Debug, Clone)]
    enum SpecAst {
        Closed(u64, u64),
        Open(u64),
        Suffix(u64),
        Invalid(&'static str),
    }

    impl SpecAst {
        fn render(&self) -> String {
            match self {
                Self::Closed(a, b) => format!("{a}-{b}"),
                Self::Open(a) => format!("{a}-"),
                Self::Suffix(s) => format!("-{s}"),
                Self::Invalid(s) => (*s).to_owned(),
            }
        }
        fn expected(&self, total: u64) -> Result<Option<ByteRangeSpec>, ()> {
            match *self {
                Self::Closed(a, b) if a > b => Err(()),
                Self::Closed(a, b) if total > 0 && a < total => Ok(Some(ByteRangeSpec {
                    start: a,
                    end_inclusive: b.min(total - 1),
                })),
                Self::Open(a) if total > 0 && a < total => Ok(Some(ByteRangeSpec {
                    start: a,
                    end_inclusive: total - 1,
                })),
                Self::Suffix(s) if total > 0 && s > 0 => Ok(Some(ByteRangeSpec {
                    start: total.saturating_sub(s),
                    end_inclusive: total - 1,
                })),
                Self::Closed(..) | Self::Open(..) | Self::Suffix(..) => Ok(None),
                Self::Invalid(_) => Err(()),
            }
        }
    }

    #[test]
    fn content_disposition_filename_parses_quoted_escaped_and_rfc5987() {
        // Oracle: RFC 6266 / RFC 5987 quoted, escaped, semicolon, case-insensitive, and filename* extraction.
        let mut h = HeaderMap::new();
        h.insert(
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"report final.pdf\"".parse().unwrap(),
        );
        assert_eq!(
            extract_content_disposition_filename(&h).as_deref(),
            Some("report final.pdf")
        );
        h.insert(
            header::CONTENT_DISPOSITION,
            "inline; filename=plain.bin".parse().unwrap(),
        );
        assert_eq!(
            extract_content_disposition_filename(&h).as_deref(),
            Some("plain.bin")
        );
        h.insert(
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"a;b.txt\"".parse().unwrap(),
        );
        assert_eq!(
            extract_content_disposition_filename(&h).as_deref(),
            Some("a;b.txt")
        );
        h.insert(
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"foo\\\"bar.txt\"".parse().unwrap(),
        );
        assert_eq!(
            extract_content_disposition_filename(&h).as_deref(),
            Some("foo\"bar.txt")
        );
        h.insert(
            header::CONTENT_DISPOSITION,
            "attachment; filename*=UTF-8''hello%20world.txt"
                .parse()
                .unwrap(),
        );
        assert_eq!(
            extract_content_disposition_filename(&h).as_deref(),
            Some("hello world.txt")
        );
        h.insert(
            header::CONTENT_DISPOSITION,
            "attachment; FILENAME=\"upper.txt\"".parse().unwrap(),
        );
        assert_eq!(
            extract_content_disposition_filename(&h).as_deref(),
            Some("upper.txt")
        );
    }

    #[test]
    fn multipart_envelope_guard_caps_preamble_headers_epilogue_and_allows_split_boundaries() {
        // Oracle: preamble/headers/epilogue > 64 KiB reject; valid split boundaries pass in 1-byte chunks.
        let mut g_pre = MultipartEnvelopeGuard::new("BND");
        assert!(
            g_pre
                .feed(&vec![b'A'; MAX_MULTIPART_PREAMBLE_BYTES + 1])
                .is_err()
        );

        let mut g_hdr = MultipartEnvelopeGuard::new("BND");
        assert!(
            g_hdr
                .feed(b"--BND\r\nContent-Disposition: form-data; name=\"a")
                .is_ok()
        );
        assert!(
            g_hdr
                .feed(&vec![b'B'; MAX_MULTIPART_HEADER_BYTES + 1])
                .is_err()
        );

        let mut g_epi = MultipartEnvelopeGuard::new("BND");
        assert!(
            g_epi
                .feed(b"--BND\r\nX: y\r\n\r\nbody\r\n--BND--\r\n")
                .is_ok()
        );
        assert!(
            g_epi
                .feed(&vec![b'Z'; MAX_MULTIPART_EPILOGUE_BYTES + 1])
                .is_err()
        );

        let msg = b"intro\r\n--BND\r\nContent-Disposition: form-data; name=\"file\"; filename=\"x.bin\"\r\n\r\nhello world\r\n--BND--\r\n";
        let mut g_split = MultipartEnvelopeGuard::new("BND");
        for byte in msg.chunks(1) {
            assert!(g_split.feed(byte).is_ok());
        }
    }

    #[test]
    fn multipart_guard_and_boundary_parser_match_multer_regressions() {
        // Oracle: R2-F1 exact CRLF_CRLF, R2-F2 mime-0.3.17 raw quoted boundary, R2-F3 CRLF--boundary, reviewer_r2_1 #1 preamble cap.
        assert_eq!(
            extract_multipart_boundary("multipart/form-data; boundary=\"BND \"").as_deref(),
            Some("BND ")
        );
        assert_eq!(
            extract_multipart_boundary("multipart/form-data; boundary=\" BND\"").as_deref(),
            Some(" BND")
        );
        assert_eq!(
            extract_multipart_boundary("multipart/form-data; boundary=\"a\\\\b\"").as_deref(),
            Some("a\\\\b")
        );
        assert_eq!(
            extract_multipart_boundary("multipart/form-data; boundary=BND; invalid"),
            None
        );
        assert_eq!(
            extract_multipart_boundary("multipart/form-data ; boundary=BND"),
            None
        );

        // R2-F1: non-CRLF_CRLF sequences never exit Headers into unbounded Body.
        for bad_prefix in [
            b"--BND\r\nContent-Disposition: form-data; name=\"a\"\n\n".as_slice(),
            b"--BND\r\n\n".as_slice(),
            b"--BND\r\n\r\r\n".as_slice(),
            b"--BND\r\n\r\n".as_slice(),
        ] {
            let mut g = MultipartEnvelopeGuard::new("BND");
            assert!(g.feed(bad_prefix).is_ok());
            assert!(
                g.feed(&vec![b'B'; 128 * 1024]).is_err(),
                "bypass on {bad_prefix:?}"
            );
        }

        // Empty headers using multer's CRLF + CRLF_CRLF succeed cleanly into Body.
        let mut g_empty_hdr = MultipartEnvelopeGuard::new("BND");
        assert!(g_empty_hdr.feed(b"--BND\r\n\r\n\r\n").is_ok());
        assert!(g_empty_hdr.feed(&vec![b'X'; 128 * 1024]).is_ok());
        assert!(g_empty_hdr.feed(b"\r\n--BND--\r\n").is_ok());

        // R2-F3: bare LF lookalikes inside Body never trigger boundary transitions.
        let mut g_lf = MultipartEnvelopeGuard::new("BND");
        assert!(g_lf.feed(b"--BND\r\nX: y\r\n\r\nhello\n--BND--\n").is_ok());
        assert!(g_lf.feed(&vec![b'Q'; 128 * 1024]).is_ok());
        assert!(g_lf.feed(b"\r\n--BND--\r\n").is_ok());

        // reviewer_r2_1 #1: repeated "\n--B" + 256 spaces + "\rX" rejected within <= 64 KiB.
        let mut unit = Vec::with_capacity(262);
        unit.extend_from_slice(b"\n--B");
        unit.extend(std::iter::repeat_n(b' ', MAX_BOUNDARY_TRAILING_SPACES));
        unit.extend_from_slice(b"\rX");
        let mut g_pad = MultipartEnvelopeGuard::new("B");
        let mut fed = 0usize;
        let mut rejected = false;
        while fed < MAX_MULTIPART_PREAMBLE_BYTES {
            let chunk_len = unit.len().min(MAX_MULTIPART_PREAMBLE_BYTES - fed);
            fed += chunk_len;
            if g_pad.feed(&unit[..chunk_len]).is_err() {
                rejected = true;
                break;
            }
        }
        assert!(rejected && fed <= MAX_MULTIPART_PREAMBLE_BYTES, "fed={fed}");
    }

    proptest! {
        #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::with_cases(256) })]

        #[test]
        fn prop_parse_byte_ranges_matches_rfc9110_ast_oracle(
            // Oracle: structured SpecAst generator computes exact RFC 9110 §14.1.2 expected ranges/errors.
            total_size in prop_oneof![Just(0u64), Just(1u64), 2u64..100_000, Just(u64::MAX / 2)],
            specs in proptest::collection::vec(
                prop_oneof![
                    (0u64..200_000, 0u64..200_000).prop_map(|(a, b)| SpecAst::Closed(a, b)),
                    (0u64..200_000).prop_map(SpecAst::Open),
                    (0u64..200_000).prop_map(SpecAst::Suffix),
                    prop_oneof![Just(""), Just("-"), Just("+1-2"), Just("1-2-3"), Just("abc")].prop_map(SpecAst::Invalid),
                ],
                1..6
            ),
            unit in prop_oneof![Just("bytes"), Just("BYTES"), Just("items"), Just("chars")],
        ) {
            let header = format!("{unit}={}", specs.iter().map(SpecAst::render).collect::<Vec<_>>().join(", "));
            let actual = parse_byte_ranges(&header, total_size);
            let expected = if !unit.eq_ignore_ascii_case("bytes") {
                ParsedByteRange::IgnoreUnit
            } else {
                match specs.iter().map(|s| s.expected(total_size)).collect::<Result<Vec<_>, _>>() {
                    Err(()) => ParsedByteRange::Malformed,
                    Ok(list) => ParsedByteRange::Ranges(list.into_iter().flatten().collect()),
                }
            };
            prop_assert_eq!(&actual, &expected, "header={} total={}", header, total_size);
            if let ParsedByteRange::Ranges(resolved) = actual {
                for spec in resolved {
                    prop_assert!(spec.start <= spec.end_inclusive && spec.end_inclusive < total_size);
                }
            }
        }
    }
}
