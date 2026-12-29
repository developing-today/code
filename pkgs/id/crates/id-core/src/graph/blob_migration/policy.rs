//! Residency partial-order lattice, signed [`ResidencyWaiver`], and 3x3
//! deduplication-tier / confidentiality transition policy for `id.blob/v1`
//! migrations (`IDEA-0654`, `IDEA-0450`).

use std::collections::BTreeSet;

use ed25519_dalek::{Signer as _, SigningKey};

use crate::canonical_cbor::Value;
use crate::signed_envelope::EnvelopeId;

use super::super::blob_object::{
    BlobDeduplicationTier, BlobEncryptionProfile, BlobResidencyScope, LogicalBlobId,
};
use super::codec::{
    CborFields, cbor_map, check_bounded_label, encode_cbor_map, envelope_id_from_cbor,
    envelope_id_to_cbor, is_valid_jurisdiction_label, residency_from_cbor, residency_to_cbor,
};
use super::records::BlobMigrationPlan;
use super::{
    BLOB_MIGRATION_WIRE_VERSION, BlobMigrationError, MAX_REASON_BYTES, MigrationPlanId,
    RESIDENCY_WAIVER_DIGEST_DOMAIN, RESIDENCY_WAIVER_SIGNING_DOMAIN, WaiverId, domain_digest,
    signing_preimage, verify_migration_ed25519_strict, verify_migration_public_key,
};

/// 4-way partial-order comparison between source and target [`BlobResidencyScope`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResidencyRelation {
    /// Source and target residency scopes are identical.
    Equal,
    /// Target is strictly more restrictive than source (`Unscoped -> Scoped` or
    /// proper subset `T ⊂ S`). Never requires a waiver.
    StrictlyTighter,
    /// Target relaxes source (`Scoped -> Unscoped` or proper superset `S ⊂ T`).
    /// Always requires an authorized signed [`ResidencyWaiver`].
    Widening,
    /// Source and target are disjoint or partially overlapping sets where `T`
    /// introduces at least one jurisdiction outside `S` (`!(T ⊆ S) && !(S ⊆ T)`).
    /// Always requires an authorized signed [`ResidencyWaiver`].
    Incomparable,
}

impl ResidencyRelation {
    /// Returns `true` iff this residency shift widens or leaves the source
    /// jurisdiction set and therefore requires a signed [`ResidencyWaiver`].
    #[must_use]
    pub const fn requires_waiver(self) -> bool {
        matches!(self, Self::Widening | Self::Incomparable)
    }
}

/// Compare two validated [`BlobResidencyScope`] values in the residency
/// partial-order lattice (`Unscoped` is top; scoped sets are ordered by `⊆`).
///
/// Satisfies `matches!(rel, Equal | StrictlyTighter) == target.respects_source(source)`.
pub fn compare_residency_scope(
    source: &BlobResidencyScope,
    target: &BlobResidencyScope,
) -> Result<ResidencyRelation, BlobMigrationError> {
    source.validate()?;
    target.validate()?;

    let rel = match (source, target) {
        (BlobResidencyScope::Unscoped, BlobResidencyScope::Unscoped) => ResidencyRelation::Equal,
        (BlobResidencyScope::Unscoped, BlobResidencyScope::Scoped { .. }) => {
            ResidencyRelation::StrictlyTighter
        }
        (BlobResidencyScope::Scoped { .. }, BlobResidencyScope::Unscoped) => {
            ResidencyRelation::Widening
        }
        (
            BlobResidencyScope::Scoped { jurisdictions: src },
            BlobResidencyScope::Scoped { jurisdictions: dst },
        ) => {
            if src == dst {
                ResidencyRelation::Equal
            } else if dst.is_subset(src) {
                ResidencyRelation::StrictlyTighter
            } else if src.is_subset(dst) {
                ResidencyRelation::Widening
            } else {
                ResidencyRelation::Incomparable
            }
        }
    };
    Ok(rel)
}

/// Validate a single `(tier, encryption, residency)` combination against the
/// `id.blob/v1` deduplication-tier contract.
pub(crate) fn validate_tier_combination(
    tier: &BlobDeduplicationTier,
    encryption: BlobEncryptionProfile,
    residency: &BlobResidencyScope,
    side: &'static str,
) -> Result<(), BlobMigrationError> {
    residency.validate()?;
    match tier {
        BlobDeduplicationTier::LocalSingleUserPlaintext => {
            if !encryption.is_plaintext() {
                return Err(BlobMigrationError::DeduplicationTierViolation {
                    detail: format!(
                        "{side} local single-user tier requires Plaintext encryption profile"
                    ),
                });
            }
        }
        BlobDeduplicationTier::MultiTenantPartitionedAead { jurisdiction, .. } => {
            if !is_valid_jurisdiction_label(jurisdiction) {
                return Err(BlobMigrationError::InvalidField {
                    field: "dedup_tier.jurisdiction",
                    detail: format!("invalid {side} tier jurisdiction `{jurisdiction}`"),
                });
            }
            if encryption.is_plaintext() {
                return Err(BlobMigrationError::DeduplicationTierViolation {
                    detail: format!(
                        "{side} multi-tenant partitioned AEAD tier refuses Plaintext blobs"
                    ),
                });
            }
            if let BlobResidencyScope::Scoped { jurisdictions } = residency
                && !jurisdictions.contains(jurisdiction)
            {
                return Err(BlobMigrationError::DeduplicationTierViolation {
                    detail: format!(
                        "{side} partition jurisdiction `{jurisdiction}` is outside residency scope"
                    ),
                });
            }
        }
        BlobDeduplicationTier::PublicImmutablePlaintext => {
            if !encryption.is_plaintext() {
                return Err(BlobMigrationError::DeduplicationTierViolation {
                    detail: format!(
                        "{side} public immutable plaintext tier refuses encrypted blobs"
                    ),
                });
            }
            if *residency != BlobResidencyScope::Unscoped {
                return Err(BlobMigrationError::DeduplicationTierViolation {
                    detail: format!(
                        "{side} public immutable plaintext tier refuses scoped residency"
                    ),
                });
            }
        }
    }
    Ok(())
}

/// Validate the complete 3x3 [`BlobDeduplicationTier`] transition matrix,
/// confidentiality monotonicity, strict epoch progression on rotation, and
/// non-no-op transition rules.
///
/// Returns the computed [`ResidencyRelation`] so callers can enforce
/// [`ResidencyWaiver`] authorization when `relation.requires_waiver()`.
pub fn validate_transition_policy(
    source_encryption: BlobEncryptionProfile,
    target_encryption: BlobEncryptionProfile,
    source_tier: &BlobDeduplicationTier,
    target_tier: &BlobDeduplicationTier,
    source_residency: &BlobResidencyScope,
    target_residency: &BlobResidencyScope,
) -> Result<ResidencyRelation, BlobMigrationError> {
    if matches!(
        target_encryption,
        BlobEncryptionProfile::KeyedTenantAead { key_epoch: 0 }
            | BlobEncryptionProfile::GroupE2ee { group_epoch: 0 }
    ) {
        return Err(BlobMigrationError::ZeroEncryptionEpoch);
    }

    // Confidentiality monotonicity takes precedence over tier checks so an
    // attempted `MultiTenantPartitionedAead -> Local/Public` downgrade always
    // surfaces as `ConfidentialityDowngrade`.
    if target_encryption.confidentiality_rank() < source_encryption.confidentiality_rank() {
        return Err(BlobMigrationError::ConfidentialityDowngrade {
            from: source_encryption,
            to: target_encryption,
        });
    }

    validate_tier_combination(source_tier, source_encryption, source_residency, "source")?;
    validate_tier_combination(target_tier, target_encryption, target_residency, "target")?;

    let residency_relation = compare_residency_scope(source_residency, target_residency)?;

    let tier_and_residency_unchanged =
        source_tier == target_tier && source_residency == target_residency;

    match (source_encryption, target_encryption) {
        (
            BlobEncryptionProfile::KeyedTenantAead { key_epoch: src },
            BlobEncryptionProfile::KeyedTenantAead { key_epoch: dst },
        )
        | (
            BlobEncryptionProfile::GroupE2ee { group_epoch: src },
            BlobEncryptionProfile::GroupE2ee { group_epoch: dst },
        ) => {
            if dst < src {
                return Err(BlobMigrationError::EpochRegression {
                    source_epoch: src,
                    target_epoch: dst,
                });
            }
            if dst == src && tier_and_residency_unchanged {
                return Err(BlobMigrationError::EpochNotMonotonic {
                    source_epoch: src,
                    target_epoch: dst,
                });
            }
        }
        (BlobEncryptionProfile::Plaintext, BlobEncryptionProfile::Plaintext)
            if tier_and_residency_unchanged =>
        {
            return Err(BlobMigrationError::NoOpMigration);
        }
        _ => {}
    }

    Ok(residency_relation)
}

/// Unsigned payload of a signed [`ResidencyWaiver`] authorizing a specific
/// widening or incomparable residency-scope migration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResidencyWaiverPayload {
    /// Wire version (must be [`BLOB_MIGRATION_WIRE_VERSION`]).
    pub v: u64,
    /// Non-zero 16-byte waiver uniqueness nonce.
    pub waiver_nonce: [u8; 16],
    /// Monotonic policy epoch at issuance (`>= 1`).
    pub policy_epoch: u64,
    /// Exact [`MigrationPlanId`] this waiver authorizes (cycle-free binding).
    pub plan_id: MigrationPlanId,
    /// Logical blob identifier bound to this waiver.
    pub logical_id: LogicalBlobId,
    /// Source `id.blob/v1` envelope identifier bound to this waiver.
    pub source_object_id: EnvelopeId,
    /// Exact source residency scope authorized to change.
    pub source_residency: BlobResidencyScope,
    /// Exact target residency scope authorized by the policy issuer.
    pub target_residency: BlobResidencyScope,
    /// Ed25519 public key of the authorizing policy issuer.
    pub policy_issuer_pk: [u8; 32],
    /// Bounded human-readable justification (`1..=256`, control-free).
    pub reason: String,
}

impl ResidencyWaiverPayload {
    const ALLOWED_KEYS: &'static [&'static str] = &[
        "v",
        "waiver_nonce",
        "policy_epoch",
        "plan_id",
        "logical_id",
        "source_object_id",
        "source_residency",
        "target_residency",
        "policy_issuer_pk",
        "reason",
    ];

    /// Validate all structural, cryptographic key, and bounds invariants.
    pub fn validate(&self) -> Result<(), BlobMigrationError> {
        if self.v != BLOB_MIGRATION_WIRE_VERSION {
            return Err(BlobMigrationError::UnsupportedVersion { found: self.v });
        }
        if self.waiver_nonce == [0u8; 16] {
            return Err(BlobMigrationError::ZeroNonce {
                field: "waiver_nonce",
            });
        }
        if self.policy_epoch == 0 {
            return Err(BlobMigrationError::InvalidField {
                field: "policy_epoch",
                detail: "policy_epoch must be >= 1".to_owned(),
            });
        }
        let _ = envelope_id_to_cbor(&self.source_object_id, "source_object_id")?;
        self.source_residency.validate()?;
        self.target_residency.validate()?;
        if !compare_residency_scope(&self.source_residency, &self.target_residency)?
            .requires_waiver()
        {
            return Err(BlobMigrationError::InvalidField {
                field: "target_residency",
                detail: "residency waiver requires a widening or incomparable residency transition"
                    .to_owned(),
            });
        }
        let _ = verify_migration_public_key(&self.policy_issuer_pk, "policy_issuer_pk")?;
        check_bounded_label(&self.reason, "reason", MAX_REASON_BYTES)?;
        Ok(())
    }

    /// Encode this payload as a canonical CBOR [`Value::Map`].
    pub(crate) fn to_cbor_value(&self) -> Result<Value, BlobMigrationError> {
        self.validate()?;
        Ok(cbor_map(vec![
            ("v", Value::UInt(self.v)),
            ("waiver_nonce", Value::Bytes(self.waiver_nonce.to_vec())),
            ("policy_epoch", Value::UInt(self.policy_epoch)),
            ("plan_id", Value::Bytes(self.plan_id.as_bytes().to_vec())),
            (
                "logical_id",
                Value::Bytes(self.logical_id.as_bytes().to_vec()),
            ),
            (
                "source_object_id",
                envelope_id_to_cbor(&self.source_object_id, "source_object_id")?,
            ),
            (
                "source_residency",
                residency_to_cbor(&self.source_residency),
            ),
            (
                "target_residency",
                residency_to_cbor(&self.target_residency),
            ),
            (
                "policy_issuer_pk",
                Value::Bytes(self.policy_issuer_pk.to_vec()),
            ),
            ("reason", Value::Text(self.reason.clone())),
        ]))
    }

    /// Encode this payload as closed canonical CBOR bytes.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, BlobMigrationError> {
        let value = self.to_cbor_value()?;
        crate::canonical_cbor::encode_canonical(&value).map_err(BlobMigrationError::Cbor)
    }

    /// Decode a closed canonical CBOR [`Value`] into a validated [`Self`].
    pub(crate) fn from_cbor_value(value: Value) -> Result<Self, BlobMigrationError> {
        let mut fields = CborFields::from_value(value, Self::ALLOWED_KEYS)?;
        let payload = Self {
            v: fields.req_u64("v")?,
            waiver_nonce: fields.req_bytes("waiver_nonce")?,
            policy_epoch: fields.req_u64("policy_epoch")?,
            plan_id: MigrationPlanId::new(fields.req_bytes("plan_id")?),
            logical_id: LogicalBlobId::new(fields.req_bytes("logical_id")?),
            source_object_id: envelope_id_from_cbor(
                fields.req_value("source_object_id")?,
                "source_object_id",
            )?,
            source_residency: residency_from_cbor(
                fields.req_value("source_residency")?,
                "source_residency",
            )?,
            target_residency: residency_from_cbor(
                fields.req_value("target_residency")?,
                "target_residency",
            )?,
            policy_issuer_pk: fields.req_bytes("policy_issuer_pk")?,
            reason: fields.req_text("reason")?,
        };
        fields.finish()?;
        payload.validate()?;
        Ok(payload)
    }
}

/// Signed policy authorization allowing a specific widening or incomparable
/// residency-scope migration for one exact [`BlobMigrationPlan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResidencyWaiver {
    /// Signed waiver payload committed by `signature`.
    pub payload: ResidencyWaiverPayload,
    /// Raw 64-byte Ed25519 signature over `RESIDENCY_WAIVER_SIGNING_DOMAIN || payload_cbor`.
    pub signature: [u8; 64],
}

impl ResidencyWaiver {
    const ALLOWED_KEYS: &'static [&'static str] = &["payload", "signature"];

    /// Validate and sign `payload` with `issuer_key`, enforcing `#6487`
    /// sign-time verification before returning.
    pub fn sign(
        payload: ResidencyWaiverPayload,
        issuer_key: &SigningKey,
    ) -> Result<Self, BlobMigrationError> {
        payload.validate()?;
        let issuer_pk = issuer_key.verifying_key().to_bytes();
        let _ = verify_migration_public_key(&issuer_pk, "policy_issuer_pk")?;
        if issuer_pk != payload.policy_issuer_pk {
            return Err(BlobMigrationError::KeyMismatch {
                field: "policy_issuer_pk",
            });
        }
        let payload_cbor = payload.to_canonical_cbor()?;
        let preimage = signing_preimage(RESIDENCY_WAIVER_SIGNING_DOMAIN, &payload_cbor);
        let signature = issuer_key.sign(&preimage).to_bytes();
        let waiver = Self { payload, signature };
        waiver.verify()?;
        Ok(waiver)
    }

    /// Strictly validate payload invariants and verify the Ed25519 signature.
    pub fn verify(&self) -> Result<(), BlobMigrationError> {
        self.payload.validate()?;
        let payload_cbor = self.payload.to_canonical_cbor()?;
        let preimage = signing_preimage(RESIDENCY_WAIVER_SIGNING_DOMAIN, &payload_cbor);
        verify_migration_ed25519_strict(
            &self.payload.policy_issuer_pk,
            "policy_issuer_pk",
            &preimage,
            &self.signature,
        )
    }

    /// Verify cryptographic validity, issuer authorization, policy epoch
    /// freshness, and exact field-by-field binding against `plan`.
    ///
    /// An empty `authorized_policy_issuers` set always fails closed with
    /// [`BlobMigrationError::UnauthorizedWaiverIssuer`].
    pub fn verify_for_plan(
        &self,
        plan: &BlobMigrationPlan,
        authorized_policy_issuers: &BTreeSet<[u8; 32]>,
        min_policy_epoch: u64,
    ) -> Result<WaiverId, BlobMigrationError> {
        self.verify()?;
        if !authorized_policy_issuers.contains(&self.payload.policy_issuer_pk) {
            return Err(BlobMigrationError::UnauthorizedWaiverIssuer);
        }
        if self.payload.policy_epoch < min_policy_epoch {
            return Err(BlobMigrationError::StalePolicyEpoch {
                waiver_epoch: self.payload.policy_epoch,
                min_policy_epoch,
            });
        }
        let _ = plan.verify()?;
        let expected_plan_id = plan.plan_id()?;
        if self.payload.plan_id != expected_plan_id {
            return Err(BlobMigrationError::WaiverBindingMismatch { field: "plan_id" });
        }
        if self.payload.logical_id != plan.payload.logical_id {
            return Err(BlobMigrationError::WaiverBindingMismatch {
                field: "logical_id",
            });
        }
        if self.payload.source_object_id != plan.payload.source_object_id {
            return Err(BlobMigrationError::WaiverBindingMismatch {
                field: "source_object_id",
            });
        }
        if self.payload.source_residency != plan.payload.source_residency {
            return Err(BlobMigrationError::WaiverBindingMismatch {
                field: "source_residency",
            });
        }
        if self.payload.target_residency != plan.payload.target_residency {
            return Err(BlobMigrationError::WaiverBindingMismatch {
                field: "target_residency",
            });
        }
        self.waiver_id()
    }

    /// Encode this signed waiver as closed canonical CBOR bytes.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, BlobMigrationError> {
        let payload_val = self.payload.to_cbor_value()?;
        encode_cbor_map(vec![
            ("payload", payload_val),
            ("signature", Value::Bytes(self.signature.to_vec())),
        ])
    }

    /// Decode a signed waiver from closed canonical CBOR bytes (validates
    /// structure and payload fields; call [`Self::verify`] or
    /// [`Self::decode_and_verify`] to check the signature).
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, BlobMigrationError> {
        let mut fields = CborFields::decode_closed(bytes, Self::ALLOWED_KEYS)?;
        let payload = ResidencyWaiverPayload::from_cbor_value(fields.req_value("payload")?)?;
        let signature = fields.req_bytes("signature")?;
        fields.finish()?;
        Ok(Self { payload, signature })
    }

    /// Decode and strictly verify a signed waiver from closed canonical CBOR.
    pub fn decode_and_verify(bytes: &[u8]) -> Result<Self, BlobMigrationError> {
        let waiver = Self::decode_canonical(bytes)?;
        waiver.verify()?;
        Ok(waiver)
    }

    /// Compute the deterministic domain-separated [`WaiverId`].
    pub fn waiver_id(&self) -> Result<WaiverId, BlobMigrationError> {
        let cbor = self.to_canonical_cbor()?;
        Ok(WaiverId::new(domain_digest(
            RESIDENCY_WAIVER_DIGEST_DOMAIN,
            &cbor,
        )))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::content_id::raw_content_id;
    use crate::graph::blob_migration::records::BlobMigrationPlanPayload;
    use crate::graph::blob_object::{BlobObjectV1, DEFAULT_BAO_CHUNK_LOG};
    use crate::signed_envelope::LogicalGraphId;

    fn scoped(labels: &[&str]) -> BlobResidencyScope {
        BlobResidencyScope::Scoped {
            jurisdictions: labels.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    #[test]
    fn waiver_payload_rejects_equal_and_strictly_tighter_residency_pairs() {
        let author = SigningKey::from_bytes(&[1u8; 32]);
        let issuer = SigningKey::from_bytes(&[2u8; 32]);
        let source = BlobObjectV1 {
            logical_id: LogicalBlobId::new([0x10u8; 32]),
            content_id: raw_content_id(b"blob-data"),
            bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
            byte_len: 9,
            media_type: "application/octet-stream".to_owned(),
            encryption: BlobEncryptionProfile::Plaintext,
            residency_scope: scoped(&["eu-west", "us-east"]),
            metadata: None,
        }
        .sign(LogicalGraphId::new([7u8; 32]), "origin", "alice", &author)
        .unwrap();

        let equal_payload = ResidencyWaiverPayload {
            v: BLOB_MIGRATION_WIRE_VERSION,
            waiver_nonce: [0x33u8; 16],
            policy_epoch: 1,
            plan_id: MigrationPlanId::new([0x44u8; 32]),
            logical_id: source.blob.logical_id,
            source_object_id: source.id,
            source_residency: scoped(&["eu-west", "us-east"]),
            target_residency: scoped(&["eu-west", "us-east"]),
            policy_issuer_pk: issuer.verifying_key().to_bytes(),
            reason: "vacuous equal transition".to_owned(),
        };
        assert!(matches!(
            equal_payload.validate(),
            Err(BlobMigrationError::InvalidField {
                field: "target_residency",
                ..
            })
        ));

        let tighter_payload = ResidencyWaiverPayload {
            target_residency: scoped(&["eu-west"]),
            ..equal_payload
        };
        assert!(matches!(
            tighter_payload.validate(),
            Err(BlobMigrationError::InvalidField {
                field: "target_residency",
                ..
            })
        ));
    }

    #[test]
    fn verify_for_plan_rejects_tampered_plan_signature_even_with_matching_plan_id() {
        let author = SigningKey::from_bytes(&[11u8; 32]);
        let operator = SigningKey::from_bytes(&[12u8; 32]);
        let issuer = SigningKey::from_bytes(&[13u8; 32]);
        let source = BlobObjectV1 {
            logical_id: LogicalBlobId::new([0x55u8; 32]),
            content_id: raw_content_id(b"migration-payload"),
            bao_chunk_log: DEFAULT_BAO_CHUNK_LOG,
            byte_len: 17,
            media_type: "application/octet-stream".to_owned(),
            encryption: BlobEncryptionProfile::Plaintext,
            residency_scope: scoped(&["eu-west"]),
            metadata: None,
        }
        .sign(LogicalGraphId::new([8u8; 32]), "origin", "bob", &author)
        .unwrap();

        let plan_payload = BlobMigrationPlanPayload {
            v: BLOB_MIGRATION_WIRE_VERSION,
            plan_nonce: [0x66u8; 16],
            logical_id: source.blob.logical_id,
            source_object_id: source.id,
            source_content_id: source.blob.content_id,
            source_encryption: BlobEncryptionProfile::Plaintext,
            target_encryption: BlobEncryptionProfile::Plaintext,
            source_tier: BlobDeduplicationTier::LocalSingleUserPlaintext,
            target_tier: BlobDeduplicationTier::LocalSingleUserPlaintext,
            source_residency: scoped(&["eu-west"]),
            target_residency: scoped(&["eu-west", "us-east"]),
            operator_pk: operator.verifying_key().to_bytes(),
            reason: "widening move".to_owned(),
        };
        let mut forged_plan = BlobMigrationPlan::sign(plan_payload, &operator).unwrap();
        forged_plan.signature[0] ^= 0xff;

        let waiver_payload = ResidencyWaiverPayload {
            v: BLOB_MIGRATION_WIRE_VERSION,
            waiver_nonce: [0x77u8; 16],
            policy_epoch: 2,
            plan_id: forged_plan.plan_id().unwrap(),
            logical_id: forged_plan.payload.logical_id,
            source_object_id: forged_plan.payload.source_object_id,
            source_residency: forged_plan.payload.source_residency.clone(),
            target_residency: forged_plan.payload.target_residency.clone(),
            policy_issuer_pk: issuer.verifying_key().to_bytes(),
            reason: "authorized widening".to_owned(),
        };
        let waiver = ResidencyWaiver::sign(waiver_payload, &issuer).unwrap();
        let issuers = BTreeSet::from([issuer.verifying_key().to_bytes()]);
        assert_eq!(
            waiver.verify_for_plan(&forged_plan, &issuers, 1),
            Err(BlobMigrationError::InvalidSignature)
        );
    }
}
