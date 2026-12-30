//! Versioned recommendation objects and their retention contract.
//!
//! Slice C9140-01, issue #10173; parent #9140; design
//! `doc/2026-11-13T03-40-00Z_design_id-atlas-summit/part-c/versioned-design.md`,
//! section "#9140 recommendation objects/history", statements
//! S6.8–S6.12 and S6.16–S6.17.
//!
//! A recommendation is two kinds of immutable signed object over the
//! shared signed-envelope profile of `id_core::signed_envelope`:
//!
//! - The **parent** envelope commits the complete inputs of one
//!   recommendation run: tenant and subject, the input reference,
//!   algorithm and model version, creation time, the candidate set,
//!   the ranking cutoff and page size, provenance and retention
//!   class. Its `SnapshotId` is the envelope ID of the complete
//!   canonical signed parent envelope. The parent never names its
//!   pages, so no page ID can enter the parent's preimage.
//! - Each **page** envelope is signed on its own and commits the
//!   parent `SnapshotId` (as the body's signed subject and inside the
//!   payload), its position and its entries. Its `EnvelopeId` is its
//!   own; it never replaces or feeds the parent `SnapshotId`.
//!
//! A page is a deterministic function of its parent: candidates that
//! arrived after the cutoff are excluded, the rest are ordered by
//! score descending with the immutable candidate ID ascending as the
//! tie-break, and the page at `position` holds the next `page_size`
//! entries. A [`Cursor`] binds the parent `SnapshotId` plus a
//! position, so a restart replays the very same page and a cursor for
//! another parent is refused.
//!
//! Search-history records are kept apart from recommendation
//! snapshots, under their own retention: deleting one never touches
//! the other. Hot intermediate snapshots get a short TTL and
//! comparison snapshots a longer one; a legal hold or a recorded
//! before/after comparison keeps a snapshot past its TTL, and an
//! explicit delete is refused while either stands (the #9084
//! reference fence). Deleting or expiring a snapshot removes its
//! pages with it, so no page outlives its parent.
//!
//! Every read and write names a tenant; a different tenant's snapshot
//! is `Unauthorized`, never silently served.
//!
//! Oracle: **model** — parent and page envelopes stay distinct and
//! immutable, the page `EnvelopeId` never enters the parent
//! `SnapshotId`, a cursor binds parent plus position, and the
//! retention/hold/deletion model keeps every required snapshot. The
//! tests in `tests/recommendation_object.rs` state each clause and
//! reproduce the design's `recommendation-page-fixture.json` vector.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use ed25519_dalek::SigningKey;

use id_core::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};
use id_core::hash_profile::ProfileDispatch;
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile};
use id_core::signed_envelope::{
    Body, Envelope, EnvelopeError, EnvelopeId, PayloadId, SUITE_ED25519,
};

/// Signing domain of every recommendation parent envelope.
pub const RECOMMENDATION_PARENT_DOMAIN: &str = "id/recommendation-parent/v1";

/// Signing domain of every recommendation page envelope.
pub const RECOMMENDATION_PAGE_DOMAIN: &str = "id/recommendation-page/v1";

/// The `type` field of a parent payload.
pub const PARENT_PAYLOAD_TYPE: &str = "recommendation-parent-v1";

/// The `type` field of a page payload.
pub const PAGE_PAYLOAD_TYPE: &str = "recommendation-page-v1";

/// The hash profile snapshot and page envelope IDs are computed under.
pub const OBJECT_ID_PROFILE: HashProfile = HashProfile::RawBlake3_256;

/// Upper bound on the candidates one parent may commit.
pub const MAX_CANDIDATES: usize = 10_000;

/// Upper bound on a page's size.
pub const MAX_PAGE_SIZE: u64 = 1_000;

/// The identity of a recommendation snapshot: the envelope ID of its
/// complete canonical signed parent envelope.
pub type SnapshotId = EnvelopeId;

/// One candidate as committed by a parent envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// Immutable candidate ID; the tie-break between equal scores.
    pub id: String,
    /// Ranking score in millionths; higher ranks first.
    pub score_micros: u64,
    /// The input sequence at which the candidate arrived.
    pub arrival_sequence: u64,
}

/// How long a snapshot is kept when nothing else holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RetentionClass {
    /// A hot intermediate result: the shorter TTL.
    HotIntermediate,
    /// A snapshot kept for before/after comparison: the longer TTL.
    Comparison,
}

impl RetentionClass {
    /// The class's stable wire text.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::HotIntermediate => "hot-intermediate",
            Self::Comparison => "comparison",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "hot-intermediate" => Some(Self::HotIntermediate),
            "comparison" => Some(Self::Comparison),
            _ => None,
        }
    }
}

/// Everything a parent envelope commits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParentSpec {
    /// The tenant the recommendation belongs to.
    pub tenant: String,
    /// The subject the recommendation is for, within the tenant.
    pub subject: String,
    /// Reference to the separately stored input (search-history)
    /// object; the input itself is never copied in.
    pub input_ref: String,
    /// Ranking algorithm identity.
    pub algorithm: String,
    /// Model version the ranking used.
    pub model_version: String,
    /// Creation time, seconds since the Unix epoch.
    pub created_at: u64,
    /// Candidates arriving after this sequence are excluded.
    pub cutoff_sequence: u64,
    /// Entries per page; at least one.
    pub page_size: u64,
    /// The candidate set the ranking ran over.
    pub candidates: Vec<Candidate>,
    /// Provenance text: who or what produced the run.
    pub provenance: String,
    /// The snapshot's retention class.
    pub retention: RetentionClass,
}

/// Why a recommendation object was rejected or a request refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecommendationError {
    /// The shared envelope profile rejected the envelope.
    Envelope(EnvelopeError),
    /// The payload is not canonical CBOR.
    Cbor(CborError),
    /// The envelope is signed under another domain.
    WrongDomain,
    /// The payload is structurally wrong: missing, extra or mistyped
    /// field, or a value out of bounds.
    Malformed(&'static str),
    /// Two candidates share an ID, so the tie-break is undefined.
    DuplicateCandidate,
    /// A cursor or page names a different parent snapshot.
    WrongParentSnapshotId,
    /// The position is past the end or not on a page boundary.
    InvalidPagePosition,
    /// A page's entries or completion flag differ from what its parent
    /// determines at that position.
    PageMismatch,
    /// A different envelope is already stored for this page position:
    /// pages are immutable once admitted.
    Conflict,
    /// No such snapshot is stored.
    NotFound,
    /// The snapshot belongs to another tenant.
    Unauthorized,
    /// The snapshot is under legal hold.
    LegalHold,
    /// A recorded comparison still references the snapshot.
    Referenced,
}

impl fmt::Display for RecommendationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Envelope(error) => write!(f, "envelope rejected: {error}"),
            Self::Cbor(error) => write!(f, "payload is not canonical CBOR: {error}"),
            Self::WrongDomain => f.write_str("envelope is signed under another domain"),
            Self::Malformed(what) => write!(f, "malformed payload: {what}"),
            Self::DuplicateCandidate => f.write_str("duplicate candidate ID"),
            Self::WrongParentSnapshotId => f.write_str("WrongParentSnapshotId"),
            Self::InvalidPagePosition => f.write_str("InvalidPagePosition"),
            Self::PageMismatch => f.write_str("page does not match its parent"),
            Self::Conflict => f.write_str("a different envelope is stored for this page"),
            Self::NotFound => f.write_str("snapshot not found"),
            Self::Unauthorized => f.write_str("snapshot belongs to another tenant"),
            Self::LegalHold => f.write_str("snapshot is under legal hold"),
            Self::Referenced => f.write_str("snapshot is referenced by a comparison"),
        }
    }
}

impl std::error::Error for RecommendationError {}

impl From<EnvelopeError> for RecommendationError {
    fn from(error: EnvelopeError) -> Self {
        Self::Envelope(error)
    }
}

impl From<CborError> for RecommendationError {
    fn from(error: CborError) -> Self {
        Self::Cbor(error)
    }
}

/// One page's content, as its parent determines it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageContent {
    /// Offset of the first entry within the ordered candidates.
    pub position: u64,
    /// The page's entries, in rank order.
    pub entries: Vec<Candidate>,
    /// Whether this is the last page.
    pub done: bool,
}

/// A position within one parent snapshot's ordered result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    /// The parent snapshot the cursor is bound to.
    pub parent: SnapshotId,
    /// Offset of the next page.
    pub position: u64,
}

/// The candidates of `candidates` that arrived at or before `cutoff`,
/// ordered by score descending, then candidate ID ascending.
#[must_use]
pub fn ranked(candidates: &[Candidate], cutoff: u64) -> Vec<Candidate> {
    let mut ordered: Vec<Candidate> = candidates
        .iter()
        .filter(|candidate| candidate.arrival_sequence <= cutoff)
        .cloned()
        .collect();
    ordered.sort_by(|a, b| {
        b.score_micros
            .cmp(&a.score_micros)
            .then_with(|| a.id.cmp(&b.id))
    });
    ordered
}

/// The page at `position` of the ranked candidates.
///
/// # Errors
///
/// [`RecommendationError::InvalidPagePosition`] when `position` is past
/// the end or not a multiple of `page_size`;
/// [`RecommendationError::Malformed`] for a zero page size.
pub fn page_at(
    candidates: &[Candidate],
    cutoff: u64,
    page_size: u64,
    position: u64,
) -> Result<PageContent, RecommendationError> {
    if page_size == 0 {
        return Err(RecommendationError::Malformed("page size is zero"));
    }
    let ordered = ranked(candidates, cutoff);
    let total = u64::try_from(ordered.len()).unwrap_or(u64::MAX);
    if position > total || !position.is_multiple_of(page_size) {
        return Err(RecommendationError::InvalidPagePosition);
    }
    let start =
        usize::try_from(position).map_err(|_error| RecommendationError::InvalidPagePosition)?;
    let size =
        usize::try_from(page_size).map_err(|_error| RecommendationError::InvalidPagePosition)?;
    let entries: Vec<Candidate> = ordered.into_iter().skip(start).take(size).collect();
    let done = position.saturating_add(u64::try_from(entries.len()).unwrap_or(u64::MAX)) >= total;
    Ok(PageContent {
        position,
        entries,
        done,
    })
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn map(entries: Vec<(&str, Value)>) -> Value {
    Value::Map(
        entries
            .into_iter()
            .map(|(key, value)| (text(key), value))
            .collect(),
    )
}

fn candidate_value(candidate: &Candidate) -> Value {
    map(vec![
        ("id", text(&candidate.id)),
        ("score_micros", Value::UInt(candidate.score_micros)),
        ("arrival_sequence", Value::UInt(candidate.arrival_sequence)),
    ])
}

/// Reads a payload map with exactly the named fields.
struct Fields<'a> {
    entries: BTreeMap<&'a str, &'a Value>,
}

impl<'a> Fields<'a> {
    fn new(value: &'a Value, names: &[&str]) -> Result<Self, RecommendationError> {
        let Value::Map(pairs) = value else {
            return Err(RecommendationError::Malformed("payload is not a map"));
        };
        let mut entries = BTreeMap::new();
        for (key, item) in pairs {
            let Value::Text(key) = key else {
                return Err(RecommendationError::Malformed("map key is not text"));
            };
            if !names.contains(&key.as_str()) {
                return Err(RecommendationError::Malformed("unknown field"));
            }
            entries.insert(key.as_str(), item);
        }
        if entries.len() != names.len() {
            return Err(RecommendationError::Malformed("missing field"));
        }
        Ok(Self { entries })
    }

    fn get(&self, name: &'static str) -> Result<&'a Value, RecommendationError> {
        self.entries
            .get(name)
            .copied()
            .ok_or(RecommendationError::Malformed(name))
    }

    fn text(&self, name: &'static str) -> Result<String, RecommendationError> {
        match self.get(name)? {
            Value::Text(value) => Ok(value.clone()),
            _ => Err(RecommendationError::Malformed(name)),
        }
    }

    fn uint(&self, name: &'static str) -> Result<u64, RecommendationError> {
        match self.get(name)? {
            Value::UInt(value) => Ok(*value),
            _ => Err(RecommendationError::Malformed(name)),
        }
    }

    fn bool(&self, name: &'static str) -> Result<bool, RecommendationError> {
        match self.get(name)? {
            Value::Bool(value) => Ok(*value),
            _ => Err(RecommendationError::Malformed(name)),
        }
    }

    fn array(&self, name: &'static str) -> Result<&'a [Value], RecommendationError> {
        match self.get(name)? {
            Value::Array(items) => Ok(items),
            _ => Err(RecommendationError::Malformed(name)),
        }
    }
}

fn candidates_from(items: &[Value]) -> Result<Vec<Candidate>, RecommendationError> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let fields = Fields::new(item, &["id", "score_micros", "arrival_sequence"])?;
        let candidate = Candidate {
            id: fields.text("id")?,
            score_micros: fields.uint("score_micros")?,
            arrival_sequence: fields.uint("arrival_sequence")?,
        };
        if !seen.insert(candidate.id.clone()) {
            return Err(RecommendationError::DuplicateCandidate);
        }
        out.push(candidate);
    }
    Ok(out)
}

const PARENT_FIELDS: [&str; 12] = [
    "type",
    "tenant",
    "subject",
    "input_ref",
    "algorithm",
    "model_version",
    "created_at",
    "cutoff_sequence",
    "page_size",
    "candidates",
    "provenance",
    "retention",
];

const PAGE_FIELDS: [&str; 5] = ["type", "parent", "position", "entries", "done"];

impl ParentSpec {
    fn check(&self) -> Result<(), RecommendationError> {
        if self.tenant.is_empty() {
            return Err(RecommendationError::Malformed("tenant is empty"));
        }
        if self.page_size == 0 || self.page_size > MAX_PAGE_SIZE {
            return Err(RecommendationError::Malformed("page size out of bounds"));
        }
        if self.candidates.len() > MAX_CANDIDATES {
            return Err(RecommendationError::Malformed("too many candidates"));
        }
        let mut seen = BTreeSet::new();
        if self
            .candidates
            .iter()
            .any(|candidate| !seen.insert(&candidate.id))
        {
            return Err(RecommendationError::DuplicateCandidate);
        }
        Ok(())
    }

    /// The canonical parent payload bytes. The payload carries no page
    /// field at all, so no page ID can enter the parent preimage.
    ///
    /// # Errors
    ///
    /// [`RecommendationError`] when the spec is out of bounds or holds
    /// a duplicate candidate.
    pub fn payload(&self) -> Result<Vec<u8>, RecommendationError> {
        self.check()?;
        Ok(encode_canonical(&map(vec![
            ("type", text(PARENT_PAYLOAD_TYPE)),
            ("tenant", text(&self.tenant)),
            ("subject", text(&self.subject)),
            ("input_ref", text(&self.input_ref)),
            ("algorithm", text(&self.algorithm)),
            ("model_version", text(&self.model_version)),
            ("created_at", Value::UInt(self.created_at)),
            ("cutoff_sequence", Value::UInt(self.cutoff_sequence)),
            ("page_size", Value::UInt(self.page_size)),
            (
                "candidates",
                Value::Array(self.candidates.iter().map(candidate_value).collect()),
            ),
            ("provenance", text(&self.provenance)),
            ("retention", text(self.retention.as_str())),
        ]))?)
    }

    fn from_payload(payload: &[u8]) -> Result<Self, RecommendationError> {
        let value = decode_canonical(payload)?;
        let fields = Fields::new(&value, &PARENT_FIELDS)?;
        if fields.text("type")? != PARENT_PAYLOAD_TYPE {
            return Err(RecommendationError::Malformed("type"));
        }
        let spec = Self {
            tenant: fields.text("tenant")?,
            subject: fields.text("subject")?,
            input_ref: fields.text("input_ref")?,
            algorithm: fields.text("algorithm")?,
            model_version: fields.text("model_version")?,
            created_at: fields.uint("created_at")?,
            cutoff_sequence: fields.uint("cutoff_sequence")?,
            page_size: fields.uint("page_size")?,
            candidates: candidates_from(fields.array("candidates")?)?,
            provenance: fields.text("provenance")?,
            retention: RetentionClass::parse(&fields.text("retention")?)
                .ok_or(RecommendationError::Malformed("retention"))?,
        };
        spec.check()?;
        Ok(spec)
    }
}

fn page_payload(parent: &SnapshotId, page: &PageContent) -> Result<Vec<u8>, RecommendationError> {
    Ok(encode_canonical(&map(vec![
        ("type", text(PAGE_PAYLOAD_TYPE)),
        (
            "parent",
            Value::Bytes(parent.content_id().digest().to_vec()),
        ),
        ("position", Value::UInt(page.position)),
        (
            "entries",
            Value::Array(page.entries.iter().map(candidate_value).collect()),
        ),
        ("done", Value::Bool(page.done)),
    ]))?)
}

fn body_for(
    domain: &str,
    tenant: &str,
    subject: Option<ContentId>,
    signer_id: &str,
    key: &SigningKey,
    payload: &[u8],
) -> Result<Body, RecommendationError> {
    Ok(Body {
        domain: domain.to_owned(),
        context: tenant.to_owned(),
        subject,
        graph: None,
        predecessor: None,
        signer_id: signer_id.to_owned(),
        key: key.verifying_key().to_bytes(),
        suite: SUITE_ED25519.to_owned(),
        payload_id: PayloadId::of(OBJECT_ID_PROFILE, payload)
            .map_err(|error| RecommendationError::Envelope(EnvelopeError::Id(error)))?,
        payload_length: u64::try_from(payload.len()).unwrap_or(u64::MAX),
    })
}

/// A verified parent snapshot: its ID, what it commits, and the
/// envelope it was read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecommendationSnapshot {
    /// The parent `SnapshotId`.
    pub id: SnapshotId,
    /// What the parent commits.
    pub spec: ParentSpec,
    /// The signed parent envelope, exactly as admitted.
    pub envelope: Envelope,
}

impl RecommendationSnapshot {
    /// Signs `spec` as a parent envelope.
    ///
    /// # Errors
    ///
    /// [`RecommendationError`] for an out-of-bounds spec or a signing
    /// failure.
    pub fn sign(
        spec: ParentSpec,
        signer_id: &str,
        key: &SigningKey,
    ) -> Result<Self, RecommendationError> {
        let payload = spec.payload()?;
        let body = body_for(
            RECOMMENDATION_PARENT_DOMAIN,
            &spec.tenant,
            None,
            signer_id,
            key,
            &payload,
        )?;
        let envelope = Envelope::sign(body, payload, key)?;
        let id = envelope.id(OBJECT_ID_PROFILE)?;
        Ok(Self { id, spec, envelope })
    }

    /// Verifies a parent envelope under the shared profile and reads
    /// what it commits.
    ///
    /// # Errors
    ///
    /// [`RecommendationError`] when the envelope fails verification, is
    /// signed under another domain or tenant context, or its payload is
    /// malformed.
    pub fn verify(
        envelope: Envelope,
        dispatch: &ProfileDispatch,
    ) -> Result<Self, RecommendationError> {
        envelope.verify(dispatch)?;
        if envelope.body.domain != RECOMMENDATION_PARENT_DOMAIN {
            return Err(RecommendationError::WrongDomain);
        }
        if envelope.body.subject.is_some() || envelope.body.predecessor.is_some() {
            return Err(RecommendationError::Malformed(
                "parent names a subject envelope",
            ));
        }
        let spec = ParentSpec::from_payload(&envelope.payload)?;
        if envelope.body.context != spec.tenant {
            return Err(RecommendationError::Malformed("context is not the tenant"));
        }
        let id = envelope.id(OBJECT_ID_PROFILE)?;
        Ok(Self { id, spec, envelope })
    }

    /// The page content this parent determines at `position`.
    ///
    /// # Errors
    ///
    /// [`RecommendationError::InvalidPagePosition`] off a page boundary
    /// or past the end.
    pub fn page_content(&self, position: u64) -> Result<PageContent, RecommendationError> {
        page_at(
            &self.spec.candidates,
            self.spec.cutoff_sequence,
            self.spec.page_size,
            position,
        )
    }

    /// The cursor at the start of this snapshot.
    #[must_use]
    pub const fn first_cursor(&self) -> Cursor {
        Cursor {
            parent: self.id,
            position: 0,
        }
    }

    /// Signs the page at `cursor`, which must be bound to this parent.
    ///
    /// # Errors
    ///
    /// [`RecommendationError::WrongParentSnapshotId`] for a cursor of
    /// another parent, [`RecommendationError::InvalidPagePosition`] off
    /// a page boundary, or a signing failure.
    pub fn sign_page(
        &self,
        cursor: Cursor,
        signer_id: &str,
        key: &SigningKey,
    ) -> Result<RecommendationPage, RecommendationError> {
        if cursor.parent != self.id {
            return Err(RecommendationError::WrongParentSnapshotId);
        }
        let content = self.page_content(cursor.position)?;
        let payload = page_payload(&self.id, &content)?;
        let body = body_for(
            RECOMMENDATION_PAGE_DOMAIN,
            &self.spec.tenant,
            Some(*self.id.content_id()),
            signer_id,
            key,
            &payload,
        )?;
        let envelope = Envelope::sign(body, payload, key)?;
        let envelope_id = envelope.id(OBJECT_ID_PROFILE)?;
        Ok(RecommendationPage {
            envelope_id,
            parent: self.id,
            content,
            envelope,
        })
    }

    /// Verifies a page envelope against this parent: the shared
    /// profile's signature and payload checks, then the binding to this
    /// parent, then that its entries and completion flag are exactly
    /// what this parent determines at its position.
    ///
    /// # Errors
    ///
    /// [`RecommendationError`]: an envelope failure, wrong domain,
    /// [`RecommendationError::WrongParentSnapshotId`],
    /// [`RecommendationError::InvalidPagePosition`] or
    /// [`RecommendationError::PageMismatch`].
    pub fn verify_page(
        &self,
        envelope: Envelope,
        dispatch: &ProfileDispatch,
    ) -> Result<RecommendationPage, RecommendationError> {
        envelope.verify(dispatch)?;
        if envelope.body.domain != RECOMMENDATION_PAGE_DOMAIN {
            return Err(RecommendationError::WrongDomain);
        }
        if envelope.body.subject != Some(*self.id.content_id()) {
            return Err(RecommendationError::WrongParentSnapshotId);
        }
        if envelope.body.context != self.spec.tenant {
            return Err(RecommendationError::Unauthorized);
        }
        let value = decode_canonical(&envelope.payload)?;
        let fields = Fields::new(&value, &PAGE_FIELDS)?;
        if fields.text("type")? != PAGE_PAYLOAD_TYPE {
            return Err(RecommendationError::Malformed("type"));
        }
        match fields.get("parent")? {
            Value::Bytes(bytes) if bytes.as_slice() == self.id.content_id().digest() => {}
            Value::Bytes(bytes) if bytes.len() == DIGEST_BYTES => {
                return Err(RecommendationError::WrongParentSnapshotId);
            }
            _ => return Err(RecommendationError::Malformed("parent")),
        }
        let content = PageContent {
            position: fields.uint("position")?,
            entries: candidates_from(fields.array("entries")?)?,
            done: fields.bool("done")?,
        };
        if self.page_content(content.position)? != content {
            return Err(RecommendationError::PageMismatch);
        }
        let envelope_id = envelope.id(OBJECT_ID_PROFILE)?;
        Ok(RecommendationPage {
            envelope_id,
            parent: self.id,
            content,
            envelope,
        })
    }
}

/// A verified page: its own envelope ID, the parent it is bound to,
/// and its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecommendationPage {
    /// The page's own `EnvelopeId`.
    pub envelope_id: EnvelopeId,
    /// The parent snapshot the page is bound to.
    pub parent: SnapshotId,
    /// The page's content.
    pub content: PageContent,
    /// The signed page envelope, exactly as admitted.
    pub envelope: Envelope,
}

impl RecommendationPage {
    /// The cursor of the page after this one, or `None` on the last.
    #[must_use]
    pub fn next_cursor(&self) -> Option<Cursor> {
        (!self.content.done).then(|| Cursor {
            parent: self.parent,
            position: self
                .content
                .position
                .saturating_add(u64::try_from(self.content.entries.len()).unwrap_or(u64::MAX)),
        })
    }
}

/// Per-class time-to-live, in seconds. Deployment configuration, not
/// universal constants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionPolicy {
    /// TTL of a hot intermediate snapshot.
    pub hot_intermediate_ttl: u64,
    /// TTL of a comparison snapshot.
    pub comparison_ttl: u64,
    /// TTL of a search-history record.
    pub history_ttl: u64,
}

impl RetentionPolicy {
    /// The TTL of `class`.
    #[must_use]
    pub const fn ttl(&self, class: RetentionClass) -> u64 {
        match class {
            RetentionClass::HotIntermediate => self.hot_intermediate_ttl,
            RetentionClass::Comparison => self.comparison_ttl,
        }
    }
}

/// A search-history (input) record, kept apart from snapshots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRecord {
    /// The tenant the record belongs to.
    pub tenant: String,
    /// The input reference snapshots name in `input_ref`.
    pub input_ref: String,
    /// When the record was written, seconds since the Unix epoch.
    pub created_at: u64,
}

/// An explicit before/after comparison between two snapshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Comparison {
    /// The earlier snapshot.
    pub before: [u8; DIGEST_BYTES],
    /// The later snapshot.
    pub after: [u8; DIGEST_BYTES],
}

#[derive(Debug, Clone)]
struct StoredSnapshot {
    snapshot: RecommendationSnapshot,
    legal_hold: bool,
}

/// What one retention sweep removed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sweep {
    /// Snapshots removed, with their pages.
    pub snapshots: Vec<SnapshotId>,
    /// Pages removed along with their parents.
    pub pages: usize,
    /// Search-history records removed.
    pub history: usize,
}

/// The in-memory reference model of recommendation object storage:
/// immutable parents and pages, separate search history, per-class
/// retention, legal hold and comparison references.
#[derive(Debug, Clone)]
pub struct RecommendationObjects {
    dispatch: ProfileDispatch,
    policy: RetentionPolicy,
    snapshots: BTreeMap<[u8; DIGEST_BYTES], StoredSnapshot>,
    pages: BTreeMap<([u8; DIGEST_BYTES], u64), RecommendationPage>,
    comparisons: BTreeSet<Comparison>,
    history: BTreeMap<String, HistoryRecord>,
}

fn key_of(id: &SnapshotId) -> [u8; DIGEST_BYTES] {
    *id.content_id().digest()
}

impl RecommendationObjects {
    /// An empty store under `policy`.
    #[must_use]
    pub fn new(policy: RetentionPolicy) -> Self {
        Self {
            dispatch: ProfileDispatch::default(),
            policy,
            snapshots: BTreeMap::new(),
            pages: BTreeMap::new(),
            comparisons: BTreeSet::new(),
            history: BTreeMap::new(),
        }
    }

    /// Verifies and admits a parent envelope. Admitting the same
    /// envelope again is a no-op returning the same `SnapshotId`.
    ///
    /// # Errors
    ///
    /// As [`RecommendationSnapshot::verify`].
    pub fn admit_parent(&mut self, envelope: Envelope) -> Result<SnapshotId, RecommendationError> {
        let snapshot = RecommendationSnapshot::verify(envelope, &self.dispatch)?;
        let id = snapshot.id;
        self.snapshots.entry(key_of(&id)).or_insert(StoredSnapshot {
            snapshot,
            legal_hold: false,
        });
        Ok(id)
    }

    /// Verifies and admits a page envelope for a stored parent. The
    /// same envelope again is a no-op; a different envelope for the
    /// same position is a [`RecommendationError::Conflict`].
    ///
    /// # Errors
    ///
    /// [`RecommendationError::NotFound`] for an unknown parent, or as
    /// [`RecommendationSnapshot::verify_page`].
    pub fn admit_page(&mut self, envelope: Envelope) -> Result<EnvelopeId, RecommendationError> {
        let parent = envelope
            .body
            .subject
            .ok_or(RecommendationError::Malformed("page names no parent"))?;
        let stored = self
            .snapshots
            .get(parent.digest())
            .ok_or(RecommendationError::NotFound)?;
        let page = stored.snapshot.verify_page(envelope, &self.dispatch)?;
        let slot = (*parent.digest(), page.content.position);
        if let Some(existing) = self.pages.get(&slot) {
            return if existing.envelope_id == page.envelope_id {
                Ok(page.envelope_id)
            } else {
                Err(RecommendationError::Conflict)
            };
        }
        let id = page.envelope_id;
        self.pages.insert(slot, page);
        Ok(id)
    }

    fn stored(
        &self,
        tenant: &str,
        id: &SnapshotId,
    ) -> Result<&StoredSnapshot, RecommendationError> {
        let stored = self
            .snapshots
            .get(&key_of(id))
            .ok_or(RecommendationError::NotFound)?;
        if stored.snapshot.spec.tenant == tenant {
            Ok(stored)
        } else {
            Err(RecommendationError::Unauthorized)
        }
    }

    /// The stored snapshot `id`, read as `tenant`.
    ///
    /// # Errors
    ///
    /// [`RecommendationError::NotFound`] or
    /// [`RecommendationError::Unauthorized`].
    pub fn snapshot(
        &self,
        tenant: &str,
        id: &SnapshotId,
    ) -> Result<&RecommendationSnapshot, RecommendationError> {
        Ok(&self.stored(tenant, id)?.snapshot)
    }

    /// The stored page at `cursor`, read as `tenant`. `None` when the
    /// position is valid but its page has not been admitted yet.
    ///
    /// # Errors
    ///
    /// [`RecommendationError::NotFound`] or
    /// [`RecommendationError::WrongParentSnapshotId`] for a cursor whose
    /// parent is not stored, [`RecommendationError::Unauthorized`], or
    /// [`RecommendationError::InvalidPagePosition`].
    pub fn page(
        &self,
        tenant: &str,
        cursor: Cursor,
    ) -> Result<Option<&RecommendationPage>, RecommendationError> {
        let stored = self
            .stored(tenant, &cursor.parent)
            .map_err(|error| match error {
                RecommendationError::NotFound => RecommendationError::WrongParentSnapshotId,
                other => other,
            })?;
        stored.snapshot.page_content(cursor.position)?;
        Ok(self.pages.get(&(key_of(&cursor.parent), cursor.position)))
    }

    /// The number of stored pages of `parent`.
    #[must_use]
    pub fn page_count(&self, parent: &SnapshotId) -> usize {
        let key = key_of(parent);
        self.pages.range((key, 0)..=(key, u64::MAX)).count()
    }

    /// Places or lifts a legal hold on `id`.
    ///
    /// # Errors
    ///
    /// [`RecommendationError::NotFound`] or
    /// [`RecommendationError::Unauthorized`].
    pub fn set_legal_hold(
        &mut self,
        tenant: &str,
        id: &SnapshotId,
        hold: bool,
    ) -> Result<(), RecommendationError> {
        self.stored(tenant, id)?;
        if let Some(stored) = self.snapshots.get_mut(&key_of(id)) {
            stored.legal_hold = hold;
        }
        Ok(())
    }

    /// Records an explicit before/after comparison. Both snapshots must
    /// be stored and belong to `tenant`; each stays referenced until the
    /// comparison is released.
    ///
    /// # Errors
    ///
    /// [`RecommendationError::NotFound`] or
    /// [`RecommendationError::Unauthorized`].
    pub fn compare(
        &mut self,
        tenant: &str,
        before: &SnapshotId,
        after: &SnapshotId,
    ) -> Result<Comparison, RecommendationError> {
        self.stored(tenant, before)?;
        self.stored(tenant, after)?;
        let comparison = Comparison {
            before: key_of(before),
            after: key_of(after),
        };
        self.comparisons.insert(comparison);
        Ok(comparison)
    }

    /// Releases a recorded comparison. Returns whether it was recorded.
    pub fn release_comparison(&mut self, comparison: &Comparison) -> bool {
        self.comparisons.remove(comparison)
    }

    fn referenced(&self, key: &[u8; DIGEST_BYTES]) -> bool {
        self.comparisons
            .iter()
            .any(|comparison| comparison.before == *key || comparison.after == *key)
    }

    fn remove_snapshot(&mut self, key: [u8; DIGEST_BYTES]) -> usize {
        self.snapshots.remove(&key);
        let positions: Vec<u64> = self
            .pages
            .range((key, 0)..=(key, u64::MAX))
            .map(|((_, position), _)| *position)
            .collect();
        for position in &positions {
            self.pages.remove(&(key, *position));
        }
        positions.len()
    }

    /// Explicitly deletes a snapshot and its pages. Search history is
    /// untouched.
    ///
    /// # Errors
    ///
    /// [`RecommendationError::NotFound`],
    /// [`RecommendationError::Unauthorized`],
    /// [`RecommendationError::LegalHold`] or
    /// [`RecommendationError::Referenced`].
    pub fn delete(&mut self, tenant: &str, id: &SnapshotId) -> Result<usize, RecommendationError> {
        let key = key_of(id);
        if self.stored(tenant, id)?.legal_hold {
            return Err(RecommendationError::LegalHold);
        }
        if self.referenced(&key) {
            return Err(RecommendationError::Referenced);
        }
        Ok(self.remove_snapshot(key))
    }

    /// Writes a search-history record under its own key. History lives
    /// apart from snapshots: neither side's deletion touches the other.
    pub fn record_history(&mut self, history_id: &str, record: HistoryRecord) {
        self.history.insert(history_id.to_owned(), record);
    }

    /// The search-history record `history_id`, read as `tenant`.
    ///
    /// # Errors
    ///
    /// [`RecommendationError::NotFound`] or
    /// [`RecommendationError::Unauthorized`].
    pub fn history(
        &self,
        tenant: &str,
        history_id: &str,
    ) -> Result<&HistoryRecord, RecommendationError> {
        let record = self
            .history
            .get(history_id)
            .ok_or(RecommendationError::NotFound)?;
        if record.tenant == tenant {
            Ok(record)
        } else {
            Err(RecommendationError::Unauthorized)
        }
    }

    /// Deletes a search-history record. Snapshots that name its input
    /// are untouched.
    ///
    /// # Errors
    ///
    /// [`RecommendationError::NotFound`] or
    /// [`RecommendationError::Unauthorized`].
    pub fn delete_history(
        &mut self,
        tenant: &str,
        history_id: &str,
    ) -> Result<(), RecommendationError> {
        self.history(tenant, history_id)?;
        self.history.remove(history_id);
        Ok(())
    }

    /// Removes every snapshot whose class TTL has run out at `now` and
    /// that is neither under legal hold nor referenced by a comparison,
    /// with its pages; and every search-history record past its own TTL.
    pub fn sweep(&mut self, now: u64) -> Sweep {
        let expired: Vec<[u8; DIGEST_BYTES]> = self
            .snapshots
            .iter()
            .filter(|(key, stored)| {
                let spec = &stored.snapshot.spec;
                !stored.legal_hold
                    && !self.referenced(key)
                    && now
                        >= spec
                            .created_at
                            .saturating_add(self.policy.ttl(spec.retention))
            })
            .map(|(key, _)| *key)
            .collect();
        let mut sweep = Sweep::default();
        for key in expired {
            if let Some(stored) = self.snapshots.get(&key) {
                sweep.snapshots.push(stored.snapshot.id);
            }
            sweep.pages = sweep.pages.saturating_add(self.remove_snapshot(key));
        }
        let history_ttl = self.policy.history_ttl;
        let before = self.history.len();
        self.history
            .retain(|_, record| now < record.created_at.saturating_add(history_ttl));
        sweep.history = before.saturating_sub(self.history.len());
        sweep
    }

    /// The number of stored snapshots.
    #[must_use]
    pub fn snapshot_count(&self) -> usize {
        self.snapshots.len()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    fn candidate_strategy() -> impl Strategy<Value = Candidate> {
        ("[a-z0-9_-]{1,16}", 0_u64..10_000_u64, 0_u64..100_u64).prop_map(
            |(id, score_micros, arrival_sequence)| Candidate {
                id,
                score_micros,
                arrival_sequence,
            },
        )
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn ranked_enforces_cutoff_and_deterministic_total_order(
            candidates in prop::collection::vec(candidate_strategy(), 0..=40),
            cutoff in 0_u64..=100_u64,
        ) {
            let ordered = ranked(&candidates, cutoff);
            for item in &ordered {
                prop_assert!(item.arrival_sequence <= cutoff);
            }
            for pair in ordered.windows(2) {
                let (a, b) = (&pair[0], &pair[1]);
                prop_assert!(
                    a.score_micros > b.score_micros
                        || (a.score_micros == b.score_micros && a.id <= b.id)
                );
            }
            let expected_count = candidates
                .iter()
                .filter(|c| c.arrival_sequence <= cutoff)
                .count();
            prop_assert_eq!(ordered.len(), expected_count);
        }

        #[test]
        fn page_at_partitions_ranked_candidates_and_rejects_invalid_bounds(
            candidates in prop::collection::vec(candidate_strategy(), 0..=30),
            cutoff in 0_u64..=100_u64,
            page_size in 1_u64..=8_u64,
        ) {
            prop_assert!(matches!(
                page_at(&candidates, cutoff, 0, 0),
                Err(RecommendationError::Malformed(_))
            ));

            let expected = ranked(&candidates, cutoff);
            let mut collected = Vec::new();
            let mut pos = 0_u64;
            loop {
                let page = page_at(&candidates, cutoff, page_size, pos).unwrap();
                prop_assert_eq!(page.position, pos);
                prop_assert!(u64::try_from(page.entries.len()).unwrap_or(u64::MAX) <= page_size);
                collected.extend(page.entries.iter().cloned());
                if page.done {
                    break;
                }
                pos = pos.saturating_add(u64::try_from(page.entries.len()).unwrap_or(u64::MAX));
            }
            prop_assert_eq!(collected, expected.clone());

            let past_end = u64::try_from(expected.len())
                .unwrap_or(u64::MAX)
                .saturating_add(page_size);
            prop_assert!(matches!(
                page_at(&candidates, cutoff, page_size, past_end),
                Err(RecommendationError::InvalidPagePosition)
            ));
        }

        #[test]
        fn retention_class_wire_round_trip_and_policy_ttl(
            hot_ttl in any::<u64>(),
            comp_ttl in any::<u64>(),
            hist_ttl in any::<u64>(),
        ) {
            let policy = RetentionPolicy {
                hot_intermediate_ttl: hot_ttl,
                comparison_ttl: comp_ttl,
                history_ttl: hist_ttl,
            };
            prop_assert_eq!(
                RetentionClass::parse(RetentionClass::HotIntermediate.as_str()),
                Some(RetentionClass::HotIntermediate)
            );
            prop_assert_eq!(
                RetentionClass::parse(RetentionClass::Comparison.as_str()),
                Some(RetentionClass::Comparison)
            );
            prop_assert_eq!(policy.ttl(RetentionClass::HotIntermediate), hot_ttl);
            prop_assert_eq!(policy.ttl(RetentionClass::Comparison), comp_ttl);
        }
    }
}
