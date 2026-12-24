//! Encrypted journal, integrity and metadata outbox (REC-04, step 5
//! of the fleet-reconciliation plan for #9159; issue #18368).
//!
//! This module is the durable, append-only evidence the later
//! reconciliation steps (7–11) rest on. It implements the step-1
//! [`JournalPort`] and [`OutboxPort`] behind these rules:
//!
//! 1. **Encrypted frames** (acceptance "at-rest refinement"). Each
//!    event is one canonical JSON object, LF-terminated, sealed with
//!    the pinned [`ArtifactCipher`] (AES-256-GCM, the existing
//!    audited `aes-gcm` seam — no homegrown cryptography). Only
//!    minimal framing sits outside the ciphertext: magic, frame
//!    version, key ID, sequence, nonce and length. The journal ID,
//!    key ID, sequence and frame version are bound as authenticated
//!    associated data, so a frame cannot be moved to another journal
//!    or position. Keys never appear in frames; [`JournalKey`]'s
//!    `Debug` is redacted. Nonces are 96 random bits per frame
//!    ([`OsNonceSource`]); a repeated `(key, nonce)` pair is refused
//!    on append and on replay. Key rollover keeps retired keys for
//!    decryption only, frames must never step back to an older key,
//!    and a frame whose key is absent fails closed.
//!
//! 2. **Canonical events and the hash chain** (FI18, P10). Events
//!    are encoded in one canonical form (RFC 8785 rules for the
//!    schema-v1 envelope: sorted keys, no whitespace, safe integers,
//!    minimal string escaping). Replay re-encodes every decoded
//!    event and requires the stored bytes to match exactly, which
//!    rejects duplicate keys, reordered keys and any other second
//!    spelling. `event_digest = SHA-256(canonical envelope without
//!    event_digest)`; `previous_digest` links to the predecessor
//!    (64 zeros only for sequence 1). Sequences are contiguous
//!    from one. Digests are over value-free envelopes: hashes of secret
//!    values are forbidden anywhere in reconciliation evidence.
//!
//! 3. **Allowlist serializer and canary scan** (FI22). Only typed
//!    [`EventRecord`] fields are serialized, every string must be an
//!    opaque reference (`[A-Za-z0-9._:-]`, at most 128 bytes) and
//!    the schema-v1 key set is closed. [`SecrecyScan`] additionally
//!    refuses any event or metadata row that contains a configured
//!    canary value or the SHA-256 hex digest of one.
//!
//! 4. **Write-ahead ordering** (FI01, P01). [`append_then`] runs an
//!    effect only after the intent event is durable; an append
//!    failure never reaches the effect. A failed storage append
//!    halts the journal (a torn frame may exist) until it is
//!    reopened, and reopening replays and quarantines a torn tail.
//!
//! 5. **Independent tail anchor** (FI18, P10). [`AnchorPort`]
//!    acknowledges a monotonic `(journal_id, sequence, digest)` head
//!    after each durable append. Mechanism and failure domain: the
//!    anchor is a separate port that production must back with
//!    storage outside the journal's own disk and host; it is never
//!    the metadata outbox. Crash ordering: frame write and fsync,
//!    then anchor acknowledgement, then the effect. A crash between
//!    fsync and acknowledgement leaves the journal one event ahead
//!    of the anchor, which replay accepts and reports. A journal
//!    shorter than its anchor, or one whose digest at the anchored
//!    sequence differs, fails closed (no reset to zero). With no
//!    anchor, replay proceeds on intact evidence but reports
//!    [`AnchorStatus::TailRollbackUnproven`] — never tamper-proof.
//!    Hash chains are neither authorship nor host-compromise
//!    protection.
//!
//! 6. **Metadata outbox** (FI16, P08). The outbox projects only the
//!    metadata-index allowlist (event ID, run ID, sequence, action,
//!    schema version) — no item IDs, artifact refs or values. It
//!    deduplicates by event ID, keeps rows pending while the sink
//!    is down, and holds no provider handle, so outbox lag can never
//!    replay a provider effect. The projection is rebuildable from
//!    the journal with [`rebuild_projection`].
//!
//! Synthetic fixtures only: no provider calls, no live entrypoint,
//! no SQL deployment.
//!
//! **Envelope vs the pinned design schema.** The envelope now
//! serializes the full schema-v1 record: the step-1 core (event,
//! run, kind, item) as `event_id` / `run_id` / `action` /
//! `item_ref`, plus the chain fields and every required field of
//! the reviewed `reconciliation-event-v1.schema.json` — causal
//! event IDs, occurred/observed timestamps, actor and scope-epoch
//! references, plan digest, policy and mapping versions, outcome,
//! data class, the constant `restricted-metadata` sensitivity, and
//! evidence references (an encrypted artifact is referenced
//! through `evidence_refs`). The schema is vendored beside the
//! crate as `reconciliation-event-v1.schema.json`; the journal
//! tests validate golden envelopes against it with an independent
//! schema-driven oracle. The parser's key set is closed: keys
//! outside the carried set, missing required keys, and any breach
//! of the schema's format or `allOf` rules are rejected. Journals
//! remain synthetic fixtures only — no provider calls, no live
//! entrypoint — but their shape is now the reviewed schema's.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use super::contract::{
    ArtifactCipher, DataClass, EVENT_SCHEMA_VERSION, EVENT_SENSITIVITY, EventDirection, EventKind,
    EventMeta, EventOutcome, EventRecord, JournalPort, LogicalId, OutboxPort, PortError,
};

/// The plan step that owns this module.
pub const OWNING_STEP: u32 = 5;

/// Magic bytes opening every journal frame.
pub const FRAME_MAGIC: [u8; 4] = *b"FRJ1";

/// The frame layout version (bound as associated data).
pub const FRAME_VERSION: u8 = 1;

/// Header bytes before the ciphertext: magic, version, key ID,
/// sequence, nonce, ciphertext length.
pub const FRAME_HEADER_LEN: usize = 4 + 1 + 4 + 8 + 12 + 4;

/// The largest ciphertext one frame may carry.
pub const MAX_FRAME_CIPHERTEXT: usize = 1 << 20;

/// The AES-GCM tag length: the smallest valid ciphertext.
const TAG_LEN: usize = 16;

/// `previous_digest` of sequence 1 in a new journal.
pub const GENESIS_DIGEST: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// The largest integer RFC 8785 (I-JSON) represents exactly.
pub const MAX_SAFE_INTEGER: u64 = (1 << 53) - 1;

/// The longest opaque reference the allowlist accepts.
pub const MAX_REF_LEN: usize = 128;

/// The schema-v1 envelope keys this record carries, in canonical
/// (sorted) order: the reviewed schema's required keys plus the
/// optional keys the step-1 record carries (`direction`,
/// `idempotency_key`, `item_ref`, `operation_id`,
/// `source_binding_ref`, `target_binding_ref`). The parser's key
/// set is closed — any other key, including schema-optional keys
/// the record does not carry, is rejected.
pub const ENVELOPE_KEYS: [&str; 26] = [
    "action",
    "actor_ref",
    "causal_event_ids",
    "data_class",
    "direction",
    "event_digest",
    "event_id",
    "evidence_refs",
    "idempotency_key",
    "item_ref",
    "journal_id",
    "mapping_version",
    "observed_at",
    "occurred_at",
    "operation_id",
    "outcome",
    "plan_digest",
    "policy_version",
    "previous_digest",
    "run_id",
    "schema_version",
    "scope_epoch_id",
    "sensitivity",
    "sequence",
    "source_binding_ref",
    "target_binding_ref",
];

/// The schema-v1 required envelope keys: an event missing any of
/// these is not a schema-v1 event.
pub const REQUIRED_ENVELOPE_KEYS: [&str; 20] = [
    "action",
    "actor_ref",
    "causal_event_ids",
    "data_class",
    "event_digest",
    "event_id",
    "evidence_refs",
    "journal_id",
    "mapping_version",
    "observed_at",
    "occurred_at",
    "outcome",
    "plan_digest",
    "policy_version",
    "previous_digest",
    "run_id",
    "schema_version",
    "scope_epoch_id",
    "sensitivity",
    "sequence",
];

/// A journal failure. Every variant is value-free: messages name
/// keys, sequences and key IDs, never event contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JournalError {
    /// The event breaks the schema-v1 allowlist, a format rule or
    /// the canonical encoding.
    Schema(&'static str),
    /// The event names a schema version this build cannot replay.
    UnsupportedSchema(u64),
    /// The event or row contains a configured secret canary (or its
    /// digest). The canary itself is never echoed.
    SecretCanary,
    /// The same event ID with different content.
    DuplicateEventId,
    /// A frame names a key ID the keyring does not hold.
    KeyUnavailable(u32),
    /// A frame or append steps back to an older key.
    KeyDowngrade { last: u32, active: u32 },
    /// A `(key, nonce)` pair would be, or was, used twice.
    NonceReuse { key_id: u32 },
    /// A frame failed authenticated decryption.
    Authentication { sequence: u64 },
    /// A frame is malformed (magic, version or length).
    CorruptFrame { sequence: u64 },
    /// Sequence, journal ID or previous-digest linkage is broken.
    ChainBroken { sequence: u64 },
    /// The final frame is incomplete; `intact_events` precede it.
    TornTail { intact_events: u64 },
    /// The anchor acknowledged more events than the journal holds.
    RollbackDetected { anchored: u64, present: u64 },
    /// The journal's digest at the anchored sequence differs.
    AnchorMismatch { sequence: u64 },
    /// Storage or nonce-source failure.
    Storage(String),
    /// The anchor could not acknowledge or be read.
    Anchor(String),
    /// A previous storage failure halted this handle; reopen it.
    Halted,
    /// Key material conflicts with a key already in the ring: an ID
    /// reused with other bytes, or the same bytes under a second ID.
    KeyConflict(u32),
    /// The store changed underneath this handle (another writer).
    ConcurrentWriter,
}

impl std::fmt::Display for JournalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            JournalError::Schema(why) => write!(f, "journal schema violation: {why}"),
            JournalError::UnsupportedSchema(v) => {
                write!(f, "journal event schema version {v} is unsupported")
            }
            JournalError::SecretCanary => {
                write!(f, "journal refused content matching a secret canary")
            }
            JournalError::DuplicateEventId => {
                write!(f, "journal event ID already used with different content")
            }
            JournalError::KeyUnavailable(id) => write!(f, "journal key {id} is unavailable"),
            JournalError::KeyDowngrade { last, active } => {
                write!(f, "journal key downgrade from {last} to {active}")
            }
            JournalError::NonceReuse { key_id } => {
                write!(f, "journal nonce reuse under key {key_id}")
            }
            JournalError::Authentication { sequence } => {
                write!(f, "journal frame {sequence} failed authentication")
            }
            JournalError::CorruptFrame { sequence } => {
                write!(f, "journal frame {sequence} is malformed")
            }
            JournalError::ChainBroken { sequence } => {
                write!(f, "journal chain broken at sequence {sequence}")
            }
            JournalError::TornTail { intact_events } => write!(
                f,
                "journal has a torn final frame after {intact_events} intact events (quarantined)"
            ),
            JournalError::RollbackDetected { anchored, present } => write!(
                f,
                "journal rollback: anchor acknowledged {anchored} events, journal holds {present}"
            ),
            JournalError::AnchorMismatch { sequence } => {
                write!(
                    f,
                    "journal digest differs from anchor at sequence {sequence}"
                )
            }
            JournalError::Storage(why) => write!(f, "journal storage failure: {why}"),
            JournalError::Anchor(why) => write!(f, "journal anchor failure: {why}"),
            JournalError::Halted => write!(f, "journal halted after a failed append; reopen it"),
            JournalError::KeyConflict(id) => {
                write!(
                    f,
                    "journal key {id} conflicts with key material already held"
                )
            }
            JournalError::ConcurrentWriter => {
                write!(
                    f,
                    "journal store changed underneath this handle (concurrent writer)"
                )
            }
        }
    }
}

impl std::error::Error for JournalError {}

impl From<JournalError> for PortError {
    fn from(err: JournalError) -> PortError {
        PortError(err.to_string())
    }
}

/// SHA-256 lowercase hex of `bytes`.
fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest.iter() {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

/// True for an allowlisted opaque reference: 1–128 bytes of
/// `[A-Za-z0-9._:-]`, starting with an ASCII letter or digit.
pub fn is_opaque_ref(s: &str) -> bool {
    let bytes = s.as_bytes();
    match bytes.first() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    bytes.len() <= MAX_REF_LEN
        && bytes
            .iter()
            .copied()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

/// True for a lowercase 64-character SHA-256 hex digest.
pub fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// True for a schema-v1 reference: `prefix:value` with a
/// lowercase prefix of at most 32 chars and a value of at most 96
/// chars from the reference alphabet.
pub fn is_schema_ref(s: &str) -> bool {
    let Some((prefix, value)) = s.split_once(':') else {
        return false;
    };
    !prefix.is_empty()
        && prefix.len() <= 32
        && prefix
            .bytes()
            .enumerate()
            .all(|(i, b)| b.is_ascii_lowercase() || b.is_ascii_digit() || (i > 0 && b == b'-'))
        && !value.is_empty()
        && value.len() <= 96
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn parse_fixed_u32(bytes: &[u8]) -> Option<u32> {
    if bytes.is_empty() || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let mut val = 0u32;
    for &b in bytes {
        val = val.checked_mul(10)?.checked_add(u32::from(b - b'0'))?;
    }
    Some(val)
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

/// True for a schema-v1 timestamp: strict RFC 3339 UTC ending in `Z`
/// (`YYYY-MM-DDTHH:MM:SS[.f{1,9}]Z`) with valid calendar and clock bounds.
pub fn is_schema_time(s: &str) -> bool {
    let bytes = s.as_bytes();
    if bytes.len() < 20 || bytes.last() != Some(&b'Z') {
        return false;
    }
    if bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || bytes[16] != b':'
    {
        return false;
    }
    let Some(year) = parse_fixed_u32(&bytes[0..4]) else {
        return false;
    };
    let Some(month) = parse_fixed_u32(&bytes[5..7]) else {
        return false;
    };
    let Some(day) = parse_fixed_u32(&bytes[8..10]) else {
        return false;
    };
    let Some(hour) = parse_fixed_u32(&bytes[11..13]) else {
        return false;
    };
    let Some(minute) = parse_fixed_u32(&bytes[14..16]) else {
        return false;
    };
    let Some(second) = parse_fixed_u32(&bytes[17..19]) else {
        return false;
    };
    if !(1..=12).contains(&month)
        || !(1..=days_in_month(year, month)).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return false;
    }
    let tail = &bytes[19..bytes.len() - 1];
    if tail.is_empty() {
        return true;
    }
    tail[0] == b'.'
        && (1..=9).contains(&(tail.len() - 1))
        && tail[1..].iter().all(u8::is_ascii_digit)
}

/// Parse a schema-v1 action (with its outcome, for the one action
/// two kinds share) back to an event kind.
pub fn parse_event_kind(action: &str, outcome: EventOutcome) -> Option<EventKind> {
    let kind = match (action, outcome) {
        ("sync_started", EventOutcome::Planned) => EventKind::PlanApproved,
        ("sync_started", _) => EventKind::RunCreated,
        ("discovered", _) => EventKind::ItemObserved,
        ("history_intent", _) => EventKind::HistoryIntent,
        ("history_receipt", _) => EventKind::HistoryCreated,
        ("backup_verified", _) => EventKind::HistoryVerified,
        ("write_intent", _) => EventKind::WriteIntent,
        ("write_receipt", _) => EventKind::WriteAccepted,
        ("verification_passed", _) => EventKind::ReadbackVerified,
        ("checkpoint_committed", _) => EventKind::ItemCheckpointed,
        ("outbox_receipt", _) => EventKind::OutboxDelivered,
        ("sync_completed", _) => EventKind::RunCompleted,
        _ => return None,
    };
    Some(kind)
}

fn check_ref_list(refs: &[String], what: &'static str) -> Result<(), JournalError> {
    let mut seen = HashSet::new();
    for r in refs {
        if !is_schema_ref(r) {
            return Err(JournalError::Schema(what));
        }
        if !seen.insert(r.as_str()) {
            return Err(JournalError::Schema("a reference list has a duplicate"));
        }
    }
    Ok(())
}

/// Check an [`EventRecord`] against the schema-v1 rules before it
/// is serialized: required references well-formed, digests and
/// timestamps in format, the plan-digest and effect-action
/// conditions of the schema's `allOf` rules.
pub fn validate_record(record: &EventRecord) -> Result<(), JournalError> {
    if !is_opaque_ref(&record.event_id) {
        return Err(JournalError::Schema("event_id is not an opaque reference"));
    }
    if !is_opaque_ref(&record.run_id) {
        return Err(JournalError::Schema("run_id is not an opaque reference"));
    }
    // `item_ref` carries the step-1 logical ID verbatim: logical
    // IDs are opaque references under the journal's standing rule
    // (they predate the schema's reference pattern and may contain
    // dots). The schema reference pattern binds the v1-native
    // reference fields below.
    if record
        .item
        .as_ref()
        .is_some_and(|item| !is_opaque_ref(item.as_str()))
    {
        return Err(JournalError::Schema("item_ref is not an opaque reference"));
    }
    let meta = &record.meta;
    check_ref_list(
        &meta.causal_event_ids,
        "a causal_event_id is not a schema reference",
    )?;
    check_ref_list(
        &meta.evidence_refs,
        "an evidence_ref is not a schema reference",
    )?;
    if !is_schema_time(&meta.occurred_at) {
        return Err(JournalError::Schema(
            "occurred_at is not a schema timestamp",
        ));
    }
    if meta
        .observed_at
        .as_ref()
        .is_some_and(|t| !is_schema_time(t))
    {
        return Err(JournalError::Schema(
            "observed_at is not a schema timestamp",
        ));
    }
    if !is_schema_ref(&meta.actor_ref) {
        return Err(JournalError::Schema("actor_ref is not a schema reference"));
    }
    if !is_schema_ref(&meta.scope_epoch_id) {
        return Err(JournalError::Schema(
            "scope_epoch_id is not a schema reference",
        ));
    }
    if !is_schema_ref(&meta.policy_version) {
        return Err(JournalError::Schema(
            "policy_version is not a schema reference",
        ));
    }
    if !is_schema_ref(&meta.mapping_version) {
        return Err(JournalError::Schema(
            "mapping_version is not a schema reference",
        ));
    }
    if meta.plan_digest.as_ref().is_some_and(|d| !is_sha256_hex(d)) {
        return Err(JournalError::Schema(
            "plan_digest is not lowercase SHA-256 hex",
        ));
    }
    for (value, what) in [
        (&meta.operation_id, "operation_id is not a schema reference"),
        (
            &meta.idempotency_key,
            "idempotency_key is not a schema reference",
        ),
        (
            &meta.source_binding_ref,
            "source_binding_ref is not a schema reference",
        ),
        (
            &meta.target_binding_ref,
            "target_binding_ref is not a schema reference",
        ),
    ] {
        if value.as_ref().is_some_and(|r| !is_schema_ref(r)) {
            return Err(JournalError::Schema(what));
        }
    }
    if meta.plan_digest.is_none() && !record.kind.is_observational() {
        return Err(JournalError::Schema(
            "plan_digest may be null only for observational actions",
        ));
    }
    if record.kind.is_effect()
        && (meta.operation_id.is_none()
            || meta.idempotency_key.is_none()
            || record.item.is_none()
            || meta.target_binding_ref.is_none()
            || meta.direction.is_none()
            || meta.plan_digest.is_none())
    {
        return Err(JournalError::Schema(
            "an effect event is missing its operation, item, target binding, direction or plan digest",
        ));
    }
    Ok(())
}

/// Append `s` as an RFC 8785 JSON string literal.
fn push_json_string(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn push_ref_list(out: &mut String, key: &str, refs: &[String]) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":[");
    for (i, r) in refs.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        push_json_string(out, r);
    }
    out.push(']');
}

fn push_opt_ref(out: &mut String, key: &str, value: &Option<String>) {
    if let Some(v) = value {
        out.push_str(",\"");
        out.push_str(key);
        out.push_str("\":");
        push_json_string(out, v);
    }
}

/// The canonical (RFC 8785) encoding of one schema-v1 envelope.
/// With `event_digest = None` this is the digest preimage.
/// Optional keys are omitted when absent; required keys are
/// always present (null where the schema allows null).
pub fn canonical_envelope(
    journal_id: &str,
    sequence: u64,
    previous_digest: &str,
    record: &EventRecord,
    event_digest: Option<&str>,
) -> String {
    let meta = &record.meta;
    let mut out = String::with_capacity(1024);
    out.push_str("{\"action\":");
    push_json_string(&mut out, record.kind.as_str());
    out.push_str(",\"actor_ref\":");
    push_json_string(&mut out, &meta.actor_ref);
    push_ref_list(&mut out, "causal_event_ids", &meta.causal_event_ids);
    out.push_str(",\"data_class\":");
    push_json_string(&mut out, meta.data_class.as_str());
    if let Some(direction) = meta.direction {
        out.push_str(",\"direction\":");
        push_json_string(&mut out, direction.as_str());
    }
    if let Some(digest) = event_digest {
        out.push_str(",\"event_digest\":");
        push_json_string(&mut out, digest);
    }
    out.push_str(",\"event_id\":");
    push_json_string(&mut out, &record.event_id);
    push_ref_list(&mut out, "evidence_refs", &meta.evidence_refs);
    push_opt_ref(&mut out, "idempotency_key", &meta.idempotency_key);
    if let Some(item) = &record.item {
        out.push_str(",\"item_ref\":");
        push_json_string(&mut out, item.as_str());
    }
    out.push_str(",\"journal_id\":");
    push_json_string(&mut out, journal_id);
    out.push_str(",\"mapping_version\":");
    push_json_string(&mut out, &meta.mapping_version);
    out.push_str(",\"observed_at\":");
    match &meta.observed_at {
        None => out.push_str("null"),
        Some(t) => push_json_string(&mut out, t),
    }
    out.push_str(",\"occurred_at\":");
    push_json_string(&mut out, &meta.occurred_at);
    push_opt_ref(&mut out, "operation_id", &meta.operation_id);
    out.push_str(",\"outcome\":");
    push_json_string(&mut out, meta.outcome.as_str());
    out.push_str(",\"plan_digest\":");
    match &meta.plan_digest {
        None => out.push_str("null"),
        Some(d) => push_json_string(&mut out, d),
    }
    out.push_str(",\"policy_version\":");
    push_json_string(&mut out, &meta.policy_version);
    out.push_str(",\"previous_digest\":");
    push_json_string(&mut out, previous_digest);
    out.push_str(",\"run_id\":");
    push_json_string(&mut out, &record.run_id);
    out.push_str(&format!(",\"schema_version\":{EVENT_SCHEMA_VERSION}"));
    out.push_str(",\"scope_epoch_id\":");
    push_json_string(&mut out, &meta.scope_epoch_id);
    out.push_str(",\"sensitivity\":");
    push_json_string(&mut out, EVENT_SENSITIVITY);
    out.push_str(&format!(",\"sequence\":{sequence}"));
    push_opt_ref(&mut out, "source_binding_ref", &meta.source_binding_ref);
    push_opt_ref(&mut out, "target_binding_ref", &meta.target_binding_ref);
    out.push('}');
    out
}

/// `SHA-256(canonical envelope without event_digest)`.
pub fn event_digest(
    journal_id: &str,
    sequence: u64,
    previous_digest: &str,
    record: &EventRecord,
) -> String {
    sha256_hex(canonical_envelope(journal_id, sequence, previous_digest, record, None).as_bytes())
}

/// One decoded, verified journal event: the value-free record plus
/// its position and chain linkage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEnvelope {
    pub journal_id: String,
    pub sequence: u64,
    pub previous_digest: String,
    pub event_digest: String,
    pub record: EventRecord,
}

fn req_ref(obj: &Map<String, Value>, key: &str) -> Result<String, JournalError> {
    match obj.get(key) {
        Some(Value::String(s)) if is_opaque_ref(s) => Ok(s.clone()),
        _ => Err(JournalError::Schema(
            "an identifier is missing or not an opaque reference",
        )),
    }
}

fn req_digest(obj: &Map<String, Value>, key: &str) -> Result<String, JournalError> {
    match obj.get(key) {
        Some(Value::String(s)) if is_sha256_hex(s) => Ok(s.clone()),
        _ => Err(JournalError::Schema(
            "a digest is missing or not lowercase SHA-256 hex",
        )),
    }
}

fn req_schema_ref(obj: &Map<String, Value>, key: &str) -> Result<String, JournalError> {
    match obj.get(key) {
        Some(Value::String(v)) if is_schema_ref(v) => Ok(v.clone()),
        _ => Err(JournalError::Schema(
            "a reference is missing or not a schema reference",
        )),
    }
}

fn opt_schema_ref(obj: &Map<String, Value>, key: &str) -> Result<Option<String>, JournalError> {
    match obj.get(key) {
        None => Ok(None),
        Some(Value::String(v)) if is_schema_ref(v) => Ok(Some(v.clone())),
        _ => Err(JournalError::Schema(
            "an optional reference is not a schema reference",
        )),
    }
}

fn req_ref_list(obj: &Map<String, Value>, key: &str) -> Result<Vec<String>, JournalError> {
    match obj.get(key) {
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            let mut seen = HashSet::new();
            for item in items {
                let v = item
                    .as_str()
                    .filter(|v| is_schema_ref(v))
                    .ok_or(JournalError::Schema(
                        "a reference list holds a non-reference",
                    ))?;
                if !seen.insert(v) {
                    return Err(JournalError::Schema("a reference list has a duplicate"));
                }
                out.push(v.to_string());
            }
            Ok(out)
        }
        _ => Err(JournalError::Schema("a reference list is missing")),
    }
}

fn req_time(obj: &Map<String, Value>, key: &str) -> Result<String, JournalError> {
    match obj.get(key) {
        Some(Value::String(v)) if is_schema_time(v) => Ok(v.clone()),
        _ => Err(JournalError::Schema(
            "a timestamp is missing or not a schema timestamp",
        )),
    }
}

fn opt_time(obj: &Map<String, Value>, key: &str) -> Result<Option<String>, JournalError> {
    match obj.get(key) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(v)) if is_schema_time(v) => Ok(Some(v.clone())),
        _ => Err(JournalError::Schema(
            "an optional timestamp is not null or a schema timestamp",
        )),
    }
}

fn opt_digest(obj: &Map<String, Value>, key: &str) -> Result<Option<String>, JournalError> {
    match obj.get(key) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(v)) if is_sha256_hex(v) => Ok(Some(v.clone())),
        _ => Err(JournalError::Schema(
            "an optional digest is not null or lowercase SHA-256 hex",
        )),
    }
}

/// Decode and validate one canonical schema-v1 event (the frame
/// plaintext without its trailing LF). This is the JSON Schema
/// check with formats enabled: closed key set, typed values,
/// format rules, canonical bytes (duplicate keys, reordering and
/// whitespace are all rejected) and the event digest.
pub fn parse_canonical_event(bytes: &[u8]) -> Result<JournalEnvelope, JournalError> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| JournalError::Schema("event is not UTF-8"))?;
    let value: Value = serde_json::from_str(text)
        .map_err(|_| JournalError::Schema("event is not a JSON document"))?;
    let obj = value
        .as_object()
        .ok_or(JournalError::Schema("event is not a JSON object"))?;
    let version = obj
        .get("schema_version")
        .and_then(Value::as_u64)
        .ok_or(JournalError::Schema(
            "schema_version is missing or not an unsigned integer",
        ))?;
    if version != u64::from(EVENT_SCHEMA_VERSION) {
        return Err(JournalError::UnsupportedSchema(version));
    }
    if obj.keys().any(|k| !ENVELOPE_KEYS.contains(&k.as_str())) {
        return Err(JournalError::Schema(
            "event has a key outside the schema-v1 allowlist",
        ));
    }
    if REQUIRED_ENVELOPE_KEYS.iter().any(|k| !obj.contains_key(*k)) {
        return Err(JournalError::Schema(
            "event is missing a required schema-v1 key",
        ));
    }
    let journal_id = req_ref(obj, "journal_id")?;
    let event_id = req_ref(obj, "event_id")?;
    let run_id = req_ref(obj, "run_id")?;
    let previous_digest = req_digest(obj, "previous_digest")?;
    let claimed_digest = req_digest(obj, "event_digest")?;
    let sequence = obj
        .get("sequence")
        .and_then(Value::as_u64)
        .filter(|s| (1..=MAX_SAFE_INTEGER).contains(s))
        .ok_or(JournalError::Schema(
            "sequence is not a safe positive integer",
        ))?;
    let outcome = obj
        .get("outcome")
        .and_then(Value::as_str)
        .and_then(EventOutcome::parse)
        .ok_or(JournalError::Schema(
            "outcome is not in the schema-v1 allowlist",
        ))?;
    let action = obj
        .get("action")
        .and_then(Value::as_str)
        .ok_or(JournalError::Schema("action is missing"))?;
    let kind = parse_event_kind(action, outcome).ok_or(JournalError::Schema(
        "action is not in the schema-v1 allowlist",
    ))?;
    if obj.get("sensitivity").and_then(Value::as_str) != Some(EVENT_SENSITIVITY) {
        return Err(JournalError::Schema(
            "sensitivity is not the schema-v1 constant",
        ));
    }
    let data_class = obj
        .get("data_class")
        .and_then(Value::as_str)
        .and_then(DataClass::parse)
        .ok_or(JournalError::Schema(
            "data_class is not in the schema-v1 allowlist",
        ))?;
    let item = match obj.get("item_ref") {
        None => None,
        Some(Value::String(v)) if is_opaque_ref(v) => Some(LogicalId::new(v.clone())),
        _ => {
            return Err(JournalError::Schema("item_ref is not an opaque reference"));
        }
    };
    let direction = match obj.get("direction") {
        None => None,
        Some(Value::String(v)) => Some(EventDirection::parse(v).ok_or(JournalError::Schema(
            "direction is not in the schema-v1 allowlist",
        ))?),
        _ => return Err(JournalError::Schema("direction is not a string")),
    };
    let meta = EventMeta {
        causal_event_ids: req_ref_list(obj, "causal_event_ids")?,
        occurred_at: req_time(obj, "occurred_at")?,
        observed_at: opt_time(obj, "observed_at")?,
        actor_ref: req_schema_ref(obj, "actor_ref")?,
        scope_epoch_id: req_schema_ref(obj, "scope_epoch_id")?,
        plan_digest: opt_digest(obj, "plan_digest")?,
        policy_version: req_schema_ref(obj, "policy_version")?,
        mapping_version: req_schema_ref(obj, "mapping_version")?,
        outcome,
        data_class,
        evidence_refs: req_ref_list(obj, "evidence_refs")?,
        operation_id: opt_schema_ref(obj, "operation_id")?,
        idempotency_key: opt_schema_ref(obj, "idempotency_key")?,
        source_binding_ref: opt_schema_ref(obj, "source_binding_ref")?,
        target_binding_ref: opt_schema_ref(obj, "target_binding_ref")?,
        direction,
    };
    let record = EventRecord {
        event_id,
        run_id,
        kind,
        item,
        meta,
    };
    validate_record(&record)?;
    let canonical = canonical_envelope(
        &journal_id,
        sequence,
        &previous_digest,
        &record,
        Some(&claimed_digest),
    );
    if canonical.as_bytes() != bytes {
        return Err(JournalError::Schema(
            "event bytes are not the canonical RFC 8785 encoding",
        ));
    }
    if event_digest(&journal_id, sequence, &previous_digest, &record) != claimed_digest {
        return Err(JournalError::Schema(
            "event_digest does not match the canonical envelope",
        ));
    }
    Ok(JournalEnvelope {
        journal_id,
        sequence,
        previous_digest,
        event_digest: claimed_digest,
        record,
    })
}

/// A secret-canary scanner (FI22). Holds each canary and the
/// SHA-256 hex digest of it; `Debug` shows only the count.
#[derive(Clone, Default)]
pub struct SecrecyScan {
    needles: Vec<Vec<u8>>,
}

impl std::fmt::Debug for SecrecyScan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SecrecyScan {{ needles: {} }}", self.needles.len())
    }
}

impl SecrecyScan {
    /// A scanner with no canaries (the allowlist still applies).
    pub fn none() -> SecrecyScan {
        SecrecyScan::default()
    }

    /// A scanner for these canary values. Empty canaries are ignored.
    pub fn with_canaries<I, S>(canaries: I) -> SecrecyScan
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut needles = Vec::new();
        for canary in canaries {
            let canary = canary.as_ref();
            if canary.is_empty() {
                continue;
            }
            needles.push(canary.as_bytes().to_vec());
            needles.push(sha256_hex(canary.as_bytes()).into_bytes());
        }
        SecrecyScan { needles }
    }

    /// True when `haystack` contains a canary or a canary's digest.
    pub fn contains_secret(&self, haystack: &[u8]) -> bool {
        self.needles.iter().any(|needle| {
            !needle.is_empty()
                && haystack
                    .windows(needle.len())
                    .any(|w| w == needle.as_slice())
        })
    }
}

/// One journal encryption key. The key bytes never leave this type
/// except into the cipher; `Debug` is redacted.
#[derive(Clone)]
pub struct JournalKey {
    key_id: u32,
    key: [u8; 32],
}

impl std::fmt::Debug for JournalKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "JournalKey {{ key_id: {}, key: <redacted> }}",
            self.key_id
        )
    }
}

impl JournalKey {
    pub fn new(key_id: u32, key: [u8; 32]) -> JournalKey {
        JournalKey { key_id, key }
    }

    pub fn key_id(&self) -> u32 {
        self.key_id
    }

    fn cipher(&self) -> ArtifactCipher {
        let key: aes_gcm::Key<ArtifactCipher> = self.key.into();
        ArtifactCipher::new(&key)
    }
}

/// The active append key plus retired keys kept for decryption.
#[derive(Debug, Clone)]
pub struct Keyring {
    active: u32,
    keys: BTreeMap<u32, JournalKey>,
}

impl Keyring {
    /// A keyring whose appends use `active`.
    pub fn new(active: JournalKey) -> Keyring {
        let id = active.key_id;
        let mut keys = BTreeMap::new();
        keys.insert(id, active);
        Keyring { active: id, keys }
    }

    /// Keep a retired key for decrypting older frames only.
    /// Refuses an ID already held with other bytes, and the same
    /// bytes under a second ID (one AES key must have one ID, or
    /// per-ID nonce tracking could miss a reuse).
    pub fn with_retired(mut self, key: JournalKey) -> Result<Keyring, JournalError> {
        if self.check_material(&key)? {
            return Ok(self);
        }
        self.keys.insert(key.key_id, key);
        Ok(self)
    }

    /// Roll over to a newer key. The new ID must be greater than the
    /// current active ID and its material must not conflict with a
    /// held key; the old key stays for decryption.
    pub fn rotate(&mut self, next: JournalKey) -> Result<(), JournalError> {
        if next.key_id <= self.active {
            return Err(JournalError::KeyDowngrade {
                last: self.active,
                active: next.key_id,
            });
        }
        let already_held = self.check_material(&next)?;
        self.active = next.key_id;
        if !already_held {
            self.keys.insert(next.key_id, next);
        }
        Ok(())
    }

    /// `Ok(true)` when exactly this key is already held, `Ok(false)`
    /// when it is new, `Err` when its ID or bytes conflict.
    fn check_material(&self, key: &JournalKey) -> Result<bool, JournalError> {
        let mut held = false;
        for (id, existing) in &self.keys {
            let same_bytes = existing.key == key.key;
            if *id == key.key_id {
                if !same_bytes {
                    return Err(JournalError::KeyConflict(key.key_id));
                }
                held = true;
            } else if same_bytes {
                return Err(JournalError::KeyConflict(key.key_id));
            }
        }
        Ok(held)
    }

    pub fn active_key_id(&self) -> u32 {
        self.active
    }

    fn get(&self, key_id: u32) -> Option<&JournalKey> {
        self.keys.get(&key_id)
    }

    fn active_key(&self) -> Option<&JournalKey> {
        self.keys.get(&self.active)
    }
}

/// The associated data bound to one frame.
fn frame_aad(journal_id: &str, key_id: u32, sequence: u64) -> Vec<u8> {
    let mut aad = Vec::with_capacity(64);
    aad.extend_from_slice(b"fleet-recon-journal/1\0");
    aad.extend_from_slice(journal_id.as_bytes());
    aad.push(0);
    aad.push(FRAME_VERSION);
    aad.extend_from_slice(&key_id.to_be_bytes());
    aad.extend_from_slice(&sequence.to_be_bytes());
    aad
}

/// Seal one frame. The journal draws a fresh nonce for every frame
/// and refuses reuse; this function is public only so fixtures can
/// build authenticated frames with chosen contents (for example an
/// unsupported schema version). Nonce uniqueness is the caller's
/// duty here.
pub fn seal_frame(
    journal_id: &str,
    key: &JournalKey,
    sequence: u64,
    nonce: [u8; 12],
    plaintext: &[u8],
) -> Result<Vec<u8>, JournalError> {
    let aad = frame_aad(journal_id, key.key_id, sequence);
    let nonce_arr: aes_gcm::aead::Nonce<ArtifactCipher> = nonce.into();
    let ciphertext = key
        .cipher()
        .encrypt(
            &nonce_arr,
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| JournalError::Storage("frame encryption failed".to_string()))?;
    if ciphertext.len() > MAX_FRAME_CIPHERTEXT {
        return Err(JournalError::Storage(
            "frame exceeds the size bound".to_string(),
        ));
    }
    let len = u32::try_from(ciphertext.len())
        .map_err(|_| JournalError::Storage("frame exceeds the size bound".to_string()))?;
    let mut frame = Vec::with_capacity(FRAME_HEADER_LEN + ciphertext.len());
    frame.extend_from_slice(&FRAME_MAGIC);
    frame.push(FRAME_VERSION);
    frame.extend_from_slice(&key.key_id.to_be_bytes());
    frame.extend_from_slice(&sequence.to_be_bytes());
    frame.extend_from_slice(&nonce);
    frame.extend_from_slice(&len.to_be_bytes());
    frame.extend_from_slice(&ciphertext);
    Ok(frame)
}

fn be_u32(bytes: &[u8]) -> u32 {
    let mut arr = [0u8; 4];
    arr.copy_from_slice(&bytes[..4]);
    u32::from_be_bytes(arr)
}

fn be_u64(bytes: &[u8]) -> u64 {
    let mut arr = [0u8; 8];
    arr.copy_from_slice(&bytes[..8]);
    u64::from_be_bytes(arr)
}

/// What replaying the frames produced, before the anchor check.
struct ReplayedFrames {
    events: Vec<JournalEnvelope>,
    used_nonces: HashSet<(u32, [u8; 12])>,
    last_key_id: Option<u32>,
    /// Bytes covered by intact frames.
    intact_len: usize,
    /// True when an incomplete final frame follows the intact ones.
    torn_tail: bool,
}

/// Strict replay: a torn tail is an error.
fn replay_frames(
    journal_id: &str,
    bytes: &[u8],
    keyring: &Keyring,
) -> Result<ReplayedFrames, JournalError> {
    let frames = replay_frames_lenient(journal_id, bytes, keyring)?;
    if frames.torn_tail {
        return Err(JournalError::TornTail {
            intact_events: frames.events.len() as u64,
        });
    }
    Ok(frames)
}

/// Replay that stops at an incomplete final frame instead of
/// failing; every other defect still fails.
fn replay_frames_lenient(
    journal_id: &str,
    bytes: &[u8],
    keyring: &Keyring,
) -> Result<ReplayedFrames, JournalError> {
    let mut out = ReplayedFrames {
        events: Vec::new(),
        used_nonces: HashSet::new(),
        last_key_id: None,
        intact_len: 0,
        torn_tail: false,
    };
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut offset = 0usize;
    while offset < bytes.len() {
        let expected = out.events.len() as u64 + 1;
        let rest = &bytes[offset..];
        if rest.len() < FRAME_HEADER_LEN {
            out.torn_tail = true;
            break;
        }
        if rest[..4] != FRAME_MAGIC || rest[4] != FRAME_VERSION {
            return Err(JournalError::CorruptFrame { sequence: expected });
        }
        let key_id = be_u32(&rest[5..9]);
        let sequence = be_u64(&rest[9..17]);
        let mut nonce = [0u8; 12];
        nonce.copy_from_slice(&rest[17..29]);
        let ct_len = be_u32(&rest[29..33]) as usize;
        if !(TAG_LEN..=MAX_FRAME_CIPHERTEXT).contains(&ct_len) {
            return Err(JournalError::CorruptFrame { sequence: expected });
        }
        if rest.len() < FRAME_HEADER_LEN + ct_len {
            out.torn_tail = true;
            break;
        }
        let ciphertext = &rest[FRAME_HEADER_LEN..FRAME_HEADER_LEN + ct_len];
        if sequence != expected {
            return Err(JournalError::ChainBroken { sequence: expected });
        }
        let key = keyring
            .get(key_id)
            .ok_or(JournalError::KeyUnavailable(key_id))?;
        if let Some(last) = out.last_key_id.filter(|&last| key_id < last) {
            return Err(JournalError::KeyDowngrade {
                last,
                active: key_id,
            });
        }
        if !out.used_nonces.insert((key_id, nonce)) {
            return Err(JournalError::NonceReuse { key_id });
        }
        let aad = frame_aad(journal_id, key_id, sequence);
        let nonce_arr: aes_gcm::aead::Nonce<ArtifactCipher> = nonce.into();
        let plaintext = key
            .cipher()
            .decrypt(
                &nonce_arr,
                Payload {
                    msg: ciphertext,
                    aad: &aad,
                },
            )
            .map_err(|_| JournalError::Authentication { sequence })?;
        let body = match plaintext.split_last() {
            Some((b'\n', body)) => body,
            _ => return Err(JournalError::Schema("frame plaintext is not LF-terminated")),
        };
        let envelope = parse_canonical_event(body)?;
        let previous = out
            .events
            .last()
            .map_or(GENESIS_DIGEST, |e| e.event_digest.as_str());
        if envelope.journal_id != journal_id
            || envelope.sequence != sequence
            || envelope.previous_digest != previous
        {
            return Err(JournalError::ChainBroken { sequence });
        }
        if !seen_ids.insert(envelope.record.event_id.clone()) {
            return Err(JournalError::DuplicateEventId);
        }
        out.last_key_id = Some(key_id);
        out.events.push(envelope);
        offset += FRAME_HEADER_LEN + ct_len;
        out.intact_len = offset;
    }
    Ok(out)
}

/// The journal head an anchor acknowledges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TailHead {
    pub journal_id: String,
    pub sequence: u64,
    pub digest: String,
}

/// An independently protected, monotonic tail anchor. See the
/// module documentation for the required failure domain.
pub trait AnchorPort {
    /// Durably acknowledge `head`. Must refuse a lower sequence than
    /// already acknowledged, or a different digest at the same one.
    fn acknowledge(&self, head: &TailHead) -> Result<(), PortError>;
    /// The latest acknowledged head for `journal_id`, if any.
    fn latest(&self, journal_id: &str) -> Result<Option<TailHead>, PortError>;
}

/// What replay can claim about tail rollback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnchorStatus {
    /// No acknowledged anchor: intact evidence replays, but a tail
    /// rollback to an older valid prefix cannot be detected.
    TailRollbackUnproven,
    /// The journal extends the anchored head; `unacknowledged_tail`
    /// events were written after the last acknowledgement.
    Anchored {
        anchored_sequence: u64,
        unacknowledged_tail: u64,
    },
}

fn check_anchor(
    journal_id: &str,
    events: &[JournalEnvelope],
    anchor: Option<&dyn AnchorPort>,
) -> Result<AnchorStatus, JournalError> {
    let Some(anchor) = anchor else {
        return Ok(AnchorStatus::TailRollbackUnproven);
    };
    let latest = anchor
        .latest(journal_id)
        .map_err(|e| JournalError::Anchor(e.0))?;
    let Some(head) = latest else {
        return Ok(AnchorStatus::TailRollbackUnproven);
    };
    let present = events.len() as u64;
    if head.journal_id != journal_id {
        return Err(JournalError::AnchorMismatch {
            sequence: head.sequence,
        });
    }
    if head.sequence > present {
        return Err(JournalError::RollbackDetected {
            anchored: head.sequence,
            present,
        });
    }
    if head.sequence == 0 {
        if head.digest != GENESIS_DIGEST {
            return Err(JournalError::AnchorMismatch { sequence: 0 });
        }
        return Ok(AnchorStatus::Anchored {
            anchored_sequence: 0,
            unacknowledged_tail: present,
        });
    }
    let at = usize::try_from(head.sequence - 1)
        .ok()
        .and_then(|i| events.get(i))
        .ok_or(JournalError::RollbackDetected {
            anchored: head.sequence,
            present,
        })?;
    if at.event_digest != head.digest {
        return Err(JournalError::AnchorMismatch {
            sequence: head.sequence,
        });
    }
    Ok(AnchorStatus::Anchored {
        anchored_sequence: head.sequence,
        unacknowledged_tail: present - head.sequence,
    })
}

/// The result of verifying a journal's bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayReport {
    pub events: Vec<JournalEnvelope>,
    pub anchor: AnchorStatus,
}

impl ReplayReport {
    pub fn prefix_len(&self) -> u64 {
        self.events.len() as u64
    }
}

/// Verify and decode journal bytes: framing, authentication, key
/// and nonce rules, canonical schema-v1 events, the hash chain,
/// event-ID uniqueness and, when an anchor is given, rollback.
pub fn replay(
    journal_id: &str,
    bytes: &[u8],
    keyring: &Keyring,
    anchor: Option<&dyn AnchorPort>,
) -> Result<ReplayReport, JournalError> {
    let frames = replay_frames(journal_id, bytes, keyring)?;
    let status = check_anchor(journal_id, &frames.events, anchor)?;
    Ok(ReplayReport {
        events: frames.events,
        anchor: status,
    })
}

/// The split of a journal with an interrupted final append.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TornTailRecovery {
    /// The verified intact frames, to be written to a *new* journal
    /// file. Never truncate the original in place.
    pub intact_prefix: Vec<u8>,
    /// The incomplete final frame, kept as suspect evidence.
    pub quarantined_tail: Vec<u8>,
    /// Replay of the intact prefix, including its anchor status.
    pub report: ReplayReport,
}

/// Recover from an interrupted append. Every intact frame must still
/// verify (interior corruption fails as in [`replay`]), and the
/// intact prefix is checked against the independent anchor: if the
/// anchor acknowledged the torn event, recovery fails closed
/// (`RollbackDetected`) and the journal must be restored instead.
/// The caller writes `intact_prefix` to a fresh journal and keeps
/// the original file, with its quarantined tail, as evidence.
pub fn recover_torn_tail(
    journal_id: &str,
    bytes: &[u8],
    keyring: &Keyring,
    anchor: Option<&dyn AnchorPort>,
) -> Result<TornTailRecovery, JournalError> {
    let frames = replay_frames_lenient(journal_id, bytes, keyring)?;
    let status = check_anchor(journal_id, &frames.events, anchor)?;
    let (intact, tail) = bytes.split_at(frames.intact_len.min(bytes.len()));
    Ok(TornTailRecovery {
        intact_prefix: intact.to_vec(),
        quarantined_tail: tail.to_vec(),
        report: ReplayReport {
            events: frames.events,
            anchor: status,
        },
    })
}

/// Durable byte storage for frames.
pub trait FrameStore {
    /// Append `bytes` and make them durable (fsync) before returning.
    fn append_durable(&self, bytes: &[u8]) -> Result<(), PortError>;
    /// Every stored byte, in order.
    fn read_all(&self) -> Result<Vec<u8>, PortError>;
    /// The stored length in bytes, used to detect another writer.
    fn stored_len(&self) -> Result<u64, PortError> {
        Ok(self.read_all()?.len() as u64)
    }
}

/// A single append-only journal file, created 0600 and held under
/// an exclusive advisory lock (`flock`) for the store's lifetime, so
/// a second writer cannot open it. Every frame is appended with
/// fsync; creating the file also fsyncs its directory.
#[derive(Debug)]
pub struct FileFrameStore {
    path: PathBuf,
    file: Mutex<std::fs::File>,
}

impl FileFrameStore {
    pub fn open(path: impl AsRef<Path>) -> Result<FileFrameStore, PortError> {
        let path = path.as_ref().to_path_buf();
        let mut options = OpenOptions::new();
        options.create(true).append(true).read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options
            .open(&path)
            .map_err(|_| PortError("journal file could not be opened".to_string()))?;
        #[cfg(unix)]
        {
            use std::os::unix::io::AsRawFd;
            // SAFETY: flock on a descriptor owned by `file`, which
            // outlives the call; no memory is passed.
            let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
            if rc != 0 {
                return Err(PortError(
                    "journal file is locked by another writer".to_string(),
                ));
            }
        }
        file.sync_all()
            .map_err(|_| PortError("journal file could not be synced".to_string()))?;
        #[cfg(unix)]
        {
            let parent = match path.parent() {
                Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
                _ => PathBuf::from("."),
            };
            std::fs::File::open(&parent)
                .and_then(|dir| dir.sync_all())
                .map_err(|_| PortError("journal directory could not be synced".to_string()))?;
        }
        Ok(FileFrameStore {
            path,
            file: Mutex::new(file),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl FrameStore for FileFrameStore {
    fn append_durable(&self, bytes: &[u8]) -> Result<(), PortError> {
        let mut file = self
            .file
            .lock()
            .map_err(|_| PortError("journal file lock poisoned".to_string()))?;
        file.write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| PortError("journal append or fsync failed".to_string()))
    }

    fn read_all(&self) -> Result<Vec<u8>, PortError> {
        let mut file = std::fs::File::open(&self.path)
            .map_err(|_| PortError("journal file could not be read".to_string()))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)
            .map_err(|_| PortError("journal file could not be read".to_string()))?;
        Ok(bytes)
    }

    fn stored_len(&self) -> Result<u64, PortError> {
        std::fs::metadata(&self.path)
            .map(|m| m.len())
            .map_err(|_| PortError("journal file could not be read".to_string()))
    }
}

impl<T: FrameStore + ?Sized> FrameStore for std::sync::Arc<T> {
    fn append_durable(&self, bytes: &[u8]) -> Result<(), PortError> {
        (**self).append_durable(bytes)
    }

    fn read_all(&self) -> Result<Vec<u8>, PortError> {
        (**self).read_all()
    }

    fn stored_len(&self) -> Result<u64, PortError> {
        (**self).stored_len()
    }
}

/// An in-memory frame store with fault hooks, for synthetic tests.
#[derive(Debug, Default)]
pub struct MemFrameStore {
    bytes: Mutex<Vec<u8>>,
    failing_appends: Mutex<u32>,
}

impl MemFrameStore {
    pub fn new() -> MemFrameStore {
        MemFrameStore::default()
    }

    /// Make the next `n` appends fail without writing (an fsync
    /// failure before the frame became durable).
    pub fn fail_next_appends(&self, n: u32) {
        if let Ok(mut failing) = self.failing_appends.lock() {
            *failing = n;
        }
    }

    /// A copy of every stored byte.
    pub fn snapshot(&self) -> Vec<u8> {
        self.bytes.lock().map(|b| b.clone()).unwrap_or_default()
    }

    /// Replace the stored bytes (simulates rollback or tampering).
    pub fn replace(&self, bytes: Vec<u8>) {
        if let Ok(mut stored) = self.bytes.lock() {
            *stored = bytes;
        }
    }
}

impl FrameStore for MemFrameStore {
    fn append_durable(&self, bytes: &[u8]) -> Result<(), PortError> {
        let mut failing = self
            .failing_appends
            .lock()
            .map_err(|_| PortError("frame store lock poisoned".to_string()))?;
        if *failing > 0 {
            *failing -= 1;
            return Err(PortError("injected append/fsync failure".to_string()));
        }
        self.bytes
            .lock()
            .map_err(|_| PortError("frame store lock poisoned".to_string()))?
            .extend_from_slice(bytes);
        Ok(())
    }

    fn read_all(&self) -> Result<Vec<u8>, PortError> {
        Ok(self.snapshot())
    }
}

/// A source of 96-bit frame nonces.
pub trait NonceSource {
    fn next_nonce(&self) -> Result<[u8; 12], PortError>;
}

/// Random nonces from the operating system (`/dev/urandom`).
#[derive(Debug, Clone, Copy, Default)]
pub struct OsNonceSource;

impl NonceSource for OsNonceSource {
    fn next_nonce(&self) -> Result<[u8; 12], PortError> {
        let mut nonce = [0u8; 12];
        std::fs::File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut nonce))
            .map_err(|_| PortError("system randomness unavailable".to_string()))?;
        Ok(nonce)
    }
}

/// An in-memory monotonic anchor with an availability fault hook.
/// Synthetic only: production must back [`AnchorPort`] with an
/// independent failure domain.
#[derive(Debug, Default)]
pub struct MemAnchor {
    heads: Mutex<BTreeMap<String, TailHead>>,
    unavailable: Mutex<bool>,
}

impl MemAnchor {
    pub fn new() -> MemAnchor {
        MemAnchor::default()
    }

    pub fn set_unavailable(&self, unavailable: bool) {
        if let Ok(mut flag) = self.unavailable.lock() {
            *flag = unavailable;
        }
    }

    fn is_unavailable(&self) -> bool {
        self.unavailable.lock().map(|f| *f).unwrap_or(true)
    }
}

impl AnchorPort for MemAnchor {
    fn acknowledge(&self, head: &TailHead) -> Result<(), PortError> {
        if self.is_unavailable() {
            return Err(PortError("anchor unavailable".to_string()));
        }
        let mut heads = self
            .heads
            .lock()
            .map_err(|_| PortError("anchor lock poisoned".to_string()))?;
        if let Some(current) = heads.get(&head.journal_id) {
            if head.sequence < current.sequence {
                return Err(PortError("anchor is monotonic".to_string()));
            }
            if head.sequence == current.sequence && head.digest != current.digest {
                return Err(PortError("anchor digest conflict".to_string()));
            }
        }
        heads.insert(head.journal_id.clone(), head.clone());
        Ok(())
    }

    fn latest(&self, journal_id: &str) -> Result<Option<TailHead>, PortError> {
        if self.is_unavailable() {
            return Err(PortError("anchor unavailable".to_string()));
        }
        Ok(self
            .heads
            .lock()
            .map_err(|_| PortError("anchor lock poisoned".to_string()))?
            .get(journal_id)
            .cloned())
    }
}

impl<T: AnchorPort + ?Sized> AnchorPort for std::sync::Arc<T> {
    fn acknowledge(&self, head: &TailHead) -> Result<(), PortError> {
        (**self).acknowledge(head)
    }

    fn latest(&self, journal_id: &str) -> Result<Option<TailHead>, PortError> {
        (**self).latest(journal_id)
    }
}

impl<T: NonceSource + ?Sized> NonceSource for std::sync::Arc<T> {
    fn next_nonce(&self) -> Result<[u8; 12], PortError> {
        (**self).next_nonce()
    }
}

/// Everything [`EncryptedJournal::open`] needs.
pub struct JournalConfig {
    pub journal_id: String,
    pub store: Box<dyn FrameStore>,
    pub keyring: Keyring,
    pub nonces: Box<dyn NonceSource>,
    pub anchor: Option<Box<dyn AnchorPort>>,
    pub secrecy: SecrecyScan,
}

#[derive(Debug, Default)]
struct JournalState {
    events: Vec<JournalEnvelope>,
    by_id: HashMap<String, usize>,
    used_nonces: HashSet<(u32, [u8; 12])>,
    last_key_id: Option<u32>,
    anchored_through: u64,
    halted: bool,
    /// Stored bytes this handle has verified or written.
    byte_len: u64,
    /// Event IDs whose append already returned an authorizing
    /// outcome through this handle. Events replayed at open are
    /// included: whether their effect ran is unknown here, so a
    /// repeat must reconcile, never re-run the effect.
    authorized: HashSet<String>,
}

/// The encrypted append-only journal: the step-5 [`JournalPort`].
pub struct EncryptedJournal {
    journal_id: String,
    store: Box<dyn FrameStore>,
    keyring: Keyring,
    nonces: Box<dyn NonceSource>,
    anchor: Option<Box<dyn AnchorPort>>,
    secrecy: SecrecyScan,
    state: Mutex<JournalState>,
}

impl std::fmt::Debug for EncryptedJournal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "EncryptedJournal {{ journal_id: {}, active_key: {} }}",
            self.journal_id,
            self.keyring.active_key_id()
        )
    }
}

impl EncryptedJournal {
    /// Open a journal: replay and verify every stored frame, check
    /// the anchor, and rebuild the in-memory head. Any corruption,
    /// torn tail, missing key or anchored rollback fails closed.
    pub fn open(config: JournalConfig) -> Result<EncryptedJournal, JournalError> {
        if !is_opaque_ref(&config.journal_id) {
            return Err(JournalError::Schema(
                "journal_id is not an opaque reference",
            ));
        }
        let bytes = config
            .store
            .read_all()
            .map_err(|e| JournalError::Storage(e.0))?;
        let frames = replay_frames(&config.journal_id, &bytes, &config.keyring)?;
        let status = check_anchor(&config.journal_id, &frames.events, config.anchor.as_deref())?;
        let anchored_through = match status {
            AnchorStatus::Anchored {
                anchored_sequence, ..
            } => anchored_sequence,
            AnchorStatus::TailRollbackUnproven => 0,
        };
        let by_id = frames
            .events
            .iter()
            .enumerate()
            .map(|(i, e)| (e.record.event_id.clone(), i))
            .collect();
        let authorized = frames
            .events
            .iter()
            .map(|e| e.record.event_id.clone())
            .collect();
        Ok(EncryptedJournal {
            journal_id: config.journal_id,
            store: config.store,
            keyring: config.keyring,
            nonces: config.nonces,
            anchor: config.anchor,
            secrecy: config.secrecy,
            state: Mutex::new(JournalState {
                events: frames.events,
                by_id,
                used_nonces: frames.used_nonces,
                last_key_id: frames.last_key_id,
                anchored_through,
                halted: false,
                byte_len: bytes.len() as u64,
                authorized,
            }),
        })
    }

    pub fn journal_id(&self) -> &str {
        &self.journal_id
    }

    fn lock(&self) -> Result<MutexGuard<'_, JournalState>, JournalError> {
        self.state
            .lock()
            .map_err(|_| JournalError::Storage("journal lock poisoned".to_string()))
    }

    /// Acknowledge the current head to the anchor if it is ahead.
    fn ensure_anchored(&self, state: &mut JournalState) -> Result<(), JournalError> {
        let Some(anchor) = self.anchor.as_deref() else {
            return Ok(());
        };
        let len = state.events.len() as u64;
        if state.anchored_through >= len {
            return Ok(());
        }
        let Some(last) = state.events.last() else {
            return Ok(());
        };
        anchor
            .acknowledge(&TailHead {
                journal_id: self.journal_id.clone(),
                sequence: len,
                digest: last.event_digest.clone(),
            })
            .map_err(|e| JournalError::Anchor(e.0))?;
        state.anchored_through = len;
        Ok(())
    }

    /// Append one event. [`AppendOutcome::Authorized`] means the
    /// frame is fsynced, any anchor acknowledged it, and this is the
    /// first time this handle reports it: the guarded effect may run
    /// once. A repeated identical event is an already-applied
    /// delivery: no new frame, no new sequence, and
    /// [`AppendOutcome::AlreadyApplied`] — its effect must be
    /// reconciled, never run again. The one exception is a retry
    /// after this handle failed to anchor the event: that retry is
    /// the first authorizing outcome, since no effect could have run.
    pub fn append_event(&self, record: &EventRecord) -> Result<AppendOutcome, JournalError> {
        validate_record(record)?;
        let mut state = self.lock()?;
        if state.halted {
            return Err(JournalError::Halted);
        }
        if let Some(&index) = state.by_id.get(&record.event_id) {
            let same = state
                .events
                .get(index)
                .is_some_and(|existing| existing.record == *record);
            if !same {
                return Err(JournalError::DuplicateEventId);
            }
            self.ensure_anchored(&mut state)?;
            let sequence = index as u64 + 1;
            if state.authorized.insert(record.event_id.clone()) {
                return Ok(AppendOutcome::Authorized(sequence));
            }
            return Ok(AppendOutcome::AlreadyApplied(sequence));
        }
        let key = self
            .keyring
            .active_key()
            .ok_or(JournalError::KeyUnavailable(self.keyring.active_key_id()))?;
        if let Some(last) = state.last_key_id.filter(|&last| key.key_id < last) {
            return Err(JournalError::KeyDowngrade {
                last,
                active: key.key_id,
            });
        }
        let sequence = state.events.len() as u64 + 1;
        if sequence > MAX_SAFE_INTEGER {
            return Err(JournalError::Schema(
                "sequence exceeds the safe integer range",
            ));
        }
        let previous = state
            .events
            .last()
            .map_or_else(|| GENESIS_DIGEST.to_string(), |e| e.event_digest.clone());
        let digest = event_digest(&self.journal_id, sequence, &previous, record);
        let canonical =
            canonical_envelope(&self.journal_id, sequence, &previous, record, Some(&digest));
        if self.secrecy.contains_secret(canonical.as_bytes()) {
            return Err(JournalError::SecretCanary);
        }
        let nonce = self
            .nonces
            .next_nonce()
            .map_err(|e| JournalError::Storage(e.0))?;
        if state.used_nonces.contains(&(key.key_id, nonce)) {
            return Err(JournalError::NonceReuse { key_id: key.key_id });
        }
        let mut plaintext = canonical.into_bytes();
        plaintext.push(b'\n');
        let frame = seal_frame(&self.journal_id, key, sequence, nonce, &plaintext)?;
        let stored = self
            .store
            .stored_len()
            .map_err(|e| JournalError::Storage(e.0))?;
        if stored != state.byte_len {
            state.halted = true;
            return Err(JournalError::ConcurrentWriter);
        }
        if let Err(e) = self.store.append_durable(&frame) {
            state.halted = true;
            return Err(JournalError::Storage(e.0));
        }
        state.byte_len += frame.len() as u64;
        state.used_nonces.insert((key.key_id, nonce));
        state.last_key_id = Some(key.key_id);
        let index = state.events.len();
        state.by_id.insert(record.event_id.clone(), index);
        state.events.push(JournalEnvelope {
            journal_id: self.journal_id.clone(),
            sequence,
            previous_digest: previous,
            event_digest: digest,
            record: record.clone(),
        });
        self.ensure_anchored(&mut state)?;
        state.authorized.insert(record.event_id.clone());
        Ok(AppendOutcome::Authorized(sequence))
    }

    /// Every verified event, in sequence order.
    pub fn events(&self) -> Result<Vec<JournalEnvelope>, JournalError> {
        Ok(self.lock()?.events.clone())
    }

    /// The current head (sequence 0 and the genesis digest when
    /// empty).
    pub fn head(&self) -> Result<TailHead, JournalError> {
        let state = self.lock()?;
        Ok(TailHead {
            journal_id: self.journal_id.clone(),
            sequence: state.events.len() as u64,
            digest: state
                .events
                .last()
                .map_or_else(|| GENESIS_DIGEST.to_string(), |e| e.event_digest.clone()),
        })
    }
}

/// What one append did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppendOutcome {
    /// Durable (and anchored, with an anchor) for the first time:
    /// the guarded effect may run once.
    Authorized(u64),
    /// Already applied at this sequence: reconcile, do not re-run.
    AlreadyApplied(u64),
}

impl AppendOutcome {
    pub fn sequence(&self) -> u64 {
        match self {
            AppendOutcome::Authorized(seq) | AppendOutcome::AlreadyApplied(seq) => *seq,
        }
    }
}

impl JournalPort for EncryptedJournal {
    /// Only an authorizing outcome is `Ok`; an already-applied
    /// repeat is an error, so [`append_then`] never runs a second
    /// effect for one intent.
    fn append(&self, event: &EventRecord) -> Result<u64, PortError> {
        match self.append_event(event)? {
            AppendOutcome::Authorized(seq) => Ok(seq),
            AppendOutcome::AlreadyApplied(seq) => Err(PortError(format!(
                "journal event already applied at sequence {seq}; reconcile its effect"
            ))),
        }
    }

    fn prefix_len(&self) -> Result<u64, PortError> {
        Ok(self.lock()?.events.len() as u64)
    }
}

/// Write-ahead ordering (P01): append `intent` durably, then run
/// `effect` with the durable prefix length. An append failure
/// returns before the effect is ever called.
pub fn append_then<J, T, F>(journal: &J, intent: &EventRecord, effect: F) -> Result<T, PortError>
where
    J: JournalPort + ?Sized,
    F: FnOnce(u64) -> T,
{
    let prefix = journal.append(intent)?;
    Ok(effect(prefix))
}

/// One metadata-index row: only the allowlisted columns. No item
/// IDs, artifact refs, native IDs, values or raw errors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MetadataRow {
    pub event_id: String,
    pub run_id: String,
    /// The journal sequence, when projected from the journal.
    pub sequence: Option<u64>,
    pub action: &'static str,
    pub schema_version: u32,
}

impl MetadataRow {
    /// Project a record (no sequence known).
    pub fn from_record(record: &EventRecord) -> MetadataRow {
        MetadataRow {
            event_id: record.event_id.clone(),
            run_id: record.run_id.clone(),
            sequence: None,
            action: record.kind.as_str(),
            schema_version: EVENT_SCHEMA_VERSION,
        }
    }

    /// Project a verified journal event.
    pub fn from_envelope(envelope: &JournalEnvelope) -> MetadataRow {
        MetadataRow {
            sequence: Some(envelope.sequence),
            ..MetadataRow::from_record(&envelope.record)
        }
    }

    /// True when both rows describe the same event (sequence aside).
    pub fn same_identity(&self, other: &MetadataRow) -> bool {
        self.event_id == other.event_id
            && self.run_id == other.run_id
            && self.action == other.action
            && self.schema_version == other.schema_version
    }

    /// Canonical bytes of the row (sorted keys), used for equality
    /// and canary scanning.
    pub fn canonical_bytes(&self) -> Vec<u8> {
        let mut out = String::from("{\"action\":");
        push_json_string(&mut out, self.action);
        out.push_str(",\"event_id\":");
        push_json_string(&mut out, &self.event_id);
        out.push_str(",\"run_id\":");
        push_json_string(&mut out, &self.run_id);
        out.push_str(&format!(",\"schema_version\":{}", self.schema_version));
        match self.sequence {
            Some(seq) => out.push_str(&format!(",\"sequence\":{seq}}}")),
            None => out.push_str(",\"sequence\":null}"),
        }
        out.into_bytes()
    }
}

/// Check a metadata row against the index allowlist.
pub fn validate_row(row: &MetadataRow) -> Result<(), JournalError> {
    if !is_opaque_ref(&row.event_id) || !is_opaque_ref(&row.run_id) {
        return Err(JournalError::Schema(
            "metadata row identifiers are not opaque",
        ));
    }
    if parse_event_kind(row.action, EventOutcome::Observed).is_none() {
        return Err(JournalError::Schema(
            "metadata row action is not a schema-v1 kind",
        ));
    }
    if row.schema_version != EVENT_SCHEMA_VERSION {
        return Err(JournalError::UnsupportedSchema(u64::from(
            row.schema_version,
        )));
    }
    if row
        .sequence
        .is_some_and(|seq| seq == 0 || seq > MAX_SAFE_INTEGER)
    {
        return Err(JournalError::Schema(
            "metadata row sequence is out of range",
        ));
    }
    Ok(())
}

/// Rebuild the metadata projection from verified journal events.
/// Event IDs must be unique.
pub fn rebuild_projection(events: &[JournalEnvelope]) -> Result<Vec<MetadataRow>, JournalError> {
    let mut seen = HashSet::new();
    let mut rows = Vec::with_capacity(events.len());
    for envelope in events {
        if !seen.insert(envelope.record.event_id.as_str()) {
            return Err(JournalError::DuplicateEventId);
        }
        rows.push(MetadataRow::from_envelope(envelope));
    }
    Ok(rows)
}

/// The remote metadata sink (for example a SQL projection). It must
/// deduplicate by event ID.
pub trait MetadataSink {
    fn receive(&self, row: &MetadataRow) -> Result<(), PortError>;
}

/// An in-memory sink that deduplicates by event ID, with an outage
/// fault hook.
#[derive(Debug, Default)]
pub struct MemSink {
    rows: Mutex<BTreeMap<String, MetadataRow>>,
    duplicates: Mutex<u64>,
    down: Mutex<bool>,
}

impl MemSink {
    pub fn new() -> MemSink {
        MemSink::default()
    }

    pub fn set_down(&self, down: bool) {
        if let Ok(mut flag) = self.down.lock() {
            *flag = down;
        }
    }

    /// Rows stored, keyed by event ID.
    pub fn rows(&self) -> Vec<MetadataRow> {
        self.rows
            .lock()
            .map(|r| r.values().cloned().collect())
            .unwrap_or_default()
    }

    /// Deliveries that repeated an already-stored event ID.
    pub fn duplicates(&self) -> u64 {
        self.duplicates.lock().map(|d| *d).unwrap_or(0)
    }
}

impl MetadataSink for MemSink {
    /// Deduplicates by event ID. A verified sequence refines a stored
    /// row that had none; a known sequence is never replaced by none;
    /// a conflicting row for the same ID is refused.
    fn receive(&self, row: &MetadataRow) -> Result<(), PortError> {
        if self.down.lock().map(|d| *d).unwrap_or(true) {
            return Err(PortError("metadata sink unavailable".to_string()));
        }
        let mut rows = self
            .rows
            .lock()
            .map_err(|_| PortError("sink lock poisoned".to_string()))?;
        if let Some(existing) = rows.get_mut(&row.event_id) {
            let conflicting = !existing.same_identity(row)
                || matches!((existing.sequence, row.sequence), (Some(a), Some(b)) if a != b);
            if conflicting {
                return Err(PortError(
                    "metadata sink row conflicts with event ID".to_string(),
                ));
            }
            if existing.sequence.is_none() && row.sequence.is_some() {
                existing.sequence = row.sequence;
                return Ok(());
            }
            if let Ok(mut d) = self.duplicates.lock() {
                *d += 1;
            }
            return Ok(());
        }
        rows.insert(row.event_id.clone(), row.clone());
        Ok(())
    }
}

/// What one delivery pass did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeliveryReport {
    pub delivered: u64,
    pub still_pending: u64,
    pub sink_unavailable: bool,
}

#[derive(Debug, Default)]
struct OutboxState {
    rows: BTreeMap<String, (MetadataRow, bool)>,
    order: Vec<String>,
}

/// The metadata outbox: the step-5 [`OutboxPort`]. Holds no provider
/// handle, so lag or loss here can never replay a provider effect.
#[derive(Debug, Default)]
pub struct MemOutbox {
    state: Mutex<OutboxState>,
    secrecy: SecrecyScan,
}

impl MemOutbox {
    pub fn new(secrecy: SecrecyScan) -> MemOutbox {
        MemOutbox {
            state: Mutex::new(OutboxState::default()),
            secrecy,
        }
    }

    fn lock(&self) -> Result<MutexGuard<'_, OutboxState>, JournalError> {
        self.state
            .lock()
            .map_err(|_| JournalError::Storage("outbox lock poisoned".to_string()))
    }

    /// Enqueue one projected row. The action must be a schema-v1
    /// event kind and the IDs opaque references. The same event ID
    /// with the same row is deduplicated (a verified sequence
    /// refines a pending row that had none, never the reverse); a
    /// conflicting row is refused.
    pub fn enqueue_row(&self, row: MetadataRow) -> Result<(), JournalError> {
        validate_row(&row)?;
        if self.secrecy.contains_secret(&row.canonical_bytes()) {
            return Err(JournalError::SecretCanary);
        }
        let mut state = self.lock()?;
        if let Some((existing, delivered)) = state.rows.get_mut(&row.event_id) {
            if !existing.same_identity(&row) {
                return Err(JournalError::DuplicateEventId);
            }
            match (existing.sequence, row.sequence) {
                (Some(a), Some(b)) if a != b => return Err(JournalError::DuplicateEventId),
                (None, Some(b)) => {
                    existing.sequence = Some(b);
                    // The sink holds the provisional row; send the
                    // refinement too (the sink deduplicates).
                    *delivered = false;
                }
                _ => {}
            }
            return Ok(());
        }
        state.order.push(row.event_id.clone());
        state.rows.insert(row.event_id.clone(), (row, false));
        Ok(())
    }

    /// Deliver pending rows in enqueue order. A sink outage stops
    /// the pass and leaves the rest pending; nothing is replayed
    /// anywhere but the sink.
    pub fn deliver(&self, sink: &dyn MetadataSink) -> Result<DeliveryReport, JournalError> {
        let mut state = self.lock()?;
        let mut delivered = 0u64;
        let mut sink_unavailable = false;
        let order = state.order.clone();
        for id in order {
            let Some((row, done)) = state.rows.get_mut(&id) else {
                continue;
            };
            if *done {
                continue;
            }
            if sink.receive(row).is_err() {
                sink_unavailable = true;
                break;
            }
            *done = true;
            delivered += 1;
        }
        let still_pending = state.rows.values().filter(|(_, done)| !done).count() as u64;
        Ok(DeliveryReport {
            delivered,
            still_pending,
            sink_unavailable,
        })
    }

    /// Every row, pending or delivered, in enqueue order.
    pub fn rows(&self) -> Result<Vec<MetadataRow>, JournalError> {
        let state = self.lock()?;
        Ok(state
            .order
            .iter()
            .filter_map(|id| state.rows.get(id).map(|(row, _)| row.clone()))
            .collect())
    }
}

impl OutboxPort for MemOutbox {
    fn enqueue(&self, event: &EventRecord) -> Result<(), PortError> {
        validate_record(event)?;
        Ok(self.enqueue_row(MetadataRow::from_record(event))?)
    }

    fn pending_count(&self) -> Result<u64, PortError> {
        Ok(self.lock()?.rows.values().filter(|(_, done)| !done).count() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StaticAnchor(TailHead);
    impl AnchorPort for StaticAnchor {
        fn acknowledge(&self, _head: &TailHead) -> Result<(), PortError> {
            Ok(())
        }

        fn latest(&self, _journal_id: &str) -> Result<Option<TailHead>, PortError> {
            Ok(Some(self.0.clone()))
        }
    }

    #[test]
    fn schema_time_accepts_valid_rfc3339_utc_and_rejects_malformed() {
        for good in [
            "2026-12-23T14:26:24Z",
            "2024-02-29T23:59:59.123456Z",
            "2026-06-30T23:59:60.5Z",
        ] {
            assert!(is_schema_time(good), "expected valid timestamp: {good}");
        }
        for bad in [
            "ZZZZ-ZZ-ZZTZZ:ZZ:ZZZ",
            "2026-99-99T99:99:99Z",
            "2025-02-29T00:00:00Z",
            "2026-01-01T24:00:00Z",
            "2026-01-01T00:00:00.Z",
            "2026-01-01T00:00:00..1Z",
            "2026-01-01T00:00:00Z123Z",
            "2026-01-01T00:00:00.1234567890Z",
        ] {
            assert!(!is_schema_time(bad), "expected invalid timestamp: {bad}");
        }
    }

    #[test]
    fn check_anchor_rejects_non_genesis_digest_at_sequence_zero() {
        let bad_anchor = StaticAnchor(TailHead {
            journal_id: "j-1".to_string(),
            sequence: 0,
            digest: "1111111111111111111111111111111111111111111111111111111111111111"
                .to_string(),
        });
        assert_eq!(
            check_anchor("j-1", &[], Some(&bad_anchor)),
            Err(JournalError::AnchorMismatch { sequence: 0 })
        );

        let good_anchor = StaticAnchor(TailHead {
            journal_id: "j-1".to_string(),
            sequence: 0,
            digest: GENESIS_DIGEST.to_string(),
        });
        assert_eq!(
            check_anchor("j-1", &[], Some(&good_anchor)),
            Ok(AnchorStatus::Anchored {
                anchored_sequence: 0,
                unacknowledged_tail: 0,
            })
        );
    }
}
