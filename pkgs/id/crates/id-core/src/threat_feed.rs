//! Versioned, signed threat-list feeds: the objects, their canonical
//! encoding and their signatures (#22850, slice 1 of the protocol in
//! `doc/2026-11-05T13-36-21Z_design_threat_list_feed_protocol/`).
//!
//! A feed is advice signed by its author. This module defines what a
//! feed says and how its bytes are checked; [`crate::threat_feed_state`]
//! applies updates to a subscriber's state and makes the per-world
//! decision with the world's local lists first.
//!
//! The objects:
//!
//! - [`FeedParams`]: the genesis parameters. The feed id is the BLAKE3
//!   hash of their canonical encoding, so a feed is named by its author
//!   key and commitments, never by a URL.
//! - [`FeedHead`]: one feed version, signed. It names the delta or the
//!   snapshot that produced it by hash, and commits to the resulting entry
//!   set through `set_hash`.
//! - [`FeedDelta`] and [`FeedSnapshot`]: content-addressed batches. They
//!   carry no signature of their own; the signed head that names their
//!   hash authenticates them.
//! - [`FeedRotate`] and [`FeedRevoke`]: key rotation and feed revocation,
//!   signed by the current author key.
//!
//! Every signed object is signed over a per-kind domain string followed by
//! the object's canonical CBOR, so a signature for one kind never verifies
//! as another.

use std::collections::BTreeSet;
use std::fmt;

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use thiserror::Error;

use crate::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};
use crate::hex::hex_encode;

/// The only protocol major version this module implements.
pub const PROTOCOL_VERSION: u64 = 1;

/// Most evidence references one entry may carry.
pub const MAX_EVIDENCE: usize = 16;

/// Longest evidence reference, in bytes.
pub const MAX_EVIDENCE_LEN: usize = 512;

/// Longest feed name, in bytes.
pub const MAX_NAME_LEN: usize = 64;

/// The evidence prefix that marks an entry as a signed clear of another
/// entry (§6.3 rule c): `clear:` followed by the cleared entry id in hex.
pub const CLEAR_PREFIX: &str = "clear:";

/// Why a feed object was refused.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FeedError {
    /// The bytes are not canonical CBOR.
    #[error("feed object encoding: {0}")]
    Cbor(#[from] CborError),
    /// A field is missing, unknown or ill-typed.
    #[error("feed object field {field}: {problem}")]
    Field {
        /// The field at fault.
        field: &'static str,
        /// What was wrong with it.
        problem: &'static str,
    },
    /// A domain subject is not a valid host name.
    #[error("domain subject: {0}")]
    Domain(&'static str),
    /// An entry breaks one of the entry rules.
    #[error("entry: {0}")]
    Entry(&'static str),
    /// The genesis parameters break one of their rules.
    #[error("feed parameters: {0}")]
    Params(&'static str),
    /// The genesis asks for a protocol version newer than this one.
    #[error("feed protocol {0} is newer than this subscriber")]
    Protocol(u64),
    /// The signature does not verify against the expected key.
    #[error("bad signature")]
    Signature,
    /// The author key is not the key the subscription pinned.
    #[error("author key is not the pinned key")]
    KeyMismatch,
    /// The object names another feed.
    #[error("object belongs to another feed")]
    WrongFeed,
    /// The head is not the next one after the last applied head.
    #[error("sequence gap: expected {expected}, got {got}")]
    SeqGap {
        /// The sequence number the subscriber needs next.
        expected: u64,
        /// The sequence number it was given.
        got: u64,
    },
    /// The head's `prev` is not the last applied head.
    #[error("head does not chain from the last applied head")]
    ChainBroken,
    /// Two validly signed heads share a sequence number.
    #[error("fork at sequence {0}")]
    Fork(u64),
    /// The head's validity window is wrong.
    #[error("head window: {0}")]
    Window(&'static str),
    /// A delta or snapshot is not the one the head names.
    #[error("{0} does not match the head")]
    ObjectMismatch(&'static str),
    /// A delta removes an entry the feed does not hold.
    #[error("delta removes an entry the feed does not hold")]
    UnknownRemoval,
    /// An entry appears twice.
    #[error("duplicate entry")]
    DuplicateEntry,
    /// The entry count does not match the head.
    #[error("entry count does not match the head")]
    EntryCount,
    /// The recomputed set hash does not match the head.
    #[error("set hash does not match the head")]
    SetHash,
    /// A pack-side cap was breached.
    #[error("cap breached: {0}")]
    Cap(&'static str),
    /// The feed is frozen after a fork and waits for a pack decision.
    #[error("feed is frozen after a fork")]
    Frozen,
    /// The feed was revoked.
    #[error("feed is revoked")]
    Revoked,
    /// The head lies on a fork branch the pack did not accept.
    #[error("head is on a fork branch the pack did not accept")]
    ForkRejected,
    /// The state can only advance from a snapshot.
    #[error("the feed needs a snapshot to resume")]
    NeedsSnapshot,
    /// A rotation or fork decision does not fit the current state.
    #[error("{0}")]
    Decision(&'static str),
}

impl FeedError {
    /// Whether this refusal says the feed itself sent something invalid,
    /// which counts toward marking it suspect (§7.2). Refusals caused by
    /// the subscriber's own state (frozen, revoked, a rejected branch) or
    /// by an object of another feed do not count.
    #[must_use]
    pub const fn counts_against_feed(&self) -> bool {
        !matches!(
            self,
            Self::WrongFeed
                | Self::Frozen
                | Self::Revoked
                | Self::ForkRejected
                | Self::NeedsSnapshot
                | Self::Decision(_)
        )
    }
}

#[collapse_debuginfo(yes)]
macro_rules! hash_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub [u8; 32]);

        impl $name {
            /// The id as lower-case hex.
            #[must_use]
            pub fn to_hex(&self) -> String {
                hex_encode(&self.0)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.to_hex())
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.to_hex())
            }
        }
    };
}

hash_id!(
    /// An entry id: BLAKE3 over the entry's canonical encoding.
    EntryId
);
hash_id!(
    /// A feed id: BLAKE3 over the canonical genesis parameters.
    FeedId
);
hash_id!(
    /// A head id: BLAKE3 over the signed head's bytes, signature included.
    HeadId
);
hash_id!(
    /// The content address of a delta or a snapshot.
    ObjectHash
);

/// What a subscriber is asked to do with a subject, strongest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    /// Refuse the subject.
    Block,
    /// Hold the subject for review.
    Quarantine,
    /// Mark the subject for moderators.
    Flag,
}

impl Action {
    /// The action's strength: Block 3, Quarantine 2, Flag 1.
    #[must_use]
    pub const fn strength(self) -> u8 {
        match self {
            Self::Block => 3,
            Self::Quarantine => 2,
            Self::Flag => 1,
        }
    }

    /// The wire label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Block => "block",
            Self::Quarantine => "quarantine",
            Self::Flag => "flag",
        }
    }

    fn from_label(label: &str) -> Option<Self> {
        match label {
            "block" => Some(Self::Block),
            "quarantine" => Some(Self::Quarantine),
            "flag" => Some(Self::Flag),
            _ => None,
        }
    }
}

/// Why a subject is listed: the closed v1 vocabulary (§2.2), plus the
/// codes a newer protocol may add, which a v1 subscriber stores and
/// treats as [`Action::Flag`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reason {
    /// A scam.
    Scam,
    /// Phishing.
    Phishing,
    /// Malware.
    Malware,
    /// Spam.
    Spam,
    /// A raid.
    Raid,
    /// A known-bad content hash; hash subjects only.
    CsamHash,
    /// Impersonation.
    Impersonation,
    /// Anything else; needs evidence.
    Other,
    /// A code from a newer protocol version.
    Unknown(String),
}

impl Reason {
    /// The wire label.
    #[must_use]
    pub fn label(&self) -> &str {
        match self {
            Self::Scam => "scam",
            Self::Phishing => "phishing",
            Self::Malware => "malware",
            Self::Spam => "spam",
            Self::Raid => "raid",
            Self::CsamHash => "csam-hash",
            Self::Impersonation => "impersonation",
            Self::Other => "other",
            Self::Unknown(label) => label,
        }
    }

    fn from_label(label: &str) -> Result<Self, FeedError> {
        Ok(match label {
            "scam" => Self::Scam,
            "phishing" => Self::Phishing,
            "malware" => Self::Malware,
            "spam" => Self::Spam,
            "raid" => Self::Raid,
            "csam-hash" => Self::CsamHash,
            "impersonation" => Self::Impersonation,
            "other" => Self::Other,
            other => {
                let token = !other.is_empty()
                    && other.len() <= 32
                    && other.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                    });
                if !token {
                    return Err(bad("reason", "is not a reason token"));
                }
                Self::Unknown(other.to_owned())
            }
        })
    }

    /// Whether this is a v1 code.
    #[must_use]
    pub const fn is_known(&self) -> bool {
        !matches!(self, Self::Unknown(_))
    }
}

/// What an entry lists (§2.1).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Subject {
    /// A host name in canonical form: lower-case ASCII (punycode), no
    /// trailing dot, port or scheme.
    Domain(String),
    /// The BLAKE3 hash of exact content bytes.
    ContentHash([u8; 32]),
    /// A principal's raw Ed25519 verifying key.
    Principal([u8; 32]),
    /// A subject kind from a newer protocol: stored, never matched.
    Unknown {
        /// The kind label.
        kind: String,
        /// The raw value.
        value: Vec<u8>,
    },
}

impl Subject {
    /// A domain subject from user or feed input, canonicalized.
    ///
    /// # Errors
    ///
    /// [`FeedError::Domain`] when the input is not a host name.
    pub fn domain(raw: &str) -> Result<Self, FeedError> {
        canonical_domain(raw).map(Self::Domain)
    }

    /// The content-hash subject for some exact bytes.
    #[must_use]
    pub fn content(bytes: &[u8]) -> Self {
        Self::ContentHash(*blake3::hash(bytes).as_bytes())
    }

    /// Whether a listing of `self` (with `exact` as the entry sets it)
    /// covers `subject`. A domain listing covers its subdomains unless
    /// exact; an unknown kind covers nothing.
    #[must_use]
    pub fn covers(&self, exact: bool, subject: &Self) -> bool {
        match (self, subject) {
            (Self::Domain(listed), Self::Domain(asked)) => {
                listed == asked
                    || (!exact
                        && asked.len() > listed.len()
                        && asked.ends_with(listed.as_str())
                        && asked.as_bytes().get(asked.len() - listed.len() - 1) == Some(&b'.'))
            }
            (Self::ContentHash(listed), Self::ContentHash(asked))
            | (Self::Principal(listed), Self::Principal(asked)) => listed == asked,
            _ => false,
        }
    }

    const fn kind(&self) -> &str {
        match self {
            Self::Domain(_) => "domain",
            Self::ContentHash(_) => "content-hash",
            Self::Principal(_) => "principal",
            Self::Unknown { kind, .. } => kind.as_str(),
        }
    }

    fn to_value(&self) -> Value {
        let value = match self {
            Self::Domain(name) => Value::Text(name.clone()),
            Self::ContentHash(hash) | Self::Principal(hash) => Value::Bytes(hash.to_vec()),
            Self::Unknown { value, .. } => Value::Bytes(value.clone()),
        };
        Value::Array(vec![Value::Text(self.kind().to_owned()), value])
    }

    fn from_value(value: &Value) -> Result<Self, FeedError> {
        let Value::Array(parts) = value else {
            return Err(bad("subject", "is not an array"));
        };
        let [Value::Text(kind), value] = parts.as_slice() else {
            return Err(bad("subject", "is not a kind and a value"));
        };
        match (kind.as_str(), value) {
            ("domain", Value::Text(name)) => {
                if canonical_domain(name).as_deref() != Ok(name.as_str()) {
                    return Err(FeedError::Domain("is not in canonical form"));
                }
                Ok(Self::Domain(name.clone()))
            }
            ("content-hash", Value::Bytes(bytes)) => {
                Ok(Self::ContentHash(hash32("subject", bytes)?))
            }
            ("principal", Value::Bytes(bytes)) => Ok(Self::Principal(hash32("subject", bytes)?)),
            ("domain" | "content-hash" | "principal", _) => {
                Err(bad("subject", "has an ill-typed value"))
            }
            (other, Value::Bytes(bytes)) if !other.is_empty() && other.len() <= 32 => {
                Ok(Self::Unknown {
                    kind: other.to_owned(),
                    value: bytes.clone(),
                })
            }
            _ => Err(bad("subject", "has an unknown kind that is not bytes")),
        }
    }
}

/// Canonicalizes a host name: IDNA to ASCII, lower case, at most one
/// trailing dot removed, and no scheme, port, path or user part.
///
/// # Errors
///
/// [`FeedError::Domain`] when the input is not a host name.
pub fn canonical_domain(raw: &str) -> Result<String, FeedError> {
    let trimmed = raw.strip_suffix('.').unwrap_or(raw);
    if trimmed.is_empty() {
        return Err(FeedError::Domain("is empty"));
    }
    if trimmed
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, ':' | '/' | '@' | '\\' | '?' | '#'))
    {
        return Err(FeedError::Domain("has a scheme, port, path or user part"));
    }
    let ascii = idna::domain_to_ascii(trimmed)
        .map_err(|_error| FeedError::Domain("is not a valid IDNA name"))?;
    let ascii = ascii.to_ascii_lowercase();
    if ascii.is_empty() || ascii.len() > 253 {
        return Err(FeedError::Domain("is empty or longer than 253 bytes"));
    }
    for label in ascii.split('.') {
        let fits = !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
        if !fits {
            return Err(FeedError::Domain("has an invalid label"));
        }
    }
    Ok(ascii)
}

/// One listing (§2). Entries are immutable; a correction is a tombstone
/// plus a new add.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// What is listed.
    pub subject: Subject,
    /// What the subscriber is asked to do.
    pub action: Action,
    /// Why.
    pub reason: Reason,
    /// References backing the listing.
    pub evidence: Vec<String>,
    /// For a domain, match only the name itself and not its subdomains.
    pub exact: bool,
    /// When the entry was listed, in seconds since the Unix epoch.
    pub listed_at: u64,
    /// When the entry stops being enforced.
    pub expires_at: u64,
}

impl Entry {
    /// A signed clear (§6.3 rule c) of the entry `cleared`, for the same
    /// subject.
    #[must_use]
    pub fn clear(subject: Subject, cleared: EntryId, listed_at: u64, expires_at: u64) -> Self {
        Self {
            subject,
            action: Action::Flag,
            reason: Reason::Other,
            evidence: vec![format!("{CLEAR_PREFIX}{}", cleared.to_hex())],
            exact: false,
            listed_at,
            expires_at,
        }
    }

    /// The entry this one clears, when it is a clear.
    #[must_use]
    pub fn cleared_entry(&self) -> Option<EntryId> {
        if self.action != Action::Flag || self.reason != Reason::Other {
            return None;
        }
        let [reference] = self.evidence.as_slice() else {
            return None;
        };
        parse_hex32(reference.strip_prefix(CLEAR_PREFIX)?).map(EntryId)
    }

    /// The action a v1 subscriber enforces: the stated action, or
    /// [`Action::Flag`] for a reason code it does not know.
    #[must_use]
    pub const fn enforced_action(&self) -> Action {
        if self.reason.is_known() {
            self.action
        } else {
            Action::Flag
        }
    }

    /// Whether the entry is enforced at `now` by its own clock.
    #[must_use]
    pub const fn live_at(&self, now: u64) -> bool {
        self.listed_at <= now && now < self.expires_at
    }

    /// Checks the entry rules.
    ///
    /// # Errors
    ///
    /// [`FeedError::Entry`] naming the rule broken.
    pub fn check(&self) -> Result<(), FeedError> {
        if self.expires_at <= self.listed_at {
            return Err(FeedError::Entry("expires at or before it is listed"));
        }
        if self.evidence.len() > MAX_EVIDENCE {
            return Err(FeedError::Entry("carries too many evidence references"));
        }
        if self
            .evidence
            .iter()
            .any(|reference| reference.is_empty() || reference.len() > MAX_EVIDENCE_LEN)
        {
            return Err(FeedError::Entry(
                "has an empty or overlong evidence reference",
            ));
        }
        if self.evidence.is_empty() && (self.action != Action::Flag || self.reason == Reason::Other)
        {
            return Err(FeedError::Entry("needs evidence"));
        }
        if self.reason == Reason::CsamHash && !matches!(self.subject, Subject::ContentHash(_)) {
            return Err(FeedError::Entry(
                "csam-hash is for content-hash subjects only",
            ));
        }
        if self.exact && !matches!(self.subject, Subject::Domain(_)) {
            return Err(FeedError::Entry("exact is for domain subjects only"));
        }
        Ok(())
    }

    /// The entry as a canonical CBOR map.
    #[must_use]
    pub fn to_value(&self) -> Value {
        map(vec![
            ("subject", self.subject.to_value()),
            ("action", Value::Text(self.action.label().to_owned())),
            ("reason", Value::Text(self.reason.label().to_owned())),
            (
                "evidence",
                Value::Array(self.evidence.iter().cloned().map(Value::Text).collect()),
            ),
            ("exact", Value::Bool(self.exact)),
            ("listed_at", Value::UInt(self.listed_at)),
            ("expires_at", Value::UInt(self.expires_at)),
        ])
    }

    /// Reads and checks an entry.
    ///
    /// # Errors
    ///
    /// [`FeedError::Field`] or [`FeedError::Entry`].
    pub fn from_value(value: &Value) -> Result<Self, FeedError> {
        let fields = Fields::new(
            value,
            "entry",
            &[
                "subject",
                "action",
                "reason",
                "evidence",
                "exact",
                "listed_at",
                "expires_at",
            ],
        )?;
        let action = Action::from_label(fields.text("action")?)
            .ok_or_else(|| bad("action", "is unknown"))?;
        let evidence = fields
            .array("evidence")?
            .iter()
            .map(|reference| match reference {
                Value::Text(text) => Ok(text.clone()),
                _ => Err(bad("evidence", "holds a non-text reference")),
            })
            .collect::<Result<Vec<_>, _>>()?;
        let entry = Self {
            subject: Subject::from_value(fields.get("subject")?)?,
            action,
            reason: Reason::from_label(fields.text("reason")?)?,
            evidence,
            exact: fields.bool("exact")?,
            listed_at: fields.uint("listed_at")?,
            expires_at: fields.uint("expires_at")?,
        };
        entry.check()?;
        Ok(entry)
    }

    /// The canonical bytes.
    ///
    /// # Errors
    ///
    /// [`FeedError::Cbor`] if encoding fails.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, FeedError> {
        Ok(encode_canonical(&self.to_value())?)
    }

    /// The entry id.
    ///
    /// # Errors
    ///
    /// [`FeedError::Cbor`] if encoding fails.
    pub fn id(&self) -> Result<EntryId, FeedError> {
        Ok(EntryId(*blake3::hash(&self.canonical_bytes()?).as_bytes()))
    }
}

/// The convergence oracle (§1.2): BLAKE3 over the sorted entry ids of an
/// effective set, each prefixed by nothing and laid end to end after a
/// domain string.
///
/// Two subscribers at the same head compute the same hash.
#[must_use]
pub fn set_hash<'a>(ids: impl IntoIterator<Item = &'a EntryId>) -> [u8; 32] {
    let sorted: BTreeSet<&EntryId> = ids.into_iter().collect();
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"id/threat-feed/set/v1\0");
    for id in sorted {
        hasher.update(&id.0);
    }
    *hasher.finalize().as_bytes()
}

/// The genesis parameters that name a feed (§1.1, §3.2, §3.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedParams {
    /// The first author key.
    pub author: [u8; 32],
    /// A human-readable name.
    pub name: String,
    /// The protocol major version.
    pub protocol: u64,
    /// The longest promised interval between heads while active.
    pub cadence_seconds: u64,
    /// Silence longer than this retires the feed.
    pub retire_after_seconds: u64,
    /// The default entry lifetime the publisher uses.
    pub default_ttl_seconds: u64,
}

impl FeedParams {
    /// The feed id these parameters name.
    ///
    /// # Errors
    ///
    /// [`FeedError::Cbor`] if encoding fails.
    pub fn feed_id(&self) -> Result<FeedId, FeedError> {
        Ok(FeedId(
            *blake3::hash(&encode_canonical(&self.to_value())?).as_bytes(),
        ))
    }

    /// Checks the parameter rules.
    ///
    /// # Errors
    ///
    /// [`FeedError::Protocol`] for a newer protocol, or
    /// [`FeedError::Params`] naming the rule broken.
    pub const fn check(&self) -> Result<(), FeedError> {
        if self.protocol > PROTOCOL_VERSION {
            return Err(FeedError::Protocol(self.protocol));
        }
        if self.protocol == 0 {
            return Err(FeedError::Params("protocol is zero"));
        }
        if self.name.is_empty() || self.name.len() > MAX_NAME_LEN {
            return Err(FeedError::Params("name is empty or too long"));
        }
        if self.cadence_seconds == 0 || self.default_ttl_seconds == 0 {
            return Err(FeedError::Params(
                "cadence and default lifetime must be positive",
            ));
        }
        if self.retire_after_seconds <= self.cadence_seconds.saturating_mul(3) {
            return Err(FeedError::Params(
                "retirement must come after the stale threshold",
            ));
        }
        Ok(())
    }
}

/// One feed version (§1.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedHead {
    /// The feed.
    pub feed: FeedId,
    /// Strictly one more than the previous head's.
    pub seq: u64,
    /// The previous head's id; none at sequence 1.
    pub prev: Option<HeadId>,
    /// When the head was issued.
    pub issued_at: u64,
    /// How long the head may be served as current.
    pub expires_at: u64,
    /// The snapshot at this sequence, for a snapshot head.
    pub snapshot: Option<ObjectHash>,
    /// The delta that produced this head, for a delta head.
    pub delta: Option<ObjectHash>,
    /// Entries in the effective set at this head.
    pub entry_count: u64,
    /// [`set_hash`] of the effective set at this head.
    pub set_hash: [u8; 32],
}

/// A batch of adds and tombstones (§1.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedDelta {
    /// The feed.
    pub feed: FeedId,
    /// The head sequence this delta produces.
    pub seq: u64,
    /// Entries added.
    pub adds: Vec<Entry>,
    /// Entry ids removed.
    pub removes: Vec<EntryId>,
}

/// The full entry set at a sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedSnapshot {
    /// The feed.
    pub feed: FeedId,
    /// The head sequence the snapshot belongs to.
    pub seq: u64,
    /// Every entry in the effective set.
    pub entries: Vec<Entry>,
}

/// Hands the feed to a successor key from the next head on (§4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedRotate {
    /// The feed.
    pub feed: FeedId,
    /// The head sequence the rotation is issued at; the successor signs
    /// from `seq + 1`.
    pub seq: u64,
    /// The successor's verifying key.
    pub successor: [u8; 32],
}

/// Retires the feed from a head on (§4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedRevoke {
    /// The feed.
    pub feed: FeedId,
    /// The head sequence the revocation takes effect at.
    pub seq: u64,
}

/// A feed object with a canonical map encoding.
pub trait FeedObject: Sized {
    /// The signing domain for signed kinds; also tags unsigned kinds.
    const DOMAIN: &'static str;

    /// The object as a canonical CBOR map.
    fn to_value(&self) -> Value;

    /// Reads and checks the object.
    ///
    /// # Errors
    ///
    /// [`FeedError`] when the value is not a well-formed object.
    fn from_value(value: &Value) -> Result<Self, FeedError>;

    /// The canonical bytes.
    ///
    /// # Errors
    ///
    /// [`FeedError::Cbor`] if encoding fails.
    fn canonical_bytes(&self) -> Result<Vec<u8>, FeedError> {
        Ok(encode_canonical(&self.to_value())?)
    }

    /// Decodes canonical bytes.
    ///
    /// # Errors
    ///
    /// [`FeedError`] for non-canonical bytes or a malformed object.
    fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, FeedError> {
        Self::from_value(&decode_canonical(bytes)?)
    }

    /// The object's content address: BLAKE3 over its canonical bytes.
    ///
    /// # Errors
    ///
    /// [`FeedError::Cbor`] if encoding fails.
    fn content_hash(&self) -> Result<ObjectHash, FeedError> {
        Ok(ObjectHash(
            *blake3::hash(&self.canonical_bytes()?).as_bytes(),
        ))
    }
}

impl FeedObject for FeedParams {
    const DOMAIN: &'static str = "id/threat-feed/genesis/v1";

    fn to_value(&self) -> Value {
        map(vec![
            ("author", Value::Bytes(self.author.to_vec())),
            ("name", Value::Text(self.name.clone())),
            ("protocol", Value::UInt(self.protocol)),
            ("cadence_seconds", Value::UInt(self.cadence_seconds)),
            (
                "retire_after_seconds",
                Value::UInt(self.retire_after_seconds),
            ),
            ("default_ttl_seconds", Value::UInt(self.default_ttl_seconds)),
        ])
    }

    fn from_value(value: &Value) -> Result<Self, FeedError> {
        let fields = Fields::new(
            value,
            "genesis",
            &[
                "author",
                "name",
                "protocol",
                "cadence_seconds",
                "retire_after_seconds",
                "default_ttl_seconds",
            ],
        )?;
        let params = Self {
            author: fields.hash32("author")?,
            name: fields.text("name")?.to_owned(),
            protocol: fields.uint("protocol")?,
            cadence_seconds: fields.uint("cadence_seconds")?,
            retire_after_seconds: fields.uint("retire_after_seconds")?,
            default_ttl_seconds: fields.uint("default_ttl_seconds")?,
        };
        params.check()?;
        Ok(params)
    }
}

impl FeedObject for FeedHead {
    const DOMAIN: &'static str = "id/threat-feed/head/v1";

    fn to_value(&self) -> Value {
        map(vec![
            ("feed", Value::Bytes(self.feed.0.to_vec())),
            ("seq", Value::UInt(self.seq)),
            ("prev", optional(self.prev.map(|id| id.0))),
            ("issued_at", Value::UInt(self.issued_at)),
            ("expires_at", Value::UInt(self.expires_at)),
            ("snapshot", optional(self.snapshot.map(|hash| hash.0))),
            ("delta", optional(self.delta.map(|hash| hash.0))),
            ("entry_count", Value::UInt(self.entry_count)),
            ("set_hash", Value::Bytes(self.set_hash.to_vec())),
        ])
    }

    fn from_value(value: &Value) -> Result<Self, FeedError> {
        let fields = Fields::new(
            value,
            "head",
            &[
                "feed",
                "seq",
                "prev",
                "issued_at",
                "expires_at",
                "snapshot",
                "delta",
                "entry_count",
                "set_hash",
            ],
        )?;
        let head = Self {
            feed: FeedId(fields.hash32("feed")?),
            seq: fields.uint("seq")?,
            prev: fields.optional_hash32("prev")?.map(HeadId),
            issued_at: fields.uint("issued_at")?,
            expires_at: fields.uint("expires_at")?,
            snapshot: fields.optional_hash32("snapshot")?.map(ObjectHash),
            delta: fields.optional_hash32("delta")?.map(ObjectHash),
            entry_count: fields.uint("entry_count")?,
            set_hash: fields.hash32("set_hash")?,
        };
        if head.seq == 0 {
            return Err(bad("seq", "is zero"));
        }
        if (head.seq == 1) != head.prev.is_none() {
            return Err(bad("prev", "must be empty exactly at sequence 1"));
        }
        if head.snapshot.is_none() && head.delta.is_none() {
            return Err(bad("head", "names neither a delta nor a snapshot"));
        }
        Ok(head)
    }
}

impl FeedObject for FeedDelta {
    const DOMAIN: &'static str = "id/threat-feed/delta/v1";

    fn to_value(&self) -> Value {
        map(vec![
            ("feed", Value::Bytes(self.feed.0.to_vec())),
            ("seq", Value::UInt(self.seq)),
            (
                "adds",
                Value::Array(self.adds.iter().map(Entry::to_value).collect()),
            ),
            (
                "removes",
                Value::Array(
                    self.removes
                        .iter()
                        .map(|id| Value::Bytes(id.0.to_vec()))
                        .collect(),
                ),
            ),
        ])
    }

    fn from_value(value: &Value) -> Result<Self, FeedError> {
        let fields = Fields::new(value, "delta", &["feed", "seq", "adds", "removes"])?;
        let adds = fields
            .array("adds")?
            .iter()
            .map(Entry::from_value)
            .collect::<Result<Vec<_>, _>>()?;
        let removes = fields
            .array("removes")?
            .iter()
            .map(|id| match id {
                Value::Bytes(bytes) => hash32("removes", bytes).map(EntryId),
                _ => Err(bad("removes", "holds a non-bytes id")),
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            feed: FeedId(fields.hash32("feed")?),
            seq: fields.uint("seq")?,
            adds,
            removes,
        })
    }
}

impl FeedObject for FeedSnapshot {
    const DOMAIN: &'static str = "id/threat-feed/snapshot/v1";

    fn to_value(&self) -> Value {
        map(vec![
            ("feed", Value::Bytes(self.feed.0.to_vec())),
            ("seq", Value::UInt(self.seq)),
            (
                "entries",
                Value::Array(self.entries.iter().map(Entry::to_value).collect()),
            ),
        ])
    }

    fn from_value(value: &Value) -> Result<Self, FeedError> {
        let fields = Fields::new(value, "snapshot", &["feed", "seq", "entries"])?;
        let entries = fields
            .array("entries")?
            .iter()
            .map(Entry::from_value)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self {
            feed: FeedId(fields.hash32("feed")?),
            seq: fields.uint("seq")?,
            entries,
        })
    }
}

impl FeedObject for FeedRotate {
    const DOMAIN: &'static str = "id/threat-feed/rotate/v1";

    fn to_value(&self) -> Value {
        map(vec![
            ("feed", Value::Bytes(self.feed.0.to_vec())),
            ("seq", Value::UInt(self.seq)),
            ("successor", Value::Bytes(self.successor.to_vec())),
        ])
    }

    fn from_value(value: &Value) -> Result<Self, FeedError> {
        let fields = Fields::new(value, "rotate", &["feed", "seq", "successor"])?;
        Ok(Self {
            feed: FeedId(fields.hash32("feed")?),
            seq: fields.uint("seq")?,
            successor: fields.hash32("successor")?,
        })
    }
}

impl FeedObject for FeedRevoke {
    const DOMAIN: &'static str = "id/threat-feed/revoke/v1";

    fn to_value(&self) -> Value {
        map(vec![
            ("feed", Value::Bytes(self.feed.0.to_vec())),
            ("seq", Value::UInt(self.seq)),
        ])
    }

    fn from_value(value: &Value) -> Result<Self, FeedError> {
        let fields = Fields::new(value, "revoke", &["feed", "seq"])?;
        Ok(Self {
            feed: FeedId(fields.hash32("feed")?),
            seq: fields.uint("seq")?,
        })
    }
}

/// A feed object with its Ed25519 signature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed<T> {
    /// The signed object.
    pub body: T,
    /// The signature over the kind's domain string and the canonical body.
    pub signature: [u8; 64],
}

impl<T: FeedObject> Signed<T> {
    fn preimage(body: &T) -> Result<Vec<u8>, FeedError> {
        let mut preimage = T::DOMAIN.as_bytes().to_vec();
        preimage.push(0);
        preimage.extend(body.canonical_bytes()?);
        Ok(preimage)
    }

    /// Signs `body` with `key`.
    ///
    /// # Errors
    ///
    /// [`FeedError::Cbor`] if encoding fails.
    pub fn sign(body: T, key: &SigningKey) -> Result<Self, FeedError> {
        let signature = key.sign(&Self::preimage(&body)?).to_bytes();
        Ok(Self { body, signature })
    }

    /// Verifies the signature against `key`.
    ///
    /// # Errors
    ///
    /// [`FeedError::Signature`] when the key is invalid or the signature
    /// does not verify.
    pub fn verify(&self, key: &[u8; 32]) -> Result<(), FeedError> {
        let key = VerifyingKey::from_bytes(key).map_err(|_error| FeedError::Signature)?;
        key.verify_strict(
            &Self::preimage(&self.body)?,
            &Signature::from_bytes(&self.signature),
        )
        .map_err(|_error| FeedError::Signature)
    }

    /// The wire bytes: a canonical two-item array of body and signature.
    ///
    /// # Errors
    ///
    /// [`FeedError::Cbor`] if encoding fails.
    pub fn to_bytes(&self) -> Result<Vec<u8>, FeedError> {
        Ok(encode_canonical(&Value::Array(vec![
            self.body.to_value(),
            Value::Bytes(self.signature.to_vec()),
        ]))?)
    }

    /// Decodes wire bytes. The signature is not checked here.
    ///
    /// # Errors
    ///
    /// [`FeedError`] for non-canonical bytes or a malformed object.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, FeedError> {
        let Value::Array(parts) = decode_canonical(bytes)? else {
            return Err(bad("signed", "is not an array"));
        };
        let [body, Value::Bytes(signature)] = parts.as_slice() else {
            return Err(bad("signed", "is not a body and a signature"));
        };
        let signature = <[u8; 64]>::try_from(signature.as_slice())
            .map_err(|_error| bad("signature", "is not 64 bytes"))?;
        Ok(Self {
            body: T::from_value(body)?,
            signature,
        })
    }

    /// BLAKE3 over the wire bytes, signature included (§1).
    ///
    /// # Errors
    ///
    /// [`FeedError::Cbor`] if encoding fails.
    pub fn object_id(&self) -> Result<[u8; 32], FeedError> {
        Ok(*blake3::hash(&self.to_bytes()?).as_bytes())
    }
}

impl Signed<FeedHead> {
    /// The head id.
    ///
    /// # Errors
    ///
    /// [`FeedError::Cbor`] if encoding fails.
    pub fn id(&self) -> Result<HeadId, FeedError> {
        self.object_id().map(HeadId)
    }
}

const fn bad(field: &'static str, problem: &'static str) -> FeedError {
    FeedError::Field { field, problem }
}

fn hash32(field: &'static str, bytes: &[u8]) -> Result<[u8; 32], FeedError> {
    <[u8; 32]>::try_from(bytes).map_err(|_error| bad(field, "is not 32 bytes"))
}

fn optional(hash: Option<[u8; 32]>) -> Value {
    Value::Bytes(hash.map(|bytes| bytes.to_vec()).unwrap_or_default())
}

fn map(entries: Vec<(&str, Value)>) -> Value {
    Value::Map(
        entries
            .into_iter()
            .map(|(key, value)| (Value::Text(key.to_owned()), value))
            .collect(),
    )
}

fn parse_hex32(text: &str) -> Option<[u8; 32]> {
    let bytes = text.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut out = [0_u8; 32];
    for (slot, pair) in out.iter_mut().zip(bytes.as_chunks::<2>().0) {
        let high = hex_digit(*pair.first()?)?;
        let low = hex_digit(*pair.get(1)?)?;
        *slot = (high << 4) | low;
    }
    Some(out)
}

const fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

/// Reads a canonical map with a fixed set of text keys.
struct Fields<'a> {
    entries: &'a [(Value, Value)],
}

impl<'a> Fields<'a> {
    fn new(value: &'a Value, what: &'static str, allowed: &[&str]) -> Result<Self, FeedError> {
        let Value::Map(entries) = value else {
            return Err(bad(what, "is not a map"));
        };
        for (key, _) in entries {
            let Value::Text(name) = key else {
                return Err(bad(what, "has a non-text key"));
            };
            if !allowed.contains(&name.as_str()) {
                return Err(bad(what, "has an unknown field"));
            }
        }
        if entries.len() != allowed.len() {
            return Err(bad(what, "is missing a field"));
        }
        Ok(Self { entries })
    }

    fn get(&self, field: &'static str) -> Result<&'a Value, FeedError> {
        self.entries
            .iter()
            .find(|(key, _)| matches!(key, Value::Text(name) if name == field))
            .map(|(_, value)| value)
            .ok_or_else(|| bad(field, "is missing"))
    }

    fn uint(&self, field: &'static str) -> Result<u64, FeedError> {
        match self.get(field)? {
            Value::UInt(n) => Ok(*n),
            _ => Err(bad(field, "is not an unsigned integer")),
        }
    }

    fn text(&self, field: &'static str) -> Result<&'a str, FeedError> {
        match self.get(field)? {
            Value::Text(text) => Ok(text.as_str()),
            _ => Err(bad(field, "is not text")),
        }
    }

    fn bool(&self, field: &'static str) -> Result<bool, FeedError> {
        match self.get(field)? {
            Value::Bool(flag) => Ok(*flag),
            _ => Err(bad(field, "is not a bool")),
        }
    }

    fn array(&self, field: &'static str) -> Result<&'a [Value], FeedError> {
        match self.get(field)? {
            Value::Array(items) => Ok(items.as_slice()),
            _ => Err(bad(field, "is not an array")),
        }
    }

    fn hash32(&self, field: &'static str) -> Result<[u8; 32], FeedError> {
        match self.get(field)? {
            Value::Bytes(bytes) => hash32(field, bytes),
            _ => Err(bad(field, "is not bytes")),
        }
    }

    fn optional_hash32(&self, field: &'static str) -> Result<Option<[u8; 32]>, FeedError> {
        match self.get(field)? {
            Value::Bytes(bytes) if bytes.is_empty() => Ok(None),
            Value::Bytes(bytes) => hash32(field, bytes).map(Some),
            _ => Err(bad(field, "is not bytes")),
        }
    }
}
