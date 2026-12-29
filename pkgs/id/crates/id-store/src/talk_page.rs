//! Talk-page posts and the per-object changelog (slice 1 of #5834, #14274).
//!
//! The records follow the design record in
//! `doc/2026-11-23T21-10-00Z_design_id5834_talk_page_changelog/`:
//!
//! - a [`TalkPost`] is an immutable, author-signed record whose post id is
//!   the content hash of its canonical record. Version 2 commits to the
//!   body with a domain-separated, salted commitment; its salt and bytes are
//!   sidecar material, not part of the signed record. Version 1 bare-hash
//!   records remain readable. The server's receipt time travels beside it in
//!   a [`ReceivedPost`], outside the post id, so an author can name a post
//!   before it reaches a server;
//! - a [`ChangelogEntry`] is an append-only, hash-chained record per
//!   object. Exactly one actor signs each entry ([`SignedEntry`]); the
//!   server then stamps its receipt time, and the entry hash covers the
//!   signed fields, the signature and that receipt time. The next entry's
//!   `prev_hash` names that hash, so changing any byte of an earlier entry,
//!   receipt time included, breaks the chain. Like a post body, the summary
//!   is committed to by its hash and carried beside the record.
//!
//! Nothing here mutates a record: every accessor is read-only, and a
//! changed byte changes the record's identity. The one removal is
//! redaction (slice 3, #14276): a `redact` changelog entry, itself signed
//! and chained, names a post or entry and a [`RedactionReason`]. The
//! redacted body or summary may then be dropped from storage while its
//! signed hash, its author and the chain stay intact, and readers render a
//! [`Tombstone`] showing that something was there, by whom, when it was
//! removed, by whom and why. [`verify_chain`] replays one
//! object's changelog from its first entry or from any retained
//! [`Checkpoint`] and reports the first gap, broken link, foreign entry or
//! bad signature it meets; [`verify_chain_bytes`] does the same for stored
//! canonical bytes.
//!
//! A multiplayer session ends with one `session` entry (slice 4, #14272)
//! naming the run of merge-layer operations it covered as an
//! [`OpLogRange`]; the operations themselves never enter the changelog.

use std::fmt;

use ed25519_dalek::{Signature, Signer as _, SigningKey, VerifyingKey};
use id_core::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};
use id_core::id_shape::{ContentId, DIGEST_BYTES, HashProfile, IdShapeError};
use rand::RngExt as _;

/// Legacy signing domain for version-1 talk-page posts.
pub const TALK_POST_DOMAIN: &str = "id.talk-post/v1";
/// Signing domain for salted-commitment version-2 talk-page posts.
pub const TALK_POST_DOMAIN_V2: &str = "id.talk-post/v2";
/// Event kind that carries one post, as its canonical bytes, in the event
/// store (slice 2, #14270). The event is content: its signer is the post's
/// author, and a group-scoped object's posts carry the object's group.
pub const TALK_POST_KIND: &str = "talk.post.v1";
/// Legacy signing domain for version-1 changelog entries.
pub const CHANGELOG_ENTRY_DOMAIN: &str = "id.changelog-entry/v1";
/// Signing domain for salted-commitment version-2 changelog entries.
pub const CHANGELOG_ENTRY_DOMAIN_V2: &str = "id.changelog-entry/v2";
/// Record version written by this module.
pub const RECORD_VERSION: u64 = 2;
/// Version number of the legacy bare-hash talk records.
pub const LEGACY_RECORD_VERSION: u64 = 1;
/// Domain separator used before a body's salt and bytes.
pub const BODY_COMMITMENT_DOMAIN: &[u8] = b"id.talk-body-commitment/v1\x00";
/// Maximum byte length of an object id.
pub const MAX_OBJECT_ID_BYTES: usize = 128;
/// Maximum byte length of a post body.
pub const MAX_BODY_BYTES: usize = 64 * 1024;
/// Maximum byte length of a changelog summary.
pub const MAX_SUMMARY_BYTES: usize = 1024;
/// Maximum number of references one changelog entry may carry.
pub const MAX_REFS: usize = 64;

/// The hash profile post ids and entry hashes are computed under.
const HASH_PROFILE: HashProfile = HashProfile::RawBlake3_256;

/// Why a record was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TalkPageError {
    /// A field violates the record contract.
    Invalid(&'static str),
    /// Canonical record encoding or decoding failed.
    Cbor(CborError),
    /// A content identity failed to compute.
    Id(IdShapeError),
    /// The signer key bytes are not a valid Ed25519 public key.
    BadKey,
    /// The signature does not verify.
    BadSignature,
}

impl fmt::Display for TalkPageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(problem) => f.write_str(problem),
            Self::Cbor(error) => write!(f, "record encoding: {error}"),
            Self::Id(error) => write!(f, "record identity: {error}"),
            Self::BadKey => f.write_str("signer key is invalid"),
            Self::BadSignature => f.write_str("signature is invalid"),
        }
    }
}

impl std::error::Error for TalkPageError {}

impl From<CborError> for TalkPageError {
    fn from(error: CborError) -> Self {
        Self::Cbor(error)
    }
}

impl From<IdShapeError> for TalkPageError {
    fn from(error: IdShapeError) -> Self {
        Self::Id(error)
    }
}

/// The fields an author chooses for a new post.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostDraft {
    /// The object whose talk page this post belongs to.
    pub object_id: Vec<u8>,
    /// The post this one replies to, if any.
    pub parent_post_id: Option<ContentId>,
    /// An earlier post by the same author that this one supersedes.
    pub supersedes: Option<ContentId>,
    /// The author's clock, in milliseconds since the Unix epoch.
    pub authored_at: u64,
    /// The post text.
    pub body: String,
}

/// Salt and bytes kept beside a signed body commitment, never inside the
/// signed or chained record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BodyMaterial {
    body: String,
    salt: [u8; 32],
}

impl BodyMaterial {
    /// Create body material with a fresh cryptographic 32-byte salt.
    pub fn new(body: impl Into<String>) -> Result<Self, TalkPageError> {
        let body = body.into();
        validate_body(&body, MAX_BODY_BYTES)?;
        let mut salt = [0; 32];
        rand::rng().fill(&mut salt);
        Ok(Self { body, salt })
    }

    /// Reconstruct body material read from its separate store.
    pub fn from_parts(body: String, salt: [u8; 32]) -> Result<Self, TalkPageError> {
        validate_body(&body, MAX_BODY_BYTES)?;
        Ok(Self { body, salt })
    }

    /// The body bytes as UTF-8 text.
    pub fn body(&self) -> &str {
        &self.body
    }

    /// The per-body salt. Callers must keep it with the body, outside the
    /// immutable signed/chained record, and erase both together.
    pub const fn salt(&self) -> &[u8; 32] {
        &self.salt
    }

    /// The domain-separated commitment for this body's salt and bytes.
    pub fn commitment(&self) -> Result<ContentId, TalkPageError> {
        body_commitment(&self.salt, self.body.as_bytes())
    }

    /// Canonical sidecar bytes for separate body-material storage.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, TalkPageError> {
        Ok(encode_canonical(&Value::Map(vec![
            (text("body"), text(&self.body)),
            (text("salt"), Value::Bytes(self.salt.to_vec())),
        ]))?)
    }

    /// Decode canonical sidecar bytes from separate body-material storage.
    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, TalkPageError> {
        let value = decode_canonical(bytes)?;
        let fields = Fields::of(&value, &["body", "salt"])?;
        let salt = fields.array("salt")?;
        Self::from_parts(fields.text("body")?.to_owned(), salt)
    }
}

/// One immutable, author-signed talk-page post.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TalkPost {
    object_id: Vec<u8>,
    parent_post_id: Option<ContentId>,
    supersedes: Option<ContentId>,
    author: [u8; 32],
    authored_at: u64,
    record_version: u64,
    body_commitment: ContentId,
    body: Option<String>,
    body_salt: Option<[u8; 32]>,
    signature: [u8; 64],
}

impl TalkPost {
    /// Sign a post. The signing key is the post's author.
    pub fn sign(draft: PostDraft, key: &SigningKey) -> Result<Self, TalkPageError> {
        let material = BodyMaterial::new(draft.body)?;
        let mut post = Self {
            object_id: draft.object_id,
            parent_post_id: draft.parent_post_id,
            supersedes: draft.supersedes,
            author: key.verifying_key().to_bytes(),
            authored_at: draft.authored_at,
            record_version: RECORD_VERSION,
            body_commitment: material.commitment()?,
            body: Some(material.body),
            body_salt: Some(material.salt),
            signature: [0; 64],
        };
        post.validate()?;
        post.signature = key
            .sign(&preimage(
                post.signing_domain(),
                &encode_canonical(&post.unsigned_value())?,
            ))
            .to_bytes();
        Ok(post)
    }

    /// Validate every field and verify the author's signature.
    pub fn verify(&self) -> Result<(), TalkPageError> {
        self.validate()?;
        let key = VerifyingKey::from_bytes(&self.author)
            .ok()
            .ok_or(TalkPageError::BadKey)?;
        key.verify_strict(
            &preimage(
                self.signing_domain(),
                &encode_canonical(&self.unsigned_value())?,
            ),
            &Signature::from_bytes(&self.signature),
        )
        .ok()
        .ok_or(TalkPageError::BadSignature)
    }

    /// The post id: the content hash of [`Self::record_bytes`].
    pub fn post_id(&self) -> Result<ContentId, TalkPageError> {
        Ok(ContentId::of_bytes(HASH_PROFILE, &self.record_bytes()?)?)
    }

    /// The canonical signed record: every signed field (the body by its
    /// versioned commitment) plus the signature. The post id is its content
    /// hash; body bytes and salt are not included.
    pub fn record_bytes(&self) -> Result<Vec<u8>, TalkPageError> {
        Ok(encode_canonical(&Value::Map(self.record_entries()))?)
    }

    /// Canonical storage bytes: the signed record plus body material beside
    /// it. Event payloads should use [`Self::record_bytes`] and store material
    /// separately by commitment.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, TalkPageError> {
        let mut entries = self.record_entries();
        entries.push((text("body"), self.body.as_deref().map_or(Value::Null, text)));
        if self.record_version >= RECORD_VERSION {
            entries.push((
                text("body_salt"),
                self.body_salt
                    .map_or(Value::Null, |salt| Value::Bytes(salt.to_vec())),
            ));
        }
        Ok(encode_canonical(&Value::Map(entries))?)
    }

    /// Decode canonical bytes and verify the result.
    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, TalkPageError> {
        let value = decode_canonical(bytes)?;
        let fields = Fields::of(
            &value,
            &[
                "author",
                "authored_at",
                "body",
                "body_commitment",
                "body_hash",
                "body_salt",
                "object_id",
                "parent_post_id",
                "signature",
                "supersedes",
                "v",
            ],
        )?;
        let record_version = fields.version()?;
        fields.reject_fields(if record_version == LEGACY_RECORD_VERSION {
            &["body_commitment", "body_salt"]
        } else {
            &["body_hash"]
        })?;
        if record_version == LEGACY_RECORD_VERSION {
            fields.get("body")?;
        }
        let body_commitment = match record_version {
            LEGACY_RECORD_VERSION => id_from(fields.get("body_hash")?)?,
            RECORD_VERSION => id_from(fields.get("body_commitment")?)?,
            _ => return Err(TalkPageError::Invalid("unsupported record version")),
        };
        let post = Self {
            object_id: fields.bytes("object_id")?.to_vec(),
            parent_post_id: optional_id(fields.get("parent_post_id")?)?,
            supersedes: optional_id(fields.get("supersedes")?)?,
            author: fields.array("author")?,
            authored_at: fields.uint("authored_at")?,
            record_version,
            body_commitment,
            body: fields.optional_text("body")?,
            body_salt: if record_version == RECORD_VERSION {
                fields.optional_array("body_salt")?
            } else {
                None
            },
            signature: fields.array("signature")?,
        };
        post.verify()?;
        Ok(post)
    }

    /// Check that this post may supersede `earlier`: it names `earlier`,
    /// and both are by the same author on the same object.
    pub fn check_supersedes(&self, earlier: &Self) -> Result<(), TalkPageError> {
        if self.supersedes != Some(earlier.post_id()?) {
            return Err(TalkPageError::Invalid(
                "post does not name the post it supersedes",
            ));
        }
        if self.author != earlier.author || self.object_id != earlier.object_id {
            return Err(TalkPageError::Invalid(
                "a post may only supersede its own author's post on the same object",
            ));
        }
        Ok(())
    }

    /// The object whose talk page this post belongs to.
    pub fn object_id(&self) -> &[u8] {
        &self.object_id
    }

    /// The post this one replies to, if any.
    pub const fn parent_post_id(&self) -> Option<ContentId> {
        self.parent_post_id
    }

    /// The earlier post this one supersedes, if any.
    pub const fn supersedes(&self) -> Option<ContentId> {
        self.supersedes
    }

    /// The author's public key bytes.
    pub const fn author(&self) -> &[u8; 32] {
        &self.author
    }

    /// The author's clock, in milliseconds since the Unix epoch.
    pub const fn authored_at(&self) -> u64 {
        self.authored_at
    }

    /// The post text, or `None` where it was redacted or not hydrated.
    pub fn body(&self) -> Option<&str> {
        self.body.as_deref()
    }

    /// The versioned commitment to the post text, kept after redaction.
    pub const fn body_commitment(&self) -> ContentId {
        self.body_commitment
    }

    /// Compatibility alias for callers that used the v1 bare-hash name.
    pub const fn body_hash(&self) -> ContentId {
        self.body_commitment
    }

    /// Body and salt sidecar, if this v2 post is hydrated. Legacy posts have
    /// no salted material and return `None`.
    pub fn body_material(&self) -> Result<Option<BodyMaterial>, TalkPageError> {
        if self.record_version == LEGACY_RECORD_VERSION {
            return Ok(None);
        }
        match (&self.body, self.body_salt) {
            (Some(body), Some(salt)) => Ok(Some(BodyMaterial::from_parts(body.clone(), salt)?)),
            (None, None) => Ok(None),
            _ => Err(TalkPageError::Invalid(
                "body bytes and salt must be present or absent together",
            )),
        }
    }

    /// Hydrate a v2 post from the separate commitment-keyed body store.
    pub fn attach_body_material(&mut self, material: BodyMaterial) -> Result<(), TalkPageError> {
        if self.record_version != RECORD_VERSION {
            return Err(TalkPageError::Invalid(
                "legacy posts do not use salted body material",
            ));
        }
        if material.commitment()? != self.body_commitment {
            return Err(TalkPageError::Invalid(
                "body material does not match its signed commitment",
            ));
        }
        self.body = Some(material.body);
        self.body_salt = Some(material.salt);
        Ok(())
    }

    /// Stamp the server's receipt time beside this post.
    pub const fn receive(self, received_at: u64) -> ReceivedPost {
        ReceivedPost {
            post: self,
            received_at,
        }
    }

    fn validate(&self) -> Result<(), TalkPageError> {
        checked_object_id(&self.object_id)?;
        if let Some(body) = &self.body {
            if body.is_empty() || body.len() > MAX_BODY_BYTES {
                return Err(TalkPageError::Invalid(
                    "post body must be non-empty and within the size limit",
                ));
            }
            let expected = match self.record_version {
                LEGACY_RECORD_VERSION => {
                    ContentId::of_bytes(self.body_commitment.profile(), body.as_bytes())?
                }
                RECORD_VERSION => body_commitment(
                    self.body_salt
                        .as_ref()
                        .ok_or(TalkPageError::Invalid("post body has no commitment salt"))?,
                    body.as_bytes(),
                )?,
                _ => return Err(TalkPageError::Invalid("unsupported record version")),
            };
            if expected != self.body_commitment {
                return Err(TalkPageError::Invalid(
                    "post body does not match its signed hash",
                ));
            }
        }
        if !matches!(self.record_version, LEGACY_RECORD_VERSION | RECORD_VERSION) {
            return Err(TalkPageError::Invalid("unsupported record version"));
        }
        if self.record_version == RECORD_VERSION && self.body_commitment.profile() != HASH_PROFILE {
            return Err(TalkPageError::Invalid(
                "unsupported body commitment profile",
            ));
        }
        if self.body.is_none() && self.body_salt.is_some() {
            return Err(TalkPageError::Invalid(
                "absent body must not retain its salt",
            ));
        }
        if self.supersedes.is_some() && self.supersedes == self.parent_post_id {
            return Err(TalkPageError::Invalid(
                "a post cannot reply to the post it supersedes",
            ));
        }
        Ok(())
    }

    fn signing_domain(&self) -> &'static str {
        if self.record_version == LEGACY_RECORD_VERSION {
            TALK_POST_DOMAIN
        } else {
            TALK_POST_DOMAIN_V2
        }
    }

    fn unsigned_entries(&self) -> Vec<(Value, Value)> {
        vec![
            (text("author"), Value::Bytes(self.author.to_vec())),
            (text("authored_at"), Value::UInt(self.authored_at)),
            (
                text(if self.record_version == LEGACY_RECORD_VERSION {
                    "body_hash"
                } else {
                    "body_commitment"
                }),
                id_value(&self.body_commitment),
            ),
            (text("object_id"), Value::Bytes(self.object_id.clone())),
            (
                text("parent_post_id"),
                optional_id_value(self.parent_post_id.as_ref()),
            ),
            (
                text("supersedes"),
                optional_id_value(self.supersedes.as_ref()),
            ),
            (text("v"), Value::UInt(self.record_version)),
        ]
    }

    fn unsigned_value(&self) -> Value {
        Value::Map(self.unsigned_entries())
    }

    fn record_entries(&self) -> Vec<(Value, Value)> {
        let mut entries = self.unsigned_entries();
        entries.push((text("signature"), Value::Bytes(self.signature.to_vec())));
        entries
    }
}

/// A post plus the time a server received it. Together with the author's
/// clock this is the record's `created_at`; the receipt time is not part
/// of the post id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceivedPost {
    post: TalkPost,
    received_at: u64,
}

impl ReceivedPost {
    /// The signed post.
    pub const fn post(&self) -> &TalkPost {
        &self.post
    }

    /// The server's receipt time, in milliseconds since the Unix epoch.
    pub const fn received_at(&self) -> u64 {
        self.received_at
    }
}

/// What a changelog entry records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ChangeKind {
    /// The object's content changed.
    Edit,
    /// A fork of the object was made.
    Fork,
    /// A mark (flag, label or status) was set.
    Mark,
    /// A merge was proposed.
    MergeProposal,
    /// A merge was carried out.
    Merge,
    /// A change was approved.
    Approval,
    /// A change was rejected.
    Reject,
    /// An editing session was recorded.
    Session,
    /// Content was redacted.
    Redact,
}

impl ChangeKind {
    /// Every kind, in declaration order.
    pub const ALL: [Self; 9] = [
        Self::Edit,
        Self::Fork,
        Self::Mark,
        Self::MergeProposal,
        Self::Merge,
        Self::Approval,
        Self::Reject,
        Self::Session,
        Self::Redact,
    ];

    /// The kind's wire token.
    pub const fn token(self) -> &'static str {
        match self {
            Self::Edit => "edit",
            Self::Fork => "fork",
            Self::Mark => "mark",
            Self::MergeProposal => "merge_proposal",
            Self::Merge => "merge",
            Self::Approval => "approval",
            Self::Reject => "reject",
            Self::Session => "session",
            Self::Redact => "redact",
        }
    }

    /// Parse a wire token.
    pub fn from_token(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.token() == token)
    }
}

/// One reference a changelog entry carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntryRef {
    /// A record named by its content hash (a post, a revision, a proposal).
    Content(ContentId),
    /// The user a proxy acts for. The proxy is the entry's actor and signs
    /// it; this names who it acted on behalf of.
    OnBehalfOf([u8; 32]),
    /// What a `redact` entry removes and why. A `redact` entry carries
    /// exactly one; no other kind carries any.
    Redacts(Redaction),
    /// The span of the merge layer's own log a multiplayer session
    /// covered (slice 4, #14272). Only a `session` entry carries one,
    /// and at most one: the changelog records that a session happened
    /// and which operations it spans, never the operations themselves.
    OpLog(OpLogRange),
}

/// The run of merge-layer operations one multiplayer session covers
/// (slice 4, #14272): the first and last operation it produced, by
/// their IDs in the merge layer's own log, and how many it produced.
/// The IDs live in that log's namespace, not in the changelog's
/// content-hash namespace, so they travel as raw 32-byte IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OpLogRange {
    /// The ID of the session's first operation.
    pub first: [u8; 32],
    /// The ID of the session's last operation.
    pub last: [u8; 32],
    /// How many operations the session produced, at least one.
    pub count: u64,
}

impl OpLogRange {
    /// The range a session that produced one operation covers.
    #[must_use]
    pub const fn single(op: [u8; 32]) -> Self {
        Self {
            first: op,
            last: op,
            count: 1,
        }
    }

    /// The range extended by the session's next operation.
    #[must_use]
    pub const fn extended(self, op: [u8; 32]) -> Self {
        Self {
            first: self.first,
            last: op,
            count: self.count.saturating_add(1),
        }
    }

    fn validate(&self) -> Result<(), TalkPageError> {
        if self.count == 0 {
            return Err(TalkPageError::Invalid(
                "an op-log range covers at least one operation",
            ));
        }
        if self.count == 1 && self.first != self.last {
            return Err(TalkPageError::Invalid(
                "a one-operation op-log range starts and ends at that operation",
            ));
        }
        Ok(())
    }
}

impl EntryRef {
    fn value(&self) -> Value {
        match self {
            Self::Content(id) => Value::Map(vec![(text("content"), id_value(id))]),
            Self::OnBehalfOf(user) => {
                Value::Map(vec![(text("on_behalf_of"), Value::Bytes(user.to_vec()))])
            }
            Self::Redacts(redaction) => {
                let (kind, target) = match redaction.target {
                    RedactionTarget::Post(id) => ("post", id),
                    RedactionTarget::Entry(id) => ("entry", id),
                };
                Value::Map(vec![(
                    text("redacts"),
                    Value::Map(vec![
                        (text("kind"), text(kind)),
                        (text("reason"), text(redaction.reason.token())),
                        (text("target"), id_value(&target)),
                    ]),
                )])
            }
            Self::OpLog(range) => Value::Map(vec![(
                text("op_log"),
                Value::Map(vec![
                    (text("count"), Value::UInt(range.count)),
                    (text("first"), Value::Bytes(range.first.to_vec())),
                    (text("last"), Value::Bytes(range.last.to_vec())),
                ]),
            )]),
        }
    }

    fn from_value(value: &Value) -> Result<Self, TalkPageError> {
        let Value::Map(entries) = value else {
            return Err(TalkPageError::Invalid("a reference must be a map"));
        };
        match entries.as_slice() {
            [(Value::Text(key), id)] if key == "content" => Ok(Self::Content(id_from(id)?)),
            [(Value::Text(key), Value::Bytes(user))] if key == "on_behalf_of" => {
                Ok(Self::OnBehalfOf(key_bytes(user)?))
            }
            [(Value::Text(key), redaction)] if key == "redacts" => {
                let fields = Fields::of(redaction, &["kind", "reason", "target"])?;
                let target = id_from(fields.get("target")?)?;
                let target = match fields.text("kind")? {
                    "post" => RedactionTarget::Post(target),
                    "entry" => RedactionTarget::Entry(target),
                    _ => return Err(TalkPageError::Invalid("unknown redaction target kind")),
                };
                let reason = RedactionReason::from_token(fields.text("reason")?)
                    .ok_or(TalkPageError::Invalid("unknown redaction reason"))?;
                Ok(Self::Redacts(Redaction { target, reason }))
            }
            [(Value::Text(key), range)] if key == "op_log" => {
                let fields = Fields::of(range, &["count", "first", "last"])?;
                Ok(Self::OpLog(OpLogRange {
                    first: fields.array("first")?,
                    last: fields.array("last")?,
                    count: fields.uint("count")?,
                }))
            }
            _ => Err(TalkPageError::Invalid("unknown reference shape")),
        }
    }
}

/// The fields an actor chooses for a new changelog entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryDraft {
    /// Position in the object's chain, from 0.
    pub seq: u64,
    /// The object this entry belongs to.
    pub object_id: Vec<u8>,
    /// Hash of the previous entry; `None` exactly at `seq` 0.
    pub prev_hash: Option<ContentId>,
    /// What the entry records.
    pub kind: ChangeKind,
    /// The actor's clock, in milliseconds since the Unix epoch.
    pub authored_at: u64,
    /// Records the entry refers to.
    pub refs: Vec<EntryRef>,
    /// An optional one-line summary.
    pub summary: Option<String>,
}

impl EntryDraft {
    /// The first entry of an object's chain.
    pub const fn genesis(object_id: Vec<u8>, kind: ChangeKind, authored_at: u64) -> Self {
        Self {
            seq: 0,
            object_id,
            prev_hash: None,
            kind,
            authored_at,
            refs: Vec::new(),
            summary: None,
        }
    }

    /// The entry that follows `previous` in the same object's chain.
    pub fn after(
        previous: &ChangelogEntry,
        kind: ChangeKind,
        authored_at: u64,
    ) -> Result<Self, TalkPageError> {
        let seq = previous
            .signed
            .seq
            .checked_add(1)
            .ok_or(TalkPageError::Invalid("changelog sequence overflow"))?;
        Ok(Self {
            seq,
            object_id: previous.signed.object_id.clone(),
            prev_hash: Some(previous.entry_hash()?),
            kind,
            authored_at,
            refs: Vec::new(),
            summary: None,
        })
    }

    /// Replace the entry's references.
    #[must_use]
    pub fn with_refs(mut self, refs: Vec<EntryRef>) -> Self {
        self.refs = refs;
        self
    }

    /// Add the redaction a `redact` entry carries.
    #[must_use]
    pub fn with_redaction(mut self, redaction: Redaction) -> Self {
        self.refs.push(EntryRef::Redacts(redaction));
        self
    }

    /// Add the op-log range a `session` entry covers (slice 4, #14272).
    #[must_use]
    pub fn with_op_log(mut self, range: OpLogRange) -> Self {
        self.refs.push(EntryRef::OpLog(range));
        self
    }

    /// Set the entry's summary.
    #[must_use]
    pub fn with_summary(mut self, summary: impl Into<String>) -> Self {
        self.summary = Some(summary.into());
        self
    }
}

/// A changelog entry as its one actor signed it, before a server stamps
/// its receipt time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedEntry {
    seq: u64,
    object_id: Vec<u8>,
    prev_hash: Option<ContentId>,
    kind: ChangeKind,
    actor: [u8; 32],
    authored_at: u64,
    refs: Vec<EntryRef>,
    record_version: u64,
    summary_hash: Option<ContentId>,
    summary: Option<String>,
    summary_salt: Option<[u8; 32]>,
    signature: [u8; 64],
}

impl SignedEntry {
    /// Sign an entry. The signing key is the entry's one actor.
    pub fn sign(draft: EntryDraft, key: &SigningKey) -> Result<Self, TalkPageError> {
        let material = draft.summary.clone().map(BodyMaterial::new).transpose()?;
        let mut entry = Self {
            seq: draft.seq,
            object_id: draft.object_id,
            prev_hash: draft.prev_hash,
            kind: draft.kind,
            actor: key.verifying_key().to_bytes(),
            authored_at: draft.authored_at,
            refs: draft.refs,
            record_version: RECORD_VERSION,
            summary_hash: material
                .as_ref()
                .map(BodyMaterial::commitment)
                .transpose()?,
            summary_salt: material.as_ref().map(|material| material.salt),
            summary: draft.summary,
            signature: [0; 64],
        };
        entry.validate()?;
        entry.signature = key
            .sign(&preimage(
                entry.signing_domain(),
                &encode_canonical(&Value::Map(entry.unsigned_entries()))?,
            ))
            .to_bytes();
        Ok(entry)
    }

    /// Validate every field and verify the actor's signature.
    pub fn verify(&self) -> Result<(), TalkPageError> {
        self.validate()?;
        let key = VerifyingKey::from_bytes(&self.actor)
            .ok()
            .ok_or(TalkPageError::BadKey)?;
        key.verify_strict(
            &preimage(
                self.signing_domain(),
                &encode_canonical(&Value::Map(self.unsigned_entries()))?,
            ),
            &Signature::from_bytes(&self.signature),
        )
        .ok()
        .ok_or(TalkPageError::BadSignature)
    }

    /// Stamp the server's receipt time, completing the entry.
    pub const fn receive(self, received_at: u64) -> ChangelogEntry {
        ChangelogEntry {
            signed: self,
            received_at,
        }
    }

    /// Position in the object's chain, from 0.
    pub const fn seq(&self) -> u64 {
        self.seq
    }

    /// The object this entry belongs to.
    pub fn object_id(&self) -> &[u8] {
        &self.object_id
    }

    /// Hash of the previous entry; `None` exactly at `seq` 0.
    pub const fn prev_hash(&self) -> Option<ContentId> {
        self.prev_hash
    }

    /// What the entry records.
    pub const fn kind(&self) -> ChangeKind {
        self.kind
    }

    /// The one actor who signed the entry.
    pub const fn actor(&self) -> &[u8; 32] {
        &self.actor
    }

    /// The actor's clock, in milliseconds since the Unix epoch.
    pub const fn authored_at(&self) -> u64 {
        self.authored_at
    }

    /// Records the entry refers to.
    pub fn refs(&self) -> &[EntryRef] {
        &self.refs
    }

    /// The user a proxy actor acted for, if the entry names one.
    pub fn on_behalf_of(&self) -> Option<&[u8; 32]> {
        self.refs.iter().find_map(|reference| match reference {
            EntryRef::OnBehalfOf(user) => Some(user),
            EntryRef::Content(_) | EntryRef::Redacts(_) | EntryRef::OpLog(_) => None,
        })
    }

    /// What this entry redacts, if it is a `redact` entry.
    pub fn redaction(&self) -> Option<Redaction> {
        self.refs.iter().find_map(|reference| match reference {
            EntryRef::Redacts(redaction) => Some(*redaction),
            EntryRef::Content(_) | EntryRef::OnBehalfOf(_) | EntryRef::OpLog(_) => None,
        })
    }

    /// The op-log range a `session` entry covers, if it names one.
    pub fn op_log(&self) -> Option<OpLogRange> {
        self.refs.iter().find_map(|reference| match reference {
            EntryRef::OpLog(range) => Some(*range),
            EntryRef::Content(_) | EntryRef::OnBehalfOf(_) | EntryRef::Redacts(_) => None,
        })
    }

    /// The optional one-line summary, or `None` where it was redacted.
    pub fn summary(&self) -> Option<&str> {
        self.summary.as_deref()
    }

    /// The signed-record version, including legacy v1 records.
    pub const fn record_version(&self) -> u64 {
        self.record_version
    }

    /// The signed versioned commitment of the summary, kept after redaction.
    pub const fn summary_hash(&self) -> Option<ContentId> {
        self.summary_hash
    }

    /// Summary material to store separately by its commitment. Legacy
    /// entries have no salted material and return `None`.
    pub fn summary_material(&self) -> Result<Option<BodyMaterial>, TalkPageError> {
        if self.record_version == LEGACY_RECORD_VERSION {
            return Ok(None);
        }
        match (&self.summary, self.summary_salt) {
            (Some(body), Some(salt)) => Ok(Some(BodyMaterial::from_parts(body.clone(), salt)?)),
            (None, None) => Ok(None),
            _ => Err(TalkPageError::Invalid(
                "summary bytes and salt must be present or absent together",
            )),
        }
    }

    /// Hydrate summary bytes and salt from sidecar material while retaining
    /// the signed commitment and entry hash.
    pub fn attach_summary_material(&mut self, material: BodyMaterial) -> Result<(), TalkPageError> {
        if self.record_version != RECORD_VERSION {
            return Err(TalkPageError::Invalid(
                "legacy changelog summaries do not use salted material",
            ));
        }
        let expected = self
            .summary_hash
            .ok_or(TalkPageError::Invalid("summary has no signed commitment"))?;
        if material.commitment()? != expected {
            return Err(TalkPageError::Invalid(
                "summary material does not match its signed commitment",
            ));
        }
        self.summary = Some(material.body);
        self.summary_salt = Some(material.salt);
        self.verify()
    }

    /// Hydrate an unchanged v1 summary from separate legacy material bytes.
    pub fn attach_legacy_summary(&mut self, summary: String) -> Result<(), TalkPageError> {
        if self.record_version != LEGACY_RECORD_VERSION {
            return Err(TalkPageError::Invalid(
                "salted changelog summaries require body material",
            ));
        }
        self.summary = Some(summary);
        self.verify()
    }

    fn validate(&self) -> Result<(), TalkPageError> {
        checked_object_id(&self.object_id)?;
        if (self.seq == 0) != self.prev_hash.is_none() {
            return Err(TalkPageError::Invalid(
                "only the first entry of a chain has no previous hash",
            ));
        }
        if self.refs.len() > MAX_REFS {
            return Err(TalkPageError::Invalid("too many references"));
        }
        let proxies = self
            .refs
            .iter()
            .filter(|reference| matches!(reference, EntryRef::OnBehalfOf(_)))
            .count();
        if proxies > 1 {
            return Err(TalkPageError::Invalid(
                "an entry has one actor and names at most one user it acts for",
            ));
        }
        let redactions = self
            .refs
            .iter()
            .filter(|reference| matches!(reference, EntryRef::Redacts(_)))
            .count();
        if redactions != usize::from(self.kind == ChangeKind::Redact) {
            return Err(TalkPageError::Invalid(
                "a redact entry names exactly one redaction and no other entry names any",
            ));
        }
        let mut op_logs = 0_usize;
        for reference in &self.refs {
            if let EntryRef::OpLog(range) = reference {
                range.validate()?;
                op_logs = op_logs.saturating_add(1);
            }
        }
        if op_logs > usize::from(self.kind == ChangeKind::Session) {
            return Err(TalkPageError::Invalid(
                "only a session entry names an op-log range, and at most one",
            ));
        }
        if self.on_behalf_of() == Some(&self.actor) {
            return Err(TalkPageError::Invalid(
                "an actor cannot act on behalf of itself",
            ));
        }
        if !matches!(self.record_version, LEGACY_RECORD_VERSION | RECORD_VERSION) {
            return Err(TalkPageError::Invalid("unsupported record version"));
        }
        if self.summary.is_none() && self.summary_salt.is_some() {
            return Err(TalkPageError::Invalid(
                "absent summary must not retain its salt",
            ));
        }
        if self.record_version == RECORD_VERSION
            && self
                .summary_hash
                .is_some_and(|commitment| commitment.profile() != HASH_PROFILE)
        {
            return Err(TalkPageError::Invalid(
                "unsupported summary commitment profile",
            ));
        }
        if let Some(summary) = &self.summary {
            if summary.is_empty()
                || summary.len() > MAX_SUMMARY_BYTES
                || summary.chars().any(char::is_control)
            {
                return Err(TalkPageError::Invalid(
                    "summary must be one non-empty line within the size limit",
                ));
            }
            let expected = if self.record_version == LEGACY_RECORD_VERSION {
                ContentId::of_bytes(
                    self.summary_hash
                        .ok_or(TalkPageError::Invalid("summary has no signed hash"))?
                        .profile(),
                    summary.as_bytes(),
                )?
            } else {
                body_commitment(
                    self.summary_salt
                        .as_ref()
                        .ok_or(TalkPageError::Invalid("summary has no commitment salt"))?,
                    summary.as_bytes(),
                )?
            };
            if Some(expected) != self.summary_hash {
                return Err(TalkPageError::Invalid(
                    "summary does not match its signed hash",
                ));
            }
        }
        Ok(())
    }

    fn signing_domain(&self) -> &'static str {
        if self.record_version == LEGACY_RECORD_VERSION {
            CHANGELOG_ENTRY_DOMAIN
        } else {
            CHANGELOG_ENTRY_DOMAIN_V2
        }
    }

    fn unsigned_entries(&self) -> Vec<(Value, Value)> {
        vec![
            (text("actor"), Value::Bytes(self.actor.to_vec())),
            (text("authored_at"), Value::UInt(self.authored_at)),
            (text("kind"), text(self.kind.token())),
            (text("object_id"), Value::Bytes(self.object_id.clone())),
            (
                text("prev_hash"),
                optional_id_value(self.prev_hash.as_ref()),
            ),
            (
                text("refs"),
                Value::Array(self.refs.iter().map(EntryRef::value).collect()),
            ),
            (text("seq"), Value::UInt(self.seq)),
            (
                text(if self.record_version == LEGACY_RECORD_VERSION {
                    "summary_hash"
                } else {
                    "summary_commitment"
                }),
                optional_id_value(self.summary_hash.as_ref()),
            ),
            (text("v"), Value::UInt(self.record_version)),
        ]
    }
}

/// A complete changelog entry: the actor-signed fields plus the server's
/// receipt time. The entry hash covers all of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangelogEntry {
    signed: SignedEntry,
    received_at: u64,
}

impl ChangelogEntry {
    /// The actor-signed part of the entry.
    pub const fn signed(&self) -> &SignedEntry {
        &self.signed
    }

    /// Reattach summary material stored outside the signed/chained record.
    /// The entry hash is unchanged because it covers only [`Self::record_bytes`].
    pub fn attach_summary_material(&mut self, material: BodyMaterial) -> Result<(), TalkPageError> {
        self.signed.attach_summary_material(material)
    }

    /// Reattach a v1 summary from its legacy hash-verified sidecar bytes.
    pub fn attach_legacy_summary(&mut self, summary: String) -> Result<(), TalkPageError> {
        self.signed.attach_legacy_summary(summary)
    }

    /// The server's receipt time, in milliseconds since the Unix epoch.
    pub const fn received_at(&self) -> u64 {
        self.received_at
    }

    /// Validate every field and verify the actor's signature.
    pub fn verify(&self) -> Result<(), TalkPageError> {
        self.signed.verify()
    }

    /// The entry hash the next entry's `prev_hash` must name: the content
    /// hash of [`Self::record_bytes`].
    pub fn entry_hash(&self) -> Result<ContentId, TalkPageError> {
        Ok(ContentId::of_bytes(HASH_PROFILE, &self.record_bytes()?)?)
    }

    /// This entry as a replay checkpoint.
    pub fn checkpoint(&self) -> Result<Checkpoint, TalkPageError> {
        Ok(Checkpoint {
            seq: self.signed.seq,
            hash: self.entry_hash()?,
        })
    }

    /// The canonical chained record: every signed field (the summary by
    /// its hash), the signature and the receipt time.
    pub fn record_bytes(&self) -> Result<Vec<u8>, TalkPageError> {
        Ok(encode_canonical(&Value::Map(self.record_entries()))?)
    }

    /// Canonical bytes for storage or transport: the record plus the
    /// summary, or null where there is none or it was redacted.
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, TalkPageError> {
        let mut entries = self.record_entries();
        entries.push((
            text("summary"),
            self.signed.summary.as_deref().map_or(Value::Null, text),
        ));
        if self.signed.record_version == RECORD_VERSION {
            entries.push((
                text("summary_salt"),
                self.signed
                    .summary_salt
                    .map_or(Value::Null, |salt| Value::Bytes(salt.to_vec())),
            ));
        }
        Ok(encode_canonical(&Value::Map(entries))?)
    }

    fn record_entries(&self) -> Vec<(Value, Value)> {
        let mut entries = self.signed.unsigned_entries();
        entries.push((text("received_at"), Value::UInt(self.received_at)));
        entries.push((
            text("signature"),
            Value::Bytes(self.signed.signature.to_vec()),
        ));
        entries
    }

    /// Decode canonical bytes and verify the result.
    pub fn from_canonical_bytes(bytes: &[u8]) -> Result<Self, TalkPageError> {
        let value = decode_canonical(bytes)?;
        let fields = Fields::of(
            &value,
            &[
                "actor",
                "authored_at",
                "kind",
                "object_id",
                "prev_hash",
                "received_at",
                "refs",
                "seq",
                "signature",
                "summary",
                "summary_hash",
                "summary_commitment",
                "summary_salt",
                "v",
            ],
        )?;
        let record_version = fields.version()?;
        fields.reject_fields(if record_version == LEGACY_RECORD_VERSION {
            &["summary_commitment", "summary_salt"]
        } else {
            &["summary_hash"]
        })?;
        let Value::Array(refs) = fields.get("refs")? else {
            return Err(TalkPageError::Invalid("refs must be an array"));
        };
        let signed = SignedEntry {
            seq: fields.uint("seq")?,
            object_id: fields.bytes("object_id")?.to_vec(),
            prev_hash: optional_id(fields.get("prev_hash")?)?,
            kind: ChangeKind::from_token(fields.text("kind")?)
                .ok_or(TalkPageError::Invalid("unknown changelog kind"))?,
            actor: fields.array("actor")?,
            authored_at: fields.uint("authored_at")?,
            refs: refs
                .iter()
                .map(EntryRef::from_value)
                .collect::<Result<_, _>>()?,
            record_version,
            summary_hash: optional_id(fields.get(if record_version == LEGACY_RECORD_VERSION {
                "summary_hash"
            } else {
                "summary_commitment"
            })?)?,
            summary: fields.optional_text("summary")?,
            summary_salt: if record_version == RECORD_VERSION {
                fields.optional_array("summary_salt")?
            } else {
                None
            },
            signature: fields.array("signature")?,
        };
        signed.verify()?;
        Ok(signed.receive(fields.uint("received_at")?))
    }
}

/// Why something was redacted: a closed set of reason codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RedactionReason {
    /// Personal information that should not be shown.
    Privacy,
    /// Harassment or other abuse.
    Abuse,
    /// Spam.
    Spam,
    /// A legal requirement.
    Legal,
    /// The original author asked for it.
    AuthorRequest,
    /// Any other reason.
    Other,
}

impl RedactionReason {
    /// Every reason, in declaration order.
    pub const ALL: [Self; 6] = [
        Self::Privacy,
        Self::Abuse,
        Self::Spam,
        Self::Legal,
        Self::AuthorRequest,
        Self::Other,
    ];

    /// The reason's wire token.
    pub const fn token(self) -> &'static str {
        match self {
            Self::Privacy => "privacy",
            Self::Abuse => "abuse",
            Self::Spam => "spam",
            Self::Legal => "legal",
            Self::AuthorRequest => "author_request",
            Self::Other => "other",
        }
    }

    /// Parse a wire token.
    pub fn from_token(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|reason| reason.token() == token)
    }
}

/// The record a `redact` entry removes the body or summary of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RedactionTarget {
    /// A talk-page post, by its post id.
    Post(ContentId),
    /// A changelog entry, by its entry hash.
    Entry(ContentId),
}

/// What a `redact` entry removes and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Redaction {
    /// The post or entry whose body or summary is removed.
    pub target: RedactionTarget,
    /// The reason code.
    pub reason: RedactionReason,
}

/// What a reader shows in place of a redacted body or summary. Every field
/// survives redaction: the removed text's signed hash, who wrote it and
/// when, and who removed it, when and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tombstone {
    /// The post or entry whose text was removed.
    pub target: RedactionTarget,
    /// The signed hash of the removed text.
    pub removed_hash: ContentId,
    /// Who wrote the removed text.
    pub original_actor: [u8; 32],
    /// When they wrote it, by their clock.
    pub original_at: u64,
    /// Who redacted it: the `redact` entry's actor.
    pub redacted_by: [u8; 32],
    /// When the redaction was received.
    pub redacted_at: u64,
    /// Why it was redacted.
    pub reason: RedactionReason,
}

impl fmt::Display for Tombstone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self.target {
            RedactionTarget::Post(_) => "post",
            RedactionTarget::Entry(_) => "summary",
        };
        write!(
            f,
            "[{what} removed: written by {} at {}, removed by {} at {}, reason: {}]",
            short_key(&self.original_actor),
            self.original_at,
            short_key(&self.redacted_by),
            self.redacted_at,
            self.reason.token(),
        )
    }
}

/// A body or summary as a reader shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rendered<'a> {
    /// The text, unredacted.
    Text(&'a str),
    /// The text was redacted.
    Removed(Tombstone),
}

impl TalkPost {
    /// This post without its body, after checking that `redaction` is a
    /// valid `redact` entry for it. The signed record, and so the post id,
    /// is unchanged.
    pub fn redacted(&self, redaction: &ChangelogEntry) -> Result<Self, TalkPageError> {
        self.tombstone(redaction)?;
        let mut post = self.clone();
        post.body = None;
        post.body_salt = None;
        Ok(post)
    }

    fn tombstone(&self, redaction: &ChangelogEntry) -> Result<Tombstone, TalkPageError> {
        let target = RedactionTarget::Post(self.post_id()?);
        let reason = redaction_for(redaction, &self.object_id, target)?;
        Ok(Tombstone {
            target,
            removed_hash: self.body_commitment,
            original_actor: self.author,
            original_at: self.authored_at,
            redacted_by: redaction.signed.actor,
            redacted_at: redaction.received_at,
            reason,
        })
    }
}

impl ChangelogEntry {
    /// This entry without its summary, after checking that `redaction` is
    /// a later valid `redact` entry for it. The chained record, and so the
    /// entry hash and the chain, is unchanged.
    pub fn summary_redacted(&self, redaction: &Self) -> Result<Self, TalkPageError> {
        self.tombstone(redaction)?;
        let mut entry = self.clone();
        entry.signed.summary = None;
        entry.signed.summary_salt = None;
        Ok(entry)
    }

    fn tombstone(&self, redaction: &Self) -> Result<Tombstone, TalkPageError> {
        let removed_hash = self
            .signed
            .summary_hash
            .ok_or(TalkPageError::Invalid("entry has no summary to redact"))?;
        if redaction.signed.seq <= self.signed.seq {
            return Err(TalkPageError::Invalid(
                "a redaction must come after the entry it redacts",
            ));
        }
        let target = RedactionTarget::Entry(self.entry_hash()?);
        let reason = redaction_for(redaction, &self.signed.object_id, target)?;
        Ok(Tombstone {
            target,
            removed_hash,
            original_actor: self.signed.actor,
            original_at: self.signed.authored_at,
            redacted_by: redaction.signed.actor,
            redacted_at: redaction.received_at,
            reason,
        })
    }
}

/// Render a post's body against its object's changelog.
///
/// The changelog should already have been checked with [`verify_chain`];
/// each matching `redact` entry is verified again here. The first one that
/// redacts this post wins.
pub fn render_post<'a>(
    post: &'a TalkPost,
    changelog: &[ChangelogEntry],
) -> Result<Rendered<'a>, TalkPageError> {
    post.verify()?;
    let target = RedactionTarget::Post(post.post_id()?);
    if let Some(redaction) = find_redaction(changelog, target) {
        return Ok(Rendered::Removed(post.tombstone(redaction)?));
    }
    post.body()
        .map(Rendered::Text)
        .ok_or(TalkPageError::Invalid(
            "post body is missing and no redaction covers it",
        ))
}

/// Render an entry's summary against its object's changelog, as
/// [`render_post`] does for a post. `None` means the entry never had one.
pub fn render_summary<'a>(
    entry: &'a ChangelogEntry,
    changelog: &[ChangelogEntry],
) -> Result<Option<Rendered<'a>>, TalkPageError> {
    entry.verify()?;
    if entry.signed.summary_hash.is_none() {
        return Ok(None);
    }
    let target = RedactionTarget::Entry(entry.entry_hash()?);
    if let Some(redaction) = find_redaction(changelog, target) {
        return Ok(Some(Rendered::Removed(entry.tombstone(redaction)?)));
    }
    entry
        .signed
        .summary()
        .map(|summary| Some(Rendered::Text(summary)))
        .ok_or(TalkPageError::Invalid(
            "entry summary is missing and no redaction covers it",
        ))
}

fn find_redaction(
    changelog: &[ChangelogEntry],
    target: RedactionTarget,
) -> Option<&ChangelogEntry> {
    changelog.iter().find(|entry| {
        entry
            .signed
            .redaction()
            .is_some_and(|redaction| redaction.target == target)
    })
}

/// Check that `entry` is a valid `redact` entry on `object_id` for
/// `target`, and return its reason.
fn redaction_for(
    entry: &ChangelogEntry,
    object_id: &[u8],
    target: RedactionTarget,
) -> Result<RedactionReason, TalkPageError> {
    entry.verify()?;
    if entry.signed.object_id != object_id {
        return Err(TalkPageError::Invalid(
            "a redaction belongs to the redacted record's object",
        ));
    }
    match entry.signed.redaction() {
        Some(redaction) if redaction.target == target => Ok(redaction.reason),
        _ => Err(TalkPageError::Invalid(
            "entry is not a redaction of this record",
        )),
    }
}

fn short_key(key: &[u8; 32]) -> String {
    hex::encode(&key[..4])
}

/// A retained point in an object's chain to replay from: the sequence
/// number and entry hash of an entry already verified.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Checkpoint {
    /// The sequence number of the checkpointed entry.
    pub seq: u64,
    /// The entry hash of the checkpointed entry.
    pub hash: ContentId,
}

/// Why a chain failed to verify.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChainError {
    /// An entry is missing: the chain expected `expected` and found `found`.
    Gap {
        /// The sequence number the chain expected next.
        expected: u64,
        /// The sequence number it found.
        found: u64,
    },
    /// The entry's `prev_hash` does not name the previous entry's hash, so
    /// an earlier entry (or the checkpoint) was changed.
    BrokenLink {
        /// The entry whose link is broken.
        seq: u64,
    },
    /// The entry belongs to another object's chain.
    ForeignEntry {
        /// The foreign entry's sequence number.
        seq: u64,
    },
    /// The entry itself is invalid or its signature does not verify.
    Record {
        /// The entry's sequence number.
        seq: u64,
        /// What is wrong with it.
        error: TalkPageError,
    },
    /// Stored bytes at this position do not decode to a valid entry.
    Decode {
        /// Zero-based position in the slice handed to the verifier.
        index: usize,
        /// What is wrong with the bytes.
        error: TalkPageError,
    },
    /// The chain verified, but its head is not the head the reader retained,
    /// so the last entry was changed or entries were dropped from the end.
    HeadMismatch {
        /// The head the reader retained.
        expected: Option<Checkpoint>,
        /// The head the chain verified to.
        found: Option<Checkpoint>,
    },
}

impl fmt::Display for ChainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gap { expected, found } => {
                write!(f, "changelog gap: expected entry {expected}, found {found}")
            }
            Self::BrokenLink { seq } => {
                write!(
                    f,
                    "changelog entry {seq} does not link to the entry before it"
                )
            }
            Self::ForeignEntry { seq } => {
                write!(f, "changelog entry {seq} belongs to another object")
            }
            Self::Record { seq, error } => write!(f, "changelog entry {seq}: {error}"),
            Self::Decode { index, error } => {
                write!(f, "stored changelog entry at position {index}: {error}")
            }
            Self::HeadMismatch { .. } => {
                f.write_str("changelog head does not match the retained head")
            }
        }
    }
}

impl std::error::Error for ChainError {}

/// Replay one object's changelog and return the verified head.
///
/// With `from` absent the chain must start at entry 0; with a retained
/// checkpoint it must start at the entry right after it and link to the
/// checkpoint's hash. Returns `from` unchanged when `entries` is empty.
pub fn verify_chain(
    object_id: &[u8],
    from: Option<Checkpoint>,
    entries: &[ChangelogEntry],
) -> Result<Option<Checkpoint>, ChainError> {
    let mut head = from;
    for entry in entries {
        let signed = entry.signed();
        let seq = signed.seq();
        let expected = head.map_or(Some(0), |checkpoint| checkpoint.seq.checked_add(1));
        if expected != Some(seq) {
            return Err(ChainError::Gap {
                expected: expected.unwrap_or(u64::MAX),
                found: seq,
            });
        }
        if signed.object_id() != object_id {
            return Err(ChainError::ForeignEntry { seq });
        }
        entry
            .verify()
            .map_err(|error| ChainError::Record { seq, error })?;
        if signed.prev_hash() != head.map(|checkpoint| checkpoint.hash) {
            return Err(ChainError::BrokenLink { seq });
        }
        head = Some(
            entry
                .checkpoint()
                .map_err(|error| ChainError::Record { seq, error })?,
        );
    }
    Ok(head)
}

/// Like [`verify_chain`], and also require the verified head to equal the
/// head the reader retained, which catches a changed or dropped last entry.
pub fn verify_chain_to_head(
    object_id: &[u8],
    from: Option<Checkpoint>,
    entries: &[ChangelogEntry],
    retained_head: Option<Checkpoint>,
) -> Result<Option<Checkpoint>, ChainError> {
    let found = verify_chain(object_id, from, entries)?;
    if found == retained_head {
        Ok(found)
    } else {
        Err(ChainError::HeadMismatch {
            expected: retained_head,
            found,
        })
    }
}

/// Decode stored canonical entries and replay them with [`verify_chain`].
pub fn verify_chain_bytes(
    object_id: &[u8],
    from: Option<Checkpoint>,
    stored: &[Vec<u8>],
) -> Result<Option<Checkpoint>, ChainError> {
    let entries = stored
        .iter()
        .enumerate()
        .map(|(index, bytes)| {
            ChangelogEntry::from_canonical_bytes(bytes)
                .map_err(|error| ChainError::Decode { index, error })
        })
        .collect::<Result<Vec<_>, _>>()?;
    verify_chain(object_id, from, &entries)
}

/// Strict reader over a decoded record map.
struct Fields<'a> {
    entries: &'a [(Value, Value)],
}

impl<'a> Fields<'a> {
    fn of(value: &'a Value, allowed: &[&str]) -> Result<Self, TalkPageError> {
        let Value::Map(entries) = value else {
            return Err(TalkPageError::Invalid("record must be a map"));
        };
        for (key, _) in entries {
            if !matches!(key, Value::Text(name) if allowed.contains(&name.as_str())) {
                return Err(TalkPageError::Invalid("record has an unknown field"));
            }
        }
        Ok(Self { entries })
    }

    fn get(&self, name: &str) -> Result<&'a Value, TalkPageError> {
        self.entries
            .iter()
            .find_map(|(key, value)| match key {
                Value::Text(key) if key == name => Some(value),
                _ => None,
            })
            .ok_or(TalkPageError::Invalid("record is missing a field"))
    }

    fn reject_fields(&self, names: &[&str]) -> Result<(), TalkPageError> {
        if self
            .entries
            .iter()
            .any(|(key, _)| matches!(key, Value::Text(name) if names.contains(&name.as_str())))
        {
            return Err(TalkPageError::Invalid(
                "field is not allowed for this record version",
            ));
        }
        Ok(())
    }

    fn uint(&self, name: &str) -> Result<u64, TalkPageError> {
        match self.get(name)? {
            Value::UInt(value) => Ok(*value),
            _ => Err(TalkPageError::Invalid(
                "record field must be an unsigned integer",
            )),
        }
    }

    fn bytes(&self, name: &str) -> Result<&'a [u8], TalkPageError> {
        match self.get(name)? {
            Value::Bytes(value) => Ok(value),
            _ => Err(TalkPageError::Invalid("record field must be bytes")),
        }
    }

    fn text(&self, name: &str) -> Result<&'a str, TalkPageError> {
        match self.get(name)? {
            Value::Text(value) => Ok(value),
            _ => Err(TalkPageError::Invalid("record field must be text")),
        }
    }

    fn optional_text(&self, name: &str) -> Result<Option<String>, TalkPageError> {
        match self.entries.iter().find_map(|(key, value)| match key {
            Value::Text(key) if key == name => Some(value),
            _ => None,
        }) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Text(value)) => Ok(Some(value.clone())),
            _ => Err(TalkPageError::Invalid("record field must be text or null")),
        }
    }

    fn array<const N: usize>(&self, name: &str) -> Result<[u8; N], TalkPageError> {
        <[u8; N]>::try_from(self.bytes(name)?)
            .ok()
            .ok_or(TalkPageError::Invalid("record field has the wrong length"))
    }

    fn optional_array<const N: usize>(&self, name: &str) -> Result<Option<[u8; N]>, TalkPageError> {
        match self.get(name) {
            Ok(Value::Null) | Err(TalkPageError::Invalid("record is missing a field")) => Ok(None),
            Ok(Value::Bytes(bytes)) => <[u8; N]>::try_from(bytes.as_slice())
                .map(Some)
                .map_err(|_| TalkPageError::Invalid("record field has the wrong length")),
            Ok(_) => Err(TalkPageError::Invalid("record field must be bytes or null")),
            Err(error) => Err(error),
        }
    }

    fn version(&self) -> Result<u64, TalkPageError> {
        match self.uint("v")? {
            version @ (LEGACY_RECORD_VERSION | RECORD_VERSION) => Ok(version),
            _ => Err(TalkPageError::Invalid("unsupported record version")),
        }
    }
}

fn body_commitment(salt: &[u8; 32], body: &[u8]) -> Result<ContentId, TalkPageError> {
    let mut preimage = Vec::with_capacity(
        BODY_COMMITMENT_DOMAIN
            .len()
            .saturating_add(32)
            .saturating_add(body.len()),
    );
    preimage.extend_from_slice(BODY_COMMITMENT_DOMAIN);
    preimage.extend_from_slice(salt);
    preimage.extend_from_slice(body);
    Ok(ContentId::of_bytes(HASH_PROFILE, &preimage)?)
}

fn validate_body(body: &str, max: usize) -> Result<(), TalkPageError> {
    if body.is_empty() || body.len() > max {
        return Err(TalkPageError::Invalid(
            "body must be non-empty and within the size limit",
        ));
    }
    Ok(())
}

const fn checked_object_id(object_id: &[u8]) -> Result<(), TalkPageError> {
    if object_id.is_empty() || object_id.len() > MAX_OBJECT_ID_BYTES {
        Err(TalkPageError::Invalid(
            "object id must be non-empty and within the size limit",
        ))
    } else {
        Ok(())
    }
}

fn key_bytes(bytes: &[u8]) -> Result<[u8; 32], TalkPageError> {
    <[u8; 32]>::try_from(bytes)
        .ok()
        .ok_or(TalkPageError::Invalid("a user key must be 32 bytes"))
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn id_value(id: &ContentId) -> Value {
    Value::Array(vec![
        text(id.profile().token()),
        Value::Bytes(id.digest().to_vec()),
    ])
}

fn optional_id_value(id: Option<&ContentId>) -> Value {
    id.map_or(Value::Null, id_value)
}

fn id_from(value: &Value) -> Result<ContentId, TalkPageError> {
    let Value::Array(items) = value else {
        return Err(TalkPageError::Invalid(
            "a content hash must be [profile, digest]",
        ));
    };
    let [Value::Text(token), Value::Bytes(digest)] = items.as_slice() else {
        return Err(TalkPageError::Invalid(
            "a content hash must be [profile, digest]",
        ));
    };
    let profile =
        HashProfile::from_token(token).ok_or(TalkPageError::Invalid("unknown hash profile"))?;
    let digest = <[u8; DIGEST_BYTES]>::try_from(digest.as_slice())
        .ok()
        .ok_or(TalkPageError::Invalid(
            "a content hash digest has the wrong length",
        ))?;
    Ok(ContentId::new(profile, digest))
}

fn optional_id(value: &Value) -> Result<Option<ContentId>, TalkPageError> {
    match value {
        Value::Null => Ok(None),
        other => id_from(other).map(Some),
    }
}

fn preimage(domain: &str, unsigned: &[u8]) -> Vec<u8> {
    let mut preimage = Vec::with_capacity(
        domain
            .len()
            .saturating_add(1)
            .saturating_add(unsigned.len()),
    );
    preimage.extend_from_slice(domain.as_bytes());
    preimage.push(0);
    preimage.extend_from_slice(unsigned);
    preimage
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    fn signing_key_from(seed: [u8; 32]) -> SigningKey {
        SigningKey::from_bytes(&seed)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(32))]

        #[test]
        fn body_material_canonical_round_trip_and_commitment_determinism(
            body in "[A-Za-z0-9 _.,!?-]{1,256}",
            salt in any::<[u8; 32]>(),
        ) {
            let mat = BodyMaterial::from_parts(body.clone(), salt).unwrap();
            prop_assert_eq!(mat.body(), body.as_str());
            let c1 = mat.commitment().unwrap();
            let c2 = mat.commitment().unwrap();
            prop_assert_eq!(c1, c2);

            let bytes = mat.canonical_bytes().unwrap();
            let decoded = BodyMaterial::from_canonical_bytes(&bytes).unwrap();
            prop_assert_eq!(&decoded, &mat);
            prop_assert_eq!(decoded.commitment().unwrap(), c1);
        }

        #[test]
        fn body_material_rejects_empty_and_oversized_bodies(
            extra in 1_usize..=128,
            salt in any::<[u8; 32]>(),
        ) {
            prop_assert!(BodyMaterial::from_parts(String::new(), salt).is_err());
            let oversized = "a".repeat(MAX_BODY_BYTES.saturating_add(extra));
            prop_assert!(BodyMaterial::from_parts(oversized, salt).is_err());
        }

        #[test]
        fn talk_post_sign_verify_and_canonical_round_trip(
            seed in any::<[u8; 32]>(),
            object_id in prop::collection::vec(any::<u8>(), 1..=MAX_OBJECT_ID_BYTES),
            authored_at in any::<u64>(),
            body in "[A-Za-z0-9 _.,!?-]{1,256}",
        ) {
            let key = signing_key_from(seed);
            let post = TalkPost::sign(
                PostDraft {
                    object_id: object_id.clone(),
                    parent_post_id: None,
                    supersedes: None,
                    authored_at,
                    body: body.clone(),
                },
                &key,
            )
            .unwrap();

            prop_assert!(post.verify().is_ok());
            prop_assert_eq!(post.object_id(), object_id.as_slice());
            prop_assert_eq!(post.body(), Some(body.as_str()));

            let id = post.post_id().unwrap();
            let bytes = post.canonical_bytes().unwrap();
            let decoded = TalkPost::from_canonical_bytes(&bytes).unwrap();
            prop_assert!(decoded.verify().is_ok());
            prop_assert_eq!(decoded.post_id().unwrap(), id);
            prop_assert_eq!(decoded.object_id(), object_id.as_slice());
            prop_assert_eq!(decoded.body(), Some(body.as_str()));
        }

        #[test]
        fn talk_post_rejects_invalid_object_id_lengths(
            seed in any::<[u8; 32]>(),
            extra in 1_usize..=32,
        ) {
            let key = signing_key_from(seed);
            let empty_err = TalkPost::sign(
                PostDraft {
                    object_id: Vec::new(),
                    parent_post_id: None,
                    supersedes: None,
                    authored_at: 1,
                    body: "hello".to_owned(),
                },
                &key,
            );
            prop_assert!(empty_err.is_err());

            let long_err = TalkPost::sign(
                PostDraft {
                    object_id: vec![0xAB; MAX_OBJECT_ID_BYTES.saturating_add(extra)],
                    parent_post_id: None,
                    supersedes: None,
                    authored_at: 1,
                    body: "hello".to_owned(),
                },
                &key,
            );
            prop_assert!(long_err.is_err());
        }

        #[test]
        fn wire_tokens_and_op_log_range_invariants(
            first in any::<[u8; 32]>(),
            ops in prop::collection::vec(any::<[u8; 32]>(), 0..=8),
        ) {
            for kind in ChangeKind::ALL {
                prop_assert_eq!(ChangeKind::from_token(kind.token()), Some(kind));
            }
            for reason in RedactionReason::ALL {
                prop_assert_eq!(RedactionReason::from_token(reason.token()), Some(reason));
            }

            let mut range = OpLogRange::single(first);
            prop_assert!(range.validate().is_ok());
            prop_assert_eq!(range.count, 1);
            for op in &ops {
                range = range.extended(*op);
            }
            prop_assert_eq!(range.first, first);
            prop_assert_eq!(range.count, (ops.len() as u64).saturating_add(1));
            prop_assert!(range.validate().is_ok());

            let saturated = OpLogRange {
                first,
                last: first,
                count: u64::MAX,
            }
            .extended(first);
            prop_assert_eq!(saturated.count, u64::MAX);
        }

        #[test]
        fn changelog_chain_canonical_round_trip_and_verification(
            seed in any::<[u8; 32]>(),
            object_id in prop::collection::vec(any::<u8>(), 1..=32),
            summaries in prop::collection::vec("[A-Za-z0-9 _.-]{1,64}", 1..=5),
            base_time in 1_u64..1_000_000_u64,
        ) {
            let key = signing_key_from(seed);
            let mut entries = Vec::with_capacity(summaries.len());
            for (idx, summary) in summaries.iter().enumerate() {
                let ts = base_time.saturating_add(idx as u64);
                let draft = if let Some(prev) = entries.last() {
                    EntryDraft::after(prev, ChangeKind::Edit, ts)
                        .unwrap()
                        .with_summary(summary.clone())
                } else {
                    EntryDraft::genesis(object_id.clone(), ChangeKind::Edit, ts)
                        .with_summary(summary.clone())
                };
                let signed = SignedEntry::sign(draft, &key).unwrap();
                let entry = signed.receive(ts.saturating_add(10));
                let encoded = entry.canonical_bytes().unwrap();
                let decoded = ChangelogEntry::from_canonical_bytes(&encoded).unwrap();
                prop_assert_eq!(decoded.entry_hash().unwrap(), entry.entry_hash().unwrap());
                entries.push(decoded);
            }

            let expected_head = entries.last().unwrap().checkpoint().unwrap();
            let verified = verify_chain(&object_id, None, &entries).unwrap();
            prop_assert_eq!(verified, Some(expected_head));
            prop_assert_eq!(
                verify_chain_to_head(&object_id, None, &entries, Some(expected_head)).unwrap(),
                Some(expected_head)
            );

            let mut foreign_id = object_id;
            foreign_id[0] ^= 0xFF;
            prop_assert!(matches!(
                verify_chain(&foreign_id, None, &entries),
                Err(ChainError::ForeignEntry { seq: 0 })
            ), "expected ForeignEntry");
        }
    }
}
