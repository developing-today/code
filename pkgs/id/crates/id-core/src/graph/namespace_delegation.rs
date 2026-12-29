//! Signed, leased graph-native namespace publisher delegations (#21508).
//!
//! A delegation grants one publisher key authority to publish bindings under a
//! typed path prefix. Verifying a signature does not make its signer trusted;
//! callers separately establish that the delegator is authorized. Prefix
//! checks are component-wise and use the namespace's declared comparison
//! profile. Time is supplied by callers; a lease is live exactly when
//! `now < lease_expires_at`.

use std::collections::BTreeMap;
use std::fmt;

use ed25519_dalek::SigningKey;
use unicode_normalization::UnicodeNormalization;

use super::namespace_binding::{
    BindingComparison, MAX_COMPONENT_BYTES, MAX_PATH_BYTES, MAX_PATH_COMPONENTS,
    OpenedNamespaceBinding,
};
use super::term::{ObjectRef, Term, TermError};
use crate::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};
use crate::hash_profile::ProfileDispatch;
use crate::id_shape::{HashProfile, IdShapeError};
use crate::signed_envelope::{
    Body, Envelope, EnvelopeError, EnvelopeId, LogicalGraphId, PayloadId, SUITE_ED25519,
};

/// Signing domain for graph-native namespace delegation envelopes.
pub const NAMESPACE_DELEGATION_DOMAIN: &str = "id/ns-delegation";
/// Payload schema and signed-envelope context for namespace delegations.
pub const NAMESPACE_DELEGATION_SCHEMA: &str = "id.ns.delegation/v1";
/// Hash profile for namespace-delegation payload and envelope identities.
pub const NAMESPACE_DELEGATION_ID_PROFILE: HashProfile = HashProfile::RawBlake3_256;

const REQUIRED_FIELDS: [&str; 6] = [
    "schema",
    "namespace_id",
    "prefix_components",
    "comparison",
    "delegate_key",
    "lease_expires_at",
];
const OPTIONAL_FIELDS: [&str; 1] = ["supersedes"];

/// One signed grant for a publisher key to publish bindings below a path prefix.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamespaceDelegation {
    /// The logical graph that owns this namespace.
    pub namespace_id: LogicalGraphId,
    /// Original UTF-8 spelling of each component in the delegated prefix.
    pub prefix_components: Vec<String>,
    /// Comparison profile that governs prefix containment.
    pub comparison: BindingComparison,
    /// Public key permitted to publish covered namespace bindings.
    pub delegate_key: [u8; 32],
    /// Caller-clock Unix timestamp at which this delegation expires.
    pub lease_expires_at: u64,
    /// Previous delegation record when this record renews or supersedes it.
    pub supersedes: Option<EnvelopeId>,
}

/// A verified namespace delegation and its immutable signed envelope identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenedNamespaceDelegation {
    id: EnvelopeId,
    delegation: NamespaceDelegation,
    envelope: Envelope,
}

impl OpenedNamespaceDelegation {
    /// Stable ID of this complete signed envelope.
    #[must_use]
    pub const fn id(&self) -> EnvelopeId {
        self.id
    }

    /// The decoded delegation payload.
    #[must_use]
    pub const fn delegation(&self) -> &NamespaceDelegation {
        &self.delegation
    }

    /// The exact verified envelope bytes and metadata.
    #[must_use]
    pub const fn envelope(&self) -> &Envelope {
        &self.envelope
    }

    /// Whether the signed lease is active at caller-supplied `now`.
    #[must_use]
    pub const fn is_live(&self, now: u64) -> bool {
        now < self.delegation.lease_expires_at
    }

    /// Whether this live delegation authorizes the publisher and path of a binding.
    #[must_use]
    pub fn covers_binding(&self, binding: &OpenedNamespaceBinding, now: u64) -> bool {
        let grant = &self.delegation;
        let record = binding.binding();
        self.is_live(now)
            && binding.is_live(now)
            && grant.namespace_id == record.namespace_id
            && grant.comparison == record.comparison
            && binding.envelope().body.key == grant.delegate_key
            && has_component_prefix(
                &comparison_key(&grant.prefix_components, grant.comparison),
                &comparison_key(&record.path_components, grant.comparison),
            )
    }

    /// Renew a live delegation as a signed successor, preserving scope and delegate.
    pub fn renew(
        &self,
        now: u64,
        lease_expires_at: u64,
        signer_id: &str,
        key: &SigningKey,
    ) -> Result<Self, NamespaceDelegationError> {
        if !self.is_live(now) {
            return Err(NamespaceDelegationError::Expired {
                expires_at: self.delegation.lease_expires_at,
                now,
            });
        }
        if lease_expires_at <= self.delegation.lease_expires_at {
            return Err(NamespaceDelegationError::LeaseNotExtended);
        }
        if key.verifying_key().to_bytes() != self.envelope.body.key {
            return Err(NamespaceDelegationError::WrongSigner);
        }
        let mut renewed = self.delegation.clone();
        renewed.lease_expires_at = lease_expires_at;
        renewed.supersedes = Some(self.id);
        renewed.sign(signer_id, key)
    }
}

/// Why a namespace delegation record or renewal was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NamespaceDelegationError {
    /// Canonical payload encoding or decoding failed.
    Cbor(CborError),
    /// The signed envelope was refused.
    Envelope(EnvelopeError),
    /// The record is invalid for the named field.
    Invalid {
        /// Name of the field the record is invalid for.
        field: &'static str,
        /// Description of the problem with the field.
        problem: &'static str,
    },
    /// An unknown critical payload field was found.
    UnknownField {
        /// Name of the unknown critical payload field.
        field: String,
    },
    /// The payload schema is not supported by this reader.
    UnsupportedSchema(String),
    /// The envelope names another signing domain or context.
    WrongDomain,
    /// The payload must use the declared RawBLAKE3-256 profile.
    WrongPayloadProfile,
    /// The envelope graph and payload namespace differ.
    WrongGraph,
    /// The envelope predecessor and payload supersedes field differ.
    WrongPredecessor,
    /// The delegation lease has expired at the supplied logical time.
    Expired {
        /// The logical time at which the lease expired.
        expires_at: u64,
        /// The supplied logical time the lease was checked against.
        now: u64,
    },
    /// A renewal must strictly extend the current lease.
    LeaseNotExtended,
    /// Only the verified delegator may renew this delegation.
    WrongSigner,
}

impl fmt::Display for NamespaceDelegationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cbor(error) => write!(f, "namespace delegation payload: {error}"),
            Self::Envelope(error) => write!(f, "namespace delegation envelope: {error}"),
            Self::Invalid { field, problem } => write!(f, "{field} {problem}"),
            Self::UnknownField { field } => {
                write!(f, "unknown namespace delegation field {field:?}")
            }
            Self::UnsupportedSchema(schema) => {
                write!(f, "unsupported namespace delegation schema {schema:?}")
            }
            Self::WrongDomain => f.write_str("envelope is not an id.ns.delegation/v1 record"),
            Self::WrongPayloadProfile => {
                f.write_str("namespace delegation payload profile must be raw-blake3-256")
            }
            Self::WrongGraph => f.write_str("envelope graph differs from namespace_id"),
            Self::WrongPredecessor => f.write_str("envelope predecessor differs from supersedes"),
            Self::Expired { expires_at, now } => {
                write!(f, "delegation lease expired at {expires_at} (now {now})")
            }
            Self::LeaseNotExtended => f.write_str("renewal must extend the current lease"),
            Self::WrongSigner => f.write_str("renewal signer differs from prior delegator"),
        }
    }
}

impl std::error::Error for NamespaceDelegationError {}

impl From<CborError> for NamespaceDelegationError {
    fn from(error: CborError) -> Self {
        Self::Cbor(error)
    }
}
impl From<EnvelopeError> for NamespaceDelegationError {
    fn from(error: EnvelopeError) -> Self {
        Self::Envelope(error)
    }
}
impl From<IdShapeError> for NamespaceDelegationError {
    fn from(error: IdShapeError) -> Self {
        Self::Envelope(error.into())
    }
}

impl NamespaceDelegation {
    /// Construct and validate a namespace delegation payload.
    pub fn new(
        namespace_id: LogicalGraphId,
        prefix_components: Vec<String>,
        comparison: BindingComparison,
        delegate_key: [u8; 32],
        lease_expires_at: u64,
        supersedes: Option<EnvelopeId>,
    ) -> Result<Self, NamespaceDelegationError> {
        let delegation = Self {
            namespace_id,
            prefix_components,
            comparison,
            delegate_key,
            lease_expires_at,
            supersedes,
        };
        delegation.validate()?;
        Ok(delegation)
    }

    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    fn validate(&self) -> Result<(), NamespaceDelegationError> {
        let delegate_vk = ed25519_dalek::VerifyingKey::from_bytes(&self.delegate_key)
            .map_err(|_| invalid("delegate_key", "must be a valid Ed25519 public key"))?;
        if delegate_vk.is_weak() {
            return Err(invalid(
                "delegate_key",
                "must not be a weak small-order Ed25519 public key",
            ));
        }
        if self.prefix_components.is_empty() || self.prefix_components.len() > MAX_PATH_COMPONENTS {
            return Err(invalid(
                "prefix_components",
                "must contain between 1 and 64 components",
            ));
        }
        let mut bytes = 0usize;
        for component in &self.prefix_components {
            if component.is_empty()
                || component.len() > MAX_COMPONENT_BYTES
                || component.chars().any(char::is_control)
            {
                return Err(invalid(
                    "prefix_components",
                    "components must be non-empty, at most 255 bytes, and contain no controls",
                ));
            }
            bytes = bytes
                .checked_add(component.len())
                .ok_or_else(|| invalid("prefix_components", "exceeds the path byte limit"))?;
        }
        if bytes > MAX_PATH_BYTES {
            return Err(invalid("prefix_components", "exceeds the path byte limit"));
        }
        if self.lease_expires_at == 0 {
            return Err(invalid(
                "lease_expires_at",
                "must be a positive Unix timestamp",
            ));
        }
        Ok(())
    }

    /// Canonical CBOR payload bytes, with absent optional fields omitted.
    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    pub fn payload_bytes(&self) -> Result<Vec<u8>, NamespaceDelegationError> {
        self.validate()?;
        let mut fields = vec![
            (text("schema"), text(NAMESPACE_DELEGATION_SCHEMA)),
            (
                text("namespace_id"),
                Value::Bytes(self.namespace_id.as_bytes().to_vec()),
            ),
            (
                text("prefix_components"),
                Value::Array(
                    self.prefix_components
                        .iter()
                        .map(|part| text(part))
                        .collect(),
                ),
            ),
            (text("comparison"), text(comparison_token(self.comparison))),
            (
                text("delegate_key"),
                Value::Bytes(self.delegate_key.to_vec()),
            ),
            (text("lease_expires_at"), Value::UInt(self.lease_expires_at)),
        ];
        if let Some(previous) = self.supersedes {
            fields.push((
                text("supersedes"),
                Term::Object(ObjectRef::Envelope(previous))
                    .to_value()
                    .map_err(|_| invalid("supersedes", "is not encodable"))?,
            ));
        }
        Ok(encode_canonical(&Value::Map(fields))?)
    }

    /// Decode one canonical delegation payload; unknown fields and schemas fail closed.
    pub fn from_payload(bytes: &[u8]) -> Result<Self, NamespaceDelegationError> {
        let value = decode_canonical(bytes)?;
        let fields = field_map(&value)?;
        let schema = string_field(&fields, "schema")?;
        if schema != NAMESPACE_DELEGATION_SCHEMA {
            return Err(NamespaceDelegationError::UnsupportedSchema(
                schema.to_owned(),
            ));
        }
        let namespace_id = LogicalGraphId::new(bytes32_field(&fields, "namespace_id")?);
        let prefix_components = match required(&fields, "prefix_components")? {
            Value::Array(parts) => parts
                .iter()
                .map(|part| match part {
                    Value::Text(value) => Ok(value.clone()),
                    _ => Err(invalid("prefix_components", "items must be text")),
                })
                .collect::<Result<Vec<_>, _>>()?,
            _ => return Err(invalid("prefix_components", "must be an array")),
        };
        let comparison = match string_field(&fields, "comparison")? {
            "exact" => BindingComparison::Exact,
            "nfkc-casefold" => BindingComparison::NfkcCaseFold,
            _ => return Err(invalid("comparison", "is not exact or nfkc-casefold")),
        };
        let delegate_key = bytes32_field(&fields, "delegate_key")?;
        let lease_expires_at = uint_field(&fields, "lease_expires_at")?;
        let supersedes = fields
            .get("supersedes")
            .map(|value| envelope_ref_from(value))
            .transpose()?;
        Self::new(
            namespace_id,
            prefix_components,
            comparison,
            delegate_key,
            lease_expires_at,
            supersedes,
        )
    }

    /// Sign this delegation with the delegator's key.
    pub fn sign(
        &self,
        signer_id: &str,
        key: &SigningKey,
    ) -> Result<OpenedNamespaceDelegation, NamespaceDelegationError> {
        let payload = self.payload_bytes()?;
        let body = Body {
            domain: NAMESPACE_DELEGATION_DOMAIN.to_owned(),
            context: NAMESPACE_DELEGATION_SCHEMA.to_owned(),
            subject: None,
            graph: Some(self.namespace_id),
            predecessor: self.supersedes,
            signer_id: signer_id.to_owned(),
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id: PayloadId::of(NAMESPACE_DELEGATION_ID_PROFILE, &payload)?,
            payload_length: payload.len() as u64,
        };
        let envelope = Envelope::sign(body, payload, key)?;
        let id = envelope.id(NAMESPACE_DELEGATION_ID_PROFILE)?;
        Ok(OpenedNamespaceDelegation {
            id,
            delegation: self.clone(),
            envelope,
        })
    }
}

/// Verify and decode one signed `id.ns.delegation/v1` envelope.
pub fn open(
    envelope: Envelope,
    dispatch: &ProfileDispatch,
) -> Result<OpenedNamespaceDelegation, NamespaceDelegationError> {
    if envelope.body.domain != NAMESPACE_DELEGATION_DOMAIN
        || envelope.body.context != NAMESPACE_DELEGATION_SCHEMA
    {
        return Err(NamespaceDelegationError::WrongDomain);
    }
    if envelope.body.subject.is_some() {
        return Err(invalid(
            "subject",
            "must be absent on namespace delegation envelopes",
        ));
    }
    if envelope.body.payload_id.content_id().profile() != NAMESPACE_DELEGATION_ID_PROFILE {
        return Err(NamespaceDelegationError::WrongPayloadProfile);
    }
    if envelope.body.subject.is_some() {
        return Err(invalid(
            "subject",
            "must be omitted on namespace delegations",
        ));
    }
    envelope.verify(dispatch)?;
    let delegation = NamespaceDelegation::from_payload(&envelope.payload)?;
    if envelope.body.graph != Some(delegation.namespace_id) {
        return Err(NamespaceDelegationError::WrongGraph);
    }
    if envelope.body.predecessor != delegation.supersedes {
        return Err(NamespaceDelegationError::WrongPredecessor);
    }
    let id = envelope.id(NAMESPACE_DELEGATION_ID_PROFILE)?;
    Ok(OpenedNamespaceDelegation {
        id,
        delegation,
        envelope,
    })
}

const fn comparison_token(profile: BindingComparison) -> &'static str {
    match profile {
        BindingComparison::Exact => "exact",
        BindingComparison::NfkcCaseFold => "nfkc-casefold",
    }
}

fn comparison_key(parts: &[String], profile: BindingComparison) -> Vec<String> {
    parts
        .iter()
        .map(|part| match profile {
            BindingComparison::Exact => part.clone(),
            BindingComparison::NfkcCaseFold => part.nfkc().flat_map(char::to_lowercase).collect(),
        })
        .collect()
}

fn has_component_prefix(prefix: &[String], path: &[String]) -> bool {
    path.len() >= prefix.len() && path.iter().zip(prefix).all(|(left, right)| left == right)
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}
const fn invalid(field: &'static str, problem: &'static str) -> NamespaceDelegationError {
    NamespaceDelegationError::Invalid { field, problem }
}

fn field_map(value: &Value) -> Result<BTreeMap<&str, &Value>, NamespaceDelegationError> {
    let Value::Map(entries) = value else {
        return Err(invalid("record", "must be a map"));
    };
    let mut fields = BTreeMap::new();
    for (key, value) in entries {
        let Value::Text(name) = key else {
            return Err(invalid("record", "keys must be text"));
        };
        if !REQUIRED_FIELDS.contains(&name.as_str()) && !OPTIONAL_FIELDS.contains(&name.as_str()) {
            return Err(NamespaceDelegationError::UnknownField {
                field: name.clone(),
            });
        }
        if fields.insert(name.as_str(), value).is_some() {
            return Err(invalid("record", "contains a duplicate key"));
        }
    }
    for required in REQUIRED_FIELDS {
        if !fields.contains_key(required) {
            return Err(invalid(required, "is missing"));
        }
    }
    Ok(fields)
}
fn required<'a>(
    fields: &BTreeMap<&str, &'a Value>,
    name: &'static str,
) -> Result<&'a Value, NamespaceDelegationError> {
    fields
        .get(name)
        .copied()
        .ok_or_else(|| invalid(name, "is missing"))
}
fn string_field<'a>(
    fields: &BTreeMap<&str, &'a Value>,
    name: &'static str,
) -> Result<&'a str, NamespaceDelegationError> {
    match required(fields, name)? {
        Value::Text(value) => Ok(value),
        _ => Err(invalid(name, "must be text")),
    }
}
#[allow(clippy::map_err_ignore)] // intentional discard - see #30150
fn bytes32_field(
    fields: &BTreeMap<&str, &Value>,
    name: &'static str,
) -> Result<[u8; 32], NamespaceDelegationError> {
    match required(fields, name)? {
        Value::Bytes(value) => {
            <[u8; 32]>::try_from(value.as_slice()).map_err(|_| invalid(name, "must be 32 bytes"))
        }
        _ => Err(invalid(name, "must be bytes")),
    }
}
fn uint_field(
    fields: &BTreeMap<&str, &Value>,
    name: &'static str,
) -> Result<u64, NamespaceDelegationError> {
    match required(fields, name)? {
        Value::UInt(value) => Ok(*value),
        _ => Err(invalid(name, "must be an unsigned integer")),
    }
}
fn envelope_ref_from(value: &Value) -> Result<EnvelopeId, NamespaceDelegationError> {
    match Term::from_value(value) {
        Ok(Term::Object(ObjectRef::Envelope(id))) => Ok(id),
        Ok(_)
        | Err(
            TermError::Cbor(_)
            | TermError::Malformed { .. }
            | TermError::UnknownKind(_)
            | TermError::UnknownProfile(_)
            | TermError::TooLarge { .. },
        ) => Err(invalid("supersedes", "must be a signed-envelope reference")),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::clone_on_copy)]
mod tests {
    use super::*;

    fn valid_delegate_key() -> [u8; 32] {
        SigningKey::from_bytes(&[7u8; 32])
            .verifying_key()
            .to_bytes()
    }

    #[test]
    fn rejects_weak_small_order_delegate_key() {
        let err = NamespaceDelegation::new(
            LogicalGraphId::new([1u8; 32]),
            vec!["docs".to_owned()],
            BindingComparison::Exact,
            [0u8; 32],
            1_700_000_000,
            None,
        )
        .unwrap_err();
        assert_eq!(
            err,
            NamespaceDelegationError::Invalid {
                field: "delegate_key",
                problem: "must not be a weak small-order Ed25519 public key",
            }
        );
    }

    #[test]
    fn open_rejects_unexpected_envelope_subject() {
        let signer = SigningKey::from_bytes(&[3u8; 32]);
        let delegation = NamespaceDelegation::new(
            LogicalGraphId::new([2u8; 32]),
            vec!["docs".to_owned()],
            BindingComparison::Exact,
            valid_delegate_key(),
            1_700_000_000,
            None,
        )
        .unwrap();
        let payload = delegation.payload_bytes().unwrap();
        let payload_id = PayloadId::of(NAMESPACE_DELEGATION_ID_PROFILE, &payload).unwrap();
        let body = Body {
            domain: NAMESPACE_DELEGATION_DOMAIN.to_owned(),
            context: NAMESPACE_DELEGATION_SCHEMA.to_owned(),
            subject: Some(payload_id.content_id().clone()),
            graph: Some(delegation.namespace_id),
            predecessor: None,
            signer_id: "delegator".to_owned(),
            key: signer.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id,
            payload_length: payload.len() as u64,
        };
        let envelope = Envelope::sign(body, payload, &signer).unwrap();
        let err = open(envelope, &ProfileDispatch::default()).unwrap_err();
        assert_eq!(
            err,
            NamespaceDelegationError::Invalid {
                field: "subject",
                problem: "must be absent on namespace delegation envelopes",
            }
        );
    }

    #[test]
    fn sign_and_open_accepts_valid_delegation() {
        let signer = SigningKey::from_bytes(&[5u8; 32]);
        let delegation = NamespaceDelegation::new(
            LogicalGraphId::new([4u8; 32]),
            vec!["docs".to_owned()],
            BindingComparison::Exact,
            valid_delegate_key(),
            1_700_000_000,
            None,
        )
        .unwrap();
        let signed_delegation = delegation.sign("delegator", &signer).unwrap();
        let opened = open(signed_delegation.envelope, &ProfileDispatch::default()).unwrap();
        assert_eq!(opened.delegation, delegation);
    }
}
