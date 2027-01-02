//! B06: observable, recordable rejection events at the universal
//! signed-ingest gate (#10247, statements S1.19 and S1.25).
//!
//! The B32 gate refuses an envelope fail-closed and changes no state.
//! That is safe but silent: an operator cannot see what was refused or
//! why. This slice wraps the gate so that every refusal also produces
//! one typed [`RejectionEvent`], appended to a local, hash-chained
//! [`RejectionLog`]:
//!
//! - **Observable.** Each event names the ingress path, the B32
//!   [`RejectReason`] and its stable class, the claimed signer and key,
//!   the scope, the event id, the declared payload digest and the digest
//!   of the bytes actually presented. Per-class counters summarise the
//!   log.
//! - **Recordable.** Each event has a canonical, domain-separated byte
//!   form and is chained to the previous event's digest, so a later edit,
//!   drop or reorder of the local record is detectable
//!   ([`RejectionLog::verify_chain`]).
//! - **Admission-time context.** Each event records the key status the
//!   gate observed for the presented key (bound to whom, or unbound) and
//!   a digest of the gate policy in force (signer table and freshness
//!   window). A signed wall-clock time is never treated as proof of
//!   historical validity; the event time is the gate's own logical time.
//! - **Not an accusation.** Events are [`Visibility::LocalOnly`]. Export
//!   to anything else is an optional hook ([`RejectionExporter`]) that is
//!   off unless installed, and disabling it is the rollback: rejection
//!   stays fail-closed and locally observable either way.
//! - **Outcome-neutral.** Observation never changes the gate's answer.
//!   The rejected payload bytes are not stored, only digests, and a
//!   rejected envelope never reaches the admitted set.
//!
//! The federation roots record this slice path without declaring it
//! (slice 9110-02); the integration test includes this file and B32's
//! directly, and this module reaches B32 as `super::b32_ingest_gate`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use sha2::{Digest, Sha256};

use super::b32_ingest_gate::{
    Admission, ED25519_PUBLIC_KEY_LEN, Envelope, EventId, FreshnessWindow, IngestGate, IngressPath,
    LogicalTime, PayloadDigest, RejectReason, SignerAuthorization, payload_digest,
};

/// Digest of a rejection record or of the gate policy (SHA-256).
pub type RecordDigest = [u8; 32];

/// The chain value before the first event.
pub const GENESIS: RecordDigest = [0; 32];

const RECORD_DOMAIN: &[u8] = b"id-sync/b06-rejection-event/v1";
const POLICY_DOMAIN: &[u8] = b"id-sync/b06-gate-policy/v1";

/// Who may see a rejection event. Rejection is auditable locally; it
/// never becomes a public accusation by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Visibility {
    /// Kept in this node's local record only.
    LocalOnly,
}

/// What the gate knew about the presented key when it refused.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeyStatus {
    /// The key is bound to this identity in the gate's signer table.
    BoundTo(String),
    /// The key is bound to no identity the gate knows.
    Unbound,
}

/// The stable class name of a B32 rejection, for counters and export.
pub const fn reason_class(reason: &RejectReason) -> &'static str {
    match reason {
        RejectReason::Unsigned => "unsigned",
        RejectReason::UnknownSigner => "unknown_signer",
        RejectReason::SignerMismatch { .. } => "signer_mismatch",
        RejectReason::InvalidSignature => "invalid_signature",
        RejectReason::SemanticInvalid => "semantic_invalid",
        RejectReason::NotAuthorized { .. } => "not_authorized",
        RejectReason::Stale => "stale",
        RejectReason::FutureSkew => "future_skew",
        RejectReason::Replay => "replay",
    }
}

/// Every class [`reason_class`] can return, in gate-check order.
pub const REASON_CLASSES: [&str; 9] = [
    "unsigned",
    "unknown_signer",
    "signer_mismatch",
    "invalid_signature",
    "semantic_invalid",
    "not_authorized",
    "stale",
    "future_skew",
    "replay",
];

/// One refused envelope, as the gate observed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectionEvent {
    /// Position in the local log, from 0.
    pub sequence: u64,
    /// The gate's logical time when it refused.
    pub observed_at: LogicalTime,
    /// The path the envelope arrived by.
    pub path: IngressPath,
    /// Why the gate refused.
    pub reason: RejectReason,
    /// The signer identity the envelope claimed.
    pub claimed_signer: String,
    /// The verifying key the envelope presented.
    pub verifying_key: [u8; ED25519_PUBLIC_KEY_LEN],
    /// What the gate's signer table said about that key.
    pub key_status: KeyStatus,
    /// Whether a signature was presented at all.
    pub signed: bool,
    /// The scope the envelope asked for.
    pub scope: String,
    /// The envelope's event id.
    pub event_id: EventId,
    /// The `issued_at` the envelope claimed (unverified when the
    /// signature did not verify).
    pub claimed_issued_at: LogicalTime,
    /// The payload digest the envelope declared.
    pub declared_digest: PayloadDigest,
    /// The digest of the payload bytes actually presented. The bytes
    /// themselves are not kept.
    pub presented_digest: PayloadDigest,
    /// Digest of the gate policy in force.
    pub policy_digest: RecordDigest,
    /// Digest of the previous event's record, or [`GENESIS`].
    pub prev: RecordDigest,
    /// Who may see this event.
    pub visibility: Visibility,
}

impl RejectionEvent {
    /// The stable class of [`RejectionEvent::reason`].
    pub const fn class(&self) -> &'static str {
        reason_class(&self.reason)
    }

    /// The canonical record bytes: domain-separated, every field
    /// length-prefixed, the chain link included.
    pub fn record_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(RECORD_DOMAIN);
        push(&mut out, &self.sequence.to_be_bytes());
        push(&mut out, &self.observed_at.to_be_bytes());
        push(&mut out, path_token(self.path).as_bytes());
        push(&mut out, self.class().as_bytes());
        match &self.reason {
            RejectReason::SignerMismatch { claimed, bound_to } => {
                push(&mut out, claimed.as_bytes());
                push(&mut out, bound_to.as_bytes());
            }
            RejectReason::NotAuthorized { scope } => push(&mut out, scope.as_bytes()),
            _ => {}
        }
        push(&mut out, self.claimed_signer.as_bytes());
        push(&mut out, &self.verifying_key);
        match &self.key_status {
            KeyStatus::BoundTo(identity) => {
                push(&mut out, b"bound");
                push(&mut out, identity.as_bytes());
            }
            KeyStatus::Unbound => push(&mut out, b"unbound"),
        }
        push(&mut out, &[u8::from(self.signed)]);
        push(&mut out, self.scope.as_bytes());
        push(&mut out, &self.event_id);
        push(&mut out, &self.claimed_issued_at.to_be_bytes());
        push(&mut out, &self.declared_digest);
        push(&mut out, &self.presented_digest);
        push(&mut out, &self.policy_digest);
        push(&mut out, &self.prev);
        push(
            &mut out,
            match self.visibility {
                Visibility::LocalOnly => b"local-only",
            },
        );
        out
    }

    /// SHA-256 of [`RejectionEvent::record_bytes`]; the next event's
    /// `prev`.
    pub fn digest(&self) -> RecordDigest {
        sha256(&self.record_bytes())
    }
}

/// Where in the chain a local record stops verifying.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChainError {
    /// The event at this position has the wrong sequence number.
    Sequence(usize),
    /// The event at this position does not link to its predecessor.
    Link(usize),
}

impl fmt::Display for ChainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sequence(at) => write!(f, "rejection log sequence breaks at {at}"),
            Self::Link(at) => write!(f, "rejection log chain breaks at {at}"),
        }
    }
}

impl std::error::Error for ChainError {}

/// The local, append-only record of rejection events.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RejectionLog {
    events: Vec<RejectionEvent>,
}

impl RejectionLog {
    /// Every recorded event, oldest first.
    pub fn events(&self) -> &[RejectionEvent] {
        &self.events
    }

    /// How many events are recorded.
    pub const fn len(&self) -> usize {
        self.events.len()
    }

    /// Whether nothing has been refused.
    pub const fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// The digest the next event links to.
    pub fn head(&self) -> RecordDigest {
        self.events.last().map_or(GENESIS, RejectionEvent::digest)
    }

    /// Count of events per class; every class is present, zero or not.
    pub fn counts(&self) -> BTreeMap<&'static str, u64> {
        let mut counts: BTreeMap<&'static str, u64> =
            REASON_CLASSES.iter().map(|class| (*class, 0)).collect();
        for event in &self.events {
            let count = counts.entry(event.class()).or_default();
            *count = count.saturating_add(1);
        }
        counts
    }

    /// Check sequence numbers and chain links from the first event.
    pub fn verify_chain(&self) -> Result<(), ChainError> {
        verify_chain(&self.events)
    }
}

/// Check that `events` is a gap-free chain starting at [`GENESIS`].
pub fn verify_chain(events: &[RejectionEvent]) -> Result<(), ChainError> {
    let mut prev = GENESIS;
    for (index, event) in events.iter().enumerate() {
        if u64::try_from(index).ok() != Some(event.sequence) {
            return Err(ChainError::Sequence(index));
        }
        if event.prev != prev {
            return Err(ChainError::Link(index));
        }
        prev = event.digest();
    }
    Ok(())
}

/// An optional sink for rejection events beyond the local record. It
/// sees each event after it is recorded and cannot change the gate's
/// outcome or the local record.
pub trait RejectionExporter {
    /// Receive one recorded event.
    fn export(&mut self, event: &RejectionEvent);
}

/// The B32 gate with every refusal observed and recorded.
pub struct ObservedGate {
    gate: IngestGate,
    bindings: BTreeMap<[u8; ED25519_PUBLIC_KEY_LEN], String>,
    policy_digest: RecordDigest,
    log: RejectionLog,
    exporter: Option<Box<dyn RejectionExporter>>,
}

impl fmt::Debug for ObservedGate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ObservedGate")
            .field("gate", &self.gate)
            .field("policy_digest", &self.policy_digest)
            .field("log", &self.log)
            .field("export_enabled", &self.exporter.is_some())
            .finish_non_exhaustive()
    }
}

impl ObservedGate {
    /// Build the B32 gate from `signers` and `freshness`, observed.
    /// Export is off.
    pub fn new(signers: Vec<SignerAuthorization>, freshness: FreshnessWindow) -> Self {
        let policy_digest = policy_digest(&signers, freshness);
        let mut bindings = BTreeMap::new();
        for signer in &signers {
            bindings
                .entry(signer.verifying_key)
                .or_insert_with(|| signer.identity.clone());
        }
        Self {
            gate: IngestGate::new(signers, freshness),
            bindings,
            policy_digest,
            log: RejectionLog::default(),
            exporter: None,
        }
    }

    /// Install an exporter, replacing any other.
    pub fn enable_export(&mut self, exporter: Box<dyn RejectionExporter>) {
        self.exporter = Some(exporter);
    }

    /// Remove the exporter. Rejection stays fail-closed and recorded.
    pub fn disable_export(&mut self) -> Option<Box<dyn RejectionExporter>> {
        self.exporter.take()
    }

    /// Whether an exporter is installed.
    pub const fn export_enabled(&self) -> bool {
        self.exporter.is_some()
    }

    /// The digest of the gate policy every event records.
    pub const fn policy_digest(&self) -> RecordDigest {
        self.policy_digest
    }

    /// The local rejection record.
    pub const fn log(&self) -> &RejectionLog {
        &self.log
    }

    /// The wrapped gate, for its admission queries.
    pub const fn gate(&self) -> &IngestGate {
        &self.gate
    }

    /// Run the B32 gate. The outcome is exactly the gate's; a refusal
    /// is also recorded (and exported, when export is on) before it is
    /// returned.
    pub fn admit(
        &mut self,
        path: IngressPath,
        envelope: &Envelope,
        now: LogicalTime,
    ) -> Result<Admission, RejectReason> {
        let reason = match self.gate.admit(path, envelope, now) {
            Ok(admission) => return Ok(admission),
            Err(reason) => reason,
        };
        let key_status = self
            .bindings
            .get(&envelope.verifying_key)
            .map_or(KeyStatus::Unbound, |identity| {
                KeyStatus::BoundTo(identity.clone())
            });
        let event = RejectionEvent {
            sequence: u64::try_from(self.log.events.len()).unwrap_or(u64::MAX),
            observed_at: now,
            path,
            reason: reason.clone(),
            claimed_signer: envelope.signer.clone(),
            verifying_key: envelope.verifying_key,
            key_status,
            signed: envelope.signature.is_some(),
            scope: envelope.scope.clone(),
            event_id: envelope.event_id,
            claimed_issued_at: envelope.issued_at,
            declared_digest: envelope.payload_digest,
            presented_digest: payload_digest(&envelope.payload),
            policy_digest: self.policy_digest,
            prev: self.log.head(),
            visibility: Visibility::LocalOnly,
        };
        self.log.events.push(event);
        if let (Some(exporter), Some(event)) = (self.exporter.as_mut(), self.log.events.last()) {
            exporter.export(event);
        }
        Err(reason)
    }
}

/// Whether `signers` binds the same verifying key to more than one distinct
/// signer identity.
///
/// Both B32's [`IngestGate`] and [`ObservedGate`] resolve duplicate keys by
/// first-match order; callers auditing a signer table can use this predicate
/// to detect conflicting duplicate key bindings before constructing a gate.
#[must_use]
pub fn has_ambiguous_key_bindings(signers: &[SignerAuthorization]) -> bool {
    let mut seen: BTreeMap<[u8; ED25519_PUBLIC_KEY_LEN], &str> = BTreeMap::new();
    for signer in signers {
        match seen.entry(signer.verifying_key) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(signer.identity.as_str());
            }
            std::collections::btree_map::Entry::Occupied(slot) => {
                if *slot.get() != signer.identity.as_str() {
                    return true;
                }
            }
        }
    }
    false
}

/// Digest of the gate policy: the signer table, in a canonical order,
/// and the freshness window.
pub fn policy_digest(signers: &[SignerAuthorization], freshness: FreshnessWindow) -> RecordDigest {
    let mut ordered: Vec<&SignerAuthorization> = signers.iter().collect();
    ordered.sort_by(|a, b| {
        (&a.identity, &a.verifying_key, &a.scopes).cmp(&(&b.identity, &b.verifying_key, &b.scopes))
    });
    let mut out = Vec::new();
    out.extend_from_slice(POLICY_DOMAIN);
    push(
        &mut out,
        &u64::try_from(ordered.len()).unwrap_or(u64::MAX).to_be_bytes(),
    );
    for signer in ordered {
        push(&mut out, signer.identity.as_bytes());
        push(&mut out, &signer.verifying_key);
        let scopes: &BTreeSet<String> = &signer.scopes;
        push(
            &mut out,
            &u64::try_from(scopes.len()).unwrap_or(u64::MAX).to_be_bytes(),
        );
        for scope in scopes {
            push(&mut out, scope.as_bytes());
        }
    }
    push(&mut out, &freshness.max_age.to_be_bytes());
    push(&mut out, &freshness.max_future_skew.to_be_bytes());
    sha256(&out)
}

const fn path_token(path: IngressPath) -> &'static str {
    match path {
        IngressPath::Local => "local",
        IngressPath::Loopback => "loopback",
        IngressPath::Internal => "internal",
        IngressPath::Hosted => "hosted",
        IngressPath::Remote => "remote",
    }
}

fn push(out: &mut Vec<u8>, field: &[u8]) {
    out.extend_from_slice(&u64::try_from(field.len()).unwrap_or(u64::MAX).to_be_bytes());
    out.extend_from_slice(field);
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finalize().into()
}

/// Point-in-time observability snapshot of a [`RejectionLog`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectionLogSnapshot {
    /// Total number of recorded rejection events.
    pub total_rejections: usize,
    /// Number of distinct claimed signer identities observed.
    pub distinct_signers: usize,
    /// Number of distinct scopes observed across refused envelopes.
    pub distinct_scopes: usize,
    /// Number of refusals where the presented key was unbound.
    pub unbound_key_rejections: usize,
    /// Number of refusals where no signature was attached.
    pub unsigned_rejections: usize,
    /// Number of refusals where declared and presented payload digests differed.
    pub digest_mismatch_rejections: usize,
    /// Logical time of the earliest recorded refusal, if any.
    pub first_observed_at: Option<LogicalTime>,
    /// Logical time of the latest recorded refusal, if any.
    pub last_observed_at: Option<LogicalTime>,
    /// Current hash-chain head digest (`GENESIS` when empty).
    pub head_digest: RecordDigest,
    /// Per-class refusal counts across all [`REASON_CLASSES`].
    pub counts_by_class: BTreeMap<&'static str, u64>,
}

impl RejectionLog {
    /// Count recorded refusals by ingress path token (`local`, `loopback`,
    /// `internal`, `hosted`, `remote`).
    #[must_use]
    pub fn counts_by_path(&self) -> BTreeMap<&'static str, u64> {
        let mut counts = BTreeMap::new();
        for event in &self.events {
            let count = counts.entry(path_token(event.path)).or_default();
            *count = count.saturating_add(1);
        }
        counts
    }

    /// Count recorded refusals by requested scope.
    #[must_use]
    pub fn counts_by_scope(&self) -> BTreeMap<String, u64> {
        let mut counts = BTreeMap::new();
        for event in &self.events {
            let count = counts.entry(event.scope.clone()).or_default();
            *count = count.saturating_add(1);
        }
        counts
    }

    /// Return the contiguous tail of events starting at `since_sequence`.
    /// Returns an empty slice when `since_sequence` is at or past the log end.
    #[must_use]
    pub fn events_since(&self, since_sequence: u64) -> &[RejectionEvent] {
        usize::try_from(since_sequence)
            .ok()
            .and_then(|idx| self.events.get(idx..))
            .unwrap_or(&[])
    }

    /// Build a point-in-time observability snapshot of the local rejection log.
    #[must_use]
    pub fn snapshot(&self) -> RejectionLogSnapshot {
        let mut signers = BTreeSet::new();
        let mut scopes = BTreeSet::new();
        let mut unbound_key_rejections = 0usize;
        let mut unsigned_rejections = 0usize;
        let mut digest_mismatch_rejections = 0usize;

        for event in &self.events {
            signers.insert(event.claimed_signer.as_str());
            scopes.insert(event.scope.as_str());
            if matches!(event.key_status, KeyStatus::Unbound) {
                unbound_key_rejections = unbound_key_rejections.saturating_add(1);
            }
            if !event.signed {
                unsigned_rejections = unsigned_rejections.saturating_add(1);
            }
            if event.declared_digest != event.presented_digest {
                digest_mismatch_rejections = digest_mismatch_rejections.saturating_add(1);
            }
        }

        RejectionLogSnapshot {
            total_rejections: self.events.len(),
            distinct_signers: signers.len(),
            distinct_scopes: scopes.len(),
            unbound_key_rejections,
            unsigned_rejections,
            digest_mismatch_rejections,
            first_observed_at: self.events.first().map(|e| e.observed_at),
            last_observed_at: self.events.last().map(|e| e.observed_at),
            head_digest: self.head(),
            counts_by_class: self.counts(),
        }
    }
}

impl ObservedGate {
    /// Point-in-time observability snapshot of refusals recorded by this gate.
    #[must_use]
    pub fn snapshot(&self) -> RejectionLogSnapshot {
        self.log.snapshot()
    }
}

#[cfg(test)]
mod observability_tests {
    use super::*;

    fn sample_envelope(
        signer: &str,
        key: [u8; ED25519_PUBLIC_KEY_LEN],
        scope: &str,
        event_id: EventId,
        payload: &[u8],
        declared_digest: PayloadDigest,
    ) -> Envelope {
        Envelope {
            signer: signer.to_owned(),
            verifying_key: key,
            signature: None,
            scope: scope.to_owned(),
            event_id,
            issued_at: 100,
            payload_digest: declared_digest,
            payload: payload.to_vec(),
        }
    }

    #[test]
    fn empty_gate_snapshot_reports_genesis_and_zero_counts() {
        let gate = ObservedGate::new(
            Vec::new(),
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );
        let snap = gate.snapshot();
        assert_eq!(snap.total_rejections, 0);
        assert_eq!(snap.distinct_signers, 0);
        assert_eq!(snap.distinct_scopes, 0);
        assert_eq!(snap.unbound_key_rejections, 0);
        assert_eq!(snap.unsigned_rejections, 0);
        assert_eq!(snap.digest_mismatch_rejections, 0);
        assert_eq!(snap.first_observed_at, None);
        assert_eq!(snap.last_observed_at, None);
        assert_eq!(snap.head_digest, GENESIS);
        assert_eq!(snap.counts_by_class.len(), REASON_CLASSES.len());
        assert!(gate.log().counts_by_path().is_empty());
        assert!(gate.log().counts_by_scope().is_empty());
        assert!(gate.log().events_since(0).is_empty());
    }

    #[test]
    fn populated_log_tracks_paths_scopes_tail_and_anomalies() {
        let mut gate = ObservedGate::new(
            Vec::new(),
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );
        let e1 = sample_envelope(
            "alice",
            [1u8; ED25519_PUBLIC_KEY_LEN],
            "scope:a",
            [10u8; 32],
            b"hello",
            payload_digest(b"hello"),
        );
        let e2 = sample_envelope(
            "bob",
            [2u8; ED25519_PUBLIC_KEY_LEN],
            "scope:b",
            [11u8; 32],
            b"tampered",
            payload_digest(b"original"),
        );

        assert!(gate.admit(IngressPath::Remote, &e1, 100).is_err());
        assert!(gate.admit(IngressPath::Hosted, &e2, 105).is_err());

        let snap = gate.snapshot();
        assert_eq!(snap.total_rejections, 2);
        assert_eq!(snap.distinct_signers, 2);
        assert_eq!(snap.distinct_scopes, 2);
        assert_eq!(snap.unbound_key_rejections, 2);
        assert_eq!(snap.unsigned_rejections, 2);
        assert_eq!(snap.digest_mismatch_rejections, 1);
        assert_eq!(snap.first_observed_at, Some(100));
        assert_eq!(snap.last_observed_at, Some(105));
        assert_ne!(snap.head_digest, GENESIS);
        assert_eq!(snap.counts_by_class.get("unsigned"), Some(&2));

        let by_path = gate.log().counts_by_path();
        assert_eq!(by_path.get("remote"), Some(&1));
        assert_eq!(by_path.get("hosted"), Some(&1));

        let by_scope = gate.log().counts_by_scope();
        assert_eq!(by_scope.get("scope:a"), Some(&1));
        assert_eq!(by_scope.get("scope:b"), Some(&1));

        assert_eq!(gate.log().events_since(0).len(), 2);
        assert_eq!(gate.log().events_since(1).len(), 1);
        assert!(gate.log().events_since(2).is_empty());
        assert!(gate.log().events_since(u64::MAX).is_empty());
    }

    #[test]
    fn duplicate_verifying_key_binding_matches_b32_first_match_and_flags_ambiguity() {
        let shared_key = [7u8; ED25519_PUBLIC_KEY_LEN];
        let mut scopes = BTreeSet::new();
        scopes.insert("scope:a".to_owned());

        let alice = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: shared_key,
            scopes: scopes.clone(),
        };
        let mallory = SignerAuthorization {
            identity: "mallory".to_owned(),
            verifying_key: shared_key,
            scopes,
        };

        assert!(!has_ambiguous_key_bindings(&[alice.clone()]));
        assert!(!has_ambiguous_key_bindings(&[alice.clone(), alice.clone()]));
        assert!(has_ambiguous_key_bindings(&[
            alice.clone(),
            mallory.clone()
        ]));

        let mut gate = ObservedGate::new(
            vec![alice, mallory],
            FreshnessWindow {
                max_age: 60,
                max_future_skew: 10,
            },
        );
        let mut env = sample_envelope(
            "bob",
            shared_key,
            "scope:a",
            [12u8; 32],
            b"payload",
            payload_digest(b"payload"),
        );
        env.signature = Some([0u8; 64]);

        let err = gate.admit(IngressPath::Remote, &env, 100);
        assert_eq!(
            err,
            Err(RejectReason::SignerMismatch {
                claimed: "bob".to_owned(),
                bound_to: "alice".to_owned(),
            })
        );
        assert_eq!(gate.log().len(), 1);
        assert_eq!(
            gate.log().events()[0].key_status,
            KeyStatus::BoundTo("alice".to_owned())
        );
    }

    #[test]
    fn verify_chain_detects_gaps_tampering_and_reordering_and_policy_digest_is_order_invariant() {
        let mut scopes = BTreeSet::new();
        scopes.insert("scope:a".to_owned());
        let s1 = SignerAuthorization {
            identity: "alice".to_owned(),
            verifying_key: [1u8; ED25519_PUBLIC_KEY_LEN],
            scopes: scopes.clone(),
        };
        let s2 = SignerAuthorization {
            identity: "bob".to_owned(),
            verifying_key: [2u8; ED25519_PUBLIC_KEY_LEN],
            scopes,
        };
        let window = FreshnessWindow {
            max_age: 60,
            max_future_skew: 10,
        };
        assert_eq!(
            policy_digest(&[s1.clone(), s2.clone()], window),
            policy_digest(&[s2, s1], window)
        );

        let mut gate = ObservedGate::new(Vec::new(), window);
        let e1 = sample_envelope(
            "alice",
            [1u8; ED25519_PUBLIC_KEY_LEN],
            "scope:a",
            [20u8; 32],
            b"first",
            payload_digest(b"first"),
        );
        let e2 = sample_envelope(
            "bob",
            [2u8; ED25519_PUBLIC_KEY_LEN],
            "scope:b",
            [21u8; 32],
            b"second",
            payload_digest(b"second"),
        );
        assert!(gate.admit(IngressPath::Local, &e1, 100).is_err());
        assert!(gate.admit(IngressPath::Remote, &e2, 101).is_err());
        assert_eq!(gate.log().verify_chain(), Ok(()));

        let mut seq_gap = gate.log().events().to_vec();
        seq_gap[1].sequence = 2;
        assert_eq!(verify_chain(&seq_gap), Err(ChainError::Sequence(1)));

        let mut tampered = gate.log().events().to_vec();
        tampered[0].claimed_signer = "eve".to_owned();
        assert_eq!(verify_chain(&tampered), Err(ChainError::Link(1)));

        let mut reordered = gate.log().events().to_vec();
        reordered.swap(0, 1);
        assert_eq!(verify_chain(&reordered), Err(ChainError::Sequence(0)));
    }
}

#[cfg(test)]
mod proptests_140210 {
    use super::*;
    use proptest::prelude::*;

    fn arb_ingress_path() -> impl Strategy<Value = IngressPath> {
        prop_oneof![
            Just(IngressPath::Local),
            Just(IngressPath::Loopback),
            Just(IngressPath::Internal),
            Just(IngressPath::Hosted),
            Just(IngressPath::Remote),
        ]
    }

    fn arb_ident() -> impl Strategy<Value = String> {
        "[a-z0-9:_-]{1,16}"
    }

    fn arb_freshness() -> impl Strategy<Value = FreshnessWindow> {
        (0u64..10_000, 0u64..10_000).prop_map(|(max_age, max_future_skew)| FreshnessWindow {
            max_age,
            max_future_skew,
        })
    }

    fn arb_signer() -> impl Strategy<Value = SignerAuthorization> {
        (
            arb_ident(),
            any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
            prop::collection::btree_set(arb_ident(), 0..4),
        )
            .prop_map(|(identity, verifying_key, scopes)| SignerAuthorization {
                identity,
                verifying_key,
                scopes,
            })
    }

    fn make_unsigned_envelope(
        signer: String,
        key: [u8; ED25519_PUBLIC_KEY_LEN],
        scope: String,
        event_id: EventId,
        issued_at: LogicalTime,
        payload: Vec<u8>,
        tamper_digest: bool,
    ) -> Envelope {
        let mut declared = payload_digest(&payload);
        if tamper_digest {
            if let Some(first) = declared.first_mut() {
                *first ^= 0xff;
            }
        }
        Envelope {
            signer,
            verifying_key: key,
            signature: None,
            scope,
            event_id,
            issued_at,
            payload_digest: declared,
            payload,
        }
    }

    struct RecordingExporter {
        exported: Vec<RejectionEvent>,
    }

    impl RejectionExporter for RecordingExporter {
        fn export(&mut self, event: &RejectionEvent) {
            self.exported.push(event.clone());
        }
    }

    proptest! {
        #[test]
        fn policy_digest_is_permutation_invariant_and_window_sensitive(
            signers in prop::collection::vec(arb_signer(), 0..6),
            w1 in arb_freshness(),
            w2 in arb_freshness(),
        ) {
            let mut reversed = signers.clone();
            reversed.reverse();
            prop_assert_eq!(policy_digest(&signers, w1), policy_digest(&reversed, w1));
            if w1 != w2 {
                prop_assert_ne!(policy_digest(&signers, w1), policy_digest(&signers, w2));
            }
        }

        #[test]
        fn refusals_preserve_chain_counts_and_snapshot_invariants(
            window in arb_freshness(),
            specs in prop::collection::vec(
                (
                    arb_ingress_path(),
                    arb_ident(),
                    any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
                    arb_ident(),
                    any::<EventId>(),
                    0u64..100_000,
                    prop::collection::vec(any::<u8>(), 0..32),
                    any::<bool>(),
                ),
                1..8,
            ),
        ) {
            let mut gate = ObservedGate::new(Vec::new(), window);
            let mut expected_mismatches = 0usize;

            for (path, signer, key, scope, event_id, now, payload, tamper) in specs {
                if tamper {
                    expected_mismatches = expected_mismatches.saturating_add(1);
                }
                let env = make_unsigned_envelope(signer, key, scope, event_id, now, payload, tamper);
                let outcome = gate.admit(path, &env, now);
                prop_assert_eq!(outcome, Err(RejectReason::Unsigned));
            }

            let count = gate.log().len();
            let count_u64 = u64::try_from(count).unwrap_or(u64::MAX);
            prop_assert_eq!(gate.log().verify_chain(), Ok(()));
            prop_assert_ne!(gate.log().head(), GENESIS);

            let snap = gate.snapshot();
            prop_assert_eq!(snap.total_rejections, count);
            prop_assert_eq!(snap.unsigned_rejections, count);
            prop_assert_eq!(snap.unbound_key_rejections, count);
            prop_assert_eq!(snap.digest_mismatch_rejections, expected_mismatches);
            prop_assert_eq!(snap.head_digest, gate.log().head());
            prop_assert_eq!(snap.counts_by_class.len(), REASON_CLASSES.len());
            prop_assert_eq!(snap.counts_by_class.get("unsigned").copied(), Some(count_u64));

            let class_sum: u64 = snap.counts_by_class.values().copied().sum();
            let path_sum: u64 = gate.log().counts_by_path().values().copied().sum();
            let scope_sum: u64 = gate.log().counts_by_scope().values().copied().sum();
            prop_assert_eq!(class_sum, count_u64);
            prop_assert_eq!(path_sum, count_u64);
            prop_assert_eq!(scope_sum, count_u64);

            for offset in 0..=count {
                let offset_u64 = u64::try_from(offset).unwrap_or(u64::MAX);
                prop_assert_eq!(
                    gate.log().events_since(offset_u64).len(),
                    count.saturating_sub(offset)
                );
            }
            prop_assert!(gate.log().events_since(u64::MAX).is_empty());
        }

        #[test]
        fn verify_chain_detects_sequence_and_link_corruption(
            window in arb_freshness(),
            n in 2usize..7,
            target_raw in any::<usize>(),
        ) {
            let mut gate = ObservedGate::new(Vec::new(), window);
            for step in 0..n {
                let step_u64 = u64::try_from(step).unwrap_or(u64::MAX);
                let byte = u8::try_from(step).unwrap_or(u8::MAX);
                let env = make_unsigned_envelope(
                    "signer".to_owned(),
                    [byte; ED25519_PUBLIC_KEY_LEN],
                    "scope:sync".to_owned(),
                    [byte; 32],
                    step_u64,
                    vec![byte],
                    false,
                );
                let _ = gate.admit(IngressPath::Remote, &env, step_u64);
            }

            prop_assert_eq!(gate.log().verify_chain(), Ok(()));
            let idx = target_raw % n;

            let mut bad_seq = gate.log().events().to_vec();
            if let Some(ev) = bad_seq.get_mut(idx) {
                ev.sequence = ev.sequence.wrapping_add(1);
            }
            prop_assert_eq!(verify_chain(&bad_seq), Err(ChainError::Sequence(idx)));

            let mut bad_link = gate.log().events().to_vec();
            if let Some(ev) = bad_link.get_mut(idx) {
                if let Some(first) = ev.prev.first_mut() {
                    *first ^= 0x01;
                }
            }
            prop_assert_eq!(verify_chain(&bad_link), Err(ChainError::Link(idx)));
        }

        #[test]
        fn ambiguity_predicate_and_export_lifecycle_hold(
            key in any::<[u8; ED25519_PUBLIC_KEY_LEN]>(),
            id_a in arb_ident(),
            id_b in arb_ident(),
            window in arb_freshness(),
        ) {
            let auth_a = SignerAuthorization {
                identity: id_a.clone(),
                verifying_key: key,
                scopes: BTreeSet::new(),
            };
            let auth_b = SignerAuthorization {
                identity: id_b.clone(),
                verifying_key: key,
                scopes: BTreeSet::new(),
            };
            prop_assert!(!has_ambiguous_key_bindings(std::slice::from_ref(&auth_a)));
            prop_assert_eq!(
                has_ambiguous_key_bindings(&[auth_a, auth_b]),
                id_a != id_b
            );

            let mut gate = ObservedGate::new(Vec::new(), window);
            prop_assert!(!gate.export_enabled());
            gate.enable_export(Box::new(RecordingExporter {
                exported: Vec::new(),
            }));
            prop_assert!(gate.export_enabled());

            let env = make_unsigned_envelope(
                id_a,
                key,
                "scope:export".to_owned(),
                [3u8; 32],
                10,
                b"body".to_vec(),
                false,
            );
            prop_assert_eq!(gate.admit(IngressPath::Local, &env, 10), Err(RejectReason::Unsigned));
            prop_assert_eq!(gate.log().len(), 1);
            prop_assert_eq!(gate.log().verify_chain(), Ok(()));

            let removed = gate.disable_export();
            prop_assert!(removed.is_some());
            prop_assert!(!gate.export_enabled());
            prop_assert_eq!(gate.admit(IngressPath::Hosted, &env, 11), Err(RejectReason::Unsigned));
            prop_assert_eq!(gate.log().len(), 2);
            prop_assert_eq!(gate.log().verify_chain(), Ok(()));
        }
    }
}
