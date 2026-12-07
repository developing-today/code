//! Atlas corpus metadata envelope reader (#19503, C-META-02).
//!
//! Reads one Atlas metadata value (the exact bytes of a metadata file,
//! or the exact UTF-8 bytes of an `atlas_stage.items.meta` value) and
//! returns a projection: compatibility status, a typed view of the
//! declared V1 fields, the `extras` map after relocation, and a report
//! for every value the reader could not project as declared.
//!
//! The contract is the metadata schema design (doc
//! `2026-11-21T17-56-24Z_design_atlas_metadata_schema_v1/note.md`
//! §§2–3.3) and the frozen V1 field registry (#19497,
//! `field-registry-v1.md` in the same folder):
//!
//! - Dispatch on the carried `schema_version`. Every published prior
//!   version is accepted indefinitely; this reader implements V1. A
//!   newer version is preserved and reported unsupported and does not
//!   project (fail-closed); its fields are never guessed.
//! - Legacy unversioned rows (#19497 historical writer shapes) read as
//!   unversioned — never fabricated into V1. Their bag is preserved in
//!   `extras` unpromoted: no key becomes a declared field by inference.
//! - Unknown fields, unknown enum tokens, type mismatches and
//!   non-converting values relocate into `extras` with an
//!   `unknown-field` / `unknown-enum` / `type-mismatch` /
//!   `unconvertible` report. Relocation never overwrites: a colliding
//!   key appends to `extras["$relocated"]` as `{path, value, reason}`.
//! - Coercions are registered and lossless only (the registry's `tags`
//!   and `counts` array coercions), all-or-nothing per value.
//! - Missing, ill-typed or unknown `sensitivity` resolves to the most
//!   restrictive ladder value (`secret-bearing`) with the original
//!   retained in `extras`; this fallback never applies to
//!   `kind` / `area` / `group`.
//! - Reads never rewrite the stored bytes and never mint a new
//!   artifact ID: [`MetadataProjection::artifact_id`] is the exact-byte
//!   identity of design §2 over the bytes handed in, identical before
//!   and after projection. (When #19502's `metadata_identity` helper
//!   lands, the private `exact_byte_id` below should delegate to it;
//!   the contract — hash the exact bytes, never a reserialization —
//!   is the same.)
//!
//! Parsing is bounded: at most [`MAX_INPUT_BYTES`] of input and
//! [`MAX_DEPTH`] of container nesting (counting containers, matching
//! the PM depth convention). Exceeding a budget yields an explicit
//! [`Compatibility::BudgetExceeded`] status; the caller's bytes are
//! untouched and nothing is projected.

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::shards::Tier;

/// The schema version this reader projects.
pub const CURRENT_SCHEMA_VERSION: u64 = 1;
/// Initial profile input budget: 1 MiB.
pub const MAX_INPUT_BYTES: usize = 1 << 20;
/// Initial profile nesting budget, counting containers.
pub const MAX_DEPTH: usize = 32;
/// The most restrictive V1 sensitivity ladder value: the fail-closed
/// resolution for missing, ill-typed or unknown sensitivity.
pub const MOST_RESTRICTIVE_SENSITIVITY: &str = "secret-bearing";
const ITEM_KIND_VALUES: [&str; 3] = ["prose", "code", "config"];

/// Typed inputs shared by every producer of an Atlas staged item
/// envelope. Producer-specific legacy values are kept in `extras`;
/// only fields registered by the item profile are written to
/// `fields`.
#[derive(Debug, Clone, Copy)]
pub struct ItemMetadataV1Input<'a> {
    /// Stable identity inputs; the writer combines these with a
    /// versioned domain separator before hashing.
    pub unit_id: &'a str,
    pub source: &'a str,
    /// The exact text stored in the staged item row.
    pub text: &'a str,
    /// Closed V1 item kind (`prose`, `code`, or `config`).
    pub kind: &'a str,
    /// Closed V1 sensitivity rung.
    pub sensitivity: &'a str,
    /// Descriptive chunker name. V1 deliberately leaves this string
    /// open so chunking implementations can evolve additively.
    pub chunking_strategy: &'a str,
    pub chunk_count: usize,
    pub producer: &'a str,
    pub staged_at: &'a str,
}

/// Map the legacy physical staging tier onto the canonical V1
/// disclosure ladder. Staging continues to store the legacy tier
/// spelling in its dedicated column.
pub fn canonical_sensitivity_for_tier(tier: Tier) -> &'static str {
    match tier {
        Tier::Public => "shareable",
        Tier::Internal => "personal",
        Tier::Secret => "secret-bearing",
    }
}

/// Write one registered V1 item envelope while preserving the
/// producer's prior metadata bag unchanged in `extras`.
pub fn write_item_metadata_v1(
    input: ItemMetadataV1Input<'_>,
    legacy_metadata: &Value,
) -> Result<String> {
    if input.unit_id.is_empty() || input.source.is_empty() {
        return Err(Error::fatal(
            "metadata writer: item identity and source must be non-empty",
        ));
    }
    if !ITEM_KIND_VALUES.contains(&input.kind) {
        return Err(Error::fatal(format!(
            "metadata writer: unknown V1 item kind {:?}",
            input.kind
        )));
    }
    if !SENSITIVITY_VALUES.contains(&input.sensitivity) {
        return Err(Error::fatal(format!(
            "metadata writer: unknown V1 sensitivity {:?}",
            input.sensitivity
        )));
    }
    let Value::Object(extras) = legacy_metadata else {
        return Err(Error::fatal(
            "metadata writer: producer legacy metadata must be an object",
        ));
    };

    let stable_identity = format!("atlas-item-id/v1\n{}\n{}", input.unit_id, input.source);
    let mut chunking = Map::new();
    chunking.insert(
        "strategy".to_string(),
        Value::String(input.chunking_strategy.to_string()),
    );
    chunking.insert(
        "chunk_count".to_string(),
        Value::from(input.chunk_count as u64),
    );
    let mut provenance = Map::new();
    provenance.insert(
        "producer".to_string(),
        Value::String(input.producer.to_string()),
    );
    provenance.insert(
        "staged_at".to_string(),
        Value::String(input.staged_at.to_string()),
    );
    let mut fields = Map::new();
    fields.insert(
        "identity".to_string(),
        Value::String(exact_byte_id(stable_identity.as_bytes())),
    );
    fields.insert(
        "content_hash".to_string(),
        Value::String(exact_byte_id(input.text.as_bytes())),
    );
    fields.insert(
        "source".to_string(),
        Value::String(input.source.to_string()),
    );
    fields.insert("kind".to_string(), Value::String(input.kind.to_string()));
    fields.insert(
        "sensitivity".to_string(),
        Value::String(input.sensitivity.to_string()),
    );
    fields.insert("chunking".to_string(), Value::Object(chunking));
    fields.insert("provenance".to_string(), Value::Object(provenance));

    Ok(serde_json::json!({
        "schema_version": CURRENT_SCHEMA_VERSION,
        "fields": fields,
        "extras": extras,
    })
    .to_string())
}

/// Return the preserved producer bag for a clean V1 envelope or a
/// legacy unversioned row. Malformed, unsupported, or lossy metadata
/// is never treated as an unchanged source record.
pub fn compatibility_extras(exact_bytes: &[u8]) -> Option<Map<String, Value>> {
    let projection = project_metadata(exact_bytes);
    match projection.status {
        Compatibility::LegacyUnversioned => Some(projection.extras),
        Compatibility::Current if projection.reports.is_empty() => Some(projection.extras),
        Compatibility::Current
        | Compatibility::UnsupportedVersion
        | Compatibility::MalformedVersion
        | Compatibility::BudgetExceeded
        | Compatibility::MalformedDocument => None,
    }
}

const KIND_VALUES: [&str; 3] = ["prose", "code", "config"];
const SENSITIVITY_VALUES: [&str; 4] = ["shareable", "personal", "local-only", "secret-bearing"];
const AREA_REGISTERED: [&str; 1] = ["atlas"];
const GROUP_REGISTERED: [&str; 1] = ["ingest"];

/// Why a value was relocated into `extras`, or a status was reported.
/// The string forms are the doctrine's reason tokens (§3.2), plus
/// reader-status tokens for reports that are not relocations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportReason {
    /// Key not declared by the V1 registry.
    UnknownField,
    /// Token not in the field's enum inventory.
    UnknownEnum,
    /// Value's JSON type does not match the declared type.
    TypeMismatch,
    /// A registered coercion could not convert the whole value.
    Unconvertible,
    /// `sensitivity` was absent; the restrictive fallback was applied.
    MissingSensitivity,
    /// No `schema_version`: a legacy unversioned bag.
    Unversioned,
    /// `schema_version` newer than this reader.
    UnsupportedVersion,
    /// `schema_version` present but not a positive integer.
    MalformedVersion,
    /// Input or depth budget exceeded.
    BudgetExceeded,
    /// Input is not a JSON object.
    MalformedDocument,
}

impl ReportReason {
    pub fn as_str(self) -> &'static str {
        match self {
            ReportReason::UnknownField => "unknown-field",
            ReportReason::UnknownEnum => "unknown-enum",
            ReportReason::TypeMismatch => "type-mismatch",
            ReportReason::Unconvertible => "unconvertible",
            ReportReason::MissingSensitivity => "missing-sensitivity",
            ReportReason::Unversioned => "unversioned",
            ReportReason::UnsupportedVersion => "unsupported-version",
            ReportReason::MalformedVersion => "malformed-version",
            ReportReason::BudgetExceeded => "budget-exceeded",
            ReportReason::MalformedDocument => "malformed-document",
        }
    }
}

/// One observation from a read: a relocation or a status decision.
/// `path` is the source path of the value concerned (for example
/// `fields.kind` or `chunking.chunk_count`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectionReport {
    pub path: String,
    pub reason: ReportReason,
}

/// Compatibility of the read value with this reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compatibility {
    /// A V1 envelope; `fields` carries the typed projection.
    Current,
    /// No `schema_version`: a legacy bag, preserved unpromoted.
    LegacyUnversioned,
    /// `schema_version` is newer than this reader; not projected.
    UnsupportedVersion,
    /// `schema_version` is present but not a positive integer.
    MalformedVersion,
    /// The input or depth budget was exceeded; not projected.
    BudgetExceeded,
    /// The input is not a JSON object; not projected.
    MalformedDocument,
}

/// The result of reading one Atlas metadata value.
#[derive(Debug, Clone, PartialEq)]
pub struct MetadataProjection {
    /// Exact-byte identity (design §2): `sha256:` + lowercase hex of
    /// SHA-256 over the bytes handed to [`project_metadata`]. The same
    /// ID is returned whatever the projection outcome; a projected
    /// read never re-mints it.
    pub artifact_id: String,
    pub status: Compatibility,
    /// The carried version, when one was present and well-formed.
    pub schema_version: Option<u64>,
    /// The typed view of the declared fields, for
    /// [`Compatibility::Current`] reads only. Absent declared fields
    /// stay absent (missing is not false), except `sensitivity`,
    /// which always resolves (see the module docs).
    pub fields: Option<Map<String, Value>>,
    /// Preserved data: the input's own `extras` plus every relocated
    /// value, keyed by original field name/path, with collisions in
    /// the reserved `$relocated` array.
    pub extras: Map<String, Value>,
    pub reports: Vec<ProjectionReport>,
}

fn exact_byte_id(exact_bytes: &[u8]) -> String {
    let digest = Sha256::digest(exact_bytes);
    let mut id = String::with_capacity("sha256:".len() + 64);
    id.push_str("sha256:");
    for byte in digest {
        use std::fmt::Write as _;
        write!(&mut id, "{byte:02x}").expect("writing to String cannot fail");
    }
    id
}

/// Maximum container nesting in `bytes`, counting `{`/`[` openers
/// outside strings. Iterative, so measuring depth cannot itself
/// overflow the stack.
fn container_depth(bytes: &[u8]) -> usize {
    let mut depth = 0usize;
    let mut max = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for &b in bytes {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' | b'[' => {
                depth += 1;
                max = max.max(depth);
            }
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    max
}

fn is_sha256_id(value: &str) -> bool {
    match value.strip_prefix("sha256:") {
        Some(hex) => {
            hex.len() == 64
                && hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }
        None => false,
    }
}

fn as_nonnegative_int(value: &Value) -> Option<u64> {
    value
        .as_u64()
        .or_else(|| value.as_i64().filter(|&n| n >= 0).map(|n| n as u64))
}

fn as_positive_int(value: &Value) -> Option<u64> {
    as_nonnegative_int(value).filter(|&n| n >= 1)
}

/// Append `value` to `extras` under `key`, never overwriting: on a
/// collision with a different existing value, the existing value
/// stays and the relocated value is appended to the reserved
/// `$relocated` array as `{path, value, reason}` (§3.2).
fn relocate(
    extras: &mut Map<String, Value>,
    key: &str,
    path: &str,
    value: Value,
    reason: ReportReason,
    reports: &mut Vec<ProjectionReport>,
) {
    reports.push(ProjectionReport {
        path: path.to_string(),
        reason,
    });
    match extras.get(key) {
        None => {
            extras.insert(key.to_string(), value);
        }
        Some(existing) if *existing == value => {
            // Already preserved identically; nothing to add.
        }
        Some(_) => {
            let entry = serde_json::json!({
                "path": path,
                "value": value,
                "reason": reason.as_str(),
            });
            let has_array = matches!(extras.get("$relocated"), Some(Value::Array(_)));
            if !has_array {
                // No reserved array yet. A non-array already sitting
                // at the reserved key is preserved as its first
                // entry; then the new entry is appended.
                let mut items = Vec::new();
                if let Some(prior) = extras.remove("$relocated") {
                    items.push(serde_json::json!({
                        "path": "$relocated",
                        "value": prior,
                        "reason": ReportReason::UnknownField.as_str(),
                    }));
                }
                extras.insert("$relocated".to_string(), Value::Array(items));
            }
            if let Some(Value::Array(items)) = extras.get_mut("$relocated") {
                items.push(entry);
            }
        }
    }
}

fn relocate_field(
    extras: &mut Map<String, Value>,
    name: &str,
    value: Value,
    reason: ReportReason,
    reports: &mut Vec<ProjectionReport>,
) {
    relocate(
        extras,
        name,
        &format!("fields.{name}"),
        value,
        reason,
        reports,
    );
}

/// Validate an all-strings object subfield (for example `embedder`):
/// every required key present with a string value. Unknown subkeys
/// are preserved in place — they are context, not declared fields.
fn string_object_ok(value: &Value, required: &[&str]) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    required
        .iter()
        .all(|k| obj.get(*k).is_some_and(Value::is_string))
}

/// Project one declared field. Returns the typed value to keep in
/// the view, or relocates the original into `extras` and returns
/// `None`. `sensitivity` is handled by the caller (it resolves
/// instead of disappearing).
fn project_field(
    name: &str,
    value: Value,
    extras: &mut Map<String, Value>,
    reports: &mut Vec<ProjectionReport>,
) -> Option<Value> {
    match name {
        "identity" | "content_hash" | "item" => {
            if value.as_str().is_some_and(is_sha256_id) {
                Some(value)
            } else {
                relocate_field(extras, name, value, ReportReason::TypeMismatch, reports);
                None
            }
        }
        "source" => {
            if value.is_string() {
                Some(value)
            } else {
                relocate_field(extras, name, value, ReportReason::TypeMismatch, reports);
                None
            }
        }
        "kind" => match value.as_str() {
            Some(token) if KIND_VALUES.contains(&token) => Some(value),
            Some(_) => {
                relocate_field(extras, name, value, ReportReason::UnknownEnum, reports);
                None
            }
            None => {
                relocate_field(extras, name, value, ReportReason::TypeMismatch, reports);
                None
            }
        },
        "area" | "group" => {
            let registered = if name == "area" {
                &AREA_REGISTERED
            } else {
                &GROUP_REGISTERED
            };
            match value.as_str() {
                Some(token) if registered.contains(&token) => Some(value),
                Some(_) => {
                    relocate_field(extras, name, value, ReportReason::UnknownEnum, reports);
                    None
                }
                None => {
                    relocate_field(extras, name, value, ReportReason::TypeMismatch, reports);
                    None
                }
            }
        }
        "chunking" => {
            let ok = value.as_object().is_some_and(|obj| {
                obj.get("strategy").is_some_and(Value::is_string)
                    && obj
                        .get("chunk_count")
                        .is_some_and(|v| as_nonnegative_int(v).is_some())
            });
            if ok {
                Some(value)
            } else {
                relocate_field(extras, name, value, ReportReason::TypeMismatch, reports);
                None
            }
        }
        "chunk" => {
            let ok = value.as_object().is_some_and(|obj| {
                obj.get("index")
                    .is_some_and(|v| as_nonnegative_int(v).is_some())
                    && obj.get("of").is_some_and(|v| as_positive_int(v).is_some())
            });
            if ok {
                Some(value)
            } else {
                relocate_field(extras, name, value, ReportReason::TypeMismatch, reports);
                None
            }
        }
        "embedder" => {
            if string_object_ok(&value, &["id", "model", "model_revision"]) {
                Some(value)
            } else {
                relocate_field(extras, name, value, ReportReason::TypeMismatch, reports);
                None
            }
        }
        "provenance" => {
            let ok = value
                .as_object()
                .is_some_and(|obj| obj.values().all(Value::is_string));
            if ok {
                Some(value)
            } else {
                relocate_field(extras, name, value, ReportReason::TypeMismatch, reports);
                None
            }
        }
        "dims" => {
            if as_positive_int(&value).is_some() {
                Some(value)
            } else {
                relocate_field(extras, name, value, ReportReason::TypeMismatch, reports);
                None
            }
        }
        "classifications" => {
            let ok = value.as_array().is_some_and(|items| {
                items
                    .iter()
                    .all(|item| string_object_ok(item, &["scheme", "label"]))
            });
            if ok {
                Some(value)
            } else {
                relocate_field(extras, name, value, ReportReason::TypeMismatch, reports);
                None
            }
        }
        "tags" => {
            // Registered lossless coercion: an integer array becomes
            // its canonical decimal string array (§3.2, registry).
            let Some(items) = value.as_array() else {
                relocate_field(extras, name, value, ReportReason::TypeMismatch, reports);
                return None;
            };
            if items.iter().all(Value::is_string) {
                Some(value)
            } else if items.iter().all(|v| v.is_i64() || v.is_u64()) {
                let converted: Vec<Value> = items
                    .iter()
                    .map(|v| {
                        Value::String(
                            v.as_i64()
                                .map(|n| n.to_string())
                                .unwrap_or_else(|| v.to_string()),
                        )
                    })
                    .collect();
                Some(Value::Array(converted))
            } else {
                relocate_field(extras, name, value, ReportReason::Unconvertible, reports);
                None
            }
        }
        "counts" => {
            // Registered lossless coercion: a string array becomes
            // an integer array only if every element parses exactly
            // and re-encodes to the same string (§3.2, registry).
            let Some(items) = value.as_array() else {
                relocate_field(extras, name, value, ReportReason::TypeMismatch, reports);
                return None;
            };
            if items.iter().all(|v| v.is_i64() || v.is_u64()) {
                Some(value)
            } else if items.iter().all(Value::is_string) {
                let mut converted = Vec::with_capacity(items.len());
                for item in items {
                    let token = item.as_str().expect("checked string");
                    let parsed = token
                        .parse::<i64>()
                        .map(Value::from)
                        .or_else(|_| token.parse::<u64>().map(Value::from));
                    match parsed {
                        Ok(number) if number.to_string() == token => {
                            converted.push(number);
                        }
                        _ => {
                            relocate_field(
                                extras,
                                name,
                                value,
                                ReportReason::Unconvertible,
                                reports,
                            );
                            return None;
                        }
                    }
                }
                Some(Value::Array(converted))
            } else {
                relocate_field(extras, name, value, ReportReason::Unconvertible, reports);
                None
            }
        }
        _ => {
            relocate_field(extras, name, value, ReportReason::UnknownField, reports);
            None
        }
    }
}

/// Read one Atlas metadata value from its exact bytes and project it
/// per the module docs. The input is never modified.
pub fn project_metadata(exact_bytes: &[u8]) -> MetadataProjection {
    let artifact_id = exact_byte_id(exact_bytes);
    let mut reports = Vec::new();
    let bare =
        |status: Compatibility, schema_version: Option<u64>, reports: Vec<ProjectionReport>| {
            MetadataProjection {
                artifact_id: artifact_id.clone(),
                status,
                schema_version,
                fields: None,
                extras: Map::new(),
                reports,
            }
        };

    if exact_bytes.len() > MAX_INPUT_BYTES {
        reports.push(ProjectionReport {
            path: String::new(),
            reason: ReportReason::BudgetExceeded,
        });
        return bare(Compatibility::BudgetExceeded, None, reports);
    }
    if container_depth(exact_bytes) > MAX_DEPTH {
        reports.push(ProjectionReport {
            path: String::new(),
            reason: ReportReason::BudgetExceeded,
        });
        return bare(Compatibility::BudgetExceeded, None, reports);
    }
    let Ok(parsed) = serde_json::from_slice::<Value>(exact_bytes) else {
        reports.push(ProjectionReport {
            path: String::new(),
            reason: ReportReason::MalformedDocument,
        });
        return bare(Compatibility::MalformedDocument, None, reports);
    };
    let Some(object) = parsed.as_object() else {
        reports.push(ProjectionReport {
            path: String::new(),
            reason: ReportReason::MalformedDocument,
        });
        return bare(Compatibility::MalformedDocument, None, reports);
    };

    let Some(version_value) = object.get("schema_version") else {
        // Legacy unversioned bag (#19497 historical shapes): preserve
        // the whole bag in extras, promote nothing.
        reports.push(ProjectionReport {
            path: String::new(),
            reason: ReportReason::Unversioned,
        });
        return MetadataProjection {
            artifact_id: artifact_id.clone(),
            status: Compatibility::LegacyUnversioned,
            schema_version: None,
            fields: None,
            extras: object.clone(),
            reports,
        };
    };
    let Some(version) = version_value
        .as_u64()
        .filter(|&v| v >= 1)
        .or_else(|| version_value.as_i64().filter(|&v| v >= 1).map(|v| v as u64))
    else {
        reports.push(ProjectionReport {
            path: "schema_version".to_string(),
            reason: ReportReason::MalformedVersion,
        });
        return bare(Compatibility::MalformedVersion, None, reports);
    };
    if version > CURRENT_SCHEMA_VERSION {
        reports.push(ProjectionReport {
            path: "schema_version".to_string(),
            reason: ReportReason::UnsupportedVersion,
        });
        return bare(Compatibility::UnsupportedVersion, Some(version), reports);
    }

    // V1 projection.
    let mut extras: Map<String, Value> = match object.get("extras") {
        Some(Value::Object(map)) => map.clone(),
        Some(other) => {
            let mut map = Map::new();
            relocate(
                &mut map,
                "extras",
                "extras",
                other.clone(),
                ReportReason::TypeMismatch,
                &mut reports,
            );
            map
        }
        None => Map::new(),
    };

    // Unknown top-level keys are retained in root extras (§3.1);
    // `$`-prefixed keys are reserved and relocate the same way.
    for (key, value) in object {
        if matches!(key.as_str(), "schema_version" | "fields" | "extras") {
            continue;
        }
        relocate(
            &mut extras,
            key,
            key,
            value.clone(),
            ReportReason::UnknownField,
            &mut reports,
        );
    }

    let fields_in: Map<String, Value> = match object.get("fields") {
        Some(Value::Object(map)) => map.clone(),
        Some(other) => {
            relocate(
                &mut extras,
                "fields",
                "fields",
                other.clone(),
                ReportReason::TypeMismatch,
                &mut reports,
            );
            Map::new()
        }
        None => Map::new(),
    };

    let mut typed = Map::new();
    let mut sensitivity: Option<Value> = None;
    for (name, value) in &fields_in {
        if name.starts_with('$') {
            relocate(
                &mut extras,
                name,
                &format!("fields.{name}"),
                value.clone(),
                ReportReason::UnknownField,
                &mut reports,
            );
            continue;
        }
        if name == "sensitivity" {
            sensitivity = Some(value.clone());
            continue;
        }
        if let Some(projected) = project_field(name, value.clone(), &mut extras, &mut reports) {
            typed.insert(name.clone(), projected);
        }
    }
    // Sensitivity always resolves (§3.1): a valid ladder token is
    // kept; anything else — or its absence — resolves to the most
    // restrictive value with the original retained in extras. This
    // fallback never applies to kind/area/group.
    match sensitivity {
        Some(value) => match value.as_str() {
            Some(token) if SENSITIVITY_VALUES.contains(&token) => {
                typed.insert("sensitivity".to_string(), value);
            }
            Some(_) => {
                relocate_field(
                    &mut extras,
                    "sensitivity",
                    value,
                    ReportReason::UnknownEnum,
                    &mut reports,
                );
                typed.insert(
                    "sensitivity".to_string(),
                    Value::String(MOST_RESTRICTIVE_SENSITIVITY.to_string()),
                );
            }
            None => {
                relocate_field(
                    &mut extras,
                    "sensitivity",
                    value,
                    ReportReason::TypeMismatch,
                    &mut reports,
                );
                typed.insert(
                    "sensitivity".to_string(),
                    Value::String(MOST_RESTRICTIVE_SENSITIVITY.to_string()),
                );
            }
        },
        None => {
            reports.push(ProjectionReport {
                path: "fields.sensitivity".to_string(),
                reason: ReportReason::MissingSensitivity,
            });
            typed.insert(
                "sensitivity".to_string(),
                Value::String(MOST_RESTRICTIVE_SENSITIVITY.to_string()),
            );
        }
    }

    MetadataProjection {
        artifact_id,
        status: Compatibility::Current,
        schema_version: Some(version),
        fields: Some(typed),
        extras,
        reports,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    // In-package mirror of the design fixture (see fixtures/README.md):
    // the Nix package source tree is rooted at pkgs/atlas-search, so a
    // repo-root-relative path escapes it and the checkPhase cannot
    // compile (code#20631).
    const FIXTURES: &str = include_str!("../fixtures/atlas-metadata-v1.json");

    fn reference_id(bytes: &[u8]) -> String {
        let digest = Sha256::digest(bytes);
        let mut hex = String::with_capacity(64);
        for byte in digest {
            use std::fmt::Write as _;
            write!(&mut hex, "{byte:02x}").expect("writing to String cannot fail");
        }
        format!("sha256:{hex}")
    }

    fn fixture_cases() -> Vec<Value> {
        let set: Value = serde_json::from_str(FIXTURES).unwrap();
        set["cases"].as_array().unwrap().clone()
    }

    #[test]
    fn non_executable_fixture_cases_project_exactly_to_doctrine() {
        let mut seen = 0;
        for case in fixture_cases() {
            let Some(expected) = case.get("doctrine_projection") else {
                continue;
            };
            seen += 1;
            let bytes = serde_json::to_vec(&case["object"]).unwrap();
            let projection = project_metadata(&bytes);
            assert_eq!(projection.status, Compatibility::Current, "{case}");
            let fields = projection.fields.expect("typed view");
            assert_eq!(
                Value::Object(fields),
                expected["fields"],
                "fields for {}",
                case["id"]
            );
            assert_eq!(
                Value::Object(projection.extras),
                expected["extras"],
                "extras for {}",
                case["id"]
            );
            let reason = expected["reason"].as_str().unwrap();
            assert!(
                projection
                    .reports
                    .iter()
                    .any(|r| r.reason.as_str() == reason),
                "report {reason} for {}",
                case["id"]
            );
        }
        assert_eq!(seen, 3, "the three non-executable fixture cases");
    }

    #[test]
    fn executable_fixture_cases_keep_bytes_and_id() {
        for case in fixture_cases() {
            if case["executable"] != Value::Bool(true) {
                continue;
            }
            let meta = case["stage_row"]["meta"].as_str().unwrap();
            let bytes = meta.as_bytes();
            let before = bytes.to_vec();
            let projection = project_metadata(bytes);
            assert_eq!(bytes, before.as_slice(), "input bytes unchanged");
            assert_eq!(projection.artifact_id, reference_id(bytes));
            if case["id"] == "atlas-stage-v1-producer-meta" {
                assert_eq!(projection.status, Compatibility::LegacyUnversioned);
                assert!(projection.fields.is_none());
            } else {
                assert_eq!(projection.status, Compatibility::Current, "{}", case["id"]);
            }
        }
    }

    #[test]
    fn item_envelope_legacy_tier_sensitivity_fails_closed() {
        // The item-envelope fixture carries `internal`, the legacy
        // physical Tier — not a V1 ladder value. The reader must not
        // relabel it: it resolves to secret-bearing and the original
        // token is retained in extras.
        let case = fixture_cases()
            .into_iter()
            .find(|c| c["id"] == "atlas-v1-item-envelope")
            .unwrap();
        let meta = case["stage_row"]["meta"].as_str().unwrap();
        let projection = project_metadata(meta.as_bytes());
        let fields = projection.fields.unwrap();
        assert_eq!(
            fields["sensitivity"],
            Value::String("secret-bearing".into())
        );
        assert_eq!(
            projection.extras["sensitivity"],
            Value::String("internal".into())
        );
    }

    #[test]
    fn newer_version_is_reported_and_not_projected() {
        let projection =
            project_metadata(br#"{"schema_version":2,"fields":{"kind":"prose"},"extras":{}}"#);
        assert_eq!(projection.status, Compatibility::UnsupportedVersion);
        assert_eq!(projection.schema_version, Some(2));
        assert!(projection.fields.is_none());
    }

    #[test]
    fn malformed_version_fails_closed() {
        for raw in [
            br#"{"schema_version":"1","fields":{},"extras":{}}"#.as_slice(),
            br#"{"schema_version":0,"fields":{},"extras":{}}"#.as_slice(),
            br#"{"schema_version":1.5,"fields":{},"extras":{}}"#.as_slice(),
        ] {
            let projection = project_metadata(raw);
            assert_eq!(projection.status, Compatibility::MalformedVersion);
            assert!(projection.fields.is_none());
        }
    }

    #[test]
    fn legacy_unversioned_is_not_fabricated_into_v1() {
        let projection = project_metadata(br#"{"kind":"prose","chunks":3}"#);
        assert_eq!(projection.status, Compatibility::LegacyUnversioned);
        assert_eq!(projection.schema_version, None);
        assert!(projection.fields.is_none());
        assert_eq!(projection.extras["kind"], Value::String("prose".into()));
    }

    #[test]
    fn missing_sensitivity_resolves_restrictive_without_extras_entry() {
        let projection =
            project_metadata(br#"{"schema_version":1,"fields":{"kind":"prose"},"extras":{}}"#);
        let fields = projection.fields.unwrap();
        assert_eq!(
            fields["sensitivity"],
            Value::String("secret-bearing".into())
        );
        assert!(!projection.extras.contains_key("sensitivity"));
        assert!(
            projection
                .reports
                .iter()
                .any(|r| r.reason == ReportReason::MissingSensitivity)
        );
    }

    #[test]
    fn relocation_collision_keeps_both_values() {
        let projection = project_metadata(
            br#"{"schema_version":1,"fields":{"kind":"hologram","sensitivity":"personal"},"extras":{"kind":"prose"}}"#,
        );
        assert_eq!(
            projection.extras["kind"],
            Value::String("prose".into()),
            "existing extras value stays"
        );
        let relocated = projection.extras["$relocated"].as_array().unwrap();
        assert_eq!(relocated.len(), 1);
        assert_eq!(relocated[0]["value"], Value::String("hologram".into()));
        assert_eq!(relocated[0]["path"], Value::String("fields.kind".into()));
        assert_eq!(relocated[0]["reason"], Value::String("unknown-enum".into()));
    }

    #[test]
    fn oversized_and_deep_inputs_are_budget_rejected() {
        let big = vec![b' '; MAX_INPUT_BYTES + 1];
        assert_eq!(project_metadata(&big).status, Compatibility::BudgetExceeded);
        let mut deep = String::new();
        for _ in 0..(MAX_DEPTH + 4) {
            deep.push('[');
        }
        for _ in 0..(MAX_DEPTH + 4) {
            deep.push(']');
        }
        assert_eq!(
            project_metadata(deep.as_bytes()).status,
            Compatibility::BudgetExceeded
        );
    }

    #[test]
    fn counts_coercion_requires_exact_reencoding() {
        let projection = project_metadata(
            br#"{"schema_version":1,"fields":{"counts":["10","-3","007"],"sensitivity":"personal"},"extras":{}}"#,
        );
        // "007" parses but re-encodes as "7": the whole value relocates.
        assert!(projection.fields.unwrap().get("counts").is_none());
        assert_eq!(
            projection.extras["counts"],
            serde_json::json!(["10", "-3", "007"])
        );
    }

    proptest! {
        /// (a) Unknown fields and unknown enum tokens survive a read
        /// unchanged, in extras or in the $relocated array.
        #[test]
        fn unknown_fields_and_enums_round_trip(
            key in "[a-z]{3,8}",
            token in "[a-z]{3,8}",
        ) {
            prop_assume!(!matches!(key.as_str(),
                "identity"|"content_hash"|"item"|"source"|"kind"|"area"|"group"
                |"sensitivity"|"chunking"|"chunk"|"embedder"|"provenance"|"dims"
                |"classifications"|"tags"|"counts"));
            prop_assume!(!KIND_VALUES.contains(&token.as_str()));
            let object = serde_json::json!({
                "schema_version": 1,
                "fields": {"kind": token, key.clone(): {"nested": [1, 2]}, "sensitivity": "personal"},
                "extras": {},
            });
            let bytes = serde_json::to_vec(&object).unwrap();
            let projection = project_metadata(&bytes);
            let extras = &projection.extras;
            let kind_kept = extras.get("kind")
                .is_some_and(|v| v.as_str() == Some(token.as_str()));
            let key_kept = extras.get(&key)
                .is_some_and(|v| *v == object["fields"][key.as_str()]);
            let in_relocated = extras.get("$relocated")
                .and_then(Value::as_array)
                .is_some_and(|items| items.iter().any(|e| e["value"] == Value::String(token.clone()))
                    && items.iter().any(|e| e["value"] == object["fields"][key.as_str()]));
            prop_assert!(kind_kept || in_relocated);
            prop_assert!(key_kept || in_relocated);
        }

        /// (d) An unknown sensitivity token never widens: the typed
        /// view always resolves to the most restrictive value.
        #[test]
        fn sensitivity_fallback_never_widens(token in "[a-z]{1,12}") {
            prop_assume!(!SENSITIVITY_VALUES.contains(&token.as_str()));
            let object = serde_json::json!({
                "schema_version": 1,
                "fields": {"sensitivity": token},
                "extras": {},
            });
            let bytes = serde_json::to_vec(&object).unwrap();
            let projection = project_metadata(&bytes);
            let fields = projection.fields.unwrap();
            prop_assert_eq!(fields["sensitivity"].as_str(), Some(MOST_RESTRICTIVE_SENSITIVITY));
        }

        /// (e) Projection never changes the artifact ID and never
        /// mutates the input bytes.
        #[test]
        fn projection_preserves_id_and_bytes(
            bytes in prop::collection::vec(any::<u8>(), 0..2048),
        ) {
            let before = bytes.clone();
            let projection = project_metadata(&bytes);
            prop_assert_eq!(bytes.as_slice(), before.as_slice());
            prop_assert_eq!(projection.artifact_id, reference_id(&bytes));
        }

        /// (c) counts coercion is lossless or whole-value relocation:
        /// a projected counts array re-encodes exactly to the input
        /// tokens; otherwise the original array sits in extras.
        #[test]
        fn counts_coercion_is_lossless_or_relocates(
            tokens in prop::collection::vec("[0-9x-]{1,4}", 0..6),
        ) {
            let object = serde_json::json!({
                "schema_version": 1,
                "fields": {"counts": tokens, "sensitivity": "personal"},
                "extras": {},
            });
            let bytes = serde_json::to_vec(&object).unwrap();
            let projection = project_metadata(&bytes);
            let fields = projection.fields.unwrap();
            if let Some(counts) = fields.get("counts") {
                let reencoded: Vec<String> = counts.as_array().unwrap()
                    .iter().map(|v| v.to_string()).collect();
                prop_assert_eq!(reencoded, tokens);
            } else {
                prop_assert_eq!(
                    &projection.extras["counts"],
                    &object["fields"]["counts"],
                );
            }
        }
    }
}
