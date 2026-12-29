//! Signed [`BlobMigrationPlan`] and signed [`BlobMigrationReceipt`] canonical
//! CBOR wire records (`IDEA-0654`, `IDEA-0450`).

use ed25519_dalek::{Signer as _, SigningKey};

use crate::canonical_cbor::{Value, encode_canonical};
use crate::id_shape::ContentId;
use crate::signed_envelope::EnvelopeId;

use super::super::blob_object::{
    BlobDeduplicationTier, BlobEncryptionProfile, BlobResidencyScope, LogicalBlobId,
    MAX_BLOB_BYTE_LEN,
};
use super::codec::{
    CborFields, cbor_map, check_bounded_label, content_id_from_cbor, content_id_to_cbor,
    encode_cbor_map, encryption_from_cbor, encryption_to_cbor, envelope_id_from_cbor,
    envelope_id_to_cbor, residency_from_cbor, residency_to_cbor, tier_from_cbor, tier_to_cbor,
};
use super::crypto::{POLY1305_TAG_LEN, SEALED_HEADER_LEN};
use super::policy::{ResidencyRelation, validate_transition_policy};
use super::{
    BLOB_MIGRATION_WIRE_VERSION, BlobMigrationError, MAX_REASON_BYTES,
    MIGRATION_PLAN_DIGEST_DOMAIN, MIGRATION_PLAN_SIGNING_DOMAIN, MIGRATION_RECEIPT_DIGEST_DOMAIN,
    MIGRATION_RECEIPT_SIGNING_DOMAIN, MigrationPlanId, MigrationReceiptId, WaiverId, domain_digest,
    signing_preimage, verify_migration_ed25519_strict, verify_migration_public_key,
};

/// Unsigned payload of a signed [`BlobMigrationPlan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobMigrationPlanPayload {
    /// Wire schema version (must equal [`BLOB_MIGRATION_WIRE_VERSION`]).
    pub v: u64,
    /// Non-zero 16-byte uniqueness nonce committing synthetic AEAD nonces.
    pub plan_nonce: [u8; 16],
    /// Logical blob identifier shared by source and migrated target.
    pub logical_id: LogicalBlobId,
    /// Exact source `id.blob/v1` [`EnvelopeId`].
    pub source_object_id: EnvelopeId,
    /// Exact `raw-blake3-256` [`ContentId`] of the source payload bytes.
    pub source_content_id: ContentId,
    /// Declared encryption profile of the source blob.
    pub source_encryption: BlobEncryptionProfile,
    /// Target encryption profile for the migrated blob.
    pub target_encryption: BlobEncryptionProfile,
    /// Deduplication tier of the source blob.
    pub source_tier: BlobDeduplicationTier,
    /// Target deduplication tier for the migrated blob.
    pub target_tier: BlobDeduplicationTier,
    /// Residency scope of the source blob.
    pub source_residency: BlobResidencyScope,
    /// Target residency scope for the migrated blob.
    pub target_residency: BlobResidencyScope,
    /// Ed25519 public key of the operator authorizing this plan.
    pub operator_pk: [u8; 32],
    /// Bounded human-readable justification (`1..=256`, control-free).
    pub reason: String,
}

impl BlobMigrationPlanPayload {
    const ALLOWED_KEYS: &'static [&'static str] = &[
        "v",
        "plan_nonce",
        "logical_id",
        "source_object_id",
        "source_content_id",
        "source_encryption",
        "target_encryption",
        "source_tier",
        "target_tier",
        "source_residency",
        "target_residency",
        "operator_pk",
        "reason",
    ];

    /// Validate all structural, transition-policy, and public-key invariants,
    /// returning the computed [`ResidencyRelation`].
    pub fn validate(&self) -> Result<ResidencyRelation, BlobMigrationError> {
        if self.v != BLOB_MIGRATION_WIRE_VERSION {
            return Err(BlobMigrationError::UnsupportedVersion { found: self.v });
        }
        if self.plan_nonce == [0u8; 16] {
            return Err(BlobMigrationError::ZeroNonce {
                field: "plan_nonce",
            });
        }
        let _ = envelope_id_to_cbor(&self.source_object_id, "source_object_id")?;
        let _ = content_id_to_cbor(&self.source_content_id, "source_content_id")?;
        let _ = verify_migration_public_key(&self.operator_pk, "operator_pk")?;
        check_bounded_label(&self.reason, "reason", MAX_REASON_BYTES)?;

        validate_transition_policy(
            self.source_encryption,
            self.target_encryption,
            &self.source_tier,
            &self.target_tier,
            &self.source_residency,
            &self.target_residency,
        )
    }

    pub(crate) fn to_cbor_value(&self) -> Result<Value, BlobMigrationError> {
        let _ = self.validate()?;
        Ok(cbor_map(vec![
            ("v", Value::UInt(self.v)),
            ("plan_nonce", Value::Bytes(self.plan_nonce.to_vec())),
            (
                "logical_id",
                Value::Bytes(self.logical_id.as_bytes().to_vec()),
            ),
            (
                "source_object_id",
                envelope_id_to_cbor(&self.source_object_id, "source_object_id")?,
            ),
            (
                "source_content_id",
                content_id_to_cbor(&self.source_content_id, "source_content_id")?,
            ),
            (
                "source_encryption",
                encryption_to_cbor(self.source_encryption),
            ),
            (
                "target_encryption",
                encryption_to_cbor(self.target_encryption),
            ),
            ("source_tier", tier_to_cbor(&self.source_tier)),
            ("target_tier", tier_to_cbor(&self.target_tier)),
            (
                "source_residency",
                residency_to_cbor(&self.source_residency),
            ),
            (
                "target_residency",
                residency_to_cbor(&self.target_residency),
            ),
            ("operator_pk", Value::Bytes(self.operator_pk.to_vec())),
            ("reason", Value::Text(self.reason.clone())),
        ]))
    }

    /// Encode this payload as closed canonical CBOR bytes.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, BlobMigrationError> {
        let value = self.to_cbor_value()?;
        encode_canonical(&value).map_err(BlobMigrationError::Cbor)
    }

    pub(crate) fn from_cbor_value(value: Value) -> Result<Self, BlobMigrationError> {
        let mut fields = CborFields::from_value(value, Self::ALLOWED_KEYS)?;
        let payload = Self {
            v: fields.req_u64("v")?,
            plan_nonce: fields.req_bytes("plan_nonce")?,
            logical_id: LogicalBlobId::new(fields.req_bytes("logical_id")?),
            source_object_id: envelope_id_from_cbor(
                fields.req_value("source_object_id")?,
                "source_object_id",
            )?,
            source_content_id: content_id_from_cbor(
                fields.req_value("source_content_id")?,
                "source_content_id",
            )?,
            source_encryption: encryption_from_cbor(
                fields.req_value("source_encryption")?,
                "source_encryption",
            )?,
            target_encryption: encryption_from_cbor(
                fields.req_value("target_encryption")?,
                "target_encryption",
            )?,
            source_tier: tier_from_cbor(fields.req_value("source_tier")?, "source_tier")?,
            target_tier: tier_from_cbor(fields.req_value("target_tier")?, "target_tier")?,
            source_residency: residency_from_cbor(
                fields.req_value("source_residency")?,
                "source_residency",
            )?,
            target_residency: residency_from_cbor(
                fields.req_value("target_residency")?,
                "target_residency",
            )?,
            operator_pk: fields.req_bytes("operator_pk")?,
            reason: fields.req_text("reason")?,
        };
        fields.finish()?;
        let _ = payload.validate()?;
        Ok(payload)
    }
}

/// Signed operator plan authorizing a deterministic blob migration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobMigrationPlan {
    /// Signed plan payload committed by `signature`.
    pub payload: BlobMigrationPlanPayload,
    /// Raw 64-byte Ed25519 signature over `MIGRATION_PLAN_SIGNING_DOMAIN || payload_cbor`.
    pub signature: [u8; 64],
}

impl BlobMigrationPlan {
    const ALLOWED_KEYS: &'static [&'static str] = &["payload", "signature"];

    /// Validate and sign `payload` with `operator_key`, enforcing `#6487`
    /// sign-time verification before returning.
    pub fn sign(
        payload: BlobMigrationPlanPayload,
        operator_key: &SigningKey,
    ) -> Result<Self, BlobMigrationError> {
        let _ = payload.validate()?;
        let operator_pk = operator_key.verifying_key().to_bytes();
        let _ = verify_migration_public_key(&operator_pk, "operator_pk")?;
        if operator_pk != payload.operator_pk {
            return Err(BlobMigrationError::KeyMismatch {
                field: "operator_pk",
            });
        }
        let payload_cbor = payload.to_canonical_cbor()?;
        let preimage = signing_preimage(MIGRATION_PLAN_SIGNING_DOMAIN, &payload_cbor);
        let signature = operator_key.sign(&preimage).to_bytes();
        let plan = Self { payload, signature };
        plan.verify()?;
        Ok(plan)
    }

    /// Strictly validate payload transition rules and verify the Ed25519 signature.
    pub fn verify(&self) -> Result<ResidencyRelation, BlobMigrationError> {
        let rel = self.payload.validate()?;
        let payload_cbor = self.payload.to_canonical_cbor()?;
        let preimage = signing_preimage(MIGRATION_PLAN_SIGNING_DOMAIN, &payload_cbor);
        verify_migration_ed25519_strict(
            &self.payload.operator_pk,
            "operator_pk",
            &preimage,
            &self.signature,
        )?;
        Ok(rel)
    }

    /// Encode this signed plan as closed canonical CBOR bytes.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, BlobMigrationError> {
        let payload_val = self.payload.to_cbor_value()?;
        encode_cbor_map(vec![
            ("payload", payload_val),
            ("signature", Value::Bytes(self.signature.to_vec())),
        ])
    }

    /// Decode a signed plan from closed canonical CBOR bytes (validates
    /// structure and transition policy; call [`Self::verify`] or
    /// [`Self::decode_and_verify`] to check the signature).
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, BlobMigrationError> {
        let mut fields = CborFields::decode_closed(bytes, Self::ALLOWED_KEYS)?;
        let payload = BlobMigrationPlanPayload::from_cbor_value(fields.req_value("payload")?)?;
        let signature = fields.req_bytes("signature")?;
        fields.finish()?;
        Ok(Self { payload, signature })
    }

    /// Decode and strictly verify a signed plan from closed canonical CBOR.
    pub fn decode_and_verify(bytes: &[u8]) -> Result<Self, BlobMigrationError> {
        let plan = Self::decode_canonical(bytes)?;
        let _ = plan.verify()?;
        Ok(plan)
    }

    /// Compute the deterministic domain-separated [`MigrationPlanId`].
    pub fn plan_id(&self) -> Result<MigrationPlanId, BlobMigrationError> {
        let cbor = self.to_canonical_cbor()?;
        Ok(MigrationPlanId::new(domain_digest(
            MIGRATION_PLAN_DIGEST_DOMAIN,
            &cbor,
        )))
    }

    /// Compute the [`ResidencyRelation`] between source and target residency scopes.
    pub fn residency_relation(&self) -> Result<ResidencyRelation, BlobMigrationError> {
        self.payload.validate()
    }

    /// Returns `true` iff executing this plan requires an authorized [`ResidencyWaiver`].
    pub fn requires_residency_waiver(&self) -> Result<bool, BlobMigrationError> {
        Ok(self.residency_relation()?.requires_waiver())
    }
}

/// Unsigned payload of a signed [`BlobMigrationReceipt`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobMigrationReceiptPayload {
    /// Wire schema version (must equal [`BLOB_MIGRATION_WIRE_VERSION`]).
    pub v: u64,
    /// [`MigrationPlanId`] of the executed plan.
    pub plan_id: MigrationPlanId,
    /// Logical blob identifier shared by source and target objects.
    pub logical_id: LogicalBlobId,
    /// Source `id.blob/v1` [`EnvelopeId`].
    pub source_object_id: EnvelopeId,
    /// Target `id.blob/v1` [`EnvelopeId`].
    pub target_object_id: EnvelopeId,
    /// Source stored payload `ContentId`.
    pub source_content_id: ContentId,
    /// Target stored payload `ContentId`.
    pub target_content_id: ContentId,
    /// Preserved `raw-blake3-256` digest of the underlying decrypted plaintext.
    pub plaintext_content_id: ContentId,
    /// Exact byte length of the underlying decrypted plaintext.
    pub plaintext_byte_len: u64,
    /// Exact byte length of the target stored payload.
    pub target_byte_len: u64,
    /// Source encryption profile.
    pub source_encryption: BlobEncryptionProfile,
    /// Target encryption profile.
    pub target_encryption: BlobEncryptionProfile,
    /// Source deduplication tier.
    pub source_tier: BlobDeduplicationTier,
    /// Target deduplication tier.
    pub target_tier: BlobDeduplicationTier,
    /// Source residency scope.
    pub source_residency: BlobResidencyScope,
    /// Target residency scope.
    pub target_residency: BlobResidencyScope,
    /// Optional [`WaiverId`] recorded iff a verified [`ResidencyWaiver`] was supplied.
    pub waiver_id: Option<WaiverId>,
    /// BLAKE3 digest of `succeeds_edge.to_cbor_bytes()`, matching `BlobObjectStore`.
    pub succeeds_edge_digest: [u8; 32],
    /// Ed25519 public key of the migration executor that signed target & receipt.
    pub executor_pk: [u8; 32],
}

impl BlobMigrationReceiptPayload {
    const ALLOWED_KEYS: &'static [&'static str] = &[
        "v",
        "plan_id",
        "logical_id",
        "source_object_id",
        "target_object_id",
        "source_content_id",
        "target_content_id",
        "plaintext_content_id",
        "plaintext_byte_len",
        "target_byte_len",
        "source_encryption",
        "target_encryption",
        "source_tier",
        "target_tier",
        "source_residency",
        "target_residency",
        "waiver_id",
        "succeeds_edge_digest",
        "executor_pk",
    ];

    /// Validate all structural, cryptographic key, and transition invariants.
    pub fn validate(&self) -> Result<ResidencyRelation, BlobMigrationError> {
        if self.v != BLOB_MIGRATION_WIRE_VERSION {
            return Err(BlobMigrationError::UnsupportedVersion { found: self.v });
        }
        let _ = envelope_id_to_cbor(&self.source_object_id, "source_object_id")?;
        let _ = envelope_id_to_cbor(&self.target_object_id, "target_object_id")?;
        if self.source_object_id == self.target_object_id {
            return Err(BlobMigrationError::LineageVerificationFailed {
                detail: "source_object_id and target_object_id must be distinct".to_owned(),
            });
        }
        let _ = content_id_to_cbor(&self.source_content_id, "source_content_id")?;
        let _ = content_id_to_cbor(&self.target_content_id, "target_content_id")?;
        let _ = content_id_to_cbor(&self.plaintext_content_id, "plaintext_content_id")?;
        let _ = verify_migration_public_key(&self.executor_pk, "executor_pk")?;

        let rel = validate_transition_policy(
            self.source_encryption,
            self.target_encryption,
            &self.source_tier,
            &self.target_tier,
            &self.source_residency,
            &self.target_residency,
        )?;
        if rel.requires_waiver() && self.waiver_id.is_none() {
            return Err(BlobMigrationError::ResidencyWideningRequiresWaiver { relation: rel });
        }
        if self.plaintext_byte_len > MAX_BLOB_BYTE_LEN {
            return Err(BlobMigrationError::PayloadTooLarge {
                byte_len: self.plaintext_byte_len,
            });
        }
        if self.target_byte_len > MAX_BLOB_BYTE_LEN {
            return Err(BlobMigrationError::PayloadTooLarge {
                byte_len: self.target_byte_len,
            });
        }
        if self.source_encryption.is_plaintext()
            && self.plaintext_content_id != self.source_content_id
        {
            return Err(BlobMigrationError::PlaintextHashMismatch);
        }
        if self.target_encryption.is_plaintext() {
            if self.target_content_id != self.source_content_id
                || self.target_content_id != self.plaintext_content_id
                || self.target_byte_len != self.plaintext_byte_len
            {
                return Err(BlobMigrationError::PlaintextHashMismatch);
            }
        } else {
            if self.target_content_id == self.source_content_id {
                return Err(BlobMigrationError::CiphertextUnchanged);
            }
            let framing_overhead = (SEALED_HEADER_LEN + POLY1305_TAG_LEN) as u64;
            if self.plaintext_byte_len.checked_add(framing_overhead) != Some(self.target_byte_len) {
                return Err(BlobMigrationError::PlaintextHashMismatch);
            }
        }
        Ok(rel)
    }

    pub(crate) fn to_cbor_value(&self) -> Result<Value, BlobMigrationError> {
        let _ = self.validate()?;
        let mut entries = vec![
            ("v", Value::UInt(self.v)),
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
                "target_object_id",
                envelope_id_to_cbor(&self.target_object_id, "target_object_id")?,
            ),
            (
                "source_content_id",
                content_id_to_cbor(&self.source_content_id, "source_content_id")?,
            ),
            (
                "target_content_id",
                content_id_to_cbor(&self.target_content_id, "target_content_id")?,
            ),
            (
                "plaintext_content_id",
                content_id_to_cbor(&self.plaintext_content_id, "plaintext_content_id")?,
            ),
            ("plaintext_byte_len", Value::UInt(self.plaintext_byte_len)),
            ("target_byte_len", Value::UInt(self.target_byte_len)),
            (
                "source_encryption",
                encryption_to_cbor(self.source_encryption),
            ),
            (
                "target_encryption",
                encryption_to_cbor(self.target_encryption),
            ),
            ("source_tier", tier_to_cbor(&self.source_tier)),
            ("target_tier", tier_to_cbor(&self.target_tier)),
            (
                "source_residency",
                residency_to_cbor(&self.source_residency),
            ),
            (
                "target_residency",
                residency_to_cbor(&self.target_residency),
            ),
            (
                "succeeds_edge_digest",
                Value::Bytes(self.succeeds_edge_digest.to_vec()),
            ),
            ("executor_pk", Value::Bytes(self.executor_pk.to_vec())),
        ];
        if let Some(waiver_id) = self.waiver_id {
            entries.push(("waiver_id", Value::Bytes(waiver_id.as_bytes().to_vec())));
        }
        Ok(cbor_map(entries))
    }

    /// Encode this receipt payload as closed canonical CBOR bytes.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, BlobMigrationError> {
        let value = self.to_cbor_value()?;
        encode_canonical(&value).map_err(BlobMigrationError::Cbor)
    }

    pub(crate) fn from_cbor_value(value: Value) -> Result<Self, BlobMigrationError> {
        let mut fields = CborFields::from_value(value, Self::ALLOWED_KEYS)?;
        let payload = Self {
            v: fields.req_u64("v")?,
            plan_id: MigrationPlanId::new(fields.req_bytes("plan_id")?),
            logical_id: LogicalBlobId::new(fields.req_bytes("logical_id")?),
            source_object_id: envelope_id_from_cbor(
                fields.req_value("source_object_id")?,
                "source_object_id",
            )?,
            target_object_id: envelope_id_from_cbor(
                fields.req_value("target_object_id")?,
                "target_object_id",
            )?,
            source_content_id: content_id_from_cbor(
                fields.req_value("source_content_id")?,
                "source_content_id",
            )?,
            target_content_id: content_id_from_cbor(
                fields.req_value("target_content_id")?,
                "target_content_id",
            )?,
            plaintext_content_id: content_id_from_cbor(
                fields.req_value("plaintext_content_id")?,
                "plaintext_content_id",
            )?,
            plaintext_byte_len: fields.req_u64("plaintext_byte_len")?,
            target_byte_len: fields.req_u64("target_byte_len")?,
            source_encryption: encryption_from_cbor(
                fields.req_value("source_encryption")?,
                "source_encryption",
            )?,
            target_encryption: encryption_from_cbor(
                fields.req_value("target_encryption")?,
                "target_encryption",
            )?,
            source_tier: tier_from_cbor(fields.req_value("source_tier")?, "source_tier")?,
            target_tier: tier_from_cbor(fields.req_value("target_tier")?, "target_tier")?,
            source_residency: residency_from_cbor(
                fields.req_value("source_residency")?,
                "source_residency",
            )?,
            target_residency: residency_from_cbor(
                fields.req_value("target_residency")?,
                "target_residency",
            )?,
            waiver_id: fields.opt_bytes("waiver_id")?.map(WaiverId::new),
            succeeds_edge_digest: fields.req_bytes("succeeds_edge_digest")?,
            executor_pk: fields.req_bytes("executor_pk")?,
        };
        fields.finish()?;
        let _ = payload.validate()?;
        Ok(payload)
    }
}

/// Signed cryptographic receipt committing the exact outcome of executing a
/// [`BlobMigrationPlan`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobMigrationReceipt {
    /// Signed receipt payload committed by `signature`.
    pub payload: BlobMigrationReceiptPayload,
    /// Raw 64-byte Ed25519 signature over `MIGRATION_RECEIPT_SIGNING_DOMAIN || payload_cbor`.
    pub signature: [u8; 64],
}

impl BlobMigrationReceipt {
    const ALLOWED_KEYS: &'static [&'static str] = &["payload", "signature"];

    /// Validate and sign `payload` with `executor_key`, enforcing `#6487`
    /// sign-time verification before returning.
    pub fn sign(
        payload: BlobMigrationReceiptPayload,
        executor_key: &SigningKey,
    ) -> Result<Self, BlobMigrationError> {
        let _ = payload.validate()?;
        let executor_pk = executor_key.verifying_key().to_bytes();
        let _ = verify_migration_public_key(&executor_pk, "executor_pk")?;
        if executor_pk != payload.executor_pk {
            return Err(BlobMigrationError::KeyMismatch {
                field: "executor_pk",
            });
        }
        let payload_cbor = payload.to_canonical_cbor()?;
        let preimage = signing_preimage(MIGRATION_RECEIPT_SIGNING_DOMAIN, &payload_cbor);
        let signature = executor_key.sign(&preimage).to_bytes();
        let receipt = Self { payload, signature };
        receipt.verify()?;
        Ok(receipt)
    }

    /// Strictly validate receipt invariants and verify the Ed25519 signature.
    pub fn verify(&self) -> Result<(), BlobMigrationError> {
        let _ = self.payload.validate()?;
        let payload_cbor = self.payload.to_canonical_cbor()?;
        let preimage = signing_preimage(MIGRATION_RECEIPT_SIGNING_DOMAIN, &payload_cbor);
        verify_migration_ed25519_strict(
            &self.payload.executor_pk,
            "executor_pk",
            &preimage,
            &self.signature,
        )
    }

    /// Encode this signed receipt as closed canonical CBOR bytes.
    pub fn to_canonical_cbor(&self) -> Result<Vec<u8>, BlobMigrationError> {
        let payload_val = self.payload.to_cbor_value()?;
        encode_cbor_map(vec![
            ("payload", payload_val),
            ("signature", Value::Bytes(self.signature.to_vec())),
        ])
    }

    /// Decode a signed receipt from closed canonical CBOR bytes.
    pub fn decode_canonical(bytes: &[u8]) -> Result<Self, BlobMigrationError> {
        let mut fields = CborFields::decode_closed(bytes, Self::ALLOWED_KEYS)?;
        let payload = BlobMigrationReceiptPayload::from_cbor_value(fields.req_value("payload")?)?;
        let signature = fields.req_bytes("signature")?;
        fields.finish()?;
        Ok(Self { payload, signature })
    }

    /// Decode and strictly verify a signed receipt from closed canonical CBOR.
    pub fn decode_and_verify(bytes: &[u8]) -> Result<Self, BlobMigrationError> {
        let receipt = Self::decode_canonical(bytes)?;
        receipt.verify()?;
        Ok(receipt)
    }

    /// Compute the deterministic domain-separated [`MigrationReceiptId`].
    pub fn receipt_id(&self) -> Result<MigrationReceiptId, BlobMigrationError> {
        let cbor = self.to_canonical_cbor()?;
        Ok(MigrationReceiptId::new(domain_digest(
            MIGRATION_RECEIPT_DIGEST_DOMAIN,
            &cbor,
        )))
    }
}
