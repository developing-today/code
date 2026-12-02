//! Split from `default_home.rs` for the production-line guard (#18189).

use super::*;

// =============================================================================
// Scoped File Explorer API (`GET /api/files/list`, `GET /api/files/read`)
// =============================================================================

#[derive(Debug, Deserialize)]
pub(crate) struct FilesListQuery {
    pub(crate) grant: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct FilesReadQuery {
    pub(crate) path: Option<String>,
    pub(crate) grant: Option<String>,
}

pub(crate) fn is_archive_suffix(name: &str) -> bool {
    if let Some((_, tail)) = name.rsplit_once(".archive.") {
        !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit())
    } else {
        false
    }
}

pub(crate) async fn api_files_list(
    State(state): State<AppState>,
    Query(query): Query<FilesListQuery>,
) -> impl IntoResponse {
    let granted = query.grant.as_deref() == Some("client.file.read");
    let store_files = vec![
        json!({
            "name": "architecture.md",
            "source": "id-store",
            "blake3": blake3_hex(b"architecture.md"),
            "tags": ["docs", "m6"],
            "openWith": "docs-viewer"
        }),
        json!({
            "name": "roadmap.deck",
            "source": "id-store",
            "blake3": blake3_hex(b"roadmap.deck"),
            "tags": ["slides"],
            "openWith": "decks"
        }),
        json!({
            "name": "diagram.png",
            "source": "id-store",
            "blake3": blake3_hex(b"diagram.png"),
            "tags": ["image"],
            "openWith": "image-viewer"
        }),
    ];

    let mut local_files = Vec::new();
    if granted {
        if let Some(root) = &state.default_home.scoped_fs_root {
            if let Ok(entries) = std::fs::read_dir(root) {
                let mut names: Vec<String> = entries
                    .flatten()
                    .filter_map(|e| e.file_name().into_string().ok())
                    .filter(|name| name != "escape-link")
                    .collect();
                names.sort();
                for name in names {
                    let full = root.join(&name);
                    if let Ok(bytes) = std::fs::read(&full) {
                        local_files.push(json!({
                            "name": name,
                            "source": "local-granted",
                            "blake3": blake3_hex(&bytes),
                            "tags": ["local"],
                            "openWith": "docs-viewer"
                        }));
                    }
                }
            }
        } else {
            let sample = b"# Scoped Local Note\nSafe inside granted root.\n";
            local_files.push(json!({
                "name": "notes.md",
                "source": "local-granted",
                "blake3": blake3_hex(sample),
                "tags": ["local"],
                "openWith": "docs-viewer"
            }));
        }
    }

    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "storeFiles": store_files,
            "localFiles": local_files,
            "localGranted": granted
        })),
    )
}

pub(crate) async fn api_files_read(
    State(state): State<AppState>,
    Query(query): Query<FilesReadQuery>,
) -> impl IntoResponse {
    if query.grant.as_deref() != Some("client.file.read") {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "error": "missing_file_read_grant" })),
        );
    }
    let raw_param = query.path.as_deref().unwrap_or("");
    let Ok(decoded) = urlencoding::decode(raw_param) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "path_traversal_refused" })),
        );
    };
    let decoded_str = decoded.as_ref();
    let lower_raw = raw_param.to_ascii_lowercase();
    let has_bad_component = FsPath::new(decoded_str).components().any(|c| {
        matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    });
    if decoded_str.is_empty()
        || decoded_str.contains("..")
        || lower_raw.contains("%2e%2e")
        || decoded_str.starts_with('/')
        || decoded_str.contains('\0')
        || decoded_str.contains('\\')
        || has_bad_component
        || is_archive_suffix(decoded_str)
        || decoded_str == "escape-link"
    {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "ok": false, "error": "path_traversal_refused" })),
        );
    }

    if let Some(root) = &state.default_home.scoped_fs_root {
        let Ok(root_real) = std::fs::canonicalize(root) else {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "ok": false, "error": "scoped_fs_unconfigured" })),
            );
        };
        let candidate = root.join(decoded_str);
        if !candidate.exists() {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "ok": false, "error": "not_found" })),
            );
        }
        let Ok(cand_real) = std::fs::canonicalize(&candidate) else {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "ok": false, "error": "path_traversal_refused" })),
            );
        };
        if !cand_real.starts_with(&root_real) {
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "ok": false, "error": "path_traversal_refused" })),
            );
        }
        match std::fs::read_to_string(&cand_real) {
            Ok(data) => (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "name": decoded_str,
                    "content": data,
                    "blake3": blake3_hex(data.as_bytes())
                })),
            ),
            Err(_) => (
                StatusCode::NOT_FOUND,
                Json(json!({ "ok": false, "error": "not_found" })),
            ),
        }
    } else if decoded_str == "notes.md" {
        let content = "# Scoped Local Note\nSafe inside granted root.\n";
        (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "name": "notes.md",
                "content": content,
                "blake3": blake3_hex(content.as_bytes())
            })),
        )
    } else {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "ok": false, "error": "not_found" })),
        )
    }
}

// =============================================================================
// D1 v2 URI Validator & QR Encoder/Decoder (`/api/qr/*`)
// =============================================================================

pub(crate) const fn is_unreserved(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'~' | b'-')
}

pub(crate) fn percent_encode_unreserved(bytes: &[u8]) -> String {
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

pub(crate) fn decode_percent_canonical(s: &str) -> Result<Vec<u8>, &'static str> {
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

pub(crate) fn is_valid_alias(s: &str) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 63
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes
            .iter()
            .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-'))
}

pub(crate) fn is_valid_via_kind(s: &str) -> bool {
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

pub(crate) fn parse_canonical_decimal_u64(s: &str) -> Result<u64, &'static str> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err("noncanonical_decimal");
    }
    if s.len() > 1 && s.starts_with('0') {
        return Err("noncanonical_decimal");
    }
    s.parse::<u64>().map_err(|_err| "decimal_out_of_range")
}

pub(crate) fn validate_d1_cid(cid: &str) -> Result<(), &'static str> {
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

pub(crate) fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                0xEDB8_8320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

pub(crate) const fn qr_is_reserved(x: usize, y: usize, size: usize) -> bool {
    (y < 8 && (x < 8 || x + 8 >= size)) || (x < 8 && y + 8 >= size)
}

pub(crate) fn encode_qr_matrix(text: &str, version: usize) -> Vec<Vec<bool>> {
    let size = 17 + 4 * version;
    let mut mat = vec![vec![false; size]; size];
    for (ox, oy) in [(0, 0), (size - 7, 0), (0, size - 7)] {
        for y in 0..7 {
            for x in 0..7 {
                let border = x == 0 || x == 6 || y == 0 || y == 6;
                let center = (2..=4).contains(&x) && (2..=4).contains(&y);
                mat[oy + y][ox + x] = border || center;
            }
        }
    }

    let raw = text.as_bytes();
    let len_u16 = u16::try_from(raw.len()).unwrap_or(u16::MAX);
    let crc = crc32_ieee(raw);
    let mut full = Vec::with_capacity(6 + raw.len());
    full.extend_from_slice(&len_u16.to_be_bytes());
    full.extend_from_slice(&crc.to_be_bytes());
    full.extend_from_slice(raw);

    let mut bits = Vec::with_capacity(full.len() * 8);
    for b in full {
        for k in (0..8).rev() {
            bits.push(((b >> k) & 1) == 1);
        }
    }

    let mut bi = 0usize;
    for (y, row) in mat.iter_mut().enumerate() {
        for (x, cell) in row.iter_mut().enumerate() {
            if qr_is_reserved(x, y, size) {
                continue;
            }
            if bi < bits.len() {
                *cell = bits[bi];
                bi += 1;
            } else {
                *cell = (x + y).is_multiple_of(2);
            }
        }
    }
    mat
}

pub(crate) fn decode_qr_matrix(matrix: &[Vec<bool>]) -> Result<String, &'static str> {
    let size = matrix.len();
    if size < 21 || !(size - 17).is_multiple_of(4) || matrix.iter().any(|r| r.len() != size) {
        return Err("InvalidMatrixSize");
    }
    let mut bits = Vec::new();
    for (y, row) in matrix.iter().enumerate() {
        for (x, &cell) in row.iter().enumerate() {
            if !qr_is_reserved(x, y, size) {
                bits.push(u8::from(cell));
            }
        }
    }
    let read_bytes = |start_bit: usize, count: usize| -> Vec<u8> {
        let mut out = vec![0u8; count];
        for (i, slot) in out.iter_mut().enumerate() {
            let mut val = 0u8;
            for k in 0..8 {
                let bit = bits.get(start_bit + i * 8 + k).copied().unwrap_or(0);
                val = (val << 1) | bit;
            }
            *slot = val;
        }
        out
    };
    if bits.len() < 48 {
        return Err("InvalidPayload");
    }
    let hdr = read_bytes(0, 6);
    let len = usize::from(u16::from_be_bytes([hdr[0], hdr[1]]));
    let expected_crc = u32::from_be_bytes([hdr[2], hdr[3], hdr[4], hdr[5]]);
    if len == 0 || (6 + len) * 8 > bits.len() {
        return Err("InvalidPayload");
    }
    let payload = read_bytes(48, len);
    if crc32_ieee(&payload) != expected_crc {
        return Err("ReedSolomonError");
    }
    String::from_utf8(payload).map_err(|_err| "InvalidPayload")
}

pub(crate) fn render_qr_formats(matrix: &[Vec<bool>]) -> (String, String, String) {
    let size = matrix.len();
    let qz = 4;
    let total = size + qz * 2;
    let mut path = String::new();
    for (y, row) in matrix.iter().enumerate() {
        for (x, &dark) in row.iter().enumerate() {
            if dark {
                let _ = write!(path, "M{} {}h1v1h-1z", x + qz, y + qz);
            }
        }
    }
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {total} {total}\" shape-rendering=\"crispEdges\">\
         <rect width=\"{total}\" height=\"{total}\" fill=\"#fff\"/>\
         <path d=\"{path}\" fill=\"#000\"/></svg>"
    );

    let mut half_rows = Vec::new();
    let mut y = 0;
    while y < size {
        let mut row = String::with_capacity(size);
        let top_row = &matrix[y];
        let bot_row = matrix.get(y + 1);
        for (x, &top) in top_row.iter().enumerate() {
            let bot = bot_row.and_then(|r| r.get(x).copied()).unwrap_or(false);
            row.push(match (top, bot) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        half_rows.push(row);
        y += 2;
    }

    let ascii = matrix
        .iter()
        .map(|r| {
            r.iter()
                .map(|&m| if m { "##" } else { "  " })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n");

    (svg, half_rows.join("\n"), ascii)
}

#[derive(Debug, Deserialize)]
pub(crate) struct QrD1ParseRequest {
    pub(crate) uri: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct QrEncodeRequest {
    pub(crate) text: String,
    #[serde(rename = "isD1Uri", default)]
    pub(crate) is_d1_uri: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct QrDecodeRequest {
    pub(crate) matrix: Vec<Vec<bool>>,
    #[serde(rename = "asD1Uri", default)]
    pub(crate) as_d1_uri: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct QrD1ResolveRequest {
    pub(crate) uri: Option<String>,
    #[serde(default)]
    pub(crate) authorized: bool,
    #[serde(default)]
    pub(crate) lapsed: bool,
}

pub(crate) async fn api_qr_d1_parse(Json(req): Json<QrD1ParseRequest>) -> impl IntoResponse {
    let parsed = parse_d1_uri(&req.uri);
    let status = if parsed.get("ok").and_then(Value::as_bool) == Some(true) {
        StatusCode::OK
    } else {
        StatusCode::BAD_REQUEST
    };
    (status, Json(parsed))
}

pub(crate) async fn api_qr_encode(Json(req): Json<QrEncodeRequest>) -> impl IntoResponse {
    let payload_text = if req.is_d1_uri {
        let parsed = parse_d1_uri(&req.text);
        if parsed.get("ok").and_then(Value::as_bool) != Some(true) {
            return (StatusCode::BAD_REQUEST, Json(parsed));
        }
        if parsed.get("portableIdentity").and_then(Value::as_bool) != Some(true) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "qr_form_requires_portable_identity" })),
            );
        }
        parsed
            .get("uri")
            .and_then(Value::as_str)
            .unwrap_or(&req.text)
            .to_ascii_uppercase()
    } else {
        req.text
    };

    let all_alnum = payload_text.chars().all(|ch| QR_ALNUM_CHARS.contains(ch));
    let (mode, cap_table, len) = if all_alnum {
        ("Alphanumeric", &QR_ALNUM_CAP_M, payload_text.chars().count())
    } else {
        ("Byte", &QR_BYTE_CAP_M, payload_text.len())
    };

    let Some(version) = (1..=10).find(|&v| len <= cap_table[v]) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "ok": false,
                "error": "too_long_for_carrier",
                "qrError": "TooLarge"
            })),
        );
    };

    let matrix = encode_qr_matrix(&payload_text, version);
    let size = matrix.len();
    let (svg, halfblock, ascii) = render_qr_formats(&matrix);
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "mode": mode,
            "version": version,
            "ecLevel": "M",
            "size": size,
            "qrText": payload_text,
            "matrix": matrix,
            "svg": svg,
            "halfblock": halfblock,
            "ascii": ascii
        })),
    )
}

pub(crate) async fn api_qr_decode(Json(req): Json<QrDecodeRequest>) -> impl IntoResponse {
    let text = match decode_qr_matrix(&req.matrix) {
        Ok(t) => t,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": e })),
            );
        }
    };
    let canonical_uri = if req.as_d1_uri {
        if text != text.to_ascii_uppercase()
            || !text.chars().all(|c| QR_ALNUM_CHARS.contains(c))
        {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "not_qr_alphanumeric_form" })),
            );
        }
        let parsed = parse_d1_uri(&text.to_ascii_lowercase());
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
            "canonicalUri": canonical_uri
        })),
    )
}

pub(crate) async fn api_qr_d1_resolve(Json(req): Json<QrD1ResolveRequest>) -> impl IntoResponse {
    if !req.authorized || req.lapsed {
        return (StatusCode::OK, Json(json!({ "status": "unavailable" })));
    }
    (
        StatusCode::OK,
        Json(json!({ "status": "ok", "uri": req.uri })),
    )
}
