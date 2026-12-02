//! Shared cryptographic, canonicalization, authority, freshness, media magic,
//! and path-confinement helpers for `default_home_routes`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Component, Path as FsPath, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::Json;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STD;
use ed25519_dalek::{Signature, SigningKey, VerifyingKey};
use id_core::freshness::{
    FreshnessToken, FreshnessVerdict, Frontier, InputFrontier, InputId, ViewId, check_freshness,
};
use id_core::waiting::AuthorKey;
use id_store::note_checkpoints::{GroupRoles, NoteAccess, NoteGrant, NotePrincipal, NoteRole};
use id_store::read_authority::{ReadDefaults, ReadLevel, resolve_read, role_for};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

/// RFC 8410 DER prefix for an Ed25519 `SubjectPublicKeyInfo` (44 bytes total).
const ED25519_SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

/// Return a JSON response with `x-content-type-options: nosniff`.
pub(crate) fn json_nosniff(status: StatusCode, body: Value) -> Response {
    (
        status,
        [(header::X_CONTENT_TYPE_OPTIONS, "nosniff")],
        Json(body),
    )
        .into_response()
}

/// Return an HTML response with `text/html; charset=utf-8` and `nosniff`.
pub(crate) fn html_nosniff(status: StatusCode, html: String) -> Response {
    (
        status,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        html,
    )
        .into_response()
}

/// Compute lowercase hex SHA-256 digest of `data`.
pub(crate) fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex_encode(&hasher.finalize())
}

/// Compute lowercase hex BLAKE3-256 digest of `data` via `iroh_blobs::Hash`.
pub(crate) fn blake3_hex(data: &[u8]) -> String {
    iroh_blobs::Hash::new(data).to_string()
}

/// Compute raw 32-byte BLAKE3-256 digest of `data`.
pub(crate) fn blake3_bytes(data: &[u8]) -> [u8; 32] {
    *iroh_blobs::Hash::new(data).as_bytes()
}

/// Encode bytes as lowercase hex.
pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Decode even-length ASCII hex string into raw bytes.
pub(crate) fn hex_decode(hex: &str) -> Option<Vec<u8>> {
    let trimmed = hex.trim();
    if !trimmed.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(trimmed.len() / 2);
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let pair = std::str::from_utf8(&bytes[i..i + 2]).ok()?;
        let val = u8::from_str_radix(pair, 16).ok()?;
        out.push(val);
        i += 2;
    }
    Some(out)
}

/// Serialize a JSON value canonically with lexicographically sorted object keys
/// and zero insignificant whitespace.
pub(crate) fn canonical_json(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => {
            if *b {
                "true".to_owned()
            } else {
                "false".to_owned()
            }
        }
        Value::Number(n) => n.to_string(),
        Value::String(s) => serde_json::to_string(s).unwrap_or_else(|_err| "\"\"".to_owned()),
        Value::Array(items) => {
            let mut out = String::from("[");
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                out.push_str(&canonical_json(item));
            }
            out.push(']');
            out
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = String::from("{");
            for (idx, key) in keys.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                let encoded_key =
                    serde_json::to_string(key).unwrap_or_else(|_err| "\"\"".to_owned());
                out.push_str(&encoded_key);
                out.push(':');
                if let Some(val) = map.get(*key) {
                    out.push_str(&canonical_json(val));
                } else {
                    out.push_str("null");
                }
            }
            out.push('}');
            out
        }
    }
}

/// Parse an Ed25519 public key from SPKI PEM (RFC 8410), 64-char hex, or
/// base64-encoded 32-byte raw / 44-byte SPKI DER.
pub(crate) fn parse_ed25519_pubkey(raw: &str) -> Option<VerifyingKey> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains("-----BEGIN PUBLIC KEY-----") {
        let mut b64 = String::new();
        for line in trimmed.lines() {
            let l = line.trim();
            if l.starts_with("-----BEGIN ") || l.starts_with("-----END ") || l.is_empty() {
                continue;
            }
            b64.push_str(l);
        }
        let der = BASE64_STD.decode(b64.as_bytes()).ok()?;
        if der.len() == 44 && der[..12] == ED25519_SPKI_PREFIX {
            let arr: [u8; 32] = der[12..44].try_into().ok()?;
            return VerifyingKey::from_bytes(&arr).ok();
        }
        return None;
    }
    if trimmed.len() == 64
        && let Some(bytes) = hex_decode(trimmed)
        && bytes.len() == 32
    {
        let arr: [u8; 32] = bytes.try_into().ok()?;
        return VerifyingKey::from_bytes(&arr).ok();
    }
    if let Ok(decoded) = BASE64_STD.decode(trimmed.as_bytes()) {
        if decoded.len() == 32 {
            let arr: [u8; 32] = decoded.try_into().ok()?;
            return VerifyingKey::from_bytes(&arr).ok();
        }
        if decoded.len() == 44 && decoded[..12] == ED25519_SPKI_PREFIX {
            let arr: [u8; 32] = decoded[12..44].try_into().ok()?;
            return VerifyingKey::from_bytes(&arr).ok();
        }
    }
    None
}

/// Parse an Ed25519 signature from base64 (64 bytes) or 128-char hex.
pub(crate) fn parse_ed25519_sig(raw: &str) -> Option<Signature> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(bytes) = BASE64_STD.decode(trimmed.as_bytes())
        && bytes.len() == 64
    {
        let arr: [u8; 64] = bytes.try_into().ok()?;
        return Some(Signature::from_bytes(&arr));
    }
    if trimmed.len() == 128
        && let Some(bytes) = hex_decode(trimmed)
        && bytes.len() == 64
    {
        let arr: [u8; 64] = bytes.try_into().ok()?;
        return Some(Signature::from_bytes(&arr));
    }
    None
}

/// Strictly verify an Ed25519 signature over `canonical_json(payload)`.
pub(crate) fn verify_ed25519_canonical(payload: &Value, sig_raw: &str, pubkey_raw: &str) -> bool {
    let Some(vk) = parse_ed25519_pubkey(pubkey_raw) else {
        return false;
    };
    let Some(sig) = parse_ed25519_sig(sig_raw) else {
        return false;
    };
    let preimage = canonical_json(payload);
    vk.verify_strict(preimage.as_bytes(), &sig).is_ok()
}

/// Current Unix epoch time in milliseconds.
pub(crate) fn unix_now_ms() -> u64 {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(dur.as_millis()).unwrap_or(u64::MAX)
}

/// Deterministically map an actor identifier string onto an [`AuthorKey`].
pub(crate) fn actor_key(actor: &str) -> AuthorKey {
    blake3_bytes(actor.as_bytes())
}

/// Convert a JSON read-authority policy (`"public"|"allow"|"private"|"deny"|["alice",...]`)
/// into `Option<NoteAccess>` for [`id_store::read_authority::resolve_read`].
pub(crate) fn parse_policy_access(policy: Option<&Value>) -> Option<NoteAccess> {
    let val = policy?;
    match val {
        Value::Null => None,
        Value::String(s) => match s.trim() {
            "" => None,
            "public" | "allow" => Some(NoteAccess::Public),
            "private" | "deny" => Some(NoteAccess::Scoped(Vec::new())),
            single => Some(NoteAccess::Scoped(vec![NoteGrant {
                principal: NotePrincipal::User(actor_key(single)),
                role: NoteRole::Read,
            }])),
        },
        Value::Array(items) => {
            let grants: Vec<NoteGrant> = items
                .iter()
                .filter_map(Value::as_str)
                .map(|actor| NoteGrant {
                    principal: NotePrincipal::User(actor_key(actor)),
                    role: NoteRole::Read,
                })
                .collect();
            Some(NoteAccess::Scoped(grants))
        }
        _ => Some(NoteAccess::Scoped(Vec::new())),
    }
}

/// Decision produced by [`evaluate_read_authority`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ReadAuthorityDecision {
    /// Whether `actor` is authorized to read the object.
    pub allowed: bool,
    /// Precedence level that decided (`"object"`, `"user"`, `"server"`, `"public"`).
    pub level: &'static str,
}

/// Evaluate `#5678` read-authority precedence (`object -> user -> server -> public`)
/// via real [`id_store::read_authority::resolve_read`] and [`role_for`].
pub(crate) fn evaluate_read_authority(
    owner: &str,
    object_policy: Option<&Value>,
    owner_user_default: Option<&Value>,
    server_config: Option<&Value>,
    actor: &str,
) -> ReadAuthorityDecision {
    let obj_access = parse_policy_access(object_policy);
    let defaults = ReadDefaults {
        user_default: parse_policy_access(owner_user_default),
        server_default: parse_policy_access(server_config),
    };
    let resolved = resolve_read(obj_access.as_ref(), &defaults);
    let allowed = role_for(
        actor_key(owner),
        &resolved.access,
        actor_key(actor),
        &GroupRoles::default(),
    )
    .is_some();
    let level = match resolved.level {
        ReadLevel::Object => "object",
        ReadLevel::UserDefault => "user",
        ReadLevel::ServerConfig => "server",
        ReadLevel::Public => "public",
    };
    ReadAuthorityDecision { allowed, level }
}

/// Evaluate `#5678` effective [`NoteRole`] (`Admin`, `Write`, `Read`, or `None`)
/// via real [`id_store::read_authority::resolve_read`] and [`role_for`].
pub(crate) fn evaluate_effective_role(
    owner: &str,
    object_policy: Option<&Value>,
    owner_user_default: Option<&Value>,
    server_config: Option<&Value>,
    actor: &str,
) -> Option<NoteRole> {
    let obj_access = parse_policy_access(object_policy);
    let defaults = ReadDefaults {
        user_default: parse_policy_access(owner_user_default),
        server_default: parse_policy_access(server_config),
    };
    let resolved = resolve_read(obj_access.as_ref(), &defaults);
    role_for(
        actor_key(owner),
        &resolved.access,
        actor_key(actor),
        &GroupRoles::default(),
    )
}

/// Issue a real signed [`FreshnessToken`] wrapped in the JSON shape expected by
/// phpBB and Twitter poll endpoints.
pub(crate) fn issue_freshness_token_json(
    view_name: &str,
    head_seq: u64,
    tombstone_rev: u64,
    signing_key: &SigningKey,
) -> Value {
    let view_id = ViewId::of_definition(view_name.as_bytes());
    let mut frontier = Frontier::new();
    frontier.insert(
        InputId::new("items"),
        InputFrontier::list(head_seq, tombstone_rev),
    );
    let issued_at = unix_now_ms();
    match FreshnessToken::issue(view_id, frontier, issued_at, signing_key) {
        Ok(token) => {
            let encoded = token.encode().unwrap_or_default();
            json!({
                "view_id": view_name,
                "frontier": head_seq,
                "tombstone_rev": tombstone_rev,
                "issued_at": issued_at,
                "server": hex_encode(token.server.as_bytes()),
                "signature": hex_encode(&token.signature.to_bytes()),
                "token_cbor_b64": BASE64_STD.encode(encoded),
            })
        }
        Err(_err) => json!({
            "view_id": view_name,
            "frontier": head_seq,
            "tombstone_rev": tombstone_rev,
            "issued_at": issued_at,
        }),
    }
}

/// Verify a presented JSON freshness token against [`id_core::freshness::check_freshness`].
/// Cross-checks every present outer JSON field (`view_id`, `frontier`, `tombstone_rev`,
/// `issued_at`, `server`, `signature`) against the decoded CBOR [`FreshnessToken`], returning
/// `(FreshnessVerdict::NoToken, None)` on any discrepancy or forgery. On `NothingNew` or
/// `Delta`, returns the cryptographically signed CBOR `head_seq` as `Some(u64)`.
pub(crate) fn verify_freshness_token_json(
    token_val: Option<&Value>,
    expected_view_name: &str,
    current_head_seq: u64,
    current_tombstone_rev: u64,
    server_vk: &VerifyingKey,
) -> (FreshnessVerdict, Option<u64>) {
    let Some(obj) = token_val.and_then(Value::as_object) else {
        return (FreshnessVerdict::NoToken, None);
    };
    let Some(decoded) = obj
        .get("token_cbor_b64")
        .and_then(Value::as_str)
        .and_then(|b64| BASE64_STD.decode(b64.as_bytes()).ok())
        .and_then(|raw| FreshnessToken::decode(&raw).ok())
    else {
        return (FreshnessVerdict::NoToken, None);
    };

    let items_key = InputId::new("items");
    let Some(InputFrontier::List {
        head_seq: cb_head_seq,
        tombstone_revision: cb_tombstone_rev,
    }) = decoded.frontier.get(&items_key)
    else {
        return (FreshnessVerdict::NoToken, None);
    };

    // Cross-check EVERY present outer JSON field against the decoded CBOR token.
    // Any type mismatch or value discrepancy fails closed to NoToken.
    let view_id = ViewId::of_definition(expected_view_name.as_bytes());
    if let Some(v) = obj.get("view_id")
        && (v.as_str() != Some(expected_view_name) || decoded.view_id != view_id)
    {
        return (FreshnessVerdict::NoToken, None);
    }
    if let Some(v) = obj.get("frontier")
        && v.as_u64() != Some(cb_head_seq)
    {
        return (FreshnessVerdict::NoToken, None);
    }
    if let Some(v) = obj.get("tombstone_rev")
        && v.as_u64() != Some(cb_tombstone_rev)
    {
        return (FreshnessVerdict::NoToken, None);
    }
    if let Some(v) = obj.get("issued_at")
        && v.as_u64() != Some(decoded.issued_at)
    {
        return (FreshnessVerdict::NoToken, None);
    }
    let expected_server_hex = hex_encode(decoded.server.as_bytes());
    if let Some(v) = obj.get("server")
        && v.as_str() != Some(expected_server_hex.as_str())
    {
        return (FreshnessVerdict::NoToken, None);
    }
    let expected_sig_hex = hex_encode(&decoded.signature.to_bytes());
    if let Some(v) = obj.get("signature")
        && v.as_str() != Some(expected_sig_hex.as_str())
    {
        return (FreshnessVerdict::NoToken, None);
    }

    let mut current = Frontier::new();
    current.insert(
        items_key.clone(),
        InputFrontier::list(current_head_seq, current_tombstone_rev),
    );
    let mut floor = Frontier::new();
    floor.insert(items_key, InputFrontier::list(0, 0));

    let verdict = check_freshness(Some(&decoded), &view_id, server_vk, &current, &floor);
    let verified_frontier = match &verdict {
        FreshnessVerdict::NothingNew => Some(cb_head_seq),
        FreshnessVerdict::Delta { advanced } => advanced
            .iter()
            .find_map(|adv| match adv.after {
                InputFrontier::List { head_seq, .. } if adv.input.as_str() == "items" => {
                    Some(head_seq)
                }
                _ => None,
            })
            .or(Some(cb_head_seq)),
        FreshnessVerdict::NoToken | FreshnessVerdict::Resync => None,
    };
    (verdict, verified_frontier)
}

/// PNG 8-byte signature followed by the mandatory 13-byte `IHDR` chunk header (`00 00 00 0D "IHDR"`).
const PNG_SIG_WITH_IHDR_HEADER: [u8; 16] = [
    0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D', b'R',
];

/// Detect raster image MIME type from magic-byte signatures (`#5342`).
///
/// For PNG, requires both the 8-byte PNG signature and the mandatory 13-byte `IHDR` chunk
/// header (16 bytes total), rejecting truncated 8-byte PNG headers lacking `IHDR`.
pub(crate) fn detect_image_magic(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 16 && bytes.starts_with(&PNG_SIG_WITH_IHDR_HEADER) {
        return Some("image/png");
    }
    if bytes.len() >= 3 && bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if bytes.len() >= 6 && (bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.len() >= 2 && bytes.starts_with(b"BM") {
        return Some("image/bmp");
    }
    None
}

/// Verify that `bytes` match `declared_mime` by `#5342` magic signature,
/// requiring at least 24 bytes for PNG so IHDR width/height fields are present.
pub(crate) fn image_magic_matches(declared_mime: &str, bytes: &[u8]) -> bool {
    let normalized = declared_mime.trim().to_ascii_lowercase();
    let Some(detected) = detect_image_magic(bytes) else {
        return false;
    };
    if normalized == "image/png" && bytes.len() < 24 {
        return false;
    }
    normalized == detected
}

/// Parse PNG IHDR width and height from raw bytes (if valid PNG >= 24 bytes with `IHDR`).
pub(crate) fn parse_png_ihdr_dims(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || !bytes.starts_with(&PNG_SIG_WITH_IHDR_HEADER) {
        return None;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Some((w, h))
}

/// Confine a caller-supplied directory path strictly inside a subdirectory of
/// `std::env::temp_dir()`, rejecting `temp_dir()` itself, path traversal,
/// existing non-directories, and ANY symlink (live OR dangling) along the suffix.
pub(crate) fn confine_temp_dir(raw: &str) -> Result<PathBuf, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("invalid_dir");
    }
    let path = FsPath::new(trimmed);
    if !path.is_absolute() {
        return Err("path_must_be_absolute");
    }
    let mut normalized = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::ParentDir => return Err("path_traversal_refused"),
            Component::CurDir => {}
            other => normalized.push(other.as_os_str()),
        }
    }

    let raw_tmp_root = std::env::temp_dir();
    let tmp_root = raw_tmp_root
        .canonicalize()
        .unwrap_or_else(|_err| raw_tmp_root.clone());

    let rel = normalized
        .strip_prefix(&tmp_root)
        .or_else(|_err| normalized.strip_prefix(&raw_tmp_root))
        .map_err(|_err| "outside_temp_dir")?;

    let mut cur = tmp_root.clone();
    let mut depth = 0usize;
    let mut saw_missing = false;
    for comp in rel.components() {
        let Component::Normal(seg) = comp else {
            return Err("invalid_dir");
        };
        cur.push(seg);
        depth += 1;
        if !saw_missing {
            match std::fs::symlink_metadata(&cur) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() {
                        return Err("symlink_refused");
                    }
                    if !meta.file_type().is_dir() {
                        return Err("not_a_directory");
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    saw_missing = true;
                }
                Err(_) => return Err("metadata_failed"),
            }
        }
    }

    if depth == 0 {
        return Err("outside_temp_dir");
    }

    let final_path = if saw_missing {
        cur
    } else {
        cur.canonicalize().map_err(|_err| "canonicalize_failed")?
    };
    if !final_path.starts_with(&tmp_root) || final_path == tmp_root {
        return Err("outside_temp_dir");
    }
    Ok(final_path)
}

/// Parse URL-encoded `application/x-www-form-urlencoded` body into key/value map.
pub(crate) fn parse_form_urlencoded(raw: &[u8]) -> BTreeMap<String, String> {
    let text = String::from_utf8_lossy(raw);
    let mut map = BTreeMap::new();
    for pair in text.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            let key = urlencoding::decode(&k.replace('+', " "))
                .map_or_else(|_| k.to_owned(), std::borrow::Cow::into_owned);
            let val = urlencoding::decode(&v.replace('+', " "))
                .map_or_else(|_| v.to_owned(), std::borrow::Cow::into_owned);
            map.insert(key, val);
        }
    }
    map
}

/// Serde adapter encoding binary `Vec<u8>` fields as compact standard Base64 strings.
pub(crate) mod serde_bytes_b64 {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD as BASE64_STD;
    use serde::{Deserialize, Deserializer, Serializer};

    pub(crate) fn serialize<S>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&BASE64_STD.encode(bytes))
    }

    pub(crate) fn deserialize<'de, D>(deserializer: D) -> Result<Vec<u8>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let encoded = String::deserialize(deserializer)?;
        BASE64_STD
            .decode(encoded.as_bytes())
            .map_err(serde::de::Error::custom)
    }
}

/// Serde adapter encoding `HashMap<(String, String), Option<String>>` as a sorted
/// JSON array of pairs so `serde_json` never errors on non-string object keys.
pub(crate) mod serde_pair_key_map {
    use std::collections::HashMap;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    type PairMap = HashMap<(String, String), Option<String>>;

    pub(crate) fn serialize<S>(map: &PairMap, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut entries: Vec<(&(String, String), &Option<String>)> = map.iter().collect();
        entries.sort_by(|a, b| a.0.cmp(b.0));
        entries.serialize(serializer)
    }

    pub(crate) fn deserialize<'de, D>(deserializer: D) -> Result<PairMap, D::Error>
    where
        D: Deserializer<'de>,
    {
        let entries = Vec::<((String, String), Option<String>)>::deserialize(deserializer)?;
        Ok(entries.into_iter().collect())
    }
}

