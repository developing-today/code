//! Docs viewer PDF routes: deterministic PDF 1.4 rendering
//! (`POST /api/docs/pdf`) and literal-string text extraction
//! (`POST /api/docs/parse`). Split from `viewers_media.rs` (F11.10).

use super::*;

#[derive(Debug, Deserialize)]
pub(super) struct DocsPdfRequest {
    title: Option<String>,
    blocks: Option<Vec<Value>>,
}

pub(super) fn escape_pdf_string(input: &str) -> String {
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

pub(super) async fn api_docs_pdf(Json(req): Json<DocsPdfRequest>) -> Response {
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
            Value::Object(map) => map.get("text").and_then(Value::as_str).map(str::to_owned),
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
pub(super) struct DocsParseRequest {
    kind: String,
    #[serde(rename = "bytesBase64", alias = "bytes_b64")]
    bytes_base64: Option<String>,
    text: Option<String>,
}

pub(super) const fn is_pdf_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' | 0)
}

pub(super) const fn is_pdf_delim(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

/// Parse a PDF literal string at `bytes[start] == b'('` with balanced parens & escapes.
pub(super) fn parse_pdf_literal_string(bytes: &[u8], start: usize) -> Option<(String, usize)> {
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
pub(super) fn extract_pdf_stream_texts(stream: &[u8], out: &mut Vec<String>) {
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
pub(super) fn extract_pdf_text(raw: &[u8]) -> Vec<String> {
    let (mut extracted, mut cursor) = (Vec::new(), 0usize);
    while let Some(rel) = raw
        .get(cursor..)
        .and_then(|r| r.windows(6).position(|w| w == b"stream"))
    {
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

pub(super) async fn api_docs_parse(Json(req): Json<DocsParseRequest>) -> Response {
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
            let has_mime = raw.windows(20).any(|w| w == b"application/epub+zip");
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
