//! Streaming blob upload (`POST /api/blobs/upload`) and HTTP byte-range
//! download (`GET`/`HEAD /blob/{hash}`) handlers.

use std::collections::VecDeque;
use std::pin::Pin;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    Json,
    body::{Body, Bytes},
    extract::{FromRequest, Multipart, Path, Query, Request, State},
    http::{HeaderMap, Method, StatusCode, header, response::Builder},
    response::{IntoResponse, Response},
};
use futures_lite::{Stream, StreamExt as _};
use serde::{Deserialize, Serialize};

use super::{
    AppState, BlobQuery,
    file_handlers::{name_rejection_response, register_uploaded_blob},
    get_file_name, mime_to_extension, normalize_upload_filename, safe_blob_content_type,
};
use id_sync::fileops::FileOps;

const STREAM_CHANNEL_CAPACITY: usize = 16;
const MAX_MULTIPART_RANGES: usize = 64;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRangeSpec {
    pub start: u64,
    pub end_inclusive: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedByteRange {
    IgnoreUnit,
    Ranges(Vec<ByteRangeSpec>),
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
            if suffix > 0 && total_size > 0
                && let Ok(start) = u64::try_from(total_u128.saturating_sub(suffix))
            {
                specs.push(ByteRangeSpec { start, end_inclusive: total_size - 1 });
            }
        } else if end_str.is_empty() {
            let Some(start) = parse_ascii_u128(start_str) else {
                return ParsedByteRange::Malformed;
            };
            if total_size > 0 && start < total_u128
                && let Ok(start_u64) = u64::try_from(start)
            {
                specs.push(ByteRangeSpec { start: start_u64, end_inclusive: total_size - 1 });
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
                    specs.push(ByteRangeSpec { start: start_u64, end_inclusive: end_u64 });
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

fn extract_content_disposition_filename(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::CONTENT_DISPOSITION)?.to_str().ok()?;
    for part in raw.split(';').skip(1) {
        if let Some((key, val)) = part.trim().split_once('=')
            && key.trim().eq_ignore_ascii_case("filename")
        {
            let unquoted = val.trim().trim_matches('"').trim();
            if !unquoted.is_empty() {
                return Some(unquoted.to_owned());
            }
        }
    }
    None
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
    let ts = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    Ok(format!("blob-{ts}.{}", mime_to_extension(content_type)))
}

async fn stream_chunks_and_register<F, Fut>(
    state: &AppState,
    intended_name: &str,
    content_type: &str,
    produce: F,
) -> Response
where
    F: FnOnce(tokio::sync::mpsc::Sender<std::io::Result<Bytes>>) -> Fut,
    Fut: Future<Output = Result<u64, String>>,
{
    let (tx, rx) = tokio::sync::mpsc::channel::<std::io::Result<Bytes>>(STREAM_CHANNEL_CAPACITY);
    let stream = futures_lite::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });
    let store = state.store.clone();
    let ingest_fut = async move { store.blobs().add_stream(stream).await.temp_tag().await };
    let prod_fut = async move {
        let res = produce(tx.clone()).await;
        if let Err(ref msg) = res {
            let _ = tx.send(Err(std::io::Error::other(msg.clone()))).await;
        }
        drop(tx);
        res
    };
    let (prod_res, add_res) = tokio::join!(prod_fut, ingest_fut);
    let streamed_bytes = match prod_res {
        Ok(n) => n,
        Err(msg) => return (StatusCode::BAD_REQUEST, msg).into_response(),
    };
    let temp_tag = match add_res {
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
    let size = id_store::store::blob_size(state.store.blobs(), hash)
        .await
        .ok()
        .flatten()
        .unwrap_or(streamed_bytes);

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

async fn forward_chunk(
    tx: &tokio::sync::mpsc::Sender<std::io::Result<Bytes>>,
    total: &mut u64,
    chunk: Bytes,
) -> Result<(), String> {
    if !chunk.is_empty() {
        *total = total.saturating_add(chunk.len() as u64);
        if tx.send(Ok(chunk)).await.is_err() {
            return Err("Blob ingest terminated early".to_owned());
        }
    }
    Ok(())
}

/// Generic streaming upload endpoint (`POST /api/blobs/upload`).
pub(super) async fn blob_upload_handler(
    State(state): State<AppState>,
    Query(query): Query<BlobUploadQuery>,
    req: Request,
) -> Response {
    let raw_ct = req.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("application/octet-stream");
    let base_mime = raw_ct.split(';').next().unwrap_or("application/octet-stream").trim().to_owned();

    if base_mime.eq_ignore_ascii_case("multipart/form-data") {
        let mut multipart = match Multipart::from_request(req, &state).await {
            Ok(mp) => mp,
            Err(err) => return (StatusCode::BAD_REQUEST, format!("Invalid multipart request: {err}")).into_response(),
        };
        let mut field = match multipart.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => return (StatusCode::BAD_REQUEST, "No file field in upload").into_response(),
            Err(err) => return (StatusCode::BAD_REQUEST, format!("Invalid multipart data: {err}")).into_response(),
        };
        let declared_type = field.content_type().unwrap_or("application/octet-stream").to_owned();
        let intended_name = match resolve_upload_filename(query.filename.as_deref(), field.file_name(), &declared_type) {
            Ok(name) => name,
            Err(resp) => return resp,
        };
        stream_chunks_and_register(&state, &intended_name, &declared_type, |tx| async move {
            let mut total = 0_u64;
            while let Some(chunk) = field.chunk().await.map_err(|err| format!("Failed to read multipart upload stream: {err}"))? {
                forward_chunk(&tx, &mut total, chunk).await?;
            }
            Ok(total)
        })
        .await
    } else {
        let header_filename = extract_content_disposition_filename(req.headers());
        let intended_name = match resolve_upload_filename(query.filename.as_deref(), header_filename.as_deref(), &base_mime) {
            Ok(name) => name,
            Err(resp) => return resp,
        };
        let mut data_stream = req.into_body().into_data_stream();
        stream_chunks_and_register(&state, &intended_name, &base_mime, |tx| async move {
            let mut total = 0_u64;
            while let Some(item) = data_stream.next().await {
                let chunk = item.map_err(|err| format!("Failed to read upload body: {err}"))?;
                forward_chunk(&tx, &mut total, chunk).await?;
            }
            Ok(total)
        })
        .await
    }
}

fn multipart_byteranges_stream(
    blobs: iroh_blobs::api::blobs::Blobs,
    hash: iroh_blobs::Hash,
    boundary: String,
    content_type: &'static str,
    total_size: u64,
    ranges: Vec<ByteRangeSpec>,
) -> (u64, impl Stream<Item = std::io::Result<Bytes>> + Send + 'static) {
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
    }
    let init = MultipartState { blobs, hash, parts, closing: Some(closing), current: None };
    let stream = futures_lite::stream::unfold(init, |mut st| async move {
        loop {
            if let Some(cur) = st.current.as_mut() {
                if let Some(item) = cur.next().await {
                    return Some((item, st));
                }
                st.current = None;
            }
            if let Some((hdr, spec)) = st.parts.pop_front() {
                st.current = Some(id_store::store::export_bao_range_stream(
                    &st.blobs, st.hash, spec.start, spec.end_inclusive.saturating_add(1),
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
        .header(header::CONTENT_SECURITY_POLICY, "default-src 'none'; sandbox");
    if inline {
        builder
    } else {
        builder.header(header::CONTENT_DISPOSITION, "attachment")
    }
}

fn finish_blob_response(builder: Builder, body: Body) -> Response {
    builder.body(body).unwrap_or_else(|_| {
        (StatusCode::INTERNAL_SERVER_ERROR, "Failed to build response").into_response()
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
    let Ok(Some(total_size)) = id_store::store::blob_size(state.store.blobs(), parsed_hash).await
    else {
        return (StatusCode::NOT_FOUND, "File not found").into_response();
    };
    let filename = match query.filename {
        Some(name) => name,
        None => get_file_name(&state.store, &hash).await.unwrap_or_else(|| "file.bin".to_owned()),
    };
    let (content_type, inline) = safe_blob_content_type(&filename);
    let etag = format!("\"{parsed_hash}\"");
    let is_head = method == Method::HEAD;

    if let Some(range_val) = headers.get(header::RANGE).filter(|_| if_range_allows(&headers, &etag)) {
        let parsed = range_val
            .to_str()
            .map_or(ParsedByteRange::Malformed, |raw| parse_byte_ranges(raw, total_size));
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
                    .header(header::CONTENT_RANGE, format!("bytes {}-{}/{total_size}", spec.start, spec.end_inclusive))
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
                let boundary = format!("id-byteranges-{parsed_hash}");
                let (content_length, stream) = multipart_byteranges_stream(
                    state.store.blobs().clone(),
                    parsed_hash,
                    boundary.clone(),
                    content_type,
                    total_size,
                    ranges,
                );
                let builder = common_blob_headers(StatusCode::PARTIAL_CONTENT, &etag, inline)
                    .header(header::CONTENT_TYPE, format!("multipart/byteranges; boundary={boundary}"))
                    .header(header::CONTENT_LENGTH, content_length.to_string());
                let body = if is_head { Body::empty() } else { Body::from_stream(stream) };
                return finish_blob_response(builder, body);
            }
        }
    }

    if if_none_match_matches(&headers, &etag) {
        return finish_blob_response(
            common_blob_headers(StatusCode::NOT_MODIFIED, &etag, true),
            Body::empty(),
        );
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
    enum SpecAst { Closed(u64, u64), Open(u64), Suffix(u64), Invalid(&'static str) }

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
                Self::Closed(a, b) if total > 0 && a < total => Ok(Some(ByteRangeSpec { start: a, end_inclusive: b.min(total - 1) })),
                Self::Open(a) if total > 0 && a < total => Ok(Some(ByteRangeSpec { start: a, end_inclusive: total - 1 })),
                Self::Suffix(s) if total > 0 && s > 0 => Ok(Some(ByteRangeSpec { start: total.saturating_sub(s), end_inclusive: total - 1 })),
                Self::Closed(..) | Self::Open(..) | Self::Suffix(..) => Ok(None),
                Self::Invalid(_) => Err(()),
            }
        }
    }

    #[test]
    fn content_disposition_filename_parses_quoted_and_unquoted() {
        // Oracle: RFC 6266 quoted and unquoted filename parameter extraction.
        let mut h = HeaderMap::new();
        h.insert(header::CONTENT_DISPOSITION, "attachment; filename=\"report final.pdf\"".parse().unwrap());
        assert_eq!(extract_content_disposition_filename(&h).as_deref(), Some("report final.pdf"));
        h.insert(header::CONTENT_DISPOSITION, "inline; filename=plain.bin".parse().unwrap());
        assert_eq!(extract_content_disposition_filename(&h).as_deref(), Some("plain.bin"));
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
