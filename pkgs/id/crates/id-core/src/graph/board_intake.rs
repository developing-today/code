//! Curated-board intake queues with signed, reversible admission
//! (#23192, `IDEA-0366`; triage
//! `doc/living/id-research-triage/apps-02-games-social-and-community.md`).
//!
//! A curated board does not accept every post addressed to it. It
//! declares an [`IntakePolicy`]: the board owner plus a board-scoped
//! intake role. A submission is a real post (named by its `id://` URI and
//! pinned to one version by its content hash) waiting in the board's
//! [`IntakeQueue`]. Only a signed [`IntakeDecision`] moves it:
//!
//! - **admit** puts the pinned version on the board;
//! - **unadmit** takes it off again (or declines a pending submission),
//!   without deleting the post or the history.
//!
//! Every decision is an `id.board-intake/1` payload in a signed
//! envelope, so who admitted what, and who reversed it, stays
//! attributable. Decisions for one submission carry a strictly
//! increasing revision, so a replayed or reordered decision cannot undo
//! a later one.
//!
//! Scope of this slice: the queue, the role check, the decision record
//! and its reversible state. Granting the intake role, notifying
//! subscribers, and rendering the admitted set through the board view
//! (`board_view`) are separate slices; the board view already treats
//! pending submissions as absent.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use ed25519_dalek::SigningKey;

use crate::canonical_cbor::{Value, decode_canonical, encode_canonical};
use crate::hash_profile::ProfileDispatch;
use crate::id_shape::HashProfile;
use crate::signed_envelope::{Body, Envelope, EnvelopeError, PayloadId, SUITE_ED25519};

/// Signing domain, and the record name, of an intake decision.
pub const INTAKE_DOMAIN: &str = "id.board-intake/1";
/// Signing context of an intake decision.
pub const INTAKE_CONTEXT: &str = "id/board-intake";
/// Payload version.
pub const INTAKE_VERSION: u64 = 1;
/// Longest board or post URI, in bytes.
pub const MAX_URI_BYTES: usize = 1024;
/// Profile that names intake decision payloads.
pub const INTAKE_PAYLOAD_PROFILE: HashProfile = HashProfile::RawBlake3_256;

/// What an intake decision does to a submission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntakeAction {
    /// Put the pinned post version on the board.
    Admit,
    /// Take it off the board, or decline it while pending.
    Unadmit,
}

impl IntakeAction {
    const fn word(self) -> &'static str {
        match self {
            Self::Admit => "admit",
            Self::Unadmit => "unadmit",
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        match word {
            "admit" => Some(Self::Admit),
            "unadmit" => Some(Self::Unadmit),
            _ => None,
        }
    }
}

/// Why an intake decision or submission was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IntakeError {
    /// A field is missing, out of range or not canonical.
    Malformed(&'static str),
    /// The envelope is not an `id.board-intake/1` record.
    WrongDomain(String),
    /// The envelope was signed by a key other than the decision's
    /// decider.
    WrongSigner,
    /// The envelope does not verify.
    Envelope(EnvelopeError),
    /// The decision names another board.
    WrongBoard,
    /// The decider is neither the board owner nor an intake-role holder.
    NotIntakeRole,
    /// No submission for that post is in the queue.
    UnknownSubmission,
    /// The post is already queued at a different version.
    SubmissionChanged,
    /// The decision pins a different version of the post than the
    /// submission.
    WrongVersion,
    /// The decision's revision is not above the submission's last one
    /// (a replay, or a decision that arrived after a later one).
    StaleRevision {
        /// The last applied revision.
        last: u64,
        /// The refused decision's revision.
        got: u64,
    },
    /// The decision would not change the submission (admitting an
    /// admitted post, unadmitting one that is not on the board).
    NoChange,
}

impl fmt::Display for IntakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(what) => write!(f, "malformed intake decision: {what}"),
            Self::WrongDomain(domain) => write!(f, "not an {INTAKE_DOMAIN} record: {domain}"),
            Self::WrongSigner => write!(f, "intake decision is not signed by its decider"),
            Self::Envelope(error) => write!(f, "intake envelope does not verify: {error}"),
            Self::WrongBoard => write!(f, "intake decision is for another board"),
            Self::NotIntakeRole => write!(f, "decider does not hold this board's intake role"),
            Self::UnknownSubmission => write!(f, "no submission for that post"),
            Self::SubmissionChanged => write!(f, "post is already queued at another version"),
            Self::WrongVersion => write!(f, "decision pins another version of the post"),
            Self::StaleRevision { last, got } => write!(
                f,
                "decision revision {got} is not above the last applied revision {last}"
            ),
            Self::NoChange => write!(f, "decision would not change the submission"),
        }
    }
}

impl std::error::Error for IntakeError {}

impl From<EnvelopeError> for IntakeError {
    fn from(error: EnvelopeError) -> Self {
        Self::Envelope(error)
    }
}

fn check_uri(uri: &str, what: &'static str) -> Result<(), IntakeError> {
    if !uri.starts_with("id://")
        || uri.len() <= "id://".len()
        || uri.len() > MAX_URI_BYTES
        || uri.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(IntakeError::Malformed(what));
    }
    Ok(())
}

/// One signed decision about one submission to one board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntakeDecision {
    decider: [u8; 32],
    /// The board, as an `id://` URI.
    pub board_uri: String,
    /// The submitted post, as an `id://` URI.
    pub post_uri: String,
    /// The post version the decision is about.
    pub post_hash: [u8; 32],
    /// Admit or unadmit.
    pub action: IntakeAction,
    /// Strictly increasing per submission; the first decision is 1.
    pub revision: u64,
    /// Decision time, UTC Unix seconds.
    pub decided_at: u64,
}

/// The fields of a new decision, apart from its decider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionFields {
    /// See [`IntakeDecision::board_uri`].
    pub board_uri: String,
    /// See [`IntakeDecision::post_uri`].
    pub post_uri: String,
    /// See [`IntakeDecision::post_hash`].
    pub post_hash: [u8; 32],
    /// See [`IntakeDecision::action`].
    pub action: IntakeAction,
    /// See [`IntakeDecision::revision`].
    pub revision: u64,
    /// See [`IntakeDecision::decided_at`].
    pub decided_at: u64,
}

impl IntakeDecision {
    /// A decision by `decider` with these fields.
    ///
    /// # Errors
    ///
    /// [`IntakeError::Malformed`] for a board or post that is not an
    /// `id://` URI of at most 1024 bytes without whitespace or control
    /// characters, or a revision of 0.
    pub fn new(decider: [u8; 32], fields: DecisionFields) -> Result<Self, IntakeError> {
        let DecisionFields {
            board_uri,
            post_uri,
            post_hash,
            action,
            revision,
            decided_at,
        } = fields;
        check_uri(&board_uri, "board_uri must be an id:// URI")?;
        check_uri(&post_uri, "post_uri must be an id:// URI")?;
        if revision == 0 {
            return Err(IntakeError::Malformed("revision starts at 1"));
        }
        Ok(Self {
            decider,
            board_uri,
            post_uri,
            post_hash,
            action,
            revision,
            decided_at,
        })
    }

    /// The decider's public key.
    #[must_use]
    pub const fn decider(&self) -> &[u8; 32] {
        &self.decider
    }

    fn to_value(&self) -> Value {
        Value::Array(vec![
            Value::UInt(INTAKE_VERSION),
            Value::Text(INTAKE_DOMAIN.to_owned()),
            Value::Bytes(self.decider.to_vec()),
            Value::Text(self.board_uri.clone()),
            Value::Text(self.post_uri.clone()),
            Value::Bytes(self.post_hash.to_vec()),
            Value::Text(self.action.word().to_owned()),
            Value::UInt(self.revision),
            Value::UInt(self.decided_at),
        ])
    }

    /// The canonical payload bytes the decider signs.
    ///
    /// # Errors
    ///
    /// [`IntakeError::Malformed`] when a field cannot be encoded.
    pub fn to_bytes(&self) -> Result<Vec<u8>, IntakeError> {
        encode_canonical(&self.to_value()).map_err(|_error| IntakeError::Malformed("encoding"))
    }

    /// Decodes a decision from its canonical payload bytes.
    ///
    /// # Errors
    ///
    /// [`IntakeError::Malformed`] for any other shape or version, a field
    /// [`IntakeDecision::new`] refuses, or a non-canonical encoding;
    /// [`IntakeError::WrongDomain`] for another record name.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, IntakeError> {
        let Ok(Value::Array(items)) = decode_canonical(bytes) else {
            return Err(IntakeError::Malformed("decision must be an array"));
        };
        let [
            Value::UInt(INTAKE_VERSION),
            Value::Text(domain),
            Value::Bytes(decider),
            Value::Text(board_uri),
            Value::Text(post_uri),
            Value::Bytes(post_hash),
            Value::Text(action),
            Value::UInt(revision),
            Value::UInt(decided_at),
        ] = items.as_slice()
        else {
            return Err(IntakeError::Malformed("decision shape or version"));
        };
        if domain != INTAKE_DOMAIN {
            return Err(IntakeError::WrongDomain(domain.clone()));
        }
        let decider = <[u8; 32]>::try_from(decider.as_slice())
            .map_err(|_error| IntakeError::Malformed("decider must be 32 bytes"))?;
        let post_hash = <[u8; 32]>::try_from(post_hash.as_slice())
            .map_err(|_error| IntakeError::Malformed("post_hash must be 32 bytes"))?;
        let action = IntakeAction::from_word(action)
            .ok_or(IntakeError::Malformed("action must be admit or unadmit"))?;
        let decision = Self::new(
            decider,
            DecisionFields {
                board_uri: board_uri.clone(),
                post_uri: post_uri.clone(),
                post_hash,
                action,
                revision: *revision,
                decided_at: *decided_at,
            },
        )?;
        if decision.to_bytes()? != bytes {
            return Err(IntakeError::Malformed("payload is not canonical"));
        }
        Ok(decision)
    }

    /// The decider's signed envelope over this decision.
    ///
    /// # Errors
    ///
    /// [`IntakeError::WrongSigner`] when `key` is not the decider, or an
    /// encoding or signing error.
    pub fn sign(&self, signer_id: &str, key: &SigningKey) -> Result<Envelope, IntakeError> {
        if key.verifying_key().to_bytes() != self.decider {
            return Err(IntakeError::WrongSigner);
        }
        let payload = self.to_bytes()?;
        let body = Body {
            domain: INTAKE_DOMAIN.to_owned(),
            context: INTAKE_CONTEXT.to_owned(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: signer_id.to_owned(),
            key: self.decider,
            suite: SUITE_ED25519.to_owned(),
            payload_id: PayloadId::of(INTAKE_PAYLOAD_PROFILE, &payload)
                .map_err(EnvelopeError::from)?,
            payload_length: payload.len() as u64,
        };
        Ok(Envelope::sign(body, payload, key)?)
    }

    /// Verifies a decision envelope and returns its decision.
    ///
    /// # Errors
    ///
    /// [`IntakeError::WrongDomain`] for another domain or context,
    /// [`IntakeError::Envelope`] when the envelope does not verify,
    /// [`IntakeError::Malformed`] for a bad payload, and
    /// [`IntakeError::WrongSigner`] when the signer is not the decider.
    pub fn verify(envelope: &Envelope, dispatch: &ProfileDispatch) -> Result<Self, IntakeError> {
        if envelope.body.domain != INTAKE_DOMAIN {
            return Err(IntakeError::WrongDomain(envelope.body.domain.clone()));
        }
        if envelope.body.context != INTAKE_CONTEXT {
            return Err(IntakeError::WrongDomain(envelope.body.context.clone()));
        }
        envelope.verify(dispatch)?;
        let decision = Self::from_bytes(&envelope.payload)?;
        if decision.decider != envelope.body.key {
            return Err(IntakeError::WrongSigner);
        }
        Ok(decision)
    }
}

/// Who may decide intake for one board: its owner, and the keys that
/// hold the board-scoped intake role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntakePolicy {
    board_uri: String,
    owner: [u8; 32],
    intake_role: BTreeSet<[u8; 32]>,
}

impl IntakePolicy {
    /// A policy for `board_uri` owned by `owner`, with no intake-role
    /// holders yet (only the owner decides).
    ///
    /// # Errors
    ///
    /// [`IntakeError::Malformed`] when `board_uri` is not an `id://` URI.
    pub fn new(board_uri: impl Into<String>, owner: [u8; 32]) -> Result<Self, IntakeError> {
        let board_uri = board_uri.into();
        check_uri(&board_uri, "board_uri must be an id:// URI")?;
        Ok(Self {
            board_uri,
            owner,
            intake_role: BTreeSet::new(),
        })
    }

    /// Give `key` the board's intake role.
    pub fn grant_intake_role(&mut self, key: [u8; 32]) {
        self.intake_role.insert(key);
    }

    /// Take the intake role from `key`. Decisions it already made stay
    /// in each submission's history; it can make no new ones.
    pub fn revoke_intake_role(&mut self, key: &[u8; 32]) -> bool {
        self.intake_role.remove(key)
    }

    /// The board this policy governs.
    #[must_use]
    pub fn board_uri(&self) -> &str {
        &self.board_uri
    }

    /// Whether `key` may decide intake for this board.
    #[must_use]
    pub fn may_decide(&self, key: &[u8; 32]) -> bool {
        *key == self.owner || self.intake_role.contains(key)
    }
}

/// Where a submission stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmissionStatus {
    /// Waiting in the intake queue.
    Pending,
    /// On the board.
    Admitted,
    /// Taken off the board, or declined while pending.
    Unadmitted,
}

/// One post submitted to the board, with its decision history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submission {
    /// The submitted post, as an `id://` URI.
    pub post_uri: String,
    /// The submitted version.
    pub post_hash: [u8; 32],
    /// Where the submission entered the queue, in queue order.
    pub queue_seq: u64,
    /// When it was submitted, UTC Unix seconds.
    pub submitted_at: u64,
    /// Where it stands now.
    pub status: SubmissionStatus,
    /// Every applied decision, oldest first.
    pub history: Vec<IntakeDecision>,
}

impl Submission {
    /// The revision of the last applied decision, or 0 for none.
    #[must_use]
    pub fn last_revision(&self) -> u64 {
        self.history.last().map_or(0, |decision| decision.revision)
    }

    /// The next revision a decision about this submission must carry.
    #[must_use]
    pub fn next_revision(&self) -> u64 {
        self.last_revision().saturating_add(1)
    }
}

/// A curated board's intake queue and admitted set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntakeQueue {
    policy: IntakePolicy,
    submissions: BTreeMap<String, Submission>,
    next_seq: u64,
}

impl IntakeQueue {
    /// An empty queue governed by `policy`.
    #[must_use]
    pub const fn new(policy: IntakePolicy) -> Self {
        Self {
            policy,
            submissions: BTreeMap::new(),
            next_seq: 1,
        }
    }

    /// The governing policy.
    #[must_use]
    pub const fn policy(&self) -> &IntakePolicy {
        &self.policy
    }

    /// The governing policy, to grant or revoke the intake role.
    pub const fn policy_mut(&mut self) -> &mut IntakePolicy {
        &mut self.policy
    }

    /// Queue `post_uri` at version `post_hash`. Submitting the same
    /// version again is a no-op and returns the existing submission.
    ///
    /// # Errors
    ///
    /// [`IntakeError::Malformed`] for a post that is not an `id://` URI,
    /// and [`IntakeError::SubmissionChanged`] when the post is already
    /// queued at another version.
    pub fn submit(
        &mut self,
        post_uri: impl Into<String>,
        post_hash: [u8; 32],
        submitted_at: u64,
    ) -> Result<&Submission, IntakeError> {
        let post_uri = post_uri.into();
        check_uri(&post_uri, "post_uri must be an id:// URI")?;
        if let Some(existing) = self.submissions.get(&post_uri) {
            if existing.post_hash != post_hash {
                return Err(IntakeError::SubmissionChanged);
            }
        } else {
            let queue_seq = self.next_seq;
            self.next_seq = self.next_seq.saturating_add(1);
            self.submissions.insert(
                post_uri.clone(),
                Submission {
                    post_uri: post_uri.clone(),
                    post_hash,
                    queue_seq,
                    submitted_at,
                    status: SubmissionStatus::Pending,
                    history: Vec::new(),
                },
            );
        }
        self.submissions
            .get(&post_uri)
            .ok_or(IntakeError::UnknownSubmission)
    }

    /// Apply a verified decision.
    ///
    /// # Errors
    ///
    /// [`IntakeError::WrongBoard`], [`IntakeError::NotIntakeRole`],
    /// [`IntakeError::UnknownSubmission`], [`IntakeError::WrongVersion`],
    /// [`IntakeError::StaleRevision`] or [`IntakeError::NoChange`]; the
    /// queue is unchanged on any error.
    pub fn apply(&mut self, decision: IntakeDecision) -> Result<SubmissionStatus, IntakeError> {
        if decision.board_uri != self.policy.board_uri {
            return Err(IntakeError::WrongBoard);
        }
        if !self.policy.may_decide(&decision.decider) {
            return Err(IntakeError::NotIntakeRole);
        }
        let submission = self
            .submissions
            .get_mut(&decision.post_uri)
            .ok_or(IntakeError::UnknownSubmission)?;
        if submission.post_hash != decision.post_hash {
            return Err(IntakeError::WrongVersion);
        }
        let last = submission.last_revision();
        if decision.revision <= last {
            return Err(IntakeError::StaleRevision {
                last,
                got: decision.revision,
            });
        }
        let status = match (submission.status, decision.action) {
            (SubmissionStatus::Pending | SubmissionStatus::Unadmitted, IntakeAction::Admit) => {
                SubmissionStatus::Admitted
            }
            (SubmissionStatus::Pending | SubmissionStatus::Admitted, IntakeAction::Unadmit) => {
                SubmissionStatus::Unadmitted
            }
            (SubmissionStatus::Admitted, IntakeAction::Admit)
            | (SubmissionStatus::Unadmitted, IntakeAction::Unadmit) => {
                return Err(IntakeError::NoChange);
            }
        };
        submission.status = status;
        submission.history.push(decision);
        Ok(status)
    }

    /// Verify a decision envelope and apply it.
    ///
    /// # Errors
    ///
    /// Any error of [`IntakeDecision::verify`] or [`IntakeQueue::apply`].
    pub fn apply_envelope(
        &mut self,
        envelope: &Envelope,
        dispatch: &ProfileDispatch,
    ) -> Result<SubmissionStatus, IntakeError> {
        let decision = IntakeDecision::verify(envelope, dispatch)?;
        self.apply(decision)
    }

    /// One submission, by post URI.
    #[must_use]
    pub fn submission(&self, post_uri: &str) -> Option<&Submission> {
        self.submissions.get(post_uri)
    }

    fn with_status(&self, status: SubmissionStatus) -> Vec<&Submission> {
        let mut found: Vec<&Submission> = self
            .submissions
            .values()
            .filter(|submission| submission.status == status)
            .collect();
        found.sort_by_key(|submission| submission.queue_seq);
        found
    }

    /// The intake queue: pending submissions, oldest first.
    #[must_use]
    pub fn pending(&self) -> Vec<&Submission> {
        self.with_status(SubmissionStatus::Pending)
    }

    /// The posts on the board, in submission order.
    #[must_use]
    pub fn admitted(&self) -> Vec<&Submission> {
        self.with_status(SubmissionStatus::Admitted)
    }

    /// Submissions taken off the board or declined, in submission order.
    #[must_use]
    pub fn unadmitted(&self) -> Vec<&Submission> {
        self.with_status(SubmissionStatus::Unadmitted)
    }
}
