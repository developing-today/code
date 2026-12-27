//! Creation capabilities for curator apps (#18845 slice 1, IDEA-0487;
//! source chapter `pkgs/id/book/research/research-apps.md`, "Object- and
//! link-creating apps (curators)").
//!
//! A curator is an app whose output is new graph structure for others:
//! a viewer that files what it fetched, a bridge that imports replies.
//! The chapter names three things such an app needs beyond a
//! self-contained app's capabilities, and this module is their shape:
//!
//! - **Scope.** A [`CreationCap`] lets its holder create objects, links,
//!   or both ([`CreationRights`]) in exactly one [`Namespace`] and only
//!   of the [`ObjectKind`]s it names. Attenuation only narrows: fewer
//!   kinds, fewer rights, a smaller quota, an earlier expiry. The
//!   namespace and the grant it descends from are fixed at issuance.
//! - **Travelling provenance.** A world's journal records the world's
//!   own acts, but a curator's acts land in *other* namespaces, so the
//!   record must travel with the object. Every allowed creation yields a
//!   [`Provenance`] naming the grant, the holder, the namespace, the
//!   kind, the act, and the [`SourceEvent`] (the fetch capture or the
//!   bridged message) it came from, with a stable [`Provenance::digest`].
//! - **Quota.** Creation is the cheapest spam vector there is, so every
//!   grant carries a creation quota. [`CreationLedger`] counts creations
//!   per grant (an attenuated copy draws on its grant's count, so a copy
//!   can never create more than the original allowed), and exhaustion is
//!   a visible capability event: the refusal carries a [`QuotaExhausted`]
//!   record, and the ledger keeps the first one per grant for the host to
//!   journal. Nothing is dropped silently.
//!
//! This is the capability shape only. It carries no app wiring: the
//! gemini-viewer curator and the irc bridge (slices 2 and 3 of #18845)
//! declare against it, and journaling the events is the host's job.
//!
//! Time uses the crate's idiom: unix seconds as `u64`, and a cap is
//! expired at or after its `expires_at` instant (as in `agent_delegation`
//! and `query_cap`).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Longest accepted [`Namespace`], in bytes.
pub const MAX_NAMESPACE_LEN: usize = 128;
/// Longest accepted [`ObjectKind`], in bytes.
pub const MAX_KIND_LEN: usize = 64;

/// A namespace a curator may create in: non-empty, at most
/// [`MAX_NAMESPACE_LEN`] bytes of ASCII letters, digits, and `.`, `_`,
/// `-`, `/`, `:`, with no empty `/`-separated segment.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Namespace(String);

impl Namespace {
    /// Validate and wrap a namespace name.
    ///
    /// # Errors
    ///
    /// [`NameError`] when the name is empty, too long, carries a
    /// character outside the allowed set, or has an empty segment.
    pub fn new(name: &str) -> Result<Self, NameError> {
        check_name(name, MAX_NAMESPACE_LEN, |c| {
            c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | ':')
        })?;
        if name.split('/').any(str::is_empty) {
            return Err(NameError::EmptySegment);
        }
        Ok(Self(name.to_owned()))
    }

    /// The namespace name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Namespace {
    type Error = NameError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(&value)
    }
}

impl From<Namespace> for String {
    fn from(value: Namespace) -> Self {
        value.0
    }
}

impl fmt::Display for Namespace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// An object (or link) kind a curator may create: non-empty, at most
/// [`MAX_KIND_LEN`] bytes of lowercase ASCII letters, digits, and `.`,
/// `_`, `-`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ObjectKind(String);

impl ObjectKind {
    /// Validate and wrap a kind name.
    ///
    /// # Errors
    ///
    /// [`NameError`] when the name is empty, too long, or carries a
    /// character outside the allowed set.
    pub fn new(name: &str) -> Result<Self, NameError> {
        check_name(name, MAX_KIND_LEN, |c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '_' | '-')
        })?;
        Ok(Self(name.to_owned()))
    }

    /// The kind name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ObjectKind {
    type Error = NameError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(&value)
    }
}

impl From<ObjectKind> for String {
    fn from(value: ObjectKind) -> Self {
        value.0
    }
}

impl fmt::Display for ObjectKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn check_name(name: &str, max: usize, allowed: impl Fn(char) -> bool) -> Result<(), NameError> {
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if name.len() > max {
        return Err(NameError::TooLong {
            len: name.len(),
            max,
        });
    }
    if let Some(c) = name.chars().find(|c| !allowed(*c)) {
        return Err(NameError::BadChar(c));
    }
    Ok(())
}

/// Why a [`Namespace`] or [`ObjectKind`] name was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    /// The name is empty.
    Empty,
    /// The name is longer than the limit.
    TooLong {
        /// The name's length in bytes.
        len: usize,
        /// The limit in bytes.
        max: usize,
    },
    /// The name carries a character outside the allowed set.
    BadChar(char),
    /// A namespace has an empty `/`-separated segment.
    EmptySegment,
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("name is empty"),
            Self::TooLong { len, max } => {
                write!(f, "name is {len} bytes, over the {max}-byte limit")
            }
            Self::BadChar(c) => write!(f, "name carries the disallowed character {c:?}"),
            Self::EmptySegment => f.write_str("namespace has an empty segment"),
        }
    }
}

impl std::error::Error for NameError {}

/// What a creation capability allows: creating objects, creating links,
/// or both. A set of two bits with subset arithmetic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CreationRights(u8);

impl CreationRights {
    /// No rights.
    pub const NONE: Self = Self(0);
    /// Create new objects of a granted kind.
    pub const OBJECTS: Self = Self(0b01);
    /// Create links of a granted kind between objects.
    pub const LINKS: Self = Self(0b10);
    /// Both objects and links.
    pub const ALL: Self = Self(0b11);

    /// The set from raw bits, refusing unknown bits.
    #[must_use]
    pub const fn from_bits(bits: u8) -> Option<Self> {
        if bits & !Self::ALL.0 == 0 {
            Some(Self(bits))
        } else {
            None
        }
    }

    /// The raw bits.
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Whether every right in `other` is in `self`.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// The union of two sets.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// A grant's identity: the digest of its issuance. Every attenuated copy
/// carries its grant's id, so the quota ledger counts them together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct GrantId(pub [u8; 32]);

impl fmt::Display for GrantId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for byte in &self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

/// A creation capability: the authority to create objects and/or links
/// of the named kinds in one namespace, up to a quota, until an expiry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreationCap {
    /// The grant this cap is, or descends from by attenuation.
    pub grant: GrantId,
    /// The app (or principal) the grant was issued to.
    pub holder: String,
    /// The one namespace creations may land in.
    pub namespace: Namespace,
    /// The kinds that may be created. Never empty.
    pub kinds: BTreeSet<ObjectKind>,
    /// Whether objects, links, or both may be created.
    pub rights: CreationRights,
    /// Creations allowed through this cap, counted per grant by
    /// [`CreationLedger`].
    pub quota: u64,
    /// Expiry instant, unix seconds. At or after it the cap creates
    /// nothing.
    pub expires_at: u64,
}

/// The parameters of a fresh grant, before its id is derived.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreationGrant {
    /// The app (or principal) the grant is issued to.
    pub holder: String,
    /// The one namespace creations may land in.
    pub namespace: Namespace,
    /// The kinds that may be created.
    pub kinds: BTreeSet<ObjectKind>,
    /// Whether objects, links, or both may be created.
    pub rights: CreationRights,
    /// Creations allowed under the grant.
    pub quota: u64,
    /// Expiry instant, unix seconds.
    pub expires_at: u64,
    /// The issuer's nonce, so two grants with equal parameters stay
    /// distinct grants with distinct quota counts.
    pub nonce: u64,
}

/// Why an issuance was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueError {
    /// The holder is empty.
    EmptyHolder,
    /// The grant names no kind, so it could create nothing.
    NoKinds,
    /// The grant carries no right, so it could create nothing.
    NoRights,
}

impl fmt::Display for IssueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::EmptyHolder => "creation grant has an empty holder",
            Self::NoKinds => "creation grant names no object kind",
            Self::NoRights => "creation grant carries no right",
        })
    }
}

impl std::error::Error for IssueError {}

impl CreationCap {
    /// Issue a fresh grant. Its [`GrantId`] is the SHA-256 of every
    /// issuance parameter, the nonce included.
    ///
    /// # Errors
    ///
    /// [`IssueError`] when the grant has an empty holder, no kind, or no
    /// right.
    pub fn issue(grant: CreationGrant) -> Result<Self, IssueError> {
        if grant.holder.is_empty() {
            return Err(IssueError::EmptyHolder);
        }
        if grant.kinds.is_empty() {
            return Err(IssueError::NoKinds);
        }
        if grant.rights == CreationRights::NONE {
            return Err(IssueError::NoRights);
        }
        let mut hasher = Sha256::new();
        hasher.update(b"id-caps/creation-grant/v1\0");
        for part in [grant.holder.as_bytes(), grant.namespace.as_str().as_bytes()] {
            hasher.update((part.len() as u64).to_be_bytes());
            hasher.update(part);
        }
        hasher.update((grant.kinds.len() as u64).to_be_bytes());
        for kind in &grant.kinds {
            hasher.update((kind.as_str().len() as u64).to_be_bytes());
            hasher.update(kind.as_str().as_bytes());
        }
        hasher.update([grant.rights.bits()]);
        hasher.update(grant.quota.to_be_bytes());
        hasher.update(grant.expires_at.to_be_bytes());
        hasher.update(grant.nonce.to_be_bytes());
        Ok(Self {
            grant: GrantId(hasher.finalize().into()),
            holder: grant.holder,
            namespace: grant.namespace,
            kinds: grant.kinds,
            rights: grant.rights,
            quota: grant.quota,
            expires_at: grant.expires_at,
        })
    }

    /// Whether the cap has expired at `now` (unix seconds).
    #[must_use]
    pub const fn is_expired(&self, now: u64) -> bool {
        now >= self.expires_at
    }

    /// A narrowed copy of this cap. Every field of `narrow` left `None`
    /// keeps this cap's value; every field given must be no wider than
    /// this cap's. The grant, holder, and namespace never change.
    ///
    /// # Errors
    ///
    /// [`AttenuateError`] naming the first field that would widen, or
    /// that would leave the copy unable to create anything.
    pub fn attenuate(&self, narrow: &Attenuation) -> Result<Self, AttenuateError> {
        let kinds = match &narrow.kinds {
            Some(kinds) => {
                if kinds.is_empty() {
                    return Err(AttenuateError::NoKinds);
                }
                if let Some(extra) = kinds.iter().find(|k| !self.kinds.contains(*k)) {
                    return Err(AttenuateError::KindNotHeld(extra.clone()));
                }
                kinds.clone()
            }
            None => self.kinds.clone(),
        };
        let rights = match narrow.rights {
            Some(rights) => {
                if rights == CreationRights::NONE {
                    return Err(AttenuateError::NoRights);
                }
                if !self.rights.contains(rights) {
                    return Err(AttenuateError::RightsNotHeld {
                        held: self.rights,
                        requested: rights,
                    });
                }
                rights
            }
            None => self.rights,
        };
        let quota = match narrow.quota {
            Some(quota) if quota > self.quota => {
                return Err(AttenuateError::LargerQuota {
                    held: self.quota,
                    requested: quota,
                });
            }
            Some(quota) => quota,
            None => self.quota,
        };
        let expires_at = match narrow.expires_at {
            Some(at) if at > self.expires_at => {
                return Err(AttenuateError::LaterExpiry {
                    held: self.expires_at,
                    requested: at,
                });
            }
            Some(at) => at,
            None => self.expires_at,
        };
        Ok(Self {
            grant: self.grant,
            holder: self.holder.clone(),
            namespace: self.namespace.clone(),
            kinds,
            rights,
            quota,
            expires_at,
        })
    }
}

/// The narrowing asked of [`CreationCap::attenuate`]. `None` keeps the
/// held value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Attenuation {
    /// A subset of the held kinds.
    pub kinds: Option<BTreeSet<ObjectKind>>,
    /// A subset of the held rights.
    pub rights: Option<CreationRights>,
    /// A quota no larger than the held one.
    pub quota: Option<u64>,
    /// An expiry no later than the held one.
    pub expires_at: Option<u64>,
}

/// Why an attenuation was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttenuateError {
    /// The narrowed copy would name no kind.
    NoKinds,
    /// The narrowed copy names a kind this cap does not hold.
    KindNotHeld(ObjectKind),
    /// The narrowed copy would carry no right.
    NoRights,
    /// The narrowed copy asks for a right this cap does not hold.
    RightsNotHeld {
        /// The rights this cap holds.
        held: CreationRights,
        /// The rights asked for.
        requested: CreationRights,
    },
    /// The narrowed copy asks for a larger quota.
    LargerQuota {
        /// This cap's quota.
        held: u64,
        /// The quota asked for.
        requested: u64,
    },
    /// The narrowed copy asks for a later expiry.
    LaterExpiry {
        /// This cap's expiry.
        held: u64,
        /// The expiry asked for.
        requested: u64,
    },
}

impl fmt::Display for AttenuateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoKinds => f.write_str("attenuated cap would name no kind"),
            Self::KindNotHeld(kind) => {
                write!(f, "attenuated cap names kind {kind}, which is not held")
            }
            Self::NoRights => f.write_str("attenuated cap would carry no right"),
            Self::RightsNotHeld { held, requested } => write!(
                f,
                "attenuated cap asks for rights {:#04b}, holder has {:#04b}",
                requested.bits(),
                held.bits()
            ),
            Self::LargerQuota { held, requested } => {
                write!(
                    f,
                    "attenuated cap asks for quota {requested}, holder has {held}"
                )
            }
            Self::LaterExpiry { held, requested } => {
                write!(
                    f,
                    "attenuated cap asks to expire at {requested}, holder expires at {held}"
                )
            }
        }
    }
}

impl std::error::Error for AttenuateError {}

/// The event a creation came from. Provenance names it so a reader of
/// the created object can trace it back to what was fetched or bridged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all = "snake_case", deny_unknown_fields)]
pub enum SourceEvent {
    /// A fetch: the source fetched and the content id of its capture.
    Fetch {
        /// The fetched source, as the app's declared source set names it.
        url: String,
        /// The SHA-256 of the captured bytes.
        capture: [u8; 32],
    },
    /// A bridged message from an external system.
    Bridge {
        /// The external network or system, e.g. an IRC network.
        network: String,
        /// The message's id in that system.
        message_id: String,
    },
}

/// The act a creation request asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreationAct {
    /// Create an object.
    Object,
    /// Create a link.
    Link,
}

impl CreationAct {
    /// The right this act needs.
    #[must_use]
    pub const fn right(self) -> CreationRights {
        match self {
            Self::Object => CreationRights::OBJECTS,
            Self::Link => CreationRights::LINKS,
        }
    }
}

/// One creation asked of a [`CreationLedger`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreationRequest {
    /// The namespace the new object or link lands in.
    pub namespace: Namespace,
    /// The kind of the new object or link.
    pub kind: ObjectKind,
    /// Object or link.
    pub act: CreationAct,
    /// What the creation came from.
    pub source: SourceEvent,
}

/// The record that travels with a created object: who created it under
/// which grant, where, of what kind, and from what source event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    /// The grant the creation drew on.
    pub grant: GrantId,
    /// The grant's holder.
    pub holder: String,
    /// The namespace the creation landed in.
    pub namespace: Namespace,
    /// The created object's or link's kind.
    pub kind: ObjectKind,
    /// Object or link.
    pub act: CreationAct,
    /// The fetch or bridge event the creation came from.
    pub source: SourceEvent,
    /// When the creation was allowed, unix seconds.
    pub created_at: u64,
    /// The creation's position under its grant, from 1.
    pub sequence: u64,
}

impl Provenance {
    /// A stable SHA-256 over the record's canonical JSON, for a created
    /// object to cite.
    #[must_use]
    pub fn digest(&self) -> [u8; 32] {
        let canonical = serde_json::to_vec(self).unwrap_or_default();
        let mut hasher = Sha256::new();
        hasher.update(b"id-caps/creation-provenance/v1\0");
        hasher.update(canonical);
        hasher.finalize().into()
    }
}

/// The visible capability event raised when a grant's creation quota is
/// spent: the host journals it, and every refused creation carries it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuotaExhausted {
    /// The grant whose quota is spent.
    pub grant: GrantId,
    /// The grant's holder.
    pub holder: String,
    /// The namespace of the refused creation.
    pub namespace: Namespace,
    /// The quota of the cap that was presented.
    pub quota: u64,
    /// Creations already counted against the grant.
    pub used: u64,
    /// When the refusal happened, unix seconds.
    pub at: u64,
}

/// Why a creation was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CreationDenial {
    /// The cap expired at or before the request.
    Expired {
        /// The cap's expiry.
        expires_at: u64,
        /// The request instant.
        now: u64,
    },
    /// The request targets another namespace.
    WrongNamespace {
        /// The cap's namespace.
        held: Namespace,
        /// The namespace asked for.
        requested: Namespace,
    },
    /// The cap does not grant the requested kind.
    KindNotGranted(ObjectKind),
    /// The cap does not grant the requested act.
    ActNotGranted(CreationAct),
    /// The grant's quota is spent. Carries the visible event.
    QuotaExhausted(QuotaExhausted),
}

impl fmt::Display for CreationDenial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Expired { expires_at, now } => {
                write!(f, "creation cap expired at {expires_at}, request at {now}")
            }
            Self::WrongNamespace { held, requested } => {
                write!(f, "creation cap is for namespace {held}, not {requested}")
            }
            Self::KindNotGranted(kind) => write!(f, "creation cap does not grant kind {kind}"),
            Self::ActNotGranted(act) => write!(f, "creation cap does not grant {act:?} creation"),
            Self::QuotaExhausted(event) => write!(
                f,
                "creation quota of grant {} is spent ({} of {})",
                event.grant, event.used, event.quota
            ),
        }
    }
}

impl std::error::Error for CreationDenial {}

/// Counts creations per grant and decides each request. One ledger per
/// host; a refused request changes no count.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CreationLedger {
    used: BTreeMap<GrantId, u64>,
    exhausted: Vec<QuotaExhausted>,
}

impl CreationLedger {
    /// An empty ledger.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creations counted against `grant` so far.
    #[must_use]
    pub fn used(&self, grant: &GrantId) -> u64 {
        self.used.get(grant).copied().unwrap_or(0)
    }

    /// The first quota-exhaustion event of each grant, in the order they
    /// happened, for the host to journal.
    #[must_use]
    pub fn exhaustion_events(&self) -> &[QuotaExhausted] {
        &self.exhausted
    }

    /// Decide `request` under `cap` at `now`. Checks run in a fixed
    /// order: expiry, namespace, kind, act, then quota. An allowed
    /// creation is counted against the cap's grant and returns the
    /// provenance that must travel with the created object.
    ///
    /// # Errors
    ///
    /// [`CreationDenial`] naming the first check that failed.
    pub fn authorize(
        &mut self,
        cap: &CreationCap,
        request: &CreationRequest,
        now: u64,
    ) -> Result<Provenance, CreationDenial> {
        if cap.is_expired(now) {
            return Err(CreationDenial::Expired {
                expires_at: cap.expires_at,
                now,
            });
        }
        if request.namespace != cap.namespace {
            return Err(CreationDenial::WrongNamespace {
                held: cap.namespace.clone(),
                requested: request.namespace.clone(),
            });
        }
        if !cap.kinds.contains(&request.kind) {
            return Err(CreationDenial::KindNotGranted(request.kind.clone()));
        }
        if !cap.rights.contains(request.act.right()) {
            return Err(CreationDenial::ActNotGranted(request.act));
        }
        let used = self.used(&cap.grant);
        if used >= cap.quota {
            let event = QuotaExhausted {
                grant: cap.grant,
                holder: cap.holder.clone(),
                namespace: cap.namespace.clone(),
                quota: cap.quota,
                used,
                at: now,
            };
            if !self.exhausted.iter().any(|seen| seen.grant == cap.grant) {
                self.exhausted.push(event.clone());
            }
            return Err(CreationDenial::QuotaExhausted(event));
        }
        let sequence = used + 1;
        self.used.insert(cap.grant, sequence);
        Ok(Provenance {
            grant: cap.grant,
            holder: cap.holder.clone(),
            namespace: cap.namespace.clone(),
            kind: request.kind.clone(),
            act: request.act,
            source: request.source.clone(),
            created_at: now,
            sequence,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_tests {
    use super::*;

    #[test]
    fn test_source_event_and_quota_exhausted_roundtrip_and_reject_unknown_fields() {
        let src = SourceEvent::Bridge {
            network: "irc".to_owned(),
            message_id: "msg-1".to_owned(),
        };
        let mut src_val = serde_json::to_value(&src).unwrap();
        let src_rt: SourceEvent = serde_json::from_value(src_val.clone()).unwrap();
        assert_eq!(src_rt, src);

        src_val
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        let err_src = serde_json::from_value::<SourceEvent>(src_val).unwrap_err();
        assert!(
            err_src.to_string().contains("unknown field"),
            "unexpected SourceEvent error: {err_src}"
        );

        let exhausted = QuotaExhausted {
            grant: GrantId([4u8; 32]),
            holder: "app.curator".to_owned(),
            namespace: Namespace::new("notes/public").unwrap(),
            quota: 10,
            used: 10,
            at: 1_700_000_000,
        };
        let mut ex_val = serde_json::to_value(&exhausted).unwrap();
        let ex_rt: QuotaExhausted = serde_json::from_value(ex_val.clone()).unwrap();
        assert_eq!(ex_rt, exhausted);

        ex_val
            .as_object_mut()
            .unwrap()
            .insert("injected".to_owned(), serde_json::json!(true));
        let err_ex = serde_json::from_value::<QuotaExhausted>(ex_val).unwrap_err();
        assert!(
            err_ex.to_string().contains("unknown field"),
            "unexpected QuotaExhausted error: {err_ex}"
        );
    }

    #[test]
    fn test_creation_cap_and_provenance_reject_unknown_fields() {
        let injected = r#"{"injected":true}"#;
        for err in [
            serde_json::from_str::<CreationCap>(injected).unwrap_err(),
            serde_json::from_str::<Provenance>(injected).unwrap_err(),
            serde_json::from_str::<QuotaExhausted>(injected).unwrap_err(),
        ] {
            assert!(
                err.to_string().contains("unknown field"),
                "unexpected error: {err}"
            );
        }
    }
}
