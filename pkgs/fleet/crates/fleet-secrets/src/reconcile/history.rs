//! Mirrored immutable history and one-sided backfill (REC-05a,
//! step 7 of the fleet-reconciliation plan for #9159).
//!
//! A `zz.delete` history record keeps a prior protected value
//! recoverable before any active item is changed or retired. This
//! module owns:
//!
//! - **Deterministic logical history identity.** A
//!   [`HistoryRecord`] binds the subject item, the lifecycle reason,
//!   the date, the original native binding, the optional replacement
//!   and repair links and the encrypted snapshot reference. Its
//!   identity is `zz.delete.<date>.<reason>.<sha256>` over a closed
//!   canonical form, so the same history always gets the same
//!   identity and per-destination operation key, across runs and
//!   restarts. Nothing time- or attempt-dependent goes into it; the
//!   date is the caller's recorded date, never read from a clock.
//! - **Mirrored creation.** [`HistoryMirror::mirror`] creates one
//!   copy per required destination through the step-1
//!   [`HistoryPort`], journals `history_intent` before each request,
//!   records the outcome in the step-4 [`ReceiptLedger`], reconciles
//!   a lost reply by lookup (never a blind second create), reads each
//!   copy back and only then seals a [`ProtectedHistoryReceipt`].
//! - **The verified-history authorization.** [`VerifiedHistory`] can
//!   only be produced by this module, and only when *every* required
//!   destination has a readback-verified copy that matches its
//!   authenticated receipt. A later active write (step 8) takes it as
//!   its precondition; a failed second replica withholds it.
//! - **One-sided backfill.** [`HistoryMirror::backfill`]
//!   authenticates the existing copy against its protected receipt
//!   first, then creates only the missing required replicas under the
//!   same logical identity. A suspect source is an
//!   [`IntegrityIncident`], never a replication source.
//! - **Tamper detection and additive repair.**
//!   [`HistoryMirror::audit`] re-reads copies against their receipts.
//!   A changed or missing copy is an incident; recovery is a new,
//!   linked history record created from the authenticated snapshot
//!   after a [`ReviewedRepair`] ([`plan_additive_repair`]). Fleet
//!   never edits, overwrites or deletes a history copy, and the port
//!   offers no such operation. Nothing here claims the provider keeps
//!   copies immutable (no hosted WORM claim): that is exactly why each
//!   copy has an independent authenticated receipt.
//!
//! The protected receipt is authenticated with the pinned
//! [`ArtifactCipher`] (AES-256-GCM used as a MAC over the receipt's
//! canonical bytes, with a fresh random nonce per receipt) under a
//! [`ReceiptKey`] that is held apart from the history provider.
//!
//! No active item update or retirement happens in this module, and it
//! has no live entrypoint. Synthetic fixtures only.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use aes_gcm::KeyInit;
use aes_gcm::aead::{Aead, Payload};
use sha2::{Digest, Sha256};

use super::contract::{
    ArtifactCipher, EncryptedArtifactRef, EventDirection, EventKind, EventMeta, EventOutcome,
    EventRecord, HistoryPort, JournalPort, LogicalId, NativeBinding, NativeId, OperationReceipt,
    PlannedEffect, PortError, ReadbackProof, ReceiptOutcome, Revision, synthetic_plan_digest,
};
use super::guards::{
    BeginDecision, HoldReason, LookupCapabilities, LookupResult, OperationKey, ReceiptLedger,
    Resolution,
};
use super::journal::NonceSource;

/// The plan step that owns this module.
pub const OWNING_STEP: u32 = 7;

/// The fixed prefix of every Fleet history identity.
pub const HISTORY_PREFIX: &str = "zz.delete";

const MAX_REF_LEN: usize = 128;

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// An opaque reference usable in identities and journal events:
/// `[A-Za-z0-9._:-]`, starting with an alphanumeric, at most 128
/// bytes.
fn is_opaque_ref(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_REF_LEN
        && s.as_bytes()
            .first()
            .copied()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

/// A component that goes into a line of a canonical form: printable
/// ASCII, no line breaks, not empty.
fn is_line_safe(s: &str) -> bool {
    !s.trim().is_empty() && s.bytes().all(|b| (0x20..0x7f).contains(&b))
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

// ---------------------------------------------------------------
// Errors
// ---------------------------------------------------------------

/// A value-free history failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryError {
    /// A record, destination or receipt field is malformed.
    Schema(&'static str),
    /// The record has no recoverable prior value. Nothing is created
    /// and nothing is fabricated; the item stays on hold.
    UnrecoverablePriorValue,
    /// A required destination has no configured replica.
    UnknownDestination(String),
    /// No required destination was named.
    NoRequiredDestination,
    /// The journal refused the event that must precede (or record)
    /// an effect. The effect it precedes did not run.
    Journal(String),
    /// Randomness for a receipt nonce was unavailable.
    Nonce(String),
    /// A protected receipt failed authentication.
    ReceiptUnauthenticated,
    /// Backfill needs an authenticated receipt for the existing copy.
    NoAuthenticatedSource { destination: String },
    /// An additive repair was asked for without a matching review.
    RepairNeedsReview,
    /// The repair inputs do not describe the same history.
    RepairMismatch(&'static str),
}

impl std::fmt::Display for HistoryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HistoryError::Schema(what) => write!(f, "history schema violation: {what}"),
            HistoryError::UnrecoverablePriorValue => {
                write!(f, "no recoverable prior value; held without fabrication")
            }
            HistoryError::UnknownDestination(d) => write!(f, "no replica configured for {d}"),
            HistoryError::NoRequiredDestination => write!(f, "no required history destination"),
            HistoryError::Journal(e) => write!(f, "journal refused history event: {e}"),
            HistoryError::Nonce(e) => write!(f, "receipt nonce unavailable: {e}"),
            HistoryError::ReceiptUnauthenticated => {
                write!(f, "protected history receipt failed authentication")
            }
            HistoryError::NoAuthenticatedSource { destination } => {
                write!(
                    f,
                    "no authenticated receipt for existing copy at {destination}"
                )
            }
            HistoryError::RepairNeedsReview => {
                write!(f, "additive history repair requires a matching review")
            }
            HistoryError::RepairMismatch(what) => write!(f, "repair inputs disagree: {what}"),
        }
    }
}

impl std::error::Error for HistoryError {}

// ---------------------------------------------------------------
// Reasons and dates
// ---------------------------------------------------------------

/// Why a history record exists. Rotation (`RetiredSuperseded`) and
/// deletion (`DeletedOnSource`) are different facts and produce
/// different identities.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HistoryReason {
    RetiredSuperseded,
    DeletedOnSource,
    Moved,
    ScopeRemoved,
    Revoked,
    Compromised,
    Inaccessible,
    Unknown,
    DuplicateInvalid,
}

impl HistoryReason {
    /// The schema name of the reason.
    pub fn as_str(&self) -> &'static str {
        match self {
            HistoryReason::RetiredSuperseded => "retired_superseded",
            HistoryReason::DeletedOnSource => "deleted_on_source",
            HistoryReason::Moved => "moved",
            HistoryReason::ScopeRemoved => "scope_removed",
            HistoryReason::Revoked => "revoked",
            HistoryReason::Compromised => "compromised",
            HistoryReason::Inaccessible => "inaccessible",
            HistoryReason::Unknown => "unknown",
            HistoryReason::DuplicateInvalid => "duplicate_invalid",
        }
    }

    /// The reason as it appears in a history identity (hyphens, so
    /// the identity stays an opaque reference).
    pub fn token(&self) -> &'static str {
        match self {
            HistoryReason::RetiredSuperseded => "retired-superseded",
            HistoryReason::DeletedOnSource => "deleted-on-source",
            HistoryReason::Moved => "moved",
            HistoryReason::ScopeRemoved => "scope-removed",
            HistoryReason::Revoked => "revoked",
            HistoryReason::Compromised => "compromised",
            HistoryReason::Inaccessible => "inaccessible",
            HistoryReason::Unknown => "unknown",
            HistoryReason::DuplicateInvalid => "duplicate-invalid",
        }
    }
}

/// A calendar date in `YYYY-MM-DD` form, validated. Supplied by the
/// caller from the recorded event, never read from a clock here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HistoryDate {
    year: u16,
    month: u8,
    day: u8,
}

impl HistoryDate {
    pub fn parse(s: &str) -> Result<HistoryDate, HistoryError> {
        let b = s.as_bytes();
        let shape = b.len() == 10
            && b[4] == b'-'
            && b[7] == b'-'
            && b.iter()
                .enumerate()
                .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
        if !shape {
            return Err(HistoryError::Schema("date must be YYYY-MM-DD"));
        }
        let num = |r: std::ops::Range<usize>| -> u32 {
            b[r].iter()
                .fold(0u32, |acc, c| acc * 10 + u32::from(c - b'0'))
        };
        let (year, month, day) = (num(0..4), num(5..7), num(8..10));
        let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
        let max_day = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => return Err(HistoryError::Schema("date month out of range")),
        };
        if year == 0 || day == 0 || day > max_day {
            return Err(HistoryError::Schema("date day out of range"));
        }
        Ok(HistoryDate {
            year: year as u16,
            month: month as u8,
            day: day as u8,
        })
    }

    pub fn as_string(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

// ---------------------------------------------------------------
// History records and identity
// ---------------------------------------------------------------

/// What the history keeps of the prior value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PriorValue {
    /// The prior value, as an encrypted artifact reference.
    Recoverable(EncryptedArtifactRef),
    /// No recoverable prior value exists. Recorded honestly; never
    /// filled with a fabricated payload.
    Unrecoverable,
}

/// One logical `zz.delete` history record. Immutable once built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRecord {
    subject: LogicalId,
    reason: HistoryReason,
    date: HistoryDate,
    source: NativeBinding,
    replacement: Option<NativeBinding>,
    repairs: Option<LogicalId>,
    prior: PriorValue,
}

fn check_binding(b: &NativeBinding) -> Result<(), HistoryError> {
    if !is_line_safe(b.native_id.as_str()) || b.native_id.as_str().contains('@') {
        return Err(HistoryError::Schema("native id must be printable, no '@'"));
    }
    if !is_line_safe(b.revision.as_str()) {
        return Err(HistoryError::Schema("revision must be printable"));
    }
    Ok(())
}

fn check_artifact(a: &EncryptedArtifactRef) -> Result<(), HistoryError> {
    if !is_opaque_ref(&a.artifact_id) {
        return Err(HistoryError::Schema(
            "artifact id must be an opaque reference",
        ));
    }
    if !is_sha256_hex(&a.ciphertext_sha256) {
        return Err(HistoryError::Schema("ciphertext digest must be sha256 hex"));
    }
    if a.cipher != super::contract::ARTIFACT_CIPHER_NAME {
        return Err(HistoryError::Schema(
            "artifact cipher is not the pinned suite",
        ));
    }
    Ok(())
}

fn binding_line(b: &NativeBinding) -> String {
    format!("{}@{}", b.native_id.as_str(), b.revision.as_str())
}

fn artifact_line(a: &EncryptedArtifactRef) -> String {
    format!("{}:{}:{}", a.artifact_id, a.ciphertext_sha256, a.cipher)
}

impl HistoryRecord {
    /// Build and validate a history record.
    pub fn new(
        subject: LogicalId,
        reason: HistoryReason,
        date: HistoryDate,
        source: NativeBinding,
        prior: PriorValue,
    ) -> Result<HistoryRecord, HistoryError> {
        if !is_opaque_ref(subject.as_str()) {
            return Err(HistoryError::Schema("subject must be an opaque reference"));
        }
        check_binding(&source)?;
        if let PriorValue::Recoverable(a) = &prior {
            check_artifact(a)?;
        }
        Ok(HistoryRecord {
            subject,
            reason,
            date,
            source,
            replacement: None,
            repairs: None,
            prior,
        })
    }

    /// Link the native item that replaces the original (for example
    /// the rotated value's item).
    pub fn with_replacement(mut self, replacement: NativeBinding) -> Result<Self, HistoryError> {
        check_binding(&replacement)?;
        if replacement == self.source {
            return Err(HistoryError::Schema(
                "replacement binding must differ from source binding",
            ));
        }
        self.replacement = Some(replacement);
        Ok(self)
    }

    pub fn subject(&self) -> &LogicalId {
        &self.subject
    }
    pub fn reason(&self) -> HistoryReason {
        self.reason
    }
    pub fn date(&self) -> HistoryDate {
        self.date
    }
    pub fn source(&self) -> &NativeBinding {
        &self.source
    }
    pub fn replacement(&self) -> Option<&NativeBinding> {
        self.replacement.as_ref()
    }
    /// The suspect history identity this record repairs, if any.
    pub fn repairs(&self) -> Option<&LogicalId> {
        self.repairs.as_ref()
    }
    pub fn prior(&self) -> &PriorValue {
        &self.prior
    }

    /// The closed canonical form the identity is computed over.
    pub fn canonical(&self) -> String {
        let prior = match &self.prior {
            PriorValue::Recoverable(a) => artifact_line(a),
            PriorValue::Unrecoverable => "unrecoverable".to_string(),
        };
        format!(
            "fleet-recon-history/1\nsubject:{}\nreason:{}\ndate:{}\nsource:{}\nreplacement:{}\nrepairs:{}\nprior:{}\n",
            self.subject.as_str(),
            self.reason.as_str(),
            self.date.as_string(),
            binding_line(&self.source),
            self.replacement
                .as_ref()
                .map(binding_line)
                .unwrap_or_else(|| "-".to_string()),
            self.repairs
                .as_ref()
                .map(|l| l.as_str().to_string())
                .unwrap_or_else(|| "-".to_string()),
            prior,
        )
    }

    /// The deterministic logical history identity:
    /// `zz.delete.<date>.<reason>.<sha256 of canonical form>`.
    pub fn history_id(&self) -> LogicalId {
        LogicalId::new(format!(
            "{HISTORY_PREFIX}.{}.{}.{}",
            self.date.as_string(),
            self.reason.token(),
            sha256_hex(self.canonical().as_bytes())
        ))
    }
}

/// The deterministic operation key for creating `history_id`'s copy
/// at `destination`. Built through the step-4 key so every step
/// agrees on it: the history identity is the logical item, and the
/// effect is a per-destination history create.
pub fn history_operation_key(history_id: &LogicalId, destination: &str) -> OperationKey {
    OperationKey::for_effect(
        history_id,
        &PlannedEffect::BackfillHistory {
            logical_id: history_id.clone(),
            destination: destination.to_string(),
        },
    )
}

/// The content proof of one history copy: what a readback of the
/// copy at `destination` must project. Binds the history identity
/// (and through it the date, reason, source, replacement and repair
/// links), the destination and the encrypted snapshot reference. A
/// digest of ciphertext and identifiers only; never of a value.
pub fn history_copy_digest(
    history_id: &LogicalId,
    destination: &str,
    snapshot: &EncryptedArtifactRef,
) -> String {
    sha256_hex(
        format!(
            "fleet-recon-history-copy/1\nhistory:{}\ndestination:{}\nsnapshot:{}\n",
            history_id.as_str(),
            destination,
            artifact_line(snapshot)
        )
        .as_bytes(),
    )
}

// ---------------------------------------------------------------
// Protected receipts
// ---------------------------------------------------------------

/// The key that authenticates protected history receipts. Held apart
/// from every history provider; never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct ReceiptKey {
    key_id: u32,
    key: [u8; 32],
}

impl std::fmt::Debug for ReceiptKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReceiptKey")
            .field("key_id", &self.key_id)
            .field("key", &"<redacted>")
            .finish()
    }
}

impl ReceiptKey {
    pub fn new(key_id: u32, key: [u8; 32]) -> ReceiptKey {
        ReceiptKey { key_id, key }
    }

    pub fn key_id(&self) -> u32 {
        self.key_id
    }

    fn cipher(&self) -> ArtifactCipher {
        let key: aes_gcm::Key<ArtifactCipher> = self.key.into();
        ArtifactCipher::new(&key)
    }
}

const TAG_LEN: usize = 16;

/// The separately protected, authenticated receipt for one verified
/// history copy. Binds the history identity, destination, the native
/// binding the copy landed on, the copy's content proof and the
/// encrypted snapshot reference. A receipt whose fields change no
/// longer authenticates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectedHistoryReceipt {
    pub history_id: LogicalId,
    pub destination: String,
    pub binding: NativeBinding,
    pub copy_digest: String,
    pub snapshot: EncryptedArtifactRef,
    pub key_id: u32,
    nonce: [u8; 12],
    tag: [u8; TAG_LEN],
}

impl ProtectedHistoryReceipt {
    fn canonical(
        history_id: &LogicalId,
        destination: &str,
        binding: &NativeBinding,
        copy_digest: &str,
        snapshot: &EncryptedArtifactRef,
        key_id: u32,
    ) -> String {
        format!(
            "fleet-recon-history-receipt/1\nhistory:{}\ndestination:{}\nbinding:{}\ncopy:{}\nsnapshot:{}\nkey:{}\n",
            history_id.as_str(),
            destination,
            binding_line(binding),
            copy_digest,
            artifact_line(snapshot),
            key_id
        )
    }

    /// Seal a receipt. Public so durable storage can be modelled in
    /// tests; [`HistoryMirror`] seals receipts only after readback.
    pub fn seal(
        key: &ReceiptKey,
        nonces: &dyn NonceSource,
        history_id: &LogicalId,
        destination: &str,
        binding: &NativeBinding,
        copy_digest: &str,
        snapshot: &EncryptedArtifactRef,
    ) -> Result<ProtectedHistoryReceipt, HistoryError> {
        if !is_opaque_ref(history_id.as_str()) {
            return Err(HistoryError::Schema(
                "receipt history_id must be an opaque reference",
            ));
        }
        if !is_opaque_ref(destination) {
            return Err(HistoryError::Schema(
                "receipt destination must be an opaque reference",
            ));
        }
        check_binding(binding)?;
        if !is_line_safe(copy_digest) {
            return Err(HistoryError::Schema(
                "receipt copy_digest must be non-blank printable ASCII",
            ));
        }
        check_artifact(snapshot)?;
        let nonce = nonces.next_nonce().map_err(|e| HistoryError::Nonce(e.0))?;
        let aad = Self::canonical(
            history_id,
            destination,
            binding,
            copy_digest,
            snapshot,
            key.key_id,
        );
        let n: aes_gcm::aead::Nonce<ArtifactCipher> = nonce.into();
        let sealed = key
            .cipher()
            .encrypt(
                &n,
                Payload {
                    msg: &[],
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| HistoryError::Schema("receipt could not be sealed"))?;
        let tag: [u8; TAG_LEN] = sealed
            .as_slice()
            .try_into()
            .map_err(|_| HistoryError::Schema("unexpected receipt tag length"))?;
        Ok(ProtectedHistoryReceipt {
            history_id: history_id.clone(),
            destination: destination.to_string(),
            binding: binding.clone(),
            copy_digest: copy_digest.to_string(),
            snapshot: snapshot.clone(),
            key_id: key.key_id,
            nonce,
            tag,
        })
    }

    /// Check the receipt's authentication tag under `key`.
    pub fn authenticate(&self, key: &ReceiptKey) -> Result<(), HistoryError> {
        if key.key_id != self.key_id {
            return Err(HistoryError::ReceiptUnauthenticated);
        }
        let aad = Self::canonical(
            &self.history_id,
            &self.destination,
            &self.binding,
            &self.copy_digest,
            &self.snapshot,
            self.key_id,
        );
        let n: aes_gcm::aead::Nonce<ArtifactCipher> = self.nonce.into();
        key.cipher()
            .decrypt(
                &n,
                Payload {
                    msg: &self.tag,
                    aad: aad.as_bytes(),
                },
            )
            .map(|_| ())
            .map_err(|_| HistoryError::ReceiptUnauthenticated)
    }
}

// ---------------------------------------------------------------
// Incidents, statuses and the authorization token
// ---------------------------------------------------------------

/// What made a history copy suspect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncidentKind {
    /// The copy reads back with different content or binding than
    /// its authenticated receipt (or the expected content).
    Tampered,
    /// The copy no longer reads back at all.
    Disappeared,
    /// The stored receipt itself fails authentication.
    ReceiptUnauthenticated,
}

impl IncidentKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            IncidentKind::Tampered => "tampered",
            IncidentKind::Disappeared => "disappeared",
            IncidentKind::ReceiptUnauthenticated => "receipt_unauthenticated",
        }
    }
}

/// An `integrity_incident` for one history copy. Retains the evidence
/// (expected proof and what was observed). The suspect copy is left
/// exactly as found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrityIncident {
    pub history_id: LogicalId,
    pub destination: String,
    pub kind: IncidentKind,
    pub expected_digest: String,
    pub observed: Option<ReadbackProof>,
}

/// Why a destination is not verified yet (and not an incident).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingReason {
    /// The provider refused before any effect; a later run may try
    /// again under the same key.
    Refused,
    /// The provider could not be reached for create or readback.
    Unavailable,
    /// The outcome is unknown and reconciliation holds it.
    Held(HoldReason),
    /// Reconciliation proved one retry safe; the next run sends it.
    RetryReady,
    /// No verified copy is recorded for this destination (audit only).
    NotRecorded,
}

/// Where one required destination stands after a mirror, backfill or
/// audit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DestinationStatus {
    Verified(ProtectedHistoryReceipt),
    Pending(PendingReason),
    Incident(IntegrityIncident),
}

impl DestinationStatus {
    pub fn is_verified(&self) -> bool {
        matches!(self, DestinationStatus::Verified(_))
    }
}

/// The verified-history authorization. Only this module constructs
/// it, and only when every required destination holds a
/// readback-verified copy matching its authenticated receipt. An
/// active write or retirement takes it as a precondition; there is no
/// other way to obtain one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedHistory {
    history_id: LogicalId,
    subject: LogicalId,
    receipts: Vec<ProtectedHistoryReceipt>,
}

impl VerifiedHistory {
    pub fn history_id(&self) -> &LogicalId {
        &self.history_id
    }

    /// The active item this history protects.
    pub fn subject(&self) -> &LogicalId {
        &self.subject
    }

    pub fn receipts(&self) -> &[ProtectedHistoryReceipt] {
        &self.receipts
    }

    /// Whether every destination in `required` is covered.
    pub fn covers(&self, required: &[&str]) -> bool {
        required
            .iter()
            .all(|d| self.receipts.iter().any(|r| r.destination == *d))
    }
}

/// The result of one mirror, backfill or audit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirrorReport {
    pub history_id: LogicalId,
    pub statuses: BTreeMap<String, DestinationStatus>,
    authorization: Option<VerifiedHistory>,
}

impl MirrorReport {
    /// The verified-history authorization, present only when every
    /// required destination is verified.
    pub fn authorization(&self) -> Option<&VerifiedHistory> {
        self.authorization.as_ref()
    }

    pub fn incidents(&self) -> Vec<&IntegrityIncident> {
        self.statuses
            .values()
            .filter_map(|s| match s {
                DestinationStatus::Incident(i) => Some(i),
                _ => None,
            })
            .collect()
    }
}

// ---------------------------------------------------------------
// Durable per-item history state
// ---------------------------------------------------------------

/// What a history mirror keeps between runs: the step-4 ledger for
/// history operation keys, the protected receipts, the attempt
/// counters and which events are already journaled. The caller
/// persists it; a restart resumes from it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryState {
    pub ledger: ReceiptLedger,
    receipts: BTreeMap<(String, String), ProtectedHistoryReceipt>,
    attempts: BTreeMap<OperationKey, u32>,
    journaled: BTreeSet<String>,
}

impl HistoryState {
    pub fn new() -> HistoryState {
        HistoryState::default()
    }

    /// The receipt held for `history_id` at `destination`.
    pub fn receipt(
        &self,
        history_id: &LogicalId,
        destination: &str,
    ) -> Option<&ProtectedHistoryReceipt> {
        self.receipts
            .get(&(history_id.as_str().to_string(), destination.to_string()))
    }

    /// Load a receipt from durable storage. It is authenticated on
    /// every use, never trusted on load.
    pub fn load_receipt(&mut self, receipt: ProtectedHistoryReceipt) {
        self.receipts.insert(
            (
                receipt.history_id.as_str().to_string(),
                receipt.destination.clone(),
            ),
            receipt,
        );
    }

    pub fn receipts(&self) -> Vec<&ProtectedHistoryReceipt> {
        self.receipts.values().collect()
    }
}

// ---------------------------------------------------------------
// The mirror
// ---------------------------------------------------------------

/// One configured history replica.
pub struct Replica<'a> {
    pub port: &'a dyn HistoryPort,
    pub caps: LookupCapabilities,
}

/// Creates, backfills and audits mirrored history across the
/// configured replicas.
pub struct HistoryMirror<'a> {
    journal: &'a dyn JournalPort,
    replicas: BTreeMap<String, Replica<'a>>,
    receipt_key: &'a ReceiptKey,
    nonces: &'a dyn NonceSource,
    run_id: String,
}

enum Step {
    Done(DestinationStatus),
    Created(Option<NativeBinding>),
}

impl<'a> HistoryMirror<'a> {
    pub fn new(
        journal: &'a dyn JournalPort,
        receipt_key: &'a ReceiptKey,
        nonces: &'a dyn NonceSource,
        run_id: impl Into<String>,
    ) -> Result<HistoryMirror<'a>, HistoryError> {
        let run_id = run_id.into();
        if !is_opaque_ref(&run_id) {
            return Err(HistoryError::Schema("run id must be an opaque reference"));
        }
        Ok(HistoryMirror {
            journal,
            replicas: BTreeMap::new(),
            receipt_key,
            nonces,
            run_id,
        })
    }

    /// Configure the replica for `destination`.
    pub fn with_replica(
        mut self,
        destination: &str,
        port: &'a dyn HistoryPort,
        caps: LookupCapabilities,
    ) -> Result<Self, HistoryError> {
        if !is_opaque_ref(destination) {
            return Err(HistoryError::Schema(
                "destination must be an opaque reference",
            ));
        }
        self.replicas
            .insert(destination.to_string(), Replica { port, caps });
        Ok(self)
    }

    fn required_set(&self, required: &[&str]) -> Result<Vec<String>, HistoryError> {
        if required.is_empty() {
            return Err(HistoryError::NoRequiredDestination);
        }
        let mut out = BTreeSet::new();
        for d in required {
            if !self.replicas.contains_key(*d) {
                return Err(HistoryError::UnknownDestination(d.to_string()));
            }
            out.insert(d.to_string());
        }
        Ok(out.into_iter().collect())
    }

    fn snapshot(record: &HistoryRecord) -> Result<&EncryptedArtifactRef, HistoryError> {
        match record.prior() {
            PriorValue::Recoverable(a) => Ok(a),
            PriorValue::Unrecoverable => Err(HistoryError::UnrecoverablePriorValue),
        }
    }

    fn journal_once(
        &self,
        state: &mut HistoryState,
        event_id: String,
        kind: EventKind,
        history_id: &LogicalId,
        snapshot: &EncryptedArtifactRef,
    ) -> Result<(), HistoryError> {
        if state.journaled.contains(&event_id) {
            return Ok(());
        }
        let mut meta = EventMeta {
            evidence_refs: vec![format!(
                "artifact:{}",
                snapshot
                    .artifact_id
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                        c
                    } else {
                        '-'
                    })
                    .collect::<String>()
            )],
            ..Default::default()
        };
        if !kind.is_observational() {
            meta.plan_digest = Some(synthetic_plan_digest(&self.run_id));
        }
        if kind.is_effect() {
            let key = history_operation_key(history_id, "local");
            meta.operation_id = Some(format!("operation:{}", key.as_str()));
            meta.idempotency_key = Some(format!("idempotency:{}", key.as_str()));
            meta.target_binding_ref = Some("binding:local-target".to_string());
            meta.direction = Some(EventDirection::Local);
        }
        if kind == EventKind::HistoryCreated {
            meta.outcome = EventOutcome::Accepted;
        }
        if kind == EventKind::HistoryVerified {
            meta.outcome = EventOutcome::Verified;
        }
        let event = EventRecord {
            event_id: event_id.clone(),
            run_id: self.run_id.clone(),
            kind,
            item: Some(history_id.clone()),
            meta,
        };
        self.journal
            .append(&event)
            .map_err(|e| HistoryError::Journal(e.0))?;
        state.journaled.insert(event_id);
        Ok(())
    }

    /// Check an existing receipt and its copy. Read-only.
    fn check_existing(
        &self,
        receipt: &ProtectedHistoryReceipt,
        replica: &Replica<'_>,
        expected_digest: &str,
    ) -> DestinationStatus {
        let incident = |kind, observed| {
            DestinationStatus::Incident(IntegrityIncident {
                history_id: receipt.history_id.clone(),
                destination: receipt.destination.clone(),
                kind,
                expected_digest: expected_digest.to_string(),
                observed,
            })
        };
        if receipt.authenticate(self.receipt_key).is_err() || receipt.copy_digest != expected_digest
        {
            return incident(IncidentKind::ReceiptUnauthenticated, None);
        }
        match replica
            .port
            .verify_history_copy(&receipt.history_id, &receipt.destination)
        {
            Ok(Some(proof))
                if proof.binding == receipt.binding
                    && proof.field_catalog_digest == receipt.copy_digest =>
            {
                DestinationStatus::Verified(receipt.clone())
            }
            Ok(Some(proof)) => incident(IncidentKind::Tampered, Some(proof)),
            Ok(None) => incident(IncidentKind::Disappeared, None),
            Err(_) => DestinationStatus::Pending(PendingReason::Unavailable),
        }
    }

    /// Reconcile an unknown outcome for one key by lookup. Never
    /// sends a create.
    fn reconcile(
        &self,
        state: &mut HistoryState,
        key: &OperationKey,
        history_id: &LogicalId,
        destination: &str,
        replica: &Replica<'_>,
        expected_digest: &str,
    ) -> Step {
        let lookup = match replica.port.verify_history_copy(history_id, destination) {
            Ok(Some(proof)) if proof.field_catalog_digest == expected_digest => {
                LookupResult::Found(proof.binding)
            }
            Ok(Some(proof)) => {
                // A copy exists under this identity with other
                // content: suspect, never a replication source.
                return Step::Done(DestinationStatus::Incident(IntegrityIncident {
                    history_id: history_id.clone(),
                    destination: destination.to_string(),
                    kind: IncidentKind::Tampered,
                    expected_digest: expected_digest.to_string(),
                    observed: Some(proof),
                }));
            }
            Ok(None) => LookupResult::NotFound,
            Err(_) => LookupResult::Unavailable,
        };
        match state.ledger.reconcile(key, replica.caps, &lookup, None) {
            Ok(Resolution::Recovered(receipt)) => Step::Created(receipt.binding),
            Ok(Resolution::RetryPermitted(_)) => {
                Step::Done(DestinationStatus::Pending(PendingReason::RetryReady))
            }
            Ok(Resolution::Held(reason)) => {
                Step::Done(DestinationStatus::Pending(PendingReason::Held(reason)))
            }
            Err(_) => Step::Done(DestinationStatus::Pending(PendingReason::Held(
                HoldReason::LookupUnavailable,
            ))),
        }
    }

    fn mirror_one(
        &self,
        state: &mut HistoryState,
        record: &HistoryRecord,
        snapshot: &EncryptedArtifactRef,
        destination: &str,
    ) -> Result<DestinationStatus, HistoryError> {
        let replica = self
            .replicas
            .get(destination)
            .ok_or_else(|| HistoryError::UnknownDestination(destination.to_string()))?;
        let history_id = record.history_id();
        let expected = history_copy_digest(&history_id, destination, snapshot);

        // An existing verified copy is never re-created or
        // overwritten: re-check it against its receipt.
        if let Some(receipt) = state.receipt(&history_id, destination).cloned() {
            return Ok(self.check_existing(&receipt, replica, &expected));
        }

        let key = history_operation_key(&history_id, destination);
        let step = match state.ledger.begin(&key) {
            BeginDecision::Proceed => {
                let attempt = state.attempts.get(&key).copied().unwrap_or(0) + 1;
                let intent_id = format!("hi-{}-{attempt}", key.as_str());
                if let Err(e) = self.journal_once(
                    state,
                    intent_id,
                    EventKind::HistoryIntent,
                    &history_id,
                    snapshot,
                ) {
                    // Durable intent failed: no request goes out.
                    let _ = state.ledger.record_refused(&key);
                    return Err(e);
                }
                state.attempts.insert(key.clone(), attempt);
                match replica
                    .port
                    .create_history_copy(&history_id, destination, snapshot)
                {
                    Ok(OperationReceipt {
                        outcome: ReceiptOutcome::Accepted | ReceiptOutcome::Verified,
                        binding,
                        ..
                    }) => {
                        let _ = state.ledger.record_accepted(&key, binding.clone());
                        Step::Created(binding)
                    }
                    Ok(OperationReceipt {
                        outcome: ReceiptOutcome::Refused,
                        ..
                    }) => {
                        let _ = state.ledger.record_refused(&key);
                        Step::Done(DestinationStatus::Pending(PendingReason::Refused))
                    }
                    Ok(OperationReceipt {
                        outcome: ReceiptOutcome::UnknownOutcome,
                        ..
                    })
                    | Err(_) => {
                        let _ = state.ledger.record_unknown(&key);
                        self.reconcile(state, &key, &history_id, destination, replica, &expected)
                    }
                }
            }
            BeginDecision::AlreadyEffective(receipt) => Step::Created(receipt.binding),
            BeginDecision::MustReconcile => {
                self.reconcile(state, &key, &history_id, destination, replica, &expected)
            }
        };

        let landed = match step {
            Step::Done(status) => return Ok(status),
            Step::Created(binding) => binding,
        };
        self.journal_once(
            state,
            format!("hc-{}", key.as_str()),
            EventKind::HistoryCreated,
            &history_id,
            snapshot,
        )?;

        // Read the copy back against the expected content.
        let proof = match replica.port.verify_history_copy(&history_id, destination) {
            Ok(Some(proof)) => proof,
            Ok(None) => {
                return Ok(DestinationStatus::Incident(IntegrityIncident {
                    history_id,
                    destination: destination.to_string(),
                    kind: IncidentKind::Disappeared,
                    expected_digest: expected,
                    observed: None,
                }));
            }
            Err(_) => return Ok(DestinationStatus::Pending(PendingReason::Unavailable)),
        };
        let binding_ok = landed.as_ref().is_none_or(|b| *b == proof.binding);
        if !binding_ok || proof.field_catalog_digest != expected {
            return Ok(DestinationStatus::Incident(IntegrityIncident {
                history_id,
                destination: destination.to_string(),
                kind: IncidentKind::Tampered,
                expected_digest: expected,
                observed: Some(proof),
            }));
        }
        let receipt = ProtectedHistoryReceipt::seal(
            self.receipt_key,
            self.nonces,
            &history_id,
            destination,
            &proof.binding,
            &expected,
            snapshot,
        )?;
        let _ = state.ledger.record_verified(&key, proof.binding.clone());
        self.journal_once(
            state,
            format!("hv-{}", key.as_str()),
            EventKind::HistoryVerified,
            &history_id,
            snapshot,
        )?;
        state.load_receipt(receipt.clone());
        Ok(DestinationStatus::Verified(receipt))
    }

    fn report(
        record: &HistoryRecord,
        required: &[String],
        statuses: BTreeMap<String, DestinationStatus>,
    ) -> MirrorReport {
        let history_id = record.history_id();
        let all = required
            .iter()
            .all(|d| statuses.get(d).is_some_and(DestinationStatus::is_verified));
        let authorization = if all {
            Some(VerifiedHistory {
                history_id: history_id.clone(),
                subject: record.subject().clone(),
                receipts: required
                    .iter()
                    .filter_map(|d| match statuses.get(d) {
                        Some(DestinationStatus::Verified(r)) => Some(r.clone()),
                        _ => None,
                    })
                    .collect(),
            })
        } else {
            None
        };
        MirrorReport {
            history_id,
            statuses,
            authorization,
        }
    }

    /// Create (or resume creating) `record`'s copy in every required
    /// destination. Destinations already verified are re-checked,
    /// never re-created. The report carries the verified-history
    /// authorization only when all of them verify.
    pub fn mirror(
        &self,
        state: &mut HistoryState,
        record: &HistoryRecord,
        required: &[&str],
    ) -> Result<MirrorReport, HistoryError> {
        let required = self.required_set(required)?;
        let snapshot = Self::snapshot(record)?;
        let mut statuses = BTreeMap::new();
        for destination in &required {
            let status = self.mirror_one(state, record, snapshot, destination)?;
            statuses.insert(destination.clone(), status);
        }
        Ok(Self::report(record, &required, statuses))
    }

    /// One-sided backfill: authenticate the existing copy at
    /// `existing` against its protected receipt, then create only the
    /// `missing` replicas under the same identity. A suspect existing
    /// copy stops the backfill with no create anywhere. No active
    /// item update is implied.
    pub fn backfill(
        &self,
        state: &mut HistoryState,
        record: &HistoryRecord,
        existing: &str,
        missing: &[&str],
    ) -> Result<MirrorReport, HistoryError> {
        let snapshot = Self::snapshot(record)?;
        let history_id = record.history_id();
        let mut required: Vec<&str> = vec![existing];
        required.extend_from_slice(missing);
        let required = self.required_set(&required)?;
        let replica = self
            .replicas
            .get(existing)
            .ok_or_else(|| HistoryError::UnknownDestination(existing.to_string()))?;
        let receipt = state
            .receipt(&history_id, existing)
            .cloned()
            .ok_or_else(|| HistoryError::NoAuthenticatedSource {
                destination: existing.to_string(),
            })?;
        let expected = history_copy_digest(&history_id, existing, snapshot);
        let source = self.check_existing(&receipt, replica, &expected);
        if !source.is_verified() {
            let mut statuses = BTreeMap::new();
            statuses.insert(existing.to_string(), source);
            return Ok(Self::report(record, &required, statuses));
        }
        let refs: Vec<&str> = required.iter().map(String::as_str).collect();
        self.mirror(state, record, &refs)
    }

    /// Re-read every required copy against its receipt. Read-only:
    /// no create, and no change to any copy.
    pub fn audit(
        &self,
        state: &HistoryState,
        record: &HistoryRecord,
        required: &[&str],
    ) -> Result<MirrorReport, HistoryError> {
        let required = self.required_set(required)?;
        let snapshot = Self::snapshot(record)?;
        let history_id = record.history_id();
        let mut statuses = BTreeMap::new();
        for destination in &required {
            let replica = &self.replicas[destination];
            let expected = history_copy_digest(&history_id, destination, snapshot);
            let status = match state.receipt(&history_id, destination) {
                Some(receipt) => self.check_existing(receipt, replica, &expected),
                None => DestinationStatus::Pending(PendingReason::NotRecorded),
            };
            statuses.insert(destination.clone(), status);
        }
        Ok(Self::report(record, &required, statuses))
    }
}

// ---------------------------------------------------------------
// Reviewed additive repair
// ---------------------------------------------------------------

/// An explicit, reviewed decision to repair one incident additively.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewedRepair {
    pub reviewer: String,
    pub history_id: LogicalId,
    pub destination: String,
}

/// Plan the additive repair of a suspect history copy: a **new**
/// history record, linked to the suspect identity, restoring the
/// snapshot from the authenticated receipt. The suspect copy and its
/// receipt are kept as evidence; nothing is edited or deleted. Needs
/// a review naming this incident.
pub fn plan_additive_repair(
    record: &HistoryRecord,
    incident: &IntegrityIncident,
    receipt: &ProtectedHistoryReceipt,
    key: &ReceiptKey,
    review: Option<&ReviewedRepair>,
    repair_date: HistoryDate,
) -> Result<HistoryRecord, HistoryError> {
    let review = review.ok_or(HistoryError::RepairNeedsReview)?;
    if review.history_id != incident.history_id
        || review.destination != incident.destination
        || !is_line_safe(&review.reviewer)
    {
        return Err(HistoryError::RepairNeedsReview);
    }
    if record.history_id() != incident.history_id {
        return Err(HistoryError::RepairMismatch(
            "record is not the incident's history",
        ));
    }
    if receipt.history_id != incident.history_id || receipt.destination != incident.destination {
        return Err(HistoryError::RepairMismatch(
            "receipt is not the incident's copy",
        ));
    }
    if receipt.copy_digest != incident.expected_digest {
        return Err(HistoryError::RepairMismatch(
            "receipt copy_digest does not match incident expected_digest",
        ));
    }
    receipt.authenticate(key)?;
    match record.prior() {
        PriorValue::Recoverable(a) if *a == receipt.snapshot => {}
        _ => {
            return Err(HistoryError::RepairMismatch(
                "authenticated snapshot does not match the record",
            ));
        }
    }
    let mut repaired = record.clone();
    repaired.date = repair_date;
    repaired.repairs = Some(incident.history_id.clone());
    repaired.prior = PriorValue::Recoverable(receipt.snapshot.clone());
    Ok(repaired)
}

// ---------------------------------------------------------------
// Synthetic replica fake
// ---------------------------------------------------------------

/// One call the fake replica received. There is no edit, overwrite
/// or delete call because the port has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplicaCall {
    Create {
        history_id: String,
        destination: String,
    },
    Verify {
        history_id: String,
        destination: String,
    },
}

#[derive(Debug, Clone)]
struct StoredCopy {
    binding: NativeBinding,
    destination: String,
    snapshot: EncryptedArtifactRef,
}

#[derive(Debug, Default)]
struct FakeState {
    copies: BTreeMap<String, StoredCopy>,
    calls: Vec<ReplicaCall>,
    next_id: u64,
    down: bool,
    lose_next_create_reply: bool,
    verify_unavailable: bool,
}

/// A synthetic in-memory history replica. Each create makes a new
/// native item; an existing copy is never overwritten. Test hooks
/// model an outage, a lost create reply and out-of-band tampering by
/// someone other than Fleet.
#[derive(Debug, Default)]
pub struct FakeHistoryReplica {
    name: String,
    state: Mutex<FakeState>,
}

impl FakeHistoryReplica {
    pub fn new(name: &str) -> FakeHistoryReplica {
        FakeHistoryReplica {
            name: name.to_string(),
            state: Mutex::new(FakeState::default()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, FakeState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Refuse creates and fail readbacks while down.
    pub fn set_down(&self, down: bool) {
        self.lock().down = down;
    }

    /// Accept the next create but lose its reply.
    pub fn lose_next_create_reply(&self) {
        self.lock().lose_next_create_reply = true;
    }

    /// Make readbacks fail (lookup unavailable) without refusing
    /// creates.
    pub fn set_verify_unavailable(&self, unavailable: bool) {
        self.lock().verify_unavailable = unavailable;
    }

    /// Out-of-band edit of a stored copy's snapshot reference.
    pub fn tamper(&self, history_id: &LogicalId, snapshot: EncryptedArtifactRef) {
        if let Some(c) = self.lock().copies.get_mut(history_id.as_str()) {
            c.snapshot = snapshot;
        }
    }

    /// Out-of-band removal of a stored copy.
    pub fn remove_out_of_band(&self, history_id: &LogicalId) {
        self.lock().copies.remove(history_id.as_str());
    }

    /// Seed a copy that already exists (created in an earlier run).
    pub fn seed(
        &self,
        history_id: &LogicalId,
        destination: &str,
        snapshot: EncryptedArtifactRef,
    ) -> NativeBinding {
        let mut st = self.lock();
        st.next_id += 1;
        let binding = NativeBinding::new(
            NativeId::new(format!("{}-hist-{}", self.name, st.next_id)),
            Revision::new("r1"),
        );
        st.copies.insert(
            history_id.as_str().to_string(),
            StoredCopy {
                binding: binding.clone(),
                destination: destination.to_string(),
                snapshot,
            },
        );
        binding
    }

    pub fn calls(&self) -> Vec<ReplicaCall> {
        self.lock().calls.clone()
    }

    pub fn create_count(&self) -> usize {
        self.lock()
            .calls
            .iter()
            .filter(|c| matches!(c, ReplicaCall::Create { .. }))
            .count()
    }

    /// The snapshot reference currently stored for a copy.
    pub fn stored_snapshot(&self, history_id: &LogicalId) -> Option<EncryptedArtifactRef> {
        self.lock()
            .copies
            .get(history_id.as_str())
            .map(|c| c.snapshot.clone())
    }

    pub fn copy_count(&self) -> usize {
        self.lock().copies.len()
    }
}

impl HistoryPort for FakeHistoryReplica {
    fn create_history_copy(
        &self,
        item: &LogicalId,
        destination: &str,
        snapshot: &EncryptedArtifactRef,
    ) -> Result<OperationReceipt, PortError> {
        let mut st = self.lock();
        st.calls.push(ReplicaCall::Create {
            history_id: item.as_str().to_string(),
            destination: destination.to_string(),
        });
        let operation_id = history_operation_key(item, destination)
            .as_str()
            .to_string();
        if st.down {
            return Ok(OperationReceipt {
                operation_id,
                outcome: ReceiptOutcome::Refused,
                binding: None,
            });
        }
        if st.copies.contains_key(item.as_str()) {
            // Never overwrite an existing copy.
            return Ok(OperationReceipt {
                operation_id,
                outcome: ReceiptOutcome::Refused,
                binding: None,
            });
        }
        st.next_id += 1;
        let binding = NativeBinding::new(
            NativeId::new(format!("{}-hist-{}", self.name, st.next_id)),
            Revision::new("r1"),
        );
        st.copies.insert(
            item.as_str().to_string(),
            StoredCopy {
                binding: binding.clone(),
                destination: destination.to_string(),
                snapshot: snapshot.clone(),
            },
        );
        if st.lose_next_create_reply {
            st.lose_next_create_reply = false;
            return Err(PortError("create reply lost".to_string()));
        }
        Ok(OperationReceipt {
            operation_id,
            outcome: ReceiptOutcome::Accepted,
            binding: Some(binding),
        })
    }

    fn verify_history_copy(
        &self,
        item: &LogicalId,
        destination: &str,
    ) -> Result<Option<ReadbackProof>, PortError> {
        let mut st = self.lock();
        st.calls.push(ReplicaCall::Verify {
            history_id: item.as_str().to_string(),
            destination: destination.to_string(),
        });
        if st.down || st.verify_unavailable {
            return Err(PortError("replica unavailable".to_string()));
        }
        Ok(st
            .copies
            .get(item.as_str())
            .filter(|c| c.destination == destination)
            .map(|c| ReadbackProof {
                binding: c.binding.clone(),
                field_catalog_digest: history_copy_digest(item, &c.destination, &c.snapshot),
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reconcile::contract::ARTIFACT_CIPHER_NAME;
    use crate::reconcile::contract::PortError;

    struct FixedNonce([u8; 12]);
    impl NonceSource for FixedNonce {
        fn next_nonce(&self) -> Result<[u8; 12], PortError> {
            Ok(self.0)
        }
    }

    fn sample_artifact() -> EncryptedArtifactRef {
        EncryptedArtifactRef {
            artifact_id: "art-1".to_string(),
            ciphertext_sha256: "a".repeat(64),
            cipher: ARTIFACT_CIPHER_NAME,
        }
    }

    fn sample_record() -> HistoryRecord {
        HistoryRecord::new(
            LogicalId::new("item.hist"),
            HistoryReason::RetiredSuperseded,
            HistoryDate::parse("2026-12-23").expect("date"),
            NativeBinding::new(NativeId::new("nat-1"), Revision::new("r1")),
            PriorValue::Recoverable(sample_artifact()),
        )
        .expect("record")
    }

    #[test]
    fn rejects_whitespace_only_binding_and_self_replacement() {
        let err = HistoryRecord::new(
            LogicalId::new("item.hist"),
            HistoryReason::RetiredSuperseded,
            HistoryDate::parse("2026-12-23").expect("date"),
            NativeBinding::new(NativeId::new("   "), Revision::new("r1")),
            PriorValue::Unrecoverable,
        )
        .expect_err("blank native_id must fail");
        assert!(matches!(err, HistoryError::Schema(_)));

        let rec = sample_record();
        let src = rec.source().clone();
        let err = rec
            .with_replacement(src)
            .expect_err("self-replacement must fail");
        assert!(matches!(err, HistoryError::Schema(_)));
    }

    #[test]
    fn receipt_seal_rejects_newline_destination_and_blank_digest() {
        let key = ReceiptKey::new(1, [7u8; 32]);
        let nonces = FixedNonce([1u8; 12]);
        let rec = sample_record();
        let hid = rec.history_id();
        let binding = rec.source().clone();
        let art = sample_artifact();

        let err = ProtectedHistoryReceipt::seal(
            &key,
            &nonces,
            &hid,
            "dest\ninjected:1",
            &binding,
            &"b".repeat(64),
            &art,
        )
        .expect_err("newline destination must fail");
        assert!(matches!(err, HistoryError::Schema(_)));

        let err =
            ProtectedHistoryReceipt::seal(&key, &nonces, &hid, "dest-a", &binding, "   ", &art)
                .expect_err("blank copy_digest must fail");
        assert!(matches!(err, HistoryError::Schema(_)));
    }

    #[test]
    fn plan_additive_repair_rejects_blank_reviewer_and_digest_mismatch() {
        let key = ReceiptKey::new(1, [9u8; 32]);
        let nonces = FixedNonce([2u8; 12]);
        let rec = sample_record();
        let hid = rec.history_id();
        let art = sample_artifact();
        let expected = history_copy_digest(&hid, "dest-a", &art);
        let receipt = ProtectedHistoryReceipt::seal(
            &key,
            &nonces,
            &hid,
            "dest-a",
            rec.source(),
            &expected,
            &art,
        )
        .expect("seal");
        let incident = IntegrityIncident {
            history_id: hid.clone(),
            destination: "dest-a".to_string(),
            kind: IncidentKind::Tampered,
            expected_digest: expected,
            observed: None,
        };
        let repair_date = HistoryDate::parse("2026-12-23").expect("date");
        let blank_review = ReviewedRepair {
            reviewer: "   ".to_string(),
            history_id: hid.clone(),
            destination: "dest-a".to_string(),
        };
        assert_eq!(
            plan_additive_repair(
                &rec,
                &incident,
                &receipt,
                &key,
                Some(&blank_review),
                repair_date
            ),
            Err(HistoryError::RepairNeedsReview)
        );

        let mismatched_incident = IntegrityIncident {
            expected_digest: "0".repeat(64),
            ..incident
        };
        let good_review = ReviewedRepair {
            reviewer: "alice".to_string(),
            history_id: hid,
            destination: "dest-a".to_string(),
        };
        assert!(matches!(
            plan_additive_repair(
                &rec,
                &mismatched_incident,
                &receipt,
                &key,
                Some(&good_review),
                repair_date
            ),
            Err(HistoryError::RepairMismatch(_))
        ));
    }
}
