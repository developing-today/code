//! The `atlas.vfs-location/v1` location-record profile (#18487).
//!
//! Design of record: `doc/2026-11-25T01-14-10Z_design_atlas_vfs_h1_location_profile_14177/note.md`
//! (H1, #14177), parent design `doc/2026-11-24_design_atlas_vfs_workstream_h_9100.md`
//! §3 and §12 item 1. This module is the one Rust reading of that
//! profile; the VFS tables, the projector and the offline export
//! (#18488–#18490) build on it.
//!
//! A record is a #9095 Atlas Metadata object,
//! `{"schema_version": 1, "fields": {…}, "extras": {…}}`. [`project`]
//! reads it under the profile and returns a [`Projection`]: the typed
//! [`LocationView`], the `extras` after every relocation, one
//! [`Report`] per relocation or missing field, and whether the record
//! is projectable (may become a serving row).
//!
//! The profile has two layers (note §2):
//!
//! - the **assertion core**, the fields of the #9115 sidecar
//!   `LocationAssertion` in the same encodings, which form identity
//!   and authority; and
//! - **presentation**, optional browsing fields (`display_path`,
//!   `filename`, `host`, `produced_by`, `archive_member`) that are
//!   never identity and never authority. `host` and `filename` are
//!   always derived from the locator (note §5), and a supplied value
//!   that disagrees is relocated, never trusted.
//!
//! Failures follow note §6: a bad value is moved to `extras` with a
//! reason and never coerced. An unknown locator tag or `access_class`
//! token is kept in `extras` and blocks projection; `access_class`
//! reads as `scope` in that case, which never widens visibility.
//!
//! Identity (note §7) is ([`namespace`](LocationView::namespace),
//! tenant scope, content id, locator): the locator is part of
//! identity, so a moved file is a new identity plus a delete
//! tombstone for the old one. [`Projection::identity`] gives it.
//!
//! The golden vectors beside the design note are checked by
//! `tests/vfs_location.rs`, with the same verdicts as the design's
//! `fixtures/check_profile.py` reference projection.

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::hex::hex_encode;
use crate::location_ref::{LocationError, LocatorKind, TypedLocator};

/// The profile id.
pub const PROFILE_ID: &str = "atlas.vfs-location/v1";

/// The only `schema_version` this profile reads.
pub const SCHEMA_VERSION: u64 = 1;

/// Longest label, in UTF-8 bytes (the #9115 `MAX_LABEL_BYTES`).
pub const MAX_LABEL_BYTES: usize = 256;

/// The reserved separator between an archive's path and a member's
/// path in a `display_path` (`/2026-11.tar!/photos/geordi.png`).
pub const MEMBER_SEPARATOR: &str = "!/";

/// Required assertion-core fields.
pub const CORE_REQUIRED: [&str; 7] = [
    "content_id",
    "locator",
    "namespace",
    "tenant_scope",
    "observed_at",
    "access_class",
    "signer",
];

/// Optional assertion-core fields.
pub const CORE_OPTIONAL: [&str; 2] = ["occurrence_ref", "source_version_ref"];

/// Presentation fields.
pub const PRESENTATION: [&str; 5] = [
    "display_path",
    "filename",
    "host",
    "produced_by",
    "archive_member",
];

/// Content-id profiles a `content_id` may name.
pub const CONTENT_ID_PROFILES: [&str; 2] = ["raw-blake3-256", "atlas-chunk-sha256-utf8"];

/// Hex digits in a `content_id` digest.
const CONTENT_ID_HEX_LEN: usize = 64;

/// The closed `access_class` registry (note §6). It is fail-closed: a
/// missing or unknown value reads as [`AccessClass::FALLBACK`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccessClass {
    /// Visible to anyone allowed to query the namespace.
    Public,
    /// Private within the caller-authorized scope.
    Scope,
    /// Stored but not yet verified; projects with state `unverified`.
    StoredUnverified,
}

impl AccessClass {
    /// What a missing or unknown value reads as: never wider than
    /// the caller's scope (A-9115.2).
    pub const FALLBACK: Self = Self::Scope;

    /// The wire token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Scope => "scope",
            Self::StoredUnverified => "stored_unverified",
        }
    }

    /// Parses a wire token. Anything outside the registry is `None`.
    #[must_use]
    pub fn parse(token: &str) -> Option<Self> {
        match token {
            "public" => Some(Self::Public),
            "scope" => Some(Self::Scope),
            "stored_unverified" => Some(Self::StoredUnverified),
            _ => None,
        }
    }
}

/// Why a field was relocated or reported (note §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    /// A field the registry does not declare. Still projectable.
    UnknownField,
    /// A required core field is absent. Reported only; not projectable.
    MissingRequired,
    /// A value of the wrong type or a malformed value.
    TypeMismatch,
    /// A token outside a closed enum, or an unknown locator tag.
    UnknownEnum,
    /// A supplied value that contradicts its derivation, or an
    /// archive member where none may be.
    Unconvertible,
    /// A `schema_version` other than [`SCHEMA_VERSION`].
    UnsupportedVersion,
}

impl Reason {
    /// The reason token used in `extras` and reports.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnknownField => "unknown-field",
            Self::MissingRequired => "missing-required",
            Self::TypeMismatch => "type-mismatch",
            Self::UnknownEnum => "unknown-enum",
            Self::Unconvertible => "unconvertible",
            Self::UnsupportedVersion => "unsupported-version",
        }
    }
}

/// One relocation or missing field, in the order the profile checks
/// fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// The field, by bare name.
    pub path: String,
    /// Why.
    pub reason: Reason,
}

impl Report {
    fn new(path: &str, reason: Reason) -> Self {
        Self {
            path: path.to_owned(),
            reason,
        }
    }

    /// The `{path, reason}` JSON form used by the golden vectors.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("path".to_owned(), Value::from(self.path.as_str()));
        out.insert("reason".to_owned(), Value::from(self.reason.as_str()));
        Value::Object(out)
    }
}

/// A member inside an archive, for the byte-range fetch pattern
/// (#3125). Valid only on `r2` and `laptop` locators.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveMember {
    /// The member's path inside the archive: relative, non-empty.
    pub path: String,
    /// Byte offset of the member in the archive.
    pub offset: u64,
    /// Length of the member in bytes.
    pub length: u64,
}

impl ArchiveMember {
    /// Reads `{"path", "offset", "length"}` exactly.
    fn read(value: &Value, kind: Option<LocatorKind>) -> Option<Self> {
        let object = value.as_object()?;
        if object.len() != 3 || !matches!(kind, Some(LocatorKind::R2 | LocatorKind::Laptop)) {
            return None;
        }
        let path = object.get("path")?.as_str()?;
        if path.is_empty() || path.starts_with('/') || has_control(path) {
            return None;
        }
        Some(Self {
            path: path.to_owned(),
            offset: object.get("offset")?.as_u64()?,
            length: object.get("length")?.as_u64()?,
        })
    }

    /// The JSON form.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("path".to_owned(), Value::from(self.path.as_str()));
        out.insert("offset".to_owned(), Value::from(self.offset));
        out.insert("length".to_owned(), Value::from(self.length));
        Value::Object(out)
    }
}

/// The state a serving row starts in, or a tombstone moves it to
/// (note §7, parent §6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RowState {
    /// Asserted and verified.
    Fresh,
    /// Asserted with `access_class` `stored_unverified`.
    Unverified,
    /// A `stale` tombstone applies.
    Stale,
    /// A `delete` tombstone applies. Default queries exclude it.
    Deleted,
}

impl RowState {
    /// The state token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Unverified => "unverified",
            Self::Stale => "stale",
            Self::Deleted => "deleted",
        }
    }
}

/// The record as read under the profile.
///
/// For a projectable record every required core field is present; for
/// any other record the view is partial and only its `extras`, reports
/// and projectability are normative (note §6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocationView {
    /// `content/<profile>.<64 hex>`.
    pub content_id: Option<String>,
    /// The typed locator; its tag is the projected `locator_type`.
    pub locator: Option<TypedLocator>,
    /// Namespace label.
    pub namespace: Option<String>,
    /// Tenant scope label.
    pub tenant_scope: Option<String>,
    /// Unix milliseconds.
    pub observed_at: Option<u64>,
    /// Always present: [`AccessClass::FALLBACK`] when missing or unknown.
    pub access_class: AccessClass,
    /// Signer label (the sidecar authority gate).
    pub signer: Option<String>,
    /// #3125 carry-over pointer.
    pub occurrence_ref: Option<String>,
    /// Which version of which source.
    pub source_version_ref: Option<String>,
    /// Absolute display path; supplied or derived.
    pub display_path: Option<String>,
    /// Always derived from `display_path`.
    pub filename: Option<String>,
    /// Always derived from the locator.
    pub host: Option<String>,
    /// Producer label.
    pub produced_by: Option<String>,
    /// The archive member, when the location is inside an archive.
    pub archive_member: Option<ArchiveMember>,
}

impl LocationView {
    const fn empty() -> Self {
        Self {
            content_id: None,
            locator: None,
            namespace: None,
            tenant_scope: None,
            observed_at: None,
            access_class: AccessClass::FALLBACK,
            signer: None,
            occurrence_ref: None,
            source_version_ref: None,
            display_path: None,
            filename: None,
            host: None,
            produced_by: None,
            archive_member: None,
        }
    }

    /// The state a row for this view starts in.
    #[must_use]
    pub const fn initial_state(&self) -> RowState {
        match self.access_class {
            AccessClass::StoredUnverified => RowState::Unverified,
            AccessClass::Public | AccessClass::Scope => RowState::Fresh,
        }
    }

    /// The projected view as JSON, in the golden vectors' shape: the
    /// present fields plus `locator_type`.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        let mut text = |key: &str, value: Option<&String>| {
            if let Some(value) = value {
                out.insert(key.to_owned(), Value::from(value.as_str()));
            }
        };
        text("content_id", self.content_id.as_ref());
        text("namespace", self.namespace.as_ref());
        text("tenant_scope", self.tenant_scope.as_ref());
        text("signer", self.signer.as_ref());
        text("occurrence_ref", self.occurrence_ref.as_ref());
        text("source_version_ref", self.source_version_ref.as_ref());
        text("display_path", self.display_path.as_ref());
        text("filename", self.filename.as_ref());
        text("host", self.host.as_ref());
        text("produced_by", self.produced_by.as_ref());
        if let Some(locator) = &self.locator {
            out.insert(
                "locator".to_owned(),
                Value::from(locator.to_tagged_string()),
            );
            out.insert("locator_type".to_owned(), Value::from(locator.kind().tag()));
        }
        if let Some(observed_at) = self.observed_at {
            out.insert("observed_at".to_owned(), Value::from(observed_at));
        }
        out.insert(
            "access_class".to_owned(),
            Value::from(self.access_class.as_str()),
        );
        if let Some(member) = &self.archive_member {
            out.insert("archive_member".to_owned(), member.to_json());
        }
        Value::Object(out)
    }
}

/// A location's identity (note §7): the key a serving row is stored
/// and tombstoned under, per scope.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LocationIdentity {
    /// Namespace label.
    pub namespace: String,
    /// Tenant scope label.
    pub tenant_scope: String,
    /// Content id text.
    pub content_id: String,
    /// Tagged locator text.
    pub locator: String,
}

/// The result of reading one record under the profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Projection {
    /// The view; `None` only for an unsupported `schema_version`.
    pub view: Option<LocationView>,
    /// `extras` after every relocation; `None` only for an
    /// unsupported `schema_version`.
    pub extras: Option<Map<String, Value>>,
    /// Every relocation and missing field, in check order.
    pub reports: Vec<Report>,
    /// Whether the record may become a serving row.
    pub projectable: bool,
}

impl Projection {
    /// The identity of a projectable record; `None` otherwise, because
    /// a non-projectable record has no row.
    #[must_use]
    pub fn identity(&self) -> Option<LocationIdentity> {
        if !self.projectable {
            return None;
        }
        let view = self.view.as_ref()?;
        Some(LocationIdentity {
            namespace: view.namespace.clone()?,
            tenant_scope: view.tenant_scope.clone()?,
            content_id: view.content_id.clone()?,
            locator: view.locator.as_ref()?.to_tagged_string(),
        })
    }

    /// The reports as the golden vectors' JSON list.
    #[must_use]
    pub fn reports_json(&self) -> Value {
        Value::Array(self.reports.iter().map(Report::to_json).collect())
    }
}

/// Collects relocations: `extras` is keyed by the bare field name and
/// never overwritten (note §6).
struct Relocations {
    extras: Map<String, Value>,
    reports: Vec<Report>,
}

impl Relocations {
    fn relocate(&mut self, path: &str, value: &Value, reason: Reason) {
        let collides = self.extras.get(path).is_some_and(|held| held != value);
        if path.starts_with('$') || collides {
            let mut entry = Map::new();
            entry.insert("path".to_owned(), Value::from(path));
            entry.insert("value".to_owned(), value.clone());
            entry.insert("reason".to_owned(), Value::from(reason.as_str()));
            let slot = self
                .extras
                .entry("$relocated")
                .or_insert_with(|| Value::Array(Vec::new()));
            if !slot.is_array() {
                // Keep whatever a producer put there, ahead of ours.
                let held = slot.take();
                *slot = Value::Array(vec![held]);
            }
            if let Value::Array(list) = slot {
                list.push(Value::Object(entry));
            }
        } else {
            self.extras.insert(path.to_owned(), value.clone());
        }
        self.reports.push(Report::new(path, reason));
    }

    fn missing(&mut self, path: &str) {
        self.reports
            .push(Report::new(path, Reason::MissingRequired));
    }
}

/// Reads one Metadata object under the profile (note §3–§6).
#[must_use]
pub fn project(record: &Value) -> Projection {
    let version = record.get("schema_version").and_then(Value::as_u64);
    if version != Some(SCHEMA_VERSION) {
        return Projection {
            view: None,
            extras: None,
            reports: vec![Report::new("schema_version", Reason::UnsupportedVersion)],
            projectable: false,
        };
    }
    let empty = Map::new();
    let mut projectable = true;
    let mut out = Relocations {
        extras: Map::new(),
        reports: Vec::new(),
    };
    match record.get("extras") {
        None | Some(Value::Null) => {}
        Some(Value::Object(extras)) => out.extras.clone_from(extras),
        Some(other) => {
            out.relocate("$extras", other, Reason::TypeMismatch);
            projectable = false;
        }
    }
    let fields = match record.get("fields") {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(fields)) => fields,
        Some(other) => {
            out.relocate("$fields", other, Reason::TypeMismatch);
            projectable = false;
            &empty
        }
    };
    let mut view = LocationView::empty();

    let mut unknown: Vec<&String> = fields
        .keys()
        .filter(|key| !is_declared(key.as_str()))
        .collect();
    unknown.sort();
    for key in unknown {
        if let Some(value) = fields.get(key) {
            out.relocate(key, value, Reason::UnknownField);
        }
    }

    projectable &= read_core(fields, &mut view, &mut out);
    read_presentation(fields, &mut view, &mut out);

    Projection {
        view: Some(view),
        extras: Some(out.extras),
        reports: out.reports,
        projectable,
    }
}

/// Reads the assertion core; returns whether it allows projection.
fn read_core(fields: &Map<String, Value>, view: &mut LocationView, out: &mut Relocations) -> bool {
    let mut projectable = true;

    match present(fields, "content_id") {
        None => {
            out.missing("content_id");
            projectable = false;
        }
        Some(value) => {
            if let Some(text) = value.as_str().filter(|text| is_content_id(text)) {
                view.content_id = Some(text.to_owned());
            } else {
                out.relocate("content_id", value, Reason::TypeMismatch);
                projectable = false;
            }
        }
    }

    match present(fields, "locator") {
        None => {
            out.missing("locator");
            projectable = false;
        }
        Some(value) => match value.as_str().map(TypedLocator::parse_tagged) {
            Some(Ok(locator)) => view.locator = Some(locator),
            Some(Err(LocationError::UnsupportedLocatorKind { .. })) => {
                out.relocate("locator", value, Reason::UnknownEnum);
                projectable = false;
            }
            Some(Err(_)) | None => {
                out.relocate("locator", value, Reason::TypeMismatch);
                projectable = false;
            }
        },
    }

    for key in ["namespace", "tenant_scope", "signer"] {
        match present(fields, key) {
            None => {
                out.missing(key);
                projectable = false;
            }
            Some(value) => {
                if let Some(text) = label(value) {
                    let slot = match key {
                        "namespace" => &mut view.namespace,
                        "tenant_scope" => &mut view.tenant_scope,
                        _ => &mut view.signer,
                    };
                    *slot = Some(text.to_owned());
                } else {
                    out.relocate(key, value, Reason::TypeMismatch);
                    projectable = false;
                }
            }
        }
    }

    match present(fields, "observed_at") {
        None => {
            out.missing("observed_at");
            projectable = false;
        }
        Some(value) => {
            if let Some(millis) = value.as_u64() {
                view.observed_at = Some(millis);
            } else {
                out.relocate("observed_at", value, Reason::TypeMismatch);
                projectable = false;
            }
        }
    }

    let class = present(fields, "access_class");
    if let Some(parsed) = class.and_then(Value::as_str).and_then(AccessClass::parse) {
        view.access_class = parsed;
    } else {
        match class {
            None => out.missing("access_class"),
            Some(value) if value.is_string() => {
                out.relocate("access_class", value, Reason::UnknownEnum);
            }
            Some(value) => out.relocate("access_class", value, Reason::TypeMismatch),
        }
        view.access_class = AccessClass::FALLBACK;
        projectable = false;
    }

    for key in CORE_OPTIONAL {
        if let Some(value) = fields.get(key) {
            match label(value) {
                Some(text) if key == "occurrence_ref" => {
                    view.occurrence_ref = Some(text.to_owned());
                }
                Some(text) => view.source_version_ref = Some(text.to_owned()),
                None => out.relocate(key, value, Reason::TypeMismatch),
            }
        }
    }

    projectable
}

/// Reads the presentation layer (note §5). Presentation never blocks
/// projection.
fn read_presentation(fields: &Map<String, Value>, view: &mut LocationView, out: &mut Relocations) {
    let kind = view.locator.as_ref().map(TypedLocator::kind);

    if let Some(value) = fields.get("produced_by") {
        match label(value) {
            Some(text) => view.produced_by = Some(text.to_owned()),
            None => out.relocate("produced_by", value, Reason::TypeMismatch),
        }
    }

    if let Some(value) = present(fields, "archive_member") {
        if let Some(member) = ArchiveMember::read(value, kind) {
            view.archive_member = Some(member);
        } else {
            let reason = if value.is_object() {
                Reason::Unconvertible
            } else {
                Reason::TypeMismatch
            };
            out.relocate("archive_member", value, reason);
        }
    }

    if let Some(value) = present(fields, "display_path") {
        match value.as_str().filter(|path| is_display_path(path)) {
            Some(path) => view.display_path = Some(path.to_owned()),
            None => out.relocate("display_path", value, Reason::TypeMismatch),
        }
    }
    if view.display_path.is_none()
        && let Some(locator) = &view.locator
        && let Some(default) = default_display_path(locator)
    {
        view.display_path = Some(match &view.archive_member {
            Some(member) => format!("{default}{MEMBER_SEPARATOR}{}", member.path),
            None => default,
        });
    }

    if let Some(locator) = &view.locator {
        let host = derive_host(locator);
        if let Some(supplied) = fields.get("host")
            && supplied.as_str() != Some(host.as_str())
        {
            out.relocate("host", supplied, Reason::Unconvertible);
        }
        view.host = Some(host);
    }

    let filename = view.display_path.as_deref().and_then(derive_filename);
    if let Some(supplied) = fields.get("filename")
        && supplied.as_str() != filename.as_deref()
    {
        out.relocate("filename", supplied, Reason::Unconvertible);
    }
    view.filename = filename;
}

/// `host` derivation (note §5): the hostname, `r2:<account>/<bucket>`
/// or `drive:<account>`.
#[must_use]
pub fn derive_host(locator: &TypedLocator) -> String {
    match locator {
        TypedLocator::Laptop(laptop) => laptop.hostname().to_owned(),
        TypedLocator::R2(r2) => format!("r2:{}/{}", r2.account(), r2.bucket()),
        TypedLocator::Drive(drive) => format!("drive:{}", drive.account()),
    }
}

/// The default `display_path` (note §5): the laptop path, `/` + the r2
/// key, or none for Drive.
#[must_use]
pub fn default_display_path(locator: &TypedLocator) -> Option<String> {
    match locator {
        TypedLocator::Laptop(laptop) => Some(laptop.path().to_owned()),
        TypedLocator::R2(r2) => Some(format!("/{}", r2.key())),
        TypedLocator::Drive(_) => None,
    }
}

/// `filename` derivation (note §5): the last `/` segment of the part
/// after the last `!/`; none when that is empty.
#[must_use]
pub fn derive_filename(display_path: &str) -> Option<String> {
    let tail = display_path
        .rsplit_once(MEMBER_SEPARATOR)
        .map_or(display_path, |(_, member)| member);
    let name = tail.rsplit_once('/').map_or(tail, |(_, name)| name);
    (!name.is_empty()).then(|| name.to_owned())
}

/// The #9095 exact-byte artifact id of a value stored as canonical
/// JSON: `"sha256:" + hex(SHA-256(canonical_json(value)))`.
#[must_use]
pub fn artifact_id(value: &Value) -> String {
    let digest = Sha256::digest(canonical_json(value).as_bytes());
    format!("sha256:{}", hex_encode(&digest))
}

/// Canonical JSON (note §1): keys sorted, no insignificant
/// whitespace, UTF-8 with no ASCII escaping.
#[must_use]
pub fn canonical_json(value: &Value) -> String {
    let mut out = String::new();
    write_canonical(value, &mut out);
    out
}

fn write_canonical(value: &Value, out: &mut String) {
    match value {
        Value::Object(object) => {
            let mut keys: Vec<&String> = object.keys().collect();
            keys.sort();
            out.push('{');
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&Value::from(key.as_str()).to_string());
                out.push(':');
                if let Some(item) = object.get(key) {
                    write_canonical(item, out);
                }
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_canonical(item, out);
            }
            out.push(']');
        }
        scalar => out.push_str(&scalar.to_string()),
    }
}

fn is_declared(key: &str) -> bool {
    CORE_REQUIRED.contains(&key) || CORE_OPTIONAL.contains(&key) || PRESENTATION.contains(&key)
}

/// A field's value, reading JSON `null` as absent.
fn present<'a>(fields: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    fields.get(key).filter(|value| !value.is_null())
}

/// C0 controls and DEL.
fn has_control(text: &str) -> bool {
    text.chars().any(|c| c < '\u{20}' || c == '\u{7f}')
}

/// A label: non-empty, not only whitespace, at most
/// [`MAX_LABEL_BYTES`], no control characters.
fn label(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| {
        !text.trim().is_empty() && text.len() <= MAX_LABEL_BYTES && !has_control(text)
    })
}

/// `content/<registered profile>.<64 lowercase hex>`.
fn is_content_id(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("content/") else {
        return false;
    };
    let Some((profile, digest)) = rest.split_once('.') else {
        return false;
    };
    CONTENT_ID_PROFILES.contains(&profile)
        && digest.len() == CONTENT_ID_HEX_LEN
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// A supplied `display_path`: absolute, no control characters, no
/// member separator.
fn is_display_path(path: &str) -> bool {
    path.starts_with('/') && !has_control(path) && !path.contains(MEMBER_SEPARATOR)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    const CID: &str =
        "content/raw-blake3-256.9f2c9f2c9f2c9f2c9f2c9f2c9f2c9f2c9f2c9f2c9f2c9f2c9f2c9f2c9f2c9f2c";

    fn record(fields: &Value) -> Value {
        json!({"schema_version": 1, "fields": fields, "extras": {}})
    }

    fn base() -> Map<String, Value> {
        let Value::Object(map) = json!({
            "content_id": CID,
            "locator": "laptop/atlas-01/home/user/photos/geordi.png",
            "namespace": "atlas",
            "tenant_scope": "tenant:atlas-home",
            "observed_at": 1_795_132_800_000_u64,
            "access_class": "scope",
            "signer": "atlas-ingest",
        }) else {
            unreachable!()
        };
        map
    }

    fn with(key: &str, value: Value) -> Value {
        let mut fields = base();
        fields.insert(key.to_owned(), value);
        record(&Value::Object(fields))
    }

    fn reasons(projection: &Projection) -> Vec<(&str, &str)> {
        projection
            .reports
            .iter()
            .map(|report| (report.path.as_str(), report.reason.as_str()))
            .collect()
    }

    #[test]
    fn a_plain_laptop_record_projects_with_derived_presentation() {
        let projection = project(&record(&Value::Object(base())));
        assert!(projection.projectable);
        assert_eq!(projection.reports, Vec::<Report>::new());
        let view = projection.view.as_ref().unwrap();
        assert_eq!(view.host.as_deref(), Some("atlas-01"));
        assert_eq!(
            view.display_path.as_deref(),
            Some("/home/user/photos/geordi.png")
        );
        assert_eq!(view.filename.as_deref(), Some("geordi.png"));
        assert_eq!(view.initial_state(), RowState::Fresh);
        let identity = projection.identity().unwrap();
        assert_eq!(
            identity.locator,
            "laptop/atlas-01/home/user/photos/geordi.png"
        );
    }

    #[test]
    fn an_unknown_locator_tag_is_kept_in_extras_and_blocks_projection() {
        let projection = project(&with("locator", json!("s3/acct/bucket/key")));
        assert!(!projection.projectable);
        assert_eq!(reasons(&projection), vec![("locator", "unknown-enum")]);
        assert_eq!(
            projection.extras.as_ref().unwrap().get("locator"),
            Some(&json!("s3/acct/bucket/key"))
        );
        assert_eq!(projection.identity(), None);
    }

    #[test]
    fn an_unknown_access_class_falls_back_to_scope_and_is_not_projectable() {
        let projection = project(&with("access_class", json!("everyone")));
        assert!(!projection.projectable);
        assert_eq!(reasons(&projection), vec![("access_class", "unknown-enum")]);
        assert_eq!(
            projection.view.as_ref().unwrap().access_class,
            AccessClass::Scope
        );
    }

    #[test]
    fn observed_at_is_never_coerced() {
        for bad in [
            json!("2026-11-21T00:00:00Z"),
            json!(1.5),
            json!(true),
            json!(-1),
        ] {
            let projection = project(&with("observed_at", bad.clone()));
            assert!(!projection.projectable, "{bad}");
            assert_eq!(reasons(&projection), vec![("observed_at", "type-mismatch")]);
        }
    }

    #[test]
    fn a_missing_required_field_is_reported_not_relocated() {
        let mut fields = base();
        fields.remove("signer");
        let projection = project(&record(&Value::Object(fields)));
        assert!(!projection.projectable);
        assert_eq!(reasons(&projection), vec![("signer", "missing-required")]);
        assert_eq!(projection.extras.as_ref().unwrap(), &Map::new());
    }

    #[test]
    fn another_schema_version_is_not_read() {
        let projection = project(&json!({"schema_version": 2, "fields": {}}));
        assert!(!projection.projectable);
        assert_eq!(projection.view, None);
        assert_eq!(
            reasons(&projection),
            vec![("schema_version", "unsupported-version")]
        );
    }

    #[test]
    fn a_relocation_never_overwrites_extras() {
        let mut object = with("color", json!("blue"));
        object["extras"] = json!({"color": "red"});
        let projection = project(&object);
        assert!(projection.projectable);
        let extras = projection.extras.unwrap();
        assert_eq!(extras.get("color"), Some(&json!("red")));
        assert_eq!(
            extras.get("$relocated"),
            Some(&json!([{"path": "color", "value": "blue", "reason": "unknown-field"}]))
        );
    }

    #[test]
    fn an_archive_member_on_a_drive_locator_is_unconvertible() {
        let mut fields = base();
        fields.insert(
            "locator".to_owned(),
            json!("drive/acct/file1/https://drive.example/file1"),
        );
        fields.insert(
            "archive_member".to_owned(),
            json!({"path": "a.png", "offset": 0, "length": 3}),
        );
        let projection = project(&record(&Value::Object(fields)));
        assert!(projection.projectable);
        assert_eq!(
            reasons(&projection),
            vec![("archive_member", "unconvertible")]
        );
        let view = projection.view.unwrap();
        assert_eq!(view.display_path, None);
        assert_eq!(view.filename, None);
        assert_eq!(view.host.as_deref(), Some("drive:acct"));
    }

    #[test]
    fn an_archive_member_extends_the_default_display_path() {
        let mut fields = base();
        fields.insert(
            "locator".to_owned(),
            json!("laptop/atlas-01/backup/2026-11.tar"),
        );
        fields.insert(
            "archive_member".to_owned(),
            json!({"path": "photos/geordi.png", "offset": 512, "length": 2048}),
        );
        let view = project(&record(&Value::Object(fields))).view.unwrap();
        assert_eq!(
            view.display_path.as_deref(),
            Some("/backup/2026-11.tar!/photos/geordi.png")
        );
        assert_eq!(view.filename.as_deref(), Some("geordi.png"));
    }

    #[test]
    fn canonical_json_sorts_keys_and_keeps_unicode() {
        let value = json!({"b": [1, {"z": "é", "a": null}], "a": "x\n"});
        assert_eq!(
            canonical_json(&value),
            "{\"a\":\"x\\n\",\"b\":[1,{\"a\":null,\"z\":\"é\"}]}"
        );
    }
}
