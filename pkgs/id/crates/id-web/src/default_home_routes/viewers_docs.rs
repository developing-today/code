//! Docs, Books, deterministic PDF 1.4, genuine EPUB (ZIP + OCF + OPF +
//! EPUB3 Nav / EPUB2 NCX / spine fallback) parser, and Decks slide viewer routes.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::io::Read as _;

use axum::extract::Query;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use flate2::Crc;
use flate2::read::DeflateDecoder;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::templates::html_escape;

use super::apps_common::{html_nosniff, json_nosniff};

/// Maximum compressed EPUB archive size accepted by `POST /api/docs/parse` (8 MiB).
const MAX_EPUB_ZIP_BYTES: usize = 8 * 1024 * 1024;
/// Maximum number of ZIP Central Directory entries accepted per EPUB archive.
const MAX_EPUB_ENTRIES: usize = 512;
/// Maximum uncompressed size of any single EPUB entry (2 MiB).
const MAX_EPUB_ENTRY_UNCOMPRESSED: usize = 2 * 1024 * 1024;
/// Maximum aggregate uncompressed bytes across all entries in an EPUB (8 MiB).
const MAX_EPUB_TOTAL_UNCOMPRESSED: usize = 8 * 1024 * 1024;
/// Maximum permitted deflate expansion ratio for entries larger than 64 KiB.
const MAX_EPUB_DEFLATE_RATIO: u64 = 100;
/// Threshold above which deflate expansion ratio is checked against zip bombs.
const EPUB_RATIO_CHECK_THRESHOLD: usize = 65_536;

/// Build the Docs, PDF, EPUB, and Decks viewer Axum router.
pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/apps/docs-viewer", get(docs_viewer_page))
        .route("/api/docs/pdf", post(api_docs_pdf))
        .route("/api/docs/parse", post(api_docs_parse))
        .route("/apps/decks", get(decks_viewer_page))
        .route("/api/decks/slide", get(api_decks_slide))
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
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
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
                        let Some(&nd @ b'0'..=b'7') = bytes.get(i) else {
                            break;
                        };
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
            let Some((lit, next)) = parse_pdf_literal_string(stream, i) else {
                break;
            };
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
                while stream
                    .get(i)
                    .is_some_and(|&c| !is_pdf_ws(c) && !is_pdf_delim(c))
                {
                    i += 1;
                }
            }
            if !in_array {
                (lit_pending, arr_pending) = (None, None);
            }
        } else {
            let start = i;
            while stream
                .get(i)
                .is_some_and(|&c| !is_pdf_ws(c) && !is_pdf_delim(c))
            {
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
    while let Some(rel) = raw
        .get(cursor..)
        .and_then(|r| r.windows(6).position(|w| w == b"stream"))
    {
        let (pos, after_kw) = (cursor + rel, cursor + rel + 6);
        let boundary_ok =
            pos == 0 || raw.get(pos - 1).is_some_and(|&p| is_pdf_ws(p) || p == b'>');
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
        let Some(end_rel) = raw
            .get(start..)
            .and_then(|t| t.windows(9).position(|w| w == b"endstream"))
        else {
            break;
        };
        if let Some(slice) = raw.get(start..start + end_rel) {
            extract_pdf_stream_texts(slice, &mut extracted);
        }
        cursor = start + end_rel + 9;
    }
    extracted
}

// =============================================================================
// Genuine Pure-Rust EPUB Parser (ZIP EOCD/CD/Local + OCF + OPF + Nav/NCX/Spine)
// =============================================================================

fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let b = buf.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let b = buf.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn is_safe_zip_entry_name(name: &str) -> bool {
    if name.is_empty()
        || name.starts_with('/')
        || name.contains('\\')
        || name.bytes().any(|b| b == 0)
    {
        return false;
    }
    !name.split('/').any(|seg| seg == "..")
}

/// Read and verify all entries from a ZIP archive (Stored method 0 and Deflate
/// method 8) with zip-bomb caps and IEEE CRC-32 verification.
fn read_zip_archive(raw: &[u8]) -> Result<BTreeMap<String, (u16, Vec<u8>)>, &'static str> {
    if raw.len() < 22 || !raw.starts_with(b"PK\x03\x04") {
        return Err("missing_zip_header_or_truncated");
    }
    if raw.len() > MAX_EPUB_ZIP_BYTES {
        return Err("epub_archive_too_large");
    }

    // Locate End of Central Directory (EOCD) scanning backward within max 64 KiB comment.
    let min_eocd = raw.len().saturating_sub(22 + 65_535);
    let mut eocd_pos: Option<usize> = None;
    let mut scan = raw.len() - 22;
    loop {
        if raw.get(scan..scan + 4) == Some(b"PK\x05\x06")
            && let Some(comment_len) = read_u16_le(raw, scan + 20)
            && usize::from(comment_len) == raw.len() - (scan + 22)
        {
            eocd_pos = Some(scan);
            break;
        }
        if scan <= min_eocd {
            break;
        }
        scan -= 1;
    }
    let eocd = eocd_pos.ok_or("missing_zip_eocd")?;

    let disk_num = read_u16_le(raw, eocd + 4).ok_or("corrupt_zip_eocd")?;
    let cd_disk = read_u16_le(raw, eocd + 6).ok_or("corrupt_zip_eocd")?;
    let disk_entries = read_u16_le(raw, eocd + 8).ok_or("corrupt_zip_eocd")?;
    let entry_count = read_u16_le(raw, eocd + 10).ok_or("corrupt_zip_eocd")?;
    let cd_size = read_u32_le(raw, eocd + 12).ok_or("corrupt_zip_eocd")? as usize;
    let cd_offset = read_u32_le(raw, eocd + 16).ok_or("corrupt_zip_eocd")? as usize;

    if disk_num != 0 || cd_disk != 0 || disk_entries != entry_count {
        return Err("multidisk_zip_unsupported");
    }
    if usize::from(entry_count) > MAX_EPUB_ENTRIES {
        return Err("too_many_zip_entries");
    }
    let cd_end = cd_offset
        .checked_add(cd_size)
        .ok_or("corrupt_central_directory")?;
    if cd_end > eocd {
        return Err("corrupt_central_directory");
    }

    let mut entries: BTreeMap<String, (u16, Vec<u8>)> = BTreeMap::new();
    let mut cd_pos = cd_offset;
    let mut total_uncomp: usize = 0;

    for _ in 0..usize::from(entry_count) {
        let header_end = cd_pos
            .checked_add(46)
            .ok_or("truncated_central_directory")?;
        if header_end > cd_end || raw.get(cd_pos..cd_pos + 4) != Some(b"PK\x01\x02") {
            return Err("corrupt_central_directory_entry");
        }
        let flags = read_u16_le(raw, cd_pos + 8).ok_or("corrupt_central_directory_entry")?;
        if flags & 0x0001 != 0 {
            return Err("encrypted_zip_unsupported");
        }
        let method = read_u16_le(raw, cd_pos + 10).ok_or("corrupt_central_directory_entry")?;
        let crc_expected =
            read_u32_le(raw, cd_pos + 16).ok_or("corrupt_central_directory_entry")?;
        let comp_size =
            read_u32_le(raw, cd_pos + 20).ok_or("corrupt_central_directory_entry")? as usize;
        let uncomp_size =
            read_u32_le(raw, cd_pos + 24).ok_or("corrupt_central_directory_entry")? as usize;
        let name_len =
            usize::from(read_u16_le(raw, cd_pos + 28).ok_or("corrupt_central_directory_entry")?);
        let extra_len =
            usize::from(read_u16_le(raw, cd_pos + 30).ok_or("corrupt_central_directory_entry")?);
        let comment_len =
            usize::from(read_u16_le(raw, cd_pos + 32).ok_or("corrupt_central_directory_entry")?);
        let local_offset =
            read_u32_le(raw, cd_pos + 42).ok_or("corrupt_central_directory_entry")? as usize;

        let name_end = header_end
            .checked_add(name_len)
            .ok_or("truncated_central_directory")?;
        let next_cd = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .ok_or("truncated_central_directory")?;
        if next_cd > cd_end {
            return Err("truncated_central_directory");
        }
        let name_bytes = raw
            .get(header_end..name_end)
            .ok_or("truncated_central_directory")?;
        let name = std::str::from_utf8(name_bytes).map_err(|_err| "invalid_zip_entry_name")?;
        if !is_safe_zip_entry_name(name) {
            return Err("unsafe_zip_entry_path");
        }
        cd_pos = next_cd;

        if uncomp_size > MAX_EPUB_ENTRY_UNCOMPRESSED {
            return Err("epub_entry_too_large");
        }
        if uncomp_size > EPUB_RATIO_CHECK_THRESHOLD {
            if comp_size == 0 {
                return Err("zip_bomb_rejected");
            }
            let ratio = u64::try_from(uncomp_size).unwrap_or(u64::MAX)
                / u64::try_from(comp_size).unwrap_or(1);
            if ratio > MAX_EPUB_DEFLATE_RATIO {
                return Err("zip_bomb_rejected");
            }
        }

        // Local file header validation
        let lfh_end = local_offset
            .checked_add(30)
            .ok_or("corrupt_local_file_header")?;
        if lfh_end > raw.len() || raw.get(local_offset..local_offset + 4) != Some(b"PK\x03\x04") {
            return Err("corrupt_local_file_header");
        }
        let local_name_len =
            usize::from(read_u16_le(raw, local_offset + 26).ok_or("corrupt_local_file_header")?);
        let local_extra_len =
            usize::from(read_u16_le(raw, local_offset + 28).ok_or("corrupt_local_file_header")?);
        let data_start = lfh_end
            .checked_add(local_name_len)
            .and_then(|v| v.checked_add(local_extra_len))
            .ok_or("corrupt_local_file_header")?;
        let data_end = data_start
            .checked_add(comp_size)
            .ok_or("truncated_zip_entry_data")?;
        if data_end > raw.len() {
            return Err("truncated_zip_entry_data");
        }
        let comp_slice = raw
            .get(data_start..data_end)
            .ok_or("truncated_zip_entry_data")?;

        let out = match method {
            0 => {
                if comp_size != uncomp_size {
                    return Err("stored_size_mismatch");
                }
                comp_slice.to_vec()
            }
            8 => {
                let mut decoder = DeflateDecoder::new(comp_slice)
                    .take(u64::try_from(MAX_EPUB_ENTRY_UNCOMPRESSED + 1).unwrap_or(u64::MAX));
                let mut decompressed = Vec::with_capacity(uncomp_size.min(65_536));
                decoder
                    .read_to_end(&mut decompressed)
                    .map_err(|_err| "corrupt_deflate_stream")?;
                if decompressed.len() > MAX_EPUB_ENTRY_UNCOMPRESSED {
                    return Err("epub_entry_too_large");
                }
                if decompressed.len() != uncomp_size {
                    return Err("deflate_size_mismatch");
                }
                decompressed
            }
            _ => return Err("unsupported_zip_compression"),
        };

        total_uncomp = total_uncomp
            .checked_add(out.len())
            .ok_or("epub_total_size_exceeded")?;
        if total_uncomp > MAX_EPUB_TOTAL_UNCOMPRESSED {
            return Err("epub_total_size_exceeded");
        }

        let mut crc = Crc::new();
        crc.update(&out);
        if crc.sum() != crc_expected {
            return Err("zip_crc_mismatch");
        }

        if entries.insert(name.to_owned(), (method, out)).is_some() {
            return Err("duplicate_zip_entry");
        }
    }

    Ok(entries)
}

#[derive(Debug)]
enum XmlToken {
    Start {
        name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    End {
        name: String,
    },
    Text(String),
}

fn xml_local_name(raw: &str) -> String {
    raw.rsplit(':').next().unwrap_or(raw).to_ascii_lowercase()
}

fn decode_xml_entities(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'&'
            && let Some(semi_rel) = bytes[i + 1..].iter().position(|&b| b == b';')
            && semi_rel > 0
            && semi_rel <= 16
        {
            let entity = &raw[i + 1..i + 1 + semi_rel];
            let decoded: Option<char> = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{00A0}'),
                s if s.starts_with("#x") || s.starts_with("#X") => {
                    u32::from_str_radix(&s[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                        .filter(|&c| c != '\0')
                }
                s if s.starts_with('#') => s[1..]
                    .parse::<u32>()
                    .ok()
                    .and_then(char::from_u32)
                    .filter(|&c| c != '\0'),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                i += semi_rel + 2;
                continue;
            }
        }
        let Some(ch) = raw[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn parse_xml_tokens(input: &str) -> Vec<XmlToken> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] != b'<' {
            let start = i;
            while i < bytes.len() && bytes[i] != b'<' {
                i += 1;
            }
            let text = decode_xml_entities(&input[start..i]);
            if !text.is_empty() {
                tokens.push(XmlToken::Text(text));
            }
            continue;
        }

        // XML comments `<!-- ... -->`
        if input[i..].starts_with("<!--") {
            if let Some(end_rel) = input[i + 4..].find("-->") {
                i += 4 + end_rel + 3;
            } else {
                break;
            }
            continue;
        }
        // CDATA `<![CDATA[ ... ]]>`
        if input[i..].starts_with("<![CDATA[") {
            if let Some(end_rel) = input[i + 9..].find("]]>") {
                let cdata = &input[i + 9..i + 9 + end_rel];
                if !cdata.is_empty() {
                    tokens.push(XmlToken::Text(cdata.to_owned()));
                }
                i += 9 + end_rel + 3;
            } else {
                break;
            }
            continue;
        }
        // Processing instructions `<? ... ?>`
        if input[i..].starts_with("<?") {
            if let Some(end_rel) = input[i + 2..].find("?>") {
                i += 2 + end_rel + 2;
            } else {
                break;
            }
            continue;
        }
        // Doctype or other declaration `<! ... >`
        if input[i..].starts_with("<!") {
            if let Some(end_rel) = input[i + 2..].find('>') {
                i += 2 + end_rel + 1;
            } else {
                break;
            }
            continue;
        }

        // End tag `</name>`
        if input[i..].starts_with("</") {
            i += 2;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let name_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                i += 1;
            }
            let name = xml_local_name(&input[name_start..i]);
            while i < bytes.len() && bytes[i] != b'>' {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            if !name.is_empty() {
                tokens.push(XmlToken::End { name });
            }
            continue;
        }

        // Start or self-closing tag `<name attr="val" ...>`
        i += 1;
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'>'
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let name = xml_local_name(&input[name_start..i]);
        let mut attrs: Vec<(String, String)> = Vec::new();
        let mut self_closing = false;

        loop {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            if bytes[i] == b'>' {
                i += 1;
                break;
            }
            if bytes[i] == b'/' {
                self_closing = true;
                i += 1;
                if i < bytes.len() && bytes[i] == b'>' {
                    i += 1;
                }
                break;
            }
            let attr_start = i;
            while i < bytes.len()
                && !bytes[i].is_ascii_whitespace()
                && bytes[i] != b'='
                && bytes[i] != b'>'
                && bytes[i] != b'/'
            {
                i += 1;
            }
            let attr_name = xml_local_name(&input[attr_start..i]);
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let mut attr_val = String::new();
            if i < bytes.len() && bytes[i] == b'=' {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i < bytes.len() && matches!(bytes[i], b'"' | b'\'') {
                    let quote = bytes[i];
                    i += 1;
                    let val_start = i;
                    while i < bytes.len() && bytes[i] != quote {
                        i += 1;
                    }
                    attr_val = decode_xml_entities(&input[val_start..i]);
                    if i < bytes.len() {
                        i += 1;
                    }
                } else {
                    let val_start = i;
                    while i < bytes.len()
                        && !bytes[i].is_ascii_whitespace()
                        && bytes[i] != b'>'
                        && bytes[i] != b'/'
                    {
                        i += 1;
                    }
                    attr_val = decode_xml_entities(&input[val_start..i]);
                }
            }
            if !attr_name.is_empty() {
                attrs.push((attr_name, attr_val));
            }
        }

        if !name.is_empty() {
            tokens.push(XmlToken::Start {
                name,
                attrs,
                self_closing,
            });
        }
    }

    tokens
}

fn find_xml_attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

fn resolve_epub_href(base_dir: &str, href: &str) -> Option<String> {
    let no_frag = href.split('#').next().unwrap_or(href);
    let no_query = no_frag.split('?').next().unwrap_or(no_frag).trim();
    if no_query.is_empty() {
        return None;
    }
    let decoded = urlencoding::decode(no_query).ok()?;
    let joined = if decoded.starts_with('/') || base_dir.is_empty() {
        decoded.trim_start_matches('/').to_owned()
    } else {
        format!("{base_dir}{decoded}")
    };
    let mut parts: Vec<&str> = Vec::new();
    for seg in joined.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => {
                if other.contains('\\') || other.bytes().any(|b| b == 0) {
                    return None;
                }
                parts.push(other);
            }
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn extract_nav_toc(nav_xml: &str) -> Vec<String> {
    let tokens = parse_xml_tokens(nav_xml);
    let mut toc_entries = Vec::new();
    let mut fallback_nav_entries = Vec::new();
    let mut nav_depth = 0usize;
    let mut active_nav_is_toc = false;
    let mut nav_index = 0usize;
    let mut in_anchor = false;
    let mut anchor_buf = String::new();

    for tok in tokens {
        match tok {
            XmlToken::Start {
                name,
                attrs,
                self_closing,
            } => {
                if name == "nav" && !self_closing {
                    if nav_depth == 0 {
                        nav_index += 1;
                        active_nav_is_toc = find_xml_attr(&attrs, "type").is_some_and(|t| {
                            t.split_whitespace().any(|w| w.eq_ignore_ascii_case("toc"))
                        });
                    }
                    nav_depth += 1;
                } else if name == "a" && !self_closing && nav_depth > 0 {
                    in_anchor = true;
                    anchor_buf.clear();
                }
            }
            XmlToken::Text(t) if in_anchor => {
                anchor_buf.push_str(&t);
            }
            XmlToken::End { name } => {
                if name == "a" && in_anchor {
                    let label = collapse_ws(&anchor_buf);
                    if !label.is_empty() {
                        if active_nav_is_toc {
                            toc_entries.push(label);
                        } else if nav_index == 1 {
                            fallback_nav_entries.push(label);
                        }
                    }
                    in_anchor = false;
                    anchor_buf.clear();
                } else if name == "nav" && nav_depth > 0 {
                    nav_depth -= 1;
                    if nav_depth == 0 {
                        active_nav_is_toc = false;
                        in_anchor = false;
                        anchor_buf.clear();
                    }
                }
            }
            XmlToken::Text(_) => {}
        }
    }

    if toc_entries.is_empty() {
        fallback_nav_entries
    } else {
        toc_entries
    }
}

fn extract_ncx_toc(ncx_xml: &str) -> Vec<String> {
    let tokens = parse_xml_tokens(ncx_xml);
    let mut entries = Vec::new();
    let mut navpoint_depth = 0usize;
    let mut in_nav_label = false;
    let mut in_text = false;
    let mut text_buf = String::new();

    for tok in tokens {
        match tok {
            XmlToken::Start {
                name, self_closing, ..
            } if !self_closing => {
                if name == "navpoint" {
                    navpoint_depth += 1;
                } else if name == "navlabel" && navpoint_depth > 0 {
                    in_nav_label = true;
                } else if name == "text" && in_nav_label {
                    in_text = true;
                    text_buf.clear();
                }
            }
            XmlToken::Text(t) if in_text => {
                text_buf.push_str(&t);
            }
            XmlToken::End { name } => {
                if name == "text" && in_text {
                    let label = collapse_ws(&text_buf);
                    if !label.is_empty() {
                        entries.push(label);
                    }
                    in_text = false;
                    text_buf.clear();
                } else if name == "navlabel" {
                    in_nav_label = false;
                } else if name == "navpoint" && navpoint_depth > 0 {
                    navpoint_depth -= 1;
                }
            }
            XmlToken::Start { .. } | XmlToken::Text(_) => {}
        }
    }

    entries
}

fn extract_xhtml_heading_or_title(xhtml: &str) -> Option<String> {
    let tokens = parse_xml_tokens(xhtml);
    let mut first_h1: Option<String> = None;
    let mut first_h2: Option<String> = None;
    let mut first_title: Option<String> = None;
    let mut active: Option<&'static str> = None;
    let mut buf = String::new();

    for tok in tokens {
        match tok {
            XmlToken::Start {
                name, self_closing, ..
            } if !self_closing && active.is_none() => match name.as_str() {
                "h1" if first_h1.is_none() => {
                    active = Some("h1");
                    buf.clear();
                }
                "h2" if first_h2.is_none() => {
                    active = Some("h2");
                    buf.clear();
                }
                "title" if first_title.is_none() => {
                    active = Some("title");
                    buf.clear();
                }
                _ => {}
            },
            XmlToken::Text(t) if active.is_some() => {
                buf.push_str(&t);
            }
            XmlToken::End { name } if active == Some(name.as_str()) => {
                let text = collapse_ws(&buf);
                if !text.is_empty() {
                    match active {
                        Some("h1") => first_h1 = Some(text),
                        Some("h2") => first_h2 = Some(text),
                        Some("title") => first_title = Some(text),
                        _ => {}
                    }
                }
                active = None;
                buf.clear();
            }
            XmlToken::Start { .. } | XmlToken::End { .. } | XmlToken::Text(_) => {}
        }
    }

    first_h1.or(first_h2).or(first_title)
}

#[derive(Debug)]
struct OpfItem {
    id: String,
    resolved_path: String,
    media_type: String,
    properties: String,
}

#[derive(Debug)]
struct ParsedEpub {
    title: String,
    author: Option<String>,
    language: Option<String>,
    opf_path: String,
    spine_count: usize,
    toc: Vec<String>,
}

fn parse_genuine_epub(raw: &[u8]) -> Result<ParsedEpub, &'static str> {
    let archive = read_zip_archive(raw)?;

    // Stage 2: OCF mimetype (must be stored uncompressed per OCF §3.3)
    let (mime_method, mime_bytes) = archive.get("mimetype").ok_or("missing_epub_mimetype")?;
    if *mime_method != 0 {
        return Err("epub_mimetype_must_be_stored");
    }
    if mime_bytes.trim_ascii() != b"application/epub+zip" {
        return Err("invalid_epub_mimetype");
    }

    // Stage 2b: META-INF/container.xml -> rootfile full-path
    let (_, container_bytes) = archive
        .get("META-INF/container.xml")
        .ok_or("missing_container_xml")?;
    let container_xml =
        std::str::from_utf8(container_bytes).map_err(|_err| "invalid_container_xml_utf8")?;
    let mut opf_full_path: Option<String> = None;
    for tok in parse_xml_tokens(container_xml) {
        if let XmlToken::Start { name, attrs, .. } = tok
            && name == "rootfile"
            && let Some(fp) = find_xml_attr(&attrs, "full-path")
            && let Some(resolved) = resolve_epub_href("", fp)
        {
            opf_full_path = Some(resolved);
            break;
        }
    }
    let opf_path = opf_full_path.ok_or("missing_opf_rootfile")?;
    let opf_dir = opf_path
        .rfind('/')
        .map_or("", |slash_idx| &opf_path[..=slash_idx]);

    // Stage 3: OPF <metadata>, <manifest>, <spine>
    let (_, opf_bytes) = archive.get(&opf_path).ok_or("missing_opf_package")?;
    let opf_xml = std::str::from_utf8(opf_bytes).map_err(|_err| "invalid_opf_utf8")?;

    let mut title: Option<String> = None;
    let mut author: Option<String> = None;
    let mut language: Option<String> = None;
    let mut in_metadata = false;
    let mut in_manifest = false;
    let mut in_spine = false;
    let mut meta_field: Option<&'static str> = None;
    let mut meta_buf = String::new();
    let mut manifest: Vec<OpfItem> = Vec::new();
    let mut manifest_by_id: HashMap<String, usize> = HashMap::new();
    let mut spine_toc_id: Option<String> = None;
    let mut spine: Vec<String> = Vec::new();

    for tok in parse_xml_tokens(opf_xml) {
        match tok {
            XmlToken::Start {
                name,
                attrs,
                self_closing,
            } => match name.as_str() {
                "metadata" if !self_closing => in_metadata = true,
                "manifest" if !self_closing => in_manifest = true,
                "spine" => {
                    if let Some(toc_id) = find_xml_attr(&attrs, "toc")
                        && !toc_id.trim().is_empty()
                    {
                        spine_toc_id = Some(toc_id.trim().to_owned());
                    }
                    if !self_closing {
                        in_spine = true;
                    }
                }
                "title" if in_metadata && !self_closing && title.is_none() => {
                    meta_field = Some("title");
                    meta_buf.clear();
                }
                "creator" if in_metadata && !self_closing && author.is_none() => {
                    meta_field = Some("creator");
                    meta_buf.clear();
                }
                "language" if in_metadata && !self_closing && language.is_none() => {
                    meta_field = Some("language");
                    meta_buf.clear();
                }
                "item" if in_manifest => {
                    if let Some(id) = find_xml_attr(&attrs, "id")
                        && let Some(href) = find_xml_attr(&attrs, "href")
                        && let Some(resolved_path) = resolve_epub_href(opf_dir, href)
                    {
                        let idx = manifest.len();
                        let id_owned = id.trim().to_owned();
                        if !id_owned.is_empty() {
                            manifest.push(OpfItem {
                                id: id_owned.clone(),
                                resolved_path,
                                media_type: find_xml_attr(&attrs, "media-type")
                                    .unwrap_or("")
                                    .trim()
                                    .to_ascii_lowercase(),
                                properties: find_xml_attr(&attrs, "properties")
                                    .unwrap_or("")
                                    .trim()
                                    .to_owned(),
                            });
                            manifest_by_id.insert(id_owned, idx);
                        }
                    }
                }
                "itemref" if in_spine => {
                    if let Some(idref) = find_xml_attr(&attrs, "idref")
                        && !idref.trim().is_empty()
                    {
                        spine.push(idref.trim().to_owned());
                    }
                }
                _ => {}
            },
            XmlToken::Text(t) if meta_field.is_some() => {
                meta_buf.push_str(&t);
            }
            XmlToken::End { name } => match name.as_str() {
                "metadata" => {
                    in_metadata = false;
                    meta_field = None;
                }
                "manifest" => in_manifest = false,
                "spine" => in_spine = false,
                n if meta_field == Some(n) => {
                    let val = collapse_ws(&meta_buf);
                    if !val.is_empty() {
                        match meta_field {
                            Some("title") => title = Some(val),
                            Some("creator") => author = Some(val),
                            Some("language") => language = Some(val),
                            _ => {}
                        }
                    }
                    meta_field = None;
                    meta_buf.clear();
                }
                _ => {}
            },
            XmlToken::Text(_) => {}
        }
    }

    if manifest.is_empty() {
        return Err("empty_opf_manifest");
    }

    // Stage 4: Genuine TOC Resolution (EPUB3 Nav -> EPUB2 NCX -> Spine XHTML fallback)
    // Priority 1: EPUB 3 Navigation Document (`properties` contains `nav`)
    let mut toc: Vec<String> = if let Some(nav_item) = manifest.iter().find(|item| {
        item.properties
            .split_whitespace()
            .any(|p| p.eq_ignore_ascii_case("nav"))
    }) && let Some((_, nav_bytes)) = archive.get(&nav_item.resolved_path)
        && let Ok(nav_xml) = std::str::from_utf8(nav_bytes)
    {
        extract_nav_toc(nav_xml)
    } else {
        Vec::new()
    };

    // Priority 2: EPUB 2 NCX (`spine[@toc]` or `application/x-dtbncx+xml`)
    if toc.is_empty() {
        let ncx_item = spine_toc_id
            .as_deref()
            .and_then(|id| manifest_by_id.get(id).and_then(|&idx| manifest.get(idx)))
            .or_else(|| {
                manifest
                    .iter()
                    .find(|item| item.media_type == "application/x-dtbncx+xml")
            });
        if let Some(ncx) = ncx_item
            && let Some((_, ncx_bytes)) = archive.get(&ncx.resolved_path)
            && let Ok(ncx_xml) = std::str::from_utf8(ncx_bytes)
        {
            toc = extract_ncx_toc(ncx_xml);
        }
    }

    // Priority 3: Spine XHTML headings/titles fallback (zero hardcoded names!)
    if toc.is_empty() {
        for idref in &spine {
            let Some(&idx) = manifest_by_id.get(idref) else {
                continue;
            };
            let Some(item) = manifest.get(idx) else {
                continue;
            };
            if let Some((_, xhtml_bytes)) = archive.get(&item.resolved_path)
                && let Ok(xhtml) = std::str::from_utf8(xhtml_bytes)
            {
                let heading =
                    extract_xhtml_heading_or_title(xhtml).unwrap_or_else(|| item.id.clone());
                toc.push(heading);
            }
        }
    }

    if spine.is_empty() && toc.is_empty() {
        return Err("empty_epub_spine_and_toc");
    }
    if toc.is_empty() {
        return Err("unresolvable_epub_toc");
    }

    Ok(ParsedEpub {
        title: title.unwrap_or_default(),
        author,
        language,
        opf_path,
        spine_count: spine.len(),
        toc,
    })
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
        "epub" => match parse_genuine_epub(&raw) {
            Ok(parsed) => json_nosniff(
                StatusCode::OK,
                json!({
                    "ok": true,
                    "kind": "epub",
                    "title": parsed.title,
                    "author": parsed.author,
                    "language": parsed.language,
                    "opfPath": parsed.opf_path,
                    "spineCount": parsed.spine_count,
                    "toc": parsed.toc,
                }),
            ),
            Err(reason) => json_nosniff(
                StatusCode::UNPROCESSABLE_ENTITY,
                json!({
                    "ok": false,
                    "error": "corrupt_epub",
                    "message": reason,
                }),
            ),
        },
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
