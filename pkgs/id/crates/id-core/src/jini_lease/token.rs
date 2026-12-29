//! Signed canonical-CBOR lease wire objects: [`LeaseToken`],
//! [`LeaseCancelled`], and [`LeaseRenewalDelegate`].
//!
//! Every signing constructor enforces `#6487` sign-time validation ("sign only
//! what receipt would accept") and prepends a disjoint NUL-terminated signing
//! domain tag so signatures from one record type can never verify as another.

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};
use serde::{Deserialize, Serialize};

use crate::canonical_cbor::{Value, decode_canonical};

use super::codec::{CborFields, cbor_map, check_bounded_label, encode_cbor_map, sig64_serde};
use super::{
    LEASE_CANCEL_DIGEST_DOMAIN, LEASE_CANCEL_SIGNING_DOMAIN, LEASE_DELEGATE_DIGEST_DOMAIN,
    LEASE_DELEGATE_SIGNING_DOMAIN, LEASE_TOKEN_DIGEST_DOMAIN, LEASE_TOKEN_SIGNING_DOMAIN,
    LEASE_WIRE_VERSION, LeaseDomain, LeaseError, LeaseGrant, LeaseId, LocalLeaseWindow,
    MAX_CANCEL_REASON_BYTES, MAX_LEASE_TTL_MS, MAX_RENEWAL_DELEGATION_DEPTH, MAX_RESOURCE_ID_BYTES,
    verify_ed25519_strict, verify_lease_public_key,
};

const LEASE_TOKEN_KEYS: &[&str] = &["grant", "signature"];
const LEASE_CANCELLED_RECORD_KEYS: &[&str] = &[
    "v",
    "lease_id",
    "domain",
    "resource_id",
    "issuer_pk",
    "holder_pk",
    "cancelled_by_pk",
    "final_epoch",
    "reason",
];
const LEASE_CANCELLED_KEYS: &[&str] = &["record", "signature"];
const LEASE_DELEGATE_SPEC_KEYS: &[&str] = &[
    "v",
    "lease_id",
    "domain",
    "issuer_pk",
    "holder_pk",
    "grantor_pk",
    "delegate_pk",
    "max_renew_ttl_ms",
    "delegate_ttl_ms",
    "delegation_depth",
    "parent_delegate_digest",
    "capabilities_exercisable",
];
const LEASE_DELEGATE_KEYS: &[&str] = &["spec", "signature"];

/// Build `domain || body_cbor` preimage bytes.
fn domain_preimage(domain: &[u8], body_cbor: &[u8]) -> Vec<u8> {
    let mut preimage = Vec::with_capacity(domain.len() + body_cbor.len());
    preimage.extend_from_slice(domain);
    preimage.extend_from_slice(body_cbor);
    preimage
}

/// Compute `BLAKE3(domain || cbor_bytes)`.
fn domain_digest(domain: &[u8], cbor_bytes: &[u8]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(domain);
    hasher.update(cbor_bytes);
    *hasher.finalize().as_bytes()
}

// ---------------------------------------------------------------------------
// LeaseToken
// ---------------------------------------------------------------------------

/// Signed, clock-skew-immune distributed lease token (`id.lease.v1`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaseToken {
    /// Canonical unsigned lease grant payload (relative TTL, zero wall-clock timestamps).
    pub grant: LeaseGrant,
    /// Strict Ed25519 signature by `grant.issuer_pk` over
    /// `LEASE_TOKEN_SIGNING_DOMAIN || grant.to_canonical_cbor()`.
    #[serde(with = "sig64_serde")]
    pub signature: [u8; 64],
}

impl LeaseToken {
    /// Validate `grant` and signer ownership (`#6487`), then sign a [`LeaseToken`].
    pub fn sign(grant: LeaseGrant, issuer_key: &SigningKey) -> Result<Self, LeaseError> {
        grant.validate()?;
        let signer_pk = issuer_key.verifying_key().to_bytes();
        let _ = verify_lease_public_key(&signer_pk, "issuer_pk")?;
        if signer_pk != grant.issuer_pk {
            return Err(LeaseError::SigningKeyMismatch);
        }
        let grant_cbor = grant.to_canonical_cbor()?;
        let preimage = domain_preimage(LEASE_TOKEN_SIGNING_DOMAIN, &grant_cbor);
        let signature = issuer_key.sign(&preimage).to_bytes();
        Ok(Self { grant, signature })
    }

    /// Validate all grant invariants, public keys, and strict Ed25519 signature.
    pub fn verify(&self) -> Result<(), LeaseError> {
        self.grant.validate()?;
        let grant_cbor = self.grant.to_canonical_cbor()?;
        let preimage = domain_preimage(LEASE_TOKEN_SIGNING_DOMAIN, &grant_cbor);
        verify_ed25519_strict(
            &self.grant.issuer_pk,
            "issuer_pk",
            &preimage,
            &self.signature,
        )
    }

    /// Verify this token and assert it was signed by `expected_issuer_pk`.
    pub fn verify_from_issuer(&self, expected_issuer_pk: &[u8; 32]) -> Result<(), LeaseError> {
        let _ = verify_lease_public_key(expected_issuer_pk, "expected_issuer_pk")?;
        if self.grant.issuer_pk != *expected_issuer_pk {
            return Err(LeaseError::IssuerMismatch);
        }
        self.verify()
    }

    /// Encode this signed token as a closed canonical CBOR map.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, LeaseError> {
        self.grant.validate()?;
        encode_cbor_map(vec![
            ("grant", self.grant.to_cbor_value()),
            ("signature", Value::Bytes(self.signature.to_vec())),
        ])
    }

    /// Strictly decode a canonical CBOR [`LeaseToken`] without checking the signature.
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, LeaseError> {
        let mut fields = CborFields::decode_closed(bytes, LEASE_TOKEN_KEYS)?;
        let grant_val = fields.req_value("grant")?;
        let signature = fields.req_bytes::<64>("signature")?;
        fields.finish()?;
        let grant = LeaseGrant::from_cbor_value(grant_val)?;
        Ok(Self { grant, signature })
    }

    /// Strictly decode AND cryptographically verify a canonical CBOR [`LeaseToken`].
    pub fn decode_and_verify(bytes: &[u8]) -> Result<Self, LeaseError> {
        let token = Self::decode_canonical(bytes)?;
        token.verify()?;
        Ok(token)
    }

    /// Deterministic domain-separated BLAKE3 digest of this signed token.
    pub fn token_digest(&self) -> Result<[u8; 32], LeaseError> {
        let cbor = self.to_canonical_cbor()?;
        Ok(domain_digest(LEASE_TOKEN_DIGEST_DOMAIN, &cbor))
    }

    /// Anchor this token's relative TTL into a [`LocalLeaseWindow`] at `now_mono_ms`.
    pub const fn anchor_local(&self, now_mono_ms: u64) -> Result<LocalLeaseWindow, LeaseError> {
        LocalLeaseWindow::from_token(self, now_mono_ms)
    }

    /// Non-zero 128-bit lease identifier.
    pub const fn lease_id(&self) -> LeaseId {
        self.grant.lease_id
    }

    /// Authority domain governed by this lease.
    pub const fn domain(&self) -> LeaseDomain {
        self.grant.domain
    }

    /// Grantor Ed25519 verifying key bytes.
    pub const fn issuer_pk(&self) -> &[u8; 32] {
        &self.grant.issuer_pk
    }

    /// Holder Ed25519 verifying key bytes.
    pub const fn holder_pk(&self) -> &[u8; 32] {
        &self.grant.holder_pk
    }

    /// 32-byte BLAKE3 scope commitment digest.
    pub const fn scope_digest(&self) -> &[u8; 32] {
        &self.grant.scope_digest
    }

    /// Monotonic fencing epoch (`>= 1`).
    pub const fn epoch(&self) -> u64 {
        self.grant.epoch
    }

    /// Relative wire duration in milliseconds (`> 0`).
    pub const fn granted_ttl_ms(&self) -> u64 {
        self.grant.granted_ttl_ms
    }

    /// Whether this lease may be renewed.
    pub const fn renewable(&self) -> bool {
        self.grant.renewable
    }

    /// Maximum TTL allowed per renewal (`0` if non-renewable).
    pub const fn max_renew_ttl_ms(&self) -> u64 {
        self.grant.max_renew_ttl_ms
    }

    /// Optional pinned renewal-only delegate public key.
    pub const fn renewer_delegate_pk(&self) -> Option<[u8; 32]> {
        self.grant.renewer_delegate_pk
    }
}

// ---------------------------------------------------------------------------
// LeaseCancelled
// ---------------------------------------------------------------------------

/// Unsigned payload of an explicit early lease cancellation audit record
/// (zero wall-clock timestamps).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaseCancelledRecord {
    /// Wire format version; must equal [`LEASE_WIRE_VERSION`].
    pub version: u64,
    /// Non-zero 128-bit lease identifier being cancelled.
    pub lease_id: LeaseId,
    /// Domain of the cancelled lease.
    pub domain: LeaseDomain,
    /// Target resource identifier (`1..=256` bytes).
    pub resource_id: String,
    /// Grantor Ed25519 verifying key.
    pub issuer_pk: [u8; 32],
    /// Holder Ed25519 verifying key.
    pub holder_pk: [u8; 32],
    /// Signer of this cancellation (must equal `issuer_pk` or `holder_pk`).
    pub cancelled_by_pk: [u8; 32],
    /// Monotonic final fencing epoch recorded at cancellation (`>= 1`).
    pub final_epoch: u64,
    /// Optional human-readable cancellation reason (`1..=256` bytes, omitted when `None`).
    pub reason: Option<String>,
}

impl LeaseCancelledRecord {
    /// Validate all intrinsic fields and signer authorization.
    pub fn validate(&self) -> Result<(), LeaseError> {
        if self.version != LEASE_WIRE_VERSION {
            return Err(LeaseError::UnsupportedVersion {
                found: self.version,
            });
        }
        self.lease_id.validate()?;
        check_bounded_label(&self.resource_id, "resource_id", MAX_RESOURCE_ID_BYTES)?;
        let _ = verify_lease_public_key(&self.issuer_pk, "issuer_pk")?;
        let _ = verify_lease_public_key(&self.holder_pk, "holder_pk")?;
        let _ = verify_lease_public_key(&self.cancelled_by_pk, "cancelled_by_pk")?;
        if self.cancelled_by_pk != self.issuer_pk && self.cancelled_by_pk != self.holder_pk {
            return Err(LeaseError::UnauthorizedCancel {
                lease_id: self.lease_id,
            });
        }
        if self.final_epoch == 0 {
            return Err(LeaseError::InvalidEpoch);
        }
        if let Some(reason) = &self.reason {
            check_bounded_label(reason, "reason", MAX_CANCEL_REASON_BYTES)?;
        }
        Ok(())
    }

    pub(crate) fn to_cbor_value(&self) -> Value {
        let mut entries = vec![
            ("v", Value::UInt(self.version)),
            ("lease_id", Value::Bytes(self.lease_id.0.to_vec())),
            ("domain", Value::Text(self.domain.as_str().to_owned())),
            ("resource_id", Value::Text(self.resource_id.clone())),
            ("issuer_pk", Value::Bytes(self.issuer_pk.to_vec())),
            ("holder_pk", Value::Bytes(self.holder_pk.to_vec())),
            (
                "cancelled_by_pk",
                Value::Bytes(self.cancelled_by_pk.to_vec()),
            ),
            ("final_epoch", Value::UInt(self.final_epoch)),
        ];
        if let Some(reason) = &self.reason {
            entries.push(("reason", Value::Text(reason.clone())));
        }
        cbor_map(entries)
    }

    pub(crate) fn from_cbor_value(value: Value) -> Result<Self, LeaseError> {
        let mut fields = CborFields::from_value(value, LEASE_CANCELLED_RECORD_KEYS)?;
        let version = fields.req_u64("v")?;
        let lease_id = LeaseId(fields.req_bytes::<16>("lease_id")?);
        let domain_str = fields.req_text("domain")?;
        let domain = LeaseDomain::parse_str(&domain_str)?;
        let resource_id = fields.req_text("resource_id")?;
        let issuer_pk = fields.req_bytes::<32>("issuer_pk")?;
        let holder_pk = fields.req_bytes::<32>("holder_pk")?;
        let cancelled_by_pk = fields.req_bytes::<32>("cancelled_by_pk")?;
        let final_epoch = fields.req_u64("final_epoch")?;
        let reason = fields.opt_text("reason")?;
        fields.finish()?;

        let record = Self {
            version,
            lease_id,
            domain,
            resource_id,
            issuer_pk,
            holder_pk,
            cancelled_by_pk,
            final_epoch,
            reason,
        };
        record.validate()?;
        Ok(record)
    }

    /// Encode this cancellation record in canonical CBOR.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, LeaseError> {
        self.validate()?;
        let mut entries = vec![
            ("v", Value::UInt(self.version)),
            ("lease_id", Value::Bytes(self.lease_id.0.to_vec())),
            ("domain", Value::Text(self.domain.as_str().to_owned())),
            ("resource_id", Value::Text(self.resource_id.clone())),
            ("issuer_pk", Value::Bytes(self.issuer_pk.to_vec())),
            ("holder_pk", Value::Bytes(self.holder_pk.to_vec())),
            (
                "cancelled_by_pk",
                Value::Bytes(self.cancelled_by_pk.to_vec()),
            ),
            ("final_epoch", Value::UInt(self.final_epoch)),
        ];
        if let Some(reason) = &self.reason {
            entries.push(("reason", Value::Text(reason.clone())));
        }
        encode_cbor_map(entries)
    }

    /// Strictly decode and validate a canonical CBOR [`LeaseCancelledRecord`].
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, LeaseError> {
        let value = decode_canonical(bytes).map_err(LeaseError::Cbor)?;
        Self::from_cbor_value(value)
    }
}

/// Signed explicit early lease cancellation audit record (`id.lease.cancel.v1`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaseCancelled {
    /// Unsigned cancellation payload.
    pub record: LeaseCancelledRecord,
    /// Strict Ed25519 signature by `record.cancelled_by_pk` over
    /// `LEASE_CANCEL_SIGNING_DOMAIN || record.to_canonical_cbor()`.
    #[serde(with = "sig64_serde")]
    pub signature: [u8; 64],
}

impl LeaseCancelled {
    /// Validate `record` and signer key match (`#6487`), then sign a [`LeaseCancelled`].
    pub fn sign(record: LeaseCancelledRecord, signer_key: &SigningKey) -> Result<Self, LeaseError> {
        record.validate()?;
        let signer_pk = signer_key.verifying_key().to_bytes();
        let _ = verify_lease_public_key(&signer_pk, "cancelled_by_pk")?;
        if signer_pk != record.cancelled_by_pk {
            return Err(LeaseError::SigningKeyMismatch);
        }
        let body = record.to_canonical_cbor()?;
        let preimage = domain_preimage(LEASE_CANCEL_SIGNING_DOMAIN, &body);
        let signature = signer_key.sign(&preimage).to_bytes();
        Ok(Self { record, signature })
    }

    /// Validate all fields, public keys, and strict Ed25519 signature.
    pub fn verify(&self) -> Result<(), LeaseError> {
        self.record.validate()?;
        let body = self.record.to_canonical_cbor()?;
        let preimage = domain_preimage(LEASE_CANCEL_SIGNING_DOMAIN, &body);
        verify_ed25519_strict(
            &self.record.cancelled_by_pk,
            "cancelled_by_pk",
            &preimage,
            &self.signature,
        )
    }

    /// Verify this cancellation record AND confirm exact linkage to `token`.
    pub fn verify_for_lease(&self, token: &LeaseToken) -> Result<(), LeaseError> {
        self.verify()?;
        token.verify()?;
        if self.record.lease_id != token.grant.lease_id {
            return Err(LeaseError::CancelMismatch {
                detail: "lease_id does not match token".to_owned(),
            });
        }
        if self.record.domain != token.grant.domain {
            return Err(LeaseError::CancelMismatch {
                detail: "domain does not match token".to_owned(),
            });
        }
        if self.record.resource_id != token.grant.resource_id {
            return Err(LeaseError::CancelMismatch {
                detail: "resource_id does not match token".to_owned(),
            });
        }
        if self.record.issuer_pk != token.grant.issuer_pk {
            return Err(LeaseError::CancelMismatch {
                detail: "issuer_pk does not match token".to_owned(),
            });
        }
        if self.record.holder_pk != token.grant.holder_pk {
            return Err(LeaseError::CancelMismatch {
                detail: "holder_pk does not match token".to_owned(),
            });
        }
        if self.record.final_epoch < token.grant.epoch {
            return Err(LeaseError::StaleEpoch {
                presented: self.record.final_epoch,
                active: token.grant.epoch,
            });
        }
        Ok(())
    }

    /// Encode this signed cancellation record as canonical CBOR.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, LeaseError> {
        self.record.validate()?;
        encode_cbor_map(vec![
            ("record", self.record.to_cbor_value()),
            ("signature", Value::Bytes(self.signature.to_vec())),
        ])
    }

    /// Strictly decode a canonical CBOR [`LeaseCancelled`] without verifying the signature.
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, LeaseError> {
        let mut fields = CborFields::decode_closed(bytes, LEASE_CANCELLED_KEYS)?;
        let record_val = fields.req_value("record")?;
        let signature = fields.req_bytes::<64>("signature")?;
        fields.finish()?;
        let record = LeaseCancelledRecord::from_cbor_value(record_val)?;
        Ok(Self { record, signature })
    }

    /// Strictly decode AND cryptographically verify a canonical CBOR [`LeaseCancelled`].
    pub fn decode_and_verify(bytes: &[u8]) -> Result<Self, LeaseError> {
        let cancelled = Self::decode_canonical(bytes)?;
        cancelled.verify()?;
        Ok(cancelled)
    }

    /// Deterministic domain-separated BLAKE3 digest of this signed cancellation record.
    pub fn cancel_digest(&self) -> Result<[u8; 32], LeaseError> {
        let cbor = self.to_canonical_cbor()?;
        Ok(domain_digest(LEASE_CANCEL_DIGEST_DOMAIN, &cbor))
    }
}

// ---------------------------------------------------------------------------
// LeaseRenewalDelegate (Jini LE.3.2 — structurally renewal-only)
// ---------------------------------------------------------------------------

/// Unsigned payload of a renewal-only delegation token (zero wall-clock timestamps).
///
/// `capabilities_exercisable` MUST always be `false`; any attempt to construct,
/// decode, or verify a delegate with `capabilities_exercisable == true` fails
/// closed with [`LeaseError::DelegateCannotExerciseCapabilities`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaseRenewalDelegateSpec {
    /// Wire format version; must equal [`LEASE_WIRE_VERSION`].
    pub version: u64,
    /// Non-zero 128-bit lease identifier this delegate may renew.
    pub lease_id: LeaseId,
    /// Domain of the target lease.
    pub domain: LeaseDomain,
    /// Grantor Ed25519 verifying key of the underlying lease.
    pub issuer_pk: [u8; 32],
    /// Holder Ed25519 verifying key of the underlying lease.
    pub holder_pk: [u8; 32],
    /// Signer of this delegation link (`holder_pk` or `issuer_pk` at depth 1;
    /// parent's `delegate_pk` at depth > 1).
    pub grantor_pk: [u8; 32],
    /// Authorized renewal relay Ed25519 verifying key.
    pub delegate_pk: [u8; 32],
    /// Maximum relative TTL (ms) this delegate may request per renewal.
    pub max_renew_ttl_ms: u64,
    /// Outer relative TTL (ms) governing how long this delegate itself remains valid.
    pub delegate_ttl_ms: u64,
    /// 1-based delegation depth (`1..=MAX_RENEWAL_DELEGATION_DEPTH`).
    pub delegation_depth: u8,
    /// BLAKE3 digest of the parent [`LeaseRenewalDelegate`] (`None` iff `delegation_depth == 1`).
    pub parent_delegate_digest: Option<[u8; 32]>,
    /// Structural privilege-separation bit; MUST always be `false`.
    pub capabilities_exercisable: bool,
}

impl LeaseRenewalDelegateSpec {
    /// Validate all intrinsic invariants fail-closed.
    pub fn validate(&self) -> Result<(), LeaseError> {
        if self.version != LEASE_WIRE_VERSION {
            return Err(LeaseError::UnsupportedVersion {
                found: self.version,
            });
        }
        if self.capabilities_exercisable {
            return Err(LeaseError::DelegateCannotExerciseCapabilities);
        }
        self.lease_id.validate()?;
        let _ = verify_lease_public_key(&self.issuer_pk, "issuer_pk")?;
        let _ = verify_lease_public_key(&self.holder_pk, "holder_pk")?;
        let _ = verify_lease_public_key(&self.grantor_pk, "grantor_pk")?;
        let _ = verify_lease_public_key(&self.delegate_pk, "delegate_pk")?;
        if self.grantor_pk == self.delegate_pk {
            return Err(LeaseError::DelegateMismatch {
                detail: "delegate_pk must not equal grantor_pk (self-delegation forbidden)"
                    .to_owned(),
            });
        }
        if self.max_renew_ttl_ms == 0 || self.delegate_ttl_ms == 0 {
            return Err(LeaseError::ZeroTtl);
        }
        if self.max_renew_ttl_ms > MAX_LEASE_TTL_MS {
            return Err(LeaseError::TtlExceedsProtocolLimit {
                ttl_ms: self.max_renew_ttl_ms,
                max_ms: MAX_LEASE_TTL_MS,
            });
        }
        if self.delegate_ttl_ms > MAX_LEASE_TTL_MS {
            return Err(LeaseError::TtlExceedsProtocolLimit {
                ttl_ms: self.delegate_ttl_ms,
                max_ms: MAX_LEASE_TTL_MS,
            });
        }
        if self.delegation_depth == 0 || self.delegation_depth > MAX_RENEWAL_DELEGATION_DEPTH {
            return Err(LeaseError::DelegationDepthExceeded {
                depth: self.delegation_depth,
                max_depth: MAX_RENEWAL_DELEGATION_DEPTH,
            });
        }
        if self.delegation_depth == 1 {
            if self.parent_delegate_digest.is_some() {
                return Err(LeaseError::DelegateMismatch {
                    detail: "depth-1 root delegate must not carry parent_delegate_digest"
                        .to_owned(),
                });
            }
            if self.grantor_pk != self.holder_pk && self.grantor_pk != self.issuer_pk {
                return Err(LeaseError::DelegateMismatch {
                    detail: "depth-1 delegate grantor_pk must equal lease holder_pk or issuer_pk"
                        .to_owned(),
                });
            }
        } else if self.parent_delegate_digest.is_none() {
            return Err(LeaseError::DelegateMismatch {
                detail: "attenuated delegate (depth > 1) must carry parent_delegate_digest"
                    .to_owned(),
            });
        }
        Ok(())
    }

    pub(crate) fn to_cbor_value(&self) -> Value {
        let mut entries = vec![
            ("v", Value::UInt(self.version)),
            ("lease_id", Value::Bytes(self.lease_id.0.to_vec())),
            ("domain", Value::Text(self.domain.as_str().to_owned())),
            ("issuer_pk", Value::Bytes(self.issuer_pk.to_vec())),
            ("holder_pk", Value::Bytes(self.holder_pk.to_vec())),
            ("grantor_pk", Value::Bytes(self.grantor_pk.to_vec())),
            ("delegate_pk", Value::Bytes(self.delegate_pk.to_vec())),
            ("max_renew_ttl_ms", Value::UInt(self.max_renew_ttl_ms)),
            ("delegate_ttl_ms", Value::UInt(self.delegate_ttl_ms)),
            (
                "delegation_depth",
                Value::UInt(u64::from(self.delegation_depth)),
            ),
            (
                "capabilities_exercisable",
                Value::Bool(self.capabilities_exercisable),
            ),
        ];
        if let Some(parent) = &self.parent_delegate_digest {
            entries.push(("parent_delegate_digest", Value::Bytes(parent.to_vec())));
        }
        cbor_map(entries)
    }

    pub(crate) fn from_cbor_value(value: Value) -> Result<Self, LeaseError> {
        let mut fields = CborFields::from_value(value, LEASE_DELEGATE_SPEC_KEYS)?;
        let version = fields.req_u64("v")?;
        let lease_id = LeaseId(fields.req_bytes::<16>("lease_id")?);
        let domain_str = fields.req_text("domain")?;
        let domain = LeaseDomain::parse_str(&domain_str)?;
        let issuer_pk = fields.req_bytes::<32>("issuer_pk")?;
        let holder_pk = fields.req_bytes::<32>("holder_pk")?;
        let grantor_pk = fields.req_bytes::<32>("grantor_pk")?;
        let delegate_pk = fields.req_bytes::<32>("delegate_pk")?;
        let max_renew_ttl_ms = fields.req_u64("max_renew_ttl_ms")?;
        let delegate_ttl_ms = fields.req_u64("delegate_ttl_ms")?;
        let delegation_depth = fields.req_u8("delegation_depth")?;
        let parent_delegate_digest = fields.opt_bytes::<32>("parent_delegate_digest")?;
        let capabilities_exercisable = fields.req_bool("capabilities_exercisable")?;
        fields.finish()?;

        let spec = Self {
            version,
            lease_id,
            domain,
            issuer_pk,
            holder_pk,
            grantor_pk,
            delegate_pk,
            max_renew_ttl_ms,
            delegate_ttl_ms,
            delegation_depth,
            parent_delegate_digest,
            capabilities_exercisable,
        };
        spec.validate()?;
        Ok(spec)
    }

    /// Encode this delegate spec in canonical CBOR.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, LeaseError> {
        self.validate()?;
        let mut entries = vec![
            ("v", Value::UInt(self.version)),
            ("lease_id", Value::Bytes(self.lease_id.0.to_vec())),
            ("domain", Value::Text(self.domain.as_str().to_owned())),
            ("issuer_pk", Value::Bytes(self.issuer_pk.to_vec())),
            ("holder_pk", Value::Bytes(self.holder_pk.to_vec())),
            ("grantor_pk", Value::Bytes(self.grantor_pk.to_vec())),
            ("delegate_pk", Value::Bytes(self.delegate_pk.to_vec())),
            ("max_renew_ttl_ms", Value::UInt(self.max_renew_ttl_ms)),
            ("delegate_ttl_ms", Value::UInt(self.delegate_ttl_ms)),
            (
                "delegation_depth",
                Value::UInt(u64::from(self.delegation_depth)),
            ),
            (
                "capabilities_exercisable",
                Value::Bool(self.capabilities_exercisable),
            ),
        ];
        if let Some(parent) = &self.parent_delegate_digest {
            entries.push(("parent_delegate_digest", Value::Bytes(parent.to_vec())));
        }
        encode_cbor_map(entries)
    }

    /// Strictly decode and validate a canonical CBOR [`LeaseRenewalDelegateSpec`].
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, LeaseError> {
        let value = decode_canonical(bytes).map_err(LeaseError::Cbor)?;
        Self::from_cbor_value(value)
    }
}

/// Signed renewal-only delegation token (`id.lease.delegate.v1`, Jini `LE.3.2`).
///
/// Structurally separate from [`LeaseToken`]: provides zero conversion to
/// [`LeaseToken`] and zero capability-execution rights.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LeaseRenewalDelegate {
    /// Unsigned renewal delegation specification.
    pub spec: LeaseRenewalDelegateSpec,
    /// Strict Ed25519 signature by `spec.grantor_pk` over
    /// `LEASE_DELEGATE_SIGNING_DOMAIN || spec.to_canonical_cbor()`.
    #[serde(with = "sig64_serde")]
    pub signature: [u8; 64],
}

impl LeaseRenewalDelegate {
    /// Sign a depth-1 root renewal delegation bound to `token`.
    ///
    /// Enforces `#6487` sign-time checks: verifies `token`, requires `renewable`,
    /// requires `grantor_key` to match `token.holder_pk` or `token.issuer_pk`,
    /// enforces `max_renew_ttl_ms <= token.max_renew_ttl_ms`, and enforces any
    /// `token.renewer_delegate_pk` pin.
    pub fn sign_root(
        token: &LeaseToken,
        delegate_pk: [u8; 32],
        max_renew_ttl_ms: u64,
        delegate_ttl_ms: u64,
        grantor_key: &SigningKey,
    ) -> Result<Self, LeaseError> {
        token.verify()?;
        if !token.grant.renewable {
            return Err(LeaseError::LeaseNotRenewable {
                lease_id: token.grant.lease_id,
            });
        }
        let grantor_pk = grantor_key.verifying_key().to_bytes();
        let _ = verify_lease_public_key(&grantor_pk, "grantor_pk")?;
        let _ = verify_lease_public_key(&delegate_pk, "delegate_pk")?;
        if grantor_pk != token.grant.holder_pk && grantor_pk != token.grant.issuer_pk {
            return Err(LeaseError::SigningKeyMismatch);
        }
        if let Some(pinned) = token.grant.renewer_delegate_pk
            && delegate_pk != pinned
        {
            return Err(LeaseError::DelegateMismatch {
                detail: "delegate_pk does not match pinned renewer_delegate_pk on lease token"
                    .to_owned(),
            });
        }
        if max_renew_ttl_ms == 0 || delegate_ttl_ms == 0 {
            return Err(LeaseError::ZeroTtl);
        }
        if max_renew_ttl_ms > token.grant.max_renew_ttl_ms {
            return Err(LeaseError::DelegateWidening {
                field: "max_renew_ttl_ms",
                child_ms: max_renew_ttl_ms,
                parent_ms: token.grant.max_renew_ttl_ms,
            });
        }
        let spec = LeaseRenewalDelegateSpec {
            version: LEASE_WIRE_VERSION,
            lease_id: token.grant.lease_id,
            domain: token.grant.domain,
            issuer_pk: token.grant.issuer_pk,
            holder_pk: token.grant.holder_pk,
            grantor_pk,
            delegate_pk,
            max_renew_ttl_ms,
            delegate_ttl_ms,
            delegation_depth: 1,
            parent_delegate_digest: None,
            capabilities_exercisable: false,
        };
        Self::sign_spec(spec, grantor_key)
    }

    /// Monotonically attenuate this delegate into a child renewal delegate.
    ///
    /// Rejects widening `max_renew_ttl_ms`, widening `delegate_ttl_ms`, wrong
    /// parent signing key, or exceeding `max_depth.min(MAX_RENEWAL_DELEGATION_DEPTH)`.
    pub fn attenuate(
        &self,
        child_delegate_pk: [u8; 32],
        max_renew_ttl_ms: u64,
        delegate_ttl_ms: u64,
        max_depth: u8,
        parent_delegate_key: &SigningKey,
    ) -> Result<Self, LeaseError> {
        self.verify()?;
        let parent_pk = parent_delegate_key.verifying_key().to_bytes();
        let _ = verify_lease_public_key(&parent_pk, "grantor_pk")?;
        let _ = verify_lease_public_key(&child_delegate_pk, "delegate_pk")?;
        if parent_pk != self.spec.delegate_pk {
            return Err(LeaseError::SigningKeyMismatch);
        }
        if max_renew_ttl_ms == 0 || delegate_ttl_ms == 0 {
            return Err(LeaseError::ZeroTtl);
        }
        if max_renew_ttl_ms > self.spec.max_renew_ttl_ms {
            return Err(LeaseError::DelegateWidening {
                field: "max_renew_ttl_ms",
                child_ms: max_renew_ttl_ms,
                parent_ms: self.spec.max_renew_ttl_ms,
            });
        }
        if delegate_ttl_ms > self.spec.delegate_ttl_ms {
            return Err(LeaseError::DelegateWidening {
                field: "delegate_ttl_ms",
                child_ms: delegate_ttl_ms,
                parent_ms: self.spec.delegate_ttl_ms,
            });
        }
        let effective_max = max_depth.min(MAX_RENEWAL_DELEGATION_DEPTH);
        let next_depth = self.spec.delegation_depth.checked_add(1).ok_or(
            LeaseError::DelegationDepthExceeded {
                depth: u8::MAX,
                max_depth: effective_max,
            },
        )?;
        if next_depth > effective_max {
            return Err(LeaseError::DelegationDepthExceeded {
                depth: next_depth,
                max_depth: effective_max,
            });
        }
        let parent_digest = self.delegate_digest()?;
        let spec = LeaseRenewalDelegateSpec {
            version: LEASE_WIRE_VERSION,
            lease_id: self.spec.lease_id,
            domain: self.spec.domain,
            issuer_pk: self.spec.issuer_pk,
            holder_pk: self.spec.holder_pk,
            grantor_pk: parent_pk,
            delegate_pk: child_delegate_pk,
            max_renew_ttl_ms,
            delegate_ttl_ms,
            delegation_depth: next_depth,
            parent_delegate_digest: Some(parent_digest),
            capabilities_exercisable: false,
        };
        Self::sign_spec(spec, parent_delegate_key)
    }

    fn sign_spec(
        spec: LeaseRenewalDelegateSpec,
        signer_key: &SigningKey,
    ) -> Result<Self, LeaseError> {
        spec.validate()?;
        if signer_key.verifying_key().to_bytes() != spec.grantor_pk {
            return Err(LeaseError::SigningKeyMismatch);
        }
        let body = spec.to_canonical_cbor()?;
        let preimage = domain_preimage(LEASE_DELEGATE_SIGNING_DOMAIN, &body);
        let signature = signer_key.sign(&preimage).to_bytes();
        Ok(Self { spec, signature })
    }

    /// Validate all fields, `capabilities_exercisable == false`, keys, and strict Ed25519 signature.
    pub fn verify(&self) -> Result<(), LeaseError> {
        self.spec.validate()?;
        let body = self.spec.to_canonical_cbor()?;
        let preimage = domain_preimage(LEASE_DELEGATE_SIGNING_DOMAIN, &body);
        verify_ed25519_strict(
            &self.spec.grantor_pk,
            "grantor_pk",
            &preimage,
            &self.signature,
        )
    }

    /// Verify a complete renewal delegation chain against `token` and `max_depth`,
    /// returning the verified leaf delegate on success.
    pub fn verify_chain<'a>(
        chain: &'a [Self],
        token: &LeaseToken,
        max_depth: u8,
    ) -> Result<&'a Self, LeaseError> {
        token.verify()?;
        if !token.grant.renewable {
            return Err(LeaseError::LeaseNotRenewable {
                lease_id: token.grant.lease_id,
            });
        }
        if chain.is_empty() {
            return Err(LeaseError::EmptyDelegationChain);
        }
        let effective_max = max_depth.min(MAX_RENEWAL_DELEGATION_DEPTH);
        let chain_len_u8 = u8::try_from(chain.len()).unwrap_or(u8::MAX);
        if effective_max == 0 || chain.len() > usize::from(effective_max) {
            return Err(LeaseError::DelegationDepthExceeded {
                depth: chain_len_u8,
                max_depth: effective_max,
            });
        }

        let mut prev_link: Option<&Self> = None;
        let mut prev_digest: Option<[u8; 32]> = None;
        let mut seen_principals = BTreeSet::new();

        for (idx, link) in chain.iter().enumerate() {
            link.verify()?;
            let expected_depth = u8::try_from(idx + 1).unwrap_or(u8::MAX);
            if link.spec.delegation_depth != expected_depth {
                return Err(LeaseError::DelegateMismatch {
                    detail: format!(
                        "expected delegation_depth {expected_depth}, got {}",
                        link.spec.delegation_depth
                    ),
                });
            }
            if link.spec.lease_id != token.grant.lease_id {
                return Err(LeaseError::DelegateMismatch {
                    detail: "delegate lease_id does not match token".to_owned(),
                });
            }
            if link.spec.domain != token.grant.domain {
                return Err(LeaseError::DelegateMismatch {
                    detail: "delegate domain does not match token".to_owned(),
                });
            }
            if link.spec.issuer_pk != token.grant.issuer_pk {
                return Err(LeaseError::DelegateMismatch {
                    detail: "delegate issuer_pk does not match token".to_owned(),
                });
            }
            if link.spec.holder_pk != token.grant.holder_pk {
                return Err(LeaseError::DelegateMismatch {
                    detail: "delegate holder_pk does not match token".to_owned(),
                });
            }

            if let Some(parent) = prev_link {
                if link.spec.grantor_pk != parent.spec.delegate_pk {
                    return Err(LeaseError::DelegateMismatch {
                        detail: "delegate grantor_pk does not match parent delegate_pk".to_owned(),
                    });
                }
                if link.spec.parent_delegate_digest != prev_digest {
                    return Err(LeaseError::DelegateMismatch {
                        detail: "delegate parent_delegate_digest does not match parent digest"
                            .to_owned(),
                    });
                }
                if link.spec.max_renew_ttl_ms > parent.spec.max_renew_ttl_ms {
                    return Err(LeaseError::DelegateWidening {
                        field: "max_renew_ttl_ms",
                        child_ms: link.spec.max_renew_ttl_ms,
                        parent_ms: parent.spec.max_renew_ttl_ms,
                    });
                }
                if link.spec.delegate_ttl_ms > parent.spec.delegate_ttl_ms {
                    return Err(LeaseError::DelegateWidening {
                        field: "delegate_ttl_ms",
                        child_ms: link.spec.delegate_ttl_ms,
                        parent_ms: parent.spec.delegate_ttl_ms,
                    });
                }
            } else {
                if link.spec.parent_delegate_digest.is_some() {
                    return Err(LeaseError::DelegateMismatch {
                        detail: "root delegate must not carry parent_delegate_digest".to_owned(),
                    });
                }
                if link.spec.grantor_pk != token.grant.holder_pk
                    && link.spec.grantor_pk != token.grant.issuer_pk
                {
                    return Err(LeaseError::DelegateMismatch {
                        detail: "root delegate grantor_pk must match lease holder or issuer"
                            .to_owned(),
                    });
                }
                if let Some(pinned) = token.grant.renewer_delegate_pk
                    && link.spec.delegate_pk != pinned
                {
                    return Err(LeaseError::DelegateMismatch {
                        detail: "root delegate_pk does not match pinned renewer_delegate_pk"
                            .to_owned(),
                    });
                }
                if link.spec.max_renew_ttl_ms > token.grant.max_renew_ttl_ms {
                    return Err(LeaseError::DelegateWidening {
                        field: "max_renew_ttl_ms",
                        child_ms: link.spec.max_renew_ttl_ms,
                        parent_ms: token.grant.max_renew_ttl_ms,
                    });
                }
            }

            if idx == 0 {
                seen_principals.insert(link.spec.grantor_pk);
            }
            if !seen_principals.insert(link.spec.delegate_pk) {
                return Err(LeaseError::DelegateMismatch {
                    detail: "delegation chain contains a principal cycle".to_owned(),
                });
            }

            prev_digest = Some(link.delegate_digest()?);
            prev_link = Some(link);
        }

        prev_link.ok_or(LeaseError::EmptyDelegationChain)
    }

    /// Always `false`: renewal delegates structurally cannot exercise capabilities.
    pub const fn capabilities_exercisable(&self) -> bool {
        false
    }

    /// Encode this signed renewal delegate as canonical CBOR.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, LeaseError> {
        self.spec.validate()?;
        encode_cbor_map(vec![
            ("spec", self.spec.to_cbor_value()),
            ("signature", Value::Bytes(self.signature.to_vec())),
        ])
    }

    /// Strictly decode a canonical CBOR [`LeaseRenewalDelegate`] without checking signature.
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, LeaseError> {
        let mut fields = CborFields::decode_closed(bytes, LEASE_DELEGATE_KEYS)?;
        let spec_val = fields.req_value("spec")?;
        let signature = fields.req_bytes::<64>("signature")?;
        fields.finish()?;
        let spec = LeaseRenewalDelegateSpec::from_cbor_value(spec_val)?;
        Ok(Self { spec, signature })
    }

    /// Strictly decode AND cryptographically verify a canonical CBOR [`LeaseRenewalDelegate`].
    pub fn decode_and_verify(bytes: &[u8]) -> Result<Self, LeaseError> {
        let delegate = Self::decode_canonical(bytes)?;
        delegate.verify()?;
        Ok(delegate)
    }

    /// Deterministic domain-separated BLAKE3 digest of this signed delegate.
    pub fn delegate_digest(&self) -> Result<[u8; 32], LeaseError> {
        let cbor = self.to_canonical_cbor()?;
        Ok(domain_digest(LEASE_DELEGATE_DIGEST_DOMAIN, &cbor))
    }
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "invalid test fixtures or unexpected variants must fail the test"
)]
mod tests {
    use ed25519_dalek::SigningKey;

    use super::super::{LEASE_WIRE_VERSION, LeaseDomain, LeaseError, LeaseGrant, LeaseId};
    use super::{LeaseRenewalDelegate, LeaseToken};

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn sample_token(issuer: &SigningKey, holder: &SigningKey) -> LeaseToken {
        let grant = LeaseGrant {
            version: LEASE_WIRE_VERSION,
            lease_id: LeaseId([7u8; 16]),
            domain: LeaseDomain::Capability,
            resource_id: "res-1".to_owned(),
            scope_id: "scope-1".to_owned(),
            scope_digest: [9u8; 32],
            issuer_pk: issuer.verifying_key().to_bytes(),
            holder_pk: holder.verifying_key().to_bytes(),
            epoch: 1,
            granted_ttl_ms: 60_000,
            renewable: true,
            max_renew_ttl_ms: 30_000,
            renewer_delegate_pk: None,
        };
        LeaseToken::sign(grant, issuer).unwrap()
    }

    #[test]
    fn self_delegation_is_rejected_at_root_and_attenuation() {
        let issuer = key(11);
        let holder = key(12);
        let relay1 = key(13);
        let token = sample_token(&issuer, &holder);

        let holder_pk = holder.verifying_key().to_bytes();
        let relay1_pk = relay1.verifying_key().to_bytes();

        // Root self-delegation (holder -> holder) fails closed.
        assert!(matches!(
            LeaseRenewalDelegate::sign_root(&token, holder_pk, 10_000, 20_000, &holder),
            Err(LeaseError::DelegateMismatch { .. })
        ));

        // Child self-delegation (relay1 -> relay1) fails closed.
        let d1 =
            LeaseRenewalDelegate::sign_root(&token, relay1_pk, 20_000, 20_000, &holder).unwrap();
        assert!(matches!(
            d1.attenuate(relay1_pk, 10_000, 10_000, 4, &relay1),
            Err(LeaseError::DelegateMismatch { .. })
        ));
    }

    #[test]
    fn principal_cycle_in_chain_is_rejected() {
        let issuer = key(21);
        let holder = key(22);
        let relay1 = key(23);
        let relay2 = key(24);
        let token = sample_token(&issuer, &holder);

        let holder_pk = holder.verifying_key().to_bytes();
        let relay1_pk = relay1.verifying_key().to_bytes();
        let relay2_pk = relay2.verifying_key().to_bytes();

        // Cycle back to root grantor: holder -> relay1 -> holder.
        let d1 =
            LeaseRenewalDelegate::sign_root(&token, relay1_pk, 20_000, 20_000, &holder).unwrap();
        let back_to_holder = d1.attenuate(holder_pk, 10_000, 10_000, 4, &relay1).unwrap();
        assert!(matches!(
            LeaseRenewalDelegate::verify_chain(&[d1.clone(), back_to_holder], &token, 4),
            Err(LeaseError::DelegateMismatch { .. })
        ));

        // Relay ping-pong cycle: holder -> relay1 -> relay2 -> relay1.
        let d2 = d1.attenuate(relay2_pk, 15_000, 15_000, 4, &relay1).unwrap();
        let d3 = d2.attenuate(relay1_pk, 10_000, 10_000, 4, &relay2).unwrap();
        assert!(matches!(
            LeaseRenewalDelegate::verify_chain(&[d1, d2, d3], &token, 4),
            Err(LeaseError::DelegateMismatch { .. })
        ));
    }
}
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod serde_tests {
    use ed25519_dalek::SigningKey;

    use super::super::{LEASE_WIRE_VERSION, LeaseDomain, LeaseGrant, LeaseId};
    use super::{
        LeaseCancelled, LeaseCancelledRecord, LeaseRenewalDelegate, LeaseRenewalDelegateSpec,
        LeaseToken,
    };

    fn key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn sample_token(issuer: &SigningKey, holder: &SigningKey) -> LeaseToken {
        let grant = LeaseGrant {
            version: LEASE_WIRE_VERSION,
            lease_id: LeaseId([11u8; 16]),
            domain: LeaseDomain::Capability,
            resource_id: "res-serde".to_owned(),
            scope_id: "scope-serde".to_owned(),
            scope_digest: [12u8; 32],
            issuer_pk: issuer.verifying_key().to_bytes(),
            holder_pk: holder.verifying_key().to_bytes(),
            epoch: 1,
            granted_ttl_ms: 60_000,
            renewable: true,
            max_renew_ttl_ms: 30_000,
            renewer_delegate_pk: None,
        };
        LeaseToken::sign(grant, issuer).unwrap()
    }

    #[test]
    fn lease_token_round_trips_and_rejects_unknown_fields() {
        let issuer = key(41);
        let holder = key(42);
        let token = sample_token(&issuer, &holder);

        let mut val = serde_json::to_value(&token).unwrap();
        let round_tripped: LeaseToken = serde_json::from_value(val.clone()).unwrap();
        assert_eq!(round_tripped, token);

        val.as_object_mut()
            .unwrap()
            .insert("extra_grant_scope".to_owned(), serde_json::json!("admin"));
        assert!(serde_json::from_value::<LeaseToken>(val).is_err());
    }

    #[test]
    fn lease_cancelled_and_record_round_trip_and_reject_unknown_fields() {
        let issuer = key(43);
        let holder = key(44);
        let record = LeaseCancelledRecord {
            version: LEASE_WIRE_VERSION,
            lease_id: LeaseId([13u8; 16]),
            domain: LeaseDomain::Capability,
            resource_id: "res-cancel".to_owned(),
            issuer_pk: issuer.verifying_key().to_bytes(),
            holder_pk: holder.verifying_key().to_bytes(),
            cancelled_by_pk: issuer.verifying_key().to_bytes(),
            final_epoch: 2,
            reason: Some("revoked".to_owned()),
        };

        let mut rec_val = serde_json::to_value(&record).unwrap();
        let rec_rt: LeaseCancelledRecord = serde_json::from_value(rec_val.clone()).unwrap();
        assert_eq!(rec_rt, record);
        rec_val
            .as_object_mut()
            .unwrap()
            .insert("suppress_revocation".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<LeaseCancelledRecord>(rec_val).is_err());

        let cancelled = LeaseCancelled::sign(record, &issuer).unwrap();
        let mut can_val = serde_json::to_value(&cancelled).unwrap();
        let can_rt: LeaseCancelled = serde_json::from_value(can_val.clone()).unwrap();
        assert_eq!(can_rt, cancelled);

        let mut outer = can_val.clone();
        outer
            .as_object_mut()
            .unwrap()
            .insert("forged_epoch".to_owned(), serde_json::json!(99));
        assert!(serde_json::from_value::<LeaseCancelled>(outer).is_err());

        can_val["record"]
            .as_object_mut()
            .unwrap()
            .insert("nested_spoof".to_owned(), serde_json::json!(1));
        assert!(serde_json::from_value::<LeaseCancelled>(can_val).is_err());
    }

    #[test]
    fn lease_renewal_delegate_and_spec_round_trip_and_reject_unknown_fields() {
        let issuer = key(45);
        let holder = key(46);
        let relay = key(47);
        let token = sample_token(&issuer, &holder);
        let delegate = LeaseRenewalDelegate::sign_root(
            &token,
            relay.verifying_key().to_bytes(),
            20_000,
            20_000,
            &holder,
        )
        .unwrap();

        let mut spec_val = serde_json::to_value(&delegate.spec).unwrap();
        let spec_rt: LeaseRenewalDelegateSpec = serde_json::from_value(spec_val.clone()).unwrap();
        assert_eq!(spec_rt, delegate.spec);
        spec_val
            .as_object_mut()
            .unwrap()
            .insert("escalate_capabilities".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<LeaseRenewalDelegateSpec>(spec_val).is_err());

        let mut del_val = serde_json::to_value(&delegate).unwrap();
        let del_rt: LeaseRenewalDelegate = serde_json::from_value(del_val.clone()).unwrap();
        assert_eq!(del_rt, delegate);

        let mut outer = del_val.clone();
        outer
            .as_object_mut()
            .unwrap()
            .insert("bypass_depth_limit".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<LeaseRenewalDelegate>(outer).is_err());

        del_val["spec"]
            .as_object_mut()
            .unwrap()
            .insert("nested_ttl_override".to_owned(), serde_json::json!(999_999));
        assert!(serde_json::from_value::<LeaseRenewalDelegate>(del_val).is_err());
    }
}
