//! Signed graph-native namespace bindings (the first leased namespace slice).

use ed25519_dalek::SigningKey;

use crate::canonical_cbor::CborError;
use crate::hash_profile::ProfileDispatch;
use crate::signed_envelope::{Envelope, EnvelopeError, EnvelopeId, LogicalGraphId};

/// Signing domain for a namespace binding.
pub const NAMESPACE_BINDING_DOMAIN: &str = "id/ns-binding";
/// Payload schema/context for a namespace binding.
pub const NAMESPACE_BINDING_SCHEMA: &str = "id.ns.binding/v1";

/// Stable opaque identifier of a logical target, independent of its versions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LogicalObjectId([u8; 32]);

impl LogicalObjectId {
    /// An assigned logical object identifier.
    #[must_use]
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The exact identifier bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// Comparison semantics stored with a human-name path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BindingComparison {
    /// Exact UTF-8 component equality.
    Exact,
    /// NFKC plus case-folded lookup equality.
    NfkcCaseFold,
}

/// Whether a binding follows the current target version or pins one version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BindingMode {
    /// Resolve the logical object to its current version.
    FollowCurrent,
    /// Resolve only the exact signed version in `pinned_version`.
    Pinned,
}

/// One signed name-to-logical-object assertion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamespaceBinding {
    /// The graph containing this namespace's upstream records.
    pub namespace_id: LogicalGraphId,
    /// Original name spelling, in path order.
    pub path_components: Vec<String>,
    /// Lookup comparison behavior.
    pub comparison: BindingComparison,
    /// Stable target identity, independent of mutable target versions.
    pub target: LogicalObjectId,
    /// Whether this record follows or pins a target version.
    pub mode: BindingMode,
    /// Exact version for `Pinned`; absent for `FollowCurrent`.
    pub pinned_version: Option<EnvelopeId>,
    /// Caller-clock Unix timestamp at which this binding expires.
    pub lease_expires_at: u64,
    /// Previous binding record, when this record renews or supersedes it.
    pub supersedes: Option<EnvelopeId>,
}

/// Why a namespace binding was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NamespaceBindingError {
    /// Canonical payload encoding or decoding failed.
    Cbor(CborError),
    /// The signed envelope was refused.
    Envelope(EnvelopeError),
    /// The payload contains an invalid field.
    Invalid {
        /// The field that failed validation.
        field: &'static str,
        /// Why the field was refused.
        problem: &'static str,
    },
    /// An unknown payload field was found.
    UnknownField {
        /// The field name.
        field: String,
    },
    /// The payload schema is not supported.
    UnsupportedSchema(String),
    /// The prior binding has expired.
    Expired {
        /// The signed expiry.
        expires_at: u64,
        /// Caller-supplied time.
        now: u64,
    },
    /// A renewal must extend the old lease.
    LeaseNotExtended,
    /// Renewal must be signed by the prior publisher key.
    WrongSigner,
}

/// One verified namespace binding and its immutable signed envelope identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenedNamespaceBinding {
    /// Stable ID of this complete signed envelope.
    pub id: EnvelopeId,
    /// Decoded binding payload.
    pub binding: NamespaceBinding,
    /// Exact verified envelope bytes and metadata.
    pub envelope: Envelope,
}

impl NamespaceBinding {
    /// Construct a namespace binding value.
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
        Ok(Self {
            namespace_id,
            path_components,
            comparison,
            target,
            mode,
            pinned_version,
            lease_expires_at,
            supersedes,
        })
    }

    /// Canonical CBOR payload bytes.
    pub fn payload_bytes(&self) -> Result<Vec<u8>, NamespaceBindingError> {
        Err(NamespaceBindingError::Invalid {
            field: "binding",
            problem: "payload encoding is not implemented",
        })
    }

    /// Decode a canonical namespace-binding payload.
    pub fn from_payload(_bytes: &[u8]) -> Result<Self, NamespaceBindingError> {
        Err(NamespaceBindingError::Invalid {
            field: "binding",
            problem: "payload decoding is not implemented",
        })
    }

    /// Sign this binding with its upstream publisher key.
    pub fn sign(
        &self,
        _signer_id: &str,
        _key: &SigningKey,
    ) -> Result<OpenedNamespaceBinding, NamespaceBindingError> {
        Err(NamespaceBindingError::Invalid {
            field: "binding",
            problem: "signing is not implemented",
        })
    }
}

impl OpenedNamespaceBinding {
    /// Whether the signed lease is active at caller-supplied `now`.
    #[must_use]
    pub const fn is_live(&self, _now: u64) -> bool {
        false
    }

    /// Renew a live lease by appending a signed successor record.
    pub fn renew(
        &self,
        _now: u64,
        _lease_expires_at: u64,
        _signer_id: &str,
        _key: &SigningKey,
    ) -> Result<Self, NamespaceBindingError> {
        Err(NamespaceBindingError::Invalid {
            field: "lease_expires_at",
            problem: "renewal is not implemented",
        })
    }
}

/// Verify and decode one signed `id.ns.binding/v1` envelope.
pub fn open(
    _envelope: Envelope,
    _dispatch: &ProfileDispatch,
) -> Result<OpenedNamespaceBinding, NamespaceBindingError> {
    Err(NamespaceBindingError::Invalid {
        field: "binding",
        problem: "opening is not implemented",
    })
}
