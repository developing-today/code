//! D1 v2 URI validator, QR encoder/decoder, protocol viewer security gates
//! (`html`, `gopher`, `gemini`, `telnet`, `ssh`), and multi-transport carrier APIs.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::PoisonError;

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use ed25519_dalek::Signer as _;
use id_core::qr::{self, D1_MAX_VERSION, EcLevel};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{
    TofuCheckResult, hex_encode_bytes, is_hex64, persistence_error_response, verify_ed25519_hex,
};
use crate::AppState;

// =============================================================================
// D1 v2 URI Validator & QR Encoder/Decoder (`/api/qr/*`)
// =============================================================================

const fn is_unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'-')
}

fn percent_encode_unreserved(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        if is_unreserved(b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn decode_percent_canonical(s: &str) -> Result<Vec<u8>, &'static str> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err("invalid_percent_escape");
            }
            let h1 = bytes[i + 1];
            let h2 = bytes[i + 2];
            let is_upper_hex = |c: u8| c.is_ascii_digit() || (b'A'..=b'F').contains(&c);
            if !is_upper_hex(h1) || !is_upper_hex(h2) {
                return Err("invalid_percent_escape");
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3])
                .map_err(|_err| "invalid_percent_escape")?;
            let val = u8::from_str_radix(hex, 16).map_err(|_err| "invalid_percent_escape")?;
            if is_unreserved(val) {
                return Err("noncanonical_percent_escape");
            }
            out.push(val);
            i += 3;
        } else {
            if !is_unreserved(bytes[i]) {
                return Err("unescaped_reserved_octet");
            }
            out.push(bytes[i]);
            i += 1;
        }
    }
    Ok(out)
}

fn is_valid_alias(s: &str) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 63
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes.iter().all(|&b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
        })
}

fn is_valid_via_kind(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.is_empty() || bytes.len() > 16 || !bytes[0].is_ascii_lowercase() || s == "mailto" {
        return false;
    }
    if bytes.len() > 1 && bytes[bytes.len() - 1] == b'-' {
        return false;
    }
    bytes
        .iter()
        .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn parse_canonical_decimal_u64(s: &str) -> Result<u64, &'static str> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err("noncanonical_decimal");
    }
    if s.len() > 1 && s.starts_with('0') {
        return Err("noncanonical_decimal");
    }
    s.parse::<u64>().map_err(|_err| "decimal_out_of_range")
}

fn validate_d1_cid(cid: &str) -> Result<(), &'static str> {
    let Some((profile, digest)) = cid.split_once('.') else {
        return Err("invalid_content_token");
    };
    if profile != "raw-blake3-256" {
        return Err("unsupported_hash_profile");
    }
    if digest.len() != 64 {
        return Err("invalid_digest_length");
    }
    if !is_hex64(digest) {
        return Err("invalid_digest_text");
    }
    Ok(())
}

/// Parse and strictly validate a canonical D1 v2 URI.
pub fn parse_d1_uri(uri: &str) -> Value {
    if uri.len() > 8192 {
        return json!({ "ok": false, "error": "uri_too_long" });
    }
    if uri.bytes().any(|b| !(0x21..=0x7E).contains(&b)) {
        return json!({ "ok": false, "error": "raw_control_space_or_nonascii" });
    }
    let Some(mut rest) = uri.strip_prefix("id://") else {
        return json!({ "ok": false, "error": "invalid_scheme_or_missing_authority" });
    };

    let fragment: Option<String> = if let Some((before, raw_frag)) = rest.split_once('#') {
        rest = before;
        if raw_frag.is_empty() {
            return json!({ "ok": false, "error": "empty_fragment" });
        }
        let Ok(bytes) = decode_percent_canonical(raw_frag) else {
            return json!({ "ok": false, "error": "invalid_percent_escape" });
        };
        Some(String::from_utf8_lossy(&bytes).into_owned())
    } else {
        None
    };

    let mut via_hints: Vec<(String, String)> = Vec::new();
    if let Some((before, raw_query)) = rest.split_once('?') {
        rest = before;
        if raw_query.is_empty() {
            return json!({ "ok": false, "error": "empty_query" });
        }
        for param in raw_query.split('&') {
            let Some(val) = param.strip_prefix("via=") else {
                return json!({ "ok": false, "error": "undeclared_query_parameter" });
            };
            let Some((kind, raw_target)) = val.split_once(':') else {
                return json!({ "ok": false, "error": "invalid_via_hint" });
            };
            if kind.is_empty() || raw_target.is_empty() || !is_valid_via_kind(kind) {
                return json!({ "ok": false, "error": "invalid_via_hint" });
            }
            let target_bytes = match decode_percent_canonical(raw_target) {
                Ok(b) => b,
                Err(e) => return json!({ "ok": false, "error": e }),
            };
            let Ok(target) = String::from_utf8(target_bytes) else {
                return json!({ "ok": false, "error": "invalid_via_hint" });
            };
            via_hints.push((kind.to_owned(), target));
        }
        if via_hints.len() > 8 {
            return json!({ "ok": false, "error": "too_many_via_hints" });
        }
    }

    let segs: Vec<&str> = rest.split('/').collect();
    if segs.len() < 5 || segs.iter().any(|s| s.is_empty()) {
        return json!({ "ok": false, "error": "empty_or_missing_path_component" });
    }
    let resolver_hint = segs[0];
    let raw_ns = segs[1];
    let version = segs[2];
    let shape = segs[3];
    let tail = &segs[4..];

    if resolver_hint != "any" && !is_valid_alias(resolver_hint) {
        return json!({ "ok": false, "error": "invalid_resolver_hint" });
    }
    let ns_bytes = match decode_percent_canonical(raw_ns) {
        Ok(b) => b,
        Err(e) => return json!({ "ok": false, "error": e }),
    };
    let Ok(namespace) = String::from_utf8(ns_bytes) else {
        return json!({ "ok": false, "error": "invalid_namespace_utf8" });
    };
    if namespace == "." || namespace == ".." {
        return json!({ "ok": false, "error": "invalid_namespace_component" });
    }
    if version != "v2" {
        return json!({ "ok": false, "error": "unsupported_critical_version" });
    }
    if resolver_hint == "any" && namespace != "graph" {
        return json!({ "ok": false, "error": "portable_hint_requires_graph_namespace" });
    }

    let mut canonical = format!(
        "id://{resolver_hint}/{}/v2/{shape}/",
        percent_encode_unreserved(namespace.as_bytes())
    );
    let mut shape_fields = serde_json::Map::new();
    shape_fields.insert("shape".to_owned(), Value::String(shape.to_owned()));

    match shape {
        "obj" => {
            if tail.len() != 1 && tail.len() != 3 {
                return json!({ "ok": false, "error": "empty_or_missing_path_component" });
            }
            if let Err(e) = validate_d1_cid(tail[0]) {
                return json!({ "ok": false, "error": e });
            }
            canonical.push_str(tail[0]);
            shape_fields.insert("cid".to_owned(), Value::String(tail[0].to_owned()));
            if tail.len() == 3 {
                if tail[1] != "bytes" {
                    return json!({ "ok": false, "error": "unknown_critical_shape" });
                }
                let Some((start_s, end_s)) = tail[2].split_once('-') else {
                    return json!({ "ok": false, "error": "invalid_byte_range" });
                };
                let start_val = match parse_canonical_decimal_u64(start_s) {
                    Ok(v) => v,
                    Err(e) => return json!({ "ok": false, "error": e }),
                };
                let end_val = if end_s.is_empty() {
                    None
                } else {
                    let ev = match parse_canonical_decimal_u64(end_s) {
                        Ok(v) => v,
                        Err(e) => return json!({ "ok": false, "error": e }),
                    };
                    if ev <= start_val {
                        return json!({ "ok": false, "error": "invalid_byte_range" });
                    }
                    Some(ev)
                };
                let _ = write!(
                    canonical,
                    "/bytes/{start_val}-{}",
                    end_val.map_or_else(String::new, |v| v.to_string())
                );
                shape_fields.insert(
                    "byteRange".to_owned(),
                    json!({
                        "start": start_val.to_string(),
                        "end": end_val.map(|v| v.to_string())
                    }),
                );
            } else {
                shape_fields.insert("byteRange".to_owned(), Value::Null);
            }
        }
        "head" => {
            if tail.len() != 1 && tail.len() != 3 {
                return json!({ "ok": false, "error": "empty_or_missing_path_component" });
            }
            if let Err(e) = validate_d1_cid(tail[0]) {
                return json!({ "ok": false, "error": e });
            }
            canonical.push_str(tail[0]);
            shape_fields.insert("rootCid".to_owned(), Value::String(tail[0].to_owned()));
            if tail.len() == 3 {
                if tail[1] != "at" {
                    return json!({ "ok": false, "error": "unknown_critical_shape" });
                }
                if let Err(e) = validate_d1_cid(tail[2]) {
                    return json!({ "ok": false, "error": e });
                }
                let _ = write!(canonical, "/at/{}", tail[2]);
                shape_fields.insert("atCid".to_owned(), Value::String(tail[2].to_owned()));
            } else {
                shape_fields.insert("atCid".to_owned(), Value::Null);
            }
        }
        _ => return json!({ "ok": false, "error": "unknown_critical_shape" }),
    }

    let identity_uri = canonical.clone();
    if !via_hints.is_empty() {
        canonical.push('?');
        for (idx, (k, t)) in via_hints.iter().enumerate() {
            if idx > 0 {
                canonical.push('&');
            }
            let _ = write!(
                canonical,
                "via={k}:{}",
                percent_encode_unreserved(t.as_bytes())
            );
        }
    }
    if let Some(frag) = &fragment {
        let _ = write!(canonical, "#{}", percent_encode_unreserved(frag.as_bytes()));
    }
    if canonical != uri {
        return json!({ "ok": false, "error": "noncanonical_spelling" });
    }

    let portable = resolver_hint == "any"
        && namespace == "graph"
        && via_hints.is_empty()
        && fragment.is_none();
    let hints_json: Vec<Value> = via_hints
        .into_iter()
        .map(|(kind, target)| json!({ "kind": kind, "target": target }))
        .collect();

    let mut out = serde_json::Map::new();
    out.insert("ok".to_owned(), Value::Bool(true));
    out.insert("uri".to_owned(), Value::String(canonical));
    out.insert("identity".to_owned(), Value::String(identity_uri));
    out.insert(
        "resolverHint".to_owned(),
        Value::String(resolver_hint.to_owned()),
    );
    out.insert("namespace".to_owned(), Value::String(namespace));
    out.insert("version".to_owned(), Value::String(version.to_owned()));
    out.extend(shape_fields);
    out.insert("viaHints".to_owned(), Value::Array(hints_json));
    out.insert(
        "fragment".to_owned(),
        fragment.map_or(Value::Null, Value::String),
    );
    out.insert("portableIdentity".to_owned(), Value::Bool(portable));
    Value::Object(out)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct QrD1ParseRequest {
    uri: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct QrEncodeRequest {
    text: Option<String>,
    uri: Option<String>,
    #[serde(rename = "isD1Uri", default)]
    is_d1_uri: bool,
    #[serde(rename = "ecLevel", alias = "ecc_level")]
    ec_level: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct QrDecodeRequest {
    matrix: Option<Vec<Vec<Value>>>,
    svg: Option<String>,
    halfblock: Option<String>,
    ascii: Option<String>,
    #[serde(rename = "asD1Uri", default)]
    as_d1_uri: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct QrD1ResolveRequest {
    uri: Option<String>,
    #[serde(default)]
    authorized: bool,
    #[serde(default)]
    lapsed: bool,
}

fn classify_qr_decode_error(err: &anyhow::Error) -> &'static str {
    let msg = err.to_string();
    if msg.contains("Reed-Solomon") {
        "ReedSolomonError"
    } else if msg.contains("format")
        || msg.contains("mask")
        || msg.contains("error correction indicator")
    {
        "FormatError"
    } else if msg.contains("dimension")
        || msg.contains("unsupported QR version")
        || msg.contains("does not match")
        || msg.contains("not square")
        || msg.contains("inconsistent")
        || msg.contains("empty")
    {
        "InvalidMatrixSize"
    } else {
        "InvalidPayload"
    }
}

async fn api_qr_d1_parse(Json(req): Json<QrD1ParseRequest>) -> impl IntoResponse {
    let parsed = parse_d1_uri(&req.uri);
    let status = if parsed.get("ok").and_then(Value::as_bool) == Some(true) {
        StatusCode::OK
    } else {
        StatusCode::BAD_REQUEST
    };
    (status, Json(parsed))
}

async fn api_qr_encode(Json(req): Json<QrEncodeRequest>) -> impl IntoResponse {
    let ec = match req.ec_level.as_deref() {
        None | Some("M" | "m") => EcLevel::M,
        Some("L" | "l") => EcLevel::L,
        Some("Q" | "q") => EcLevel::Q,
        Some("H" | "h") => EcLevel::H,
        Some(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "invalid_ec_level" })),
            );
        }
    };

    let from_uri_field = req.uri.is_some();
    let is_d1 = req.is_d1_uri || from_uri_field;
    let raw_input = req.uri.or(req.text).unwrap_or_default();

    let (qr_matrix, payload_text, canonical_opt, mode) = if is_d1 {
        let parsed = parse_d1_uri(&raw_input);
        if parsed.get("ok").and_then(Value::as_bool) != Some(true) {
            return (StatusCode::BAD_REQUEST, Json(parsed));
        }
        if parsed.get("portableIdentity").and_then(Value::as_bool) != Some(true) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "qr_form_requires_portable_identity" })),
            );
        }
        let canon = parsed
            .get("uri")
            .and_then(Value::as_str)
            .unwrap_or(&raw_input)
            .to_owned();
        let Ok((prepared, use_alnum)) = qr::prepare_d1_uri(&canon) else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "qr_form_requires_portable_identity" })),
            );
        };
        let encoded = if ec == EcLevel::M {
            qr::encode_d1_uri(&canon)
        } else {
            qr::encode_with_ec(&prepared, ec)
        };
        let Ok(matrix) = encoded else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "ok": false,
                    "error": "too_long_for_carrier",
                    "qrError": "TooLarge"
                })),
            );
        };
        if matrix.version > D1_MAX_VERSION {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "ok": false,
                    "error": "too_long_for_carrier",
                    "qrError": "TooLarge"
                })),
            );
        }
        let mode_str = if use_alnum { "Alphanumeric" } else { "Byte" };
        (matrix, prepared, Some(canon), mode_str)
    } else {
        let Ok(matrix) = qr::encode_with_ec(&raw_input, ec) else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "ok": false,
                    "error": "too_long_for_carrier",
                    "qrError": "TooLarge"
                })),
            );
        };
        if matrix.version > D1_MAX_VERSION {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "ok": false,
                    "error": "too_long_for_carrier",
                    "qrError": "TooLarge"
                })),
            );
        }
        let mode_str = if !raw_input.is_empty() && raw_input.bytes().all(|b| b.is_ascii_digit()) {
            "Numeric"
        } else if qr::is_qr_alphanumeric(&raw_input) {
            "Alphanumeric"
        } else {
            "Byte"
        };
        (matrix, raw_input, None, mode_str)
    };

    let matrix_2d: Vec<Vec<bool>> = qr_matrix
        .modules
        .chunks_exact(qr_matrix.size)
        .map(<[bool]>::to_vec)
        .collect();
    let ec_str = match qr_matrix.ec {
        EcLevel::L => "L",
        EcLevel::M => "M",
        EcLevel::Q => "Q",
        EcLevel::H => "H",
    };
    let svg = qr_matrix.to_svg();
    let halfblock = qr_matrix.to_halfblock();
    let ascii = qr_matrix.to_ascii();

    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "mode": mode,
            "version": qr_matrix.version,
            "ecLevel": ec_str,
            "size": qr_matrix.size,
            "qrText": payload_text,
            "qrForm": payload_text,
            "canonical": canonical_opt,
            "matrix": matrix_2d,
            "svg": svg,
            "halfblock": halfblock,
            "ascii": ascii
        })),
    )
}

async fn api_qr_decode(Json(req): Json<QrDecodeRequest>) -> impl IntoResponse {
    let decoded = if let Some(ref raw_matrix) = req.matrix {
        let size = raw_matrix.len();
        if size == 0 || raw_matrix.iter().any(|row| row.len() != size) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "InvalidMatrixSize" })),
            );
        }
        let mut flat = Vec::with_capacity(size * size);
        for row in raw_matrix {
            for cell in row {
                let dark = match cell {
                    Value::Bool(b) => *b,
                    Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
                    _ => false,
                };
                flat.push(dark);
            }
        }
        qr::decode_matrix(&flat, size)
    } else if let Some(ref svg) = req.svg {
        qr::decode_svg(svg)
    } else if let Some(ref halfblock) = req.halfblock {
        qr::decode_halfblock(halfblock)
    } else if let Some(ref ascii) = req.ascii {
        qr::decode_ascii(ascii)
    } else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "InvalidMatrixSize" })),
        );
    };

    let text = match decoded {
        Ok(t) => t,
        Err(err) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "ok": false,
                    "error": classify_qr_decode_error(&err),
                    "detail": err.to_string()
                })),
            );
        }
    };

    let treat_as_d1 = req.as_d1_uri || text.starts_with("ID://ANY/GRAPH/V2/");
    let canonical_uri = if treat_as_d1 {
        if text != text.to_ascii_uppercase() || !qr::is_qr_alphanumeric(&text) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "not_qr_alphanumeric_form" })),
            );
        }
        let lowered = qr::normalize_d1_uri(&text);
        let parsed = parse_d1_uri(&lowered);
        if parsed.get("ok").and_then(Value::as_bool) != Some(true) {
            return (StatusCode::BAD_REQUEST, Json(parsed));
        }
        parsed.get("uri").cloned().unwrap_or(Value::Null)
    } else {
        Value::Null
    };
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "text": text,
            "canonicalUri": canonical_uri,
            "canonical": canonical_uri
        })),
    )
}

async fn api_qr_d1_resolve(Json(req): Json<QrD1ResolveRequest>) -> impl IntoResponse {
    if !req.authorized || req.lapsed {
        return (StatusCode::OK, Json(json!({ "status": "unavailable" })));
    }
    (
        StatusCode::OK,
        Json(json!({ "status": "ok", "uri": req.uri })),
    )
}

// =============================================================================
// Protocol Viewers Security Gates (`html`, `gopher`, `gemini`, `telnet`, `ssh`)
// =============================================================================

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MarkupNodeInput {
    tag: String,
    name: Option<String>,
    #[serde(default)]
    attrs: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ContrastAssertion {
    #[serde(rename = "requestedRatio")]
    requested_ratio: f64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ValidateMarkupRequest {
    #[serde(rename = "rawCss", default)]
    raw_css: String,
    #[serde(default)]
    nodes: Vec<MarkupNodeInput>,
    #[serde(rename = "contrastAssertion")]
    contrast_assertion: Option<ContrastAssertion>,
}

pub(crate) fn is_safe_viewer_url(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() || s.bytes().any(|b| b <= 0x1F || b == 0x7F) {
        return false;
    }
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("javascript:")
        || lower.starts_with("vbscript:")
        || lower.starts_with("data:text/html")
    {
        return false;
    }
    if s.starts_with("//") || s.starts_with("/\\") || s.starts_with('\\') {
        return false;
    }
    s.starts_with('/')
        || s.starts_with('#')
        || lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("id://")
}

async fn api_html_viewer_validate(Json(req): Json<ValidateMarkupRequest>) -> impl IntoResponse {
    let mut violations = Vec::new();
    if req.raw_css.to_ascii_lowercase().contains("!important") {
        violations.push(json!({
            "code": "CSS_IMPORTANT_FORBIDDEN",
            "message": "!important is a build error in semantic markup"
        }));
    }
    for node in &req.nodes {
        if matches!(
            node.tag.as_str(),
            "button" | "link" | "field" | "menu-item" | "tab"
        ) && node.name.as_deref().map_or("", str::trim).is_empty()
        {
            violations.push(json!({
                "code": "UNNAMED_INTERACTIVE_CONTROL",
                "tag": node.tag
            }));
        }
        for (attr, val) in &node.attrs {
            if matches!(
                attr.as_str(),
                "class" | "style" | "width" | "color" | "align"
            ) {
                violations.push(json!({
                    "code": "BANNED_PRESENTATION_ATTR",
                    "attr": attr
                }));
            }
            if matches!(attr.as_str(), "href" | "src") && !is_safe_viewer_url(val) {
                violations.push(json!({
                    "code": "DANGEROUS_URL_SCHEME",
                    "attr": attr,
                    "value": val
                }));
            }
        }
    }
    let mut clamps = Vec::new();
    if let Some(ca) = &req.contrast_assertion
        && ca.requested_ratio < 4.5
    {
        clamps.push(json!({
            "dimension": "contrast",
            "requested": ca.requested_ratio,
            "clamped": 4.5,
            "reason": "platform_min_contrast_wcag_aa"
        }));
    }
    let ok = violations.is_empty();
    let status = if ok {
        StatusCode::OK
    } else {
        StatusCode::UNPROCESSABLE_ENTITY
    };
    (
        status,
        Json(json!({
            "ok": ok,
            "violations": violations,
            "clamps": clamps
        })),
    )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GopherParseRequest {
    #[serde(rename = "rawMenu", default)]
    raw_menu: String,
}

fn strip_ansi_escapes(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1B {
            i += 1;
            if i < bytes.len() && bytes[i] == b'[' {
                i += 1;
                while i < bytes.len() && !bytes[i].is_ascii_alphabetic() {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn api_gopher_viewer_parse(Json(req): Json<GopherParseRequest>) -> impl IntoResponse {
    let clean = strip_ansi_escapes(&req.raw_menu);
    let mut items = Vec::new();
    for raw_line in clean.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() || line == "." {
            continue;
        }
        let mut chars = line.chars();
        let kind = chars.next().unwrap_or('i');
        let parts: Vec<&str> = chars.as_str().split('\t').collect();
        if parts.len() >= 4
            && let Ok(port) = parts[3].parse::<u16>()
        {
            items.push(json!({
                "type": kind.to_string(),
                "display": parts[0],
                "selector": parts[1],
                "host": parts[2],
                "port": port,
                "degraded": false
            }));
        } else {
            items.push(json!({
                "type": "i",
                "display": line,
                "selector": "",
                "host": "error.host",
                "port": 0,
                "degraded": true
            }));
        }
    }
    (StatusCode::OK, Json(json!({ "ok": true, "items": items })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GeminiCheckRequest {
    action: String,
    host: Option<String>,
    port: Option<u16>,
    #[serde(rename = "actualFingerprint")]
    actual_fingerprint: Option<String>,
    status: Option<u16>,
    input: Option<String>,
}

async fn api_gemini_viewer_check(
    State(state): State<AppState>,
    Json(req): Json<GeminiCheckRequest>,
) -> impl IntoResponse {
    match req.action.as_str() {
        "verify_tofu" => {
            let Some(fp) = req
                .actual_fingerprint
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "ok": false,
                        "error": "missing_fingerprint",
                        "halted": true
                    })),
                );
            };
            let host = req.host.as_deref().unwrap_or("127.0.0.1");
            let port = req.port.unwrap_or(1965);
            match state.default_home.verify_or_pin_tofu(host, port, fp).await {
                Ok(TofuCheckResult::FirstUse) => (
                    StatusCode::OK,
                    Json(json!({ "ok": true, "tofuStatus": "first_use" })),
                ),
                Ok(TofuCheckResult::Matched) => (
                    StatusCode::OK,
                    Json(json!({ "ok": true, "tofuStatus": "matched" })),
                ),
                Ok(TofuCheckResult::Mismatch { expected }) => (
                    StatusCode::FORBIDDEN,
                    Json(json!({
                        "ok": false,
                        "error": "tofu_mismatch",
                        "expectedFingerprint": expected,
                        "actualFingerprint": fp,
                        "halted": true
                    })),
                ),
                Err(err) => persistence_error_response(&err),
            }
        }
        "prompt_input" => {
            let status_code = req.status.unwrap_or(10);
            let masked = status_code == 11;
            let echo = if masked {
                "********".to_owned()
            } else {
                req.input.unwrap_or_default()
            };
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "status": status_code,
                    "masked": masked,
                    "displayEcho": echo
                })),
            )
        }
        _ => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "unknown_action" })),
        ),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TelnetConnectRequest {
    host: Option<String>,
    #[serde(rename = "overlayTunnel", default)]
    overlay_tunnel: bool,
    #[serde(rename = "allowPlaintextNonLoopback", default)]
    allow_plaintext_non_loopback: bool,
}

fn is_loopback_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    if h == "localhost" {
        return true;
    }
    let bare = h
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(&h);
    bare.parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

async fn api_telnet_viewer_connect(Json(req): Json<TelnetConnectRequest>) -> impl IntoResponse {
    let host = req.host.as_deref().unwrap_or("");
    let loopback = is_loopback_host(host);
    let allowed = loopback || req.overlay_tunnel || req.allow_plaintext_non_loopback;
    let reason = if loopback {
        "loopback_allowed"
    } else if req.overlay_tunnel {
        "overlay_tunnel_allowed"
    } else if req.allow_plaintext_non_loopback {
        "explicit_plaintext_flag_allowed"
    } else {
        "non_loopback_plaintext_refused"
    };
    let gate = json!({
        "allowed": allowed,
        "host": host,
        "loopback": loopback,
        "overlayTunnel": req.overlay_tunnel,
        "reason": reason
    });
    if !allowed {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "plaintext_gate_refused",
                "gate": gate
            })),
        );
    }
    (StatusCode::OK, Json(json!({ "ok": true, "gate": gate })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SshConnectRequest {
    #[serde(rename = "presentedFingerprint")]
    presented_fingerprint: Option<String>,
    #[serde(rename = "requestRawPty", default)]
    request_raw_pty: bool,
    #[serde(rename = "rawPtyCapabilityGranted", default)]
    raw_pty_capability_granted: bool,
}

async fn api_ssh_viewer_connect(
    State(state): State<AppState>,
    Json(req): Json<SshConnectRequest>,
) -> impl IntoResponse {
    let Some(expected) = state
        .default_home
        .ssh_expected_fp
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
    else {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "ssh_host_key_unconfigured"
            })),
        );
    };
    let Some(presented) = req
        .presented_fingerprint
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "missing_host_key_fingerprint",
                "expectedFingerprint": expected
            })),
        );
    };
    if presented != expected {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "host_key_mismatch",
                "expectedFingerprint": expected,
                "presentedFingerprint": presented
            })),
        );
    }
    if req.request_raw_pty && !req.raw_pty_capability_granted {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "raw_pty_capability_required",
                "grantedSurface": "osc133_command_blocks",
                "instanceBound": true
            })),
        );
    }
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "surface": if req.request_raw_pty { "raw_pty" } else { "osc133_command_blocks" },
            "instanceId": "ssh-inst-1",
            "hostKeyVerified": true
        })),
    )
}

// =============================================================================
// Multi-Transport Asymmetric Carrier Contract (`/api/transport/*`)
// =============================================================================

fn transport_adapters_list() -> Vec<Value> {
    vec![
        json!({
            "name": "id-iroh-quic",
            "version": "1.0.0",
            "shape": "transport",
            "addressing": { "scheme": "node-id", "maps_to": "fleet-ca" },
            "levels": { "send": "sync-equivalent", "receive": "sync-equivalent" },
            "delivery": { "semantics": "at-least-once", "ordered": true, "causal_metadata": true, "latency_class": "interactive", "max_bytes": 16_777_216, "offline_queue": false },
            "identity_binding": "cryptographic",
            "capability_gating": { "write": "cap.sync.write", "revocation": "immediate-session" },
            "metering": { "counters": ["messages", "bytes", "actions"], "location": "local-node" }
        }),
        json!({
            "name": "id-mail-smtp",
            "version": "1.0.0",
            "shape": "transport",
            "addressing": { "scheme": "rfc5322", "maps_to": "ed25519-keyset" },
            "levels": { "send": "write-capable", "receive": "read" },
            "delivery": { "semantics": "at-least-once", "ordered": false, "causal_metadata": true, "latency_class": "store-and-forward", "max_bytes": 10_485_760, "offline_queue": true },
            "identity_binding": "cryptographic",
            "capability_gating": { "write": "cap.mail.write", "revocation": "receipt-time-check" },
            "metering": { "counters": ["messages", "bytes"], "location": "gateway" }
        }),
        json!({
            "name": "id-fax-receive",
            "version": "1.0.0",
            "shape": "transport",
            "addressing": { "scheme": "fax-route", "maps_to": "ed25519-keyset" },
            "levels": { "send": "read", "receive": "read" },
            "delivery": { "semantics": "at-most-once", "ordered": false, "causal_metadata": false, "latency_class": "batch", "max_bytes": 1_048_576, "offline_queue": true },
            "identity_binding": "mapped",
            "capability_gating": { "read": "cap.fax.read", "revocation": "receipt-time-check" },
            "metering": { "counters": ["messages", "bytes"], "location": "receiver" }
        }),
        json!({
            "name": "id-http-proxy",
            "version": "1.0.0",
            "shape": "proxy",
            "addressing": { "scheme": "https-bridge", "maps_to": "mapped-user" },
            "levels": { "send": "read", "receive": "read" },
            "delivery": { "semantics": "at-most-once", "ordered": true, "causal_metadata": false, "latency_class": "interactive", "max_bytes": 2_097_152, "offline_queue": false },
            "identity_binding": "mapped",
            "capability_gating": { "read": "cap.proxy.read", "revocation": "receipt-time-check" },
            "metering": { "counters": ["messages", "bytes", "actions"], "location": "proxy-edge" },
            "custody": {
                "credential_holder": "proxy-operator",
                "platform_trust_statement": "Proxy translates HTTP to ID envelopes; never holds user signing keys.",
                "translation_boundary": { "survives": ["body", "reply_route"], "lost": ["transport-tls-session"] },
                "scope_ceiling": "read",
                "writes_enabled_by_default": false
            }
        }),
    ]
}

const fn transport_level_rank(level: &str) -> u8 {
    match level.as_bytes() {
        b"bidirectional" => 2,
        b"write-capable" => 3,
        b"sync-equivalent" => 4,
        _ => 1,
    }
}

async fn api_transport_adapters(State(state): State<AppState>) -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "adapters": transport_adapters_list(),
            "carrierPubHex": state.default_home.carrier_pub_hex()
        })),
    )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TransportSignRequest {
    payload: Option<Value>,
}

async fn api_transport_sign(
    State(state): State<AppState>,
    Json(req): Json<TransportSignRequest>,
) -> impl IntoResponse {
    let payload = req.payload.unwrap_or_else(|| json!({}));
    let bytes = serde_json::to_vec(&payload).unwrap_or_default();
    let sig = state.default_home.carrier_signing_key.sign(&bytes);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "sigHex": hex_encode_bytes(&sig.to_bytes()),
            "signerPubHex": state.default_home.carrier_pub_hex()
        })),
    )
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TransportDispatchRequest {
    send_adapter: String,
    recv_adapter: Option<String>,
    reply_route: Option<Value>,
    required_level: Option<String>,
    payload: Option<Value>,
    #[serde(rename = "signatureHex")]
    signature_hex: Option<String>,
    capability_ref: Option<String>,
    action: Option<String>,
    authenticated_sender: Option<String>,
    spoofed_from_header: Option<String>,
    cap_token: Option<String>,
}

async fn api_transport_dispatch(
    State(state): State<AppState>,
    Json(env): Json<TransportDispatchRequest>,
) -> Response {
    // Store-and-forward mode (T3-07 / J8): string reply_route or action/authenticated_sender
    let is_store_and_forward = env.signature_hex.is_none()
        && (env.action.is_some()
            || env.authenticated_sender.is_some()
            || env.spoofed_from_header.is_some()
            || matches!(env.reply_route, Some(Value::String(_))));

    if is_store_and_forward {
        let sender = env.authenticated_sender.as_deref().unwrap_or("anonymous");
        if let Some(ref spoofed) = env.spoofed_from_header
            && spoofed != sender
        {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "ok": false, "error": "identity_mismatch" })),
            )
                .into_response();
        }
        let action = env.action.as_deref().unwrap_or("read");
        if action == "write" && matches!(env.send_adapter.as_str(), "gopher" | "gopher-read-relay")
        {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "ok": false, "error": "carrier_level_insufficient" })),
            )
                .into_response();
        }
        let reply_route = env
            .reply_route
            .as_ref()
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let recv_adapter = env.recv_adapter.unwrap_or_else(|| env.send_adapter.clone());
        let cap_token = env.cap_token.unwrap_or_default();
        let stored = state
            .default_home
            .routes_state()
            .viewers_media
            .store_transport_envelope(
                env.send_adapter,
                recv_adapter,
                reply_route,
                sender.to_owned(),
                cap_token,
            );
        if let Err(resp) = state
            .default_home
            .persist_route_namespace(crate::default_home_routes::NS_VIEWERS_MEDIA)
            .await
        {
            return resp;
        }
        return (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "envelope": {
                    "id": stored.id,
                    "send_adapter": stored.send_adapter,
                    "recv_adapter": stored.recv_adapter,
                    "reply_route": stored.reply_route,
                    "authenticated_sender": stored.authenticated_sender,
                    "cap_token": stored.cap_token,
                }
            })),
        )
            .into_response();
    }

    let adapters = transport_adapters_list();
    let Some(send_ad) = adapters
        .iter()
        .find(|a| a.get("name").and_then(Value::as_str) == Some(env.send_adapter.as_str()))
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "unknown_adapter" })),
        )
            .into_response();
    };
    let Some(reply_route_obj) = env.reply_route.as_ref().and_then(Value::as_object) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "unknown_adapter" })),
        )
            .into_response();
    };
    let reply_adapter = reply_route_obj
        .get("adapter")
        .and_then(Value::as_str)
        .unwrap_or("");
    let reply_address = reply_route_obj
        .get("address")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let Some(recv_ad) = adapters
        .iter()
        .find(|a| a.get("name").and_then(Value::as_str) == Some(reply_adapter))
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "unknown_adapter" })),
        )
            .into_response();
    };

    let req_level = env.required_level.as_deref().unwrap_or("read");
    if send_ad.get("shape").and_then(Value::as_str) == Some("proxy") {
        let ceiling = send_ad
            .pointer("/custody/scope_ceiling")
            .and_then(Value::as_str)
            .unwrap_or("read");
        let writes_enabled = send_ad
            .pointer("/custody/writes_enabled_by_default")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if transport_level_rank(req_level) > transport_level_rank(ceiling) && !writes_enabled {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "ok": false, "error": "proxy_writes_disabled_by_default" })),
            )
                .into_response();
        }
    }

    let send_level = send_ad
        .pointer("/levels/send")
        .and_then(Value::as_str)
        .unwrap_or("read");
    if transport_level_rank(req_level) > transport_level_rank(send_level) {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({
                "ok": false,
                "error": "downgrade_rejected",
                "requiredLevel": req_level,
                "pathLevel": send_level
            })),
        )
            .into_response();
    }

    let payload = env.payload.unwrap_or_else(|| json!({}));
    let payload_bytes = serde_json::to_vec(&payload).unwrap_or_default();
    let pub_hex = state.default_home.carrier_pub_hex();
    let sig_valid = env
        .signature_hex
        .as_deref()
        .is_some_and(|hex_sig| verify_ed25519_hex(&pub_hex, hex_sig, &payload_bytes));
    if !sig_valid {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "error": "spoofed_carrier_identity_rejected" })),
        )
            .into_response();
    }

    if let Some(cap_ref) = env.capability_ref.as_deref() {
        let revoked = state
            .default_home
            .revoked_caps
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        if revoked.contains(cap_ref) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "ok": false,
                    "error": "capability_revoked_at_receipt",
                    "capability_ref": cap_ref
                })),
            )
                .into_response();
        }
    }

    let send_name = send_ad
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(&env.send_adapter);
    let recv_name = recv_ad
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(reply_adapter);

    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "dispatched": true,
            "asymmetric": send_name != recv_name,
            "send_adapter": send_name,
            "reply_route": {
                "adapter": reply_adapter,
                "address": reply_address
            },
            "authenticated_signer": pub_hex,
            "receipt": {
                "via": recv_name,
                "address": reply_address,
                "status": "delivered"
            }
        })),
    )
        .into_response()
}

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/qr/d1/parse", post(api_qr_d1_parse))
        .route("/api/qr/encode", post(api_qr_encode))
        .route("/api/qr/decode", post(api_qr_decode))
        .route("/api/qr/d1/resolve", post(api_qr_d1_resolve))
        .route(
            "/api/html-viewer/validate-markup",
            post(api_html_viewer_validate),
        )
        .route("/api/gopher-viewer/parse", post(api_gopher_viewer_parse))
        .route("/api/gemini-viewer/check", post(api_gemini_viewer_check))
        .route(
            "/api/telnet-viewer/connect",
            post(api_telnet_viewer_connect),
        )
        .route("/api/ssh-viewer/connect", post(api_ssh_viewer_connect))
        .route("/api/transport/adapters", get(api_transport_adapters))
        .route("/api/transport/sign", post(api_transport_sign))
        .route("/api/transport/dispatch", post(api_transport_dispatch))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_deny_unknown_fields_tests {
    use super::*;

    #[test]
    fn protocol_request_payloads_reject_unknown_fields() {
        assert!(
            serde_json::from_str::<SshConnectRequest>(
                r#"{"presentedFingerprint":"fp","requestRawPty":false,"rawPtyCapabilityGranted":false,"bypass":true}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<TransportSignRequest>(
                r#"{"payload":{},"extra":true}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<TransportDispatchRequest>(
                r#"{"send_adapter":"http","escalate_cap":true}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<GeminiCheckRequest>(
                r#"{"host":"example.com","actualFingerprint":"aa","extra":1}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<TelnetConnectRequest>(
                r#"{"host":"127.0.0.1","extra":true}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<ValidateMarkupRequest>(
                r#"{"rawCss":"","extra":true}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<QrD1ParseRequest>(
                r#"{"uri":"d1://x","extra":1}"#
            )
            .is_err()
        );
    }
}
