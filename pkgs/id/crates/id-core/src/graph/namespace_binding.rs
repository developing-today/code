//! Signed, leased namespace bindings (issue #21508; Track B §7.3–7.5).
//!
//! A binding is an upstream's signed opinion from a human path to a stable
//! [`LogicalObjectId`]. It is graph-scoped, collision-preserving, and carries
//! an explicit lease expiry. This module verifies the record and renewal
//! chain; the caller still checks that the verified publisher is authorized
//! by the selected upstream and chooses among candidates.
//!
//! Time is supplied by the caller in Unix seconds. A record is live exactly
//! when `now < lease_expires_at`; this module never reads a clock. Renewal is
//! append-only: it signs a successor that names the old envelope and preserves
//! the logical target and version policy. A pinned bookmark therefore remains
//! tied to the same logical object and exact version even after its name lease
//! expires.

use std::collections::BTreeMap;
use std::fmt;

use ed25519_dalek::SigningKey;

use super::term::{ObjectRef, Term, TermError};
use crate::canonical_cbor::{CborError, Value, decode_canonical, encode_canonical};
use crate::hash_profile::ProfileDispatch;
use crate::id_shape::{DIGEST_BYTES, HashProfile, IdShapeError};
use crate::signed_envelope::{
    Body, Envelope, EnvelopeError, EnvelopeId, LogicalGraphId, PayloadId, SUITE_ED25519,
};

/// Signing domain for namespace binding envelopes.
pub const NAMESPACE_BINDING_DOMAIN: &str = "id/ns-binding";
/// Payload schema and signed-envelope context for namespace bindings.
pub const NAMESPACE_BINDING_SCHEMA: &str = "id.ns.binding/v1";
/// Hash profile for namespace-binding payload and envelope identities.
pub const NAMESPACE_BINDING_ID_PROFILE: HashProfile = HashProfile::RawBlake3_256;
/// Maximum path components in one binding.
pub const MAX_PATH_COMPONENTS: usize = 64;
/// Maximum UTF-8 byte length of one human-name path component.
pub const MAX_COMPONENT_BYTES: usize = 255;
/// Maximum combined UTF-8 bytes of all human-name path components.
pub const MAX_PATH_BYTES: usize = 4096;

const REQUIRED_FIELDS: [&str; 7] = [
    "schema",
    "namespace_id",
    "path_components",
    "comparison",
    "target",
    "mode",
    "lease_expires_at",
];
const OPTIONAL_FIELDS: [&str; 2] = ["pinned_version", "supersedes"];

/// Stable opaque identity of a logical object, independent of its versions.
///
/// The bytes are assigned by the owning system; they are not derived from a
/// mutable content or envelope hash. The target ID remains stable when a
/// `FollowCurrent` binding advances or a `Pinned` binding's lease is renewed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LogicalObjectId([u8; DIGEST_BYTES]);

impl LogicalObjectId {
    /// An assigned logical object identifier.
    #[must_use]
    pub const fn new(bytes: [u8; DIGEST_BYTES]) -> Self {
        Self(bytes)
    }

    /// Reads an identifier from its exact 32-byte representation.
    #[allow(clippy::map_err_ignore)] // intentional discard - see #30150
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, NamespaceBindingError> {
        let bytes =
            <[u8; DIGEST_BYTES]>::try_from(bytes).map_err(|_| NamespaceBindingError::Invalid {
                field: "target",
                problem: "must be 32 bytes",
            })?;
        Ok(Self(bytes))
    }

    /// The exact identifier bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; DIGEST_BYTES] {
        &self.0
    }
}

/// Name comparison behavior carried by the binding, not inferred by a reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BindingComparison {
    /// Compare each original UTF-8 path component byte-for-byte.
    Exact,
    /// Compare with NFKC normalization and Unicode case folding.
    NfkcCaseFold,
}

impl BindingComparison {
    const fn token(self) -> &'static str {
        match self {
            Self::Exact => "exact",
            Self::NfkcCaseFold => "nfkc-casefold",
        }
    }

    fn from_token(token: &str) -> Result<Self, NamespaceBindingError> {
        match token {
            "exact" => Ok(Self::Exact),
            "nfkc-casefold" => Ok(Self::NfkcCaseFold),
            _ => Err(NamespaceBindingError::Invalid {
                field: "comparison",
                problem: "is not exact or nfkc-casefold",
            }),
        }
    }
}

/// Whether a binding follows the target's current version or pins one version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BindingMode {
    /// Resolve the logical object to whichever version is current upstream.
    FollowCurrent,
    /// Resolve only the exact signed version named by `pinned_version`.
    Pinned,
}

impl BindingMode {
    const fn token(self) -> &'static str {
        match self {
            Self::FollowCurrent => "follow-current",
            Self::Pinned => "pinned",
        }
    }

    fn from_token(token: &str) -> Result<Self, NamespaceBindingError> {
        match token {
            "follow-current" => Ok(Self::FollowCurrent),
            "pinned" => Ok(Self::Pinned),
            _ => Err(NamespaceBindingError::Invalid {
                field: "mode",
                problem: "is not follow-current or pinned",
            }),
        }
    }
}

/// One signed upstream name-to-logical-object assertion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamespaceBinding {
    /// The logical graph that owns this upstream namespace.
    pub namespace_id: LogicalGraphId,
    /// Original spelling of the human-readable path, in path order.
    pub path_components: Vec<String>,
    /// Lookup comparison behavior selected by the namespace.
    pub comparison: BindingComparison,
    /// Stable target identity, independent of mutable target versions.
    pub target: LogicalObjectId,
    /// Whether lookup follows the current version or pins one envelope.
    pub mode: BindingMode,
    /// Exact version for `Pinned`; absent for `FollowCurrent`.
    pub pinned_version: Option<EnvelopeId>,
    /// Caller-clock Unix timestamp at which this name binding expires.
    pub lease_expires_at: u64,
    /// Previous binding record, when this record renews or supersedes it.
    pub supersedes: Option<EnvelopeId>,
}

/// A verified namespace binding and its immutable signed envelope identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenedNamespaceBinding {
    id: EnvelopeId,
    binding: NamespaceBinding,
    envelope: Envelope,
}

impl OpenedNamespaceBinding {
    /// Stable ID of this complete signed envelope.
    #[must_use]
    pub const fn id(&self) -> EnvelopeId {
        self.id
    }

    /// The decoded binding payload.
    #[must_use]
    pub const fn binding(&self) -> &NamespaceBinding {
        &self.binding
    }

    /// The exact verified envelope bytes and metadata.
    #[must_use]
    pub const fn envelope(&self) -> &Envelope {
        &self.envelope
    }
}

/// Why a namespace binding record or renewal was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NamespaceBindingError {
    /// Canonical payload encoding or decoding failed.
    Cbor(CborError),
    /// The signed envelope was refused.
    Envelope(EnvelopeError),
    /// The record is invalid for the named field.
    Invalid {
        /// The field that failed validation.
        field: &'static str,
        /// Why the field was refused.
        problem: &'static str,
    },
    /// An unknown critical payload field was found.
    UnknownField {
        /// The field name.
        field: String,
    },
    /// The payload schema is not supported by this reader.
    UnsupportedSchema(String),
    /// The envelope names another signing domain or context.
    WrongDomain,
    /// A V1 binding must use its declared RawBLAKE3-256 payload profile.
    WrongPayloadProfile,
    /// The envelope graph and payload namespace differ.
    WrongGraph,
    /// The envelope predecessor and payload supersedes field differ.
    WrongPredecessor,
    /// A binding lease has expired at the supplied logical time.
    Expired {
        /// The signed expiry.
        expires_at: u64,
        /// Caller-supplied time.
        now: u64,
    },
    /// A renewal must strictly extend the current lease.
    LeaseNotExtended,
    /// Only the verified publisher may renew this binding.
    WrongSigner,
}

impl NamespaceBindingError {
    /// Stable failure class for callers that need to classify a refusal.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Cbor(_)
            | Self::Invalid { .. }
            | Self::WrongDomain
            | Self::WrongGraph
            | Self::WrongPredecessor
            | Self::LeaseNotExtended => "malformed",
            Self::Envelope(error) => error.class(),
            Self::UnknownField { .. } | Self::UnsupportedSchema(_) | Self::WrongPayloadProfile => {
                "unsupported"
            }
            Self::Expired { .. } => "expired",
            Self::WrongSigner => "wrong_signer",
        }
    }
}

impl fmt::Display for NamespaceBindingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cbor(error) => write!(f, "namespace binding payload: {error}"),
            Self::Envelope(error) => write!(f, "namespace binding envelope: {error}"),
            Self::Invalid { field, problem } => write!(f, "{field} {problem}"),
            Self::UnknownField { field } => {
                write!(f, "unknown namespace binding field {field:?}")
            }
            Self::UnsupportedSchema(schema) => {
                write!(f, "unsupported namespace binding schema {schema:?}")
            }
            Self::WrongDomain => f.write_str("envelope is not an id.ns.binding/v1 record"),
            Self::WrongPayloadProfile => {
                f.write_str("namespace binding payload profile must be raw-blake3-256")
            }
            Self::WrongGraph => f.write_str("envelope graph differs from namespace_id"),
            Self::WrongPredecessor => f.write_str("envelope predecessor differs from supersedes"),
            Self::Expired { expires_at, now } => {
                write!(f, "binding lease expired at {expires_at} (now {now})")
            }
            Self::LeaseNotExtended => f.write_str("renewal must extend the current lease"),
            Self::WrongSigner => f.write_str("renewal signer differs from prior publisher"),
        }
    }
}

impl std::error::Error for NamespaceBindingError {}

impl From<CborError> for NamespaceBindingError {
    fn from(error: CborError) -> Self {
        Self::Cbor(error)
    }
}

impl From<EnvelopeError> for NamespaceBindingError {
    fn from(error: EnvelopeError) -> Self {
        Self::Envelope(error)
    }
}

impl From<IdShapeError> for NamespaceBindingError {
    fn from(error: IdShapeError) -> Self {
        Self::Envelope(error.into())
    }
}

impl NamespaceBinding {
    /// Construct and validate a namespace binding payload.
    pub fn new(
        namespace_id: LogicalGraphId,
        path_components: Vec<String>,
        comparison: BindingComparison,
        target: LogicalObjectId,
        mode: BindingMode,
        pinned_version: Option<EnvelopeId>,
        lease_expires_at: u64,
        supersedes: Option<EnvelopeId>,
    ) -> Result<Self, NamespaceBindingError> {
        let binding = Self {
            namespace_id,
            path_components,
            comparison,
            target,
            mode,
            pinned_version,
            lease_expires_at,
            supersedes,
        };
        binding.validate()?;
        Ok(binding)
    }

    fn validate(&self) -> Result<(), NamespaceBindingError> {
        if self.path_components.is_empty() || self.path_components.len() > MAX_PATH_COMPONENTS {
            return Err(NamespaceBindingError::Invalid {
                field: "path_components",
                problem: "must contain between 1 and 64 components",
            });
        }
        let mut path_bytes = 0usize;
        for component in &self.path_components {
            if component.is_empty()
                || component.len() > MAX_COMPONENT_BYTES
                || component.chars().any(char::is_control)
            {
                return Err(NamespaceBindingError::Invalid {
                    field: "path_components",
                    problem: "components must be non-empty, at most 255 bytes, and contain no controls",
                });
            }
            path_bytes =
                path_bytes
                    .checked_add(component.len())
                    .ok_or(NamespaceBindingError::Invalid {
                        field: "path_components",
                        problem: "exceeds the path byte limit",
                    })?;
        }
        if path_bytes > MAX_PATH_BYTES {
            return Err(NamespaceBindingError::Invalid {
                field: "path_components",
                problem: "exceeds the path byte limit",
            });
        }
        if self.lease_expires_at == 0 {
            return Err(NamespaceBindingError::Invalid {
                field: "lease_expires_at",
                problem: "must be a positive Unix timestamp",
            });
        }
        match (self.mode, self.pinned_version) {
            (BindingMode::FollowCurrent, Some(_)) => {
                return Err(NamespaceBindingError::Invalid {
                    field: "pinned_version",
                    problem: "must be absent for follow-current mode",
                });
            }
            (BindingMode::Pinned, None) => {
                return Err(NamespaceBindingError::Invalid {
                    field: "pinned_version",
                    problem: "is required for pinned mode",
                });
            }
            _ => {}
        }
        Ok(())
    }

    /// Canonical CBOR payload bytes, with optional fields omitted when absent.
    pub fn payload_bytes(&self) -> Result<Vec<u8>, NamespaceBindingError> {
        self.validate()?;
        Ok(encode_canonical(&self.to_value()?)?)
    }

    fn to_value(&self) -> Result<Value, NamespaceBindingError> {
        let mut fields = vec![
            (text("schema"), text(NAMESPACE_BINDING_SCHEMA)),
            (
                text("namespace_id"),
                Value::Bytes(self.namespace_id.as_bytes().to_vec()),
            ),
            (
                text("path_components"),
                Value::Array(self.path_components.iter().map(|part| text(part)).collect()),
            ),
            (text("comparison"), text(self.comparison.token())),
            (
                text("target"),
                Value::Bytes(self.target.as_bytes().to_vec()),
            ),
            (text("mode"), text(self.mode.token())),
            (text("lease_expires_at"), Value::UInt(self.lease_expires_at)),
        ];
        if let Some(version) = self.pinned_version {
            fields.push((text("pinned_version"), envelope_ref_value(version)?));
        }
        if let Some(previous) = self.supersedes {
            fields.push((text("supersedes"), envelope_ref_value(previous)?));
        }
        Ok(Value::Map(fields))
    }

    /// Decode one canonical binding payload; unknown fields and schemas fail closed.
    pub fn from_payload(bytes: &[u8]) -> Result<Self, NamespaceBindingError> {
        let value = decode_canonical(bytes)?;
        let fields = field_map(&value)?;
        let schema = string_field(&fields, "schema")?;
        if schema != NAMESPACE_BINDING_SCHEMA {
            return Err(NamespaceBindingError::UnsupportedSchema(schema.to_owned()));
        }
        let namespace_id = LogicalGraphId::new(bytes32_field(&fields, "namespace_id")?);
        let path_components = match required_field(&fields, "path_components")? {
            Value::Array(parts) => parts
                .iter()
                .map(|part| match part {
                    Value::Text(text) => Ok(text.clone()),
                    _ => Err(invalid("path_components", "items must be text")),
                })
                .collect::<Result<Vec<_>, _>>()?,
            _ => return Err(invalid("path_components", "must be an array")),
        };
        let comparison = BindingComparison::from_token(string_field(&fields, "comparison")?)?;
        let target = LogicalObjectId::from_bytes(bytes_field(&fields, "target")?)?;
        let mode = BindingMode::from_token(string_field(&fields, "mode")?)?;
        let lease_expires_at = uint_field(&fields, "lease_expires_at")?;
        let pinned_version = optional_envelope_ref(&fields, "pinned_version")?;
        let supersedes = optional_envelope_ref(&fields, "supersedes")?;
        Self::new(
            namespace_id,
            path_components,
            comparison,
            target,
            mode,
            pinned_version,
            lease_expires_at,
            supersedes,
        )
    }

    /// Sign this binding with the upstream publisher's key.
    ///
    /// The returned envelope proves which key signed the binding. The
    /// selected upstream must separately authorize that key.
    pub fn sign(
        &self,
        signer_id: &str,
        key: &SigningKey,
    ) -> Result<OpenedNamespaceBinding, NamespaceBindingError> {
        let payload = self.payload_bytes()?;
        let body = Body {
            domain: NAMESPACE_BINDING_DOMAIN.to_owned(),
            context: NAMESPACE_BINDING_SCHEMA.to_owned(),
            subject: None,
            graph: Some(self.namespace_id),
            predecessor: self.supersedes,
            signer_id: signer_id.to_owned(),
            key: key.verifying_key().to_bytes(),
            suite: SUITE_ED25519.to_owned(),
            payload_id: PayloadId::of(NAMESPACE_BINDING_ID_PROFILE, &payload)?,
            payload_length: payload.len() as u64,
        };
        let envelope = Envelope::sign(body, payload, key)?;
        let id = envelope.id(NAMESPACE_BINDING_ID_PROFILE)?;
        Ok(OpenedNamespaceBinding {
            id,
            binding: self.clone(),
            envelope,
        })
    }
}

impl OpenedNamespaceBinding {
    /// Whether the signed lease is active at caller-supplied `now`.
    #[must_use]
    pub const fn is_live(&self, now: u64) -> bool {
        now < self.binding.lease_expires_at
    }

    /// Renew a live binding as a signed successor, preserving its target.
    ///
    /// Renewal extends from the current expiry, not from `now`, and can be
    /// performed only by the existing publisher key. An expired binding must
    /// be freshly granted by the upstream instead.
    pub fn renew(
        &self,
        now: u64,
        lease_expires_at: u64,
        signer_id: &str,
        key: &SigningKey,
    ) -> Result<Self, NamespaceBindingError> {
        if !self.is_live(now) {
            return Err(NamespaceBindingError::Expired {
                expires_at: self.binding.lease_expires_at,
                now,
            });
        }
        if lease_expires_at <= self.binding.lease_expires_at {
            return Err(NamespaceBindingError::LeaseNotExtended);
        }
        if key.verifying_key().to_bytes() != self.envelope.body.key {
            return Err(NamespaceBindingError::WrongSigner);
        }
        let mut renewed = self.binding.clone();
        renewed.lease_expires_at = lease_expires_at;
        renewed.supersedes = Some(self.id);
        renewed.sign(signer_id, key)
    }
}

/// Verify and decode one signed `id.ns.binding/v1` envelope.
pub fn open(
    envelope: Envelope,
    dispatch: &ProfileDispatch,
) -> Result<OpenedNamespaceBinding, NamespaceBindingError> {
    if envelope.body.domain != NAMESPACE_BINDING_DOMAIN
        || envelope.body.context != NAMESPACE_BINDING_SCHEMA
    {
        return Err(NamespaceBindingError::WrongDomain);
    }
    if envelope.body.subject.is_some() {
        return Err(invalid(
            "subject",
            "must be absent on namespace binding envelopes",
        ));
    }
    if envelope.body.payload_id.content_id().profile() != NAMESPACE_BINDING_ID_PROFILE {
        return Err(NamespaceBindingError::WrongPayloadProfile);
    }
    envelope.verify(dispatch)?;
    let binding = NamespaceBinding::from_payload(&envelope.payload)?;
    if envelope.body.graph != Some(binding.namespace_id) {
        return Err(NamespaceBindingError::WrongGraph);
    }
    if envelope.body.predecessor != binding.supersedes {
        return Err(NamespaceBindingError::WrongPredecessor);
    }
    let id = envelope.id(NAMESPACE_BINDING_ID_PROFILE)?;
    Ok(OpenedNamespaceBinding {
        id,
        binding,
        envelope,
    })
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn envelope_ref_value(id: EnvelopeId) -> Result<Value, NamespaceBindingError> {
    Term::Object(ObjectRef::Envelope(id))
        .to_value()
        .map_err(|_error| invalid("envelope_id", "is not encodable"))
}

fn envelope_ref_from(value: &Value) -> Result<EnvelopeId, NamespaceBindingError> {
    match Term::from_value(value) {
        Ok(Term::Object(ObjectRef::Envelope(id))) => Ok(id),
        Ok(_)
        | Err(
            TermError::Cbor(_)
            | TermError::Malformed { .. }
            | TermError::UnknownKind(_)
            | TermError::UnknownProfile(_)
            | TermError::TooLarge { .. },
        ) => Err(invalid(
            "envelope_id",
            "must be a signed-envelope reference",
        )),
    }
}

fn optional_envelope_ref(
    fields: &BTreeMap<&str, &Value>,
    name: &'static str,
) -> Result<Option<EnvelopeId>, NamespaceBindingError> {
    fields
        .get(name)
        .map(|value| envelope_ref_from(value))
        .transpose()
}

fn field_map(value: &Value) -> Result<BTreeMap<&str, &Value>, NamespaceBindingError> {
    let Value::Map(entries) = value else {
        return Err(invalid("record", "must be a map"));
    };
    let mut fields = BTreeMap::new();
    for (key, value) in entries {
        let Value::Text(name) = key else {
            return Err(invalid("record", "keys must be text"));
        };
        if !REQUIRED_FIELDS.contains(&name.as_str()) && !OPTIONAL_FIELDS.contains(&name.as_str()) {
            return Err(NamespaceBindingError::UnknownField {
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

fn required_field<'a>(
    fields: &BTreeMap<&str, &'a Value>,
    name: &'static str,
) -> Result<&'a Value, NamespaceBindingError> {
    fields
        .get(name)
        .copied()
        .ok_or_else(|| invalid(name, "is missing"))
}

fn string_field<'a>(
    fields: &BTreeMap<&str, &'a Value>,
    name: &'static str,
) -> Result<&'a str, NamespaceBindingError> {
    match required_field(fields, name)? {
        Value::Text(value) => Ok(value),
        _ => Err(invalid(name, "must be text")),
    }
}

fn bytes_field<'a>(
    fields: &BTreeMap<&str, &'a Value>,
    name: &'static str,
) -> Result<&'a [u8], NamespaceBindingError> {
    match required_field(fields, name)? {
        Value::Bytes(value) => Ok(value),
        _ => Err(invalid(name, "must be bytes")),
    }
}

#[allow(clippy::map_err_ignore)] // intentional discard - see #30150
fn bytes32_field(
    fields: &BTreeMap<&str, &Value>,
    name: &'static str,
) -> Result<[u8; DIGEST_BYTES], NamespaceBindingError> {
    <[u8; DIGEST_BYTES]>::try_from(bytes_field(fields, name)?)
        .map_err(|_| invalid(name, "must be 32 bytes"))
}

fn uint_field(
    fields: &BTreeMap<&str, &Value>,
    name: &'static str,
) -> Result<u64, NamespaceBindingError> {
    match required_field(fields, name)? {
        Value::UInt(value) => Ok(*value),
        _ => Err(invalid(name, "must be an unsigned integer")),
    }
}

const fn invalid(field: &'static str, problem: &'static str) -> NamespaceBindingError {
    NamespaceBindingError::Invalid { field, problem }
}
