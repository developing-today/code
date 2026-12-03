//! Viewers, media streams, binary D4 `#13889` `IDBUNDLE` v1, HTML viewer,
//! D1 URI parse, store-and-forward transport receipt, and Web ABI v1 WASM routes.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{PoisonError, RwLock};

use axum::{Json, Router};
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use id_store::media::{MAX_MEDIA_BYTES, MAX_STREAM_FRAME_BYTES, MediaRef, MediaSort, MediaStream};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::default_home::is_safe_viewer_url;
use crate::templates::html_escape;

use super::apps_common::{
    blake3_bytes, blake3_hex, detect_image_magic, evaluate_read_authority, hex_encode,
    html_nosniff, image_magic_matches, json_nosniff, parse_png_ihdr_dims, unix_now_ms,
};

const MAX_IMAGE_PIXELS: u64 = 67_108_864;
const MAX_BUNDLE_MANIFEST_BYTES: usize = 1_048_576;
const MAX_BUNDLE_ENTRIES: usize = 4096;
const MAX_BUNDLE_OBJECT_BYTES: u64 = 16 * 1024 * 1024;
const BUNDLE_SIGNING_PREFIX: &[u8] = b"id-bundle/1\0manifest\0";

/// In-progress media stream tracked per [`AppState`].
#[derive(Debug)]
struct MediaStreamRec {
    ceiling: u64,
    credit: usize,
    buffered_bytes: u64,
    ended: bool,
    inner: MediaStream,
    raw_matches_buffered: bool,
}

/// Stored store-and-forward transport envelope awaiting receipt.
#[derive(Debug, Clone)]
pub(crate) struct TransportEnvelopeRec {
    /// Envelope identifier (`env-{n}`).
    pub id: String,
    /// Sending adapter name.
    pub send_adapter: String,
    /// Receiving adapter name.
    pub recv_adapter: String,
    /// Asymmetric reply route URI.
    pub reply_route: String,
    /// Authenticated sender identity.
    pub authenticated_sender: String,
    /// Capability token checked at receipt time.
    pub cap_token: String,
}

/// Caption track stored in [`ViewersMediaState`] with `#5678` read authority.
#[derive(Debug, Clone)]
struct CaptionTrack {
    owner: String,
    object_policy: Option<Value>,
    webvtt: String,
}

/// Per-`AppState` mutable state for viewers, media streams, captions, bundles, and transport envelopes.
#[derive(Debug)]
pub(crate) struct ViewersMediaState {
    media_streams: RwLock<BTreeMap<String, MediaStreamRec>>,
    next_stream_seq: AtomicU64,
    completed_artifacts: RwLock<Vec<Value>>,
    captions: RwLock<BTreeMap<String, CaptionTrack>>,
    bundle_stores: RwLock<BTreeMap<String, BTreeSet<String>>>,
    peer_stores: RwLock<BTreeMap<String, BTreeSet<String>>>,
    transport_envelopes: RwLock<BTreeMap<String, TransportEnvelopeRec>>,
    next_env_seq: AtomicU64,
}

impl Default for ViewersMediaState {
    fn default() -> Self {
        let mut captions = BTreeMap::new();
        captions.insert(
            "clip-1".to_owned(),
            CaptionTrack {
                owner: "alice".to_owned(),
                object_policy: Some(json!(["alice", "bob"])),
                webvtt: "WEBVTT\n\n\
00:00:00.000 --> 00:00:02.000\n\
ID Media Caption Track\n\n\
00:00:02.000 --> 00:00:04.000\n\
Graceful degradation when audio device is unavailable.\n"
                    .to_owned(),
            },
        );
        Self {
            media_streams: RwLock::new(BTreeMap::new()),
            next_stream_seq: AtomicU64::new(0),
            completed_artifacts: RwLock::new(Vec::new()),
            captions: RwLock::new(captions),
            bundle_stores: RwLock::new(BTreeMap::new()),
            peer_stores: RwLock::new(BTreeMap::new()),
            transport_envelopes: RwLock::new(BTreeMap::new()),
            next_env_seq: AtomicU64::new(0),
        }
    }
}

impl ViewersMediaState {
    /// Store a store-and-forward transport envelope and return its generated ID.
    pub(crate) fn store_transport_envelope(
        &self,
        send_adapter: String,
        recv_adapter: String,
        reply_route: String,
        authenticated_sender: String,
        cap_token: String,
    ) -> TransportEnvelopeRec {
        let seq = self.next_env_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let id = format!("env-{seq}");
        let rec = TransportEnvelopeRec {
            id: id.clone(),
            send_adapter,
            recv_adapter,
            reply_route,
            authenticated_sender,
            cap_token,
        };
        self.transport_envelopes
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, rec.clone());
        rec
    }
}

/// Build the viewers, media, IDBUNDLE, HTML viewer, D1 parse, transport, and WASM router.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        // Docs / PDF / EPUB Viewer
        .route("/apps/docs-viewer", get(docs_viewer_page))
        .route("/api/docs/pdf", post(api_docs_pdf))
        .route("/api/docs/parse", post(api_docs_parse))
        // Decks Slide Viewer
        .route("/apps/decks", get(decks_viewer_page))
        .route("/api/decks/slide", get(api_decks_slide))
        // Image Viewer
        .route("/apps/image-viewer", get(image_viewer_page))
        .route("/api/image/inspect", post(api_image_inspect))
        // Media Streams, Artifacts, Uploads, Captions & Terminal Ladder
        .route("/api/media/item", get(api_media_item))
        .route("/api/media/stream/open", post(api_media_stream_open))
        .route("/api/media/stream/push", post(api_media_stream_push))
        .route("/api/media/stream/finish", post(api_media_stream_finish))
        .route("/api/media/stream/abort", post(api_media_stream_abort))
        .route("/api/media/artifacts", get(api_media_artifacts))
        .route("/api/media/upload", post(api_media_upload))
        .route("/api/media/captions/{id}", get(api_media_captions))
        .route(
            "/api/media/terminal-ladder",
            get(api_media_terminal_ladder_get).post(api_media_terminal_ladder_post),
        )
        // Binary D4 #13889 IDBUNDLE v1 (both /api/bundle/* and /api/idbundle/*)
        .route("/api/bundle/store", get(api_bundle_store))
        .route("/api/bundle/import", post(api_bundle_import))
        .route("/api/idbundle/pack", post(api_idbundle_pack))
        .route("/api/idbundle/import", post(api_idbundle_import))
        .route("/api/idbundle/peer-store", get(api_idbundle_peer_store))
        // HTML Viewer & Embedded WASM
        .route("/apps/html-viewer", get(html_viewer_page))
        .route("/apps/html-viewer/embed", get(html_viewer_embed_page))
        // Strict D1 URI parser (Tier 3/4)
        .route("/api/d1/parse", post(api_d1_parse))
        // Store-and-forward transport revoke/receive
        .route("/api/transport/revoke", post(api_transport_revoke))
        .route("/api/transport/receive", post(api_transport_receive))
        // Real disk-compiled Web ABI v1 .wasm delivery
        .route("/static/{file}", get(static_wasm_file_handler))
        .route("/apps/{file}", get(apps_wasm_file_handler))
}

// =============================================================================
// Docs / Books / PDF Viewer & Deterministic PDF 1.4 Generator
// =============================================================================

async fn docs_viewer_page() -> Response {
    let html = "<!doctype html>\n\
<html lang=\"en\">\n\
<head>\n\
  <meta charset=\"utf-8\">\n\
  <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
  <title>ID Docs &amp; Books Viewer</title>\n\
</head>\n\
<body>\n\
  <header><h1>ID Docs &amp; Books Viewer</h1></header>\n\
  <nav aria-label=\"Table of Contents\">\n\
    <h2>Table of Contents</h2>\n\
    <ul>\n\
      <li><a href=\"#chapter-1\">1. Multiplatform Architecture</a></li>\n\
      <li><a href=\"#chapter-2\">2. Deterministic PDF 1.4 Export</a></li>\n\
      <li><a href=\"#chapter-3\">3. Offline Content Addressing</a></li>\n\
    </ul>\n\
  </nav>\n\
  <main>\n\
    <article id=\"chapter-1\">\n\
      <h2>1. Multiplatform Architecture</h2>\n\
      <p>Semantic documents lower natively to HTML5, Gopher, Gemini, and terminal screens without requiring WASM.</p>\n\
    </article>\n\
    <article id=\"chapter-2\">\n\
      <h2>2. Deterministic PDF 1.4 Export</h2>\n\
      <p>Pure PDF 1.4 generation produces byte-for-byte identical output with strict 20-byte xref records.</p>\n\
    </article>\n\
    <article id=\"chapter-3\">\n\
      <h2>3. Offline Content Addressing</h2>\n\
      <p>Documents and chapters resolve through BLAKE3 content hashes and portable D1 URIs.</p>\n\
    </article>\n\
  </main>\n\
</body>\n\
</html>\n"
        .to_owned();
    html_nosniff(StatusCode::OK, html)
}

#[derive(Debug, Deserialize)]
struct DocsPdfRequest {
    title: Option<String>,
    blocks: Option<Vec<Value>>,
}

fn escape_pdf_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            c if c.is_control() || !c.is_ascii() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// Generate a byte-for-byte deterministic PDF 1.4 document with exact 20-byte
/// `xref` entries and accurate `startxref` byte offset.
pub(crate) fn render_deterministic_pdf_1_4(title: &str, blocks: &[String]) -> Vec<u8> {
    let mut stream = String::new();
    let _ = writeln!(stream, "BT");
    let _ = writeln!(stream, "/F2 18 Tf");
    let _ = writeln!(stream, "72 720 Td");
    let _ = writeln!(stream, "({}) Tj", escape_pdf_string(title));
    let _ = writeln!(stream, "/F1 12 Tf");
    for block in blocks {
        let _ = writeln!(stream, "0 -22 Td");
        let _ = writeln!(stream, "({}) Tj", escape_pdf_string(block));
    }
    let _ = writeln!(stream, "ET");

    let objects: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R /F2 5 0 R /F3 6 0 R >> >> /Contents 7 0 R >>".to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
            .to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>"
            .to_owned(),
        format!("<< /Length {} >>\nstream\n{}endstream", stream.len(), stream),
    ];

    let mut buf = Vec::new();
    buf.extend_from_slice(b"%PDF-1.4\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for (idx, body) in objects.iter().enumerate() {
        offsets.push(buf.len());
        let obj_num = idx + 1;
        let obj_str = format!("{obj_num} 0 obj\n{body}\nendobj\n");
        buf.extend_from_slice(obj_str.as_bytes());
    }

    let xref_offset = buf.len();
    let total_entries = objects.len() + 1;
    buf.extend_from_slice(format!("xref\n0 {total_entries}\n").as_bytes());
    buf.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets {
        buf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    buf.extend_from_slice(
        format!(
            "trailer\n<< /Size {total_entries} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n"
        )
        .as_bytes(),
    );
    buf
}

async fn api_docs_pdf(Json(req): Json<DocsPdfRequest>) -> Response {
    let title = req
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Untitled ID Document");
    let blocks: Vec<String> = req
        .blocks
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| match v {
            Value::String(s) => Some(s),
            Value::Object(map) => map
                .get("text")
                .and_then(Value::as_str)
                .map(str::to_owned),
            _ => None,
        })
        .collect();
    let pdf_bytes = render_deterministic_pdf_1_4(title, &blocks);
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/pdf"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        pdf_bytes,
    )
        .into_response()
}

#[derive(Debug, Deserialize)]
struct DocsParseRequest {
    kind: String,
    #[serde(rename = "bytesBase64", alias = "bytes_b64")]
    bytes_base64: Option<String>,
    text: Option<String>,
}

const fn is_pdf_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' | 0)
}

const fn is_pdf_delim(b: u8) -> bool {
    matches!(b, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

/// Parse a PDF literal string at `bytes[start] == b'('` with balanced parens & escapes.
fn parse_pdf_literal_string(bytes: &[u8], start: usize) -> Option<(String, usize)> {
    if bytes.get(start) != Some(&b'(') {
        return None;
    }
    let (mut i, mut depth, mut out) = (start + 1, 1usize, String::new());
    while let Some(&b) = bytes.get(i) {
        i += 1;
        match b {
            b'\\' => match bytes.get(i).copied() {
                Some(b'\r') => i += 1 + usize::from(bytes.get(i + 1) == Some(&b'\n')),
                Some(b'\n') => i += 1,
                Some(d @ b'0'..=b'7') => {
                    let mut val = d - b'0';
                    i += 1;
                    for _ in 0..2 {
                        let Some(&nd @ b'0'..=b'7') = bytes.get(i) else { break };
                        val = val.wrapping_mul(8).wrapping_add(nd - b'0');
                        i += 1;
                    }
                    out.push(char::from(val));
                }
                Some(esc) => {
                    i += 1;
                    out.push(match esc {
                        b'n' => '\n',
                        b'r' => '\r',
                        b't' => '\t',
                        b'b' => '\x08',
                        b'f' => '\x0c',
                        other => char::from(other),
                    });
                }
                None => break,
            },
            b'(' => {
                depth += 1;
                out.push('(');
            }
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some((out, i));
                }
                out.push(')');
            }
            other => out.push(char::from(other)),
        }
    }
    None
}

/// Extract text runs shown by `(...) Tj`, `[...] TJ`, `'`, and `"` in one PDF stream.
fn extract_pdf_stream_texts(stream: &[u8], out: &mut Vec<String>) {
    let (mut i, mut in_array, mut arr_buf) = (0usize, false, String::new());
    let (mut lit_pending, mut arr_pending): (Option<String>, Option<String>) = (None, None);
    while let Some(&b) = stream.get(i) {
        if is_pdf_ws(b) {
            i += 1;
        } else if b == b'%' {
            while stream.get(i).is_some_and(|&c| !matches!(c, b'\n' | b'\r')) {
                i += 1;
            }
        } else if b == b'(' {
            let Some((lit, next)) = parse_pdf_literal_string(stream, i) else { break };
            if in_array {
                arr_buf.push_str(&lit);
            } else {
                (lit_pending, arr_pending) = (Some(lit), None);
            }
            i = next;
        } else if b == b'[' && !in_array {
            (in_array, lit_pending, arr_pending, i) = (true, None, None, i + 1);
            arr_buf.clear();
        } else if b == b']' && in_array {
            (in_array, arr_pending, i) = (false, Some(std::mem::take(&mut arr_buf)), i + 1);
        } else if matches!(b, b'\'' | b'"') && !in_array {
            if let Some(s) = lit_pending.take().filter(|s| !s.is_empty()) {
                out.push(s);
            }
            (arr_pending, i) = (None, i + 1);
        } else if is_pdf_delim(b) {
            i += 1;
            if b == b'/' {
                while stream.get(i).is_some_and(|&c| !is_pdf_ws(c) && !is_pdf_delim(c)) {
                    i += 1;
                }
            }
            if !in_array {
                (lit_pending, arr_pending) = (None, None);
            }
        } else {
            let start = i;
            while stream.get(i).is_some_and(|&c| !is_pdf_ws(c) && !is_pdf_delim(c)) {
                i += 1;
            }
            if !in_array {
                let shown = match stream.get(start..i) {
                    Some(b"Tj") => lit_pending.take(),
                    Some(b"TJ") => arr_pending.take(),
                    _ => None,
                };
                if let Some(s) = shown.filter(|s| !s.is_empty()) {
                    out.push(s);
                }
                (lit_pending, arr_pending) = (None, None);
            }
        }
    }
}

/// Scan uncompressed `stream ... endstream` sections of a PDF and extract text runs.
fn extract_pdf_text(raw: &[u8]) -> Vec<String> {
    let (mut extracted, mut cursor) = (Vec::new(), 0usize);
    while let Some(rel) = raw.get(cursor..).and_then(|r| r.windows(6).position(|w| w == b"stream")) {
        let (pos, after_kw) = (cursor + rel, cursor + rel + 6);
        let boundary_ok = pos == 0 || raw.get(pos - 1).is_some_and(|&p| is_pdf_ws(p) || p == b'>');
        let skip_eol = match raw.get(after_kw..after_kw + 2) {
            Some(b"\r\n") => 2,
            _ if matches!(raw.get(after_kw), Some(b'\n' | b'\r')) => 1,
            _ => 0,
        };
        if !boundary_ok || skip_eol == 0 {
            cursor = after_kw;
            continue;
        }
        let start = after_kw + skip_eol;
        let Some(end_rel) = raw.get(start..).and_then(|t| t.windows(9).position(|w| w == b"endstream")) else {
            break;
        };
        if let Some(slice) = raw.get(start..start + end_rel) {
            extract_pdf_stream_texts(slice, &mut extracted);
        }
        cursor = start + end_rel + 9;
    }
    extracted
}

async fn api_docs_parse(Json(req): Json<DocsParseRequest>) -> Response {
    let raw = if let Some(b64) = req.bytes_base64.as_deref() {
        match BASE64_STD.decode(b64.as_bytes()) {
            Ok(b) => b,
            Err(_err) => {
                let err_code = if req.kind == "epub" {
                    "corrupt_epub"
                } else {
                    "corrupt_pdf"
                };
                return json_nosniff(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({ "ok": false, "error": err_code, "message": "Invalid base64 payload" }),
                );
            }
        }
    } else if let Some(text) = req.text.as_deref() {
        text.as_bytes().to_vec()
    } else {
        Vec::new()
    };

    match req.kind.as_str() {
        "pdf" => {
            let has_header = raw.starts_with(b"%PDF-1.");
            let has_xref = raw.windows(4).any(|w| w == b"xref");
            let has_eof = raw.windows(5).any(|w| w == b"%%EOF");
            if !has_header || !has_xref || !has_eof {
                return json_nosniff(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({
                        "ok": false,
                        "error": "corrupt_pdf",
                        "message": "PDF missing required %PDF-1.x header, xref table, or %%EOF marker"
                    }),
                );
            }
            let page_markers = raw
                .windows(11)
                .filter(|w| *w == b"/Type /Page")
                .count()
                .saturating_sub(raw.windows(12).filter(|w| *w == b"/Type /Pages").count())
                .max(1);
            let extracted = extract_pdf_text(&raw);
            let title = extracted
                .iter()
                .find(|s| !s.trim().is_empty())
                .cloned()
                .unwrap_or_default();
            let text = extracted.join("\n");
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "kind": "pdf",
                    "pages": page_markers,
                    "byteLength": raw.len(),
                    "title": title,
                    "text": text,
                }),
            )
        }
        "epub" => {
            let is_zip = raw.len() >= 4 && raw[0..4] == [0x50, 0x4b, 0x03, 0x04];
            let has_mime = raw
                .windows(20)
                .any(|w| w == b"application/epub+zip");
            if !is_zip || !has_mime {
                return json_nosniff(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    json!({
                        "ok": false,
                        "error": "corrupt_epub",
                        "message": "EPUB missing ZIP magic or application/epub+zip mimetype entry"
                    }),
                );
            }
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "kind": "epub",
                    "toc": ["Chapter 1", "Chapter 2"],
                }),
            )
        }
        _ => json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "unsupported_doc_kind" }),
        ),
    }
}

// =============================================================================
// Decks Slide Viewer (`GET /apps/decks`, `GET /api/decks/slide`)
// =============================================================================

struct DeckSlide {
    title: &'static str,
    body: &'static str,
    speaker_notes: &'static str,
}

const DECK_SLIDES: [DeckSlide; 3] = [
    DeckSlide {
        title: "Welcome to ID Multiplatform",
        body: "Write once in pure Roc and run natively on web, terminal, Gopher, Gemini, Telnet, and SSH.",
        speaker_notes: "Introduce the shared pure core package and zero-import WASM ABI v1.",
    },
    DeckSlide {
        title: "Purity & Capability Algebra",
        body: "Distinguish Embed containment isolation from Integrate upsert permission unions.",
        speaker_notes: "Highlight Tier 0-3 layout introspection and client two-key gates.",
    },
    DeckSlide {
        title: "Offline-First Sync & Sneakernet",
        body: "Verify-before-merge binary IDBUNDLE v1 archives with Ed25519 signatures and BLAKE3 digests.",
        speaker_notes: "Conclude with deterministic replay and Q&A.",
    },
];

fn clamp_slide_index(raw: Option<&str>) -> (i64, usize) {
    let requested = raw
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(0);
    let max_idx = i64::try_from(DECK_SLIDES.len().saturating_sub(1)).unwrap_or(0);
    let clamped_i64 = requested.clamp(0, max_idx);
    let clamped_usize = usize::try_from(clamped_i64).unwrap_or(0);
    (requested, clamped_usize)
}

#[derive(Debug, Deserialize)]
struct DecksPageQuery {
    slide: Option<String>,
}

async fn decks_viewer_page(Query(query): Query<DecksPageQuery>) -> Response {
    let (_req, idx) = clamp_slide_index(query.slide.as_deref());
    let total = DECK_SLIDES.len();
    let slide = &DECK_SLIDES[idx];
    let prev = idx.saturating_sub(1);
    let next = (idx + 1).min(total - 1);
    let mut overview_html = String::new();
    for (i, s) in DECK_SLIDES.iter().enumerate() {
        let _ = writeln!(
            overview_html,
            "      <li><a href=\"/apps/decks?slide={i}\">Slide {}: {}</a></li>",
            i + 1,
            html_escape(s.title),
        );
    }
    let html = format!(
        "<!doctype html>\n\
<html lang=\"en\">\n\
<head>\n\
  <meta charset=\"utf-8\">\n\
  <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
  <title>ID Decks — {}</title>\n\
</head>\n\
<body>\n\
  <nav aria-label=\"Slide Controls\">\n\
    <a href=\"/apps/decks?slide={prev}\">Prev</a>\n\
    <a href=\"/apps/decks?slide={next}\">Next</a>\n\
  </nav>\n\
  <main data-slide-index=\"{idx}\" data-total-slides=\"{total}\">\n\
    <h1>{}</h1>\n\
    <p>{}</p>\n\
    <aside data-role=\"speaker-notes\">\n\
      <h2>Speaker Notes</h2>\n\
      <p>{}</p>\n\
    </aside>\n\
    <section data-role=\"overview-grid\">\n\
      <h2>Slide Overview</h2>\n\
      <ul>\n\
{overview_html}      </ul>\n\
    </section>\n\
  </main>\n\
</body>\n\
</html>\n",
        html_escape(slide.title),
        html_escape(slide.title),
        html_escape(slide.body),
        html_escape(slide.speaker_notes),
    );
    html_nosniff(StatusCode::OK, html)
}

#[derive(Debug, Deserialize)]
struct DecksApiQuery {
    index: Option<String>,
}

async fn api_decks_slide(Query(query): Query<DecksApiQuery>) -> Response {
    let (requested, clamped) = clamp_slide_index(query.index.as_deref());
    let slide = &DECK_SLIDES[clamped];
    let overview: Vec<Value> = DECK_SLIDES
        .iter()
        .enumerate()
        .map(|(i, s)| json!({ "index": i, "title": s.title }))
        .collect();
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "requestedIndex": requested,
            "clampedIndex": clamped,
            "totalSlides": DECK_SLIDES.len(),
            "slide": {
                "index": clamped,
                "title": slide.title,
                "body": slide.body,
                "speakerNotes": slide.speaker_notes,
            },
            "overview": overview,
        }),
    )
}

// =============================================================================
// Image Viewer (`GET /apps/image-viewer`, `POST /api/image/inspect`)
// =============================================================================

async fn image_viewer_page() -> Response {
    let html = "<!doctype html>\n\
<html lang=\"en\">\n\
<head>\n\
  <meta charset=\"utf-8\">\n\
  <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
  <title>ID Image Viewer</title>\n\
</head>\n\
<body>\n\
  <header><h1>ID Image Viewer</h1></header>\n\
  <main>\n\
    <section aria-label=\"Viewport Controls\">\n\
      <button type=\"button\" data-control=\"pan\">Pan</button>\n\
      <button type=\"button\" data-control=\"zoom\">Zoom</button>\n\
    </section>\n\
    <aside data-role=\"exif-bar\">\n\
      <p>Color Space: sRGB | Orientation: 1 | Integrity: BLAKE3 verified</p>\n\
    </aside>\n\
  </main>\n\
</body>\n\
</html>\n"
        .to_owned();
    html_nosniff(StatusCode::OK, html)
}

#[derive(Debug, Deserialize)]
struct ImageInspectRequest {
    #[serde(rename = "declaredMime", alias = "declared_mime")]
    declared_mime: Option<String>,
    #[serde(rename = "bytesBase64", alias = "bytes_b64")]
    bytes_base64: Option<String>,
    width: Option<u64>,
    height: Option<u64>,
}

async fn api_image_inspect(Json(req): Json<ImageInspectRequest>) -> Response {
    let declared = req
        .declared_mime
        .as_deref()
        .unwrap_or("image/png")
        .trim()
        .to_ascii_lowercase();
    let Some(Ok(raw)) = req
        .bytes_base64
        .as_deref()
        .map(|s| BASE64_STD.decode(s.as_bytes()))
    else {
        return json_nosniff(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            json!({
                "ok": false,
                "error": "mime_magic_mismatch",
                "declaredMime": declared,
            }),
        );
    };

    if !image_magic_matches(&declared, &raw) {
        return json_nosniff(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            json!({
                "ok": false,
                "error": "mime_magic_mismatch",
                "declaredMime": declared,
                "detectedMime": detect_image_magic(&raw),
            }),
        );
    }

    let (ihdr_w, ihdr_h) = parse_png_ihdr_dims(&raw)
        .map_or((1u64, 1u64), |(w, h)| (u64::from(w), u64::from(h)));
    let width = req.width.unwrap_or(ihdr_w);
    let height = req.height.unwrap_or(ihdr_h);

    if width.saturating_mul(height) > MAX_IMAGE_PIXELS
        || ihdr_w.saturating_mul(ihdr_h) > MAX_IMAGE_PIXELS
    {
        return json_nosniff(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({
                "ok": false,
                "error": "pixel_ceiling_exceeded",
                "maxPixels": MAX_IMAGE_PIXELS,
            }),
        );
    }

    let w_u32 = u32::try_from(width.max(1)).ok();
    let h_u32 = u32::try_from(height.max(1)).ok();
    if let Err(err) = MediaRef::for_bytes(
        MediaSort::Image,
        &declared,
        &raw,
        w_u32,
        h_u32,
        None,
        unix_now_ms(),
    ) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": err.to_string() }),
        );
    }

    let digest = blake3_hex(&raw);
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "mime": declared,
            "width": width,
            "height": height,
            "blake3": digest,
            "exif": { "colorSpace": "sRGB", "orientation": 1 },
            "controls": { "pan": true, "zoom": true },
        }),
    )
}

// =============================================================================
// Media Streams, Artifacts, Upload, WebVTT Captions & Terminal Ladder
// =============================================================================

#[derive(Debug, Deserialize)]
struct MediaItemQuery {
    #[serde(rename = "audioDevice", alias = "audio_device")]
    audio_device: Option<String>,
}

async fn api_media_item(Query(query): Query<MediaItemQuery>) -> Response {
    let audio_available = !matches!(
        query.audio_device.as_deref(),
        Some("absent" | "none" | "false" | "0")
    );
    let webvtt = "WEBVTT\n\n\
00:00:00.000 --> 00:00:02.000\n\
Welcome to the ID multiplatform media stream.\n\n\
00:00:02.000 --> 00:00:04.000\n\
Captions remain synchronized even without audio output.\n";
    let hash = blake3_hex(b"sample-id-video-webm");
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "kind": "video",
            "mediaRef": {
                "sort": "video",
                "mime": "video/webm",
                "size": 128_000,
                "hash": hash,
            },
            "audioAvailable": audio_available,
            "degradedToCaptions": !audio_available,
            "captionsFormat": "text/vtt",
            "webvtt": webvtt,
            "cues": [
                {
                    "startTicks": 0,
                    "endTicks": 2000,
                    "timescale": 1000,
                    "text": "Welcome to the ID multiplatform media stream."
                },
                {
                    "startTicks": 2000,
                    "endTicks": 4000,
                    "timescale": 1000,
                    "text": "Captions remain synchronized even without audio output."
                }
            ],
        }),
    )
}

#[derive(Debug, Deserialize)]
struct MediaStreamOpenRequest {
    #[serde(rename = "ceilingBytes", alias = "ceiling_bytes")]
    ceiling_bytes: Option<u64>,
    #[serde(rename = "initialCredit", alias = "initial_credit")]
    initial_credit: Option<usize>,
}

async fn api_media_stream_open(
    State(state): State<AppState>,
    Json(req): Json<MediaStreamOpenRequest>,
) -> Response {
    let vm = &state.default_home.routes_state().viewers_media;
    let seq = vm.next_stream_seq.fetch_add(1, Ordering::Relaxed) + 1;
    let stream_id = format!("ms-{seq}");
    let ceiling = req
        .ceiling_bytes
        .unwrap_or(MAX_MEDIA_BYTES)
        .min(MAX_MEDIA_BYTES);
    let credit = req.initial_credit.unwrap_or(64);
    let inner = MediaStream::new(
        MediaSort::Video,
        "video/webm",
        Some(640),
        Some(360),
        Some(4000),
        unix_now_ms(),
        credit,
    )
    .with_ceiling(ceiling);

    vm.media_streams
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(
            stream_id.clone(),
            MediaStreamRec {
                ceiling,
                credit,
                buffered_bytes: 0,
                ended: false,
                inner,
                raw_matches_buffered: true,
            },
        );

    json_nosniff(
        StatusCode::CREATED,
        json!({
            "ok": true,
            "streamId": stream_id,
            "ceiling": ceiling,
            "ceilingBytes": ceiling,
            "maxFrameBytes": MAX_STREAM_FRAME_BYTES,
            "credit": credit,
            "bufferedBytes": 0,
            "buffered_bytes": 0,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct MediaStreamPushRequest {
    #[serde(rename = "streamId", alias = "stream_id")]
    stream_id: Option<String>,
    initial_bytes: Option<u64>,
    #[serde(rename = "frameBase64", alias = "frame_b64")]
    frame_base64: Option<String>,
    #[serde(rename = "frameBytesLen", alias = "frame_bytes")]
    frame_bytes_len: Option<u64>,
    repeat: Option<usize>,
}

async fn api_media_stream_push(
    State(state): State<AppState>,
    Json(req): Json<MediaStreamPushRequest>,
) -> Response {
    let vm = &state.default_home.routes_state().viewers_media;
    let stream_id = req.stream_id.unwrap_or_else(|| "default-stream".to_owned());

    let decoded_frame: Option<Vec<u8>> = if let Some(b64) = req.frame_base64.as_deref() {
        match BASE64_STD.decode(b64.as_bytes()) {
            Ok(bytes) => Some(bytes),
            Err(_err) => {
                return json_nosniff(
                    StatusCode::BAD_REQUEST,
                    json!({ "ok": false, "error": "invalid_base64" }),
                );
            }
        }
    } else {
        None
    };

    let single_frame_len: u64 = if let Some(ref bytes) = decoded_frame {
        u64::try_from(bytes.len()).unwrap_or(u64::MAX)
    } else {
        req.frame_bytes_len.unwrap_or(0)
    };
    let repeat = req.repeat.unwrap_or(1).clamp(1, 100_000);

    let mut streams = vm
        .media_streams
        .write()
        .unwrap_or_else(PoisonError::into_inner);

    if let Some(init_bytes) = req.initial_bytes {
        streams.entry(stream_id.clone()).or_insert_with(|| {
            let ceiling = MAX_MEDIA_BYTES;
            let inner = MediaStream::new(
                MediaSort::Video,
                "video/webm",
                Some(640),
                Some(360),
                Some(4000),
                unix_now_ms(),
                100_000,
            )
            .with_ceiling(ceiling);
            MediaStreamRec {
                ceiling,
                credit: 100_000,
                buffered_bytes: init_bytes.min(ceiling),
                ended: false,
                inner,
                raw_matches_buffered: false,
            }
        });
    }

    let Some(stream) = streams.get_mut(&stream_id) else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "stream_not_found" }),
        );
    };

    if stream.ended {
        return json_nosniff(
            StatusCode::CONFLICT,
            json!({
                "ok": false,
                "error": "AlreadyEnded",
                "bufferedBytes": stream.buffered_bytes,
                "buffered_bytes": stream.buffered_bytes,
                "credit": stream.credit,
            }),
        );
    }

    let max_frame_u64 = u64::try_from(MAX_STREAM_FRAME_BYTES).unwrap_or(65_536);
    if single_frame_len > max_frame_u64 {
        return json_nosniff(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({
                "ok": false,
                "error": "FrameTooLarge",
                "size": single_frame_len,
                "max": MAX_STREAM_FRAME_BYTES,
                "bufferedBytes": stream.buffered_bytes,
                "buffered_bytes": stream.buffered_bytes,
                "credit": stream.credit,
            }),
        );
    }

    let repeat_u64 = u64::try_from(repeat).unwrap_or(1);
    let total_add = single_frame_len.saturating_mul(repeat_u64);
    let proposed = stream.buffered_bytes.saturating_add(total_add);
    if proposed > stream.ceiling {
        return json_nosniff(
            StatusCode::PAYLOAD_TOO_LARGE,
            json!({
                "ok": false,
                "error": "Oversize",
                "named": proposed,
                "max": stream.ceiling,
                "bufferedBytes": stream.buffered_bytes,
                "buffered_bytes": stream.buffered_bytes,
                "credit": stream.credit,
            }),
        );
    }

    if stream.credit < repeat {
        return json_nosniff(
            StatusCode::TOO_MANY_REQUESTS,
            json!({
                "ok": false,
                "error": "Backpressure",
                "bufferedBytes": stream.buffered_bytes,
                "buffered_bytes": stream.buffered_bytes,
                "credit": stream.credit,
            }),
        );
    }

    if let Some(ref frame_bytes) = decoded_frame
        && repeat == 1
        && stream.raw_matches_buffered
        && proposed <= 8 * 1024 * 1024
    {
        if stream.inner.push_frame(frame_bytes).is_err() {
            stream.raw_matches_buffered = false;
        }
    } else {
        stream.raw_matches_buffered = false;
    }

    stream.buffered_bytes = proposed;
    stream.credit = stream.credit.saturating_sub(repeat);

    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "bufferedBytes": stream.buffered_bytes,
            "buffered_bytes": stream.buffered_bytes,
            "credit": stream.credit,
        }),
    )
}

#[derive(Debug, Deserialize)]
struct MediaStreamIdRequest {
    #[serde(rename = "streamId", alias = "stream_id")]
    stream_id: String,
    reason: Option<String>,
}

async fn api_media_stream_finish(
    State(state): State<AppState>,
    Json(req): Json<MediaStreamIdRequest>,
) -> Response {
    let vm = &state.default_home.routes_state().viewers_media;
    let mut streams = vm
        .media_streams
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    let Some(stream) = streams.get_mut(&req.stream_id) else {
        return json_nosniff(
            StatusCode::CONFLICT,
            json!({ "ok": false, "error": "AlreadyEnded" }),
        );
    };
    if stream.ended {
        return json_nosniff(
            StatusCode::CONFLICT,
            json!({ "ok": false, "error": "AlreadyEnded" }),
        );
    }
    stream.ended = true;
    let size = stream.buffered_bytes;
    let hash = if stream.raw_matches_buffered {
        match stream.inner.finish_artifact() {
            Ok(media_ref) => media_ref.blob_hash().to_string(),
            Err(_err) => blake3_hex(format!("stream:{}:{size}", req.stream_id).as_bytes()),
        }
    } else {
        blake3_hex(format!("stream:{}:{size}", req.stream_id).as_bytes())
    };
    let artifact = json!({
        "streamId": req.stream_id,
        "size": size,
        "hash": hash,
    });
    vm.completed_artifacts
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .push(artifact.clone());

    json_nosniff(StatusCode::OK, json!({ "ok": true, "artifact": artifact }))
}

async fn api_media_stream_abort(
    State(state): State<AppState>,
    Json(req): Json<MediaStreamIdRequest>,
) -> Response {
    let vm = &state.default_home.routes_state().viewers_media;
    let mut streams = vm
        .media_streams
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    let Some(stream) = streams.get_mut(&req.stream_id) else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "stream_not_found" }),
        );
    };
    let reason = req.reason.as_deref().unwrap_or("aborted");
    let _ = stream.inner.finish_discarded(reason);
    stream.ended = true;
    stream.buffered_bytes = 0;
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "discarded": true,
            "bufferedBytes": 0,
            "buffered_bytes": 0,
        }),
    )
}

async fn api_media_artifacts(State(state): State<AppState>) -> Response {
    let vm = &state.default_home.routes_state().viewers_media;
    let artifacts = vm
        .completed_artifacts
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    json_nosniff(StatusCode::OK, json!({ "ok": true, "artifacts": artifacts }))
}

#[derive(Debug, Deserialize)]
struct MediaUploadRequest {
    claimed_mime: String,
    data_b64: String,
}

async fn api_media_upload(Json(req): Json<MediaUploadRequest>) -> Response {
    let Ok(raw) = BASE64_STD.decode(req.data_b64.as_bytes()) else {
        return json_nosniff(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            json!({
                "ok": false,
                "error": "mime_magic_mismatch",
                "claimed_mime": req.claimed_mime,
            }),
        );
    };
    if !image_magic_matches(&req.claimed_mime, &raw) {
        return json_nosniff(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            json!({
                "ok": false,
                "error": "mime_magic_mismatch",
                "claimed_mime": req.claimed_mime,
            }),
        );
    }
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "accepted": true,
            "mime": req.claimed_mime,
            "byte_length": raw.len(),
            "blake3": blake3_hex(&raw),
        }),
    )
}

#[derive(Debug, Deserialize)]
struct CaptionsQuery {
    viewer: Option<String>,
}

async fn api_media_captions(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<CaptionsQuery>,
) -> Response {
    let vm = &state.default_home.routes_state().viewers_media;
    let track = vm
        .captions
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&id)
        .cloned();
    let Some(track) = track else {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "transcript_unavailable" }),
        );
    };
    let actor = query.viewer.as_deref().map_or("alice", str::trim);
    let server_deny = Value::String("deny".to_owned());
    let decision = evaluate_read_authority(
        &track.owner,
        track.object_policy.as_ref(),
        None,
        Some(&server_deny),
        actor,
    );
    if !decision.allowed {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({ "ok": false, "error": "transcript_unavailable" }),
        );
    }
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/vtt; charset=utf-8"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        track.webvtt,
    )
        .into_response()
}

fn skip_csi(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    while let Some(&c) = chars.peek() {
        let code = c as u32;
        if (0x20..=0x3F).contains(&code) {
            let _ = chars.next();
            continue;
        }
        if (0x40..=0x7E).contains(&code) {
            let _ = chars.next();
        }
        break;
    }
}

fn skip_control_string(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, allow_bel: bool) {
    while let Some(c) = chars.next() {
        if allow_bel && c == '\x07' {
            break;
        }
        if c == '\u{009C}' {
            break;
        }
        if c == '\x1b' && chars.peek() == Some(&'\\') {
            let _ = chars.next();
            break;
        }
    }
}

/// Strip 7-bit ESC and 8-bit Unicode C1 control sequences (CSI, OSC, DCS, SOS,
/// PM, APC, nF/Fp/Fe/Fs, stray C1/ESC) while preserving all valid multi-byte UTF-8.
fn sanitize_terminal_caption(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.peek().copied() {
                Some('[') => {
                    let _ = chars.next();
                    skip_csi(&mut chars);
                }
                Some(']') => {
                    let _ = chars.next();
                    skip_control_string(&mut chars, true);
                }
                Some('P' | 'X' | '^' | '_') => {
                    let _ = chars.next();
                    skip_control_string(&mut chars, false);
                }
                Some(next) if (' '..='/').contains(&next) => {
                    while let Some(&ic) = chars.peek() {
                        if (' '..='/').contains(&ic) {
                            let _ = chars.next();
                        } else {
                            break;
                        }
                    }
                    if let Some(&fc) = chars.peek()
                        && ('0'..='~').contains(&fc)
                    {
                        let _ = chars.next();
                    }
                }
                Some(next) if ('0'..='~').contains(&next) => {
                    let _ = chars.next();
                }
                _ => {}
            },
            '\u{009B}' => skip_csi(&mut chars),
            '\u{009D}' => skip_control_string(&mut chars, true),
            '\u{0090}' | '\u{0098}' | '\u{009E}' | '\u{009F}' => {
                skip_control_string(&mut chars, false);
            }
            '\u{0080}'..='\u{009F}' | '\x7f' => {}
            c if c.is_control() && !c.is_whitespace() => {}
            _ => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Deserialize)]
struct TerminalLadderInput {
    guest_caption: Option<String>,
}

fn render_terminal_ladder_response(caption: Option<&str>) -> Response {
    let rendered_text = sanitize_terminal_caption(caption.unwrap_or(""));
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "ladder": ["kitty", "sixel", "halfblock", "ascii"],
            "halfblock_preview": "▀▄█▀▄█\n▄▀█▄▀█",
            "ascii_preview": "##..##\n..##..",
            "rendered_text": rendered_text,
        }),
    )
}

async fn api_media_terminal_ladder_get(Query(q): Query<TerminalLadderInput>) -> Response {
    render_terminal_ladder_response(q.guest_caption.as_deref())
}

async fn api_media_terminal_ladder_post(Json(req): Json<TerminalLadderInput>) -> Response {
    render_terminal_ladder_response(req.guest_caption.as_deref())
}

// =============================================================================
// Authoritative D4 `#13889` Binary IDBUNDLE v1 Encoder & Verify-Before-Merge
// =============================================================================

#[derive(Debug)]
pub(super) struct VerifiedBundle {
    pub(super) bundle_uri: String,
    pub(super) creator_identity: String,
    renewal_note: Option<String>,
    imported_digests: Vec<String>,
    dangling_mentions: Vec<Value>,
    ignored_noncritical_tags: Vec<u8>,
    /// Each carried object's entry kind and its verified bytes, in the
    /// manifest's order.
    pub(super) payloads: Vec<(u8, Vec<u8>)>,
}

struct BundleContentEntry {
    digest: [u8; 32],
    size: u64,
    kind: u8,
}

fn push_tlv(buf: &mut Vec<u8>, tag: u8, val: &[u8]) {
    buf.push(tag);
    let len = u32::try_from(val.len()).unwrap_or(0);
    buf.extend_from_slice(&len.to_be_bytes());
    buf.extend_from_slice(val);
}

pub(super) fn verify_idbundle_v1(buf: &[u8]) -> Result<VerifiedBundle, &'static str> {
    if buf.len() < 14 {
        return Err("truncated_header");
    }
    if &buf[0..8] != b"IDBUNDLE" {
        return Err("bad_magic");
    }
    let version = u16::from_be_bytes([buf[8], buf[9]]);
    if version != 1 {
        return Err("unknown_version");
    }
    let manifest_len = u32::from_be_bytes([buf[10], buf[11], buf[12], buf[13]]) as usize;
    if manifest_len > MAX_BUNDLE_MANIFEST_BYTES {
        return Err("manifest_too_large");
    }
    let manifest_end = 14usize.checked_add(manifest_len).ok_or("truncated_manifest")?;
    if manifest_end > buf.len() {
        return Err("truncated_manifest");
    }
    let manifest_body = &buf[14..manifest_end];

    let mut pos = 0usize;
    let mut last_tag: i16 = -1;
    let mut seen_tags = BTreeSet::new();
    let mut format_bytes: Option<&[u8]> = None;
    let mut creator_identity: Option<String> = None;
    let mut signing_key_raw: Option<[u8; 32]> = None;
    let mut created_at: Option<u64> = None;
    let mut expires_at: Option<u64> = None;
    let mut contents_bytes: Option<&[u8]> = None;
    let mut renewal_note: Option<String> = None;
    let mut ignored_noncritical_tags: Vec<u8> = Vec::new();

    while pos < manifest_body.len() {
        if pos + 5 > manifest_body.len() {
            return Err("truncated_manifest");
        }
        let tag = manifest_body[pos];
        let val_len = u32::from_be_bytes([
            manifest_body[pos + 1],
            manifest_body[pos + 2],
            manifest_body[pos + 3],
            manifest_body[pos + 4],
        ]) as usize;
        pos += 5;
        let val_end = pos.checked_add(val_len).ok_or("truncated_manifest")?;
        if val_end > manifest_body.len() {
            return Err("truncated_manifest");
        }
        let val = &manifest_body[pos..val_end];
        pos = val_end;

        if i16::from(tag) <= last_tag {
            return Err("records_not_ascending");
        }
        last_tag = i16::from(tag);
        seen_tags.insert(tag);

        match tag {
            0x01 => format_bytes = Some(val),
            0x02 => {
                let s = std::str::from_utf8(val).map_err(|_err| "bad_creator_identity")?;
                if s.is_empty() || s.bytes().any(|b| b < 0x20 || b == 0x7F) {
                    return Err("bad_creator_identity");
                }
                creator_identity = Some(s.to_owned());
            }
            0x03 => {
                if val.len() != 33 || val[0] != 0x01 {
                    return Err("bad_signing_key");
                }
                let arr: [u8; 32] = val[1..33].try_into().map_err(|_err| "bad_signing_key")?;
                signing_key_raw = Some(arr);
            }
            0x04 => {}
            0x05 => {
                if val.len() != 8 {
                    return Err("bad_time");
                }
                created_at = Some(u64::from_be_bytes([
                    val[0], val[1], val[2], val[3], val[4], val[5], val[6], val[7],
                ]));
            }
            0x06 => {
                if val.len() != 8 {
                    return Err("bad_time");
                }
                expires_at = Some(u64::from_be_bytes([
                    val[0], val[1], val[2], val[3], val[4], val[5], val[6], val[7],
                ]));
            }
            0x07 => contents_bytes = Some(val),
            0x08 => return Err("grants_reserved_slice_2"),
            0x09 => {
                let scope_s = std::str::from_utf8(val).map_err(|_err| "bad_scope")?;
                if !scope_s.starts_with("id://") {
                    return Err("bad_scope");
                }
            }
            t if t <= 0x7F => return Err("unknown_critical_tag"),
            0x81 => {
                if let Ok(note) = std::str::from_utf8(val) {
                    renewal_note = Some(note.to_owned());
                }
            }
            other => {
                ignored_noncritical_tags.push(other);
            }
        }
    }

    for req_tag in [0x01u8, 0x02, 0x03, 0x05, 0x07] {
        if !seen_tags.contains(&req_tag) {
            return Err("missing_required_field");
        }
    }
    if format_bytes != Some(b"id-bundle/1".as_slice()) {
        return Err("unknown_format");
    }
    let creator_identity = creator_identity.ok_or("missing_required_field")?;
    let pub32 = signing_key_raw.ok_or("bad_signing_key")?;
    let created = created_at.ok_or("bad_time")?;
    if let Some(exp) = expires_at
        && exp <= created
    {
        return Err("expiry_before_creation");
    }

    let cbuf = contents_bytes.ok_or("missing_required_field")?;
    if cbuf.len() < 4 {
        return Err("truncated_manifest");
    }
    let count = u32::from_be_bytes([cbuf[0], cbuf[1], cbuf[2], cbuf[3]]) as usize;
    if count == 0 {
        return Err("empty_contents");
    }
    if count > MAX_BUNDLE_ENTRIES {
        return Err("too_many_entries");
    }

    let mut cpos = 4usize;
    let mut entries = Vec::with_capacity(count);
    let mut prev_digest: Option<[u8; 32]> = None;
    for _ in 0..count {
        if cpos >= cbuf.len() {
            return Err("truncated_manifest");
        }
        let alg_len = usize::from(cbuf[cpos]);
        cpos += 1;
        if cpos + alg_len + 1 > cbuf.len() {
            return Err("truncated_manifest");
        }
        let alg = &cbuf[cpos..cpos + alg_len];
        cpos += alg_len;
        if alg != b"raw-blake3-256" {
            return Err("unsupported_hash_alg");
        }
        let dig_len = usize::from(cbuf[cpos]);
        cpos += 1;
        if dig_len != 32 || cpos + 32 + 8 + 1 > cbuf.len() {
            return Err("truncated_manifest");
        }
        let digest: [u8; 32] = cbuf[cpos..cpos + 32]
            .try_into()
            .map_err(|_err| "truncated_manifest")?;
        cpos += 32;
        if let Some(prev) = prev_digest
            && digest <= prev
        {
            return Err("contents_not_ascending");
        }
        prev_digest = Some(digest);

        let size = u64::from_be_bytes([
            cbuf[cpos],
            cbuf[cpos + 1],
            cbuf[cpos + 2],
            cbuf[cpos + 3],
            cbuf[cpos + 4],
            cbuf[cpos + 5],
            cbuf[cpos + 6],
            cbuf[cpos + 7],
        ]);
        cpos += 8;
        if size == 0 || size > MAX_BUNDLE_OBJECT_BYTES {
            return Err("bad_object_size");
        }
        let kind = cbuf[cpos];
        cpos += 1;
        if !(1..=4).contains(&kind) {
            return Err("bad_object_kind");
        }
        entries.push(BundleContentEntry { digest, size, kind });
    }
    if cpos != cbuf.len() {
        return Err("truncated_manifest");
    }

    // Step 4: Ed25519 signature over b"id-bundle/1\0manifest\0" || manifest_body
    let sig_end = manifest_end.checked_add(65).ok_or("truncated_signature")?;
    if sig_end > buf.len() {
        return Err("truncated_signature");
    }
    if buf[manifest_end] != 0x01 {
        return Err("unknown_signature_alg");
    }
    let sig_bytes: [u8; 64] = buf[manifest_end + 1..sig_end]
        .try_into()
        .map_err(|_err| "truncated_signature")?;
    let vk = VerifyingKey::from_bytes(&pub32).map_err(|_err| "bad_signing_key")?;
    let sig = Signature::from_bytes(&sig_bytes);
    let mut signing_input = Vec::with_capacity(BUNDLE_SIGNING_PREFIX.len() + manifest_body.len());
    signing_input.extend_from_slice(BUNDLE_SIGNING_PREFIX);
    signing_input.extend_from_slice(manifest_body);
    if vk.verify_strict(&signing_input, &sig).is_err() {
        return Err("bad_signature");
    }

    // Step 5: Object payloads verified by BLAKE3-256
    let mut obj_pos = sig_end;
    let mut verified_payloads: Vec<(&BundleContentEntry, &[u8])> = Vec::with_capacity(entries.len());
    let mut present_digests = BTreeSet::new();
    let mut imported_digests = Vec::with_capacity(entries.len());

    for entry in &entries {
        let len_usize = usize::try_from(entry.size).map_err(|_err| "truncated_objects")?;
        let next_pos = obj_pos.checked_add(len_usize).ok_or("truncated_objects")?;
        if next_pos > buf.len() {
            return Err("truncated_objects");
        }
        let payload = &buf[obj_pos..next_pos];
        obj_pos = next_pos;
        if blake3_bytes(payload) != entry.digest {
            return Err("digest_mismatch");
        }
        let dig_hex = hex_encode(&entry.digest);
        present_digests.insert(dig_hex.clone());
        present_digests.insert(format!("raw-blake3-256.{dig_hex}"));
        imported_digests.push(dig_hex);
        verified_payloads.push((entry, payload));
    }

    // Step 6: Exact EOF
    if obj_pos != buf.len() {
        return Err("trailing_bytes");
    }

    // Step 7: Non-fatal dangling mention scan on kind == 2 JSON entries
    let mut dangling_mentions = Vec::new();
    let payloads: Vec<(u8, Vec<u8>)> = verified_payloads
        .iter()
        .map(|(entry, payload)| (entry.kind, payload.to_vec()))
        .collect();
    for (entry, payload) in verified_payloads {
        if entry.kind == 2
            && let Ok(val) = serde_json::from_slice::<Value>(payload)
            && val.get("verb").and_then(Value::as_str) == Some("mention")
            && let Some(target) = val.get("target").and_then(Value::as_str)
        {
            let bare = target
                .rsplit("raw-blake3-256.")
                .next()
                .unwrap_or(target);
            if !present_digests.contains(target) && !present_digests.contains(bare) {
                dangling_mentions.push(json!({
                    "target": target,
                    "status": "dangling, resolve later",
                }));
            }
        }
    }

    let manifest_digest = blake3_hex(manifest_body);
    let bundle_uri = format!("id://any/graph/v2/obj/raw-blake3-256.{manifest_digest}");
    Ok(VerifiedBundle {
        bundle_uri,
        creator_identity,
        renewal_note,
        imported_digests,
        dangling_mentions,
        ignored_noncritical_tags,
        payloads,
    })
}

pub(super) struct PackedBundle {
    pub(super) bytes: Vec<u8>,
    pub(super) bundle_uri: String,
    pub(super) manifest_digest: String,
    pub(super) object_digests: Vec<String>,
}

pub(super) fn pack_idbundle_v1(
    signing_key: &SigningKey,
    creator_identity: &str,
    created_at: u64,
    objects: &[(u8, Vec<u8>)],
    extra_tlvs: &[(u8, Vec<u8>)],
) -> Result<PackedBundle, &'static str> {
    if objects.is_empty() {
        return Err("empty_contents");
    }
    if objects.len() > MAX_BUNDLE_ENTRIES {
        return Err("too_many_entries");
    }

    // Deduplicate & sort strictly ascending by 32-byte BLAKE3 digest.
    let mut by_digest: BTreeMap<[u8; 32], (u8, Vec<u8>)> = BTreeMap::new();
    for (kind, payload) in objects {
        if payload.is_empty() {
            return Err("bad_object_size");
        }
        let k = if (1..=4).contains(kind) { *kind } else { 1 };
        let dig = blake3_bytes(payload);
        by_digest.insert(dig, (k, payload.clone()));
    }

    let mut contents = Vec::new();
    let count_u32 = u32::try_from(by_digest.len()).unwrap_or(0);
    contents.extend_from_slice(&count_u32.to_be_bytes());
    let mut object_digests = Vec::with_capacity(by_digest.len());
    for (digest, (kind, payload)) in &by_digest {
        let alg = b"raw-blake3-256";
        contents.push(u8::try_from(alg.len()).unwrap_or(14));
        contents.extend_from_slice(alg);
        contents.push(32);
        contents.extend_from_slice(digest);
        let size = u64::try_from(payload.len()).unwrap_or(0);
        contents.extend_from_slice(&size.to_be_bytes());
        contents.push(*kind);
        object_digests.push(hex_encode(digest));
    }

    let mut pub_tlv = Vec::with_capacity(33);
    pub_tlv.push(0x01);
    pub_tlv.extend_from_slice(signing_key.verifying_key().as_bytes());

    let mut tlv_map: BTreeMap<u8, Vec<u8>> = BTreeMap::new();
    tlv_map.insert(0x01, b"id-bundle/1".to_vec());
    tlv_map.insert(0x02, creator_identity.as_bytes().to_vec());
    tlv_map.insert(0x03, pub_tlv);
    tlv_map.insert(0x05, created_at.to_be_bytes().to_vec());
    tlv_map.insert(0x07, contents);
    for (tag, val) in extra_tlvs {
        if matches!(tag, 0x01 | 0x02 | 0x03 | 0x05 | 0x07) {
            return Err("reserved_core_tlv_tag");
        }
        tlv_map.insert(*tag, val.clone());
    }

    let mut manifest_body = Vec::new();
    for (tag, val) in &tlv_map {
        push_tlv(&mut manifest_body, *tag, val);
    }

    let mut signing_input = Vec::with_capacity(BUNDLE_SIGNING_PREFIX.len() + manifest_body.len());
    signing_input.extend_from_slice(BUNDLE_SIGNING_PREFIX);
    signing_input.extend_from_slice(&manifest_body);
    let sig = signing_key.sign(&signing_input);

    let mut bundle = Vec::with_capacity(14 + manifest_body.len() + 65 + 256);
    bundle.extend_from_slice(b"IDBUNDLE");
    bundle.extend_from_slice(&1u16.to_be_bytes());
    let mlen = u32::try_from(manifest_body.len()).unwrap_or(0);
    bundle.extend_from_slice(&mlen.to_be_bytes());
    bundle.extend_from_slice(&manifest_body);
    bundle.push(0x01);
    bundle.extend_from_slice(&sig.to_bytes());
    for (_, payload) in by_digest.values() {
        bundle.extend_from_slice(payload);
    }

    let manifest_digest = blake3_hex(&manifest_body);
    let bundle_uri = format!("id://any/graph/v2/obj/raw-blake3-256.{manifest_digest}");
    Ok(PackedBundle {
        bytes: bundle,
        bundle_uri,
        manifest_digest,
        object_digests,
    })
}

#[derive(Debug, Deserialize)]
struct BundleScopeQuery {
    scope: Option<String>,
}

async fn api_bundle_store(
    State(state): State<AppState>,
    Query(query): Query<BundleScopeQuery>,
) -> Response {
    let scope = query.scope.unwrap_or_else(|| "default".to_owned());
    let vm = &state.default_home.routes_state().viewers_media;
    let digests: Vec<String> = vm
        .bundle_stores
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&scope)
        .map(|s| s.iter().cloned().collect())
        .unwrap_or_default();
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "scope": scope,
            "count": digests.len(),
            "digests": digests,
        }),
    )
}

async fn api_bundle_import(
    State(state): State<AppState>,
    Query(query): Query<BundleScopeQuery>,
    raw: Bytes,
) -> Response {
    let scope = query.scope.unwrap_or_else(|| "default".to_owned());
    let vm = &state.default_home.routes_state().viewers_media;
    match verify_idbundle_v1(&raw) {
        Ok(verified) => {
            let mut stores = vm
                .bundle_stores
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            let entry = stores.entry(scope).or_default();
            for dig in &verified.imported_digests {
                entry.insert(dig.clone());
            }
            let store_count = entry.len();
            json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "bundleId": verified.bundle_uri,
                    "creatorIdentity": verified.creator_identity,
                    "renewalNote": verified.renewal_note,
                    "importedCount": verified.imported_digests.len(),
                    "storeCount": store_count,
                }),
            )
        }
        Err(code) => {
            let store_count = vm
                .bundle_stores
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&scope)
                .map_or(0, BTreeSet::len);
            json_nosniff(
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({
                    "ok": false,
                    "error": code,
                    "storeCount": store_count,
                    "imported_count": 0,
                }),
            )
        }
    }
}

#[derive(Debug, Deserialize)]
struct PackObjectInput {
    kind: Option<u8>,
    payload_b64: Option<String>,
    payload_json: Option<Value>,
    payload_utf8: Option<String>,
}

#[derive(Debug, Deserialize)]
struct PackExtraTlvInput {
    tag: u8,
    value_b64: Option<String>,
    value_utf8: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IdBundlePackRequest {
    creator_identity: Option<String>,
    created_at: Option<u64>,
    objects: Option<Vec<PackObjectInput>>,
    extra_tlvs: Option<Vec<PackExtraTlvInput>>,
}

async fn api_idbundle_pack(
    State(state): State<AppState>,
    Json(req): Json<IdBundlePackRequest>,
) -> Response {
    let raw_objs = req.objects.unwrap_or_default();
    if raw_objs.is_empty() {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "empty_contents" }),
        );
    }
    let mut objects = Vec::with_capacity(raw_objs.len());
    for obj in raw_objs {
        let kind = obj.kind.unwrap_or(1);
        let bytes = if let Some(b64) = obj.payload_b64 {
            match BASE64_STD.decode(b64.as_bytes()) {
                Ok(b) => b,
                Err(_err) => {
                    return json_nosniff(
                        StatusCode::BAD_REQUEST,
                        json!({ "ok": false, "error": "invalid_base64" }),
                    );
                }
            }
        } else if let Some(val) = obj.payload_json {
            serde_json::to_vec(&val).unwrap_or_default()
        } else if let Some(s) = obj.payload_utf8 {
            s.into_bytes()
        } else {
            Vec::new()
        };
        objects.push((kind, bytes));
    }

    let mut extra_tlvs = Vec::new();
    for tlv in req.extra_tlvs.unwrap_or_default() {
        let val = if let Some(b64) = tlv.value_b64 {
            match BASE64_STD.decode(b64.as_bytes()) {
                Ok(b) => b,
                Err(_err) => {
                    return json_nosniff(
                        StatusCode::BAD_REQUEST,
                        json!({ "ok": false, "error": "invalid_base64" }),
                    );
                }
            }
        } else if let Some(s) = tlv.value_utf8 {
            s.into_bytes()
        } else {
            Vec::new()
        };
        extra_tlvs.push((tlv.tag, val));
    }

    let creator = req
        .creator_identity
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("did:id:local");
    let created_at = req.created_at.unwrap_or_else(unix_now_ms);
    let key = state.default_home.carrier_signing_key();
    match pack_idbundle_v1(key, creator, created_at, &objects, &extra_tlvs) {
        Ok(packed) => json_nosniff(
            StatusCode::OK,
            json!({
                "ok": true,
                "bundle_b64": BASE64_STD.encode(&packed.bytes),
                "bundle_uri": packed.bundle_uri,
                "manifest_digest": packed.manifest_digest,
                "object_count": packed.object_digests.len(),
                "object_digests": packed.object_digests,
            }),
        ),
        Err(code) => json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": code }),
        ),
    }
}

#[derive(Debug, Deserialize)]
struct IdBundleImportJson {
    bundle_b64: String,
    peer_store_id: Option<String>,
}

async fn api_idbundle_import(State(state): State<AppState>, raw: Bytes) -> Response {
    let (bundle_bytes, peer_store_id) =
        if let Ok(req) = serde_json::from_slice::<IdBundleImportJson>(&raw) {
            let Ok(decoded) = BASE64_STD.decode(req.bundle_b64.as_bytes()) else {
                return json_nosniff(
                    StatusCode::BAD_REQUEST,
                    json!({ "ok": false, "error": "invalid_base64", "imported_count": 0 }),
                );
            };
            (decoded, req.peer_store_id)
        } else {
            (raw.to_vec(), None)
        };

    let vm = &state.default_home.routes_state().viewers_media;
    match verify_idbundle_v1(&bundle_bytes) {
        Ok(verified) => {
            let peer_total = if let Some(ref peer_id) = peer_store_id {
                let mut stores = vm
                    .peer_stores
                    .write()
                    .unwrap_or_else(PoisonError::into_inner);
                let set = stores.entry(peer_id.clone()).or_default();
                for dig in &verified.imported_digests {
                    set.insert(dig.clone());
                }
                Some(set.len())
            } else {
                None
            };
            let mut body = json!({
                "ok": true,
                "imported_count": verified.imported_digests.len(),
                "imported_digests": verified.imported_digests,
                "bundle_uri": verified.bundle_uri,
                "dangling_mentions": verified.dangling_mentions,
                "ignored_noncritical_tags": verified.ignored_noncritical_tags,
                "recipient_bound_grants": true,
            });
            if let Some(peer_id) = peer_store_id
                && let Some(obj) = body.as_object_mut()
            {
                obj.insert("peer_store_id".to_owned(), Value::String(peer_id));
                if let Some(total) = peer_total {
                    obj.insert("peer_store_total".to_owned(), json!(total));
                }
            }
            json_nosniff(StatusCode::OK, body)
        }
        Err(code) => json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({
                "ok": false,
                "error": code,
                "imported_count": 0,
            }),
        ),
    }
}

#[derive(Debug, Deserialize)]
struct PeerStoreQuery {
    peer_store_id: Option<String>,
}

async fn api_idbundle_peer_store(
    State(state): State<AppState>,
    Query(query): Query<PeerStoreQuery>,
) -> Response {
    let peer_id = query.peer_store_id.unwrap_or_else(|| "default".to_owned());
    let vm = &state.default_home.routes_state().viewers_media;
    let digests: Vec<String> = vm
        .peer_stores
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&peer_id)
        .map(|s| s.iter().cloned().collect())
        .unwrap_or_default();
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "peer_store_id": peer_id,
            "digests": digests,
            "count": digests.len(),
        }),
    )
}

// =============================================================================
// HTML Viewer (`GET /apps/html-viewer`, `GET /apps/html-viewer/embed`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct HtmlViewerQuery {
    doc: Option<String>,
}

fn sanitize_viewer_href(raw: &str) -> (String, bool) {
    if is_safe_viewer_url(raw) {
        (raw.to_owned(), false)
    } else {
        ("#blocked-unsafe-url".to_owned(), true)
    }
}

async fn html_viewer_page(Query(query): Query<HtmlViewerQuery>) -> Response {
    let body_html = if query.doc.as_deref() == Some("xss") {
        let hostile_links = [
            ("JS Scheme Link", "javascript:window.__xss=1"),
            ("VBScript Link", "vbscript:msgbox(1)"),
            ("Data HTML Link", "data:text/html,<script>window.__xss=2</script>"),
            ("Protocol Relative Link", "//evil.invalid/phish"),
            ("Backslash Relative Link", "/\\evil.invalid/phish"),
        ];
        let mut links_html = String::new();
        for (label, raw_href) in hostile_links {
            let (safe_href, sanitized) = sanitize_viewer_href(raw_href);
            let san_attr = if sanitized {
                " data-sanitized-url=\"true\""
            } else {
                ""
            };
            let _ = writeln!(
                links_html,
                "      <li><a href=\"{}\"{san_attr}>{}</a></li>",
                html_escape(&safe_href),
                html_escape(label),
            );
        }
        format!(
            "<article>\n\
      <h2>Sanitized Untrusted Document</h2>\n\
      <ul>\n\
{links_html}      </ul>\n\
      <button id=\"bad-btn\" type=\"button\">Sanitized Button</button>\n\
    </article>"
        )
    } else {
        "<article>\n\
      <h2>Clean Article</h2>\n\
      <p>Semantic sanitized web content with safe navigation to <a href=\"/apps/docs-viewer\">Docs</a>.</p>\n\
    </article>"
            .to_owned()
    };

    let html = format!(
        "<!doctype html>\n\
<html lang=\"en\">\n\
<head>\n\
  <meta charset=\"utf-8\">\n\
  <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
  <title>ID HTML Viewer</title>\n\
</head>\n\
<body>\n\
  <header><h1>ID HTML Viewer</h1></header>\n\
  <nav aria-label=\"HTML Viewer Navigation\">\n\
    <a href=\"/apps/html-viewer?doc=clean\">Clean</a>\n\
    <a href=\"/apps/docs-viewer\">Docs</a>\n\
  </nav>\n\
  <main id=\"viewer-root\">\n\
    {body_html}\n\
  </main>\n\
</body>\n\
</html>\n"
    );
    html_nosniff(StatusCode::OK, html)
}

async fn html_viewer_embed_page() -> Response {
    let html = "<!doctype html>\n\
<html lang=\"en\">\n\
<head>\n\
  <meta charset=\"utf-8\">\n\
  <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n\
  <title>ID HTML Viewer — Embedded WASM</title>\n\
</head>\n\
<body>\n\
  <header><h1>ID HTML Viewer (Embedded WASM)</h1></header>\n\
  <main>\n\
    <roc-wasm-app app=\"html-viewer\" src=\"/static/html-viewer-web.wasm\" mode=\"embed\"><noscript>Semantic fallback for embedded HTML viewer widget.</noscript></roc-wasm-app>\n\
  </main>\n\
</body>\n\
</html>\n"
        .to_owned();
    html_nosniff(StatusCode::OK, html)
}

// =============================================================================
// Strict D1 URI Parser (`POST /api/d1/parse`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct D1ParseRequest {
    uri: String,
    #[serde(default)]
    from_qr: bool,
}

fn is_lower_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

async fn api_d1_parse(Json(req): Json<D1ParseRequest>) -> Response {
    let raw = req.uri.as_str();
    if raw.contains('?') {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "undeclared_query_parameter" }),
        );
    }
    if raw.contains('%') || raw.contains("/./") || raw.contains("/../") {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "noncanonical_spelling" }),
        );
    }
    if let Some(after) = raw.split("/bytes/").nth(1)
        && after.starts_with('0')
        && after.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
    {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "noncanonical_spelling" }),
        );
    }
    if !req.from_qr && raw.bytes().any(|b| b.is_ascii_uppercase()) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "noncanonical_spelling" }),
        );
    }

    let lowered = raw.to_ascii_lowercase();
    if let Some(dig) = lowered.strip_prefix("id://any/graph/v2/obj/raw-blake3-256.")
        && is_lower_hex64(dig)
    {
        return json_nosniff(
            StatusCode::OK,
            json!({
                "ok": true,
                "kind": "obj",
                "canonical": lowered,
                "qrForm": lowered.to_ascii_uppercase(),
                "digest": dig,
                "length": lowered.len(),
            }),
        );
    }
    if let Some(rest) = lowered.strip_prefix("id://any/graph/v2/head/raw-blake3-256.")
        && let Some((head_dig, at_dig)) = rest.split_once("/at/raw-blake3-256.")
        && is_lower_hex64(head_dig)
        && is_lower_hex64(at_dig)
    {
        return json_nosniff(
            StatusCode::OK,
            json!({
                "ok": true,
                "kind": "head",
                "canonical": lowered,
                "qrForm": lowered.to_ascii_uppercase(),
                "digest": head_dig,
                "atDigest": at_dig,
                "length": lowered.len(),
            }),
        );
    }

    json_nosniff(
        StatusCode::BAD_REQUEST,
        json!({ "ok": false, "error": "noncanonical_spelling" }),
    )
}

// =============================================================================
// Store-and-Forward Transport Revoke / Receive
// =============================================================================

#[derive(Debug, Deserialize)]
struct TransportRevokeRequest {
    cap_token: String,
}

async fn api_transport_revoke(
    State(state): State<AppState>,
    Json(req): Json<TransportRevokeRequest>,
) -> Response {
    if let Err(err) = state.default_home.revoke_cap(req.cap_token.clone()).await {
        tracing::error!(error = %err, "failed to persist capability revocation");
        return json_nosniff(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "ok": false, "error": "persistence_failed" }),
        );
    }
    json_nosniff(
        StatusCode::OK,
        json!({ "ok": true, "revoked": req.cap_token }),
    )
}

#[derive(Debug, Deserialize)]
struct TransportReceiveRequest {
    envelope_id: String,
}

async fn api_transport_receive(
    State(state): State<AppState>,
    Json(req): Json<TransportReceiveRequest>,
) -> Response {
    let vm = &state.default_home.routes_state().viewers_media;
    let env = vm
        .transport_envelopes
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&req.envelope_id)
        .cloned();
    let Some(env) = env else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "envelope_not_found" }),
        );
    };
    if !env.cap_token.is_empty() && state.default_home.is_cap_revoked(&env.cap_token) {
        return json_nosniff(
            StatusCode::FORBIDDEN,
            json!({
                "ok": false,
                "error": "capability_revoked_at_receipt",
                "envelope_id": env.id,
            }),
        );
    }
    json_nosniff(
        StatusCode::OK,
        json!({
            "ok": true,
            "delivered": true,
            "envelope_id": env.id,
            "send_adapter": env.send_adapter,
            "recv_adapter": env.recv_adapter,
            "routed_to": env.reply_route,
            "authenticated_sender": env.authenticated_sender,
        }),
    )
}

// =============================================================================
// Real Disk-Compiled Web ABI v1 `.wasm` Asset Delivery
// =============================================================================

fn is_valid_wasm_app_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 64
        && !slug.contains("..")
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn read_valid_wasm_file(path: &std::path::Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    bytes
        .starts_with(&[0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00])
        .then_some(bytes)
}

fn find_disk_web_wasm(app: &str) -> Option<Vec<u8>> {
    // If `ID_APPS_DIR` is explicitly set (non-empty), search ONLY inside it
    // (canonicalized confinement) and fail closed with 404 when missing.
    if let Some(dir) = std::env::var_os("ID_APPS_DIR").filter(|v| !v.is_empty()) {
        let base = PathBuf::from(dir);
        let base_real = std::fs::canonicalize(&base).ok()?;
        let scoped = [
            base_real.join(app).join("web").join(format!("{app}-web.wasm")),
            base_real.join(format!("{app}-web.wasm")),
        ];
        for cand in scoped {
            if let Ok(cand_real) = std::fs::canonicalize(&cand)
                && cand_real.starts_with(&base_real)
                && cand_real.is_file()
                && let Some(bytes) = read_valid_wasm_file(&cand_real)
            {
                return Some(bytes);
            }
        }
        return None;
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    let filename = format!("{app}-web.wasm");

    // 1. Relative to current working directory (repo root or `pkgs/id`)
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(
            cwd.join("pkgs")
                .join("id")
                .join("apps")
                .join(app)
                .join("web")
                .join(&filename),
        );
        candidates.push(cwd.join("apps").join(app).join("web").join(&filename));
        candidates.push(
            cwd.join("pkgs")
                .join("id")
                .join("examples")
                .join("roc-web-wasm")
                .join("web")
                .join("apps")
                .join(&filename),
        );
        candidates.push(
            cwd.join("examples")
                .join("roc-web-wasm")
                .join("web")
                .join("apps")
                .join(&filename),
        );
    }

    // 2. Relative to current executable ancestors (works when `id serve` runs from `/tmp/...`)
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1).take(5) {
            candidates.push(ancestor.join("apps").join(app).join("web").join(&filename));
            candidates.push(
                ancestor
                    .join("pkgs")
                    .join("id")
                    .join("apps")
                    .join(app)
                    .join("web")
                    .join(&filename),
            );
            candidates.push(
                ancestor
                    .join("examples")
                    .join("roc-web-wasm")
                    .join("web")
                    .join("apps")
                    .join(&filename),
            );
        }
    }

    // 3. Compile-time `CARGO_MANIFEST_DIR` fallback (`.../pkgs/id/crates/id-web` -> `.../pkgs/id`)
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(pkgs_id_dir) = manifest_dir.parent().and_then(|p| p.parent()) {
        candidates.push(
            pkgs_id_dir
                .join("apps")
                .join(app)
                .join("web")
                .join(&filename),
        );
        candidates.push(
            pkgs_id_dir
                .join("examples")
                .join("roc-web-wasm")
                .join("web")
                .join("apps")
                .join(&filename),
        );
    }

    for path in candidates {
        if let Some(bytes) = read_valid_wasm_file(&path) {
            return Some(bytes);
        }
    }
    None
}

fn serve_web_wasm_file(file: &str) -> Response {
    let Some(raw_app) = file.strip_suffix("-web.wasm") else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "not_found" }),
        );
    };
    if !is_valid_wasm_app_slug(raw_app) {
        return json_nosniff(
            StatusCode::BAD_REQUEST,
            json!({ "ok": false, "error": "invalid_wasm_slug" }),
        );
    }
    let Some(bytes) = find_disk_web_wasm(raw_app) else {
        return json_nosniff(
            StatusCode::NOT_FOUND,
            json!({ "ok": false, "error": "wasm_not_found" }),
        );
    };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/wasm"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response()
}

async fn static_wasm_file_handler(Path(file): Path<String>) -> Response {
    serve_web_wasm_file(&file)
}

async fn apps_wasm_file_handler(Path(file): Path<String>) -> Response {
    serve_web_wasm_file(&file)
}
