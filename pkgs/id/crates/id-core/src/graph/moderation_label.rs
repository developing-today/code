//! Signed `id.label/1` moderation labels and local label subscriptions
//! (#21550, IDEA-0598; Track I §4.4, the third layer of the composable
//! moderation architecture).
//!
//! A labeler is an ordinary key, usually an ordinary ID app, that
//! publishes advisory [`Label`]s about `id://` objects, worlds or
//! accounts. A label is one canonical CBOR payload in a signed envelope
//! under the [`LABEL_DOMAIN`] domain: the labeler key (`src`), the target
//! URI, an optional pin to one version of the target (`target_hash`), the
//! label value (`val`), whether this label retracts an earlier one
//! (`neg`), an optional reason category, a creation time (`cts`) and an
//! optional expiry (`exp`). The envelope must be signed by `src`, so a
//! label cannot be issued in another labeler's name.
//!
//! A label decides nothing by itself. Each user keeps their own
//! [`LabelSubscriptions`]: which labelers they follow and what each of a
//! labeler's values means to them (`hide | blur | collapse | warn |
//! allow`). [`LabelSubscriptions::resolve`] turns the verified labels
//! seen for one object into one [`LabelAction`] for this user:
//!
//! - labels from labelers they do not follow are ignored;
//! - a label pinned to another version of the object is ignored, and so
//!   is a pinned label when the caller does not know which version it
//!   holds;
//! - an expired label, or one created further in the future than the
//!   allowed clock skew, is ignored;
//! - for each labeler and value, only the latest label counts; when it
//!   is a `neg` retraction, that value no longer applies (a retraction
//!   and a label with the same `cts` resolve to the retraction);
//! - a value the user has not mapped is ignored, which is the same as
//!   mapping it to `allow`;
//! - of what remains, the most severe action wins, in the order
//!   `hide > blur > collapse > warn > allow`.
//!
//! This keeps the hosting layer (#2091 federated deletes) and the world
//! governance layer separate from labels: nothing here deletes, hides or
//! refuses bytes for anyone but the user whose subscriptions resolved it.

use std::collections::BTreeMap;
use std::fmt;

use ed25519_dalek::SigningKey;

use crate::canonical_cbor::{Value, decode_canonical, encode_canonical};
use crate::hash_profile::ProfileDispatch;
use crate::id_shape::HashProfile;
use crate::signed_envelope::{Body, Envelope, EnvelopeError, PayloadId, SUITE_ED25519};

/// Signing domain, and the record name, of a moderation label.
pub const LABEL_DOMAIN: &str = "id.label/1";
/// Signing context of a moderation label.
pub const LABEL_CONTEXT: &str = "id/moderation-label";
/// Payload version.
pub const LABEL_VERSION: u64 = 1;
/// Longest target URI, in bytes.
pub const MAX_TARGET_URI_BYTES: usize = 1024;
/// Longest label value or reason category, in bytes.
pub const MAX_VALUE_BYTES: usize = 128;
/// Profile that names label payloads.
pub const LABEL_PAYLOAD_PROFILE: HashProfile = HashProfile::RawBlake3_256;

/// Why a label was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LabelError {
    /// A field is missing, out of range or not canonical.
    Malformed(&'static str),
    /// The envelope is not an `id.label/1` record.
    WrongDomain(String),
    /// The envelope was signed by a key other than the label's `src`.
    WrongSigner,
    /// The envelope does not verify.
    Envelope(EnvelopeError),
}

impl fmt::Display for LabelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(what) => write!(f, "malformed label: {what}"),
            Self::WrongDomain(domain) => write!(f, "not an {LABEL_DOMAIN} record: {domain}"),
            Self::WrongSigner => write!(f, "label is not signed by its labeler"),
            Self::Envelope(error) => write!(f, "label envelope does not verify: {error}"),
        }
    }
}

impl std::error::Error for LabelError {}

impl From<EnvelopeError> for LabelError {
    fn from(error: EnvelopeError) -> Self {
        Self::Envelope(error)
    }
}

/// One advisory label from one labeler about one object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Label {
    src: [u8; 32],
    /// The labelled object, world or account, as an `id://` URI.
    pub target_uri: String,
    /// The one version of the target this label is about, or `None` for
    /// every version.
    pub target_hash: Option<[u8; 32]>,
    /// The label value, such as `spam` or `!hide`.
    pub val: String,
    /// True when this label retracts the same labeler's earlier label
    /// with the same target and value.
    pub neg: bool,
    /// An optional reason category, such as `harassment`.
    pub reason_cat: Option<String>,
    /// Creation time, UTC Unix seconds.
    pub cts: u64,
    /// Expiry, UTC Unix seconds, or `None` for no expiry.
    pub exp: Option<u64>,
}

/// The fields of a new label, apart from its labeler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelFields {
    /// See [`Label::target_uri`].
    pub target_uri: String,
    /// See [`Label::target_hash`].
    pub target_hash: Option<[u8; 32]>,
    /// See [`Label::val`].
    pub val: String,
    /// See [`Label::neg`].
    pub neg: bool,
    /// See [`Label::reason_cat`].
    pub reason_cat: Option<String>,
    /// See [`Label::cts`].
    pub cts: u64,
    /// See [`Label::exp`].
    pub exp: Option<u64>,
}

/// True for 1 to 128 bytes of lowercase ASCII letters, digits and `-`,
/// optionally after one leading `!` (the `ATProto` convention for values a
/// labeler means as system-level, such as `!hide`).
fn is_label_word(word: &str) -> bool {
    let body = word.strip_prefix('!').unwrap_or(word);
    !body.is_empty()
        && word.len() <= MAX_VALUE_BYTES
        && body.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit())
        && body
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl Label {
    /// A label from `src` with these fields.
    ///
    /// # Errors
    ///
    /// [`LabelError::Malformed`] for a target that is not an `id://` URI
    /// of at most 1024 bytes with no whitespace or control characters, a
    /// value or reason category outside the label alphabet, or an expiry
    /// that is not after the creation time.
    pub fn new(src: [u8; 32], fields: LabelFields) -> Result<Self, LabelError> {
        let LabelFields {
            target_uri,
            target_hash,
            val,
            neg,
            reason_cat,
            cts,
            exp,
        } = fields;
        if !target_uri.starts_with("id://")
            || target_uri.len() <= "id://".len()
            || target_uri.len() > MAX_TARGET_URI_BYTES
            || target_uri
                .chars()
                .any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(LabelError::Malformed(
                "target_uri must be an id:// URI of at most 1024 bytes",
            ));
        }
        if !is_label_word(&val) {
            return Err(LabelError::Malformed(
                "val must be 1 to 128 bytes of a-z, 0-9 and -, optionally after one !",
            ));
        }
        if let Some(reason) = &reason_cat
            && (reason.starts_with('!') || !is_label_word(reason))
        {
            return Err(LabelError::Malformed(
                "reason_cat must be 1 to 128 bytes of a-z, 0-9 and -",
            ));
        }
        if let Some(exp) = exp
            && exp <= cts
        {
            return Err(LabelError::Malformed("exp must be after cts"));
        }
        Ok(Self {
            src,
            target_uri,
            target_hash,
            val,
            neg,
            reason_cat,
            cts,
            exp,
        })
    }

    /// The labeler's public key.
    #[must_use]
    pub const fn src(&self) -> &[u8; 32] {
        &self.src
    }

    fn to_value(&self) -> Value {
        Value::Array(vec![
            Value::UInt(LABEL_VERSION),
            Value::Text(LABEL_DOMAIN.to_owned()),
            Value::Bytes(self.src.to_vec()),
            Value::Text(self.target_uri.clone()),
            self.target_hash
                .map_or(Value::Null, |hash| Value::Bytes(hash.to_vec())),
            Value::Text(self.val.clone()),
            Value::Bool(self.neg),
            self.reason_cat
                .as_ref()
                .map_or(Value::Null, |reason| Value::Text(reason.clone())),
            Value::UInt(self.cts),
            self.exp.map_or(Value::Null, Value::UInt),
        ])
    }

    /// The canonical payload bytes the labeler signs.
    ///
    /// # Errors
    ///
    /// [`LabelError::Malformed`] when a field cannot be encoded.
    pub fn to_bytes(&self) -> Result<Vec<u8>, LabelError> {
        encode_canonical(&self.to_value()).map_err(|_error| LabelError::Malformed("encoding"))
    }

    /// Decodes a label from its canonical payload bytes.
    ///
    /// # Errors
    ///
    /// [`LabelError::Malformed`] for any other shape, version or domain,
    /// a field [`Label::new`] refuses, or a non-canonical encoding.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, LabelError> {
        let Ok(Value::Array(items)) = decode_canonical(bytes) else {
            return Err(LabelError::Malformed("label must be an array"));
        };
        let [
            Value::UInt(LABEL_VERSION),
            Value::Text(domain),
            Value::Bytes(src),
            Value::Text(target_uri),
            target_hash,
            Value::Text(val),
            Value::Bool(neg),
            reason_cat,
            Value::UInt(cts),
            exp,
        ] = items.as_slice()
        else {
            return Err(LabelError::Malformed("label shape or version"));
        };
        if domain != LABEL_DOMAIN {
            return Err(LabelError::WrongDomain(domain.clone()));
        }
        let src = <[u8; 32]>::try_from(src.as_slice())
            .map_err(|_error| LabelError::Malformed("src must be 32 bytes"))?;
        let target_hash = match target_hash {
            Value::Null => None,
            Value::Bytes(hash) => Some(
                <[u8; 32]>::try_from(hash.as_slice())
                    .map_err(|_error| LabelError::Malformed("target_hash must be 32 bytes"))?,
            ),
            _ => return Err(LabelError::Malformed("target_hash must be bytes or null")),
        };
        let reason_cat = match reason_cat {
            Value::Null => None,
            Value::Text(reason) => Some(reason.clone()),
            _ => return Err(LabelError::Malformed("reason_cat must be text or null")),
        };
        let exp = match exp {
            Value::Null => None,
            Value::UInt(exp) => Some(*exp),
            _ => return Err(LabelError::Malformed("exp must be an integer or null")),
        };
        let label = Self::new(
            src,
            LabelFields {
                target_uri: target_uri.clone(),
                target_hash,
                val: val.clone(),
                neg: *neg,
                reason_cat,
                cts: *cts,
                exp,
            },
        )?;
        if label.to_bytes()? != bytes {
            return Err(LabelError::Malformed("payload is not canonical"));
        }
        Ok(label)
    }

    /// The labeler's signed envelope over this label.
    ///
    /// # Errors
    ///
    /// [`LabelError::WrongSigner`] when `key` is not the label's `src`,
    /// or an encoding or signing error.
    pub fn sign(&self, signer_id: &str, key: &SigningKey) -> Result<Envelope, LabelError> {
        if key.verifying_key().to_bytes() != self.src {
            return Err(LabelError::WrongSigner);
        }
        let payload = self.to_bytes()?;
        let body = Body {
            domain: LABEL_DOMAIN.to_owned(),
            context: LABEL_CONTEXT.to_owned(),
            subject: None,
            graph: None,
            predecessor: None,
            signer_id: signer_id.to_owned(),
            key: self.src,
            suite: SUITE_ED25519.to_owned(),
            payload_id: PayloadId::of(LABEL_PAYLOAD_PROFILE, &payload)
                .map_err(EnvelopeError::from)?,
            payload_length: payload.len() as u64,
        };
        Ok(Envelope::sign(body, payload, key)?)
    }

    /// Verifies a label envelope and returns its label.
    ///
    /// # Errors
    ///
    /// [`LabelError::WrongDomain`] for another domain or context,
    /// [`LabelError::Envelope`] when the envelope does not verify,
    /// [`LabelError::Malformed`] for a bad payload, and
    /// [`LabelError::WrongSigner`] when the signer is not `src`.
    pub fn verify(envelope: &Envelope, dispatch: &ProfileDispatch) -> Result<Self, LabelError> {
        if envelope.body.domain != LABEL_DOMAIN {
            return Err(LabelError::WrongDomain(envelope.body.domain.clone()));
        }
        if envelope.body.context != LABEL_CONTEXT {
            return Err(LabelError::WrongDomain(envelope.body.context.clone()));
        }
        envelope.verify(dispatch)?;
        let label = Self::from_bytes(&envelope.payload)?;
        if label.src != envelope.body.key {
            return Err(LabelError::WrongSigner);
        }
        Ok(label)
    }

    const fn live_at(&self, now: u64, skew: u64) -> bool {
        if self.cts > now.saturating_add(skew) {
            return false;
        }
        match self.exp {
            Some(exp) => exp > now,
            None => true,
        }
    }
}

/// What a user's client does with an object a label applies to, from
/// least to most severe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum LabelAction {
    /// Show it as if unlabelled.
    #[default]
    Allow,
    /// Show it with a notice naming the label.
    Warn,
    /// Fold it away behind a one-line placeholder the user can open.
    Collapse,
    /// Obscure its media until the user chooses to see it.
    Blur,
    /// Leave it out entirely.
    Hide,
}

impl LabelAction {
    /// The action's wire name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Allow => "allow",
            Self::Warn => "warn",
            Self::Collapse => "collapse",
            Self::Blur => "blur",
            Self::Hide => "hide",
        }
    }

    /// Parses a wire name.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "allow" => Some(Self::Allow),
            "warn" => Some(Self::Warn),
            "collapse" => Some(Self::Collapse),
            "blur" => Some(Self::Blur),
            "hide" => Some(Self::Hide),
            _ => None,
        }
    }
}

impl fmt::Display for LabelAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The labels that decided a [`Resolution`]: each labeler and value
/// whose mapped action equals the winning action.
pub type DecidingLabels = Vec<([u8; 32], String)>;

/// One object's effective action for one user, and why.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Resolution {
    /// The most severe action any live, followed, mapped label asks for.
    pub action: LabelAction,
    /// The labeler and value pairs that ask for [`Resolution::action`],
    /// in labeler then value order. Empty when the action is `Allow`.
    pub because: DecidingLabels,
}

/// One user's followed labelers and what each value means to them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LabelSubscriptions {
    labelers: BTreeMap<[u8; 32], BTreeMap<String, LabelAction>>,
    /// How far into the future a label's `cts` may be and still count,
    /// in seconds.
    pub clock_skew_secs: u64,
}

impl Default for LabelSubscriptions {
    fn default() -> Self {
        Self::new()
    }
}

impl LabelSubscriptions {
    /// No labelers followed, with a five-minute clock skew allowance.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            labelers: BTreeMap::new(),
            clock_skew_secs: 300,
        }
    }

    /// Follow `labeler`. Its values stay ignored until mapped.
    pub fn follow(&mut self, labeler: [u8; 32]) {
        self.labelers.entry(labeler).or_default();
    }

    /// Stop following `labeler` and forget its value mappings.
    pub fn unfollow(&mut self, labeler: &[u8; 32]) {
        self.labelers.remove(labeler);
    }

    /// True when `labeler` is followed.
    #[must_use]
    pub fn follows(&self, labeler: &[u8; 32]) -> bool {
        self.labelers.contains_key(labeler)
    }

    /// Follow `labeler` if needed and map its value `val` to `action`.
    ///
    /// # Errors
    ///
    /// [`LabelError::Malformed`] for a value outside the label alphabet.
    pub fn map(
        &mut self,
        labeler: [u8; 32],
        val: &str,
        action: LabelAction,
    ) -> Result<(), LabelError> {
        if !is_label_word(val) {
            return Err(LabelError::Malformed(
                "val must be 1 to 128 bytes of a-z, 0-9 and -, optionally after one !",
            ));
        }
        self.labelers
            .entry(labeler)
            .or_default()
            .insert(val.to_owned(), action);
        Ok(())
    }

    /// The action this user mapped for `labeler`'s `val`, if any.
    #[must_use]
    pub fn mapped(&self, labeler: &[u8; 32], val: &str) -> Option<LabelAction> {
        self.labelers.get(labeler)?.get(val).copied()
    }

    /// The effective action for the object at `target_uri`, whose version
    /// the caller holds as `target_hash` when known, from verified
    /// `labels` at time `now` (UTC Unix seconds). See the module docs for
    /// the rules.
    #[must_use]
    pub fn resolve(
        &self,
        target_uri: &str,
        target_hash: Option<&[u8; 32]>,
        labels: &[Label],
        now: u64,
    ) -> Resolution {
        // The latest label per (labeler, value); a retraction wins a tie.
        let mut latest: BTreeMap<([u8; 32], &str), &Label> = BTreeMap::new();
        for label in labels {
            if !self.follows(&label.src) || label.target_uri != target_uri {
                continue;
            }
            if let Some(pinned) = &label.target_hash
                && target_hash != Some(pinned)
            {
                continue;
            }
            if !label.live_at(now, self.clock_skew_secs) {
                continue;
            }
            let key = (label.src, label.val.as_str());
            let newer = latest
                .get(&key)
                .is_none_or(|held| (label.cts, label.neg) > (held.cts, held.neg));
            if newer {
                latest.insert(key, label);
            }
        }

        let mut resolution = Resolution::default();
        for ((src, val), label) in latest {
            if label.neg {
                continue;
            }
            let Some(action) = self.mapped(&src, val) else {
                continue;
            };
            if action == LabelAction::Allow {
                continue;
            }
            if action > resolution.action {
                resolution.action = action;
                resolution.because.clear();
            }
            if action == resolution.action {
                resolution.because.push((src, val.to_owned()));
            }
        }
        resolution
    }
}
